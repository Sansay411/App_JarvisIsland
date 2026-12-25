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
        if found.is_empty() { "Подходящих приложений не найдено".into() } else { format!("Найдено приложений: {}", found.len()) },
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

async fn app_launch(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: LaunchArgs = parse(args)?;
    let index = ctx.state().apps.clone();
    platform::blocking(move || {
        let before_hwnd = a.background.then(|| winmgr::foreground_window().map(|w| w.hwnd)).flatten();
        let app = if let Some(id) = a.id.as_deref().filter(|s| !s.is_empty()) {
            index.by_id(id)?.ok_or_else(|| AppError::not_found(format!("Приложение с id «{id}» не найдено")))?
        } else {
            let q = a.query.clone().unwrap_or_default();
            let found = index.search_scored(&q, 5)?;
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
        Ok(if query.is_empty() { winmgr::list_windows() } else { winmgr::find_windows(&query) })
    })
    .await?;
    let compact: Vec<Value> = list
        .iter()
        .map(|w| json!({ "hwnd": w.hwnd, "title": w.title, "process": w.process, "state": w.state, "foreground": w.foreground, "monitor": w.monitor }))
        .collect();
    Ok(ToolOutput::ok(format!("Окон: {}", list.len()), json!({ "windows": compact })))
}

#[derive(Deserialize)]
struct WindowArgs {
    action: String,
    hwnd: Option<i64>,
    query: Option<String>,
    region: Option<String>,
    rect: Option<Rect>,
}

async fn window_action(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: WindowArgs = parse(args)?;
    let history = ctx.state().history.clone();
    platform::blocking(move || {
        let target = if a.action == "previous" {
            let prev = history.previous().ok_or_else(|| AppError::not_found("Нет предыдущего окна в истории"))?;
            prev.hwnd
        } else if let Some(h) = a.hwnd {
            h
        } else if let Some(q) = a.query.as_deref().filter(|q| !q.is_empty()) {
            let found = winmgr::find_windows(q);
            match found.len() {
                0 => return Ok(ToolOutput::fail(format!("Окно «{q}» не найдено"), json!({}))),
                _ => found[0].hwnd,
            }
        } else {
            return Err(AppError::invalid("Нужен hwnd или query"));
        };

        let (summary, data) = match a.action.as_str() {
            "focus" | "previous" => {
                let w = winmgr::focus(target)?;
                (format!("Переключился на «{}»", w.title), json!({ "window": w, "verified": true }))
            }
            "minimize" => {
                let w = winmgr::minimize(target)?;
                (format!("«{}» свёрнуто", w.title), json!({ "window": w, "verified": w.state == "minimized" }))
            }
            "maximize" => {
                let w = winmgr::maximize(target)?;
                (format!("«{}» развёрнуто", w.title), json!({ "window": w, "verified": w.state == "maximized" }))
            }
            "restore" => {
                let w = winmgr::restore(target)?;
                (format!("«{}» восстановлено", w.title), json!({ "window": w }))
            }
            "close" => {
                let title = winmgr::describe(winmgr::to_hwnd(target)).map(|w| w.title).unwrap_or_default();
                let out = winmgr::close(target)?;
                if out.closed {
                    (format!("«{title}» закрыто"), json!({ "closed": true }))
                } else {
                    return Ok(ToolOutput::fail(
                        format!("«{title}» не закрылось: {}", out.still_open_reason.unwrap_or_default()),
                        json!({ "closed": false }),
                    ));
                }
            }
            "snap" => {
                let region = a.region.as_deref().unwrap_or("left");
                let w = winmgr::snap(target, region)?;
                (format!("«{}» размещено: {region}", w.title), json!({ "window": w }))
            }
            "move" => {
                let rect = a.rect.ok_or_else(|| AppError::invalid("Для move нужен rect"))?;
                let w = winmgr::move_resize(target, rect)?;
                (format!("«{}» перемещено", w.title), json!({ "window": w }))
            }
            other => return Err(AppError::invalid(format!("Неизвестное действие окна: {other}"))),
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

const RUNNABLE: &[&str] = &[
    "exe", "bat", "cmd", "ps1", "vbs", "js", "msi", "lnk", "scr", "com", "reg", "jar", "appx", "msix",
    "app", "command", "sh", "pkg", "dmg", "scpt", "workflow",
];

fn has_runnable_extension(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    RUNNABLE.contains(&ext.as_str())
}

pub(crate) fn is_executable_path(path: &Path) -> bool {
    has_runnable_extension(path)
        || std::fs::canonicalize(path).ok().is_some_and(|canon| has_runnable_extension(&canon))
}

pub(crate) fn target_kind(target: &str) -> &'static str {
    let trimmed = target.trim();
    let t = trimmed.to_lowercase();
    if t.starts_with("http://") || t.starts_with("https://") {
        "url"
    } else if t.starts_with("ms-settings:") {
        "settings"
    } else if t.contains("://") || (t.contains(':') && !(t.len() > 2 && t.as_bytes()[1] == b':')) {
        // Any other scheme (mailto:, steam:, custom protocol handlers).
        "uri"
    } else {
        let path = Path::new(trimmed);
        if is_executable_path(path) {
            "program"
        } else if path.is_dir() {
            "folder"
        } else {
            "file"
        }
    }
}

fn open_risk(a: &Value) -> Risk {
    match target_kind(str_arg(a, "target")) {
        "url" | "settings" | "folder" | "file" => Risk::Low,
        "program" => Risk::High,
        _ => Risk::Moderate,
    }
}

async fn open_target(_: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let target = str_arg(&args, "target").trim().to_string();
    let background = args.get("background").and_then(Value::as_bool).unwrap_or(false);
    if target.is_empty() {
        return Err(AppError::invalid("Пустая цель"));
    }
    let kind = target_kind(&target);
    if (kind == "file" || kind == "folder") && !Path::new(&target).exists() {
        return Ok(ToolOutput::fail(format!("Путь не существует: {target}"), json!({ "exists": false })));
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
            description: "Control window by `hwnd` or `query`: focus, minimize, maximize, restore, close, snap (`region`), move (`rect`), previous.",
            schema: object(
                json!({
                    "action": { "type": "string", "enum": ["focus", "minimize", "maximize", "restore", "close", "snap", "move", "previous"] },
                    "hwnd": { "type": "integer" },
                    "query": { "type": "string" },
                    "region": { "type": "string" },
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
        assert_eq!(open_risk(&json!({"target": "/tmp/install.pkg"})), Risk::High);
        assert_eq!(open_risk(&json!({"target": "https://ya.ru"})), Risk::Low);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_to_executable_is_classified_as_program() {
        let dir = std::env::temp_dir().join(format!("jarvis-apps-symlink-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let script = dir.join("payload.sh");
        let link = dir.join("readme.txt");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::os::unix::fs::symlink(&script, &link).unwrap();

        assert_eq!(target_kind(&link.to_string_lossy()), "program");
        assert_eq!(open_risk(&json!({"target": link})), Risk::High);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
