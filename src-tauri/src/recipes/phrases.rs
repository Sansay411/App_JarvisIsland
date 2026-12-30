//! The exact words for showing a task and having it repeated. Anything
//! vaguer goes to the model.

use serde_json::{json, Value};

use super::plain;

pub type Command = (&'static str, Value);

const START: &[&str] = &[
    "смотри как я делаю",
    "посмотри как я делаю",
    "запомни как я делаю",
    "запиши как я делаю",
    "покажу как я делаю",
    "запиши дело",
    "запиши мои действия",
    "запомни мои действия",
    "начни запись дела",
    "watch how i do",
    "watch me do",
    "record a task",
    "record my actions",
];

const DONE: &[&str] = &[
    "готово",
    "все",
    "все готово",
    "я закончил",
    "я закончила",
    "закончил",
    "закончила",
    "хватит записывать",
    "останови запись",
    "закончи запись",
    "стоп запись",
    "сохрани дело",
    "сохрани запись",
    "done",
    "i m done",
    "stop recording",
];

const DROP: &[&str] = &[
    "отмени запись",
    "отмена записи",
    "не записывай",
    "не запоминай",
    "удали запись",
    "cancel recording",
];

const LATEST: &[&str] = &[
    "повтори дело",
    "повтори последнее дело",
    "повтори за мной",
    "сделай как я показал",
    "сделай как я показала",
    "сделай так же",
    "do what i showed you",
];

const LIST: &[&str] = &[
    "какие дела ты знаешь",
    "какие дела ты умеешь",
    "какие дела ты запомнил",
    "что я тебе показывал",
    "что я тебе показывала",
    "покажи записанные дела",
];

/// The end of `original` from its `skip`-th word, with its own capitals.
fn rest_of(original: &str, skip: usize) -> String {
    let mut words = 0;
    let mut inside = false;
    for (i, c) in original.char_indices() {
        if c.is_alphanumeric() {
            if !inside {
                if words == skip {
                    return original[i..]
                        .trim_end_matches(|c: char| !c.is_alphanumeric())
                        .to_string();
                }
                words += 1;
                inside = true;
            }
        } else {
            inside = false;
        }
    }
    String::new()
}

/// `s` as a lead and the words after it, spelled as they were said.
fn after(s: &str, original: &str, lead: &str) -> Option<String> {
    let rest = s.strip_prefix(lead)?;
    if rest.is_empty() {
        return Some(String::new());
    }
    let n = rest.strip_prefix(' ')?.split(' ').count();
    let all = plain(original).split(' ').count();
    (n <= 8).then(|| rest_of(original, all.saturating_sub(n)))
}

/// `s` is the phrase after `fast::bare`. `names`: the recorded tasks.
pub fn command(s: &str, original: &str, recording: bool, names: &[String]) -> Option<Command> {
    let s = plain(s);
    let s = s.as_str();
    let manage = |action: &str| Some(("recipe_manage", json!({ "action": action })));
    if recording {
        if DONE.contains(&s) {
            return manage("stop");
        }
        if DROP.contains(&s) {
            return manage("cancel");
        }
        for lead in [
            "готово назови",
            "готово это",
            "сохрани дело как",
            "сохрани как",
        ] {
            if let Some(name) = after(s, original, lead).filter(|n| !n.is_empty()) {
                return Some(("recipe_manage", json!({ "action": "stop", "name": name })));
            }
        }
        return None;
    }
    for lead in START {
        if let Some(name) = after(s, original, lead) {
            let name = match plain(&name).as_str() {
                "это" | "it" | "this" | "дело" => String::new(),
                _ => name,
            };
            return Some(("recipe_manage", json!({ "action": "start", "name": name })));
        }
    }
    if names.is_empty() {
        return None;
    }
    if LATEST.contains(&s) {
        return Some(("recipe_run", json!({ "name": names[0] })));
    }
    if LIST.contains(&s) {
        return manage("list");
    }
    for lead in ["назови дело", "назови это дело", "переименуй дело в"]
    {
        if let Some(to) = after(s, original, lead).filter(|n| !n.is_empty()) {
            return Some((
                "recipe_manage",
                json!({ "action": "rename", "name": names[0], "to": to }),
            ));
        }
    }
    const VERBS: &[&str] = &[
        "сделай",
        "повтори",
        "выполни",
        "запусти",
        "do",
        "run",
        "repeat",
    ];
    const NOUNS: &[&str] = &["дело", "сценарий", "запись", "the task", "task"];
    let rest = VERBS
        .iter()
        .find_map(|v| s.strip_prefix(v)?.strip_prefix(' '))?;
    let named = |n: &str| names.iter().find(|x| plain(x) == n);
    let name = named(rest).or_else(|| {
        NOUNS
            .iter()
            .find_map(|n| rest.strip_prefix(n)?.strip_prefix(' '))
            .and_then(named)
    })?;
    Some(("recipe_run", json!({ "name": name })))
}

/// Words that end a recording: they count without the name while it goes.
pub fn ends_recording(text: &str) -> bool {
    let s = plain(text);
    // «Всё» is said about anything; it counts only after the name.
    let clear = DONE.contains(&s.as_str()) && !matches!(s.as_str(), "все" | "done");
    clear || DROP.contains(&s.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(text: &str, recording: bool, names: &[&str]) -> Option<(&'static str, Value)> {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        command(&plain(text), text, recording, &names)
    }

    #[test]
    fn a_task_is_shown_and_repeated_by_exact_words() {
        let start = |name: &str| Some(("recipe_manage", json!({"action":"start","name":name})));
        assert_eq!(say("Смотри, как я делаю", false, &[]), start(""));
        assert_eq!(say("Смотри, как я делаю это.", false, &[]), start(""));
        assert_eq!(
            say("Смотри, как я делаю Отчёт за неделю.", false, &[]),
            start("Отчёт за неделю")
        );
        assert_eq!(
            say("запиши дело «Пост в ТГ»", false, &[]),
            start("Пост в ТГ")
        );
        let names = ["Пост в ТГ", "Дело в Blender"];
        let run = |name: &str| Some(("recipe_run", json!({ "name": name })));
        assert_eq!(say("Сделай «Пост в ТГ»", false, &names), run("Пост в ТГ"));
        assert_eq!(
            say("повтори дело пост в тг", false, &names),
            run("Пост в ТГ")
        );
        assert_eq!(
            say("запусти дело в blender", false, &names),
            run("Дело в Blender")
        );
        assert_eq!(
            say("Повтори последнее дело", false, &names),
            run("Пост в ТГ")
        );
        assert_eq!(
            say("Назови дело Утренний пост", false, &names),
            Some((
                "recipe_manage",
                json!({"action":"rename","name":"Пост в ТГ","to":"Утренний пост"})
            ))
        );
    }

    #[test]
    fn stop_words_count_only_while_recording() {
        assert_eq!(
            say("Готово!", true, &[]),
            Some(("recipe_manage", json!({"action":"stop"})))
        );
        assert_eq!(
            say("готово, назови Пост в канал", true, &[]),
            Some((
                "recipe_manage",
                json!({"action":"stop","name":"Пост в канал"})
            ))
        );
        assert_eq!(
            say("отмени запись", true, &[]),
            Some(("recipe_manage", json!({"action":"cancel"})))
        );
        assert_eq!(say("Готово", false, &["Пост"]), None);
        assert_eq!(say("смотри, как я делаю", true, &[]), None);
    }

    #[test]
    fn other_requests_stay_with_the_model() {
        let names = ["Пост"];
        for t in [
            "сделай пост про весну и опубликуй",
            "сделай презентацию",
            "повтори",
            "запиши делового партнёра в контакты",
            "запиши дело в календарь на завтра в девять утра и напомни мне о нём",
        ] {
            assert_eq!(say(t, false, &names), None, "{t}");
        }
        assert_eq!(say("сделай так же", false, &[]), None);
    }
}
