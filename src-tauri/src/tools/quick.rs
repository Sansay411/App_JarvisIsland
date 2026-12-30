//! Tools behind the instant commands of `agent::desktop`: scroll and click
//! without a screenshot, a screenshot to the clipboard, pointing at a named
//! control, and numbered badges over the controls of the active window.
//! Numbered and pointed targets come from UI Automation and are checked again
//! right before the click; a number is never guessed.

use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};

use super::screen::{screen_allowed, sensitive_text};
use super::{control, handler, low, object, parse, str_arg, Risk, Tool, ToolCtx, ToolOutput};
use crate::clips::image::{rgba_to_dib24, rgba_to_png, Rgba};
use crate::error::{AppError, AppResult};
use crate::platform::display::Rect;
use crate::platform::{self, capture, clipboard, input, uia, winmgr};

/// «Ещё» repeats the last scroll for this long.
const AGAIN: Duration = Duration::from_secs(15);
/// Badges stay this long; a number is good for one click.
const BADGE_LIFE: Duration = Duration::from_secs(20);
const BADGE_LIMIT: usize = 48;

static SCROLLED: Mutex<Option<(Instant, i32, i32)>> = Mutex::new(None);
static BADGES: Mutex<Option<Badges>> = Mutex::new(None);

#[derive(Clone)]
struct Badges {
    at: Instant,
    hwnd: i64,
    snapshot_id: u64,
    items: Vec<Badge>,
}

#[derive(Debug, Clone, PartialEq)]
struct Badge {
    n: u8,
    element: usize,
    name: String,
    rect: Rect,
}

/// The scroll «ещё» would repeat.
pub fn recent_scroll() -> Option<(i32, i32)> {
    SCROLLED
        .lock()
        .filter(|(at, _, _)| at.elapsed() < AGAIN)
        .map(|(_, down, right)| (down, right))
}

pub fn numbers_shown() -> bool {
    BADGES
        .lock()
        .as_ref()
        .is_some_and(|b| b.at.elapsed() < BADGE_LIFE)
}

/// The name under badge `n`, for the confirmation card and the risk check.
pub fn badge_name(n: u64) -> Option<String> {
    BADGES
        .lock()
        .as_ref()?
        .items
        .iter()
        .find(|b| u64::from(b.n) == n)
        .map(|b| b.name.clone())
}

fn active_window() -> AppResult<winmgr::WindowInfo> {
    winmgr::foreground_window().ok_or_else(|| AppError::not_found("Нет активного окна"))
}

fn inside(rect: Rect, x: i32, y: i32) -> bool {
    x >= rect.x && y >= rect.y && x < rect.x + rect.width && y < rect.y + rect.height
}

fn center(rect: Rect) -> (i32, i32) {
    (rect.x + rect.width / 2, rect.y + rect.height / 2)
}

/// An instant command is about the user's app. When Jarvis itself is in front
/// (the words were typed into its chat), the window used before it comes back
/// first, so keys and clicks do not land in Jarvis.
pub fn leave_jarvis(history: &winmgr::ForegroundHistory, tool: &str, args: &str) {
    let acts_on_the_front_window = matches!(
        tool,
        "input_key"
            | "input_type"
            | "input_sequence"
            | "desktop_scroll"
            | "desktop_click"
            | "desktop_point"
            | "screen_copy"
            | "screen_numbers"
            | "window_action"
            | "recipe_run"
    );
    // «Следующее окно» already leaves Jarvis by itself.
    if !acts_on_the_front_window || args.contains("previous") {
        return;
    }
    let own = std::process::id();
    if winmgr::foreground_window().is_none_or(|w| w.pid != own) {
        return;
    }
    let user = history
        .recent()
        .into_iter()
        .find(|e| winmgr::describe(winmgr::to_hwnd(e.hwnd)).is_some_and(|w| w.pid != own));
    if let Some(window) = user {
        if winmgr::focus(window.hwnd).is_ok() {
            std::thread::sleep(Duration::from_millis(80));
        }
    }
}

// ---------- scroll, click, screenshot ----------

#[derive(Deserialize)]
struct ScrollArgs {
    #[serde(default)]
    down: i32,
    #[serde(default)]
    right: i32,
    to: Option<String>,
}

fn scroll_words(down: i32, right: i32, to: Option<&str>) -> &'static str {
    match to {
        Some("top") => "В самый верх",
        Some("bottom") => "В самый низ",
        _ if down > 0 => "Прокрутил вниз",
        _ if down < 0 => "Прокрутил вверх",
        _ if right > 0 => "Прокрутил вправо",
        _ => "Прокрутил влево",
    }
}

async fn desktop_scroll(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: ScrollArgs = parse(args)?;
    let (down, right) = (a.down.clamp(-30, 30), a.right.clamp(-30, 30));
    let to = a.to;
    if to.is_none() && down == 0 && right == 0 {
        return Err(AppError::invalid("Нужны down, right или to"));
    }
    control::begin(&ctx, None)?;
    let island = ctx.state().island.clone();
    island.suppress_pointer(true);
    let edge = to.clone();
    let res = platform::blocking(move || {
        let window = active_window()?;
        match edge.as_deref() {
            Some("top") => input::key_chord("ctrl+home"),
            Some("bottom") => input::key_chord("ctrl+end"),
            Some(other) => Err(AppError::invalid(format!("Неизвестный край: {other}"))),
            None => {
                let frame = capture::window_frame(winmgr::to_hwnd(window.hwnd))?;
                // The pane under the mouse, when it rests over that window.
                let (x, y) = input::cursor_pos()
                    .ok()
                    .filter(|&(x, y)| inside(frame, x, y))
                    .unwrap_or_else(|| center(frame));
                input::scroll_preserving_cursor(x, y, down, right)
            }
        }
    })
    .await;
    island.suppress_pointer(false);
    res?;
    if to.is_none() {
        *SCROLLED.lock() = Some((Instant::now(), down, right));
    }
    Ok(ToolOutput::ok(
        scroll_words(down, right, to.as_deref()),
        json!({ "down": down, "right": right, "to": to }),
    ))
}

#[derive(Deserialize)]
struct ClickArgs {
    button: Option<input::Button>,
    count: Option<u32>,
}

async fn desktop_click(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: ClickArgs = parse(args)?;
    let button = a.button.unwrap_or(input::Button::Left);
    let count = a.count.unwrap_or(1).clamp(1, 2);
    control::begin(&ctx, None)?;
    platform::blocking(move || {
        let (x, y) = input::cursor_pos()?;
        if winmgr::window_at_point(x, y).is_some_and(|w| w.pid == std::process::id()) {
            return Err(AppError::invalid(
                "Курсор над Jarvis: наведите его туда, куда кликнуть",
            ));
        }
        input::click(x, y, button, count)
    })
    .await?;
    let done = match (button, count) {
        (input::Button::Right, _) => "Правый клик",
        (_, 2) => "Двойной клик",
        _ => "Кликнул",
    };
    Ok(ToolOutput::ok(done, json!({ "count": count })))
}

async fn screen_copy(ctx: ToolCtx, _: Value) -> AppResult<ToolOutput> {
    screen_allowed(&ctx)?;
    let island = ctx.state().island.hwnd();
    let title = platform::blocking(move || {
        let window = active_window()?;
        let frame = capture::window_frame(winmgr::to_hwnd(window.hwnd))?;
        let shot = capture::capture_rect(frame, Some(island))?;
        let image = Rgba {
            width: shot.width,
            height: shot.height,
            pixels: shot.pixels,
        };
        let png =
            rgba_to_png(&image).ok_or_else(|| AppError::internal("Не удалось сжать снимок"))?;
        clipboard::write_image(&png, &rgba_to_dib24(&image))?;
        Ok(window.title)
    })
    .await?;
    Ok(ToolOutput::ok(
        "Скриншот окна в буфере обмена",
        json!({ "window": title }),
    ))
}

// ---------- pointing at a named control ----------

const CLICKABLE: &[&str] = &[
    "button",
    "checkbox",
    "combobox",
    "edit",
    "link",
    "listitem",
    "menuitem",
    "radio",
    "slider",
    "spinner",
    "tabitem",
    "treeitem",
    "splitbutton",
    "dataitem",
];

fn plain(s: &str) -> String {
    s.trim().to_lowercase().replace('ё', "е")
}

/// The one control `query` names: an exact name wins over a partial one, and
/// two equally good controls are no answer.
fn only_match<'a>(elements: &'a [uia::ElementInfo], query: &str) -> Option<&'a uia::ElementInfo> {
    let query = plain(query);
    let clickable = || {
        elements
            .iter()
            .filter(|e| CLICKABLE.contains(&e.role) && !e.name.is_empty())
    };
    let mut exact = clickable().filter(|e| plain(&e.name) == query);
    if let Some(first) = exact.next() {
        return exact.next().is_none().then_some(first);
    }
    let mut partial = clickable().filter(|e| plain(&e.name).contains(&query));
    let first = partial.next()?;
    partial.next().is_none().then_some(first)
}

async fn desktop_point(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    screen_allowed(&ctx)?;
    let name = str_arg(&args, "name").to_string();
    if name.trim().is_empty() {
        return Err(AppError::invalid("Нужно name"));
    }
    let app = ctx.app.clone();
    let shown = platform::blocking(move || {
        let window = active_window()?;
        let snapshot = uia::snapshot(winmgr::to_hwnd(window.hwnd), 600)?;
        let found = only_match(&snapshot.elements, &name)
            .ok_or_else(|| AppError::not_found(format!("Не нашёл одну такую кнопку: «{name}»")))?;
        let ring = json!({
            "kind": "ring",
            "x": found.rect.x, "y": found.rect.y,
            "w": found.rect.width, "h": found.rect.height,
            "label": found.name, "seconds": 8,
        });
        crate::overlay::draw(&app, vec![ring], true)?;
        Ok(found.name.clone())
    })
    .await?;
    Ok(ToolOutput::ok(
        format!("Вот «{shown}»"),
        json!({ "name": shown }),
    ))
}

// ---------- numbered badges ----------

/// Badges in reading order, over named controls that sit inside the window
/// and do not cover each other's numbers.
fn lay_out(elements: &[uia::ElementInfo], frame: Rect) -> Vec<Badge> {
    let mut found: Vec<&uia::ElementInfo> = elements
        .iter()
        .filter(|e| {
            let (x, y) = center(e.rect);
            CLICKABLE.contains(&e.role)
                && e.enabled
                && (!e.name.is_empty() || matches!(e.role, "edit" | "combobox"))
                && e.rect.width >= 8
                && e.rect.height >= 8
                && i64::from(e.rect.width) * i64::from(e.rect.height) * 3
                    < i64::from(frame.width) * i64::from(frame.height)
                && inside(frame, x, y)
        })
        .collect();
    found.sort_by_key(|e| (e.rect.y / 24, e.rect.x));
    let mut badges: Vec<Badge> = Vec::new();
    for e in found {
        if badges.len() == BADGE_LIMIT {
            break;
        }
        let covered = badges
            .iter()
            .any(|b| (b.rect.x - e.rect.x).abs() < 28 && (b.rect.y - e.rect.y).abs() < 20);
        if !covered {
            badges.push(Badge {
                n: badges.len() as u8 + 1,
                element: e.id,
                name: e.name.clone(),
                rect: e.rect,
            });
        }
    }
    badges
}

fn show_numbers(app: &tauri::AppHandle) -> AppResult<usize> {
    let window = active_window()?;
    let frame = capture::window_frame(winmgr::to_hwnd(window.hwnd))?;
    let snapshot = uia::snapshot(winmgr::to_hwnd(window.hwnd), 600)?;
    let items = lay_out(&snapshot.elements, frame);
    if items.is_empty() {
        return Err(AppError::not_found(
            "В этом окне не видно кнопок, которые можно пронумеровать",
        ));
    }
    let marks = items
        .iter()
        .map(|b| {
            json!({
                "kind": "number",
                "id": format!("number-{}", b.n),
                "n": b.n,
                "x": b.rect.x, "y": b.rect.y, "w": b.rect.width, "h": b.rect.height,
                "seconds": BADGE_LIFE.as_secs(),
            })
        })
        .collect();
    crate::overlay::draw(app, marks, true)?;
    let count = items.len();
    *BADGES.lock() = Some(Badges {
        at: Instant::now(),
        hwnd: window.hwnd,
        snapshot_id: snapshot.snapshot_id,
        items,
    });
    Ok(count)
}

fn click_number(app: &tauri::AppHandle, n: u64) -> AppResult<String> {
    // Taken, not read: one list answers one click.
    let badges = BADGES
        .lock()
        .take()
        .filter(|b| b.at.elapsed() < BADGE_LIFE)
        .ok_or_else(|| AppError::invalid("Номера уже погасли, покажите их снова"))?;
    crate::overlay::clear(app)?;
    let badge = badges
        .items
        .iter()
        .find(|b| u64::from(b.n) == n)
        .ok_or_else(|| AppError::not_found(format!("Номера {n} нет на экране")))?;
    if active_window()?.hwnd != badges.hwnd {
        return Err(AppError::invalid("Окно сменилось, покажите номера ещё раз"));
    }
    // Where the control is now, not where the badge was drawn.
    let now = uia::element_rect(badges.snapshot_id, badge.element)?;
    let (x, y) = center(now.rect);
    input::click_preserving_cursor(x, y, input::Button::Left, 1)?;
    Ok(badge.name.clone())
}

async fn screen_numbers(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let action = str_arg(&args, "action").to_string();
    let n = args.get("number").and_then(Value::as_u64).unwrap_or(0);
    let app = ctx.app.clone();
    match action.as_str() {
        "show" => {
            screen_allowed(&ctx)?;
            let count = platform::blocking(move || show_numbers(&app)).await?;
            Ok(ToolOutput::ok(
                format!("Пронумеровал: {count}. Назовите номер"),
                json!({ "count": count }),
            ))
        }
        "hide" => {
            *BADGES.lock() = None;
            platform::blocking(move || crate::overlay::clear(&app)).await?;
            Ok(ToolOutput::ok("Убрал номера", json!({})))
        }
        "click" => {
            control::begin(&ctx, None)?;
            let name = platform::blocking(move || click_number(&app, n)).await?;
            let done = if name.is_empty() {
                format!("Нажал номер {n}")
            } else {
                format!("Нажал «{name}»")
            };
            Ok(ToolOutput::ok(done, json!({ "number": n, "name": name })))
        }
        other => Err(AppError::invalid(format!("Неизвестное действие: {other}"))),
    }
}

fn numbers_risk(a: &Value) -> Risk {
    let clicked = a
        .get("number")
        .and_then(Value::as_u64)
        .filter(|_| str_arg(a, "action") == "click")
        .and_then(badge_name);
    match clicked {
        Some(name) if sensitive_text(&name) => Risk::High,
        _ => Risk::Low,
    }
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "desktop_scroll",
            description: "Scroll the active window without a screenshot: down>0 scrolls down, right>0 right, or to=top|bottom.",
            schema: object(
                json!({
                    "down": { "type": "integer" },
                    "right": { "type": "integer" },
                    "to": { "type": "string", "enum": ["top", "bottom"] }
                }),
                &[],
            ),
            risk: low,
            title: |a| {
                scroll_words(
                    a.get("down").and_then(Value::as_i64).unwrap_or(0) as i32,
                    a.get("right").and_then(Value::as_i64).unwrap_or(0) as i32,
                    a.get("to").and_then(Value::as_str),
                )
                .into()
            },
            timeout: Duration::from_secs(10),
            parallel_safe: false,
            handler: handler(desktop_scroll),
        },
        Tool {
            name: "desktop_click",
            description: "Click where the user's mouse cursor is.",
            schema: object(
                json!({
                    "button": { "type": "string", "enum": ["left", "right", "middle"] },
                    "count": { "type": "integer", "minimum": 1, "maximum": 2 }
                }),
                &[],
            ),
            risk: low,
            title: |_| "Клик под курсором".into(),
            timeout: Duration::from_secs(10),
            parallel_safe: false,
            handler: handler(desktop_click),
        },
        Tool {
            name: "screen_copy",
            description: "Put a screenshot of the active window on the clipboard for the user. You do not see it.",
            schema: object(json!({}), &[]),
            risk: low,
            title: |_| "Скриншот в буфер".into(),
            timeout: Duration::from_secs(15),
            parallel_safe: false,
            handler: handler(screen_copy),
        },
        Tool {
            name: "desktop_point",
            description: "Ring the one control of the active window with this name.",
            schema: object(json!({ "name": { "type": "string" } }), &["name"]),
            risk: low,
            title: |a| format!("Показать «{}»", str_arg(a, "name")),
            timeout: Duration::from_secs(15),
            parallel_safe: false,
            handler: handler(desktop_point),
        },
        Tool {
            name: "screen_numbers",
            description: "Numbered badges over the controls of the active window: show, hide, or click one number the user said.",
            schema: object(
                json!({
                    "action": { "type": "string", "enum": ["show", "hide", "click"] },
                    "number": { "type": "integer", "minimum": 1, "maximum": 48 }
                }),
                &["action"],
            ),
            risk: numbers_risk,
            title: |a| match str_arg(a, "action") {
                "click" => {
                    let n = a.get("number").and_then(Value::as_u64).unwrap_or(0);
                    match badge_name(n).filter(|s| !s.is_empty()) {
                        Some(name) => format!("Нажать «{name}»"),
                        None => format!("Нажать номер {n}"),
                    }
                }
                "hide" => "Убрать номера".into(),
                _ => "Пронумеровать кнопки".into(),
            },
            timeout: Duration::from_secs(20),
            parallel_safe: false,
            handler: handler(screen_numbers),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(id: usize, role: &'static str, name: &str, rect: Rect) -> uia::ElementInfo {
        uia::ElementInfo {
            id,
            role,
            name: name.into(),
            value: None,
            rect,
            enabled: true,
            focused: false,
            actions: Vec::new(),
        }
    }

    fn at(x: i32, y: i32) -> Rect {
        Rect {
            x,
            y,
            width: 80,
            height: 24,
        }
    }

    const WINDOW: Rect = Rect {
        x: 0,
        y: 0,
        width: 1000,
        height: 800,
    };

    #[test]
    fn badges_follow_reading_order_and_skip_what_cannot_be_picked() {
        let elements = vec![
            element(0, "button", "Второй ряд", at(10, 100)),
            element(1, "button", "Справа", at(200, 12)),
            element(2, "button", "Слева", at(10, 10)),
            element(3, "text", "Подпись", at(10, 200)),
            element(4, "button", "", at(10, 300)),
            element(5, "button", "Поверх первой", at(12, 14)),
            element(6, "button", "За окном", at(2000, 10)),
            element(
                7,
                "listitem",
                "Весь список",
                Rect {
                    x: 0,
                    y: 0,
                    width: 1000,
                    height: 700,
                },
            ),
        ];
        let badges = lay_out(&elements, WINDOW);
        let names: Vec<(u8, &str)> = badges.iter().map(|b| (b.n, b.name.as_str())).collect();
        assert_eq!(names, [(1, "Слева"), (2, "Справа"), (3, "Второй ряд")]);
    }

    #[test]
    fn no_more_than_48_badges() {
        let elements: Vec<_> = (0..60)
            .map(|i| {
                element(
                    i,
                    "link",
                    "x",
                    at((i as i32 % 10) * 90, (i as i32 / 10) * 40),
                )
            })
            .collect();
        assert_eq!(lay_out(&elements, WINDOW).len(), BADGE_LIMIT);
    }

    #[test]
    fn pointing_needs_exactly_one_control() {
        let elements = vec![
            element(0, "button", "Отправить", at(10, 10)),
            element(1, "button", "Отправить всем", at(10, 50)),
            element(2, "link", "Скачать отчёт", at(10, 90)),
            element(3, "link", "Подробнее", at(10, 130)),
            element(4, "link", "Подробнее", at(10, 170)),
        ];
        let id = |q: &str| only_match(&elements, q).map(|e| e.id);
        assert_eq!(id("отправить"), Some(0));
        assert_eq!(id("скачать отчет"), Some(2));
        assert_eq!(id("скачать"), Some(2));
        assert_eq!(id("подробнее"), None);
        assert_eq!(id("отмена"), None);
    }
}
