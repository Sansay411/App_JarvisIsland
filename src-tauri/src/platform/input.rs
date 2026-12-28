//! Synthetic input (SendInput): mouse moves/clicks/scrolls in physical
//! screen pixels across the virtual desktop, Unicode typing and key chords.
//! UIPI applies: elevated windows (UAC, admin apps) ignore our input, which
//! is intended — JARVIS never bypasses Windows security boundaries.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_ADD,
    VK_BACK, VK_CONTROL, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1,
    VK_HOME, VK_LEFT, VK_LWIN, VK_MENU, VK_MULTIPLY, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT,
    VK_SHIFT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowThreadProcessId, PostMessageW, SetCursorPos,
    WindowFromPoint, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEMOVE, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use crate::error::{AppError, AppResult};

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
                dwExtraInfo: 0,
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
                dwExtraInfo: 0,
            },
        },
    }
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

pub use super::data_input::{aborted, set_aborted, Button};

pub fn click(x: i32, y: i32, button: Button, count: u32) -> AppResult<()> {
    move_to(x, y)?;
    std::thread::sleep(Duration::from_millis(30));
    let (down, up) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };
    for i in 0..count.clamp(1, 3) {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(60));
        }
        send(&[mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)])?;
    }
    Ok(())
}

/// Click at `(x, y)` and immediately return the physical cursor to where the user left it.
pub fn click_preserving_cursor(x: i32, y: i32, button: Button, count: u32) -> AppResult<()> {
    let orig = cursor_pos().ok();
    let res = click(x, y, button, count);
    if let Some((ox, oy)) = orig {
        std::thread::sleep(Duration::from_millis(12));
        unsafe {
            let _ = SetCursorPos(ox, oy);
        }
    }
    res
}

/// Press or release the keys of a chord ("ctrl", "ctrl+shift").
fn chord_state(chord: &str, down: bool) -> AppResult<()> {
    let mut keys = Vec::new();
    for p in chord.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        keys.push(
            vk_for(p).ok_or_else(|| AppError::invalid(format!("Неизвестная клавиша «{p}»")))?,
        );
    }
    if !down {
        keys.reverse();
    }
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|(vk, ext)| {
            let mut f = KEYBD_EVENT_FLAGS(0);
            if *ext {
                f |= KEYEVENTF_EXTENDEDKEY;
            }
            if !down {
                f |= KEYEVENTF_KEYUP;
            }
            key(*vk, 0, f)
        })
        .collect();
    if inputs.is_empty() {
        return Ok(());
    }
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
    let (down, up) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };
    send(&[mouse(down, 0, 0, 0)])?;
    hold_for(ms);
    let res = send(&[mouse(up, 0, 0, 0)]);
    if let Some((ox, oy)) = orig {
        std::thread::sleep(Duration::from_millis(12));
        unsafe {
            let _ = SetCursorPos(ox, oy);
        }
    }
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
    if let Some((ox, oy)) = orig {
        std::thread::sleep(Duration::from_millis(12));
        unsafe {
            let _ = SetCursorPos(ox, oy);
        }
    }
    res
}

pub fn drag(from_x: i32, from_y: i32, to_x: i32, to_y: i32, button: Button) -> AppResult<()> {
    let orig = cursor_pos().ok();
    let res = (|| {
        move_to(from_x, from_y)?;
        std::thread::sleep(Duration::from_millis(25));
        let (down, up) = match button {
            Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        };
        send(&[mouse(down, 0, 0, 0)])?;
        const STEPS: i32 = 8;
        for step in 1..=STEPS {
            std::thread::sleep(Duration::from_millis(14));
            let ix = from_x + (to_x - from_x) * step / STEPS;
            let iy = from_y + (to_y - from_y) * step / STEPS;
            move_to(ix, iy)?;
        }
        std::thread::sleep(Duration::from_millis(20));
        send(&[mouse(up, 0, 0, 0)])
    })();
    if let Some((ox, oy)) = orig {
        std::thread::sleep(Duration::from_millis(12));
        unsafe {
            let _ = SetCursorPos(ox, oy);
        }
    }
    res
}

/// Type arbitrary Unicode text (independent of keyboard layout).
pub fn type_text(text: &str) -> AppResult<()> {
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
                inputs.push(key(VK_TAB, 0, KEYBD_EVENT_FLAGS(0)));
                inputs.push(key(VK_TAB, 0, KEYEVENTF_KEYUP));
                continue;
            }
            if u == '\n' as u16 {
                inputs.push(key(VK_RETURN, 0, KEYBD_EVENT_FLAGS(0)));
                inputs.push(key(VK_RETURN, 0, KEYEVENTF_KEYUP));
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

fn vk_for(name: &str) -> Option<(VIRTUAL_KEY, bool)> {
    let n = name.trim().to_lowercase();
    let ext = |vk| Some((vk, true));
    Some(match n.as_str() {
        "ctrl" | "control" => (VK_CONTROL, false),
        "alt" => (VK_MENU, false),
        "shift" => (VK_SHIFT, false),
        "win" | "meta" | "super" => (VK_LWIN, true),
        "enter" | "return" => (VK_RETURN, false),
        "esc" | "escape" => (VK_ESCAPE, false),
        "multiply" => (VK_MULTIPLY, false),
        "add" | "plus" => (VK_ADD, false),
        "subtract" | "minus" => (VK_SUBTRACT, false),
        "divide" => (VK_DIVIDE, false),
        "decimal" => (VK_DECIMAL, false),
        "tab" => (VK_TAB, false),
        "space" => (VK_SPACE, false),
        "backspace" => (VK_BACK, false),
        "delete" | "del" => return ext(VK_DELETE),
        "home" => return ext(VK_HOME),
        "end" => return ext(VK_END),
        "pageup" => return ext(VK_PRIOR),
        "pagedown" => return ext(VK_NEXT),
        "up" => return ext(VK_UP),
        "down" => return ext(VK_DOWN),
        "left" => return ext(VK_LEFT),
        "right" => return ext(VK_RIGHT),
        f if f.len() >= 2
            && f.starts_with('f')
            && f[1..].parse::<u16>().is_ok_and(|v| (1..=24).contains(&v)) =>
        {
            (
                VIRTUAL_KEY(VK_F1.0 + f[1..].parse::<u16>().unwrap() - 1),
                false,
            )
        }
        c if c.chars().count() == 1 => {
            let ch = c.chars().next().unwrap().to_ascii_uppercase();
            if ch.is_ascii_alphanumeric() {
                (VIRTUAL_KEY(ch as u16), false)
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

/// Press a chord like "ctrl+shift+t", "alt+tab", "enter", "f5".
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
    let parts: Vec<&str> = chord
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err(AppError::invalid("Пустое сочетание клавиш"));
    }
    let mut keys = Vec::new();
    for p in &parts {
        keys.push(
            vk_for(p).ok_or_else(|| AppError::invalid(format!("Неизвестная клавиша «{p}»")))?,
        );
    }
    let flags = |ext: bool, up: bool| {
        let mut f = KEYBD_EVENT_FLAGS(0);
        if ext {
            f |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            f |= KEYEVENTF_KEYUP;
        }
        f
    };
    let mut inputs = Vec::new();
    for (vk, ext) in &keys {
        inputs.push(key(*vk, 0, flags(*ext, false)));
    }
    for (vk, ext) in keys.iter().rev() {
        inputs.push(key(*vk, 0, flags(*ext, true)));
    }
    send(&inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys() {
        assert_eq!(vk_for("ctrl").unwrap().0, VK_CONTROL);
        assert_eq!(vk_for("F5").unwrap().0 .0, VK_F1.0 + 4);
        assert_eq!(vk_for("a").unwrap().0 .0, 'A' as u16);
        assert!(vk_for("ctrlx").is_none());
        assert_eq!(vk_for("multiply").unwrap().0, VK_MULTIPLY);
    }
}
