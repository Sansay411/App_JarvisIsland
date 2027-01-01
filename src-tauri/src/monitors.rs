//! Several monitors the way people speak of them: «второй монитор», «на левом
//! экране», «на другой». The primary one is always number 1, the rest are
//! counted from left to right.

use crate::platform::display::{self, MonitorInfo};

/// Monitors in the order of their numbers.
pub fn numbered(mut list: Vec<MonitorInfo>) -> Vec<MonitorInfo> {
    list.sort_by_key(|m| (!m.primary, m.bounds.x, m.bounds.y));
    list
}

pub fn all() -> Vec<MonitorInfo> {
    numbered(display::list_monitors())
}

pub fn number_of(list: &[MonitorInfo], id: isize) -> Option<usize> {
    list.iter().position(|m| m.id == id).map(|i| i + 1)
}

/// The monitor called `spec`: a number, a side, «primary» or «other» (than the
/// one `here`, where the window or the cursor is now).
pub fn pick<'a>(
    list: &'a [MonitorInfo],
    spec: &str,
    here: Option<isize>,
) -> Option<&'a MonitorInfo> {
    let s = spec.trim().to_lowercase();
    if let Ok(n) = s.parse::<usize>() {
        return list.get(n.checked_sub(1)?);
    }
    // The name that tool results show, `\\.\DISPLAY2`.
    if let Some(m) = list.iter().find(|m| m.name.to_lowercase() == s) {
        return Some(m);
    }
    let has = |words: &[&str]| words.iter().any(|w| s.starts_with(w));
    let x = |m: &&MonitorInfo| m.bounds.center().0;
    let y = |m: &&MonitorInfo| m.bounds.center().1;
    if has(&["left", "лев"]) {
        list.iter().min_by_key(x)
    } else if has(&["right", "прав"]) {
        list.iter().max_by_key(x)
    } else if has(&["top", "upper", "above", "верх"]) {
        list.iter().min_by_key(y)
    } else if has(&["bottom", "lower", "below", "ниж"]) {
        list.iter().max_by_key(y)
    } else if has(&["primary", "main", "основн", "главн", "перв"]) {
        list.first()
    } else if has(&["second", "втор"]) {
        list.get(1)
    } else if has(&["third", "трет"]) {
        list.get(2)
    } else if has(&["other", "next", "друг", "следующ", "сосед"]) {
        let now = here
            .and_then(|id| list.iter().position(|m| m.id == id))
            .unwrap_or(0);
        (list.len() > 1).then(|| &list[(now + 1) % list.len()])
    } else {
        None
    }
}

/// Where `m` stands next to the primary monitor.
fn side(m: &MonitorInfo, primary: &MonitorInfo) -> &'static str {
    let (a, b) = (m.bounds, primary.bounds);
    if a.x + a.width <= b.x {
        "left of 1"
    } else if a.x >= b.x + b.width {
        "right of 1"
    } else if a.y + a.height <= b.y {
        "above 1"
    } else if a.y >= b.y + b.height {
        "below 1"
    } else {
        "same place as 1"
    }
}

/// One line for the model; nothing with a single monitor.
pub fn describe(
    list: &[MonitorInfo],
    cursor: Option<(i32, i32)>,
    active: Option<isize>,
) -> Option<String> {
    let primary = list.first()?;
    if list.len() < 2 {
        return None;
    }
    let each: Vec<String> = list
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let b = m.bounds;
            let place = if i == 0 { "primary" } else { side(m, primary) };
            let mut s = format!(
                "{} = {place}, {}x{} at {},{}",
                i + 1,
                b.width,
                b.height,
                b.x,
                b.y
            );
            if active == Some(m.id) {
                s.push_str(", active window");
            }
            if cursor.is_some_and(|(x, y)| b.contains(x, y)) {
                s.push_str(", mouse");
            }
            s
        })
        .collect();
    Some(format!("- Monitors: {}\n", each.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::display::Rect;

    fn mon(id: isize, primary: bool, x: i32, y: i32) -> MonitorInfo {
        let bounds = Rect {
            x,
            y,
            width: 1920,
            height: 1080,
        };
        MonitorInfo {
            id,
            name: format!("D{id}"),
            primary,
            bounds,
            work_area: bounds,
            scale: 1.0,
        }
    }

    #[test]
    fn monitors_are_found_by_number_side_and_from_here() {
        // The owner's desk with a third screen above.
        let l = numbered(vec![
            mon(7, false, -1920, 0),
            mon(3, false, 0, -1080),
            mon(5, true, 0, 0),
        ]);
        let ids: Vec<isize> = l.iter().map(|m| m.id).collect();
        assert_eq!(ids, [5, 7, 3]);
        let p = |s: &str, here| pick(&l, s, here).map(|m| m.id);
        assert_eq!(p("1", None), Some(5));
        assert_eq!(p("2", None), Some(7));
        assert_eq!(p("4", None), None);
        assert_eq!(p("0", None), None);
        assert_eq!(p("левый", None), Some(7));
        assert_eq!(p("above", None), Some(3));
        assert_eq!(p("primary", None), Some(5));
        assert_eq!(p("третий", None), Some(3));
        assert_eq!(p("другой", Some(5)), Some(7));
        assert_eq!(p("other", Some(3)), Some(5));
        assert_eq!(p("d3", None), Some(3));
        assert_eq!(p("somewhere", None), None);
        assert_eq!(pick(&l[..1], "other", Some(5)).map(|m| m.id), None);
    }

    #[test]
    fn the_model_is_told_about_several_monitors_only() {
        let l = numbered(vec![mon(7, false, -1920, 0), mon(5, true, 0, 0)]);
        assert!(describe(&l[..1], None, None).is_none());
        let s = describe(&l, Some((-10, 5)), Some(5)).unwrap();
        assert_eq!(
            s,
            "- Monitors: 1 = primary, 1920x1080 at 0,0, active window; 2 = left of 1, 1920x1080 at -1920,0, mouse\n"
        );
    }
}
