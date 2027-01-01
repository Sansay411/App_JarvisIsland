//! Windows of the widgets that stand on the desktop: frameless, see-through at
//! the corners, out of the taskbar and never taking the keyboard when they
//! appear. `sync` makes the windows match the list; everything else only
//! changes the list.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use super::{of, Place, Widget, Widgets, HTML, PAGE_LABEL, TILE_LABEL};
use crate::error::{AppError, AppResult};
use crate::monitors;
use crate::platform::display::{MonitorInfo, Rect};

pub const MIN: (f64, f64) = (120.0, 90.0);
pub const MAX: (f64, f64) = (1200.0, 1000.0);
/// Distance to the edge of the screen and between two widgets.
const GAP: f64 = 16.0;

/// Windows that are placed: only they may report where the user has put them.
static SETTLED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static MOVES: AtomicU64 = AtomicU64::new(0);

pub fn label_of(w: &Widget) -> String {
    let prefix = if w.kind == HTML {
        PAGE_LABEL
    } else {
        TILE_LABEL
    };
    format!("{prefix}{}", w.id)
}

pub fn id_of(label: &str) -> Option<&str> {
    label
        .strip_prefix(PAGE_LABEL)
        .or_else(|| label.strip_prefix(TILE_LABEL))
}

pub fn find(app: &AppHandle, w: &Widget) -> Option<WebviewWindow> {
    app.get_webview_window(&label_of(w))
}

fn is_open(w: &Widget) -> bool {
    w.shown && w.place == Place::Window
}

fn settle(label: &str, on: bool) {
    let mut g = SETTLED.lock();
    let set = g.get_or_insert_with(HashSet::new);
    if on {
        set.insert(label.to_string());
    } else {
        set.remove(label);
    }
}

fn physical(size: f64, scale: f64) -> i32 {
    (size * scale).round() as i32
}

// ---------- where a window goes ----------

fn overlaps(a: Rect, b: Rect) -> bool {
    a.intersection(b).is_some()
}

/// The first free place on the monitor: down its right side, then the next
/// column to the left.
fn free_place(mon: &MonitorInfo, w: i32, h: i32, taken: &[Rect]) -> (i32, i32) {
    let (area, gap) = (mon.work_area, physical(GAP, mon.scale));
    let step = (gap * 2).max(8);
    let mut x = area.x + area.width - gap - w;
    while x >= area.x {
        let mut y = area.y + gap;
        while y + h <= area.y + area.height {
            let here = Rect {
                x: x - gap / 2,
                y: y - gap / 2,
                width: w + gap,
                height: h + gap,
            };
            if !taken.iter().any(|t| overlaps(here, *t)) {
                return (x, y);
            }
            y += step;
        }
        x -= step;
    }
    (area.x + area.width - gap - w, area.y + gap)
}

/// «справа сверху», «top-right», «center» → a corner of the monitor.
pub fn spot(mon: &MonitorInfo, place: &str, w: i32, h: i32) -> Option<(i32, i32)> {
    let s = place.trim().to_lowercase();
    let has = |words: &[&str]| words.iter().any(|x| s.contains(x));
    let (left, right) = (has(&["left", "лев", "слев"]), has(&["right", "прав"]));
    let (top, bottom) = (
        has(&["top", "верх", "сверх"]),
        has(&["bottom", "низ", "ниж", "сниз"]),
    );
    if !(left || right || top || bottom || has(&["center", "middle", "центр", "серед"])) {
        return None;
    }
    let (a, gap) = (mon.work_area, physical(GAP, mon.scale));
    let x = match (left, right) {
        (true, false) => a.x + gap,
        (false, true) => a.x + a.width - gap - w,
        _ => a.x + (a.width - w) / 2,
    };
    let y = match (top, bottom) {
        (true, false) => a.y + gap,
        (false, true) => a.y + a.height - gap - h,
        _ => a.y + (a.height - h) / 2,
    };
    Some((x, y))
}

/// Enough of the window is on some screen to be seen and taken hold of.
fn reachable(list: &[MonitorInfo], r: Rect) -> bool {
    list.iter().any(|m| {
        m.work_area
            .intersection(r)
            .is_some_and(|i| i.width >= r.width.min(60) && i.height >= r.height.min(60))
    })
}

fn rect_of(w: &Widget, list: &[MonitorInfo]) -> Option<Rect> {
    let (x, y) = (w.x?, w.y?);
    let scale = list
        .iter()
        .find(|m| m.bounds.contains(x, y))
        .or(list.first())
        .map_or(1.0, |m| m.scale);
    Some(Rect {
        x,
        y,
        width: physical(w.width, scale),
        height: physical(w.height, scale),
    })
}

/// Where the window of `w` stands: where it was left, or a free place.
fn place_for(w: &Widget, all: &[Widget], list: &[MonitorInfo]) -> Option<Rect> {
    if let Some(r) = rect_of(w, list).filter(|r| reachable(list, *r)) {
        return Some(r);
    }
    let mon = list.first()?;
    let taken: Vec<Rect> = all
        .iter()
        .filter(|o| o.id != w.id && is_open(o))
        .filter_map(|o| rect_of(o, list))
        .collect();
    let (width, height) = (physical(w.width, mon.scale), physical(w.height, mon.scale));
    let (x, y) = free_place(mon, width, height, &taken);
    Some(Rect {
        x,
        y,
        width,
        height,
    })
}

/// A window left close to the edge of the screen or to another widget lines up
/// with it: the same gap around, the same edge, each side on its own.
fn snapped(r: Rect, area: Rect, others: &[Rect], scale: f64) -> (i32, i32) {
    let (gap, reach) = (physical(GAP, scale), physical(14.0, scale));
    let near = |at: i32, places: Vec<i32>| {
        places
            .into_iter()
            .filter(|p| (p - at).abs() <= reach)
            .min_by_key(|p| (p - at).abs())
            .unwrap_or(at)
    };
    let mut xs = vec![area.x + gap, area.x + area.width - gap - r.width];
    let mut ys = vec![area.y + gap, area.y + area.height - gap - r.height];
    // Only neighbours count, not a widget at the other end of the screen.
    let far = physical(60.0, scale);
    let around = Rect {
        x: r.x - far,
        y: r.y - far,
        width: r.width + 2 * far,
        height: r.height + 2 * far,
    };
    for o in others.iter().filter(|o| overlaps(around, **o)) {
        let (right, bottom) = (o.x + o.width, o.y + o.height);
        xs.extend([o.x, right - r.width, right + gap, o.x - gap - r.width]);
        ys.extend([o.y, bottom - r.height, bottom + gap, o.y - gap - r.height]);
    }
    (near(r.x, xs), near(r.y, ys))
}

/// The user still holds the window.
fn held() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) }) < 0
    }
    #[cfg(not(windows))]
    false
}

// ---------- opening and closing ----------

fn open(app: &AppHandle, all: &Widgets, w: &Widget) -> AppResult<()> {
    let list = monitors::all();
    let rect = place_for(w, &all.list(), &list)
        .ok_or_else(|| AppError::platform("Не найден ни один экран"))?;
    let scale = list
        .iter()
        .find(|m| m.bounds.contains(rect.x, rect.y))
        .map_or(1.0, |m| m.scale);
    all.set_geometry(
        &w.id,
        rect.x,
        rect.y,
        f64::from(rect.width) / scale,
        f64::from(rect.height) / scale,
    );
    let label = label_of(w);
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("index.html".into()))
        .title(format!("{} · Джарвис", w.title))
        .inner_size(w.width, w.height)
        .min_inner_size(MIN.0, MIN.1)
        .max_inner_size(MAX.0, MAX.1)
        .decorations(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .shadow(false)
        .skip_taskbar(true)
        .maximizable(false)
        .minimizable(false)
        .resizable(!w.locked)
        .focused(false)
        .always_on_top(w.on_top)
        .visible(false)
        // A page may not open windows or leave for another site.
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_navigation(own_address);
    let win = builder.build()?;
    let app2 = app.clone();
    app.run_on_main_thread(move || {
        place_and_show(&win, rect);
        let label = win.label().to_string();
        tauri::async_runtime::spawn(async move {
            // The first moves are ours, not the user's.
            tokio::time::sleep(Duration::from_millis(700)).await;
            settle(&label, true);
            track(&app2);
        });
    })?;
    Ok(())
}

/// The shell of a widget window is the app's own page and stays so.
fn own_address(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" | "about" => true,
        "http" | "https" => matches!(
            url.host_str(),
            Some("tauri.localhost" | "localhost" | "jwidget.box.localhost")
        ),
        scheme => scheme == super::page::SCHEME,
    }
}

#[cfg(windows)]
fn hwnd_of(win: &WebviewWindow) -> Option<windows::Win32::Foundation::HWND> {
    win.hwnd()
        .ok()
        .map(|raw| windows::Win32::Foundation::HWND(raw.0 as *mut _))
}

#[cfg(windows)]
fn place_and_show(win: &WebviewWindow, r: Rect) {
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_DONOTROUND,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };
    let Some(hwnd) = hwnd_of(win) else { return };
    unsafe {
        // Out of Alt+Tab as well as out of the taskbar.
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = (ex | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as i32 as isize);
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
        let none: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &none as *const _ as *const _,
            std::mem::size_of_val(&none) as u32,
        );
        // Twice: crossing to a screen with another scale resizes the window.
        for _ in 0..2 {
            let _ = SetWindowPos(
                hwnd,
                None,
                r.x,
                r.y,
                r.width,
                r.height,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
        }
    }
}

#[cfg(not(windows))]
fn place_and_show(win: &WebviewWindow, r: Rect) {
    use tauri::{PhysicalPosition, PhysicalSize};
    let _ = win.set_position(PhysicalPosition::new(r.x, r.y));
    let _ = win.set_size(PhysicalSize::new(r.width as u32, r.height as u32));
    let _ = win.show();
}

/// Make the windows match the list. Call it off the main thread.
pub fn sync(app: &AppHandle) {
    let all = of(app);
    let list = all.list();
    let wanted: HashSet<String> = list.iter().filter(|w| is_open(w)).map(label_of).collect();
    for (label, win) in app.webview_windows() {
        if id_of(&label).is_some() && !wanted.contains(&label) {
            settle(&label, false);
            let _ = win.destroy();
        }
    }
    for w in list.iter().filter(|w| is_open(w)) {
        match find(app, w) {
            Some(win) => {
                let _ = win.set_always_on_top(w.on_top);
                if win.is_resizable().ok() == Some(w.locked) {
                    let _ = win.set_resizable(!w.locked);
                }
            }
            None => {
                if let Err(e) = open(app, &all, w) {
                    tracing::warn!("widget {} did not open: {e}", w.id);
                }
            }
        }
    }
    track(app);
}

/// Put an open window to the size it has in the list.
pub fn resize(app: &AppHandle, w: &Widget) {
    if let Some(win) = find(app, w) {
        let _ = win.set_size(tauri::LogicalSize::new(w.width, w.height));
    }
}

/// Move a window to a place said in words, on a monitor said in words.
pub fn move_to(
    app: &AppHandle,
    w: &Widget,
    place: Option<&str>,
    monitor: Option<&str>,
) -> AppResult<Widget> {
    let all = of(app);
    let list = monitors::all();
    let here = rect_of(w, &list).and_then(|r| {
        let (x, y) = r.center();
        list.iter()
            .find(|m| m.bounds.contains(x, y))
            .or(list.first())
    });
    let mon = match monitor {
        Some(m) => monitors::pick(&list, m, here.map(|m| m.id))
            .ok_or_else(|| AppError::invalid(format!("Экрана «{m}» нет")))?,
        None => here
            .or(list.first())
            .ok_or_else(|| AppError::platform("Не найден ни один экран"))?,
    };
    let (width, height) = (physical(w.width, mon.scale), physical(w.height, mon.scale));
    let (x, y) = spot(mon, place.unwrap_or("top-right"), width, height).ok_or_else(|| {
        AppError::invalid("Место говорится словами: top-left, top, top-right, left, center, right, bottom-left, bottom, bottom-right")
    })?;
    all.set_geometry(&w.id, x, y, w.width, w.height);
    if let Some(win) = find(app, w) {
        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
    }
    all.get(&w.id)
}

/// Tell the open windows that something about them has changed. They have no
/// right to listen to the app's events, so they are called by name.
pub fn refresh_all(app: &AppHandle) {
    for (label, win) in app.webview_windows() {
        if id_of(&label).is_some() {
            let _ = win.eval("window.dispatchEvent(new Event('jarvis:widget'))");
        }
    }
}

/// The user has moved or stretched a window: remember it once it stands still.
pub fn on_geometry(win: &tauri::Window) {
    let label = win.label().to_string();
    let known = SETTLED.lock().as_ref().is_some_and(|s| s.contains(&label));
    if !known {
        return;
    }
    let app = win.app_handle().clone();
    let ticket = MOVES.fetch_add(1, Ordering::Relaxed) + 1;
    let win = win.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(350)).await;
            if MOVES.load(Ordering::Relaxed) != ticket {
                return;
            }
            if !held() {
                break;
            }
        }
        let (Ok(pos), Ok(size), Ok(scale)) =
            (win.outer_position(), win.inner_size(), win.scale_factor())
        else {
            return;
        };
        let minimized = win.is_minimized().unwrap_or(false);
        let (Some(id), false) = (id_of(win.label()), minimized || size.width == 0) else {
            return;
        };
        let all = of(&app);
        let list = monitors::all();
        let here = Rect {
            x: pos.x,
            y: pos.y,
            width: size.width as i32,
            height: size.height as i32,
        };
        let size = size.to_logical::<f64>(scale);
        let widgets = all.list();
        // Moved, not stretched: only then it may line up by itself.
        let moved = widgets
            .iter()
            .find(|w| w.id == id)
            .and_then(|w| rect_of(w, &list))
            .is_some_and(|old| {
                (old.x, old.y) != (here.x, here.y)
                    && (old.width - here.width).abs() <= 2
                    && (old.height - here.height).abs() <= 2
            });
        let middle = (here.x + here.width / 2, here.y + here.height / 2);
        let mon = list
            .iter()
            .find(|m| m.bounds.contains(middle.0, middle.1))
            .filter(|_| moved);
        let (mut x, mut y) = (pos.x, pos.y);
        if let Some(m) = mon {
            let others: Vec<Rect> = widgets
                .iter()
                .filter(|o| o.id != id && is_open(o))
                .filter_map(|o| rect_of(o, &list))
                .collect();
            (x, y) = snapped(here, m.work_area, &others, m.scale);
        }
        all.set_geometry(id, x, y, size.width, size.height);
        if (x, y) != (pos.x, pos.y) {
            let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
        }
    });
}

pub fn on_destroyed(label: &str) {
    settle(label, false);
}

// ---------- the desktop ----------

/// Windows lying on the desktop and windows kept on top, for the watcher.
static HANDLES: Mutex<(Vec<isize>, Vec<isize>)> = Mutex::new((Vec::new(), Vec::new()));

fn track(app: &AppHandle) {
    #[cfg(windows)]
    {
        let (mut low, mut top) = (Vec::new(), Vec::new());
        for w in of(app).list().iter().filter(|w| is_open(w)) {
            if let Some(h) = find(app, w).as_ref().and_then(hwnd_of) {
                if w.on_top {
                    top.push(h.0 as isize);
                } else {
                    low.push(h.0 as isize);
                }
            }
        }
        *HANDLES.lock() = (low, top);
    }
    #[cfg(not(windows))]
    let _ = (app, &HANDLES);
}

/// «Show desktop» (Win+D) lifts the desktop over every window, the widgets
/// too. They come up above it and lie down again with the next window. The
/// ones kept on top step aside for a game or a film on the whole screen.
#[cfg(windows)]
pub fn on_foreground() {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindow, IsWindow, SetWindowPos, GW_HWNDNEXT,
        HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };
    static LIFTED: Mutex<bool> = Mutex::new(false);
    static ASIDE: Mutex<bool> = Mutex::new(false);

    let (low, top) = HANDLES.lock().clone();
    if low.is_empty() && top.is_empty() {
        return;
    }
    let to = |h: isize, after: HWND| unsafe {
        let h = HWND(h as *mut _);
        if IsWindow(Some(h)).as_bool() {
            let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, flags);
        }
    };
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() {
        return;
    }
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(front, &mut name) }.max(0) as usize;
    let class = String::from_utf16_lossy(&name[..n]);
    let desktop = matches!(class.as_str(), "Progman" | "WorkerW");

    let mut lifted = LIFTED.lock();
    if desktop && !*lifted && !low.is_empty() {
        // Is any of them under the desktop now?
        let mut next = unsafe { GetWindow(front, GW_HWNDNEXT) };
        let mut buried = false;
        for _ in 0..4000 {
            let Ok(h) = next else { break };
            if low.contains(&(h.0 as isize)) {
                buried = true;
                break;
            }
            next = unsafe { GetWindow(h, GW_HWNDNEXT) };
        }
        if buried {
            *lifted = true;
            low.iter().for_each(|h| to(*h, HWND_TOPMOST));
        }
    } else if !desktop && *lifted && !low.contains(&(front.0 as isize)) {
        *lifted = false;
        for h in &low {
            to(*h, HWND_NOTOPMOST);
            to(*h, HWND_BOTTOM);
        }
    }

    let mut aside = ASIDE.lock();
    let whole = !top.is_empty()
        && crate::platform::display::monitor_for_window(front)
            .is_some_and(|m| crate::platform::display::foreground_shape(0, m.id, 0, 0).fullscreen);
    if whole != *aside {
        *aside = whole;
        for h in &top {
            to(*h, if whole { HWND_NOTOPMOST } else { HWND_TOPMOST });
            if whole {
                to(*h, HWND_BOTTOM);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(primary: bool, x: i32, w: i32, h: i32, scale: f64) -> MonitorInfo {
        let r = Rect {
            x,
            y: 0,
            width: w,
            height: h,
        };
        MonitorInfo {
            id: x as isize + 1,
            name: String::new(),
            primary,
            bounds: r,
            work_area: Rect {
                height: h - 48,
                ..r
            },
            scale,
        }
    }

    fn widget(id: &str, x: Option<i32>, y: Option<i32>) -> Widget {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": "clock", "title": id, "place": "window", "size": "s",
            "width": 170.0, "height": 170.0, "x": x, "y": y,
        }))
        .unwrap()
    }

    #[test]
    fn new_windows_line_up_on_the_right_without_covering_each_other() {
        let list = [mon(true, 0, 1920, 1080, 1.0)];
        let mut all: Vec<Widget> = Vec::new();
        for i in 0..8 {
            let mut w = widget(&format!("w{i}"), None, None);
            let r = place_for(&w, &all, &list).unwrap();
            assert!(list[0].work_area.contains(r.x, r.y));
            assert!(list[0]
                .work_area
                .contains(r.x + r.width - 1, r.y + r.height - 1));
            for o in &all {
                assert!(
                    !overlaps(r, rect_of(o, &list).unwrap()),
                    "{i} over {}",
                    o.id
                );
            }
            (w.x, w.y) = (Some(r.x), Some(r.y));
            all.push(w);
        }
        assert_eq!(all[0].x, Some(1920 - 16 - 170));
    }

    #[test]
    fn a_window_lines_up_with_the_edge_and_its_neighbour() {
        let area = mon(true, 0, 1920, 1080, 1.0).work_area;
        let at = |x, y| Rect {
            x,
            y,
            width: 170,
            height: 170,
        };
        // The corner of the screen.
        assert_eq!(snapped(at(9, 25), area, &[], 1.0), (16, 16));
        // Beside a neighbour, on one line with it.
        let other = at(500, 300);
        assert_eq!(snapped(at(678, 309), area, &[other], 1.0), (686, 300));
        assert_eq!(snapped(at(493, 479), area, &[other], 1.0), (500, 486));
        // In the open and far from the others it stays where it was put.
        assert_eq!(snapped(at(900, 700), area, &[other], 1.0), (900, 700));
        assert_eq!(snapped(at(1200, 306), area, &[other], 1.0), (1200, 306));
    }

    #[test]
    fn a_window_left_on_a_screen_that_is_gone_comes_back() {
        let both = [
            mon(true, 0, 1920, 1080, 1.0),
            mon(false, 1920, 2560, 1440, 1.5),
        ];
        let w = widget("a", Some(2600), Some(300));
        let r = place_for(&w, &[], &both).unwrap();
        assert_eq!((r.x, r.y, r.width), (2600, 300, 255));
        let r = place_for(&w, &[], &both[..1]).unwrap();
        assert!(both[0].work_area.contains(r.x, r.y));
    }

    #[test]
    fn places_are_said_in_words() {
        let m = mon(true, 0, 1000, 848, 1.0);
        let at = |p: &str| spot(&m, p, 100, 100);
        assert_eq!(at("top-left"), Some((16, 16)));
        assert_eq!(at("справа снизу"), Some((884, 684)));
        assert_eq!(at("center"), Some((450, 350)));
        assert_eq!(at("сверху"), Some((450, 16)));
        assert_eq!(at("куда-нибудь"), None);
    }
}
