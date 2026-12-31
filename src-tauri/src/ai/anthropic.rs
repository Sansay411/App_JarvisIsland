//! Claude with the user's own Claude Console API key, over the native
//! Messages API. Anthropic does not let other apps sign people in with a
//! claude.ai account or spend a Pro/Max plan on their behalf
//! (code.claude.com/docs/en/legal-and-compliance), so a key is the only way
//! in here; it lives in the credential store as `JARVIS/anthropic-key` and is
//! only ever sent to `api.anthropic.com`.
//!
//! [`super::OpenAiCompatible`] stays the one client the agent knows: it hands
//! requests to this module when its address is Anthropic's.

use std::time::{Duration, Instant};

use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use serde_json::{json, Map, Value};
use tokio_util::sync::CancellationToken;

use super::types::{ChatMessage, Completion, Part, Role, StreamDelta, ToolCall, ToolSpec, Usage};
use crate::error::{AppError, AppResult};
use crate::store::secrets;

pub const ORIGIN: &str = "https://api.anthropic.com";
pub const BASE: &str = "https://api.anthropic.com/v1";
pub const DEFAULT_MODEL: &str = "claude-opus-5-6";
const VERSION: &str = "2026-10-21";
/// Lets the API drop thinking blocks whose history changed (our turn context
/// and nudges change between turns) instead of refusing the request.
const BETA_BINDING: &str = "thinking-binding-controls-2026-08-01";
/// Another Claude model answers when the safety check of this one declines.
const BETA_FALLBACK: &str = "server-side-fallback-2026-07-01";
/// Thinking counts towards `max_tokens`; the caller's limit is for the answer.
const THINKING_ROOM: u32 = 8_000;
const DEFAULT_MAX_TOKENS: u32 = 16_000;
/// Thinking arrives without text, so long pauses are normal.
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const FIRST_BYTE_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_BLOCKS: usize = 256;
const MAX_BLOCK_BYTES: usize = 1 << 20;

pub fn key() -> Option<String> {
    secrets::get(secrets::ANTHROPIC_KEY)
        .ok()
        .flatten()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

pub fn configured() -> bool {
    key().is_some()
}

pub fn is_anthropic_url(base_url: &str) -> bool {
    super::origin_of(base_url) == ORIGIN
}

/// What a model takes, from its id (`claude-opus-5-6`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Traits {
    /// Adaptive thinking, `effort` and eager tool input (4.6 and later).
    modern: bool,
    /// `role: "system"` inside the conversation.
    notes: bool,
    /// Server-side fallback after a refusal.
    fallback: bool,
}

fn traits(model: &str) -> Traits {
    let mut parts = model.trim().split('-').skip(1);
    let family = parts.next().unwrap_or_default();
    let mut number = || {
        parts
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            // A date is not a version (`claude-opus-4-20250514`).
            .filter(|n| *n < 100)
            .unwrap_or(0)
    };
    let version = (number(), number());
    Traits {
        // `claude-3-5-sonnet`: the old order, number first.
        modern: version >= (4, 6) && !family.starts_with(|c: char| c.is_ascii_digit()),
        notes: match family {
            "opus" => version >= (4, 8),
            "sonnet" | "haiku" => version >= (5, 5),
            "fable" | "mythos" => version >= (5, 0),
            _ => false,
        },
        fallback: match family {
            "opus" => version >= (5, 0),
            "sonnet" => version >= (5, 5),
            "fable" | "mythos" => version >= (5, 1),
            _ => false,
        },
    }
}

/// The API takes only `[a-zA-Z0-9_-]` in call ids; history may hold calls
/// other providers named differently.
fn wire_id(id: &str) -> String {
    let clean: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .take(128)
        .collect();
    if clean.is_empty() {
        "call".into()
    } else {
        clean
    }
}

fn image_block(data_url: &str) -> Option<Value> {
    let (meta, data) = data_url.strip_prefix("data:")?.split_once(',')?;
    let media = meta.strip_suffix(";base64")?;
    Some(
        json!({ "type": "image", "source": { "type": "base64", "media_type": media, "data": data } }),
    )
}

fn part_blocks(parts: &[Part]) -> Vec<Value> {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } if text.trim().is_empty() => None,
            Part::Text { text } => Some(json!({ "type": "text", "text": text })),
            Part::Image { data_url } => image_block(data_url),
        })
        .collect()
}

/// A model may cut its own arguments: the call goes back as an object anyway.
fn call_input(arguments: &str) -> Value {
    match serde_json::from_str::<Value>(arguments) {
        Ok(v @ Value::Object(_)) => v,
        _ if arguments.trim().is_empty() => json!({}),
        _ => json!({ "INVALID_JSON": arguments }),
    }
}

/// The turn exactly as Claude wrote it (thinking blocks included) when it is
/// ours and still holds the same calls.
fn original_blocks(m: &ChatMessage) -> Option<Vec<Value>> {
    let blocks = m
        .tool_calls
        .first()?
        .extra
        .as_ref()?
        .pointer("/anthropic/content")?
        .as_array()?;
    let ids: Vec<&str> = blocks
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| b["id"].as_str())
        .collect();
    (ids.len() == m.tool_calls.len() && ids.iter().zip(&m.tool_calls).all(|(a, b)| *a == b.id))
        .then(|| blocks.clone())
}

#[derive(Default)]
struct Wire {
    messages: Vec<Value>,
    /// Application notes waiting for the end of the user's turn.
    notes: Vec<String>,
    /// Calls of the last assistant turn that have no result yet.
    open: Vec<String>,
}

impl Wire {
    fn last_role(&self) -> &str {
        self.messages
            .last()
            .and_then(|m| m["role"].as_str())
            .unwrap_or("")
    }

    /// Same-role neighbours become one message; results come first in it.
    fn user(&mut self, blocks: Vec<Value>, results: bool) {
        if blocks.is_empty() {
            return;
        }
        if self.last_role() != "user" {
            self.messages.push(json!({ "role": "user", "content": [] }));
        }
        let Some(content) = self
            .messages
            .last_mut()
            .and_then(|m| m["content"].as_array_mut())
        else {
            return;
        };
        if results {
            let at = content
                .iter()
                .position(|b| b["type"] != "tool_result")
                .unwrap_or(content.len());
            content.splice(at..at, blocks);
        } else {
            content.extend(blocks);
        }
    }

    /// Every call needs its result right after it.
    fn close_calls(&mut self) {
        let missing: Vec<Value> = std::mem::take(&mut self.open)
            .into_iter()
            .map(|id| json!({ "type": "tool_result", "tool_use_id": id, "is_error": true, "content": "Результата нет: вызов был прерван." }))
            .collect();
        self.user(missing, true);
    }

    fn flush_notes(&mut self, notes_supported: bool) {
        self.close_calls();
        if self.notes.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.notes).join("\n\n");
        if notes_supported && self.last_role() == "user" {
            self.messages.push(json!({ "role": "system", "content": format!("Context from the JARVIS app for the message above:\n{text}") }));
        } else {
            self.user(
                vec![json!({ "type": "text", "text": format!("<app-context>\n{text}\n</app-context>") })],
                false,
            );
        }
    }
}

/// `(system, messages)` of the Messages API.
fn wire(messages: &[ChatMessage], notes_supported: bool) -> (String, Vec<Value>) {
    let mut system: Vec<String> = Vec::new();
    let mut w = Wire::default();
    for m in messages {
        match m.role {
            Role::System if w.messages.is_empty() && w.notes.is_empty() => {
                system.push(m.joined_text())
            }
            Role::System => w.notes.push(m.joined_text()),
            Role::User => {
                w.close_calls();
                w.user(part_blocks(&m.parts), false);
            }
            Role::Tool => {
                let id = wire_id(m.tool_call_id.as_deref().unwrap_or_default());
                let text = m.joined_text();
                if let Some(i) = w.open.iter().position(|o| *o == id) {
                    w.open.remove(i);
                    w.user(
                        vec![json!({ "type": "tool_result", "tool_use_id": id, "content": text })],
                        true,
                    );
                } else if !text.trim().is_empty() {
                    // Its call was cut out of the history.
                    w.user(
                        vec![json!({ "type": "text", "text": format!("[результат инструмента] {text}") })],
                        false,
                    );
                }
            }
            Role::Assistant => {
                let blocks = original_blocks(m).unwrap_or_else(|| {
                    let mut b = part_blocks(&m.parts);
                    b.extend(m.tool_calls.iter().map(|c| {
                        json!({ "type": "tool_use", "id": wire_id(&c.id), "name": c.name, "input": call_input(&c.arguments) })
                    }));
                    b
                });
                if blocks.is_empty() {
                    continue;
                }
                w.flush_notes(notes_supported);
                if w.messages.is_empty() {
                    // The conversation has to open with the user.
                    w.user(
                        vec![json!({ "type": "text", "text": "(начало разговора скрыто)" })],
                        false,
                    );
                }
                w.open = blocks
                    .iter()
                    .filter(|b| b["type"] == "tool_use")
                    .filter_map(|b| b["id"].as_str().map(str::to_string))
                    .collect();
                if w.last_role() == "assistant" {
                    if let Some(content) = w
                        .messages
                        .last_mut()
                        .and_then(|m| m["content"].as_array_mut())
                    {
                        content.extend(blocks);
                    }
                } else {
                    w.messages
                        .push(json!({ "role": "assistant", "content": blocks }));
                }
            }
        }
    }
    w.flush_notes(notes_supported);
    if w.last_role() != "user" && w.last_role() != "system" {
        // No prefilled answers on these models.
        w.user(vec![json!({ "type": "text", "text": "Продолжай." })], false);
    }
    (system.join("\n\n"), w.messages)
}

pub(super) fn body(
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
    max_tokens: Option<u32>,
) -> Value {
    let t = traits(model);
    let (system, msgs) = wire(messages, t.notes);
    let room = if t.modern { THINKING_ROOM } else { 0 };
    let mut body = json!({
        "model": model,
        "messages": msgs,
        "stream": true,
        "max_tokens": max_tokens.map_or(DEFAULT_MAX_TOKENS, |n| n + room),
        // Moves with the growing end of the conversation.
        "cache_control": { "type": "ephemeral" },
    });
    if !system.trim().is_empty() {
        body["system"] =
            json!([{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }]);
    }
    if !tools.is_empty() {
        body["tools"] = super::openai::tool_wire_json(tools)
            .into_iter()
            .map(|t2| {
                let f = &t2["function"];
                let mut schema = f["parameters"].clone();
                if !schema.is_object() {
                    schema = json!({});
                }
                schema["type"] = json!("object");
                let mut tool = json!({ "name": f["name"], "description": f["description"], "input_schema": schema });
                if t.modern {
                    tool["eager_input_streaming"] = json!(true);
                }
                tool
            })
            .collect();
    }
    if t.modern {
        body["thinking"] = json!({ "type": "adaptive", "block_binding": { "prefix_mismatch_behavior": "drop_block" } });
        body["output_config"] = json!({ "effort": "medium" });
    }
    if t.fallback {
        body["fallbacks"] = json!("default");
    }
    body
}

fn betas(model: &str) -> String {
    let t = traits(model);
    let mut list = Vec::new();
    if t.modern {
        list.push(BETA_BINDING);
    }
    if t.fallback {
        list.push(BETA_FALLBACK);
    }
    list.join(",")
}

fn error_from_response(status: u16, body: &str, model: &str) -> AppError {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .and_then(Value::as_str)
                .map(|s| s.chars().take(300).collect::<String>())
        })
        .unwrap_or_default();
    let low = detail.to_lowercase();
    if status == 402 || low.contains("credit balance") {
        return AppError::Provider(
            "На балансе Claude Console недостаточно средств. Пополните его в разделе Billing на platform.claude.com.".into(),
        );
    }
    let tail = if detail.is_empty() {
        String::new()
    } else {
        format!(": {detail}")
    };
    AppError::Provider(match status {
        401 => "Anthropic не принял API-ключ. Проверьте ключ Claude в настройках.".into(),
        403 => format!("Ключ Claude не даёт доступа к модели «{model}»{tail}"),
        404 => format!("Модель «{model}» недоступна в Claude API{tail}"),
        s if s >= 500 => format!("Claude API временно недоступен (HTTP {s})"),
        s => format!("Claude API отклонил запрос (HTTP {s}){tail}"),
    })
}

/// A streamed response being put together.
#[derive(Default)]
struct Answer {
    blocks: Vec<Value>,
    /// Raw JSON of tool inputs, by block.
    inputs: std::collections::HashMap<usize, String>,
    usage: Usage,
    stop: Option<String>,
    ended: bool,
}

impl Answer {
    /// One event; returns what to show.
    fn feed(&mut self, ev: &Value) -> AppResult<Option<StreamDelta>> {
        let index = ev["index"].as_u64().unwrap_or(0) as usize;
        match ev["type"].as_str().unwrap_or_default() {
            "message_start" => self.count(&ev["message"]["usage"]),
            "content_block_start" => {
                if index >= MAX_BLOCKS || index != self.blocks.len() {
                    return Err(AppError::Provider(
                        "Claude API прислал ответ в неожиданном порядке".into(),
                    ));
                }
                let block = ev["content_block"].clone();
                let name = (block["type"] == "tool_use")
                    .then(|| block["name"].as_str().unwrap_or_default().to_string());
                self.blocks.push(block);
                if let Some(name) = name {
                    let index = self.calls_before(index);
                    return Ok(Some(StreamDelta::ToolCallStarted { index, name }));
                }
            }
            "content_block_delta" => {
                let delta = &ev["delta"];
                let (field, piece) = match delta["type"].as_str().unwrap_or_default() {
                    "text_delta" => ("text", &delta["text"]),
                    "thinking_delta" => ("thinking", &delta["thinking"]),
                    "signature_delta" => ("signature", &delta["signature"]),
                    "input_json_delta" => ("", &delta["partial_json"]),
                    _ => return Ok(None),
                };
                let piece = piece.as_str().unwrap_or_default();
                let Some(block) = self.blocks.get_mut(index) else {
                    return Ok(None);
                };
                if field.is_empty() {
                    let raw = self.inputs.entry(index).or_default();
                    if raw.len() + piece.len() > MAX_BLOCK_BYTES {
                        return Err(AppError::Provider(
                            "Аргументы вызова инструмента слишком длинные".into(),
                        ));
                    }
                    raw.push_str(piece);
                } else {
                    let mut whole = block[field].as_str().unwrap_or_default().to_string();
                    if whole.len() + piece.len() > MAX_BLOCK_BYTES {
                        return Err(AppError::Provider("Ответ модели слишком длинный".into()));
                    }
                    whole.push_str(piece);
                    block[field] = json!(whole);
                    if field == "text" && !piece.is_empty() {
                        return Ok(Some(StreamDelta::Text(piece.to_string())));
                    }
                }
            }
            "message_delta" => {
                if let Some(s) = ev["delta"]["stop_reason"].as_str() {
                    self.stop = Some(s.to_string());
                }
                self.count(&ev["usage"]);
            }
            "message_stop" => self.ended = true,
            "error" => {
                let msg: String = ev["error"]["message"]
                    .as_str()
                    .unwrap_or("неизвестная ошибка")
                    .chars()
                    .take(300)
                    .collect();
                return Err(AppError::Provider(
                    if ev["error"]["type"] == "overloaded_error" {
                        "Claude API временно перегружен".into()
                    } else {
                        format!("Ошибка Claude API: {msg}")
                    },
                ));
            }
            _ => {}
        }
        Ok(None)
    }

    fn calls_before(&self, index: usize) -> usize {
        self.blocks[..index]
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .count()
    }

    fn count(&mut self, u: &Value) {
        let n = |k: &str| u[k].as_u64();
        if let Some(input) = n("input_tokens") {
            let cached = n("cache_read_input_tokens").unwrap_or(0);
            // `input_tokens` is only what the cache didn't cover.
            self.usage.prompt_tokens =
                input + cached + n("cache_creation_input_tokens").unwrap_or(0);
            self.usage.cached_tokens = cached;
        }
        if let Some(out) = n("output_tokens") {
            self.usage.completion_tokens = out;
        }
    }

    fn finish(mut self, model: &str) -> AppResult<(ChatMessage, Usage, Option<String>)> {
        match self.stop.as_deref() {
            Some("refusal") => {
                return Err(AppError::Provider(format!(
                    "Модель «{model}» отказалась отвечать на этот запрос: сработала проверка безопасности Anthropic. Переформулируйте его или выберите другую модель."
                )))
            }
            Some("model_context_window_exceeded") => {
                return Err(AppError::Provider(
                    "Разговор не помещается в контекст модели. Начните новый.".into(),
                ))
            }
            Some("schema_enforcement_failed") => {
                return Err(AppError::Network("Модель прервала ответ".into()))
            }
            _ => {}
        }
        // What an earlier model wrote before another one took over must not
        // run or go back (its text stays).
        if let Some(at) = self.blocks.iter().rposition(|b| b["type"] == "fallback") {
            let inputs = std::mem::take(&mut self.inputs);
            let mut kept = Vec::new();
            for (i, block) in std::mem::take(&mut self.blocks).into_iter().enumerate() {
                if i >= at || block["type"] == "text" {
                    if let Some(raw) = inputs.get(&i) {
                        self.inputs.insert(kept.len(), raw.clone());
                    }
                    kept.push(block);
                }
            }
            self.blocks = kept;
        }
        let has_calls = self.blocks.iter().any(|b| b["type"] == "tool_use");
        // Only a finished `tool_use` stop means the calls are whole.
        if has_calls && self.stop.as_deref() != Some("tool_use") {
            return Err(AppError::Network(
                "Ответ модели оборвался посреди вызова инструмента".into(),
            ));
        }
        if !self.ended && self.stop.is_none() {
            return Err(AppError::Network("Поток ответа Claude оборвался".into()));
        }
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        for i in 0..self.blocks.len() {
            let block = &mut self.blocks[i];
            match block["type"].as_str().unwrap_or_default() {
                "text" => text.push_str(block["text"].as_str().unwrap_or_default()),
                "tool_use" => {
                    let arguments = match self.inputs.remove(&i) {
                        Some(raw) if !raw.trim().is_empty() => raw,
                        _ if block["input"].is_object() => block["input"].to_string(),
                        _ => "{}".into(),
                    };
                    block["input"] = call_input(&arguments);
                    tool_calls.push(ToolCall {
                        id: block["id"].as_str().unwrap_or_default().to_string(),
                        name: block["name"].as_str().unwrap_or_default().to_string(),
                        arguments,
                        extra: None,
                    });
                }
                _ => {}
            }
        }
        self.blocks
            .retain(|b| b["type"] != "text" || !b["text"].as_str().unwrap_or("").trim().is_empty());
        if let Some(first) = tool_calls.first_mut() {
            // Thinking has to come back with the results, unchanged.
            if self
                .blocks
                .iter()
                .any(|b| b["type"] != "text" && b["type"] != "tool_use")
            {
                let mut own = Map::new();
                own.insert("anthropic".into(), json!({ "content": self.blocks }));
                first.extra = Some(Value::Object(own));
            }
        }
        let finish = match self.stop.as_deref() {
            Some("tool_use") => Some("tool_calls".to_string()),
            Some("max_tokens") => Some("length".to_string()),
            Some(_) => Some("stop".to_string()),
            None => None,
        };
        let message = ChatMessage {
            role: Role::Assistant,
            parts: if text.is_empty() {
                Vec::new()
            } else {
                vec![Part::Text { text }]
            },
            tool_calls,
            tool_call_id: None,
        };
        Ok((message, self.usage, finish))
    }
}

fn request(
    client: &reqwest::Client,
    method: reqwest::Method,
    url: String,
    key: &str,
) -> reqwest::RequestBuilder {
    client
        .request(method, url)
        .header("x-api-key", key)
        .header("anthropic-version", VERSION)
}

async fn failure(resp: reqwest::Response, model: &str) -> AppError {
    let status = resp.status().as_u16();
    if status == 429 {
        let secs = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(20);
        return AppError::RateLimited(secs.clamp(1, 120));
    }
    let body = tokio::time::timeout(Duration::from_secs(15), resp.text())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    error_from_response(status, &body, model)
}

/// One streamed answer. Retries are the caller's.
pub(super) async fn stream_once(
    client: &reqwest::Client,
    key: Option<&str>,
    model: &str,
    body: &Value,
    cancel: &CancellationToken,
    on_delta: &mut (dyn FnMut(StreamDelta) + Send),
) -> AppResult<Completion> {
    let key = key.ok_or_else(|| AppError::invalid("Добавьте API-ключ Claude в настройках"))?;
    let started = Instant::now();
    let mut req = request(
        client,
        reqwest::Method::POST,
        format!("{BASE}/messages"),
        key,
    )
    .json(body);
    let betas = betas(model);
    if !betas.is_empty() {
        req = req.header("anthropic-beta", betas);
    }
    let resp = tokio::select! {
        _ = cancel.cancelled() => return Err(AppError::Cancelled),
        r = tokio::time::timeout(FIRST_BYTE_TIMEOUT, req.send()) => r
            .map_err(|_| AppError::Timeout("Claude API не ответил за 60 секунд".into()))??,
    };
    if !resp.status().is_success() {
        return tokio::select! {
            _ = cancel.cancelled() => Err(AppError::Cancelled),
            e = failure(resp, model) => Err(e),
        };
    }
    let mut stream = resp.bytes_stream().eventsource();
    let mut answer = Answer::default();
    let mut first_token_ms = None;
    while !answer.ended {
        let next = tokio::select! {
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
            n = tokio::time::timeout(IDLE_TIMEOUT, stream.next()) => n
                .map_err(|_| AppError::Timeout("Поток ответа модели прервался".into()))?,
        };
        let ev = match next {
            None => break,
            Some(Err(e)) => return Err(AppError::Network(format!("Ошибка потока ответа: {e}"))),
            Some(Ok(ev)) => ev,
        };
        let Ok(value) = serde_json::from_str::<Value>(&ev.data) else {
            continue;
        };
        if let Some(delta) = answer.feed(&value)? {
            first_token_ms.get_or_insert(started.elapsed().as_millis() as u64);
            on_delta(delta);
        }
    }
    let (message, usage, finish_reason) = answer.finish(model)?;
    tracing::info!(
        model,
        prompt = usage.prompt_tokens,
        cached = usage.cached_tokens,
        completion = usage.completion_tokens,
        first_token_ms,
        ms = started.elapsed().as_millis() as u64,
        tools = message.tool_calls.len(),
        "llm usage"
    );
    Ok(Completion {
        message,
        usage: Some(usage),
        finish_reason,
        first_token_ms,
    })
}

/// Models the key can use: `(id, name)`, newest first.
pub async fn models(key: &str) -> AppResult<Vec<(String, String)>> {
    let resp = request(
        &super::openai::http_client(),
        reqwest::Method::GET,
        format!("{BASE}/models?limit=100"),
        key,
    )
    .timeout(Duration::from_secs(15))
    .send()
    .await?;
    if !resp.status().is_success() {
        return Err(failure(resp, "").await);
    }
    let v: Value = resp.json().await?;
    Ok(v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["id"].as_str()?.to_string();
            let name = m["display_name"].as_str().unwrap_or(&id).to_string();
            Some((id, name))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: &str, args: &str) -> ToolCall {
        ToolCall {
            id: id.into(),
            name: "app_launch".into(),
            arguments: args.into(),
            extra: None,
        }
    }

    fn assistant(calls: Vec<ToolCall>) -> ChatMessage {
        ChatMessage {
            role: Role::Assistant,
            parts: vec![],
            tool_calls: calls,
            tool_call_id: None,
        }
    }

    #[test]
    fn versions_decide_what_a_model_takes() {
        assert_eq!(
            traits("claude-opus-5-6"),
            Traits {
                modern: true,
                notes: true,
                fallback: true
            }
        );
        let haiku = traits("claude-haiku-5-5");
        assert!(haiku.modern && haiku.notes && !haiku.fallback);
        for old in [
            "claude-haiku-4-5",
            "claude-opus-4-20250514",
            "claude-3-5-sonnet",
        ] {
            assert!(!traits(old).modern, "{old}");
        }
        assert!(!traits("claude-sonnet-5").notes);
    }

    #[test]
    fn conversation_keeps_the_order_the_api_wants() {
        let msgs = vec![
            ChatMessage::text(Role::System, "You are JARVIS"),
            ChatMessage::text(Role::Assistant, "Привет"),
            ChatMessage::text(Role::System, "Now 12:41"),
            ChatMessage::text(Role::User, "Открой блокнот"),
            assistant(vec![
                call("a:1", "{\"query\":\"notepad\"}"),
                call("b", "{oops"),
            ]),
            ChatMessage::tool_result("a:1", "{\"ok\":true}"),
            ChatMessage::text(Role::User, "и поскорее"),
        ];
        let (system, wire) = wire(&msgs, true);
        assert_eq!(system, "You are JARVIS");
        let roles: Vec<&str> = wire.iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(
            roles,
            ["user", "assistant", "user", "system", "assistant", "user"]
        );
        let last = wire[5]["content"].as_array().unwrap();
        assert_eq!(last[0]["tool_use_id"], "a_1");
        // The call without a result is closed before the user's words.
        assert_eq!(last[1]["tool_use_id"], "b");
        assert_eq!(last[1]["is_error"], true);
        assert_eq!(last[2]["text"], "и поскорее");
        assert_eq!(wire[4]["content"][1]["input"]["INVALID_JSON"], "{oops");
        // Models without system notes get them inside the user's message.
        let (_, plain) = super::wire(&msgs, false);
        assert!(plain.iter().all(|m| m["role"] != "system"));
        assert!(plain[2].to_string().contains("Now 12:41"));
    }

    #[test]
    fn request_has_no_sampling_and_leaves_room_to_think() {
        let msgs = [ChatMessage::text(Role::User, "hi")];
        let tools = [ToolSpec {
            name: "wait".into(),
            description: "Wait".into(),
            parameters: json!({}),
        }];
        let b = body("claude-opus-5-6", &msgs, &tools, Some(16));
        assert!(b.get("temperature").is_none() && b.get("tool_choice").is_none());
        assert_eq!(b["max_tokens"], 16 + THINKING_ROOM);
        assert_eq!(b["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(b["fallbacks"], "default");
        let old = body("claude-haiku-4-5", &msgs, &[], Some(16));
        assert!(old.get("thinking").is_none() && old.get("output_config").is_none());
        assert_eq!(old["max_tokens"], 16);
    }

    fn play(events: &[Value]) -> AppResult<(ChatMessage, Usage, Option<String>)> {
        let mut a = Answer::default();
        for e in events {
            a.feed(e)?;
        }
        a.finish("claude-opus-5-6")
    }

    fn tool_turn(stop: &str) -> Vec<Value> {
        vec![
            json!({"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":90,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"app_launch","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"query\":"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"calc\"}"}}),
            json!({"type":"message_delta","delta":{"stop_reason":stop},"usage":{"output_tokens":25}}),
            json!({"type":"message_stop"}),
        ]
    }

    #[test]
    fn thinking_goes_back_with_the_call() {
        let (msg, usage, finish) = play(&tool_turn("tool_use")).unwrap();
        assert_eq!(finish.as_deref(), Some("tool_calls"));
        assert_eq!((usage.prompt_tokens, usage.cached_tokens), (100, 90));
        assert_eq!(usage.completion_tokens, 25);
        assert_eq!(msg.tool_calls[0].arguments, "{\"query\":\"calc\"}");
        let (_, wire) = wire(
            &[
                ChatMessage::text(Role::User, "калькулятор"),
                msg.clone(),
                ChatMessage::tool_result("toolu_1", "ok"),
            ],
            true,
        );
        assert_eq!(wire[1]["content"][0]["signature"], "sig");
        assert_eq!(wire[1]["content"][1]["input"]["query"], "calc");
        // The blocks are Claude's only: other providers never see them.
        assert!(!super::super::openai::wire_message(&msg)
            .to_string()
            .contains("sig"));
    }

    #[test]
    fn cut_calls_never_run() {
        assert!(matches!(
            play(&tool_turn("max_tokens")),
            Err(AppError::Network(_))
        ));
        assert!(matches!(
            play(&tool_turn("refusal")),
            Err(AppError::Provider(_))
        ));
        assert!(play(&tool_turn("tool_use")[..6]).is_err());
    }

    #[test]
    fn calls_of_a_model_that_was_replaced_are_dropped() {
        let mut ev = tool_turn("tool_use");
        ev.splice(
            6..6,
            [
                json!({"type":"content_block_start","index":2,"content_block":{"type":"fallback","from":{"model":"a"},"to":{"model":"b"}}}),
                json!({"type":"content_block_start","index":3,"content_block":{"type":"tool_use","id":"toolu_2","name":"wait","input":{}}}),
                json!({"type":"content_block_delta","index":3,"delta":{"type":"input_json_delta","partial_json":"{\"s\":1}"}}),
            ],
        );
        let (msg, ..) = play(&ev).unwrap();
        assert_eq!(msg.tool_calls.len(), 1);
        assert_eq!(msg.tool_calls[0].id, "toolu_2");
        assert_eq!(msg.tool_calls[0].arguments, "{\"s\":1}");
    }

    #[test]
    fn failures_say_what_to_do() {
        let poor = error_from_response(
            400,
            r#"{"error":{"message":"Your credit balance is too low"}}"#,
            "m",
        );
        assert!(crate::ai::unavailable(&poor));
        assert!(crate::ai::unavailable(&error_from_response(401, "", "m")));
        assert!(crate::ai::unavailable(&error_from_response(529, "", "m")));
    }
}
