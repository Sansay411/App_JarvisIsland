//! Watches the user's own mouse and keyboard while a task is being shown, and
//! only then. The hooks live on a thread of their own and do nothing but put
//! events in a queue: a slow hook would make the user's mouse stutter.

use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::time::Instant;

use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

pub use super::data_input::{Hand, Seen};
use super::input::{Button, OWN_INPUT};
use crate::error::{AppError, AppResult};

struct Queue {
    started: Instant,
    to: Sender<Seen>,
    /// Which keys are down, as `ToUnicodeEx` wants it.
    keys: [u8; 256],
}

thread_local! {
    static QUEUE: RefCell<Option<Queue>> = const { RefCell::new(None) };
}

fn put(what: impl FnOnce(&mut Queue) -> Option<Hand>) {
    QUEUE.with_borrow_mut(|q| {
        if let Some(q) = q {
            let at = q.started.elapsed().as_millis() as u64;
            if let Some(what) = what(q) {
                let _ = q.to.send(Seen { at, what });
            }
        }
    });
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let m = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        if m.dwExtraInfo != OWN_INPUT {
            let (x, y) = (m.pt.x, m.pt.y);
            let high = (m.mouseData >> 16) as u16;
            let side = if high == 1 {
                Button::Back
            } else {
                Button::Forward
            };
            let press = |button, down| Hand::Button { button, down, x, y };
            put(|_| {
                Some(match w.0 as u32 {
                    WM_MOUSEMOVE => Hand::Move { x, y },
                    WM_LBUTTONDOWN => press(Button::Left, true),
                    WM_LBUTTONUP => press(Button::Left, false),
                    WM_RBUTTONDOWN => press(Button::Right, true),
                    WM_RBUTTONUP => press(Button::Right, false),
                    WM_MBUTTONDOWN => press(Button::Middle, true),
                    WM_MBUTTONUP => press(Button::Middle, false),
                    WM_XBUTTONDOWN => press(side, true),
                    WM_XBUTTONUP => press(side, false),
                    WM_MOUSEWHEEL => Hand::Wheel {
                        down: -i32::from(high as i16),
                        right: 0,
                        x,
                        y,
                    },
                    WM_MOUSEHWHEEL => Hand::Wheel {
                        down: 0,
                        right: i32::from(high as i16),
                        x,
                        y,
                    },
                    _ => return None,
                })
            });
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = unsafe { *(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != OWN_INPUT {
            let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            put(|q| {
                let vk = (k.vkCode & 0xff) as u16;
                hold(&mut q.keys, vk, down);
                let text = down.then(|| typed(&mut q.keys, vk, k.scanCode)).flatten();
                Some(Hand::Key { vk, down, text })
            });
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

fn hold(keys: &mut [u8; 256], vk: u16, down: bool) {
    let bit = if down { 0x80 } else { 0 };
    keys[vk as usize] = bit;
    // Left and right Shift, Ctrl and Alt also count as the plain key.
    let plain = match vk {
        0xA0 | 0xA1 => 0x10,
        0xA2 | 0xA3 => 0x11,
        0xA4 | 0xA5 => 0x12,
        _ => return,
    };
    keys[plain] = bit;
}

/// What this key types in the window in front, with its own layout.
fn typed(keys: &mut [u8; 256], vk: u16, scan: u32) -> Option<String> {
    // Text put in by another program (dictation, the emoji panel).
    if vk == 0xE7 {
        return char::from_u32(scan).map(String::from);
    }
    let mut buf = [0u16; 8];
    let n = unsafe {
        keys[0x14] = (GetKeyState(0x14) & 1) as u8;
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(thread);
        // Bit 2: leave the keyboard's own state alone, or accents would break.
        ToUnicodeEx(u32::from(vk), scan, keys, &mut buf, 0b100, Some(layout))
    };
    if n <= 0 {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..n as usize]);
    (!s.chars().any(char::is_control)).then_some(s)
}

/// Stops watching when dropped.
pub struct Watching {
    thread: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Watching {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

pub fn watch(to: Sender<Seen>) -> AppResult<Watching> {
    let refused = || AppError::platform("Windows не дала следить за мышью и клавиатурой");
    let (ready, is_ready) = std::sync::mpsc::channel();
    let join = std::thread::Builder::new()
        .name("handwatch".into())
        .spawn(move || unsafe {
            let mut keys = [0u8; 256];
            for vk in [0x10u16, 0x11, 0x12, 0x5B, 0x5C] {
                if GetAsyncKeyState(i32::from(vk)) < 0 {
                    keys[vk as usize] = 0x80;
                }
            }
            QUEUE.set(Some(Queue {
                started: Instant::now(),
                to,
                keys,
            }));
            let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0);
            let ok = mouse.is_ok() && keyboard.is_ok();
            let mut msg = MSG::default();
            if ok {
                // The queue exists before anyone may post WM_QUIT to it.
                let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                    &mut msg,
                    None,
                    0,
                    0,
                    windows::Win32::UI::WindowsAndMessaging::PM_NOREMOVE,
                );
            }
            let _ = ready.send(ok.then(|| GetCurrentThreadId()));
            if ok {
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
            }
            for h in [mouse, keyboard].into_iter().flatten() {
                let _ = UnhookWindowsHookEx(h);
            }
            QUEUE.set(None);
        })
        .map_err(|_| refused())?;
    match is_ready.recv() {
        Ok(Some(thread)) => Ok(Watching {
            thread,
            join: Some(join),
        }),
        _ => Err(refused()),
    }
}
