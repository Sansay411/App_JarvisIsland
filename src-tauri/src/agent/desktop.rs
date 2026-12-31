//! Instant computer commands that need no model: scrolling, tabs, zoom, typing,
//! clicks, windows, a screenshot and numbered targets. Only whole phrases
//! match; anything longer or vaguer goes to the model. The set follows the
//! local commands of opensky (MIT, Copyright (c) 2026 Saad Kamal and Opensky
//! contributors), rewritten for Russian and English phrases.

use serde_json::{json, Value};

/// What the desktop looked like a moment ago: it decides what short words
/// such as «ещё» or «семь» refer to.
#[derive(Debug, Clone, Copy, Default)]
pub struct Recent {
    /// The last scroll (down, right) in notches, while «ещё» may repeat it.
    pub scrolled: Option<(i32, i32)>,
    /// Numbered badges are on screen.
    pub numbers: bool,
}

pub type Command = (&'static str, Value);

/// `s` is the utterance after `fast::bare` (lower case, no name, «ё» as «е»),
/// `original` is what was actually said or typed.
pub fn command(s: &str, original: &str, question: bool, recent: Recent) -> Option<Command> {
    let flat = s
        .split([' ', ','])
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let s = flat.as_str();
    // «Где кнопка „Отправить“?» is a question and still a command.
    if let Some(name) = point(s) {
        return Some(("desktop_point", json!({ "name": name })));
    }
    if question {
        return None;
    }
    typing(s, original)
        .or_else(|| find_on_page(s, original))
        .or_else(|| numbers(s, recent.numbers))
        .or_else(|| scroll(s, recent.scrolled))
        .or_else(|| keys(s))
        .or_else(|| click(s))
        .or_else(|| window(s))
        .or_else(|| screenshot(s))
}

fn point(s: &str) -> Option<String> {
    const LEADS: &[&str] = &[
        "покажи где находится ",
        "покажи где ",
        "покажи на ",
        "покажи ",
        "где находится ",
        "где ",
    ];
    const KINDS: &[&str] = &["кнопку ", "кнопка ", "ссылку ", "ссылка ", "поле "];
    let name = LEADS
        .iter()
        .find_map(|lead| s.strip_prefix(lead))
        .and_then(|rest| KINDS.iter().find_map(|kind| rest.strip_prefix(kind)))
        .or_else(|| {
            let rest = s
                .strip_prefix("point to ")
                .or_else(|| s.strip_prefix("point at "))?;
            let rest = rest.strip_prefix("the ").unwrap_or(rest);
            rest.strip_suffix(" button")
        })?;
    let name = name.trim_matches([' ', '«', '»', '"', '\'']);
    (!name.is_empty() && name.split(' ').count() <= 4).then(|| name.to_string())
}

/// The part of `original` after the first whole word `word` (given in `bare`
/// spelling), with its own capitals and punctuation.
fn after_word<'a>(original: &'a str, word: &str) -> Option<&'a str> {
    let mut start = None;
    for (i, c) in original.char_indices().chain([(original.len(), ' ')]) {
        if c.is_alphabetic() {
            start.get_or_insert(i);
        } else if let Some(at) = start.take() {
            if original[at..i].to_lowercase().replace('ё', "е") == word {
                return Some(&original[i..]);
            }
        }
    }
    None
}

/// Words to be typed, cleaned of the lead-in punctuation and politeness.
fn dictated(rest: &str) -> Option<String> {
    let mut text = rest
        .trim_start_matches([' ', ',', ':', '—', '-'])
        .trim_end();
    for tail in [", пожалуйста.", ", пожалуйста", ", please.", ", please"] {
        text = text.strip_suffix(tail).unwrap_or(text);
    }
    // Recognisers end every phrase with a full stop nobody dictated.
    if !text.ends_with("..") {
        text = text.strip_suffix('.').unwrap_or(text);
    }
    let quoted = [('«', '»'), ('"', '"'), ('“', '”')];
    for (open, close) in quoted {
        if let Some(inner) = text.strip_prefix(open).and_then(|t| t.strip_suffix(close)) {
            text = inner;
        }
    }
    let length = text.chars().count();
    (1..=300).contains(&length).then(|| text.to_string())
}

fn typing(s: &str, original: &str) -> Option<Command> {
    /// The words ask to compose, print or enter a secret rather than to type
    /// exactly what was said.
    const NOT_DICTATION: &[&str] = &[
        "мне",
        "меня",
        "в курс",
        "про ",
        "стих",
        "сочинение",
        "эссе",
        "статью",
        "ответ",
        "письмо",
        "что",
        "это",
        "документ",
        "файл",
        "страницу",
        "фото",
        "отчет",
        "на принтере",
        "пароль",
        "логин",
        "password",
        "me ",
    ];
    let (verb, said) = ["напечатай", "впиши", "введи", "type"]
        .iter()
        .find_map(|verb| {
            let rest = s.strip_prefix(verb)?;
            let rest = rest.strip_prefix(' ').or_else(|| rest.strip_prefix(": "))?;
            Some((*verb, rest))
        })?;
    if NOT_DICTATION.iter().any(|w| said.starts_with(w)) {
        return None;
    }
    let text = dictated(after_word(original, verb)?)?;
    Some(("input_type", json!({ "text": text })))
}

fn find_on_page(s: &str, original: &str) -> Option<Command> {
    if matches!(
        s,
        "поиск на странице" | "поиск по странице" | "найди на странице" | "find on the page"
    ) {
        return Some(("input_key", json!({ "keys": "ctrl+f" })));
    }
    [
        "найди на странице ",
        "поищи на странице ",
        "поиск на странице ",
    ]
    .iter()
    .find(|lead| s.starts_with(*lead))?;
    let text = dictated(after_word(original, "странице")?)?;
    Some((
        "input_sequence",
        json!({ "steps": [
            { "kind": "key", "keys": "ctrl+f" },
            { "kind": "wait", "ms": 200 },
            { "kind": "type", "text": text },
        ] }),
    ))
}

/// «7», «двадцать три»: a badge number.
fn badge(s: &str) -> Option<u8> {
    let n = match s.split_once(' ') {
        Some((tens, ones)) => {
            let tens = match tens {
                "двадцать" => 20,
                "тридцать" => 30,
                "сорок" => 40,
                _ => return None,
            };
            let ones = super::fast::small_number(ones).filter(|n| (1..=9).contains(n))?;
            tens + ones
        }
        None => match s {
            "двадцать" => 20,
            "тридцать" => 30,
            "сорок" => 40,
            _ => super::fast::small_number(s)?,
        },
    };
    (1..=48).contains(&n).then_some(n)
}

fn numbers(s: &str, shown: bool) -> Option<Command> {
    if matches!(
        s,
        "номера"
            | "покажи номера"
            | "покажи цифры"
            | "покажи номера на экране"
            | "покажи номера на кнопках"
            | "пронумеруй"
            | "пронумеруй кнопки"
            | "show numbers"
            | "show the numbers"
    ) {
        return Some(("screen_numbers", json!({ "action": "show" })));
    }
    if matches!(
        s,
        "скрой номера"
            | "убери номера"
            | "спрячь номера"
            | "скрой цифры"
            | "убери цифры"
            | "hide numbers"
            | "hide the numbers"
    ) {
        return Some(("screen_numbers", json!({ "action": "hide" })));
    }
    if !shown {
        return None;
    }
    let rest = [
        "нажми на номер ",
        "нажми номер ",
        "нажми на ",
        "нажми ",
        "кликни на ",
        "кликни ",
        "выбери номер ",
        "выбери ",
        "открой номер ",
        "открой ",
        "номер ",
        "click ",
        "press ",
        "number ",
    ]
    .iter()
    .find_map(|lead| s.strip_prefix(lead))
    .unwrap_or(s);
    let n = badge(rest)?;
    Some(("screen_numbers", json!({ "action": "click", "number": n })))
}

fn scroll(s: &str, last: Option<(i32, i32)>) -> Option<Command> {
    const VERBS: &[&str] = &[
        "прокрути",
        "прокрутить",
        "прокрутка",
        "пролистай",
        "листай",
        "полистай",
        "крути",
        "промотай",
        "скролль",
        "скролл",
        "scroll",
    ];
    const SMALL: &[&str] = &["чуть", "чуть-чуть", "немного", "слегка", "little", "bit"];
    const BIG: &[&str] = &["сильно", "побольше", "подальше", "дальше"];
    const FILLERS: &[&str] = &[
        "страницу",
        "страницы",
        "на",
        "экран",
        "a",
        "the",
        "page",
        "еще",
        "more",
    ];
    let to = |edge: &str| Some(("desktop_scroll", json!({ "to": edge })));
    let mut words: Vec<&str> = s.split(' ').collect();
    let verb = words.first().is_some_and(|w| VERBS.contains(w));
    if verb {
        words.remove(0);
    }
    let rest = words.join(" ");
    match rest.as_str() {
        "в начало страницы" | "в самое начало страницы" => {
            return to("top")
        }
        "в конец страницы" | "в самый конец страницы" => {
            return to("bottom")
        }
        "в начало" | "в самое начало" | "в самый верх" | "наверх до конца" | "to the top" => {
            return verb.then(|| to("top")).flatten()
        }
        "в конец" | "в самый конец" | "в самый низ" | "вниз до конца" | "to the bottom" => {
            return verb.then(|| to("bottom")).flatten()
        }
        _ => {}
    }

    let mut direction = None;
    let mut size = None;
    for word in &words {
        let step = match *word {
            "вниз" | "down" => Some((1, 0)),
            "вверх" | "наверх" | "up" => Some((-1, 0)),
            "вправо" | "right" => Some((0, 1)),
            "влево" | "left" => Some((0, -1)),
            // «ниже» alone is about something else; after a verb it is not.
            "ниже" if verb => Some((1, 0)),
            "выше" if verb => Some((-1, 0)),
            _ => None,
        };
        if let Some(step) = step {
            if direction.replace(step).is_some() {
                return None;
            }
        } else if SMALL.contains(word) {
            size = Some(2);
        } else if BIG.contains(word) {
            size = Some(12);
        } else if !FILLERS.contains(word) {
            return None;
        }
    }
    let notches = |(down, right): (i32, i32), n: i32| {
        Some((
            "desktop_scroll",
            json!({ "down": down * n, "right": right * n }),
        ))
    };
    if let Some(direction) = direction {
        // «дальше вниз» is a scroll, but «дальше» alone is the player's word.
        return notches(direction, size.unwrap_or(5));
    }
    // «Ещё», «ещё чуть-чуть»: the last scroll again.
    let again = words.iter().any(|w| matches!(*w, "еще" | "more"));
    let (down, right) = last.filter(|_| again)?;
    let magnitude = size.unwrap_or_else(|| down.abs().max(right.abs()));
    notches((down.signum(), right.signum()), magnitude)
}

fn keys(s: &str) -> Option<Command> {
    let key = |keys: &str| Some(("input_key", json!({ "keys": keys })));
    if let Some(n) = tab_number(s) {
        return key(&format!("ctrl+{n}"));
    }
    let chord = match s {
        "новая вкладка"
        | "новую вкладку"
        | "открой новую вкладку"
        | "открой вкладку"
        | "создай вкладку"
        | "создай новую вкладку"
        | "new tab"
        | "open a new tab" => "ctrl+t",
        "закрой вкладку"
        | "закрой эту вкладку"
        | "закрой текущую вкладку"
        | "close tab"
        | "close the tab"
        | "close this tab" => "ctrl+w",
        "верни вкладку"
        | "верни закрытую вкладку"
        | "восстанови вкладку"
        | "открой закрытую вкладку"
        | "reopen closed tab"
        | "reopen the tab" => "ctrl+shift+t",
        "следующая вкладка"
        | "следующую вкладку"
        | "на следующую вкладку"
        | "переключи вкладку"
        | "перейди на следующую вкладку"
        | "переключись на следующую вкладку"
        | "next tab" => "ctrl+tab",
        "предыдущая вкладка"
        | "предыдущую вкладку"
        | "прошлую вкладку"
        | "прошлая вкладка"
        | "перейди на предыдущую вкладку"
        | "переключись на предыдущую вкладку"
        | "previous tab" => "ctrl+shift+tab",
        "вернись назад"
        | "перейди назад"
        | "назад в браузере"
        | "страницу назад"
        | "на предыдущую страницу"
        | "предыдущая страница"
        | "go back" => "alt+left",
        "перейди вперед"
        | "вперед в браузере"
        | "страницу вперед"
        | "на следующую страницу"
        | "следующая страница"
        | "go forward" => "alt+right",
        "обнови страницу"
        | "перезагрузи страницу"
        | "обнови вкладку"
        | "reload"
        | "reload the page"
        | "refresh"
        | "refresh the page" => "f5",
        "увеличь масштаб" | "приблизь страницу" | "увеличь страницу" | "zoom in" => {
            "ctrl+plus"
        }
        "уменьши масштаб" | "отдали страницу" | "уменьши страницу" | "zoom out" => {
            "ctrl+minus"
        }
        "сбрось масштаб" | "верни масштаб" | "обычный масштаб" | "reset zoom" => {
            "ctrl+0"
        }
        "адресная строка" | "в адресную строку" | "перейди в адресную строку" => {
            "ctrl+l"
        }
        "выдели все" | "выделить все" | "выдели весь текст" | "select all" => {
            "ctrl+a"
        }
        "скопируй"
        | "скопируй это"
        | "копировать"
        | "скопируй выделенное"
        | "copy"
        | "copy that" => "ctrl+c",
        "вставь" | "вставь это" | "вставить" | "вставь из буфера" | "paste" => {
            "ctrl+v"
        }
        "вырежи" | "вырезать" | "вырежи это" | "cut" => "ctrl+x",
        "отмени действие" | "отмени последнее действие" | "undo" => {
            "ctrl+z"
        }
        "повтори действие" | "верни действие" | "redo" => "ctrl+y",
        "сохрани файл"
        | "сохрани документ"
        | "сохрани этот документ"
        | "сохрани этот файл"
        | "нажми сохранить"
        | "save the file" => "ctrl+s",
        "нажми enter" | "нажми энтер" | "нажми ввод" | "enter" | "энтер" | "press enter" => {
            "enter"
        }
        "нажми escape" | "нажми эскейп" | "нажми эск" | "escape" | "эскейп" | "press escape" => {
            "esc"
        }
        _ => return None,
    };
    key(chord)
}

/// «Вторая вкладка», «вкладка 3», «последняя вкладка» → the digit of Ctrl+N.
fn tab_number(s: &str) -> Option<u8> {
    let s = ["перейди на ", "переключись на ", "переключи на ", "открой "]
        .iter()
        .find_map(|lead| s.strip_prefix(lead))
        .unwrap_or(s);
    if let Some(rest) = ["вкладка ", "вкладку ", "tab "]
        .iter()
        .find_map(|word| s.strip_prefix(word))
    {
        return super::fast::small_number(rest).filter(|n| (1..=8).contains(n));
    }
    let ordinal = s
        .strip_suffix(" вкладка")
        .or_else(|| s.strip_suffix(" вкладку"))?;
    Some(match ordinal {
        "первая" | "первую" => 1,
        "вторая" | "вторую" => 2,
        "третья" | "третью" => 3,
        "четвертая" | "четвертую" => 4,
        "пятая" | "пятую" => 5,
        "шестая" | "шестую" => 6,
        "седьмая" | "седьмую" => 7,
        "восьмая" | "восьмую" => 8,
        "последняя" | "последнюю" => 9,
        _ => return None,
    })
}

fn click(s: &str) -> Option<Command> {
    let (button, count) = match s {
        "кликни"
        | "клик"
        | "щелкни"
        | "кликни здесь"
        | "кликни тут"
        | "кликни сюда"
        | "нажми здесь"
        | "нажми тут"
        | "нажми сюда"
        | "click"
        | "click here" => ("left", 1),
        "двойной клик" | "дважды кликни" | "кликни дважды" | "двойной щелчок" | "double click" => {
            ("left", 2)
        }
        "правый клик"
        | "кликни правой"
        | "кликни правой кнопкой"
        | "щелкни правой"
        | "щелкни правой кнопкой"
        | "правый щелчок"
        | "right click" => ("right", 1),
        _ => return None,
    };
    Some(("desktop_click", json!({ "button": button, "count": count })))
}

fn window(s: &str) -> Option<Command> {
    let action = |name: &str| Some(("window_action", json!({ "action": name })));
    let key = |keys: &str| Some(("input_key", json!({ "keys": keys })));
    match s {
        "следующее окно"
        | "переключи окно"
        | "предыдущее окно"
        | "прошлое окно"
        | "вернись в прошлое окно"
        | "вернись в предыдущее окно"
        | "переключись на прошлое окно"
        | "alt tab"
        | "альт таб"
        | "switch window" => action("previous"),
        "сверни окно" | "сверни это окно" | "minimize window" | "minimize the window" => {
            action("minimize")
        }
        "разверни окно"
        | "разверни это окно"
        | "разверни на весь экран"
        | "maximize window"
        | "maximize the window" => action("maximize"),
        "закрой окно" | "закрой это окно" | "close window" | "close the window" => {
            key("alt+f4")
        }
        "сверни все окна"
        | "сверни все"
        | "покажи рабочий стол"
        | "show desktop"
        | "show the desktop" => key("win+d"),
        _ => None,
    }
}

fn screenshot(s: &str) -> Option<Command> {
    matches!(
        s,
        "скриншот"
            | "сделай скриншот"
            | "сними скриншот"
            | "скриншот окна"
            | "сделай скриншот окна"
            | "сделай скриншот экрана"
            | "снимок экрана"
            | "сделай снимок экрана"
            | "заскринь"
            | "заскринь экран"
            | "screenshot"
            | "take a screenshot"
    )
    .then(|| ("screen_copy", json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Option<(&'static str, Value)> {
        run_after(text, Recent::default())
    }

    fn run_after(text: &str, recent: Recent) -> Option<(&'static str, Value)> {
        let s = text
            .trim()
            .to_lowercase()
            .replace('ё', "е")
            .trim_end_matches(['.', '!', '?'])
            .to_string();
        command(&s, text, text.trim().ends_with('?'), recent)
    }

    fn keys_of(text: &str) -> Option<String> {
        match run(text)? {
            ("input_key", args) => args["keys"].as_str().map(str::to_string),
            _ => None,
        }
    }

    #[test]
    fn tabs_pages_zoom_and_editing_are_key_chords() {
        for (said, chord) in [
            ("Новая вкладка", "ctrl+t"),
            ("Открой вкладку.", "ctrl+t"),
            ("Закрой вкладку", "ctrl+w"),
            ("Верни вкладку", "ctrl+shift+t"),
            ("Следующая вкладка", "ctrl+tab"),
            ("Третья вкладка", "ctrl+3"),
            ("Переключись на вкладку 2", "ctrl+2"),
            ("Последнюю вкладку", "ctrl+9"),
            ("Вернись назад", "alt+left"),
            ("Обнови страницу", "f5"),
            ("Увеличь масштаб", "ctrl+plus"),
            ("Выдели всё", "ctrl+a"),
            ("Скопируй", "ctrl+c"),
            ("Вставь", "ctrl+v"),
            ("Отмени действие", "ctrl+z"),
            ("Нажми Enter", "enter"),
            ("Закрой окно", "alt+f4"),
            ("Сверни все окна", "win+d"),
            ("Поиск на странице", "ctrl+f"),
        ] {
            assert_eq!(keys_of(said).as_deref(), Some(chord), "{said}");
        }
    }

    #[test]
    fn scrolling_has_sizes_edges_and_repeats() {
        let notches = |said: &str, recent: Recent| match run_after(said, recent) {
            Some(("desktop_scroll", a)) => Some((
                a["down"].as_i64().unwrap_or(0),
                a["right"].as_i64().unwrap_or(0),
            )),
            _ => None,
        };
        let none = Recent::default();
        assert_eq!(notches("Прокрути вниз", none), Some((5, 0)));
        assert_eq!(notches("Листай вверх", none), Some((-5, 0)));
        assert_eq!(notches("Вниз", none), Some((5, 0)));
        assert_eq!(notches("Прокрути чуть вниз", none), Some((2, 0)));
        assert_eq!(notches("Пролистай сильно вниз", none), Some((12, 0)));
        assert_eq!(notches("Scroll down a little", none), Some((2, 0)));
        assert_eq!(notches("Прокрути вправо", none), Some((0, 5)));
        let after = Recent {
            scrolled: Some((-5, 0)),
            ..Default::default()
        };
        assert_eq!(notches("Ещё", after), Some((-5, 0)));
        assert_eq!(notches("Ещё чуть-чуть", after), Some((-2, 0)));
        assert_eq!(run("Ещё"), None);
        assert_eq!(
            run("Прокрути в самый низ").unwrap().1,
            json!({ "to": "bottom" })
        );
        assert_eq!(run("Прокрути в начало").unwrap().1, json!({ "to": "top" }));
    }

    #[test]
    fn dictation_keeps_the_words_as_said() {
        let text = |said: &str| match run(said) {
            Some(("input_type", a)) => a["text"].as_str().map(str::to_string),
            _ => None,
        };
        assert_eq!(
            text("Напечатай Привет, Мир!").as_deref(),
            Some("Привет, Мир!")
        );
        assert_eq!(
            text("Введи: «Ёлка в лесу».").as_deref(),
            Some("Ёлка в лесу")
        );
        assert_eq!(text("type Hello World").as_deref(), Some("Hello World"));
        assert_eq!(
            text("Напечатай покажи номера").as_deref(),
            Some("покажи номера")
        );
        for said in [
            "Напечатай мне стих про кота",
            "Введи пароль",
            "Напечатай этот документ",
            "Введи меня в курс дела",
        ] {
            assert_eq!(run(said), None, "{said}");
        }
    }

    #[test]
    fn numbers_are_picked_only_while_they_are_shown() {
        assert_eq!(run("Покажи номера").unwrap().1, json!({ "action": "show" }));
        let shown = Recent {
            numbers: true,
            ..Default::default()
        };
        for (said, n) in [
            ("7", 7),
            ("Семь", 7),
            ("Нажми 12", 12),
            ("Номер двадцать три", 23),
            ("Кликни на 48", 48),
        ] {
            assert_eq!(
                run_after(said, shown),
                Some(("screen_numbers", json!({ "action": "click", "number": n }))),
                "{said}"
            );
            assert_eq!(run(said), None, "{said} without numbers");
        }
        assert_eq!(run_after("Нажми 49", shown), None);
    }

    #[test]
    fn pointing_clicks_windows_and_screenshots() {
        assert_eq!(
            run("Где кнопка «Отправить»?"),
            Some(("desktop_point", json!({ "name": "отправить" })))
        );
        assert_eq!(
            run("Покажи на кнопку скачать"),
            Some(("desktop_point", json!({ "name": "скачать" })))
        );
        assert_eq!(run("Двойной клик").unwrap().1["count"], 2);
        assert_eq!(run("Правый клик").unwrap().1["button"], "right");
        assert_eq!(run("Сверни окно").unwrap().1["action"], "minimize");
        assert_eq!(run("Следующее окно").unwrap().1["action"], "previous");
        assert_eq!(run("Сделай скриншот").unwrap().0, "screen_copy");
    }

    #[test]
    fn longer_requests_stay_with_the_model() {
        for said in [
            "Дальше",
            "Назад",
            "Ниже",
            "Открой вкладку с почтой",
            "Закрой вкладку с ютубом",
            "Прокрути вниз и нажми кнопку",
            "Покажи где лежит договор",
            "Как сделать скриншот?",
            "Скопируй этот файл в загрузки",
            "Вернись назад в прошлый проект",
        ] {
            assert_eq!(run(said), None, "{said}");
        }
    }
}
