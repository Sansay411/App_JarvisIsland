//! On-screen overlay tools: `screen_point`, `screen_mark` (the companion
//! draws around things), `screen_clear`, and step-by-step
//! interactive teaching (`guide_step`).
//!
//! Targets can be resolved either by Windows UI Automation (preferred: exact
//! physical bounds of a control in the foreground window) or by coordinates in
//! the space of the last screenshot / physical screen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};
use tauri::Manager;

use super::screen;
use super::{handler, low, object, parse, str_arg, Tool, ToolCtx, ToolOutput};
use crate::error::{AppError, AppResult};
use crate::overlay;
use crate::platform::display::{self, Rect};
use crate::platform::{self, uia, winmgr};
use crate::screen_text::{self, Hit, Line};

const DEFAULT_POINT_SECONDS: f64 = 8.0;
const DEFAULT_GUIDE_TIMEOUT_SECS: u64 = 120;
/// Upper bound for `timeout_seconds`; the tool timeout leaves room above it.
const MAX_GUIDE_TIMEOUT_SECS: u64 = 150;
const DEFAULT_CLICK_MARGIN_CSS: f64 = 12.0;

#[derive(Deserialize, Clone, Default)]
struct ElementTarget {
    name: Option<String>,
    control_type: Option<String>,
    automation_id: Option<String>,
    snapshot_id: Option<u64>,
    element_id: Option<usize>,
    window: Option<String>,
}

impl ElementTarget {
    fn is_present(&self) -> bool {
        self.snapshot_id.is_some()
            || self.element_id.is_some()
            || self.name.as_deref().is_some_and(|s| !s.trim().is_empty())
            || self
                .control_type
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
            || self
                .automation_id
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }
}

#[derive(Deserialize)]
struct PointArgs {
    element: Option<ElementTarget>,
    x: Option<f64>,
    y: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
    #[serde(default = "default_space")]
    space: String,
    capture_id: Option<u64>,
    label: Option<String>,
    caption: Option<String>,
    #[serde(default = "default_true")]
    arrow: bool,
    tone: Option<String>,
    seconds: Option<f64>,
    #[serde(default = "default_true")]
    replace: bool,
}

#[derive(Deserialize, Clone)]
struct MarkTarget {
    /// Words visible on screen: found by OCR, the most exact target.
    text: Option<String>,
    element: Option<ElementTarget>,
    x: Option<f64>,
    y: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
    shape: Option<String>,
    label: Option<String>,
    tone: Option<String>,
    /// The picture this mark's coordinates belong to (a close-up), when it
    /// differs from the call's own `capture_id`.
    capture_id: Option<u64>,
}

#[derive(Deserialize)]
struct MarkArgs {
    #[serde(default)]
    marks: Vec<MarkTarget>,
    say: Option<String>,
    #[serde(default = "default_space")]
    space: String,
    capture_id: Option<u64>,
    seconds: Option<f64>,
    #[serde(default = "default_true")]
    replace: bool,
}

#[derive(Deserialize)]
struct GuideStepArgs {
    text: String,
    step: Option<u32>,
    total: Option<u32>,
    element: Option<ElementTarget>,
    x: Option<f64>,
    y: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
    #[serde(default = "default_space")]
    space: String,
    capture_id: Option<u64>,
    label: Option<String>,
    #[serde(default = "default_wait")]
    wait: String,
    #[serde(default)]
    done: bool,
    margin: Option<f64>,
    timeout_seconds: Option<u64>,
}

fn default_space() -> String {
    "image".into()
}
fn default_true() -> bool {
    true
}
fn default_wait() -> String {
    "click".into()
}

#[derive(Debug, Clone)]
struct ResolvedTarget {
    rect: Rect,
    source: &'static str,
    element_name: Option<String>,
    role: Option<&'static str>,
}

/// Build a comfortable ring rectangle around a single screen point `(cx, cy)`.
pub fn point_to_ring_rect(cx: i32, cy: i32, scale: f64) -> Rect {
    let s = if scale > 0.0 && scale.is_finite() {
        scale
    } else {
        1.0
    };
    let size = (48.0 * s).round() as i32;
    Rect {
        x: cx - size / 2,
        y: cy - size / 2,
        width: size,
        height: size,
    }
}

/// True when physical cursor position `(px, py)` falls inside `rect` expanded by `margin`.
pub fn point_in_target_rect(rect: Rect, px: i32, py: i32, margin: i32) -> bool {
    if rect.width <= 0 || rect.height <= 0 {
        return false;
    }
    let m = margin.max(0);
    px >= rect.x - m
        && px <= rect.x + rect.width + m
        && py >= rect.y - m
        && py <= rect.y + rect.height + m
}

/// Edge-triggered user input event observed while waiting for a guided click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitInputEvent {
    None,
    ClickedInside,
    ClickedOutside,
    EscPressed,
}

/// Pure edge-detector for left mouse click and Escape key during `guide_step`.
/// Ignores buttons already held down when the step begins.
#[derive(Debug, Clone, Copy)]
pub struct ClickWaitState {
    was_lbutton_down: bool,
    was_esc_down: bool,
}

impl ClickWaitState {
    pub fn new(lbutton_down: bool, esc_down: bool) -> Self {
        ClickWaitState {
            was_lbutton_down: lbutton_down,
            was_esc_down: esc_down,
        }
    }

    pub fn poll(
        &mut self,
        rect: Rect,
        margin: i32,
        px: i32,
        py: i32,
        lbutton_down: bool,
        esc_down: bool,
    ) -> WaitInputEvent {
        let esc_edge = esc_down && !self.was_esc_down;
        let click_edge = lbutton_down && !self.was_lbutton_down;
        self.was_esc_down = esc_down;
        self.was_lbutton_down = lbutton_down;

        if esc_edge {
            return WaitInputEvent::EscPressed;
        }
        if click_edge {
            if point_in_target_rect(rect, px, py, margin) {
                return WaitInputEvent::ClickedInside;
            }
            return WaitInputEvent::ClickedOutside;
        }
        WaitInputEvent::None
    }
}

fn target_window_hwnd(
    window_query: Option<&str>,
    island_hwnd: i64,
    history: &winmgr::ForegroundHistory,
) -> Option<i64> {
    if let Some(q) = window_query.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(w) = winmgr::find_windows(q).into_iter().next() {
            return Some(w.hwnd);
        }
    }
    #[cfg(windows)]
    let own_pid = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    #[cfg(not(windows))]
    let own_pid = std::process::id();

    if let Some(fg) = winmgr::foreground_window() {
        if fg.hwnd != island_hwnd && fg.pid != own_pid {
            return Some(fg.hwnd);
        }
    }
    history
        .recent()
        .into_iter()
        .find(|e| e.hwnd != island_hwnd)
        .map(|e| e.hwnd)
        .or_else(|| winmgr::list_windows().into_iter().next().map(|w| w.hwnd))
}

/// Coordinates the model gave, on the screen.
#[derive(Debug, Clone, Copy)]
struct Aim {
    rect: Rect,
    /// A box, not a bare point.
    sized: bool,
    /// Read off a close-up (or given in screen pixels): good to a few pixels.
    exact: bool,
}

impl Aim {
    fn center(&self) -> (i32, i32) {
        (
            self.rect.x + self.rect.width / 2,
            self.rect.y + self.rect.height / 2,
        )
    }
}

fn scale_at(x: i32, y: i32) -> f64 {
    display::monitor_for_point(x, y)
        .map(|m| m.scale)
        .unwrap_or(1.0)
}

/// `None` without coordinates; an error when their screenshot is too old.
fn aim(
    x: Option<f64>,
    y: Option<f64>,
    w: Option<f64>,
    h: Option<f64>,
    space: &str,
    capture_id: Option<u64>,
) -> AppResult<Option<Aim>> {
    let (Some(x), Some(y)) = (x, y) else {
        return Ok(None);
    };
    let exact = space == "screen" || screen::capture_mapping(capture_id)?.is_close();
    let (rect, sized) = match (w, h) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => {
            (screen::to_screen_rect(x, y, w, h, space, capture_id)?, true)
        }
        _ => {
            let (sx, sy) = screen::to_screen_point(x, y, space, capture_id)?;
            (point_to_ring_rect(sx, sy, scale_at(sx, sy)), false)
        }
    };
    Ok(Some(Aim { rect, sized, exact }))
}

/// Where a target turned out to be.
enum Located {
    Sure(ResolvedTarget),
    /// Only a guess, and nothing on the screen confirms it. A mark drawn
    /// there lands beside the thing more often than on it, so it isn't drawn:
    /// the model looks at a close-up first.
    Unsure(Rect),
    Missing,
}

/// Finds targets for one call: by the words on the screen, by the name of a
/// control, or by checking the model's guess. Blocking; each part of the
/// screen is read once.
struct Finder {
    island: i64,
    history: Arc<winmgr::ForegroundHistory>,
    hwnd: Option<i64>,
    window: Option<Rect>,
    reads: Vec<(Rect, u32, Vec<Line>)>,
}

/// A phrase read letter for letter; below it a better source is tried first.
const SURE_TEXT: f64 = 0.95;

impl Finder {
    fn new(ctx: &ToolCtx) -> Self {
        Finder {
            island: ctx.state().island.hwnd() as i64,
            history: ctx.state().history.clone(),
            hwnd: None,
            window: None,
            reads: Vec::new(),
        }
    }

    /// The app window the user works in: things are looked for there first.
    fn open(&mut self) {
        self.hwnd = target_window_hwnd(None, self.island, &self.history);
        self.window = self
            .hwnd
            .and_then(|h| crate::platform::capture::window_frame(winmgr::to_hwnd(h)).ok());
    }

    fn monitor(&self) -> Option<Rect> {
        self.window
            .and_then(|w| display::monitor_for_point(w.x + w.width / 2, w.y + w.height / 2))
            .or_else(display::primary_monitor)
            .map(|m| m.bounds)
    }

    fn read(&mut self, region: Rect, upscale: u32) -> &[Line] {
        let known = self
            .reads
            .iter()
            .position(|(r, u, _)| *r == region && *u == upscale);
        let i = known.unwrap_or_else(|| {
            let lines =
                screen_text::read(region, &[self.island as isize], upscale).unwrap_or_default();
            self.reads.push((region, upscale, lines));
            self.reads.len() - 1
        });
        &self.reads[i].2
    }

    /// The words as they are written, or the name of a control: models often
    /// pass an accessible name («Отправить сообщение») that is on no button.
    fn by_text(&mut self, text: &str, near: Option<(i32, i32)>) -> Option<ResolvedTarget> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let written = |h: Hit| ResolvedTarget {
            rect: h.rect,
            source: "text",
            element_name: Some(text.to_string()),
            role: None,
        };
        let home = self.window.or_else(|| self.monitor());
        let mut best: Option<Hit> = None;
        if let Some(region) = home {
            best = screen_text::find_near(self.read(region, 1), text, near);
            if let Some(h) = best.take_if(|h| h.score >= SURE_TEXT) {
                return Some(written(h));
            }
        }
        if let Some(t) = self.hwnd.and_then(|h| named_control(h, text)) {
            return Some(t);
        }
        if let Some(region) = home {
            // Small text is read again at twice the size.
            let sharp = screen_text::find_near(self.read(region, 2), text, near);
            best = match (best, sharp) {
                (Some(a), Some(b)) => Some(if b.score > a.score { b } else { a }),
                (a, b) => a.or(b),
            };
            if let Some(h) = best {
                return Some(written(h));
            }
        }
        // Outside that window: the taskbar, then the rest of the screen.
        if let Some(t) = uia::taskbar().and_then(|h| named_control(h, text)) {
            return Some(t);
        }
        let all = self.monitor().filter(|m| Some(*m) != home)?;
        for upscale in [1, 2] {
            if let Some(h) = screen_text::find_near(self.read(all, upscale), text, near) {
                return Some(written(h));
            }
        }
        None
    }

    fn by_element(
        &mut self,
        el: &ElementTarget,
        near: Option<(i32, i32)>,
    ) -> AppResult<ResolvedTarget> {
        if let (Some(sid), Some(eid)) = (el.snapshot_id, el.element_id) {
            return uia::element_rect(sid, eid).map(control);
        }
        let hwnd = match el
            .window
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty())
        {
            Some(q) => target_window_hwnd(Some(q), self.island, &self.history),
            None => self.hwnd,
        }
        .ok_or_else(|| AppError::not_found("Не найдено целевое окно для поиска элемента"))?;
        let q = uia::ElementQuery {
            name: el.name.clone(),
            control_type: el.control_type.clone(),
            automation_id: el.automation_id.clone(),
        };
        let missing = match uia::find_element(winmgr::to_hwnd(hwnd), &q) {
            Ok(m) => return Ok(control(m)),
            Err(e) => e,
        };
        // Many apps draw their own controls and list none of them.
        el.name
            .as_deref()
            .and_then(|n| self.by_text(n, near))
            .ok_or(missing)
    }

    /// The model's coordinates, pulled onto the control or text there.
    fn by_aim(&mut self, aim: Aim) -> Located {
        let g = aim.rect;
        let (cx, cy) = aim.center();
        let elements = uia::rects_around(&probe_points(g, aim.sized, scale_at(cx, cy)));
        let around = Rect {
            x: g.x - 80,
            y: g.y - 60,
            width: g.width + 160,
            height: g.height + 120,
        };
        let snapped = screen_text::snap(g, aim.sized, &elements, self.read(around, 2));
        let (rect, source) = match snapped {
            Some(r) => (r, "snapped"),
            None if aim.exact => (g, "coords"),
            None => return Located::Unsure(g),
        };
        Located::Sure(ResolvedTarget {
            rect,
            source,
            element_name: None,
            role: None,
        })
    }

    fn locate(
        &mut self,
        text: Option<&str>,
        element: Option<&ElementTarget>,
        aim: Option<Aim>,
    ) -> AppResult<Located> {
        let near = aim.map(|a| a.center());
        if let Some(t) = text.and_then(|t| self.by_text(t, near)) {
            return Ok(Located::Sure(t));
        }
        if let Some(el) = element.filter(|e| e.is_present()) {
            match self.by_element(el, near) {
                Ok(t) => return Ok(Located::Sure(t)),
                Err(e) if aim.is_none() && text.is_none() => return Err(e),
                Err(_) => {}
            }
        }
        Ok(match aim {
            Some(a) => self.by_aim(a),
            None => Located::Missing,
        })
    }
}

fn control(m: uia::ElementMatch) -> ResolvedTarget {
    ResolvedTarget {
        rect: m.rect,
        source: "uia",
        element_name: (!m.name.is_empty()).then_some(m.name),
        role: Some(m.role),
    }
}

/// A control of the window called exactly that (or, for a longer name,
/// starting with it: «Отправить» for «Отправить сообщение (Enter)»).
fn named_control(hwnd: i64, name: &str) -> Option<ResolvedTarget> {
    let q = uia::ElementQuery {
        name: Some(name.to_string()),
        ..Default::default()
    };
    let m = uia::find_element(winmgr::to_hwnd(hwnd), &q).ok()?;
    same_name(&m.name, name).then(|| control(m))
}

fn same_name(control: &str, asked: &str) -> bool {
    let (c, a) = (screen_text::norm(control), screen_text::norm(asked));
    c == a || (a.chars().count() >= 5 && c.starts_with(&a) && c.len() <= a.len() * 4)
}

/// Where to ask UI Automation what is there: a 5×5 grid over the guess and a
/// little around it.
fn probe_points(g: Rect, sized: bool, scale: f64) -> Vec<(i32, i32)> {
    let (cx, cy) = (g.x + g.width / 2, g.y + g.height / 2);
    let reach = |own: i32| {
        if sized {
            (own as f64 * 0.6).max(12.0 * scale)
        } else {
            28.0 * scale
        }
    };
    let (rx, ry) = (reach(g.width), reach(g.height));
    // The centre first: usually that is the answer.
    let steps = [0.0, -0.5, 0.5, -1.0, 1.0];
    steps
        .iter()
        .flat_map(|fy| {
            steps
                .iter()
                .map(move |fx| (cx + (rx * fx).round() as i32, cy + (ry * fy).round() as i32))
        })
        .collect()
}

/// At most this many close-ups in one answer: each costs a picture.
const MAX_CLOSEUPS: usize = 2;

/// Pictures of the places the model guessed at, to aim again by.
async fn closeups(
    ctx: &ToolCtx,
    unsure: &[(String, Rect)],
) -> AppResult<(Vec<Value>, Vec<String>)> {
    let mut notes = Vec::new();
    let mut images = Vec::new();
    if screen::screen_allowed(ctx).is_err()
        || matches!(ctx.vision, Some(super::ToolVision::Unsupported))
    {
        return Ok((notes, images));
    }
    let island = ctx.state().island.hwnd();
    for (what, guess) in unsure.iter().take(MAX_CLOSEUPS) {
        let guess = *guess;
        let (url, map) = platform::blocking(move || screen::closeup(guess, island)).await?;
        notes.push(json!({
            "target": what,
            "capture_id": map.id,
            "image_width": map.image_width,
            "image_height": map.image_height,
        }));
        images.push(url);
    }
    Ok((notes, images))
}

const AIM_AGAIN: &str = "Not drawn yet: nothing at those coordinates confirms the target. The attached pictures (same order as `closeups`) show that place enlarged. Call the tool again now with x, y, w, h of the target INSIDE its picture, space=\"image\" and that capture_id. If it is not in the picture, take a new screen_capture; don't tell the user you have shown it.";

/// One target for `screen_point` and `guide_step`.
async fn locate_one(
    ctx: &ToolCtx,
    element: Option<ElementTarget>,
    aim: Option<Aim>,
) -> AppResult<Located> {
    let mut finder = Finder::new(ctx);
    platform::blocking(move || {
        finder.open();
        finder.locate(None, element.as_ref(), aim)
    })
    .await
}

/// The answer when a single target has to be aimed at again.
async fn aim_again(ctx: &ToolCtx, what: &str, guess: Rect) -> AppResult<ToolOutput> {
    let (notes, images) = closeups(ctx, &[(what.to_string(), guess)]).await?;
    if images.is_empty() {
        return Err(AppError::not_found(NO_TARGET));
    }
    let mut out = ToolOutput::ok(
        "Уточняю место на экране",
        json!({ "status": "aim_again", "closeups": notes, "note": AIM_AGAIN }),
    );
    out.images = images;
    Ok(out)
}

const NO_TARGET: &str =
    "Не нашёл это на экране: укажите element, видимый текст или точные координаты";

fn should_speak_guide(ctx: &ToolCtx) -> bool {
    let settings = ctx.state().store.settings();
    if settings.voice.auto_speak_replies {
        return true;
    }
    ctx.app
        .try_state::<Arc<crate::voice::VoiceManager>>()
        .is_some_and(|v| v.is_active())
}

#[cfg(windows)]
fn read_live_input() -> Option<(i32, i32, bool, bool)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return None;
    }
    let lbutton = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
    let esc = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } < 0;
    Some((pt.x, pt.y, lbutton, esc))
}

#[cfg(not(windows))]
fn read_live_input() -> Option<(i32, i32, bool, bool)> {
    None
}

enum WaitOutcome {
    Clicked(i32, i32),
    EscCancelled,
    UiCancelled,
    TurnCancelled,
    Timeout,
}

/// Stops the polling thread when the tool future is dropped (turn
/// cancelled, tool timeout), so it never outlives its call.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

async fn wait_for_click(
    ctx: &ToolCtx,
    rect: Rect,
    margin: i32,
    timeout: Duration,
) -> AppResult<WaitOutcome> {
    let app = ctx.app.clone();
    let cancel = ctx.cancel.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let _guard = StopOnDrop(stop.clone());
    platform::blocking(move || {
        let (init_l, init_esc) = read_live_input()
            .map(|(_, _, l, e)| (l, e))
            .unwrap_or((false, false));
        let mut detector = ClickWaitState::new(init_l, init_esc);
        let deadline = Instant::now() + timeout;

        loop {
            if cancel.is_cancelled() || stop.load(Ordering::SeqCst) {
                return Ok(WaitOutcome::TurnCancelled);
            }
            if overlay::is_guide_cancelled() {
                return Ok(WaitOutcome::UiCancelled);
            }
            if Instant::now() >= deadline {
                return Ok(WaitOutcome::Timeout);
            }
            if let Some((px, py, lbutton, esc)) = read_live_input() {
                match detector.poll(rect, margin, px, py, lbutton, esc) {
                    WaitInputEvent::EscPressed => return Ok(WaitOutcome::EscCancelled),
                    WaitInputEvent::ClickedInside => {
                        // Let the press finish (menus open on release) and the
                        // window settle before the agent looks at it again.
                        let release_by = Instant::now() + Duration::from_millis(2500);
                        while Instant::now() < release_by
                            && read_live_input().is_some_and(|(_, _, down, _)| down)
                            && !cancel.is_cancelled()
                        {
                            std::thread::sleep(Duration::from_millis(15));
                        }
                        std::thread::sleep(Duration::from_millis(250));
                        return Ok(WaitOutcome::Clicked(px, py));
                    }
                    // Clicks on the overlay's own controls (the caption's
                    // close button, a card) are not answers to the step.
                    WaitInputEvent::ClickedOutside if overlay::interactive_hit(px, py) => {}
                    WaitInputEvent::ClickedOutside => overlay::pulse(&app),
                    WaitInputEvent::None => {}
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    })
    .await
}

async fn screen_point(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: PointArgs = parse(args)?;
    let guess = aim(a.x, a.y, a.w, a.h, &a.space, a.capture_id)?;
    let target = match locate_one(&ctx, a.element, guess).await? {
        Located::Sure(t) => t,
        Located::Unsure(r) => return aim_again(&ctx, a.label.as_deref().unwrap_or(""), r).await,
        Located::Missing => return Err(AppError::invalid(NO_TARGET)),
    };
    let seconds = a.seconds.unwrap_or(DEFAULT_POINT_SECONDS).clamp(1.0, 60.0);
    let tone = a.tone.as_deref().unwrap_or("amber");
    let r = target.rect;

    let mut items = Vec::new();
    items.push(json!({
        "kind": "ring",
        "id": format!("point-ring-{}", uuid::Uuid::new_v4().simple()),
        "x": r.x,
        "y": r.y,
        "w": r.width,
        "h": r.height,
        "label": a.label,
        "tone": tone,
        "seconds": seconds,
    }));
    if a.arrow {
        items.push(json!({
            "kind": "arrow",
            "id": format!("point-arrow-{}", uuid::Uuid::new_v4().simple()),
            "to": { "x": r.x + r.width / 2, "y": r.y + r.height / 2 },
            "targetRect": { "x": r.x, "y": r.y, "w": r.width, "h": r.height },
            "tone": tone,
            "seconds": seconds,
        }));
    }
    if let Some(text) = a
        .caption
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        items.push(json!({
            "kind": "caption",
            "id": format!("point-caption-{}", uuid::Uuid::new_v4().simple()),
            "text": text,
            "targetRect": { "x": r.x, "y": r.y, "w": r.width, "h": r.height },
            "tone": tone,
            "seconds": seconds,
        }));
    }

    overlay::draw(&ctx.app, items, a.replace)?;
    let what = a
        .label
        .as_deref()
        .or(target.element_name.as_deref())
        .unwrap_or("область на экране");
    Ok(ToolOutput::ok(
        format!("Подсветил: {what}"),
        json!({
            "rect": r,
            "source": target.source,
            "element": target.element_name,
            "role": target.role,
            "seconds": seconds,
        }),
    ))
}

/// Milliseconds between the starts of two marks: the companion flies,
/// draws (≈0.5–1.4 s) and catches its breath before the next one.
const MARK_STEP_MS: u64 = 1700;
const MAX_MARKS: usize = 6;

fn mark_shape(s: Option<&str>) -> &'static str {
    match s.map(str::trim).unwrap_or("") {
        "underline" => "underline",
        "box" | "rect" | "square" => "box",
        "arrow" => "arrow",
        _ => "circle",
    }
}

/// The companion flies out of the island, draws a hand-made mark around
/// each target in turn and says `say` in a bubble.
async fn screen_mark(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: MarkArgs = parse(args)?;
    let say = a
        .say
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if a.marks.is_empty() && say.is_none() {
        return Err(AppError::invalid(
            "Нужна хотя бы одна цель в marks или текст say",
        ));
    }
    if a.marks.len() > MAX_MARKS {
        return Err(AppError::invalid(format!(
            "Не больше {MAX_MARKS} обводок за раз"
        )));
    }
    // Coordinates first: a screenshot that is too old stops the whole call.
    let mut jobs = Vec::new();
    for m in &a.marks {
        let guess = match aim(m.x, m.y, m.w, m.h, &a.space, m.capture_id.or(a.capture_id)) {
            Ok(g) => g,
            // Words and controls are found without a screenshot.
            Err(_) if m.text.is_some() || m.element.is_some() => None,
            Err(e) => return Err(e),
        };
        jobs.push((m.text.clone(), m.element.clone(), guess));
    }
    let mut finder = Finder::new(&ctx);
    let located = platform::blocking(move || {
        finder.open();
        Ok(jobs
            .into_iter()
            .map(|(text, element, guess)| finder.locate(text.as_deref(), element.as_ref(), guess))
            .collect::<Vec<_>>())
    })
    .await?;
    let mut items = Vec::new();
    let mut shown = Vec::new();
    let mut missed: Vec<String> = Vec::new();
    let mut unsure: Vec<(String, Rect)> = Vec::new();
    for (m, found) in a.marks.iter().zip(located) {
        let called = [
            m.label.as_deref(),
            m.text.as_deref(),
            m.element.as_ref().and_then(|e| e.name.as_deref()),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(str::to_string);
        let t = match found {
            Ok(Located::Sure(t)) => t,
            Ok(Located::Unsure(r)) => {
                unsure.push((called.unwrap_or_else(|| "цель".into()), r));
                continue;
            }
            Ok(Located::Missing) | Err(_) => {
                missed.push(called.unwrap_or_else(|| "цель".into()));
                continue;
            }
        };
        let r = t.rect;
        let what = called
            .or(t.element_name)
            .unwrap_or_else(|| "область".into());
        shown.push(json!({ "what": what, "rect": r, "source": t.source }));
        items.push(json!({
            "kind": "mark",
            "id": format!("mark-{}", uuid::Uuid::new_v4().simple()),
            "x": r.x, "y": r.y, "w": r.width, "h": r.height,
            "shape": mark_shape(m.shape.as_deref()),
            "label": m.label.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            "tone": m.tone.as_deref().unwrap_or("amber"),
            "delay": shown.len().saturating_sub(1) as u64 * MARK_STEP_MS,
        }));
    }
    let (closeup_notes, closeup_images) = closeups(&ctx, &unsure).await?;
    if closeup_images.is_empty() {
        missed.extend(unsure.iter().map(|(w, _)| w.clone()));
    } else if items.is_empty() {
        // The bubble waits too: words about a mark that isn't there confuse.
        let mut out = ToolOutput::ok(
            "Уточняю место на экране",
            json!({ "status": "aim_again", "closeups": closeup_notes, "not_found": missed, "note": AIM_AGAIN }),
        );
        out.images = closeup_images;
        return Ok(out);
    }
    if items.is_empty() && (say.is_none() || !missed.is_empty()) {
        return Err(AppError::not_found(format!(
            "Не нашёл на экране: {}. Сделай screen_capture и проверь, что это видно; для текста передай слова точно как на экране",
            missed.iter().map(|t| format!("«{t}»")).collect::<Vec<_>>().join(", ")
        )));
    }
    let drawing_secs = (shown.len() as f64 * MARK_STEP_MS as f64) / 1000.0;
    let seconds = a.seconds.unwrap_or(9.0).clamp(2.0, 60.0) + drawing_secs;
    for it in items.iter_mut() {
        it["seconds"] = json!(seconds);
    }
    if let Some(text) = &say {
        items.push(json!({
            "kind": "bubble",
            "id": format!("bubble-{}", uuid::Uuid::new_v4().simple()),
            "text": text.chars().take(280).collect::<String>(),
            "delay": 300,
            "seconds": seconds,
        }));
    }
    overlay::draw(&ctx.app, items, a.replace)?;
    let summary = match (shown.len(), &say) {
        (0, _) => "Показал подсказку на экране".to_string(),
        (1, _) => format!("Обвёл: {}", shown[0]["what"].as_str().unwrap_or("")),
        (n, _) => format!("Обвёл на экране: {n}"),
    };
    let mut data = json!({ "marks": shown, "not_found": missed, "seconds": seconds });
    if !closeup_images.is_empty() {
        data["closeups"] = json!(closeup_notes);
        data["note"] = json!(format!(
            "`marks` are drawn; the targets in `closeups` are not. {AIM_AGAIN} Pass only those targets and replace=false."
        ));
    }
    let mut out = ToolOutput::ok(summary, data);
    out.images = closeup_images;
    Ok(out)
}

async fn screen_clear(ctx: ToolCtx, _args: Value) -> AppResult<ToolOutput> {
    overlay::clear(&ctx.app)?;
    Ok(ToolOutput::ok(
        "Подсветка экрана убрана",
        json!({ "cleared": true }),
    ))
}

async fn guide_step(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: GuideStepArgs = parse(args)?;
    let text = a.text.trim().to_string();
    if text.is_empty() {
        return Err(AppError::invalid(
            "Текст шага обучения (text) не может быть пустым",
        ));
    }

    let has_target = a.element.as_ref().is_some_and(ElementTarget::is_present)
        || (a.x.is_some() && a.y.is_some());
    let wait_mode = a.wait.trim().to_lowercase();
    let is_final = a.done || matches!((a.step, a.total), (Some(s), Some(t)) if t > 0 && s >= t);

    // Pure completion step without a control to click: show «Готово» briefly and clear.
    if a.done && !has_target {
        overlay::set_guide_active(false);
        let items = vec![json!({
            "kind": "caption",
            "id": "guide-done",
            "text": text,
            "badge": "Готово",
            "step": a.step,
            "total": a.total,
            "tone": "ok",
            "seconds": 2.4,
        })];
        overlay::draw(&ctx.app, items, true)?;
        if should_speak_guide(&ctx) {
            crate::hub::request_tts(&ctx.app, &text, None, None, true);
        }
        return Ok(ToolOutput::ok(
            "Обучение завершено",
            json!({ "status": "done", "completed": true }),
        ));
    }

    let target = if has_target {
        let guess = aim(a.x, a.y, a.w, a.h, &a.space, a.capture_id)?;
        match locate_one(&ctx, a.element, guess).await? {
            Located::Sure(t) => Some(t),
            Located::Unsure(r) => return aim_again(&ctx, &text, r).await,
            Located::Missing => return Err(AppError::invalid(NO_TARGET)),
        }
    } else if wait_mode == "click" {
        return Err(AppError::invalid(
            "Для guide_step с wait=\"click\" нужно указать element или координаты (x, y)",
        ));
    } else {
        None
    };

    if wait_mode == "none" {
        let seconds = if is_final { 3.5 } else { 8.0 };
        let mut items = Vec::new();
        if let Some(ref t) = target {
            let r = t.rect;
            items.push(json!({
                "kind": "ring",
                "id": "guide-ring",
                "x": r.x,
                "y": r.y,
                "w": r.width,
                "h": r.height,
                "label": a.label,
                "tone": if is_final { "ok" } else { "amber" },
                "seconds": seconds,
            }));
            items.push(json!({
                "kind": "arrow",
                "id": "guide-arrow",
                "to": { "x": r.x + r.width / 2, "y": r.y + r.height / 2 },
                "targetRect": { "x": r.x, "y": r.y, "w": r.width, "h": r.height },
                "tone": if is_final { "ok" } else { "amber" },
                "seconds": seconds,
            }));
        }
        items.push(json!({
            "kind": "caption",
            "id": "guide-caption",
            "text": text,
            "badge": if is_final { Value::String("Готово".into()) } else { Value::Null },
            "step": a.step,
            "total": a.total,
            "targetRect": target.as_ref().map(|t| json!({ "x": t.rect.x, "y": t.rect.y, "w": t.rect.width, "h": t.rect.height })),
            "tone": if is_final { "ok" } else { "amber" },
            "seconds": seconds,
        }));
        overlay::set_guide_active(!is_final);
        overlay::draw(&ctx.app, items, true)?;
        if should_speak_guide(&ctx) {
            crate::hub::request_tts(&ctx.app, &text, None, None, true);
        }
        return Ok(ToolOutput::ok(
            if is_final {
                "Готово"
            } else {
                "Шаг показан"
            },
            json!({
                "status": if is_final { "done" } else { "shown" },
                "rect": target.as_ref().map(|t| t.rect),
                "source": target.as_ref().map(|t| t.source),
            }),
        ));
    }

    // wait == "click": keep items on screen until user clicks inside target (+ margin) or cancels.
    let target = target.expect("checked above");
    let r = target.rect;
    let mon_scale = display::monitor_for_point(r.x + r.width / 2, r.y + r.height / 2)
        .map(|m| m.scale)
        .unwrap_or(1.0);
    let margin_px = (a
        .margin
        .unwrap_or(DEFAULT_CLICK_MARGIN_CSS)
        .clamp(0.0, 64.0)
        * mon_scale)
        .round() as i32;
    let timeout = Duration::from_secs(
        a.timeout_seconds
            .unwrap_or(DEFAULT_GUIDE_TIMEOUT_SECS)
            .clamp(10, MAX_GUIDE_TIMEOUT_SECS),
    );

    overlay::reset_guide_cancel();
    overlay::set_guide_active(true);

    let items = vec![
        json!({
            "kind": "ring",
            "id": "guide-ring",
            "x": r.x,
            "y": r.y,
            "w": r.width,
            "h": r.height,
            "label": a.label,
            "tone": "amber",
            "persistent": true,
        }),
        json!({
            "kind": "arrow",
            "id": "guide-arrow",
            "to": { "x": r.x + r.width / 2, "y": r.y + r.height / 2 },
            "targetRect": { "x": r.x, "y": r.y, "w": r.width, "h": r.height },
            "tone": "amber",
            "persistent": true,
        }),
        json!({
            "kind": "caption",
            "id": "guide-caption",
            "text": text,
            "step": a.step,
            "total": a.total,
            "targetRect": { "x": r.x, "y": r.y, "w": r.width, "h": r.height },
            "hint": "Нажмите в подсвеченную область",
            "tone": "amber",
            "persistent": true,
            "closable": true,
        }),
    ];
    overlay::draw(&ctx.app, items, true)?;

    if should_speak_guide(&ctx) {
        crate::hub::request_tts(&ctx.app, &text, None, None, true);
    }

    match wait_for_click(&ctx, r, margin_px, timeout).await? {
        WaitOutcome::Clicked(cx, cy) => {
            if is_final {
                let done_items = vec![json!({
                    "kind": "caption",
                    "id": "guide-done",
                    "text": "Все шаги выполнены",
                    "badge": "Готово",
                    "step": a.total,
                    "total": a.total,
                    "tone": "ok",
                    "seconds": 1.8,
                })];
                let _ = overlay::draw(&ctx.app, done_items, true);
                tokio::select! {
                    _ = ctx.cancel.cancelled() => {}
                    _ = tokio::time::sleep(Duration::from_millis(1600)) => {}
                }
                let _ = overlay::clear(&ctx.app);
                Ok(ToolOutput::ok(
                    "Готово — обучение завершено",
                    json!({
                        "status": "clicked",
                        "completed": true,
                        "clickPoint": { "x": cx, "y": cy },
                        "rect": r,
                        "source": target.source,
                    }),
                ))
            } else {
                Ok(ToolOutput::ok(
                    "Пользователь нажал нужный элемент",
                    json!({
                        "status": "clicked",
                        "completed": false,
                        "clickPoint": { "x": cx, "y": cy },
                        "rect": r,
                        "source": target.source,
                        "hint": "Re-inspect the foreground window (ui_inspect or screen_capture) before calling the next guide_step.",
                    }),
                ))
            }
        }
        WaitOutcome::EscCancelled | WaitOutcome::UiCancelled => {
            let _ = overlay::clear(&ctx.app);
            Ok(ToolOutput::ok(
                "Обучение отменено пользователем",
                json!({ "status": "cancelled", "hint": "The user stopped the guide: do not call guide_step again in this turn." }),
            ))
        }
        WaitOutcome::TurnCancelled => {
            let _ = overlay::clear(&ctx.app);
            Err(AppError::Cancelled)
        }
        WaitOutcome::Timeout => {
            let _ = overlay::clear(&ctx.app);
            Ok(ToolOutput::ok(
                "Время ожидания клика истекло",
                json!({ "status": "timeout", "hint": "The user did not click: stop the guide and briefly say where to continue." }),
            ))
        }
    }
}

fn element_schema() -> Value {
    json!({
        "type": "object",
        "description": "Locate UIA control in foreground/`window`",
        "properties": {
            "name": { "type": "string" },
            "control_type": { "type": "string", "description": "button, menuitem, edit, link" },
            "automation_id": { "type": "string" },
            "snapshot_id": { "type": "integer" },
            "element_id": { "type": "integer" },
            "window": { "type": "string" }
        },
        "additionalProperties": false
    })
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "screen_point",
            description: "Highlight UI control/area on screen with ring/arrow/label (default 8s).",
            schema: object(
                json!({
                    "element": element_schema(),
                    "x": { "type": "number", "description": "X (left if w/h, else center)" },
                    "y": { "type": "number", "description": "Y (top if w/h, else center)" },
                    "w": { "type": "number" },
                    "h": { "type": "number" },
                    "space": { "type": "string", "enum": ["image", "screen"] },
                    "capture_id": { "type": "integer" },
                    "label": { "type": "string" },
                    "caption": { "type": "string" },
                    "arrow": { "type": "boolean", "default": true },
                    "tone": { "type": "string", "enum": ["amber", "ok", "warn", "danger"] },
                    "seconds": { "type": "number", "minimum": 1, "maximum": 60 },
                    "replace": { "type": "boolean", "default": true }
                }),
                &[],
            ),
            risk: low,
            title: |a| {
                let lbl = str_arg(a, "label");
                if !lbl.is_empty() {
                    format!("Показать: «{lbl}»")
                } else if let Some(n) = a.pointer("/element/name").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    format!("Показать: «{n}»")
                } else {
                    "Показать на экране".into()
                }
            },
            timeout: Duration::from_secs(20),
            parallel_safe: false,
            handler: handler(screen_point),
        },
        Tool {
            name: "screen_mark",
            description: "Fly out and hand-draw marks in order, with a `say` bubble. Target by `text` (exact visible words) or `element`; for icons a tight box x, y, w, h.",
            schema: object(
                json!({
                    "marks": {
                        "type": "array",
                        "maxItems": 6,
                        "items": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string", "description": "Exact words shown on screen (best for text, messages, links)" },
                                "element": element_schema(),
                                "x": { "type": "number", "description": "X (left if w/h, else center)" },
                                "y": { "type": "number", "description": "Y (top if w/h, else center)" },
                                "w": { "type": "number" },
                                "h": { "type": "number" },
                                "shape": { "type": "string", "enum": ["circle", "underline", "box", "arrow"] },
                                "label": { "type": "string" },
                                "tone": { "type": "string", "enum": ["amber", "ok", "warn", "danger"] },
                                "capture_id": { "type": "integer", "description": "Picture these x, y belong to" }
                            }
                        }
                    },
                    "say": { "type": "string", "description": "1–2 sentence bubble" },
                    "space": { "type": "string", "enum": ["image", "screen"] },
                    "capture_id": { "type": "integer" },
                    "seconds": { "type": "number", "minimum": 2, "maximum": 60 },
                    "replace": { "type": "boolean", "default": true }
                }),
                &[],
            ),
            risk: low,
            title: |a| {
                let n = a.get("marks").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
                let first = a.pointer("/marks/0/label").or_else(|| a.pointer("/marks/0/element/name")).and_then(Value::as_str).unwrap_or("");
                match (n, first.is_empty()) {
                    (0, _) => "Объяснить на экране".into(),
                    (1, false) => format!("Обвести «{first}»"),
                    _ => format!("Обвести на экране: {n}"),
                }
            },
            timeout: Duration::from_secs(25),
            parallel_safe: false,
            handler: handler(screen_mark),
        },
        Tool {
            name: "screen_clear",
            description: "Remove all active highlights, arrows, captions and cards from the screen overlay.",
            schema: object(json!({}), &[]),
            risk: low,
            title: |_| "Убрать подсветку экрана".into(),
            timeout: Duration::from_secs(5),
            parallel_safe: false,
            handler: handler(screen_clear),
        },
        Tool {
            name: "guide_step",
            description: "Teach mode: highlight one control («Шаг N из M»), wait for the user's click (wait='click'); finish on step==total or done=true.",
            schema: object(
                json!({
                    "text": { "type": "string", "description": "Short Russian instruction for this step" },
                    "step": { "type": "integer", "minimum": 1 },
                    "total": { "type": "integer", "minimum": 1 },
                    "element": element_schema(),
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "w": { "type": "number" },
                    "h": { "type": "number" },
                    "space": { "type": "string", "enum": ["image", "screen"] },
                    "capture_id": { "type": "integer" },
                    "label": { "type": "string" },
                    "wait": { "type": "string", "enum": ["click", "none"], "default": "click" },
                    "done": { "type": "boolean", "default": false },
                    "margin": { "type": "number", "minimum": 0, "maximum": 64 },
                    "timeout_seconds": { "type": "integer", "minimum": 10, "maximum": 150 }
                }),
                &["text"],
            ),
            risk: low,
            title: |a| match (a.get("step").and_then(Value::as_u64), a.get("total").and_then(Value::as_u64)) {
                (Some(s), Some(t)) => format!("Подсказка: шаг {s} из {t}"),
                _ => "Подсказка на экране".into(),
            },
            // Longest wait plus target lookup, speech start and «Готово».
            timeout: Duration::from_secs(MAX_GUIDE_TIMEOUT_SECS + 20),
            parallel_safe: false,
            handler: handler(guide_step),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::Risk;

    #[test]
    fn point_to_ring_rect_centers_and_scales_with_dpi() {
        assert_eq!(
            point_to_ring_rect(200, 100, 1.0),
            Rect {
                x: 176,
                y: 76,
                width: 48,
                height: 48
            }
        );
        assert_eq!(
            point_to_ring_rect(200, 100, 1.5),
            Rect {
                x: 164,
                y: 64,
                width: 72,
                height: 72
            }
        );
        assert_eq!(
            point_to_ring_rect(200, 100, 2.0),
            Rect {
                x: 152,
                y: 52,
                width: 96,
                height: 96
            }
        );
    }

    #[test]
    fn a_control_is_taken_by_its_name_only_when_it_is_that_name() {
        assert!(same_name("Отправить сообщение", "отправить сообщение"));
        assert!(same_name("Воспроизвести (k)", "Воспроизвести"));
        assert!(!same_name("Файловый менеджер", "Файл"));
        assert!(!same_name("Не отправлять", "Отправить"));
    }

    #[test]
    fn probes_start_at_the_guess_and_stay_near_it() {
        let g = point_to_ring_rect(500, 300, 1.0);
        let p = probe_points(g, false, 1.0);
        assert_eq!((p[0], p.len()), ((500, 300), 25));
        assert!(p
            .iter()
            .all(|(x, y)| (x - 500).abs() <= 28 && (y - 300).abs() <= 28));
    }

    #[test]
    fn click_in_target_respects_margin_and_edges() {
        let r = Rect {
            x: 100,
            y: 200,
            width: 80,
            height: 32,
        };
        assert!(point_in_target_rect(r, 140, 216, 0));
        assert!(point_in_target_rect(r, 100, 200, 0));
        assert!(point_in_target_rect(r, 180, 232, 0));
        assert!(!point_in_target_rect(r, 95, 216, 0));
        assert!(point_in_target_rect(r, 90, 216, 12));
        assert!(point_in_target_rect(r, 192, 244, 12));
        assert!(!point_in_target_rect(r, 193, 216, 12));
        assert!(!point_in_target_rect(
            Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 10
            },
            0,
            5,
            10
        ));
    }

    #[test]
    fn click_wait_state_is_edge_triggered_and_ignores_held_keys() {
        let r = Rect {
            x: 100,
            y: 100,
            width: 60,
            height: 30,
        };
        // Mouse already pressed when step starts: must NOT trigger until released and pressed again.
        let mut s = ClickWaitState::new(true, false);
        assert_eq!(s.poll(r, 10, 120, 115, true, false), WaitInputEvent::None);
        assert_eq!(s.poll(r, 10, 120, 115, false, false), WaitInputEvent::None);

        // Fresh click outside target -> ClickedOutside.
        assert_eq!(
            s.poll(r, 10, 400, 400, true, false),
            WaitInputEvent::ClickedOutside
        );
        // Holding mouse down does not re-fire.
        assert_eq!(s.poll(r, 10, 120, 115, true, false), WaitInputEvent::None);
        assert_eq!(s.poll(r, 10, 120, 115, false, false), WaitInputEvent::None);

        // Fresh click inside target -> ClickedInside.
        assert_eq!(
            s.poll(r, 10, 125, 115, true, false),
            WaitInputEvent::ClickedInside
        );

        // Fresh Escape press -> EscPressed (takes precedence).
        assert_eq!(
            s.poll(r, 10, 125, 115, false, true),
            WaitInputEvent::EscPressed
        );
        assert_eq!(s.poll(r, 10, 125, 115, false, true), WaitInputEvent::None);
    }

    #[test]
    fn overlay_tools_metadata_is_valid() {
        let list = tools();
        let names: Vec<&str> = list.iter().map(|t| t.name).collect();
        assert_eq!(
            names,
            ["screen_point", "screen_mark", "screen_clear", "guide_step"]
        );
        for t in &list {
            assert_eq!(t.schema["type"], "object");
            assert_eq!(t.schema["additionalProperties"], false);
            assert_eq!((t.risk)(&json!({})), Risk::Low);
            assert!(!(t.title)(&json!({"label": "Сохранить", "step": 2, "total": 4})).is_empty());
        }
        let guide = list.iter().find(|t| t.name == "guide_step").unwrap();
        assert!(guide.timeout.as_secs() > MAX_GUIDE_TIMEOUT_SECS + 5);
        assert_eq!(
            guide.schema["properties"]["timeout_seconds"]["maximum"],
            MAX_GUIDE_TIMEOUT_SECS
        );
    }
}
