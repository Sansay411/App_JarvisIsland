//! OpenAI-compatible Chat Completions client with streaming tool calls.
//! Used for Qwen (Model Studio compatible mode), OpenAI, OpenRouter and
//! local servers (Ollama). Provider quirks handled here:
//!  * tool-call fragments are merged by `index`; empty `id`/`name`
//!    fragments never overwrite earlier values (DashScope sends `"id":""`
//!    in late chunks);
//!  * some servers omit `index` and send a whole call per chunk;
//!  * DashScope hybrid models think by default — `enable_thinking: false`
//!    keeps tool-calling latency low;
//!  * usage arrives in a final chunk with empty `choices`.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use eventsource_stream::Eventsource;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::types::{ChatMessage, Completion, Part, Role, StreamDelta, ToolCall, ToolSpec, Usage};
use crate::error::{AppError, AppResult};

const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
const FIRST_BYTE_TIMEOUT: Duration = Duration::from_secs(60);
/// Bounds on what a (possibly misbehaving) server can make us hold.
const MAX_TOOL_CALLS: usize = 64;
const MAX_TOOL_ARGS: usize = 1 << 20;

#[derive(Clone)]
pub struct OpenAiCompatible {
    client: reqwest::Client,
    pub base_url: String,
    api_key: Option<String>,
    pub model: String,
    pub dashscope: bool,
    pub temperature: f32,
}

impl std::fmt::Debug for OpenAiCompatible {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the key.
        f.debug_struct("OpenAiCompatible")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .finish()
    }
}

pub fn http_client() -> reqwest::Client {
    // Reuse TLS connections across turns and Search/Fetch, not just steps.
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_nodelay(true)
            .user_agent(concat!("JARVIS/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("http client")
    });
    CLIENT.clone()
}

pub(super) fn wire_message(m: &ChatMessage) -> Value {
    let text = m.joined_text();
    match m.role {
        Role::System => json!({ "role": "system", "content": text }),
        Role::User => {
            if m.has_images() {
                let content: Vec<Value> = m
                    .parts
                    .iter()
                    .map(|p| match p {
                        Part::Text { text } => json!({ "type": "text", "text": text }),
                        Part::Image { data_url } => {
                            json!({ "type": "image_url", "image_url": { "url": data_url } })
                        }
                    })
                    .collect();
                json!({ "role": "user", "content": content })
            } else {
                json!({ "role": "user", "content": text })
            }
        }
        Role::Assistant => {
            let mut v = json!({ "role": "assistant", "content": if text.is_empty() { Value::Null } else { Value::String(text) } });
            if !m.tool_calls.is_empty() {
                v["tool_calls"] = m
                    .tool_calls
                    .iter()
                    .map(|c| {
                        let mut call = json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": c.arguments } });
                        // Claude's thinking blocks are nobody else's business.
                        if let Some(extra) = c.extra.as_ref().filter(|e| e.get("anthropic").is_none()) {
                            call["extra_content"] = extra.clone();
                        }
                        call
                    })
                    .collect();
            }
            v
        }
        Role::Tool => {
            json!({ "role": "tool", "tool_call_id": m.tool_call_id.clone().unwrap_or_default(), "content": text })
        }
    }
}

/// Removes inline `<think>…</think>` blocks (servers without a reasoning
/// parser) and the blank lines some models emit before the answer.
#[derive(Default)]
struct ThinkFilter {
    inside: bool,
    pending: String,
}

impl ThinkFilter {
    fn feed(&mut self, chunk: &str, at_start: bool) -> String {
        self.pending.push_str(chunk);
        let mut out = String::new();
        loop {
            if self.inside {
                match self.pending.find("</think>") {
                    Some(i) => {
                        self.pending.drain(..i + "</think>".len());
                        self.inside = false;
                    }
                    None => return out,
                }
            } else {
                // qwen3.5 occasionally emits a stray closing tag even when
                // reasoning was disabled: drop the tag without dropping the
                // visible answer around it. When both tags are already in the
                // same network fragment, the opening one wins: otherwise the
                // hidden reasoning before </think> would be mistaken for the
                // visible answer.
                let open = self.pending.find("<think>");
                let close = self.pending.find("</think>");
                if let Some(i) = close.filter(|c| open.is_none_or(|o| *c < o)) {
                    out.push_str(&self.pending[..i]);
                    self.pending.drain(..i + "</think>".len());
                    continue;
                }
                match open {
                    Some(i) => {
                        out.push_str(&self.pending[..i]);
                        self.pending.drain(..i + "<think>".len());
                        self.inside = true;
                    }
                    None => {
                        // Hold back a possible partial "<think" or "</think" at the end.
                        let keep = (1..=7)
                            .rev()
                            .find(|n| {
                                self.pending.len() >= *n
                                    && self.pending.is_char_boundary(self.pending.len() - n)
                                    && ["<think>", "</think>"].iter().any(|tag| {
                                        tag.starts_with(&self.pending[self.pending.len() - n..])
                                    })
                            })
                            .unwrap_or(0);
                        let cut = self.pending.len() - keep;
                        out.push_str(&self.pending[..cut]);
                        self.pending.drain(..cut);
                        break;
                    }
                }
            }
        }
        if at_start {
            out.trim_start().to_string()
        } else {
            out
        }
    }

    /// Text held back at the end of the stream (never an open think block).
    fn finish(&mut self) -> String {
        if self.inside {
            String::new()
        } else {
            std::mem::take(&mut self.pending)
        }
    }
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    args: String,
    /// `extra_content` (Gemini thought signature), echoed back verbatim.
    extra: Option<Value>,
}

fn looks_like_vision_unsupported(detail: &str) -> bool {
    let d = detail.to_lowercase();
    let mentions_image = d.contains("image_url")
        || d.contains("image")
        || d.contains("vision")
        || d.contains("multimodal");
    let mentions_reject = d.contains("not support")
        || d.contains("unsupported")
        || d.contains("does not accept")
        || d.contains("cannot process")
        || d.contains("unknown variant")
        || d.contains("expected a string")
        || d.contains("invalid content type");
    mentions_image && mentions_reject
}

fn error_from_response(status: reqwest::StatusCode, body: &str, model: &str) -> AppError {
    // Gemini's OpenAI-compatible endpoint wraps the error in an array.
    let parsed: Option<Value> = serde_json::from_str::<Value>(body).ok().map(|v| match v {
        Value::Array(mut a) if !a.is_empty() => a.swap_remove(0),
        v => v,
    });
    let detail = parsed
        .as_ref()
        .and_then(|v| v.pointer("/error/message").or_else(|| v.get("message")))
        .and_then(Value::as_str)
        .map(|s| s.chars().take(300).collect::<String>());
    if matches!(status.as_u16(), 400 | 422)
        && detail.as_deref().is_some_and(looks_like_vision_unsupported)
    {
        return AppError::Unsupported(format!(
            "Модель «{model}» не поддерживает изображения. Укажите модель с поддержкой изображений в Настройках → Модель → «Модель для изображений»."
        ));
    }
    match status.as_u16() {
        401 | 403 => AppError::Provider(
            "Провайдер отклонил API-ключ. Проверьте ключ и регион (ключи Model Studio привязаны к региону).".into(),
        ),
        402 => AppError::Provider("На балансе провайдера недостаточно средств. Пополните баланс API.".into()),
        404 => AppError::Provider(format!(
            "Модель «{model}» или адрес API не найдены{}",
            detail.map(|d| format!(": {d}")).unwrap_or_default()
        )),
        s if s >= 500 => AppError::Provider(format!("Провайдер временно недоступен (HTTP {s})")),
        s => AppError::Provider(format!("Запрос отклонён (HTTP {s}){}", detail.map(|d| format!(": {d}")).unwrap_or_default())),
    }
}

fn retryable(e: &AppError) -> bool {
    match e {
        AppError::Network(_) | AppError::Timeout(_) => true,
        AppError::Provider(m) => m.contains("временно"),
        _ => false,
    }
}

fn retry_after_secs(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
}

async fn cloud_limit_body(
    body: impl std::future::Future<Output = reqwest::Result<String>>,
    retry_after_secs: Option<u64>,
    cancel: &CancellationToken,
) -> AppResult<Option<AppError>> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(AppError::Cancelled),
        result = tokio::time::timeout(Duration::from_secs(10), body) => Ok(result
            .ok().and_then(Result::ok)
            .and_then(|body| crate::cloud::limit_message(&body))
            .map(|message| AppError::CloudLimit { message, retry_after_secs })),
    }
}

fn cloud_chat_auth_error(status: reqwest::StatusCode, body: &str) -> Option<(AppError, bool)> {
    if !matches!(status.as_u16(), 401 | 403) {
        return None;
    }
    let device_token_rejected = status.as_u16() == 401
        && serde_json::from_str::<Value>(body).is_ok_and(|error| {
            error.pointer("/error/code").and_then(Value::as_str) == Some("jarvis_token")
        });
    let message = if device_token_rejected {
        "Jarvis Cloud временно не принял токен устройства".into()
    } else {
        format!(
            "Модель Jarvis Cloud недоступна: запрос не прошёл авторизацию (HTTP {}).",
            status.as_u16()
        )
    };
    Some((AppError::Provider(message), device_token_rejected))
}

fn compact_text(s: &str, max_chars: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let mut head: String = flat.chars().take(max_chars.saturating_sub(1)).collect();
        head.push('…');
        head
    }
}

fn compact_schema(v: &Value, is_explain_card: bool) -> Value {
    match v {
        Value::Object(map) => {
            let has_enum = map.contains_key("enum");
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, val) in map {
                if matches!(
                    k.as_str(),
                    "additionalProperties"
                        | "$schema"
                        | "title"
                        | "minimum"
                        | "maximum"
                        | "maxLength"
                        | "default"
                ) {
                    continue;
                }
                if k == "required" && val.as_array().is_some_and(Vec::is_empty) {
                    continue;
                }
                if let Some(properties) = val.as_object().filter(|_| k == "properties") {
                    out.insert(
                        k.clone(),
                        Value::Object(
                            properties
                                .iter()
                                .map(|(name, schema)| {
                                    (name.clone(), compact_schema(schema, is_explain_card))
                                })
                                .collect(),
                        ),
                    );
                    continue;
                }
                if k == "description" {
                    if has_enum && !is_explain_card {
                        continue;
                    }
                    if let Some(s) = val.as_str() {
                        let cap = if is_explain_card && s.len() > 120 {
                            560
                        } else {
                            60
                        };
                        let trimmed = compact_text(s, cap);
                        if !trimmed.is_empty() {
                            out.insert(k.clone(), Value::String(trimmed));
                        }
                        continue;
                    }
                }
                out.insert(k.clone(), compact_schema(val, is_explain_card));
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|x| compact_schema(x, is_explain_card))
                .collect(),
        ),
        _ => v.clone(),
    }
}

pub(crate) fn tool_wire_json(tools: &[ToolSpec]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            let is_explain = t.name == "explain_card";
            let desc = compact_text(&t.description, 96);
            let params = compact_schema(&t.parameters, is_explain);
            json!({ "type": "function", "function": { "name": t.name, "description": desc, "parameters": params } })
        })
        .collect()
}

impl OpenAiCompatible {
    pub fn supports_web(&self) -> bool {
        super::origin_of(&self.base_url) == "https://api.deepseek.com" || self.is_cloud()
    }

    /// Jarvis Cloud: authorised by the device token instead of a key.
    pub fn is_cloud(&self) -> bool {
        crate::cloud::is_cloud(&self.base_url)
    }

    async fn bearer(&self) -> AppResult<Option<String>> {
        match &self.api_key {
            Some(k) => Ok(Some(k.clone())),
            None if self.is_cloud() => crate::cloud::token().await.map(Some),
            None => Ok(None),
        }
    }

    async fn cancellable_bearer(&self, cancel: &CancellationToken) -> AppResult<Option<String>> {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(AppError::Cancelled),
            result = self.bearer() => result,
        }
    }

    pub async fn deepseek_tool(
        &self,
        name: &str,
        args: Value,
        cancel: &CancellationToken,
    ) -> AppResult<Value> {
        if !self.supports_web() || !matches!(name, "search" | "fetch") {
            return Err(AppError::Unsupported(
                "Поиск и чтение сайтов доступны с официальным API DeepSeek.".into(),
            ));
        }
        let key = self
            .cancellable_bearer(cancel)
            .await?
            .ok_or_else(|| AppError::invalid("Добавьте API-ключ DeepSeek"))?;
        let url = if self.is_cloud() {
            format!("{}/tools/{name}", crate::cloud::API)
        } else {
            format!("https://api.deepseek.com/v1/tools/{name}")
        };
        for attempt in 0..3 {
            let response = tokio::select! {
                _ = cancel.cancelled() => return Err(AppError::Cancelled),
                r = self.client.post(&url)
                    .bearer_auth(&key).json(&args).timeout(Duration::from_secs(25)).send() => r?,
            };
            let status = response.status();
            if self.is_cloud() && matches!(status.as_u16(), 401 | 429) {
                if status.as_u16() == 401 {
                    crate::cloud::forget_token();
                    return Err(AppError::Provider(
                        "Jarvis Cloud не принял токен устройства, повторите запрос.".into(),
                    ));
                }
                let retry_after = retry_after_secs(response.headers());
                if let Some(error) = cloud_limit_body(response.text(), retry_after, cancel).await? {
                    return Err(error);
                }
                if attempt < 2 {
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(AppError::Cancelled),
                        _ = tokio::time::sleep(Duration::from_secs(1 + attempt)) => {}
                    }
                    continue;
                }
                return Err(AppError::RateLimited(5));
            }
            if self.is_cloud() && status.as_u16() == 424 {
                let body = response.text().await.unwrap_or_default();
                return Err(match crate::cloud::refusal(&body) {
                    // Also asked for by models of the user's own, so the words
                    // are about the search, not about the model.
                    Some(AppError::CloudPaid(_)) => {
                        crate::cloud::note_plan(false);
                        AppError::CloudPaid("Поиск в интернете и чтение сайтов идут через Jarvis Cloud, а он работает по подписке: Настройки → Модель → Jarvis Cloud.".into())
                    }
                    Some(error) => error,
                    None => AppError::Provider("Jarvis Cloud сейчас недоступен.".into()),
                });
            }
            if matches!(status.as_u16(), 408 | 429 | 500..=599) && attempt < 2 {
                let delay = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|s| s.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(1 + attempt)
                    .clamp(1, 5);
                tokio::select! {
                    _ = cancel.cancelled() => return Err(AppError::Cancelled),
                    _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
                }
                continue;
            }
            if !status.is_success() {
                // Never echo provider bodies (they can contain private input).
                return Err(match status.as_u16() {
                    402 => {
                        AppError::Provider("Недостаточно средств на балансе DeepSeek API.".into())
                    }
                    401 => AppError::Provider("DeepSeek отклонил API-ключ.".into()),
                    403 | 404 if name == "fetch" => AppError::Provider(
                        "Не удалось прочитать сайт: доступ ограничен или страница недоступна."
                            .into(),
                    ),
                    429 => AppError::RateLimited(5),
                    code => AppError::Provider(format!("DeepSeek {name}: HTTP {code}")),
                });
            }
            let mut bytes = Vec::new();
            let mut stream = response.bytes_stream();
            loop {
                let chunk = tokio::select! {
                    _ = cancel.cancelled() => return Err(AppError::Cancelled),
                    c = stream.next() => c,
                };
                let Some(chunk) = chunk else { break };
                let chunk = chunk?;
                if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
                    return Err(AppError::Provider(
                        "Ответ сайта слишком большой. Уточните запрос.".into(),
                    ));
                }
                bytes.extend_from_slice(&chunk);
            }
            return serde_json::from_slice(&bytes).map_err(|_| {
                AppError::Provider("DeepSeek вернул некорректный ответ поиска.".into())
            });
        }
        unreachable!()
    }

    pub fn new(
        base_url: String,
        api_key: Option<String>,
        model: String,
        dashscope: bool,
        temperature: f32,
    ) -> Self {
        OpenAiCompatible {
            client: http_client(),
            base_url,
            api_key,
            model,
            dashscope,
            temperature,
        }
    }

    pub fn with_model(&self, model: &str) -> Self {
        let mut c = self.clone();
        c.model = model.to_string();
        c
    }

    fn body(&self, messages: &[ChatMessage], tools: &[ToolSpec], max_tokens: Option<u32>) -> Value {
        let mut body = json!({
            "model": self.model,
            "messages": messages.iter().filter(|m| !m.is_blank_answer()).map(wire_message).collect::<Vec<_>>(),
            "stream": true,
            "stream_options": { "include_usage": true },
            "temperature": self.temperature,
        });
        // The light model has its tools in the prompt, a line each, and was
        // trained that way.
        if !tools.is_empty() && !crate::store::settings::is_light_model(&self.model) {
            let mut wired = tool_wire_json(tools);
            if super::gemini::is_gemini_url(&self.base_url) {
                for tool in &mut wired {
                    let params = &mut tool["function"]["parameters"];
                    *params = super::gemini::sanitize_tool_schema(params);
                }
            }
            body["tools"] = Value::Array(wired);
            // Qwen does not support tool_choice "required"; "auto" is the default.
            body["parallel_tool_calls"] = Value::Bool(true);
        }
        if self.dashscope {
            body["enable_thinking"] = Value::Bool(false);
        }
        let lower_model = self.model.to_lowercase();
        if super::is_local_url(&self.base_url)
            && (["qwen3", "gpt-oss", "gemma4", "gemma-4", "lfm3"]
                .iter()
                .any(|m| lower_model.contains(m))
                || crate::store::settings::is_trained_model(&self.model))
        {
            // Ollama auto-enables reasoning for these models. For desktop
            // commands the hidden reasoning pass often consumes the whole
            // token budget and makes tool calling feel several times slower.
            body["reasoning_effort"] = json!("none");
        }
        if super::is_ollama_url(&self.base_url)
            && crate::store::settings::is_compact_offline_model(&self.model)
        {
            body["keep_alive"] = json!(super::OLLAMA_OFFLINE_KEEP_ALIVE);
        }
        if super::gemini::is_gemini_url(&self.base_url) {
            // Gemini 3 loops at low temperatures (Google asks to keep its
            // default) and thinks hard by default: "low" keeps tool calls
            // quick. Flash Lite takes "minimal" and calls tools as well
            // (median first words 1.0 s against 1.5 s, 2026-12-29).
            if let Some(o) = body.as_object_mut() {
                o.remove("temperature");
            }
            if self.model.starts_with("gemini-") {
                body["reasoning_effort"] = json!(if self.model.contains("flash-lite")
                    || self.model.contains("helium")
                {
                    "minimal"
                } else {
                    "low"
                });
            }
        }
        if self.supports_web() {
            // DeepSeek defaults to high reasoning; explicit non-thinking is
            // essential for short desktop commands and valid tool history.
            body["thinking"] = json!({ "type": "disabled" });
        }
        if let Some(n) = max_tokens {
            body["max_tokens"] = json!(n);
        }
        body
    }

    /// Stream one completion. Retries transient failures that happen before
    /// any output was produced.
    pub async fn complete(
        &self,
        messages: &[ChatMessage],
        tools: &[ToolSpec],
        cancel: &CancellationToken,
        max_tokens: Option<u32>,
        mut on_delta: impl FnMut(StreamDelta) + Send,
    ) -> AppResult<Completion> {
        let chatgpt = super::chatgpt::is_chatgpt_url(&self.base_url);
        let agy = super::antigravity::is_antigravity_url(&self.base_url);
        let claude = super::anthropic::is_anthropic_url(&self.base_url);
        let body = if chatgpt || agy {
            Value::Null
        } else if claude {
            super::anthropic::body(&self.model, messages, tools, max_tokens)
        } else {
            self.body(messages, tools, max_tokens)
        };
        let mut attempt = 0;
        let mut limited = 0;
        loop {
            // Pace requests under a learned per-minute limit instead of
            // hitting 429 again.
            let pace = rate::wait_before(&self.base_url);
            if !pace.is_zero() {
                on_delta(StreamDelta::Waiting(pace.as_secs().max(1)));
                tokio::select! {
                    _ = cancel.cancelled() => return Err(AppError::Cancelled),
                    _ = tokio::time::sleep(pace) => {}
                }
            }
            rate::record(&self.base_url);
            let mut produced = false;
            let mut show = |d| {
                produced = true;
                on_delta(d)
            };
            let res = if chatgpt {
                super::chatgpt::complete(&self.model, messages, tools, cancel, &mut show).await
            } else if agy {
                super::antigravity::complete(&self.model, messages, tools, cancel, &mut show).await
            } else if claude {
                let key = self.api_key.as_deref();
                super::anthropic::stream_once(
                    &self.client,
                    key,
                    &self.model,
                    &body,
                    cancel,
                    &mut show,
                )
                .await
            } else {
                self.stream_once(&body, cancel, &mut show).await
            };
            match res {
                Err(AppError::RateLimited(secs))
                    if !produced && limited < 3 && !cancel.is_cancelled() =>
                {
                    limited += 1;
                    rate::learn(&self.base_url);
                    tracing::warn!(secs, limited, "provider rate limit, waiting");
                    on_delta(StreamDelta::Waiting(secs));
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(AppError::Cancelled),
                        _ = tokio::time::sleep(Duration::from_secs(secs)) => {}
                    }
                }
                Err(e) if !produced && attempt < 2 && retryable(&e) && !cancel.is_cancelled() => {
                    attempt += 1;
                    let wait = Duration::from_millis(if attempt == 1 { 900 } else { 2800 });
                    tracing::warn!(attempt, "LLM request failed, retrying: {e}");
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(AppError::Cancelled),
                        _ = tokio::time::sleep(wait) => {}
                    }
                }
                other => return other,
            }
        }
    }

    async fn stream_once(
        &self,
        body: &Value,
        cancel: &CancellationToken,
        on_delta: &mut (dyn FnMut(StreamDelta) + Send),
    ) -> AppResult<Completion> {
        let started = Instant::now();
        let mut req = self
            .client
            .post(format!("{}/chat/completions", self.base_url))
            .json(body);
        if let Some(key) = self.cancellable_bearer(cancel).await? {
            req = req.bearer_auth(key);
        }
        let resp = tokio::select! {
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
            r = tokio::time::timeout(FIRST_BYTE_TIMEOUT, req.send()) => r
                .map_err(|_| AppError::Timeout("Провайдер не ответил за 60 секунд".into()))??,
        };
        let status = resp.status();
        if status.as_u16() == 429 {
            let retry_after = retry_after_secs(resp.headers());
            // A daily cap of Jarvis Cloud is not worth waiting for.
            if self.is_cloud() {
                if let Some(error) = cloud_limit_body(resp.text(), retry_after, cancel).await? {
                    return Err(error);
                }
            }
            let secs = retry_after.unwrap_or(20);
            return Err(AppError::RateLimited(secs.clamp(1, 120)));
        }
        if !status.is_success() {
            // The error body is only for the message: read at most 64 KB and
            // never wait on it longer than 15 seconds or past a cancel.
            let mut resp = resp;
            let mut body = Vec::new();
            let read = async {
                while body.len() < 64 * 1024 {
                    match resp.chunk().await {
                        Ok(Some(c)) => body.extend_from_slice(&c),
                        _ => break,
                    }
                }
            };
            tokio::select! {
                _ = cancel.cancelled() => return Err(AppError::Cancelled),
                _ = tokio::time::timeout(Duration::from_secs(15), read) => {}
            }
            let body = String::from_utf8_lossy(&body);
            if self.is_cloud() {
                if let Some(error) = crate::cloud::refusal(&body) {
                    if matches!(error, AppError::CloudPaid(_)) {
                        crate::cloud::note_plan(false);
                    }
                    return Err(error);
                }
                if let Some((error, device_token_rejected)) = cloud_chat_auth_error(status, &body) {
                    if device_token_rejected {
                        crate::cloud::forget_token();
                    }
                    return Err(error);
                }
            }
            return Err(error_from_response(status, &body, &self.model));
        }

        let mut stream = resp.bytes_stream().eventsource();
        let mut text = String::new();
        let mut calls: Vec<PartialCall> = Vec::new();
        let mut usage = None;
        let mut finish_reason = None;
        let mut first_token_ms = None;
        let mut think = ThinkFilter::default();
        let mut done = false;

        loop {
            let next = tokio::select! {
                _ = cancel.cancelled() => return Err(AppError::Cancelled),
                n = tokio::time::timeout(IDLE_TIMEOUT, stream.next()) => n,
            };
            let ev = match next {
                Err(_) => return Err(AppError::Timeout("Поток ответа модели прервался".into())),
                Ok(None) => break,
                Ok(Some(Err(e))) => {
                    return Err(AppError::Network(format!("Ошибка потока ответа: {e}")))
                }
                Ok(Some(Ok(ev))) => ev,
            };
            if ev.data.trim() == "[DONE]" {
                done = true;
                break;
            }
            let Ok(chunk) = serde_json::from_str::<Value>(&ev.data) else {
                continue;
            };
            if let Some(err) = chunk.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("неизвестная ошибка");
                return Err(AppError::Provider(format!(
                    "Ошибка модели: {}",
                    msg.chars().take(300).collect::<String>()
                )));
            }
            if let Some(u) = chunk.get("usage").filter(|u| !u.is_null()) {
                usage = Some(Usage {
                    prompt_tokens: u.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0),
                    completion_tokens: u
                        .get("completion_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    cached_tokens: u
                        .get("prompt_cache_hit_tokens")
                        .or_else(|| u.pointer("/prompt_tokens_details/cached_tokens"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                });
            }
            let Some(choice) = chunk.pointer("/choices/0") else {
                continue;
            };
            if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
                finish_reason = Some(fr.to_string());
            }
            let Some(delta) = choice.get("delta") else {
                continue;
            };

            if let Some(t) = delta.get("content").and_then(Value::as_str) {
                let visible = think.feed(t, text.is_empty());
                if !visible.is_empty() {
                    first_token_ms.get_or_insert(started.elapsed().as_millis() as u64);
                    text.push_str(&visible);
                    on_delta(StreamDelta::Text(visible));
                }
            }
            if delta
                .get("reasoning_content")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                first_token_ms.get_or_insert(started.elapsed().as_millis() as u64);
            }
            if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
                first_token_ms.get_or_insert(started.elapsed().as_millis() as u64);
                for tc in tcs {
                    let index = tc
                        .get("index")
                        .and_then(Value::as_u64)
                        .map(|i| i as usize)
                        .unwrap_or(calls.len());
                    // The index comes from the server: never let it size memory.
                    if index >= MAX_TOOL_CALLS {
                        return Err(AppError::Provider(format!("Модель прислала вызов инструмента с номером {index}, это больше допустимого")));
                    }
                    if calls.len() <= index {
                        calls.resize_with(index + 1, PartialCall::default);
                    }
                    let slot = &mut calls[index];
                    if let Some(id) = tc
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        if slot.id.is_empty() {
                            slot.id = id.to_string();
                        }
                    }
                    if let Some(extra) = tc.get("extra_content").filter(|v| v.is_object()) {
                        if extra.to_string().len() > MAX_TOOL_ARGS {
                            return Err(AppError::Provider(
                                "Служебные данные вызова инструмента слишком длинные".into(),
                            ));
                        }
                        slot.extra = Some(extra.clone());
                    }
                    if let Some(f) = tc.get("function") {
                        if let Some(name) = f
                            .get("name")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                        {
                            if slot.name.is_empty() {
                                slot.name = name.to_string();
                                on_delta(StreamDelta::ToolCallStarted {
                                    index,
                                    name: slot.name.clone(),
                                });
                            }
                        }
                        match f.get("arguments") {
                            Some(Value::String(a)) if slot.args.len() + a.len() > MAX_TOOL_ARGS => {
                                return Err(AppError::Provider(
                                    "Аргументы вызова инструмента слишком длинные".into(),
                                ));
                            }
                            Some(Value::String(a)) => slot.args.push_str(a),
                            // Some servers send already-parsed arguments.
                            Some(v @ Value::Object(_)) => slot.args = v.to_string(),
                            _ => {}
                        }
                    }
                }
            }
        }

        // A stream that stops without `[DONE]` or a finish reason was cut off:
        // its tool calls may be incomplete and must not run. Calls cut by the
        // token limit are incomplete too.
        let cut = !done && finish_reason.is_none();
        if !calls.is_empty() && (cut || finish_reason.as_deref() == Some("length")) {
            return Err(AppError::Network(
                "Ответ модели оборвался посреди вызова инструмента".into(),
            ));
        }

        let tail = think.finish();
        if !tail.is_empty() {
            text.push_str(&tail);
            on_delta(StreamDelta::Text(tail));
        }

        let tool_calls: Vec<ToolCall> = calls
            .into_iter()
            .enumerate()
            .filter(|(_, c)| !c.name.is_empty())
            .map(|(i, c)| ToolCall {
                id: if c.id.is_empty() {
                    format!("call_{i}_{}", uuid::Uuid::new_v4().simple())
                } else {
                    c.id
                },
                name: c.name,
                arguments: if c.args.trim().is_empty() {
                    "{}".into()
                } else {
                    c.args
                },
                extra: c.extra,
            })
            .collect();

        if let Some(u) = &usage {
            let hit_pct = (u.prompt_tokens > 0)
                .then(|| u.cached_tokens * 100)
                .and_then(|cached| cached.checked_div(u.prompt_tokens))
                .unwrap_or(0);
            tracing::info!(
                model = %self.model,
                prompt = u.prompt_tokens,
                cached = u.cached_tokens,
                hit_pct,
                completion = u.completion_tokens,
                first_token_ms,
                ms = started.elapsed().as_millis() as u64,
                tools = tool_calls.len(),
                "llm usage"
            );
        } else {
            tracing::debug!(
                model = %self.model,
                ms = started.elapsed().as_millis() as u64,
                first_token_ms,
                tools = tool_calls.len(),
                "completion finished"
            );
        }

        Ok(Completion {
            message: ChatMessage {
                role: Role::Assistant,
                parts: if text.is_empty() {
                    Vec::new()
                } else {
                    vec![Part::Text { text }]
                },
                tool_calls,
                tool_call_id: None,
            },
            usage,
            finish_reason,
            first_token_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cloud_429_body_does_not_hold_up_cancellation() {
        let cancel = CancellationToken::new();
        let (started, reading) = tokio::sync::oneshot::channel();
        let body = async {
            let _ = started.send(());
            std::future::pending().await
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(1), async {
            tokio::join!(cloud_limit_body(body, None, &cancel), async {
                reading.await.unwrap();
                cancel.cancel();
            })
        })
        .await
        .expect("cancel must not wait for the error body");
        assert!(matches!(result, Err(AppError::Cancelled)));
    }

    #[tokio::test]
    async fn cloud_daily_limit_is_not_a_retryable_provider_failure() {
        let cancel = CancellationToken::new();
        let body = r#"{"error":{"code":"jarvis_limit","message":"Лимит временно исчерпан"}}"#;
        let result = cloud_limit_body(std::future::ready(Ok(body.into())), Some(3600), &cancel)
            .await
            .unwrap();
        assert!(matches!(
            &result,
            Some(AppError::CloudLimit { message, retry_after_secs: Some(3600) }) if message == "Лимит временно исчерпан"
        ));
        let err = result.unwrap();
        assert_eq!(err.code(), "jarvis_limit");
        assert_eq!(err.retry_after_secs(), Some(3600));
        assert!(!retryable(&err));
        assert!(
            cloud_limit_body(std::future::ready(Ok(String::new())), Some(3600), &cancel)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn retry_after_header_parses_daily_values_without_clamping() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(reqwest::header::RETRY_AFTER, "3600".parse().unwrap());
        assert_eq!(retry_after_secs(&headers), Some(3600));

        headers.insert(reqwest::header::RETRY_AFTER, " 86400 ".parse().unwrap());
        assert_eq!(retry_after_secs(&headers), Some(86400));

        headers.insert(reqwest::header::RETRY_AFTER, "invalid".parse().unwrap());
        assert_eq!(retry_after_secs(&headers), None);
    }

    #[test]
    fn deepseek_disables_default_high_thinking_without_affecting_other_providers() {
        let client = OpenAiCompatible::new(
            "https://api.deepseek.com/v1".into(),
            None,
            "deepseek-flash".into(),
            false,
            0.3,
        );
        let messages = [ChatMessage::text(Role::User, "Привет")];
        assert_eq!(
            client.body(&messages, &[], None)["thinking"]["type"],
            "disabled"
        );
        let other = OpenAiCompatible::new(
            "https://example.com/v1".into(),
            None,
            "deepseek-flash".into(),
            false,
            0.3,
        );
        assert!(other.body(&messages, &[], None).get("thinking").is_none());
    }

    #[test]
    fn local_qwen_disables_reasoning_without_affecting_remote_qwen() {
        let messages = [ChatMessage::text(Role::User, "Привет")];
        let local = OpenAiCompatible::new(
            "http://localhost:11434/v1".into(),
            None,
            "qwen3.5:2b".into(),
            false,
            0.3,
        );
        assert_eq!(local.body(&messages, &[], None)["reasoning_effort"], "none");
        let remote = OpenAiCompatible::new(
            "https://example.com/v1".into(),
            None,
            "qwen3.5:2b".into(),
            false,
            0.3,
        );
        assert!(remote
            .body(&messages, &[], None)
            .get("reasoning_effort")
            .is_none());
    }

    #[test]
    fn local_models_that_think_by_default_answer_at_once() {
        let messages = [ChatMessage::text(Role::User, "Привет")];
        for model in [
            "lfm3:1.7b-q4_K_M",
            "gemma4:e2b",
            "jarvis-gemma:latest",
            "hf.co/unsloth/gemma-4-E2B-it-GGUF:Q4_K_M",
        ] {
            let local = OpenAiCompatible::new(
                "http://localhost:11434/v1".into(),
                None,
                model.into(),
                false,
                0.3,
            );
            assert_eq!(
                local.body(&messages, &[], None)["reasoning_effort"],
                "none",
                "{model}"
            );
        }
    }

    #[test]
    fn jarvis_offline_models_stay_warm_only_on_ollama() {
        let messages = [ChatMessage::text(Role::User, "Привет")];
        let managed = OpenAiCompatible::new(
            "http://localhost:11434/v1".into(),
            None,
            "jarvis-qwen3.5:2b".into(),
            false,
            0.3,
        );
        assert_eq!(managed.body(&messages, &[], None)["keep_alive"], "15m");
        let manual = OpenAiCompatible::new(
            "http://localhost:11434/v1".into(),
            None,
            "qwen3.5:2b".into(),
            false,
            0.3,
        );
        assert!(manual
            .body(&messages, &[], None)
            .get("keep_alive")
            .is_none());
        let lmstudio = OpenAiCompatible::new(
            "http://localhost:1234/v1".into(),
            None,
            "jarvis-qwen3.5:2b".into(),
            false,
            0.3,
        );
        assert!(lmstudio
            .body(&messages, &[], None)
            .get("keep_alive")
            .is_none());
    }

    #[tokio::test]
    async fn web_api_never_sends_credentials_to_other_origins() {
        let client = OpenAiCompatible::new(
            "https://example.com/v1".into(),
            Some("must-not-send".into()),
            "m".into(),
            false,
            0.3,
        );
        let result = client
            .deepseek_tool("search", json!({"query":"test"}), &CancellationToken::new())
            .await;
        assert!(matches!(result, Err(AppError::Unsupported(_))));
    }

    /// 2026-12-31: one empty answer in the history, and Ollama refused every
    /// request after it («invalid message content type: <nil>»).
    #[test]
    fn a_blank_answer_in_the_history_is_not_sent() {
        let blank = ChatMessage {
            role: Role::Assistant,
            parts: vec![],
            tool_calls: vec![],
            tool_call_id: None,
        };
        let messages = [
            ChatMessage::text(Role::User, "Нарисуй круг"),
            blank,
            ChatMessage::text(Role::Assistant, " \n"),
            ChatMessage::text(Role::User, "Привет"),
        ];
        let local = OpenAiCompatible::new(
            "http://localhost:11434/v1".into(),
            None,
            "jarvis-gemma:latest".into(),
            false,
            0.3,
        );
        let body = local.body(&messages, &[], None);
        let sent = body["messages"].as_array().unwrap();
        assert_eq!(sent.len(), 2);
        assert!(sent.iter().all(|m| m["content"].is_string()));
    }

    #[test]
    fn assistant_with_tool_calls_wire_format() {
        let m = ChatMessage {
            role: Role::Assistant,
            parts: vec![],
            tool_calls: vec![ToolCall {
                id: "c1".into(),
                name: "system_volume".into(),
                arguments: "{\"percent\":30}".into(),
                extra: None,
            }],
            tool_call_id: None,
        };
        let w = wire_message(&m);
        assert!(w["content"].is_null());
        assert_eq!(w["tool_calls"][0]["function"]["name"], "system_volume");
        assert_eq!(w["tool_calls"][0]["type"], "function");
    }

    #[test]
    fn user_with_image_uses_content_array() {
        let m = ChatMessage {
            role: Role::User,
            parts: vec![
                Part::Text {
                    text: "что тут?".into(),
                },
                Part::Image {
                    data_url: "data:image/jpeg;base64,AA".into(),
                },
            ],
            tool_calls: vec![],
            tool_call_id: None,
        };
        let w = wire_message(&m);
        assert_eq!(w["content"][1]["type"], "image_url");
    }

    /// Serve one scripted SSE response on a local port and return the base URL
    /// plus a handle yielding the raw request the client sent.
    async fn mock_sse(chunks: Vec<String>) -> (String, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            // Read headers + body (Content-Length).
            loop {
                let n = sock.read(&mut tmp).await.unwrap();
                buf.extend_from_slice(&tmp[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(pos) = text.find("\r\n\r\n") {
                    let len = text[..pos]
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if buf.len() >= pos + 4 + len {
                        break;
                    }
                }
            }
            let mut resp = String::from(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n",
            );
            for c in chunks {
                resp.push_str(&format!("data: {c}\n\n"));
            }
            resp.push_str("data: [DONE]\n\n");
            sock.write_all(resp.as_bytes()).await.unwrap();
            sock.shutdown().await.unwrap();
            String::from_utf8_lossy(&buf).to_string()
        });
        (format!("http://{addr}"), handle)
    }

    #[tokio::test]
    async fn streams_fragmented_parallel_tool_calls() {
        let chunks = vec![
            r#"{"choices":[{"delta":{"content":"Сейчас "},"index":0}]}"#.to_string(),
            r#"{"choices":[{"delta":{"content":"сделаю."},"index":0}]}"#.to_string(),
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"system_volume","arguments":""}}]},"index":0}]}"#.to_string(),
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"","function":{"arguments":"{\"action\":\"set\","}}]},"index":0}]}"#.to_string(),
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"call_b","function":{"name":"app_launch","arguments":"{\"query\":"}}]},"index":0}]}"#.to_string(),
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"","function":{"arguments":"\"percent\":30}"}}]},"index":0}]}"#.to_string(),
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"","function":{"arguments":"\"VS Code\"}"}}]},"finish_reason":"tool_calls","index":0}]}"#.to_string(),
            r#"{"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":40}}"#.to_string(),
        ];
        let (base, server) = mock_sse(chunks).await;
        let client = OpenAiCompatible::new(
            base,
            Some("test-key".into()),
            "qwen3.8-flash".into(),
            true,
            0.3,
        );
        let cancel = CancellationToken::new();
        let mut deltas = String::new();
        let tools = vec![ToolSpec {
            name: "system_volume".into(),
            description: "d".into(),
            parameters: json!({"type":"object"}),
        }];
        let c = client
            .complete(
                &[ChatMessage::text(
                    Role::User,
                    "громкость 30 и открой vs code",
                )],
                &tools,
                &cancel,
                None,
                |d| {
                    if let StreamDelta::Text(t) = d {
                        deltas.push_str(&t)
                    }
                },
            )
            .await
            .unwrap();
        assert_eq!(deltas, "Сейчас сделаю.");
        assert_eq!(c.message.tool_calls.len(), 2);
        assert_eq!(c.message.tool_calls[0].id, "call_a");
        assert_eq!(c.message.tool_calls[0].name, "system_volume");
        let args: Value = serde_json::from_str(&c.message.tool_calls[0].arguments).unwrap();
        assert_eq!(args["percent"], 30);
        assert_eq!(c.message.tool_calls[1].name, "app_launch");
        assert_eq!(c.usage.unwrap().completion_tokens, 40);
        assert_eq!(c.finish_reason.as_deref(), Some("tool_calls"));

        let request = server.await.unwrap();
        assert!(
            request.contains("authorization: Bearer test-key")
                || request.contains("Authorization: Bearer test-key")
        );
        assert!(request.contains("\"enable_thinking\":false"));
        assert!(request.contains("\"parallel_tool_calls\":true"));
    }

    #[tokio::test]
    async fn cancellation_stops_waiting() {
        // A server that accepts but never answers.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _keep = tokio::spawn(async move {
            let (_s, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(30)).await;
        });
        let client = OpenAiCompatible::new(format!("http://{addr}"), None, "m".into(), false, 0.3);
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            c2.cancel();
        });
        let started = Instant::now();
        let r = client
            .complete(
                &[ChatMessage::text(Role::User, "x")],
                &[],
                &cancel,
                None,
                |_| {},
            )
            .await;
        assert!(matches!(r, Err(AppError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn think_filter_strips_blocks_and_leading_blank_lines() {
        let mut f = ThinkFilter::default();
        let mut out = String::new();
        for (i, c) in [
            "

",
            "<thi",
            "nk>plan the",
            " call</thi",
            "nk>
Готов",
            "о",
        ]
        .iter()
        .enumerate()
        {
            out += &f.feed(c, out.is_empty() && i < 10);
        }
        out += &f.finish();
        assert_eq!(out, "Готово");
        let mut f = ThinkFilter::default();
        assert_eq!(f.feed("a < b", false), "a < b");
        let mut f = ThinkFilter::default();
        assert_eq!(f.feed("Готово</think>", false), "Готово");
        let mut f = ThinkFilter::default();
        assert_eq!(f.feed("<think>hidden plan</think>Готово", true), "Готово");
        let mut f = ThinkFilter::default();
        assert_eq!(
            f.feed("Сначала<think>hidden</think> потом", false),
            "Сначала потом"
        );
        let mut f = ThinkFilter::default();
        assert_eq!(f.feed("Го</thi", false), "Го");
        assert_eq!(f.feed("nk>тово", false), "тово");
    }

    #[test]
    fn learns_rate_limit_and_paces() {
        let key = "test://rate";
        rate::reset(key);
        for _ in 0..5 {
            assert!(rate::wait_before(key).is_zero());
            rate::record(key);
        }
        // The 5th request was rejected with 429: the limit becomes 4/min.
        rate::learn(key);
        let wait = rate::wait_before(key);
        assert!(
            wait > Duration::from_secs(55) && wait <= Duration::from_secs(60),
            "{wait:?}"
        );
        rate::reset(key);
    }

    #[test]
    fn cloud_chat_refreshes_only_explicit_device_token_refusals() {
        let (error, refresh) = cloud_chat_auth_error(
            reqwest::StatusCode::UNAUTHORIZED,
            r#"{"error":{"code":"jarvis_token"}}"#,
        )
        .unwrap();
        assert!(refresh);
        assert!(retryable(&error));

        let store = crate::store::Store::in_memory().unwrap();
        let mut settings = crate::store::settings::Settings::default();
        settings.provider.preset = "jarvis-cloud".into();
        settings.provider.fallbacks = vec![crate::store::settings::FallbackModel {
            preset: "ollama".into(),
            model: "local-backup".into(),
        }];
        let active = crate::ai::client_from_settings(&settings, &store).unwrap();
        let backups = crate::ai::fallback_clients(&settings, &store, &active);
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].1.model, "local-backup");

        for (status, body) in [
            (
                reqwest::StatusCode::UNAUTHORIZED,
                r#"{"error":{"code":"jarvis_error","message":"Модель ответила ошибкой 401."}}"#,
            ),
            (
                reqwest::StatusCode::FORBIDDEN,
                r#"{"error":{"code":"jarvis_error"}}"#,
            ),
            (reqwest::StatusCode::UNAUTHORIZED, ""),
        ] {
            let (error, refresh) = cloud_chat_auth_error(status, body).unwrap();
            assert!(!refresh);
            assert!(!retryable(&error));
            assert!(crate::ai::can_fallback(&settings, &active, &error));
            assert!(error.to_string().contains("запрос не прошёл авторизацию"));
        }
        assert!(cloud_chat_auth_error(reqwest::StatusCode::BAD_REQUEST, "").is_none());
    }

    #[test]
    fn errors_are_user_readable_and_keyless() {
        let e = error_from_response(
            reqwest::StatusCode::UNAUTHORIZED,
            "{\"error\":{\"message\":\"Incorrect API key sk-123\"}}",
            "m",
        );
        assert!(!e.to_string().contains("sk-123"));
        let e = error_from_response(
            reqwest::StatusCode::NOT_FOUND,
            "{\"error\":{\"message\":\"model not found\"}}",
            "qwen-x",
        );
        assert!(e.to_string().contains("qwen-x"));
        let e = error_from_response(
            reqwest::StatusCode::BAD_REQUEST,
            "{\"error\":{\"message\":\"Model deepseek-chat does not support image_url content\"}}",
            "deepseek-chat",
        );
        assert!(matches!(e, AppError::Unsupported(_)));
        assert!(e.to_string().contains("Модель для изображений"));
    }

    #[test]
    fn gemini_wire_schema_keeps_registered_required_properties() {
        fn required_paths(schema: &Value, path: &str) -> Vec<String> {
            let mut paths = Vec::new();
            if let Some(required) = schema["required"].as_array() {
                for name in required.iter().map(|name| name.as_str().unwrap()) {
                    assert!(
                        schema["properties"].get(name).is_some(),
                        "{path}: missing {name}"
                    );
                    paths.push(format!("{path}.{name}"));
                }
            }
            if let Some(properties) = schema["properties"].as_object() {
                for (name, child) in properties {
                    paths.extend(required_paths(child, &format!("{path}.{name}")));
                }
            }
            if let Some(child) = schema.get("items") {
                paths.extend(required_paths(child, &format!("{path}[]")));
            }
            paths
        }
        let specs = crate::tools::builtin_specs();
        let client = OpenAiCompatible::new(
            super::super::gemini::OPENAI_BASE.into(),
            None,
            "gemini-3.1-flash-lite".into(),
            false,
            0.3,
        );
        let body = client.body(&[], &specs, None);
        for (spec, wired) in specs.iter().zip(body["tools"].as_array().unwrap()) {
            assert_eq!(
                required_paths(&spec.parameters, &spec.name),
                required_paths(&wired["function"]["parameters"], &spec.name)
            );
        }
        assert!(body["tools"].as_array().unwrap().iter().any(|wire| {
            wire["function"]["name"] == "explain_card"
                && wire["function"]["parameters"]["properties"]["title"]["type"] == "string"
        }));
    }

    #[test]
    fn tool_wire_json_strips_schema_noise_and_keeps_core_fields() {
        let specs = vec![ToolSpec {
            name: "sample".into(),
            description: "  Line one\n   line two  ".into(),
            parameters: json!({
                "$schema": "http://json-schema.org/draft-07/schema#",
                "title": "SampleArgs",
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "action": { "type": "string", "enum": ["a", "b"], "title": "Action", "description": "Pick a or b" },
                    "count": { "type": "integer", "minimum": 1, "maximum": 10, "default": 5, "description": "How many items" },
                    "label": { "type": "string", "maxLength": 40, "description": "Short label" }
                },
                "required": []
            }),
        }];
        let wired = tool_wire_json(&specs);
        let f = &wired[0]["function"];
        assert_eq!(f["description"], "Line one line two");
        let p = &f["parameters"];
        assert!(p.get("additionalProperties").is_none());
        assert!(p.get("$schema").is_none());
        assert!(p.get("title").is_none());
        assert!(p.get("required").is_none());
        assert_eq!(p["properties"]["action"]["enum"], json!(["a", "b"]));
        assert!(p["properties"]["action"].get("title").is_none());
        assert!(p["properties"]["action"].get("description").is_none());
        assert!(p["properties"]["count"].get("minimum").is_none());
        assert!(p["properties"]["count"].get("maximum").is_none());
        assert!(p["properties"]["count"].get("default").is_none());
        assert_eq!(p["properties"]["count"]["description"], "How many items");
        assert!(p["properties"]["label"].get("maxLength").is_none());
        assert_eq!(p["properties"]["label"]["description"], "Short label");

        let blocks_desc = "1-4 blocks: ".to_string() + &"a".repeat(250);
        let explain = vec![ToolSpec {
            name: "explain_card".into(),
            description: "Show card".into(),
            parameters: json!({ "type": "object", "properties": { "blocks": { "type": "array", "description": blocks_desc } } }),
        }];
        let wired_explain = tool_wire_json(&explain);
        let got_blocks = wired_explain[0]["function"]["parameters"]["properties"]["blocks"]
            ["description"]
            .as_str()
            .unwrap();
        assert!(got_blocks.len() > 200);
        assert!(!got_blocks.ends_with('…'));
    }
}

/// Client-side pacing per endpoint. After a 429, the number of requests sent
/// in the last minute becomes the learned limit, and later requests wait for
/// a free slot instead of failing.
mod rate {
    use std::collections::{HashMap, VecDeque};
    use std::sync::LazyLock;
    use std::time::{Duration, Instant};

    use parking_lot::Mutex;

    const WINDOW: Duration = Duration::from_secs(60);

    #[derive(Default)]
    struct Gate {
        recent: VecDeque<Instant>,
        limit: Option<usize>,
    }

    static GATES: LazyLock<Mutex<HashMap<String, Gate>>> = LazyLock::new(Default::default);

    fn purge(g: &mut Gate, now: Instant) {
        while g
            .recent
            .front()
            .is_some_and(|t| now.duration_since(*t) >= WINDOW)
        {
            g.recent.pop_front();
        }
    }

    pub fn wait_before(key: &str) -> Duration {
        let now = Instant::now();
        let mut gates = GATES.lock();
        let g = gates.entry(key.to_string()).or_default();
        purge(g, now);
        match (g.limit, g.recent.front()) {
            (Some(limit), Some(oldest)) if g.recent.len() >= limit => {
                (*oldest + WINDOW).saturating_duration_since(now)
            }
            _ => Duration::ZERO,
        }
    }

    pub fn record(key: &str) {
        GATES
            .lock()
            .entry(key.to_string())
            .or_default()
            .recent
            .push_back(Instant::now());
    }

    pub fn learn(key: &str) {
        let now = Instant::now();
        let mut gates = GATES.lock();
        let g = gates.entry(key.to_string()).or_default();
        purge(g, now);
        // The rejected request is in `recent`; the server allowed one fewer.
        let allowed = g.recent.len().saturating_sub(1).max(1);
        g.limit = Some(g.limit.map_or(allowed, |l| l.min(allowed)));
        tracing::info!(limit = g.limit, "learned provider request limit per minute");
    }

    #[cfg(test)]
    pub fn reset(key: &str) {
        GATES.lock().remove(key);
    }
}
