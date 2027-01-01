//! Keeps a turn going until the work is really done: a reply that only
//! promises, or that follows an action nobody saw work, gets one more look,
//! and a turn that runs in circles gets one more try with the reason named.

use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::tools::ToolOutput;

/// Tools that act on the live screen, where «ok» means «pressed», not «done».
const ON_SCREEN: &[&str] = &[
    "computer_do",
    "recipe_run",
    "ui_act",
    "input_click",
    "input_type",
    "input_key",
    "input_sequence",
    "input_scroll",
];

/// Housekeeping: it is not the work the user asked for.
const NOT_WORK: &[&str] = &[
    "learn",
    "memory_save",
    "memory_forget",
    "skill_save",
    "skill_find",
    "skill_read",
    "mission_plan",
    "wait",
];

/// Getting ready: a program in front is not yet what was asked of it.
const GETTING_READY: &[&str] = &[
    "app_launch",
    "apps_find",
    "window_action",
    "windows_list",
    "window_layout",
];

/// So many pushes in one turn, whatever the reasons.
const MAX_NUDGES: usize = 6;
/// The same push again only after new work, and not more often than this.
const SAME_NUDGE: usize = 3;

#[derive(Default)]
pub struct Progress {
    /// Any tool has run in this turn.
    acted: bool,
    /// How many calls have worked.
    worked: usize,
    /// Something besides opening and arranging windows has run.
    beyond_opening: bool,
    /// The user said no to an action: nothing to push for any more.
    declined: bool,
    /// Why the latest action is not known to have worked.
    open: Option<String>,
    /// The latest failures, newest last.
    failures: Vec<String>,
    /// Reasons already named in this turn, with `worked` at that time.
    told: Vec<(&'static str, usize)>,
    recovered: bool,
    /// Mouse or keys were used, where only the screen tells what came of it.
    by_hand: bool,
    /// Coordinates, drags or pasting: the least reliable kind.
    aimed: bool,
    /// What the look at the screen did not find, with `worked` at that time.
    refuted: Option<(String, usize)>,
}

/// What the model is told instead of ending the turn.
#[derive(Debug, PartialEq, Eq)]
pub struct Nudge {
    pub note: String,
    /// The reply is probably right and only checked against the request: it
    /// is given to the user when the model has nothing left to do.
    pub audit: bool,
}

/// A line of a script (as its result lists it) that goes by a place on the
/// screen and not by a name.
fn by_place(step: &str) -> bool {
    let verb = step
        .split_once(". ")
        .map_or(step, |(_, s)| s)
        .split([' ', ':'])
        .next()
        .unwrap_or_default();
    verb.ends_with("click")
        || verb.ends_with("drag")
        || matches!(
            verb,
            "paste" | "draw" | "hold" | "nudge" | "tap" | "pinch" | "rotate" | "swipe"
        )
}

impl Progress {
    pub fn acted(&self) -> bool {
        self.acted
    }

    pub fn note(&mut self, tool: &str, result: &AppResult<ToolOutput>) {
        if NOT_WORK.contains(&tool) {
            return;
        }
        self.acted = true;
        self.beyond_opening |= !GETTING_READY.contains(&tool);
        let on_screen = ON_SCREEN.contains(&tool);
        let trouble = match result {
            // The user said no, or has to act themself: nothing to push for.
            Ok(o) if o.data.get("declined").is_some() || o.data["code"] == "declined" => {
                self.open = None;
                self.failures.clear();
                self.declined = true;
                return;
            }
            Err(AppError::Cancelled | AppError::PermissionDenied(_)) => {
                self.open = None;
                self.declined = true;
                return;
            }
            Ok(o) if o.data.get("stoppedAt").is_some() || !o.ok => Some(o.summary.clone()),
            Ok(o) if on_screen && o.data["screenChanged"] == Value::Bool(false) => {
                Some(format!("{}: на экране ничего не изменилось", o.summary))
            }
            Ok(_) => None,
            Err(e) => Some(e.to_string()),
        };
        if let Some(why) = &trouble {
            let why: String = why.chars().take(200).collect();
            self.failures.push(format!("{tool}: {why}"));
            if self.failures.len() > 3 {
                self.failures.remove(0);
            }
        } else {
            self.worked += 1;
        }
        self.by_hand |= on_screen;
        self.aimed |= matches!(tool, "input_sequence" | "input_click" | "computer_do")
            && result.as_ref().is_ok_and(|o| {
                tool != "computer_do"
                    || o.data["steps"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|s| s.as_str().is_some_and(by_place))
            });
        if on_screen || trouble.is_none() {
            self.open = trouble;
        }
    }

    /// A reason counts the first time, and again only when the model has done
    /// something since: it is not asked the same thing twice for nothing.
    fn may_tell(&self, reason: &str) -> bool {
        let before: Vec<usize> = self
            .told
            .iter()
            .filter(|(r, _)| *r == reason)
            .map(|(_, at)| *at)
            .collect();
        before.len() < SAME_NUDGE && before.last().is_none_or(|at| self.worked > *at)
    }

    /// The reply claims work done on the screen by hand: worth a look by
    /// somebody who only sees the screen (`verdict`).
    pub fn wants_look(&self, request: &str, reply: &str) -> bool {
        self.by_hand
            && !self.declined
            && self.open.is_none()
            && self.told.len() < MAX_NUDGES
            && is_command(request)
            && (self.aimed || is_long_task(request))
            && !reply.trim_end().ends_with('?')
            && !users_part(reply)
            && !admits_failure(reply)
            && self
                .refuted
                .as_ref()
                .is_none_or(|(_, at)| self.worked > *at)
            && self.told.iter().filter(|(r, _)| *r == "look").count() < SAME_NUDGE
    }

    /// The look found the result in place: nothing more to check.
    pub fn seen(&mut self) {
        self.refuted = None;
        self.told.push(("audit", usize::MAX));
    }

    /// The look did not find it.
    pub fn refute(&mut self, missing: &str) -> Nudge {
        self.refuted = Some((missing.to_string(), self.worked));
        self.told.push(("look", self.worked));
        Nudge {
            note: format!(
                "[Проверка перед ответом] Независимый взгляд на экран не подтверждает «готово»: {missing}. Посмотри сам на свежий снимок. Действительно не сделано: сделай сейчас, другим способом, чем в прошлый раз. Уже сделано и просто не видно: второй раз не создавай, покажи это на экране или назови, где оно."
            ),
            audit: false,
        }
    }

    /// The model is about to finish with this reply to `request`. What to
    /// tell it when the work is not over yet.
    pub fn before_finishing(&mut self, request: &str, reply: &str) -> Option<Nudge> {
        if self.told.len() >= MAX_NUDGES || self.declined {
            return None;
        }
        let command = is_command(request);
        let asks = reply.trim_end().ends_with('?');
        let theirs = users_part(reply);
        let push = |reason, note: String| Some((reason, note, false));
        let unproved = self
            .refuted
            .as_ref()
            .filter(|(_, at)| self.worked == *at && !asks && !admits_failure(reply))
            .map(|(what, _)| what.clone());
        let (reason, note, audit) = if let Some(what) =
            unproved.filter(|_| self.told.iter().all(|(r, _)| *r != "honest"))
        {
            push("honest", format!(
                "После проверки ты ничего не сделал, а на экране по-прежнему не то: {what}. Не говори, что готово. Либо сделай, либо скажи одной честной фразой, что именно не вышло и что есть сейчас."
            ))
        } else if let Some(why) = self
            .open
            .as_ref()
            .filter(|_| !asks && self.may_tell("open"))
        {
            push("open", format!(
                "Последнее действие не подтверждено: {why}. Посмотри, что сейчас на экране, и доведи дело до конца другим способом. Если это невозможно, скажи одной фразой, что именно не вышло."
            ))
        } else if command && !theirs && self.may_tell("handover") && hands_it_over(reply) {
            push("handover", "Ты переложил работу на пользователя, а он просил сделать это тебя. Всё, что ты сейчас ему описал, сделай сам: нажми, перетащи, введи, соедини, вставь, открой, и доведи до результата. Пользователю остаются только капча, оплата и то, от чего он отказался.".into())
        } else if command && !theirs && self.may_tell("refusal") && refuses(reply) {
            let note = if self.acted {
                "Ты остановился, а просьба не выполнена. Одна неудача или «программа так не умеет» не повод бросать: нужного результата добиваются другим путём (другой инструмент программы, плагин, сочетание клавиш, `computer_do` с жестами мыши, другая программа). Выбери путь и сделай. Если правда невозможно, назови одной фразой, что именно пробовал и что помешало."
            } else {
                "Ты отказался, не попробовав. У тебя есть инструменты: экран, мышь и клавиатура (`computer_do`), файлы, буфер, браузер. Найди путь и сделай. Если после попытки правда не выходит, назови точную причину."
            };
            push("refusal", note.into())
        } else if command
            && self.acted
            && !self.beyond_opening
            && !asks
            && self.may_tell("opened")
            && wants_work(request)
        {
            let asked: String = without_notes(request).chars().take(300).collect();
            push("opened", format!(
                "Программа только открыта, а сама просьба «{asked}» не выполнена. Окно больше не трогай и в ответе ничего не обещай: сделай работу сейчас (`computer_do`)."
            ))
        } else if command
            && crate::voice::intent::verbs_in(without_notes(request)) > 0
            && self.may_tell("choice")
            && asks_to_choose(reply, asks, self.acted)
        {
            push("choice", "Пользователь просил сделать, а не выбирать. Возьми самый разумный вариант сам и сделай, выбор упомяни в ответе. Спрашивай, только если без ответа нельзя начать или ошибка необратима: тогда повтори свой вопрос.".into())
        } else if !self.acted && self.may_tell("promise") && only_promises(reply) {
            push(
                "promise",
                "Ты пообещал действие, но не вызвал ни одного инструмента. Выполни его сейчас."
                    .into(),
            )
        } else if command
            && self.acted
            && !asks
            && !theirs
            && is_long_task(request)
            && self.may_tell("audit")
        {
            let asked: String = without_notes(request).chars().take(600).collect();
            Some(("audit", format!(
                "Сверь по частям просьбу «{asked}» с тем, что подтверждено результатами инструментов. Всё сделано: ответь ровно `{}` и больше ничего. Уже подтверждённое не перепроверяй. Что-то не сделано или заменено советом либо заготовкой: ничего не объясняй, сделай это сейчас инструментами.",
                super::SILENT
            ), true))
        } else {
            None
        }?;
        self.told.push((reason, self.worked));
        Some(Nudge {
            note: format!("[Проверка перед ответом] {note}"),
            audit,
        })
    }

    /// The turn runs in circles. The first time: what has failed so far and a
    /// push to go another way. `None` the second time: wind up.
    pub fn recover(&mut self) -> Option<String> {
        if std::mem::replace(&mut self.recovered, true) {
            return None;
        }
        let seen = if self.failures.is_empty() {
            "одни и те же вызовы возвращают одно и то же".to_string()
        } else {
            self.failures.join("; ")
        };
        Some(format!(
            "[Смена подхода] Так не получается: {seen}. Эти вызовы не повторяй. Посмотри, что на экране на самом деле (`screen_read` или `ui_inspect`), и иди другим путём: сочетание клавиш, меню, поиск внутри программы, прямая ссылка или настройка вместо кнопки, `shell_run` для чтения. Это последняя попытка."
        ))
    }
}

/// The reply itself says that it did not work out.
fn admits_failure(reply: &str) -> bool {
    let text = plain(reply);
    [
        "не вышло",
        "не получил",
        "не удал",
        "не смог",
        "не сработал",
        "не сделан",
        "не сделал",
        "пока пуст",
        "остался пуст",
    ]
    .iter()
    .any(|w| text.contains(w))
}

fn plain(reply: &str) -> String {
    reply.trim().to_lowercase().replace('ё', "е")
}

/// The words of a text; what stands in «quotes» is somebody else's (a button,
/// a file, a message) and is left out.
fn own_words(text: &str) -> Vec<String> {
    let mut depth = 0;
    let own: String = plain(text)
        .chars()
        .map(|c| match c {
            '«' | '“' => {
                depth += 1;
                ' '
            }
            '»' | '”' => {
                depth = (depth - 1).max(0);
                ' '
            }
            _ if depth > 0 => ' ',
            c => c,
        })
        .collect();
    own.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The request without notes in front («[Пользователь перебил …] …»).
fn without_notes(request: &str) -> &str {
    let r = request.trim();
    if r.starts_with('[') {
        r.split_once("] ").map_or(r, |(_, rest)| rest.trim())
    } else {
        r
    }
}

const LEAD_INS: &[&str] = &[
    "ты",
    "джарвис",
    "а",
    "и",
    "ну",
    "слушай",
    "так",
    "окей",
    "пожалуйста",
    "короче",
    "смотри",
];

/// Work inside a program was asked for, not only the program itself.
fn wants_work(request: &str) -> bool {
    const WORK: &[&str] = &[
        "нарисуй",
        "нарисовать",
        "рисуй",
        "изобрази",
        "напиши",
        "написать",
        "впиши",
        "запиши",
        "введи",
        "набери",
        "напечатай",
        "вставь",
        "вставить",
        "создай",
        "создать",
        "добавь",
        "отправь",
        "отправить",
        "нажми",
        "заполни",
        "посчитай",
        "удали",
        "найди",
        "сохрани",
        "переименуй",
        "перекрась",
        "draw",
        "write",
        "type",
        "paste",
        "send",
        "create",
    ];
    own_words(without_notes(request))
        .iter()
        .any(|w| WORK.contains(&w.as_str()))
}

/// The user wants something done, not told: the first word decides.
pub fn is_command(request: &str) -> bool {
    const TELL: &[&str] = &[
        "че",
        "чо",
        "шо",
        "умеешь",
        "как",
        "что",
        "чего",
        "где",
        "почему",
        "зачем",
        "когда",
        "кто",
        "какой",
        "какая",
        "какие",
        "какое",
        "сколько",
        "куда",
        "откуда",
        "чем",
        "правда",
        "объясни",
        "расскажи",
        "подскажи",
        "скажи",
        "научи",
        "посоветуй",
        "придумай",
        "переведи",
        "опиши",
        "сравни",
        "назови",
        "перечисли",
        "предложи",
        "привет",
        "спасибо",
        "how",
        "what",
        "why",
        "where",
        "explain",
        "tell",
    ];
    own_words(without_notes(request))
        .iter()
        .find(|w| !LEAD_INS.contains(&w.as_str()))
        .is_some_and(|w| !TELL.contains(&w.as_str()))
}

/// Several things asked for at once, or one described at length: worth a
/// check that nothing was left out.
fn is_long_task(request: &str) -> bool {
    let request = without_notes(request);
    crate::voice::intent::verbs_in(request) >= 2 || request.split_whitespace().count() >= 14
}

/// A payment, a captcha, a password: that part is the user's.
fn users_part(reply: &str) -> bool {
    let text = plain(reply);
    ["капч", "оплат", "картой", "captcha", "парол", "код из "]
        .iter()
        .any(|w| text.contains(w))
}

/// What a person is told to do with their hands.
const HANDS: &[&str] = &[
    "нажми",
    "нажмите",
    "кликни",
    "кликните",
    "потяни",
    "потяните",
    "перетащи",
    "перетащите",
    "выбери",
    "выберите",
    "выдели",
    "выделите",
    "введи",
    "введите",
    "вставь",
    "вставьте",
    "открой",
    "откройте",
    "зайди",
    "зайдите",
    "перейди",
    "перейдите",
    "скопируй",
    "скопируйте",
    "запусти",
    "запустите",
    "установи",
    "установите",
    "скачай",
    "скачайте",
    "включи",
    "включите",
    "соедини",
    "соедините",
    "добавь",
    "добавьте",
    "создай",
    "создайте",
    "настрой",
    "настройте",
    "сделай",
    "сделайте",
    "отправь",
    "отправьте",
    "сохрани",
    "сохраните",
];

fn is_infinitive(w: &str) -> bool {
    // «Пять», «часть», «память» end the same way and are no verbs.
    const NOUNS: &[&str] = &[
        "пять",
        "шесть",
        "девять",
        "десять",
        "двадцать",
        "тридцать",
        "есть",
        "опять",
        "часть",
        "сеть",
        "путь",
        "память",
        "область",
        "новость",
        "почти",
        "сети",
        "части",
        "пути",
        "десяти",
        "пяти",
        "шести",
        "девяти",
        "двадцати",
        "тридцати",
        "гости",
        "новости",
    ];
    !NOUNS.contains(&w)
        && w.chars().count() > 3
        && (w.ends_with("ть") || w.ends_with("ться") || w.ends_with("ти"))
}

/// «Нажми Win+V и вставь сам», «осталось соединить их», «теперь можно
/// соединять их по кругу»: the user asked for the thing itself.
fn hands_it_over(reply: &str) -> bool {
    let w = own_words(reply);
    let near = |i: usize, n: usize| w[i + 1..].iter().take(n);
    // A long text may well contain instructions of its own (a letter, a post).
    let short = reply.chars().count() <= 700;
    w.iter().enumerate().any(|(i, x)| match x.as_str() {
        "вручную" | "самостоятельно" | "самому" => true,
        "осталось" | "остается" | "останется" => {
            near(i, 6).any(|x| is_infinitive(x) || x == "только")
        }
        "теперь" | "дальше" | "затем" | "потом" => {
            near(i, 3)
                .any(|x| matches!(x.as_str(), "нужно" | "надо" | "можно" | "можешь" | "можете"))
                && near(i, 7).any(|x| is_infinitive(x))
        }
        "тебе" | "вам" => near(i, 2).any(|x| {
            matches!(
                x.as_str(),
                "нужно" | "надо" | "придется" | "остается" | "останется"
            )
        }),
        "придется" => near(i, 2).any(|x| matches!(x.as_str(), "тебе" | "вам")),
        x => short && HANDS.contains(&x),
    })
}

/// «Я не могу этого сделать», «программа так не умеет», «вслепую не стану».
fn refuses(reply: &str) -> bool {
    const NO: &[&str] = &[
        "не могу",
        "не умею",
        "не умеет",
        "не получится",
        "не стану",
        "не буду",
        "не поддерживает",
        "нет доступа",
        "нет возможности",
        "нет инструмент",
        "нет такого инструмента",
        "невозможно",
        "вслепую",
        "не вижу экран",
        "не вижу твой экран",
        "не имею доступа",
        "i can't",
        "i cannot",
        "i don't have",
    ];
    let text = own_words(reply).join(" ");
    NO.iter().any(|p| text.contains(&p.replace('\'', " ")))
}

/// «Как удобнее?», «могу сделать так или так»: a choice handed to the user.
/// Before anything was tried any question counts; afterwards only an offer.
fn asks_to_choose(reply: &str, asks: bool, acted: bool) -> bool {
    let w = own_words(reply);
    let offers = w.iter().any(|x| {
        matches!(
            x.as_str(),
            "хочешь" | "хотите" | "могу" | "удобнее" | "вариант" | "варианта" | "вариантов"
        )
    });
    if acted {
        asks && offers
    } else {
        asks || offers
    }
}

/// «Сейчас открою» with nothing done.
fn only_promises(reply: &str) -> bool {
    const SOON: &[&str] = &[
        "сейчас",
        "секунду",
        "минутку",
        "открываю",
        "запускаю",
        "включаю",
        "выключаю",
        "ищу",
        "смотрю",
        "проверяю",
        "нажимаю",
        "делаю",
        "приступаю",
        "начинаю",
    ];
    const WILL: &[&str] = &[
        "сделаю",
        "открою",
        "запущу",
        "включу",
        "выключу",
        "найду",
        "посмотрю",
        "проверю",
        "нажму",
        "напишу",
        "отправлю",
        "создам",
        "поставлю",
    ];
    const ENGLISH: &[&str] = &["i'll ", "i will ", "let me ", "one moment", "on it"];
    let text = reply.trim().to_lowercase();
    // A long reply is an answer, whatever its first word is.
    if text.is_empty() || text.chars().count() > 160 {
        return false;
    }
    // «Если хочешь, открою» offers and waits.
    if ["если", "хочешь", "хотите", "скажи", "могу"]
        .iter()
        .any(|w| text.contains(w))
    {
        return false;
    }
    let first = text
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .unwrap_or("");
    let will = text
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| WILL.contains(&w));
    (SOON.contains(&first) && (will || first != "сейчас"))
        || WILL.contains(&first)
        || ENGLISH.iter().any(|p| text.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ok(data: Value) -> AppResult<ToolOutput> {
        Ok(ToolOutput::ok("нажал", data))
    }

    #[test]
    fn an_unconfirmed_action_gets_one_more_look() {
        let mut p = Progress::default();
        p.note("input_click", &ok(json!({ "screenChanged": false })));
        assert!(p
            .before_finishing("сделай", "Готово.")
            .unwrap()
            .note
            .contains("нажал"));
        // Once is enough.
        assert!(p.before_finishing("сделай", "Готово.").is_none());
        // Another reason still counts, the same one again doesn't.
        assert!(p.before_finishing("сделай", "Вставь сам: Win+V.").is_some());
        assert!(p
            .before_finishing("сделай", "Просто нажми Enter.")
            .is_none());
    }

    /// Live 2026-12-30: «последние три скрина отправь в избранное» ended with
    /// a saved skill and the advice to press Win+V.
    #[test]
    fn work_is_not_handed_back_to_the_user() {
        let mut p = Progress::default();
        p.note("skill_save", &ok(json!({})));
        p.note("learn", &ok(json!({})));
        assert!(!p.acted, "a saved skill is not the work");
        for text in [
            "Нажми Win+V и выбери три последних снимка.",
            "Чат открыт, тебе остаётся вставить скрины.",
            "Не могу это сделать, у меня нет доступа к Figma.",
            "Я не умею создавать проекты.",
            "Фреймы готовы, осталось соединить их в режиме прототипа.",
            "Теперь их можно соединять по кругу прямо в панели справа.",
            "Соединять стрелки вслепую я сейчас не стану, это ненадёжно.",
            "Анимацию при вставке программа не поддерживает.",
            "Просто потяни кружок от первого фрейма ко второму.",
            "Есть два пути: плагин или прототип. Как удобнее?",
            "Могу открыть живую версию в браузере.",
        ] {
            assert!(
                Progress::default()
                    .before_finishing("сделай", text)
                    .is_some(),
                "{text}"
            );
        }
        for text in [
            "Отправил три скрина в избранное.",
            "Осталась капча: нажми её сам, дальше продолжу.",
            "Оплату подтверди сам.",
            "Открытых окон сейчас два.",
            "До конца загрузки осталось пять минут.",
            "Нажал кнопку «Создай проект», он открыт.",
            "Теперь играет Мияги.",
        ] {
            assert!(
                Progress::default()
                    .before_finishing("сделай", text)
                    .is_none(),
                "{text}"
            );
        }
        assert!(Progress::default()
            .before_finishing("Как сделать скриншот?", "Нажми Win+Shift+S.")
            .is_none());
        let mut p = Progress::default();
        p.note("app_launch", &ok(json!({})));
        let gave_up = "Не могу войти: сервис не отвечает.";
        assert!(p.before_finishing("сделай", gave_up).is_some());
        assert!(
            p.before_finishing("сделай", gave_up).is_none(),
            "pushed once, nothing new was done: that is the answer"
        );
    }

    #[test]
    fn a_push_may_come_again_after_new_work() {
        let mut p = Progress::default();
        for _ in 0..SAME_NUDGE {
            p.note("computer_do", &ok(json!({ "finished": true })));
            assert!(p
                .before_finishing("сделай", "Осталось соединить их.")
                .is_some());
            assert!(p
                .before_finishing("сделай", "Осталось соединить их.")
                .is_none());
        }
        p.note("computer_do", &ok(json!({ "finished": true })));
        assert!(p
            .before_finishing("сделай", "Осталось соединить их.")
            .is_none());
    }

    #[test]
    fn a_long_request_is_checked_once_before_the_answer() {
        let long = "Создай три фрейма, соедини их и запусти показ.";
        let mut p = Progress::default();
        p.note("computer_do", &ok(json!({ "finished": true })));
        let n = p.before_finishing(long, "Готово, показ идёт.").unwrap();
        assert!(n.audit && n.note.contains(crate::agent::SILENT));
        assert!(p.before_finishing(long, "Готово, показ идёт.").is_none());
        // One small thing needs no check.
        let mut p = Progress::default();
        p.note("app_launch", &ok(json!({})));
        assert!(p.before_finishing("открой ютуб", "Открыл.").is_none());
        // Neither does an answer.
        let mut p = Progress::default();
        p.note("web_search", &ok(json!({})));
        assert!(p
            .before_finishing("Расскажи, что нового, и найди источники", "Новостей три.")
            .is_none());
    }

    /// Live 2026-12-30: an empty canvas was reported as a finished site, twice.
    #[test]
    fn a_claim_about_the_screen_is_looked_at() {
        let ask = "создай макет простого сайта в фигме";
        let claim = "Готово: шапка, карточки и подвал на месте.";
        let mut p = Progress::default();
        assert!(!p.wants_look(ask, claim), "nothing was done by hand");
        p.note("input_sequence", &ok(json!({ "screenChanged": true })));
        assert!(p.wants_look(ask, claim));
        assert!(!p.wants_look(ask, "Не вышло: холст остался пустым."));
        assert!(!p.wants_look("что на экране?", "Пустой холст."));
        let n = p.refute("холст пуст");
        assert!(!n.audit && n.note.contains("холст пуст"));
        // Said again with nothing done: once more, then the turn may end.
        assert!(!p.wants_look(ask, claim));
        let n = p.before_finishing(ask, claim).unwrap();
        assert!(n.note.contains("Не говори, что готово"));
        assert!(p.before_finishing(ask, claim).is_none());
        // New work is looked at again; found in place, it is not audited.
        p.note(
            "computer_do",
            &ok(json!({ "steps": ["1. paste → вставлено"] })),
        );
        assert!(p.wants_look(ask, claim));
        p.seen();
        assert!(p
            .before_finishing("создай макет, назови его и покажи", claim)
            .is_none());
        // A named button that answered needs no second look.
        let mut p = Progress::default();
        p.note(
            "computer_do",
            &ok(json!({ "steps": ["1. press \"ОК\" → button «ОК»"] })),
        );
        assert!(!p.wants_look("нажми ок", "Нажал."));
    }

    #[test]
    fn what_is_a_command() {
        for t in [
            "Джарвис, создай фрейм.",
            "[Пользователь перебил выполнение просьбы «как дела»] сделай ты сам",
            "мне нужно открыть отчёт",
        ] {
            assert!(is_command(t), "{t}");
        }
        for t in [
            "Как сделать скриншот?",
            "Джарвис, расскажи анекдот",
            "ну что там",
        ] {
            assert!(!is_command(t), "{t}");
        }
    }

    /// «Чё ты умеешь?» was answered, and the answer ended with a question: the
    /// push about choices made the model talk about choices (2027-01-01).
    #[test]
    fn a_talk_is_not_pushed_to_work() {
        for ask in [
            "Чё ты умеешь?",
            "Ты умеешь рисовать?",
            "Он только проснулся после нового года.",
        ] {
            assert!(
                Progress::default()
                    .before_finishing(ask, "Музыка, окна, файлы. Могу и поболтать. Что включить?")
                    .is_none(),
                "{ask}"
            );
        }
        assert!(Progress::default()
            .before_finishing("Открой фигму", "Какой вариант удобнее?")
            .is_some());
    }

    /// Figma was opened and maximised nine times, the house never drawn.
    #[test]
    fn an_open_program_is_not_the_work() {
        let mut p = Progress::default();
        let ask = "Открой фигму и нарисуй домик.";
        p.note("app_launch", &ok(json!({ "verified": true })));
        p.note("window_action", &ok(json!({ "verified": true })));
        let n = p
            .before_finishing(ask, "Открыл, домик готов к работе!")
            .unwrap();
        assert!(!n.audit && n.note.contains("только открыта"));
        p.note("computer_do", &ok(json!({ "finished": true })));
        assert!(p
            .before_finishing(ask, "Дом в Фигме.")
            .is_none_or(|n| n.audit));

        let mut p = Progress::default();
        p.note("app_launch", &ok(json!({ "verified": true })));
        assert!(p.before_finishing("Открой фигму", "Открыл.").is_none());
    }

    #[test]
    fn a_stopped_script_is_not_a_finished_one() {
        let mut p = Progress::default();
        p.note("computer_do", &ok(json!({ "stoppedAt": 2 })));
        assert!(p.before_finishing("сделай", "Сделал.").is_some());
        let mut p = Progress::default();
        p.note("computer_do", &ok(json!({ "stoppedAt": 2 })));
        p.note("computer_do", &ok(json!({ "finished": true })));
        assert!(p.before_finishing("сделай", "Сделал.").is_none());
    }

    #[test]
    fn a_refusal_or_a_question_ends_the_turn() {
        let mut p = Progress::default();
        p.note("shell_run", &Err(AppError::invalid("нет")));
        p.note(
            "shell_run",
            &Ok(ToolOutput::fail("нет", json!({ "declined": true }))),
        );
        assert!(p.before_finishing("сделай", "Хорошо, не буду.").is_none());
        let mut p = Progress::default();
        p.note("input_click", &ok(json!({ "screenChanged": false })));
        assert!(p
            .before_finishing("открой файл", "Какой из двух файлов открыть?")
            .is_none());
    }

    #[test]
    fn a_failed_lookup_is_reported_not_retried() {
        let mut p = Progress::default();
        p.note(
            "files_search",
            &Ok(ToolOutput::fail("не найдено", json!({}))),
        );
        assert!(p.before_finishing("сделай", "Такого файла нет.").is_none());
    }

    #[test]
    fn promises_without_a_call_are_noticed() {
        for text in [
            "Сейчас открою.",
            "Открываю блокнот",
            "Секунду, найду.",
            "I'll open it",
        ] {
            assert!(
                Progress::default()
                    .before_finishing("сделай", text)
                    .is_some(),
                "{text}"
            );
        }
        for text in [
            "Сейчас 14:20.",
            "Сейчас идёт дождь.",
            "Привет! Чем займёмся?",
            "Проверю и напишу, если скажешь адрес.",
        ] {
            assert!(
                Progress::default()
                    .before_finishing("как дела", text)
                    .is_none(),
                "{text}"
            );
        }
    }

    #[test]
    fn going_in_circles_gets_one_more_try() {
        let mut p = Progress::default();
        p.note("ui_act", &Err(AppError::not_found("нет кнопки")));
        assert!(p.recover().unwrap().contains("нет кнопки"));
        assert!(p.recover().is_none());
    }
}
