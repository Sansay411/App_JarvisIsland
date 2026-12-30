//! ChatGPT with the user's own subscription, through OpenAI's Codex CLI
//! installed on this computer (`codex app-server`, the documented way to
//! build ChatGPT into another product). Signing in happens in the browser and
//! the tokens stay with Codex: Jarvis never reads or copies them.
//!
//! Codex brings an agent of its own; here it is only the model. Its shell,
//! browser, plugins and MCP servers are switched off at start (without that
//! it doesn't start at all), and Jarvis's tools are lent to it as dynamic
//! tools, so every action still goes through our confirmations.
//!
//! A step of the agent maps onto Codex like this: the model asks for a tool,
//! [`complete`] returns the call and parks the running turn; the next
//! [`complete`] brings the result, answers the parked call and the same turn
//! goes on. If the parked turn is gone, the history is replayed in a new one.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::types::{ChatMessage, Completion, Part, Role, StreamDelta, ToolCall, ToolSpec, Usage};
use crate::error::{AppError, AppResult};
use crate::platform::supervisor::{read_line_capped, which, Job};

/// Not a web address: requests go to the local Codex process.
pub const BASE: &str = "codex://chatgpt";
pub const DEFAULT_MODEL: &str = "gpt-6.3-astra";

/// Codex features that act on their own. `shell_tool` has to be among those
/// the installed version knows, or Jarvis won't use it.
const OFF: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "apps",
    "plugins",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "in_app_browser",
    "image_generation",
    "multi_agent",
    "multi_agent_v2",
    "memories",
    "hooks",
    "goals",
    "tool_suggest",
    "skill_mcp_dependency_install",
    "sleep_tool",
    "view_image",
    "skill_search",
    "workspace_dependencies",
    "remote_plugin",
    "shell_snapshot",
];
const CONFIG: &[&str] = &[
    "web_search=\"disabled\"",
    "project_doc_max_bytes=0",
    "include_permissions_instructions=false",
    "include_apps_instructions=false",
    "include_collaboration_mode_instructions=false",
    "include_environment_context=false",
    "skills.include_instructions=false",
];
/// What a turn may consist of; anything else is Codex acting by itself.
const ALLOWED_ITEMS: &[&str] = &[
    "userMessage",
    "agentMessage",
    "reasoning",
    "plan",
    "dynamicToolCall",
    "contextCompaction",
];
/// Only these variables reach Codex: no keys of other services.
pub(super) const ENV: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "USERPROFILE",
    "USERNAME",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "HOMEDRIVE",
    "HOMEPATH",
    "TEMP",
    "TMP",
    "HOME",
    "USER",
    "TMPDIR",
    "LANG",
    "CODEX_HOME",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// The model may ask for several tools at once; they arrive one by one.
const MORE_CALLS: Duration = Duration::from_millis(40);
/// A turn left without its tool results is dropped after this.
const PARK_TIME: Duration = Duration::from_secs(10 * 60);
const LOGIN_TIME: Duration = Duration::from_secs(10 * 60);
const MAX_MESSAGE_BYTES: usize = 32 << 20;
const MAX_CALLS: usize = 64;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn is_chatgpt_url(base_url: &str) -> bool {
    base_url.trim().trim_end_matches('/') == BASE
}

// ---------- the Codex process ----------

/// `(program, first arguments)` of the installed Codex CLI.
fn codex() -> Option<(PathBuf, Vec<String>)> {
    if let Some((node, script)) = crate::tools::codex_entry() {
        return Some((node, vec![script.display().to_string()]));
    }
    // Installed as a plain program (Homebrew, a release binary). A `.cmd`
    // shim is not one: cmd.exe would parse our arguments.
    which("codex")
        .filter(|p| !cfg!(windows) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .map(|p| (p, Vec::new()))
}

pub fn installed() -> bool {
    codex().is_some()
}

fn not_installed() -> AppError {
    AppError::Provider(
        "ChatGPT недоступен: на компьютере нет Codex CLI. Установите его в Настройках → «Модель» → «Аккаунты».".into(),
    )
}

fn work_dir() -> AppResult<PathBuf> {
    let dir = std::env::temp_dir().join("jarvis-chatgpt");
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::platform(format!("Нет рабочей папки для ChatGPT: {e}")))?;
    Ok(dir)
}

fn command(args: &[String]) -> AppResult<Command> {
    let (program, first) = codex().ok_or_else(not_installed)?;
    let mut cmd = Command::new(program);
    cmd.args(first)
        .args(args)
        .current_dir(work_dir()?)
        .env_clear()
        .kill_on_drop(true);
    for name in ENV {
        if let Some(v) = std::env::var_os(name) {
            cmd.env(name, v);
        }
    }
    Ok(cmd)
}

async fn output_of(args: &[String]) -> AppResult<String> {
    let mut cmd = command(args)?;
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.stdin(Stdio::null());
    let out = tokio::time::timeout(REQUEST_TIMEOUT, cmd.output())
        .await
        .map_err(|_| AppError::Timeout("Codex CLI не ответил за 30 секунд".into()))?
        .map_err(|e| AppError::platform(format!("Не удалось запустить Codex CLI: {e}")))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        tracing::warn!("codex {:?}: {}", args.last(), tail_of(&why));
        return Err(AppError::Provider(
            "Codex CLI недоступен: он завершился с ошибкой. Обновите его и повторите.".into(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn tail_of(s: &str) -> String {
    let n = s.chars().count();
    s.trim().chars().skip(n.saturating_sub(300)).collect()
}

/// Arguments that leave Codex nothing but the model, from
/// `codex features list`.
fn lockdown(features: &str) -> AppResult<Vec<String>> {
    let known: HashSet<&str> = features
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    if !known.contains(OFF[0]) {
        return Err(AppError::Provider(
            "ChatGPT недоступен: эта версия Codex CLI не даёт выключить свои команды. Обновите Codex CLI и Jarvis.".into(),
        ));
    }
    let mut args = Vec::new();
    for f in OFF.iter().filter(|f| known.contains(**f)) {
        args.extend(["--disable".to_string(), f.to_string()]);
    }
    for c in CONFIG {
        args.extend(["-c".to_string(), c.to_string()]);
    }
    Ok(args)
}

/// Switches off the user's own MCP servers for our process only.
fn without_mcp(list: &str) -> AppResult<Vec<String>> {
    let servers: Vec<Value> = serde_json::from_str(list.trim()).map_err(|_| {
        AppError::Provider("ChatGPT недоступен: Codex CLI не показал список MCP-серверов.".into())
    })?;
    let mut args = Vec::new();
    for s in &servers {
        let name = s["name"].as_str().unwrap_or_default();
        let plain = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
        if !plain {
            return Err(AppError::Provider(format!(
                "ChatGPT недоступен: MCP-сервер Codex «{name}» нельзя выключить из-за его имени. Переименуйте его в настройках Codex."
            )));
        }
        args.extend([
            "-c".to_string(),
            format!("mcp_servers.{name}.enabled=false"),
        ]);
    }
    Ok(args)
}

/// What the server says about one thread.
enum Event {
    Note { method: String, params: Value },
    Call { id: Value, params: Value },
}

type Reply = Result<Value, String>;

struct Server {
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    threads: Mutex<HashMap<String, mpsc::UnboundedSender<Event>>>,
    logins: Mutex<HashMap<String, oneshot::Sender<Reply>>>,
    next_id: AtomicU64,
    alive: AtomicBool,
    _child: Child,
    _job: Job,
}

static SERVER: tokio::sync::Mutex<Option<Arc<Server>>> = tokio::sync::Mutex::const_new(None);

async fn server() -> AppResult<Arc<Server>> {
    let mut slot = SERVER.lock().await;
    if let Some(s) = slot.as_ref().filter(|s| s.alive.load(Ordering::Relaxed)) {
        return Ok(s.clone());
    }
    let s = Server::start().await?;
    *slot = Some(s.clone());
    Ok(s)
}

pub async fn stop_server() {
    PARKED.lock().clear();
    // The job goes with the last owner and takes the process tree along.
    if let Some(s) = SERVER.lock().await.take() {
        s.shut();
    }
}

/// Starts Codex ahead of the first request.
pub async fn warm_up() {
    if let Err(e) = server().await {
        tracing::warn!("chatgpt warm-up: {e}");
    }
}

impl Server {
    async fn start() -> AppResult<Arc<Server>> {
        let started = Instant::now();
        let mut args = lockdown(&output_of(&["features".into(), "list".into()]).await?)?;
        let mut list = args.clone();
        list.extend(["mcp", "list", "--json"].map(String::from));
        let off = without_mcp(&output_of(&list).await?)?;
        args.extend(off);
        args.push("app-server".into());

        let mut cmd = command(&args)?;
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW | crate::platform::supervisor::CREATE_SUSPENDED);
        #[cfg(target_os = "macos")]
        cmd.process_group(0);
        let mut child = cmd
            .spawn()
            .map_err(|e| AppError::platform(format!("Не удалось запустить Codex CLI: {e}")))?;
        let job = match Job::new().and_then(|j| j.contain(&child).map(|()| j)) {
            Ok(j) => j,
            Err(e) => {
                let _ = child.start_kill();
                return Err(e);
            }
        };
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(AppError::internal("Нет каналов ввода-вывода Codex CLI"));
        };
        let s = Arc::new(Server {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::default(),
            threads: Mutex::default(),
            logins: Mutex::default(),
            next_id: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            _child: child,
            _job: job,
        });
        // Weak: a server nobody holds has to go away with its process.
        let reader = Arc::downgrade(&s);
        tokio::spawn(async move {
            let mut out = BufReader::new(stdout);
            while let Ok(Some((raw, cut))) = read_line_capped(&mut out, MAX_MESSAGE_BYTES).await {
                let Some(s) = reader.upgrade() else { return };
                if cut {
                    tracing::warn!("codex message over {MAX_MESSAGE_BYTES} bytes dropped");
                    continue;
                }
                if let Ok(msg) = serde_json::from_slice::<Value>(&raw) {
                    s.incoming(msg).await;
                }
            }
            if let Some(s) = reader.upgrade() {
                s.shut();
            }
        });
        s.request(
            "initialize",
            json!({
                "clientInfo": { "name": "jarvis_island", "title": "Jarvis", "version": env!("CARGO_PKG_VERSION") },
                "capabilities": { "experimentalApi": true },
            }),
        )
        .await?;
        s.send(&json!({ "method": "initialized" })).await?;
        tracing::info!(
            ms = started.elapsed().as_millis() as u64,
            "codex app-server ready"
        );
        Ok(s)
    }

    /// Wakes everyone who waits for this server; it takes no more requests.
    fn shut(&self) {
        self.alive.store(false, Ordering::Relaxed);
        self.pending.lock().clear();
        self.threads.lock().clear();
        self.logins.lock().clear();
    }

    async fn incoming(&self, msg: Value) {
        let method = msg["method"].as_str().map(str::to_string);
        let id = msg.get("id").filter(|v| !v.is_null()).cloned();
        match (method, id) {
            (None, Some(id)) => {
                if let Some(tx) = id.as_u64().and_then(|i| self.pending.lock().remove(&i)) {
                    let _ = tx.send(match msg.get("error") {
                        Some(e) => Err(e["message"].as_str().unwrap_or("ошибка").to_string()),
                        None => Ok(msg["result"].clone()),
                    });
                }
            }
            (Some(method), Some(id)) if method == "item/tool/call" => {
                let params = msg["params"].clone();
                let owner = self
                    .threads
                    .lock()
                    .get(params["threadId"].as_str().unwrap_or_default())
                    .cloned();
                let lost = owner.is_none_or(|tx| {
                    tx.send(Event::Call {
                        id: id.clone(),
                        params,
                    })
                    .is_err()
                });
                if lost {
                    let _ = self
                        .send(&json!({ "id": id, "result": failed_call("Запрос отменён") }))
                        .await;
                }
            }
            (Some(method), Some(id)) => {
                tracing::warn!(%method, "codex asked for something Jarvis doesn't allow");
                let _ = self.send(&denial(&method, id)).await;
            }
            (Some(method), None) => {
                let params = msg["params"].clone();
                if method == "account/login/completed" {
                    let id = params["loginId"].as_str().unwrap_or_default();
                    if let Some(tx) = self.logins.lock().remove(id) {
                        let _ = tx.send(if params["success"] == true {
                            Ok(Value::Null)
                        } else {
                            Err(params["error"]
                                .as_str()
                                .unwrap_or("вход не завершён")
                                .to_string())
                        });
                    }
                    return;
                }
                let owner = self
                    .threads
                    .lock()
                    .get(params["threadId"].as_str().unwrap_or_default())
                    .cloned();
                if let Some(tx) = owner {
                    let _ = tx.send(Event::Note { method, params });
                }
            }
            _ => {}
        }
    }

    async fn send(&self, msg: &Value) -> AppResult<()> {
        let gone = || AppError::Network("Codex CLI завершил работу".into());
        if !self.alive.load(Ordering::Relaxed) {
            return Err(gone());
        }
        let line = format!("{msg}\n");
        let mut w = self.stdin.lock().await;
        w.write_all(line.as_bytes()).await.map_err(|_| gone())?;
        w.flush().await.map_err(|_| gone())
    }

    async fn request(&self, method: &str, params: Value) -> AppResult<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        let sent = self
            .send(&json!({ "id": id, "method": method, "params": params }))
            .await;
        let reply = match sent {
            Ok(()) => tokio::time::timeout(REQUEST_TIMEOUT, rx).await,
            Err(e) => {
                self.pending.lock().remove(&id);
                return Err(e);
            }
        };
        match reply {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(text))) => {
                tracing::warn!(method, "codex: {}", tail_of(&text));
                Err(AppError::Provider(format!(
                    "ChatGPT недоступен: {}",
                    text.chars().take(200).collect::<String>()
                )))
            }
            Ok(Err(_)) => Err(AppError::Network("Codex CLI завершил работу".into())),
            Err(_) => {
                self.pending.lock().remove(&id);
                Err(AppError::Timeout(
                    "Codex CLI не ответил за 30 секунд".into(),
                ))
            }
        }
    }
}

fn failed_call(text: &str) -> Value {
    json!({ "success": false, "contentItems": [{ "type": "inputText", "text": text }] })
}

/// Codex never gets to act by itself, whatever it asks for.
fn denial(method: &str, id: Value) -> Value {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            json!({ "id": id, "result": { "decision": "cancel" } })
        }
        "execCommandApproval" | "applyPatchApproval" => {
            json!({ "id": id, "result": { "decision": "abort" } })
        }
        _ => {
            json!({ "id": id, "error": { "code": -32601, "message": "Not supported by this client" } })
        }
    }
}

// ---------- a turn ----------

/// A Codex turn waiting for the results of the tools it asked for.
struct Parked {
    turn: Turn,
    /// `(callId, request id)`, in the order asked.
    calls: Vec<(String, Value)>,
    fingerprint: u64,
    since: Instant,
}

static PARKED: Mutex<Vec<Parked>> = Mutex::new(Vec::new());

struct Turn {
    server: Arc<Server>,
    thread: String,
    id: String,
    events: mpsc::UnboundedReceiver<Event>,
    /// Calls already handed out: Codex may repeat one.
    seen: HashSet<String>,
}

impl Drop for Turn {
    /// Whatever ends our interest in a thread ends the thread.
    fn drop(&mut self) {
        self.server.threads.lock().remove(&self.thread);
        let (server, thread, turn) = (
            self.server.clone(),
            std::mem::take(&mut self.thread),
            std::mem::take(&mut self.id),
        );
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                if !turn.is_empty() {
                    let _ = server
                        .request(
                            "turn/interrupt",
                            json!({ "threadId": thread, "turnId": turn }),
                        )
                        .await;
                }
                let _ = server
                    .request("thread/unsubscribe", json!({ "threadId": thread }))
                    .await;
            });
        }
    }
}

/// Codex keeps names that start with `mcp__` for its own connections and
/// refuses the whole conversation over a single one (live 2026-12-29: with
/// Home Assistant connected every request failed before the model saw it).
/// Connected services travel under another prefix, there and back.
const OURS: &str = "mcp__";
const THEIRS: &str = "svc__";

fn wire_name(name: &str) -> String {
    match name.strip_prefix(OURS) {
        Some(rest) => format!("{THEIRS}{rest}"),
        None => name.to_string(),
    }
}

fn own_name(name: &str) -> String {
    match name.strip_prefix(THEIRS) {
        Some(rest) => format!("{OURS}{rest}"),
        None => name.to_string(),
    }
}

fn dynamic_tools(tools: &[ToolSpec]) -> Vec<Value> {
    let mut seen = HashSet::new();
    super::openai::tool_wire_json(tools)
        .into_iter()
        .filter_map(|t| {
            let f = &t["function"];
            let name = wire_name(f["name"].as_str()?);
            if !seen.insert(name.clone()) {
                return None;
            }
            let mut schema = f["parameters"].clone();
            if !schema.is_object() {
                schema = json!({});
            }
            schema["type"] = json!("object");
            let about = f["description"].as_str().unwrap_or_default();
            Some(json!({ "type": "function", "name": name, "description": about.replace(OURS, THEIRS), "inputSchema": schema }))
        })
        .collect()
}

/// Takes out what Codex refused, so that one odd tool of a connected service
/// doesn't cost all the others. False when the refusal is about something else.
fn drop_refused(tools: &mut Vec<Value>, error: &str) -> bool {
    if !error.contains("dynamic tool") {
        return false;
    }
    let before = tools.len();
    let named: HashSet<&str> = error
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .collect();
    let refused = |t: &Value| t["name"].as_str().is_some_and(|n| named.contains(n));
    if tools.iter().any(refused) {
        tools.retain(|t| !refused(t));
    } else {
        // It didn't say which: the built-in ones are known to fit.
        tools.retain(|t| !t["name"].as_str().is_some_and(|n| n.starts_with(THEIRS)));
    }
    tools.len() < before
}

/// The parked turn fits only the same model, instructions and tools.
fn fingerprint(model: &str, messages: &[ChatMessage], tools: &[ToolSpec]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    model.hash(&mut h);
    instructions(messages).hash(&mut h);
    for t in tools {
        t.name.hash(&mut h);
        t.description.hash(&mut h);
        t.parameters.to_string().hash(&mut h);
    }
    h.finish()
}

fn instructions(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .take_while(|m| m.role == Role::System)
        .map(ChatMessage::joined_text)
        .collect::<Vec<_>>()
        .join("\n\n")
        .replace(OURS, THEIRS)
}

fn content_items(parts: &[Part]) -> Vec<Value> {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } if text.trim().is_empty() => None,
            Part::Text { text } => Some(json!({ "type": "inputText", "text": text })),
            Part::Image { data_url } => Some(json!({ "type": "inputImage", "imageUrl": data_url })),
        })
        .collect()
}

/// Answers to the parked calls, when `messages` end with exactly those
/// calls and their results. What follows the results (screenshots, notes)
/// goes along with the last one.
fn answers(messages: &[ChatMessage], calls: &[(String, Value)]) -> Option<Vec<Vec<Value>>> {
    let at = messages.iter().rposition(|m| m.role == Role::Assistant)?;
    let asked = &messages[at].tool_calls;
    if asked.len() != calls.len() || !asked.iter().zip(calls).all(|(a, (id, _))| a.id == *id) {
        return None;
    }
    let tail = &messages[at + 1..];
    let mut out: Vec<Vec<Value>> = calls
        .iter()
        .map(|(id, _)| {
            tail.iter()
                .find(|m| m.role == Role::Tool && m.tool_call_id.as_deref() == Some(id))
                .map(|m| content_items(&m.parts))
        })
        .collect::<Option<_>>()?;
    let rest: Vec<Value> = tail
        .iter()
        .filter(|m| m.role != Role::Tool)
        .flat_map(|m| content_items(&m.parts))
        .collect();
    out.last_mut()?.extend(rest);
    Some(out)
}

/// `(history items, input of the new turn)` for a fresh thread.
fn replay(messages: &[ChatMessage]) -> (Vec<Value>, Vec<Value>) {
    let start = messages
        .iter()
        .position(|m| m.role != Role::System)
        .unwrap_or(messages.len());
    let messages = &messages[start..];
    // The user's last words open the turn; after tool results a nudge does.
    let split = match messages.last() {
        Some(m) if m.role == Role::User => messages.len() - 1,
        _ => messages.len(),
    };
    let message = |role: &str, kind: &str, m: &ChatMessage| {
        let content: Vec<Value> = m
            .parts
            .iter()
            .filter_map(|p| match p {
                Part::Text { text } if text.trim().is_empty() => None,
                Part::Text { text } => Some(json!({ "type": kind, "text": text })),
                Part::Image { .. } if role != "user" => None,
                Part::Image { data_url } => {
                    Some(json!({ "type": "input_image", "image_url": data_url }))
                }
            })
            .collect();
        (!content.is_empty())
            .then(|| json!({ "type": "message", "role": role, "content": content }))
    };
    let mut items: Vec<Value> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let result = |id: &str, text: &str| json!({ "type": "function_call_output", "call_id": id, "output": text });
    for m in &messages[..split] {
        if m.role == Role::Tool {
            let id = m.tool_call_id.clone().unwrap_or_default();
            if let Some(i) = open.iter().position(|o| *o == id) {
                open.remove(i);
                items.push(result(&id, &m.joined_text()));
            }
            continue;
        }
        // Every call needs an output, also one that was interrupted.
        for id in open.drain(..) {
            items.push(result(&id, "Результата нет: вызов был прерван."));
        }
        match m.role {
            Role::System => items.extend(message("developer", "input_text", m)),
            Role::User => items.extend(message("user", "input_text", m)),
            _ => {
                items.extend(message("assistant", "output_text", m));
                for c in &m.tool_calls {
                    items.push(json!({ "type": "function_call", "name": wire_name(&c.name), "arguments": c.arguments, "call_id": c.id }));
                    open.push(c.id.clone());
                }
            }
        }
    }
    for id in open.drain(..) {
        items.push(result(&id, "Результата нет: вызов был прерван."));
    }
    let mut input: Vec<Value> = messages[split..]
        .iter()
        .flat_map(|m| &m.parts)
        .filter_map(|p| match p {
            Part::Text { text } if text.trim().is_empty() => None,
            Part::Text { text } => {
                Some(json!({ "type": "text", "text": text, "text_elements": [] }))
            }
            Part::Image { data_url } => Some(json!({ "type": "image", "url": data_url })),
        })
        .collect();
    if input.is_empty() {
        input.push(json!({ "type": "text", "text": "Продолжай по результатам инструментов.", "text_elements": [] }));
    }
    (items, input)
}

fn turn_error(error: &Value, model: &str) -> AppError {
    let info = &error["codexErrorInfo"];
    let detail: String = error["message"]
        .as_str()
        .unwrap_or("неизвестная ошибка")
        .chars()
        .take(300)
        .collect();
    match info.as_str().unwrap_or_default() {
        "usageLimitExceeded" | "sessionBudgetExceeded" => AppError::Provider(
            "Лимит вашей подписки ChatGPT исчерпан. Он обновится сам, а пока можно выбрать другую модель.".into(),
        ),
        "rateLimitExceeded" => AppError::RateLimited(20),
        "serverOverloaded" | "internalServerError" | "policyCapacityUnavailable" => {
            AppError::Provider("ChatGPT временно недоступен".into())
        }
        "unauthorized" => AppError::Provider(
            "ChatGPT недоступен: войдите в аккаунт в Настройках → «Модель» → «Аккаунты».".into(),
        ),
        "modelNotFound" => {
            AppError::Provider(format!("Модель «{model}» недоступна в вашей подписке ChatGPT"))
        }
        "contextWindowExceeded" => {
            AppError::Provider("Разговор не помещается в контекст модели. Начните новый.".into())
        }
        _ if info.is_object() => AppError::Network(format!("Связь с ChatGPT прервалась: {detail}")),
        _ => AppError::Provider(format!("Ошибка ChatGPT: {detail}")),
    }
}

async fn open_turn(model: &str, messages: &[ChatMessage], tools: &[ToolSpec]) -> AppResult<Turn> {
    let server = server().await?;
    let mut dynamic = dynamic_tools(tools);
    let started = loop {
        let r = server
            .request(
                "thread/start",
                json!({
                    "baseInstructions": instructions(messages),
                    "model": model,
                    "cwd": work_dir()?,
                    "sandbox": "read-only",
                    "approvalPolicy": "never",
                    "ephemeral": true,
                    "environments": [],
                    "dynamicTools": dynamic,
                }),
            )
            .await;
        match r {
            Err(AppError::Provider(e)) if drop_refused(&mut dynamic, &e) => {
                tracing::warn!(
                    left = dynamic.len(),
                    "codex refused a tool, going on without it"
                );
            }
            r => break r?,
        }
    };
    let thread = started["thread"]["id"]
        .as_str()
        .ok_or_else(|| AppError::Provider("ChatGPT недоступен: Codex не открыл разговор".into()))?
        .to_string();
    let (tx, events) = mpsc::unbounded_channel();
    server.threads.lock().insert(thread.clone(), tx);
    let mut turn = Turn {
        server: server.clone(),
        thread: thread.clone(),
        id: String::new(),
        events,
        seen: HashSet::new(),
    };
    let (items, input) = replay(messages);
    if !items.is_empty() {
        server
            .request(
                "thread/inject_items",
                json!({ "threadId": thread, "items": items }),
            )
            .await?;
    }
    let begun = server
        .request(
            "turn/start",
            // Quick by default: a desktop command shouldn't wait for long
            // reasoning (3 calls in 6 to 9 s, measured 2026-12-30).
            json!({ "threadId": thread, "effort": "low", "input": input }),
        )
        .await?;
    turn.id = begun["turn"]["id"].as_str().unwrap_or_default().to_string();
    Ok(turn)
}

/// The parked turn these messages answer, with the results already sent.
async fn resume(messages: &[ChatMessage], fingerprint: u64) -> Option<Turn> {
    let (parked, replies) = {
        let mut list = PARKED.lock();
        list.retain(|p| {
            p.since.elapsed() < PARK_TIME && p.turn.server.alive.load(Ordering::Relaxed)
        });
        let (at, replies) = list.iter().enumerate().find_map(|(i, p)| {
            (p.fingerprint == fingerprint)
                .then(|| answers(messages, &p.calls))
                .flatten()
                .map(|r| (i, r))
        })?;
        (list.remove(at), replies)
    };
    let mut turn = parked.turn;
    // It may have ended while the tool ran.
    while let Ok(ev) = turn.events.try_recv() {
        match ev {
            Event::Note { method, .. } if method == "turn/completed" => {
                turn.id.clear();
                return None;
            }
            _ => {}
        }
    }
    for ((_, id), items) in parked.calls.iter().zip(replies) {
        let items = if items.is_empty() {
            vec![json!({ "type": "inputText", "text": "(пусто)" })]
        } else {
            items
        };
        turn.server
            .send(&json!({ "id": id, "result": { "success": true, "contentItems": items } }))
            .await
            .ok()?;
    }
    Some(turn)
}

/// One step of the agent: text, or the tools the model wants run.
pub(super) async fn complete(
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
    cancel: &CancellationToken,
    on_delta: &mut (dyn FnMut(StreamDelta) + Send),
) -> AppResult<Completion> {
    let started = Instant::now();
    let fp = fingerprint(model, messages, tools);
    // Dropping the future or the turn interrupts it on Codex's side too.
    let mut turn = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(AppError::Cancelled),
        t = async {
            match resume(messages, fp).await {
                Some(t) => Ok(t),
                None => open_turn(model, messages, tools).await,
            }
        } => t?,
    };
    let mut text = String::new();
    let mut calls: Vec<(String, Value)> = Vec::new();
    let mut tool_calls: Vec<ToolCall> = Vec::new();
    let mut usage: Option<Usage> = None;
    let mut first_token_ms = None;
    let ms = || started.elapsed().as_millis() as u64;
    let mut finished = false;
    loop {
        let wait = if calls.is_empty() {
            IDLE_TIMEOUT
        } else {
            MORE_CALLS
        };
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
            n = tokio::time::timeout(wait, turn.events.recv()) => n,
        };
        let ev = match next {
            Err(_) if !calls.is_empty() => break,
            Err(_) => return Err(AppError::Timeout("ChatGPT не ответил за две минуты".into())),
            Ok(None) => return Err(AppError::Network("Codex CLI завершил работу".into())),
            Ok(Some(ev)) => ev,
        };
        match ev {
            Event::Call { id, params } => {
                let call = params["callId"].as_str().unwrap_or_default().to_string();
                let name = own_name(params["tool"].as_str().unwrap_or_default());
                if !turn.seen.insert(call.clone()) || calls.len() >= MAX_CALLS {
                    let reply = failed_call("Этот вызов уже выполнен, не повторяй его.");
                    turn.server
                        .send(&json!({ "id": id, "result": reply }))
                        .await?;
                    continue;
                }
                first_token_ms.get_or_insert(ms());
                on_delta(StreamDelta::ToolCallStarted {
                    index: calls.len(),
                    name: name.clone(),
                });
                tool_calls.push(ToolCall {
                    id: call.clone(),
                    name,
                    arguments: match &params["arguments"] {
                        Value::String(s) => s.clone(),
                        Value::Null => "{}".into(),
                        v => v.to_string(),
                    },
                    extra: None,
                });
                calls.push((call, id));
            }
            Event::Note { method, params } => match method.as_str() {
                "item/agentMessage/delta" => {
                    let piece = params["delta"].as_str().unwrap_or_default();
                    if !piece.is_empty() {
                        first_token_ms.get_or_insert(ms());
                        text.push_str(piece);
                        on_delta(StreamDelta::Text(piece.to_string()));
                    }
                }
                "item/started" => {
                    let kind = params["item"]["type"].as_str().unwrap_or_default();
                    if !ALLOWED_ITEMS.contains(&kind) {
                        tracing::error!(kind, "codex started something of its own, stopped");
                        stop_server().await;
                        return Err(AppError::Provider(
                            "ChatGPT недоступен: Codex попытался действовать сам, в обход Jarvis, и остановлен. Обновите Codex CLI.".into(),
                        ));
                    }
                    // Two messages in one answer.
                    if kind == "agentMessage" && !text.is_empty() && !text.ends_with('\n') {
                        text.push_str("\n\n");
                        on_delta(StreamDelta::Text("\n\n".into()));
                    }
                }
                "thread/tokenUsage/updated" => {
                    let u = &params["tokenUsage"]["last"];
                    let n = |k: &str| u[k].as_u64().unwrap_or(0);
                    usage = Some(Usage {
                        prompt_tokens: n("inputTokens"),
                        completion_tokens: n("outputTokens"),
                        cached_tokens: n("cachedInputTokens"),
                    });
                }
                "turn/completed" => {
                    turn.id.clear();
                    match params["turn"]["status"].as_str().unwrap_or_default() {
                        "completed" => finished = true,
                        "interrupted" => {
                            return Err(AppError::Network("Ответ ChatGPT прерван".into()))
                        }
                        _ => return Err(turn_error(&params["turn"]["error"], model)),
                    }
                    break;
                }
                _ => {}
            },
        }
    }
    if finished && !calls.is_empty() {
        return Err(AppError::Network(
            "Ответ модели оборвался посреди вызова инструмента".into(),
        ));
    }
    let u = usage.clone().unwrap_or_default();
    tracing::info!(
        model,
        prompt = u.prompt_tokens,
        cached = u.cached_tokens,
        completion = u.completion_tokens,
        first_token_ms,
        ms = ms(),
        tools = tool_calls.len(),
        "llm usage"
    );
    if !calls.is_empty() {
        PARKED.lock().push(Parked {
            turn,
            calls,
            fingerprint: fp,
            since: Instant::now(),
        });
        // Results that never come must not hold the turn for good.
        tokio::spawn(async {
            tokio::time::sleep(PARK_TIME).await;
            PARKED.lock().retain(|p| p.since.elapsed() < PARK_TIME);
        });
    }
    Ok(Completion {
        finish_reason: Some(
            if tool_calls.is_empty() {
                "stop"
            } else {
                "tool_calls"
            }
            .into(),
        ),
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
        first_token_ms,
    })
}

// ---------- account ----------

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limit {
    pub used_percent: i64,
    /// Unix seconds.
    pub resets_at: Option<i64>,
    pub window_mins: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// The service's own CLI is on this computer.
    pub installed: bool,
    pub signed_in: bool,
    pub email: Option<String>,
    /// `free`, `plus`, `pro`…
    pub plan: Option<String>,
    pub limits: Vec<Limit>,
    /// Why the state is unknown.
    pub error: Option<String>,
}

fn limits_of(v: &Value) -> Vec<Limit> {
    ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = &v["rateLimits"][k];
            Some(Limit {
                used_percent: w["usedPercent"].as_i64()?,
                resets_at: w["resetsAt"].as_i64(),
                window_mins: w["windowDurationMins"].as_i64(),
            })
        })
        .collect()
}

pub async fn account() -> Account {
    if !installed() {
        return Account::default();
    }
    let read = async {
        let s = server().await?;
        let a = s.request("account/read", json!({})).await?;
        let a = &a["account"];
        let mut out = Account {
            installed: true,
            // An API key in Codex would be billed per request: not a plan.
            signed_in: a["type"] == "chatgpt",
            email: a["email"].as_str().map(str::to_string),
            plan: a["planType"].as_str().map(str::to_string),
            ..Account::default()
        };
        if out.signed_in {
            if let Ok(v) = s.request("account/rateLimits/read", json!({})).await {
                out.limits = limits_of(&v);
            }
        }
        Ok::<_, AppError>(out)
    };
    read.await.unwrap_or_else(|e| Account {
        installed: true,
        error: Some(e.to_string()),
        ..Account::default()
    })
}

/// A sign-in waiting for the user in the browser.
static LOGIN: Mutex<Option<CancellationToken>> = Mutex::new(None);

pub fn cancel_login() {
    if let Some(c) = LOGIN.lock().take() {
        c.cancel();
    }
}

/// Opens OpenAI's sign-in page with `open` and waits until the user is done
/// there.
pub async fn login(open: impl FnOnce(String) -> AppResult<()>) -> AppResult<()> {
    cancel_login();
    let cancel = CancellationToken::new();
    *LOGIN.lock() = Some(cancel.clone());
    let s = server().await?;
    let r = s
        .request("account/login/start", json!({ "type": "chatgpt" }))
        .await?;
    let (Some(url), Some(id)) = (r["authUrl"].as_str(), r["loginId"].as_str()) else {
        return Err(AppError::Provider(
            "ChatGPT недоступен: Codex не дал страницу входа".into(),
        ));
    };
    // Only OpenAI's own page may ask for the account.
    let host = url::Url::parse(url)
        .ok()
        .filter(|u| u.scheme() == "https")
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default();
    if !["openai.com", "chatgpt.com"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
    {
        return Err(AppError::PermissionDenied(
            "Страница входа ведёт не на сайт OpenAI, она не открыта".into(),
        ));
    }
    let (tx, rx) = oneshot::channel();
    s.logins.lock().insert(id.to_string(), tx);
    open(url.to_string())?;
    let give_up = |e: AppError| async {
        s.logins.lock().remove(id);
        let _ = s
            .request("account/login/cancel", json!({ "loginId": id }))
            .await;
        Err(e)
    };
    let done = tokio::select! {
        _ = cancel.cancelled() => return give_up(AppError::Cancelled).await,
        r = tokio::time::timeout(LOGIN_TIME, rx) => r,
    };
    match done {
        Err(_) => give_up(AppError::Timeout("Вход не завершён за 10 минут".into())).await,
        Ok(Ok(Ok(_))) => {
            // A new process reads the new account and its models.
            stop_server().await;
            Ok(())
        }
        Ok(Ok(Err(why))) => Err(AppError::Provider(format!("Вход в ChatGPT: {why}"))),
        Ok(Err(_)) => Err(AppError::Network("Codex CLI завершил работу".into())),
    }
}

/// Signs Codex itself out on this computer.
pub async fn logout() -> AppResult<()> {
    server().await?.request("account/logout", json!({})).await?;
    stop_server().await;
    Ok(())
}

/// Models of the subscription: `(id, name, default)`.
pub async fn models() -> AppResult<Vec<(String, String, bool)>> {
    let r = server().await?.request("model/list", json!({})).await?;
    Ok(r["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["hidden"] != true)
        .filter_map(|m| {
            let id = m["model"].as_str()?.to_string();
            let name = m["displayName"].as_str().unwrap_or(&id).to_string();
            Some((id, name, m["isDefault"] == true))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn_with_calls(ids: &[&str]) -> ChatMessage {
        ChatMessage {
            role: Role::Assistant,
            parts: vec![],
            tool_calls: ids
                .iter()
                .map(|id| ToolCall {
                    id: id.to_string(),
                    name: "app_launch".into(),
                    arguments: "{}".into(),
                    extra: None,
                })
                .collect(),
            tool_call_id: None,
        }
    }

    fn spec(name: &str) -> ToolSpec {
        ToolSpec {
            name: name.into(),
            description: format!("Runs {name}"),
            parameters: json!({ "type": "object", "properties": { "name": { "type": "string" } } }),
        }
    }

    /// Live 2026-12-29: «dynamic tool name is reserved:
    /// mcp__home-assistant__HassTurnOn» failed every single request.
    #[test]
    fn connected_services_get_names_codex_accepts() {
        let real = "mcp__home-assistant__HassTurnOn";
        let wire = dynamic_tools(&[spec("screen_mark"), spec(real), spec(real)]);
        assert_eq!(wire.len(), 2, "no duplicates");
        assert!(
            wire.iter().all(|t| !t.to_string().contains("mcp__")),
            "{wire:?}"
        );
        assert_eq!(wire[0]["name"], "screen_mark");
        assert_eq!(own_name(wire[1]["name"].as_str().unwrap()), real);

        let mut called = turn_with_calls(&["a"]);
        called.tool_calls[0].name = real.into();
        let (items, _) = replay(&[ChatMessage::text(Role::User, "Включи свет"), called]);
        assert!(
            items.iter().any(|i| i["name"] == wire[1]["name"]),
            "{items:?}"
        );
        let system = [ChatMessage::text(
            Role::System,
            "Дом: инструменты mcp__…Hass*",
        )];
        assert_eq!(instructions(&system), "Дом: инструменты svc__…Hass*");
    }

    #[test]
    fn one_refused_tool_does_not_cost_the_rest() {
        let all = || dynamic_tools(&[spec("screen_mark"), spec("mcp__a__x"), spec("mcp__a__xy")]);
        let names = |t: &[Value]| -> Vec<String> {
            t.iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect()
        };
        let mut t = all();
        assert!(drop_refused(
            &mut t,
            "dynamic tool input schema is not supported for svc__a__x: bad"
        ));
        assert_eq!(names(&t), ["screen_mark", "svc__a__xy"]);
        let mut t = all();
        assert!(drop_refused(&mut t, "too many dynamic tools"));
        assert_eq!(names(&t), ["screen_mark"]);
        assert!(
            !drop_refused(&mut t, "too many dynamic tools"),
            "stops trying"
        );
        assert!(!drop_refused(&mut all(), "model not found"));
    }

    #[test]
    fn codex_without_a_shell_switch_is_refused() {
        assert!(lockdown("apps stable true\nplugins stable true").is_err());
        let args = lockdown("shell_tool  stable true\nplugins  beta false\nother x").unwrap();
        assert_eq!(
            args[..4],
            ["--disable", "shell_tool", "--disable", "plugins"]
        );
        assert!(args.contains(&"web_search=\"disabled\"".to_string()));
        assert!(
            !args.iter().any(|a| a == "hooks"),
            "unknown ones are errors"
        );
    }

    #[test]
    fn mcp_servers_are_off_or_nothing_starts() {
        let args = without_mcp(r#"[{"name":"figma"},{"name":"my-db_2"}]"#).unwrap();
        assert_eq!(args[1], "mcp_servers.figma.enabled=false");
        assert_eq!(args[3], "mcp_servers.my-db_2.enabled=false");
        assert!(without_mcp(r#"[{"name":"a.b"}]"#).is_err());
        assert!(without_mcp("oops").is_err());
    }

    #[test]
    fn requests_of_codex_itself_are_denied() {
        let d = denial("item/commandExecution/requestApproval", json!(7));
        assert_eq!(d["result"]["decision"], "cancel");
        assert_eq!(
            denial("execCommandApproval", json!(1))["result"]["decision"],
            "abort"
        );
        assert!(denial("item/permissions/requestApproval", json!(1))["error"].is_object());
    }

    #[test]
    fn results_answer_the_parked_calls_only_when_they_match() {
        let calls = vec![("a".to_string(), json!(1)), ("b".to_string(), json!(2))];
        let mut msgs = vec![
            ChatMessage::text(Role::System, "s"),
            ChatMessage::text(Role::User, "открой"),
            turn_with_calls(&["a", "b"]),
            ChatMessage::tool_result("b", "второй"),
            ChatMessage::tool_result("a", "первый"),
            ChatMessage {
                role: Role::User,
                parts: vec![
                    Part::Text {
                        text: "[tool-image]".into(),
                    },
                    Part::Image {
                        data_url: "data:image/png;base64,AA".into(),
                    },
                ],
                tool_calls: vec![],
                tool_call_id: None,
            },
        ];
        let got = answers(&msgs, &calls).unwrap();
        assert_eq!(got[0][0]["text"], "первый");
        assert_eq!(got[1][0]["text"], "второй");
        assert_eq!(got[1][2]["imageUrl"], "data:image/png;base64,AA");
        assert!(answers(&msgs, &calls[..1]).is_none());
        msgs.remove(4);
        assert!(answers(&msgs, &calls).is_none(), "a result is missing");
    }

    #[test]
    fn history_is_replayed_with_every_call_answered() {
        let msgs = vec![
            ChatMessage::text(Role::System, "s"),
            ChatMessage::text(Role::User, "раз"),
            turn_with_calls(&["a", "b"]),
            ChatMessage::tool_result("a", "ok"),
            ChatMessage::text(Role::Assistant, "готово"),
            ChatMessage::text(Role::User, "два"),
        ];
        let (items, input) = replay(&msgs);
        let kinds: Vec<&str> = items.iter().map(|i| i["type"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                "message",
                "function_call",
                "function_call",
                "function_call_output",
                "function_call_output",
                "message"
            ]
        );
        assert_eq!(items[4]["call_id"], "b");
        assert_eq!(input[0]["text"], "два");
        // After tool results the turn needs words to start with.
        let (_, input) = replay(&msgs[..4]);
        assert_eq!(input.len(), 1);
    }

    #[test]
    fn another_model_or_toolset_never_continues_a_turn() {
        let msgs = [ChatMessage::text(Role::System, "s")];
        let tool = ToolSpec {
            name: "wait".into(),
            description: String::new(),
            parameters: json!({}),
        };
        let a = fingerprint("m", &msgs, std::slice::from_ref(&tool));
        assert_eq!(a, fingerprint("m", &msgs, &[tool]));
        assert_ne!(a, fingerprint("m", &msgs, &[]));
        assert_ne!(a, fingerprint("n", &msgs, &[]));
    }

    #[test]
    fn a_spent_subscription_lets_the_backup_answer() {
        for info in [
            "usageLimitExceeded",
            "unauthorized",
            "modelNotFound",
            "serverOverloaded",
        ] {
            let e = turn_error(&json!({ "message": "x", "codexErrorInfo": info }), "m");
            assert!(crate::ai::unavailable(&e), "{info}: {e}");
        }
    }

    /// Real subscription, two harmless tools that run nothing:
    /// `cargo test --lib chatgpt_live -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "uses the ChatGPT account signed in to Codex"]
    async fn chatgpt_live() {
        let acc = account().await;
        println!(
            "signed in: {}, plan {:?}, limits {:?}, error {:?}",
            acc.signed_in, acc.plan, acc.limits, acc.error
        );
        assert!(acc.signed_in);
        println!("models: {:?}", models().await.unwrap());
        let tools = [
            ToolSpec {
                name: "app_launch".into(),
                description: "Open an app by name".into(),
                parameters: json!({ "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] }),
            },
            spec("mcp__home-assistant__HassTurnOn"),
        ];
        let mut msgs = vec![
            ChatMessage::text(Role::System, "You are Jarvis, a desktop agent. Act with tools. Answer in Russian, one short sentence."),
            ChatMessage::text(Role::User, "Открой блокнот, потом калькулятор."),
        ];
        let cancel = CancellationToken::new();
        let mut opened = Vec::new();
        for step in 0..6 {
            let t = Instant::now();
            let c = complete(DEFAULT_MODEL, &msgs, &tools, &cancel, &mut |_| {})
                .await
                .unwrap();
            println!(
                "step {step}: {} ms, calls {:?}, text {:?}, usage {:?}",
                t.elapsed().as_millis(),
                c.message
                    .tool_calls
                    .iter()
                    .map(|c| (&c.name, &c.arguments))
                    .collect::<Vec<_>>(),
                c.message.joined_text(),
                c.usage
            );
            let calls = c.message.tool_calls.clone();
            msgs.push(c.message);
            if calls.is_empty() {
                break;
            }
            for call in calls {
                opened.push(call.arguments.clone());
                msgs.push(ChatMessage::tool_result(&call.id, "{\"ok\":true}"));
            }
        }
        assert_eq!(opened.len(), 2, "{opened:?}");
        assert!(!msgs.last().unwrap().joined_text().is_empty());
        // The same history in a new thread: what happens after a restart.
        msgs.push(ChatMessage::text(Role::User, "Что ты сейчас открыл?"));
        let c = complete(DEFAULT_MODEL, &msgs, &[], &cancel, &mut |_| {})
            .await
            .unwrap();
        println!("replayed: {:?}", c.message.joined_text());
        assert!(c
            .message
            .joined_text()
            .to_lowercase()
            .contains("калькулятор"));
        stop_server().await;
    }
}
