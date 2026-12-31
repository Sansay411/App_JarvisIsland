//! «Смотри, как я делаю»: tasks the user has shown once and JARVIS repeats.
//!
//!  * `live` watches the hands between «start» and «готово», and only then;
//!  * `record` turns events into steps (buttons by name, places by a small
//!    grey picture, typed text; never passwords);
//!  * `patch` finds a place again in programs that draw their own buttons;
//!  * `phrases` are the exact words that need no model;
//!  * the repeat itself is `tools/act/replay.rs`.
//!
//! Everything stays in `<app_local_data>/recipes/<id>.json` on this computer.

pub mod live;
pub mod patch;
pub mod phrases;
pub mod record;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::agent::consent::{effects_of_label, Effect};
use crate::error::{AppError, AppResult};
use crate::platform::input::Button;
use crate::platform::winmgr::WindowInfo;
use record::{Act, Place, Step, Win};

pub const EVT: &str = "recipes:changed";
const MAX_RECIPES: usize = 200;
const MAX_NAME: usize = 80;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Last {
    pub at: String,
    pub ok: bool,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub id: String,
    pub name: String,
    pub created: String,
    pub wins: Vec<Win>,
    pub steps: Vec<Step>,
    /// How many times something typed was left out.
    #[serde(default)]
    pub hidden: usize,
    #[serde(default)]
    pub runs: u32,
    #[serde(default)]
    pub last: Option<Last>,
}

/// For the list in Settings and for the model.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub created: String,
    pub programs: Vec<String>,
    pub steps: Vec<String>,
    pub hidden: usize,
    pub runs: u32,
    pub last: Option<Last>,
}

/// Lower case, one space, no quotes: names are compared by ear.
pub fn plain(s: &str) -> String {
    s.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn short(s: &str, n: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= n {
        return flat;
    }
    let cut: String = flat.chars().take(n - 1).collect();
    format!("{}…", cut.trim_end())
}

/// «telegram.exe» → «Telegram».
pub fn program(process: &str) -> String {
    let stem = process.strip_suffix(".exe").unwrap_or(process);
    let known = match stem.to_lowercase().as_str() {
        "msedge" => "Edge",
        "explorer" => "Проводник",
        "winword" => "Word",
        "powerpnt" => "PowerPoint",
        "applicationframehost" => "Приложение Windows",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let mut c = stem.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn at_text(at: &Place) -> String {
    if at.name.trim().is_empty() {
        format!("место {},{}", at.x, at.y)
    } else {
        format!("«{}»", short(&at.name, 50))
    }
}

/// A step in words: for the list, the confirmation card and the model.
pub fn describe(step: &Step) -> String {
    let with = |w: &String| {
        if w.is_empty() {
            String::new()
        } else {
            format!(" с {w}")
        }
    };
    match &step.act {
        Act::Click {
            at,
            button,
            count,
            with: w,
        } => {
            let how = match (button, count) {
                (Button::Right, _) => "правой кнопкой",
                (Button::Middle, _) => "средней кнопкой",
                (Button::Back, _) => "кнопкой «назад»",
                (Button::Forward, _) => "кнопкой «вперёд»",
                (_, 2) => "дважды",
                (_, 3) => "трижды",
                _ => "",
            };
            let gap = if how.is_empty() { "" } else { " " };
            format!("нажать{gap}{how} {}{}", at_text(at), with(w))
        }
        Act::Hold {
            at, ms, with: w, ..
        } => format!(
            "держать {} {:.1} с{}",
            at_text(at),
            *ms as f64 / 1000.0,
            with(w)
        ),
        Act::Drag { at, with: w, .. } => format!("перетащить {}{}", at_text(at), with(w)),
        Act::Scroll {
            down,
            right,
            with: w,
            ..
        } => {
            let (way, n) = match (down, right) {
                (d, _) if *d > 0 => ("вниз", *d),
                (d, _) if *d < 0 => ("вверх", -d),
                (_, r) if *r > 0 => ("вправо", *r),
                (_, r) => ("влево", -r),
            };
            format!("прокрутить {way} на {n}{}", with(w))
        }
        Act::Move { at } => format!("навести на {}", at_text(at)),
        Act::Type { text, field } if field.is_empty() => format!("набрать «{}»", short(text, 80)),
        Act::Type { text, field } => {
            format!(
                "набрать «{}» в поле «{}»",
                short(text, 80),
                short(field, 40)
            )
        }
        Act::Secret { field } if field.is_empty() => "спросить скрытый текст".into(),
        Act::Secret { field } => format!("спросить: {}", short(field, 40)),
        Act::Key { keys, times: 1, .. } => format!("клавиши {keys}"),
        Act::Key { keys, times, .. } => format!("клавиши {keys} × {times}"),
        Act::HoldKey { keys, ms } => format!("держать {keys} {:.1} с", *ms as f64 / 1000.0),
    }
}

/// The recorded window as the consent rules see a live one.
pub fn as_window(w: &Win) -> WindowInfo {
    WindowInfo {
        hwnd: 0,
        title: w.title.clone(),
        process: w.process.clone(),
        pid: 0,
        class_name: w.class.clone(),
        state: "normal",
        foreground: true,
        rect: w.rect,
        monitor: String::new(),
    }
}

/// New texts for a run: the number of the text → what to type instead.
pub type Texts = BTreeMap<String, String>;

impl Recipe {
    /// The texts typed during the task, in order: `(number, step, text)`.
    /// A run may replace them.
    pub fn texts(&self) -> Vec<(usize, usize, &str)> {
        self.steps
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match &s.act {
                Act::Type { text, .. } => Some((i, text.as_str())),
                _ => None,
            })
            .enumerate()
            .map(|(n, (i, t))| (n + 1, i, t))
            .collect()
    }

    /// What this task does outside the programs it is done in. Read off the
    /// recording to ask the user before it starts, never to grant anything.
    pub fn effects(&self, full: bool, new: &Texts) -> BTreeSet<Effect> {
        use crate::tools::{key_effects, type_effects};
        let mut out = BTreeSet::new();
        let place = |at: &Place, out: &mut BTreeSet<Effect>| {
            if at.name.trim().is_empty() && !full {
                out.insert(Effect::Confirm);
            }
            out.extend(effects_of_label(&at.name));
        };
        let texts = self.texts();
        for (i, s) in self.steps.iter().enumerate() {
            let w = self.wins.get(s.win).map(as_window);
            match &s.act {
                Act::Click { at, .. } | Act::Hold { at, .. } | Act::Drag { at, .. } => {
                    place(at, &mut out)
                }
                Act::Type { text, .. } => {
                    let own = texts
                        .iter()
                        .find(|(_, step, _)| *step == i)
                        .and_then(|(n, _, _)| new.get(&n.to_string()));
                    out.extend(type_effects(own.unwrap_or(text), w.as_ref(), full));
                }
                Act::Key { keys, on, .. } => {
                    out.extend(key_effects(keys, w.as_ref(), None, full));
                    out.extend(effects_of_label(on));
                }
                Act::HoldKey { keys, .. } => {
                    out.extend(key_effects(keys, w.as_ref(), None, full));
                }
                Act::Scroll { .. } | Act::Move { .. } | Act::Secret { .. } => {}
            }
        }
        out
    }

    pub fn programs(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for s in &self.steps {
            let Some(w) = self.wins.get(s.win).filter(|w| !record::is_shell(w)) else {
                continue;
            };
            let p = program(&w.process);
            if !p.is_empty() && !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    pub fn summary(&self) -> Summary {
        Summary {
            id: self.id.clone(),
            name: self.name.clone(),
            created: self.created.clone(),
            programs: self.programs(),
            steps: self.steps.iter().map(describe).collect(),
            hidden: self.hidden,
            runs: self.runs,
            last: self.last.clone(),
        }
    }
}

/// «1 шаг», «3 шага», «12 шагов».
pub fn steps_word(n: usize) -> String {
    let word = match (n % 10, n % 100) {
        (1, h) if h != 11 => "шаг",
        (2..=4, h) if !(12..=14).contains(&h) => "шага",
        _ => "шагов",
    };
    format!("{n} {word}")
}

pub struct Shelf {
    dir: PathBuf,
    app: Option<AppHandle>,
    /// Newest first.
    list: Mutex<Vec<Arc<Recipe>>>,
}

static SHELF: OnceLock<Shelf> = OnceLock::new();

/// Opens the folder once, at the start of the app.
pub fn open(dir: PathBuf, app: AppHandle) {
    let _ = SHELF.set(Shelf::new(dir, Some(app)));
}

pub fn shelf() -> AppResult<&'static Shelf> {
    SHELF
        .get()
        .ok_or_else(|| AppError::internal("Записанные дела ещё не загружены"))
}

/// Names for the exact phrases; empty until the app has started.
pub fn names() -> Vec<String> {
    SHELF
        .get()
        .map(|s| s.list().iter().map(|r| r.name.clone()).collect())
        .unwrap_or_default()
}

impl Shelf {
    pub fn new(dir: PathBuf, app: Option<AppHandle>) -> Shelf {
        let mut list: Vec<Arc<Recipe>> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
            .filter_map(|f| {
                let text = std::fs::read_to_string(f.path()).ok()?;
                match serde_json::from_str::<Recipe>(&text) {
                    // The file name is what `delete` removes.
                    Ok(r) if f.path().file_stem().is_some_and(|s| *s == *r.id) => Some(Arc::new(r)),
                    _ => {
                        tracing::warn!("a recorded task could not be read and was skipped");
                        None
                    }
                }
            })
            .collect();
        list.sort_by(|a, b| b.created.cmp(&a.created));
        Shelf {
            dir,
            app,
            list: Mutex::new(list),
        }
    }

    pub fn list(&self) -> Vec<Arc<Recipe>> {
        self.list.lock().clone()
    }

    pub fn latest(&self) -> Option<Arc<Recipe>> {
        self.list.lock().first().cloned()
    }

    /// By id, by name, or by the only name that contains these words.
    pub fn find(&self, query: &str) -> Option<Arc<Recipe>> {
        let list = self.list.lock();
        let want = plain(query);
        if want.is_empty() {
            return None;
        }
        if let Some(r) = list
            .iter()
            .find(|r| r.id == query.trim())
            .or_else(|| list.iter().find(|r| plain(&r.name) == want))
        {
            return Some(r.clone());
        }
        let mut like = list.iter().filter(|r| {
            let name = plain(&r.name);
            want.split(' ').all(|w| name.split(' ').any(|n| n == w))
        });
        let one = like.next()?;
        like.next().is_none().then(|| one.clone())
    }

    fn free_name(&self, name: &str) -> String {
        let list = self.list.lock();
        let taken = |n: &str| list.iter().any(|r| plain(&r.name) == plain(n));
        if !taken(name) {
            return name.to_string();
        }
        (2..)
            .map(|i| format!("{name} {i}"))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    pub fn add(
        &self,
        name: Option<&str>,
        wins: Vec<Win>,
        steps: Vec<Step>,
        hidden: usize,
    ) -> AppResult<Arc<Recipe>> {
        if steps.is_empty() {
            return Err(AppError::invalid(
                "Ни одного шага не увидел: запоминать нечего",
            ));
        }
        if self.list.lock().len() >= MAX_RECIPES {
            return Err(AppError::invalid(format!(
                "Уже запомнено {MAX_RECIPES} дел: удали ненужные в настройках"
            )));
        }
        let mut r = Recipe {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name: String::new(),
            created: chrono::Utc::now().to_rfc3339(),
            wins,
            steps,
            hidden,
            runs: 0,
            last: None,
        };
        let own = name.map(|n| short(n, MAX_NAME)).unwrap_or_default();
        let base = if plain(&own).is_empty() {
            match r.programs().first() {
                Some(p) => format!("Дело в {p}"),
                None => "Дело".into(),
            }
        } else {
            own
        };
        r.name = self.free_name(&base);
        let r = Arc::new(r);
        self.write(&r)?;
        self.list.lock().insert(0, r.clone());
        self.changed();
        Ok(r)
    }

    pub fn rename(&self, id: &str, to: &str) -> AppResult<Arc<Recipe>> {
        let to = short(to, MAX_NAME);
        if plain(&to).is_empty() {
            return Err(AppError::invalid("Назови дело словами"));
        }
        if self
            .list
            .lock()
            .iter()
            .any(|r| r.id != id && plain(&r.name) == plain(&to))
        {
            return Err(AppError::invalid(format!("Дело «{to}» уже есть")));
        }
        self.change(id, |r| r.name = to)
    }

    pub fn note_run(&self, id: &str, ok: bool, note: &str) {
        let last = Last {
            at: chrono::Utc::now().to_rfc3339(),
            ok,
            note: short(note, 200),
        };
        let noted = self.change(id, |r| {
            r.runs += 1;
            r.last = Some(last);
        });
        if let Err(e) = noted {
            tracing::warn!("the run of a recorded task was not noted: {e}");
        }
    }

    pub fn delete(&self, id: &str) -> AppResult<Arc<Recipe>> {
        let mut list = self.list.lock();
        let i = list
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| AppError::not_found("Такого дела нет"))?;
        std::fs::remove_file(self.path(&list[i].id))?;
        let r = list.remove(i);
        drop(list);
        self.changed();
        Ok(r)
    }

    fn change(&self, id: &str, with: impl FnOnce(&mut Recipe)) -> AppResult<Arc<Recipe>> {
        let mut list = self.list.lock();
        let slot = list
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| AppError::not_found("Такого дела нет"))?;
        let mut r = Recipe::clone(slot);
        with(&mut r);
        let r = Arc::new(r);
        self.write(&r)?;
        *slot = r.clone();
        drop(list);
        self.changed();
        Ok(r)
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// Whole or not at all: a crash never leaves half a file.
    fn write(&self, r: &Recipe) -> AppResult<()> {
        std::fs::create_dir_all(&self.dir)?;
        let temp = self.dir.join(format!("{}.tmp", r.id));
        std::fs::write(&temp, serde_json::to_vec(r)?)?;
        std::fs::rename(&temp, self.path(&r.id))?;
        Ok(())
    }

    fn changed(&self) {
        if let Some(app) = &self.app {
            let _ = app.emit(EVT, ());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn step(act: Act) -> Step {
        Step {
            win: 0,
            pause: 0,
            act,
        }
    }

    fn click(name: &str) -> Step {
        step(Act::Click {
            at: Place {
                x: 10,
                y: 20,
                name: name.into(),
                role: "button".into(),
                ..Place::default()
            },
            button: Button::Left,
            count: 1,
            with: String::new(),
        })
    }

    fn typed(text: &str) -> Step {
        step(Act::Type {
            text: text.into(),
            field: String::new(),
        })
    }

    fn win(process: &str) -> Win {
        Win {
            process: process.into(),
            title: "Окно".into(),
            ..Win::default()
        }
    }

    fn folder() -> PathBuf {
        std::env::temp_dir().join(format!("jarvis-recipes-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn a_task_is_kept_found_renamed_and_removed() {
        let dir = folder();
        let shelf = Shelf::new(dir.clone(), None);
        let a = shelf
            .add(None, vec![win("telegram.exe")], vec![click("Пост")], 0)
            .unwrap();
        let b = shelf
            .add(None, vec![win("telegram.exe")], vec![click("Пост")], 0)
            .unwrap();
        assert_eq!(
            (a.name.as_str(), b.name.as_str()),
            ("Дело в Telegram", "Дело в Telegram 2")
        );
        shelf.rename(&a.id, "Пост в канал").unwrap();
        assert!(shelf.rename(&b.id, "пост в КАНАЛ").is_err());
        shelf.note_run(&a.id, true, "Готово");
        // The same after a restart.
        let again = Shelf::new(dir.clone(), None);
        assert_eq!(again.latest().unwrap().id, b.id);
        assert_eq!(again.find("«Пост в канал»").unwrap().runs, 1);
        assert_eq!(again.find("канал").unwrap().id, a.id);
        assert!(again.find("дело").is_some());
        assert!(again.find("отчёт").is_none());
        again.delete(&a.id).unwrap();
        assert!(Shelf::new(dir.clone(), None).find("канал").is_none());
        assert!(shelf.add(None, vec![], vec![], 0).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn recipe(process: &str, steps: Vec<Step>) -> Recipe {
        Recipe {
            id: "1".into(),
            name: "Дело".into(),
            created: String::new(),
            wins: vec![win(process)],
            steps,
            hidden: 0,
            runs: 0,
            last: None,
        }
    }

    #[test]
    fn what_a_task_does_is_known_before_it_starts() {
        let enter = || {
            step(Act::Key {
                keys: "enter".into(),
                times: 1,
                on: String::new(),
                said: String::new(),
            })
        };
        let none = Texts::new();
        let send = BTreeSet::from([Effect::Send]);
        let post = recipe("telegram.exe", vec![typed("Привет"), enter()]);
        assert_eq!(post.effects(true, &none), send);
        assert_eq!(
            recipe("chrome.exe", vec![click("Опубликовать")]).effects(true, &none),
            send
        );
        assert_eq!(
            recipe("chrome.exe", vec![click("Оплатить")]).effects(true, &none),
            BTreeSet::from([Effect::Pay])
        );
        let quiet = recipe("blender.exe", vec![click("")]);
        assert!(quiet.effects(true, &none).is_empty());
        // Without full control a nameless place is asked about once.
        assert_eq!(
            quiet.effects(false, &none),
            BTreeSet::from([Effect::Confirm])
        );
        // A new text with a line break sends by itself.
        let draft = recipe("telegram.exe", vec![typed("Привет")]);
        assert!(draft.effects(true, &none).is_empty());
        let two = Texts::from([("1".to_string(), "раз\nдва".to_string())]);
        assert_eq!(draft.effects(true, &two), send);
    }

    #[test]
    fn steps_are_told_in_words() {
        assert_eq!(describe(&click("Сохранить")), "нажать «Сохранить»");
        assert_eq!(describe(&click("")), "нажать место 10,20");
        assert_eq!(describe(&typed("Привет")), "набрать «Привет»");
        assert_eq!(steps_word(1), "1 шаг");
        assert_eq!(steps_word(12), "12 шагов");
        assert_eq!(steps_word(23), "23 шага");
        assert_eq!(program("telegram.exe"), "Telegram");
    }
}
