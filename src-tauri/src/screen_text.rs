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

/// How well a query word matches a recognised one: exact, the same stem
/// (Russian endings), or one or two OCR slips in a longer word.
fn word_match(q: &str, w: &str) -> Option<f64> {
    if q.is_empty() || w.is_empty() {
        return None;
    }
    if q == w {
        return Some(1.0);
    }
    let (qn, wn) = (q.chars().count(), w.chars().count());
    if qn >= 5 && wn >= 4 {
        let stem: String = q.chars().take(qn.saturating_sub(2).max(4)).collect();
        if w.starts_with(&stem) && wn <= qn + 3 {
            return Some(0.92);
        }
    }
    let tol = if qn >= 8 {
        2
    } else if qn >= 4 {
        1
    } else {
        0
    };
    (tol > 0 && lev(q, w) <= tol).then_some(0.88)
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

/// Recognised words that may stand between two words of the query (a time
/// stamp, an icon read as a letter). More than that is a different phrase:
/// words picked up from all over a page made one huge box around nothing.
const MAX_GAP: usize = 2;

/// A place where the words are written.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// 1.0: every word, letter for letter.
    pub score: f64,
    pub rect: Rect,
    /// Share of its lines the words take: a button label beats the same word
    /// inside a paragraph.
    cover: f64,
}

/// Where `query` is written: the box around the matched words, across up to
/// six wrapped lines. `None` when less than ~60% of its words are there.
pub fn find(lines: &[Line], query: &str) -> Option<Rect> {
    find_near(lines, query, None).map(|h| h.rect)
}

/// As `find`; when the words are on screen more than once, the place
/// nearest to `near` (the model's rough guess) wins.
pub fn find_near(lines: &[Line], query: &str, near: Option<(i32, i32)>) -> Option<Hit> {
    let found = find_all(lines, query);
    let top = found.iter().map(|h| h.score).fold(0.0, f64::max);
    let dist = |r: &Rect| {
        near.map_or(0i64, |(x, y)| {
            let (cx, cy) = (r.x + r.width / 2, r.y + r.height / 2);
            ((cx - x) as i64).pow(2) + ((cy - y) as i64).pow(2)
        })
    };
    found
        .into_iter()
        .filter(|h| (h.score - top).abs() < 1e-9)
        .min_by(|a, b| {
            dist(&a.rect)
                .cmp(&dist(&b.rect))
                .then(b.cover.total_cmp(&a.cover))
                .then(area(a.rect).cmp(&area(b.rect)))
        })
}

fn find_all(lines: &[Line], query: &str) -> Vec<Hit> {
    let q = tokens(query);
    let mut found = Vec::new();
    if q.is_empty() {
        return found;
    }
    let need = if q.len() == 1 { 0.85 } else { 0.6 };
    for start in 0..lines.len() {
        let mut chain = vec![start];
        while chain.len() < 6 {
            match next_below(lines, *chain.last().unwrap()) {
                Some(j) if !chain.contains(&j) => chain.push(j),
                _ => break,
            }
        }
        let words: Vec<(usize, &Word)> = chain
            .iter()
            .flat_map(|&i| lines[i].words.iter().map(move |w| (i, w)))
            .filter(|(_, w)| !w.norm.is_empty())
            .collect();
        // Start at each word of the first line; one missed leading word is fine.
        for at in 0..words.iter().filter(|(i, _)| *i == start).count() {
            for skip in 0..=usize::from(q.len() >= 3) {
                if let Some(hit) = phrase_at(&words, at, &q, skip, lines) {
                    if hit.score >= need {
                        found.push(hit);
                    }
                }
            }
        }
    }
    found
}

/// The query read from word `at` on, in order, its words close together.
fn phrase_at(
    words: &[(usize, &Word)],
    at: usize,
    q: &[String],
    skip: usize,
    lines: &[Line],
) -> Option<Hit> {
    let mut score = 0.0;
    let mut used: Vec<usize> = Vec::new();
    let mut next = at;
    let mut t = skip;
    while t < q.len() {
        // The first word must be right here, the others a little further on.
        let reach = if used.is_empty() { 1 } else { MAX_GAP + 1 };
        let mut step = None;
        for i in next..(next + reach).min(words.len()) {
            let w = &words[i].1.norm;
            // Glued words go before the loose match: «новый» alone would
            // otherwise pass for the whole of «Новыйчат» and lose «чат».
            if let Some(m) = q.get(t + 1).and_then(|n| glued(w, &q[t], n)) {
                // «УХТЫ» read as one word.
                step = Some((i, i, 2, 2.0 * m));
            } else if let Some(m) = words.get(i + 1).and_then(|(_, n)| glued(&q[t], w, &n.norm)) {
                // «You Tube» read as two.
                step = Some((i, i + 1, 1, m));
            } else if let Some(m) = word_match(&q[t], w) {
                step = Some((i, i, 1, m));
            }
            if step.is_some() {
                break;
            }
        }
        match step {
            Some((from, to, tokens, m)) => {
                used.extend(from..=to);
                score += m;
                next = to + 1;
                t += tokens;
            }
            None if used.is_empty() => return None,
            None => t += 1,
        }
    }
    let rect = used.iter().map(|&i| words[i].1.rect).reduce(union)?;
    let chars = |i: usize| words[i].1.norm.chars().count() as f64;
    let mine: f64 = used.iter().map(|&i| chars(i)).sum();
    let mut rows: Vec<usize> = used.iter().map(|&i| words[i].0).collect();
    rows.dedup();
    let all: f64 = rows
        .iter()
        .flat_map(|&r| lines[r].words.iter())
        .map(|w| w.norm.chars().count() as f64)
        .sum();
    Some(Hit {
        score: score / q.len() as f64,
        rect,
        cover: mine / all.max(1.0),
    })
}

/// `whole` is `a` and `b` written together.
fn glued(whole: &str, a: &str, b: &str) -> Option<f64> {
    (a.chars().count() + b.chars().count() >= 4 && whole.strip_prefix(a) == Some(b)).then_some(0.95)
}

/// A guess pulled onto what is really there: the UI element at that place
/// (icons, buttons, fields), else the text under it. `sized` tells a box the
/// model drew from a bare point. `None`: nothing there confirms the guess.
pub fn snap(guess: Rect, sized: bool, elements: &[Rect], lines: &[Line]) -> Option<Rect> {
    pick_element(guess, sized, elements).or_else(|| under_guess(guess, sized, lines))
}

/// Of the elements around a guess, the one that was meant: for a box the best
/// overlap among those of about its size, for a point the smallest control
/// that holds it, else the nearest one.
fn pick_element(guess: Rect, sized: bool, elements: &[Rect]) -> Option<Rect> {
    let ga = area(guess).max(1);
    let (cx, cy) = (guess.x + guess.width / 2, guess.y + guess.height / 2);
    let off = |e: &Rect| {
        let dx = (e.x - cx).max(cx - (e.x + e.width)).max(0) as i64;
        let dy = (e.y - cy).max(cy - (e.y + e.height)).max(0) as i64;
        dx * dx + dy * dy
    };
    let usable = elements.iter().filter(|e| e.width >= 6 && e.height >= 6);
    if sized {
        let zone = grow(guess, guess.width / 2, guess.height / 2);
        return usable
            .filter(|e| {
                let ea = area(**e);
                inter_area(zone, **e) > 0 && ea * 10 >= ga * 3 && ea <= ga * 4
            })
            .max_by_key(|e| {
                let i = inter_area(guess, **e);
                // Overlap over union, in thousandths; then the nearest.
                (i * 1000 / (ga + area(**e) - i).max(1), -off(e))
            })
            .copied();
    }
    // A bare point comes as a ring rect; a control is at most a few rings big.
    // A strip across the window (a toolbar) holds the point but is not meant.
    usable
        .filter(|e| {
            area(**e) <= ga * 12 && e.width <= guess.width * 8 && e.height <= guess.height * 2
        })
        .min_by_key(|e| (off(e), area(**e)))
        .copied()
}

fn under_guess(guess: Rect, sized: bool, lines: &[Line]) -> Option<Rect> {
    let ga = area(guess).max(1);
    if !sized {
        let (cx, cy) = (guess.x + guess.width / 2, guess.y + guess.height / 2);
        return lines
            .iter()
            .map(|l| l.rect)
            .filter(|r| {
                let z = grow(*r, 6, 6);
                cx >= z.x && cx <= z.x + z.width && cy >= z.y && cy <= z.y + z.height
            })
            .filter(|r| r.width <= guess.width * 8)
            .min_by_key(|r| area(*r));
    }
    let zone = grow(guess, (guess.width / 4).max(12), (guess.height / 4).max(10));
    let u = lines
        .iter()
        .filter(|l| {
            let a = area(l.rect).max(1);
            inter_area(zone, l.rect) * 10 >= a * 4
        })
        .map(|l| l.rect)
        .reduce(union)?;
    // Not something far bigger than what was meant (a whole column of text).
    (area(u) <= ga * 5).then_some(u)
}

/// The part of the screen to look at closer when a guess could not be
/// confirmed: around it, big enough to hold the real target, small enough
/// that the next answer is exact to a few pixels.
pub fn closeup(guess: Rect, screen: Rect, scale: f64) -> Rect {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let side =
        |own: i32, base: f64, max: i32| ((base * s).round() as i32).max(own * 2).min(max.max(1));
    let width = side(guess.width, 420.0, screen.width);
    let height = side(guess.height, 280.0, screen.height);
    let (cx, cy) = (guess.x + guess.width / 2, guess.y + guess.height / 2);
    Rect {
        x: (cx - width / 2).clamp(screen.x, screen.x + screen.width - width),
        y: (cy - height / 2).clamp(screen.y, screen.y + screen.height - height),
        width,
        height,
    }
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
            find_near(&l, "Тактак", Some((30, 390))).map(|h| h.rect.y),
            Some(400)
        );
        assert_eq!(
            find_near(&l, "Тактак", Some((30, 10))).map(|h| h.rect.y),
            Some(0)
        );
    }

    fn line(words: &[(&str, f64)], y: f64) -> Vec<(String, [f64; 4])> {
        words
            .iter()
            .map(|(w, x)| (w.to_string(), [*x, y, w.chars().count() as f64 * 8.0, 16.0]))
            .collect()
    }

    #[test]
    fn words_scattered_over_a_page_are_not_the_phrase() {
        // «Открыть … настройки … звука» spread over a paragraph once gave one
        // huge box around the whole page.
        let l = lines_from(
            vec![
                line(
                    &[
                        ("открыть", 0.0),
                        ("файл", 70.0),
                        ("можно", 110.0),
                        ("двумя", 160.0),
                    ],
                    0.0,
                ),
                line(
                    &[("способами", 0.0), ("настройки", 90.0), ("тут", 170.0)],
                    20.0,
                ),
                line(
                    &[("ни", 0.0), ("при", 30.0), ("чём", 60.0), ("звука", 100.0)],
                    40.0,
                ),
            ],
            (0, 0),
        );
        assert_eq!(find(&l, "открыть настройки звука"), None);
    }

    #[test]
    fn a_button_beats_the_same_word_in_a_paragraph() {
        let l = lines_from(
            vec![
                line(&[("чтобы", 0.0), ("сохранить", 50.0), ("файл", 130.0)], 0.0),
                line(&[("Сохранить", 600.0)], 300.0),
            ],
            (0, 0),
        );
        assert_eq!(find(&l, "Сохранить").map(|r| r.y), Some(300));
    }

    #[test]
    fn words_glued_or_split_by_the_recogniser_are_found() {
        let l = lines_from(
            vec![
                line(&[("You", 0.0), ("Tube", 28.0)], 0.0),
                line(&[("Новыйчат", 0.0)], 60.0),
            ],
            (0, 0),
        );
        assert_eq!(find(&l, "YouTube"), Some(r(0, 0, 60, 16)));
        assert_eq!(find(&l, "Новый чат"), Some(r(0, 60, 64, 16)));
    }

    #[test]
    fn snaps_a_guess_onto_the_element_or_text() {
        let l = chat();
        // The model's box drifted left and down from «Ой джарвисбля».
        let guess = r(1288, 2180, 120, 20);
        assert_eq!(snap(guess, true, &[], &l), Some(r(1300, 2170, 164, 16)));
        // A button of about the right size under the guess wins.
        let mic = r(1800, 2800, 28, 28);
        assert_eq!(snap(r(1790, 2795, 30, 30), true, &[mic], &l), Some(mic));
        // A whole panel under the point is too big to be the target.
        assert_eq!(
            snap(r(1790, 2795, 30, 30), true, &[r(0, 0, 3000, 3000)], &[]),
            None
        );
        // Nothing there: not confirmed.
        assert_eq!(snap(r(1700, 2600, 40, 20), true, &[], &l), None);
    }

    #[test]
    fn a_bare_point_finds_the_small_icon_next_to_it() {
        let ring = r(1000, 500, 60, 60); // the point is 1030,530
        let icon = r(1036, 524, 20, 20);
        let far = r(1070, 524, 20, 20);
        let toolbar = r(800, 510, 900, 44);
        assert_eq!(snap(ring, false, &[toolbar, far, icon], &[]), Some(icon));
        // Only the toolbar itself is there: not an answer.
        assert_eq!(snap(ring, false, &[toolbar], &[]), None);
    }

    #[test]
    fn the_closeup_stays_on_the_screen_around_the_guess() {
        let screen = r(0, 0, 1920, 1080);
        assert_eq!(
            closeup(r(900, 500, 60, 60), screen, 1.0),
            r(720, 390, 420, 280)
        );
        assert_eq!(
            closeup(r(1880, 1050, 60, 60), screen, 1.25),
            r(1395, 730, 525, 350)
        );
        // A big guess gets a bigger look, never more than the screen.
        assert_eq!(closeup(r(100, 100, 1500, 700), screen, 1.0), screen);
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

    /// Do found words lie where they are drawn? Finds words of the real
    /// screen, reads just that place again and counts the ones still there.
    /// Prints numbers only: `cargo test --lib screen_aim_live -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn screen_aim_live() {
        use windows::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        // Physical pixels, as in the app.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let m = crate::platform::display::list_monitors()
            .into_iter()
            .find(|m| m.primary)
            .unwrap();
        let lines = read(m.bounds, &[], 1).unwrap();
        let (mut seen, mut there, mut tried) = (0, 0, 0);
        for w in lines.iter().flat_map(|l| &l.words) {
            if w.norm.chars().count() < 6 || tried == 25 {
                continue;
            }
            tried += 1;
            let at = (w.rect.x, w.rect.y);
            let Some(hit) = find_near(&lines, &w.text, Some(at)) else {
                continue;
            };
            seen += 1;
            // Only the marked place, with the margin the drawn ring has.
            let again = read(grow(hit.rect, 12, 10), &[], 2).unwrap_or_default();
            there += usize::from(find(&again, &w.text).is_some());
        }
        println!(
            "{:?}: {tried} words, {seen} found, {there} confirmed in place",
            m.bounds
        );
        assert!(there * 10 >= seen * 7);
    }
}
