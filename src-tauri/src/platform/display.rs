//! Monitor geometry, DPI and fullscreen detection.

use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    MONITORINFOF_PRIMARY,
};

use super::from_wide;

pub use super::data_display::Rect;

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Rect {
            x: r.left,
            y: r.top,
            width: r.right - r.left,
            height: r.bottom - r.top,
        }
    }
}

pub use super::data_display::MonitorInfo;

fn info_for(hmon: HMONITOR) -> Option<MonitorInfo> {
    unsafe {
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmon, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        Some(MonitorInfo {
            id: hmon.0 as isize,
            name: from_wide(&mi.szDevice),
            primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            bounds: mi.monitorInfo.rcMonitor.into(),
            work_area: mi.monitorInfo.rcWork.into(),
            scale: dx as f64 / 96.0,
        })
    }
}

pub fn primary_monitor() -> Option<MonitorInfo> {
    unsafe {
        info_for(MonitorFromPoint(
            POINT { x: 0, y: 0 },
            MONITOR_DEFAULTTOPRIMARY,
        ))
    }
}

pub fn monitor_for_window(hwnd: HWND) -> Option<MonitorInfo> {
    unsafe { info_for(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)) }
}

pub fn monitor_for_point(x: i32, y: i32) -> Option<MonitorInfo> {
    unsafe { info_for(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST)) }
}

/// Current mouse cursor position in physical virtual-screen pixels.
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt).ok()? };
    Some((pt.x, pt.y))
}

/// Monitor currently containing the mouse cursor.
pub fn monitor_for_cursor() -> Option<MonitorInfo> {
    let (x, y) = cursor_position()?;
    monitor_for_point(x, y)
}

pub fn list_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn cb(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let out = unsafe { &mut *(data.0 as *mut Vec<MonitorInfo>) };
        if let Some(info) = info_for(hmon) {
            out.push(info);
        }
        true.into()
    }
    let mut out: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub use super::data_display::ForegroundShape;

pub fn foreground_shape(
    own_hwnd: isize,
    island_monitor: isize,
    island_center_x: i32,
    island_bottom_y: i32,
) -> ForegroundShape {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg.0 as isize == own_hwnd {
            return ForegroundShape::default();
        }
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        if fg_pid == GetCurrentProcessId() {
            return ForegroundShape::default();
        }
        let class = class_name(fg);
        if matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return ForegroundShape::default();
        }
        let Some(mon) = monitor_for_window(fg) else {
            return ForegroundShape::default();
        };
        if mon.id != island_monitor {
            return ForegroundShape::default();
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return ForegroundShape::default();
        }
        let b = mon.bounds;
        let quns_fullscreen = SHQueryUserNotificationState()
            .is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE);
        let covers =
            r.left <= b.x && r.top <= b.y && r.right >= b.x + b.width && r.bottom >= b.y + b.height;
        // The window's top edge (its title bar) reaches up under the resting
        // island; maximised windows even extend a few pixels above the work area.
        let top_covered = r.top < island_bottom_y
            && r.bottom > island_bottom_y
            && r.left <= island_center_x
            && r.right >= island_center_x;
        ForegroundShape {
            fullscreen: covers || quns_fullscreen,
            top_covered,
        }
    }
}
