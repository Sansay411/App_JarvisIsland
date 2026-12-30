//! Gemini with the user's own Google account, through Google's Antigravity
//! CLI installed on this computer (`agy acp`, its documented interface for
//! other programs). The unmodified CLI does the thinking and drives the
//! turn; Jarvis is its window and lends it tools over MCP. Signing in happens
//! in the browser and the tokens stay with Antigravity: Jarvis never reads or
//! copies them. Google's terms allow exactly this and forbid the rest (using
//! the sign-in elsewhere, serving the CLI as a bare model), so work that is
//! not the user's own conversation never goes here (see [`only_talks`]).
//!
//! Antigravity has a shell and a browser of its own. It runs as an agent
//! that has none of them ([`agent_file`]); an agent it can't find it
//! silently replaces with the full one, so [`Server::check`] makes sure ours
//! is in charge before the first word is sent.
//!
//! A turn: `session/prompt` starts it, every MCP call becomes a tool call of
//! [`complete`] and waits; the next [`complete`] brings the result. The
//! session lives on between turns and remembers the conversation.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

use super::chatgpt::{Account, Limit, ENV};
use super::types::{ChatMessage, Completion, Part, Role, StreamDelta, ToolCall, ToolSpec, Usage};
use crate::error::{AppError, AppResult};
use crate::platform::supervisor::{read_line_capped, which, Job};

/// Not a web address: requests go to the local Antigravity process.
pub const BASE: &str = "agy://antigravity";
pub const DEFAULT_MODEL: &str = "gemini-helium-low";

/// Name of our agent and of our MCP server.
const NAME: &str = "jarvis";
/// The one function our agent has.
const CALL_TOOL: &str = "call_mcp_tool";
/// Commands Antigravity announces only for its own full agent.
const FULL_AGENT: &[&str] = &["schedule", "teamwork", "browser"];
const REQUEST_TIMEOUT: Duration = Duration::from_secs(40);
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// Calls made together arrive one by one.
const MORE_CALLS: Duration = Duration::from_millis(60);
/// A turn left without its tool results is dropped after this.
const PARK_TIME: Duration = Duration::from_secs(10 * 60);
/// A finished session waits this long for the next request.
const KEEP_TIME: Duration = Duration::from_secs(30 * 60);
/// So many finished conversations are kept.
const KEEP_TALKS: usize = 3;
/// A session with more context than this starts over: it only gets slower.
const MAX_CONTEXT: u64 = 120_000;
const LOGIN_TIME: Duration = Duration::from_secs(10 * 60);
const MAX_MESSAGE_BYTES: usize = 32 << 20;
const MAX_CALLS: usize = 64;
const MAX_HISTORY_CHARS: usize = 24_000;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn is_antigravity_url(base_url: &str) -> bool {
    base_url.trim().trim_end_matches('/') == BASE
}

/// This account is for the user's own conversation. Jarvis's background work
/// (lessons, cards) is nobody's turn and must not spend it.
pub fn only_talks(base_url: &str) -> bool {
    is_antigravity_url(base_url)
}

// ---------- the Antigravity process ----------

fn agy() -> Option<PathBuf> {
    let home = |var: &str, tail: &[&str]| {
        let mut p = PathBuf::from(std::env::var_os(var)?);
        p.extend(tail);
        p.is_file().then_some(p)
    };
    let own = if cfg!(windows) {
        home("LOCALAPPDATA", &["agy", "bin", "agy.exe"])
    } else {
        home("HOME", &[".local", "bin", "agy"])
    };
    own.or_else(|| {
        // Not a `.cmd` shim: cmd.exe would parse our arguments.
        which("agy").filter(|p| {
            !cfg!(windows) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        })
    })
}

pub fn installed() -> bool {
    agy().is_some()
}

fn signed_out() -> AppError {
    AppError::Provider(
        "Gemini через Antigravity недоступен: войдите в аккаунт Google в Настройках → «Модель» → «Аккаунты».".into(),
    )
}

fn work_dir() -> AppResult<PathBuf> {
    let dir = std::env::temp_dir().join("jarvis-antigravity");
    std::fs::create_dir_all(dir.join(".agents").join("agents"))
        .map_err(|e| AppError::platform(format!("Нет рабочей папки для Antigravity: {e}")))?;
    Ok(dir)
}

fn command(args: &[&str]) -> AppResult<Command> {
    let program = agy().ok_or_else(|| {
        AppError::Provider(
            "Gemini через Antigravity недоступен: на компьютере нет Antigravity CLI. Установите его в Настройках → «Модель» → «Аккаунты».".into(),
        )
    })?;
    let mut cmd = Command::new(program);
    cmd.args(args)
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

enum Event {
    Update(Value),
    Call {
        name: String,
        args: Value,
        reply: oneshot::Sender<Vec<Value>>,
    },
    Done(Reply),
}

/// `(code, message)` of a refusal.
type Reply = Result<Value, (i64, String)>;

struct Server {
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
    /// Running prompts: request id → session.
    prompts: Mutex<HashMap<u64, String>>,
    sessions: Mutex<HashMap<String, mpsc::UnboundedSender<Event>>>,
    /// What the running agent can be commanded to do; tells which agent it is.
    commands: watch::Sender<Option<Vec<String>>>,
    checked: tokio::sync::Mutex<Option<Known>>,
    next_id: AtomicU64,
    /// Sessions that were lent tools so far.
    lent: AtomicU64,
    alive: AtomicBool,
    _child: Child,
    _job: Job,
}

/// What a session tells about the account.
#[derive(Clone, Default)]
struct Known {
    plan: Option<String>,
    /// `(id, name)`.
    models: Vec<(String, String)>,
}

static SERVER: tokio::sync::Mutex<Option<Arc<Server>>> = tokio::sync::Mutex::const_new(None);
/// The agent file and the session made from it belong together.
static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    KEPT.lock().clear();
    // The job goes with the last owner and takes the process tree along.
    if let Some(s) = SERVER.lock().await.take() {
        s.shut();
    }
}

/// Starts Antigravity ahead of the first request.
pub async fn warm_up() {
    let up = async { server().await?.check().await };
    if let Err(e) = up.await {
        tracing::warn!("antigravity warm-up: {e}");
    }
}

impl Server {
    async fn start() -> AppResult<Arc<Server>> {
        let started = Instant::now();
        let mut cmd = command(&[
            "acp",
            "--agent",
            NAME,
            "--include-default-customizations=false",
            "--disable-telemetry",
        ])?;
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW | crate::platform::supervisor::CREATE_SUSPENDED);
        #[cfg(target_os = "macos")]
        cmd.process_group(0);
        let mut child = cmd
            .spawn()
            .map_err(|e| AppError::platform(format!("Не удалось запустить Antigravity: {e}")))?;
        let job = match Job::new().and_then(|j| j.contain(&child).map(|()| j)) {
            Ok(j) => j,
            Err(e) => {
                let _ = child.start_kill();
                return Err(e);
            }
        };
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(AppError::internal("Нет каналов ввода-вывода Antigravity"));
        };
        let s = Arc::new(Server {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::default(),
            prompts: Mutex::default(),
            sessions: Mutex::default(),
            commands: watch::channel(None).0,
            checked: tokio::sync::Mutex::new(None),
            next_id: AtomicU64::new(1),
            lent: AtomicU64::new(0),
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
                    tracing::warn!("antigravity message over {MAX_MESSAGE_BYTES} bytes dropped");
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
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "jarvis_island", "title": "Jarvis", "version": env!("CARGO_PKG_VERSION") },
            }),
            REQUEST_TIMEOUT,
        )
        .await?;
        tracing::info!(
            ms = started.elapsed().as_millis() as u64,
            "antigravity ready"
        );
        Ok(s)
    }

    /// Opens a trial session once per process: the account works and the
    /// agent in charge is ours, without a shell. Nothing goes to the model.
    async fn check(self: &Arc<Self>) -> AppResult<Known> {
        let mut slot = self.checked.lock().await;
        if let Some(k) = slot.as_ref() {
            return Ok(k.clone());
        }
        let _one = OPENING.lock().await;
        write_agent("Ты Джарвис.", NAME, &[])?;
        let mut commands = self.commands.subscribe();
        let r = self
            .request(
                "session/new",
                json!({ "cwd": work_dir()?, "mcpServers": [] }),
                REQUEST_TIMEOUT,
            )
            .await?;
        let seen =
            tokio::time::timeout(Duration::from_secs(20), commands.wait_for(|c| c.is_some()))
                .await
                .ok()
                .and_then(|r| r.ok().and_then(|c| c.clone()))
                .unwrap_or_default();
        if let Some(id) = r["sessionId"].as_str() {
            let _ = self
                .request("session/close", json!({ "sessionId": id }), REQUEST_TIMEOUT)
                .await;
        }
        if !restricted(&seen) {
            tracing::error!(n = seen.len(), "antigravity runs with an agent of its own");
            self.shut();
            return Err(AppError::Provider(
                "Gemini через Antigravity недоступен: CLI не подтвердил, что его собственные команды выключены. Обновите Antigravity CLI и Jarvis.".into(),
            ));
        }
        let known = Known {
            plan: r["_meta"]["antigravity"]["tier"]["name"]
                .as_str()
                .map(str::to_string),
            models: models_of(&r),
        };
        *slot = Some(known.clone());
        Ok(known)
    }

    /// Wakes everyone who waits for this server; it takes no more requests.
    fn shut(&self) {
        self.alive.store(false, Ordering::Relaxed);
        self.pending.lock().clear();
        self.prompts.lock().clear();
        self.sessions.lock().clear();
    }

    fn tell(&self, session: &str, ev: Event) {
        let owner = self.sessions.lock().get(session).cloned();
        if let Some(tx) = owner {
            let _ = tx.send(ev);
        }
    }

    async fn incoming(&self, msg: Value) {
        let method = msg["method"].as_str();
        let id = msg.get("id").filter(|v| !v.is_null()).cloned();
        match (method, id) {
            (None, Some(id)) => {
                let Some(id) = id.as_u64() else { return };
                let reply = match msg.get("error").filter(|e| !e.is_null()) {
                    Some(e) => Err((
                        e["code"].as_i64().unwrap_or(0),
                        e["message"].as_str().unwrap_or("ошибка").to_string(),
                    )),
                    None => Ok(msg["result"].clone()),
                };
                let session = self.prompts.lock().remove(&id);
                if let Some(session) = session {
                    self.tell(&session, Event::Done(reply));
                    return;
                }
                let tx = self.pending.lock().remove(&id);
                if let Some(tx) = tx {
                    let _ = tx.send(reply);
                }
            }
            (Some("session/request_permission"), Some(id)) => {
                let _ = self.send(&permission(&msg["params"], id)).await;
            }
            (Some(method), Some(id)) => {
                tracing::warn!(%method, "antigravity asked for something Jarvis doesn't allow");
                let _ = self
                    .send(&json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Not supported by this client" } }))
                    .await;
            }
            (Some("session/update"), None) => {
                let update = &msg["params"]["update"];
                if update["sessionUpdate"] == "available_commands_update" {
                    let names = update["availableCommands"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|c| c["name"].as_str().map(str::to_string))
                        .collect();
                    self.commands.send_replace(Some(names));
                    return;
                }
                let session = msg["params"]["sessionId"].as_str().unwrap_or_default();
                self.tell(session, Event::Update(update.clone()));
            }
            _ => {}
        }
    }

    async fn send(&self, msg: &Value) -> AppResult<()> {
        let gone = || AppError::Network("Antigravity завершил работу".into());
        if !self.alive.load(Ordering::Relaxed) {
            return Err(gone());
        }
        let line = format!("{msg}\n");
        let mut w = self.stdin.lock().await;
        w.write_all(line.as_bytes()).await.map_err(|_| gone())?;
        w.flush().await.map_err(|_| gone())
    }

    async fn request(&self, method: &str, params: Value, limit: Duration) -> AppResult<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        let sent = self
            .send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await;
        if let Err(e) = sent {
            self.pending.lock().remove(&id);
            return Err(e);
        }
        match tokio::time::timeout(limit, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err((code, text)))) => {
                tracing::warn!(method, code, "antigravity: {}", short(&text));
                Err(refusal(code, &text))
            }
            Ok(Err(_)) => Err(AppError::Network("Antigravity завершил работу".into())),
            Err(_) => {
                self.pending.lock().remove(&id);
                Err(AppError::Timeout("Antigravity не ответил вовремя".into()))
            }
        }
    }
}

fn short(s: &str) -> String {
    s.trim().chars().take(300).collect()
}

/// Our agent has no use for Antigravity's own commands.
fn restricted(commands: &[String]) -> bool {
    !commands.is_empty() && !commands.iter().any(|c| FULL_AGENT.contains(&c.as_str()))
}

fn models_of(session: &Value) -> Vec<(String, String)> {
    session["models"]["availableModels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["modelId"].as_str()?;
            Some((id.to_string(), m["name"].as_str().unwrap_or(id).to_string()))
        })
        .collect()
}

/// Is this a call of a tool Jarvis itself lent?
fn is_ours(call: &Value) -> bool {
    let args = if call["rawInput"].is_object() {
        &call["rawInput"]
    } else {
        &call["args"]
    };
    call["name"] == CALL_TOOL
        && LENT
            .lock()
            .iter()
            .flat_map(|l| l.values())
            .any(|l| args["ServerName"] == l.server.as_str())
}

/// Jarvis asks the user itself, so its own tools pass; anything else is
/// Antigravity wanting to act alone.
fn permission(params: &Value, id: Value) -> Value {
    let want = if is_ours(&params["toolCall"]) {
        "allow_once"
    } else {
        tracing::warn!("antigravity asked to act by itself, refused");
        "reject_once"
    };
    let option = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["kind"] == want)
        .and_then(|o| o["optionId"].as_str());
    let outcome = match option {
        Some(o) => json!({ "outcome": "selected", "optionId": o }),
        None => json!({ "outcome": "cancelled" }),
    };
    json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": outcome } })
}

fn refusal(code: i64, text: &str) -> AppError {
    let low = text.to_lowercase();
    if low.contains("authentication required") || low.contains("unauthenticated") {
        return signed_out();
    }
    if ["quota", "exhausted", "limit reached", "rate limit", "429"]
        .iter()
        .any(|w| low.contains(w))
    {
        return AppError::Provider(
            "Лимит вашего аккаунта в Antigravity исчерпан. Он обновится сам, а пока можно выбрать другую модель.".into(),
        );
    }
    if ["overloaded", "unavailable", "503", "high demand"]
        .iter()
        .any(|w| low.contains(w))
    {
        return AppError::Provider("Gemini временно недоступен".into());
    }
    AppError::Provider(format!("Ошибка Antigravity ({code}): {}", short(text)))
}

// ---------- the tools, over MCP ----------

/// Under what name the tools of the `n`th session of one Antigravity process
/// are lent. A name taken once is taken until the process ends, closed session
/// or not: Antigravity renames the newcomer its own way (`jarvis_ca1f2df3`),
/// the instructions can't know that, every call failed and Gemini said its
/// tools were off (2026-12-30). A folder is kept for every name, so they start
/// over with each process.
fn server_name(n: u64) -> String {
    match n {
        0 => NAME.into(),
        n => format!("{NAME}-{n}"),
    }
}

struct Lent {
    server: String,
    tools: Value,
    names: HashSet<String>,
    tx: mpsc::UnboundedSender<Event>,
}

/// Secret of a session → what it may call.
static LENT: Mutex<Option<HashMap<String, Lent>>> = Mutex::new(None);
static PORT: tokio::sync::Mutex<Option<u16>> = tokio::sync::Mutex::const_new(None);

/// The local address our tools are lent at; only the holder of a session's
/// secret gets an answer there.
async fn port() -> AppResult<u16> {
    let mut slot = PORT.lock().await;
    if let Some(p) = *slot {
        // The listener goes away with the runtime that started it.
        if TcpStream::connect(("127.0.0.1", p)).await.is_ok() {
            return Ok(p);
        }
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let p = listener.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = serve(stream).await;
            });
        }
    });
    *slot = Some(p);
    Ok(p)
}

/// Minimal HTTP/1.1 for the MCP client: one JSON message in, one out.
async fn serve(stream: TcpStream) -> std::io::Result<()> {
    let mut io = BufReader::new(stream);
    loop {
        let mut head = Vec::new();
        loop {
            let mut line = String::new();
            let n = (&mut io).take(16 << 10).read_line(&mut line).await?;
            if n == 0 || head.len() > 100 {
                return Ok(());
            }
            let line = line.trim_end().to_string();
            if line.is_empty() {
                break;
            }
            head.push(line);
        }
        let header = |name: &str| {
            head.iter().skip(1).find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
            })
        };
        let post = head.first().is_some_and(|l| l.starts_with("POST "));
        let secret = header("authorization")
            .and_then(|v| v.strip_prefix("Bearer ").map(str::to_string))
            .unwrap_or_default();
        let known = LENT
            .lock()
            .as_ref()
            .is_some_and(|l| l.contains_key(&secret));
        let len = header("content-length").and_then(|v| v.parse::<usize>().ok());
        let (status, body) = match len {
            _ if !known => ("401 Unauthorized", None),
            _ if !post => ("405 Method Not Allowed", None),
            Some(n) if n <= MAX_MESSAGE_BYTES => {
                let mut raw = vec![0; n];
                io.read_exact(&mut raw).await?;
                match serde_json::from_slice::<Value>(&raw) {
                    Ok(msg) => match answer_mcp(&secret, msg).await {
                        Some(v) => ("200 OK", Some(v.to_string())),
                        None => ("202 Accepted", None),
                    },
                    Err(_) => ("400 Bad Request", None),
                }
            }
            _ => ("411 Length Required", None),
        };
        let body = body.unwrap_or_default();
        let kind = if body.is_empty() {
            ""
        } else {
            "Content-Type: application/json\r\n"
        };
        let ok = status.starts_with('2');
        let out = format!(
            "HTTP/1.1 {status}\r\n{kind}Content-Length: {}\r\n{}\r\n{body}",
            body.len(),
            if ok { "" } else { "Connection: close\r\n" },
        );
        io.get_mut().write_all(out.as_bytes()).await?;
        io.get_mut().flush().await?;
        if !ok {
            return Ok(());
        }
    }
}

fn mcp_error(text: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": true })
}

async fn answer_mcp(secret: &str, msg: Value) -> Option<Value> {
    let id = msg.get("id").filter(|v| !v.is_null())?.clone();
    let params = &msg["params"];
    let result = match msg["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": NAME, "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => {
            let tools = LENT.lock().as_ref()?.get(secret)?.tools.clone();
            json!({ "tools": tools })
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default().to_string();
            let args = match &params["arguments"] {
                Value::Null => json!({}),
                v => v.clone(),
            };
            let (reply, rx) = oneshot::channel();
            let sent = {
                let lent = LENT.lock();
                let lent = lent.as_ref()?.get(secret)?;
                if lent.names.contains(&name) {
                    lent.tx.send(Event::Call { name, args, reply }).is_ok()
                } else {
                    return Some(
                        json!({ "jsonrpc": "2.0", "id": id, "result": mcp_error(&format!("Инструмента «{name}» нет. Возьми точное имя из списка.")) }),
                    );
                }
            };
            match rx.await {
                Ok(content) if sent => json!({ "content": content, "isError": false }),
                _ => mcp_error("Запрос отменён пользователем. Остановись."),
            }
        }
        _ => {
            return Some(
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }),
            )
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// `(MCP tools, their names)`.
fn mcp_tools(tools: &[ToolSpec]) -> (Vec<Value>, HashSet<String>) {
    let mut names = HashSet::new();
    let list = super::openai::tool_wire_json(tools)
        .into_iter()
        .filter_map(|t| {
            let f = &t["function"];
            let name = f["name"].as_str()?;
            if !names.insert(name.to_string()) {
                return None;
            }
            let mut schema = f["parameters"].clone();
            if !schema.is_object() {
                schema = json!({});
            }
            schema["type"] = json!("object");
            Some(json!({ "name": name, "description": f["description"], "inputSchema": schema }))
        })
        .collect();
    (list, names)
}

/// The agent Antigravity runs as: Jarvis's instructions, no tools of its
/// own. The tools are written out here, otherwise it opens a file with the
/// schema before every first call (3 s each, measured 2026-12-30).
fn agent_file(system: &str, server: &str, tools: &[Value]) -> String {
    let mut out = format!(
        "---\nname: {NAME}\ndescription: Jarvis, the user's assistant on this computer.\nmainAgent: true\nsubagent: false\nmodel: inherit\ncommandExecutionPolicy: off\nexcludeDefaultComponents: true\n---\n\n# System Prompt\n\n{system}\n"
    );
    if !tools.is_empty() {
        out.push_str(&format!(
            "\n# Инструменты\n\nВсе вызываются через `{CALL_TOOL}`: `ServerName` всегда `{server}`, `ToolName` точно как в списке, `Arguments` по схеме. Схемы полные, файлы с ними открывать не нужно. Независимые вызовы делай вместе, одним ответом.\n"
        ));
        for t in tools {
            out.push_str(&format!(
                "\n## {}\n{}\nArguments: {}\n",
                t["name"].as_str().unwrap_or_default(),
                t["description"].as_str().unwrap_or_default(),
                t["inputSchema"]
            ));
        }
    }
    out
}

fn write_agent(system: &str, server: &str, tools: &[Value]) -> AppResult<()> {
    let path = work_dir()?
        .join(".agents")
        .join("agents")
        .join(format!("{NAME}.md"));
    let text = agent_file(system, server, tools);
    let fail = |e| AppError::platform(format!("Не удалось подготовить Antigravity: {e}"));
    std::fs::write(&path, &text).map_err(fail)?;
    // Without this file Antigravity would run its own agent, shell and all.
    if std::fs::read_to_string(&path).map_err(fail)? != text {
        return Err(AppError::platform("Не удалось подготовить Antigravity"));
    }
    Ok(())
}

// ---------- a turn ----------

struct Session {
    server: Arc<Server>,
    id: String,
    secret: String,
    events: mpsc::UnboundedReceiver<Event>,
    /// A prompt is running.
    busy: bool,
    context: u64,
    /// The last answer kept in the conversation. A silent check of it
    /// (`agent::finish`) leaves no trace there.
    said: String,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.server.sessions.lock().remove(&self.id);
        if let Some(l) = LENT.lock().as_mut() {
            l.remove(&self.secret);
        }
        let (server, id, busy) = (self.server.clone(), std::mem::take(&mut self.id), self.busy);
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                if busy {
                    let _ = server
                        .send(&json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": id } }))
                        .await;
                }
                let _ = server
                    .request("session/close", json!({ "sessionId": id }), REQUEST_TIMEOUT)
                    .await;
            });
        }
    }
}

type Waiting = (String, oneshot::Sender<Vec<Value>>);

/// A session between two calls of [`complete`].
struct Kept {
    session: Session,
    /// `(call id, where its result goes)`; empty when the turn is over.
    calls: Vec<Waiting>,
    /// The answer the turn ended with.
    said: String,
    fingerprint: u64,
    since: Instant,
}

impl Kept {
    fn fresh(&self) -> bool {
        let keep = if self.calls.is_empty() {
            KEEP_TIME
        } else {
            PARK_TIME
        };
        self.since.elapsed() < keep && self.session.server.alive.load(Ordering::Relaxed)
    }
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

fn instructions(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .take_while(|m| m.role == Role::System)
        .map(ChatMessage::joined_text)
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A session goes on only with the same model, instructions and tools.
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

fn image(data_url: &str) -> Option<Value> {
    let (mime, data) = data_url.strip_prefix("data:")?.split_once(";base64,")?;
    Some(json!({ "type": "image", "mimeType": mime, "data": data }))
}

/// Message parts as ACP and MCP both write them.
fn content(parts: &[Part]) -> Vec<Value> {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } if text.trim().is_empty() => None,
            Part::Text { text } => Some(json!({ "type": "text", "text": text })),
            Part::Image { data_url } => image(data_url),
        })
        .collect()
}

/// Answers to the waiting calls, when `messages` end with exactly those
/// calls and their results. What follows the results (screenshots, notes)
/// goes along with the last one.
fn answers(messages: &[ChatMessage], ids: &[&str]) -> Option<Vec<Vec<Value>>> {
    let at = messages.iter().rposition(|m| m.role == Role::Assistant)?;
    let asked = &messages[at].tool_calls;
    if ids.is_empty()
        || asked.len() != ids.len()
        || !asked.iter().zip(ids).all(|(a, id)| a.id == **id)
    {
        return None;
    }
    let tail = &messages[at + 1..];
    let mut out: Vec<Vec<Value>> = ids
        .iter()
        .map(|id| {
            tail.iter()
                .find(|m| m.role == Role::Tool && m.tool_call_id.as_deref() == Some(id))
                .map(|m| content(&m.parts))
        })
        .collect::<Option<_>>()?;
    let rest: Vec<Value> = tail
        .iter()
        .filter(|m| m.role != Role::Tool)
        .flat_map(|m| content(&m.parts))
        .collect();
    out.last_mut()?.extend(rest);
    for o in out.iter_mut().filter(|o| o.is_empty()) {
        o.push(json!({ "type": "text", "text": "(пусто)" }));
    }
    Some(out)
}

/// What the user said since the answer `said`, when that was the last one.
fn follow_up(messages: &[ChatMessage], said: &str) -> Option<Vec<Value>> {
    let at = messages.iter().rposition(|m| m.role == Role::Assistant)?;
    let last = &messages[at];
    if said.trim().is_empty()
        || !last.tool_calls.is_empty()
        || last.joined_text().trim() != said.trim()
    {
        return None;
    }
    let new: Vec<Value> = messages[at + 1..]
        .iter()
        .flat_map(|m| content(&m.parts))
        .collect();
    (!new.is_empty()).then_some(new)
}

/// The first prompt of a new session: the conversation so far in words, then
/// the request itself.
fn opening(messages: &[ChatMessage]) -> Vec<Value> {
    let start = messages
        .iter()
        .position(|m| m.role != Role::System)
        .unwrap_or(messages.len());
    let messages = &messages[start..];
    let split = messages
        .iter()
        .rposition(|m| m.role == Role::User)
        .filter(|i| *i + 1 == messages.len())
        .unwrap_or(messages.len());
    let cut = |s: &str, n: usize| -> String {
        let mut out: String = s.chars().take(n).collect();
        if s.chars().count() > n {
            out.push('…');
        }
        out
    };
    let mut lines: Vec<String> = Vec::new();
    for m in &messages[..split] {
        let text = m.joined_text();
        let text = text.trim();
        match m.role {
            Role::User if !text.is_empty() => {
                lines.push(format!("Пользователь: {}", cut(text, 3000)))
            }
            Role::Assistant => {
                if !text.is_empty() {
                    lines.push(format!("Ты: {}", cut(text, 2000)));
                }
                for c in &m.tool_calls {
                    lines.push(format!("Ты вызвал {} {}", c.name, cut(&c.arguments, 600)));
                }
            }
            Role::Tool => lines.push(format!("Результат: {}", cut(text, 1500))),
            Role::System if !text.is_empty() => lines.push(cut(text, 1500)),
            _ => {}
        }
    }
    // The newest lines matter most.
    let mut size = 0;
    let keep = lines
        .iter()
        .rev()
        .take_while(|l| {
            size += l.chars().count();
            size <= MAX_HISTORY_CHARS
        })
        .count();
    let lines = &lines[lines.len() - keep..];
    let mut out = Vec::new();
    if !lines.is_empty() {
        out.push(json!({ "type": "text", "text": format!("[Разговор до этого]\n{}\n[Конец прошлого разговора]", lines.join("\n")) }));
    }
    let request: Vec<Value> = messages[split..]
        .iter()
        .flat_map(|m| content(&m.parts))
        .collect();
    if request.is_empty() {
        out.push(json!({ "type": "text", "text": "Продолжай с этого места." }));
    }
    out.extend(request);
    out
}

async fn open_session(
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
) -> AppResult<Session> {
    let server = server().await?;
    server.check().await?;
    let (list, names) = mcp_tools(tools);
    let port = port().await?;
    let secret = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let (tx, events) = mpsc::unbounded_channel();
    let _one = OPENING.lock().await;
    let lent_as = server_name(server.lent.fetch_add(1, Ordering::Relaxed));
    write_agent(&instructions(messages), &lent_as, &list)?;
    let servers = if list.is_empty() {
        json!([])
    } else {
        json!([{
            "type": "http",
            "name": lent_as,
            "url": format!("http://127.0.0.1:{port}/mcp"),
            "headers": [{ "name": "Authorization", "value": format!("Bearer {secret}") }],
        }])
    };
    LENT.lock().get_or_insert_default().insert(
        secret.clone(),
        Lent {
            server: lent_as,
            tools: Value::Array(list),
            names,
            tx: tx.clone(),
        },
    );
    let opened = server
        .request(
            "session/new",
            json!({ "cwd": work_dir()?, "mcpServers": servers }),
            REQUEST_TIMEOUT,
        )
        .await;
    let id = match opened.as_ref().map(|r| r["sessionId"].as_str()) {
        Ok(Some(id)) => id.to_string(),
        _ => {
            if let Some(l) = LENT.lock().as_mut() {
                l.remove(&secret);
            }
            opened?;
            return Err(AppError::Provider(
                "Gemini через Antigravity недоступен: CLI не открыл разговор".into(),
            ));
        }
    };
    server.sessions.lock().insert(id.clone(), tx);
    let session = Session {
        server: server.clone(),
        id: id.clone(),
        secret,
        events,
        busy: false,
        context: 0,
        said: String::new(),
    };
    server
        .request(
            "session/set_model",
            json!({ "sessionId": id, "modelId": model }),
            REQUEST_TIMEOUT,
        )
        .await
        .map_err(|e| match e {
            AppError::Provider(m) if m.starts_with("Ошибка") => AppError::Provider(format!(
                "Модель «{model}» недоступна в вашем аккаунте Antigravity"
            )),
            e => e,
        })?;
    Ok(session)
}

impl Session {
    async fn prompt(&mut self, input: Vec<Value>) -> AppResult<()> {
        let id = self.server.next_id.fetch_add(1, Ordering::Relaxed);
        self.server.prompts.lock().insert(id, self.id.clone());
        self.busy = true;
        self.server
            .send(&json!({ "jsonrpc": "2.0", "id": id, "method": "session/prompt", "params": { "sessionId": self.id, "prompt": input } }))
            .await
    }
}

/// Goes on with a session these messages continue: the results of its calls
/// are handed over, or the user's next words are sent.
async fn resume(messages: &[ChatMessage], fingerprint: u64) -> Option<Session> {
    enum Next {
        Results(Vec<Vec<Value>>),
        Words(Vec<Value>),
    }
    let (kept, next) = {
        let mut list = KEPT.lock();
        list.retain(Kept::fresh);
        let (at, next) = list.iter().enumerate().rev().find_map(|(i, k)| {
            if k.fingerprint != fingerprint {
                return None;
            }
            if k.calls.is_empty() {
                return follow_up(messages, &k.said).map(|w| (i, Next::Words(w)));
            }
            let ids: Vec<&str> = k.calls.iter().map(|(id, _)| id.as_str()).collect();
            answers(messages, &ids).map(|r| (i, Next::Results(r)))
        })?;
        (list.remove(at), next)
    };
    let mut session = kept.session;
    match next {
        Next::Results(results) => {
            for ((_, reply), items) in kept.calls.into_iter().zip(results) {
                reply.send(items).ok()?;
            }
        }
        Next::Words(words) => {
            if session.context > MAX_CONTEXT {
                return None;
            }
            // Nothing late from the last turn may count for this one.
            while session.events.try_recv().is_ok() {}
            session.prompt(words).await.ok()?;
        }
    }
    Some(session)
}

/// Until the user has to be heard or a tool has to run.
pub(super) async fn complete(
    model: &str,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
    cancel: &CancellationToken,
    on_delta: &mut (dyn FnMut(StreamDelta) + Send),
) -> AppResult<Completion> {
    let started = Instant::now();
    let fp = fingerprint(model, messages, tools);
    // Dropping the session cancels its turn on Antigravity's side too.
    let mut session = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(AppError::Cancelled),
        s = async {
            match resume(messages, fp).await {
                Some(s) => Ok::<Session, AppError>(s),
                None => {
                    let mut s = open_session(model, messages, tools).await?;
                    s.prompt(opening(messages)).await?;
                    Ok(s)
                }
            }
        } => s?,
    };
    let mut text = String::new();
    let mut calls: Vec<Waiting> = Vec::new();
    let mut tool_calls: Vec<ToolCall> = Vec::new();
    let mut usage: Option<Usage> = None;
    let mut first_token_ms = None;
    let mut part = String::new();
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
            n = tokio::time::timeout(wait, session.events.recv()) => n,
        };
        let ev = match next {
            Err(_) if !calls.is_empty() => break,
            Err(_) => return Err(AppError::Timeout("Gemini не ответил за две минуты".into())),
            Ok(None) => return Err(AppError::Network("Antigravity завершил работу".into())),
            Ok(Some(ev)) => ev,
        };
        match ev {
            Event::Call { name, args, reply } => {
                if calls.len() >= MAX_CALLS {
                    let _ = reply.send(vec![
                        json!({ "type": "text", "text": "Слишком много вызовов сразу." }),
                    ]);
                    continue;
                }
                first_token_ms.get_or_insert(ms());
                on_delta(StreamDelta::ToolCallStarted {
                    index: calls.len(),
                    name: name.clone(),
                });
                let id = format!("agy-{}", uuid::Uuid::new_v4().simple());
                tool_calls.push(ToolCall {
                    id: id.clone(),
                    name,
                    arguments: args.to_string(),
                    extra: None,
                });
                calls.push((id, reply));
            }
            Event::Update(u) => match u["sessionUpdate"].as_str().unwrap_or_default() {
                "agent_message_chunk" => {
                    let piece = u["content"]["text"].as_str().unwrap_or_default();
                    if piece.is_empty() {
                        continue;
                    }
                    first_token_ms.get_or_insert(ms());
                    // Two messages in one answer.
                    let id = u["messageId"].as_str().unwrap_or_default();
                    if part != id {
                        if !text.is_empty() && !text.ends_with('\n') {
                            text.push_str("\n\n");
                            on_delta(StreamDelta::Text("\n\n".into()));
                        }
                        part = id.to_string();
                    }
                    text.push_str(piece);
                    on_delta(StreamDelta::Text(piece.to_string()));
                }
                "tool_call" if !is_ours(&u) => {
                    let name = u["name"].as_str().unwrap_or_default();
                    tracing::error!(name, "antigravity started something of its own, stopped");
                    stop_server().await;
                    return Err(AppError::Provider(
                        "Gemini через Antigravity недоступен: CLI попытался действовать сам, в обход Jarvis, и остановлен. Обновите Antigravity CLI.".into(),
                    ));
                }
                "usage_update" => {
                    session.context = u["used"].as_u64().unwrap_or(session.context);
                    let t = &u["_meta"]["antigravity"]["turnUsage"];
                    if t.is_object() {
                        let n = |k: &str| t[k].as_u64().unwrap_or(0);
                        usage = Some(Usage {
                            prompt_tokens: n("inputTokens"),
                            completion_tokens: n("outputTokens"),
                            cached_tokens: n("cachedReadTokens"),
                        });
                    }
                }
                _ => {}
            },
            Event::Done(Ok(r)) => {
                session.busy = false;
                match r["stopReason"].as_str().unwrap_or("end_turn") {
                    "end_turn" => finished = true,
                    "cancelled" => return Err(AppError::Network("Ответ Gemini прерван".into())),
                    "refusal" => {
                        return Err(AppError::Provider(
                            "Gemini отказался отвечать на этот запрос".into(),
                        ))
                    }
                    _ => {
                        return Err(AppError::Provider(
                            "Ответ Gemini оборвался: он не поместился. Разбейте задачу.".into(),
                        ))
                    }
                }
                break;
            }
            Event::Done(Err((code, why))) => {
                session.busy = false;
                tracing::warn!(code, "antigravity turn: {}", short(&why));
                return Err(refusal(code, &why));
            }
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
    if session.said.is_empty() || !crate::agent::is_silent(&text) {
        session.said = text.clone();
    }
    {
        let mut kept = KEPT.lock();
        // The user's conversation, small talk and a look at the result are
        // different sessions: one of each stays warm. Opening the main one
        // anew costs seconds and its whole prompt.
        if calls.is_empty() {
            kept.retain(|k| !k.calls.is_empty() || k.fingerprint != fp);
            while kept.iter().filter(|k| k.calls.is_empty()).count() >= KEEP_TALKS {
                let oldest = kept.iter().position(|k| k.calls.is_empty());
                kept.remove(oldest.unwrap_or(0));
            }
        }
        kept.push(Kept {
            said: session.said.clone(),
            session,
            calls,
            fingerprint: fp,
            since: Instant::now(),
        });
    }
    // Neither results that never come nor an old talk hold a session for good.
    tokio::spawn(async {
        tokio::time::sleep(PARK_TIME).await;
        KEPT.lock().retain(Kept::fresh);
    });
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

/// Lines of `agy usage`: group, limit, «99%» left, when it resets.
fn limits_of(text: &str) -> Vec<Limit> {
    text.lines()
        .filter_map(|l| {
            let mut c = l.split('\t').map(str::trim);
            if !c.next()?.starts_with("Gemini") {
                return None;
            }
            let window_mins = match c.next()? {
                w if w.starts_with("Weekly") => 7 * 1440,
                w if w.starts_with("Five Hour") => 5 * 60,
                _ => return None,
            };
            let left: f64 = c.next()?.strip_suffix('%')?.parse().ok()?;
            Some(Limit {
                used_percent: (100.0 - left).round() as i64,
                resets_at: c
                    .next()
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .map(|t| t.timestamp()),
                window_mins: Some(window_mins),
            })
        })
        .collect()
}

async fn limits() -> Vec<Limit> {
    let Ok(mut cmd) = command(&["usage"]) else {
        return Vec::new();
    };
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.stdin(Stdio::null());
    match tokio::time::timeout(Duration::from_secs(15), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => limits_of(&String::from_utf8_lossy(&out.stdout)),
        _ => Vec::new(),
    }
}

pub async fn account() -> Account {
    if !installed() {
        return Account::default();
    }
    let read = async { server().await?.check().await };
    match read.await {
        Ok(k) => Account {
            installed: true,
            signed_in: true,
            plan: k.plan,
            limits: limits().await,
            ..Account::default()
        },
        Err(e) if e.to_string() == signed_out().to_string() => Account {
            installed: true,
            ..Account::default()
        },
        Err(e) => Account {
            installed: true,
            error: Some(e.to_string()),
            ..Account::default()
        },
    }
}

/// A sign-in waiting for the user in the browser.
static LOGIN: Mutex<Option<CancellationToken>> = Mutex::new(None);

pub fn cancel_login() {
    if let Some(c) = LOGIN.lock().take() {
        c.cancel();
    }
}

/// Antigravity opens Google's sign-in page itself and finishes there.
pub async fn login() -> AppResult<()> {
    cancel_login();
    let cancel = CancellationToken::new();
    *LOGIN.lock() = Some(cancel.clone());
    let s = server().await?;
    let done = tokio::select! {
        _ = cancel.cancelled() => Err(AppError::Cancelled),
        r = s.request("authenticate", json!({ "methodId": "oauth-personal" }), LOGIN_TIME) => r,
    };
    // A new process reads the new account; an abandoned sign-in ends with it.
    stop_server().await;
    done.map(|_| ())
}

/// Signs Antigravity CLI itself out on this computer.
pub async fn logout() -> AppResult<()> {
    server()
        .await?
        .request("logout", json!({}), REQUEST_TIMEOUT)
        .await?;
    stop_server().await;
    Ok(())
}

/// Models of the account: `(id, name)`.
pub async fn models() -> AppResult<Vec<(String, String)>> {
    Ok(server().await?.check().await?.models)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calls(ids: &[&str]) -> ChatMessage {
        ChatMessage {
            role: Role::Assistant,
            parts: vec![],
            tool_calls: ids
                .iter()
                .map(|id| ToolCall {
                    id: id.to_string(),
                    name: "app_launch".into(),
                    arguments: r#"{"query":"Телеграм"}"#.into(),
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
            parameters: json!({ "type": "object", "properties": { "query": { "type": "string" } } }),
        }
    }

    /// With an agent file it can't read Antigravity quietly runs its own
    /// agent, and that one executed a shell command unasked (2026-12-30).
    #[test]
    fn only_the_agent_without_a_shell_is_trusted() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(restricted(&names(&["compact", "plan", "usage"])));
        assert!(!restricted(&names(&["compact", "schedule", "usage"])));
        assert!(!restricted(&[]), "silence proves nothing");
        let file = agent_file("Ты Джарвис.", NAME, &mcp_tools(&[spec("app_launch")]).0);
        for line in [
            "name: jarvis",
            "excludeDefaultComponents: true",
            "commandExecutionPolicy: off",
        ] {
            assert!(file.lines().any(|l| l == line), "{line}");
        }
        assert!(file.contains("## app_launch\nRuns app_launch\nArguments: {"));
    }

    #[test]
    fn its_own_actions_are_refused() {
        let ask = |call: Value| {
            let options = json!([{ "optionId": "y", "kind": "allow_once" }, { "optionId": "n", "kind": "reject_once" }]);
            permission(&json!({ "toolCall": call, "options": options }), json!(3))["result"]
                ["outcome"]["optionId"]
                .clone()
        };
        let (tx, _rx) = mpsc::unbounded_channel();
        LENT.lock().get_or_insert_default().insert(
            "permission-test".into(),
            Lent {
                server: "jarvis-77".into(),
                tools: json!([]),
                names: HashSet::new(),
                tx,
            },
        );
        let ours = json!({ "name": "call_mcp_tool", "rawInput": { "ServerName": "jarvis-77", "ToolName": "wait" } });
        assert_eq!(ask(ours), "y");
        assert_eq!(ask(json!({ "name": "run_command" })), "n");
        for server in ["supabase", "jarvis-78"] {
            let other = json!({ "name": "call_mcp_tool", "rawInput": { "ServerName": server } });
            assert_eq!(ask(other), "n");
        }
        LENT.lock().as_mut().unwrap().remove("permission-test");
    }

    #[test]
    fn results_and_pictures_go_back_to_their_calls() {
        let mut msgs = vec![
            ChatMessage::text(Role::System, "s"),
            ChatMessage::text(Role::User, "открой"),
            calls(&["a", "b"]),
            ChatMessage::tool_result("b", "второй"),
            ChatMessage::tool_result("a", ""),
            ChatMessage {
                role: Role::User,
                parts: vec![Part::Image {
                    data_url: "data:image/jpeg;base64,AA".into(),
                }],
                tool_calls: vec![],
                tool_call_id: None,
            },
        ];
        let got = answers(&msgs, &["a", "b"]).unwrap();
        assert_eq!(got[0][0]["text"], "(пусто)");
        assert_eq!(got[1][0]["text"], "второй");
        assert_eq!(
            got[1][1],
            json!({ "type": "image", "mimeType": "image/jpeg", "data": "AA" })
        );
        assert!(answers(&msgs, &["a"]).is_none());
        msgs.remove(4);
        assert!(answers(&msgs, &["a", "b"]).is_none(), "a result is missing");
    }

    #[test]
    fn a_session_goes_on_only_after_its_own_answer() {
        let msgs = vec![
            ChatMessage::text(Role::System, "s"),
            ChatMessage::text(Role::User, "раз"),
            ChatMessage::text(Role::Assistant, "Готово. "),
            ChatMessage::text(Role::User, "два"),
        ];
        assert_eq!(follow_up(&msgs, "Готово.").unwrap()[0]["text"], "два");
        assert!(follow_up(&msgs, "Другое").is_none());
        assert!(follow_up(&msgs[..3], "Готово.").is_none(), "nothing new");
        // A new session gets the talk so far in words.
        let o = opening(&msgs);
        assert!(o[0]["text"]
            .as_str()
            .unwrap()
            .contains("Пользователь: раз\nТы: Готово."));
        assert_eq!(o[1]["text"], "два");
        assert_eq!(opening(&msgs[..2]).len(), 1);
        let o = opening(&[
            ChatMessage::text(Role::User, "x"),
            calls(&["a"]),
            ChatMessage::tool_result("a", "ok"),
        ]);
        assert!(o[0]["text"].as_str().unwrap().contains("Результат: ok"));
        assert_eq!(o[1]["text"], "Продолжай с этого места.");
    }

    #[test]
    fn a_spent_or_missing_account_lets_the_backup_answer() {
        for (code, text) in [
            (-32000, "Authentication required"),
            (1, "RESOURCE_EXHAUSTED: quota"),
            (1, "The model is overloaded"),
        ] {
            let e = refusal(code, text);
            assert!(crate::ai::unavailable(&e), "{text}: {e}");
        }
    }

    #[test]
    fn limits_are_read_from_the_usage_table() {
        let l = limits_of("Gemini Models\tWeekly Limit Remaining\t99%\t2027-01-05T22:49:45Z\nGemini Models\tFive Hour Limit Remaining\t60%\nClaude and GPT models\tWeekly Limit Remaining\t50%\t2027-01-02T09:16:39Z");
        assert_eq!(l.len(), 2);
        assert_eq!((l[0].used_percent, l[0].window_mins), (1, Some(10080)));
        assert!(l[0].resets_at.is_some());
        assert_eq!((l[1].used_percent, l[1].resets_at), (40, None));
    }

    /// The local address answers only to a session's secret.
    #[tokio::test]
    async fn strangers_get_no_tools() {
        let p = port().await.unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (tools, names) = mcp_tools(&[spec("app_launch")]);
        LENT.lock().get_or_insert_default().insert(
            "secret-1".into(),
            Lent {
                server: NAME.into(),
                tools: Value::Array(tools),
                names,
                tx,
            },
        );
        let post = |secret: &str, body: Value| {
            let c = reqwest::Client::builder().no_proxy().build().unwrap();
            c.post(format!("http://127.0.0.1:{p}/mcp"))
                .header("Authorization", format!("Bearer {secret}"))
                .body(body.to_string())
                .send()
        };
        let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        assert_eq!(post("guess", list.clone()).await.unwrap().status(), 401);
        let r: Value =
            serde_json::from_str(&post("secret-1", list).await.unwrap().text().await.unwrap())
                .unwrap();
        assert_eq!(r["result"]["tools"][0]["name"], "app_launch");
        tokio::spawn(async move {
            if let Some(Event::Call { reply, args, .. }) = rx.recv().await {
                assert_eq!(args["query"], "x");
                let _ = reply.send(vec![json!({ "type": "text", "text": "открыл" })]);
            }
        });
        let call = |name: &str| json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": name, "arguments": { "query": "x" } } });
        let text = post("secret-1", call("app_launch"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(text.contains("открыл") && text.contains("\"isError\":false"));
        let text = post("secret-1", call("open_app"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(text.contains("\"isError\":true"), "{text}");
    }

    /// A new request while another session still waits for its tool, the way
    /// they pile up in the app; then the first one goes on.
    /// `cargo test --lib antigravity_two_live -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "uses the Google account signed in to Antigravity"]
    async fn antigravity_two_live() {
        let tools = [spec("app_launch")];
        let cancel = CancellationToken::new();
        let talk = |what: &str| {
            vec![
                ChatMessage::text(Role::System, "You are Jarvis, a desktop agent. Act with tools. Answer in Russian, one short sentence."),
                ChatMessage::text(Role::User, what),
            ]
        };
        let mut first = talk("Открой блокнот.");
        let mut called = Vec::new();
        for (i, what) in ["", "Открой калькулятор.", "Открой проводник."]
            .iter()
            .enumerate()
        {
            let msgs = if i == 0 { first.clone() } else { talk(what) };
            let t = Instant::now();
            let c = complete(DEFAULT_MODEL, &msgs, &tools, &cancel, &mut |_| {})
                .await
                .unwrap();
            println!(
                "{i}: {} ms, {:?} {:?}",
                t.elapsed().as_millis(),
                c.message.tool_calls,
                c.message.joined_text()
            );
            called.push(c.message.tool_calls.len());
            if i == 0 {
                first.push(c.message);
            }
        }
        let calls = first.last().unwrap().tool_calls.clone();
        for c in &calls {
            first.push(ChatMessage::tool_result(&c.id, "{\"ok\":true}"));
        }
        let c = complete(DEFAULT_MODEL, &first, &tools, &cancel, &mut |_| {})
            .await
            .unwrap();
        println!("back: {:?}", c.message.joined_text());
        // A session after others were closed.
        KEPT.lock().clear();
        tokio::time::sleep(Duration::from_secs(2)).await;
        let again = complete(
            DEFAULT_MODEL,
            &talk("Открой блокнот."),
            &tools,
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap();
        println!("again: {:?}", again.message.tool_calls);
        stop_server().await;
        assert_eq!(called, [1, 1, 1]);
        assert!(!c.message.joined_text().trim().is_empty());
        assert_eq!(again.message.tool_calls.len(), 1);
    }

    /// Real account, two harmless tools that run nothing:
    /// `cargo test --lib antigravity_live -- --ignored --nocapture`
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "uses the Google account signed in to Antigravity"]
    async fn antigravity_live() {
        let t = Instant::now();
        let acc = account().await;
        println!(
            "{} ms, signed in: {}, plan {:?}, limits {:?}, error {:?}",
            t.elapsed().as_millis(),
            acc.signed_in,
            acc.plan,
            acc.limits,
            acc.error
        );
        assert!(acc.signed_in);
        println!("models: {}", models().await.unwrap().len());
        let tools = [spec("app_launch"), spec("mcp__home-assistant__HassTurnOn")];
        let mut msgs = vec![
            ChatMessage::text(Role::System, "You are Jarvis, a desktop agent. Act with tools. Answer in Russian, one short sentence."),
            ChatMessage::text(Role::User, "Открой блокнот, потом калькулятор."),
        ];
        let cancel = CancellationToken::new();
        let model = std::env::var("MODEL").unwrap_or_else(|_| DEFAULT_MODEL.into());
        let mut opened = Vec::new();
        for step in 0..12 {
            let t = Instant::now();
            let c = complete(&model, &msgs, &tools, &cancel, &mut |_| {})
                .await
                .unwrap();
            println!(
                "step {step}: {} ms, calls {:?}, text {:?}",
                t.elapsed().as_millis(),
                c.message
                    .tool_calls
                    .iter()
                    .map(|c| (&c.name, &c.arguments))
                    .collect::<Vec<_>>(),
                c.message.joined_text(),
            );
            let asked = c.message.tool_calls.clone();
            msgs.push(c.message);
            if asked.is_empty() {
                if msgs.iter().filter(|m| m.role == Role::User).count() > 1 {
                    break;
                }
                // The same session, the next request.
                msgs.push(ChatMessage::text(Role::User, "Что ты сейчас открыл?"));
            }
            for call in asked {
                opened.push(call.arguments.clone());
                msgs.push(ChatMessage::tool_result(&call.id, "{\"ok\":true}"));
            }
        }
        assert!(opened.len() >= 2, "{opened:?}");
        assert!(msgs
            .last()
            .unwrap()
            .joined_text()
            .to_lowercase()
            .contains("калькулятор"));
        stop_server().await;
    }

    /// Does the model see a picture that comes back from a tool, and one in
    /// the user's own message? `SEE=picture.png` holds the digits 48317.
    /// `cargo test --lib antigravity_sees_live -- --ignored --nocapture`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn antigravity_sees_live() {
        use base64::Engine;
        let path = std::env::var("SEE").unwrap_or_else(|_| "target/diag/see.png".into());
        let png = base64::engine::general_purpose::STANDARD.encode(std::fs::read(path).unwrap());
        let shot = |text: &str| ChatMessage {
            role: Role::User,
            parts: vec![
                Part::Text { text: text.into() },
                Part::Image {
                    data_url: format!("data:image/png;base64,{png}"),
                },
            ],
            tool_calls: vec![],
            tool_call_id: None,
        };
        let model = std::env::var("MODEL").unwrap_or_else(|_| DEFAULT_MODEL.into());
        let cancel = CancellationToken::new();
        let system = ChatMessage::text(
            Role::System,
            "You are Jarvis. If you were given no picture, say exactly «картинки нет». Never guess.",
        );
        let ask = "Какие цифры на картинке и какого цвета круг?";
        let own = complete(
            &model,
            &[system.clone(), shot(ask)],
            &[],
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap();
        println!("in the message: {}", own.message.joined_text());
        let tools = [spec("screen_capture")];
        let mut msgs = vec![
            system,
            ChatMessage::text(
                Role::User,
                "Сделай screen_capture и скажи: какие цифры на снимке и какого цвета круг?",
            ),
        ];
        for _ in 0..4 {
            let c = complete(&model, &msgs, &tools, &cancel, &mut |_| {})
                .await
                .unwrap();
            let asked = c.message.tool_calls.clone();
            println!(
                "from a tool: calls {}, {}",
                asked.len(),
                c.message.joined_text()
            );
            msgs.push(c.message);
            if asked.is_empty() {
                break;
            }
            for call in &asked {
                msgs.push(ChatMessage::tool_result(&call.id, "{\"ok\":true}"));
            }
            msgs.push(shot("[tool-image] screen_capture:"));
        }
        let seen = msgs.last().unwrap().joined_text();
        stop_server().await;
        assert!(own.message.joined_text().contains("48317"));
        assert!(seen.contains("48317"), "{seen}");
    }
}
