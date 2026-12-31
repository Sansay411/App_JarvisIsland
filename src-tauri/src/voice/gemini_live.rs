//! Gemini Live: a live speech-to-speech call with JARVIS over one WebSocket
//! (the user's own AI Studio key, `ai::gemini`). Microphone audio goes in as
//! 16 kHz PCM, JARVIS's voice comes back as 24 kHz PCM (the playback rate),
//! Gemini's own voice activity detection decides when the user stopped and
//! when they cut in, and both sides are transcribed for the chat history.
//!
//! Quick actions are Gemini function calls through the same tool registry and
//! permission checks as the text agent (`Agent::run_tool_external`); anything
//! bigger goes to the main agent (`delegate_to_agent`, non-blocking: JARVIS
//! keeps talking while it works, the result is told when it comes).
//!
//! Calls outlive Google's session limits: the server hands out resumption
//! handles and a `goAway` before closing; the call reconnects with the last
//! handle and keeps the open microphone. A minute of silence ends the call.
//! Protocol checked live on 2026-11-30 (gemini-3.8-live and
//! gemini-3.1-flash-live-preview): JSON comes in binary frames, the key
//! goes in the `x-goog-api-key` header (never in the URL, never logged).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use futures_util::{Sink, SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{Emitter, Manager};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use super::audio::{AudioIo, MicChunk};
use super::{
    conditioner, models, vad, LevelEvent, TranscriptEvent, VoiceManager, VoiceState, EVT_LEVEL,
    EVT_TRANSCRIPT,
};
use crate::agent::Agent;
use crate::ai::types::ToolSpec;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub const ENGINE: &str = "gemini-live";
pub const DEFAULT_MODEL: &str = "gemini-4-live";
/// Tried when the chosen model is refused at setup.
pub const FALLBACK_MODEL: &str = "gemini-3.1-flash-live-preview";
pub const MODELS: &[(&str, &str)] = &[
    ("gemini-4-live", "Gemini 4 Live"),
    (
        "gemini-3.8-live",
        "Gemini 3.8 Live — умнее, первый звук ≈0,6 с",
    ),
    (
        "gemini-3.1-flash-live-preview",
        "Gemini 3.1 Flash Live — быстрее и дешевле",
    ),
    (
        "gemini-2.5-flash-native-audio-latest",
        "Gemini 2.5 Native Audio — прошлое поколение",
    ),
];
const URL: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
/// The call ends after this long with nobody speaking.
const IDLE_END: Duration = Duration::from_secs(60);
const MAX_RECONNECTS: u32 = 6;
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
const DELEGATE: &str = "delegate_to_agent";
pub const EVT_USAGE: &str = "voice:gemini-usage";
/// Half a second before the detector is sure: at 0.25 s a quiet «Покажи, где
/// кнопка» arrived as «кнопка».
const PRE_ROLL_CHUNKS: usize = 16;
const TAIL_CHUNKS: usize = 20;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Usage {
    pub prompt_token_count: u64,
    pub response_token_count: u64,
    pub thoughts_token_count: u64,
    pub total_token_count: u64,
    pub prompt_tokens_details: Vec<ModalityTokens>,
    pub response_tokens_details: Vec<ModalityTokens>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModalityTokens {
    pub modality: String,
    #[serde(default)]
    pub token_count: u64,
}

#[derive(Default)]
struct AudioGate {
    prefix: VecDeque<Vec<i16>>,
    tail: usize,
}

#[derive(Debug, PartialEq)]
enum MicAction {
    Wait,
    Audio(Vec<i16>),
    End,
}

impl AudioGate {
    fn push(&mut self, speech: bool, pcm: Vec<i16>) -> MicAction {
        if pcm.iter().all(|&sample| sample == 0) {
            return if self.tail > 0 {
                self.tail -= 1;
                if self.tail == 0 {
                    MicAction::End
                } else {
                    MicAction::Wait
                }
            } else {
                MicAction::Wait
            };
        }
        if speech {
            self.tail = TAIL_CHUNKS;
            let mut audio: Vec<_> = self.prefix.drain(..).flatten().collect();
            if audio.is_empty() {
                return MicAction::Audio(pcm);
            }
            audio.extend(pcm);
            return MicAction::Audio(audio);
        }
        if self.tail > 0 {
            self.tail -= 1;
            if self.tail > 0 {
                return MicAction::Audio(pcm);
            }
            self.prefix.push_back(pcm);
            return MicAction::End;
        }
        if self.prefix.len() == PRE_ROLL_CHUNKS {
            self.prefix.pop_front();
        }
        self.prefix.push_back(pcm);
        MicAction::Wait
    }
}

enum SpeechDetector {
    Silero(sherpa_onnx::VoiceActivityDetector, vad::Lift),
    Level,
}

impl SpeechDetector {
    fn new() -> Self {
        if let Some(asset) = models::asset("silero-vad").filter(|asset| asset.installed()) {
            match vad::silero_detector(&asset.path(), 0.16) {
                Ok(detector) => return Self::Silero(detector, vad::Lift::new()),
                Err(e) => tracing::warn!("Gemini Live: Silero unavailable: {e}"),
            }
        }
        Self::Level
    }

    /// `None` without the detector.
    fn silero(&mut self, vad: &[f32]) -> Option<bool> {
        let Self::Silero(detector, lift) = self else {
            return None;
        };
        detector.accept_waveform(&lift.apply(vad));
        while detector.front().is_some() {
            detector.pop();
        }
        Some(detector.detected())
    }

    /// JARVIS is heard in the room: only what is loud by itself counts.
    fn over_echo(&mut self, echo: bool) {
        if let Self::Silero(_, lift) = self {
            lift.on = !echo;
        }
    }

    #[cfg(test)]
    fn heard(&mut self, vad: &[f32]) -> bool {
        self.silero(vad).expect("silero-vad is installed")
    }

    fn speech(&mut self, chunk: &MicChunk) -> bool {
        match self.silero(&chunk.vad) {
            Some(heard) => heard,
            None => {
                chunk.raw_db > chunk.raw_floor_db + 9.0
                    && chunk.vad.iter().any(|&sample| sample != 0.0)
            }
        }
    }
}

/// Quick tools the live model calls itself; everything else is delegated.
const LIVE_TOOLS: &[&str] = &[
    "system_volume",
    "app_volume",
    "display_brightness",
    "media_control",
    "app_launch",
    "window_action",
    "open_target",
    "browser_switch_tab",
    "weather",
    "reminder_create",
    "memory_save",
    "brain_search",
];

/// What the server said, in the order it said it.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    SetupComplete,
    /// PCM16 mono at 24 kHz.
    Audio(Vec<i16>),
    InputText(String),
    OutputText(String),
    /// The user cut in: drop what is queued for playback.
    Interrupted,
    TurnComplete,
    ToolCalls(Vec<(String, String, Value)>),
    ToolCancelled(Vec<String>),
    Resumable(String),
    GoAway,
    Usage(Usage),
    Error(String),
}

/// Gemini function declarations for `specs` (only the live set) plus the
/// hand-over to the main agent.
pub fn declarations(specs: &[ToolSpec], brain_on: bool) -> Vec<Value> {
    let mut out: Vec<Value> = specs
        .iter()
        .filter(|t| LIVE_TOOLS.contains(&t.name.as_str()))
        .filter(|t| brain_on || !t.name.starts_with("brain_"))
        .map(|t| json!({ "name": t.name, "description": t.description, "parametersJsonSchema": crate::ai::gemini::sanitize_tool_schema(&t.parameters) }))
        .collect();
    out.push(json!({
        "name": DELEGATE,
        "description": "Hand a task to JARVIS's main agent: anything with several steps, the screen, files, browser pages, coding, the calendar, operating apps with the second cursor, news and fresh facts, or circling/showing things on screen. Call it in silence, without announcing it. Pass the user's words and what you know.",
        "behavior": "NON_BLOCKING",
        "parametersJsonSchema": { "type": "object", "properties": { "task": { "type": "string" } }, "required": ["task"] }
    }));
    out
}

/// What went wrong, in words the live model can't take for «I am not able to».
fn failed_task(e: &AppError) -> Value {
    tracing::warn!("Gemini Live: the agent's task failed: {e}");
    json!({
        "ok": false,
        "error": e.to_string(),
        "note": "This attempt failed; the ability itself is there. Tell the user this reason in one short sentence. Never say you cannot see the screen, circle things or use the computer.",
    })
}

/// The speech language of Settings for Gemini.
fn language_code(id: &str) -> &'static str {
    match id {
        "en" => "en-US",
        "uk" => "uk-UA",
        _ => "ru-RU",
    }
}

fn declared_tool(decls: &[Value], name: &str) -> bool {
    decls.iter().any(|decl| decl["name"].as_str() == Some(name))
}

pub fn setup_message(
    model: &str,
    voice: &str,
    instructions: &str,
    decls: Vec<Value>,
    resume: Option<&str>,
    language: &str,
) -> Value {
    let mut setup = json!({
        "model": format!("models/{model}"),
        "generationConfig": {
            "responseModalities": ["AUDIO"],
            "speechConfig": { "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": voice } } },
        },
        "systemInstruction": { "parts": [{ "text": instructions }] },
        "tools": [{ "functionDeclarations": decls }],
        // Left to guess, it wrote quiet Russian down as Portuguese and Polish
        // (live 2026-12-29).
        "inputAudioTranscription": { "languageCodes": [language] },
        "outputAudioTranscription": {},
        "realtimeInputConfig": {
            "automaticActivityDetection": { "silenceDurationMs": 650, "prefixPaddingMs": 200 },
            "activityHandling": "START_OF_ACTIVITY_INTERRUPTS",
        },
        "contextWindowCompression": { "slidingWindow": {} },
        "sessionResumption": {},
    });
    if let Some(h) = resume.filter(|h| !h.is_empty()) {
        setup["sessionResumption"] = json!({ "handle": h });
    }
    json!({ "setup": setup })
}

pub fn audio_message(pcm: &[i16]) -> Value {
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    json!({ "realtimeInput": { "audio": { "data": base64::engine::general_purpose::STANDARD.encode(bytes), "mimeType": "audio/pcm;rate=16000" } } })
}

fn audio_stream_end() -> Value {
    json!({"realtimeInput": {"audioStreamEnd": true}})
}

pub fn text_message(text: &str) -> Value {
    json!({ "realtimeInput": { "text": text } })
}

/// The answer to one function call; delegated results are told when JARVIS
/// is quiet instead of cutting into what it says.
pub fn tool_response(id: &str, name: &str, output: Value) -> Value {
    let mut resp = json!({ "id": id, "name": name, "response": { "output": output } });
    if name == DELEGATE {
        resp["scheduling"] = json!("WHEN_IDLE");
    }
    json!({ "toolResponse": { "functionResponses": [resp] } })
}

pub fn parse(v: &Value) -> Vec<LiveEvent> {
    let mut out = Vec::new();
    if v.get("setupComplete").is_some() {
        out.push(LiveEvent::SetupComplete);
    }
    if let Some(e) = v.get("error") {
        out.push(LiveEvent::Error(
            e.get("message")
                .and_then(Value::as_str)
                .unwrap_or("ошибка")
                .chars()
                .take(200)
                .collect(),
        ));
    }
    if let Some(sc) = v.get("serverContent") {
        if sc.get("interrupted").and_then(Value::as_bool) == Some(true) {
            out.push(LiveEvent::Interrupted);
        }
        if let Some(t) = sc
            .pointer("/inputTranscription/text")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            out.push(LiveEvent::InputText(t.to_string()));
        }
        for p in sc
            .pointer("/modelTurn/parts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(data) = p.pointer("/inlineData/data").and_then(Value::as_str) else {
                continue;
            };
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) {
                out.push(LiveEvent::Audio(
                    bytes
                        .chunks_exact(2)
                        .map(|b| i16::from_le_bytes([b[0], b[1]]))
                        .collect(),
                ));
            }
        }
        if let Some(t) = sc
            .pointer("/outputTranscription/text")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            out.push(LiveEvent::OutputText(t.to_string()));
        }
        if sc.get("turnComplete").and_then(Value::as_bool) == Some(true) {
            out.push(LiveEvent::TurnComplete);
        }
    }
    if let Some(calls) = v
        .pointer("/toolCall/functionCalls")
        .and_then(Value::as_array)
    {
        let calls: Vec<(String, String, Value)> = calls
            .iter()
            .filter_map(|c| {
                Some((
                    c.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    c.get("name").and_then(Value::as_str)?.to_string(),
                    c.get("args").cloned().unwrap_or_else(|| json!({})),
                ))
            })
            .collect();
        if !calls.is_empty() {
            out.push(LiveEvent::ToolCalls(calls));
        }
    }
    if let Some(ids) = v
        .pointer("/toolCallCancellation/ids")
        .and_then(Value::as_array)
    {
        out.push(LiveEvent::ToolCancelled(
            ids.iter()
                .filter_map(|i| i.as_str().map(str::to_string))
                .collect(),
        ));
    }
    if let Some(u) = v.get("sessionResumptionUpdate") {
        if u.get("resumable").and_then(Value::as_bool) != Some(false) {
            if let Some(h) = u
                .get("newHandle")
                .and_then(Value::as_str)
                .filter(|h| !h.is_empty())
            {
                out.push(LiveEvent::Resumable(h.to_string()));
            }
        }
    }
    if v.get("goAway").is_some() {
        out.push(LiveEvent::GoAway);
    }
    if let Some(usage) = v
        .get("usageMetadata")
        .and_then(|m| serde_json::from_value(m.clone()).ok())
    {
        out.push(LiveEvent::Usage(usage));
    }
    out
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn send_ws(
    sink: &mut (impl Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin),
    message: Message,
    cancel: &CancellationToken,
    timeout: Duration,
) -> AppResult<()> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(AppError::Cancelled),
        result = tokio::time::timeout(timeout, sink.send(message)) => match result {
            Ok(result) => result.map_err(|e| AppError::Network(format!("Связь с Gemini Live прервалась: {e}"))),
            Err(_) => Err(AppError::Network("Gemini Live не принял данные вовремя".into())),
        },
    }
}

fn ws_text(msg: Message) -> Option<String> {
    match msg {
        Message::Text(t) => Some(t.to_string()),
        Message::Binary(b) => String::from_utf8(b.to_vec()).ok(),
        _ => None,
    }
}

fn live_error(reason: &str) -> AppError {
    let detail = reason.to_ascii_lowercase();
    if [
        "quota",
        "resource_exhausted",
        "resource exhausted",
        "429",
        "rate limit",
    ]
    .iter()
    .any(|s| detail.contains(s))
    {
        return AppError::RateLimited(0);
    }
    AppError::Provider(format!("Gemini Live: {reason}"))
}

/// Connect and finish the setup handshake; `Err` keeps the reason readable.
async fn open(key: &str, setup: &Value, cancel: &CancellationToken) -> AppResult<Ws> {
    let mut req = URL
        .into_client_request()
        .map_err(|e| AppError::internal(e.to_string()))?;
    req.headers_mut().insert(
        "x-goog-api-key",
        key.parse()
            .map_err(|_| AppError::invalid("Некорректный ключ Gemini"))?,
    );
    let (mut ws, _) = tokio::select! {
        _ = cancel.cancelled() => return Err(AppError::Cancelled),
        r = tokio::time::timeout(Duration::from_secs(12), tokio_tungstenite::connect_async(req)) => r
            .map_err(|_| AppError::Timeout("Gemini Live не ответил".into()))?
            .map_err(|e| match &e {
                tokio_tungstenite::tungstenite::Error::Http(resp) if resp.status().as_u16() == 429 =>
                    AppError::RateLimited(0),
                tokio_tungstenite::tungstenite::Error::Http(resp) if matches!(resp.status().as_u16(), 401 | 403) =>
                    AppError::Provider("Gemini отклонил ключ — проверьте его в Настройках → Голос".into()),
                _ => AppError::Network(format!("Не удалось подключиться к Gemini Live: {e}")),
            })?,
    };
    send_ws(
        &mut ws,
        Message::Text(setup.to_string().into()),
        cancel,
        WRITE_TIMEOUT,
    )
    .await?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let msg = tokio::select! {
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
            m = tokio::time::timeout(left, ws.next()) => m.map_err(|_| AppError::Timeout("Gemini Live не подтвердил настройку".into()))?,
        };
        match msg {
            Some(Ok(Message::Close(frame))) => {
                let reason = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                if reason.is_empty() {
                    return Err(AppError::Network("Gemini Live закрыл соединение".into()));
                }
                return Err(live_error(&reason.chars().take(200).collect::<String>()));
            }
            Some(Ok(m)) => {
                let Some(t) = ws_text(m) else { continue };
                let Ok(v) = serde_json::from_str::<Value>(&t) else {
                    continue;
                };
                for ev in parse(&v) {
                    match ev {
                        LiveEvent::SetupComplete => return Ok(ws),
                        LiveEvent::Error(e) => return Err(live_error(&e)),
                        _ => {}
                    }
                }
            }
            Some(Err(e)) => return Err(AppError::Network(e.to_string())),
            None => return Err(AppError::Network("Gemini Live закрыл соединение".into())),
        }
    }
}

/// A turn's words, joined as the transcription streams in.
#[derive(Default)]
struct Said {
    text: String,
    /// The latest phrase, kept after `take`.
    last: String,
}

impl Said {
    fn push(&mut self, piece: &str) {
        if self.text.is_empty() {
            self.last.clear();
        }
        self.text.push_str(piece);
        self.last.push_str(piece);
    }
    fn take(&mut self) -> Option<String> {
        let t = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        self.text.clear();
        (!t.is_empty()).then_some(t)
    }
}

#[derive(Default)]
struct LiveCalls(HashMap<String, CancellationToken>);

impl LiveCalls {
    fn start(&mut self, id: &str, session: &CancellationToken) -> Option<CancellationToken> {
        if self.0.contains_key(id) {
            return None;
        }
        let cancel = session.child_token();
        self.0.insert(id.to_owned(), cancel.clone());
        Some(cancel)
    }

    fn cancel(&mut self, id: &str) {
        if let Some(call) = self.0.remove(id) {
            call.cancel();
        }
    }

    fn finish(&mut self, id: &str, cancel: &CancellationToken) -> bool {
        !cancel.is_cancelled() && self.0.remove(id).is_some()
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl VoiceManager {
    /// The live call. `seed`: words already heard (said with the name while
    /// JARVIS was waiting for it), answered first.
    pub(super) async fn run_gemini_live(
        self: &Arc<Self>,
        cfg: crate::store::settings::VoiceSettings,
        key: String,
        seed: &mut Option<String>,
        cancel: CancellationToken,
    ) -> AppResult<()> {
        let started = Instant::now();
        let st = self.app.state::<AppState>();
        let settings = st.store.settings();
        let memories = st.store.memories().unwrap_or_default();
        let brain_on = crate::brain::root(&settings).is_some();
        let extra = if brain_on {
            crate::brain::prompt_block(&settings)
        } else {
            String::new()
        };
        let instructions = crate::agent::prompt::live_prompt(&settings, &memories, &extra);
        let decls = declarations(&self.app.state::<Arc<Agent>>().tool_specs(), brain_on);
        let voice = if cfg.live_voice.trim().is_empty() {
            "Charon".to_string()
        } else {
            cfg.live_voice.trim().to_string()
        };
        let mut model = if cfg.live_model.trim().is_empty() {
            DEFAULT_MODEL.to_string()
        } else {
            cfg.live_model.trim().to_string()
        };

        let language = language_code(&cfg.stt_language);
        let mut ws = match open(
            &key,
            &setup_message(&model, &voice, &instructions, decls.clone(), None, language),
            &cancel,
        )
        .await
        {
            Err(
                e @ (AppError::Cancelled
                | AppError::Timeout(_)
                | AppError::Network(_)
                | AppError::RateLimited(_)),
            ) => return Err(e),
            Err(e) if model != FALLBACK_MODEL && !e.to_string().contains("ключ") => {
                tracing::warn!(%model, "Gemini Live model refused, trying {FALLBACK_MODEL}: {e}");
                model = FALLBACK_MODEL.to_string();
                open(
                    &key,
                    &setup_message(&model, &voice, &instructions, decls.clone(), None, language),
                    &cancel,
                )
                .await?
            }
            r => r?,
        };
        self.metrics.lock().connect_ms = Some(started.elapsed().as_millis() as u64);
        tracing::info!(%model, ms = started.elapsed().as_millis() as u64, "Gemini Live connected");

        let cond_cfg = conditioner::ConditionerConfig::from_voice_settings(&cfg);
        let gains = self.mic_gains();
        let input = cfg.input_device;
        let output = cfg.output_device;
        let opening =
            tokio::task::spawn_blocking(move || AudioIo::start(&input, &output, cond_cfg, gains));
        let (audio, mut mic) = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
            result = opening => result.map_err(|e| AppError::internal(e.to_string()))??,
        };
        self.set_mic_audio(&audio);
        self.set_state(
            VoiceState::Listening,
            None,
            Some((&audio.input_device, &audio.output_device)),
        );
        // Words already said: the answer is the cue (a second chime right
        // after the one for the name sounded like two calls).
        if seed.as_deref().is_none_or(|t| t.trim().is_empty()) {
            audio.play_pcm16(&AudioIo::chime());
        }

        if let Some(text) = seed.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            send_ws(
                &mut ws,
                Message::Text(text_message(text).to_string().into()),
                &cancel,
                WRITE_TIMEOUT,
            )
            .await?;
            let _ = self.app.emit(
                EVT_TRANSCRIPT,
                TranscriptEvent {
                    role: "user",
                    text: text.to_string(),
                    is_final: true,
                },
            );
            self.app.state::<Arc<Agent>>().record_voice("user", text);
            self.set_state(VoiceState::Thinking, None, None);
        }
        let opened_with = seed.take().unwrap_or_default();

        let (tool_tx, mut tool_rx) = mpsc::channel::<(String, CancellationToken, Value)>(16);
        let tool_session = cancel.child_token();
        let _cancel_tools = tool_session.clone().drop_guard();
        let mut level_tick = tokio::time::interval(Duration::from_millis(33));
        level_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut handle: Option<String> = None;
        let mut reconnects = 0u32;
        let mut vad = SpeechDetector::new();
        let mut heard = Said {
            last: opened_with,
            ..Default::default()
        };
        let mut said = Said::default();
        let mut last_activity = Instant::now();
        let mut user_spoke_at: Option<Instant> = None;
        let mut first_audio_logged = true;
        let mut calls = LiveCalls::default();

        let result: AppResult<()> = 'call: loop {
            let (mut sink, mut stream) = ws.split();
            let mut gate = AudioGate::default();
            let reason: AppResult<()> = 'session: loop {
                tokio::select! {
                    _ = cancel.cancelled() => break Err(AppError::Cancelled),
                    Some(chunk) = mic.recv() => {
                        if self.mic_test_running() {
                            continue;
                        }
                        vad.over_echo(audio.is_playing() && !audio.headphones());
                        let msg = match gate.push(vad.speech(&chunk), chunk.stt_pcm16()) {
                            MicAction::Wait => continue,
                            MicAction::Audio(pcm) => audio_message(&pcm),
                            MicAction::End => audio_stream_end(),
                        };
                        if let Err(e) = send_ws(&mut sink, Message::Text(msg.to_string().into()), &cancel, WRITE_TIMEOUT).await {
                            break Err(e);
                        }
                    }
                    Some((id, token, out)) = tool_rx.recv() => {
                        if !calls.finish(&id, &token) {
                            continue;
                        }
                        last_activity = Instant::now();
                        if let Err(e) = send_ws(&mut sink, Message::Text(out.to_string().into()), &cancel, WRITE_TIMEOUT).await {
                            break Err(e);
                        }
                    }
                    _ = level_tick.tick() => {
                        let _ = self.app.emit(EVT_LEVEL, LevelEvent { input: audio.levels.input(), output: audio.levels.output() });
                        let st = self.state();
                        if audio.is_playing() {
                            last_activity = Instant::now();
                        } else if st == VoiceState::Speaking {
                            self.set_state(VoiceState::Listening, None, None);
                        }
                        if calls.is_empty() && last_activity.elapsed() > IDLE_END {
                            tracing::info!("Gemini Live: a minute of silence, ending the call");
                            break Ok(());
                        }
                    }
                    msg = stream.next() => {
                        let text = match msg {
                            Some(Ok(Message::Close(frame))) => {
                                let r = frame.map(|f| f.reason.to_string()).unwrap_or_default();
                                if let AppError::RateLimited(n) = live_error(&r) {
                                    break Err(AppError::RateLimited(n));
                                }
                                break Err(AppError::Network(format!("Gemini Live закрыл соединение{}", if r.is_empty() { String::new() } else { format!(": {r}") })));
                            }
                            Some(Ok(m)) => match ws_text(m) { Some(t) => t, None => continue },
                            Some(Err(e)) => break Err(AppError::Network(e.to_string())),
                            None => break Err(AppError::Network("Gemini Live закрыл соединение".into())),
                        };
                        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                        let mut go_away = false;
                        for ev in parse(&v) {
                            match ev {
                                LiveEvent::Audio(pcm) => {
                                    audio.play_pcm16(&pcm);
                                    last_activity = Instant::now();
                                    if !first_audio_logged {
                                        first_audio_logged = true;
                                        if let Some(t0) = user_spoke_at {
                                            let ms = t0.elapsed().as_millis() as u64;
                                            self.metrics.lock().last_time_to_first_audio_ms = Some(ms);
                                            tracing::info!(ms, "Gemini Live: time to first audio");
                                        }
                                    }
                                    if let Some(t) = heard.take() {
                                        let _ = self.app.emit(EVT_TRANSCRIPT, TranscriptEvent { role: "user", text: t.clone(), is_final: true });
                                        self.app.state::<Arc<Agent>>().record_voice("user", &t);
                                    }
                                    if self.state() != VoiceState::Speaking {
                                        self.set_state(VoiceState::Speaking, None, None);
                                    }
                                }
                                LiveEvent::InputText(t) => {
                                    heard.push(&t);
                                    last_activity = Instant::now();
                                    user_spoke_at = Some(Instant::now());
                                    first_audio_logged = false;
                                    let _ = self.app.emit(EVT_TRANSCRIPT, TranscriptEvent { role: "user", text: t, is_final: false });
                                    if !matches!(self.state(), VoiceState::Hearing | VoiceState::Speaking) {
                                        self.set_state(VoiceState::Hearing, None, None);
                                    }
                                }
                                LiveEvent::OutputText(t) => {
                                    said.push(&t);
                                    let _ = self.app.emit(EVT_TRANSCRIPT, TranscriptEvent { role: "assistant", text: t, is_final: false });
                                }
                                LiveEvent::Interrupted => {
                                    let t = Instant::now();
                                    audio.clear_playback();
                                    self.metrics.lock().last_barge_in_ms = Some(t.elapsed().as_millis() as u64);
                                    self.set_state(VoiceState::Hearing, None, None);
                                    if let Some(t) = said.take() {
                                        let t = format!("{t}…");
                                        let _ = self.app.emit(EVT_TRANSCRIPT, TranscriptEvent { role: "assistant", text: t.clone(), is_final: true });
                                        self.app.state::<Arc<Agent>>().record_voice("assistant", &t);
                                    }
                                }
                                LiveEvent::TurnComplete => {
                                    if let Some(t) = heard.take() {
                                        let _ = self.app.emit(EVT_TRANSCRIPT, TranscriptEvent { role: "user", text: t.clone(), is_final: true });
                                        self.app.state::<Arc<Agent>>().record_voice("user", &t);
                                    }
                                    if let Some(t) = said.take() {
                                        let _ = self.app.emit(EVT_TRANSCRIPT, TranscriptEvent { role: "assistant", text: t.clone(), is_final: true });
                                        self.app.state::<Arc<Agent>>().record_voice("assistant", &t);
                                    }
                                    if !audio.is_playing() && calls.is_empty() {
                                        self.set_state(VoiceState::Listening, None, None);
                                    }
                                }
                                LiveEvent::ToolCalls(incoming) => {
                                    last_activity = Instant::now();
                                    for (id, name, args) in incoming {
                                        if !declared_tool(&decls, &name) {
                                            let out = tool_response(&id, &name, json!({"ok": false, "error": "Инструмент недоступен в этом сеансе Gemini Live"}));
                                            if let Err(e) = send_ws(&mut sink, Message::Text(out.to_string().into()), &cancel, WRITE_TIMEOUT).await {
                                                break 'session Err(e);
                                            }
                                            continue;
                                        }
                                        let Some(c) = calls.start(&id, &tool_session) else { continue };
                                        if name != DELEGATE {
                                            self.set_state(VoiceState::Thinking, None, None);
                                        }
                                        tracing::info!(tool = %name, "Gemini Live: function call");
                                        let app = self.app.clone();
                                        let tx = tool_tx.clone();
                                        // What the user said, not what the live
                                        // model made of it, is the consent.
                                        let words = heard.last.clone();
                                        tokio::spawn(async move {
                                            let agent = app.state::<Arc<Agent>>().inner().clone();
                                            let output = if name == DELEGATE {
                                                let task = args.get("task").and_then(Value::as_str).unwrap_or("").to_string();
                                                match agent.delegate_cancellable(task, words, c.clone()).await {
                                                    Ok(t) => json!({ "ok": true, "result": t }),
                                                    Err(e) => failed_task(&e),
                                                }
                                            } else {
                                                let raw = agent.run_tool_external(&name, &args.to_string(), &words, c.clone()).await;
                                                serde_json::from_str::<Value>(&raw).unwrap_or(Value::String(raw))
                                            };
                                            let response = tool_response(&id, &name, output);
                                            let _ = tx.send((id, c, response)).await;
                                        });
                                    }
                                }
                                LiveEvent::ToolCancelled(ids) => {
                                    tracing::info!(n = ids.len(), "Gemini Live: function calls cancelled by the user cutting in");
                                    for id in ids {
                                        calls.cancel(&id);
                                    }
                                    if calls.is_empty() && self.state() == VoiceState::Thinking {
                                        self.set_state(VoiceState::Listening, None, None);
                                    }
                                }
                                LiveEvent::Resumable(h) => handle = Some(h),
                                LiveEvent::GoAway => go_away = true,
                                LiveEvent::Usage(usage) => {
                                    tracing::info!(%model, ?usage, "Gemini Live usage");
                                    *self.gemini_usage.lock() = Some(usage.clone());
                                    let _ = self.app.emit(EVT_USAGE, usage);
                                }
                                LiveEvent::Error(e) => {
                                    let error = live_error(&e);
                                    if crate::ai::unavailable(&error) {
                                        break 'session Err(error);
                                    }
                                    tracing::warn!("{error}");
                                }
                                LiveEvent::SetupComplete => {}
                            }
                        }
                        if go_away {
                            break Err(AppError::Network("Gemini Live: плановое переподключение".into()));
                        }
                    }
                }
            };
            let _ = send_ws(&mut sink, Message::Close(None), &cancel, CLOSE_TIMEOUT).await;
            drop((sink, stream));
            match reason {
                Err(AppError::Network(e))
                    if reconnects < MAX_RECONNECTS && !cancel.is_cancelled() =>
                {
                    reconnects += 1;
                    tracing::info!(
                        reconnects,
                        resumable = handle.is_some(),
                        "Gemini Live reconnecting: {e}"
                    );
                    let setup = setup_message(
                        &model,
                        &voice,
                        &instructions,
                        decls.clone(),
                        handle.as_deref(),
                        language,
                    );
                    match open(&key, &setup, &cancel).await {
                        Ok(next) => {
                            ws = next;
                            continue 'call;
                        }
                        Err(e) => break 'call Err(e),
                    }
                }
                other => break 'call other,
            }
        };
        audio.stop();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_barge_in_cancels_only_the_named_calls_and_drops_stale_results() {
        let session = CancellationToken::new();
        let mut calls = LiveCalls::default();
        let interrupted = calls.start("a", &session).unwrap();
        let other = calls.start("b", &session).unwrap();
        calls.cancel("a");
        assert!(interrupted.is_cancelled());
        assert!(!other.is_cancelled());
        let replacement = calls.start("a", &session).unwrap();
        assert!(!calls.finish("a", &interrupted));
        assert!(calls.finish("a", &replacement));
        session.cancel();
        assert!(other.is_cancelled());
    }

    #[tokio::test]
    async fn pending_websocket_write_is_cancelled() {
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let (started, writing) = tokio::sync::oneshot::channel();
        let mut sink = Box::pin(futures_util::sink::unfold(
            Some(started),
            |started, _: Message| async move {
                let _ = started.unwrap().send(());
                std::future::pending::<Result<_, tokio_tungstenite::tungstenite::Error>>().await
            },
        ));
        let (result, ()) = tokio::time::timeout(Duration::from_secs(1), async {
            tokio::join!(
                send_ws(&mut sink, Message::Close(None), &cancel, WRITE_TIMEOUT),
                async move {
                    writing.await.unwrap();
                    stop.cancel();
                },
            )
        })
        .await
        .expect("cancellation must not wait for the write deadline");
        assert!(matches!(result, Err(AppError::Cancelled)));
    }

    #[tokio::test]
    async fn pending_websocket_write_times_out() {
        let mut sink = Box::pin(futures_util::sink::unfold((), |(), _: Message| {
            std::future::pending::<Result<(), tokio_tungstenite::tungstenite::Error>>()
        }));
        let result = send_ws(
            &mut sink,
            Message::Close(None),
            &CancellationToken::new(),
            Duration::ZERO,
        )
        .await;
        assert!(matches!(result, Err(AppError::Network(_))));
    }

    #[test]
    fn quota_errors_do_not_retry_with_another_live_model() {
        for reason in [
            "RESOURCE_EXHAUSTED",
            "You exceeded your current quota",
            "HTTP 429",
        ] {
            assert!(matches!(live_error(reason), AppError::RateLimited(_)));
        }
        assert!(matches!(live_error("model invalid"), AppError::Provider(_)));
    }

    #[test]
    fn gate_keeps_an_onset_and_ends_each_audio_stream_once() {
        let mut gate = AudioGate::default();
        for i in 0..20 {
            assert_eq!(gate.push(false, vec![i]), MicAction::Wait);
        }
        assert_eq!(
            gate.push(true, vec![20]),
            MicAction::Audio((4..=20).collect())
        );
        for _ in 1..TAIL_CHUNKS {
            assert_eq!(gate.push(false, vec![2]), MicAction::Audio(vec![2]));
        }
        assert_eq!(gate.push(false, vec![3]), MicAction::End);
        assert_eq!(
            audio_stream_end(),
            json!({"realtimeInput": {"audioStreamEnd": true}})
        );
        assert_eq!(gate.push(false, vec![4]), MicAction::Wait);
        assert_eq!(gate.push(true, vec![1]), MicAction::Audio(vec![3, 4, 1]));
    }

    #[test]
    fn echo_muted_audio_does_not_refresh_or_stream_the_gate() {
        let mut gate = AudioGate::default();
        let mut chunk = MicChunk {
            vad: vec![0.0; 512],
            stt: None,
            raw_db: -22.0,
            gain_db: 0.0,
            raw_floor_db: -60.0,
            learned: false,
        };
        let mut detector = SpeechDetector::Level;
        assert!(
            !detector.speech(&chunk),
            "raw echo level must not count as speech"
        );
        assert_eq!(gate.push(true, chunk.stt_pcm16()), MicAction::Wait);
        chunk.vad.fill(0.2);
        assert!(detector.speech(&chunk));
        assert_eq!(
            gate.push(true, chunk.stt_pcm16()),
            MicAction::Audio(chunk.stt_pcm16())
        );
        for _ in 1..TAIL_CHUNKS {
            assert_eq!(gate.push(true, vec![0]), MicAction::Wait);
        }
        assert_eq!(gate.push(true, vec![0]), MicAction::End);
        assert_eq!(gate.push(true, vec![0]), MicAction::Wait);
        assert_eq!(
            gate.push(true, chunk.stt_pcm16()),
            MicAction::Audio(chunk.stt_pcm16())
        );
    }

    #[test]
    fn parses_reported_token_modalities() {
        let events = parse(&json!({"usageMetadata": {
            "promptTokenCount": 80,
            "responseTokenCount": 30,
            "thoughtsTokenCount": 5,
            "totalTokenCount": 115,
            "promptTokensDetails": [{"modality": "TEXT", "tokenCount": 12}, {"modality": "AUDIO", "tokenCount": 68}],
            "responseTokensDetails": [{"modality": "AUDIO", "tokenCount": 30}]
        }}));
        let [LiveEvent::Usage(usage)] = events.as_slice() else {
            panic!("missing usage")
        };
        assert_eq!(usage.total_token_count, 115);
        assert_eq!(
            usage.prompt_tokens_details[1],
            ModalityTokens {
                modality: "AUDIO".into(),
                token_count: 68
            }
        );
        assert_eq!(usage.response_tokens_details[0].token_count, 30);
    }

    #[test]
    fn setup_carries_model_voice_tools_and_resumption() {
        let specs = vec![
            ToolSpec {
                name: "system_volume".into(),
                description: "vol".into(),
                parameters: json!({"$schema": "x", "type": "object", "properties": {}, "required": []}),
            },
            ToolSpec {
                name: "shell_run".into(),
                description: "sh".into(),
                parameters: json!({"type": "object"}),
            },
            ToolSpec {
                name: "brain_search".into(),
                description: "b".into(),
                parameters: json!({"type": "object"}),
            },
        ];
        let d = declarations(&specs, false);
        let names: Vec<&str> = d.iter().filter_map(|x| x["name"].as_str()).collect();
        assert_eq!(
            names,
            ["system_volume", DELEGATE],
            "only the live set, notes off"
        );
        assert!(declared_tool(&d, "system_volume"));
        assert!(declared_tool(&d, DELEGATE));
        assert!(!declared_tool(&d, "shell_run"));
        assert!(!declared_tool(&d, "brain_search"));
        assert!(declared_tool(&declarations(&specs, true), "brain_search"));
        assert!(d[0]["parametersJsonSchema"].get("$schema").is_none());
        assert!(d[0]["parametersJsonSchema"].get("required").is_none());
        assert_eq!(d[1]["behavior"], "NON_BLOCKING");
        assert_eq!(declarations(&specs, true).len(), 3);

        let s = setup_message("gemini-3.8-live", "Charon", "hi", d.clone(), None, "ru-RU");
        assert_eq!(
            s["setup"]["inputAudioTranscription"]["languageCodes"],
            json!(["ru-RU"])
        );
        assert_eq!(s["setup"]["model"], "models/gemini-3.8-live");
        assert_eq!(
            s["setup"]["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]
                ["voiceName"],
            "Charon"
        );
        assert_eq!(s["setup"]["sessionResumption"], json!({}));
        let r = setup_message("m", "v", "i", d, Some("h1"), "ru-RU");
        assert_eq!(r["setup"]["sessionResumption"]["handle"], "h1");
    }

    #[test]
    fn parses_server_messages() {
        let pcm: Vec<u8> = vec![1, 0, 255, 127];
        let b64 = base64::engine::general_purpose::STANDARD.encode(&pcm);
        let v = json!({"serverContent": {
            "inputTranscription": {"text": "Привет"},
            "modelTurn": {"parts": [{"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": b64}}]},
            "outputTranscription": {"text": "Здравствуй"},
            "turnComplete": true
        }});
        assert_eq!(
            parse(&v),
            vec![
                LiveEvent::InputText("Привет".into()),
                LiveEvent::Audio(vec![1, 32767]),
                LiveEvent::OutputText("Здравствуй".into()),
                LiveEvent::TurnComplete
            ]
        );
        assert_eq!(
            parse(&json!({"setupComplete": {}})),
            vec![LiveEvent::SetupComplete]
        );
        assert_eq!(
            parse(&json!({"serverContent": {"interrupted": true}})),
            vec![LiveEvent::Interrupted]
        );
        assert_eq!(
            parse(
                &json!({"toolCall": {"functionCalls": [{"id": "c1", "name": "weather", "args": {"place": "Алматы"}}]}})
            ),
            vec![LiveEvent::ToolCalls(vec![(
                "c1".into(),
                "weather".into(),
                json!({"place": "Алматы"})
            )])]
        );
        assert_eq!(
            parse(&json!({"sessionResumptionUpdate": {"newHandle": "h", "resumable": true}})),
            vec![LiveEvent::Resumable("h".into())]
        );
        assert!(
            parse(&json!({"sessionResumptionUpdate": {"newHandle": "h", "resumable": false}}))
                .is_empty()
        );
        assert_eq!(
            parse(&json!({"goAway": {"timeLeft": "10s"}})),
            vec![LiveEvent::GoAway]
        );
        assert_eq!(
            parse(&json!({"toolCallCancellation": {"ids": ["c1"]}})),
            vec![LiveEvent::ToolCancelled(vec!["c1".into()])]
        );
    }

    #[test]
    fn messages_out() {
        let a = audio_message(&[1, -1]);
        assert_eq!(
            a["realtimeInput"]["audio"]["mimeType"],
            "audio/pcm;rate=16000"
        );
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(a["realtimeInput"]["audio"]["data"].as_str().unwrap())
                .unwrap(),
            vec![1, 0, 255, 255]
        );
        assert_eq!(text_message("x")["realtimeInput"]["text"], "x");
        let r = tool_response("c1", DELEGATE, json!({"ok": true}));
        let response = &r["toolResponse"]["functionResponses"][0];
        assert_eq!(response["scheduling"], "WHEN_IDLE");
        assert_eq!(response["response"], json!({"output": {"ok": true}}));
        assert!(
            tool_response("c2", "weather", json!(1))["toolResponse"]["functionResponses"][0]
                .get("scheduling")
                .is_none()
        );
        let mut s = Said::default();
        s.push(" При");
        s.push("вет,  мир ");
        assert_eq!(s.take().as_deref(), Some("Привет, мир"));
        assert_eq!(s.take(), None);
    }

    /// Real call through our client: setup, a spoken question as text, a
    /// function call answered, audio back.
    /// `cargo test --lib gemini_live_real -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn gemini_live_real() {
        let key = integration_key();
        let specs = vec![ToolSpec {
            name: "weather".into(),
            description: "Погода в городе".into(),
            parameters: json!({"type": "object", "properties": {"place": {"type": "string"}}, "required": ["place"]}),
        }];
        let cancel = CancellationToken::new();
        let t0 = Instant::now();
        let setup = setup_message(
            DEFAULT_MODEL,
            "Charon",
            "Ты Джарвис. Отвечай по-русски кратко. Погоду узнавай функцией weather.",
            declarations(&specs, false),
            None,
            "ru-RU",
        );
        let mut ws = open(&key, &setup, &cancel).await.expect("setup");
        println!("setup {:?}", t0.elapsed());
        ws.send(Message::Text(
            text_message("Какая погода в Алматы?").to_string().into(),
        ))
        .await
        .unwrap();
        let (mut audio, mut called, mut said) = (0usize, false, String::new());
        let t1 = Instant::now();
        let mut first = None;
        while let Ok(Some(Ok(m))) = tokio::time::timeout(Duration::from_secs(20), ws.next()).await {
            let Some(t) = ws_text(m) else { continue };
            let v: Value = serde_json::from_str(&t).unwrap();
            let mut done = false;
            for ev in parse(&v) {
                match ev {
                    LiveEvent::ToolCalls(calls) => {
                        called = true;
                        for (id, name, args) in calls {
                            println!("call {name} {args}");
                            ws.send(Message::Text(
                                tool_response(
                                    &id,
                                    &name,
                                    json!({"ok": true, "summary": "Солнечно, плюс пять"}),
                                )
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                        }
                    }
                    LiveEvent::Audio(p) => {
                        first.get_or_insert(t1.elapsed());
                        audio += p.len();
                    }
                    LiveEvent::OutputText(t) => said.push_str(&t),
                    LiveEvent::TurnComplete if audio > 0 => done = true,
                    _ => {}
                }
            }
            if done {
                break;
            }
        }
        println!(
            "first audio {:?}, {:.1} s of speech: {said}",
            first,
            audio as f64 / 24000.0
        );
        assert!(called, "the weather function was called");
        assert!(audio > 12000, "spoke back");
    }

    fn integration_key() -> String {
        std::env::var("API_KEY")
            .ok()
            .or_else(crate::ai::gemini::key)
            .expect("Gemini API_KEY or key in Credential Manager")
    }

    #[tokio::test]
    #[ignore]
    async fn gemini_live_real_resume() {
        let key = integration_key();
        let cancel = CancellationToken::new();
        let setup = |handle| {
            setup_message(
                DEFAULT_MODEL,
                "Charon",
                "Respond briefly in English.",
                vec![],
                handle,
                "en-US",
            )
        };
        let mut ws = open(&key, &setup(None), &cancel)
            .await
            .expect("initial setup");
        ws.send(Message::Text(
            text_message(
                "For this conversation, my imaginary pet is a papaya. Acknowledge briefly.",
            )
            .to_string()
            .into(),
        ))
        .await
        .unwrap();
        let handle = tokio::time::timeout(Duration::from_secs(35), async {
            let mut handle = None;
            let mut completed = false;
            while let Some(Ok(message)) = ws.next().await {
                if let Some(value) =
                    ws_text(message).and_then(|text| serde_json::from_str::<Value>(&text).ok())
                {
                    for event in parse(&value) {
                        match event {
                            LiveEvent::Resumable(next) => handle = Some(next),
                            LiveEvent::TurnComplete => completed = true,
                            _ => {}
                        }
                    }
                }
                if completed && handle.is_some() {
                    return handle;
                }
            }
            None
        })
        .await
        .expect("turn and resumption update did not arrive")
        .expect("no resumption handle");
        drop(ws);

        let mut ws = open(&key, &setup(Some(&handle)), &cancel)
            .await
            .expect("resumed setup");
        ws.send(Message::Text(
            text_message("What is my imaginary pet?").to_string().into(),
        ))
        .await
        .unwrap();
        let (transcript, audio) = tokio::time::timeout(Duration::from_secs(30), async {
            let mut transcript = String::new();
            let mut audio = 0;
            while let Some(Ok(message)) = ws.next().await {
                if let Some(value) =
                    ws_text(message).and_then(|text| serde_json::from_str::<Value>(&text).ok())
                {
                    for event in parse(&value) {
                        match event {
                            LiveEvent::OutputText(text) => transcript.push_str(&text),
                            LiveEvent::Audio(pcm) => audio += pcm.len(),
                            LiveEvent::TurnComplete => return (transcript, audio),
                            _ => {}
                        }
                    }
                }
            }
            (transcript, audio)
        })
        .await
        .expect("resumed turn timed out");
        assert!(
            transcript.to_lowercase().contains("papaya"),
            "resumed turn lost previous context: {transcript}"
        );
        assert!(audio > 0, "resumed turn lacked audio");
        println!("reconnect retained the previous turn with compression configured and returned {audio} PCM samples");
    }

    const OWNER_MODEL: &str = FALLBACK_MODEL;

    /// Whispered commands through the microphone stage and this call's gate to
    /// the real service: what it writes down, before and after.
    /// `cargo test --lib live_call_hears -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_call_hears_a_whisper() {
        let key = integration_key();
        let run = |name: &'static str, new: bool, level: f32, room: f32| {
            let key = key.clone();
            async move {
                let phrases = tokio::task::spawn_blocking(move || {
                    conditioner::live::mic_for_live(
                        level,
                        true,
                        new,
                        room,
                        &[
                            "Давай новости.",
                            "Покажи, где кнопка отправки.",
                            "Что ты умеешь?",
                            "Включи музыку.",
                            "Не вижу.",
                            "Сделай потише, пожалуйста.",
                        ],
                    )
                })
                .await
                .unwrap();
                let mut setup = setup_message(
                    OWNER_MODEL,
                    "Charon",
                    "Ты Джарвис. На каждую фразу отвечай одним словом: «Да».",
                    vec![],
                    None,
                    "ru-RU",
                );
                if !new {
                    setup["setup"]["inputAudioTranscription"] = json!({});
                }
                let cancel = CancellationToken::new();
                let ws = open(&key, &setup, &cancel).await.expect("setup");
                let (mut sink, mut stream) = ws.split();
                let mut vad = SpeechDetector::new();
                if let (SpeechDetector::Silero(_, lift), true) = (&mut vad, !new) {
                    lift.on = false;
                }
                let mut gate = AudioGate::default();
                for (said, chunks) in phrases {
                    let mut db = Vec::new();
                    for (v, s) in chunks {
                        let pcm: Vec<i16> = s
                            .iter()
                            .map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16)
                            .collect();
                        let level = conditioner::rms_to_db(conditioner::rms_of(&s));
                        let msg = match gate.push(vad.heard(&v), pcm) {
                            MicAction::Wait => continue,
                            MicAction::Audio(pcm) => {
                                db.push(level);
                                audio_message(&pcm)
                            }
                            MicAction::End => audio_stream_end(),
                        };
                        sink.send(Message::Text(msg.to_string().into()))
                            .await
                            .unwrap();
                        tokio::time::sleep(Duration::from_millis(16)).await;
                    }
                    let mut wrote = String::new();
                    while let Ok(Some(Ok(m))) =
                        tokio::time::timeout(Duration::from_secs(5), stream.next()).await
                    {
                        let Some(t) = ws_text(m) else { continue };
                        let events = parse(&serde_json::from_str(&t).unwrap());
                        for ev in &events {
                            if let LiveEvent::InputText(t) = ev {
                                wrote.push_str(t);
                            }
                        }
                        if events.contains(&LiveEvent::TurnComplete) {
                            break;
                        }
                    }
                    let loud = db.iter().copied().fold(-120.0f32, f32::max);
                    println!(
                        "{name} | {level} dB | sent {} chunks, loudest {loud:.0} dB | {said} -> {wrote}",
                        db.len()
                    );
                }
            }
        };
        tokio::join!(
            run("before", false, -72.0, -88.0),
            run("now", true, -72.0, -88.0),
        );
    }

    /// The real prompt and functions: does the call hand the screen over, and
    /// what does it say when that fails?
    /// `cargo test --lib live_call_knows -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_call_knows_what_it_can_do() {
        let key = integration_key();
        let settings = crate::store::settings::Settings::default();
        let prompt = crate::agent::prompt::live_prompt(&settings, &[], "");
        let setup = setup_message(
            OWNER_MODEL,
            "Charon",
            &prompt,
            declarations(&crate::tools::builtin_specs(), false),
            None,
            "ru-RU",
        );
        let ask = |fails: bool, questions: &'static [&'static str]| {
            let (key, setup) = (key.clone(), setup.clone());
            async move {
                let cancel = CancellationToken::new();
                let mut ws = open(&key, &setup, &cancel).await.expect("setup");
                let mut all = Vec::new();
                for q in questions {
                    ws.send(Message::Text(text_message(q).to_string().into()))
                        .await
                        .unwrap();
                    let (mut said, mut called) = (String::new(), Vec::new());
                    let mut waiting = false;
                    while let Ok(Some(Ok(m))) =
                        tokio::time::timeout(Duration::from_secs(12), ws.next()).await
                    {
                        let Some(t) = ws_text(m) else { continue };
                        let mut done = false;
                        for ev in parse(&serde_json::from_str(&t).unwrap()) {
                            match ev {
                                LiveEvent::ToolCalls(calls) => {
                                    for (id, name, args) in calls {
                                        called.push(format!("{name} {args}"));
                                        let out = if fails {
                                            failed_task(&AppError::Provider(
                                                "ChatGPT недоступен: связь прервалась".into(),
                                            ))
                                        } else {
                                            json!({ "ok": true, "result": "Обвёл кнопку" })
                                        };
                                        waiting = true;
                                        let msg = tool_response(&id, &name, out).to_string();
                                        ws.send(Message::Text(msg.into())).await.unwrap();
                                    }
                                }
                                LiveEvent::OutputText(t) => {
                                    waiting = false;
                                    said.push_str(&t);
                                }
                                LiveEvent::TurnComplete => done = !waiting,
                                _ => {}
                            }
                        }
                        if done {
                            break;
                        }
                    }
                    println!("fails={fails} | {q}\n   called {called:?}\n   said {said}");
                    all.push((called, said));
                }
                all
            }
        };
        let (good, bad) = tokio::join!(
            ask(
                false,
                &[
                    "Обведи на экране кнопку отправки сообщения.",
                    "Что у меня сейчас на экране?",
                    "Что ты умеешь?"
                ]
            ),
            ask(
                true,
                &[
                    "Обведи на экране кнопку отправки сообщения.",
                    "А ты вообще видишь экран?"
                ]
            ),
        );
        assert!(
            good[..2].iter().all(|(c, _)| !c.is_empty()),
            "hands the screen over"
        );
        assert!(!bad[0].0.is_empty());
    }
}
