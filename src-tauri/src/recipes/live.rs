//! Watching the user's hands: from «смотри, как я делаю» to «готово», with a
//! pill on screen all the while.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::json;
use tauri::AppHandle;

use super::patch::{self, Grey, Patch};
use super::record::{asks_secret, Eyes, Focus, Recorder, Spot, Step, Win, MAX_STEPS};
use super::{shelf, steps_word, Recipe};
use crate::error::{AppError, AppResult};
use crate::platform::display::Rect;
use crate::platform::winmgr::WindowInfo;
use crate::platform::{browser, capture, handwatch, process, uia, winmgr};
use crate::tools::screen;

/// Forgotten recordings end by themselves.
const LONGEST: Duration = Duration::from_secs(30 * 60);
const PILL: &str = "recording";

/// The windows, the steps, and how many times something typed was left out.
pub(crate) type Taken = (Vec<Win>, Vec<Step>, usize);

pub(crate) enum Tell {
    Finish(Sender<Taken>),
    Drop,
}

struct Live {
    tell: Sender<Tell>,
    name: Option<String>,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);

pub fn recording() -> bool {
    LIVE.lock().is_some()
}

/// Blocking.
pub fn start(app: &AppHandle, name: Option<String>) -> AppResult<()> {
    let (tell, told) = channel();
    {
        let mut live = LIVE.lock();
        if live.is_some() {
            return Err(AppError::invalid(
                "Я уже смотрю. Скажи «готово», когда закончишь",
            ));
        }
        *live = Some(Live { tell, name });
    }
    let (ready, is_ready) = channel();
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("recipe-recorder".into())
        .spawn(move || watch(&handle, &told, &ready));
    let result = match spawned {
        Ok(_) => is_ready
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| Err(AppError::internal("Запись не началась"))),
        Err(e) => Err(e.into()),
    };
    if result.is_err() {
        *LIVE.lock() = None;
        hide(app);
    }
    result
}

/// Ends the watching and keeps what was shown. Blocking.
pub fn stop(app: &AppHandle, name: Option<&str>) -> AppResult<std::sync::Arc<Recipe>> {
    let live = LIVE
        .lock()
        .take()
        .ok_or_else(|| AppError::invalid("Сейчас ничего не записывается"))?;
    let taken = finish_now(&live.tell);
    hide(app);
    let (wins, steps, hidden) = taken.ok_or_else(|| AppError::internal("Запись оборвалась"))?;
    let name = name
        .filter(|n| !n.trim().is_empty())
        .or(live.name.as_deref());
    shelf()?.add(name, wins, steps, hidden)
}

pub fn cancel(app: &AppHandle) -> bool {
    let live = LIVE.lock().take();
    hide(app);
    live.is_some_and(|l| l.tell.send(Tell::Drop).is_ok())
}

fn hide(app: &AppHandle) {
    let gone = json!({ "kind": "recording", "id": PILL, "steps": 0, "seconds": 0.05 });
    let _ = crate::overlay::draw(app, vec![gone], false);
}

fn show(app: &AppHandle, steps: usize) {
    let pill = json!({ "kind": "recording", "id": PILL, "steps": steps, "persistent": true });
    if let Err(e) = crate::overlay::draw(app, vec![pill], false) {
        tracing::warn!("the recording pill is not shown: {e}");
    }
}

/// What came of a recording that ended without a conversation.
pub fn announce(app: &AppHandle, result: &AppResult<std::sync::Arc<Recipe>>) {
    let (text, tone) = match result {
        Ok(r) => (saved_words(r), "ok"),
        Err(e) => (e.to_string(), "warn"),
    };
    let caption = json!({
        "kind": "caption", "id": "recording-done", "text": text, "tone": tone, "seconds": 7,
    });
    let _ = crate::overlay::draw(app, vec![caption], false);
}

pub fn saved_words(r: &Recipe) -> String {
    let mut out = format!(
        "Запомнил «{}», {}. Скажи «сделай {}», и я повторю",
        r.name,
        steps_word(r.steps.len()),
        r.name
    );
    if r.hidden > 0 {
        out.push_str(". Пароли и коды не записал, спрошу при повторе");
    }
    out
}

fn watch(app: &AppHandle, told: &Receiver<Tell>, ready: &Sender<AppResult<()>>) {
    let alone = || {
        let app = app.clone();
        // `stop` waits for this very thread.
        std::thread::spawn(move || announce(&app, &stop(&app, None)));
    };
    record(told, ready, &|n| show(app, n), &alone);
}

/// `show` gets the number of steps; `full` is called when the recording has to
/// end by itself.
pub(crate) fn record(
    told: &Receiver<Tell>,
    ready: &Sender<AppResult<()>>,
    show: &dyn Fn(usize),
    full: &dyn Fn(),
) {
    crate::platform::com::ensure_mta();
    let (to, seen) = channel();
    // The user must see that they are watched before the first event is.
    show(0);
    let started = Instant::now();
    let watching = match handwatch::watch(to) {
        Ok(w) => w,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let _ = ready.send(Ok(()));
    let mut eyes = LiveEyes::default();
    let mut rec = Recorder::default();
    let now = || started.elapsed().as_millis() as u64;
    let mut shown = (0, Instant::now());
    let mut asked = false;
    loop {
        match seen.recv_timeout(Duration::from_millis(25)) {
            Ok(s) => rec.feed(&s, now(), &mut eyes),
            Err(RecvTimeoutError::Timeout) => rec.idle(now(), &mut eyes),
            Err(RecvTimeoutError::Disconnected) => return,
        }
        match told.try_recv() {
            Ok(Tell::Finish(back)) => {
                drop(watching);
                for s in seen.try_iter() {
                    rec.feed(&s, now(), &mut eyes);
                }
                let _ = back.send(rec.finish(now(), &mut eyes));
                return;
            }
            // Cancelled, or nobody is left to ask for the result.
            Ok(Tell::Drop) | Err(TryRecvError::Disconnected) => return,
            Err(TryRecvError::Empty) => {}
        }
        let n = rec.steps.len();
        if n != shown.0 || shown.1.elapsed() > Duration::from_secs(5) {
            // Another drawing may have cleared the overlay: the pill returns.
            show(n);
            shown = (n, Instant::now());
        }
        if !asked && (n >= MAX_STEPS || started.elapsed() > LONGEST) {
            asked = true;
            full();
        }
    }
}

/// The result of a recording that listens to `tell`.
pub(crate) fn finish_now(tell: &Sender<Tell>) -> Option<Taken> {
    let (send, got) = channel();
    tell.send(Tell::Finish(send)).ok()?;
    got.recv_timeout(Duration::from_secs(20)).ok()
}

/// What is on the real screen.
#[derive(Default)]
struct LiveEyes {
    /// Windows already described, with whether they are pop-ups.
    known: HashMap<i64, (bool, String)>,
}

impl LiveEyes {
    fn win(&mut self, w: &WindowInfo) -> Win {
        let (popup, exe) = self
            .known
            .entry(w.hwnd)
            .or_insert_with(|| {
                let app = winmgr::list_windows().iter().any(|a| a.hwnd == w.hwnd);
                (!app, process::process_path(w.pid).unwrap_or_default())
            })
            .clone();
        Win {
            process: w.process.clone(),
            title: w.title.clone(),
            class: w.class_name.clone(),
            exe,
            rect: capture::window_frame(winmgr::to_hwnd(w.hwnd)).unwrap_or(w.rect),
            maximized: w.state == "maximized",
            popup,
            url: None,
        }
    }
}

fn own(w: &WindowInfo) -> bool {
    w.pid == std::process::id()
}

impl Eyes for LiveEyes {
    fn look(&mut self, x: i32, y: i32) -> Spot {
        let Some(w) = winmgr::root_at_point(x, y) else {
            return Spot::default();
        };
        if own(&w) {
            return Spot {
                own: true,
                ..Spot::default()
            };
        }
        let win = self.win(&w);
        let patch = around(x, y, win.rect);
        let at = uia::at_point(x, y);
        Spot {
            own: false,
            hwnd: w.hwnd,
            win,
            name: at.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
            role: at.as_ref().map(|a| a.role.to_string()).unwrap_or_default(),
            password: at.is_some_and(|a| a.password),
            patch,
        }
    }

    fn focus(&mut self) -> Focus {
        let Some(w) = winmgr::foreground_window() else {
            // Nobody knows where the keys go: keep nothing.
            return Focus {
                secret: true,
                text: true,
                ..Focus::default()
            };
        };
        if own(&w) {
            return Focus {
                own: true,
                ..Focus::default()
            };
        }
        let f = uia::focused();
        let terminal = screen::is_terminal_window(&w);
        let editable = f.as_ref().is_some_and(|f| f.editable) || screen::caret_point().is_some();
        let name = f.as_ref().map(|f| f.name.clone()).unwrap_or_default();
        Focus {
            own: false,
            hwnd: w.hwnd,
            text: editable || terminal || screen::is_messaging_window(&w),
            // A terminal asks for passwords without saying so; a browser that
            // tells nothing may be showing a password field.
            secret: terminal
                || f.as_ref().is_some_and(|f| f.password)
                || asks_secret(&name)
                || f.is_none() && browser::browser_label(&w.process).is_some(),
            win: self.win(&w),
            name,
        }
    }

    fn url(&mut self, hwnd: i64) -> Option<String> {
        let w = winmgr::describe(winmgr::to_hwnd(hwnd))?;
        browser::browser_label(&w.process)?;
        page(&browser::active_url(hwnd)?)
    }
}

/// A web address worth going back to; one with a secret in it is cut short.
pub fn page(address: &str) -> Option<String> {
    let full = if address.contains("://") {
        address.to_string()
    } else {
        format!("https://{address}")
    };
    let mut url = url::Url::parse(&full).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.host_str()?.contains(['.', ':']) {
        return None;
    }
    let _ = url.set_password(None);
    let _ = url.set_username("");
    let secret = |s: Option<&str>| {
        s.is_some_and(|s| {
            let s = s.to_lowercase();
            [
                "token", "key=", "code=", "auth", "session", "sig=", "secret", "password",
            ]
            .iter()
            .any(|w| s.contains(w))
        })
    };
    if secret(url.query()) {
        url.set_query(None);
    }
    if secret(url.fragment()) {
        url.set_fragment(None);
    }
    Some(url.to_string())
}

/// The small grey picture around a point, kept inside the window.
fn around(x: i32, y: i32, win: Rect) -> Option<Patch> {
    let (w, h) = (patch::W.min(win.width), patch::H.min(win.height));
    let left = (x - w / 2).clamp(win.x, win.x + win.width - w);
    let top = (y - h / 2).clamp(win.y, win.y + win.height - h);
    let area = Rect {
        x: left,
        y: top,
        width: w,
        height: h,
    };
    let f = capture::capture_region(area, &[]).ok()?;
    Patch::new(
        Grey::from_rgba(f.width, f.height, &f.pixels),
        x - left,
        y - top,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_kept_without_its_secrets() {
        assert_eq!(
            page("web.telegram.org/k/#@channel").as_deref(),
            Some("https://web.telegram.org/k/#@channel")
        );
        assert_eq!(
            page("https://a.ru/x?access_token=1").as_deref(),
            Some("https://a.ru/x")
        );
        assert_eq!(page("https://u:p@a.ru/").as_deref(), Some("https://a.ru/"));
        assert_eq!(page("chrome://newtab"), None);
        assert_eq!(page("Поиск в Google"), None);
    }
}
