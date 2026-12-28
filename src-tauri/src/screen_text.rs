//! Where things really are on screen, so the companion's marks land on
//! them. A model reading a screenshot guesses coordinates to within tens of
//! pixels (seen 2026-11-30: boxes around Telegram messages drifted left and
//! down by a line). Two fixes:
//!  * by text: the words the user sees are found with Windows OCR and the
//!    mark goes around exactly those words (`find`);
//!  * by coordinates: a guessed box is pulled onto the UI Automation element
//!    or the recognised text lines under it (`snap`).
//!
//! The matching here is pure and tested; `read` captures and recognises.

use crate::error::AppResult;
use crate::platform::display::Rect;

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    /// Normalised for matching: lower case, «ё» → «е», letters and digits.
    pub norm: String,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub words: Vec<Word>,
    pub rect: Rect,
}

pub fn norm(s: &str) -> String {
    s.to_lowercase()
        .replace('ё', "е")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric() && c != 'ё' && c != 'Ё')
        .map(norm)
        .filter(|t| !t.is_empty())
        .collect()
}

pub fn union(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = (a.x + a.width).max(b.x + b.width);
    let y1 = (a.y + a.height).max(b.y + b.height);
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

fn inter_area(a: Rect, b: Rect) -> i64 {
    let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    if w <= 0 || h <= 0 {
        0
    } else {
        w as i64 * h as i64
    }
}

fn area(r: Rect) -> i64 {
    r.width.max(0) as i64 * r.height.max(0) as i64
}

fn grow(r: Rect, dx: i32, dy: i32) -> Rect {
    Rect {
        x: r.x - dx,
        y: r.y - dy,
        width: r.width + 2 * dx,
        height: r.height + 2 * dy,
    }
}

/// Lines from OCR boxes (image pixels) placed at `origin` on the screen.
pub fn lines_from(raw: Vec<Vec<(String, [f64; 4])>>, origin: (i32, i32)) -> Vec<Line> {
    raw.into_iter()
        .filter_map(|ws| {
            let words: Vec<Word> = ws
                .into_iter()
                .map(|(text, b)| Word {
                    norm: norm(&text),
                    text,
                    rect: Rect {
                        x: origin.0 + b[0].round() as i32,
                        y: origin.1 + b[1].round() as i32,
                        width: b[2].round().max(1.0) as i32,
                        height: b[3].round().max(1.0) as i32,
                    },
                })
                .collect();
            let rect = words.iter().map(|w| w.rect).reduce(union)?;
            Some(Line { words, rect })
        })
        .collect()
}

fn lev(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1)
                .min(cur[j - 1] + 1)
                .min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// A query word against a recognised one: exact, the same stem (Russian
/// endings), or one or two OCR slips in a longer word.
fn word_match(q: &str, w: &str) -> bool {
    if q.is_empty() || w.is_empty() {
        return false;
    }
    if q == w {
        return true;
    }
    let (qn, wn) = (q.chars().count(), w.chars().count());
    if qn >= 5 && wn >= 4 {
        let stem: String = q.chars().take(qn.saturating_sub(2).max(4)).collect();
        if w.starts_with(&stem) {
            return true;
        }
    }
    let tol = if qn >= 8 {
        2
    } else if qn >= 4 {
        1
    } else {
        0
    };
    tol > 0 && lev(q, w) <= tol
}

/// The line right below `i` in the same column (a message wrapped onto the
/// next line), if any.
fn next_below(lines: &[Line], i: usize) -> Option<usize> {
    let a = lines[i].rect;
    let h = a.height.max(8);
    lines
        .iter()
        .enumerate()
        .filter(|(j, b)| {
            *j != i
                && b.rect.y >= a.y + a.height / 2
                && b.rect.y - (a.y + a.height) <= h + h / 2
                && b.rect.x < a.x + a.width
                && a.x < b.rect.x + b.rect.width
        })
        .min_by_key(|(_, b)| b.rect.y)
        .map(|(j, _)| j)
}

/// Where `query` is written: the box around the matched words, across up to
/// six wrapped lines. `None` when less than ~60% of its words are there.
pub fn find(lines: &[Line], query: &str) -> Option<Rect> {
    find_near(lines, query, None)
}

/// As `find`; when the words are on screen more than once, the place
/// nearest to `near` (the model's rough guess) wins.
pub fn find_near(lines: &[Line], query: &str, near: Option<(i32, i32)>) -> Option<Rect> {
    let q = tokens(query);
    if q.is_empty() {
        return None;
    }
    let mut found: Vec<(f64, usize, i64, Rect)> = Vec::new();
    for start in 0..lines.len() {
        let mut chain = vec![start];
        while chain.len() < 6 {
            match next_below(lines, *chain.last().unwrap()) {
                Some(j) if !chain.contains(&j) => chain.push(j),
                _ => break,
            }
        }
        for k in 1..=chain.len() {
            let words: Vec<&Word> = chain[..k]
                .iter()
                .flat_map(|&i| lines[i].words.iter())
                .collect();
            // In order: each query word after the previous match.
            let mut at = 0usize;
            let mut hit: Option<Rect> = None;
            let mut matched = 0usize;
            for t in &q {
                if let Some(off) = words[at..].iter().position(|w| word_match(t, &w.norm)) {
                    let w = words[at + off];
                    hit = Some(hit.map_or(w.rect, |r| union(r, w.rect)));
                    matched += 1;
                    at += off + 1;
                }
            }
            let Some(rect) = hit else { continue };
            let score = matched as f64 / q.len() as f64;
            let need = if q.len() == 1 { 1.0 } else { 0.6 };
            if score < need {
                continue;
            }
            found.push((score, k, area(rect), rect));
            if matched == q.len() {
                break;
            }
        }
    }
    let top = found.iter().map(|c| c.0).fold(0.0, f64::max);
    let dist = |r: &Rect| {
        near.map_or(0i64, |(x, y)| {
            let (cx, cy) = (r.x + r.width / 2, r.y + r.height / 2);
            ((cx - x) as i64).pow(2) + ((cy - y) as i64).pow(2)
        })
    };
    found
        .into_iter()
        .filter(|c| (c.0 - top).abs() < 1e-9)
        .min_by_key(|c| (dist(&c.3), c.1, c.2))
        .map(|c| c.3)
}

/// A guessed box pulled onto what is really there: the UI element under it
/// when its size is about right (icons, buttons, fields), else the text lines
/// it mostly covers. `None`: nothing close enough, keep the guess.
pub fn snap(guess: Rect, element: Option<Rect>, lines: &[Line]) -> Option<Rect> {
    let ga = area(guess).max(1);
    if let Some(e) = element {
        let ea = area(e);
        let near = inter_area(grow(guess, guess.width / 2, guess.height / 2), e) > 0;
        if near && ea * 10 >= ga * 3 && ea <= ga * 4 {
            return Some(e);
        }
    }
    let zone = grow(guess, (guess.width / 4).max(12), (guess.height / 4).max(10));
    let covered: Vec<Rect> = lines
        .iter()
        .filter(|l| {
            let a = area(l.rect).max(1);
            inter_area(zone, l.rect) * 10 >= a * 4
        })
        .map(|l| l.rect)
        .collect();
    let u = covered.into_iter().reduce(union)?;
    // Not something far bigger than what was meant (a whole column of text).
    (area(u) <= ga * 5).then_some(u)
}

/// Recognised text lines of a screen rect (physical pixels), JARVIS's own
/// windows left out of the picture.
pub fn read(rect: Rect, exclude: &[isize], upscale: u32) -> AppResult<Vec<Line>> {
    let frame = crate::platform::capture::capture_region(rect, exclude)?;
    // Small UI text reads much better at twice the size.
    let raw = crate::filekit::wic::ocr_words(frame.width, frame.height, &frame.pixels, upscale)?;
    Ok(lines_from(raw, (frame.rect.x, frame.rect.y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect {
            x,
            y,
            width: w,
            height: h,
        }
    }

    /// A chat like the one in the report: three own messages on the right,
    /// one wrapped over three lines, a sidebar on the left.
    fn chat() -> Vec<Line> {
        let raw = vec![
            vec![
                ("Ниноκ".to_string(), [10.0, 60.0, 50.0, 16.0]),
                ("Сникерс".into(), [64.0, 60.0, 60.0, 16.0]),
            ],
            vec![
                ("Да,".into(), [300.0, 100.0, 24.0, 16.0]),
                ("пудинг".into(), [328.0, 100.0, 60.0, 16.0]),
                ("—".into(), [392.0, 100.0, 10.0, 16.0]),
                ("это".into(), [406.0, 100.0, 30.0, 16.0]),
                ("по".into(), [440.0, 100.0, 20.0, 16.0]),
                ("сути".into(), [464.0, 100.0, 36.0, 16.0]),
            ],
            vec![
                ("заварной".into(), [300.0, 120.0, 70.0, 16.0]),
                ("крем,".into(), [374.0, 120.0, 44.0, 16.0]),
                ("только".into(), [422.0, 120.0, 50.0, 16.0]),
                ("гуще.".into(), [476.0, 120.0, 40.0, 16.0]),
            ],
            vec![
                ("Ой".into(), [300.0, 170.0, 20.0, 16.0]),
                ("джарвисбля".into(), [324.0, 170.0, 90.0, 16.0]),
                ("14:13".into(), [430.0, 172.0, 34.0, 12.0]),
            ],
            vec![
                ("УХ".into(), [300.0, 260.0, 22.0, 16.0]),
                ("ТЫ".into(), [326.0, 260.0, 20.0, 16.0]),
            ],
            vec![
                ("Тактак".into(), [300.0, 330.0, 56.0, 16.0]),
                ("14:14".into(), [370.0, 332.0, 34.0, 12.0]),
            ],
        ];
        lines_from(raw, (1000, 2000))
    }

    #[test]
    fn finds_exact_short_and_wrapped_text() {
        let l = chat();
        assert_eq!(find(&l, "Ой джарвисбля"), Some(r(1300, 2170, 114, 16)));
        assert_eq!(find(&l, "УХ ТЫ"), Some(r(1300, 2260, 46, 16)));
        assert_eq!(find(&l, "Тактак"), Some(r(1300, 2330, 56, 16)));
        // Across the wrap, and the punctuation of the query does not matter.
        let wrapped = find(&l, "Да, пудинг — это по сути заварной крем").unwrap();
        assert_eq!(wrapped, r(1300, 2100, 200, 36));
    }

    #[test]
    fn tolerates_endings_case_yo_and_ocr_slips() {
        let l = chat();
        assert!(find(&l, "ой ДЖАРВИСБЛЯ").is_some());
        assert!(find(&l, "заварного крема").is_some(), "Russian endings");
        assert!(find(&l, "джарвисбла").is_some(), "one OCR slip");
        assert_eq!(find(&l, "космос"), None);
        assert_eq!(find(&l, "Трактор"), None, "a different word is not a slip");
        assert_eq!(find(&l, ""), None);
    }

    #[test]
    fn the_same_words_twice_go_to_the_nearest() {
        let raw = vec![
            vec![("Тактак".to_string(), [0.0, 0.0, 50.0, 16.0])],
            vec![("Тактак".to_string(), [0.0, 400.0, 50.0, 16.0])],
        ];
        let l = lines_from(raw, (0, 0));
        assert_eq!(
            find_near(&l, "Тактак", Some((30, 390))).map(|r| r.y),
            Some(400)
        );
        assert_eq!(
            find_near(&l, "Тактак", Some((30, 10))).map(|r| r.y),
            Some(0)
        );
    }

    #[test]
    fn snaps_a_guess_onto_the_element_or_text() {
        let l = chat();
        // The model's box drifted left and down from «Ой джарвисбля».
        let guess = r(1288, 2180, 120, 20);
        assert_eq!(snap(guess, None, &l), Some(r(1300, 2170, 164, 16)));
        // A button of about the right size under the guess wins.
        let mic = r(1800, 2800, 28, 28);
        assert_eq!(snap(r(1790, 2795, 30, 30), Some(mic), &l), Some(mic));
        // A whole panel under the point is too big to be the target.
        assert_eq!(
            snap(r(1790, 2795, 30, 30), Some(r(0, 0, 3000, 3000)), &[]),
            None
        );
        // Nothing there: keep the guess.
        assert_eq!(snap(r(1700, 2600, 40, 20), None, &l), None);
    }

    /// OCR of the real primary monitor: `cargo test --lib screen_ocr_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn screen_ocr_live() {
        let m = crate::platform::display::list_monitors()
            .into_iter()
            .find(|m| m.primary)
            .unwrap();
        let t = std::time::Instant::now();
        let up: u32 = std::env::var("UP")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(2);
        let lines = read(m.bounds, &[], up).unwrap();
        println!(
            "{} lines in {:?} on {:?}",
            lines.len(),
            t.elapsed(),
            m.bounds
        );
        for l in lines.iter().take(12) {
            println!(
                "{:?}  {}",
                l.rect,
                l.words
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        assert!(!lines.is_empty());
        if let Ok(q) = std::env::var("FIND") {
            println!("find {q:?} -> {:?}", find(&lines, &q));
        }
    }
}
