//! Widgets: small live tiles the user keeps on the island or in windows of
//! their own on the desktop. Some are drawn by the app (`clock`, `weather`, …),
//! the rest are pages JARVIS writes (`html`).
//!
//! A page is untrusted: it runs in a sandboxed frame from an address that is
//! not the app's own (`page::url`), with a policy that lets nothing out but the
//! hosts the user has allowed on that very widget. Its window may call only a
//! few commands, and only about itself (`may_call`, `own`).

#[cfg(all(test, windows))]
mod live;
pub mod menu;
pub mod page;
pub mod window;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{AppError, AppResult};

pub const EVT_CHANGED: &str = "widgets:changed";
pub const MAX_WIDGETS: usize = 40;
/// Every window is a web page of its own: more of them cost too much memory.
pub const MAX_WINDOWS: usize = 12;
pub const MAX_PAGE_BYTES: usize = 200 * 1024;
pub const MAX_DATA_BYTES: usize = 64 * 1024;
pub const MAX_HOSTS: usize = 6;

/// What the app draws itself. Everything else is a page of JARVIS.
pub const KINDS: &[&str] = &[
    "player",
    "weather",
    "clock",
    "day",
    "focus",
    "note",
    "countdown",
];
pub const HTML: &str = "html";
pub const COLORS: &[&str] = &[
    "graphite", "black", "clear", "sky", "violet", "coral", "sun", "mint", "none",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Island,
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    S,
    M,
    L,
}

impl Size {
    /// The window of this size, in logical pixels.
    pub fn window(self) -> (f64, f64) {
        match self {
            Size::S => (170.0, 170.0),
            Size::M => (350.0, 170.0),
            Size::L => (350.0, 350.0),
        }
    }

    /// What a stretched window looks most like. The same sum is `sizeOfBox` in
    /// `model.ts`.
    pub fn of(width: f64, height: f64) -> Self {
        if width >= height * 1.45 {
            Size::M
        } else if width.min(height) >= 260.0 {
            Size::L
        } else {
            Size::S
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Widget {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub place: Place,
    pub size: Size,
    #[serde(default = "yes")]
    pub shown: bool,
    #[serde(default = "graphite")]
    pub color: String,
    /// Window only: kept above the others, otherwise it lies on the desktop.
    #[serde(default)]
    pub on_top: bool,
    /// Window only: neither dragged nor stretched until it is let go.
    #[serde(default)]
    pub locked: bool,
    /// Logical size of the window; the user stretches it freely.
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
    /// Where the window stands, physical pixels. None: not placed yet.
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    /// What the user has set in a built-in widget (text of a note, a date).
    #[serde(default)]
    pub config: Value,
    /// Hosts a page asks for, and whether the user has allowed them.
    #[serde(default)]
    pub hosts: Vec<String>,
    #[serde(default)]
    pub net: bool,
    /// Grows with every new version of the page, so frames load it anew.
    #[serde(default)]
    pub rev: u32,
}

fn yes() -> bool {
    true
}
fn graphite() -> String {
    "graphite".into()
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewWidget {
    pub kind: String,
    pub title: String,
    pub place: Option<Place>,
    pub size: Option<Size>,
    pub color: Option<String>,
    pub on_top: Option<bool>,
    pub config: Value,
    pub hosts: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Patch {
    pub title: Option<String>,
    pub place: Option<Place>,
    pub size: Option<Size>,
    pub shown: Option<bool>,
    pub color: Option<String>,
    pub on_top: Option<bool>,
    pub locked: Option<bool>,
    pub config: Option<Value>,
    /// The user's own word about the hosts the page asks for.
    pub net: Option<bool>,
}

/// What a page has told about itself since it was loaded.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    pub rev: u32,
    pub ready: bool,
    pub errors: Vec<String>,
}

pub struct Widgets {
    root: PathBuf,
    app: Option<AppHandle>,
    list: Mutex<Vec<Widget>>,
    reports: Mutex<HashMap<String, Report>>,
}

pub fn of(app: &AppHandle) -> tauri::State<'_, Widgets> {
    app.state::<Widgets>()
}

/// The island of a new user: music, weather, time to focus and the day.
fn first_board() -> Vec<Widget> {
    [
        ("player", Size::M),
        ("day", Size::L),
        ("weather", Size::S),
        ("focus", Size::S),
    ]
    .into_iter()
    .map(|(kind, size)| Widget {
        id: kind.into(),
        kind: kind.into(),
        title: title_of(kind).into(),
        place: Place::Island,
        size,
        shown: true,
        color: graphite(),
        on_top: false,
        locked: false,
        width: 0.0,
        height: 0.0,
        x: None,
        y: None,
        config: Value::Null,
        hosts: vec![],
        net: false,
        rev: 0,
    })
    .collect()
}

pub fn title_of(kind: &str) -> &'static str {
    match kind {
        "player" => "Плеер",
        "weather" => "Погода",
        "clock" => "Часы",
        "day" => "День",
        "focus" => "Фокус",
        "note" => "Заметка",
        "countdown" => "Отсчёт",
        _ => "Виджет",
    }
}

fn clean_title(title: &str, kind: &str) -> String {
    let t: String = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect();
    if t.is_empty() {
        title_of(kind).into()
    } else {
        t
    }
}

/// Bare host names, `api.example.com`: no schemes, ports, wildcards or
/// addresses inside the user's own network.
pub fn clean_hosts(hosts: &[String]) -> AppResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for raw in hosts {
        let h = raw.trim().to_lowercase();
        let h = h.strip_prefix("https://").unwrap_or(&h);
        let h = h.split('/').next().unwrap_or("").to_string();
        if h.is_empty() {
            continue;
        }
        let labels: Vec<&str> = h.split('.').collect();
        let plain = labels.len() >= 2
            && h.len() <= 253
            && labels.iter().all(|l| {
                !l.is_empty()
                    && l.len() <= 63
                    && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
            && labels
                .last()
                .is_some_and(|l| l.len() >= 2 && l.chars().any(|c| c.is_ascii_alphabetic()));
        let inner = ["local", "localhost", "internal", "lan", "home", "arpa"]
            .iter()
            .any(|t| labels.last() == Some(t));
        if !plain || inner {
            return Err(AppError::invalid(format!(
                "«{raw}» не подходит: нужен адрес сайта вида api.example.com"
            )));
        }
        if !out.contains(&h) {
            out.push(h);
        }
    }
    if out.len() > MAX_HOSTS {
        return Err(AppError::invalid(format!(
            "Виджету можно дать не больше {MAX_HOSTS} сайтов"
        )));
    }
    out.sort();
    Ok(out)
}

pub fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

fn write_whole(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let tmp = path.with_extension("tmp");
    let err = |e: std::io::Error| AppError::Storage(format!("Не удалось сохранить виджет: {e}"));
    let mut f = std::fs::File::create(&tmp).map_err(err)?;
    f.write_all(bytes).and_then(|_| f.sync_all()).map_err(err)?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(err)
}

impl Widgets {
    pub fn open(root: PathBuf, app: Option<AppHandle>) -> Self {
        if let Err(e) = std::fs::create_dir_all(&root) {
            tracing::warn!("widgets folder: {e}");
        }
        let file = root.join("widgets.json");
        let list = match std::fs::read(&file) {
            Ok(bytes) => match serde_json::from_slice::<Vec<Widget>>(&bytes) {
                Ok(list) => list.into_iter().filter(|w| valid_id(&w.id)).collect(),
                Err(e) => {
                    // Keep what could not be read: the user's widgets are in it.
                    tracing::warn!("widgets.json is unreadable: {e}");
                    let _ = std::fs::rename(&file, root.join("widgets.broken.json"));
                    first_board()
                }
            },
            Err(_) => first_board(),
        };
        Widgets {
            root,
            app,
            list: Mutex::new(list),
            reports: Mutex::new(HashMap::new()),
        }
    }

    pub fn list(&self) -> Vec<Widget> {
        self.list.lock().clone()
    }

    pub fn get(&self, id: &str) -> AppResult<Widget> {
        self.list
            .lock()
            .iter()
            .find(|w| w.id == id)
            .cloned()
            .ok_or_else(|| AppError::not_found("Такого виджета уже нет"))
    }

    /// By id, by exact title, by what it is, then by a part of the title.
    pub fn find(&self, name: &str) -> AppResult<Widget> {
        let q = name.trim().to_lowercase();
        let list = self.list();
        let by = |f: &dyn Fn(&Widget) -> bool| list.iter().find(|w| f(w)).cloned();
        by(&|w| w.id == q)
            .or_else(|| by(&|w| w.title.to_lowercase() == q))
            .or_else(|| by(&|w| w.kind == q || title_of(&w.kind).to_lowercase() == q))
            .or_else(|| {
                (q.chars().count() >= 3)
                    .then(|| by(&|w| w.title.to_lowercase().contains(&q)))
                    .flatten()
            })
            .ok_or_else(|| AppError::not_found(format!("Виджета «{}» нет", name.trim())))
    }

    fn save(&self, list: &[Widget]) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(list)
            .map_err(|e| AppError::Storage(format!("Не удалось сохранить виджеты: {e}")))?;
        write_whole(&self.root.join("widgets.json"), &json)
    }

    /// Change the list, keep it on the disk and tell every window about it.
    fn edit<T>(&self, f: impl FnOnce(&mut Vec<Widget>) -> AppResult<T>) -> AppResult<T> {
        let out = {
            let mut list = self.list.lock();
            let mut next = list.clone();
            let out = f(&mut next)?;
            self.save(&next)?;
            *list = next;
            out
        };
        self.announce();
        Ok(out)
    }

    pub fn announce(&self) {
        if let Some(app) = &self.app {
            let _ = app.emit(EVT_CHANGED, self.list());
            window::refresh_all(app);
        }
    }

    pub fn create(&self, new: NewWidget, html: Option<&str>) -> AppResult<Widget> {
        let kind = new.kind.trim().to_string();
        if kind != HTML && !KINDS.contains(&kind.as_str()) {
            return Err(AppError::invalid(format!(
                "Неизвестный вид виджета «{kind}»"
            )));
        }
        if kind == HTML {
            check_page(html.unwrap_or_default())?;
        }
        let size = new.size.unwrap_or(Size::M);
        let (width, height) = size.window();
        let w = Widget {
            id: new_id(),
            title: clean_title(&new.title, &kind),
            place: new.place.unwrap_or(Place::Window),
            size,
            shown: true,
            color: color_or(new.color.as_deref(), "graphite")?,
            on_top: new.on_top.unwrap_or(false),
            locked: false,
            width,
            height,
            x: None,
            y: None,
            config: check_data(new.config)?,
            hosts: clean_hosts(&new.hosts)?,
            net: false,
            rev: 1,
            kind,
        };
        if let (true, Some(html)) = (w.kind == HTML, html) {
            write_whole(&self.page_file(&w.id), html.as_bytes())?;
        }
        self.edit(|list| {
            if list.len() >= MAX_WIDGETS {
                return Err(AppError::invalid(format!(
                    "Виджетов уже {MAX_WIDGETS}. Сначала удалите лишние"
                )));
            }
            room_for_window(list, &w)?;
            list.push(w.clone());
            Ok(w)
        })
    }

    pub fn update(&self, id: &str, p: Patch) -> AppResult<Widget> {
        let color = match &p.color {
            Some(c) => Some(color_or(Some(c), "graphite")?),
            None => None,
        };
        let config = p.config.map(check_data).transpose()?;
        self.edit(|list| {
            let at = position(list, id)?;
            let mut w = list[at].clone();
            if let Some(t) = &p.title {
                w.title = clean_title(t, &w.kind);
            }
            if let Some(size) = p.size {
                w.size = size;
                (w.width, w.height) = size.window();
            }
            if let Some(v) = p.place {
                w.place = v;
            }
            if let Some(v) = p.shown {
                w.shown = v;
            }
            if let Some(v) = color {
                w.color = v;
            }
            if let Some(v) = p.on_top {
                w.on_top = v;
            }
            if let Some(v) = p.locked {
                w.locked = v;
            }
            if let Some(v) = config {
                w.config = v;
            }
            if let Some(v) = p.net {
                if v != w.net {
                    w.net = v && !w.hosts.is_empty();
                    w.rev += 1;
                }
            }
            if w.width <= 0.0 || w.height <= 0.0 {
                (w.width, w.height) = w.size.window();
            }
            room_for_window(list, &w)?;
            list[at] = w.clone();
            Ok(w)
        })
    }

    /// A new version of a page. Hosts the user has not seen need a new word.
    pub fn rewrite(&self, id: &str, html: &str, hosts: Option<&[String]>) -> AppResult<Widget> {
        check_page(html)?;
        let hosts = hosts.map(clean_hosts).transpose()?;
        if self.get(id)?.kind != HTML {
            return Err(AppError::invalid(
                "Этот виджет рисует сама программа, его страницу нельзя переписать",
            ));
        }
        write_whole(&self.page_file(id), html.as_bytes())?;
        self.edit(|list| {
            let at = position(list, id)?;
            let w = &mut list[at];
            if let Some(hosts) = hosts {
                w.net = w.net && !hosts.is_empty() && hosts.iter().all(|h| w.hosts.contains(h));
                w.hosts = hosts;
            }
            w.rev += 1;
            Ok(w.clone())
        })
    }

    /// Put the widgets of the island in this order; the others stay behind.
    pub fn reorder(&self, ids: &[String]) -> AppResult<()> {
        self.edit(|list| {
            let place = |w: &Widget| ids.iter().position(|i| *i == w.id).unwrap_or(usize::MAX);
            list.sort_by_key(place);
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> AppResult<Widget> {
        let gone = self.edit(|list| {
            let at = position(list, id)?;
            Ok(list.remove(at))
        })?;
        for file in [self.page_file(id), self.data_file(id)] {
            let _ = std::fs::remove_file(file);
        }
        self.reports.lock().remove(id);
        Ok(gone)
    }

    /// Remember where the user has put the window. Only another shape is worth
    /// telling the others about.
    pub fn set_geometry(&self, id: &str, x: i32, y: i32, width: f64, height: f64) {
        let mut list = self.list.lock();
        let Some(w) = list.iter_mut().find(|w| w.id == id) else {
            return;
        };
        (w.x, w.y, w.width, w.height) = (Some(x), Some(y), width, height);
        let size = Size::of(width, height);
        let reshaped = w.size != size;
        w.size = size;
        let copy = list.clone();
        drop(list);
        if let Err(e) = self.save(&copy) {
            tracing::warn!("{e}");
        }
        if reshaped {
            self.announce();
        }
    }

    fn page_file(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.html"))
    }
    fn data_file(&self, id: &str) -> PathBuf {
        self.root.join(format!("{id}.data.json"))
    }

    pub fn page(&self, id: &str) -> AppResult<String> {
        let w = self.get(id)?;
        if w.kind != HTML {
            return Err(AppError::invalid("У этого виджета нет своей страницы"));
        }
        std::fs::read_to_string(self.page_file(&w.id))
            .map_err(|_| AppError::not_found("Страница виджета не найдена"))
    }

    pub fn data(&self, id: &str) -> Value {
        if !valid_id(id) {
            return Value::Null;
        }
        std::fs::read(self.data_file(id))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null)
    }

    pub fn save_data(&self, id: &str, data: Value) -> AppResult<()> {
        let w = self.get(id)?;
        let data = check_data(data)?;
        write_whole(&self.data_file(&w.id), data.to_string().as_bytes())
    }

    pub fn report(&self, id: &str, rev: u32, error: Option<String>) {
        let mut all = self.reports.lock();
        let r = all.entry(id.to_string()).or_default();
        if r.rev != rev {
            *r = Report {
                rev,
                ..Default::default()
            };
        }
        match error {
            None => r.ready = true,
            Some(e) => {
                let e: String = e.chars().take(300).collect();
                if r.errors.len() < 8 && !r.errors.contains(&e) {
                    r.errors.push(e);
                }
            }
        }
    }

    /// Wait until the page of this version has loaded and had a moment to run.
    pub async fn wait_report(&self, id: &str, rev: u32, patience: Duration) -> Option<Report> {
        let started = Instant::now();
        loop {
            let now = self
                .reports
                .lock()
                .get(id)
                .filter(|r| r.rev == rev)
                .cloned();
            if let Some(r) = now.filter(|r| r.ready) {
                tokio::time::sleep(Duration::from_millis(700)).await;
                return self.reports.lock().get(id).cloned().or(Some(r));
            }
            if started.elapsed() > patience {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    }
}

fn position(list: &[Widget], id: &str) -> AppResult<usize> {
    list.iter()
        .position(|w| w.id == id)
        .ok_or_else(|| AppError::not_found("Такого виджета уже нет"))
}

fn room_for_window(list: &[Widget], w: &Widget) -> AppResult<()> {
    let open = |w: &Widget| w.shown && w.place == Place::Window;
    let others = list.iter().filter(|o| o.id != w.id && open(o)).count();
    if open(w) && others >= MAX_WINDOWS {
        return Err(AppError::invalid(format!(
            "На рабочем столе уже {MAX_WINDOWS} виджетов. Уберите один или поставьте этот в остров"
        )));
    }
    Ok(())
}

fn color_or(color: Option<&str>, other: &str) -> AppResult<String> {
    let c = color.unwrap_or(other).trim().to_lowercase();
    if COLORS.contains(&c.as_str()) {
        Ok(c)
    } else {
        Err(AppError::invalid(format!(
            "Нет такого цвета. Есть: {}",
            COLORS.join(", ")
        )))
    }
}

fn check_page(html: &str) -> AppResult<()> {
    if html.trim().is_empty() {
        return Err(AppError::invalid("Страница виджета пустая"));
    }
    if html.len() > MAX_PAGE_BYTES {
        return Err(AppError::invalid("Страница виджета больше 200 КБ"));
    }
    Ok(())
}

fn check_data(data: Value) -> AppResult<Value> {
    if data.to_string().len() > MAX_DATA_BYTES {
        return Err(AppError::invalid("Виджет хранит не больше 64 КБ"));
    }
    Ok(data)
}

// ---------- who may ask for what ----------

/// Windows with a page JARVIS wrote. Nothing in them is trusted.
pub const PAGE_LABEL: &str = "widget-";
/// Windows with a widget the app draws itself.
pub const TILE_LABEL: &str = "tile-";

const PAGE_COMMANDS: &[&str] = &[
    "widget_get",
    "widget_update",
    "widget_menu",
    "widget_save_data",
    "widget_report",
];

/// Tauri's permissions do not cover the app's own commands, so the gate is
/// here: a window with a page may call only what its frame needs.
pub fn may_call(label: &str, command: &str) -> bool {
    !label.starts_with(PAGE_LABEL)
        || command.starts_with("plugin:")
        || PAGE_COMMANDS.contains(&command)
}

/// … and only about its own widget.
pub fn own(label: &str, id: &str) -> AppResult<()> {
    match label.strip_prefix(PAGE_LABEL) {
        Some(mine) if mine != id => Err(AppError::PermissionDenied(
            "Виджет может менять только себя".into(),
        )),
        _ => Ok(()),
    }
}

/// Wraps the app's command handler with `may_call`.
pub fn guard<R: tauri::Runtime>(
    handler: impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let label = invoke.message.webview_ref().label().to_string();
        if may_call(&label, invoke.message.command()) {
            return handler(invoke);
        }
        tracing::warn!(
            "{label} is not allowed to call {}",
            invoke.message.command()
        );
        invoke.resolver.reject("Виджету это недоступно");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn store() -> (Folder, Widgets) {
        let dir = Folder(std::env::temp_dir().join(format!("jarvis-widgets-{}", new_id())));
        let w = Widgets::open(dir.path().join("widgets"), None);
        (dir, w)
    }

    fn html(title: &str, hosts: &[&str]) -> NewWidget {
        NewWidget {
            kind: HTML.into(),
            title: title.into(),
            hosts: hosts.iter().map(|h| h.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_new_user_has_a_board_and_changes_survive_a_restart() {
        let (dir, w) = store();
        assert_eq!(w.list().len(), 4);
        assert!(w.list().iter().all(|w| w.place == Place::Island));
        let made = w
            .create(html("Курс  доллара", &[]), Some("<b>1</b>"))
            .unwrap();
        assert_eq!(made.title, "Курс доллара");
        w.set_geometry(&made.id, 40, 50, 300.0, 200.0);
        w.save_data(&made.id, serde_json::json!({"n": 3})).unwrap();
        w.delete("focus").unwrap();

        let again = Widgets::open(dir.path().join("widgets"), None);
        let kept = again.get(&made.id).unwrap();
        assert_eq!((kept.x, kept.y, kept.width), (Some(40), Some(50), 300.0));
        assert_eq!(again.page(&made.id).unwrap(), "<b>1</b>");
        assert_eq!(again.data(&made.id)["n"], 3);
        assert!(again.get("focus").is_err());

        again.delete(&made.id).unwrap();
        assert!(again.data(&made.id).is_null());
        assert!(again.page(&made.id).is_err());
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let (dir, w) = store();
        drop(w);
        let root = dir.path().join("widgets");
        std::fs::write(root.join("widgets.json"), "{oops").unwrap();
        assert_eq!(Widgets::open(root.clone(), None).list().len(), 4);
        assert!(root.join("widgets.broken.json").exists());
    }

    #[test]
    fn the_internet_is_allowed_by_the_user_and_only_for_known_hosts() {
        let (_d, w) = store();
        let made = w
            .create(html("Курс", &["https://api.example.com/v1"]), Some("x"))
            .unwrap();
        assert_eq!(made.hosts, ["api.example.com"]);
        assert!(!made.net);
        let on = Patch {
            net: Some(true),
            ..Default::default()
        };
        assert!(w.update(&made.id, on.clone()).unwrap().net);
        // The same hosts keep the word, a new one needs another.
        let same = ["api.example.com".to_string()];
        assert!(w.rewrite(&made.id, "y", Some(&same)).unwrap().net);
        let more = ["api.example.com".to_string(), "evil.example.net".into()];
        assert!(!w.rewrite(&made.id, "y", Some(&more)).unwrap().net);
        // Nothing to allow: stays off.
        let plain = w.create(html("Без сети", &[]), Some("x")).unwrap();
        assert!(!w.update(&plain.id, on).unwrap().net);
    }

    #[test]
    fn hosts_are_plain_public_names() {
        let bad = [
            "*.example.com",
            "localhost",
            "127.0.0.1",
            "router.local",
            "a.com:8080",
            "a b.com",
            "'self'",
            "x.com; script-src *",
        ];
        for h in bad {
            assert!(clean_hosts(&[h.to_string()]).is_err(), "{h}");
        }
        assert_eq!(
            clean_hosts(&["HTTPS://Api.Site.com/path".into(), "api.site.com".into()]).unwrap(),
            ["api.site.com"]
        );
    }

    #[test]
    fn a_page_window_reaches_nothing_but_itself() {
        for c in ["settings_get", "agent_send", "widget_delete", "secret_set"] {
            assert!(!may_call("widget-abc", c), "{c}");
            assert!(may_call("island", c) && may_call("tile-abc", c));
        }
        assert!(may_call("widget-abc", "widget_update"));
        assert!(own("widget-abc", "abc").is_ok());
        assert!(own("widget-abc", "other").is_err());
        assert!(own("island", "other").is_ok());
    }

    #[test]
    fn widgets_are_found_the_way_people_call_them() {
        let (_d, w) = store();
        let made = w.create(html("Курс доллара", &[]), Some("x")).unwrap().id;
        assert_eq!(w.find("курс доллара").unwrap().id, made);
        assert_eq!(w.find("доллар").unwrap().id, made);
        assert_eq!(w.find("погода").unwrap().kind, "weather");
        assert_eq!(w.find("day").unwrap().kind, "day");
        assert!(w.find("кот").is_err());
    }

    #[test]
    fn the_desktop_has_a_limit_and_the_order_is_kept() {
        let (_d, w) = store();
        for i in 0..MAX_WINDOWS {
            w.create(html(&format!("w{i}"), &[]), Some("x")).unwrap();
        }
        assert!(w.create(html("лишний", &[]), Some("x")).is_err());
        let to_window = Patch {
            place: Some(Place::Window),
            ..Default::default()
        };
        assert!(w.update("day", to_window).is_err());
        w.reorder(&["day".into(), "player".into()]).unwrap();
        let ids: Vec<String> = w.list().into_iter().take(3).map(|w| w.id).collect();
        assert_eq!(ids, ["day", "player", "weather"]);
    }
}
