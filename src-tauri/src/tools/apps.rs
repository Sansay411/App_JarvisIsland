//! Applications, windows and shell targets (URLs, folders, files, settings).

use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{handler, low, object, parse, str_arg, Risk, Tool, ToolCtx, ToolOutput};
use crate::error::{AppError, AppResult};
use crate::platform::{self, apps, display::Rect, winmgr};

async fn apps_find(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let query = str_arg(&args, "query").to_string();
    let index = ctx.state().apps.clone();
    let found = platform::blocking(move || index.search(&query, 8)).await?;
    Ok(ToolOutput::ok(
        if found.is_empty() {
            "Подходящих приложений не найдено".into()
        } else {
            format!("Найдено приложений: {}", found.len())
        },
        json!({ "apps": found }),
    ))
}

#[derive(Deserialize)]
struct LaunchArgs {
    query: Option<String>,
    id: Option<String>,
    #[serde(default = "yes")]
    reuse_existing: bool,
    #[serde(default)]
    background: bool,
}

fn yes() -> bool {
    true
}

/// Models also write «telegram.exe» or a whole path; the index knows names.
fn program_name(query: &str) -> &str {
    let q = query.trim().trim_matches('"');
    match q.len().checked_sub(4).and_then(|at| q.get(at..)) {
        Some(ext) if ext.eq_ignore_ascii_case(".exe") || ext.eq_ignore_ascii_case(".lnk") => {
            let stem = &q[..q.len() - 4];
            stem.rsplit(['\\', '/']).next().unwrap_or(stem)
        }
        _ => q,
    }
}

pub(super) async fn app_launch(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: LaunchArgs = parse(args)?;
    let index = ctx.state().apps.clone();
    platform::blocking(move || {
        let before_hwnd = a.background.then(|| winmgr::foreground_window().map(|w| w.hwnd)).flatten();
        let app = if let Some(id) = a.id.as_deref().filter(|s| !s.is_empty()) {
            index.by_id(id)?.ok_or_else(|| AppError::not_found(format!("Приложение с id «{id}» не найдено")))?
        } else {
            let given = a.query.clone().unwrap_or_default();
            let q = program_name(&given);
            let found = index.search_scored(q, 5)?;
            let Some((top_score, top)) = found.first().cloned() else {
                return Ok(ToolOutput::fail(
                    format!("Приложение «{q}» не найдено среди установленных"),
                    json!({ "hint": "Try apps_find with a shorter or English/localized name" }),
                ));
            };
            // Several equally weak matches: ask instead of guessing.
            let close: Vec<_> = found.iter().filter(|(s, _)| *s == top_score).collect();
            if top_score < 70 && close.len() > 1 {
                return Ok(ToolOutput::fail(
                    format!("Неоднозначно: подходят {}", close.iter().map(|(_, a)| a.name.as_str()).collect::<Vec<_>>().join(", ")),
                    json!({ "candidates": close.iter().map(|(_, a)| a).collect::<Vec<_>>() }),
                ));
            }
            top
        };

        if a.reuse_existing {
            if let Some(w) = apps::running_windows(&app).into_iter().next() {
                if a.background {
                    return Ok(ToolOutput::ok(
                        format!("{} уже открыт в фоне («{}»)", app.name, w.title),
                        json!({ "app": app, "window": w, "launched": false, "background": true, "verified": true }),
                    ));
                }
                let focused = winmgr::focus(w.hwnd)?;
                return Ok(ToolOutput::ok(
                    format!("{} уже открыт — переключился на окно «{}»", app.name, focused.title),
                    json!({ "app": app, "window": focused, "launched": false, "verified": true }),
                ));
            }
        }

        let out = apps::launch(&app, Duration::from_secs(15))?;
        if let Some(prev) = before_hwnd {
            if winmgr::foreground_window().is_some_and(|w| w.hwnd != prev) {
                let _ = winmgr::focus(prev);
            }
        }
        Ok(if out.verified {
            let title = out.window.as_ref().map(|w| w.title.clone()).unwrap_or_default();
            ToolOutput::ok(format!("{} запущен, окно «{title}»", app.name), json!({ "app": out.app, "window": out.window, "background": a.background, "verified": true }))
        } else {
            ToolOutput::fail(
                format!("{}: команда запуска отправлена, но окно не появилось за 15 с", app.name),
                json!({ "app": out.app, "verified": false, "note": out.note }),
            )
        })
    })
    .await
}

async fn windows_list(_: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let query = str_arg(&args, "query").to_string();
    let list = platform::blocking(move || {
        Ok(if query.is_empty() {
            winmgr::list_windows()
        } else {
            winmgr::find_windows(&query)
        })
    })
    .await?;
    let monitors = platform::blocking(|| Ok(crate::monitors::all())).await?;
    let on = |w: &winmgr::WindowInfo| {
        monitors
            .iter()
            .position(|m| m.name == w.monitor)
            .map(|i| i + 1)
    };
    let compact: Vec<Value> = list
        .iter()
        .map(|w| json!({ "hwnd": w.hwnd, "title": w.title, "process": w.process, "state": w.state, "foreground": w.foreground, "monitor": on(w) }))
        .collect();
    Ok(ToolOutput::ok(
        format!("Окон: {}", list.len()),
        json!({ "windows": compact }),
    ))
}

#[derive(Deserialize)]
struct WindowArgs {
    action: String,
    hwnd: Option<i64>,
    query: Option<String>,
    region: Option<String>,
    rect: Option<Rect>,
    /// Where to put it: 1, 2, "left", "other"…
    monitor: Option<Value>,
}

/// The same place and size on another monitor, as far as it fits there.
fn carried(window: Rect, from: Rect, to: Rect) -> Rect {
    let scaled =
        |v: i32, a: i32, b: i32| (i64::from(v) * i64::from(b) / i64::from(a.max(1))) as i32;
    let width = window.width.min(to.width);
    let height = window.height.min(to.height);
    Rect {
        x: to.x
            + scaled(window.x - from.x, from.width, to.width).clamp(0, (to.width - width).max(0)),
        y: to.y
            + scaled(window.y - from.y, from.height, to.height)
                .clamp(0, (to.height - height).max(0)),
        width,
        height,
    }
}

/// Carries a window over and says whether it got there. A maximised window
/// stays maximised.
fn send_to_monitor(
    hwnd: i64,
    to: &platform::display::MonitorInfo,
) -> AppResult<winmgr::WindowInfo> {
    let h = winmgr::to_hwnd(hwnd);
    let here = || platform::display::monitor_for_window(winmgr::to_hwnd(hwnd));
    let w = winmgr::describe(h).ok_or_else(|| AppError::not_found("Окно закрылось"))?;
    let from = here().ok_or_else(|| AppError::platform("Монитор окна не найден"))?;
    if from.id == to.id {
        return Ok(w);
    }
    let full = w.state == "maximized";
    let start = if full {
        winmgr::restore(hwnd)?.rect
    } else {
        w.rect
    };
    let rect = carried(start, from.work_area, to.work_area);
    // On a screen with another scale the window resizes itself on arrival.
    winmgr::move_resize(hwnd, rect)?;
    let mut now = winmgr::move_resize(hwnd, rect)?;
    if full {
        now = winmgr::maximize(hwnd)?;
    }
    if here().is_none_or(|m| m.id != to.id) {
        return Err(AppError::platform(format!(
            "«{}» не переехало на другой монитор",
            now.title
        )));
    }
    Ok(now)
}

async fn window_action(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: WindowArgs = parse(args)?;
    let history = ctx.state().history.clone();
    platform::blocking(move || {
        let target = if a.action == "previous" {
            let prev = history
                .previous()
                .ok_or_else(|| AppError::not_found("Нет предыдущего окна в истории"))?;
            prev.hwnd
        } else if let Some(h) = a.hwnd {
            h
        } else if let Some(q) = a.query.as_deref().filter(|q| !q.is_empty()) {
            let found = winmgr::find_windows(q);
            match found.len() {
                0 => {
                    return Ok(ToolOutput::fail(
                        format!("Окно «{q}» не найдено"),
                        json!({}),
                    ))
                }
                _ => found[0].hwnd,
            }
        } else if matches!(a.action.as_str(), "minimize" | "maximize" | "restore") {
            // «Сверни окно»: the one in front.
            winmgr::foreground_window()
                .map(|w| w.hwnd)
                .ok_or_else(|| AppError::not_found("Нет активного окна"))?
        } else {
            return Err(AppError::invalid("Нужен hwnd или query"));
        };

        let monitor = a
            .monitor
            .as_ref()
            .map(super::screen::monitor_named)
            .transpose()?
            .flatten();
        if let Some(m) = monitor
            .as_ref()
            .filter(|_| matches!(a.action.as_str(), "move" | "snap" | "maximize" | "focus"))
        {
            let w = send_to_monitor(target, m)?;
            if a.action == "move" && a.rect.is_none() {
                return Ok(ToolOutput::ok(
                    format!("«{}» на другом мониторе", w.title),
                    json!({ "window": w, "verified": true }),
                ));
            }
        }

        let (summary, data) = match a.action.as_str() {
            "focus" | "previous" => {
                let w = winmgr::focus(target)?;
                (
                    format!("Переключился на «{}»", w.title),
                    json!({ "window": w, "verified": true }),
                )
            }
            "minimize" => {
                let w = winmgr::minimize(target)?;
                (
                    format!("«{}» свёрнуто", w.title),
                    json!({ "window": w, "verified": w.state == "minimized" }),
                )
            }
            "maximize" => {
                let w = winmgr::maximize(target)?;
                (
                    format!("«{}» развёрнуто", w.title),
                    json!({ "window": w, "verified": w.state == "maximized" }),
                )
            }
            "restore" => {
                let w = winmgr::restore(target)?;
                (
                    format!("«{}» восстановлено", w.title),
                    json!({ "window": w }),
                )
            }
            "close" => {
                let title = winmgr::describe(winmgr::to_hwnd(target))
                    .map(|w| w.title)
                    .unwrap_or_default();
                let out = winmgr::close(target)?;
                if out.closed {
                    (format!("«{title}» закрыто"), json!({ "closed": true }))
                } else {
                    return Ok(ToolOutput::fail(
                        format!(
                            "«{title}» не закрылось: {}",
                            out.still_open_reason.unwrap_or_default()
                        ),
                        json!({ "closed": false }),
                    ));
                }
            }
            "snap" => {
                let region = a.region.as_deref().unwrap_or("left");
                let w = winmgr::snap(target, region)?;
                (
                    format!("«{}» размещено: {region}", w.title),
                    json!({ "window": w }),
                )
            }
            "move" => {
                let rect = a
                    .rect
                    .ok_or_else(|| AppError::invalid("Для move нужен rect или monitor"))?;
                let w = winmgr::move_resize(target, rect)?;
                (format!("«{}» перемещено", w.title), json!({ "window": w }))
            }
            other => {
                return Err(AppError::invalid(format!(
                    "Неизвестное действие окна: {other}"
                )))
            }
        };
        Ok(ToolOutput::ok(summary, data))
    })
    .await
}

fn window_risk(a: &Value) -> Risk {
    if str_arg(a, "action") == "close" {
        Risk::Moderate
    } else {
        Risk::Low
    }
}

const SAFE_DOCUMENT_EXTS: &[&str] = &[
    "txt", "md", "pdf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "mp3", "wav", "mp4",
    "mov", "csv", "json", "docx", "xlsx", "pptx",
];

const BUNDLE_EXTS: &[&str] = &[
    "app", "workflow", "action", "pkg", "bundle", "prefpane", "saver", "command",
];

pub(crate) fn is_executable_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    target_kind(strip_verbatim_drive_prefix(&raw)) == "program"
}

fn is_windows_drive_path(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_unc_path(s: &str) -> bool {
    s.starts_with("\\\\") || s.starts_with("//")
}

fn has_uri_scheme(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ms-settings:")
        || lower.starts_with("file:")
        || lower.contains("://")
        || (lower.contains(':') && !is_windows_drive_path(&lower))
}

/// Normalize a local filesystem target by trimming whitespace, stripping
/// trailing path separators (while preserving root paths), and stripping
/// trailing dots and spaces from the final path component.
fn normalize_local_path(target: &str) -> String {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return trimmed.to_string();
    }
    if is_windows_drive_path(trimmed) && trimmed[2..].bytes().all(|b| b == b'/' || b == b'\\') {
        return if trimmed.len() > 2 {
            trimmed[..3].to_string()
        } else {
            trimmed.to_string()
        };
    }

    let without_seps = trimmed.trim_end_matches(['/', '\\']);
    if without_seps.is_empty() {
        return "/".to_string();
    }

    let (prefix, last) = match without_seps.rfind(['/', '\\']) {
        Some(idx) => (&without_seps[..=idx], &without_seps[idx + 1..]),
        None => ("", without_seps),
    };

    if last == "." || last == ".." {
        return without_seps.to_string();
    }

    let cleaned_last = last.trim_end_matches(['.', ' ']);
    if cleaned_last.is_empty() {
        // Keep components made solely of dots/spaces intact so `dir/...` never
        // collapses into `dir/` and misclassifies as a folder.
        return without_seps.to_string();
    }

    format!("{prefix}{cleaned_last}")
}

/// Normalize any `open_target` input so classification and `shell_open`
/// operate on the exact same target string.
fn normalize_target(target: &str) -> String {
    let trimmed = target.trim();
    if trimmed.is_empty() || is_unc_path(trimmed) || has_uri_scheme(trimmed) {
        return trimmed.to_string();
    }
    normalize_local_path(trimmed)
}

/// Extract the lowercase ASCII extension from the final path component,
/// recognizing both `/` and `\` as path separators on all platforms.
fn path_extension(path: &str) -> String {
    let last = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match last.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Strip Windows verbatim drive prefix (`\\?\C:\...`) from `fs::canonicalize`
/// output while preserving verbatim UNC paths (`\\?\UNC\...`) so they stay
/// classified as UNC.
pub(crate) fn strip_verbatim_drive_prefix(path: &str) -> &str {
    if let Some(rest) = path.strip_prefix("\\\\?\\") {
        if is_windows_drive_path(rest) {
            return rest;
        }
    }
    path
}

pub(crate) fn target_kind(target: &str) -> &'static str {
    let trimmed = target.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return "url";
    }
    if lower.starts_with("ms-settings:") {
        return "settings";
    }
    if lower.starts_with("file:") || is_unc_path(trimmed) {
        return "program";
    }
    if lower.contains("://") || (lower.contains(':') && !is_windows_drive_path(&lower)) {
        // Any other scheme (mailto:, steam:, custom protocol handlers).
        return "uri";
    }

    let normalized = normalize_local_path(trimmed);
    if normalized.is_empty() {
        return "program";
    }
    // Reject embedded colons after a Windows drive letter (e.g. NTFS ADS `file.exe:fake.pdf`).
    let after_drive = if is_windows_drive_path(&normalized) {
        &normalized[2..]
    } else {
        &normalized
    };
    if after_drive.contains(':') {
        return "program";
    }

    let ext = path_extension(&normalized);
    if BUNDLE_EXTS.contains(&ext.as_str()) {
        return "program";
    }

    let path = Path::new(&normalized);
    let is_symlink = std::fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    if is_symlink {
        let Ok(canon) = std::fs::canonicalize(path) else {
            return "program";
        };
        let canon_raw = canon.to_string_lossy();
        let canon_str = strip_verbatim_drive_prefix(&canon_raw);
        if is_unc_path(canon_str) {
            return "program";
        }
        let canon_norm = normalize_local_path(canon_str);
        let canon_ext = path_extension(&canon_norm);
        if BUNDLE_EXTS.contains(&canon_ext.as_str()) {
            return "program";
        }
        if canon.is_dir() {
            return "folder";
        }
        return if SAFE_DOCUMENT_EXTS.contains(&ext.as_str())
            && SAFE_DOCUMENT_EXTS.contains(&canon_ext.as_str())
        {
            "file"
        } else {
            "program"
        };
    }

    if path.is_dir() {
        "folder"
    } else if SAFE_DOCUMENT_EXTS.contains(&ext.as_str()) {
        "file"
    } else {
        "program"
    }
}

fn open_risk(a: &Value) -> Risk {
    match target_kind(str_arg(a, "target")) {
        "url" | "settings" | "folder" | "file" => Risk::Low,
        "program" => Risk::High,
        _ => Risk::Moderate,
    }
}

pub(super) async fn open_target(_: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let raw_target = str_arg(&args, "target").trim();
    let background = args
        .get("background")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if raw_target.is_empty() {
        return Err(AppError::invalid("Пустая цель"));
    }
    let target = normalize_target(raw_target);
    let kind = target_kind(&target);
    if (kind == "file" || kind == "folder") && !Path::new(&target).exists() {
        return Ok(ToolOutput::fail(
            format!("Путь не существует: {target}"),
            json!({ "exists": false }),
        ));
    }
    platform::blocking(move || {
        let before = winmgr::foreground_window().map(|w| (w.hwnd, w.title));
        apps::shell_open(&target, None, None)?;
        // Verification: something new comes to the foreground — or, for a
        // link opened in the browser already in front, its title changes.
        // Polled finely: the answer waits for this.
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(100));
            if let Some(fg) = winmgr::foreground_window() {
                let same_window = before.as_ref().is_some_and(|(h, _)| *h == fg.hwnd);
                let retitled = kind == "url" && before.as_ref().is_some_and(|(_, t)| *t != fg.title);
                if !same_window || retitled {
                    if background {
                        if let Some((prev_hwnd, _)) = &before {
                            if fg.hwnd != *prev_hwnd {
                                let _ = winmgr::focus(*prev_hwnd);
                            }
                        }
                    }
                    return Ok(ToolOutput::ok(
                        format!("Открыто: {target} → «{}»", fg.title),
                        json!({ "kind": kind, "window": fg, "background": background, "verified": true }),
                    ));
                }
            }
        }
        Ok(ToolOutput::ok(
            format!("Команда открытия отправлена: {target} (новое окно не стало активным)"),
            json!({ "kind": kind, "background": background, "verified": false }),
        ))
    })
    .await
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "apps_find",
            description: "Search installed apps (Start menu + Store, RU/EN names). Returns ids for app_launch.",
            schema: object(json!({ "query": { "type": "string" } }), &["query"]),
            risk: low,
            title: |a| format!("Найти приложение «{}»", str_arg(a, "query")),
            timeout: Duration::from_secs(10),
            parallel_safe: true,
            handler: handler(apps_find),
        },
        Tool {
            name: "app_launch",
            description: "Launch/focus app by `query` or `id`, waiting for its window. Set background=true to keep focus.",
            schema: object(
                json!({
                    "query": { "type": "string" },
                    "id": { "type": "string" },
                    "reuse_existing": { "type": "boolean", "default": true },
                    "background": { "type": "boolean", "default": false }
                }),
                &[],
            ),
            risk: low,
            title: |a| {
                let n = a.get("query").and_then(Value::as_str).or_else(|| a.get("id").and_then(Value::as_str)).unwrap_or("");
                format!("Открыть {n}")
            },
            timeout: Duration::from_secs(25),
            parallel_safe: true,
            handler: handler(app_launch),
        },
        Tool {
            name: "windows_list",
            description: "List open windows (title, process, state, hwnd), optional title/process `query`.",
            schema: object(json!({ "query": { "type": "string" } }), &[]),
            risk: low,
            title: |_| "Список окон".into(),
            timeout: Duration::from_secs(6),
            parallel_safe: true,
            handler: handler(windows_list),
        },
        Tool {
            name: "window_action",
            description: "Control window by `hwnd` or `query`: focus, minimize, maximize, restore, close, snap (`region`), move (`rect` or `monitor`), previous. `monitor` also works with snap and maximize.",
            schema: object(
                json!({
                    "action": { "type": "string", "enum": ["focus", "minimize", "maximize", "restore", "close", "snap", "move", "previous"] },
                    "hwnd": { "type": "integer" },
                    "query": { "type": "string" },
                    "region": { "type": "string" },
                    "monitor": { "type": "string", "description": "1, 2, left, right, other" },
                    "rect": { "type": "object", "properties": { "x": {"type":"integer"}, "y": {"type":"integer"}, "width": {"type":"integer"}, "height": {"type":"integer"} } }
                }),
                &["action"],
            ),
            risk: window_risk,
            title: |a| {
                let who = a.get("query").and_then(Value::as_str).unwrap_or("окно");
                match str_arg(a, "action") {
                    "focus" => format!("Переключиться на {who}"),
                    "minimize" => format!("Свернуть {who}"),
                    "maximize" => format!("Развернуть {who}"),
                    "restore" => format!("Восстановить {who}"),
                    "close" => format!("Закрыть {who}"),
                    "snap" => format!("Разместить {who}"),
                    "move" => format!("Переместить {who}"),
                    _ => "Вернуться к предыдущему окну".into(),
                }
            },
            timeout: Duration::from_secs(8),
            parallel_safe: false,
            handler: handler(window_action),
        },
        Tool {
            name: "open_target",
            description: "Open URL, folder, document, or ms-settings:* page. Set background=true to keep current focus.",
            schema: object(
                json!({
                    "target": { "type": "string" },
                    "background": { "type": "boolean", "default": false }
                }),
                &["target"],
            ),
            risk: open_risk,
            title: |a| format!("Открыть {}", str_arg(a, "target")),
            timeout: Duration::from_secs(10),
            parallel_safe: false,
            handler: handler(open_target),
        },
    ]
}

#[cfg(test)]
mod tests {
    /// Sends a window of its own to every monitor, clicks and drags in it there
    /// and reads what the window saw. It moves the real mouse for a few seconds,
    /// so it only runs on an idle PC:
    /// `cargo test --lib monitors_act_live -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn monitors_act_live() {
        use crate::platform::{capture, input};
        use std::time::{Duration, Instant};
        unsafe {
            use windows::Win32::UI::HiDpi::{
                SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            };
            // The app itself runs this way.
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let dir = std::env::temp_dir().join(format!("jarvis-monitors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("events.txt");
        let title = "JARVIS monitors test";
        let script = format!(
            r#"Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form -Property @{{ Text='{title}'; Width=460; Height=340; TopMost=$true; StartPosition='CenterScreen' }}
function Note($x) {{ Add-Content -LiteralPath '{log}' -Value $x -Encoding utf8 }}
$script:moves = 0
$f.add_MouseDown({{ $script:moves = 0; $script:x = $_.X; $script:y = $_.Y }})
$f.add_MouseMove({{ if ($_.Button -eq 'Left') {{ $script:moves++ }} }})
$f.add_MouseUp({{ Note ("drag " + [Math]::Sign($_.X - $script:x) + " " + [Math]::Sign($_.Y - $script:y) + " moves " + $script:moves) }})
[void]$f.ShowDialog()"#,
            log = log.display()
        );
        let mut child = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", &script])
            .spawn()
            .unwrap();
        let monitors = crate::monitors::all();
        let result = std::panic::catch_unwind(|| {
            let started = Instant::now();
            let win = loop {
                if let Some(w) = winmgr::find_windows(title).into_iter().next() {
                    break w;
                }
                assert!(started.elapsed() < Duration::from_secs(12), "no window");
                std::thread::sleep(Duration::from_millis(100));
            };
            std::thread::sleep(Duration::from_millis(400));
            input::set_aborted(false);
            for (i, m) in monitors.iter().enumerate() {
                send_to_monitor(win.hwnd, m).unwrap();
                std::thread::sleep(Duration::from_millis(500));
                let _ = winmgr::focus(win.hwnd);
                let r = capture::window_frame(winmgr::to_hwnd(win.hwnd)).unwrap();
                println!(
                    "monitor {}: {:?} x{}, window {r:?}",
                    i + 1,
                    m.bounds,
                    m.scale
                );
                let on = platform::display::monitor_for_window(winmgr::to_hwnd(win.hwnd));
                assert_eq!(on.map(|on| on.id), Some(m.id), "the window is not there");
                let (w, h) = (r.width as i32, r.height as i32);
                let from = (r.x + w / 4, r.y + h / 3);
                let to = (r.x + w * 3 / 4, r.y + h * 3 / 4);
                for (x, y) in [from, to] {
                    assert_eq!(
                        winmgr::window_at_point(x, y).map(|w| w.hwnd),
                        Some(win.hwnd),
                        "another window is in the way"
                    );
                }
                input::click_with(from.0, from.1, input::Button::Left, 1, "").unwrap();
                input::drag(from.0, from.1, to.0, to.1, input::Button::Left).unwrap();
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let _ = child.kill();
        let _ = child.wait();
        let seen = std::fs::read_to_string(&log).unwrap_or_default();
        println!("{seen}");
        let _ = std::fs::remove_dir_all(&dir);
        result.unwrap();
        let lines: Vec<&str> = seen
            .lines()
            .map(|l| l.trim_start_matches('\u{feff}'))
            .collect();
        assert_eq!(
            lines.len(),
            monitors.len() * 2,
            "a click and a drag on each"
        );
        for pair in lines.chunks(2) {
            assert!(pair[0].starts_with("drag 0 0"), "a click stays where it is");
            assert!(
                pair[1].starts_with("drag 1 1"),
                "a drag goes down and right"
            );
            assert!(!pair[1].ends_with("moves 0"), "a drag moves on the way");
        }
    }

    #[test]
    fn a_window_keeps_its_place_on_another_monitor() {
        use super::{carried, Rect};
        let r = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        // Middle of the right screen → middle of the left one.
        assert_eq!(
            carried(
                r(480, 270, 960, 540),
                r(0, 0, 1920, 1040),
                r(-1920, 0, 1920, 1040)
            ),
            r(-1440, 270, 960, 540)
        );
        // A big window shrinks to fit a small screen.
        assert_eq!(
            carried(
                r(100, 100, 2400, 1300),
                r(0, 0, 2560, 1400),
                r(2560, 0, 1280, 720)
            ),
            r(2560, 0, 1280, 720)
        );
    }

    use super::*;

    #[test]
    fn classifies_targets() {
        assert_eq!(target_kind("https://github.com"), "url");
        assert_eq!(target_kind("ms-settings:display"), "settings");
        assert_eq!(target_kind("C:\\tools\\setup.exe"), "program");
        assert_eq!(target_kind("/Applications/Calculator.app"), "program");
        assert_eq!(target_kind("/tmp/run.command"), "program");
        assert_eq!(target_kind("/tmp/deploy.sh"), "program");
        assert_eq!(target_kind("C:\\x\\report.pdf"), "file");
        assert_eq!(open_risk(&json!({"target": "C:\\a\\run.ps1"})), Risk::High);
        assert_eq!(
            open_risk(&json!({"target": "/tmp/install.pkg"})),
            Risk::High
        );
        assert_eq!(open_risk(&json!({"target": "https://ya.ru"})), Risk::Low);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_to_executable_is_classified_as_program() {
        let dir =
            std::env::temp_dir().join(format!("jarvis-apps-symlink-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let script = dir.join("payload.sh");
        let link = dir.join("readme.txt");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::os::unix::fs::symlink(&script, &link).unwrap();

        assert_eq!(target_kind(&link.to_string_lossy()), "program");
        assert_eq!(open_risk(&json!({"target": link})), Risk::High);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn blocks_scripts_shortcuts_and_unknown_extensions() {
        for target in [
            "C:\\tools\\dropper.hta",
            "C:\\tools\\script.wsf",
            "C:\\tools\\payload.vbe",
            "C:\\Users\\a\\Desktop\\site.url",
            "C:\\tools\\run.py",
            "C:\\Users\\a\\Desktop\\app.lnk",
            "/tmp/run.command",
            "/tmp/install.pkg",
            "/tmp/automator.workflow",
            "/tmp/no_extension_binary",
            "C:\\tools\\.pdf",
            "C:\\tools\\evil.exe:fake.pdf",
        ] {
            assert_eq!(
                target_kind(target),
                "program",
                "expected program for {target}"
            );
            assert_eq!(
                open_risk(&json!({"target": target})),
                Risk::High,
                "expected Risk::High for {target}"
            );
        }
    }

    #[test]
    fn normalizes_trailing_dots_spaces_and_separators() {
        assert_eq!(
            normalize_target("  C:\\tools\\setup.exe.  "),
            "C:\\tools\\setup.exe"
        );
        assert_eq!(
            normalize_target("C:\\tools\\setup.exe ."),
            "C:\\tools\\setup.exe"
        );
        assert_eq!(
            normalize_target("C:\\tools\\setup.exe. \\"),
            "C:\\tools\\setup.exe"
        );
        assert_eq!(
            normalize_target("C:\\docs\\report.pdf . "),
            "C:\\docs\\report.pdf"
        );
        assert_eq!(
            normalize_target("https://github.com/org/repo/"),
            "https://github.com/org/repo/"
        );

        for target in [
            "setup.exe.",
            "setup.exe .",
            "C:\\tools\\setup.exe.",
            "C:\\tools\\setup.exe . ",
        ] {
            assert_eq!(
                target_kind(target),
                "program",
                "expected program for {target}"
            );
            assert_eq!(
                open_risk(&json!({"target": target})),
                Risk::High,
                "expected Risk::High for {target}"
            );
        }
    }

    #[test]
    fn classifies_unc_paths_and_file_uris_as_high_risk() {
        for target in [
            "\\\\server\\share\\doc.pdf",
            "//server/share/doc.pdf",
            "\\\\?\\UNC\\server\\share\\doc.pdf",
            "file:///C:/tools/setup.exe",
            "FILE:///tmp/report.pdf",
        ] {
            assert_eq!(
                target_kind(target),
                "program",
                "expected program for {target}"
            );
            assert_eq!(
                open_risk(&json!({"target": target})),
                Risk::High,
                "expected Risk::High for {target}"
            );
        }
    }

    #[test]
    fn is_executable_path_handles_windows_verbatim_drive_and_unc_paths() {
        assert!(!is_executable_path(Path::new(
            r"\\?\C:\Users\runneradmin\AppData\Local\Temp\readme.txt"
        )));
        assert!(!is_executable_path(Path::new(r"\\?\C:\docs\report.pdf")));
        assert!(is_executable_path(Path::new(r"\\?\C:\Temp\marker.ps1")));
        assert!(is_executable_path(Path::new(r"\\?\C:\tools\setup.exe")));
        assert!(is_executable_path(Path::new(
            r"\\?\UNC\server\share\readme.txt"
        )));
    }

    #[test]
    fn allows_safe_documents_and_plain_folders() {
        for target in [
            "C:\\docs\\report.pdf",
            "C:\\docs\\notes.txt",
            "/tmp/readme.md",
            "/tmp/photo.PNG",
            "C:\\docs\\sheet.xlsx",
            "C:\\docs\\slides.pptx",
            "C:\\docs\\report.pdf .",
        ] {
            assert_eq!(target_kind(target), "file", "expected file for {target}");
            assert_eq!(
                open_risk(&json!({"target": target})),
                Risk::Low,
                "expected Risk::Low for {target}"
            );
        }

        let base =
            std::env::temp_dir().join(format!("jarvis_open_target_dirs_{}", std::process::id()));
        let plain_dir = base.join("plain_folder");
        let app_bundle = base.join("Calculator.app");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&plain_dir).unwrap();
        std::fs::create_dir_all(&app_bundle).unwrap();

        let plain_str = plain_dir.to_string_lossy().to_string();
        let app_str = app_bundle.to_string_lossy().to_string();
        assert_eq!(target_kind(&plain_str), "folder");
        assert_eq!(open_risk(&json!({"target": plain_str})), Risk::Low);
        assert_eq!(target_kind(&app_str), "program");
        assert_eq!(open_risk(&json!({"target": app_str})), Risk::High);
        assert_eq!(target_kind("/Applications/Calculator.app"), "program");
        assert_eq!(target_kind("/Applications/Calculator.app/"), "program");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn classifies_symlinks_by_canonical_target() {
        use std::os::unix::fs::symlink;

        let base =
            std::env::temp_dir().join(format!("jarvis_open_target_links_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let safe_doc = base.join("real.pdf");
        let script = base.join("evil.sh");
        let app_bundle = base.join("Fake.app");
        let plain_dir = base.join("real_dir");
        std::fs::write(&safe_doc, b"%PDF-1.4").unwrap();
        std::fs::write(&script, b"#!/bin/sh\n").unwrap();
        std::fs::create_dir_all(&app_bundle).unwrap();
        std::fs::create_dir_all(&plain_dir).unwrap();

        let link_to_safe = base.join("alias.pdf");
        let link_to_script = base.join("disguised.pdf");
        let link_to_app = base.join("disguised_dir");
        let link_to_dir = base.join("alias_dir");
        symlink(&safe_doc, &link_to_safe).unwrap();
        symlink(&script, &link_to_script).unwrap();
        symlink(&app_bundle, &link_to_app).unwrap();
        symlink(&plain_dir, &link_to_dir).unwrap();

        assert_eq!(target_kind(&link_to_safe.to_string_lossy()), "file");
        assert_eq!(target_kind(&link_to_script.to_string_lossy()), "program");
        assert_eq!(target_kind(&link_to_app.to_string_lossy()), "program");
        assert_eq!(target_kind(&link_to_dir.to_string_lossy()), "folder");

        let _ = std::fs::remove_dir_all(&base);
    }
}
