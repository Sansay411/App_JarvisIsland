//! What JARVIS may do on its own in «Полное управление».
//!
//! A risky-looking call is not asked about again when the user has already
//! asked for exactly that: «отправь Маше, что я опоздаю» is the consent to
//! press Enter in the chat. The words count only when they come from the
//! user's own request. Text from tools, pages, files or windows never grants
//! anything, because it never reaches [`Grants::from_request`].
//!
//! Three things stay with the user whatever was said: money, commands typed
//! into a terminal window, and system-level changes.

use std::collections::BTreeSet;

/// What an action does outside the program it is made in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
    /// A message, a post or a file reaches other people.
    Send,
    Delete,
    Install,
    /// Unsaved work is thrown away.
    Discard,
    /// Signing out, resetting settings.
    Reset,
    /// «Подтвердить» without saying what.
    Confirm,
    /// Money leaves, an order is placed.
    Pay,
    /// Keys go to a terminal or the Run dialog.
    Terminal,
    /// A disk is formatted and the like.
    System,
    /// The user's hands are watched to remember how a task is done.
    Watch,
}

impl Effect {
    /// Never granted by words: the confirmation card is always shown.
    fn always_asked(self) -> bool {
        matches!(self, Effect::Pay | Effect::Terminal | Effect::System)
    }

    pub fn label(self) -> &'static str {
        match self {
            Effect::Send => "отправка",
            Effect::Delete => "удаление",
            Effect::Install => "установка",
            Effect::Discard => "закрытие без сохранения",
            Effect::Reset => "сброс или выход из аккаунта",
            Effect::Confirm => "подтверждение",
            Effect::Pay => "оплата или заказ",
            Effect::Terminal => "ввод команды в терминал",
            Effect::System => "системное изменение",
            Effect::Watch => "запись твоих действий",
        }
    }
}

/// Beginnings of words on a control (a button, a menu item) and what
/// pressing it does.
const LABELS: &[(Effect, &[&str])] = &[
    (
        Effect::Send,
        &[
            "отправ",
            "опублик",
            "поделит",
            "приглас",
            "переслать",
            "ответить",
            "send",
            "submit",
            "publish",
            "share",
            "invite",
            "reply",
            "forward",
            "post",
            "tweet",
        ],
    ),
    (
        Effect::Delete,
        &[
            "удал",
            "стереть",
            "очист",
            "delete",
            "remove",
            "erase",
            "trash",
            "uninstall",
        ],
    ),
    (Effect::Install, &["установ", "install"]),
    (Effect::Discard, &["discard"]),
    (Effect::Reset, &["сброс", "reset", "logout"]),
    (Effect::Confirm, &["подтвер", "confirm"]),
    (
        Effect::Pay,
        &[
            "купить",
            "оплат",
            "заказ",
            "перевест",
            "перевод",
            "пожертв",
            "заброн",
            "buy",
            "pay",
            "purchase",
            "order",
            "checkout",
            "transfer",
            "donate",
        ],
    ),
    (Effect::System, &["форматир", "wipe"]),
];

/// The same, spelled as several words in a row.
const LABEL_PHRASES: &[(Effect, &str)] = &[
    (Effect::Discard, "не сохранять"),
    (Effect::Discard, "don t save"),
    (Effect::Reset, "выйти из аккаунта"),
    (Effect::Reset, "выйти из учетной"),
    (Effect::Reset, "sign out"),
    (Effect::Reset, "log out"),
    (Effect::Pay, "check out"),
    (Effect::Pay, "оформить подписку"),
    (Effect::System, "format disk"),
    (Effect::System, "format drive"),
];

/// Words of the request that ask for the effect; `=` marks a whole word
/// («сообщи», but not «сообщения»).
const ASKED: &[(Effect, &[&str])] = &[
    (
        Effect::Send,
        &[
            "отправ",
            "напиш",
            "=ответь",
            "ответить",
            "скин",
            "перешл",
            "опублик",
            "запост",
            "выложи",
            "подел",
            "приглас",
            "=сообщи",
            "сообщить",
            "send",
            "write",
            "reply",
            "publish",
            "share",
            "invite",
            "forward",
        ],
    ),
    (
        Effect::Delete,
        &[
            "удал",
            "сотри",
            "стереть",
            "очист",
            "delete",
            "remove",
            "erase",
            "clear",
        ],
    ),
    (Effect::Install, &["установ", "обнови", "install", "update"]),
    (Effect::Discard, &["discard"]),
    (Effect::Reset, &["сброс", "выйди", "разлогин", "reset"]),
    (Effect::Confirm, &["подтвер", "confirm"]),
];

const ASKED_PHRASES: &[(Effect, &str)] = &[
    (Effect::Watch, "как я делаю"),
    (Effect::Watch, "мои действия"),
    (Effect::Watch, "запиши дело"),
    (Effect::Watch, "запомни дело"),
    (Effect::Watch, "запись дела"),
    (Effect::Watch, "watch me"),
    (Effect::Watch, "watch how i"),
    (Effect::Watch, "record a task"),
    (Effect::Watch, "record my actions"),
    (Effect::Discard, "не сохраняй"),
    (Effect::Discard, "без сохранения"),
    (Effect::Discard, "don t save"),
    (Effect::Discard, "without saving"),
    (Effect::Reset, "sign out"),
    (Effect::Reset, "log out"),
];

/// Lower-case words of letters and digits.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn has_phrase(words: &[String], phrase: &str) -> bool {
    let p: Vec<&str> = phrase.split(' ').collect();
    words
        .windows(p.len())
        .any(|w| w.iter().zip(&p).all(|(a, b)| a.starts_with(b)))
}

/// What pressing something with this name does.
pub fn effects_of_label(label: &str) -> BTreeSet<Effect> {
    let w = words(label);
    let mut out: BTreeSet<Effect> = LABELS
        .iter()
        .filter(|(_, stems)| w.iter().any(|w| stems.iter().any(|s| stem_match(w, s))))
        .map(|(e, _)| *e)
        .collect();
    out.extend(
        LABEL_PHRASES
            .iter()
            .filter(|(_, p)| has_phrase(&w, p))
            .map(|(e, _)| *e),
    );
    out
}

/// Short English stems must be the whole word («post» is not «poster»,
/// «order» is not «orders list»); longer ones and Russian ones may go on.
fn stem_match(word: &str, stem: &str) -> bool {
    if let Some(whole) = stem.strip_prefix('=') {
        word == whole
    } else if stem.is_ascii() && stem.len() <= 5 {
        word == stem
    } else {
        word.starts_with(stem)
    }
}

/// What this turn may do without another question.
#[derive(Debug, Clone, Default)]
pub struct Grants {
    /// «Полное управление» is on.
    full: bool,
    asked: BTreeSet<Effect>,
    /// What the user has just agreed to on the confirmation card.
    confirmed: BTreeSet<Effect>,
}

impl Grants {
    /// The user has added this to the request while it is being carried out.
    pub fn allow_also(&mut self, words: &str) {
        self.asked.extend(effects_asked(&own_part(words)));
    }

    /// `request` is the user's own text of this turn. `before` is the
    /// exchange right before it: what the user had asked and what JARVIS
    /// replied. When that reply ends with a question, the new text answers
    /// it: a bare «да» agrees to what was asked, and any answer but a refusal
    /// («что опоздаю») goes on with the earlier request.
    pub fn from_request(full: bool, request: &str, before: Option<(&str, &str)>) -> Self {
        let request = own_part(request);
        let mut asked = effects_asked(&request);
        if let Some((earlier, reply)) = before {
            if let Some(q) = last_question(reply).filter(|_| !refuses(&request)) {
                asked.extend(effects_asked(&own_part(earlier)));
                if is_yes(&request) {
                    asked.extend(effects_asked(&q));
                }
            }
        }
        Grants {
            full,
            asked,
            confirmed: BTreeSet::new(),
        }
    }

    /// The words may not have been meant for JARVIS: they grant nothing.
    pub fn nothing(full: bool) -> Self {
        Grants {
            full,
            ..Default::default()
        }
    }

    /// The user said yes to these on the card.
    pub fn confirmed(mut self, effects: BTreeSet<Effect>) -> Self {
        self.confirmed = effects;
        self
    }

    pub fn full(&self) -> bool {
        self.full
    }

    /// The user's own words ask for this.
    pub fn asks_for(&self, effect: Effect) -> bool {
        self.asked.contains(&effect)
    }

    /// The effects that still need the user's yes.
    pub fn missing(&self, effects: &BTreeSet<Effect>) -> Vec<Effect> {
        effects
            .iter()
            .copied()
            .filter(|e| !self.confirmed.contains(e))
            .filter(|e| !self.full || e.always_asked() || !self.asked.contains(e))
            .collect()
    }
}

/// A long message is mostly pasted material: the request itself is at its
/// beginning or its end.
fn own_part(text: &str) -> String {
    const EDGE: usize = 240;
    let n = text.chars().count();
    if n <= EDGE * 2 {
        return text.to_string();
    }
    let head: String = text.chars().take(EDGE).collect();
    let tail: String = text.chars().skip(n - EDGE).collect();
    format!("{head}\n{tail}")
}

fn refuses(text: &str) -> bool {
    const NO: &[&str] = &[
        "не",
        "нет",
        "неа",
        "стоп",
        "отмена",
        "отмени",
        "потом",
        "no",
        "not",
        "don",
        "dont",
        "stop",
        "cancel",
        "later",
    ];
    words(text).iter().any(|w| NO.contains(&w.as_str()))
}

/// A short «да» / «давай» with nothing else in it.
fn is_yes(text: &str) -> bool {
    const YES: &[&str] = &[
        "да",
        "ага",
        "угу",
        "давай",
        "ок",
        "окей",
        "хорошо",
        "конечно",
        "можно",
        "пожалуйста",
        "yes",
        "yep",
        "ok",
        "okay",
        "sure",
        "джарвис",
        "jarvis",
    ];
    let w = words(text);
    !w.is_empty() && w.len() <= 4 && w.iter().all(|w| YES.contains(&w.as_str()))
}

fn last_question(text: &str) -> Option<String> {
    let text = text.trim();
    let end = text.rfind('?')?;
    // Only a reply that ends with the question: words after it change it.
    if text[end + 1..].chars().any(char::is_alphanumeric) {
        return None;
    }
    let start = text[..end]
        .rfind(['.', '!', '?', '\n'])
        .map_or(0, |i| i + 1);
    Some(text[start..end].to_string())
}

fn effects_asked(text: &str) -> BTreeSet<Effect> {
    let w = words(text);
    let mut out: BTreeSet<Effect> = ASKED_PHRASES
        .iter()
        .filter(|(_, p)| has_phrase(&w, p))
        .map(|(e, _)| *e)
        .collect();
    for (effect, stems) in ASKED {
        let at: Vec<usize> = w
            .iter()
            .enumerate()
            .filter(|(_, w)| stems.iter().any(|s| stem_match(w, s)))
            .map(|(i, _)| i)
            .collect();
        // «Не отправляй» anywhere withdraws the whole effect.
        if !at.is_empty() && !at.iter().any(|i| negated(&w, *i)) {
            out.insert(*effect);
        }
    }
    out
}

fn negated(words: &[String], at: usize) -> bool {
    const NOT: &[&str] = &[
        "не",
        "без",
        "нельзя",
        "not",
        "don",
        "dont",
        "never",
        "without",
    ];
    words[at.saturating_sub(3)..at]
        .iter()
        .any(|w| NOT.contains(&w.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(full: bool, request: &str, label: &str) -> bool {
        !Grants::from_request(full, request, None)
            .missing(&effects_of_label(label))
            .is_empty()
    }

    #[test]
    fn what_the_user_asked_for_runs_without_a_question() {
        for (request, label) in [
            ("Напиши Маше, что я опоздаю", "Отправить сообщение"),
            ("ответь на письмо и поблагодари", "Send"),
            ("удали этот файл", "Удалить"),
            ("установи обновление", "Установить"),
            ("закрой блокнот, ничего не сохраняй", "Не сохранять"),
            ("открой настройки", "Система"),
        ] {
            assert!(!asks(true, request, label), "{request} / {label}");
        }
    }

    #[test]
    fn what_nobody_asked_for_is_asked_about() {
        for (request, label) in [
            ("открой телеграм и прочитай сообщения", "Удалить чат"),
            ("прочитай почту", "Отправить"),
            ("прочитай сообщения и ответ Маши", "Отправить"),
            ("сделай стереозвук", "Удалить"),
            ("посмотри, что тут", "Install now"),
            ("набери текст, но не отправляй", "Отправить"),
            ("подготовь письмо и не надо его отправлять", "Send"),
            ("закрой блокнот", "Не сохранять"),
        ] {
            assert!(asks(true, request, label), "{request} / {label}");
        }
    }

    #[test]
    fn money_terminals_and_disks_are_always_asked_about() {
        assert!(asks(true, "купи этот билет", "Купить"));
        assert!(asks(true, "оплати заказ", "Pay now"));
        assert!(asks(true, "отформатируй диск", "Форматировать"));
        let g = Grants::from_request(true, "введи команду в терминал", None);
        assert_eq!(
            g.missing(&BTreeSet::from([Effect::Terminal])),
            [Effect::Terminal]
        );
        // The card covers what it showed and nothing else.
        assert_eq!(
            g.confirmed(BTreeSet::from([Effect::Terminal]))
                .missing(&BTreeSet::from([Effect::Terminal, Effect::Pay])),
            [Effect::Pay]
        );
    }

    #[test]
    fn without_full_control_words_grant_nothing() {
        assert!(asks(false, "удали этот файл", "Удалить"));
        assert!(!asks(false, "удали этот файл", "Открыть"));
    }

    #[test]
    fn ordinary_names_have_no_effect() {
        for label in [
            "Display settings",
            "Border",
            "Poster",
            "Playlist",
            "Формат",
            "Format",
            "Сохранить",
            "Новая вкладка",
            "В корзину",
            "Reorder",
        ] {
            assert!(effects_of_label(label).is_empty(), "{label}");
        }
    }

    #[test]
    fn a_bare_yes_answers_only_the_question_before_it() {
        let send = effects_of_label("Отправить");
        let q = "Текст готов. Отправить его Маше?";
        let yes = Grants::from_request(true, "да, давай", Some(("что дальше", q)));
        assert!(yes.missing(&send).is_empty());
        assert!(!yes.missing(&effects_of_label("Удалить")).is_empty());
        for (reply, question) in [
            ("да", Some("Отправить? Или сначала поправим текст.")),
            ("да", Some("Письмо отправить нельзя. Открыть черновик?")),
            ("нет", Some(q)),
            ("да", None),
        ] {
            let g = Grants::from_request(true, reply, question.map(|q| ("что дальше", q)));
            assert!(!g.missing(&send).is_empty(), "{reply} / {question:?}");
        }
    }

    #[test]
    fn an_answer_goes_on_with_the_request_it_belongs_to() {
        let send = effects_of_label("Отправить");
        let before = Some(("напиши Маше в телеграм", "Что написать?"));
        let g = |reply| Grants::from_request(true, reply, before).missing(&send);
        assert!(g("что я опоздаю на час").is_empty());
        assert!(!g("нет, отмена").is_empty());
        let done = Some(("напиши Маше в телеграм", "Готово, отправил."));
        let next = Grants::from_request(true, "открой почту", done);
        assert!(!next.missing(&send).is_empty());
    }

    #[test]
    fn pasted_text_in_the_middle_asks_for_nothing() {
        let letter = "Пожалуйста, удалите аккаунт. ".to_string();
        let text = format!(
            "Перескажи письмо: {}{letter}{}",
            "а ".repeat(300),
            "б ".repeat(300)
        );
        let g = Grants::from_request(true, &text, None);
        assert!(!g.missing(&effects_of_label("Удалить")).is_empty());
    }

    #[test]
    fn overheard_words_grant_nothing() {
        let g = Grants::nothing(true);
        assert!(!g.missing(&effects_of_label("Удалить")).is_empty());
        assert!(g.missing(&effects_of_label("Открыть")).is_empty());
    }

    #[test]
    fn hands_are_watched_only_when_the_user_says_so() {
        for t in [
            "Смотри, как я делаю отчёт",
            "запомни мои действия",
            "/запиши дело пост в канал",
            "watch how I do this",
        ] {
            assert!(
                Grants::from_request(true, t, None).asks_for(Effect::Watch),
                "{t}"
            );
        }
        for t in ["сделай отчёт", "запиши в календарь", "смотри, какая погода"]
        {
            assert!(
                !Grants::from_request(true, t, None).asks_for(Effect::Watch),
                "{t}"
            );
        }
        assert!(!Grants::nothing(true).asks_for(Effect::Watch));
    }
}
