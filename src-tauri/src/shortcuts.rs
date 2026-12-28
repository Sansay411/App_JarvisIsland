//! Configurable global shortcuts (RegisterHotKey via the global-shortcut
//! plugin). A combination owned by another app is logged and reported, and
//! JARVIS stays usable from the island and tray.

use std::collections::HashSet;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::platform::island;
use crate::state::AppState;
use crate::store::settings::ShortcutSettings;

pub const EVT_COMMAND: &str = "island:command";
pub const EVT_PROBLEMS: &str = "shortcuts:problems";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutProblem {
    pub action: String,
    pub label: String,
    pub shortcut: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutProbeResult {
    pub ok: bool,
    pub normalized: String,
    pub status: String,
    pub message: Option<String>,
}

#[derive(Clone, Default)]
struct Bound {
    workspace: Option<Shortcut>,
    voice: Option<Shortcut>,
    clipboard: Option<Shortcut>,
    area: Option<Shortcut>,
}

impl Bound {
    fn all(&self) -> [Option<Shortcut>; 4] {
        [self.workspace, self.voice, self.clipboard, self.area]
    }

    fn contains(&self, sc: &Shortcut) -> bool {
        self.all()
            .into_iter()
            .flatten()
            .any(|existing| existing == *sc)
    }
}

struct RuntimeState {
    bound: Bound,
    paused: bool,
    last_cfg: Option<ShortcutSettings>,
}

static STATE: Mutex<RuntimeState> = Mutex::new(RuntimeState {
    bound: Bound {
        workspace: None,
        voice: None,
        clipboard: None,
        area: None,
    },
    paused: false,
    last_cfg: None,
});
static PROBLEMS: Mutex<Vec<ShortcutProblem>> = Mutex::new(Vec::new());

enum LaunchAction {
    Command(String),
    Cli(Vec<String>),
}

#[derive(Default)]
struct StartupQueue {
    ready: bool,
    pending: Vec<LaunchAction>,
}

impl StartupQueue {
    fn submit(&mut self, action: LaunchAction) -> Option<LaunchAction> {
        if self.ready {
            Some(action)
        } else {
            self.pending.push(action);
            None
        }
    }
    fn ready(&mut self) -> Vec<LaunchAction> {
        self.ready = true;
        std::mem::take(&mut self.pending)
    }
}

static STARTUP: Mutex<StartupQueue> = Mutex::new(StartupQueue {
    ready: false,
    pending: Vec::new(),
});

fn dispatch(app: &AppHandle, action: LaunchAction) {
    match action {
        LaunchAction::Command(action) => {
            let _ = app.emit_to(island::LABEL, EVT_COMMAND, action);
        }
        LaunchAction::Cli(argv) => {
            if !crate::handle_cli(app, &argv) {
                app.state::<AppState>().island.set_user_hidden(false);
                emit_command(app, "open-workspace");
            }
        }
    }
}

pub fn launch(app: &AppHandle, argv: Vec<String>) {
    let action = STARTUP.lock().submit(LaunchAction::Cli(argv));
    if let Some(action) = action {
        dispatch(app, action);
    }
}

/// The frontend acknowledges that event listeners exist. Timers cannot
/// guarantee this on a cold WebView2 launch or a busy machine.
#[tauri::command]
pub fn island_frontend_ready(app: AppHandle) {
    let pending = STARTUP.lock().ready();
    let has_cli = pending.iter().any(|a| matches!(a, LaunchAction::Cli(_)));
    for action in pending {
        dispatch(&app, action);
    }
    let _ = app.emit_to(island::LABEL, EVT_PROBLEMS, problems());
    if !has_cli {
        crate::ipc_agent::maybe_open_welcome(&app);
    }
}

pub fn emit_command(app: &AppHandle, action: &str) {
    let action = STARTUP.lock().submit(LaunchAction::Command(action.into()));
    if let Some(action) = action {
        dispatch(app, action);
    }
}

pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            let b = {
                let state = STATE.lock();
                if state.paused {
                    return;
                }
                state.bound.clone()
            };
            app.state::<AppState>().island.set_user_hidden(false);
            if b.workspace.as_ref() == Some(shortcut) {
                emit_command(app, "toggle-workspace");
            } else if b.voice.as_ref() == Some(shortcut) {
                let voice = app.state::<std::sync::Arc<crate::voice::VoiceManager>>();
                if let Err(e) = voice.toggle() {
                    tracing::warn!("voice start failed: {e}");
                    let _ = app.emit(
                        crate::voice::EVT_STATE,
                        serde_json::json!({ "state": "error", "error": e.to_string() }),
                    );
                }
            } else if b.clipboard.as_ref() == Some(shortcut) {
                emit_command(app, "toggle-clips");
            } else if b.area.as_ref() == Some(shortcut) {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = crate::area::open_picker(&handle) {
                        tracing::warn!("area picker failed: {e}");
                        handle
                            .state::<std::sync::Arc<crate::agent::Agent>>()
                            .post_report(e.to_string(), false);
                        emit_command(&handle, "open-workspace");
                    }
                });
            }
        })
        .build()
}

fn has_windows_reserved_modifier(text: &str) -> bool {
    text.split('+').any(|raw| {
        let token = raw.trim().to_ascii_uppercase();
        #[cfg(target_os = "macos")]
        {
            token == "WIN"
        }
        #[cfg(not(target_os = "macos"))]
        {
            matches!(token.as_str(), "WIN" | "SUPER" | "META" | "CMD" | "COMMAND")
        }
    })
}

fn validate_shortcut(text: &str) -> Result<Option<Shortcut>, (&'static str, String)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if has_windows_reserved_modifier(trimmed) {
        return Err((
            "reserved",
            "Сочетания с Win заняты системой Windows — выберите Ctrl, Alt или Shift".into(),
        ));
    }
    let sc = trimmed.parse::<Shortcut>().map_err(|e| {
        tracing::warn!("bad shortcut {trimmed:?}: {e}");
        ("invalid", format!("Не удалось разобрать «{trimmed}»"))
    })?;
    #[cfg(not(target_os = "macos"))]
    if sc
        .mods
        .contains(tauri_plugin_global_shortcut::Modifiers::SUPER)
    {
        return Err((
            "reserved",
            "Сочетания с Win заняты системой Windows — выберите Ctrl, Alt или Shift".into(),
        ));
    }
    if sc.mods.is_empty() {
        return Err((
            "invalid",
            "Добавьте клавишу-модификатор (Ctrl, Alt или Shift)".into(),
        ));
    }
    Ok(Some(sc))
}

fn find_duplicate_label(
    action: &str,
    sc: Shortcut,
    all: &ShortcutSettings,
) -> Option<&'static str> {
    let entries: [(&str, &str, &str); 4] = [
        ("workspace", "Чат", &all.workspace),
        ("voice", "Голос", &all.voice),
        ("clipboard", "История буфера", &all.clipboard),
        ("area", "Спроси про область", &all.area),
    ];
    for (other_action, label, text) in entries {
        if other_action == action {
            continue;
        }
        if let Ok(Some(other_sc)) = validate_shortcut(text) {
            if other_sc == sc {
                return Some(label);
            }
        }
    }
    None
}

/// (Re)register shortcuts; returns structured problems and emits `shortcuts:problems`.
pub fn apply(app: &AppHandle, cfg: &ShortcutSettings) -> Vec<ShortcutProblem> {
    let gs = app.global_shortcut();
    let old = {
        let mut state = STATE.lock();
        state.paused = false;
        state.last_cfg = Some(cfg.clone());
        std::mem::take(&mut state.bound)
    };
    for sc in old.all().into_iter().flatten() {
        let _ = gs.unregister(sc);
    }
    let mut problems = Vec::new();
    let mut seen: HashSet<Shortcut> = HashSet::new();
    let mut register = |action: &str, label: &str, text: &str| -> Option<Shortcut> {
        let trimmed = text.trim();
        let sc = match validate_shortcut(trimmed) {
            Ok(Some(sc)) => sc,
            Ok(None) => return None,
            Err((_status, reason)) => {
                problems.push(ShortcutProblem {
                    action: action.into(),
                    label: label.into(),
                    shortcut: trimmed.into(),
                    reason,
                });
                return None;
            }
        };
        if !seen.insert(sc) {
            problems.push(ShortcutProblem {
                action: action.into(),
                label: label.into(),
                shortcut: trimmed.into(),
                reason: format!("«{trimmed}» уже назначено другому действию Джарвиса"),
            });
            return None;
        }
        match gs.register(sc) {
            Ok(()) => Some(sc),
            Err(e) => {
                tracing::warn!("shortcut {trimmed} unavailable: {e}");
                problems.push(ShortcutProblem {
                    action: action.into(),
                    label: label.into(),
                    shortcut: trimmed.into(),
                    reason: format!("«{trimmed}» уже занято другой программой"),
                });
                None
            }
        }
    };
    let bound = Bound {
        workspace: register("workspace", "Чат", &cfg.workspace),
        voice: register("voice", "Голос", &cfg.voice),
        clipboard: register("clipboard", "История буфера", &cfg.clipboard),
        area: register("area", "Спроси про область", &cfg.area),
    };
    STATE.lock().bound = bound;
    *PROBLEMS.lock() = problems.clone();
    let _ = app.emit(EVT_PROBLEMS, &problems);
    problems
}

/// Temporarily suspend all active Jarvis global shortcuts while recording in Settings.
pub fn pause(app: &AppHandle) {
    let to_unregister = {
        let mut state = STATE.lock();
        if state.paused {
            return;
        }
        state.paused = true;
        state.bound.all()
    };
    let gs = app.global_shortcut();
    for sc in to_unregister.into_iter().flatten() {
        let _ = gs.unregister(sc);
    }
}

/// Restore previously active global shortcuts when recording finishes or Settings closes.
pub fn resume(app: &AppHandle) {
    let (cfg, bound) = {
        let mut state = STATE.lock();
        if !state.paused {
            return;
        }
        state.paused = false;
        (state.last_cfg.clone(), state.bound.clone())
    };
    if let Some(cfg) = cfg {
        let _ = apply(app, &cfg);
        return;
    }
    let gs = app.global_shortcut();
    for sc in bound.all().into_iter().flatten() {
        if let Err(e) = gs.register(sc) {
            tracing::warn!("shortcut resume failed: {e}");
        }
    }
}

/// Validate syntax, detect duplicates across Jarvis actions, and probe OS registration live.
pub fn probe(
    app: &AppHandle,
    action: &str,
    shortcut: &str,
    all: &ShortcutSettings,
) -> ShortcutProbeResult {
    let trimmed = shortcut.trim();
    let sc = match validate_shortcut(trimmed) {
        Ok(None) => {
            return ShortcutProbeResult {
                ok: true,
                normalized: String::new(),
                status: "empty".into(),
                message: None,
            };
        }
        Ok(Some(sc)) => sc,
        Err((status, message)) => {
            return ShortcutProbeResult {
                ok: false,
                normalized: trimmed.into(),
                status: status.into(),
                message: Some(message),
            };
        }
    };

    if let Some(other_label) = find_duplicate_label(action, sc, all) {
        return ShortcutProbeResult {
            ok: false,
            normalized: trimmed.into(),
            status: "duplicate".into(),
            message: Some(format!("Уже назначено действию «{other_label}»")),
        };
    }

    let owned_by_jarvis = {
        let state = STATE.lock();
        !state.paused && state.bound.contains(&sc)
    };
    if owned_by_jarvis {
        return ShortcutProbeResult {
            ok: true,
            normalized: trimmed.into(),
            status: "ok".into(),
            message: None,
        };
    }

    let gs = app.global_shortcut();
    match gs.register(sc) {
        Ok(()) => {
            let _ = gs.unregister(sc);
            ShortcutProbeResult {
                ok: true,
                normalized: trimmed.into(),
                status: "ok".into(),
                message: None,
            }
        }
        Err(e) => {
            tracing::debug!("shortcut probe {trimmed} unavailable: {e}");
            ShortcutProbeResult {
                ok: false,
                normalized: trimmed.into(),
                status: "conflict".into(),
                message: Some(format!("«{trimmed}» уже занято другой программой")),
            }
        }
    }
}

pub fn problems() -> Vec<ShortcutProblem> {
    PROBLEMS.lock().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cold_launch_commands_are_delivered_once_when_listeners_exist() {
        let mut queue = StartupQueue::default();
        assert!(queue
            .submit(LaunchAction::Command("open-workspace".into()))
            .is_none());
        assert!(queue
            .submit(LaunchAction::Cli(vec!["--settings".into()]))
            .is_none());
        let pending = queue.ready();
        assert!(matches!(&pending[0], LaunchAction::Command(s) if s == "open-workspace"));
        assert!(matches!(&pending[1], LaunchAction::Cli(args) if args == &["--settings"]));
        assert!(queue.ready().is_empty());
        assert!(queue
            .submit(LaunchAction::Command("toggle-workspace".into()))
            .is_some());
    }

    #[test]
    fn validate_shortcut_rejects_unmodified_and_windows_reserved_combos() {
        assert!(matches!(validate_shortcut(""), Ok(None)));
        assert!(matches!(validate_shortcut("Ctrl+Alt+J"), Ok(Some(_))));
        assert!(matches!(validate_shortcut("K"), Err(("invalid", _))));
        assert!(matches!(validate_shortcut("Win+V"), Err(("reserved", _))));
    }

    #[test]
    fn duplicate_detection_matches_equivalent_modifier_order() {
        let all = ShortcutSettings {
            workspace: "Ctrl+Alt+J".into(),
            voice: "Alt+Ctrl+J".into(),
            clipboard: "Ctrl+Alt+V".into(),
            area: "Ctrl+Alt+A".into(),
        };
        let sc = validate_shortcut("Alt+Ctrl+J").unwrap().unwrap();
        assert_eq!(find_duplicate_label("voice", sc, &all), Some("Чат"));
        assert_eq!(find_duplicate_label("workspace", sc, &all), Some("Голос"));
    }
}
