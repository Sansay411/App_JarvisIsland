//! `computer_do`: a short script for the screen, run line by line without a
//! model step in between. Every line is looked up on the live window, checked
//! against what the user asked for, done, and read back; the first line that
//! does not work out stops the script, and the model gets what happened, why,
//! and what is on screen now.
//!
//! Names are found through UI Automation and, where a program draws its own
//! controls, through the text on screen, so it needs no vision model.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::screen::{self, CaptureMapping};
use tauri::Manager;

use super::{apps, control, handler, object, parse, Risk, Tool, ToolCtx, ToolOutput};
use crate::agent::consent::{effects_of_label, Effect, Grants};
use crate::error::{AppError, AppResult};
use crate::mcp::{Hub, SecretFieldPrompt, SecretPromptPayload};
use crate::platform::display::Rect;
use crate::platform::uia::{ElementInfo, ElementQuery, Snapshot};
use crate::platform::{self, input, uia, winmgr};
use crate::screen_text;

pub mod replay;

const MAX_LINES: usize = 40;
/// A named control gets this long to appear: windows and pages load.
const PRESS_WAIT: Duration = Duration::from_secs(6);
/// Text on screen is read only when the control list has not helped so far.
const OCR_AFTER: Duration = Duration::from_millis(900);
const POLL: Duration = Duration::from_millis(180);
/// The user is moving the mouse: wait for a pause at most this long.
const YIELD_MAX: Duration = Duration::from_secs(8);
const ELEMENTS_CHARS: usize = 2200;
/// How long the island waits for a password or a code.
const SECRET_WAIT: Duration = Duration::from_secs(150);

/// How a control is clicked: which button, how many times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    Once,
    Twice,
    Thrice,
    Right,
    Middle,
    Back,
    Forward,
}

impl Press {
    fn by_hand(self) -> (input::Button, u32) {
        match self {
            Press::Once => (input::Button::Left, 1),
            Press::Twice => (input::Button::Left, 2),
            Press::Thrice => (input::Button::Left, 3),
            Press::Right => (input::Button::Right, 1),
            Press::Middle => (input::Button::Middle, 1),
            Press::Back => (input::Button::Back, 1),
            Press::Forward => (input::Button::Forward, 1),
        }
    }

    /// `right_click` and `right_press` → right.
    fn of(verb: &str) -> Option<Press> {
        Some(
            match verb
                .strip_suffix("_click")
                .or(verb.strip_suffix("_press"))?
            {
                "double" => Press::Twice,
                "triple" => Press::Thrice,
                "right" => Press::Right,
                "middle" => Press::Middle,
                "back" => Press::Back,
                "forward" => Press::Forward,
                _ => return None,
            },
        )
    }
}

/// Where a gesture begins, passes or ends.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Target {
    At(f64, f64),
    Named(String),
    /// Where the cursor is now.
    Here,
}

/// What fingers do on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Fingers {
    Tap,
    /// Apart when more than one, together when less.
    Pinch(f64),
    Turn(f64),
    Swipe {
        dx: i32,
        dy: i32,
        fingers: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Line {
    Open(String),
    Focus(String),
    Press {
        name: String,
        role: Option<String>,
        how: Press,
    },
    Type {
        field: Option<String>,
        text: String,
    },
    Key(String),
    Click {
        at: Target,
        how: Press,
    },
    /// Through every point with the button down; `curve` draws a smooth line.
    Drag {
        path: Vec<Target>,
        curve: bool,
        button: input::Button,
    },
    Scroll {
        down: i32,
        right: i32,
        at: Option<Target>,
    },
    /// The cursor goes there and stays.
    Move(Target),
    Nudge(i32, i32),
    /// A long press.
    Hold {
        at: Target,
        ms: u64,
    },
    HoldKey(String, u64),
    /// Keys kept down until `up` or the end of the script.
    Down(String),
    Up(String),
    Touch {
        at: Target,
        what: Fingers,
    },
    /// A pointer line with keys held while it is made.
    With(String, Box<Line>),
    /// Puts text in through the clipboard: long texts, SVG, tables.
    Paste(Option<String>),
    Wait(u64),
    WaitFor {
        text: String,
        secs: u64,
    },
    /// Something only the user knows: asked on the island, typed here, never
    /// shown to the model.
    Secret {
        field: Option<String>,
        code: bool,
    },
}

impl Line {
    /// The line without the keys held for it.
    fn bare(&self) -> &Line {
        match self {
            Line::With(_, inner) => inner,
            line => line,
        }
    }
}

/// A word, or a quoted string with `\n`, `\"` and `\\` inside.
#[derive(Debug, PartialEq)]
enum Token {
    Word(String),
    Quoted(String),
}

impl Token {
    fn text(&self) -> &str {
        match self {
            Token::Word(s) | Token::Quoted(s) => s,
        }
    }
}

fn tokens(line: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let close = match c {
            '"' => Some('"'),
            '«' => Some('»'),
            '“' => Some('”'),
            _ => None,
        };
        let mut s = String::new();
        if let Some(close) = close {
            chars.next();
            loop {
                match chars.next() {
                    None => return Err("не закрыта кавычка".into()),
                    Some(c) if c == close => break,
                    Some('\\') => match chars.peek() {
                        Some('n') => {
                            chars.next();
                            s.push('\n');
                        }
                        Some('t') => {
                            chars.next();
                            s.push('\t');
                        }
                        Some(&c) if c == '\\' || c == close => {
                            chars.next();
                            s.push(c);
                        }
                        // A Windows path keeps its backslashes.
                        _ => s.push('\\'),
                    },
                    Some(c) => s.push(c),
                }
            }
            out.push(Token::Quoted(s));
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                s.push(c);
                chars.next();
            }
            out.push(Token::Word(s));
        }
    }
    Ok(out)
}

/// Points and names in a row: `10 20 300 40`, `"Слой 1" "Группа"`.
fn targets(t: &[Token]) -> Result<Vec<Target>, String> {
    let mut out = Vec::new();
    let mut t = t.iter();
    while let Some(first) = t.next() {
        if let Token::Quoted(name) = first {
            if name.trim().is_empty() {
                return Err("пустое название".into());
            }
            out.push(Target::Named(name.clone()));
            continue;
        }
        let num = |t: &Token| t.text().trim_end_matches(',').parse::<f64>().ok();
        match (num(first), t.next().and_then(num)) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => out.push(Target::At(x, y)),
            _ => return Err("нужны пары чисел X Y или названия в кавычках".into()),
        }
    }
    Ok(out)
}

fn one_target(t: &[Token]) -> Result<Target, String> {
    match targets(t)?.as_slice() {
        [] => Ok(Target::Here),
        [one] => Ok(one.clone()),
        _ => Err("нужно одно место: X Y или название в кавычках".into()),
    }
}

/// Keys that may be held during a click or a drag.
fn held_with(chord: &str) -> Result<String, String> {
    let parts = input::chord_parts(chord);
    let fits = |p: &String| matches!(p.as_str(), "ctrl" | "shift" | "alt" | "space");
    if parts.is_empty() || !parts.iter().all(fits) {
        return Err("with: только ctrl, shift, alt, space и их сочетания".into());
    }
    Ok(parts.join("+"))
}

pub(crate) fn parse_line(line: &str) -> Result<Line, String> {
    let t = tokens(line)?;
    // «click 10 20 with ctrl+shift»: the same for every pointer line.
    if let [head @ .., Token::Word(w), Token::Word(keys)] = t.as_slice() {
        if w == "with" && !head.is_empty() {
            let inner = parse_tokens(head)?;
            return match inner {
                Line::Click { .. }
                | Line::Press { .. }
                | Line::Drag { .. }
                | Line::Scroll { .. }
                | Line::Hold { .. } => Ok(Line::With(held_with(keys)?, Box::new(inner))),
                _ => Err("with подходит к click, press, drag, draw, scroll и hold".into()),
            };
        }
    }
    parse_tokens(&t)
}

fn is_chord(s: &str) -> bool {
    let held = input::chord_parts(s).into_iter().next();
    s.contains('+')
        && !s.contains(char::is_whitespace)
        && held.is_some_and(|h| matches!(h.as_str(), "ctrl" | "shift" | "alt" | "win"))
        && input::check_chord(s).is_ok()
}

/// `key_enter`: the third lesson writes the key like this after a message
/// (2027-01-01), and the whole script was refused for it.
fn joined_key(word: &str) -> Option<&str> {
    word.strip_prefix("key_")
        .filter(|key| input::check_chord(key).is_ok())
}

fn parse_tokens(t: &[Token]) -> Result<Line, String> {
    let Some(verb) = t.first().map(|v| v.text().to_lowercase()) else {
        return Err("пустая строка".into());
    };
    // `ctrl+t` alone: the small model at times leaves out `key`.
    if let [Token::Word(keys)] = t {
        if is_chord(keys) {
            return Ok(Line::Key(keys.clone()));
        }
        if let Some(key) = joined_key(keys) {
            return Ok(Line::Key(key.into()));
        }
    }
    let rest = &t[1..];
    let all = || {
        let s = rest.iter().map(Token::text).collect::<Vec<_>>().join(" ");
        if s.trim().is_empty() {
            Err(format!("после {verb} нужно указать, что именно"))
        } else {
            Ok(s)
        }
    };
    let num = |i: usize| rest.get(i).and_then(|t| t.text().parse::<f64>().ok());
    Ok(match verb.as_str() {
        "open" => Line::Open(all()?),
        "focus" => Line::Focus(all()?),
        v if v == "press" || v.ends_with("_press") && Press::of(v).is_some() => {
            let how = Press::of(v).unwrap_or(Press::Once);
            // press button "Name": the bare word before the quotes is a role.
            match rest {
                [Token::Word(role), Token::Quoted(name)] if !name.trim().is_empty() => {
                    Line::Press {
                        name: name.clone(),
                        role: Some(role.clone()),
                        how,
                    }
                }
                _ => Line::Press {
                    name: all()?,
                    role: None,
                    how,
                },
            }
        }
        "type" => match rest {
            [Token::Quoted(field), Token::Quoted(text)] => Line::Type {
                // Seen live: `type "text" "Привет"` copies the word from the
                // description and means «where the cursor is».
                field: (!matches!(field.trim(), "" | "text" | "field")).then(|| field.clone()),
                text: text.clone(),
            },
            _ => Line::Type {
                field: None,
                text: all()?,
            },
        },
        "key" => Line::Key(all()?.replace(' ', "")),
        v if v == "click" || v.ends_with("_click") && Press::of(v).is_some() => {
            match targets(rest).as_deref() {
                Ok([]) => Line::Click {
                    at: Target::Here,
                    how: Press::of(v).unwrap_or(Press::Once),
                },
                Ok([at]) => Line::Click {
                    at: at.clone(),
                    how: Press::of(v).unwrap_or(Press::Once),
                },
                _ => return Err(format!("{verb}: нужны координаты X Y; по названию — press")),
            }
        }
        "scroll" => {
            let (rest, at) = match rest.iter().position(|t| t.text() == "at") {
                Some(i) => (&rest[..i], Some(one_target(&rest[i + 1..])?)),
                None => (rest, None),
            };
            let n = rest
                .get(1)
                .and_then(|t| t.text().parse::<f64>().ok())
                .unwrap_or(3.0)
                .clamp(1.0, 30.0) as i32;
            let (down, right) = match rest.first().map(Token::text) {
                Some("up") => (-n, 0),
                Some("left") => (0, -n),
                Some("right") => (0, n),
                Some("down") | None => (n, 0),
                Some(other) => return Err(format!("scroll {other}: down, up, left или right")),
            };
            Line::Scroll { down, right, at }
        }
        "drag" | "right_drag" | "middle_drag" | "draw" => {
            let path = targets(rest).map_err(|e| format!("{verb}: {e}"))?;
            if path.len() < 2 || path.len() > 60 {
                return Err(format!("{verb}: нужно от двух точек, откуда X Y и куда X Y"));
            }
            Line::Drag {
                path,
                curve: verb == "draw",
                button: match verb.as_str() {
                    "right_drag" => input::Button::Right,
                    "middle_drag" => input::Button::Middle,
                    _ => input::Button::Left,
                },
            }
        }
        "move" | "hover" => match one_target(rest)? {
            Target::Here => return Err(format!("{verb}: куда? X Y или название в кавычках")),
            at => Line::Move(at),
        },
        "nudge" => match (num(0), num(1)) {
            (Some(x), Some(y)) if x.abs() <= 8000.0 && y.abs() <= 8000.0 => {
                Line::Nudge(x.round() as i32, y.round() as i32)
            }
            _ => return Err("nudge: на сколько сдвинуть, DX DY".into()),
        },
        "hold" => {
            // The last number is the time when one is left over.
            let odd = rest.iter().filter(|t| matches!(t, Token::Word(_))).count() % 2 == 1;
            let (place, ms) = match rest.split_last() {
                Some((ms, place)) if odd => (place, ms.text().parse::<f64>().ok()),
                _ => (rest, Some(800.0)),
            };
            Line::Hold {
                at: one_target(place)?,
                ms: ms.ok_or("hold: X Y и сколько миллисекунд")?.clamp(100.0, 15000.0) as u64,
            }
        }
        "hold_key" => Line::HoldKey(
            rest.first().ok_or("hold_key: какую клавишу?")?.text().to_string(),
            num(1).unwrap_or(800.0).clamp(50.0, 15000.0) as u64,
        ),
        "down" => Line::Down(all()?.replace(' ', "")),
        "up" => Line::Up(all()?.replace(' ', "")),
        "tap" => Line::Touch {
            at: one_target(rest)?,
            what: Fingers::Tap,
        },
        "pinch" | "rotate" => {
            let (n, place) = rest
                .split_last()
                .ok_or_else(|| format!("{verb}: место и число"))?;
            let n = n.text().parse::<f64>().ok().filter(|n| n.is_finite());
            Line::Touch {
                at: one_target(place)?,
                what: match (verb.as_str(), n) {
                    ("pinch", Some(n)) if (0.1..=10.0).contains(&n) => Fingers::Pinch(n),
                    ("rotate", Some(n)) if n.abs() <= 360.0 => Fingers::Turn(n),
                    ("pinch", _) => return Err("pinch X Y 2 (крупнее) или 0.5 (мельче)".into()),
                    _ => return Err("rotate X Y 90: градусы от -360 до 360".into()),
                },
            }
        }
        // swipe left 400 at X Y; a second number is how many fingers.
        "swipe" => {
            let (rest, at) = match rest.iter().position(|t| t.text() == "at") {
                Some(i) => (&rest[..i], one_target(&rest[i + 1..])?),
                None => (rest, Target::Here),
            };
            let n = |i: usize| rest.get(i).and_then(|t| t.text().parse::<f64>().ok());
            let far = n(1).unwrap_or(400.0).clamp(20.0, 4000.0) as i32;
            let (dx, dy) = match rest.first().map(Token::text) {
                Some("left") => (-far, 0),
                Some("right") => (far, 0),
                Some("up") => (0, -far),
                Some("down") => (0, far),
                _ => return Err("swipe: left, right, up или down".into()),
            };
            let fingers = n(2).unwrap_or(1.0).clamp(1.0, 5.0) as usize;
            Line::Touch {
                at,
                what: Fingers::Swipe { dx, dy, fingers },
            }
        }
        "paste" => Line::Paste(all().ok()),
        // Models write «wait 2» and mean seconds.
        "wait" => {
            let n = num(0).unwrap_or(500.0);
            let ms = if n <= 15.0 { n * 1000.0 } else { n };
            Line::Wait(ms.clamp(20.0, 15000.0) as u64)
        }
        "password" | "code" => Line::Secret {
            field: rest
                .first()
                .map(|t| t.text().trim().to_string())
                .filter(|t| !t.is_empty()),
            code: verb == "code",
        },
        "wait_for" => Line::WaitFor {
            text: rest
                .first()
                .map(|t| t.text().trim().to_string())
                .filter(|t| !t.is_empty())
                .ok_or("wait_for: нужен текст")?,
            secs: num(1).unwrap_or(10.0).clamp(1.0, 30.0) as u64,
        },
        other => {
            return Err(format!(
            "неизвестная команда «{other}»; есть open, focus, press, type, paste, key, click, move, nudge, drag, draw, scroll, hold, hold_key, down, up, tap, swipe, pinch, rotate, wait, wait_for, password, code (и double_click, right_click, middle_click, triple_click)"
        ))
        }
    })
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Script {
    Lines(Vec<String>),
    Text(String),
}

impl Script {
    fn lines(self) -> Vec<String> {
        match self {
            Script::Lines(l) => l,
            Script::Text(t) => t.lines().map(str::to_string).collect(),
        }
        .into_iter()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .fold(Vec::new(), |mut out: Vec<String>, l| {
            match out.last_mut() {
                Some(verb) if torn(verb, &l) => {
                    let quoted = l.starts_with(['"', '«', '“']) || verb == "key";
                    let what = match quoted {
                        true => l,
                        false => format!("\"{}\"", l.replace('\\', "\\\\").replace('"', "\\\"")),
                    };
                    *verb = format!("{verb} {what}");
                }
                _ => out.push(l),
            }
            out
        })
    }
}

/// The small trained model at times writes one line as two: `press`, then the
/// name (2026-12-31). A second line that is a command itself is left alone.
fn torn(verb: &str, next: &str) -> bool {
    if verb == "key" && is_chord(next) {
        return true;
    }
    matches!(verb, "press" | "type" | "open" | "focus" | "key")
        && matches!(parse_line(next), Err(e) if e.starts_with("неизвестная команда"))
}

#[derive(Deserialize)]
struct Args {
    lines: Script,
    window: Option<String>,
    capture_id: Option<u64>,
    /// What a bare `paste` line puts in.
    text: Option<String>,
}

fn compile(lines: Vec<String>) -> AppResult<Vec<(String, Line)>> {
    if lines.is_empty() || lines.len() > MAX_LINES {
        return Err(AppError::invalid(format!(
            "В lines нужно от 1 до {MAX_LINES} строк"
        )));
    }
    // All of it is read before anything runs: a typo in the last line must
    // not leave the first half done.
    lines
        .into_iter()
        .enumerate()
        .map(|(i, l)| match parse_line(&l).and_then(known_keys) {
            Ok(p) => Ok((l, p)),
            Err(e) => Err(AppError::invalid(format!("Строка {}: {e}", i + 1))),
        })
        .collect()
}

/// A key nobody knows is found out before the script starts.
fn known_keys(line: Line) -> Result<Line, String> {
    if let Line::Key(k) | Line::HoldKey(k, _) | Line::Down(k) | Line::Up(k) = &line {
        input::check_chord(k).map_err(|e| e.to_string())?;
    }
    Ok(line)
}

/// Would this script start? For checks of what models write.
#[cfg(test)]
pub(crate) fn check(args: &str) -> Result<(), String> {
    let a: Args = serde_json::from_str(args).map_err(|e| e.to_string())?;
    compile(a.lines.lines())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

// ---------- what a line does to the outside world ----------

/// Keys pressed in this window: do they send, run or delete something?
pub fn key_effects(
    keys: &str,
    window: Option<&winmgr::WindowInfo>,
    focus: Option<&uia::Focused>,
    full: bool,
) -> BTreeSet<Effect> {
    let mut out = BTreeSet::new();
    // The same names the press itself goes by, whatever was written.
    let k = input::chord_parts(keys).join("+");
    if let Some(w) = window {
        let submits = screen::is_submit_key(&k);
        // The search box of Start runs whatever is typed into it.
        let start = w.process.to_lowercase().starts_with("searchhost")
            || w.process.to_lowercase().starts_with("startmenuexperience");
        if screen::is_terminal_window(w) && !harmless_in_terminal(&k) || start && submits {
            out.insert(Effect::Terminal);
        } else if screen::is_messaging_window(w) && submits {
            out.insert(Effect::Send);
        }
        let deletes = matches!(k.as_str(), "delete" | "shift+delete" | "ctrl+d");
        let in_text = focus.is_some_and(|f| f.editable);
        if deletes && !in_text && w.process.eq_ignore_ascii_case("explorer.exe") {
            out.insert(Effect::Delete);
        }
    }
    // Enter and Space press the control in focus.
    if matches!(k.as_str(), "enter" | "space") {
        if let Some(f) = focus.filter(|f| !f.editable) {
            out.extend(effects_of_label(&f.name));
        }
    }
    if !full && screen::key_risk_for_window(&k, window) >= Risk::Moderate && out.is_empty() {
        out.insert(Effect::Confirm);
    }
    out
}

/// Keys that cannot run what is typed in a terminal: single characters,
/// moving about, leaving. Ctrl+M, Ctrl+J and pasting can.
fn harmless_in_terminal(k: &str) -> bool {
    k.chars().count() == 1
        || matches!(
            k,
            "space"
                | "tab"
                | "backspace"
                | "escape"
                | "esc"
                | "up"
                | "down"
                | "left"
                | "right"
                | "home"
                | "end"
                | "pageup"
                | "pagedown"
                | "ctrl+c"
                | "ctrl+a"
                | "alt+tab"
                | "win"
                | "win+d"
        )
}

/// Typed text: a line break in it is Enter.
pub fn type_effects(
    text: &str,
    window: Option<&winmgr::WindowInfo>,
    full: bool,
) -> BTreeSet<Effect> {
    if screen::has_newline(text) {
        key_effects("enter", window, None, full)
    } else {
        BTreeSet::new()
    }
}

/// What is under a point of the screen.
pub fn point_effects(names: Option<&[String]>, full: bool) -> BTreeSet<Effect> {
    match names {
        Some(names) if !names.is_empty() => {
            names.iter().flat_map(|n| effects_of_label(n)).collect()
        }
        // A program that hides its controls: only full control may go blind.
        _ if full => BTreeSet::new(),
        _ => BTreeSet::from([Effect::Confirm]),
    }
}

/// Names in the script itself, for the confirmation before it starts.
pub fn script_effects(args: &Value) -> BTreeSet<Effect> {
    let Ok(a) = serde_json::from_value::<Args>(args.clone()) else {
        return BTreeSet::new();
    };
    a.lines
        .lines()
        .iter()
        .filter_map(|l| parse_line(l).ok())
        .flat_map(|l| named_effects(&l))
        .collect()
}

/// What the names in a line say it does. Moving the cursor there does nothing.
fn named_effects(line: &Line) -> BTreeSet<Effect> {
    let of = |t: &Target| match t {
        Target::Named(n) => effects_of_label(n),
        _ => BTreeSet::new(),
    };
    match line {
        Line::With(_, inner) => named_effects(inner),
        Line::Press { name, .. } => effects_of_label(name),
        Line::Click { at, .. } | Line::Hold { at, .. } | Line::Touch { at, .. } => of(at),
        Line::Drag { path, .. } => path.iter().flat_map(of).collect(),
        _ => BTreeSet::new(),
    }
}

// ---------- finding things ----------

fn plain(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace('ё', "е")
        .replace('&', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const FIELDS: &[&str] = &["edit", "combobox", "document", "spinner"];

/// The control called `name`: the best match, enabled, not a paragraph that
/// merely mentions it.
fn pick<'a>(
    elements: &'a [ElementInfo],
    name: &str,
    role: Option<&str>,
) -> Option<&'a ElementInfo> {
    let want = plain(name);
    let query = ElementQuery {
        name: Some(want.clone()),
        control_type: role.map(str::to_string),
        automation_id: None,
    };
    let mut best: Option<(i32, &ElementInfo)> = None;
    for e in elements.iter().filter(|e| e.enabled) {
        let n = plain(&e.name);
        if n != want && n.chars().count() > want.chars().count() * 3 + 24 {
            continue;
        }
        let Some(score) = uia::score_element_match(e.role, &n, "", e.enabled, e.rect, &query)
        else {
            continue;
        };
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, e));
        }
    }
    best.map(|(_, e)| e)
}

/// The input field called `name`, or the one next to a label with that text.
fn pick_field<'a>(elements: &'a [ElementInfo], name: &str) -> Option<&'a ElementInfo> {
    let fields: Vec<&ElementInfo> = elements
        .iter()
        .filter(|e| FIELDS.contains(&e.role) && e.enabled)
        .collect();
    let owned: Vec<ElementInfo> = fields.iter().map(|e| (*e).clone()).collect();
    if let Some(hit) = pick(&owned, name, None) {
        return fields.into_iter().find(|e| e.id == hit.id);
    }
    let label = pick(elements, name, Some("text"))?.rect;
    fields
        .into_iter()
        .filter_map(|f| {
            let r = f.rect;
            let same_row = r.y < label.y + label.height && label.y < r.y + r.height;
            let gap = if same_row && r.x >= label.x {
                r.x - (label.x + label.width)
            } else if r.y >= label.y && r.x < label.x + label.width.max(200) {
                r.y - (label.y + label.height)
            } else {
                return None;
            };
            (gap < 160).then_some((gap.max(0), f))
        })
        .min_by_key(|(gap, _)| *gap)
        .map(|(_, f)| f)
}

fn center(r: Rect) -> (i32, i32) {
    (r.x + r.width / 2, r.y + r.height / 2)
}

/// The window's own buttons: focus lands there after a click on the title
/// bar, and keys pressed then go nowhere (or close the window).
fn is_caption_button(f: &uia::Focused) -> bool {
    const NAMES: &[&str] = &[
        "свернуть",
        "развернуть",
        "восстановить",
        "свернуть в окно",
        "закрыть",
        "minimize",
        "maximize",
        "restore",
        "restore down",
        "close",
    ];
    f.role == "button" && NAMES.contains(&plain(&f.name).as_str())
}

/// Keys that work wherever the focus is.
fn is_global_key(keys: &str) -> bool {
    let k = keys.to_lowercase();
    k.starts_with("win")
        || k.starts_with("alt")
        || matches!(k.as_str(), "esc" | "escape" | "tab" | "shift+tab" | "f11")
}

/// The part of the window that holds its content: the largest page, text or
/// list, when it takes a fair share of the window.
fn main_content(elements: &[ElementInfo], window: Rect) -> Option<&ElementInfo> {
    let area = |r: Rect| i64::from(r.width) * i64::from(r.height);
    elements
        .iter()
        .filter(|e| {
            e.enabled && matches!(e.role, "document" | "edit" | "list" | "tree" | "datagrid")
        })
        .filter(|e| area(e.rect) * 6 > area(window))
        .max_by_key(|e| (e.role == "document", area(e.rect)))
}

/// Names the model can choose from when its own did not match.
fn nearby_names(elements: &[ElementInfo]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in elements {
        let clickable = !matches!(e.role, "text" | "group" | "pane" | "window" | "image");
        if clickable && e.enabled && !e.name.is_empty() {
            let n: String = e.name.chars().take(40).collect();
            if !out.contains(&n) {
                out.push(n);
            }
        }
        if out.len() >= 24 {
            break;
        }
    }
    out
}

/// The controls worth naming, short enough for a tool result.
/// `hidden`: codes the user typed for this script; they stay out of it.
fn list_controls(snap: &Snapshot, room: usize, hidden: &[String]) -> String {
    let mut out = String::new();
    for e in &snap.elements {
        let useful = !matches!(e.role, "group" | "pane" | "window" | "image" | "separator")
            && (!e.name.is_empty() || e.value.is_some() || e.focused);
        if !useful {
            continue;
        }
        let name: String = e.name.replace('\n', " ").chars().take(70).collect();
        let mut line = format!("{} \"{name}\"", e.role);
        if let Some(v) = &e.value {
            let v = if hidden.iter().any(|h| v.contains(h.as_str())) {
                "(скрыто)"
            } else {
                v
            };
            let v: String = v.replace('\n', " ").chars().take(60).collect();
            let _ = write!(line, " = \"{v}\"");
        }
        if e.focused {
            line.push_str(" (focus)");
        }
        if !e.enabled {
            line.push_str(" (disabled)");
        }
        if out.chars().count() + line.chars().count() > room {
            out.push('…');
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

// ---------- doing it ----------

/// Everything a line needs while it runs on the blocking pool.
#[derive(Clone)]
struct Stage {
    /// `None` in tests: nothing is drawn.
    app: Option<tauri::AppHandle>,
    cancel: CancellationToken,
    grants: Grants,
    /// Text for a bare `paste` line.
    text: Option<Arc<str>>,
    allow_screen: bool,
    vcursor: bool,
    island: isize,
    aimed: Option<CaptureMapping>,
    /// Keys held during this line.
    with: String,
    /// The script moved the cursor or holds a key: from here on the cursor
    /// stays where the work is instead of going back to the user's place.
    roams: Arc<AtomicBool>,
}

/// A control or a word on screen, found by its name.
struct Found {
    at: (i32, i32),
    label: String,
    note: String,
    /// `(snapshot, element)` when UI Automation knows it.
    element: Option<(u64, usize)>,
    covered: bool,
}

/// Lets go of every key a script held, however it ends.
struct LetGo;

impl Drop for LetGo {
    fn drop(&mut self) {
        input::release_all();
    }
}

/// Why the script stopped.
struct Stop {
    why: String,
    code: &'static str,
    /// Names on screen, when the one asked for was not there.
    names: Vec<String>,
}

fn stop(code: &'static str, why: impl Into<String>) -> Stop {
    Stop {
        why: why.into(),
        code,
        names: Vec::new(),
    }
}

impl From<AppError> for Stop {
    fn from(e: AppError) -> Self {
        match e {
            AppError::Cancelled => stop("cancelled", "Остановлено"),
            e => stop("failed", e.to_string()),
        }
    }
}

type Done = Result<String, Stop>;

impl Stage {
    fn halted(&self) -> bool {
        self.cancel.is_cancelled() || input::aborted()
    }

    /// Sleep that ends at once when the user stops the turn.
    fn pause(&self, d: Duration) -> Result<(), Stop> {
        let until = Instant::now() + d;
        while Instant::now() < until {
            if self.halted() {
                return Err(AppError::Cancelled.into());
            }
            std::thread::sleep(POLL.min(until.saturating_duration_since(Instant::now())));
        }
        Ok(())
    }

    /// Not fighting over the mouse: wait until the user lets go of it.
    /// JARVIS's own arrow, so the user sees where it works.
    fn show_at(&self, show: bool, x: i32, y: i32, label: Option<&str>, press: bool) {
        if let Some(app) = &self.app {
            screen::show_vcursor(app, show, x, y, label, press);
        }
    }

    fn show_typing(&self, label: &str) {
        if let Some(app) = &self.app {
            screen::show_vtyping(app, self.vcursor, label);
        }
    }

    /// No place to point at yet: opening, looking for, waiting.
    fn show_working(&self, label: &str) {
        // In the middle of a gesture nothing else may move.
        if let Some(app) = self
            .app
            .as_ref()
            .filter(|_| !self.roams.load(Ordering::SeqCst))
        {
            screen::show_vworking(app, self.vcursor, label);
        }
    }

    fn yield_to_user(&self) -> Result<(), Stop> {
        let started = Instant::now();
        let mut still = Instant::now();
        let mut at = input::cursor_pos().ok();
        std::thread::sleep(Duration::from_millis(30));
        if input::cursor_pos().ok() == at {
            return Ok(());
        }
        while started.elapsed() < YIELD_MAX {
            if self.halted() {
                return Err(AppError::Cancelled.into());
            }
            std::thread::sleep(Duration::from_millis(50));
            let now = input::cursor_pos().ok();
            if now != at {
                at = now;
                still = Instant::now();
            } else if still.elapsed() > Duration::from_millis(600) {
                break;
            }
        }
        Ok(())
    }

    fn allowed(&self, effects: &BTreeSet<Effect>) -> Result<(), Stop> {
        let missing = self.grants.missing(effects);
        if missing.is_empty() {
            return Ok(());
        }
        let what = missing
            .iter()
            .map(|e| e.label())
            .collect::<Vec<_>>()
            .join(", ");
        Err(stop(
            "needs_confirmation",
            format!("Нужно согласие пользователя: {what}"),
        ))
    }

    fn window(&self) -> Result<winmgr::WindowInfo, Stop> {
        winmgr::foreground_window().ok_or_else(|| stop("no_window", "Нет активного окна"))
    }

    /// Words on screen that belong to the front program.
    fn read_text(&self, w: &winmgr::WindowInfo, text: &str) -> Option<Rect> {
        if !self.allow_screen {
            return None;
        }
        // Menus and pop-ups reach outside the window they belong to.
        let area = platform::display::monitor_for_window(winmgr::to_hwnd(w.hwnd))?.bounds;
        for scale in [1, 2] {
            let lines = screen_text::read(area, &[self.island], scale).ok()?;
            if let Some(hit) = screen_text::find_near(&lines, text, None) {
                let (x, y) = center(hit.rect);
                let own = winmgr::window_at_point(x, y).is_none_or(|p| p.pid == w.pid);
                if hit.score >= 0.85 && own {
                    return Some(hit.rect);
                }
            }
        }
        None
    }

    fn hand(&self, button: input::Button) -> input::Grip {
        input::Grip {
            button,
            with: self.with.clone(),
            stay: self.roams.load(Ordering::SeqCst),
        }
    }

    fn click(&self, x: i32, y: i32, how: Press, label: &str) -> Result<(), Stop> {
        // In the middle of a gesture nothing else may move.
        let show = self.vcursor && !self.roams.load(Ordering::SeqCst);
        self.show_at(show, x, y, Some(label), true);
        if self.halted() {
            return Err(AppError::Cancelled.into());
        }
        let (button, count) = how.by_hand();
        Ok(input::click_by(x, y, count, &self.hand(button))?)
    }

    /// Waits for a control or a word called `name` in the front window.
    fn locate(&self, name: &str, role: Option<&str>) -> Result<Found, Stop> {
        let started = Instant::now();
        let mut told = false;
        loop {
            if self.halted() {
                return Err(AppError::Cancelled.into());
            }
            let w = self.window()?;
            let snap = uia::snapshot(winmgr::to_hwnd(w.hwnd), 500).ok();
            let hit = snap
                .as_ref()
                .and_then(|s| pick(&s.elements, name, role).cloned());
            if hit.is_none() && !told {
                told = true;
                self.show_working(&format!("Ищу «{}»", short(name, 40)));
            }
            if let (Some(s), Some(e)) = (&snap, hit) {
                let at = center(e.rect);
                return Ok(Found {
                    at,
                    note: format!("{} «{}»", e.role, short(&e.name, 60)),
                    element: Some((s.snapshot_id, e.id)),
                    covered: winmgr::window_at_point(at.0, at.1).is_some_and(|p| p.pid != w.pid),
                    label: e.name,
                });
            }
            if started.elapsed() >= OCR_AFTER {
                if let Some(r) = self.read_text(&w, name) {
                    let (x, y) = center(r);
                    return Ok(Found {
                        at: (x, y),
                        label: name.into(),
                        note: format!("текст «{}» @{x},{y}", short(name, 60)),
                        element: None,
                        covered: false,
                    });
                }
            }
            if started.elapsed() >= PRESS_WAIT {
                let mut s = stop(
                    "not_found",
                    format!("В окне «{}» нет «{name}»", short(&w.title, 60)),
                );
                s.names = snap.map(|s| nearby_names(&s.elements)).unwrap_or_default();
                return Err(s);
            }
            self.pause(POLL)?;
        }
    }

    fn press(&self, name: &str, role: Option<&str>, how: Press) -> Done {
        let found = self.locate(name, role)?;
        let mut effects = effects_of_label(name);
        effects.extend(effects_of_label(&found.label));
        self.allowed(&effects)?;
        self.allowed(&self.with_effects())?;
        match found.element {
            // Something else lies over it: press it through UIA instead.
            Some((snap, id)) if found.covered && how == Press::Once && self.with.is_empty() => {
                uia::act(snap, id, "click", None)?;
            }
            _ => self.click(found.at.0, found.at.1, how, &found.label)?,
        }
        Ok(found.note)
    }

    /// The place on screen, and what the script called it.
    fn place(&self, t: &Target) -> Result<((i32, i32), Option<String>), Stop> {
        Ok(match t {
            Target::At(x, y) => (self.point(*x, *y)?, None),
            Target::Named(name) => {
                let f = self.locate(name, None)?;
                (f.at, Some(f.label))
            }
            Target::Here => (input::cursor_pos()?, None),
        })
    }

    /// May the script touch what is there? Returns its name.
    fn may_touch(&self, at: (i32, i32), label: Option<&str>) -> Result<String, Stop> {
        let names = uia::names_at_point(at.0, at.1);
        let mut effects = point_effects(names.as_deref(), self.grants.full());
        effects.extend(label.map(effects_of_label).unwrap_or_default());
        effects.extend(self.with_effects());
        self.allowed(&effects)?;
        Ok(names
            .and_then(|n| n.into_iter().next())
            .or(label.map(str::to_string))
            .unwrap_or_default())
    }

    /// Space held for a drag presses the control in focus.
    fn with_effects(&self) -> BTreeSet<Effect> {
        if !self.with.contains("space") {
            return BTreeSet::new();
        }
        let w = winmgr::foreground_window();
        key_effects(
            "space",
            w.as_ref(),
            uia::focused().as_ref(),
            self.grants.full(),
        )
    }

    /// These keys together with the ones already held: `down win`, `key r`
    /// is Win+R.
    fn allow_keys(&self, keys: &str) -> Result<(), Stop> {
        let mut all = input::held_keys();
        for k in input::chord_parts(keys) {
            if !all.contains(&k) {
                all.push(k);
            }
        }
        let w = winmgr::foreground_window();
        let focus = uia::focused();
        let mut effects = BTreeSet::new();
        for chord in [keys.to_string(), all.join("+")] {
            effects.extend(key_effects(
                &chord,
                w.as_ref(),
                focus.as_ref(),
                self.grants.full(),
            ));
        }
        self.allowed(&effects)
    }

    /// Text typed over a held Ctrl is a row of shortcuts.
    fn hands_free(&self) -> Result<(), Stop> {
        let held = input::held_keys();
        if held.is_empty() {
            return Ok(());
        }
        Err(stop(
            "failed",
            format!("Зажато {}: сначала строка up", held.join("+")),
        ))
    }

    fn touch(&self, at: &Target, what: Fingers) -> Done {
        let ((x, y), label) = self.place(at)?;
        self.may_touch((x, y), label.as_deref())?;
        let (paths, ms) = finger_paths((x, y), what);
        if let Fingers::Swipe { .. } = what {
            // Lifting a finger over a button may press it, like a drop.
            for p in paths.iter().filter_map(|p| p.last()) {
                self.may_touch(*p, None)?;
            }
        }
        self.show_at(self.vcursor, x, y, label.as_deref(), false);
        input::touch(&paths, ms)?;
        Ok(format!("@{x},{y}"))
    }

    /// Keys must land in the program, not on its title bar.
    fn focus_content(&self) {
        // Half-way through a gesture the program knows where its keys go.
        if self.roams.load(Ordering::SeqCst) {
            return;
        }
        let focus = uia::focused();
        if focus.as_ref().is_some_and(|f| !is_caption_button(f)) {
            return;
        }
        let Some(w) = winmgr::foreground_window() else {
            return;
        };
        let Ok(s) = uia::snapshot(winmgr::to_hwnd(w.hwnd), 500) else {
            return;
        };
        if let Some(e) = main_content(&s.elements, w.rect) {
            let ok = uia::act(s.snapshot_id, e.id, "focus", None).is_ok();
            tracing::info!(
                role = e.role,
                ok,
                "keys had no place to go, focused the content"
            );
            std::thread::sleep(Duration::from_millis(60));
        }
    }

    /// The field a secret goes into, in focus and of the right kind. Returns
    /// its window.
    fn secret_field(&self, field: Option<&str>, code: bool) -> Result<winmgr::WindowInfo, Stop> {
        self.hands_free()?;
        if let Some(name) = field {
            self.enter_field(name)?;
        }
        let w = self.window()?;
        let focus = uia::focused();
        let fits = focus.is_some_and(|f| f.password || code && f.editable);
        if !fits || screen::is_terminal_window(&w) {
            return Err(stop(
                "not_found",
                if code {
                    "В фокусе нет поля для кода: назови его"
                } else {
                    "В фокусе нет поля пароля: назови его"
                },
            ));
        }
        Ok(w)
    }

    /// Back to the same field after the user has typed on the island.
    fn enter_secret(
        &self,
        hwnd: i64,
        field: Option<&str>,
        code: bool,
        secret: &str,
        address: Option<&str>,
    ) -> Done {
        winmgr::focus(hwnd)?;
        std::thread::sleep(Duration::from_millis(150));
        let w = self.secret_field(field, code)?;
        // The page may have changed while the user was typing.
        if w.hwnd != hwnd || site_of(&w).as_deref() != address {
            return Err(stop(
                "failed",
                "Окно сменилось, пока вводили пароль: он никуда не вставлен",
            ));
        }
        self.show_typing("Ввожу");
        input::type_text(secret)?;
        Ok("введено пользователем, текст скрыт".into())
    }

    fn type_text(&self, field: Option<&str>, text: &str) -> Done {
        self.hands_free()?;
        match field {
            Some(name) => self.enter_field(name)?,
            None => self.focus_content(),
        }
        let w = self.window()?;
        let focus = uia::focused();
        if focus.as_ref().is_some_and(|f| f.password) {
            return Err(stop(
                "password",
                "Это поле пароля: для него есть строка password",
            ));
        }
        self.allowed(&type_effects(text, Some(&w), self.grants.full()))?;
        self.show_typing("Печатаю");
        input::type_text(text)?;
        std::thread::sleep(Duration::from_millis(90));
        let n = text.chars().count();
        // Read back: the field says what it holds now.
        let typed = plain(text);
        Ok(match uia::focused().and_then(|f| f.value) {
            Some(v) if !typed.is_empty() && plain(&v).contains(&typed) => {
                format!("набрано {n}, в поле есть")
            }
            Some(v) if field.is_some() => {
                format!("набрано {n}, но в поле «{}»", short(&v, 60))
            }
            _ => match focus.filter(|f| !f.editable && !f.name.is_empty()) {
                Some(f) => format!(
                    "набрано {n}, но фокус на {} «{}»",
                    f.role,
                    short(&f.name, 40)
                ),
                None => format!("набрано {n}"),
            },
        })
    }

    fn enter_field(&self, name: &str) -> Result<(), Stop> {
        let started = Instant::now();
        loop {
            if self.halted() {
                return Err(AppError::Cancelled.into());
            }
            let w = self.window()?;
            let snap = uia::snapshot(winmgr::to_hwnd(w.hwnd), 500).ok();
            let hit = snap
                .as_ref()
                .and_then(|s| pick_field(&s.elements, name).cloned());
            if let Some(e) = hit {
                let (x, y) = center(e.rect);
                self.click(x, y, Press::Once, name)?;
                std::thread::sleep(Duration::from_millis(80));
                // A form field gets the new text instead of the old one; a
                // document keeps what is written in it.
                if e.role != "document" && e.value.as_deref().is_some_and(|v| !v.is_empty()) {
                    input::key_chord("ctrl+a")?;
                }
                return Ok(());
            }
            if started.elapsed() >= PRESS_WAIT {
                let mut s = stop("not_found", format!("Нет поля «{name}»"));
                s.names = snap
                    .map(|s| {
                        s.elements
                            .iter()
                            .filter(|e| FIELDS.contains(&e.role))
                            .map(|e| short(&e.name, 40))
                            .collect()
                    })
                    .unwrap_or_default();
                return Err(s);
            }
            self.pause(POLL)?;
        }
    }

    fn key(&self, keys: &str) -> Done {
        if !is_global_key(keys) {
            self.focus_content();
        }
        self.allow_keys(keys)?;
        self.show_typing(keys);
        control::note_own_keys(keys);
        input::key_chord(keys)?;
        Ok("нажато".into())
    }

    fn wait_for(&self, text: &str, secs: u64) -> Done {
        let started = Instant::now();
        loop {
            if let Some(w) = winmgr::foreground_window() {
                if plain(&w.title).contains(&plain(text)) {
                    return Ok("есть в заголовке окна".into());
                }
                let listed = uia::snapshot(winmgr::to_hwnd(w.hwnd), 500)
                    .is_ok_and(|s| pick(&s.elements, text, None).is_some());
                if listed || self.read_text(&w, text).is_some() {
                    return Ok(format!(
                        "появилось через {:.1} с",
                        started.elapsed().as_secs_f32()
                    ));
                }
            }
            if started.elapsed() >= Duration::from_secs(secs) {
                return Err(stop(
                    "not_found",
                    format!("За {secs} с не появилось «{text}»"),
                ));
            }
            self.pause(Duration::from_millis(350))?;
        }
    }

    /// A point the model named, on the screen.
    fn point(&self, x: f64, y: f64) -> Result<(i32, i32), Stop> {
        let (x, y) = match self.aimed {
            Some(m) => m.map_point(x, y),
            // Points of the last picture or of the text just read.
            None => match control::last_look() {
                Some(control::Look::Picture(m)) => m.map_point(x, y),
                Some(control::Look::Text) => (x.round() as i32, y.round() as i32),
                None => {
                    return Err(stop(
                        "blind",
                        "Координаты взяты наугад: экран перед этим никто не смотрел",
                    ))
                }
            },
        };
        input::check_point(x, y)?;
        Ok((x, y))
    }

    /// Text goes in through the clipboard; without one, what is there now.
    fn paste(&self, text: Option<&str>) -> Done {
        self.hands_free()?;
        self.focus_content();
        let w = self.window()?;
        if uia::focused().is_some_and(|f| f.password) {
            return Err(stop(
                "password",
                "Это поле пароля: для него есть строка password",
            ));
        }
        let mut effects = key_effects("ctrl+v", Some(&w), None, self.grants.full());
        if let Some(t) = text.filter(|_| screen::is_terminal_window(&w)) {
            effects.extend(type_effects(t, Some(&w), self.grants.full()));
        }
        self.allowed(&effects)?;
        if let Some(t) = text {
            platform::clipboard::write_text(t)?;
            std::thread::sleep(Duration::from_millis(60));
        }
        self.show_typing("Вставляю");
        input::key_chord("ctrl+v")?;
        // Programs fetch the clipboard when they get to it: a big drawing
        // takes a while, and what comes next must not overtake it.
        let size = text.map_or(0, |t| t.chars().count());
        self.pause(Duration::from_millis(350 + (size as u64 / 20).min(1500)))?;
        Ok(match size {
            0 => "вставлено из буфера".into(),
            n => format!("вставлено {n} знаков"),
        })
    }

    fn run(&self, line: &Line) -> Done {
        match line {
            Line::Press { name, role, how } => self.press(name, role.as_deref(), *how),
            Line::Type { field, text } => self.type_text(field.as_deref(), text),
            Line::Key(keys) => self.key(keys),
            Line::With(keys, inner) => {
                let mut with = self.clone();
                with.with = keys.clone();
                with.run(inner)
            }
            Line::Drag {
                path,
                curve,
                button,
            } => {
                let places = path
                    .iter()
                    .map(|t| self.place(t))
                    .collect::<Result<Vec<_>, _>>()?;
                // It takes hold of the first and lets go over the last.
                for i in [0, places.len() - 1] {
                    let (at, label) = &places[i];
                    self.may_touch(*at, label.as_deref())?;
                }
                let points: Vec<(i32, i32)> = places.iter().map(|(p, _)| *p).collect();
                let (from, to) = (points[0], points[points.len() - 1]);
                self.show_at(self.vcursor, from.0, from.1, None, false);
                input::drag_along(&points, *curve, &self.hand(*button))?;
                Ok(format!("@{},{} → @{},{}", from.0, from.1, to.0, to.1))
            }
            Line::Move(at) => {
                let ((x, y), _) = self.place(at)?;
                input::glide_to(x, y)?;
                self.roams.store(true, Ordering::SeqCst);
                Ok(format!("курсор @{x},{y}"))
            }
            Line::Nudge(dx, dy) => {
                input::nudge(*dx, *dy)?;
                self.roams.store(true, Ordering::SeqCst);
                let (x, y) = input::cursor_pos()?;
                Ok(format!("курсор @{x},{y}"))
            }
            Line::Hold { at, ms } => {
                let ((x, y), label) = self.place(at)?;
                let label = self.may_touch((x, y), label.as_deref())?;
                self.show_at(self.vcursor, x, y, Some(&label), true);
                input::hold_by(x, y, *ms, &self.hand(input::Button::Left))?;
                Ok(format!("удержано {ms} мс @{x},{y}"))
            }
            Line::HoldKey(keys, ms) => {
                self.allow_keys(keys)?;
                self.show_typing(keys);
                control::note_own_keys(keys);
                input::hold_keys(keys, *ms)?;
                Ok(format!("удержано {ms} мс"))
            }
            Line::Down(keys) => {
                self.allow_keys(keys)?;
                self.roams.store(true, Ordering::SeqCst);
                input::press_down(keys)?;
                Ok("зажато".into())
            }
            Line::Up(keys) => {
                input::release(keys)?;
                Ok("отпущено".into())
            }
            Line::Touch { at, what } => self.touch(at, *what),
            Line::Paste(text) => self.paste(text.as_deref().or(self.text.as_deref())),
            Line::Click { at, how } => {
                let ((x, y), label) = self.place(at)?;
                let label = self.may_touch((x, y), label.as_deref())?;
                self.click(x, y, *how, &label)?;
                Ok(if label.is_empty() {
                    format!("@{x},{y}")
                } else {
                    format!("«{}» @{x},{y}", short(&label, 60))
                })
            }
            Line::Scroll { down, right, at } => {
                let (x, y) = match at {
                    Some(at) => self.place(at)?.0,
                    None => center(self.window()?.rect),
                };
                self.show_at(self.vcursor, x, y, Some("Прокрутка"), false);
                input::scroll_by(x, y, *down, *right, &self.hand(input::Button::Left))?;
                Ok("прокручено".into())
            }
            Line::Focus(query) => {
                screen::ensure_target_window(None, Some(query))?;
                self.show_working("Работаю");
                Ok(format!("«{}»", short(&self.window()?.title, 60)))
            }
            Line::Wait(ms) => self
                .pause(Duration::from_millis(*ms))
                .map(|()| String::new()),
            Line::WaitFor { text, secs } => {
                self.show_working(&format!("Жду «{}»", short(text, 40)));
                self.wait_for(text, *secs)
            }
            Line::Open(_) | Line::Secret { .. } => Err(stop("failed", "open")),
        }
    }
}

/// Where each finger goes, and how long it takes.
fn finger_paths(at: (i32, i32), what: Fingers) -> (Vec<Vec<(i32, i32)>>, u64) {
    let (x, y) = at;
    let around = |r: f64, turn: f64| {
        let (dx, dy) = (r * turn.cos(), r * turn.sin());
        ((dx.round()) as i32, (dy.round()) as i32)
    };
    // Two fingers opposite each other, both on their way in small steps.
    let two = |radius: &dyn Fn(f64) -> f64, turn: &dyn Fn(f64) -> f64| {
        [1, -1]
            .map(|side| {
                (0..=60)
                    .map(|i| {
                        let t = f64::from(i) / 60.0;
                        let (dx, dy) = around(radius(t), turn(t));
                        (x + side * dx, y + side * dy)
                    })
                    .collect()
            })
            .to_vec()
    };
    match what {
        Fingers::Tap => (vec![vec![at]], 60),
        Fingers::Pinch(k) => {
            // The wider position is 160 px from the middle.
            let (from, to) = if k >= 1.0 {
                (160.0 / k.min(8.0), 160.0)
            } else {
                (160.0, 160.0 * k.max(0.125))
            };
            (two(&|t| from + (to - from) * t, &|_| 0.0), 600)
        }
        Fingers::Turn(deg) => (
            two(&|_| 120.0, &|t| deg.to_radians() * t),
            (300.0 + deg.abs() * 5.0) as u64,
        ),
        Fingers::Swipe { dx, dy, fingers } => {
            let paths = (0..fingers as i32)
                .map(|i| {
                    // Side by side, across the way they go.
                    let off = (i * 2 - (fingers as i32 - 1)) * 32;
                    let (ox, oy) = if dx == 0 { (off, 0) } else { (0, off) };
                    (0..=60)
                        .map(|s| (x + ox + dx * s / 60, y + oy + dy * s / 60))
                        .collect()
                })
                .collect();
            (paths, 260)
        }
    }
}

fn short(s: &str, n: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= n {
        flat
    } else {
        flat.chars()
            .take(n - 1)
            .chain(std::iter::once('…'))
            .collect()
    }
}

/// The site open in this window, when it is a browser.
fn site_of(w: &winmgr::WindowInfo) -> Option<String> {
    let url = platform::browser::active_url(w.hwnd)?;
    let full = if url.contains("://") {
        url
    } else {
        format!("https://{url}")
    };
    url::Url::parse(&full).ok()?.host_str().map(str::to_string)
}

/// Asks the user on the island for a password or a one-time code and types it
/// into the field. The model learns only whether it worked.
async fn secret(
    ctx: &ToolCtx,
    stage: &Stage,
    field: Option<&str>,
    code: bool,
    // What to call it when it is neither a password nor a code.
    called: Option<&str>,
    typed: &mut Vec<String>,
) -> Done {
    let (st, name) = (stage.clone(), field.map(str::to_string));
    let ready = platform::blocking(move || {
        Ok(st
            .secret_field(name.as_deref(), code)
            .map(|w| (site_of(&w), w)))
    })
    .await?;
    let (site, window) = ready?;
    let place = site
        .clone()
        .unwrap_or_else(|| format!("{} («{}»)", window.process, short(&window.title, 40)));
    let (kind, label) = if code {
        ("code", "Код подтверждения")
    } else {
        ("password", "Пароль")
    };
    let label = called.unwrap_or(label);
    (ctx.progress)(&format!("Жду: {label} для {place}"));
    let hub = ctx.app.state::<Arc<Hub>>().inner().clone();
    let payload = SecretPromptPayload {
        prompt_id: uuid::Uuid::new_v4().to_string(),
        service_id: place.clone(),
        service_name: place.clone(),
        description: String::new(),
        note: None,
        kind,
        fields: vec![SecretFieldPrompt {
            key: "value".into(),
            label: label.into(),
            hint: Some(format!("Введу в поле на {place}")),
            link: None,
            placeholder: Some(label.into()),
            optional: false,
        }],
    };
    let answer = hub.request_secrets(payload, &ctx.cancel, SECRET_WAIT).await;
    let value = match answer {
        Ok(Some(mut v)) => v.remove("value").unwrap_or_default(),
        Ok(None) => {
            return Err(stop(
                "declined",
                format!("{label}: пользователь не стал вводить"),
            ))
        }
        Err(AppError::Timeout(_)) => {
            return Err(stop(
                "declined",
                format!("{label}: пользователь не ответил"),
            ))
        }
        Err(e) => return Err(e.into()),
    };
    if value.is_empty() {
        return Err(stop("declined", format!("{label}: пусто")));
    }
    if code {
        typed.push(value.clone());
    }
    let (st, name) = (stage.clone(), field.map(str::to_string));
    platform::blocking(move || {
        Ok(st.enter_secret(window.hwnd, name.as_deref(), code, &value, site.as_deref()))
    })
    .await?
}

/// An app by name, a web page, a folder or a document.
async fn open(ctx: &ToolCtx, what: &str) -> Done {
    let is_target = what.contains("://") || what.contains(":\\") || what.starts_with("ms-settings");
    let out = if is_target {
        if !matches!(apps::target_kind(what), "url" | "settings" | "folder") {
            return Err(stop(
                "needs_confirmation",
                "Файлы и программы по пути открывай через open_target",
            ));
        }
        apps::open_target(ctx.clone(), json!({ "target": what })).await?
    } else {
        apps::app_launch(ctx.clone(), json!({ "query": what })).await?
    };
    if out.ok {
        Ok(out.summary)
    } else {
        Err(stop("failed", out.summary))
    }
}

async fn computer_do(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: Args = parse(args)?;
    let script = compile(a.lines.lines())?;
    let aimed = match a.capture_id {
        Some(id) => Some(screen::capture_mapping(Some(id))?),
        None => None,
    };
    let aimed = control::begin(&ctx, aimed)?.filter(|_| a.capture_id.is_some());
    let state = ctx.state();
    let island = state.island.clone();
    let stage = Stage {
        app: Some(ctx.app.clone()),
        cancel: ctx.cancel.clone(),
        grants: ctx.consent.clone(),
        text: a.text.as_deref().map(Arc::from),
        allow_screen: screen::screen_allowed(&ctx).is_ok(),
        vcursor: state.store.settings().agent.virtual_cursor,
        island: island.hwnd(),
        aimed,
        with: String::new(),
        roams: Arc::default(),
    };
    let _let_go = LetGo;
    let history = state.history.clone();
    let window = a.window.clone();
    let hands = stage.clone();
    platform::blocking(move || {
        // The request may have been typed into Jarvis itself.
        super::quick::leave_jarvis(&history, "input_key", "");
        screen::ensure_target_window(None, window.as_deref())?;
        // The user sees who is at the computer before the first line runs.
        hands.show_working("Работаю");
        Ok(())
    })
    .await?;

    // What the user had copied comes back after our own pasting.
    let pastes = |l: &Line| match l {
        Line::Paste(Some(_)) => true,
        Line::Paste(None) => a.text.is_some(),
        _ => false,
    };
    let copied = if script.iter().any(|(_, l)| pastes(l)) {
        platform::blocking(platform::clipboard::read).await.ok()
    } else {
        None
    };
    island.suppress_pointer(true);
    let total = script.len();
    let mut report: Vec<String> = Vec::with_capacity(total);
    let mut done = 0usize;
    let mut stopped: Option<Stop> = None;
    let mut last_changed = None;
    let mut last_capture = None;
    // Something was done that only the screen itself can confirm.
    let mut unsure = false;
    let mut codes: Vec<String> = Vec::new();
    for (i, (source, line)) in script.into_iter().enumerate() {
        let shape = line.bare().clone();
        if ctx.cancel.is_cancelled() || input::aborted() {
            island.suppress_pointer(false);
            return Err(AppError::Cancelled);
        }
        // The user's Esc keeps working through a long script.
        control::begin(&ctx, None)?;
        (ctx.progress)(&format!("{}/{total} {}", i + 1, short(&source, 80)));
        let outcome = match &line {
            Line::Open(what) => {
                stage.show_working("Открываю");
                let r = open(&ctx, what).await;
                // Over to the window that has come up.
                stage.show_working("Работаю");
                r
            }
            Line::Secret { field, code } => {
                // The island has to take clicks while it asks.
                island.suppress_pointer(false);
                let r = secret(&ctx, &stage, field.as_deref(), *code, None, &mut codes).await;
                island.suppress_pointer(true);
                r
            }
            _ => {
                let stage = stage.clone();
                let line = line.clone();
                let acts = !matches!(line, Line::Wait(_) | Line::WaitFor { .. } | Line::Focus(_));
                let last = i + 1 == total;
                let ran = platform::blocking(move || {
                    if !acts {
                        return Ok((stage.run(&line), None));
                    }
                    if let Err(s) = stage.yield_to_user() {
                        return Ok((Err(s), None));
                    }
                    // The picture is only worth taking after the last line.
                    let show = stage.aimed.filter(|_| last);
                    let watch = control::Watch::start(stage.allow_screen, stage.island, show);
                    let r = stage.run(&line);
                    let view = r.is_ok().then(|| watch.finish());
                    Ok((r, view))
                })
                .await;
                match ran {
                    Ok((r, view)) => {
                        if let Some(v) = view {
                            last_changed = v.changed;
                            last_capture = Some(v);
                        }
                        r
                    }
                    Err(e) => Err(e.into()),
                }
            }
        };
        match outcome {
            Ok(note) => {
                done += 1;
                let mut entry = format!("{}. {}", i + 1, short(&source, 70));
                if !note.is_empty() {
                    let _ = write!(entry, " → {note}");
                }
                let looks_dead = last_changed == Some(false)
                    && matches!(
                        shape,
                        Line::Press { .. }
                            | Line::Click { .. }
                            | Line::Key(_)
                            | Line::Drag { .. }
                            | Line::Paste(_)
                    );
                if looks_dead {
                    entry.push_str(" (на экране ничего не изменилось)");
                }
                unsure |= looks_dead
                    || matches!(
                        shape,
                        Line::Click { .. }
                            | Line::Key(_)
                            | Line::Drag { .. }
                            | Line::Paste(_)
                            | Line::Hold { .. }
                            | Line::HoldKey(..)
                            | Line::Touch { .. }
                    )
                    || matches!(line, Line::Type { .. }) && !note.ends_with("в поле есть");
                report.push(entry);
            }
            Err(s) if s.code == "cancelled" => {
                island.suppress_pointer(false);
                return Err(AppError::Cancelled);
            }
            Err(s) => {
                report.push(format!("{}. {} ✗ {}", i + 1, short(&source, 70), s.why));
                stopped = Some(s);
                break;
            }
        }
    }
    island.suppress_pointer(false);
    if let Some(prev) = copied.filter(|c| c.text.is_some() || !c.files.is_empty()) {
        let _ = platform::blocking(move || {
            std::thread::sleep(Duration::from_millis(400));
            platform::clipboard::restore(&prev)
        })
        .await;
    }

    let used: usize = report.iter().map(|r| r.chars().count()).sum();
    let room = ELEMENTS_CHARS.min(3900usize.saturating_sub(used));
    // A model that sees gets the picture whenever the names alone may lie.
    let pictured = last_capture.as_ref().is_some_and(|v| v.capture.is_some());
    let settings = ctx.state().store.settings();
    let look = !pictured
        && (stopped.is_some() || unsure)
        && codes.is_empty()
        && screen::screen_allowed(&ctx).is_ok()
        && crate::ai::sees_pictures(&settings.provider.effective_base_url());
    let island_hwnd = island.hwnd();
    let (front, controls, picture) = platform::blocking(move || {
        let front = winmgr::foreground_window();
        let list = front
            .as_ref()
            .and_then(|w| uia::snapshot(winmgr::to_hwnd(w.hwnd), 160).ok())
            .map(|s| list_controls(&s, room, &codes))
            .unwrap_or_default();
        let picture = look.then(|| control::picture(island_hwnd)).flatten();
        Ok((front, list, picture))
    })
    .await?;

    let summary = match &stopped {
        None if total == 1 => report[0].clone(),
        None => format!("Сделано шагов: {done}"),
        Some(s) => format!("Сделано {done} из {total}, остановился: {}", s.why),
    };
    let mut out = ToolOutput {
        // Half a script is progress, not a failed call.
        ok: stopped.is_none() || done > 0,
        summary,
        data: json!({
            "steps": report,
            "finished": stopped.is_none(),
            "foreground": front.map(|w| json!({ "title": w.title, "process": w.process })),
            "controls": controls,
        }),
        images: vec![],
    };
    if let Some(s) = stopped {
        out.data["stoppedAt"] = json!(done + 1);
        out.data["code"] = json!(s.code);
        if !s.names.is_empty() {
            out.data["namesOnScreen"] = json!(s.names);
        }
        out.data["next"] = json!(match s.code {
            "needs_confirmation" => "Do this one step with its own tool (ui_act, input_click, input_key or open_target): the app will ask the user. Then continue the script from the next line.",
            "not_found" => "Do not repeat the same name. Pick one from namesOnScreen/controls, open the menu that holds it, or look with screen_read / screen_capture. The finished steps stay done: continue from here.",
            "password" => "Use the line `password` there: Jarvis asks the user for it on the island and types it itself.",
            "declined" => "The user keeps this step: say in one sentence what is left, and stop.",
            "blind" => "Look first (press by name, screen_read, or the attached picture), then click a point you saw.",
            _ => "The finished steps stay done: fix the cause and continue from this line.",
        });
    }
    let mut view = last_capture.unwrap_or_default();
    if picture.is_some() {
        view.capture = picture;
    }
    view.attach(&mut out);
    Ok(out)
}

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "computer_do",
        description: "Operate programs by a script of lines, no screenshot needed. Checks each line, stops at the first that fails, returns the controls on screen.",
        schema: object(
            json!({
                "lines": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "open \"App|URL\"; press \"Name\"; type \"Привет\" (at the cursor) or type \"Имя файла\" \"отчёт\" (into that field); key ctrl+s; click X Y (none: at the cursor), right_/double_/triple_/middle_click; move X Y (cursor stays), nudge DX DY; drag X Y X2 Y2 … or \"A\" \"B\", right_/middle_drag, draw X Y … (smooth stroke); scroll down 5 at X Y; hold X Y 800; hold_key w 800; down shift … up shift; add `with ctrl+alt` to any pointer line; touch: tap X Y, pinch X Y 2, rotate X Y 90, swipe left 400 3 at X Y; paste (puts `text` in through the clipboard); wait_for \"text\" 10; password \"Пароль\", code \"Код\""
                },
                "window": { "type": "string", "description": "Window title/process to bring to front first" },
                "text": { "type": "string", "description": "For the `paste` line: long text, table, SVG" },
                "capture_id": { "type": "integer", "description": "The picture `click X Y` is aimed by" }
            }),
            &["lines"],
        ),
        risk: |a| {
            if script_effects(a).is_empty() {
                Risk::Low
            } else {
                Risk::High
            }
        },
        title: |a| {
            let lines = serde_json::from_value::<Args>(a.clone())
                .map(|a| a.lines.lines())
                .unwrap_or_default();
            match lines.as_slice() {
                [] => "Действия на экране".into(),
                [one] => short(one, 60),
                [first, rest @ ..] => format!("{} и ещё {}", short(first, 44), rest.len()),
            }
        },
        timeout: Duration::from_secs(240),
        parallel_safe: false,
        handler: handler(computer_do),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: usize, role: &'static str, name: &str, at: (i32, i32, i32, i32)) -> ElementInfo {
        ElementInfo {
            id,
            role,
            name: name.into(),
            value: None,
            rect: Rect {
                x: at.0,
                y: at.1,
                width: at.2,
                height: at.3,
            },
            enabled: true,
            focused: false,
            actions: vec!["click"],
        }
    }

    fn win(process: &str, title: &str) -> winmgr::WindowInfo {
        winmgr::WindowInfo {
            hwnd: 1,
            title: title.into(),
            process: process.into(),
            pid: 1,
            class_name: "X".into(),
            state: "normal",
            foreground: true,
            rect: Rect::default(),
            monitor: String::new(),
        }
    }

    #[test]
    fn a_line_torn_in_two_is_put_together() {
        let read = |l: &[&str]| Script::Lines(l.iter().map(|s| s.to_string()).collect()).lines();
        assert_eq!(read(&["press", "Продолжить"]), [r#"press "Продолжить""#]);
        assert_eq!(
            read(&["press", "Город", "type", "Алматы"]),
            [r#"press "Город""#, r#"type "Алматы""#]
        );
        assert_eq!(
            read(&["press", "«ОК»", "key", "ctrl+s"]),
            ["press «ОК»", "key ctrl+s"]
        );
        // The text comes out as it was written.
        let odd = read(&["type", r#"путь C:\new и "кавычки""#]);
        assert_eq!(
            parse_line(&odd[0]).unwrap(),
            Line::Type {
                field: None,
                text: r#"путь C:\new и "кавычки""#.into(),
            }
        );
        // A command after a bare verb stays a command, and the script an error.
        let two = read(&["press", "key enter"]);
        assert_eq!(two, ["press", "key enter"]);
        assert!(compile(two).is_err());
        assert_eq!(read(&["key enter", "Город"]), ["key enter", "Город"]);
        assert_eq!(parse_line("ctrl+t").unwrap(), Line::Key("ctrl+t".into()));
        assert!(parse_line("enter").is_err() && parse_line("1+1").is_err());
    }

    #[test]
    fn lines_are_read_the_way_models_write_them() {
        let press = |name: &str, role: Option<&str>, how| Line::Press {
            name: name.into(),
            role: role.map(Into::into),
            how,
        };
        for (line, want) in [
            ("open \"Блокнот\"", Line::Open("Блокнот".into())),
            (
                "open Visual Studio Code",
                Line::Open("Visual Studio Code".into()),
            ),
            (
                "press «Сохранить как»",
                press("Сохранить как", None, Press::Once),
            ),
            (
                "press button \"OK\"",
                press("OK", Some("button"), Press::Once),
            ),
            (
                "double_press \"Отчёт.docx\"",
                press("Отчёт.docx", None, Press::Twice),
            ),
            (
                r#"type "Имя файла" "a \"b\"\nc""#,
                Line::Type {
                    field: Some("Имя файла".into()),
                    text: "a \"b\"\nc".into(),
                },
            ),
            (
                r#"type "C:\docs\a.txt""#,
                Line::Type {
                    field: None,
                    text: r"C:\docs\a.txt".into(),
                },
            ),
            (
                r#"type "text" "Привет, это Джарвис""#,
                Line::Type {
                    field: None,
                    text: "Привет, это Джарвис".into(),
                },
            ),
            ("key Ctrl + S", Line::Key("Ctrl+S".into())),
            ("key_enter", Line::Key("enter".into())),
            ("key_ctrl+s", Line::Key("ctrl+s".into())),
            (
                "password \"Пароль\"",
                Line::Secret {
                    field: Some("Пароль".into()),
                    code: false,
                },
            ),
            (
                "code",
                Line::Secret {
                    field: None,
                    code: true,
                },
            ),
            (
                "scroll up 5",
                Line::Scroll {
                    down: -5,
                    right: 0,
                    at: None,
                },
            ),
            ("wait 90000", Line::Wait(15000)),
            // 2026-12-30: Gemini wrote «wait 1» and got 20 ms.
            ("wait 1", Line::Wait(1000)),
            ("wait 700", Line::Wait(700)),
            ("paste", Line::Paste(None)),
            (
                r#"paste "два слова""#,
                Line::Paste(Some("два слова".into())),
            ),
            (
                "drag 10 20 300 400",
                Line::Drag {
                    path: vec![Target::At(10.0, 20.0), Target::At(300.0, 400.0)],
                    curve: false,
                    button: input::Button::Left,
                },
            ),
            (
                "wait_for \"Готово\" 20",
                Line::WaitFor {
                    text: "Готово".into(),
                    secs: 20,
                },
            ),
        ] {
            assert_eq!(parse_line(line).as_ref(), Ok(&want), "{line}");
        }
    }

    #[test]
    fn gestures_are_read() {
        let at = |x, y| Target::At(x, y);
        for (line, want) in [
            (
                "click",
                Line::Click {
                    at: Target::Here,
                    how: Press::Once,
                },
            ),
            (
                "middle_click 5 6",
                Line::Click {
                    at: at(5.0, 6.0),
                    how: Press::Middle,
                },
            ),
            (
                "click 5 6 with ctrl+shift",
                Line::With(
                    "ctrl+shift".into(),
                    Box::new(Line::Click {
                        at: at(5.0, 6.0),
                        how: Press::Once,
                    }),
                ),
            ),
            (
                "drag \"Слой 1\" \"Группа\" with alt",
                Line::With(
                    "alt".into(),
                    Box::new(Line::Drag {
                        path: vec![
                            Target::Named("Слой 1".into()),
                            Target::Named("Группа".into()),
                        ],
                        curve: false,
                        button: input::Button::Left,
                    }),
                ),
            ),
            (
                "draw 1 2 3 4 5 6",
                Line::Drag {
                    path: vec![at(1.0, 2.0), at(3.0, 4.0), at(5.0, 6.0)],
                    curve: true,
                    button: input::Button::Left,
                },
            ),
            (
                "scroll down 2 at 10 20",
                Line::Scroll {
                    down: 2,
                    right: 0,
                    at: Some(at(10.0, 20.0)),
                },
            ),
            ("hover \"Файл\"", Line::Move(Target::Named("Файл".into()))),
            ("nudge -40 0", Line::Nudge(-40, 0)),
            (
                "hold 10 20 900",
                Line::Hold {
                    at: at(10.0, 20.0),
                    ms: 900,
                },
            ),
            (
                "hold \"Запись\" 1500",
                Line::Hold {
                    at: Target::Named("Запись".into()),
                    ms: 1500,
                },
            ),
            ("hold_key w 700", Line::HoldKey("w".into(), 700)),
            ("down shift", Line::Down("shift".into())),
            ("up shift", Line::Up("shift".into())),
            (
                "swipe left 300 3 at 500 500",
                Line::Touch {
                    at: at(500.0, 500.0),
                    what: Fingers::Swipe {
                        dx: -300,
                        dy: 0,
                        fingers: 3,
                    },
                },
            ),
            (
                "pinch 500 500 2",
                Line::Touch {
                    at: at(500.0, 500.0),
                    what: Fingers::Pinch(2.0),
                },
            ),
        ] {
            assert_eq!(parse_line(line).as_ref(), Ok(&want), "{line}");
        }
        for bad in [
            "move",
            "drag 1 2 3",
            "drag 1 2",
            "click 1 2 with win",
            "key a with ctrl",
            "pinch 1 2 0",
            "swipe",
        ] {
            assert!(parse_line(bad).is_err(), "{bad}");
        }
        // The names of keys are known only where keys can be pressed.
        #[cfg(windows)]
        assert!(compile(vec!["down нечто".into()]).is_err());
    }

    #[test]
    fn a_dragged_or_held_button_counts_by_its_name() {
        let e = |l: &str| script_effects(&json!({ "lines": [l] }));
        assert!(!e("hold \"Удалить\" 900").is_empty());
        assert!(!e("press \"Оплатить\" with ctrl").is_empty());
        assert!(!e("drag \"Файл\" \"Удалить\"").is_empty());
        assert!(e("hover \"Удалить\"").is_empty());
    }

    #[test]
    fn fingers_start_and_end_where_they_should() {
        let gap = |p: &[Vec<(i32, i32)>], i: usize| (p[0][i].0 - p[1][i].0).abs();
        let (out, _) = finger_paths((500, 500), Fingers::Pinch(2.0));
        assert_eq!(gap(&out, 60), gap(&out, 0) * 2);
        let (three, _) = finger_paths(
            (500, 500),
            Fingers::Swipe {
                dx: -300,
                dy: 0,
                fingers: 3,
            },
        );
        assert_eq!(three.len(), 3);
        assert_eq!((three[1][0], three[1][60]), ((500, 500), (200, 500)));
    }

    #[test]
    fn a_bad_line_stops_the_script_before_it_starts() {
        let bad = |l: &str| compile(vec!["key enter".into(), l.into()]).is_err();
        for l in [
            "press",
            "click OK",
            "dance",
            "type \"abc",
            "scroll sideways",
        ] {
            assert!(bad(l), "{l}");
        }
        assert!(compile(vec![]).is_err());
        assert!(compile(vec!["key a".into(); MAX_LINES + 1]).is_err());
        let one = serde_json::from_value::<Args>(json!({ "lines": "key a\n\n key b " })).unwrap();
        assert_eq!(one.lines.lines(), ["key a", "key b"]);
    }

    #[test]
    fn the_control_wins_over_text_that_mentions_it() {
        let els = [
            el(
                0,
                "text",
                "Нажмите «Сохранить», чтобы записать документ на диск и продолжить работу",
                (0, 0, 600, 20),
            ),
            el(1, "text", "Сохранить", (0, 40, 80, 20)),
            el(2, "button", "Сохранить", (0, 80, 80, 20)),
            el(
                3,
                "menuitem",
                "Сохранить как… Ctrl+Shift+S",
                (0, 120, 200, 20),
            ),
        ];
        assert_eq!(pick(&els, "сохранить", None).unwrap().id, 2);
        assert_eq!(pick(&els, "Сохранить как", None).unwrap().id, 3);
        assert!(pick(&els, "Удалить", None).is_none());
        let mut off = els.to_vec();
        off[2].enabled = false;
        assert_eq!(pick(&off, "Сохранить", Some("button")).map(|e| e.id), None);
    }

    /// Live 2026-12-30: ctrl+v went to «Свернуть» of Telegram's title bar and
    /// JARVIS reported the pictures as pasted.
    #[test]
    fn keys_do_not_go_to_the_title_bar() {
        let f = |role, name: &str| uia::Focused {
            role,
            name: name.into(),
            value: None,
            password: false,
            editable: false,
        };
        assert!(is_caption_button(&f("button", "Свернуть")));
        assert!(is_caption_button(&f("button", "Close")));
        assert!(!is_caption_button(&f("button", "Отправить")));
        assert!(!is_caption_button(&f("document", "Закрыть")));
        assert!(is_global_key("win+d") && is_global_key("alt+f4") && !is_global_key("ctrl+v"));
        let window = Rect {
            x: 0,
            y: 0,
            width: 1000,
            height: 800,
        };
        let els = [
            el(0, "button", "Свернуть", (900, 0, 40, 30)),
            el(1, "list", "Чаты", (0, 40, 300, 760)),
            el(2, "document", "Холст", (300, 40, 700, 760)),
            el(3, "edit", "Поиск", (10, 45, 200, 24)),
        ];
        assert_eq!(main_content(&els, window).unwrap().id, 2);
        assert_eq!(main_content(&els[..2], window).unwrap().id, 1);
        assert!(main_content(&els[3..], window).is_none());
    }

    #[test]
    fn a_typed_code_is_kept_out_of_the_answer() {
        let mut e = el(0, "edit", "Код", (0, 0, 100, 20));
        e.value = Some("482 913".into());
        let s = Snapshot {
            snapshot_id: 1,
            hwnd: 1,
            window_title: "Вход".into(),
            elements: vec![e],
            total_found: 1,
            elapsed_ms: 0,
        };
        assert!(list_controls(&s, 500, &[]).contains("482 913"));
        let shown = list_controls(&s, 500, &["482 913".into()]);
        assert!(
            shown.contains("скрыто") && !shown.contains("482"),
            "{shown}"
        );
    }

    #[test]
    fn a_field_is_found_by_its_name_or_the_label_beside_it() {
        let els = [
            el(0, "text", "Имя", (10, 10, 40, 20)),
            el(1, "edit", "", (60, 8, 200, 24)),
            el(2, "text", "Почта", (10, 60, 40, 20)),
            el(3, "edit", "", (10, 84, 200, 24)),
            el(4, "edit", "Поиск", (400, 10, 200, 24)),
            el(5, "button", "Поиск", (610, 10, 40, 24)),
        ];
        assert_eq!(pick_field(&els, "Имя").unwrap().id, 1);
        assert_eq!(pick_field(&els, "Почта").unwrap().id, 3);
        assert_eq!(pick_field(&els, "поиск").unwrap().id, 4);
        assert!(pick_field(&els, "Телефон").is_none());
    }

    #[test]
    fn enter_means_different_things_in_different_windows() {
        let e = |k: &str, w: &winmgr::WindowInfo| key_effects(k, Some(w), None, true);
        assert_eq!(
            e("enter", &win("telegram.exe", "Маша")),
            [Effect::Send].into()
        );
        assert_eq!(
            e("enter", &win("pwsh.exe", "pwsh")),
            [Effect::Terminal].into()
        );
        assert!(e("enter", &win("notepad.exe", "a.txt")).is_empty());
        assert!(e("a", &win("pwsh.exe", "pwsh")).is_empty());
        assert!(e("up", &win("pwsh.exe", "pwsh")).is_empty());
        for k in ["ctrl+m", "ctrl+v", "ctrl+shift+v"] {
            assert_eq!(
                e(k, &win("pwsh.exe", "pwsh")),
                [Effect::Terminal].into(),
                "{k}"
            );
        }
        assert_eq!(
            e("enter", &win("SearchHost.exe", "Поиск")),
            [Effect::Terminal].into()
        );
        assert_eq!(
            e("delete", &win("explorer.exe", "Документы")),
            [Effect::Delete].into()
        );
        assert!(e("delete", &win("notepad.exe", "a.txt")).is_empty());
        let slack = win("slack.exe", "общий");
        assert_eq!(
            type_effects("привет\n", Some(&slack), true),
            [Effect::Send].into()
        );
        assert!(type_effects("привет", Some(&slack), true).is_empty());
    }

    #[test]
    fn enter_on_a_focused_button_presses_that_button() {
        let f = uia::Focused {
            role: "button",
            name: "Оплатить".into(),
            value: None,
            password: false,
            editable: false,
        };
        let shop = win("chrome.exe", "Магазин");
        assert_eq!(
            key_effects("enter", Some(&shop), Some(&f), true),
            [Effect::Pay].into()
        );
        let edit = uia::Focused {
            editable: true,
            ..f
        };
        assert!(key_effects("enter", Some(&shop), Some(&edit), true).is_empty());
    }

    #[test]
    fn blind_clicks_are_for_full_control_only() {
        assert!(point_effects(None, true).is_empty());
        assert!(!point_effects(None, false).is_empty());
        let pay = ["Оплатить".to_string()];
        assert_eq!(point_effects(Some(&pay), true), [Effect::Pay].into());
    }

    #[test]
    fn the_script_shows_its_risk_before_it_starts() {
        let risk = tools()[0].risk;
        assert_eq!(
            risk(&json!({ "lines": ["press \"Файл\"", "key ctrl+s"] })),
            Risk::Low
        );
        assert_eq!(risk(&json!({ "lines": ["press \"Удалить\""] })), Risk::High);
    }

    /// Finds the controls of a small window of its own by name and works them
    /// through UI Automation. No mouse, no keys, no focus taken, so it is safe
    /// while somebody is at the computer:
    /// `cargo test --lib script_names_live -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore = "opens a window for a few seconds"]
    fn script_names_live() {
        use std::os::windows::process::CommandExt;
        const NO_CONSOLE: u32 = 0x0800_0000;
        let title = "JARVIS names test";
        let form = format!(
            r#"Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition 'public class Quiet : System.Windows.Forms.Form {{ protected override bool ShowWithoutActivation {{ get {{ return true; }} }} }}'
$f = New-Object Quiet -Property @{{ Text='{title}'; Width=420; Height=220; StartPosition='Manual'; Location='40,500' }}
$l = New-Object Windows.Forms.Label -Property @{{ Text='Имя клиента'; Left=20; Top=22; Width=110 }}
$t = New-Object Windows.Forms.TextBox -Property @{{ Left=140; Top=20; Width=220; TabIndex=1 }}
$n = New-Object Windows.Forms.Label -Property @{{ Text='Нажмите «Сохранить отчёт», когда закончите'; Left=20; Top=60; Width=360 }}
$b = New-Object Windows.Forms.Button -Property @{{ Text='Сохранить отчёт'; Left=20; Top=100; Width=160 }}
$c = New-Object Windows.Forms.Button -Property @{{ Text='Отмена'; Left=200; Top=100; Width=100 }}
$b.add_Click({{ $n.Text = 'Сохранено: ' + $t.Text }})
$f.Controls.AddRange(@($l, $t, $n, $b, $c))
[void]$f.ShowDialog()"#
        );
        let utf16: Vec<u8> = form.encode_utf16().flat_map(u16::to_le_bytes).collect();
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
        let mut child = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-EncodedCommand", &encoded])
            .creation_flags(NO_CONSOLE)
            .spawn()
            .unwrap();
        let result = std::panic::catch_unwind(|| {
            platform::com::ensure_mta();
            let started = Instant::now();
            let look = || {
                winmgr::find_windows(title)
                    .into_iter()
                    .next()
                    .and_then(|w| uia::snapshot(winmgr::to_hwnd(w.hwnd), 500).ok())
            };
            let first = loop {
                match look() {
                    Some(s) if pick(&s.elements, "отмена", None).is_some() => break s,
                    _ => assert!(started.elapsed() < Duration::from_secs(15), "no window"),
                }
                std::thread::sleep(Duration::from_millis(100));
            };
            let t = Instant::now();
            let field = pick_field(&first.elements, "имя клиента").expect("the field by its label");
            uia::act(first.snapshot_id, field.id, "set_value", Some("Анна")).unwrap();
            let s = look().unwrap();
            let save = pick(&s.elements, "сохранить отчет", None).expect("the button");
            assert_eq!(save.role, "button", "not the hint that mentions it");
            uia::act(s.snapshot_id, save.id, "invoke", None).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            let after = look().unwrap();
            let shown = list_controls(&after, ELEMENTS_CHARS, &[]);
            println!(
                "{shown}\nfound, filled, pressed, read back in {:?}",
                t.elapsed()
            );
            assert!(shown.contains("Сохранено: Анна"));
        });
        let _ = child.kill();
        let _ = child.wait();
        result.unwrap();
    }
}
