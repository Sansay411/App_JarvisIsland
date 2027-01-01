//! Autonomous agent runtime.
//!
//! One turn = Observe (context block) → Reason (model) → Act (tools, with
//! permission checks) → Verify (tools return read-back state; the model sees
//! ok/summary/data) → Recover (failures go back to the model, bounded by
//! `max_steps`) → Report (final text written by the model from verified
//! results — never assumed before the model says the request is done).

#[cfg(test)]
mod bench;
pub(crate) mod consent;
pub mod desktop;
pub mod events;
pub(crate) mod fast;
mod finish;
pub mod light;
mod loop_guard;
mod mend;
pub(crate) mod prompt;
mod verdict;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use self::consent::{Effect, Grants};
use crate::ai::types::{ChatMessage, Completion, Part, Role, StreamDelta, ToolCall};
use crate::ai::{self, OpenAiCompatible};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::store::{settings::Settings, Store};
use crate::tools::{
    compact_offline_spec, compact_online_spec, Registry, Risk, ToolCtx, ToolOutput, ToolVision,
};
use events::{AgentEvent, EVT_AGENT};

/// Messages of history sent to the model (older ones stay in SQLite).
const HISTORY_WINDOW: usize = 24;
const HISTORY_BLOCK: usize = 8;
/// Steps a turn may take in «Полное управление».
const AUTONOMOUS_STEPS: u32 = 60;

/// Result given to tool calls that never ran (the turn was cancelled or
/// failed first), so the model does not take them for done — it once told
/// the user it had pressed Enter after a cancelled confirmation.
const NOT_EXECUTED: &str = r#"{"ok":false,"code":"not_executed","error":"Не выполнено: задачу остановили до этого действия."}"#;

#[derive(Default)]
struct CallBatch {
    results: Vec<(ToolCall, AppResult<ToolOutput>)>,
    cancelled: bool,
}

impl CallBatch {
    fn record(
        &mut self,
        wave: impl IntoIterator<Item = (ToolCall, AppResult<ToolOutput>)>,
        cancel: &CancellationToken,
    ) {
        for (call, result) in wave {
            if matches!(result, Err(AppError::Cancelled)) {
                self.cancelled = true;
            } else {
                self.results.push((call, result));
            }
        }
        self.cancelled |= cancel.is_cancelled();
    }
}

/// Models occasionally name a valid tool even when that tool was not offered
/// in this turn. Never execute those calls: compact/offline turns omit whole
/// families on purpose, and wrapping-up steps offer no side effects at all.
fn retain_offered_calls(calls: &mut Vec<ToolCall>, specs: &[crate::ai::types::ToolSpec]) {
    let offered: HashSet<&str> = specs.iter().map(|s| s.name.as_str()).collect();
    calls.retain(|call| offered.contains(call.name.as_str()));
}

#[derive(Clone, Copy)]
enum FastTurnKind {
    Knowledge,
    SmallTalk,
}

/// Filters recent conversational text messages for fast turns, keeping at most
/// six non-empty user/assistant turns in chronological order starting on a user
/// message.
fn fast_turn_history_tail(history: &[ChatMessage]) -> Vec<ChatMessage> {
    let mut tail: Vec<ChatMessage> = history
        .iter()
        .rev()
        .filter(|m| match m.role {
            Role::User => {
                !m.joined_text().starts_with("[tool-image]") && !m.joined_text().trim().is_empty()
            }
            Role::Assistant => m.tool_calls.is_empty() && !m.joined_text().trim().is_empty(),
            _ => false,
        })
        .take(6)
        .cloned()
        .collect();
    tail.reverse();
    while tail.first().is_some_and(|m| m.role != Role::User) {
        tail.remove(0);
    }
    tail
}

/// Every assistant tool call followed by a result, as providers expect.
fn answer_dangling_calls(msgs: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let mut out = Vec::with_capacity(msgs.len());
    let mut it = msgs.into_iter().peekable();
    while let Some(m) = it.next() {
        let calls: Vec<String> = m.tool_calls.iter().map(|c| c.id.clone()).collect();
        out.push(m);
        if calls.is_empty() {
            continue;
        }
        let mut answered = HashSet::new();
        while let Some(next) = it.next_if(|n| n.role == Role::Tool) {
            if let Some(id) = &next.tool_call_id {
                answered.insert(id.clone());
            }
            out.push(next);
        }
        for id in calls.iter().filter(|id| !answered.contains(*id)) {
            out.push(ChatMessage::tool_result(id, NOT_EXECUTED));
        }
    }
    out
}
/// Tool results larger than this are cut before going back to the model.
const MAX_TOOL_RESULT: usize = 5_000;
/// A reply to a command is held back until it is complete, up to this many
/// characters; what is longer is a text the user asked for.
const HELD_REPLY: usize = 600;
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(300);

/// Shrinks a finished turn in RAM so subsequent turns keep a compact, cache-stable
/// prefix: strips images from past messages (preventing vision token bleed and
/// accidental vision-model routing) and collapses large tool JSON payloads into
/// `{ok, summary}` (SQLite keeps the full history for UI display).
fn compact_completed_turn(history: &mut [ChatMessage], from: usize) {
    let start = from.min(history.len());
    for msg in &mut history[start..] {
        if msg.has_images() {
            msg.parts.retain(|p| matches!(p, Part::Text { .. }));
            let has_text = msg
                .parts
                .iter()
                .any(|p| matches!(p, Part::Text { text } if !text.trim().is_empty()));
            let marker = if has_text {
                " [изображение опущено]"
            } else {
                " [изображение]"
            };
            msg.parts.push(Part::Text {
                text: marker.into(),
            });
        }
        if msg.role == Role::Tool {
            let text = msg.joined_text();
            if text.len() > 320 {
                if let Ok(v) = serde_json::from_str::<Value>(&text) {
                    let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(true);
                    let mut compact = json!({
                        "ok": ok,
                        "summary": v.get("summary").and_then(Value::as_str).unwrap_or("")
                    });
                    if !ok {
                        if let Some(err) = v.get("error").and_then(Value::as_str) {
                            compact["error"] = Value::String(truncate_chars(err, 180));
                        }
                    }
                    msg.parts = vec![Part::Text {
                        text: compact.to_string(),
                    }];
                } else {
                    msg.parts = vec![Part::Text {
                        text: truncate_chars(&text, 240),
                    }];
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub turn_id: String,
    pub conversation_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub configured: bool,
    pub provider: String,
    pub model: String,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub role: &'static str,
    pub text: String,
    pub tool_title: Option<String>,
    pub tool_ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card: Option<Value>,
    pub created_at: String,
}

struct ActiveTurn {
    turn_id: String,
    cancel: CancellationToken,
    /// A tool has been called: starting over would do things twice.
    acted: bool,
    /// What the user said while the turn runs, and whether it was surely to
    /// JARVIS. `None`: the turn is giving its answer and takes no more.
    added: Option<Vec<(String, bool)>>,
}

/// Sent to a voice turn's `deltas` when the model gets the words the user
/// added meanwhile: what it said before that is no longer worth saying.
pub const WORDS_ADDED: &str = "\u{1}";

/// How words said during a task are given to the model.
const MEANWHILE: &str = "[Во время работы]";

fn meanwhile(text: &str, sure: bool) -> String {
    if sure {
        format!("{MEANWHILE} Пользователь добавил: «{text}». Учти это и продолжай начатое, ничего не начиная заново. Если это отдельная просьба, выполни и её.")
    } else {
        format!("{MEANWHILE} Прозвучало без имени: «{text}». Если это о задаче, учти; если сказано не тебе, не упоминай. Продолжай работу.")
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
enum ApprovalScope {
    Tool(String),
    FileRead(PathBuf),
    FileAction { action: String, paths: Vec<PathBuf> },
}

impl ApprovalScope {
    #[cfg_attr(not(test), allow(dead_code))]
    fn prepare(tool: &str, args: &mut Value) -> AppResult<Self> {
        Self::prepare_with_attachments(tool, args, &[])
    }

    fn prepare_with_attachments(
        tool: &str,
        args: &mut Value,
        attachments: &[String],
    ) -> AppResult<Self> {
        match tool {
            "file_read" => {
                let requested = args
                    .get("path")
                    .and_then(Value::as_str)
                    .filter(|p| !p.is_empty())
                    .ok_or_else(|| AppError::invalid("Укажите путь для чтения"))?;
                let path = std::fs::canonicalize(requested)?;
                let extension = Path::new(requested)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or_default()
                    .to_owned();
                args["path"] = serde_json::to_value(&path)?;
                args["_requested_extension"] = Value::String(extension);
                Ok(Self::FileRead(path))
            }
            "file_action" => {
                let action = args
                    .get("action")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let requested = match args.get("paths") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Array(items)) => {
                        let mut paths = Vec::with_capacity(items.len());
                        for item in items {
                            let requested =
                                item.as_str().filter(|p| !p.trim().is_empty()).ok_or_else(
                                    || AppError::invalid("Укажите корректный путь к файлу"),
                                )?;
                            paths.push(requested.trim().to_string());
                        }
                        paths
                    }
                    Some(_) => {
                        return Err(AppError::invalid("Поле paths должно быть списком путей"))
                    }
                };
                let requested = if requested.is_empty() {
                    if !attachments.is_empty() {
                        attachments.to_vec()
                    } else {
                        crate::filekit::SHOWN.lock().clone()
                    }
                } else {
                    requested
                };
                let mut resolved = Vec::with_capacity(requested.len());
                for p in &requested {
                    let trimmed = p.trim();
                    if trimmed.is_empty() {
                        return Err(AppError::invalid("Укажите корректный путь к файлу"));
                    }
                    resolved.push(std::fs::canonicalize(trimmed)?);
                }
                if !resolved.is_empty() {
                    args["paths"] = serde_json::to_value(&resolved)?;
                }
                let mut key_paths = resolved;
                key_paths.sort();
                key_paths.dedup();
                Ok(Self::FileAction {
                    action,
                    paths: key_paths,
                })
            }
            _ => Ok(Self::Tool(tool.to_string())),
        }
    }

    fn is_cacheable(&self) -> bool {
        !matches!(self, Self::FileAction { paths, .. } if paths.is_empty())
    }

    async fn prepare_async(
        tool: &str,
        args: &mut Value,
        attachments: Arc<Vec<String>>,
    ) -> AppResult<Self> {
        if !matches!(tool, "file_read" | "file_action") {
            return Ok(Self::Tool(tool.to_string()));
        }
        let tool_owned = tool.to_string();
        let mut owned_args = args.clone();
        let (updated_args, scope) = tokio::task::spawn_blocking(move || {
            let scope = Self::prepare_with_attachments(&tool_owned, &mut owned_args, &attachments);
            (owned_args, scope)
        })
        .await
        .map_err(|e| AppError::internal(format!("Фоновая задача завершилась аварийно: {e}")))?;
        *args = updated_args;
        scope
    }

    fn is_approved(scope: &AppResult<Self>, approvals: &HashSet<Self>) -> bool {
        scope
            .as_ref()
            .is_ok_and(|scope| scope.is_cacheable() && approvals.contains(scope))
    }
}

fn canonicalize_allowed(paths: &[String]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter_map(|p| std::fs::canonicalize(p).ok())
        .collect()
}

fn path_in_allowed(path: &Path, allowed: &[PathBuf]) -> bool {
    allowed
        .iter()
        .any(|a| path == a || (a.is_dir() && path.starts_with(a)))
}

fn file_action_effective_risk(
    scope: &AppResult<ApprovalScope>,
    base: Risk,
    attachments: &[String],
    shown: &[String],
) -> Risk {
    if base != Risk::Moderate {
        return base;
    }
    let Ok(ApprovalScope::FileAction { action, paths }) = scope else {
        return base;
    };
    if action == "open" {
        return base;
    }
    if paths.is_empty() {
        return Risk::Low;
    }
    let mut allowed = canonicalize_allowed(attachments);
    allowed.extend(canonicalize_allowed(shown));
    if paths.iter().all(|p| path_in_allowed(p, &allowed)) {
        Risk::Low
    } else {
        base
    }
}

fn file_action_confirmation_details(
    args: &Value,
    attachments: &[String],
    shown: &[String],
) -> Option<String> {
    let mut paths: Vec<String> = args
        .get("paths")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if paths.is_empty() {
        paths = attachments.to_vec();
    }
    if paths.is_empty() {
        paths = shown.to_vec();
    }
    (!paths.is_empty()).then(|| format!("Файлы:\n{}", paths.join("\n")))
}

struct Inner {
    conversation_id: String,
    history: Vec<ChatMessage>,
    loaded: bool,
    active: Option<ActiveTurn>,
    confirms: HashMap<String, oneshot::Sender<bool>>,
    /// Moderate-risk actions the user already approved in this conversation.
    approvals: HashSet<ApprovalScope>,
    /// Background reports that arrived mid-turn; appended after it ends so
    /// they never split a tool call from its results.
    pending_reports: Vec<(String, bool)>,
    /// Voice transcripts recorded mid-turn, appended after it.
    pending_messages: Vec<ChatMessage>,
    /// Callers waiting for a turn's final answer (voice delegation).
    waiters: HashMap<String, oneshot::Sender<AppResult<String>>>,
    /// The request of an ambient voice turn, written to disk only once the
    /// model answers it: words the model judged not meant for JARVIS leave
    /// no trace in the conversation.
    deferred_user: Option<(String, ChatMessage)>,
    /// Local/custom `(base_url, model)` pairs already warned once in the island.
    warned_models: HashSet<(String, String)>,
}

pub struct Agent {
    app: AppHandle,
    registry: Arc<Registry>,
    inner: Mutex<Inner>,
}

struct Turn {
    id: String,
    cancel: CancellationToken,
    attachments: Arc<Vec<String>>,
    /// Screen area captured via the area picker or cursor-circling, attached
    /// directly as an image part on the user's message.
    area: Option<crate::area::PendingArea>,
    settings: Settings,
    /// Spoken request: the reply is read aloud (shorter, no Markdown).
    voice: bool,
    /// Streamed reply text for speech synthesis.
    deltas: Option<mpsc::UnboundedSender<String>>,
    /// How sure the voice pipeline is that the words were for JARVIS. When
    /// unsure, the model may answer with `SILENT` (nothing is said, nothing
    /// is kept).
    heard: Heard,
    /// Optional human-readable label shown in chat and task history instead of
    /// the internal execution prompt sent to the model.
    display_text: Option<String>,
    /// What the user's own words have already agreed to.
    /// Grows when the user adds a request while the turn runs.
    grants: Mutex<Grants>,
}

/// How sure the voice pipeline is that a spoken phrase was meant for JARVIS.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Heard {
    /// Said to JARVIS (typed, or spoken with the name and built like a
    /// request): answer it.
    #[default]
    Addressed,
    /// Heard without the name: maybe the room, a video or a song.
    Unnamed,
    /// With the name (or right after «Слушаю»), but built like talk rather
    /// than a request: maybe someone telling a story about JARVIS.
    Unsure,
}

impl Heard {
    /// The model may judge the words not meant for JARVIS and stay silent.
    pub fn may_be_silent(self) -> bool {
        self != Heard::Addressed
    }

    /// Two parts of one thought: the surer reading wins.
    pub fn merge(self, other: Heard) -> Heard {
        match (self, other) {
            (Heard::Addressed, _) | (_, Heard::Addressed) => Heard::Addressed,
            (Heard::Unsure, _) | (_, Heard::Unsure) => Heard::Unsure,
            _ => Heard::Unnamed,
        }
    }
}

/// The whole reply of an ambient turn that was not meant for JARVIS.
pub const SILENT: &str = "∅";

/// Holds back the first characters of an ambient reply until it is clear
/// whether they are `SILENT`, so the silence never reaches the chat or the
/// speaker.
#[derive(Default)]
struct SilenceGate {
    held: String,
    /// None: undecided; Some(true): silent; Some(false): a real reply.
    silent: Option<bool>,
}

impl SilenceGate {
    /// Text to pass on now (empty while undecided or silent).
    fn push(&mut self, t: &str) -> String {
        match self.silent {
            Some(true) => String::new(),
            Some(false) => t.to_string(),
            None => {
                self.held.push_str(t);
                let head = self.held.trim_start();
                if head.is_empty() {
                    String::new()
                } else if head.starts_with(SILENT) {
                    self.silent = Some(true);
                    String::new()
                } else {
                    self.silent = Some(false);
                    std::mem::take(&mut self.held)
                }
            }
        }
    }
}

/// The model's reply means «not for me».
pub(crate) fn is_silent(text: &str) -> bool {
    text.trim().starts_with(SILENT)
}

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

fn ext_of(p: &str) -> String {
    Path::new(p)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Which high-risk tool calls may still need a confirmation in «Полное
/// управление»; `Agent::effects_of` then says whether this one does.
fn still_confirmed(tool: &str, args: &Value) -> bool {
    // An MCP tool is high only when its server calls it destructive. Sending
    // a file to Telegram leaves the computer, so it is always asked about.
    // Installing a remote skill requires reviewing its preview every time.
    matches!(
        tool,
        "input_key"
            | "input_click"
            | "input_type"
            | "input_sequence"
            | "computer_do"
            | "recipe_run"
            | "desktop_click"
            | "screen_numbers"
            | "ui_act"
            | "shell_run"
            | "terminal_open"
            | "connect_service"
            | "skill_install"
            | "open_target"
    ) || tool.starts_with(crate::mcp::PREFIX)
        || (tool == "file_action"
            && (args.get("action").and_then(Value::as_str) == Some("telegram")
                || crate::tools::file_actions::open_requires_high_risk(args)))
}

/// What a high-risk call that is not about the screen does. `None`: nothing
/// said earlier covers it, the user is always asked.
fn effects_off_screen(tool: &str, args: &Value) -> Option<BTreeSet<Effect>> {
    match tool {
        "shell_run" | "terminal_open" => args
            .get("command")
            .and_then(Value::as_str)
            .filter(|c| crate::tools::only_looks(c))
            .map(|_| BTreeSet::new()),
        "file_action" if args.get("action").and_then(Value::as_str) == Some("telegram") => {
            Some(BTreeSet::from([Effect::Send]))
        }
        _ => mcp_effects(tool.strip_prefix(crate::mcp::PREFIX)?),
    }
}

/// A tool its server calls destructive, judged by its name. Only plain work
/// on documents and what the name says outright can be covered by the
/// request; locks, payments and names that say nothing are asked about.
fn mcp_effects(name: &str) -> Option<BTreeSet<Effect>> {
    const CHANGES: &[&str] = &[
        "write", "edit", "create", "update", "move", "rename", "copy", "append", "add",
    ];
    const DOCUMENTS: &[&str] = &[
        "file",
        "files",
        "directory",
        "folder",
        "document",
        "doc",
        "note",
        "page",
        "block",
        "entities",
        "relations",
        "observations",
    ];
    // `<server>__<tool>`: the server's name says nothing about the action.
    let tool = name.split_once("__").map_or(name, |(_, t)| t);
    let words: Vec<String> = tool
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_string)
        .collect();
    let effects = consent::effects_of_label(tool);
    if !effects.is_empty() {
        return Some(effects);
    }
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    (has(CHANGES) && has(DOCUMENTS)).then(BTreeSet::new)
}

/// Names of the elements a `ui_act` call presses, in the single action and
/// in every step of a batch.
fn acted_on(args: &Value) -> Vec<String> {
    let snapshot = args.get("snapshot_id").and_then(Value::as_u64).unwrap_or(0);
    let steps = args.get("steps").and_then(Value::as_array);
    std::iter::once(args)
        .chain(steps.into_iter().flatten())
        .filter(|s| {
            !matches!(
                s.get("action").and_then(Value::as_str),
                Some("focus" | "scroll_into_view")
            )
        })
        .filter_map(|s| s.get("element_id").and_then(Value::as_u64))
        .filter_map(|e| crate::platform::uia::element_name(snapshot, e as usize))
        .collect()
}

/// The user's previous request and JARVIS's reply to it.
fn last_exchange(history: &[ChatMessage]) -> Option<(&str, &str)> {
    fn text(m: &ChatMessage) -> Option<&str> {
        m.parts.iter().find_map(|p| match p {
            Part::Text { text } => Some(text.as_str()),
            _ => None,
        })
    }
    let reply = history.last().filter(|m| m.role == Role::Assistant)?;
    let asked = history
        .iter()
        .rev()
        .filter(|m| m.role == Role::User)
        .filter_map(text)
        .find(|t| !t.starts_with('['))?;
    Some((asked, text(reply)?))
}

/// Keep memory bounded in long conversations. Only the last `HISTORY_WINDOW`
/// messages are sent; older ones are dropped in whole blocks, so the window
/// `context` builds (aligned to `HISTORY_BLOCK`) stays the same messages.
fn trim_history(h: &mut Vec<ChatMessage>) {
    if h.len() > HISTORY_WINDOW * 4 {
        let drop = (h.len() - HISTORY_WINDOW * 2) / HISTORY_BLOCK * HISTORY_BLOCK;
        // A long task outlives the window, but not what was asked for.
        let request = h.iter().rposition(is_request).filter(|i| *i < drop);
        let request = request.map(|i| h[i].clone());
        h.drain(..drop);
        if let Some(m) = request {
            h.insert(0, m);
        }
    }
}

/// The user's own message, not pictures handed over by tools.
fn is_request(m: &ChatMessage) -> bool {
    let text = m.joined_text();
    m.role == Role::User && !text.starts_with("[tool-image]") && !text.starts_with(MEANWHILE)
}

/// Which messages the model gets: the request of the running turn when the
/// turn has grown past the window, and where the rest begins (never at a tool
/// result whose call was left out).
fn history_window(h: &[ChatMessage], window: usize, block: usize) -> (Option<usize>, usize) {
    let mut start = h.len().saturating_sub(window) / block * block;
    let request = h.iter().rposition(is_request).filter(|i| *i < start);
    let begins = |m: &ChatMessage| match request {
        Some(_) => m.role != Role::Tool,
        None => m.role == Role::User,
    };
    while start < h.len() && !begins(&h[start]) {
        start += 1;
    }
    (request, start)
}

fn build_user_message(
    text: &str,
    attachments: &[String],
    area: Option<&crate::area::PendingArea>,
) -> ChatMessage {
    let mut body = text.to_string();
    if !attachments.is_empty() {
        body.push_str("\n\n[Прикреплённые файлы — можно читать без подтверждения: ");
        body.push_str(&attachments.join("; "));
        body.push(']');
    }
    if let Some(a) = area {
        let title_note = a
            .window_title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| format!(" (окно «{t}»)"))
            .unwrap_or_default();
        body.push_str(&format!(
            "\n\n[Прикреплена выделенная область экрана {}×{}{title_note} — изображение приложено ниже. Если вопрос про то, что на экране, отвечай по нему; если вопрос о другом, не обращай на изображение внимания и отвечай на вопрос.]",
            a.width, a.height
        ));
    }
    let mut parts = vec![Part::Text { text: body }];
    if let Some(a) = area {
        parts.push(Part::Image {
            data_url: a.data_url.clone(),
        });
    }
    for a in attachments {
        if IMAGE_EXTS.contains(&ext_of(a).as_str()) {
            if let Ok(bytes) = std::fs::read(a) {
                if let Ok(url) = crate::tools::image_data_url(&bytes) {
                    parts.push(Part::Image { data_url: url });
                }
            }
        }
    }
    ChatMessage {
        role: Role::User,
        parts,
        tool_calls: vec![],
        tool_call_id: None,
    }
}

async fn build_user_message_async(
    text: String,
    attachments: Arc<Vec<String>>,
    area: Option<crate::area::PendingArea>,
) -> ChatMessage {
    let fallback_text = text.clone();
    match tokio::task::spawn_blocking(move || {
        build_user_message(&text, &attachments, area.as_ref())
    })
    .await
    {
        Ok(msg) => msg,
        Err(e) => {
            tracing::error!("build_user_message blocking task failed: {e}");
            ChatMessage::text(Role::User, fallback_text)
        }
    }
}

/// A request that can only be answered by looking at the screen.
/// A retold task loses what was asked for: «обведи кнопку» came as «describe
/// where the button is» (live 2026-12-29), so the user's words go along.
fn with_own_words(task: String, words: &str) -> String {
    let words = words.trim();
    if words.is_empty() || task.contains(words) {
        return task;
    }
    format!("{task}\n\n[Дословно сказано вслух, это главнее пересказа: «{words}»]")
}

fn looks_at_screen(text: &str) -> bool {
    const CUES: &[&str] = &[
        "на экране",
        "на мониторе",
        "обвед",
        "обвест",
        "куда нажать",
        "куда мне нажать",
        "куда жать",
        "где нажать",
        "где кнопк",
        "где тут",
        "где здесь",
        "что тут",
        "что здесь",
        "в этом окне",
        "на этой странице",
        "on screen",
        "on the screen",
        "the screen",
        "покажи где",
        "покажи мне где",
        "покажи куда",
        "покажи мне куда",
        "where to click",
    ];
    let text = text.to_lowercase().replace('ё', "е").replace(',', "");
    CUES.iter().any(|cue| text.contains(cue))
}

struct HistoryPersist {
    deferred: Option<(String, ChatMessage)>,
    conversation_id: String,
    message: ChatMessage,
    tool_title: Option<String>,
    tool_ok: Option<bool>,
}

fn record_history_in_memory(
    inner: &Mutex<Inner>,
    conversation_id: &str,
    msg: ChatMessage,
    stored_override: Option<ChatMessage>,
    tool_title: Option<&str>,
    tool_ok: Option<bool>,
    persist: bool,
) -> Option<HistoryPersist> {
    let mut i = inner.lock();
    let work = if persist {
        // The ambient request goes to disk just before its first answer.
        let deferred = i.deferred_user.take();
        // Screenshots and other images are not written to disk.
        let mut stored = stored_override.unwrap_or_else(|| msg.clone());
        if stored.has_images() {
            stored.parts.retain(|p| matches!(p, Part::Text { .. }));
        }
        Some(HistoryPersist {
            deferred,
            conversation_id: conversation_id.to_string(),
            message: stored,
            tool_title: tool_title.map(str::to_string),
            tool_ok,
        })
    } else {
        None
    };
    // Keep up to the two newest images (e.g. a circled area + follow-up screen).
    if msg.has_images() {
        let img_idxs: Vec<usize> = i
            .history
            .iter()
            .enumerate()
            .filter(|(_, m)| m.has_images())
            .map(|(idx, _)| idx)
            .collect();
        for idx in img_idxs.into_iter().rev().skip(1) {
            let m = &mut i.history[idx];
            m.parts.retain(|p| matches!(p, Part::Text { .. }));
            m.parts.push(Part::Text {
                text: " [изображение опущено]".into(),
            });
        }
    }
    i.history.push(msg);
    trim_history(&mut i.history);
    work
}

fn persist_history_blocking(store: &Store, work: HistoryPersist) {
    if let Some((conv, user)) = work.deferred {
        if let Err(e) = store.append_message(&conv, &user, None, None) {
            tracing::warn!("history write failed: {e}");
        }
    }
    if let Err(e) = store.append_message(
        &work.conversation_id,
        &work.message,
        work.tool_title.as_deref(),
        work.tool_ok,
    ) {
        tracing::warn!("history write failed: {e}");
    }
}

async fn is_attached_file(path: PathBuf, attachments: Arc<Vec<String>>) -> bool {
    tokio::task::spawn_blocking(move || {
        attachments
            .iter()
            .filter_map(|a| std::fs::canonicalize(a).ok())
            .any(|a| path == a || (a.is_dir() && path.starts_with(&a)))
    })
    .await
    .unwrap_or(false)
}

enum LearnOutcome {
    Success,
    Declined,
    RetryableFailure,
    OtherError,
}

fn strip_area_marker(text: &str) -> String {
    if let Some(idx) = text.find("\n\n[Прикреплена выделенная область экрана ")
    {
        text[..idx].to_string()
    } else if text.starts_with("[Прикреплена выделенная область экрана ")
    {
        "Выделенная область экрана".to_string()
    } else {
        text.to_string()
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    format!("{head}… [обрезано]")
}

fn external_tool_output(name: &str, out: ToolOutput) -> String {
    const LIMIT: usize = 6000;
    let ToolOutput {
        ok, summary, data, ..
    } = out;
    let full = json!({ "ok": ok, "summary": summary, "data": data }).to_string();
    if full.chars().count() <= LIMIT {
        return full;
    }
    let mut truncated = json!({ "ok": ok, "summary": truncate_chars(&summary, 500), "data": null, "truncated": true });
    if let Some(hits) = (name == "brain_search")
        .then(|| data["hits"].as_array())
        .flatten()
    {
        truncated["data"] = json!({ "hits": [] });
        let mut remaining = LIMIT.saturating_sub(truncated.to_string().chars().count());
        let mut kept = Vec::new();
        for hit in hits {
            let cost = hit.to_string().chars().count() + usize::from(!kept.is_empty());
            if cost > remaining {
                break;
            }
            remaining -= cost;
            kept.push(hit.clone());
        }
        truncated["data"]["hits"] = Value::Array(kept);
    }
    truncated.to_string()
}

fn parse_tool_arguments(raw: &str) -> AppResult<Value> {
    match serde_json::from_str(raw) {
        Ok(value @ Value::Object(_)) => Ok(value),
        _ => Err(AppError::invalid(
            "Аргументы инструмента должны быть объектом JSON",
        )),
    }
}

impl Agent {
    pub fn new(app: AppHandle, registry: Arc<Registry>) -> Arc<Self> {
        let store = &app.state::<AppState>().store;
        let conversation_id = store
            .latest_conversation()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        Arc::new(Agent {
            app,
            registry,
            inner: Mutex::new(Inner {
                conversation_id,
                history: Vec::new(),
                loaded: false,
                active: None,
                confirms: HashMap::new(),
                approvals: HashSet::new(),
                pending_reports: Vec::new(),
                pending_messages: Vec::new(),
                waiters: HashMap::new(),
                deferred_user: None,
                warned_models: HashSet::new(),
            }),
        })
    }

    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub(crate) fn fallback_notice(&self, provider: &str) {
        self.emit(AgentEvent::Notice {
            text: format!("Переключаюсь на {provider}."),
            tone: "warn",
        });
    }

    pub(crate) fn text_only_voice_notice(&self) {
        self.emit(AgentEvent::Notice {
            text: "Gemini Live сейчас недоступен. Продолжайте в чате. Чтобы сохранить голосовой режим при сбоях, можно скачать модели распознавания в Настройках → Голос.".into(),
            tone: "warn",
        });
    }

    fn warn_once(&self, base_url: &str, model: &str, text: String) {
        let key = (
            base_url.trim().trim_end_matches('/').to_lowercase(),
            model.trim().to_string(),
        );
        if self.inner.lock().warned_models.insert(key) {
            self.emit(AgentEvent::Notice { text, tone: "warn" });
        }
    }

    async fn probe_local_model(
        &self,
        preset: &str,
        base_url: &str,
        model: &str,
    ) -> Option<ai::probe::ModelProbe> {
        if !crate::store::settings::is_local_or_custom(preset) {
            return None;
        }
        if preset == "ollama" && crate::store::settings::is_compact_offline_model(model) {
            ai::probe::ensure_ollama_running(&ai::probe::native_api_root(base_url)).await;
        }
        if let Some(hit) = ai::probe::cached_probe(base_url, model) {
            return Some(hit);
        }
        // Never hold a turn up for long: a slow or absent server is found out
        // by the request itself.
        let state = self.state();
        let probe = ai::probe::probe_model(
            &state,
            &self.registry,
            preset,
            base_url,
            model,
            false,
            false,
        );
        tokio::time::timeout(std::time::Duration::from_secs(3), probe)
            .await
            .ok()?
            .ok()
    }

    fn emit(&self, ev: AgentEvent) {
        let _ = self.app.emit(EVT_AGENT, ev);
    }

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }

    pub fn status(&self) -> AgentStatus {
        let s = self.state().store.settings();
        let preset = crate::store::settings::preset(&s.provider.preset);
        match ai::client_from_settings(&s, &self.state().store) {
            Ok(c) => AgentStatus {
                configured: true,
                provider: preset.label.into(),
                model: c.model,
                problem: None,
            },
            Err(e) => AgentStatus {
                configured: false,
                provider: preset.label.into(),
                model: s.provider.model,
                problem: Some(e.to_string()),
            },
        }
    }

    fn ensure_loaded(&self) {
        let (needs, conv) = {
            let i = self.inner.lock();
            (!i.loaded, i.conversation_id.clone())
        };
        if !needs {
            return;
        }
        let msgs = self.state().store.messages(&conv).unwrap_or_default();
        let mut i = self.inner.lock();
        if !i.loaded {
            i.history = msgs.into_iter().map(|m| m.message).collect();
            trim_history(&mut i.history);
            i.loaded = true;
        }
    }

    pub fn history(&self) -> Vec<HistoryItem> {
        let conv = self.inner.lock().conversation_id.clone();
        let stored = self.state().store.messages(&conv).unwrap_or_default();
        // Cards are rebuilt from the model's own `explain_card` arguments.
        let card_args: HashMap<String, String> = stored
            .iter()
            .flat_map(|m| m.message.tool_calls.iter())
            .filter(|c| c.name == "explain_card")
            .map(|c| (c.id.clone(), c.arguments.clone()))
            .collect();
        stored
            .into_iter()
            .filter_map(|m| {
                let text = m.message.joined_text();
                match m.message.role {
                    Role::User if !text.starts_with("[tool-image]") => {
                        let clean = strip_area_marker(&text);
                        Some(HistoryItem {
                            role: "user",
                            text: clean,
                            tool_title: None,
                            tool_ok: None,
                            card: None,
                            created_at: m.created_at,
                        })
                    }
                    Role::Assistant if !text.trim().is_empty() => Some(HistoryItem {
                        role: "assistant",
                        text,
                        tool_title: None,
                        tool_ok: None,
                        card: None,
                        created_at: m.created_at,
                    }),
                    Role::Tool => {
                        let summary = serde_json::from_str::<Value>(&text)
                            .ok()
                            .and_then(|v| {
                                v.get("summary")
                                    .or_else(|| v.get("error"))
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            })
                            .unwrap_or_default();
                        let card = m
                            .message
                            .tool_call_id
                            .as_ref()
                            .filter(|_| m.tool_ok == Some(true))
                            .and_then(|id| card_args.get(id))
                            .and_then(|args| crate::cards::card_json(args));
                        Some(HistoryItem {
                            role: "tool",
                            text: summary,
                            tool_title: m.tool_title,
                            tool_ok: m.tool_ok,
                            card,
                            created_at: m.created_at,
                        })
                    }
                    _ => None,
                }
            })
            .collect()
    }

    pub fn new_conversation(&self) -> AppResult<()> {
        let mut i = self.inner.lock();
        if i.active.is_some() {
            return Err(AppError::invalid("Дождитесь окончания текущей задачи"));
        }
        i.conversation_id = uuid::Uuid::new_v4().to_string();
        i.history.clear();
        i.loaded = true;
        i.approvals.clear();
        let id = i.conversation_id.clone();
        drop(i);
        // Recorded now, so a restart continues the new conversation.
        if self.state().store.settings().privacy.store_history {
            self.state().store.create_conversation(&id)?;
        }
        Ok(())
    }

    pub fn conversation_id(&self) -> String {
        self.inner.lock().conversation_id.clone()
    }

    /// Continue an existing conversation (tests return the user to theirs).
    pub fn use_conversation(&self, id: String) -> AppResult<()> {
        let mut i = self.inner.lock();
        if i.active.is_some() {
            return Err(AppError::invalid("Дождитесь окончания текущей задачи"));
        }
        i.conversation_id = id;
        i.history.clear();
        i.loaded = false;
        i.approvals.clear();
        Ok(())
    }

    /// Delete a stored conversation. If it is the active thread, blocks while a
    /// turn is running and switches to a fresh empty thread (respecting
    /// `privacy.store_history`), returning the new active conversation id.
    pub fn delete_conversation(&self, id: &str) -> AppResult<Option<String>> {
        let switched_to = {
            let mut i = self.inner.lock();
            if i.conversation_id == id {
                if i.active.is_some() {
                    return Err(AppError::invalid("Дождитесь окончания текущей задачи"));
                }
                let next = uuid::Uuid::new_v4().to_string();
                i.conversation_id = next.clone();
                i.history.clear();
                i.loaded = true;
                i.approvals.clear();
                Some(next)
            } else {
                None
            }
        };
        let store = &self.state().store;
        store.delete_conversation(id)?;
        if let Some(ref next) = switched_to {
            if store.settings().privacy.store_history {
                store.create_conversation(next)?;
            }
        }
        Ok(switched_to)
    }

    /// Export a conversation as Markdown. Falls back to the in-memory active
    /// history when `privacy.store_history` is off and no DB row exists.
    pub fn export_conversation_markdown(&self, id: Option<&str>) -> AppResult<String> {
        let current = self.conversation_id();
        let target = id.unwrap_or(&current);
        let store = &self.state().store;
        if store.conversation_exists(target)? {
            return store.export_conversation_markdown(target);
        }
        if target == current {
            let mut md = String::from("# Разговор с JARVIS\n");
            for item in self.history() {
                match item.role {
                    "user" if !item.text.trim().is_empty() => {
                        md.push_str("\n**Вы**\n\n");
                        md.push_str(item.text.trim());
                        md.push('\n');
                    }
                    "assistant" if !item.text.trim().is_empty() => {
                        md.push_str("\n**JARVIS**\n\n");
                        md.push_str(item.text.trim());
                        md.push('\n');
                    }
                    _ => {}
                }
            }
            return Ok(md);
        }
        Err(AppError::not_found("Разговор не найден"))
    }

    /// Post a report that did not come from a model turn (e.g. a coding agent
    /// finished in the background). It becomes part of the conversation so
    /// later turns know about it.
    pub fn post_report(&self, text: String, ok: bool) {
        {
            let mut i = self.inner.lock();
            if i.active.is_some() {
                i.pending_reports.push((text, ok));
                return;
            }
        }
        self.ensure_loaded();
        let (conv, persist) = (
            self.inner.lock().conversation_id.clone(),
            self.state().store.settings().privacy.store_history,
        );
        if persist {
            let _ = self.state().store.create_conversation(&conv);
        }
        self.push_history_sync(
            &conv,
            ChatMessage::text(Role::Assistant, text.clone()),
            None,
            None,
            persist,
        );
        self.emit(AgentEvent::Report {
            text,
            tone: if ok { "ok" } else { "error" },
        });
    }

    async fn post_report_async(&self, text: String, ok: bool) {
        let (needs_load, conv) = {
            let mut i = self.inner.lock();
            if i.active.is_some() {
                i.pending_reports.push((text, ok));
                return;
            }
            (!i.loaded, i.conversation_id.clone())
        };
        let store = self.state().store.clone();
        let conv_for_db = conv.clone();
        let (loaded_msgs, persist) = tokio::task::spawn_blocking(move || {
            let msgs = if needs_load {
                Some(store.messages(&conv_for_db).unwrap_or_default())
            } else {
                None
            };
            let persist = store.settings().privacy.store_history;
            if persist {
                let _ = store.create_conversation(&conv_for_db);
            }
            (msgs, persist)
        })
        .await
        .unwrap_or((None, false));
        if let Some(msgs) = loaded_msgs {
            let mut i = self.inner.lock();
            if !i.loaded {
                i.history = msgs.into_iter().map(|m| m.message).collect();
                trim_history(&mut i.history);
                i.loaded = true;
            }
        }
        self.push_history(
            &conv,
            ChatMessage::text(Role::Assistant, text.clone()),
            None,
            None,
            persist,
        )
        .await;
        self.emit(AgentEvent::Report {
            text,
            tone: if ok { "ok" } else { "error" },
        });
    }

    pub fn tool_specs(&self) -> Vec<crate::ai::types::ToolSpec> {
        self.registry.specs()
    }

    /// Record a voice-conversation line in the current conversation.
    pub fn record_voice(&self, role: &str, text: &str) {
        let msg = ChatMessage::text(
            if role == "user" {
                Role::User
            } else {
                Role::Assistant
            },
            text.to_string(),
        );
        {
            let mut i = self.inner.lock();
            if i.active.is_some() {
                i.pending_messages.push(msg);
                return;
            }
        }
        self.ensure_loaded();
        let conv = self.inner.lock().conversation_id.clone();
        let persist = self.state().store.settings().privacy.store_history;
        if persist {
            let _ = self.state().store.create_conversation(&conv);
        }
        self.push_history_sync(&conv, msg, None, None, persist);
    }

    /// Run a full agent turn for a task and wait for its verified final answer
    /// (used by the voice session for multi-step work).
    ///
    /// The task was written down earlier (a scheduled errand), so it agrees to
    /// nothing in advance.
    pub async fn delegate(self: &Arc<Self>, task: String) -> AppResult<String> {
        self.delegate_cancellable(task, String::new(), CancellationToken::new())
            .await
    }

    /// `words`: what the user said, when `task` is another model's retelling.
    pub async fn delegate_cancellable(
        self: &Arc<Self>,
        task: String,
        words: String,
        cancel: CancellationToken,
    ) -> AppResult<String> {
        let (tx, rx) = oneshot::channel();
        self.start_turn_with_settings(
            with_own_words(task, &words),
            Vec::new(),
            Some(tx),
            true,
            None,
            None,
            Heard::Addressed,
            true,
            self.state().store.settings(),
            None,
            cancel,
            None,
            Some(words),
        )?;
        rx.await
            .map_err(|_| AppError::internal("Задача агента прервалась"))?
    }

    /// A spoken request from the local voice pipeline: a normal turn (shown in
    /// the chat, same tools and confirmations) whose reply text is streamed to
    /// `deltas` for speech as it is generated. Resolves with the final answer.
    /// `heard`: how sure the pipeline is that the words were for JARVIS; when
    /// unsure, the reply may be `SILENT`.
    pub async fn voice_turn(
        self: &Arc<Self>,
        text: String,
        deltas: mpsc::UnboundedSender<String>,
        heard: Heard,
        gemini_fallback: bool,
    ) -> AppResult<String> {
        let (tx, rx) = oneshot::channel();
        let mut settings = self.state().store.settings();
        if gemini_fallback {
            ai::use_auto_provider(&mut settings);
        }
        self.start_turn_with_settings(
            text,
            Vec::new(),
            Some(tx),
            true,
            Some(deltas),
            None,
            heard,
            true,
            settings,
            None,
            CancellationToken::new(),
            None,
            None,
        )?;
        rx.await
            .map_err(|_| AppError::internal("Задача агента прервалась"))?
    }

    /// A request from the user's own Telegram chat: a normal text turn whose
    /// final answer comes back. Like `--ask`, every action that changes
    /// something waits for a confirmation on this computer.
    pub async fn remote_turn(self: &Arc<Self>, text: String) -> AppResult<String> {
        let (tx, rx) = oneshot::channel();
        self.start_turn(
            text,
            Vec::new(),
            Some(tx),
            false,
            None,
            Some(false),
            Heard::Addressed,
            false,
            None,
        )?;
        rx.await
            .map_err(|_| AppError::internal("Задача агента прервалась"))?
    }

    pub fn is_busy(&self) -> bool {
        self.inner.lock().active.is_some()
    }

    /// The running turn has already called a tool.
    pub fn turn_acted(&self) -> bool {
        self.inner.lock().active.as_ref().is_some_and(|t| t.acted)
    }

    /// Give the running turn what the user has just said, without stopping
    /// it: the model reads it with its next step. `false`: too late, the turn
    /// is over.
    pub fn add_to_turn(&self, text: &str, sure: bool) -> bool {
        let mut i = self.inner.lock();
        match i.active.as_mut().and_then(|t| t.added.as_mut()) {
            Some(list) => {
                list.push((text.trim().to_string(), sure));
                true
            }
            None => false,
        }
    }

    /// Words added since the last step. With `last`, when there are none the
    /// turn takes no more of them: it is about to end.
    fn take_added(&self, last: bool) -> Vec<(String, bool)> {
        let mut i = self.inner.lock();
        let Some(t) = i.active.as_mut() else {
            return Vec::new();
        };
        let list = t.added.as_mut().map(std::mem::take).unwrap_or_default();
        if last && list.is_empty() {
            t.added = None;
        }
        list
    }

    /// Hands words the user added to the model. `true` when there were any.
    async fn hand_added(
        &self,
        turn: &Turn,
        conversation_id: &str,
        request: &mut String,
        last: bool,
    ) -> bool {
        let added = self.take_added(last);
        if added.is_empty() {
            return false;
        }
        tracing::info!(turn = %turn.id, phrases = added.len(), "words added to the running turn");
        for (text, sure) in added {
            if sure {
                turn.grants.lock().allow_also(&text);
                request.push_str(". ");
                request.push_str(&text);
            }
            self.push_history_with_stored(
                conversation_id,
                ChatMessage::text(Role::User, meanwhile(&text, sure)),
                Some(ChatMessage::text(Role::User, text)),
                None,
                None,
                turn.settings.privacy.store_history && sure,
            )
            .await;
        }
        if let Some(tx) = &turn.deltas {
            let _ = tx.send(WORDS_ADDED.into());
        }
        true
    }

    /// Execute one tool call on behalf of the live voice model with the
    /// same risk policy, confirmations and audit as text turns. Returns the
    /// JSON result the model reads.
    pub async fn run_tool_external(
        &self,
        name: &str,
        arguments: &str,
        words: &str,
        cancel: CancellationToken,
    ) -> String {
        let store = self.state().store.clone();
        let settings = tokio::task::spawn_blocking(move || store.settings())
            .await
            .unwrap_or_default();
        let grants = Grants::from_request(settings.agent.full_control, words, None);
        let turn = Turn {
            id: format!("voice-{}", uuid::Uuid::new_v4().simple()),
            cancel,
            attachments: Arc::new(Vec::new()),
            area: None,
            settings,
            voice: true,
            deltas: None,
            heard: Heard::Addressed,
            display_text: None,
            grants: Mutex::new(grants),
        };
        let call = ToolCall {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            arguments: arguments.to_string(),
            extra: None,
        };
        let mut args = match parse_tool_arguments(arguments) {
            Ok(v) => v,
            Err(e) => {
                return json!({ "ok": false, "error": format!("invalid JSON arguments: {e}") })
                    .to_string()
            }
        };
        let scope =
            ApprovalScope::prepare_async(name, &mut args, Arc::clone(&turn.attachments)).await;
        let risk = match self.registry.describe(name, &args) {
            Some(t) => {
                self.effective_risk(&turn, &scope, &t.name, t.risk, &args)
                    .await
            }
            None => {
                return json!({ "ok": false, "error": format!("unknown tool {name}") }).to_string()
            }
        };
        match self
            .execute_one(&turn, &call, args, scope, risk, None)
            .await
        {
            Ok(out) => external_tool_output(name, out),
            Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
        }
    }

    pub fn cancel(&self) {
        let mut i = self.inner.lock();
        if let Some(t) = &i.active {
            tracing::info!(turn = %t.turn_id, "cancel requested");
            t.cancel.cancel();
        }
        for (_, tx) in i.confirms.drain() {
            let _ = tx.send(false);
        }
        drop(i);
        crate::overlay::cancel_guide();
        let _ = crate::overlay::clear(&self.app);
    }

    pub fn confirm(&self, call_id: &str, approved: bool) -> AppResult<()> {
        let tx = self.inner.lock().confirms.remove(call_id);
        match tx {
            Some(tx) => {
                let _ = tx.send(approved);
                Ok(())
            }
            None => Err(AppError::not_found("Запрос подтверждения уже неактуален")),
        }
    }

    pub fn send(
        self: &Arc<Self>,
        text: String,
        attachments: Vec<String>,
        turn_id: Option<uuid::Uuid>,
        display_text: Option<String>,
    ) -> AppResult<SendResult> {
        self.start_turn_with_settings(
            text,
            attachments,
            None,
            false,
            None,
            None,
            Heard::Addressed,
            true,
            self.state().store.settings(),
            turn_id,
            CancellationToken::new(),
            display_text,
            None,
        )
    }

    pub(crate) fn continue_voice_in_text(self: &Arc<Self>, text: String) -> AppResult<SendResult> {
        let mut settings = self.state().store.settings();
        ai::use_auto_provider(&mut settings);
        self.start_turn_with_settings(
            text,
            Vec::new(),
            None,
            false,
            None,
            None,
            Heard::Addressed,
            true,
            settings,
            None,
            CancellationToken::new(),
            None,
            None,
        )
    }

    /// A request from another program (`jarvis.exe --ask`). Anyone on this
    /// computer can start one, so full control does not apply: every action
    /// that changes something is confirmed as if it were off.
    pub fn send_external(self: &Arc<Self>, text: String) -> AppResult<SendResult> {
        self.start_turn(
            text,
            Vec::new(),
            None,
            false,
            None,
            Some(false),
            Heard::Addressed,
            false,
            None,
        )
    }

    /// Launch an autonomous playbook/routine explicitly chosen by the user in JARVIS.
    /// Irreversible / external actions remain guarded by `still_confirmed`.
    pub fn send_routine(
        self: &Arc<Self>,
        text: String,
        autonomy: bool,
        display_text: Option<String>,
    ) -> AppResult<SendResult> {
        self.start_turn(
            text,
            Vec::new(),
            None,
            false,
            None,
            Some(autonomy),
            Heard::Addressed,
            false,
            display_text,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn start_turn(
        self: &Arc<Self>,
        text: String,
        attachments: Vec<String>,
        waiter: Option<oneshot::Sender<AppResult<String>>>,
        voice: bool,
        deltas: Option<mpsc::UnboundedSender<String>>,
        autonomy_override: Option<bool>,
        heard: Heard,
        consume_area: bool,
        display_text: Option<String>,
    ) -> AppResult<SendResult> {
        self.start_turn_with_settings(
            text,
            attachments,
            waiter,
            voice,
            deltas,
            autonomy_override,
            heard,
            consume_area,
            self.state().store.settings(),
            None,
            CancellationToken::new(),
            display_text,
            None,
        )
    }

    /// Add a picture of the user's screen to the request just made, so the
    /// model sees what is asked about in its first step instead of finding
    /// out it cannot and capturing it in a second one. Kept in memory only.
    async fn glance_at_screen(&self) {
        let island = self.state().island.hwnd();
        let shot = crate::platform::blocking(move || crate::tools::screen::glance(island)).await;
        let shots = match shot {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!("screen glance failed: {e}");
                return;
            }
        };
        let several = shots.len() > 1;
        let last = shots.len();
        let mut i = self.inner.lock();
        let Some(msg) = i.history.iter_mut().rev().find(|m| m.role == Role::User) else {
            return;
        };
        for (n, (shot, map)) in shots.into_iter().enumerate() {
            let what = match (several, n + 1 == last) {
                (false, _) => "экрана, который видит пользователь",
                (true, true) => "монитора, на котором мышь",
                (true, false) => "монитора с активным окном",
            };
            let note = format!(
                "\n\n[Ниже свежий снимок {what}: captureId={id}, {}×{}. Не делай новый: отмечай и нажимай по нему (space=\"image\", captureId={id}), текст называй в `text`.]",
                map.image_width,
                map.image_height,
                id = map.id,
            );
            msg.parts.push(Part::Text { text: note });
            msg.parts.push(Part::Image {
                data_url: shot.data_url,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start_turn_with_settings(
        self: &Arc<Self>,
        text: String,
        attachments: Vec<String>,
        waiter: Option<oneshot::Sender<AppResult<String>>>,
        voice: bool,
        deltas: Option<mpsc::UnboundedSender<String>>,
        autonomy_override: Option<bool>,
        heard: Heard,
        consume_area: bool,
        mut settings: Settings,
        turn_id: Option<uuid::Uuid>,
        cancel: CancellationToken,
        display_text: Option<String>,
        words: Option<String>,
    ) -> AppResult<SendResult> {
        if cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        let display_text = display_text
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let mut text = text.trim().to_string();
        let area_mgr = self.app.try_state::<Arc<crate::area::AreaManager>>();
        let has_pending_area = consume_area
            && !heard.may_be_silent()
            && area_mgr.as_ref().is_some_and(|m| m.has_pending());
        if text.is_empty() {
            if has_pending_area {
                text = "Посмотри на выделенную область экрана и помоги.".to_string();
            } else {
                return Err(AppError::invalid("Пустое сообщение"));
            }
        }
        if let Some(full) = autonomy_override {
            settings.agent.full_control = full;
        }
        if has_pending_area && !settings.privacy.allow_screen {
            return Err(AppError::PermissionDenied(
                "Снимки экрана выключены в настройках приватности".into(),
            ));
        }
        let client = ai::client_from_settings(&settings, &self.state().store)?;
        self.ensure_loaded();

        // Consume pending area only after permission and client checks succeed.
        let area = if has_pending_area {
            area_mgr.as_ref().and_then(|m| m.take_pending())
        } else {
            None
        };

        let (turn, conversation_id) = {
            let mut i = self.inner.lock();
            if i.active.is_some() {
                // Put the area back if the agent was busy so the user does not lose it.
                if let Some(a) = area {
                    if let Some(m) = area_mgr.as_ref() {
                        m.set_pending(a);
                    }
                }
                return Err(AppError::invalid(
                    "Джарвис уже выполняет задачу — дождитесь или остановите её",
                ));
            }
            // Overheard words, other programs and saved routines agree to
            // nothing in advance; a prompt with a label counts as its label.
            let full = settings.agent.full_control;
            let grants = if heard.may_be_silent() || autonomy_override.is_some() {
                Grants::nothing(full)
            } else {
                let own = words.or_else(|| display_text.clone());
                let own = own.as_deref().unwrap_or(&text);
                Grants::from_request(full, own, last_exchange(&i.history))
            };
            let t = Turn {
                grants: Mutex::new(grants),
                id: turn_id.unwrap_or_else(uuid::Uuid::new_v4).to_string(),
                cancel,
                attachments: Arc::new(attachments),
                area,
                settings,
                voice,
                deltas,
                heard,
                display_text,
            };
            i.active = Some(ActiveTurn {
                turn_id: t.id.clone(),
                cancel: t.cancel.clone(),
                acted: false,
                added: Some(Vec::new()),
            });
            if let Some(w) = waiter {
                i.waiters.insert(t.id.clone(), w);
            }
            (t, i.conversation_id.clone())
        };
        let result = SendResult {
            turn_id: turn.id.clone(),
            conversation_id: conversation_id.clone(),
        };

        let agent = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            agent.run_turn(turn, conversation_id, text, client).await;
        });
        Ok(result)
    }

    /// History window for the model: starts at a user message (never at an
    /// orphaned tool result) and keeps images only in the current turn.
    /// `turn_context` is attached to the request that started the turn, so
    /// everything before it — system prompt and history — stays the same
    /// prefix from step to step and turn to turn, and the provider's cache
    /// reads it instead of the model.
    fn context(
        &self,
        system: String,
        turn_context: &str,
        compact_offline: bool,
    ) -> Vec<ChatMessage> {
        let i = self.inner.lock();
        let h = &i.history;
        // The window moves in blocks: shifting by one message every turn
        // would change the prefix and defeat the cache each time. Small
        // offline models keep a shorter window so a few tool results cannot
        // evict the instructions from their 16k context.
        let (window, block) = if compact_offline {
            (16, 8)
        } else {
            (HISTORY_WINDOW, HISTORY_BLOCK)
        };
        let (request, start) = history_window(h, window, block);
        let current_turn_start = h.iter().rposition(is_request).unwrap_or(h.len());
        let keep_imgs: Vec<usize> = h
            .iter()
            .enumerate()
            .filter(|(idx, m)| *idx >= current_turn_start && m.has_images())
            .map(|(idx, _)| idx)
            .collect();
        let keep_tail: Vec<usize> = keep_imgs.into_iter().rev().take(2).collect();
        let mut out = vec![ChatMessage::text(Role::System, system)];
        let sent = request.into_iter().chain(start..h.len());
        for (idx, m) in sent.map(|i| (i, &h[i])) {
            if m.has_images() && !keep_tail.contains(&idx) {
                let mut m = m.clone();
                m.parts.retain(|p| matches!(p, Part::Text { .. }));
                m.parts.push(Part::Text {
                    text: " [изображение опущено]".into(),
                });
                out.push(m);
            } else {
                out.push(m.clone());
            }
        }
        if let Some(at) = out.iter().rposition(is_request) {
            let cut = if request.is_some() {
                "\n\n[Первые шаги этой задачи уже выполнены и здесь не показаны. Не начинай заново, продолжай с последнего результата.]"
            } else {
                ""
            };
            out[at].parts.push(Part::Text {
                text: format!("{cut}\n\n{turn_context}"),
            });
        }
        answer_dangling_calls(out)
    }

    fn push_history_sync(
        &self,
        conversation_id: &str,
        msg: ChatMessage,
        tool_title: Option<&str>,
        tool_ok: Option<bool>,
        persist: bool,
    ) {
        if let Some(work) = record_history_in_memory(
            &self.inner,
            conversation_id,
            msg,
            None,
            tool_title,
            tool_ok,
            persist,
        ) {
            persist_history_blocking(&self.state().store, work);
        }
    }

    async fn push_history(
        &self,
        conversation_id: &str,
        msg: ChatMessage,
        tool_title: Option<&str>,
        tool_ok: Option<bool>,
        persist: bool,
    ) {
        if msg.is_blank_answer() {
            return;
        }
        self.push_history_with_stored(conversation_id, msg, None, tool_title, tool_ok, persist)
            .await;
    }

    async fn push_history_with_stored(
        &self,
        conversation_id: &str,
        msg: ChatMessage,
        stored_override: Option<ChatMessage>,
        tool_title: Option<&str>,
        tool_ok: Option<bool>,
        persist: bool,
    ) {
        if let Some(work) = record_history_in_memory(
            &self.inner,
            conversation_id,
            msg,
            stored_override,
            tool_title,
            tool_ok,
            persist,
        ) {
            let store = self.state().store.clone();
            if let Err(e) =
                tokio::task::spawn_blocking(move || persist_history_blocking(&store, work)).await
            {
                tracing::warn!("history write task failed: {e}");
            }
        }
    }

    async fn run_turn(
        self: Arc<Self>,
        turn: Turn,
        conversation_id: String,
        text: String,
        client: OpenAiCompatible,
    ) {
        let started = Instant::now();
        let visible_text = turn.display_text.as_deref().unwrap_or(&text);
        self.emit(AgentEvent::TurnStarted {
            turn_id: turn.id.clone(),
            conversation_id: conversation_id.clone(),
            user_text: visible_text.to_string(),
            voice: turn.voice,
            ambient: turn.heard.may_be_silent(),
            area: turn.area.as_ref().map(crate::area::PendingArea::preview),
        });
        let persist = turn.settings.privacy.store_history;
        let store = self.state().store.clone();
        if persist {
            let store = store.clone();
            let conv = conversation_id.clone();
            let turn_id = turn.id.clone();
            let req_text = visible_text.to_string();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = store.create_conversation(&conv);
                let _ = store.task_started(&turn_id, &conv, &req_text);
            })
            .await;
        }
        let user = build_user_message_async(
            text.clone(),
            Arc::clone(&turn.attachments),
            turn.area.clone(),
        )
        .await;
        let stored_user = turn
            .display_text
            .as_deref()
            .map(|shown| ChatMessage::text(Role::User, shown.to_string()));
        if turn.heard.may_be_silent() {
            // Kept in memory for the model; on disk only if it answers.
            self.inner.lock().deferred_user = persist.then(|| {
                (
                    conversation_id.clone(),
                    stored_user.unwrap_or_else(|| user.clone()),
                )
            });
            self.push_history(&conversation_id, user, None, None, false)
                .await;
        } else {
            self.push_history_with_stored(&conversation_id, user, stored_user, None, None, persist)
                .await;
        }

        let mut steps = 0u32;
        let outcome = self
            .turn_loop(&turn, &conversation_id, &client, &mut steps)
            .await;
        // Words added in the last instant of a turn that took a short path.
        let mut outcome = outcome;
        while matches!(outcome, Ok(false))
            && self
                .hand_added(&turn, &conversation_id, &mut String::new(), true)
                .await
        {
            outcome = self
                .turn_loop(&turn, &conversation_id, &client, &mut steps)
                .await;
        }
        let ignored = matches!(outcome, Ok(true));
        if ignored {
            // Not meant for JARVIS: forget the words as if never heard.
            let mut i = self.inner.lock();
            i.deferred_user = None;
            if i.history.last().is_some_and(|m| m.role == Role::User) {
                i.history.pop();
            }
        } else {
            self.inner.lock().deferred_user = None;
        }
        let outcome = outcome.map(|_| ());
        crate::tools::control::end();
        if matches!(outcome, Err(AppError::Cancelled)) || crate::overlay::is_guide_active() {
            let _ = crate::overlay::clear(&self.app);
        } else {
            crate::overlay::cursor_hide(&self.app);
        }

        let (status, error, error_code, retry_after_secs) = match &outcome {
            Ok(()) if ignored => ("ignored", None, None, None),
            Ok(()) => ("completed", None, None, None),
            Err(AppError::Cancelled) => ("cancelled", None, None, None),
            Err(e) => (
                "failed",
                Some(e.to_string()),
                Some(e.code()),
                e.retry_after_secs(),
            ),
        };
        if persist {
            let store = store.clone();
            let turn_id = turn.id.clone();
            let err = error.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = store.task_finished(&turn_id, status, steps, err.as_deref());
            })
            .await;
        }
        tracing::info!(turn = %turn.id, status, steps, ms = started.elapsed().as_millis() as u64, "turn finished");
        if outcome.is_err() {
            // Record that the requested actions did not happen.
            let unanswered: Vec<ToolCall> = {
                let i = self.inner.lock();
                match i
                    .history
                    .iter()
                    .rposition(|m| m.role == Role::Assistant && !m.tool_calls.is_empty())
                {
                    Some(pos) => {
                        let done: HashSet<&str> = i.history[pos + 1..]
                            .iter()
                            .filter_map(|m| m.tool_call_id.as_deref())
                            .collect();
                        i.history[pos]
                            .tool_calls
                            .iter()
                            .filter(|c| !done.contains(c.id.as_str()))
                            .cloned()
                            .collect()
                    }
                    None => Vec::new(),
                }
            };
            for call in unanswered {
                let title = self.title_for(&call);
                self.push_history(
                    &conversation_id,
                    ChatMessage::tool_result(&call.id, NOT_EXECUTED),
                    Some(&title),
                    Some(false),
                    persist,
                )
                .await;
            }
        }
        let final_text = {
            let i = self.inner.lock();
            i.history
                .iter()
                .rev()
                .find(|m| m.role == Role::Assistant && !m.joined_text().trim().is_empty())
                .map(ChatMessage::joined_text)
        };
        let (pending, pending_msgs, waiter) = {
            let mut i = self.inner.lock();
            if !ignored {
                let turn_start = i.history.iter().rposition(is_request).unwrap_or(0);
                compact_completed_turn(&mut i.history, turn_start);
            }
            i.active = None;
            i.confirms.clear();
            (
                std::mem::take(&mut i.pending_reports),
                std::mem::take(&mut i.pending_messages),
                i.waiters.remove(&turn.id),
            )
        };
        if let Some(w) = waiter {
            let _ = w.send(match &outcome {
                Ok(()) if ignored => Ok(SILENT.to_string()),
                Ok(()) => Ok(final_text.unwrap_or_default()),
                Err(e) => Err(AppError::internal(e.to_string())),
            });
        }
        self.emit(AgentEvent::TurnFinished {
            turn_id: turn.id.clone(),
            status,
            error,
            error_code,
            retry_after_secs,
        });
        for m in pending_msgs {
            self.push_history(&conversation_id, m, None, None, persist)
                .await;
        }
        for (text, ok) in pending {
            self.post_report_async(text, ok).await;
        }
    }

    /// Today's plan for the first addressed turn of the day, once a day.
    async fn morning_brief(&self, turn: &Turn) -> Option<String> {
        if !turn.settings.agent.morning_brief || turn.heard.may_be_silent() {
            return None;
        }
        let store = self.state().store.clone();
        let planner = self
            .app
            .try_state::<Arc<crate::planner::Planner>>()
            .map(|p| Arc::clone(&*p));
        let reminders = self
            .app
            .try_state::<Arc<crate::reminders::Reminders>>()
            .map(|r| Arc::clone(&*r));
        tokio::task::spawn_blocking(move || {
            let now = chrono::Local::now().naive_local();
            if !crate::brief::due(now, store.kv_get(crate::brief::KV_LAST).as_deref()) {
                return None;
            }
            let events = planner
                .and_then(|p| p.day(now.date()).ok())
                .unwrap_or_default();
            let reminders = reminders.map(|r| r.list()).unwrap_or_default();
            let _ = store.kv_set(
                crate::brief::KV_LAST,
                &crate::brief::brief_day(now).format("%Y-%m-%d").to_string(),
            );
            Some(crate::brief::block(now, &events, &reminders))
        })
        .await
        .ok()
        .flatten()
    }

    /// What was said and read in this conversation, and what is remembered.
    async fn said_and_remembered(&self) -> String {
        let mut seen: String = {
            let i = self.inner.lock();
            i.history
                .iter()
                .filter(|m| matches!(m.role, Role::User | Role::Tool))
                .map(|m| m.joined_text() + "\n")
                .collect()
        };
        let store = self.state().store.clone();
        if let Ok(Ok(memories)) = tokio::task::spawn_blocking(move || store.memories()).await {
            for m in memories {
                seen += &m.text;
                seen.push('\n');
            }
        }
        seen
    }

    /// `Ok(true)`: an ambient turn the model judged not meant for JARVIS.
    async fn turn_loop(
        &self,
        turn: &Turn,
        conversation_id: &str,
        client: &OpenAiCompatible,
        steps: &mut u32,
    ) -> AppResult<bool> {
        let persist = turn.settings.privacy.store_history;
        let compact_offline = crate::store::settings::is_compact_offline_model(&client.model);
        let trained = crate::store::settings::is_trained_model(&client.model);
        let light = crate::store::settings::is_light_model(&client.model);
        let mut request = self
            .inner
            .lock()
            .history
            .last()
            .map(ChatMessage::joined_text)
            .unwrap_or_default();
        let mut failed: Vec<(String, Value)> = Vec::new();
        // Fast-path & pure-knowledge routing run BEFORE local-model probing,
        // DB context queries, and tool schema assembly so zero-token commands
        // execute with near-zero overhead.
        if turn.attachments.is_empty() && turn.area.is_none() {
            let text = request.clone();
            if compact_offline && fast::offline_web_request(&text) {
                let answer = if turn.settings.persona.address == "vy" {
                    "В офлайн-режиме я не могу проверить интернет. Для свежих данных включите онлайн-режим.".to_string()
                } else {
                    "В офлайн-режиме я не могу проверить интернет. Для свежих данных включи онлайн-режим.".to_string()
                };
                if let Some(tx) = turn.deltas.as_ref() {
                    let _ = tx.send(answer.clone());
                }
                self.emit(AgentEvent::TextDelta {
                    turn_id: turn.id.clone(),
                    text: answer.clone(),
                });
                self.push_history(
                    conversation_id,
                    ChatMessage::text(Role::Assistant, answer),
                    None,
                    None,
                    persist,
                )
                .await;
                return Ok(false);
            }
            if let Some(cmd) = fast::command(&text) {
                match cmd {
                    fast::Fast::Reply(answer) if !turn.heard.may_be_silent() => {
                        if let Some(tx) = &turn.deltas {
                            let _ = tx.send(answer.clone());
                        }
                        self.emit(AgentEvent::TextDelta {
                            turn_id: turn.id.clone(),
                            text: answer.clone(),
                        });
                        self.push_history(
                            conversation_id,
                            ChatMessage::text(Role::Assistant, answer),
                            None,
                            None,
                            persist,
                        )
                        .await;
                        return Ok(false);
                    }
                    fast::Fast::SmallTalk(emote) if !turn.heard.may_be_silent() => {
                        let _ =
                            self.app
                                .emit_to(crate::platform::island::LABEL, "island:emote", emote);
                        if compact_offline {
                            let answer = fast::small_talk_answer(&text, emote);
                            if let Some(tx) = turn.deltas.as_ref() {
                                let _ = tx.send(answer.clone());
                            }
                            self.emit(AgentEvent::TextDelta {
                                turn_id: turn.id.clone(),
                                text: answer.clone(),
                            });
                            self.push_history(
                                conversation_id,
                                ChatMessage::text(Role::Assistant, answer),
                                None,
                                None,
                                persist,
                            )
                            .await;
                            return Ok(false);
                        }
                        return self
                            .run_fast_turn(
                                FastTurnKind::SmallTalk,
                                turn,
                                conversation_id,
                                client,
                                steps,
                            )
                            .await;
                    }
                    fast::Fast::Call(call) => {
                        *steps += 1;
                        let mut req_msg = ChatMessage::text(Role::Assistant, "");
                        req_msg.tool_calls.push(call.clone());
                        self.push_history(conversation_id, req_msg, None, None, persist)
                            .await;
                        self.emit(AgentEvent::Phase {
                            turn_id: turn.id.clone(),
                            phase: "acting",
                        });
                        let history = self.state().history.clone();
                        let (tool, args) = (call.name.clone(), call.arguments.clone());
                        let _ = crate::platform::blocking(move || {
                            crate::tools::quick::leave_jarvis(&history, &tool, &args);
                            Ok(())
                        })
                        .await;
                        let batch = self.execute_calls(turn, &[call], None).await;
                        if !batch.cancelled {
                            self.learn_from(turn, &text, &mut failed, &batch.results)
                                .await;
                        }
                        for (call, result) in batch.results {
                            let title = self.title_for(&call);
                            let output = match result {
                                Ok(out) => out,
                                Err(AppError::Cancelled) => return Err(AppError::Cancelled),
                                Err(e) => ToolOutput::fail(e.to_string(), json!({})),
                            };
                            let body =
                                json!({"ok":output.ok,"summary":output.summary,"data":output.data});
                            self.push_history(
                                conversation_id,
                                ChatMessage::tool_result(&call.id, body.to_string()),
                                Some(&title),
                                Some(output.ok),
                                persist,
                            )
                            .await;
                            if batch.cancelled || turn.cancel.is_cancelled() {
                                return Err(AppError::Cancelled);
                            }
                            let answer = if output.ok {
                                Some(fast::answer(
                                    &call.name,
                                    &call.arguments,
                                    &output.summary,
                                    &output.data,
                                ))
                            } else if call.name == "media_control" {
                                Some(fast::media_failure(&output.data))
                            } else {
                                None
                            };
                            if let Some(answer) = answer {
                                let action = serde_json::from_str::<Value>(&call.arguments)
                                    .ok()
                                    .and_then(|a| a.get("action")?.as_str().map(str::to_string));
                                let quiet = output.ok
                                    && call.name == "media_control"
                                    && action.as_deref() != Some("status");
                                if let Some(tx) = turn.deltas.as_ref().filter(|_| !quiet) {
                                    let _ = tx.send(answer.clone());
                                }
                                self.emit(AgentEvent::TextDelta {
                                    turn_id: turn.id.clone(),
                                    text: answer.clone(),
                                });
                                self.push_history(
                                    conversation_id,
                                    ChatMessage::text(Role::Assistant, answer),
                                    None,
                                    None,
                                    persist,
                                )
                                .await;
                                return Ok(false);
                            }
                        }
                        if batch.cancelled || turn.cancel.is_cancelled() {
                            return Err(AppError::Cancelled);
                        }
                    }
                    _ => {}
                }
            } else if !turn.heard.may_be_silent() && fast::is_pure_knowledge_question(&text) {
                return self
                    .run_fast_turn(
                        FastTurnKind::Knowledge,
                        turn,
                        conversation_id,
                        client,
                        steps,
                    )
                    .await;
            }
        }
        // Backups take over a step when the main model is unavailable; the
        // switch lasts for the rest of the turn.
        let mut client = client.clone();
        let mut backups: Option<std::vec::IntoIter<(String, OpenAiCompatible)>> = None;
        let mut first_error: Option<AppError> = None;
        let mut on_backup = false;
        crate::tools::screen::aim_for_model(&client);
        let mut specs = self.registry.specs();
        // Only the instant commands aim by the cursor or by a spoken name.
        specs.retain(|s| crate::tools::offered(&s.name));
        if !crate::tools::web::can_search(&client) {
            specs.retain(|s| !matches!(s.name.as_str(), "web_search" | "web_fetch"));
        }
        if crate::brain::root(&turn.settings).is_none() {
            specs.retain(|s| !s.name.starts_with("brain_"));
        }
        // Only a spoken request: a typed one has the Jarvis chat in front.
        if turn.voice
            && turn.area.is_none()
            && turn.attachments.is_empty()
            && turn.settings.privacy.allow_screen
            && ai::sees_pictures(&client.base_url)
            && looks_at_screen(&request)
        {
            self.glance_at_screen().await;
        }
        if compact_offline {
            specs.retain(|s| crate::tools::offered_offline(&client.model, &s.name));
            for spec in &mut specs {
                compact_offline_spec(spec);
            }
        } else {
            for spec in &mut specs {
                compact_online_spec(spec);
            }
        }
        let local_probe = self
            .probe_local_model(
                &turn.settings.provider.preset,
                &client.base_url,
                &client.model,
            )
            .await;
        if let Some(p) = &local_probe {
            if let Some(ctx) = p
                .context
                .loaded
                .or(p.context.model_max)
                .filter(|&c| c < p.context.needed)
            {
                let have_k = (ctx as f64 / 1000.0).round() as u64;
                let need_k = (p.context.needed as f64 / 1000.0).round() as u64;
                let fix = p
                    .notes
                    .iter()
                    .find(|n| n.contains("Context") || n.contains("контекст"))
                    .cloned()
                    .unwrap_or_default();
                self.warn_once(
                    &client.base_url,
                    &client.model,
                    format!(
                        "Контекст модели «{}» (~{have_k}k) меньше нужных ~{need_k}k. {fix}",
                        client.model
                    ),
                );
            }
            if p.tools == ai::probe::Capability::No {
                specs.clear();
                self.warn_once(
                    &client.base_url,
                    &client.model,
                    format!("Модель «{}» не умеет вызывать инструменты — Джарвис сможет только болтать.", client.model),
                );
            }
        }
        let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
        // Gathered once: the same text on every step keeps the cache warm.
        let home = self
            .app
            .try_state::<Arc<crate::mcp::Hub>>()
            .and_then(|h| h.home());
        let mut extra = String::new();
        if turn.settings.agent.self_learning {
            let store = self.state().store.clone();
            let now = chrono::Local::now();
            if let Ok(Some(line)) =
                tokio::task::spawn_blocking(move || crate::learn::habits::summary(&store, now))
                    .await
            {
                extra.push_str(&line);
            }
        }
        if let Some(line) = home
            .as_ref()
            .and_then(|h| crate::mcp::home::now_block(h, chrono::Utc::now()))
        {
            extra.push_str(&line);
        }
        if let Some(line) = self.morning_brief(turn).await {
            extra.push_str(&line);
        }
        {
            let front = crate::platform::winmgr::foreground_window()
                .map(|w| w.title)
                .unwrap_or_default();
            let asked = {
                let i = self.inner.lock();
                i.history
                    .iter()
                    .rev()
                    .find(|m| m.role == Role::User)
                    .map(|m| m.joined_text())
                    .unwrap_or_default()
            };
            // A guide to a script is no help to a model that can't run one:
            // it called the tool it was not given, again and again.
            let small = prompt::small_program_guide(&asked, &front);
            extra.push_str(&match names.contains(&"computer_do") {
                false => String::new(),
                true if light && !small.is_empty() => light::figma_guide(),
                true if compact_offline => small.into(),
                true => prompt::program_guide(&asked, &front).into(),
            });
            if compact_offline {
                let today = chrono::Local::now().date_naive();
                extra.push_str(&prompt::days_ahead(&asked, today));
            }
            extra.push_str(&crate::ask::pointed_block());
        }
        let turn_context = prompt::turn_context(
            &turn.settings,
            &self.state().history,
            turn.heard,
            &extra,
            turn.voice.then(|| {
                if light {
                    light::VOICE
                } else {
                    prompt::voice_note()
                }
            }),
        );
        let skills_index = self
            .app
            .state::<Arc<crate::skills::SkillStore>>()
            .index_entries();
        let vision_model = ai::vision_model(&turn.settings);
        // On its own, JARVIS may take a long road; circles are caught by
        // `LoopGuard` long before this.
        let max_steps = if turn.settings.agent.full_control && !compact_offline {
            turn.settings.agent.max_steps.max(AUTONOMOUS_STEPS)
        } else {
            turn.settings.agent.max_steps.max(1)
        };
        let memories = {
            let store = self.state().store.clone();
            tokio::task::spawn_blocking(move || store.memories().unwrap_or_default())
                .await
                .unwrap_or_default()
        };
        let system = {
            let lessons = if turn.settings.agent.self_learning {
                crate::learn::cached()
            } else {
                Vec::new()
            };
            let mut system = match light {
                true => light::system_prompt(&turn.settings, &memories),
                false => prompt::system_prompt(&prompt::PromptInputs {
                    settings: &turn.settings,
                    memories: &memories,
                    lessons: &lessons,
                    skills: &skills_index,
                    tools: &names,
                    home: home.as_ref(),
                    voice: turn.voice,
                    compact: compact_offline,
                }),
            };
            if names.contains(&"brain_search") {
                system.push_str(&crate::brain::prompt_block(&turn.settings));
            }
            system
        };
        let mut call_counts: HashMap<(String, String), u32> = HashMap::new();
        let mut last_failed: Option<(String, String)> = None;
        let mut guard = loop_guard::LoopGuard::default();
        let mut stuck = false;
        let mut progress = finish::Progress::default();
        // Told to the model with the next step only, never kept.
        let mut note: Option<String> = None;
        // The reply being checked against the request, not given to the user yet.
        let mut audited: Option<ChatMessage> = None;

        let mut has_explanation_crop = false;
        loop {
            if *steps > max_steps {
                return Err(AppError::internal(format!(
                    "Остановился после {} шагов, чтобы не зациклиться. Уточните задачу или разбейте её на части.",
                    steps
                )));
            }
            let wrapping_up = *steps >= max_steps || stuck;
            *steps += 1;
            if self
                .hand_added(turn, conversation_id, &mut request, false)
                .await
            {
                // The reply being checked knows nothing of the new words.
                audited = None;
                note = None;
            }
            self.emit(AgentEvent::Phase {
                turn_id: turn.id.clone(),
                phase: "thinking",
            });

            let mut messages = self.context(system.clone(), &turn_context, compact_offline);
            if stuck {
                messages.push(ChatMessage::text(
                    Role::User,
                    "[Служебное завершение] Одни и те же вызовы повторяются с тем же результатом — дальше так ничего не изменится. Не вызывай инструменты: коротко скажи, что получилось, что нет и почему, и что можно сделать иначе.",
                ));
            } else if let Some(note) = note.take().filter(|_| !wrapping_up) {
                messages.push(ChatMessage::text(Role::User, note));
            } else if wrapping_up {
                messages.push(ChatMessage::text(
                    Role::User,
                    "[Служебное завершение] Достигнут лимит шагов. Не вызывай инструменты: коротко подведи итог — что уже выполнено, а что осталось сделать.",
                ));
            }
            let auditing = audited.is_some();
            let has_images = messages.iter().any(ChatMessage::has_images);
            let use_vision = !vision_model.is_empty() && has_images;
            if has_images
                && !use_vision
                && local_probe
                    .as_ref()
                    .is_some_and(|p| p.vision == ai::probe::Capability::No)
            {
                let hint = format!(
                    "Модель «{}» не видит изображения, поэтому я не могу разобрать экран или картинку. Выберите модель с картинками (например Qwen-VL) или укажите её в Настройках → «Модель» → «Модель для экрана».",
                    client.model
                );
                if let Some(tx) = &turn.deltas {
                    let _ = tx.send(hint.clone());
                }
                self.emit(AgentEvent::TextDelta {
                    turn_id: turn.id.clone(),
                    text: hint.clone(),
                });
                self.push_history(
                    conversation_id,
                    ChatMessage::text(Role::Assistant, hint),
                    None,
                    None,
                    persist,
                )
                .await;
                return Ok(false);
            }
            let vision_no_tools = if use_vision && !on_backup {
                self.probe_local_model(
                    &turn.settings.provider.preset,
                    &client.base_url,
                    vision_model,
                )
                .await
                .is_some_and(|p| p.tools == ai::probe::Capability::No)
            } else {
                false
            };
            let active_specs: &[crate::ai::types::ToolSpec] = if wrapping_up || vision_no_tools {
                &[]
            } else {
                &specs
            };
            let max_out = if compact_offline {
                // A drawing or a letter in a tool call takes more than a reply.
                Some(if trained && finish::is_command(&request) {
                    2048
                } else {
                    512
                })
            } else if wrapping_up {
                Some(600)
            } else if finish::is_command(&request) {
                // Room for a letter, a table or a drawing in a tool call:
                // cut off in the middle, the whole call is lost.
                Some(8192)
            } else if turn.voice {
                Some(1024)
            } else {
                Some(2560)
            };
            // Asked to do something, the model may answer with a refusal or
            // with advice: that is not said before it has been judged
            // (`finish`). A long text goes out as it comes.
            let held: Arc<Mutex<String>> = Arc::default();
            let holds_reply = (!compact_offline || trained)
                && !turn.heard.may_be_silent()
                && finish::is_command(&request);
            let completion = loop {
                let model = if use_vision && !on_backup {
                    client.with_model(vision_model)
                } else {
                    client.clone()
                };
                let turn_id = turn.id.clone();
                let app = self.app.clone();
                let deltas = turn.deltas.clone();
                // Only the first answer of an ambient turn may be silence.
                let mut gate =
                    (turn.heard.may_be_silent() && *steps == 1).then(SilenceGate::default);
                let produced = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let produced_in = produced.clone();
                held.lock().clear();
                let held_in = held.clone();
                let mut holding = holds_reply;
                let res = model
                    .complete(
                        &messages,
                        active_specs,
                        &turn.cancel,
                        max_out,
                        move |d| match d {
                            StreamDelta::Text(t) => {
                                produced_in.store(true, std::sync::atomic::Ordering::Relaxed);
                                let t = match gate.as_mut() {
                                    Some(g) => g.push(&t),
                                    None => t,
                                };
                                if t.is_empty() {
                                    return;
                                }
                                let t = if holding {
                                    let mut h = held_in.lock();
                                    h.push_str(&t);
                                    if auditing || h.chars().count() <= HELD_REPLY {
                                        return;
                                    }
                                    holding = false;
                                    std::mem::take(&mut *h)
                                } else {
                                    t
                                };
                                if let Some(tx) = &deltas {
                                    let _ = tx.send(t.clone());
                                }
                                let _ = app.emit(
                                    EVT_AGENT,
                                    AgentEvent::TextDelta {
                                        turn_id: turn_id.clone(),
                                        text: t,
                                    },
                                );
                            }
                            StreamDelta::Waiting(seconds) => {
                                let _ = app.emit(
                                    EVT_AGENT,
                                    AgentEvent::Waiting {
                                        turn_id: turn_id.clone(),
                                        seconds,
                                    },
                                );
                            }
                            StreamDelta::ToolCallStarted { .. } => {
                                produced_in.store(true, std::sync::atomic::Ordering::Relaxed)
                            }
                        },
                    )
                    .await;
                match res {
                    Ok(c) => break c,
                    // The work is done and answered; only the check of it has
                    // failed. The answer goes out as it was.
                    Err(e) if auditing && !turn.cancel.is_cancelled() => {
                        tracing::warn!("the check before the answer failed: {e}");
                        break Completion {
                            message: ChatMessage::text(Role::Assistant, SILENT),
                            usage: None,
                            finish_reason: None,
                            first_token_ms: None,
                        };
                    }
                    Err(AppError::Unsupported(_))
                        if has_images
                            && has_explanation_crop
                            && !ai::gemini::is_gemini_url(&model.base_url) =>
                    {
                        let hint = crate::tools::screen::EXPLANATION_VISION_HINT;
                        if let Some(tx) = &turn.deltas {
                            let _ = tx.send(hint.into());
                        }
                        self.emit(AgentEvent::TextDelta {
                            turn_id: turn.id.clone(),
                            text: hint.into(),
                        });
                        self.push_history(
                            conversation_id,
                            ChatMessage::text(Role::Assistant, hint),
                            None,
                            None,
                            persist,
                        )
                        .await;
                        return Ok(false);
                    }
                    Err(e)
                        if ai::can_fallback(&turn.settings, &model, &e)
                            && !produced.load(std::sync::atomic::Ordering::Relaxed)
                            && !turn.cancel.is_cancelled() =>
                    {
                        if backups.is_none() {
                            let settings = turn.settings.clone();
                            let store = self.state().store.clone();
                            let primary = client.clone();
                            let list = tokio::task::spawn_blocking(move || {
                                ai::fallback_clients(&settings, &store, &primary)
                            })
                            .await
                            .unwrap_or_default();
                            backups = Some(list.into_iter());
                        }
                        let Some((label, next)) = backups.as_mut().and_then(Iterator::next) else {
                            return Err(ai::worth_telling(first_error, e));
                        };
                        tracing::warn!(from = %model.model, to = %next.model, "model failed, switching to backup: {e}");
                        self.fallback_notice(&label);
                        first_error.get_or_insert(e);
                        client = next;
                        on_backup = true;
                        crate::tools::screen::aim_for_model(&client);
                    }
                    Err(AppError::Provider(msg))
                        if has_images && msg.to_lowercase().contains("vision")
                            || has_images && msg.to_lowercase().contains("image") =>
                    {
                        return Err(AppError::Provider(format!(
                            "Модель «{}» не принимает изображения. Выберите модель с картинками или заполните поле «Модель для экрана» в Настройках → «Модель».",
                            model.model
                        )));
                    }
                    Err(AppError::Provider(msg))
                        if !active_specs.is_empty()
                            && msg.to_lowercase().contains("does not support tools") =>
                    {
                        return Err(AppError::Provider(format!(
                            "Модель «{}» не поддерживает вызов инструментов — выберите модель с поддержкой tools в Настройках → «Модель».",
                            model.model
                        )));
                    }
                    Err(e) => return Err(e),
                }
            };
            let mut msg = completion.message;
            // The small model's drawings and names are checked before anybody
            // sees them: the chat keeps what was really done.
            let mut refused: HashMap<String, String> = HashMap::new();
            if trained && !msg.tool_calls.is_empty() {
                let seen = self.said_and_remembered().await;
                for call in &mut msg.tool_calls {
                    if let Some(why) = mend::mend(call, &request, &seen) {
                        refused.insert(call.id.clone(), why);
                    }
                }
            }
            let original_calls = msg.tool_calls.clone();
            let held = std::mem::take(&mut *held.lock());
            if let Some(checked) = audited.take() {
                let text = msg.joined_text();
                if original_calls.is_empty() && (text.trim().is_empty() || is_silent(&text)) {
                    // Nothing was left to do: the reply stands. A reply in
                    // words is a better one and takes its place below.
                    let text = checked.joined_text();
                    self.stream_text(turn, &text);
                    self.persist_only(conversation_id, checked, persist).await;
                    if self
                        .hand_added(turn, conversation_id, &mut request, true)
                        .await
                    {
                        continue;
                    }
                    return Ok(false);
                }
                tracing::info!(turn = %turn.id, "the check found work left to do");
            }
            let mut calls = original_calls.clone();
            retain_offered_calls(&mut calls, active_specs);
            if turn.heard.may_be_silent()
                && *steps == 1
                && original_calls.is_empty()
                && is_silent(&msg.joined_text())
            {
                tracing::info!(turn = %turn.id, "ambient words judged not meant for JARVIS");
                return Ok(true);
            }
            if is_silent(&msg.joined_text()) {
                // Silence after acting (or with tools) is no answer to keep.
                msg.parts.retain(|p| !matches!(p, Part::Text { .. }));
            }
            let reply = msg.joined_text();
            if original_calls.is_empty() {
                let sure = !turn.heard.may_be_silent() || progress.acted();
                let may_push = !active_specs.is_empty() && *steps < max_steps && sure;
                let mut nudge = None;
                // A small model has no eyes for a second look, and a silent
                // check only confuses it.
                if may_push
                    && !compact_offline
                    && !held.is_empty()
                    && progress.wants_look(&request, &reply)
                {
                    let eyes = if !on_backup && !vision_model.is_empty() {
                        client.with_model(vision_model)
                    } else {
                        client.clone()
                    };
                    match self.look_at_result(turn, &eyes, &request, &reply).await {
                        verdict::Verdict::Missing(what) => nudge = Some(progress.refute(&what)),
                        verdict::Verdict::Seen => progress.seen(),
                        verdict::Verdict::Unclear => {}
                    }
                    if turn.cancel.is_cancelled() {
                        return Err(AppError::Cancelled);
                    }
                }
                if may_push && nudge.is_none() {
                    nudge = progress
                        .before_finishing(&request, &reply)
                        .filter(|n| !(compact_offline && n.audit));
                }
                // What was not said yet stays unsaid, and out of the chat.
                let unsaid = !held.is_empty() && nudge.is_some();
                if unsaid && nudge.as_ref().is_some_and(|n| n.audit) {
                    audited = Some(msg.clone());
                }
                let checked = nudge.as_ref().is_some_and(|n| n.audit && !unsaid);
                if !unsaid {
                    self.stream_text(turn, &held);
                }
                self.push_history(conversation_id, msg, None, None, persist && !unsaid)
                    .await;
                // Already said: too late for a silent check of it.
                if let Some(n) = nudge.filter(|_| !checked) {
                    tracing::info!(turn = %turn.id, audit = n.audit, "the work is not confirmed, one more look");
                    note = Some(n.note);
                    continue;
                }
                if self
                    .hand_added(turn, conversation_id, &mut request, true)
                    .await
                {
                    continue;
                }
                return Ok(false);
            }
            self.stream_text(turn, &held);
            self.push_history(conversation_id, msg, None, None, persist)
                .await;
            if let Some(t) = self.inner.lock().active.as_mut() {
                t.acted = true;
            }
            self.emit(AgentEvent::Phase {
                turn_id: turn.id.clone(),
                phase: "acting",
            });

            let vision = if let Some(gemini) =
                ai::gemini_vision_client(&client, if on_backup { "" } else { vision_model })
            {
                Some(ToolVision::Gemini(Box::new(gemini)))
            } else if !on_backup && calls.iter().any(|call| call.name == "screen_capture") {
                let no_vision = if vision_model.is_empty() {
                    local_probe
                        .as_ref()
                        .is_some_and(|p| p.vision == ai::probe::Capability::No)
                } else {
                    self.probe_local_model(
                        &turn.settings.provider.preset,
                        &client.base_url,
                        vision_model,
                    )
                    .await
                    .is_some_and(|p| p.vision == ai::probe::Capability::No)
                };
                no_vision.then_some(ToolVision::Unsupported)
            } else {
                None
            };
            calls.retain(|c| !refused.contains_key(&c.id));
            let batch = self.execute_calls(turn, &calls, vision.as_ref()).await;
            let cancelled = batch.cancelled || turn.cancel.is_cancelled();
            let mut valid_by_id: HashMap<String, (ToolCall, AppResult<ToolOutput>)> = batch
                .results
                .into_iter()
                .map(|(call, result)| (call.id.clone(), (call, result)))
                .collect();
            for call in original_calls.iter().filter(|_| !cancelled) {
                if let Some(why) = refused.remove(&call.id) {
                    valid_by_id
                        .insert(call.id.clone(), (call.clone(), Err(AppError::invalid(why))));
                }
            }
            // Keep the protocol complete for calls the model invented outside
            // this turn's tool set, but make their refusal explicit so the
            // next step can choose an offered tool instead of disappearing.
            let results: Vec<(ToolCall, AppResult<ToolOutput>)> = original_calls
                .iter()
                .filter_map(|call| {
                    valid_by_id.remove(&call.id).or_else(|| {
                        (!cancelled).then(|| {
                            (
                                call.clone(),
                                Err(AppError::invalid(format!(
                                    "Инструмент «{}» недоступен в этом режиме или на этом шаге",
                                    call.name
                                ))),
                            )
                        })
                    })
                })
                .collect();
            if !cancelled {
                self.learn_from(turn, &request, &mut failed, &results).await;
            }
            let mut images = Vec::new();
            let mut step_results: Vec<(String, String, String)> = Vec::with_capacity(results.len());
            for (call, res) in &results {
                progress.note(&call.name, res);
                let key = (call.name.clone(), call.arguments.clone());
                let repeat_count = {
                    let entry = call_counts.entry(key.clone()).or_insert(0);
                    *entry += 1;
                    *entry
                };
                let is_fail = matches!(res, Ok(out) if !out.ok) || res.is_err();
                let same_fail = is_fail && last_failed.as_ref().is_some_and(|prev| prev == &key);
                if is_fail {
                    last_failed = Some(key);
                } else {
                    last_failed = None;
                }
                let loop_note = (repeat_count >= 3 || same_fail).then_some(
                    "Повторный одинаковый вызов: смени подход, параметры или инструмент.",
                );
                let (content, title, ok) = match res {
                    Ok(out) => {
                        if !out.images.is_empty()
                            && call.name == "screen_capture"
                            && serde_json::from_str::<Value>(&call.arguments)
                                .is_ok_and(|args| args["explanation_question"].is_string())
                        {
                            has_explanation_crop = true;
                        }
                        images.extend(out.images.iter().cloned().map(|u| (call.name.clone(), u)));
                        let mut body =
                            json!({ "ok": out.ok, "summary": out.summary, "data": out.data });
                        if let Some(note) = loop_note {
                            body["loop_warning"] = json!(note);
                        }
                        if light {
                            light::slim(&mut body);
                        }
                        (
                            truncate_chars(
                                &body.to_string(),
                                if compact_offline {
                                    4_000
                                } else {
                                    MAX_TOOL_RESULT
                                },
                            ),
                            self.title_for(call),
                            out.ok,
                        )
                    }
                    Err(e) => {
                        let mut body =
                            json!({ "ok": false, "error": e.to_string(), "code": e.code() });
                        if let Some(note) = loop_note {
                            body["loop_warning"] = json!(note);
                        }
                        (body.to_string(), self.title_for(call), false)
                    }
                };
                step_results.push((call.name.clone(), call.arguments.clone(), content.clone()));
                self.push_history(
                    conversation_id,
                    ChatMessage::tool_result(&call.id, content),
                    Some(&title),
                    Some(ok),
                    persist,
                )
                .await;
            }
            if cancelled || turn.cancel.is_cancelled() {
                return Err(AppError::Cancelled);
            }
            if guard.step(
                step_results
                    .iter()
                    .map(|(n, a, r)| (n.as_str(), a.as_str(), r.as_str())),
            ) {
                note = progress.recover();
                if note.is_some() {
                    tracing::warn!(turn = %turn.id, "same calls keep returning the same results, trying another way");
                    guard.forgive();
                } else {
                    tracing::warn!(turn = %turn.id, "still going in circles, winding the turn up");
                    stuck = true;
                }
            }

            if !images.is_empty() {
                let mut parts = vec![Part::Text {
                    text: "[tool-image] Изображения, полученные инструментами на этом шаге:".into(),
                }];
                for (tool, url) in images {
                    parts.push(Part::Text {
                        text: format!("\n{tool}:"),
                    });
                    parts.push(Part::Image { data_url: url });
                }
                self.push_history(
                    conversation_id,
                    ChatMessage {
                        role: Role::User,
                        parts,
                        tool_calls: vec![],
                        tool_call_id: None,
                    },
                    None,
                    None,
                    persist,
                )
                .await;
            }
            // No early exit after successful actions: only the model knows
            // whether the request needs more steps ("open X *and* compute Y").
            // The UI already shows each verified result the moment it lands.
        }
    }

    /// Is what the reply claims really on the screen? Asked of a request that
    /// has not seen the work (`verdict`).
    async fn look_at_result(
        &self,
        turn: &Turn,
        eyes: &OpenAiCompatible,
        request: &str,
        reply: &str,
    ) -> verdict::Verdict {
        let sees =
            ai::sees_pictures(&eyes.base_url) || !ai::vision_model(&turn.settings).is_empty();
        if !sees || !turn.settings.privacy.allow_screen {
            return verdict::Verdict::Unclear;
        }
        let island = self.state().island.hwnd();
        let pictures =
            crate::platform::blocking(move || Ok(crate::tools::control::evidence(island)))
                .await
                .unwrap_or_default();
        verdict::ask(eyes, request, reply, pictures, &turn.cancel).await
    }

    /// Reply text for the user: spoken, and shown on the island and in the chat.
    fn stream_text(&self, turn: &Turn, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(tx) = &turn.deltas {
            let _ = tx.send(text.to_string());
        }
        self.emit(AgentEvent::TextDelta {
            turn_id: turn.id.clone(),
            text: text.to_string(),
        });
    }

    /// Write a message that is in memory already to the chat's history.
    async fn persist_only(&self, conversation_id: &str, message: ChatMessage, persist: bool) {
        if !persist {
            return;
        }
        let work = HistoryPersist {
            deferred: self.inner.lock().deferred_user.take(),
            conversation_id: conversation_id.to_string(),
            message,
            tool_title: None,
            tool_ok: None,
        };
        let store = self.state().store.clone();
        let _ = tokio::task::spawn_blocking(move || persist_history_blocking(&store, work)).await;
    }

    /// Fast, low-token path for pure knowledge questions and small talk
    /// (zero tool schemas, capped output, backup-model fallback).
    async fn run_fast_turn(
        &self,
        kind: FastTurnKind,
        turn: &Turn,
        conversation_id: &str,
        client: &OpenAiCompatible,
        steps: &mut u32,
    ) -> AppResult<bool> {
        *steps += 1;
        self.emit(AgentEvent::Phase {
            turn_id: turn.id.clone(),
            phase: "thinking",
        });

        let mut tail = {
            let i = self.inner.lock();
            fast_turn_history_tail(&i.history)
        };
        let (system_prompt, max_out, kind_name) = match kind {
            FastTurnKind::Knowledge => {
                let memories = {
                    let store = self.state().store.clone();
                    tokio::task::spawn_blocking(move || store.memories().unwrap_or_default())
                        .await
                        .unwrap_or_default()
                };
                let prompt = prompt::knowledge_system_prompt(&turn.settings, &memories, turn.voice);
                let max_out = if turn.voice { Some(512) } else { Some(1536) };
                (prompt, max_out, "knowledge")
            }
            FastTurnKind::SmallTalk => {
                if let Some(last) = tail.last_mut().filter(|m| m.role == Role::User) {
                    let now = chrono::Local::now().format("%H:%M");
                    last.parts = vec![Part::Text {
                        text: format!("{}\n\n[Время: {now}]", last.joined_text()),
                    }];
                }
                let prompt = prompt::smalltalk_system_prompt(&turn.settings, turn.voice);
                (prompt, Some(220), "smalltalk")
            }
        };
        let mut messages = Vec::with_capacity(tail.len() + 1);
        messages.push(ChatMessage::text(Role::System, system_prompt));
        messages.extend(tail);

        let mut backups: Option<std::vec::IntoIter<(String, OpenAiCompatible)>> = None;
        let mut first_error: Option<AppError> = None;
        let mut active = client.clone();
        let completion = loop {
            let turn_id = turn.id.clone();
            let app = self.app.clone();
            let deltas = turn.deltas.clone();
            let mut produced = false;
            let result = active
                .complete(&messages, &[], &turn.cancel, max_out, |d| match d {
                    StreamDelta::Text(t) => {
                        if t.is_empty() {
                            return;
                        }
                        produced = true;
                        if let Some(tx) = &deltas {
                            let _ = tx.send(t.clone());
                        }
                        let _ = app.emit(
                            EVT_AGENT,
                            AgentEvent::TextDelta {
                                turn_id: turn_id.clone(),
                                text: t,
                            },
                        );
                    }
                    StreamDelta::Waiting(seconds) => {
                        let _ = app.emit(
                            EVT_AGENT,
                            AgentEvent::Waiting {
                                turn_id: turn_id.clone(),
                                seconds,
                            },
                        );
                    }
                    StreamDelta::ToolCallStarted { .. } => {}
                })
                .await;
            match result {
                Ok(completion) => break completion,
                Err(error)
                    if !produced
                        && !turn.cancel.is_cancelled()
                        && ai::can_fallback(&turn.settings, &active, &error) =>
                {
                    if backups.is_none() {
                        let settings = turn.settings.clone();
                        let store = self.state().store.clone();
                        let primary = client.clone();
                        let list = tokio::task::spawn_blocking(move || {
                            ai::fallback_clients(&settings, &store, &primary)
                        })
                        .await
                        .unwrap_or_default();
                        backups = Some(list.into_iter());
                    }
                    let Some((label, next)) = backups.as_mut().and_then(Iterator::next) else {
                        return Err(ai::worth_telling(first_error, error));
                    };
                    tracing::warn!(from = %active.model, to = %next.model, "{kind_name} model failed, switching to backup: {error}");
                    self.fallback_notice(&label);
                    first_error.get_or_insert(error);
                    active = next;
                }
                Err(error) => return Err(error),
            }
        };

        self.push_history(
            conversation_id,
            completion.message,
            None,
            None,
            turn.settings.privacy.store_history,
        )
        .await;
        Ok(false)
    }

    fn title_for(&self, call: &ToolCall) -> String {
        let args: Value = serde_json::from_str(&call.arguments).unwrap_or(json!({}));
        self.registry
            .describe(&call.name, &args)
            .map(|t| t.title)
            .unwrap_or_else(|| call.name.clone())
    }

    /// After a step: log what the user does (habits) and learn an alias from
    /// a failed call that then worked with another name. `failed` holds the
    /// failures of earlier steps; parallel calls of one step never teach
    /// each other.
    async fn learn_from(
        &self,
        turn: &Turn,
        request: &str,
        failed: &mut Vec<(String, Value)>,
        results: &[(ToolCall, AppResult<ToolOutput>)],
    ) {
        if !turn.settings.agent.self_learning {
            return;
        }
        let store = self.state().store.clone();
        let request = request.to_string();
        let items: Vec<(String, Value, LearnOutcome)> = results
            .iter()
            .map(|(call, res)| {
                let args: Value = serde_json::from_str(&call.arguments).unwrap_or(json!({}));
                let outcome = match res {
                    Ok(out) if out.ok => LearnOutcome::Success,
                    Ok(out) if out.data.get("declined").is_some() => LearnOutcome::Declined,
                    Ok(_)
                    | Err(AppError::NotFound(_))
                    | Err(AppError::Platform(_))
                    | Err(AppError::Provider(_)) => LearnOutcome::RetryableFailure,
                    Err(_) => LearnOutcome::OtherError,
                };
                (call.name.clone(), args, outcome)
            })
            .collect();
        let mut failed_owned = std::mem::take(failed);
        let outcome = tokio::task::spawn_blocking(move || {
            let mut fresh = Vec::new();
            let mut learned = false;
            for (tool_name, args, status) in items {
                match status {
                    LearnOutcome::Success => {
                        crate::learn::habits::record(
                            &store,
                            &tool_name,
                            &args,
                            chrono::Local::now(),
                        );
                        let Some((scope, from, to)) =
                            crate::learn::infer_alias(&failed_owned, &tool_name, &args, &request)
                        else {
                            continue;
                        };
                        if crate::learn::save(
                            &store,
                            crate::learn::Kind::Alias,
                            &from,
                            &to,
                            &scope,
                            "",
                            "auto",
                        )
                        .is_ok()
                        {
                            tracing::info!(tool = %tool_name, "alias learned from a retry");
                            learned = true;
                        }
                        failed_owned.retain(|(t, a)| {
                            !(t == &tool_name
                                && a.as_object().is_some_and(|o| {
                                    o.values()
                                        .any(|v| v.as_str().map(str::trim) == Some(from.as_str()))
                                }))
                        });
                    }
                    LearnOutcome::Declined | LearnOutcome::OtherError => {}
                    LearnOutcome::RetryableFailure => fresh.push((tool_name, args)),
                }
            }
            failed_owned.extend(fresh);
            (failed_owned, learned)
        })
        .await;
        if let Ok((failed_updated, learned)) = outcome {
            *failed = failed_updated;
            if learned {
                let _ = self.app.emit(crate::learn::EVT, ());
            }
        }
    }

    /// Policy adjustments on top of a tool's own risk assessment.
    async fn effective_risk(
        &self,
        turn: &Turn,
        scope: &AppResult<ApprovalScope>,
        name: &str,
        base: Risk,
        args: &Value,
    ) -> Risk {
        match name {
            "file_read" => {
                // Compare resolved paths, so `attached\..\other` and junctions
                // pointing out of an attached folder are not treated as inside it.
                let Ok(ApprovalScope::FileRead(p)) = scope else {
                    return base;
                };
                let attached = is_attached_file(p.clone(), Arc::clone(&turn.attachments)).await;
                if attached {
                    Risk::Low
                } else {
                    base
                }
            }
            "file_action" if args.get("action").and_then(Value::as_str) == Some("open") => {
                if scope.is_err() {
                    return Risk::High;
                }
                match crate::tools::file_actions::resolve_paths(args, &turn.attachments) {
                    Ok(paths) => crate::tools::file_actions::open_paths_risk(&paths),
                    Err(_) => Risk::High,
                }
            }
            "file_action" => {
                let shown = crate::filekit::SHOWN.lock().clone();
                file_action_effective_risk(scope, base, &turn.attachments, &shown)
            }
            // «Смотри, как я делаю» is the consent itself, in every mode; a
            // model that thinks of it alone has to ask.
            "recipe_manage" if args["action"] == "start" => {
                if turn.grants.lock().asks_for(Effect::Watch) {
                    Risk::Low
                } else {
                    Risk::High
                }
            }
            "clipboard_read" if turn.settings.privacy.allow_clipboard_read => Risk::Low,
            // Reading the history is reading the clipboard; pasting types into
            // a window, so it stays confirmed.
            "clipboard_history"
                if turn.settings.privacy.allow_clipboard_read
                    && matches!(
                        args.get("action").and_then(Value::as_str).unwrap_or("list"),
                        "list" | "get"
                    ) =>
            {
                Risk::Low
            }
            // Enter in a messenger or mail client sends a message to someone;
            // any keystroke in a terminal/Run dialog or OS launcher chord can
            // execute commands: resolve the actual target window first.
            "input_key" => {
                if base == Risk::High {
                    return base;
                }
                let keys = args.get("keys").and_then(Value::as_str).unwrap_or("");
                let target_args = args.clone();
                let target = crate::platform::blocking(move || {
                    Ok(crate::tools::screen::resolve_target_window(&target_args))
                })
                .await
                .ok()
                .flatten();
                base.max(crate::tools::screen::key_risk_for_window(
                    keys,
                    target.as_ref(),
                ))
            }
            "input_type" => {
                if base == Risk::High {
                    return base;
                }
                let text = args.get("text").and_then(Value::as_str).unwrap_or("");
                if !crate::tools::screen::has_newline(text) {
                    return base;
                }
                let target_args = args.clone();
                let target = crate::platform::blocking(move || {
                    Ok(crate::tools::screen::resolve_target_window(&target_args))
                })
                .await
                .ok()
                .flatten();
                base.max(crate::tools::screen::type_risk_for_window(
                    text,
                    target.as_ref(),
                ))
            }
            "input_click" => {
                // The description comes from the model, so it cannot prove a
                // click is harmless: look at what is really under the point.
                // Unreadable targets (games, custom-drawn UIs) are confirmed
                // once per conversation.
                if base == Risk::High {
                    return base;
                }
                let pt = crate::tools::screen::click_point(args);
                let names = match pt {
                    Some((x, y)) => crate::platform::blocking(move || {
                        Ok(crate::platform::uia::names_at_point(x, y))
                    })
                    .await
                    .ok()
                    .flatten(),
                    None => None,
                };
                crate::tools::screen::classify_uia_point(names.as_deref(), base)
            }
            // A click where the mouse rests: judged by what is under it.
            "desktop_click" => {
                let names = crate::platform::blocking(|| {
                    let (x, y) = crate::platform::input::cursor_pos()?;
                    Ok(crate::platform::uia::names_at_point(x, y))
                })
                .await
                .ok()
                .flatten();
                crate::tools::screen::classify_uia_point(names.as_deref(), base)
            }
            "input_sequence" => {
                if base == Risk::High {
                    return base;
                }
                let target_args = args.clone();
                let points = crate::tools::screen::sequence_pointer_points(args);
                let (target, observations) = crate::platform::blocking(move || {
                    let target = crate::tools::screen::resolve_target_window(&target_args);
                    let observations = points
                        .into_iter()
                        .map(|pt| {
                            pt.map(|(x, y)| crate::tools::screen::PointObservation {
                                names: crate::platform::uia::names_at_point(x, y),
                                window: crate::platform::winmgr::window_at_point(x, y),
                            })
                        })
                        .collect::<Vec<_>>();
                    Ok((target, observations))
                })
                .await
                .unwrap_or_default();
                crate::tools::screen::sequence_effective_risk(
                    args,
                    target.as_ref(),
                    &observations,
                    base,
                )
            }
            "ui_act" => {
                // Pressing a control whose name says "Send", "Delete", "Buy"…
                // in the single action or anywhere in a batch of steps.
                if acted_on(args)
                    .iter()
                    .any(|n| crate::tools::sensitive_text(n))
                {
                    Risk::High
                } else {
                    base
                }
            }
            _ => base,
        }
    }

    /// What a call does outside the program it is made in, read off the live
    /// screen for mouse and keyboard. `None`: always ask the user.
    async fn effects_of(&self, tool: &str, args: &Value, full: bool) -> Option<BTreeSet<Effect>> {
        use crate::platform::{input, uia};
        use crate::tools::{self, screen};
        match tool {
            "computer_do" => Some(tools::script_effects(args)),
            "recipe_manage" => Some(match args["action"].as_str() {
                Some("start") => BTreeSet::from([Effect::Watch]),
                Some("delete") => BTreeSet::from([Effect::Delete]),
                _ => BTreeSet::new(),
            }),
            "recipe_run" => Some(tools::act::replay::run_effects(args, full).unwrap_or_default()),
            "screen_numbers" => {
                let name = args
                    .get("number")
                    .and_then(Value::as_u64)
                    .and_then(tools::quick::badge_name)?;
                Some(consent::effects_of_label(&name))
            }
            "ui_act" => Some(
                acted_on(args)
                    .into_iter()
                    .flat_map(|name| consent::effects_of_label(&name))
                    .collect(),
            ),
            "input_key" | "input_type" | "input_click" | "desktop_click" | "input_sequence" => {
                let (tool, args) = (tool.to_string(), args.clone());
                crate::platform::blocking(move || {
                    let target = screen::resolve_target_window(&args);
                    let text = |v: &Value, k: &str| {
                        v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
                    };
                    let at = |p: Option<(i32, i32)>| {
                        let names = p.and_then(|(x, y)| uia::names_at_point(x, y));
                        tools::point_effects(names.as_deref(), full)
                    };
                    Ok(match tool.as_str() {
                        "input_key" => {
                            // The focus is known only for the window in front.
                            let front = crate::platform::winmgr::foreground_window();
                            let same = front.map(|w| w.hwnd) == target.as_ref().map(|w| w.hwnd);
                            let focus = same.then(uia::focused).flatten();
                            tools::key_effects(
                                &text(&args, "keys"),
                                target.as_ref(),
                                focus.as_ref(),
                                full,
                            )
                        }
                        "input_type" => {
                            tools::type_effects(&text(&args, "text"), target.as_ref(), full)
                        }
                        "input_click" => {
                            let mut e = at(screen::click_point(&args));
                            e.extend(consent::effects_of_label(&text(
                                &args,
                                "target_description",
                            )));
                            e
                        }
                        "desktop_click" => at(input::cursor_pos().ok()),
                        _ => screen::sequence_effects(&args, target.as_ref(), full),
                    })
                })
                .await
                .ok()
            }
            _ => effects_off_screen(tool, args),
        }
    }

    async fn execute_calls(
        &self,
        turn: &Turn,
        calls: &[ToolCall],
        vision: Option<&ToolVision>,
    ) -> CallBatch {
        // Parse and assess everything first.
        let mut prepared = Vec::new();
        for call in calls {
            let mut call = call.clone();
            let mut args = parse_tool_arguments(&call.arguments);
            // The user's own word for a target that once failed and then
            // worked under its real name goes straight to the real name.
            if turn.settings.agent.self_learning {
                if let Some((fixed, used)) = args
                    .as_ref()
                    .ok()
                    .and_then(|a| crate::learn::rewrite_alias(&call.name, a))
                {
                    tracing::info!(tool = %call.name, "learned alias applied");
                    let store = self.state().store.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        for id in used {
                            crate::learn::bump(&store, id);
                        }
                    })
                    .await;
                    call.arguments = fixed.to_string();
                    args = Ok(fixed);
                }
            }
            let args = match args {
                Ok(mut a) => {
                    let scope = ApprovalScope::prepare_async(
                        &call.name,
                        &mut a,
                        Arc::clone(&turn.attachments),
                    )
                    .await;
                    // Said before the user is asked to confirm it.
                    let refused = matches!(call.name.as_str(), "shell_run" | "terminal_open")
                        .then(|| a["command"].as_str())
                        .flatten()
                        .and_then(|c| crate::tools::shell::refuse::reason_in(&turn.id, c));
                    match refused {
                        Some(why) => Err(why),
                        None => Ok((a, scope)),
                    }
                }
                Err(e) => Err(e),
            };
            let tool = args
                .as_ref()
                .ok()
                .and_then(|(a, _)| self.registry.describe(&call.name, a));
            let (risk, parallel) = match (&tool, &args) {
                (Some(t), Ok((a, scope))) => (
                    self.effective_risk(turn, scope, &t.name, t.risk, a).await,
                    t.parallel_safe,
                ),
                _ => (Risk::Low, false),
            };
            prepared.push((call, args, risk, parallel));
        }

        // Execute in ordered waves: consecutive Low-risk parallel_safe calls run concurrently.
        let mut batch = CallBatch::default();
        let mut iter = prepared.into_iter().peekable();
        while iter.peek().is_some() && !batch.cancelled && !turn.cancel.is_cancelled() {
            let can_parallel = iter
                .peek()
                .is_some_and(|(_, a, r, p)| a.is_ok() && *p && *r == Risk::Low);
            if can_parallel {
                let mut wave = Vec::new();
                while iter
                    .peek()
                    .is_some_and(|(_, a, r, p)| a.is_ok() && *p && *r == Risk::Low)
                {
                    wave.push(iter.next().unwrap());
                }
                if wave.len() == 1 {
                    let (call, args, risk, _) = wave.pop().unwrap();
                    let (a, scope) = args.unwrap();
                    let res = self.execute_one(turn, &call, a, scope, risk, vision).await;
                    batch.record([(call, res)], &turn.cancel);
                } else {
                    let futs = wave.into_iter().map(|(call, args, risk, _)| async move {
                        let (a, scope) = args.unwrap();
                        let res = self.execute_one(turn, &call, a, scope, risk, vision).await;
                        (call, res)
                    });
                    batch.record(futures_util::future::join_all(futs).await, &turn.cancel);
                }
            } else {
                let (call, args, risk, _) = iter.next().unwrap();
                let res = match args {
                    Ok((a, scope)) => self.execute_one(turn, &call, a, scope, risk, vision).await,
                    Err(e) => Err(e),
                };
                batch.record([(call, res)], &turn.cancel);
            }
        }
        batch.cancelled |= turn.cancel.is_cancelled();
        batch
    }

    async fn ask_confirmation(
        &self,
        turn: &Turn,
        call: &ToolCall,
        title: &str,
        risk: Risk,
        args: &Value,
    ) -> AppResult<bool> {
        let mut title = title.to_string();
        let mut details = match args.get("command").and_then(Value::as_str) {
            Some(cmd) => cmd.to_string(),
            None => serde_json::to_string_pretty(args).unwrap_or_default(),
        };
        // Keyboard and mouse act on the target (or foreground) window: say which
        // one (in a messenger its title is the chat — the recipient).
        if call.name.starts_with("input_") {
            let target_args = args.clone();
            let target = crate::platform::blocking(move || {
                Ok(crate::tools::screen::resolve_target_window(&target_args))
            })
            .await
            .ok()
            .flatten();
            if let Some(w) = target {
                let sends = crate::tools::screen::is_messaging_window(&w)
                    && matches!(
                        call.name.as_str(),
                        "input_key" | "input_type" | "input_sequence"
                    );
                if sends {
                    title = format!(
                        "Отправить сообщение — {}",
                        w.process.trim_end_matches(".exe")
                    );
                }
                let what = if sends {
                    "Отправит сообщение в окне"
                } else {
                    "Окно"
                };
                details = format!(
                    "{what}: «{}» ({})\n{details}",
                    w.title.trim_start_matches('‎'),
                    w.process
                );
            }
        }
        if call.name == "computer_do" {
            if let Some(lines) = args.get("lines").and_then(Value::as_array) {
                details = lines
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
            }
        }
        if call.name == "recipe_run" {
            if let Some((t, d)) = crate::tools::act::replay::run_details(args) {
                (title, details) = (t, d);
            }
        }
        if call.name == "connect_service" {
            if let Some(text) = crate::tools::connect::confirmation_details(args) {
                details = text;
            }
        }
        // File actions may target resolved explicit paths, attachments, or the
        // currently shown island files: list the exact files that will be touched.
        if call.name == "file_action" {
            let shown = crate::filekit::SHOWN.lock().clone();
            if args.get("action").and_then(Value::as_str) == Some("telegram") {
                title = "Отправить в Telegram «Избранное»".into();
            }
            if let Some(text) = file_action_confirmation_details(args, &turn.attachments, &shown) {
                details = text;
            }
        }
        if call.name == "skill_install" {
            let url = args.get("url").and_then(Value::as_str).unwrap_or("").trim();
            let preview_only = args
                .get("preview_only")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !preview_only && crate::skills::fetch::is_trusted_github_url(url) {
                let preview = self
                    .app
                    .state::<Arc<crate::skills::SkillStore>>()
                    .preview_install(url, &turn.cancel)
                    .await?;
                title = format!("Установить навык: {}", preview.name);
                let overwrite = if preview.exists {
                    "\nВнимание: навык с таким именем уже существует и будет обновлён."
                } else {
                    ""
                };
                let body_excerpt = truncate_chars(&preview.body, 900);
                details = format!(
                    "Навык: {} ({})\nОписание: {}\nИсточник: {}\nРазмер: {} байт{}\nТолько текстовая инструкция — новых прав не даёт.\n\n{}",
                    preview.name,
                    preview.slug,
                    preview.description,
                    preview.raw_url,
                    preview.size_bytes,
                    overwrite,
                    body_excerpt
                );
            } else {
                // Validate URL syntax before prompting; do not issue network requests to
                // untrusted hosts before the user explicitly confirms the target URL.
                let validated = crate::skills::fetch::validate_public_url(url)?;
                title = if preview_only {
                    "Предпросмотр навыка по ссылке".into()
                } else {
                    "Установить навык по ссылке".into()
                };
                details = format!(
                    "Источник: {}\nВнешний домен не из списка GitHub — файл будет загружен только после подтверждения.\nТолько текстовая инструкция — новых прав не даёт.",
                    validated
                );
            }
        }
        if call.name == "skill_delete" {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                title = format!("Удалить навык «{name}»");
                details = format!("Удалить сохранённый навык «{name}» с диска.");
            }
        }
        tracing::info!(tool = %call.name, risk = risk.as_str(), "confirmation requested");
        let (tx, rx) = oneshot::channel();
        self.inner.lock().confirms.insert(call.id.clone(), tx);
        self.emit(AgentEvent::ConfirmationRequired {
            turn_id: turn.id.clone(),
            call_id: call.id.clone(),
            tool: call.name.clone(),
            title,
            risk: risk.as_str(),
            details: if call.name == "file_read" {
                args["path"].to_string()
            } else {
                truncate_chars(&details, 2000)
            },
        });
        let approved = tokio::select! {
            biased;
            _ = turn.cancel.cancelled() => Err(AppError::Cancelled),
            r = tokio::time::timeout(CONFIRM_TIMEOUT, rx) => Ok(matches!(r, Ok(Ok(true)))),
        };
        self.inner.lock().confirms.remove(&call.id);
        approved
    }

    async fn execute_one(
        &self,
        turn: &Turn,
        call: &ToolCall,
        args: Value,
        scope: AppResult<ApprovalScope>,
        risk: Risk,
        vision: Option<&ToolVision>,
    ) -> AppResult<ToolOutput> {
        if turn.cancel.is_cancelled() {
            return Err(AppError::Cancelled);
        }
        let Some(tool) = self.registry.describe(&call.name, &args) else {
            return Err(AppError::not_found(format!(
                "Инструмента «{}» нет. Доступные: {}",
                call.name,
                self.registry.names().join(", ")
            )));
        };
        let title = tool.title.clone();
        let store = self.state().store.clone();
        let args_text = truncate_chars(&args.to_string(), 4000);

        let full = turn.settings.agent.full_control;
        // Enter may press a button that is in focus: worth a look even when
        // the window itself is harmless.
        let looks_closer = full && call.name == "input_key";
        let effects = if risk == Risk::High && still_confirmed(&tool.name, &args) || looks_closer {
            self.effects_of(&tool.name, &args, full).await
        } else {
            Some(BTreeSet::new())
        };
        let agreed = effects
            .as_ref()
            .is_some_and(|e| turn.grants.lock().missing(e).is_empty());
        let needs_confirm = match risk {
            Risk::High => !full || !agreed,
            _ if looks_closer => !agreed,
            Risk::Moderate => {
                !full
                    && turn.settings.agent.confirm_moderate
                    && !ApprovalScope::is_approved(&scope, &self.inner.lock().approvals)
            }
            Risk::Low => false,
        };
        if needs_confirm {
            let approved = match self.ask_confirmation(turn, call, &title, risk, &args).await {
                Err(AppError::Cancelled) => {
                    self.emit(AgentEvent::ToolFinished {
                        turn_id: turn.id.clone(),
                        call_id: call.id.clone(),
                        ok: false,
                        summary: "Действие отменено".into(),
                        error: None,
                        card: None,
                        preview: None,
                    });
                    return Err(AppError::Cancelled);
                }
                result => result?,
            };
            {
                let store = store.clone();
                let turn_id = turn.id.clone();
                let tool_name = tool.name.clone();
                let risk_str = risk.as_str();
                let args_text = args_text.clone();
                let decision = if approved { "approved" } else { "declined" };
                let _ = tokio::task::spawn_blocking(move || {
                    store.audit(
                        Some(&turn_id),
                        &tool_name,
                        risk_str,
                        &args_text,
                        decision,
                        None,
                    );
                })
                .await;
            }
            if !approved {
                self.emit(AgentEvent::ToolFinished {
                    turn_id: turn.id.clone(),
                    call_id: call.id.clone(),
                    ok: false,
                    summary: "Отклонено пользователем".into(),
                    error: None,
                    card: None,
                    preview: None,
                });
                return Ok(ToolOutput::fail(
                    "Пользователь отклонил это действие — не повторяй его без новой просьбы",
                    json!({ "declined": true }),
                ));
            }
        }
        let resolution = scope.map(|scope| {
            if needs_confirm && risk == Risk::Moderate && scope.is_cacheable() {
                self.inner.lock().approvals.insert(scope);
            }
        });

        self.emit(AgentEvent::ToolStarted {
            turn_id: turn.id.clone(),
            call_id: call.id.clone(),
            tool: call.name.clone(),
            title: title.clone(),
            args: args.clone(),
        });

        let app = self.app.clone();
        let (turn_id, call_id) = (turn.id.clone(), call.id.clone());
        let ctx = ToolCtx {
            app: self.app.clone(),
            cancel: turn.cancel.clone(),
            task_id: turn.id.clone(),
            attachments: turn.attachments.clone(),
            vision: vision.cloned(),
            consent: if needs_confirm {
                turn.grants
                    .lock()
                    .clone()
                    .confirmed(effects.unwrap_or_default())
            } else {
                turn.grants.lock().clone()
            },
            progress: Arc::new(move |line: &str| {
                let _ = app.emit(
                    EVT_AGENT,
                    AgentEvent::ToolProgress {
                        turn_id: turn_id.clone(),
                        call_id: call_id.clone(),
                        line: truncate_chars(line, 400),
                    },
                );
            }),
        };
        let started = Instant::now();
        // Spoken turns are already read aloud by the voice pipeline; avoid double playback.
        let res = if turn.voice && call.name == "speak_aloud" {
            Ok(ToolOutput::ok(
                "Голосовой ответ уже озвучивается — просто напиши текст.",
                json!({}),
            ))
        } else {
            match resolution {
                Ok(()) => self.registry.run(&call.name, ctx, args).await,
                Err(e) => Err(e),
            }
        };
        tracing::info!(tool = %call.name, ms = started.elapsed().as_millis() as u64, ok = res.as_ref().map(|o| o.ok).unwrap_or(false), "tool finished");

        let (ok, summary, error) = match &res {
            Ok(o) => (o.ok, o.summary.clone(), None),
            Err(AppError::Cancelled) => (false, "Отменено".to_string(), None),
            Err(e) => (false, String::new(), Some(e.to_string())),
        };
        if risk >= Risk::Moderate {
            let store = store.clone();
            let turn_id = turn.id.clone();
            let tool_name = tool.name.clone();
            let risk_str = risk.as_str();
            let args_text = args_text.clone();
            let outcome = if ok {
                summary.clone()
            } else {
                error.clone().unwrap_or_else(|| summary.clone())
            };
            let _ = tokio::task::spawn_blocking(move || {
                store.audit(
                    Some(&turn_id),
                    &tool_name,
                    risk_str,
                    &args_text,
                    "executed",
                    Some(&outcome),
                );
            })
            .await;
        }
        let card = if call.name == "explain_card" && ok {
            crate::cards::card_json(&call.arguments)
        } else {
            None
        };
        self.emit(AgentEvent::ToolFinished {
            turn_id: turn.id.clone(),
            call_id: call.id.clone(),
            ok,
            summary,
            error,
            card,
            preview: res
                .as_ref()
                .ok()
                .and_then(|out| screen_preview(&call.name, out)),
        });
        res
    }
}

/// What the chat shows of the screen after a step: the last picture of a tool
/// that looks at the screen or works on it. Pictures out of files and the
/// clipboard are not the screen and stay out.
fn screen_preview(tool: &str, out: &ToolOutput) -> Option<String> {
    const MAX: usize = 3_000_000;
    let screen = ["screen_capture", "computer_do", "input_", "desktop_", "ui_"]
        .iter()
        .any(|p| tool.starts_with(p));
    let picture = out.images.last()?;
    (screen && picture.len() <= MAX && picture.starts_with("data:image/")).then(|| picture.clone())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_chat_sees_the_screen_and_nothing_else() {
        let mut out = crate::tools::ToolOutput::ok("", serde_json::json!({}));
        assert!(super::screen_preview("screen_capture", &out).is_none());
        out.images = vec![
            "data:image/jpeg;base64,A".into(),
            "data:image/jpeg;base64,B".into(),
        ];
        assert!(super::screen_preview("screen_capture", &out)
            .unwrap()
            .ends_with('B'));
        assert!(super::screen_preview("input_click", &out).is_some());
        assert!(super::screen_preview("clipboard_history", &out).is_none());
    }

    use super::{
        answer_dangling_calls, external_tool_output, file_action_confirmation_details,
        file_action_effective_risk, parse_tool_arguments, retain_offered_calls, still_confirmed,
        truncate_chars, AppError, ApprovalScope, CallBatch, NOT_EXECUTED,
    };
    use crate::ai::types::{ChatMessage, Role, ToolCall, ToolSpec};
    use crate::tools::{Risk, ToolOutput};
    use serde_json::{json, Value};
    use tokio_util::sync::CancellationToken;

    #[test]
    fn a_retold_task_keeps_what_the_user_said() {
        let t = super::with_own_words(
            "Describe where the send button is".into(),
            " Обведи кнопку ",
        );
        assert!(
            t.starts_with("Describe") && t.contains("«Обведи кнопку»"),
            "{t}"
        );
        assert_eq!(
            super::with_own_words("Обведи кнопку".into(), "Обведи кнопку"),
            "Обведи кнопку"
        );
        assert_eq!(super::with_own_words("Сводка".into(), ""), "Сводка");
    }

    #[test]
    fn only_questions_about_the_screen_take_a_picture_of_it() {
        for text in [
            "покажи на экране, где кнопка отправки сообщения",
            "покажи пользователю где включить музыку на экране",
            "Обведи, куда нажать",
            "а что тут происходит?",
            "Покажи мне, где отправить сообщение",
            "Scan the screen for a send button and describe its location.",
        ] {
            assert!(super::looks_at_screen(text), "{text}");
        }
        for text in [
            "покажи задачи на сегодня",
            "включи музыку",
            "что это за песня",
            "сделай звук потише",
        ] {
            assert!(!super::looks_at_screen(text), "{text}");
        }
    }

    #[test]
    fn cancelled_tool_batch_keeps_completed_results_from_both_waves() {
        let call = |id: &str| ToolCall {
            id: id.into(),
            name: "tool".into(),
            arguments: "{}".into(),
            extra: None,
        };
        let cancel = CancellationToken::new();
        let mut batch = CallBatch::default();
        batch.record(
            [(call("first"), Ok(ToolOutput::ok("Done", json!({}))))],
            &cancel,
        );
        cancel.cancel();
        batch.record(
            [
                (call("interrupted"), Err(AppError::Cancelled)),
                (call("completed"), Ok(ToolOutput::ok("Done", json!({})))),
            ],
            &cancel,
        );

        assert!(batch.cancelled);
        let mut assistant = ChatMessage::text(Role::Assistant, "");
        assistant.tool_calls = ["first", "interrupted", "completed", "unstarted"]
            .map(call)
            .into();
        let mut history = vec![assistant];
        history.extend(batch.results.into_iter().map(|(call, result)| {
            ChatMessage::tool_result(&call.id, json!({"ok": result.unwrap().ok}).to_string())
        }));
        let history = answer_dangling_calls(history);
        for msg in &history[1..] {
            match msg.tool_call_id.as_deref() {
                Some("first" | "completed") => assert_eq!(msg.joined_text(), r#"{"ok":true}"#),
                Some("interrupted" | "unstarted") => assert_eq!(msg.joined_text(), NOT_EXECUTED),
                other => panic!("unexpected tool result: {other:?}"),
            }
        }
        assert_eq!(history.len(), 5);
    }

    #[test]
    fn unoffered_valid_tool_calls_are_never_executed() {
        let specs = vec![ToolSpec {
            name: "system_volume".into(),
            description: String::new(),
            parameters: serde_json::json!({}),
        }];
        let call = |name: &str| ToolCall {
            id: name.into(),
            name: name.into(),
            arguments: "{}".into(),
            extra: None,
        };
        let mut calls = vec![
            call("system_volume"),
            call("web_search"),
            call("memory_save"),
        ];
        retain_offered_calls(&mut calls, &specs);
        assert_eq!(
            calls.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["system_volume"]
        );
        retain_offered_calls(&mut calls, &[]);
        assert!(calls.is_empty());
    }

    #[test]
    fn a_long_turn_keeps_its_request() {
        use super::{history_window, trim_history, ChatMessage, Role};
        let step = |i: usize| {
            [
                ChatMessage::text(Role::Assistant, format!("шаг {i}")),
                ChatMessage::tool_result("c", "{}".to_string()),
            ]
        };
        let mut h = vec![
            ChatMessage::text(Role::User, "старое"),
            ChatMessage::text(Role::Assistant, "ответ"),
            ChatMessage::text(Role::User, "сделай всё"),
        ];
        assert_eq!(history_window(&h, 24, 8), (None, 0));
        h.extend((0..60).flat_map(step));
        let (request, start) = history_window(&h, 24, 8);
        assert_eq!(h[request.unwrap()].joined_text(), "сделай всё");
        assert_eq!(h[start].role, Role::Assistant);
        assert!(h.len() - start <= 32);
        trim_history(&mut h);
        assert_eq!(h[0].joined_text(), "сделай всё");
        assert!(h.len() <= 60);
    }

    #[test]
    fn full_control_asks_only_about_what_the_request_does_not_cover() {
        use super::{effects_off_screen, Effect};
        let shell = |c: &str| effects_off_screen("shell_run", &serde_json::json!({ "command": c }));
        assert_eq!(
            shell("Get-Process | Where-Object { $_.CPU -gt 10 }"),
            Some(Default::default())
        );
        assert_eq!(shell("Remove-Item -Recurse C:\\tmp"), None);
        let send = Some([Effect::Send].into());
        assert_eq!(
            effects_off_screen("file_action", &serde_json::json!({ "action": "telegram" })),
            send
        );
        let mcp = |t: &str| effects_off_screen(&format!("mcp__{t}"), &serde_json::json!({}));
        assert_eq!(mcp("files__write_file"), Some(Default::default()));
        assert_eq!(mcp("slack__send_message"), send);
        assert_eq!(mcp("files__delete_file"), Some([Effect::Delete].into()));
        for asked in [
            "home__HassTurnOn",
            "send__do_it",
            "bank__create_payment",
            "x__run",
        ] {
            assert_eq!(mcp(asked), None, "{asked}");
        }
        for tool in ["connect_service", "skill_install", "open_target"] {
            assert_eq!(effects_off_screen(tool, &serde_json::json!({})), None);
        }
    }

    #[test]
    fn high_risk_open_target_stays_confirmed_in_full_control() {
        assert!(still_confirmed(
            "open_target",
            &serde_json::json!({"target": "C:\\tools\\setup.exe"})
        ));
    }

    #[test]
    fn high_risk_terminal_open_stays_confirmed_in_full_control() {
        assert!(still_confirmed(
            "terminal_open",
            &serde_json::json!({"command": "Remove-Item -Recurse C:\\tmp"})
        ));
    }

    #[test]
    fn high_risk_gui_input_tools_stay_confirmed_in_full_control() {
        assert!(still_confirmed(
            "input_sequence",
            &serde_json::json!({"steps": []})
        ));
        assert!(still_confirmed(
            "input_type",
            &serde_json::json!({"text": "hello\n"})
        ));
        assert!(still_confirmed(
            "input_key",
            &serde_json::json!({"keys": "win+r"})
        ));
        assert!(still_confirmed(
            "input_click",
            &serde_json::json!({"x": 0, "y": 0})
        ));
        assert!(still_confirmed(
            "ui_act",
            &serde_json::json!({"snapshot_id": 1})
        ));
    }

    #[test]
    fn file_action_open_executable_stays_confirmed_in_full_control() {
        assert!(still_confirmed(
            "file_action",
            &serde_json::json!({"action": "open", "paths": ["C:\\Temp\\marker.ps1"]})
        ));
        assert!(still_confirmed(
            "file_action",
            &serde_json::json!({"action": "open", "paths": []})
        ));
        assert!(still_confirmed(
            "file_action",
            &serde_json::json!({"action": "open", "paths": ["https://example.com"]})
        ));

        let dir = std::env::temp_dir().join(format!(
            "jarvis-file-action-confirm-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir(&dir).unwrap();
        let readme = dir.join("readme.txt");
        std::fs::write(&readme, "hello").unwrap();
        assert!(!still_confirmed(
            "file_action",
            &serde_json::json!({"action": "open", "paths": [&readme]})
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_action_approval_is_scoped_by_action_and_canonical_paths() {
        let dir =
            std::env::temp_dir().join(format!("jarvis-file-action-scope-{}", uuid::Uuid::new_v4()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let readme = dir.join("readme.txt");
        let other = dir.join("other.txt");
        let script = dir.join("marker.ps1");
        std::fs::write(&readme, "hello").unwrap();
        std::fs::write(&other, "world").unwrap();
        std::fs::write(&script, "Write-Host hi").unwrap();

        let mut open_readme = serde_json::json!({ "action": "open", "paths": [&readme] });
        let approved = ApprovalScope::prepare("file_action", &mut open_readme).unwrap();
        assert_eq!(
            open_readme["paths"],
            serde_json::json!([readme.canonicalize().unwrap()])
        );
        assert!(!still_confirmed("file_action", &open_readme));
        let approvals = std::collections::HashSet::from([approved]);

        let same_via_parent = ApprovalScope::prepare(
            "file_action",
            &mut serde_json::json!({ "action": "open", "paths": [sub.join("..").join("readme.txt")] }),
        );
        let open_other = ApprovalScope::prepare(
            "file_action",
            &mut serde_json::json!({ "action": "open", "paths": [&other] }),
        );
        let open_script = ApprovalScope::prepare(
            "file_action",
            &mut serde_json::json!({ "action": "open", "paths": [&script] }),
        );
        let zip_readme = ApprovalScope::prepare(
            "file_action",
            &mut serde_json::json!({ "action": "zip", "paths": [&readme] }),
        );
        let unresolved = ApprovalScope::prepare(
            "file_action",
            &mut serde_json::json!({ "action": "open", "paths": ["C:\\Temp\\marker.ps1"] }),
        );

        assert!(ApprovalScope::is_approved(&same_via_parent, &approvals));
        assert!(!ApprovalScope::is_approved(&open_other, &approvals));
        assert!(!ApprovalScope::is_approved(&open_script, &approvals));
        assert!(!ApprovalScope::is_approved(&zip_readme, &approvals));
        assert!(unresolved.is_err());
        assert!(!ApprovalScope::is_approved(&unresolved, &approvals));

        let mut implicit_script = serde_json::json!({ "action": "open", "paths": [] });
        let attached = vec![script.to_string_lossy().to_string()];
        let attached_scope =
            ApprovalScope::prepare_with_attachments("file_action", &mut implicit_script, &attached)
                .unwrap();
        assert_eq!(
            implicit_script["paths"],
            serde_json::json!([script.canonicalize().unwrap()])
        );
        assert!(!approvals.contains(&attached_scope));
        assert!(still_confirmed("file_action", &implicit_script));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_read_approval_matches_only_the_resolved_path() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = root.join("Cargo.toml");
        let mut args = serde_json::json!({ "path": file });
        let approved = ApprovalScope::prepare("file_read", &mut args).unwrap();
        assert_eq!(
            args["path"],
            serde_json::json!(file.canonicalize().unwrap())
        );
        let approvals = std::collections::HashSet::from([approved]);
        let scope_for = |path| {
            ApprovalScope::prepare("file_read", &mut serde_json::json!({ "path": path })).unwrap()
        };

        assert!(approvals.contains(&scope_for(root.join("src").join("..").join("Cargo.toml"))));
        assert!(!approvals.contains(&scope_for(root.join("Cargo.lock"))));
    }

    #[test]
    fn unresolved_file_read_does_not_have_cached_approval() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let approved = ApprovalScope::prepare(
            "file_read",
            &mut serde_json::json!({ "path": root.join("Cargo.toml") }),
        )
        .unwrap();
        let approvals = std::collections::HashSet::from([approved]);
        let mut args = serde_json::json!({ "path": root.join("Cargo.toml").join("missing") });
        let requested = args.clone();
        let unresolved = ApprovalScope::prepare("file_read", &mut args);

        assert!(unresolved.is_err());
        assert!(!ApprovalScope::is_approved(&unresolved, &approvals));
        assert_eq!(args, requested);
    }

    #[cfg(unix)]
    #[test]
    fn file_read_dispatch_keeps_the_requested_extension_without_reopening_the_link() {
        let dir = std::env::temp_dir().join(format!("jarvis-file-read-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let target = dir.join("image");
        let alias = dir.join("image.PNG");
        std::fs::write(&target, []).unwrap();
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        let mut args = serde_json::json!({ "path": alias, "_requested_extension": "txt" });
        let prepared = ApprovalScope::prepare("file_read", &mut args);
        let canonical = target.canonicalize().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            prepared.unwrap(),
            ApprovalScope::FileRead(canonical.clone())
        );
        assert_eq!(args["path"], serde_json::json!(canonical));
        assert_eq!(args["_requested_extension"], "PNG");
    }

    #[test]
    fn file_action_risk_requires_confirmation_for_unattached_paths_and_downgrades_for_attached_or_shown(
    ) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let cargo_toml = root.join("Cargo.toml");
        let cargo_lock = root.join("Cargo.lock");
        let src_dir = root.join("src");
        let nested_file = src_dir.join("tools").join("file_actions.rs");

        for action in ["extract_text", "ocr"] {
            let mut args = json!({ "action": action, "paths": [&cargo_toml] });
            let scope = ApprovalScope::prepare("file_action", &mut args);
            assert!(scope.is_ok());

            // Unattached and not shown: stays Moderate.
            assert_eq!(
                file_action_effective_risk(&scope, Risk::Moderate, &[], &[]),
                Risk::Moderate
            );
            // Explicitly attached file: downgrades to Low.
            let attached = vec![cargo_toml.to_string_lossy().to_string()];
            assert_eq!(
                file_action_effective_risk(&scope, Risk::Moderate, &attached, &[]),
                Risk::Low
            );
            // Shown on the island: downgrades to Low.
            assert_eq!(
                file_action_effective_risk(&scope, Risk::Moderate, &[], &attached),
                Risk::Low
            );
        }

        // File inside an attached folder: downgrades to Low.
        let mut nested_args = json!({ "action": "extract_text", "paths": [&nested_file] });
        let nested_scope = ApprovalScope::prepare("file_action", &mut nested_args);
        let attached_dir = vec![src_dir.to_string_lossy().to_string()];
        assert_eq!(
            file_action_effective_risk(&nested_scope, Risk::Moderate, &attached_dir, &[]),
            Risk::Low
        );

        // Mixing an attached path with an unattached path stays Moderate.
        let mut mixed_args =
            json!({ "action": "extract_text", "paths": [&nested_file, &cargo_lock] });
        let mixed_scope = ApprovalScope::prepare("file_action", &mut mixed_args);
        assert_eq!(
            file_action_effective_risk(&mixed_scope, Risk::Moderate, &attached_dir, &[]),
            Risk::Moderate
        );

        // Empty paths fall back to user-selected attachments/shown: Low for normal actions,
        // High for telegram, and Moderate for open.
        let mut empty_extract = json!({ "action": "extract_text" });
        let empty_extract_scope = ApprovalScope::prepare("file_action", &mut empty_extract);
        assert_eq!(
            file_action_effective_risk(&empty_extract_scope, Risk::Moderate, &[], &[]),
            Risk::Low
        );

        let mut empty_telegram = json!({ "action": "telegram" });
        let empty_telegram_scope = ApprovalScope::prepare("file_action", &mut empty_telegram);
        assert_eq!(
            file_action_effective_risk(&empty_telegram_scope, Risk::High, &attached_dir, &[]),
            Risk::High
        );

        let mut attached_open = json!({ "action": "open", "paths": [&cargo_toml] });
        let attached_open_scope = ApprovalScope::prepare("file_action", &mut attached_open);
        let attached = vec![cargo_toml.to_string_lossy().to_string()];
        assert_eq!(
            file_action_effective_risk(&attached_open_scope, Risk::Moderate, &attached, &[]),
            Risk::Moderate
        );
    }

    #[test]
    fn file_action_approval_is_scoped_by_action_and_canonical_path_set() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let cargo_toml = root.join("Cargo.toml");
        let cargo_lock = root.join("Cargo.lock");
        let mut args = json!({ "action": "extract_text", "paths": [&cargo_toml] });
        let approved = ApprovalScope::prepare("file_action", &mut args).unwrap();
        assert_eq!(args["paths"], json!([cargo_toml.canonicalize().unwrap()]));
        let approvals = std::collections::HashSet::from([approved]);

        let scope_for = |action: &str, paths: Vec<std::path::PathBuf>| {
            ApprovalScope::prepare(
                "file_action",
                &mut json!({ "action": action, "paths": paths }),
            )
        };

        // Equivalent canonical path (via relative segment or duplicates) matches.
        let equiv = scope_for(
            "extract_text",
            vec![root.join("src").join("..").join("Cargo.toml")],
        );
        assert!(ApprovalScope::is_approved(&equiv, &approvals));
        let dup = scope_for(
            "extract_text",
            vec![
                cargo_toml.clone(),
                root.join("src").join("..").join("Cargo.toml"),
            ],
        );
        assert!(ApprovalScope::is_approved(&dup, &approvals));

        // Different path or different action does not reuse cached approval.
        assert!(!ApprovalScope::is_approved(
            &scope_for("extract_text", vec![cargo_lock.clone()]),
            &approvals
        ));
        assert!(!ApprovalScope::is_approved(
            &scope_for("ocr", vec![cargo_toml.clone()]),
            &approvals
        ));
        assert!(!ApprovalScope::is_approved(
            &scope_for("extract_text", vec![cargo_toml, cargo_lock]),
            &approvals
        ));

        // Unresolved path fails without mutating args and never matches cached approvals.
        let mut missing_args =
            json!({ "action": "extract_text", "paths": [root.join("Cargo.toml").join("missing")] });
        let requested = missing_args.clone();
        let unresolved = ApprovalScope::prepare("file_action", &mut missing_args);
        assert!(unresolved.is_err());
        assert!(!ApprovalScope::is_approved(&unresolved, &approvals));
        assert_eq!(missing_args, requested);
        assert_eq!(
            file_action_effective_risk(&unresolved, Risk::Moderate, &[], &[]),
            Risk::Moderate
        );

        // Empty-path fallback scopes are never cacheable.
        let empty =
            ApprovalScope::prepare("file_action", &mut json!({ "action": "open" })).unwrap();
        let empty_approvals = std::collections::HashSet::from([empty]);
        let empty_again = ApprovalScope::prepare("file_action", &mut json!({ "action": "open" }));
        assert!(!ApprovalScope::is_approved(&empty_again, &empty_approvals));
    }

    #[test]
    fn file_action_confirmation_details_lists_resolved_target_paths() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut args = json!({ "action": "extract_text", "paths": [root.join("src").join("..").join("Cargo.toml")] });
        ApprovalScope::prepare("file_action", &mut args).unwrap();
        let canonical = root.join("Cargo.toml").canonicalize().unwrap();
        let details = file_action_confirmation_details(&args, &[], &[]).unwrap();
        assert_eq!(details, format!("Файлы:\n{}", canonical.display()));

        let fallback = file_action_confirmation_details(
            &json!({ "action": "open" }),
            &["/tmp/attached.txt".into()],
            &["/tmp/shown.txt".into()],
        );
        assert_eq!(fallback.as_deref(), Some("Файлы:\n/tmp/attached.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn file_action_rejects_symlink_traversal_out_of_attached_folder() {
        let dir = std::env::temp_dir().join(format!("jarvis-file-action-{}", uuid::Uuid::new_v4()));
        let attached_dir = dir.join("attached");
        std::fs::create_dir_all(&attached_dir).unwrap();
        let outside = dir.join("secret.txt");
        let link = attached_dir.join("escape.txt");
        std::fs::write(&outside, "secret").unwrap();
        std::os::unix::fs::symlink(&outside, &link).unwrap();

        let mut args = json!({ "action": "extract_text", "paths": [&link] });
        let scope = ApprovalScope::prepare("file_action", &mut args);
        let canonical_outside = outside.canonicalize().unwrap();
        let attached = vec![attached_dir.to_string_lossy().to_string()];
        let effective = file_action_effective_risk(&scope, Risk::Moderate, &attached, &[]);
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            scope.unwrap(),
            ApprovalScope::FileAction {
                action: "extract_text".into(),
                paths: vec![canonical_outside.clone()],
            }
        );
        assert_eq!(args["paths"], json!([canonical_outside]));
        assert_eq!(effective, Risk::Moderate);
    }

    #[test]
    fn calls_without_results_are_answered_not_executed() {
        let call = |id: &str| ToolCall {
            id: id.into(),
            name: "input_key".into(),
            arguments: "{}".into(),
            extra: None,
        };
        let mut asked = ChatMessage::text(Role::Assistant, "");
        asked.tool_calls = vec![call("a"), call("b")];
        let msgs = vec![
            ChatMessage::text(Role::User, "нажми enter"),
            asked,
            ChatMessage::tool_result("a", "{\"ok\":true}"),
            ChatMessage::text(Role::User, "привет"),
        ];
        let out = answer_dangling_calls(msgs);
        assert_eq!(out.len(), 5);
        assert_eq!(out[2].tool_call_id.as_deref(), Some("a"));
        assert_eq!(out[3].tool_call_id.as_deref(), Some("b"));
        assert_eq!(out[3].joined_text(), NOT_EXECUTED);
        assert_eq!(out[4].role, Role::User);
    }

    #[test]
    fn truncation_respects_char_boundaries() {
        let s = "привет".repeat(10);
        let t = truncate_chars(&s, 7);
        assert!(t.starts_with("привет"));
        assert!(t.ends_with("[обрезано]"));
    }

    #[test]
    fn only_json_objects_are_tool_arguments() {
        for raw in ["", "{", "null", "[]", "42", r#""{}""#, r#""текст""#] {
            assert!(parse_tool_arguments(raw).is_err());
        }
        assert_eq!(
            parse_tool_arguments(r#"{"title":"Привет"}"#).unwrap(),
            json!({"title": "Привет"})
        );
    }

    #[test]
    fn external_tool_output_keeps_json_when_the_result_is_large() {
        let short = external_tool_output("test", ToolOutput::ok("Готово", json!({ "count": 1 })));
        assert_eq!(
            serde_json::from_str::<Value>(&short).unwrap(),
            json!({ "ok": true, "summary": "Готово", "data": { "count": 1 } })
        );
        let long = external_tool_output(
            "test",
            ToolOutput::fail("Не удалось", json!({ "details": "текст".repeat(2000) })),
        );
        assert_eq!(
            serde_json::from_str::<Value>(&long).unwrap(),
            json!({ "ok": false, "summary": "Не удалось", "data": null, "truncated": true })
        );
    }

    #[test]
    fn truncated_note_search_keeps_as_many_ranked_hits_as_fit() {
        let hits: Vec<Value> = (0..8)
            .map(|i| {
                json!({
                    "path": format!("заметки/заметка-{i}.md"),
                    "lines": vec![format!("1: {}", r#"«строка» "цитата""#.repeat(11)); 4],
                })
            })
            .collect();
        let summary = "Нашёл в заметках: 8";
        let encoded = external_tool_output(
            "brain_search",
            ToolOutput::ok(summary, json!({ "hits": hits })),
        );
        assert!(encoded.chars().count() <= 6000);
        let parsed: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(parsed["summary"], summary);
        assert_eq!(parsed["truncated"], true);
        let kept = parsed["data"]["hits"].as_array().unwrap();
        assert!(!kept.is_empty() && kept.len() < hits.len());
        assert_eq!(kept, &hits[..kept.len()]);
        assert!(encoded.chars().count() + 1 + hits[kept.len()].to_string().chars().count() > 6000);
    }

    #[test]
    fn user_message_attaches_pending_area_as_image_part() {
        let area = crate::area::PendingArea {
            id: "a1".into(),
            data_url: "data:image/jpeg;base64,AAAA".into(),
            thumb_data_url: "data:image/jpeg;base64,BBBB".into(),
            width: 640,
            height: 320,
            screen_rect: crate::platform::display::Rect {
                x: 10,
                y: 20,
                width: 640,
                height: 320,
            },
            source: crate::area::AreaSource::Picker,
            window_title: Some("VS Code".into()),
            created_at: std::time::Instant::now(),
        };
        let msg = super::build_user_message("что это за ошибка?", &[], Some(&area));
        assert_eq!(msg.role, Role::User);
        assert!(msg.has_images());
        assert!(msg.joined_text().contains("640×320"));
        assert!(msg.joined_text().contains("VS Code"));
        assert!(msg.parts.iter().any(|p| matches!(p, crate::ai::types::Part::Image { data_url } if data_url == "data:image/jpeg;base64,AAAA")));
    }

    #[test]
    fn compact_completed_turn_strips_images_and_shrinks_large_tool_outputs() {
        let long_data = "x".repeat(600);
        let mut history = vec![
            ChatMessage {
                role: Role::User,
                parts: vec![
                    crate::ai::types::Part::Text { text: "что тут?".into() },
                    crate::ai::types::Part::Image { data_url: "data:image/png;base64,AAAA".into() },
                ],
                tool_calls: vec![],
                tool_call_id: None,
            },
            ChatMessage::tool_result("c1", serde_json::json!({ "ok": true, "summary": "Найдено 12 файлов", "data": { "blob": long_data } }).to_string()),
            ChatMessage::tool_result("c2", serde_json::json!({ "ok": true, "summary": "Коротко" }).to_string()),
            ChatMessage::text(Role::Assistant, "Вот результат."),
        ];
        super::compact_completed_turn(&mut history, 0);
        assert!(!history[0].has_images());
        assert!(history[0].joined_text().contains("[изображение опущено]"));
        let c1: serde_json::Value = serde_json::from_str(&history[1].joined_text()).unwrap();
        assert_eq!(c1["ok"], true);
        assert_eq!(c1["summary"], "Найдено 12 файлов");
        assert!(c1.get("data").is_none());
        assert!(history[2].joined_text().contains("Коротко"));
        assert_eq!(history[3].joined_text(), "Вот результат.");
    }

    #[test]
    fn build_user_message_async_keeps_tokio_worker_responsive_for_large_images() {
        let dir = std::env::temp_dir().join(format!("jarvis-offload-img-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let img_path = dir.join("large_screenshot.png");

        // Build a large synthetic PNG (>1568px) so decode + thumbnail + JPEG encode does real CPU work.
        let mut img = image::RgbImage::new(2200, 1600);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = image::Rgb([
                ((x * 3 + y) % 256) as u8,
                ((x + y * 5) % 256) as u8,
                ((x ^ y) % 256) as u8,
            ]);
        }
        img.save(&img_path).unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let msg = rt.block_on(async {
            let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let ticks = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let done_probe = std::sync::Arc::clone(&done);
            let ticks_probe = std::sync::Arc::clone(&ticks);

            let probe = tokio::spawn(async move {
                while !done_probe.load(std::sync::atomic::Ordering::Relaxed) {
                    ticks_probe.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                }
            });

            // Let the probe start before launching attachment preprocessing.
            tokio::task::yield_now().await;
            let before = ticks.load(std::sync::atomic::Ordering::Relaxed);

            let attachments = std::sync::Arc::new(vec![
                img_path.to_string_lossy().into_owned(),
                img_path.to_string_lossy().into_owned(),
            ]);
            let msg = super::build_user_message_async("проверь скриншот".into(), attachments, None).await;

            let during = ticks.load(std::sync::atomic::Ordering::Relaxed).saturating_sub(before);
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            probe.await.unwrap();

            assert!(
                during >= 1,
                "single-threaded Tokio worker was stalled during attachment preprocessing (probe ticks during work: {during})"
            );
            msg
        });

        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(msg.role, Role::User);
        assert!(msg.joined_text().contains("проверь скриншот"));
        let image_parts = msg
            .parts
            .iter()
            .filter(|p| matches!(p, crate::ai::types::Part::Image { data_url } if data_url.starts_with("data:image/jpeg;base64,")))
            .count();
        assert_eq!(image_parts, 2);
    }

    #[test]
    fn push_history_preserves_deferred_user_order_and_strips_images_off_worker() {
        let store = std::sync::Arc::new(crate::store::Store::in_memory().unwrap());
        store.create_conversation("c1").unwrap();

        let inner = parking_lot::Mutex::new(super::Inner {
            conversation_id: "c1".into(),
            history: Vec::new(),
            loaded: true,
            active: None,
            confirms: std::collections::HashMap::new(),
            approvals: std::collections::HashSet::new(),
            pending_reports: Vec::new(),
            pending_messages: Vec::new(),
            waiters: std::collections::HashMap::new(),
            deferred_user: Some(("c1".into(), ChatMessage::text(Role::User, "тихий вопрос"))),
            warned_models: std::collections::HashSet::new(),
        });

        // persist=false must leave deferred_user intact and schedule no disk write.
        let skipped = super::record_history_in_memory(
            &inner,
            "c1",
            ChatMessage::text(Role::User, "тихий вопрос"),
            None,
            None,
            None,
            false,
        );
        assert!(skipped.is_none());
        assert!(inner.lock().deferred_user.is_some());

        // persist=true must take deferred_user, keep image in memory, and strip image for disk.
        let assistant_with_image = ChatMessage {
            role: Role::Assistant,
            parts: vec![
                crate::ai::types::Part::Text {
                    text: "ответ с картинкой".into(),
                },
                crate::ai::types::Part::Image {
                    data_url: "data:image/jpeg;base64,AAAA".into(),
                },
            ],
            tool_calls: vec![],
            tool_call_id: None,
        };
        let work = super::record_history_in_memory(
            &inner,
            "c1",
            assistant_with_image,
            None,
            None,
            None,
            true,
        )
        .expect("expected persistence work");
        assert!(inner.lock().deferred_user.is_none());
        assert!(inner.lock().history.last().unwrap().has_images());
        assert!(!work.message.has_images());

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let store_bg = std::sync::Arc::clone(&store);
        rt.block_on(async move {
            tokio::task::spawn_blocking(move || super::persist_history_blocking(&store_bg, work))
                .await
                .unwrap();
        });

        let saved = store.messages("c1").unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].message.role, Role::User);
        assert_eq!(saved[0].message.joined_text(), "тихий вопрос");
        assert_eq!(saved[1].message.role, Role::Assistant);
        assert_eq!(saved[1].message.joined_text(), "ответ с картинкой");
        assert!(!saved[1].message.has_images());
    }

    #[test]
    fn is_attached_file_resolves_paths_off_tokio_worker() {
        let dir = std::env::temp_dir().join(format!("jarvis-attached-{}", uuid::Uuid::new_v4()));
        let sub = dir.join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("note.txt");
        let other = dir.join("other.txt");
        std::fs::write(&file, "hello").unwrap();
        std::fs::write(&other, "world").unwrap();

        let canonical_file = file.canonicalize().unwrap();
        let canonical_other = other.canonicalize().unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(async {
            let attached_dir = std::sync::Arc::new(vec![sub.to_string_lossy().into_owned()]);
            assert!(
                super::is_attached_file(
                    canonical_file.clone(),
                    std::sync::Arc::clone(&attached_dir)
                )
                .await
            );
            assert!(!super::is_attached_file(canonical_other.clone(), attached_dir).await);

            let attached_exact = std::sync::Arc::new(vec![file.to_string_lossy().into_owned()]);
            assert!(super::is_attached_file(canonical_file, attached_exact).await);
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fast_turn_history_tail_filters_caps_and_trims_leading_non_user() {
        let mut with_call = ChatMessage::text(Role::Assistant, "calling");
        with_call.tool_calls.push(ToolCall {
            id: "c1".into(),
            name: "web_search".into(),
            arguments: "{}".into(),
            extra: None,
        });
        let history = vec![
            ChatMessage::text(Role::User, "old"),
            ChatMessage::text(Role::Assistant, "a0"),
            ChatMessage::text(Role::User, "[tool-image] screenshot"),
            ChatMessage::text(Role::User, "   "),
            ChatMessage::text(Role::Assistant, "  "),
            with_call,
            ChatMessage::tool_result("c1", r#"{"ok":true}"#),
            ChatMessage::text(Role::System, "sys"),
            ChatMessage::text(Role::User, "u1"),
            ChatMessage::text(Role::Assistant, "a1"),
            ChatMessage::text(Role::User, "u2"),
            ChatMessage::text(Role::Assistant, "a2"),
            ChatMessage::text(Role::User, "u3"),
        ];
        let texts: Vec<String> = super::fast_turn_history_tail(&history)
            .into_iter()
            .map(|m| m.joined_text())
            .collect();
        // Last 6 eligible are [a0, u1, a1, u2, a2, u3]; leading assistant a0 is trimmed.
        assert_eq!(texts, ["u1", "a1", "u2", "a2", "u3"]);
        // Six eligible messages starting with a user message are all kept.
        let six = vec![
            ChatMessage::text(Role::User, "u0"),
            ChatMessage::text(Role::User, "u1"),
            ChatMessage::text(Role::Assistant, "a1"),
            ChatMessage::text(Role::User, "u2"),
            ChatMessage::text(Role::Assistant, "a2"),
            ChatMessage::text(Role::User, "u3"),
            ChatMessage::text(Role::Assistant, "a3"),
        ];
        let six_texts: Vec<String> = super::fast_turn_history_tail(&six)
            .into_iter()
            .map(|m| m.joined_text())
            .collect();
        assert_eq!(six_texts, ["u1", "a1", "u2", "a2", "u3", "a3"]);
        // Only assistant messages trim to empty.
        assert!(
            super::fast_turn_history_tail(&[ChatMessage::text(Role::Assistant, "only")]).is_empty()
        );
    }
}
