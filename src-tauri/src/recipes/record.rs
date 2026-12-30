//! Turns what the user's hand does into steps that can be done again.
//! No Windows calls here: what is on screen comes through [`Eyes`].

use serde::{Deserialize, Serialize};

use super::patch::Patch;
use crate::platform::display::Rect;
use crate::platform::hand::{chord_parts, key_name, modifier_name, simplify, Button, Hand, Seen};

/// The hand has rested this long: worth looking at what is under it, so that
/// the picture is taken before the click changes anything.
pub const REST: u64 = 70;
const DOUBLE: u64 = 500;
const LONG: u64 = 700;
const FAR: f64 = 7.0;
const MAX_PAUSE: u64 = 3000;
pub const MAX_STEPS: usize = 400;

/// A window the task goes through.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Win {
    pub process: String,
    pub title: String,
    pub class: String,
    pub exe: String,
    pub rect: Rect,
    pub maximized: bool,
    /// A menu, a drop-down, the taskbar: found by its class, never focused.
    pub popup: bool,
    /// The page open in it when the task got there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Where a click went: a named control, a small picture, a place in the window.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<Patch>,
    /// In the middle of a gesture (an object follows the mouse) or over a
    /// view that never looks the same: go by the place alone.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub loose: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Act {
    Click {
        at: Place,
        button: Button,
        count: u32,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        with: String,
    },
    Hold {
        at: Place,
        button: Button,
        ms: u64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        with: String,
    },
    Drag {
        at: Place,
        /// The points after the first, in the same window as `at`.
        path: Vec<(i32, i32)>,
        /// Where it ends, when that is another window.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<(usize, i32, i32)>,
        button: Button,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        with: String,
    },
    Scroll {
        at: Place,
        down: i32,
        right: i32,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        with: String,
    },
    Move {
        at: Place,
    },
    Type {
        text: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        field: String,
    },
    /// Typed, and not kept: a password, a card number.
    Secret {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        field: String,
    },
    Key {
        keys: String,
        times: u32,
        /// The button that was in focus.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        on: String,
        /// What it would type; never saved.
        #[serde(skip)]
        said: String,
    },
    HoldKey {
        keys: String,
        ms: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub win: usize,
    /// How long the user waited before it.
    pub pause: u64,
    #[serde(flatten)]
    pub act: Act,
}

/// What is under a point.
#[derive(Debug, Clone, Default)]
pub struct Spot {
    /// One of Jarvis's own windows: not a part of the task.
    pub own: bool,
    pub hwnd: i64,
    pub win: Win,
    pub name: String,
    pub role: String,
    pub password: bool,
    pub patch: Option<Patch>,
}

/// Where the keys go.
#[derive(Debug, Clone, Default)]
pub struct Focus {
    pub own: bool,
    pub hwnd: i64,
    pub win: Win,
    /// Keys here are text, not commands of the program.
    pub text: bool,
    /// What is typed here must not be kept.
    pub secret: bool,
    pub name: String,
}

pub trait Eyes {
    fn look(&mut self, x: i32, y: i32) -> Spot;
    fn focus(&mut self) -> Focus;
    fn url(&mut self, hwnd: i64) -> Option<String>;
}

struct Burst {
    text: String,
    secret: bool,
    focus: Focus,
    began: u64,
    checked: u64,
}

struct Press {
    spot: Spot,
    button: Button,
    at: u64,
    path: Vec<(i32, i32)>,
    with: String,
}

struct Wheel {
    spot: Spot,
    x: i32,
    y: i32,
    down: i32,
    right: i32,
    with: String,
    began: u64,
    last: u64,
}

#[derive(Default)]
pub struct Recorder {
    pub wins: Vec<Win>,
    hwnds: Vec<i64>,
    pub steps: Vec<Step>,
    /// When the last step ended.
    ended: u64,
    mods: Vec<&'static str>,
    /// Win was pressed and nothing else yet: it opens Start.
    lone_win: bool,
    burst: Option<Burst>,
    press: Option<Press>,
    wheel: Option<Wheel>,
    hand: Option<(i32, i32)>,
    moved_at: u64,
    /// What the hand rests on, as long as nothing has happened since.
    rest: Option<((i32, i32), Spot)>,
    /// A menu item the hand waited on: it may have opened a submenu.
    menu: Option<(usize, Place, u64)>,
    /// Keys went to a program that takes them as commands.
    canvas: bool,
    last_click: Option<(u64, i32, i32)>,
    /// A command key still down: `(vk, since)`.
    down: Option<(u16, u64)>,
    space: bool,
    focus: Option<(u64, Focus)>,
    /// Something typed was left out on purpose.
    pub hidden: usize,
}

/// A bank card by its check digit.
fn is_card(text: &str) -> bool {
    let d: Vec<u32> = text
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .map_while(|c| c.to_digit(10))
        .collect();
    let digits = text.chars().filter(|c| c.is_alphanumeric()).count();
    if d.len() != digits || !(13..=19).contains(&d.len()) {
        return false;
    }
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &n)| match i % 2 {
            1 if n * 2 > 9 => n * 2 - 9,
            1 => n * 2,
            _ => n,
        })
        .sum();
    sum % 10 == 0
}

/// The name of a field that asks for something nobody else should have.
pub fn asks_secret(field: &str) -> bool {
    let f = field.to_lowercase();
    let whole = |w: &str| f.split(|c: char| !c.is_alphanumeric()).any(|x| x == w);
    [
        "парол",
        "password",
        "passcode",
        "passphrase",
        "секрет",
        "secret",
        "api key",
        "токен",
        "token",
        "номер карты",
        "card number",
        "код из",
        "код подтв",
        "verification",
        "одноразов",
        "one-time",
        "recovery",
    ]
    .iter()
    .any(|w| f.contains(w))
        || ["cvv", "cvc", "pin", "пин", "otp", "2fa", "код"]
            .iter()
            .any(|w| whole(w))
}

/// Start, the taskbar, the window switcher: ways to get to a program.
pub fn is_shell(w: &Win) -> bool {
    let p = w.process.to_lowercase();
    p.starts_with("searchhost")
        || p.starts_with("startmenuexperience")
        || matches!(
            w.class.as_str(),
            "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "TaskListThumbnailWnd"
                | "XamlExplorerHostIslandWindow"
                | "MultitaskingViewFrame"
                | "TaskSwitcherWnd"
        )
}

fn switches_window(keys: &str) -> bool {
    let k = chord_parts(keys);
    let has = |n: &str| k.iter().any(|p| p == n);
    k == ["win"] || (has("alt") || has("win")) && has("tab") || {
        k.len() == 2 && k[0] == "win" && k[1].chars().all(|c| c.is_ascii_digit())
    }
}

/// A password rather than words: one piece of letters mixed with digits or
/// signs.
fn like_password(text: &str) -> bool {
    let t = text.trim();
    !t.contains(' ') && t.chars().any(char::is_alphabetic) && t.chars().any(|c| !c.is_alphabetic())
}

/// A program that does not say where its focus is: single keys may be its
/// commands (G, X, 5 in Blender) or a text. Many letters in a row at typing
/// speed are a text.
fn whole_words(steps: Vec<Step>) -> (Vec<Step>, usize) {
    let said = |s: &Step| match &s.act {
        Act::Key { said, .. } if !said.is_empty() => Some(said.clone()),
        _ => None,
    };
    let mut out: Vec<Step> = Vec::with_capacity(steps.len());
    let mut hidden = 0;
    let mut i = 0;
    while i < steps.len() {
        let mut end = i;
        let mut text = String::new();
        while let Some(t) = steps.get(end).and_then(said) {
            if end > i && (steps[end].pause > 700 || steps[end].win != steps[i].win) {
                break;
            }
            text.push_str(&t);
            end += 1;
        }
        if text.chars().filter(|c| c.is_alphabetic()).count() < 6 {
            let end = end.max(i + 1);
            out.extend_from_slice(&steps[i..end]);
            i = end;
            continue;
        }
        let field = String::new();
        let act = if like_password(&text) || is_card(&text) {
            hidden += 1;
            Act::Secret { field }
        } else {
            Act::Type { text, field }
        };
        out.push(Step {
            act,
            ..steps[i].clone()
        });
        i = end;
    }
    (out, hidden)
}

impl Recorder {
    fn win(&mut self, hwnd: i64, win: &Win, eyes: &mut dyn Eyes) -> usize {
        if let Some(i) = self
            .hwnds
            .iter()
            .zip(&self.wins)
            .position(|(h, w)| *h == hwnd && w.class == win.class)
        {
            return i;
        }
        let mut win = win.clone();
        win.url = eyes.url(hwnd);
        self.hwnds.push(hwnd);
        self.wins.push(win);
        self.wins.len() - 1
    }

    fn push(&mut self, win: usize, began: u64, now: u64, act: Act) {
        if self.steps.len() >= MAX_STEPS {
            return;
        }
        let pause = if self.steps.is_empty() {
            0
        } else {
            began.saturating_sub(self.ended).min(MAX_PAUSE)
        };
        self.ended = now;
        self.steps.push(Step { win, pause, act });
    }

    fn place(spot: &Spot, x: i32, y: i32) -> Place {
        let r = spot.win.rect;
        Place {
            x: x - r.x,
            y: y - r.y,
            name: spot.name.trim().chars().take(200).collect(),
            role: spot.role.clone(),
            patch: spot.patch.clone(),
            loose: false,
        }
    }

    fn held(&mut self) -> String {
        self.lone_win = false;
        let mut out: Vec<&str> = ["ctrl", "shift", "alt"]
            .into_iter()
            .filter(|m| self.mods.contains(m))
            .collect();
        if self.space {
            // It was held for this, not pressed for its own sake.
            if matches!(self.steps.last(), Some(Step { act: Act::Key { keys, .. }, .. }) if keys == "space")
            {
                self.steps.pop();
            }
            self.down = None;
            out.push("space");
        }
        out.join("+")
    }

    pub fn feed(&mut self, seen: &Seen, now: u64, eyes: &mut dyn Eyes) {
        let at = seen.at;
        match &seen.what {
            Hand::Move { x, y } => {
                if self.hand != Some((*x, *y)) {
                    self.hand = Some((*x, *y));
                    self.moved_at = at;
                }
                if let Some(p) = &mut self.press {
                    p.path.push((*x, *y));
                }
            }
            Hand::Button {
                button,
                down: true,
                x,
                y,
            } => {
                self.flush_wheel(eyes);
                self.flush_text(at, eyes);
                self.hand = Some((*x, *y));
                let rest = self
                    .rest
                    .take()
                    .filter(|((rx, ry), _)| f64::from(rx - x).hypot(f64::from(ry - y)) <= 3.0);
                let spot = match rest {
                    Some((_, s)) => s,
                    None => eyes.look(*x, *y),
                };
                self.focus = None;
                if spot.own {
                    self.left_for_jarvis(at);
                    self.press = None;
                    return;
                }
                let with = self.held();
                self.press = Some(Press {
                    spot,
                    button: *button,
                    at,
                    path: vec![(*x, *y)],
                    with,
                });
            }
            Hand::Button { button, x, y, .. } => {
                if self.press.as_ref().is_some_and(|p| p.button == *button) {
                    let p = self.press.take().expect("checked");
                    self.released(p, (*x, *y), at, eyes);
                }
            }
            Hand::Wheel { down, right, x, y } => {
                self.flush_text(at, eyes);
                let with = self.held();
                let same = self.wheel.as_ref().is_some_and(|w| {
                    at.saturating_sub(w.last) < 700
                        && w.with == with
                        && i64::from(w.down) * i64::from(*down) >= 0
                        && i64::from(w.right) * i64::from(*right) >= 0
                });
                if !same {
                    self.flush_wheel(eyes);
                    let spot = eyes.look(*x, *y);
                    if spot.own {
                        return;
                    }
                    self.wheel = Some(Wheel {
                        spot,
                        x: *x,
                        y: *y,
                        down: 0,
                        right: 0,
                        with,
                        began: at,
                        last: at,
                    });
                }
                if let Some(w) = &mut self.wheel {
                    w.down += down;
                    w.right += right;
                    w.last = at;
                }
                self.rest = None;
            }
            Hand::Key { vk, down, text } => self.key(*vk, *down, text.as_deref(), at, now, eyes),
        }
    }

    /// Nothing has come for a while.
    pub fn idle(&mut self, now: u64, eyes: &mut dyn Eyes) {
        if self.wheel.as_ref().is_some_and(|w| now > w.last + 700) {
            self.flush_wheel(eyes);
        }
        let Some(at) = self.hand.filter(|_| self.press.is_none()) else {
            return;
        };
        if now < self.moved_at + REST || self.rest.as_ref().is_some_and(|(r, _)| *r == at) {
            return;
        }
        let spot = eyes.look(at.0, at.1);
        if spot.role == "menuitem" && !spot.own && !spot.name.is_empty() {
            let place = Self::place(&spot, at.0, at.1);
            let i = self.win(spot.hwnd, &spot.win.clone(), eyes);
            self.menu = Some((i, place, now));
        }
        self.rest = Some((at, spot));
    }

    fn released(&mut self, p: Press, end: (i32, i32), at: u64, eyes: &mut dyn Eyes) {
        let from = p.path[0];
        let i = self.win(p.spot.hwnd, &p.spot.win, eyes);
        let mut place = Self::place(&p.spot, from.0, from.1);
        // Blender: G, the object follows the mouse, a click puts it down.
        place.loose = std::mem::take(&mut self.canvas);
        // The hand waited on another menu item first: that opened this one.
        if let Some((w, m, _)) = self.menu.take() {
            if place.role == "menuitem" && m.name != place.name {
                self.push(w, p.at, p.at, Act::Move { at: m });
            }
        }
        let far = p
            .path
            .iter()
            .chain([&end])
            .map(|q| f64::from(q.0 - from.0).hypot(f64::from(q.1 - from.1)))
            .fold(0.0, f64::max);
        if far >= FAR {
            let mut path = p.path.clone();
            path.push(end);
            let mut slack = 2.5;
            let mut line = simplify(&path, slack);
            while line.len() > 50 {
                slack *= 1.6;
                line = simplify(&path, slack);
            }
            let r = p.spot.win.rect;
            // The picture under a view being turned is never the same twice.
            place.loose |= p.button != Button::Left;
            let goal = eyes.look(end.0, end.1);
            let into = if goal.own || goal.hwnd == p.spot.hwnd || goal.hwnd == 0 {
                None
            } else {
                let g = goal.win.rect;
                let w = self.win(goal.hwnd, &goal.win, eyes);
                Some((w, end.0 - g.x, end.1 - g.y))
            };
            let act = Act::Drag {
                at: place,
                path: line[1..].iter().map(|q| (q.0 - r.x, q.1 - r.y)).collect(),
                into,
                button: p.button,
                with: p.with,
            };
            self.last_click = None;
            self.push(i, p.at, at, act);
            return;
        }
        if at.saturating_sub(p.at) >= LONG {
            let act = Act::Hold {
                at: place,
                button: p.button,
                ms: at - p.at,
                with: p.with,
            };
            self.last_click = None;
            self.push(i, p.at, at, act);
            return;
        }
        let again = self.last_click.is_some_and(|(t, x, y)| {
            p.at.saturating_sub(t) <= DOUBLE && (x - from.0).abs() <= 4 && (y - from.1).abs() <= 4
        });
        self.last_click = Some((p.at, from.0, from.1));
        if again {
            if let Some(Step {
                win,
                act:
                    Act::Click {
                        button,
                        count,
                        with,
                        ..
                    },
                ..
            }) = self.steps.last_mut()
            {
                if *win == i && *button == p.button && *with == p.with && *count < 3 {
                    *count += 1;
                    self.ended = at;
                    return;
                }
            }
        }
        let act = Act::Click {
            at: place,
            button: p.button,
            count: 1,
            with: p.with,
        };
        self.push(i, p.at, at, act);
    }

    fn flush_wheel(&mut self, eyes: &mut dyn Eyes) {
        let Some(w) = self.wheel.take() else {
            return;
        };
        // A touchpad sends crumbs of a notch; any scroll is at least one.
        let notches = |n: i32| match (f64::from(n) / 120.0).round() as i32 {
            0 => n.signum(),
            k => k,
        };
        let (down, right) = (notches(w.down), notches(w.right));
        if down == 0 && right == 0 {
            return;
        }
        let i = self.win(w.spot.hwnd, &w.spot.win, eyes);
        let mut at = Self::place(&w.spot, w.x, w.y);
        at.loose = true;
        at.patch = None;
        let act = Act::Scroll {
            at,
            down,
            right,
            with: w.with,
        };
        self.push(i, w.began, w.last, act);
    }

    fn flush_text(&mut self, at: u64, eyes: &mut dyn Eyes) {
        let Some(b) = self.burst.take() else {
            return;
        };
        if b.text.is_empty() && !b.secret {
            return;
        }
        let i = self.win(b.focus.hwnd, &b.focus.win, eyes);
        let field: String = b.focus.name.trim().chars().take(80).collect();
        let act = if b.secret || is_card(&b.text) || asks_secret(&field) {
            self.hidden += 1;
            Act::Secret { field }
        } else {
            Act::Type {
                text: b.text,
                field,
            }
        };
        self.push(i, b.began, at, act);
    }

    fn focus_now(&mut self, at: u64, eyes: &mut dyn Eyes) -> Focus {
        if let Some((t, f)) = &self.focus {
            if at.saturating_sub(*t) < 400 {
                return f.clone();
            }
        }
        let f = eyes.focus();
        self.focus = Some((at, f.clone()));
        f
    }

    /// The user turned to Jarvis: the shortcut that opened it is not a step.
    fn left_for_jarvis(&mut self, at: u64) {
        if let Some(Step {
            act: Act::Key { keys, .. },
            ..
        }) = self.steps.last()
        {
            if keys.contains('+') && at.saturating_sub(self.ended) < 2500 {
                self.steps.pop();
            }
        }
    }

    fn key(
        &mut self,
        vk: u16,
        down: bool,
        text: Option<&str>,
        at: u64,
        now: u64,
        eyes: &mut dyn Eyes,
    ) {
        if let Some(m) = modifier_name(vk) {
            if down {
                if !self.mods.contains(&m) {
                    self.mods.push(m);
                    self.lone_win = m == "win" && self.mods.len() == 1;
                }
            } else {
                self.mods.retain(|x| *x != m);
                if m == "win" && std::mem::take(&mut self.lone_win) {
                    self.flush_text(at, eyes);
                    self.command("win".into(), at, eyes);
                }
            }
            return;
        }
        let Some(name) = key_name(vk) else {
            // Text from another program (dictation, the emoji panel).
            if let (true, Some(t)) = (down, text) {
                self.typed(t, at, now, eyes);
            }
            return;
        };
        if !down {
            if vk == 0x20 {
                self.space = false;
            }
            if let Some((v, since)) = self.down.take_if(|(v, _)| *v == vk) {
                let ms = at.saturating_sub(since);
                if ms >= 500 {
                    if let Some(Step { act, .. }) = self.steps.last_mut() {
                        if matches!(act, Act::Key { keys, .. } if key_name(v).as_ref() == Some(keys))
                        {
                            *act = Act::HoldKey { keys: name, ms };
                        }
                    }
                }
                self.ended = at;
            }
            return;
        }
        self.lone_win = false;
        let has = |m: &str| self.mods.contains(&m);
        let (ctrl, alt, win, shift) = (has("ctrl"), has("alt"), has("win"), has("shift"));
        // AltGr is Ctrl+Alt and types letters.
        let chord = win || (ctrl != alt) || ctrl && alt && text.is_none();
        if chord {
            // Changing the keyboard's language is not a step.
            if win && name == "space" {
                return;
            }
            self.flush_text(at, eyes);
            let mut keys: Vec<&str> = ["ctrl", "alt", "shift", "win"]
                .into_iter()
                .filter(|m| self.mods.contains(m))
                .collect();
            keys.push(&name);
            let keys = keys.join("+");
            self.focus = None;
            self.command(keys, at, eyes);
            return;
        }
        // Held down it repeats itself.
        if self.down.is_some_and(|(v, _)| v == vk) {
            return;
        }
        if let Some(t) = text.filter(|t| !t.is_empty()) {
            if self.burst.is_some() || self.focus_now(at, eyes).text {
                self.typed(t, at, now, eyes);
                return;
            }
            let keys = if shift { format!("shift+{name}") } else { name };
            self.space |= vk == 0x20;
            self.down = Some((vk, at));
            let f = self.focus_now(at, eyes);
            if f.own {
                self.down = None;
                self.left_for_jarvis(at);
                return;
            }
            let i = self.win(f.hwnd, &f.win, eyes);
            self.follow_hand(i, at);
            let on = if vk == 0x20 { f.name } else { String::new() };
            let act = Act::Key {
                keys,
                times: 1,
                on,
                said: t.into(),
            };
            self.push(i, at, at, act);
            self.canvas = true;
            return;
        }
        if name == "backspace" {
            if let Some(b) = &mut self.burst {
                if b.text.pop().is_some() || b.secret {
                    return;
                }
            }
        }
        self.flush_text(at, eyes);
        let keys = if shift { format!("shift+{name}") } else { name };
        self.command(keys, at, eyes);
        // Tab and Enter may move the focus.
        self.focus = None;
    }

    /// Commands act where the cursor is: Blender's G takes hold from there.
    fn follow_hand(&mut self, win: usize, at: u64) {
        let Some((x, y)) = self.hand else { return };
        if self.moved_at <= self.ended && !self.steps.is_empty() {
            return;
        }
        let r = self.wins[win].rect;
        if r.contains(x, y) {
            let place = Place {
                x: x - r.x,
                y: y - r.y,
                loose: true,
                ..Place::default()
            };
            self.push(win, at, at, Act::Move { at: place });
        }
    }

    fn command(&mut self, keys: String, at: u64, eyes: &mut dyn Eyes) {
        self.rest = None;
        if let Some(Step {
            act: Act::Key { keys: k, times, .. },
            ..
        }) = self.steps.last_mut()
        {
            if *k == keys && *times < 200 && at.saturating_sub(self.ended) < 600 {
                *times += 1;
                self.ended = at;
                return;
            }
        }
        let f = self.focus_now(at, eyes);
        if f.own {
            self.left_for_jarvis(at);
            return;
        }
        let i = self.win(f.hwnd, &f.win, eyes);
        let presses = matches!(keys.as_str(), "enter" | "space");
        let on = if presses && !f.text {
            f.name.trim().chars().take(80).collect()
        } else {
            String::new()
        };
        let act = Act::Key {
            keys,
            times: 1,
            on,
            said: String::new(),
        };
        self.push(i, at, at, act);
    }

    fn typed(&mut self, t: &str, at: u64, now: u64, eyes: &mut dyn Eyes) {
        self.rest = None;
        // So far behind that the focus may have been elsewhere: say nothing
        // of what was typed.
        let late = now.saturating_sub(at) > 600;
        let stale = self
            .burst
            .as_ref()
            .is_none_or(|b| at.saturating_sub(b.checked) > 400);
        if stale {
            self.focus = None;
            let f = self.focus_now(at, eyes);
            if f.own {
                self.burst = None;
                self.left_for_jarvis(at);
                return;
            }
            if self.burst.as_ref().is_some_and(|b| b.focus.hwnd != f.hwnd) {
                self.flush_text(at, eyes);
            }
            let secret = f.secret || late;
            match &mut self.burst {
                Some(b) => {
                    b.secret |= secret;
                    b.checked = at;
                }
                None => {
                    self.burst = Some(Burst {
                        text: String::new(),
                        secret,
                        focus: f,
                        began: at,
                        checked: at,
                    });
                }
            }
        }
        if let Some(b) = &mut self.burst {
            if b.secret || late {
                b.secret = true;
                b.text.clear();
            } else {
                b.text.push_str(t);
            }
        }
    }

    /// The task is over. Leaves out how the user got from window to window:
    /// the repeat brings the right one up by itself.
    pub fn finish(mut self, now: u64, eyes: &mut dyn Eyes) -> (Vec<Win>, Vec<Step>, usize) {
        self.flush_wheel(eyes);
        self.flush_text(now, eyes);
        let shell = |s: &Step| {
            is_shell(&self.wins[s.win])
                || matches!(&s.act, Act::Key { keys, .. } if switches_window(keys))
        };
        let mut out: Vec<Step> = Vec::new();
        let mut i = 0;
        while i < self.steps.len() {
            if !shell(&self.steps[i]) {
                out.push(self.steps[i].clone());
                i += 1;
                continue;
            }
            let end = (i..self.steps.len())
                .find(|&j| !shell(&self.steps[j]))
                .unwrap_or(self.steps.len());
            let next = self.steps.get(end).map(|s| s.win);
            let before = out.last().map(|s| s.win);
            if next.is_none() || next == before {
                out.extend_from_slice(&self.steps[i..end]);
            }
            i = end;
        }
        let (out, hidden) = whole_words(out);
        (self.wins, out, self.hidden + hidden)
    }
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
