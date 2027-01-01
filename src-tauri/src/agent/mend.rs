//! What the small trained model can't be trusted with, put right before its
//! calls run. It knows when to draw and when to write to somebody, but it
//! makes up the coordinates of a drawing, and after a long day it once turned
//! «Оле» into «Олег». So drawings come from a library made by hand
//! (`drawings.json`, exported from `training/drawings.py`), and a message goes
//! only to somebody the user has named.

use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::ai::types::ToolCall;

#[derive(Deserialize)]
struct Thing {
    name: String,
    /// What follows «нарисуй».
    words: Vec<String>,
    color: String,
    /// Whether another colour suits it.
    paint: bool,
    body: String,
}

#[derive(Deserialize)]
struct Library {
    things: Vec<Thing>,
    sky: Vec<String>,
    product: String,
    login: String,
    visit: String,
    banner: String,
    profile: String,
}

static LIBRARY: LazyLock<Library> = LazyLock::new(|| {
    serde_json::from_str(include_str!("drawings.json")).expect("drawings.json is our own file")
});

const COLORS: [(&str, &str); 13] = [
    ("красн", "#E5484D"),
    ("син", "#3B82F6"),
    ("зелен", "#30A46C"),
    ("желт", "#FFC700"),
    ("оранжев", "#F97316"),
    ("рыж", "#F97316"),
    ("фиолетов", "#8B5CF6"),
    ("розов", "#EC4899"),
    ("голуб", "#7DD3FC"),
    ("черн", "#1A1A1A"),
    ("бел", "#FFFFFF"),
    ("сер", "#9CA3AF"),
    ("коричнев", "#8B5E3C"),
];
const ADJECTIVE: [&str; 13] = [
    "ый", "ий", "ой", "ая", "яя", "ое", "ее", "ую", "юю", "ого", "его", "ые", "ие",
];

/// `words` is the user's request, `seen` everything else that was said or
/// read in this conversation and what is remembered. `Some` says why the call
/// must not run.
pub fn mend(call: &mut ToolCall, words: &str, seen: &str) -> Option<String> {
    let words = words.split("[Контекст").next().unwrap_or(words);
    match call.name.as_str() {
        "computer_do" => {}
        "window_action" => return window(call, words),
        "memory_save" => return memory(words),
        _ => return None,
    }
    let mut args: Value = serde_json::from_str(&call.arguments).ok()?;
    let before = args.clone();
    let refused = draw(&mut args, words).or_else(|| address(&mut args, words, seen));
    if args != before {
        call.arguments = args.to_string();
    }
    refused
}

/// A window nobody asked about was maximised, snapped and moved back nine
/// times instead of drawing in it (2027-01-01).
fn window(call: &ToolCall, words: &str) -> Option<String> {
    const ABOUT: &[&str] = &[
        "окн",
        "окош",
        "разверн",
        "сверн",
        "экран",
        "монитор",
        "закр",
        "убер",
        "перемест",
        "перенес",
        "передвин",
        "двин",
        "подвин",
        "прикреп",
        "слева",
        "справа",
        "влево",
        "вправо",
        "полов",
        "угол",
        "размер",
        "верни",
        "восстанов",
        "скро",
        "спряч",
        "спрят",
        "поверх",
        "window",
        "screen",
        "maxim",
        "minim",
        "close",
    ];
    let args: Value = serde_json::from_str(&call.arguments).ok()?;
    let said = split_words(words);
    // A nameless «да, давай» leans on what was said before.
    if args["action"] == "focus"
        || crate::voice::intent::verbs_in(words) == 0
        || said.iter().any(|w| ABOUT.iter().any(|a| w.starts_with(a)))
    {
        return None;
    }
    Some("Двигать окна пользователь не просил, окно уже готово к работе. Делай саму просьбу: работа внутри программы идёт через computer_do.".into())
}

/// A request is work, not a fact about the user.
fn memory(words: &str) -> Option<String> {
    const KEEP: &[&str] = &[
        "запомн",
        "помни",
        "учти",
        "учитывай",
        "знай",
        "имей",
        "будущее",
        "зовут",
        "называй",
        "обращайся",
        "remember",
    ];
    let said = split_words(words);
    if crate::voice::intent::verbs_in(words) == 0
        || said.iter().any(|w| KEEP.iter().any(|k| w.starts_with(k)))
    {
        return None;
    }
    Some("Это просьба, а не факт о пользователе: запоминать её не надо, её надо выполнить.".into())
}

fn plain(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

fn split_words(s: &str) -> Vec<String> {
    plain(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

// ---- drawings ----

/// Every drawing of the library, for the light model's guide.
pub(super) fn ready_drawings() -> String {
    let names: Vec<&str> = LIBRARY.things.iter().map(|t| t.name.as_str()).collect();
    names.join(", ")
}

/// «Дом, Ёлка 3» and «Визитка: Марина Ким | Дизайнер»: how the light model
/// names a ready drawing. Any other text is not one.
fn by_name(text: &str, words: &str) -> Option<String> {
    let (kind, rest) = text.split_once(':').unwrap_or((text, ""));
    let shape = plain(kind);
    if [
        "карточка товара",
        "форма входа",
        "визитка",
        "баннер",
        "профиль",
    ]
    .contains(&shape.trim())
    {
        // The words go in the way `layout` reads them from a drawing.
        let filled: String = rest
            .split('|')
            .map(|t| t.trim().replace(['<', '>', '&', '"'], ""))
            .filter(|t| !t.is_empty())
            .map(|t| format!("<text>{t}</text>"))
            .collect();
        let shape = match shape.trim() {
            "профиль" => "карточка профиля".into(),
            other => other.replace("форма входа", "форма вход"),
        };
        return layout(&filled, &split_words(&shape), color_of(&split_words(words)));
    }
    let mut layers = String::new();
    for part in text.split(',') {
        let part = part.trim();
        let name = part.trim_end_matches(|c: char| c.is_ascii_digit()).trim();
        let count: usize = part[name.len()..].trim().parse().unwrap_or(1);
        let thing = LIBRARY
            .things
            .iter()
            .find(|t| plain(&t.name) == plain(name))?;
        for _ in 0..count.clamp(1, 5) {
            layers += &format!("<g id=\"{}\"></g>", thing.name);
        }
    }
    // The model has named the things itself: only the colour comes from the
    // request.
    library(&layers, &[], color_of(&split_words(words)))
}

fn asks_to_draw(words: &str) -> bool {
    split_words(words).iter().any(|w| {
        ["нарису", "рисуй", "изобраз", "набросай"]
            .iter()
            .any(|s| w.starts_with(s))
    })
}

fn draw(args: &mut Value, words: &str) -> Option<String> {
    let svg = args["text"].as_str()?.trim();
    if !svg.starts_with("<svg") {
        let lines = args["lines"].to_string();
        if lines.contains("\"paste\"") && lines.to_lowercase().contains("figma") {
            if let Some(made) = by_name(svg, words) {
                args["text"] = json!(made);
            } else if svg.chars().count() < 40 && asks_to_draw(words) {
                return Some(format!(
                    "Строка 1: готового рисунка «{svg}» нет. Нарисуй его сам: в `text` короткий <svg> из нескольких фигур."
                ));
            }
        }
        return None;
    }
    let made = drawing(svg, words).unwrap_or_else(|| straight_transforms(svg));
    if !well_formed(&made) {
        return Some(
            "Рисунок в text написан с ошибкой: это не SVG. Напиши его заново, короче: только rect, circle, ellipse, polygon и text.".into(),
        );
    }
    args["text"] = json!(made);
    None
}

/// The hand-made drawing for this request, when there is one.
fn drawing(svg: &str, words: &str) -> Option<String> {
    let said = split_words(words);
    let color = color_of(&said);
    if let Some(made) = layout(svg, &said, color) {
        return Some(made);
    }
    library(svg, &said, color)
}

/// The things named in the request (`said`), else those the layers name.
fn library(svg: &str, said: &[String], color: Option<&str>) -> Option<String> {
    let ids = ids(svg);
    let count = |t: &Thing| ids.iter().filter(|id| **id == plain(&t.name)).count();
    let mut wanted: Vec<&Thing> = LIBRARY
        .things
        .iter()
        .filter(|t| {
            t.words
                .iter()
                .any(|w| said.contains(&plain(w)) || plain(w).contains(' ') && has_phrase(said, w))
        })
        .collect();
    if wanted.is_empty() {
        wanted = LIBRARY.things.iter().filter(|t| count(t) > 0).collect();
    }
    let paint = |t: &Thing| {
        let c = color.filter(|_| t.paint && wanted.len() == 1);
        t.body.replace("{c}", c.unwrap_or(&t.color))
    };
    match wanted.as_slice() {
        [] => None,
        [t] => Some(match count(t).min(5) {
            0 | 1 => canvas(600, 600, &put(&t.name, &paint(t), 100, 100, "2")),
            n => {
                let all: String = (0..n)
                    .map(|i| {
                        put(
                            &format!("{} {}", t.name, i + 1),
                            &paint(t),
                            30 + 220 * i,
                            40,
                            "1",
                        )
                    })
                    .collect();
                canvas(40 + 220 * n, 280, &all)
            }
        }),
        many => {
            let (up, down): (Vec<&&Thing>, Vec<&&Thing>) =
                many.iter().partition(|t| LIBRARY.sky.contains(&t.name));
            let width = (100 + 310 * down.len()).max(120 + 280 * up.len()).max(1000);
            let mut body = format!(
                r##"<rect id="Небо" width="{width}" height="600" fill="#CFE9FC"/><rect id="Земля" y="440" width="{width}" height="160" fill="#8BC98B"/>"##
            );
            for (i, t) in up.iter().enumerate() {
                body += &put(&t.name, &paint(t), width - 300 - 280 * i, 30, "0.8");
            }
            for (i, t) in down.iter().enumerate() {
                body += &put(&t.name, &paint(t), 80 + 310 * i, 190, "1.5");
            }
            Some(svg_of(width, 600, &body))
        }
    }
}

fn has_phrase(said: &[String], phrase: &str) -> bool {
    let phrase = split_words(phrase);
    said.windows(phrase.len()).any(|w| w == phrase)
}

fn color_of(said: &[String]) -> Option<&'static str> {
    said.iter().find_map(|w| {
        COLORS
            .iter()
            .find(|(stem, _)| {
                w.strip_prefix(stem).is_some_and(|end| {
                    ADJECTIVE.contains(&end.trim_start_matches('н')) || ADJECTIVE.contains(&end)
                })
            })
            .map(|(_, c)| *c)
    })
}

/// Cards and forms: the shapes are ours, the words are the model's.
fn layout(svg: &str, said: &[String], color: Option<&str>) -> Option<String> {
    let has = |stems: &[&str]| said.iter().any(|w| stems.iter().any(|s| w.starts_with(s)));
    let l = &*LIBRARY;
    let (shape, usual, default): (&str, [&str; 3], &str) =
        if has(&["карточк"]) && has(&["товар", "продукт"]) {
            (&l.product, ["Название товара", "Цена", "Купить"], "#FFC700")
        } else if has(&["форм", "экран", "страниц", "окно"]) && has(&["вход", "логин", "авторизац"])
        {
            (&l.login, ["Вход", "", ""], "#3B82F6")
        } else if has(&["визитк"]) {
            (&l.visit, ["Имя Фамилия", "Должность", ""], "#FFC700")
        } else if has(&["баннер"]) {
            (
                &l.banner,
                ["Заголовок", "Подзаголовок", "Подробнее"],
                "#1A1A1A",
            )
        } else if has(&["карточк"]) && has(&["профил"]) {
            (&l.profile, ["Имя Фамилия", "О себе", ""], "#8B5CF6")
        } else {
            return None;
        };
    let color = color.unwrap_or(default);
    let light = ["#FFC700", "#FFFFFF", "#7DD3FC"].contains(&color);
    let own = texts(svg);
    // A caption or two is no filling for a whole card.
    let full = own.len() >= usual.iter().filter(|u| !u.is_empty()).count();
    let mut out = shape
        .replace("{c}", color)
        .replace("{ink}", if light { "#1A1A1A" } else { "#FFFFFF" });
    for (i, u) in usual.iter().enumerate() {
        let word = own
            .get(i)
            .filter(|_| full && i < 3)
            .map_or(*u, String::as_str);
        out = out.replace(&format!("{{{i}}}"), word);
    }
    Some(out)
}

fn put(name: &str, inner: &str, x: usize, y: usize, scale: &str) -> String {
    format!(r#"<g id="{name}" transform="translate({x} {y}) scale({scale})">{inner}</g>"#)
}

fn svg_of(w: usize, h: usize, body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">{body}</svg>"#)
}

fn canvas(w: usize, h: usize, body: &str) -> String {
    svg_of(
        w,
        h,
        &format!(r##"<rect width="{w}" height="{h}" fill="#F3F6FB"/>{body}"##),
    )
}

/// Names of the layers, without the number of a copy («Ёлка 2»).
fn ids(svg: &str) -> Vec<String> {
    svg.split("id=\"")
        .skip(1)
        .filter_map(|r| r.split('"').next())
        .map(|id| {
            plain(id)
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .trim()
                .to_string()
        })
        .collect()
}

fn texts(svg: &str) -> Vec<String> {
    svg.split("<text")
        .skip(1)
        .filter_map(|r| r.split_once('>')?.1.split('<').next())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// `translate 100 100 scale(2)`: how the model writes a transform when it
/// forgets the brackets.
fn straight_transforms(svg: &str) -> String {
    let mut parts = svg.split("transform=\"");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (value, rest) = part.split_once('"').unwrap_or((part, ""));
        let mut fixed = String::new();
        let mut open = false;
        let mut numbers = 0;
        for word in value.split_whitespace() {
            let verb = ["translate", "scale", "rotate"].contains(&word);
            if open && (verb || word.contains('(')) {
                fixed = fixed.trim_end().to_string() + ") ";
                open = false;
            }
            // It likes to add a third number, and the whole transform is void.
            numbers += 1;
            if open && numbers > 2 && !fixed.contains("rotate(") {
                continue;
            }
            fixed += word;
            if verb {
                fixed.push('(');
                open = true;
                numbers = 0;
            } else {
                fixed.push(' ');
            }
        }
        let fixed = fixed.trim_end();
        let end = if open { ")" } else { "" };
        out += &format!("transform=\"{fixed}{end}\"{rest}");
    }
    out
}

/// Every tag is closed and every attribute has its quotes: otherwise Figma
/// pastes the source as text.
fn well_formed(svg: &str) -> bool {
    let mut open: Vec<&str> = Vec::new();
    let mut rest = svg;
    while let Some(at) = rest.find('<') {
        let tail = &rest[at + 1..];
        let Some(end) = tail.find('>') else {
            return false;
        };
        let tag = &tail[..end];
        rest = &tail[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            if open.pop() != Some(name.trim()) {
                return false;
            }
            continue;
        }
        let closed = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let (name, mut attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
            return false;
        }
        while !attrs.trim().is_empty() {
            let Some((key, value)) = attrs.trim_start().split_once("=\"") else {
                return false;
            };
            let Some((value, more)) = value.split_once('"') else {
                return false;
            };
            if key.contains(char::is_whitespace) || value.contains('<') {
                return false;
            }
            attrs = more;
        }
        if !closed {
            open.push(name);
        }
        if open.is_empty() && !rest.trim().is_empty() {
            return false;
        }
    }
    open.is_empty()
}

// ---- who a message goes to ----

/// First names people write to, to turn «Оле» back into «Оля».
const NAMES: &str = "Александр Александра Алексей Алёна Алина Алия Алиса Алла Альбина Амина Анастасия Анатолий Андрей Анна Антон Аня Арина Арман Арсений Артём Артур Асель Аслан Аня Белла Богдан Борис Вадим Валентин Валентина Валера Валерий Валерия Валя Ваня Варя Василий Вася Вера Вероника Вика Виктор Виктория Виталий Витя Владимир Владислав Вова Володя Влад Вячеслав Галина Галя Гена Геннадий Георгий Глеб Гоша Григорий Гриша Гульнара Дамир Даниил Данил Данияр Даня Дарья Даша Денис Диана Дима Динара Дина Дмитрий Ева Евгений Евгения Егор Екатерина Елена Ерлан Женя Жанна Захар Зарина Зоя Иван Игорь Илья Инна Ирина Ира Камила Карина Катя Кирилл Константин Костя Ксения Ксюша Лариса Лев Лена Леонид Лёня Лера Лёша Лида Лиза Люба Любовь Людмила Люда Мадина Макс Максим Маргарита Марина Мария Марк Маша Миша Михаил Надежда Надя Настя Наталья Наташа Николай Никита Нина Нурлан Оксана Олег Ольга Оля Павел Паша Пётр Петя Полина Рома Роман Руслан Рустам Саша Света Светлана Семён Серёжа Сергей Слава Соня София Станислав Стас Степан Стёпа Таня Татьяна Тимофей Тима Тимур Толя Федя Фёдор Эдуард Эльвира Юля Юлия Юра Юрий Яна Ярослав Мама Папа Брат Сестра Бабушка Дедушка Муж Жена Сын Дочь Тётя Дядя";

/// Every form a name takes in a request: «Оля» → «оле», «оли», «олей»…
fn forms(name: &str) -> Vec<String> {
    let n = plain(name);
    let last = n.chars().last().unwrap_or(' ');
    let stem: String = n
        .chars()
        .take(n.chars().count().saturating_sub(1))
        .collect();
    let with = |stem: &str, ends: &[&str]| {
        ends.iter()
            .map(|e| format!("{stem}{e}"))
            .collect::<Vec<_>>()
    };
    let mut all = match last {
        'а' | 'я' => with(&stem, &["а", "я", "ы", "и", "е", "у", "ю", "ой", "ей"]),
        'й' | 'ь' => with(&stem, &["я", "ю", "ем", "е", "и", "ью"]),
        _ => with(&n, &["а", "у", "ом", "ем", "е"]),
    };
    // The vowel that falls out: «Павлу», «Льву».
    match n.as_str() {
        "павел" => all.extend(with("павл", &["а", "у", "ом", "е"])),
        "лев" => all.extend(with("льв", &["а", "у", "ом", "е"])),
        "дочь" => all.extend(with("дочер", &["и", "ью"])),
        _ => {}
    }
    all.push(n);
    all
}

fn is_form(said: &str, name: &str) -> bool {
    if forms(name).iter().any(|f| f == said) {
        return true;
    }
    // Longer words are forgiven their endings: «рабочую» for «Рабочий».
    let name = plain(name);
    let same = said
        .chars()
        .zip(name.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let longest = said.chars().count().max(name.chars().count());
    same >= 5 && longest - same <= 3
}

/// The person a script writes to must be somebody the user has named. A name
/// that is one letter off is put right, a name from nowhere stops the script.
fn address(args: &mut Value, words: &str, seen: &str) -> Option<String> {
    let lines = args["lines"].as_array()?;
    let lines: Vec<String> = lines
        .iter()
        .map(|l| l.as_str().unwrap_or("").to_string())
        .collect();
    let writes = lines.iter().position(|l| {
        l.starts_with("type ") && plain(l).contains("сообщени") && quoted(l).len() == 2
    })?;
    let pressed = lines[..writes]
        .iter()
        .rposition(|l| l.starts_with("press "))?;
    let name = quoted(&lines[pressed]).first()?.to_string();
    let parts = split_words(&name);
    if parts.is_empty()
        || !name
            .chars()
            .any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'))
    {
        return None;
    }
    let said = split_words(words);
    if parts.iter().any(|p| said.iter().any(|w| is_form(w, p))) {
        return None;
    }
    // Whom did the user name instead?
    let near = NAMES
        .split(' ')
        .find(|n| {
            said.iter().any(|w| forms(n).contains(w))
                && plain(n)
                    .chars()
                    .zip(parts[0].chars())
                    .take_while(|(a, b)| a == b)
                    .count()
                    >= 2
        })
        .map(str::to_string);
    if let Some(right) = near {
        tracing::warn!("a message was about to go to somebody else, the name is put right");
        let first = plain(&right);
        for (i, line) in lines.iter().enumerate().take(writes) {
            let Some(old) = quoted(line).last().map(|s| s.to_string()) else {
                continue;
            };
            let old_name = split_words(&old);
            let close = old_name.first().is_some_and(|o| {
                o.chars()
                    .zip(first.chars())
                    .take_while(|(a, b)| a == b)
                    .count()
                    >= 2
            });
            if close && (line.starts_with("press ") || line.starts_with("type ")) {
                args["lines"][i] =
                    json!(line.replace(&format!("\"{old}\""), &format!("\"{right}\"")));
            }
        }
        return None;
    }
    let seen = split_words(seen);
    if parts.iter().any(|p| seen.iter().any(|w| is_form(w, p))) {
        return None;
    }
    Some(format!(
        "Пользователь не называл «{name}»: сообщение не отправлено. Возьми имя из его просьбы, а если его там нет, спроси, кому писать."
    ))
}

/// The quoted parts of a script line.
fn quoted(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(args: Value) -> ToolCall {
        ToolCall {
            id: "a".into(),
            name: "computer_do".into(),
            arguments: args.to_string(),
            extra: None,
        }
    }

    fn drawn(svg: &str, words: &str) -> Result<String, String> {
        let mut c = call(json!({ "lines": ["paste"], "text": svg }));
        match mend(&mut c, words, "") {
            Some(e) => Err(e),
            None => Ok(serde_json::from_str::<Value>(&c.arguments).unwrap()["text"]
                .as_str()
                .unwrap()
                .to_string()),
        }
    }

    const POOR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="600"><g id="Кот" transform="translate 100 100 0"><circle cx="10" cy="10" r="5" fill="#000000"/></g></svg>"##;

    #[test]
    fn windows_and_memory_only_when_asked() {
        let run = |name: &str, args: Value, words: &str| {
            let mut c = call(args);
            c.name = name.into();
            mend(&mut c, words, "")
        };
        let max = json!({ "action": "maximize", "query": "Figma" });
        assert!(run("window_action", max.clone(), "Открой фигму и нарисуй домик").is_some());
        for fine in [
            "Разверни фигму",
            "открой блокнот на втором мониторе",
            "да, давай",
        ] {
            assert!(run("window_action", max.clone(), fine).is_none(), "{fine}");
        }
        let focus = json!({ "action": "focus", "query": "Figma" });
        assert!(run("window_action", focus, "нарисуй домик в фигме").is_none());
        let fact = json!({ "text": "Пользователь хочет домик" });
        assert!(run("memory_save", fact.clone(), "Нарисуй мне домик в фигме").is_some());
        for fine in [
            "запомни, я пью чай без сахара",
            "я живу в Омске",
            "называй меня шеф",
        ] {
            assert!(run("memory_save", fact.clone(), fine).is_none(), "{fine}");
        }
    }

    #[test]
    fn everything_of_the_library_is_well_formed() {
        for t in &LIBRARY.things {
            for w in &t.words {
                let s = drawn(POOR, &format!("нарисуй в фигме {w}")).unwrap();
                assert!(s.contains(&format!("id=\"{}\"", t.name)), "{w}: {s}");
                assert!(!s.contains("{c}"));
            }
        }
        for ask in [
            "карточку товара",
            "экран входа",
            "визитку",
            "баннер",
            "карточку профиля",
        ] {
            let s = drawn(POOR, &format!("сделай {ask}")).unwrap();
            assert!(!s.contains(['{', '}']) && s.contains("<text"), "{ask}: {s}");
        }
    }

    #[test]
    fn a_known_thing_is_drawn_from_the_library() {
        let s = drawn(POOR, "Нарисуй красного кота").unwrap();
        assert!(s.contains("translate(100 100) scale(2)") && s.contains("#E5484D"));
        // Named earlier in the talk: the layer tells what it is.
        assert!(drawn(POOR, "нарисуй ещё раз").unwrap().contains("Q100 113"));
        let both = drawn(POOR, "нарисуй дом и солнце").unwrap();
        assert!(both.contains("id=\"Дом\"") && both.contains("id=\"Солнце\""));
        let three = POOR.replace("</svg>", r#"<g id="Кот 2"></g><g id="Кот 3"></g></svg>"#);
        assert!(drawn(&three, "нарисуй трёх котов")
            .unwrap()
            .contains("id=\"Кот 3\""));
    }

    #[test]
    fn a_drawing_can_be_called_by_name() {
        let named = |text: &str, words: &str| {
            let mut c = call(json!({ "lines": ["focus \"Figma\"", "paste"], "text": text }));
            assert!(mend(&mut c, words, "").is_none());
            serde_json::from_str::<Value>(&c.arguments).unwrap()["text"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let house = named("Дом", "нарисуй красный домик");
        assert!(house.contains("id=\"Дом\"") && house.contains("#E5484D"));
        assert!(named("Ёлка 3", "три ёлки").contains("id=\"Ёлка 3\""));
        let scene = named("Дом, ёлка, Солнце", "картинку");
        assert!(["Дом", "Ёлка", "Солнце", "Небо"]
            .iter()
            .all(|n| scene.contains(&format!("id=\"{n}\""))));
        let card = named("Карточка товара: Кружка | 690 ₽ | В корзину", "карточку");
        assert!(card.contains(">Кружка<") && card.contains(">690 ₽<"));
        for (text, word) in [
            ("Форма входа: Кабинет", ">Кабинет<"),
            ("Визитка: Марина Ким | Дизайнер", ">Марина Ким<"),
            ("Баннер: Скидки | До пятницы | Открыть", ">До пятницы<"),
            ("Профиль: Пётр Белов | Разработчик", ">Разработчик<"),
        ] {
            assert!(named(text, "сделай").contains(word), "{text}");
        }
        let mut c = call(json!({ "lines": ["focus \"Figma\"", "paste"], "text": "Паровоз" }));
        assert!(mend(&mut c, "нарисуй паровоз", "")
            .unwrap()
            .contains("<svg>"));
        // Words to paste stay words.
        assert_eq!(
            named("Дом у моря, третий этаж", "вставь"),
            "Дом у моря, третий этаж"
        );
    }

    #[test]
    fn other_drawings_are_only_put_right() {
        let own = POOR.replace("Кот", "Схема");
        let s = drawn(&own, "нарисуй схему").unwrap();
        assert!(s.contains("transform=\"translate(100 100)\""));
        let two = own.replace("translate 100 100 0", "translate 100 100 scale(2)");
        assert!(drawn(&two, "схема")
            .unwrap()
            .contains("translate(100 100) scale(2)"));
        assert!(drawn(&own.replace("</g>", ""), "схема").is_err());
        assert!(drawn(&own.replace("<circle", "<polypoints 80,100"), "схема").is_err());
    }

    fn sent(name: &str, words: &str, seen: &str) -> Result<Vec<String>, String> {
        let mut c = call(
            json!({ "lines": ["open \"Telegram\"", format!("type \"Поиск\" \"{name}\""), format!("press \"{name}\""), "type \"Сообщение\" \"Уже выехал\"", "key enter"] }),
        );
        match mend(&mut c, words, seen) {
            Some(e) => Err(e),
            None => Ok(
                serde_json::from_str::<Value>(&c.arguments).unwrap()["lines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|l| l.as_str().unwrap().to_string())
                    .collect(),
            ),
        }
    }

    #[test]
    fn a_message_goes_to_the_one_who_was_named() {
        let l = sent("Олег", "Напиши Оле в телеграме, что я уже выехал", "").unwrap();
        assert_eq!(l[1], "type \"Поиск\" \"Оля\"");
        assert_eq!(l[2], "press \"Оля\"");
        assert_eq!(l[3], "type \"Сообщение\" \"Уже выехал\"");
        assert_eq!(
            sent("Даня", "напиши Данияру привет", "").unwrap()[2],
            "press \"Данияр\""
        );
        for (name, words) in [
            ("Оля", "Напиши Оле"),
            ("Олег", "напиши Олегу"),
            ("Павел", "напиши Павлу"),
            ("Пётр", "напиши Петру"),
            ("Мария", "напиши Марии"),
            ("Андрей", "напиши Андрею"),
            ("Игорь", "напиши Игорю"),
            ("Мама", "напиши маме"),
            ("Айгуль", "напиши Айгуль"),
            ("Рабочий чат", "напиши в рабочий чат"),
            ("Иван Петров", "напиши Ивану Петрову"),
            ("Tim", "напиши Тиму"),
        ] {
            let l = sent(name, words, "").unwrap();
            assert_eq!(l[2], format!("press \"{name}\""), "{words}");
        }
    }

    #[test]
    fn a_name_from_nowhere_stops_the_message() {
        assert!(sent("Катя", "напиши начальнику, что опоздаю", "").is_err());
        assert!(sent("Дима", "напиши брату", "Брата зовут Дима").is_ok());
        // «Олег» on the screen does not make «Оле» into him.
        assert_eq!(
            sent("Олег", "напиши Оле", "Олег Петров").unwrap()[2],
            "press \"Оля\""
        );
    }

    #[test]
    fn other_scripts_are_left_alone() {
        let args = json!({ "lines": ["press \"Сохранить\"", "key ctrl+s"] });
        let mut c = call(args.clone());
        assert!(mend(&mut c, "сохрани", "").is_none());
        assert_eq!(c.arguments, args.to_string());
    }
}
