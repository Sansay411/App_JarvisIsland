//! Agent tools for widgets: make one (a built-in kind or a page of its own) and
//! everything that is done to it later by words. After a page is written the
//! model gets what went wrong in it and a picture of how it came out.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{handler, low, object, parse, str_arg, Risk, Tool, ToolCtx, ToolOutput};
use crate::error::{AppError, AppResult};
use crate::platform::{self, capture};
use crate::widgets::{self, window, NewWidget, Patch, Place, Size, Widget, HTML};

#[derive(Deserialize, Default)]
#[serde(default)]
struct Args {
    action: String,
    widget: String,
    kind: String,
    title: Option<String>,
    html: Option<String>,
    hosts: Option<Vec<String>>,
    place: Option<Place>,
    size: Option<Size>,
    color: Option<String>,
    on_top: Option<bool>,
    position: Option<String>,
    monitor: Option<Value>,
    config: Option<Value>,
}

impl Args {
    /// A monitor comes on its own, as words or a number, or behind the place:
    /// «top-right; monitor 2».
    fn monitor(&self) -> Option<String> {
        match self.monitor.as_ref() {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
            Some(Value::Number(n)) => Some(n.to_string()),
            _ => spoken_place(self.position.as_deref()?).1,
        }
    }
    fn spot(&self) -> Option<String> {
        spoken_place(self.position.as_deref()?).0
    }
    fn moves(&self) -> bool {
        self.position.is_some() || self.monitor().is_some()
    }
    fn patch(&self) -> Patch {
        Patch {
            title: self.title.clone(),
            place: self.place,
            size: self.size,
            color: self.color.clone(),
            on_top: self.on_top,
            config: self.config.clone(),
            ..Default::default()
        }
    }
}

/// Splits «right, monitor 2» into the place and the screen.
fn spoken_place(text: &str) -> (Option<String>, Option<String>) {
    let text = text.to_lowercase();
    let (place, screen) = match text.split_once("monitor") {
        Some((p, m)) => (p, Some(m)),
        None => (text.as_str(), None),
    };
    let clean = |s: &str| {
        let s = s.trim_matches(|c: char| !c.is_alphanumeric());
        (!s.is_empty()).then(|| s.to_string())
    };
    (clean(place), screen.and_then(clean))
}

fn about(w: &Widget) -> Value {
    json!({
        "widget": w.id,
        "title": w.title,
        "kind": w.kind,
        "place": w.place,
        "size": w.size,
        "shown": w.shown,
        "onTop": w.on_top,
        "color": w.color,
        "internet": match (w.hosts.is_empty(), w.net) {
            (true, _) => "not asked for",
            (_, true) => "allowed by the user",
            _ => "waits for the user's «Разрешить» on the widget",
        },
    })
}

async fn sync(ctx: &ToolCtx) -> AppResult<()> {
    let app = ctx.app.clone();
    platform::blocking(move || {
        window::sync(&app);
        Ok(())
    })
    .await
}

/// The window as it looks now, for the model to judge its own work.
fn picture(ctx: &ToolCtx, w: &Widget) -> Option<String> {
    if !ctx.state().store.settings().privacy.allow_screen {
        return None;
    }
    let win = window::find(&ctx.app, w)?;
    #[cfg(windows)]
    let hwnd = windows::Win32::Foundation::HWND(win.hwnd().ok()?.0 as *mut _);
    #[cfg(windows)]
    return capture::capture_window(hwnd)
        .and_then(|f| capture::encode(f, 700))
        .ok()
        .map(|c| c.data_url);
    #[cfg(not(windows))]
    {
        let _ = (win, capture::encode);
        None
    }
}

async fn widget_make(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: Args = parse(args)?;
    let all = widgets::of(&ctx.app);
    let html = a.html.as_deref().filter(|h| !h.trim().is_empty());

    let w = if a.widget.trim().is_empty() {
        let kind = match (html, a.kind.trim()) {
            (Some(_), _) => HTML,
            (None, k) if widgets::KINDS.contains(&k) => k,
            (None, k) => {
                return Err(AppError::invalid(format!(
                    "Нужен html страницы или готовый вид ({}), а не «{k}»",
                    widgets::KINDS.join(", ")
                )))
            }
        };
        all.create(
            NewWidget {
                kind: kind.into(),
                title: a.title.clone().unwrap_or_default(),
                place: a.place,
                size: a.size,
                color: a.color.clone(),
                on_top: a.on_top,
                config: a.config.clone().unwrap_or_default(),
                hosts: a.hosts.clone().unwrap_or_default(),
            },
            html,
        )?
    } else {
        let old = all.find(&a.widget)?;
        if let Some(html) = html {
            all.rewrite(&old.id, html, a.hosts.as_deref())?;
        }
        let w = all.update(&old.id, a.patch())?;
        if a.size.is_some() {
            window::resize(&ctx.app, &w);
        }
        w
    };
    if a.moves() {
        if w.place != Place::Window {
            return Err(AppError::invalid(
                "Виджет стоит в острове. Чтобы поставить его на экран, нужен place=window",
            ));
        }
        window::move_to(&ctx.app, &w, a.spot().as_deref(), a.monitor().as_deref())?;
    }
    sync(&ctx).await?;

    let mut data = about(&w);
    let mut images = vec![];
    if w.kind == HTML && w.place == Place::Window {
        let report = tokio::select! {
            r = all.wait_report(&w.id, w.rev, Duration::from_secs(8)) => r,
            _ = ctx.cancel.cancelled() => return Err(AppError::Cancelled),
        };
        match report {
            Some(r) if r.errors.is_empty() => data["errors"] = json!([]),
            Some(r) => {
                data["errors"] = json!(r.errors);
                return Ok(ToolOutput {
                    images: picture(&ctx, &w).into_iter().collect(),
                    ..ToolOutput::fail(
                        format!("Виджет «{}» открыт, но в нём ошибки", w.title),
                        data,
                    )
                });
            }
            None => data["errors"] = json!(["the page has not loaded yet"]),
        }
        images.extend(picture(&ctx, &w));
    }
    let place = match w.place {
        Place::Island => "в острове, на «Обзоре»",
        Place::Window => "на рабочем столе",
    };
    Ok(ToolOutput {
        images,
        ..ToolOutput::ok(format!("Виджет «{}» {place}", w.title), data)
    })
}

async fn widget_manage(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: Args = parse(args)?;
    let all = widgets::of(&ctx.app);
    if a.action == "list" {
        let list: Vec<Value> = all.list().iter().map(about).collect();
        return Ok(ToolOutput::ok(
            format!("Виджетов: {}", list.len()),
            json!({ "widgets": list }),
        ));
    }
    let w = all.find(&a.widget)?;
    let (say, data) = match a.action.as_str() {
        "read" => {
            return Ok(ToolOutput::ok(
                format!("Виджет «{}»", w.title),
                json!({ "about": about(&w), "html": all.page(&w.id).ok(), "config": w.config, "hosts": w.hosts }),
            ))
        }
        "show" | "hide" => {
            let shown = a.action == "show";
            let w = all.update(
                &w.id,
                Patch {
                    shown: Some(shown),
                    ..Default::default()
                },
            )?;
            (
                if shown {
                    "показан"
                } else {
                    "скрыт"
                },
                about(&w),
            )
        }
        "delete" => {
            all.delete(&w.id)?;
            ("удалён", json!({ "widget": w.id }))
        }
        other => return Err(AppError::invalid(format!("Неизвестное действие «{other}»"))),
    };
    sync(&ctx).await?;
    Ok(ToolOutput::ok(format!("Виджет «{}» {say}", w.title), data))
}

fn manage_risk(args: &Value) -> Risk {
    if str_arg(args, "action") == "delete" {
        Risk::Moderate
    } else {
        Risk::Low
    }
}

fn make_title(args: &Value) -> String {
    match (
        str_arg(args, "title").trim(),
        str_arg(args, "widget").trim(),
    ) {
        ("", "") => "Сделать виджет".into(),
        ("", w) => format!("Изменить виджет: {w}"),
        (t, _) => format!("Виджет «{t}»"),
    }
}

fn manage_title(args: &Value) -> String {
    let what = match str_arg(args, "action") {
        "list" => return "Посмотреть виджеты".into(),
        "delete" => "Удалить виджет",
        "hide" => "Скрыть виджет",
        "show" => "Показать виджет",
        _ => "Открыть виджет",
    };
    match str_arg(args, "widget").trim() {
        "" => what.into(),
        w => format!("{what}: {w}"),
    }
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "widget_make",
            description: "Widget on the desktop or island: a ready `kind` or a page in `html`. `widget` (id) changes one.",
            schema: object(
                json!({
                    "title": {"type": "string"},
                    "kind": {"type": "string", "enum": widgets::KINDS},
                    "html": {"type": "string"},
                    "hosts": {"type": "array", "items": {"type": "string"}},
                    "widget": {"type": "string"},
                    "place": {"type": "string", "enum": ["window", "island"]},
                    "size": {"type": "string", "enum": ["s", "m", "l"]},
                    "color": {"type": "string", "enum": widgets::COLORS},
                    "on_top": {"type": "boolean"},
                    "position": {"type": "string", "description": "top-right, left, center; monitor 2"},
                    "config": {"type": "object"},
                }),
                &[],
            ),
            risk: low,
            title: make_title,
            timeout: Duration::from_secs(30),
            parallel_safe: false,
            handler: handler(widget_make),
        },
        Tool {
            name: "widget_manage",
            description: "The user's widgets; `read` gives the page.",
            schema: object(
                json!({
                    "action": {"type": "string", "enum": ["list", "read", "show", "hide", "delete"]},
                    "widget": {"type": "string"},
                }),
                &["action"],
            ),
            risk: manage_risk,
            title: manage_title,
            timeout: Duration::from_secs(20),
            parallel_safe: false,
            handler: handler(widget_manage),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_read_the_way_models_write_them() {
        let a: Args = parse(json!({
            "widget": "Часы", "monitor": 2, "size": "l", "place": "window"
        }))
        .unwrap();
        assert_eq!(a.monitor().as_deref(), Some("2"));
        assert!(a.moves());
        assert_eq!(a.patch().size, Some(Size::L));
        let plain: Args = parse(json!({"title": "x", "monitor": null})).unwrap();
        assert!(!plain.moves());
        let far: Args = parse(json!({"position": "top-right; monitor 2"})).unwrap();
        assert_eq!(far.spot().as_deref(), Some("top-right"));
        assert_eq!(far.monitor().as_deref(), Some("2"));
    }

    #[test]
    fn only_deleting_is_asked_about() {
        assert_eq!(manage_risk(&json!({"action": "delete"})), Risk::Moderate);
        assert_eq!(manage_risk(&json!({"action": "hide"})), Risk::Low);
    }
}
