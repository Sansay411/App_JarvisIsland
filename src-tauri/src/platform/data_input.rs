#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Right,
    Middle,
    /// The side buttons of a mouse.
    Back,
    Forward,
}

/// The user stopped the control session: input in progress ends at once.
static ABORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_aborted(on: bool) {
    ABORTED.store(on, std::sync::atomic::Ordering::SeqCst);
}

pub fn aborted() -> bool {
    ABORTED.load(std::sync::atomic::Ordering::SeqCst)
}

/// One name per key, however a model spells it. The risk check and the press
/// both go through here: a spelling only one of them knew would slip past.
pub fn canonical_key(name: &str) -> String {
    let n = name.trim().to_lowercase();
    match n.as_str() {
        "control" => "ctrl",
        "windows" | "meta" | "super" | "cmd" | "command" => "win",
        "option" => "alt",
        "return" => "enter",
        "escape" => "esc",
        "del" => "delete",
        "ins" => "insert",
        "spacebar" => "space",
        "caps" => "capslock",
        "pgup" | "page_up" => "pageup",
        "pgdn" | "page_down" => "pagedown",
        "prtsc" | "prtscn" => "printscreen",
        "contextmenu" | "apps" => "menu",
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        "slash" => "/",
        "backslash" => "\\",
        "period" | "dot" => ".",
        "comma" => ",",
        "semicolon" => ";",
        "quote" => "'",
        "backquote" | "ё" => "`",
        "minus" => "-",
        "equal" => "=",
        "plus" => "+",
        // Cyrillic letters that look like the Latin ones of a chord.
        "с" => "c",
        "а" => "a",
        "х" => "x",
        "м" => "m",
        "е" => "e",
        "о" => "o",
        "р" => "p",
        "в" => "b",
        "т" => "t",
        "н" => "h",
        "к" => "k",
        "у" => "y",
        other => other,
    }
    .to_string()
}

/// "ctrl+shift+t" → its keys by their one name; the plus itself is a key in
/// "ctrl++".
pub fn chord_parts(chord: &str) -> Vec<String> {
    let c = chord.trim();
    let (head, plus) = match c.strip_suffix('+') {
        Some(h) if h.is_empty() || h.trim_end().ends_with('+') => (h, true),
        _ => (c, false),
    };
    let mut parts: Vec<String> = head
        .split('+')
        .map(canonical_key)
        .filter(|p| !p.is_empty())
        .collect();
    if plus {
        parts.push("+".into());
    }
    parts
}

/// A smooth line through all the points (Catmull-Rom).
pub fn smooth(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let p = |i: isize| {
        let (x, y) = points[i.clamp(0, n as isize - 1) as usize];
        (x as f64, y as f64)
    };
    let mut out = vec![points[0]];
    for i in 0..n as isize - 1 {
        let (a, b, c, d) = (p(i - 1), p(i), p(i + 1), p(i + 2));
        let at = |a: f64, b: f64, c: f64, d: f64, t: f64| {
            0.5 * (2.0 * b
                + (c - a) * t
                + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                + (3.0 * b - a - 3.0 * c + d) * t * t * t)
        };
        for s in 1..=12 {
            let t = s as f64 / 12.0;
            out.push((
                at(a.0, b.0, c.0, d.0, t).round() as i32,
                at(a.1, b.1, c.1, d.1, t).round() as i32,
            ));
        }
    }
    out
}

/// Walks the line in even steps of `step` pixels, longer ones when there
/// would be more than `most`. Ends exactly at the last point.
pub fn even_steps(line: &[(i32, i32)], step: f64, most: usize) -> Vec<(i32, i32)> {
    let gap = |a: (i32, i32), b: (i32, i32)| ((b.0 - a.0) as f64).hypot((b.1 - a.1) as f64);
    let total: f64 = line.windows(2).map(|w| gap(w[0], w[1])).sum();
    let step = step.max(total / most.max(1) as f64).max(1.0);
    let mut out = Vec::new();
    let mut left = step;
    for w in line.windows(2) {
        let len = gap(w[0], w[1]);
        let mut at = left;
        while at < len {
            let t = at / len;
            out.push((
                w[0].0 + ((w[1].0 - w[0].0) as f64 * t).round() as i32,
                w[0].1 + ((w[1].1 - w[0].1) as f64 * t).round() as i32,
            ));
            at += step;
        }
        left = at - len;
    }
    if let Some(&end) = line.last() {
        if out.last() != Some(&end) {
            out.push(end);
        }
    }
    out
}

/// The points that matter in a hand-drawn line: the rest lie within `slack`
/// pixels of it (Ramer-Douglas-Peucker).
pub fn simplify(line: &[(i32, i32)], slack: f64) -> Vec<(i32, i32)> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let (a, b) = (line[0], line[line.len() - 1]);
    let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    let square = dx * dx + dy * dy;
    // From the piece between the ends: a stroke may go past one and return.
    let off = |p: (i32, i32)| {
        let (px, py) = ((p.0 - a.0) as f64, (p.1 - a.1) as f64);
        let t = if square < 1.0 {
            0.0
        } else {
            ((px * dx + py * dy) / square).clamp(0.0, 1.0)
        };
        (px - t * dx).hypot(py - t * dy)
    };
    let (far, dist) = line
        .iter()
        .enumerate()
        .map(|(i, &p)| (i, off(p)))
        .fold((0, 0.0), |m, x| if x.1 > m.1 { x } else { m });
    if dist <= slack {
        return vec![a, b];
    }
    let mut out = simplify(&line[..=far], slack);
    out.pop();
    out.extend(simplify(&line[far..], slack));
    out
}

/// What the user's hand did, while a task is being shown.
#[derive(Debug, Clone, PartialEq)]
pub enum Hand {
    Move {
        x: i32,
        y: i32,
    },
    Button {
        button: Button,
        down: bool,
        x: i32,
        y: i32,
    },
    /// In parts of a notch (120 is one).
    Wheel {
        down: i32,
        right: i32,
        x: i32,
        y: i32,
    },
    Key {
        vk: u16,
        down: bool,
        /// What it types, when it types something.
        text: Option<String>,
    },
}

/// `at`: milliseconds since the watching began.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub at: u64,
    pub what: Hand,
}

/// The name of a key by its Windows code, one that `key_chord` understands.
pub fn key_name(vk: u16) -> Option<String> {
    let named = match vk {
        0x08 => "backspace",
        0x09 => "tab",
        0x0D => "enter",
        0x13 => "pause",
        0x14 => "capslock",
        0x1B => "esc",
        0x20 => "space",
        0x21 => "pageup",
        0x22 => "pagedown",
        0x23 => "end",
        0x24 => "home",
        0x25 => "left",
        0x26 => "up",
        0x27 => "right",
        0x28 => "down",
        0x2C => "printscreen",
        0x2D => "insert",
        0x2E => "delete",
        0x5D => "menu",
        0x6A => "multiply",
        0x6B => "add",
        0x6D => "subtract",
        0x6E => "decimal",
        0x6F => "divide",
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC => "\\",
        0xDD => "]",
        0xDE => "'",
        0x30..=0x39 | 0x41..=0x5A => {
            return Some((vk as u8 as char).to_ascii_lowercase().to_string())
        }
        0x60..=0x69 => return Some(format!("num{}", vk - 0x60)),
        0x70..=0x87 => return Some(format!("f{}", vk - 0x70 + 1)),
        _ => return None,
    };
    Some(named.into())
}

/// Ctrl, Shift, Alt or Win by its code.
pub fn modifier_name(vk: u16) -> Option<&'static str> {
    Some(match vk {
        0x10 | 0xA0 | 0xA1 => "shift",
        0x11 | 0xA2 | 0xA3 => "ctrl",
        0x12 | 0xA4 | 0xA5 => "alt",
        0x5B | 0x5C => "win",
        _ => return None,
    })
}

#[cfg(test)]
mod line_tests {
    use super::*;

    #[test]
    fn a_stroke_goes_through_its_points_and_ends_exactly() {
        let points = [(0, 0), (100, 50), (200, 0)];
        let line = smooth(&points);
        assert!(points.iter().all(|p| line.contains(p)), "{line:?}");
        let steps = even_steps(&line, 9.0, 420);
        assert_eq!(steps.last(), Some(&(200, 0)));
        let gap = |a: (i32, i32), b: (i32, i32)| ((b.0 - a.0) as f64).hypot((b.1 - a.1) as f64);
        assert!(steps.windows(2).all(|w| gap(w[0], w[1]) <= 11.0));
        // A very long way is walked in bigger steps, not in thousands.
        assert!(even_steps(&[(0, 0), (100_000, 0)], 9.0, 420).len() <= 421);
        assert_eq!(even_steps(&[(5, 5), (5, 5)], 9.0, 420), [(5, 5)]);
    }

    #[test]
    fn a_line_keeps_only_the_points_that_matter() {
        let straight: Vec<_> = (0..50).map(|i| (i * 4, i % 2)).collect();
        assert_eq!(simplify(&straight, 2.0), [(0, 0), (196, 1)]);
        let corner: Vec<_> = (0..20)
            .map(|i| (i * 5, 0))
            .chain((0..20).map(|i| (100, i * 5)))
            .collect();
        assert_eq!(simplify(&corner, 2.0), [(0, 0), (100, 0), (100, 95)]);
        // There and back along the same line.
        let back: Vec<_> = (0..=20).chain((0..20).rev()).map(|i| (i * 5, 0)).collect();
        assert_eq!(simplify(&back, 2.0), [(0, 0), (100, 0), (0, 0)]);
    }
}
