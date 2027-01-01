//! Tool registry. Every capability the agent can use is a [`Tool`] with a
//! JSON-schema input, a risk level computed from the actual arguments, a
//! timeout, a human-readable title for the UI and an async handler that
//! returns a *verified* [`ToolOutput`]. Tools of the MCP servers the user
//! connected ([`crate::mcp`]) are listed and run through the same registry.

pub mod act;
mod apps;
mod brain;
mod browser;
mod clipboard_history;
pub mod connect;
pub mod control;
mod dev;
pub mod executive;
mod explain;
pub(crate) mod file_actions;
pub(crate) mod files;
mod learn;
mod memory;
mod overlay;
mod planner;
pub mod quick;
pub mod recipes;
mod reminders;
pub mod screen;
pub mod shell;
mod skills;
mod system;
mod weather;
pub(crate) mod web;
mod widgets;

pub use act::{key_effects, point_effects, script_effects, type_effects};
pub use dev::{claude_exe, codex_entry, vscode_exe, vscode_recent};
pub use files::image_data_url;
pub use screen::sensitive_text;
pub use shell::only_looks;

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

use crate::ai::types::ToolSpec;
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    /// Reversible, local, non-sensitive: runs without asking.
    Low,
    /// Changes user data or reads sensitive content: confirmation by default.
    Moderate,
    /// Destructive, externally visible or system-level: always confirmed.
    High,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Risk::Low => "low",
            Risk::Moderate => "moderate",
            Risk::High => "high",
        }
    }
}

/// Result returned to the model (as JSON) and summarised in the UI.
#[derive(Debug, Clone, Serialize)]
pub struct ToolOutput {
    pub ok: bool,
    /// One short Russian sentence describing the *verified* outcome.
    pub summary: String,
    /// Structured data for the model.
    pub data: Value,
    /// Images (data URLs) the model should see, e.g. screenshots.
    #[serde(skip)]
    pub images: Vec<String>,
}

impl ToolOutput {
    pub fn ok(summary: impl Into<String>, data: Value) -> Self {
        ToolOutput {
            ok: true,
            summary: summary.into(),
            data,
            images: Vec::new(),
        }
    }
    pub fn fail(summary: impl Into<String>, data: Value) -> Self {
        ToolOutput {
            ok: false,
            summary: summary.into(),
            data,
            images: Vec::new(),
        }
    }
}

#[derive(Clone)]
pub(crate) enum ToolVision {
    Unsupported,
    Gemini(Box<crate::ai::OpenAiCompatible>),
}

#[derive(Clone)]
pub struct ToolCtx {
    pub app: AppHandle,
    pub cancel: CancellationToken,
    pub task_id: String,
    /// Paths the user attached to the current conversation turn.
    pub attachments: Arc<Vec<String>>,
    pub(crate) vision: Option<ToolVision>,
    /// What the user has already agreed to in this turn.
    pub consent: crate::agent::consent::Grants,
    /// Streams progress lines (e.g. process output) to the UI.
    pub progress: crate::platform::supervisor::LineSink,
}

impl ToolCtx {
    pub fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }
}

pub type ToolFuture = Pin<Box<dyn Future<Output = AppResult<ToolOutput>> + Send>>;
pub type Handler = Arc<dyn Fn(ToolCtx, Value) -> ToolFuture + Send + Sync>;

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
    pub risk: fn(&Value) -> Risk,
    pub title: fn(&Value) -> String,
    pub timeout: Duration,
    /// Safe to run concurrently with other parallel-safe calls.
    pub parallel_safe: bool,
    pub handler: Handler,
}

pub fn handler<F, Fut>(f: F) -> Handler
where
    F: Fn(ToolCtx, Value) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = AppResult<ToolOutput>> + Send + 'static,
{
    Arc::new(move |ctx, args| Box::pin(f(ctx, args)))
}

pub fn low(_: &Value) -> Risk {
    Risk::Low
}

/// Parse tool arguments into a typed struct with a model-readable error.
pub fn parse<T: serde::de::DeserializeOwned>(args: Value) -> AppResult<T> {
    serde_json::from_value(args)
        .map_err(|e| AppError::invalid(format!("Некорректные аргументы инструмента: {e}")))
}

pub fn str_arg<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

pub struct Registry {
    tools: BTreeMap<&'static str, Tool>,
    mcp: Arc<crate::mcp::Hub>,
}

/// What the agent needs to decide on a call before running it.
pub struct ToolMeta {
    pub name: String,
    pub risk: Risk,
    pub title: String,
    pub parallel_safe: bool,
}

/// Curated local/offline tool set for JARVIS-managed small models. It keeps
/// desktop control, files, reminders, memory and existing browser tabs while
/// leaving cloud search, coding agents, MCP setup and other heavyweight
/// specialist tools to the online/full agent.
pub const COMPACT_OFFLINE_TOOLS: &[&str] = &[
    "system_volume",
    "app_volume",
    "display_brightness",
    "media_control",
    "speak_aloud",
    "bluetooth_battery",
    "context_snapshot",
    "wait",
    "apps_find",
    "app_launch",
    "windows_list",
    "window_action",
    "open_target",
    "files_search",
    "file_read",
    "clipboard_read",
    "clipboard_write",
    "memory_save",
    "memory_forget",
    "reminder_create",
    "reminders_list",
    "reminder_cancel",
    "reminder_skip",
    "stopwatch",
    "window_layout",
    "system_diagnostics",
    "selection_grab",
    "browser_tabs",
    "browser_switch_tab",
    "browser_close_tab",
    "browser_read_page",
];

/// What the model trained for JARVIS (`training/`) gets on top: working in
/// programs, the screen's text and the calendar. A small model that was not
/// taught them only gets lost there.
pub const TRAINED_OFFLINE_TOOLS: &[&str] = &[
    "computer_do",
    "screen_read",
    "desktop_scroll",
    "calendar_manage",
];

pub fn offered_offline(model: &str, tool: &str) -> bool {
    COMPACT_OFFLINE_TOOLS.contains(&tool)
        || crate::store::settings::is_trained_model(model) && TRAINED_OFFLINE_TOOLS.contains(&tool)
}

fn strip_schema_meta(v: &mut Value) {
    rewrite_schema_meta(v, None);
}

fn compact_online_schema(v: &mut Value) {
    rewrite_schema_meta(v, Some(72));
}

fn rewrite_schema_meta(v: &mut Value, description_limit: Option<usize>) {
    match v {
        Value::Object(map) => {
            map.remove("default");
            map.remove("examples");
            if let Some(limit) = description_limit {
                map.remove("$schema");
                map.remove("title");
                if let Some(Value::String(description)) = map.get_mut("description") {
                    if description.chars().count() > limit {
                        *description = description.chars().take(limit - 1).chain(['…']).collect();
                    }
                }
            } else if map.get("description").is_some_and(Value::is_string) {
                map.remove("description");
            }
            for (key, value) in map {
                match key.as_str() {
                    "properties" | "patternProperties" | "definitions" | "$defs"
                    | "dependentSchemas" | "dependencies" => {
                        if let Value::Object(schemas) = value {
                            for schema in schemas.values_mut() {
                                rewrite_schema_meta(schema, description_limit);
                            }
                        }
                    }
                    "items"
                    | "additionalItems"
                    | "prefixItems"
                    | "contains"
                    | "additionalProperties"
                    | "unevaluatedItems"
                    | "unevaluatedProperties"
                    | "propertyNames"
                    | "allOf"
                    | "anyOf"
                    | "oneOf"
                    | "not"
                    | "if"
                    | "then"
                    | "else" => {
                        rewrite_schema_meta(value, description_limit);
                    }
                    _ => {}
                }
            }
        }
        Value::Array(items) => {
            for value in items {
                rewrite_schema_meta(value, description_limit);
            }
        }
        _ => {}
    }
}

/// Drop redundant schema metadata but keep short argument hints and the wire schema.
pub fn compact_online_spec(spec: &mut ToolSpec) {
    compact_online_schema(&mut spec.parameters);
}

/// Small offline models pay for every schema token at the start of a turn.
/// Keep the wire schema and the facts they need, but replace the long
/// teaching prose of the full desktop agent with compact operational text.
pub fn compact_offline_spec(spec: &mut ToolSpec) {
    spec.description = match spec.name.as_str() {
        "reminder_create" => "Create a timer, reminder or scheduled action for later; never perform it now.".into(),
        "memory_save" => "Save one lasting fact about the user in Russian. Never save secrets or passing moods.".into(),
        "window_layout" => "Save or restore window positions, tile windows or clean the workspace. action required.".into(),
        "window_action" => "Focus/close/snap/move window by hwnd/query; action=previous switches back.".into(),
        "files_search" => "Find files by words, extensions, folders and modification time. Returns metadata only.".into(),
        "system_volume" => "Read, set, change or mute the master output volume; returns the verified level.".into(),
        "app_launch" => "Open an installed app by query or exact id from apps_find; focuses it if running.".into(),
        "display_brightness" => "Read or set display brightness percent. Omit percent to read.".into(),
        "open_target" => "Open a URL, folder, document or Windows settings page.".into(),
        "context_snapshot" => "Read the current foreground window, open windows and lightweight desktop context.".into(),
        "selection_grab" => "Read the currently selected text or UI selection when the user refers to it.".into(),
        "browser_read_page" => "Read text from an already open browser tab; this is not web search.".into(),
        "apps_find" => "Find installed applications by name words before launching when the exact name is uncertain.".into(),
        "file_read" => "Read a small text file or an excerpt from a known path.".into(),
        "system_diagnostics" => "Read CPU, memory, disk, battery and heavy processes.".into(),
        "reminders_list" => "List active timers, reminders and actions. Optional kind: timer, reminder or action.".into(),
        "reminder_cancel" => "Cancel by id from reminders_list; without id cancel the running timer that ends first.".into(),
        "reminder_skip" => "Skip only the next occurrence of a repeating reminder by id, keeping the series.".into(),
        "computer_do" => "Work inside programs by a script of lines: open \"App|URL\"; focus \"Window\"; press \"Name\"; double_press \"Name\"; type \"text\" (at the cursor) or type \"Field\" \"text\"; key ctrl+s; scroll down 5; wait_for \"text\" 10; wait 2; click X Y (a point from screen_read); paste (puts the `text` argument in: a drawing as SVG, long text); password \"Field\"; code \"Field\". Stops at the first line that fails and returns the controls on screen.".into(),
        "screen_read" => "Read the text on screen; `find` looks for exact words, `wait_s` waits until they appear.".into(),
        "desktop_scroll" => "Scroll the active window: down>0 down, down<0 up, or to=top|bottom.".into(),
        "calendar_manage" => "User's calendar: list (date or from/to YYYY-MM-DD), create (title, start, end as YYYY-MM-DDTHH:MM), move/update/delete by id from list, free (date).".into(),
        "speak_aloud" => "Read the supplied text aloud with the configured voice.".into(),
        _ => spec.description.clone(),
    };
    strip_schema_meta(&mut spec.parameters);
    if spec.name == "speak_aloud" {
        // Offline speech must use the configured local voice; an optional
        // cloud voice id would silently turn a local reply into a network call.
        if let Some(props) = spec
            .parameters
            .get_mut("properties")
            .and_then(Value::as_object_mut)
        {
            props.remove("voice");
        }
    }
}

/// Tools the model may call. Two answer exact phrases only; `input_sequence`
/// does nothing that a `computer_do` script does not, and two ways to do the
/// same made weaker models hesitate.
pub fn offered(name: &str) -> bool {
    !matches!(name, "desktop_click" | "desktop_point" | "input_sequence")
}

/// Every built-in tool, in registration order.
fn builtin_tools() -> Vec<Tool> {
    system::tools()
        .into_iter()
        .chain(apps::tools())
        .chain(files::tools())
        .chain(shell::tools())
        .chain(memory::tools())
        .chain(brain::tools())
        .chain(learn::tools())
        .chain(screen::tools())
        .chain(control::tools())
        .chain(act::tools())
        .chain(act::replay::tools())
        .chain(recipes::tools())
        .chain(quick::tools())
        .chain(dev::tools())
        .chain(browser::tools())
        .chain(web::tools())
        .chain(weather::tools())
        .chain(file_actions::tools())
        .chain(reminders::tools())
        .chain(clipboard_history::tools())
        .chain(executive::tools())
        .chain(overlay::tools())
        .chain(explain::tools())
        .chain(planner::tools())
        .chain(connect::tools())
        .chain(skills::tools())
        .chain(widgets::tools())
        .collect()
}

#[cfg(test)]
pub(crate) fn builtin_specs() -> Vec<ToolSpec> {
    builtin_tools()
        .into_iter()
        .map(|t| ToolSpec {
            name: t.name.to_string(),
            description: t.description.to_string(),
            parameters: t.schema,
        })
        .collect()
}

impl Registry {
    pub fn new(mcp: Arc<crate::mcp::Hub>) -> Self {
        let mut tools = BTreeMap::new();
        for t in builtin_tools() {
            tools.insert(t.name, t);
        }
        Registry { tools, mcp }
    }

    /// Risk (assessed from the arguments), title and concurrency of a tool.
    pub fn describe(&self, name: &str, args: &Value) -> Option<ToolMeta> {
        if let Some(t) = self.tools.get(name) {
            return Some(ToolMeta {
                name: t.name.to_string(),
                risk: (t.risk)(args),
                title: (t.title)(args),
                parallel_safe: t.parallel_safe,
            });
        }
        let m = self.mcp.describe(name, args)?;
        Some(ToolMeta {
            name: name.to_string(),
            risk: m.risk,
            title: m.title,
            parallel_safe: m.parallel_safe,
        })
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        let mut specs: Vec<ToolSpec> = self
            .tools
            .values()
            .map(|t| ToolSpec {
                name: t.name.to_string(),
                description: t.description.to_string(),
                parameters: t.schema.clone(),
            })
            .collect();
        specs.extend(self.mcp.specs());
        specs
    }

    pub fn names(&self) -> Vec<String> {
        self.tools
            .keys()
            .map(|n| n.to_string())
            .chain(self.mcp.names())
            .collect()
    }

    /// Run a tool with its timeout and the task's cancellation token.
    pub async fn run(&self, name: &str, ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
        if !self.tools.contains_key(name) && name.starts_with(crate::mcp::PREFIX) {
            // MCP calls keep their own start-up and call timeouts.
            return self.mcp.call(name, args, &ctx.cancel).await;
        }
        let tool = self
            .tools
            .get(name)
            .ok_or_else(|| AppError::not_found(format!("Инструмент «{name}» не существует")))?;
        let fut = (tool.handler)(ctx.clone(), args);
        tokio::select! {
            _ = ctx.cancel.cancelled() => Err(AppError::Cancelled),
            r = tokio::time::timeout(tool.timeout, fut) => r.unwrap_or_else(|_| {
                Err(AppError::Timeout(format!("Инструмент не уложился в {} с", tool.timeout.as_secs())))
            }),
        }
    }
}

/// Convenience for building JSON schemas inline.
pub fn object(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn compact_schemas_keep_skill_description_parameter() {
        let original = builtin_specs()
            .into_iter()
            .find(|spec| spec.name == "skill_save")
            .unwrap();
        let mut online = original.clone();
        compact_online_spec(&mut online);
        assert_eq!(
            online.parameters["properties"]["description"]["type"],
            json!("string")
        );
        assert_eq!(
            online.parameters["required"],
            original.parameters["required"]
        );
        let mut offline = original;
        compact_offline_spec(&mut offline);
        assert_eq!(
            offline.parameters["properties"]["description"]["type"],
            json!("string")
        );
    }

    #[test]
    fn compact_online_schema_shortens_hints_without_mutating_property_names_or_literals() {
        let mut schema = json!({
            "$schema": "http://json-schema.org/draft-07/schema#",
            "title": "Test",
            "properties": {
                "default": { "type": "object", "enum": [{"title": "keep", "default": true}] },
                "examples": {},
                "$schema": {},
                "title": { "anyOf": [{ "description": "я".repeat(80), "default": 1, "examples": [2] }] },
                "verbose": { "description": "Short hint" },
                "malformed": { "description": null }
            },
            "required": ["default"]
        });
        compact_online_schema(&mut schema);
        assert_eq!(
            schema,
            json!({
                "properties": {
                    "default": { "type": "object", "enum": [{"title": "keep", "default": true}] },
                    "examples": {},
                    "$schema": {},
                    "title": { "anyOf": [{ "description": format!("{}…", "я".repeat(71)) }] },
                    "verbose": { "description": "Short hint" },
                    "malformed": { "description": null }
                },
                "required": ["default"]
            })
        );
    }

    #[test]
    fn compact_offline_tools_exist_in_the_registry() {
        let registered: BTreeSet<&str> = builtin_tools().into_iter().map(|t| t.name).collect();
        let missing: Vec<&&str> = COMPACT_OFFLINE_TOOLS
            .iter()
            .filter(|name| !registered.contains(*name))
            .collect();
        assert!(
            missing.is_empty(),
            "compact offline tools missing from registry: {missing:?}"
        );
    }

    #[test]
    fn compact_specs_keep_required_schema_but_drop_teaching_prose() {
        let mut specs = builtin_specs();
        let original = specs
            .iter()
            .find(|s| s.name == "reminder_create")
            .unwrap()
            .clone();
        let mut compact = original.clone();
        compact_offline_spec(&mut compact);
        assert!(
            serde_json::to_string(&compact).unwrap().len()
                < serde_json::to_string(&original).unwrap().len()
        );
        assert_eq!(compact.parameters["required"], json!(["kind"]));
        assert!(compact.parameters["properties"]["repeat"]["properties"]["days"].is_object());
        assert!(
            compact.parameters["properties"]["repeat"]["properties"]["days"]
                .get("description")
                .is_none()
        );
        let mut speak = specs
            .iter()
            .find(|s| s.name == "speak_aloud")
            .unwrap()
            .clone();
        compact_offline_spec(&mut speak);
        assert!(speak.parameters["properties"].get("voice").is_none());
        // Ollama's Qwen XML parser can emit malformed markup for the optional
        // enum in reminders_list; the backend validates the filter instead.
        let reminders = specs.iter().find(|s| s.name == "reminders_list").unwrap();
        assert!(reminders.parameters["properties"]["kind"]
            .get("enum")
            .is_none());
        let mut compact_reminders = reminders.clone();
        compact_offline_spec(&mut compact_reminders);
        assert!(compact_reminders
            .description
            .contains("timer, reminder or action"));
        assert!(!specs.is_empty());
        for spec in &mut specs {
            compact_offline_spec(spec);
        }
    }

    /// `src/store/toolNames.json` lists the built-in tools for the eyes'
    /// activity mapping (`activityOf`, checked by `emote.test.ts`). A new
    /// tool must be added there, and so get its own animation.
    #[test]
    fn frontend_tool_list_matches_the_registry() {
        let listed: BTreeSet<String> =
            serde_json::from_str(include_str!("../../../src/store/toolNames.json")).unwrap();
        let registered: BTreeSet<String> = builtin_tools()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        let missing: Vec<&String> = registered.difference(&listed).collect();
        assert!(
            missing.is_empty(),
            "add to src/store/toolNames.json: {missing:?}"
        );
        // The macOS build has fewer executive tools; the list follows Windows.
        if cfg!(windows) {
            let stale: Vec<&String> = listed.difference(&registered).collect();
            assert!(
                stale.is_empty(),
                "no longer registered, remove from src/store/toolNames.json: {stale:?}"
            );
        }
    }
}
