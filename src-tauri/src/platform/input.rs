//! Synthetic input (SendInput): mouse moves/clicks/scrolls in physical
//! screen pixels across the virtual desktop, Unicode typing and key chords.
//! UIPI applies: elevated windows (UAC, admin apps) ignore our input, which
//! is intended — JARVIS never bypasses Windows security boundaries.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MapVirtualKeyW, SendInput, VkKeyScanExW, INPUT, INPUT_0, INPUT_KEYBOARD,
    INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, MOUSE_EVENT_FLAGS,
    VIRTUAL_KEY, VK_ADD, VK_APPS, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DECIMAL, VK_DELETE,
    VK_DIVIDE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN, VK_MENU,
    VK_MULTIPLY, VK_NEXT, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7,
    VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PAUSE, VK_PRIOR, VK_RETURN,
    VK_RIGHT, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, PostMessageW,
    SetCursorPos, WindowFromPoint, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use crate::error::{AppError, AppResult};

/// Marks our own events, so that a recording of what the user shows does not
/// pick them up.
pub const OWN_INPUT: usize = 0x4A52_5653;

fn send(inputs: &[INPUT]) -> AppResult<()> {
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(AppError::platform(
            "Windows заблокировала ввод (окно запущено с правами администратора или экран заблокирован)",
        ));
    }
    Ok(())
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OWN_INPUT,
            },
        },
    }
}

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OWN_INPUT,
            },
        },
    }
}

/// A key press with the scan code a real keyboard would send. Browsers build
/// `event.code` from it, and web apps with their own shortcuts (Figma, games)
/// and remote desktops see nothing without it.
fn stroke((vk, ext): (VIRTUAL_KEY, bool), down: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if ext {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    let scan = unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    key(vk, scan, flags)
}

/// Physical screen point → normalised absolute coordinates (0..65535) on the
/// virtual desktop.
fn normalise(x: i32, y: i32) -> AppResult<(i32, i32)> {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if x < vx || y < vy || x >= vx + vw || y >= vy + vh {
            return Err(AppError::invalid(format!(
                "Точка ({x}, {y}) за пределами экранов"
            )));
        }
        let nx = ((x - vx) as i64 * 65535 / (vw - 1).max(1) as i64) as i32;
        let ny = ((y - vy) as i64 * 65535 / (vh - 1).max(1) as i64) as i32;
        Ok((nx, ny))
    }
}

pub fn move_to(x: i32, y: i32) -> AppResult<()> {
    let (nx, ny) = normalise(x, y)?;
    send(&[mouse(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        nx,
        ny,
        0,
    )])
}

pub fn cursor_pos() -> AppResult<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt)? };
    Ok((pt.x, pt.y))
}

pub use super::data_input::{aborted, canonical_key, chord_parts, set_aborted, Button};

/// A press shorter than a frame is missed by programs that poll the mouse.
const PRESS: Duration = Duration::from_millis(28);
/// The cursor stays this long after an action: programs ask where it is when
/// they get to the event, not when it was sent.
const LINGER: Duration = Duration::from_millis(45);

fn button_state(button: Button, down: bool) -> AppResult<()> {
    let (press, release, which) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        Button::Back => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
        Button::Forward => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
    };
    send(&[mouse(if down { press } else { release }, 0, 0, which)])
}

fn give_back(orig: Option<(i32, i32)>) {
    if let Some((x, y)) = orig {
        std::thread::sleep(LINGER);
        unsafe {
            let _ = SetCursorPos(x, y);
        }
    }
}

/// Is the point on one of the monitors? With monitors of different sizes the
/// desktop's rectangle has corners that no screen shows.
pub fn check_point(x: i32, y: i32) -> AppResult<()> {
    normalise(x, y)?;
    let monitors = super::display::list_monitors();
    if monitors.is_empty() || monitors.iter().any(|m| m.bounds.contains(x, y)) {
        return Ok(());
    }
    Err(AppError::invalid(format!(
        "Точка ({x}, {y}) не попадает ни на один монитор"
    )))
}

pub fn click(x: i32, y: i32, button: Button, count: u32) -> AppResult<()> {
    move_to(x, y)?;
    std::thread::sleep(Duration::from_millis(30));
    for i in 0..count.clamp(1, 3) {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(60));
        }
        button_state(button, true)?;
        std::thread::sleep(PRESS);
        button_state(button, false)?;
    }
    Ok(())
}

/// Click at `(x, y)` and immediately return the physical cursor to where the user left it.
pub fn click_preserving_cursor(x: i32, y: i32, button: Button, count: u32) -> AppResult<()> {
    let orig = cursor_pos().ok();
    let res = click(x, y, button, count);
    give_back(orig);
    res
}

/// The keys of a chord in the order they are pressed.
fn keys_of(chord: &str) -> AppResult<Vec<(VIRTUAL_KEY, bool)>> {
    let mut keys = Vec::new();
    for p in chord_parts(chord) {
        let (vk, shift) =
            vk_for(&p).ok_or_else(|| AppError::invalid(format!("Неизвестная клавиша «{p}»")))?;
        if shift && !keys.contains(&(VK_SHIFT, false)) {
            keys.push((VK_SHIFT, false));
        }
        keys.push(vk);
    }
    Ok(keys)
}

/// Press or release the keys of a chord ("ctrl", "ctrl+shift").
fn chord_state(chord: &str, down: bool) -> AppResult<()> {
    let mut keys = keys_of(chord)?;
    if !down {
        keys.reverse();
    }
    if keys.is_empty() {
        return Ok(());
    }
    let inputs: Vec<INPUT> = keys.into_iter().map(|k| stroke(k, down)).collect();
    send(&inputs)
}

/// Sleep in short slices so the user's stop is felt at once.
fn hold_for(ms: u64) {
    let until = std::time::Instant::now() + Duration::from_millis(ms);
    while std::time::Instant::now() < until && !aborted() {
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Click with modifier keys held ("ctrl", "shift", "ctrl+shift").
pub fn click_with(x: i32, y: i32, button: Button, count: u32, modifiers: &str) -> AppResult<()> {
    chord_state(modifiers, true)?;
    std::thread::sleep(Duration::from_millis(20));
    let res = click_preserving_cursor(x, y, button, count);
    // Always let go, or the user is left with a stuck Ctrl.
    chord_state(modifiers, false).and(res)
}

/// Press the button and keep it down for `ms` (long press).
pub fn press_and_hold(x: i32, y: i32, button: Button, ms: u64) -> AppResult<()> {
    let orig = cursor_pos().ok();
    move_to(x, y)?;
    std::thread::sleep(Duration::from_millis(30));
    button_state(button, true)?;
    hold_for(ms);
    let res = button_state(button, false);
    give_back(orig);
    res
}

/// Keep a chord down for `ms` (a game, a slider, a hold-to-confirm button).
pub fn hold_keys(chord: &str, ms: u64) -> AppResult<()> {
    chord_state(chord, true)?;
    hold_for(ms);
    chord_state(chord, false)
}

/// Try posting a mouse click directly to the window under `(x, y)` via Win32
/// messages so neither the user's cursor nor active window focus is disturbed.
/// Returns `Ok(false)` when no suitable external window is under `(x, y)`.
pub fn background_click(x: i32, y: i32, button: Button, count: u32) -> AppResult<bool> {
    let _ = normalise(x, y)?;
    unsafe {
        let hwnd: HWND = WindowFromPoint(POINT { x, y });
        if hwnd.0.is_null() {
            return Ok(false);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return Ok(false);
        }
        let mut client = POINT { x, y };
        if !ScreenToClient(hwnd, &mut client).as_bool() {
            return Ok(false);
        }
        let lparam = LPARAM(
            (((client.y as i16 as u16) as isize) << 16) | ((client.x as i16 as u16) as isize),
        );
        let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), lparam);
        let (down_msg, up_msg, dbl_msg, mk_flag) = match button {
            Button::Left => (
                WM_LBUTTONDOWN,
                WM_LBUTTONUP,
                WM_LBUTTONDBLCLK,
                WPARAM(0x0001),
            ),
            Button::Right => (
                WM_RBUTTONDOWN,
                WM_RBUTTONUP,
                WM_RBUTTONDBLCLK,
                WPARAM(0x0002),
            ),
            Button::Middle => (
                WM_MBUTTONDOWN,
                WM_MBUTTONUP,
                WM_MBUTTONDBLCLK,
                WPARAM(0x0010),
            ),
            Button::Back | Button::Forward => return Ok(false),
        };
        for i in 0..count.clamp(1, 3) {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(25));
            }
            let press = if i == 1 && count >= 2 {
                dbl_msg
            } else {
                down_msg
            };
            if PostMessageW(Some(hwnd), press, mk_flag, lparam).is_err() {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(12));
            let _ = PostMessageW(Some(hwnd), up_msg, WPARAM(0), lparam);
        }
        Ok(true)
    }
}

pub fn scroll(x: i32, y: i32, dy_notches: i32, dx_notches: i32) -> AppResult<()> {
    move_to(x, y)?;
    let mut inputs = Vec::new();
    if dy_notches != 0 {
        // Positive WHEEL_DELTA scrolls up; callers pass "down" as positive.
        inputs.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, -dy_notches * 120));
    }
    if dx_notches != 0 {
        inputs.push(mouse(MOUSEEVENTF_HWHEEL, 0, 0, dx_notches * 120));
    }
    send(&inputs)
}

pub fn scroll_preserving_cursor(x: i32, y: i32, dy_notches: i32, dx_notches: i32) -> AppResult<()> {
    let orig = cursor_pos().ok();
    let res = scroll(x, y, dy_notches, dx_notches);
    give_back(orig);
    res
}

/// Where the cursor goes during a drag: slow at both ends like a hand, with a
/// small first step so the program sees a drag and not a click.
fn drag_path(from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
    let (dx, dy) = ((to.0 - from.0) as f64, (to.1 - from.1) as f64);
    let steps = ((dx.hypot(dy) / 24.0).round() as i32).clamp(14, 36);
    (1..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let e = t * t * (3.0 - 2.0 * t);
            (
                from.0 + (dx * e).round() as i32,
                from.1 + (dy * e).round() as i32,
            )
        })
        .collect()
}

pub fn drag(from_x: i32, from_y: i32, to_x: i32, to_y: i32, button: Button) -> AppResult<()> {
    let grip = Grip {
        button,
        ..Grip::default()
    };
    drag_along(&[(from_x, from_y), (to_x, to_y)], false, &grip)
}

/// How a pointer action is made: with which button, which keys are held, and
/// whether the cursor stays where it ends up.
#[derive(Debug, Clone)]
pub struct Grip {
    pub button: Button,
    pub with: String,
    pub stay: bool,
}

impl Default for Grip {
    fn default() -> Self {
        Grip {
            button: Button::Left,
            with: String::new(),
            stay: false,
        }
    }
}

/// Runs `act` with the hand's keys held. They are always let go, or the user
/// is left with a stuck Ctrl.
fn with_keys(grip: &Grip, act: impl FnOnce() -> AppResult<()>) -> AppResult<()> {
    let orig = cursor_pos().ok().filter(|_| !grip.stay);
    // What the script already holds stays down after this action too.
    let held = held_keys();
    let mut keys = chord_parts(&grip.with);
    keys.retain(|k| !held.contains(k));
    let keys = keys.join("+");
    chord_state(&keys, true)?;
    if !keys.is_empty() {
        std::thread::sleep(Duration::from_millis(25));
    }
    let res = act();
    if !keys.is_empty() {
        std::thread::sleep(Duration::from_millis(25));
    }
    let released = chord_state(&keys, false);
    give_back(orig);
    res.and(released)
}

pub fn click_by(x: i32, y: i32, count: u32, grip: &Grip) -> AppResult<()> {
    with_keys(grip, || click(x, y, grip.button, count))
}

pub fn hold_by(x: i32, y: i32, ms: u64, grip: &Grip) -> AppResult<()> {
    with_keys(grip, || {
        move_to(x, y)?;
        std::thread::sleep(Duration::from_millis(30));
        button_state(grip.button, true)?;
        hold_for(ms);
        button_state(grip.button, false)
    })
}

pub fn scroll_by(x: i32, y: i32, down: i32, right: i32, grip: &Grip) -> AppResult<()> {
    with_keys(grip, || {
        // One notch at a time, as a wheel turns: programs that zoom by the
        // wheel take a big step for a single one.
        let steps = down.abs().max(right.abs());
        for i in 0..steps {
            if aborted() {
                return Err(AppError::Cancelled);
            }
            let one = |n: i32| if i < n.abs() { n.signum() } else { 0 };
            scroll(x, y, one(down), one(right))?;
            std::thread::sleep(Duration::from_millis(18));
        }
        Ok(())
    })
}

/// The places between the points of a drag, a few pixels apart.
fn way_through(points: &[(i32, i32)], curve: bool) -> Vec<(i32, i32)> {
    if let [from, to] = points {
        return drag_path(*from, *to);
    }
    let line = if curve {
        super::data_input::smooth(points)
    } else {
        points.to_vec()
    };
    super::data_input::even_steps(&line, 9.0, 420)
}

/// Drags through every point in turn: a stroke of a brush, a lasso, a gesture.
pub fn drag_along(points: &[(i32, i32)], curve: bool, grip: &Grip) -> AppResult<()> {
    let (Some(&from), true) = (points.first(), points.len() > 1) else {
        return Err(AppError::invalid(
            "Для перетаскивания нужны хотя бы две точки",
        ));
    };
    // Every point is known to be good before the button goes down.
    for &(x, y) in points {
        check_point(x, y)?;
    }
    with_keys(grip, || {
        move_to(from.0, from.1)?;
        std::thread::sleep(Duration::from_millis(50));
        button_state(grip.button, true)?;
        std::thread::sleep(Duration::from_millis(60));
        let moved = (|| {
            for (x, y) in way_through(points, curve) {
                if aborted() {
                    return Err(AppError::Cancelled);
                }
                move_to(x, y)?;
                std::thread::sleep(Duration::from_millis(12));
            }
            std::thread::sleep(Duration::from_millis(70));
            Ok(())
        })();
        // Whatever happened on the way, the button is let go.
        moved.and(button_state(grip.button, false))
    })
}

/// The cursor goes there and stays: menus that open under it, tooltips, tools
/// that follow the mouse.
pub fn glide_to(x: i32, y: i32) -> AppResult<()> {
    check_point(x, y)?;
    let from = cursor_pos()?;
    for (x, y) in drag_path(from, (x, y)) {
        if aborted() {
            return Err(AppError::Cancelled);
        }
        move_to(x, y)?;
        std::thread::sleep(Duration::from_millis(7));
    }
    Ok(())
}

/// Moves the mouse by so much, wherever it is: games and views that hide the
/// cursor see only this.
pub fn nudge(dx: i32, dy: i32) -> AppResult<()> {
    let steps = (dx.abs().max(dy.abs()) / 12).clamp(1, 120);
    let (mut x, mut y) = (0, 0);
    for i in 1..=steps {
        if aborted() {
            return Err(AppError::Cancelled);
        }
        let (nx, ny) = (dx * i / steps, dy * i / steps);
        send(&[mouse(MOUSEEVENTF_MOVE, nx - x, ny - y, 0)])?;
        (x, y) = (nx, ny);
        std::thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}

/// Keys that a script holds down between its steps.
static HELD: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());

pub fn held_keys() -> Vec<String> {
    HELD.lock().clone()
}

/// Press the keys and keep them down until [`release`] or [`release_all`].
pub fn press_down(chord: &str) -> AppResult<()> {
    keys_of(chord)?;
    let mut held = HELD.lock();
    for k in chord_parts(chord) {
        if !held.contains(&k) {
            chord_state(&k, true)?;
            held.push(k);
        }
    }
    Ok(())
}

pub fn release(chord: &str) -> AppResult<()> {
    let mut held = HELD.lock();
    for k in chord_parts(chord).iter().rev() {
        held.retain(|h| h != k);
        chord_state(k, false)?;
    }
    Ok(())
}

/// The script is over or was stopped: nothing stays pressed.
pub fn release_all() {
    for k in std::mem::take(&mut *HELD.lock()).iter().rev() {
        let _ = chord_state(k, false);
    }
}

/// Fingers on the screen: each goes along its own path, all at once.
pub fn touch(fingers: &[Vec<(i32, i32)>], ms: u64) -> AppResult<()> {
    use windows::Win32::UI::Input::Pointer::{
        InitializeTouchInjection, InjectTouchInput, POINTER_FLAGS, POINTER_FLAG_DOWN,
        POINTER_FLAG_INCONTACT, POINTER_FLAG_INRANGE, POINTER_FLAG_UP, POINTER_FLAG_UPDATE,
        POINTER_INFO, POINTER_TOUCH_INFO, TOUCH_FEEDBACK_DEFAULT,
    };
    use windows::Win32::UI::WindowsAndMessaging::PT_TOUCH;
    static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let refused = || AppError::platform("Windows не приняла касания");
    if !*READY
        .get_or_init(|| unsafe { InitializeTouchInjection(10, TOUCH_FEEDBACK_DEFAULT) }.is_ok())
    {
        return Err(refused());
    }
    if fingers.is_empty() || fingers.len() > 5 || fingers.iter().any(Vec::is_empty) {
        return Err(AppError::invalid("Пальцев может быть от одного до пяти"));
    }
    for &(x, y) in fingers.iter().flat_map(|f| [f.first(), f.last()]).flatten() {
        check_point(x, y)?;
    }
    let frame = |t: f64, flags: POINTER_FLAGS| {
        let contacts: Vec<POINTER_TOUCH_INFO> = fingers
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let at = ((path.len() - 1) as f64 * t).round() as usize;
                let (x, y) = path[at];
                POINTER_TOUCH_INFO {
                    pointerInfo: POINTER_INFO {
                        pointerType: PT_TOUCH,
                        pointerId: i as u32,
                        ptPixelLocation: POINT { x, y },
                        pointerFlags: flags,
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
            .collect();
        unsafe { InjectTouchInput(&contacts) }.map_err(|_| refused())
    };
    let on = POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT;
    frame(0.0, POINTER_FLAG_DOWN | on)?;
    let steps = (ms / 12).clamp(2, 400);
    let mut at = 0.0;
    let moved = (|| {
        for i in 1..=steps {
            if aborted() {
                return Err(AppError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(12));
            at = i as f64 / steps as f64;
            frame(at, POINTER_FLAG_UPDATE | on)?;
        }
        Ok(())
    })();
    moved.and(frame(at, POINTER_FLAG_UP))
}

/// Type arbitrary Unicode text (independent of keyboard layout).
pub fn type_text(text: &str) -> AppResult<()> {
    // Blender reads the keys themselves and passes over sent characters.
    let blender = super::winmgr::foreground_window()
        .is_some_and(|w| w.class_name.starts_with("GHOST_WindowClass"));
    if blender {
        if let Some(keys) = keys_for(text) {
            for k in keys {
                if aborted() {
                    return Err(AppError::Cancelled);
                }
                press_scanned(k)?;
            }
            return Ok(());
        }
    }
    for chunk in text.encode_utf16().collect::<Vec<_>>().chunks(64) {
        if aborted() {
            return Err(AppError::Cancelled);
        }
        let mut inputs = Vec::with_capacity(chunk.len() * 2);
        for &u in chunk {
            // A line break is one Enter, however the text spells it.
            if u == '\r' as u16 {
                continue;
            }
            if u == '\t' as u16 {
                inputs.push(stroke((VK_TAB, false), true));
                inputs.push(stroke((VK_TAB, false), false));
                continue;
            }
            if u == '\n' as u16 {
                inputs.push(stroke((VK_RETURN, false), true));
                inputs.push(stroke((VK_RETURN, false), false));
                continue;
            }
            inputs.push(key(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE));
            inputs.push(key(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
        send(&inputs)?;
        std::thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}

/// The keys that type this on the window's own keyboard layout: `VkKeyScanEx`
/// codes. `None`: some letter is not on it.
fn keys_for(text: &str) -> Option<Vec<i16>> {
    let layout =
        unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) };
    text.encode_utf16()
        .filter(|u| *u != '\r' as u16)
        .map(|u| match u {
            0x0A => Some(VK_RETURN.0 as i16),
            _ => Some(unsafe { VkKeyScanExW(u, layout) }).filter(|k| *k != -1),
        })
        .collect()
}

/// One key as a finger presses it, with the Shift, Ctrl and Alt it needs.
fn press_scanned(code: i16) -> AppResult<()> {
    let vk = VIRTUAL_KEY(code as u16 & 0xFF);
    let mods: Vec<VIRTUAL_KEY> = [(0x100, VK_SHIFT), (0x200, VK_CONTROL), (0x400, VK_MENU)]
        .into_iter()
        .filter(|(bit, _)| code as u16 & bit != 0)
        .map(|(_, k)| k)
        .collect();
    let mut inputs: Vec<INPUT> = mods.iter().map(|k| stroke((*k, false), true)).collect();
    inputs.push(stroke((vk, false), true));
    inputs.push(stroke((vk, false), false));
    inputs.extend(mods.iter().rev().map(|k| stroke((*k, false), false)));
    send(&inputs)?;
    std::thread::sleep(Duration::from_millis(18));
    Ok(())
}

/// `((key, extended), needs Shift)`. Signs are named by the US layout: that is
/// how programs write their shortcuts down.
fn vk_for(name: &str) -> Option<((VIRTUAL_KEY, bool), bool)> {
    let n = canonical_key(name);
    let plain = |vk| Some(((vk, false), false));
    let ext = |vk| Some(((vk, true), false));
    let shifted = |vk| Some(((vk, false), true));
    match n.as_str() {
        "ctrl" => plain(VK_CONTROL),
        "alt" => plain(VK_MENU),
        "shift" => plain(VK_SHIFT),
        "win" => ext(VK_LWIN),
        "enter" => plain(VK_RETURN),
        "esc" => plain(VK_ESCAPE),
        "multiply" => plain(VK_MULTIPLY),
        "add" => plain(VK_ADD),
        "subtract" => plain(VK_SUBTRACT),
        "divide" => ext(VK_DIVIDE),
        "decimal" => plain(VK_DECIMAL),
        // The keypad: views in Blender, brush presets.
        n if n.len() == 4 && n.starts_with("num") && n.as_bytes()[3].is_ascii_digit() => {
            plain(VIRTUAL_KEY(0x60 + u16::from(n.as_bytes()[3] - b'0')))
        }
        "tab" => plain(VK_TAB),
        "space" => plain(VK_SPACE),
        "backspace" => plain(VK_BACK),
        "capslock" => plain(VK_CAPITAL),
        "pause" => plain(VK_PAUSE),
        "delete" => ext(VK_DELETE),
        "insert" => ext(VK_INSERT),
        "printscreen" => ext(VK_SNAPSHOT),
        "menu" => ext(VK_APPS),
        "home" => ext(VK_HOME),
        "end" => ext(VK_END),
        "pageup" => ext(VK_PRIOR),
        "pagedown" => ext(VK_NEXT),
        "up" => ext(VK_UP),
        "down" => ext(VK_DOWN),
        "left" => ext(VK_LEFT),
        "right" => ext(VK_RIGHT),
        "/" => plain(VK_OEM_2),
        "?" => shifted(VK_OEM_2),
        "\\" => plain(VK_OEM_5),
        "|" => shifted(VK_OEM_5),
        "." => plain(VK_OEM_PERIOD),
        ">" => shifted(VK_OEM_PERIOD),
        "," => plain(VK_OEM_COMMA),
        "<" => shifted(VK_OEM_COMMA),
        ";" => plain(VK_OEM_1),
        ":" => shifted(VK_OEM_1),
        "'" => plain(VK_OEM_7),
        "\"" => shifted(VK_OEM_7),
        "`" => plain(VK_OEM_3),
        "~" => shifted(VK_OEM_3),
        "[" => plain(VK_OEM_4),
        "{" => shifted(VK_OEM_4),
        "]" => plain(VK_OEM_6),
        "}" => shifted(VK_OEM_6),
        "-" => plain(VK_OEM_MINUS),
        "_" => shifted(VK_OEM_MINUS),
        // Ctrl and the "=/+" key zooms in with or without Shift.
        "=" | "+" => plain(VK_OEM_PLUS),
        f if f.len() >= 2
            && f.starts_with('f')
            && f[1..].parse::<u16>().is_ok_and(|v| (1..=24).contains(&v)) =>
        {
            plain(VIRTUAL_KEY(VK_F1.0 + f[1..].parse::<u16>().ok()? - 1))
        }
        c => {
            let mut it = c.chars();
            let ch = it.next()?;
            if it.next().is_some() || !ch.is_ascii_alphanumeric() {
                return None;
            }
            plain(VIRTUAL_KEY(ch.to_ascii_uppercase() as u16))
        }
    }
}

/// Press a chord like "ctrl+shift+t", "alt+tab", "ctrl+/", "enter", "f5".
pub fn key_chord(chord: &str) -> AppResult<()> {
    // A lone symbol ("*", "+", "=", "%") is typed as that character, which
    // works on every keyboard layout.
    let trimmed = chord.trim();
    if trimmed.chars().count() == 1
        && !trimmed
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
    {
        return type_text(trimmed);
    }
    let keys = keys_of(chord)?;
    if keys.is_empty() {
        return Err(AppError::invalid("Пустое сочетание клавиш"));
    }
    let mut inputs: Vec<INPUT> = keys.iter().map(|k| stroke(*k, true)).collect();
    inputs.extend(keys.iter().rev().map(|k| stroke(*k, false)));
    send(&inputs)
}

/// Can this chord be pressed at all? Asked before a series starts.
pub fn check_chord(chord: &str) -> AppResult<()> {
    let one = chord.trim().chars().count() == 1;
    match keys_of(chord) {
        Err(e) if !one => Err(e),
        Ok(k) if k.is_empty() => Err(AppError::invalid("Пустое сочетание клавиш")),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vk(name: &str) -> Option<VIRTUAL_KEY> {
        vk_for(name).map(|((vk, _), _)| vk)
    }

    #[test]
    fn every_key_the_user_can_press_has_a_name_we_can_press() {
        for code in 0..=255u16 {
            if let Some(name) = super::super::data_input::key_name(code) {
                assert_eq!(vk(&name).map(|k| k.0), Some(code), "{name}");
            }
        }
    }

    #[test]
    fn parses_keys() {
        assert_eq!(vk("ctrl"), Some(VK_CONTROL));
        assert_eq!(vk("F5").unwrap().0, VK_F1.0 + 4);
        assert_eq!(vk("a").unwrap().0, 'A' as u16);
        assert!(vk("ctrlx").is_none());
        assert!(vk("").is_none());
        assert_eq!(vk("multiply"), Some(VK_MULTIPLY));
        assert_eq!(vk("Insert"), Some(VK_INSERT));
    }

    /// 2026-12-30: «Неизвестная клавиша «/»» for `ctrl+/` dropped a whole series.
    #[test]
    fn chords_may_hold_signs() {
        let keys = |c: &str| -> Vec<VIRTUAL_KEY> {
            keys_of(c).unwrap().into_iter().map(|(vk, _)| vk).collect()
        };
        assert_eq!(keys("ctrl+/"), [VK_CONTROL, VK_OEM_2]);
        assert_eq!(keys("ctrl++"), [VK_CONTROL, VK_OEM_PLUS]);
        assert_eq!(keys("ctrl+="), [VK_CONTROL, VK_OEM_PLUS]);
        assert_eq!(keys("ctrl + shift + ["), [VK_CONTROL, VK_SHIFT, VK_OEM_4]);
        assert_eq!(keys("ctrl+?"), [VK_CONTROL, VK_SHIFT, VK_OEM_2]);
        assert_eq!(keys("shift+?"), [VK_SHIFT, VK_OEM_2]);
        // A Cyrillic «с» in the middle of a Latin chord.
        assert_eq!(keys("ctrl+с"), [VK_CONTROL, VIRTUAL_KEY('C' as u16)]);
        assert!(check_chord("ctrl+wat").is_err());
        assert!(check_chord("").is_err());
        assert!(check_chord("%").is_ok());
    }

    #[test]
    fn keys_carry_scan_codes() {
        for name in ["r", "ctrl", "/", "left", "delete"] {
            let k = vk_for(name).unwrap().0;
            let scan = unsafe { stroke(k, true).Anonymous.ki.wScan };
            assert_ne!(scan, 0, "{name}");
        }
    }

    #[test]
    fn a_drag_starts_slowly_and_ends_exactly() {
        let p = drag_path((-1500, 100), (300, 700));
        assert_eq!(*p.last().unwrap(), (300, 700));
        assert!(p[0].0 > -1500 && p[0].0 - -1500 < 40, "{:?}", p[0]);
        assert!(p.windows(2).all(|w| w[1].0 >= w[0].0));
        assert!(drag_path((0, 0), (10, 0)).len() >= 14);
    }
}
