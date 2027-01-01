//! Conservative local commands: match the whole utterance or use the model.
use crate::ai::types::ToolCall;
use chrono::{Duration as ChronoDuration, Local};
use serde_json::{json, Value};

fn short_title(value: &Value) -> Option<String> {
    let title = value.get("title").and_then(Value::as_str)?.trim();
    if title.is_empty() {
        return None;
    }
    let short: String = if title.chars().count() > 42 {
        format!("{}…", title.chars().take(41).collect::<String>())
    } else {
        title.to_string()
    };
    Some(short)
}

fn list_answer(items: Vec<String>, empty: &str, prefix: &str) -> String {
    if items.is_empty() {
        return empty.into();
    }
    let shown = items.len().min(5);
    let more = items.len().saturating_sub(shown);
    let mut out = format!(
        "{prefix}: {}",
        items.into_iter().take(shown).collect::<Vec<_>>().join(", ")
    );
    if more > 0 {
        out.push_str(&format!(" и ещё {more}"));
    }
    format!("{out}.")
}

fn windows_answer(data: &Value, summary: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let items: Vec<String> = data
        .get("windows")
        .and_then(Value::as_array)
        .map(|windows| {
            windows
                .iter()
                .filter_map(short_title)
                .filter(|title| seen.insert(title.clone()))
                .collect()
        })
        .unwrap_or_default();
    list_answer(items, summary, "Открыты")
}

fn reminders_answer(data: &Value, summary: &str, timer_status: bool) -> String {
    let items: Vec<String> = data
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("fired").and_then(Value::as_bool) != Some(true))
                .map(|item| {
                    let text = item
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let kind = item.get("kind").and_then(Value::as_str).unwrap_or("");
                    let name = if text.is_empty() {
                        if kind == "timer" {
                            "таймер".to_string()
                        } else {
                            "действие".to_string()
                        }
                    } else if text.chars().count() > 34 {
                        format!("{}…", text.chars().take(33).collect::<String>())
                    } else {
                        text.to_string()
                    };
                    let due = item.get("due").and_then(Value::as_str).unwrap_or("").trim();
                    if due.is_empty() {
                        name
                    } else {
                        format!("{name} в {due}")
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let count = items.len();
    let listed = list_answer(items, summary, "Напоминания");
    if summary.starts_with("До конца таймера") {
        // A countdown question wants the direct summary first. A request for
        // the whole list uses the same tool, but must still show when the
        // timer/reminder fires instead of collapsing to the countdown alone.
        let direct = summary
            .split_once(". ")
            .map(|(first, _)| format!("{first}."))
            .unwrap_or_else(|| summary.to_string());
        if timer_status && count <= 1 {
            return direct;
        }
        return format!("{direct} {listed}");
    }
    listed
}

fn browser_tabs_answer(data: &Value, summary: &str) -> String {
    let windows = data
        .get("windows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut active = Vec::new();
    let mut rest = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for window in windows {
        for tab in window
            .get("tabs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let Some(title) = short_title(&tab).map(|t| format!("«{t}»")) else {
                continue;
            };
            if !seen.insert(title.clone()) {
                continue;
            }
            if tab.get("selected").and_then(Value::as_bool) == Some(true) {
                active.push(title);
            } else {
                rest.push(title);
            }
        }
    }
    let items = active.into_iter().chain(rest).collect::<Vec<_>>();
    list_answer(items, summary, "Вкладки")
}

fn clipboard_answer(data: &Value, summary: &str) -> String {
    if let Some(text) = data
        .get("untrusted_text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let count = flat.chars().count();
        if count <= 180 {
            return format!("В буфере: {flat}");
        }
        let start: String = flat.chars().take(160).collect();
        return format!("В буфере текст на {count} символов. Начало: {start}…");
    }
    let files: Vec<String> = data
        .get("files")
        .and_then(Value::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(Value::as_str)
                .map(|path| path.rsplit(['/', '\\']).next().unwrap_or(path).to_string())
                .collect()
        })
        .unwrap_or_default();
    list_answer(files, summary, "В буфере файлы")
}

pub fn answer(tool: &str, args: &str, summary: &str, data: &Value) -> String {
    if tool == "reminder_cancel" {
        return "Таймер отменён".into();
    }
    if tool == "system_volume" {
        if data.get("muted").and_then(Value::as_bool) == Some(true) {
            return "Звук выключен".into();
        }
        if let Some(volume) = data.get("volume").and_then(Value::as_u64) {
            return format!("Громкость {volume}%");
        }
    }
    if tool == "media_control" {
        let action = serde_json::from_str::<Value>(args)
            .ok()
            .and_then(|a| a.get("action").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default();
        return media_answer(&action, data);
    }
    if tool == "windows_list" {
        return windows_answer(data, summary);
    }
    if tool == "reminders_list" {
        let timer_status = serde_json::from_str::<Value>(args)
            .ok()
            .and_then(|a| a.get("kind").and_then(Value::as_str).map(str::to_string))
            .as_deref()
            == Some("timer");
        return reminders_answer(data, summary, timer_status);
    }
    if tool == "browser_tabs" {
        return browser_tabs_answer(data, summary);
    }
    if tool == "clipboard_read" {
        return clipboard_answer(data, summary);
    }
    summary.into()
}

/// «Играет «Self Aware» — Moonshine»: what the player does now, said the way
/// a person would. The tool's own summary is written for the model.
fn media_answer(action: &str, data: &Value) -> String {
    let state = data.get("state").unwrap_or(data);
    let text = |k: &str| {
        state
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let (title, artist) = (text("title"), text("artist"));
    let title: String = if title.chars().count() > 70 {
        format!("{}…", title.chars().take(70).collect::<String>())
    } else {
        title
    };
    let track = match (title.is_empty(), artist.is_empty()) {
        (true, _) => None,
        (false, true) => Some(format!("«{title}»")),
        (false, false) => Some(format!("«{title}» — {artist}")),
    };
    let available = state
        .get("available")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    match (action, track) {
        ("pause" | "stop", _) => "Пауза.".into(),
        ("status", _) if !available => "Сейчас ничего не играет.".into(),
        ("status", Some(t)) if text("status") == "paused" => format!("На паузе {t}."),
        ("play" | "play_pause" | "status", Some(t)) => format!("Играет {t}."),
        ("play" | "play_pause" | "status", None) => "Играет.".into(),
        ("next" | "previous", Some(t)) => format!("{t}."),
        ("next", None) => "Следующий трек.".into(),
        ("previous", None) => "Предыдущий трек.".into(),
        _ => "Готово.".into(),
    }
}

/// A media command that did not go through, in one short sentence. The model
/// has nothing to add: it would only open a music site nobody asked for.
pub fn media_failure(data: &Value) -> String {
    let available = data
        .get("state")
        .and_then(|s| s.get("available"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if available {
        "Плеер не отреагировал.".into()
    } else {
        "Плеер не открыт — запусти музыку в своём плеере.".into()
    }
}

/// What a whole utterance asks for when no model is needed.
pub enum Fast {
    Call(ToolCall),
    /// Instant zero-token local answer (e.g. current time/date).
    Reply(String),
    /// Small talk («спасибо», «привет»): the face reacts at once with this
    /// emote, the model answers in character (a phrasebook sounded canned).
    SmallTalk(&'static str),
}

/// How the recogniser hears the name (seen live: «Жервис», «Дарвис»).
const NAMES: &[&str] = &[
    "джарвис",
    "джарвиз",
    "джарвес",
    "джервис",
    "жарвис",
    "жервис",
    "дарвис",
    "джарес",
    "джарис",
    "джар",
    "jarvis",
    "javis",
];

/// The utterance without greetings, the name (said once or twice, at
/// either end) and «пожалуйста» anywhere: «Джарвис. Жервис. Открой,
/// пожалуйста, телеграм» → «открой телеграм».
fn bare(text: &str) -> String {
    let lower = text.trim().to_lowercase().replace('ё', "е");
    let mut s: String = lower.trim_end_matches(['.', '!', '?']).trim().to_string();
    for _ in 0..4 {
        let before = s.clone();
        if let Some(rest) = ["эй, ", "эй ", "слушай, ", "слушай ", "а ", "ну "]
            .iter()
            .find_map(|lead| s.strip_prefix(lead))
        {
            s = rest.trim().to_string();
        }
        // The same ear for the name as the voice wake-up (`voice::wake`).
        let first = s
            .split([',', ' ', '.', ':', '!'])
            .next()
            .unwrap_or("")
            .to_string();
        let last = s.rsplit([',', ' ']).next().unwrap_or("").to_string();
        if !first.is_empty()
            && (NAMES.contains(&first.as_str()) || crate::voice::wake::is_name(&first))
        {
            s = s[first.len()..]
                .trim_start_matches([',', ' ', '.', ':', '!'])
                .trim()
                .to_string();
        } else if !last.is_empty()
            && last.len() < s.len()
            && (NAMES.contains(&last.as_str()) || crate::voice::wake::is_name(&last))
        {
            s = s[..s.len() - last.len()]
                .trim_end_matches([',', ' '])
                .trim()
                .to_string();
        }
        if s == before {
            break;
        }
    }
    let s = s
        .replace(", пожалуйста,", "")
        .replace(", пожалуйста", "")
        .replace("пожалуйста, ", "")
        .replace(" пожалуйста", "");
    let s = s
        .trim()
        .trim_end_matches(['.', '!', ','])
        .trim()
        .to_string();
    // «Дальше дальше», «играй, играй, играй»: one word said again because the
    // first one seemed unheard (live 2026-11-21/23) is that word once.
    let words: Vec<&str> = s
        .split([' ', ',', '.', '!'])
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() > 1 && words.iter().all(|w| *w == words[0]) {
        return words[0].to_string();
    }
    s
}

/// Thanks, praise and greetings (the whole utterance only), as the face
/// that goes with them (see `store/emote.ts`).
fn small_talk(s: &str) -> Option<&'static str> {
    let s = s
        .trim_end_matches(" брат")
        .trim_end_matches(" бро")
        .trim_end_matches([' ', ',']);
    let collapsed = s
        .split([',', '.'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let s = collapsed.as_str();
    Some(match s {
        "спасибо"
        | "спасибо большое"
        | "большое спасибо"
        | "благодарю"
        | "от души"
        | "спс"
        | "пасиб"
        | "спасибо тебе"
        | "спасибо ты молодец"
        | "спасибо молодец"
        | "большое спасибо ты молодец"
        | "ты молодец спасибо" => "wink",
        "отлично"
        | "супер"
        | "круто"
        | "класс"
        | "молодец"
        | "красава"
        | "умница"
        | "ты молодец"
        | "отлично сработано" => "heart",
        "привет"
        | "здравствуй"
        | "здравствуйте"
        | "доброе утро"
        | "добрый день"
        | "добрый вечер" => "laugh",
        "привет как дела"
        | "привет как ты"
        | "здравствуй как дела"
        | "здравствуйте как дела"
        | "как дела"
        | "как ты"
        | "как жизнь"
        | "как сам" => "laugh",
        "ты тут" | "ты здесь" | "ты меня слышишь" | "слышишь меня" => {
            "surprised"
        }
        _ => return None,
    })
}

/// Instant spoken answer for exact small talk in the compact offline mode.
/// It is deliberately plain: personality and longer conversation still belong
/// to the model, but a greeting should not wait for a local completion or
/// risk a spurious memory/tool call.
pub fn small_talk_answer(text: &str, emote: &str) -> String {
    let s = bare(text)
        .split([',', '.'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if s.contains("как дела")
        || s.contains("как ты")
        || s.contains("как жизнь")
        || s.contains("как сам")
    {
        return "У меня всё хорошо, я на месте.".into();
    }
    match emote {
        "wink" if s.contains("молодец") => "Приятно слышать.".into(),
        "wink" => "Всегда пожалуйста.".into(),
        "heart" => "Приятно слышать.".into(),
        "surprised" => "Да, я здесь.".into(),
        _ if s.starts_with("доброе утро") => "Доброе утро. Я на месте.".into(),
        _ if s.starts_with("добрый день") => "Добрый день. Я на месте.".into(),
        _ if s.starts_with("добрый вечер") => "Добрый вечер. Я на месте.".into(),
        _ => "Привет. Я здесь и слушаю.".into(),
    }
}

/// Sites said by name: opened directly instead of looking for an app.
fn site(s: &str) -> Option<&'static str> {
    Some(match s {
        "ютуб" | "ютюб" | "youtube" | "ютубчик" => "https://www.youtube.com",
        "яндекс музыку" | "яндекс музыка" | "яндекс.музыку" | "музыку яндекс" => {
            "https://music.yandex.ru"
        }
        "вк" | "вконтакте" | "в контакте" | "вэка" => "https://vk.com",
        "гугл" | "google" => "https://www.google.com",
        "яндекс" => "https://ya.ru",
        "кинопоиск" => "https://www.kinopoisk.ru",
        "гитхаб" | "github" | "гит хаб" => "https://github.com",
        "чат гпт" | "чатгпт" | "chatgpt" | "chat gpt" => "https://chatgpt.com",
        "переводчик" | "гугл переводчик" => "https://translate.google.com",
        "карты" | "яндекс карты" => "https://yandex.ru/maps",
        "авито" => "https://www.avito.ru",
        "озон" => "https://www.ozon.ru",
        "вайлдберриз" | "вайлдбериз" | "wildberries" => {
            "https://www.wildberries.ru"
        }
        _ => return None,
    })
}

/// Windows Settings pages.
fn settings_page(s: &str) -> Option<&'static str> {
    let page = s
        .strip_prefix("настройки ")
        .or_else(|| s.strip_prefix("параметры "))?;
    Some(match page {
        "звука" | "звук" => "ms-settings:sound",
        "экрана" | "дисплея" | "монитора" => "ms-settings:display",
        "блютуз" | "bluetooth" | "блютуза" => "ms-settings:bluetooth",
        "сети" | "интернета" | "вайфай" | "wi-fi" | "вай фай" => {
            "ms-settings:network"
        }
        "приложений" => "ms-settings:appsfeatures",
        "питания" | "батареи" => "ms-settings:powersleep",
        "обновлений" | "обновления" => "ms-settings:windowsupdate",
        "мыши" => "ms-settings:mousetouchpad",
        "клавиатуры" | "языка" => "ms-settings:keyboard",
        _ => return None,
    })
}

pub fn command(text: &str) -> Option<Fast> {
    command_with(text, crate::platform::media::has_player())
}

/// `has_player`: a player is open, so a bare «дальше» or «назад» is about it.
fn command_with(text: &str, has_player: bool) -> Option<Fast> {
    let question = text.trim().ends_with('?');
    let owned = bare(text);
    let s = owned.as_str();
    if !question {
        let recording = crate::recipes::live::recording();
        let shown = crate::recipes::names();
        if let Some((name, args)) = crate::recipes::phrases::command(s, text, recording, &shown) {
            return Some(Fast::Call(call(name, args)));
        }
    }
    if let Some(reply) = local_time_or_date(s, chrono::Local::now().naive_local()) {
        return Some(Fast::Reply(reply));
    }
    if let Some(reply) = quick_math(s) {
        return Some(Fast::Reply(reply));
    }
    if let Some(emote) = small_talk(s) {
        return Some(Fast::SmallTalk(emote));
    }
    if let Some(action) = media(s, has_player).filter(|_| !question) {
        return Some(Fast::Call(call(
            "media_control",
            json!({ "action": action }),
        )));
    }
    if media_status(s) {
        return Some(Fast::Call(call(
            "media_control",
            json!({ "action": "status" }),
        )));
    }
    let recent = super::desktop::Recent {
        scrolled: crate::tools::quick::recent_scroll(),
        numbers: crate::tools::quick::numbers_shown(),
    };
    if let Some((name, args)) = super::desktop::command(s, text, question, recent) {
        return Some(Fast::Call(call(name, args)));
    }
    tool_command(s, question, text).map(Fast::Call)
}

fn local_time_or_date(s: &str, now: chrono::NaiveDateTime) -> Option<String> {
    use chrono::{Datelike, Timelike};
    match s {
        "сколько времени"
        | "который час"
        | "сколько сейчас времени"
        | "текущее время"
        | "сколько время"
        | "время" => Some(format!("Сейчас {:02}:{:02}.", now.hour(), now.minute())),
        "какое сегодня число"
        | "какая сегодня дата"
        | "какой сегодня день"
        | "какой сегодня день недели"
        | "какой день недели"
        | "сегодняшняя дата" => {
            const DAYS: [&str; 7] = [
                "понедельник",
                "вторник",
                "среда",
                "четверг",
                "пятница",
                "суббота",
                "воскресенье",
            ];
            const MONTHS: [&str; 12] = [
                "января",
                "февраля",
                "марта",
                "апреля",
                "мая",
                "июня",
                "июля",
                "августа",
                "сентября",
                "октября",
                "ноября",
                "декабря",
            ];
            let wd = DAYS[now.weekday().num_days_from_monday() as usize];
            let m = MONTHS[now.month0() as usize];
            Some(format!("Сегодня {wd}, {} {m}.", now.day()))
        }
        _ => None,
    }
}

/// Zero-token deterministic arithmetic for simple two-operand expressions
/// («сколько будет 15 * 24», «15 процентов от 2400», «128 + 256»).
fn quick_math(s: &str) -> Option<String> {
    let mut expr = s.trim().trim_end_matches(['?', '.', '!']).trim();
    for prefix in ["сколько будет ", "посчитай ", "вычисли ", "сколько "]
    {
        if let Some(rest) = expr.strip_prefix(prefix) {
            expr = rest.trim();
            break;
        }
    }
    // Percentage: "15 процентов от 2400" / "15% от 2400"
    if let Some((left, right)) = expr.split_once(" от ") {
        let p_str = ["процентов", "процента", "процент", "%"]
            .iter()
            .find_map(|suffix| left.trim().strip_suffix(suffix))?
            .trim()
            .replace(',', ".");
        let n_str = right.trim().replace(',', ".");
        if let Some(result) = decimal_result(&p_str, &n_str, '%') {
            return Some(result);
        }
        if let (Ok(p), Ok(n)) = (p_str.parse::<f64>(), n_str.parse::<f64>()) {
            let product = p * n;
            let result = if product.is_infinite() {
                p / 100.0 * n
            } else {
                product / 100.0
            };
            if result.is_finite() {
                return Some(format_num(result));
            }
        }
    }
    // Binary op: +, -, *, /, x, ×, ÷, or Russian words
    let normalized = expr
        .replace(" умножить на ", " * ")
        .replace(" помножить на ", " * ")
        .replace(" разделить на ", " / ")
        .replace(" поделить на ", " / ")
        .replace(" плюс ", " + ")
        .replace(" минус ", " - ")
        .replace('×', "*")
        .replace('÷', "/");
    for (op, sym) in [('+', "+"), ('-', "-"), ('*', "*"), ('/', "/")] {
        let parts: Vec<&str> = normalized.split(sym).collect();
        if parts.len() == 2 {
            // «семнадцать умножить на шесть»: speech comes in words.
            let digits = |p: &str| match small_number(p) {
                Some(n) => n.to_string(),
                None => p.trim().replace(',', "."),
            };
            let (a_str, b_str) = (digits(parts[0]), digits(parts[1]));
            if let Some(result) = decimal_result(&a_str, &b_str, op) {
                return Some(result);
            }
            if let (Ok(a), Ok(b)) = (a_str.parse::<f64>(), b_str.parse::<f64>()) {
                if !a.is_finite() || !b.is_finite() {
                    return None;
                }
                let res = match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' if b.abs() > f64::EPSILON => a / b,
                    _ => return None,
                };
                if res.is_finite() {
                    return Some(format_num(res));
                }
            }
        }
    }
    None
}

struct Decimal {
    units: i128,
    scale: u32,
}

impl Decimal {
    fn parse(text: &str) -> Option<Self> {
        let (mantissa, exponent) = match text.split_once(['e', 'E']) {
            Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
            None => (text, 0),
        };
        let unsigned = mantissa.strip_prefix(['-', '+']).unwrap_or(mantissa);
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if unsigned == "."
            || unsigned.is_empty()
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let fraction = fraction.trim_end_matches('0');
        let sign = if mantissa.starts_with('-') { "-" } else { "" };
        let mut units: i128 = format!("{sign}0{whole}{fraction}").parse().ok()?;
        if units == 0 {
            return Some(Self { units, scale: 0 });
        }
        let scale = i32::try_from(fraction.len()).ok()?.checked_sub(exponent)?;
        if scale < 0 {
            units = units.checked_mul(10_i128.checked_pow(scale.unsigned_abs())?)?;
        } else if scale > 324 {
            return None;
        }
        Some(Self {
            units,
            scale: scale.max(0) as u32,
        })
    }

    fn at_scale(&self, scale: u32) -> Option<i128> {
        if self.units == 0 {
            return Some(0);
        }
        self.units
            .checked_mul(10_i128.checked_pow(scale - self.scale)?)
    }
}

fn decimal_result(left: &str, right: &str, op: char) -> Option<String> {
    let (a, b) = (Decimal::parse(left)?, Decimal::parse(right)?);
    if op == '/' {
        return terminating_quotient(a, b);
    }
    let (units, scale) = match op {
        '+' | '-' => {
            let scale = a.scale.max(b.scale);
            let (a, b) = (a.at_scale(scale)?, b.at_scale(scale)?);
            let units = if op == '+' {
                a.checked_add(b)?
            } else {
                a.checked_sub(b)?
            };
            (units, scale)
        }
        '*' | '%' => (
            a.units.checked_mul(b.units)?,
            a.scale + b.scale + if op == '%' { 2 } else { 0 },
        ),
        _ => return None,
    };
    if units == 0 {
        return Some("0".into());
    }
    Some(render_decimal(
        units.unsigned_abs().to_string(),
        scale as i32,
        units < 0,
    ))
}

fn terminating_quotient(a: Decimal, b: Decimal) -> Option<String> {
    if b.units == 0 {
        return None;
    }
    if a.units == 0 {
        return Some("0".into());
    }
    let (numerator, denominator) = (a.units.unsigned_abs(), b.units.unsigned_abs());
    let (mut gcd, mut remainder) = (numerator, denominator);
    while remainder != 0 {
        (gcd, remainder) = (remainder, gcd % remainder);
    }
    let mut denominator = denominator / gcd;
    let twos = denominator.trailing_zeros();
    denominator >>= twos;
    let mut fives = 0;
    while denominator % 5 == 0 {
        denominator /= 5;
        fives += 1;
    }
    if denominator != 1 {
        return None;
    }
    let places = twos.max(fives);
    let units = (numerator / gcd)
        .checked_mul(2_u128.checked_pow(places - twos)?)?
        .checked_mul(5_u128.checked_pow(places - fives)?)?;
    let scale = places as i32 + a.scale as i32 - b.scale as i32;
    Some(render_decimal(
        units.to_string(),
        scale,
        (a.units < 0) != (b.units < 0),
    ))
}

fn format_num(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let scientific = format!("{:.14e}", v.abs());
    let (mantissa, exponent) = scientific.split_once('e').expect("scientific notation");
    let exponent: i32 = exponent.parse().expect("scientific exponent");
    render_decimal(mantissa.replace('.', ""), 14 - exponent, v < 0.0)
}

fn render_decimal(mut digits: String, scale: i32, negative: bool) -> String {
    if scale > 0 {
        let scale = scale as usize;
        if digits.len() > scale {
            digits.insert(digits.len() - scale, '.');
        } else {
            digits = format!("0.{digits:0>scale$}");
        }
        digits.truncate(digits.trim_end_matches('0').trim_end_matches('.').len());
    } else {
        digits.extend(std::iter::repeat_n('0', scale.unsigned_abs() as usize));
    }
    if negative {
        digits.insert(0, '-');
    }
    digits
}

fn needs_external_context(text: &str) -> bool {
    let has_cue = |s: &str| {
        [
            "экран",
            "окн",
            "монитор",
            "диспле",
            "изображен",
            "картинк",
            "фотограф",
            "скрин",
            "мою ",
            "моих ",
            "моего ",
            "моему ",
            "мы говорили",
            "переведи это",
            "объясни это",
            "в этой строке",
            "в этом тексте",
        ]
        .iter()
        .any(|cue| s.contains(cue))
            || s.split(|c: char| !c.is_alphanumeric())
                .any(|word| word == "фото")
    };
    let quoted = [('«', '»'), ('"', '"'), ('“', '”'), ('„', '“')]
        .into_iter()
        .filter_map(|(open, close)| {
            let (before, rest) = text.split_once(open)?;
            let (literal, after) = rest.split_once(close)?;
            literal
                .chars()
                .any(char::is_alphanumeric)
                .then_some((before, after))
        })
        .min_by_key(|(before, _)| before.len());
    if let Some((before, literal)) = text.split_once(':') {
        if (before.starts_with("переведи ") || before == "переведи")
            && literal.chars().any(char::is_alphanumeric)
            && quoted.is_none_or(|(prefix, _)| before.len() < prefix.len())
        {
            return has_cue(before);
        }
    }
    if let Some((before, after)) = quoted {
        return has_cue(before) || has_cue(after);
    }
    has_cue(text)
}

/// Conservative classifier for pure general-knowledge / explanation /
/// translation questions that need no PC tools, personal memory, or live web.
/// Routing these to a compact zero-tool prompt saves ~90% of input tokens.
pub fn is_pure_knowledge_question(text: &str) -> bool {
    let s = text.trim().to_lowercase().replace('ё', "е");
    if s.len() < 10 || s.len() > 260 {
        return false;
    }
    const TOOL_OR_FRESH_CUES: &[&str] = &[
        "файл",
        "папк",
        "вкладк",
        "браузер",
        "громк",
        "ярк",
        "музык",
        "трек",
        "таймер",
        "напомн",
        "календар",
        "задач",
        "погод",
        "новост",
        "курс ",
        "сегодня",
        "сейчас",
        "вчера",
        "завтра",
        "запомни",
        "удали",
        "открой",
        "закрой",
        "запусти",
        "найди",
        "поищи",
        "покажи",
        "обведи",
        "нажми",
        "введи",
        "скопируй",
        "буфер",
        "свет",
        "ламп",
        "климат",
        "температур",
        "комп",
        "процесс",
        "батаре",
        "диск",
        "терминал",
        "проект",
        "приложен",
        "установ",
        "скачай",
        "отправ",
        "телеграм",
        "почт",
        "письм",
        "заметк",
        "http://",
        "https://",
        "www.",
        ".ru",
        ".com",
        "2025",
        "2026",
        "последн",
        "актуальн",
        "свеж",
        "погугли",
        "в интернете",
        "меня",
        "мой ",
        "моя ",
        "мое ",
        "мои ",
        "моем ",
        "моей ",
        "я просил",
        "я говорил",
        "я спрашивал",
        "мы обсуждали",
        "помнишь",
        "позавчера",
        "ранее",
        "прошлый раз",
        "выделен",
        "скопирован",
        "отсюда",
        "оттуда",
    ];
    if TOOL_OR_FRESH_CUES.iter().any(|w| s.contains(w)) || needs_external_context(&s) {
        return false;
    }
    const KNOWLEDGE_STARTS: &[&str] = &[
        "что такое ",
        "кто такой ",
        "кто такая ",
        "кто такие ",
        "объясни ",
        "расскажи про ",
        "расскажи о ",
        "в чем разница между ",
        "чем отличается ",
        "как работает ",
        "как устроен",
        "как сварить ",
        "как приготовить ",
        "переведи ",
        "переведи:",
        "почему ",
        "зачем ",
        "когда появился ",
        "что значит ",
        "что означает ",
        "дай определение ",
    ];
    KNOWLEDGE_STARTS.iter().any(|p| s.starts_with(p))
}

/// The player action a whole utterance asks for, if that is all it asks
/// («Джарвис, дальше», «поставь на паузу», «верни музыку»). The voice gate
/// uses it too: an exact media command is short and unmistakable, unlike the
/// sentences a song or a film says.
pub fn media_action(text: &str) -> Option<&'static str> {
    if text.trim().ends_with('?') {
        return None;
    }
    media(bare(text).as_str(), crate::platform::media::has_player())
}

/// Requests that necessarily need fresh internet data. Compact offline mode
/// answers this itself instead of letting a tiny model misuse files/browser tools.
pub fn offline_web_request(text: &str) -> bool {
    let s = text.to_lowercase().replace('ё', "е");
    if ["в интернете", "в сети", "погугли", "загугли", "веб-поиск"]
        .iter()
        .any(|w| s.contains(w))
    {
        return true;
    }
    // Sites and already-open tabs are local actions, not web search.
    if s.contains("сайт") || s.contains("вкладк") {
        return false;
    }
    if (s.contains("онлайн") || s.contains("online"))
        && ["найди", "поищи", "проверь", "узнай", "search"]
            .iter()
            .any(|w| s.contains(w))
    {
        return true;
    }
    // A file whose name merely contains «новости» is still a local file
    // search, not a request for fresh internet news.
    if ["файл", "документ", "папк"].iter().any(|w| s.contains(w))
        || [".pdf", ".doc", ".docx", ".txt", ".xls", ".xlsx"]
            .iter()
            .any(|ext| s.contains(ext))
    {
        return false;
    }
    [
        "погода",
        "новост",
        "курс доллар",
        "курс евро",
        "курс валют",
        "цена биткоин",
        "цены на акции",
        "последние события",
        "что случилось",
        "свежие данные",
    ]
    .iter()
    .any(|w| s.contains(w))
}

/// An exact device command (player, volume, brightness): it runs locally, so
/// the voice gate may take it without the name right after a reply.
pub fn device_command(text: &str) -> bool {
    // «Готово» after showing a task needs no name in front.
    if crate::recipes::live::recording() && crate::recipes::phrases::ends_recording(text) {
        return true;
    }
    match command(text) {
        Some(Fast::Call(c)) => matches!(
            c.name.as_str(),
            "media_control" | "system_volume" | "display_brightness"
        ),
        _ => false,
    }
}

/// Words that ask for the next or the previous track only while a player is
/// open: with nothing playing, «дальше» more likely means «go on».
const NEEDS_PLAYER: &[&str] = &[
    "дальше",
    "давай дальше",
    "дальше давай",
    "назад",
    "давай назад",
    "назад давай",
    "следующий",
    "следующая",
    "следующую",
    "следующее",
    "предыдущий",
    "предыдущая",
    "предыдущую",
    "предыдущее",
    "переключи",
    "пропусти",
    "вперед",
    "давай вперед",
    "другую",
    "давай другую",
    "старт",
    "стартуй",
    "стопни",
];

fn media(s: &str, has_player: bool) -> Option<&'static str> {
    let s = s.trim_end_matches([' ', ',', '.', '!']);
    if NEEDS_PLAYER.contains(&s) && !has_player {
        return None;
    }
    Some(match s {
        "играй"
        | "играй дальше"
        | "играй музыку"
        | "музыку играй"
        | "продолжай играть"
        | "пусть играет"
        | "включи музыку"
        | "включи музыку обратно"
        | "включи обратно"
        | "включай музыку"
        | "включи музычку"
        | "верни музыку"
        | "верни музыку обратно"
        | "давай музыку"
        | "музыку давай"
        | "музыку"
        | "музыка"
        | "плей"
        | "play"
        | "воспроизведи"
        | "продолжи воспроизведение"
        | "возобнови"
        | "возобнови музыку"
        | "возобнови воспроизведение"
        | "продолжи музыку"
        | "продолжай музыку"
        | "сними с паузы"
        | "сними паузу"
        | "убери паузу"
        | "сними музыку с паузы"
        | "сними видео с паузы"
        | "продолжи видео"
        | "старт"
        | "стартуй"
        | "запусти музыку"
        | "давай играй"
        | "играй давай" => "play",
        "пауза"
        | "на паузу"
        | "паузу"
        | "поставь на паузу"
        | "поставь паузу"
        | "поставь музыку на паузу"
        | "поставь видео на паузу"
        | "поставь трек на паузу"
        | "поставь песню на паузу"
        | "останови музыку"
        | "останови видео"
        | "останови трек"
        | "останови песню"
        | "останови воспроизведение"
        | "выключи музыку"
        | "выключи песню"
        | "стоп музыка"
        | "стоп музыку"
        | "музыку стоп"
        | "музыка стоп"
        | "стоп песня"
        | "стоп видео"
        | "хватит музыки"
        | "приостанови"
        | "приостанови музыку"
        | "приостанови воспроизведение"
        | "тормозни музыку"
        | "pause"
        | "стопни"
        | "паузу поставь"
        | "на паузу поставь" => "pause",
        "дальше"
        | "давай дальше"
        | "дальше давай"
        | "следующий"
        | "следующая"
        | "следующую"
        | "следующее"
        | "следующий трек"
        | "следующая песня"
        | "следующую песню"
        | "следующее видео"
        | "переключи"
        | "переключи трек"
        | "переключи песню"
        | "переключи на следующий трек"
        | "переключи на следующую песню"
        | "переключись на следующий трек"
        | "переключись на следующую песню"
        | "другую песню"
        | "другой трек"
        | "скип"
        | "скипни"
        | "пропусти"
        | "пропусти трек"
        | "пропусти песню"
        | "некст"
        | "next"
        | "трек дальше"
        | "песню дальше"
        | "включи следующую"
        | "включи следующий"
        | "включи следующую песню"
        | "включи следующий трек"
        | "вперед"
        | "давай вперед"
        | "давай следующую"
        | "давай следующий"
        | "давай следующую песню"
        | "следующую давай"
        | "другую"
        | "давай другую"
        | "другую давай"
        | "skip" => "next",
        "назад"
        | "трек назад"
        | "песню назад"
        | "предыдущий"
        | "предыдущая"
        | "предыдущую"
        | "предыдущее"
        | "предыдущий трек"
        | "предыдущая песня"
        | "предыдущую песню"
        | "предыдущее видео"
        | "прошлый трек"
        | "прошлую песню"
        | "прошлая песня"
        | "верни предыдущий"
        | "верни предыдущую"
        | "верни прошлую"
        | "верни прошлый трек"
        | "верни предыдущий трек"
        | "верни предыдущую песню"
        | "верни прошлую песню"
        | "включи предыдущую"
        | "включи предыдущий"
        | "включи предыдущую песню"
        | "включи предыдущий трек"
        | "previous"
        | "давай назад"
        | "назад давай"
        | "верни назад"
        | "давай предыдущую"
        | "предыдущую давай" => "previous",
        _ => return None,
    })
}

/// «Что играет?», «что это за песня?»: read the player; a question is fine.
fn media_status(s: &str) -> bool {
    matches!(
        s,
        "что играет"
            | "что сейчас играет"
            | "что за песня"
            | "что это за песня"
            | "что за трек"
            | "что это за трек"
            | "что это играет"
            | "как называется песня"
            | "как называется трек"
            | "как называется эта песня"
            | "кто поет"
            | "кто это поет"
            | "кто исполняет"
            | "какая песня играет"
            | "какой трек играет"
            | "какая это песня"
            | "какая сейчас песня"
    )
}

pub(super) fn small_number(s: &str) -> Option<u8> {
    let s = s.trim();
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        return s.parse::<u8>().ok().filter(|n| *n <= 99);
    }
    let small = [
        ("ноль", 0),
        ("один", 1),
        ("одна", 1),
        ("одну", 1),
        ("два", 2),
        ("две", 2),
        ("три", 3),
        ("четыре", 4),
        ("пять", 5),
        ("шесть", 6),
        ("семь", 7),
        ("восемь", 8),
        ("девять", 9),
        ("десять", 10),
        ("одиннадцать", 11),
        ("двенадцать", 12),
        ("тринадцать", 13),
        ("четырнадцать", 14),
        ("пятнадцать", 15),
        ("шестнадцать", 16),
        ("семнадцать", 17),
        ("восемнадцать", 18),
        ("девятнадцать", 19),
    ];
    if let Some((_, n)) = small.iter().find(|(word, _)| *word == s) {
        return Some(*n);
    }
    let tens = [
        "двадцать",
        "тридцать",
        "сорок",
        "пятьдесят",
        "шестьдесят",
        "семьдесят",
        "восемьдесят",
        "девяносто",
    ];
    for (i, word) in tens.iter().enumerate() {
        let base = (i as u8 + 2) * 10;
        if s == *word {
            return Some(base);
        }
        if let Some(rest) = s.strip_prefix(word).and_then(|r| r.strip_prefix(' ')) {
            return small_number(rest).filter(|n| *n < 10).map(|n| base + n);
        }
    }
    None
}

fn word_spans(s: &str) -> Vec<(&str, usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0;
    for word in s.split_whitespace() {
        let Some(offset) = s[pos..].find(word) else {
            continue;
        };
        let start = pos + offset;
        let end = start + word.len();
        out.push((word, start, end));
        pos = end;
    }
    out
}

fn clean_word(w: &str) -> &str {
    w.trim_matches([',', '.', ':', ';', '!', '?'])
}

/// Parse a Russian clock prefix («8:30», «восемь утра», «девять вечера»)
/// and return `(HH:MM, bytes consumed)`. Anything uncertain is left to the model.
fn time_prefix(s: &str) -> Option<(String, usize)> {
    let words = word_spans(s);
    let first = words.first()?;
    let clean = clean_word;
    let w0 = clean(first.0);
    if let Some((h, m)) = w0.split_once(':') {
        let h = h.parse::<u8>().ok().filter(|n| *n < 24)?;
        let m = m.parse::<u8>().ok().filter(|n| *n < 60)?;
        return Some((format!("{h:02}:{m:02}"), first.2));
    }
    // Speech punctuation sometimes separates the colon from minutes:
    // «8: 30» is still 08:30, not 08:00 plus a text fragment.
    // Only an already numeric clock token («8: 30») is a split time. A
    // spelled-out hour followed by a colon is punctuation («в восемь: 2 раза»),
    // so the number belongs to the task rather than to the minutes.
    if first.0.ends_with(':') && !w0.is_empty() && w0.chars().all(|c| c.is_ascii_digit()) {
        if let Some((_, _, end)) = words
            .get(1)
            .filter(|w| !clean(w.0).is_empty() && clean(w.0).chars().all(|c| c.is_ascii_digit()))
        {
            // After a spaced colon a two-digit group is the normal clock form
            // («8: 05», «8: 30»). One digit is just as often a count in the
            // task («8: 2 раза»), so leave that ambiguous phrase to the model.
            if clean(words[1].0).len() != 2 {
                return None;
            }
            if let Some((hour, minute)) = small_number(w0)
                .filter(|n| *n < 24)
                .zip(clean(words[1].0).parse::<u8>().ok().filter(|n| *n < 60))
            {
                return Some((format!("{hour:02}:{minute:02}"), *end));
            }
            return None;
        }
    }
    let mut hour = small_number(w0).filter(|n| *n < 24)?;
    let mut idx = 1;
    if let Some(next) = words.get(1).map(|w| clean(w.0)) {
        // Numeric minutes keep their own value even with a leading zero:
        // «двадцать 03» is 20:03, while only the spoken words
        // «двадцать один» compound into the hour 21.
        let compound = format!("{w0} {next}");
        if !next.chars().any(|c| c.is_ascii_digit()) {
            if let Some(combined) = small_number(&compound).filter(|n| *n < 24) {
                // «двадцать один» is 21:00, not 20:01. Numbers above 23 still
                // fall through as an hour plus spoken minutes («двадцать тридцать»).
                hour = combined;
                idx = 2;
            }
        }
    }
    if matches!(
        words.get(idx).map(|w| clean(w.0)),
        Some("час" | "часа" | "часов")
    ) {
        idx += 1;
    }

    let mut minute = 0u8;
    let mut daytime: Option<&str> = None;
    // A comma/period right after the hour ends the time clause: in
    // «в восемь, две таблетки» «две» is the task, not minutes.
    let hour_clause_end = words
        .get(idx.saturating_sub(1))
        .and_then(|w| w.0.chars().last())
        .is_some_and(|c| matches!(c, ',' | '.' | ':' | ';' | '!' | '?'));
    if !hour_clause_end {
        if let Some(w) = words.get(idx).map(|w| clean(w.0)) {
            if matches!(w, "утра" | "дня" | "вечера" | "ночи") {
                daytime = Some(match w {
                    "утра" => "morning",
                    "дня" => "day",
                    "вечера" => "evening",
                    _ => "night",
                });
                idx += 1;
            } else {
                let mut minute_end = idx;
                let mut minute_text = w.to_string();
                if let Some(next) = words.get(idx + 1).map(|w| clean(w.0)) {
                    if !matches!(next, "утра" | "дня" | "вечера" | "ночи") {
                        let combined = format!("{minute_text} {next}");
                        if small_number(&combined).is_some() {
                            minute_text = combined;
                            minute_end = idx + 1;
                        }
                    }
                }
                if let Some(m) = small_number(&minute_text).filter(|n| *n < 60) {
                    minute = m;
                    idx = minute_end + 1;
                    if let Some(w) = words.get(idx).map(|w| clean(w.0)) {
                        if matches!(w, "утра" | "дня" | "вечера" | "ночи") {
                            daytime = Some(match w {
                                "утра" => "morning",
                                "дня" => "day",
                                "вечера" => "evening",
                                _ => "night",
                            });
                            idx += 1;
                        }
                    }
                }
            }
        }
    }

    hour = adjust_hour(hour, daytime);
    let consumed = words.get(idx.saturating_sub(1))?.2;
    Some((format!("{hour:02}:{minute:02}"), consumed))
}

fn adjust_hour(mut hour: u8, daytime: Option<&str>) -> u8 {
    match daytime {
        Some("morning") if hour == 12 => hour = 0,
        Some("day") | Some("evening") if hour < 12 => hour += 12,
        Some("night") if hour == 12 => hour = 0,
        Some("night") if (7..12).contains(&hour) => hour += 12,
        _ => {}
    }
    hour
}

/// Whether a reminder text contains a second coordinated delay («выйти и
/// через двадцать минут позвонить»). A bare «через» inside the fact itself
/// («поезд отправляется через час») is not another reminder.
fn has_second_delay(text: &str) -> bool {
    if [" и через ", " а через "].iter().any(|separator| {
        text.find(separator).is_some_and(|pos| {
            crate::reminders::parse_duration(&text[pos + separator.len()..]).is_some()
        })
    }) {
        return true;
    }
    // After «напомни …, что …» a later «через час» usually belongs to the
    // fact being remembered. Without that subordinate clause, another valid
    // delay inside the task is ambiguous enough that the model must decide
    // whether it is content or a second reminder; creating only the first
    // one would silently lose the second.
    !text.starts_with("что ")
        && text
            .split(" через ")
            .skip(1)
            .any(|part| crate::reminders::parse_duration(part).is_some())
}

/// Exact common schedules that tiny offline models reliably mangle. Only a
/// narrow whole-utterance grammar is matched; everything else stays with the LLM.
fn scheduled_reminder(s: &str) -> Option<ToolCall> {
    for lead in ["напомни ", "напоминай "] {
        let Some(mut rest) = s.strip_prefix(lead) else {
            continue;
        };
        rest = rest.strip_prefix("мне ").unwrap_or(rest).trim_start();
        if let Some(rest) = rest.strip_prefix("через ") {
            let (secs, text) = crate::reminders::parse_duration(rest)?;
            // «про себя» is part of the action («repeat it mentally»), not
            // the preposition «про» in «напомни про встречу».
            let text = if text.starts_with("про себя") {
                text.as_str()
            } else {
                text.strip_prefix("про ")
                    .or_else(|| text.strip_prefix("о "))
                    .unwrap_or(&text)
            }
            .trim();
            // Two delays in one utterance need two tool calls. The fast path
            // can create only one, so leave the whole compound request to the model.
            let another_delay = has_second_delay(text);
            // A conjunction right after the delay usually coordinates a second
            // action («напомни через час и позвонить»), not the reminder text.
            // The fast path cannot represent both actions, so the model decides.
            if text.is_empty() || another_delay || text.starts_with("и ") || text.starts_with("а ")
            {
                return None;
            }
            return Some(call(
                "reminder_create",
                json!({"kind":"reminder","in_seconds":secs,"text":text}),
            ));
        }
        for (prefix, daytime) in [
            ("завтра в ", None),
            ("завтра утром в ", Some("morning")),
            ("завтра днём в ", Some("day")),
            ("завтра днем в ", Some("day")),
            ("завтра вечером в ", Some("evening")),
            ("завтра ночью в ", Some("night")),
        ] {
            if let Some(rest) = rest.strip_prefix(prefix) {
                let (hm, used) = time_prefix(rest)?;
                let text = rest[used..].trim();
                if text.is_empty() {
                    return None;
                }
                let hm = if let Some(daytime) = daytime {
                    let (h, m) = hm.split_once(':')?;
                    format!(
                        "{:02}:{}",
                        adjust_hour(h.parse::<u8>().ok()?, Some(daytime)),
                        m
                    )
                } else {
                    hm
                };
                let date = Local::now().date_naive() + ChronoDuration::days(1);
                return Some(call(
                    "reminder_create",
                    json!({"kind":"reminder","at_local":format!("{} {hm}", date.format("%Y-%m-%d")),"text":text}),
                ));
            }
        }
        for (prefix, repeat) in [
            ("по будням в ", json!({"kind":"weekdays"})),
            ("каждый будний день в ", json!({"kind":"weekdays"})),
            ("каждый день в ", json!({"kind":"daily"})),
            ("ежедневно в ", json!({"kind":"daily"})),
            (
                "по выходным в ",
                json!({"kind":"weekly","days":["sat","sun"]}),
            ),
        ] {
            if let Some(rest) = rest.strip_prefix(prefix) {
                let (hm, used) = time_prefix(rest)?;
                let text = rest[used..].trim();
                if text.is_empty() {
                    return None;
                }
                let mut rule = repeat;
                rule["at"] = json!(hm);
                return Some(call(
                    "reminder_create",
                    json!({"kind":"reminder","repeat":rule,"text":text}),
                ));
            }
        }
    }
    None
}

fn delayed_action(s: &str) -> Option<ToolCall> {
    let rest = s.strip_prefix("через ")?;
    let (secs, tail) = crate::reminders::parse_duration(rest)?;
    let tail = tail.trim();
    if tail.is_empty() {
        return None;
    }
    let first = tail.split_whitespace().next()?;
    const ACTION_VERBS: &[&str] = &[
        "закрой",
        "выключи",
        "открой",
        "запусти",
        "останови",
        "поставь",
        "включи",
        "перезагрузи",
        "заблокируй",
    ];
    ACTION_VERBS.contains(&first).then(|| {
        call(
            "reminder_create",
            json!({"kind":"action","in_seconds":secs,"text":tail}),
        )
    })
}

fn strip_prefix_case_insensitive<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    (head.to_lowercase().replace('ё', "е") == prefix).then(|| &s[prefix.len()..])
}

fn strip_trailing_name_original(s: &str) -> &str {
    let original = s.trim_end();
    let detection = original.trim_end_matches(['.', '!', '?', ',']);
    let Some(start) = detection.rfind([' ', ',']).map(|i| i + 1) else {
        return original;
    };
    let last = detection[start..].trim_matches(['.', '!', '?', ',']);
    let lower = last.to_lowercase().replace('ё', "е");
    if !last.is_empty()
        && last.len() < detection.len()
        && (NAMES.contains(&lower.as_str()) || crate::voice::wake::is_name(&lower))
    {
        let before = detection[..start].trim_end_matches([' ', ',', '.', '!']);
        let before_lower = before.to_lowercase().replace('ё', "е");
        // In «запомни, что кота зовут Джарвис» the final name is the fact
        // itself, not a wake word. A comma before the name still means the
        // user is addressing JARVIS («…в Берлине, Джарвис»).
        let name_is_payload = before_lower.starts_with("запомни")
            && [" зовут", " по имени", " называется"]
                .iter()
                .any(|ending| before_lower.ends_with(ending));
        if !name_is_payload {
            return before.trim_end();
        }
    }
    original
}

/// The user's original text without the call name and politeness wrappers,
/// preserving casing inside the payload.
fn original_command_text(text: &str) -> &str {
    let mut s = text.trim();
    for _ in 0..4 {
        let before = s;
        if let Some(rest) = ["эй, ", "эй ", "слушай, ", "слушай ", "а ", "ну "]
            .iter()
            .find_map(|lead| strip_prefix_case_insensitive(s, lead))
        {
            s = rest.trim_start();
        }
        let end = s.find([',', ' ', '.', ':', '!']).unwrap_or(s.len());
        let first = &s[..end];
        let lower = first.to_lowercase().replace('ё', "е");
        if !first.is_empty()
            && (NAMES.contains(&lower.as_str()) || crate::voice::wake::is_name(&lower))
        {
            s = s[first.len()..]
                .trim_start_matches([',', ' ', '.', ':', '!'])
                .trim_start();
        }
        if s == before {
            break;
        }
    }
    strip_trailing_name_original(s)
}

/// Recover the user's original casing for a deterministic memory command.
/// Voice text is often lowercase anyway, but typed facts should not lose
/// proper names just because command matching is case-insensitive.
fn original_memory_fact<'a>(text: &'a str, normalized_fact: &str) -> Option<&'a str> {
    let s = original_command_text(text);
    for prefix in ["запомни, что ", "запомни что ", "запомни, ", "запомни "]
    {
        if let Some(rest) = strip_prefix_case_insensitive(s, prefix) {
            let fact = rest.trim().trim_end_matches(['.', '!']).trim();
            if bare(fact) == normalized_fact {
                return Some(fact);
            }
        }
    }
    None
}

fn original_clipboard_text<'a>(text: &'a str, normalized_text: &str) -> Option<&'a str> {
    let s = original_command_text(text);
    for prefix in [
        "скопируй в буфер фразу ",
        "скопируй в буфер обмена фразу ",
        "скопируй фразу ",
    ] {
        if let Some(rest) = strip_prefix_case_insensitive(s, prefix) {
            // A final full stop is usually speech punctuation, but ! and ?
            // belong to the phrase the user asked to copy.
            let copied = rest.trim().trim_end_matches(['.']).trim();
            if bare(copied) == normalized_text {
                return Some(copied);
            }
        }
    }
    None
}

fn tool_command(s: &str, question: bool, original: &str) -> Option<ToolCall> {
    // «Запомни, что …» is deterministic: waiting for a small offline model
    // here only added a chance that it would claim the fact was saved.
    if !question {
        for prefix in ["запомни, что ", "запомни что ", "запомни, ", "запомни "]
        {
            if let Some(rest) = s.strip_prefix(prefix) {
                let fact = rest.trim().trim_end_matches(['.', '!']).trim();
                if fact.chars().count() >= 8
                    && fact.contains(' ')
                    && !matches!(fact, "это" | "эту информацию" | "эти данные")
                {
                    let fact = original_memory_fact(original, fact).unwrap_or(fact);
                    return Some(call(
                        "memory_save",
                        json!({ "text": crate::repeat::capitalize_first(fact) }),
                    ));
                }
            }
        }
    }
    if !question {
        if let Some(call) = scheduled_reminder(s).or_else(|| delayed_action(s)) {
            return Some(call);
        }
    }
    // The stopwatch and timers by voice: every word is about them, nothing
    // else can be meant.
    let clock = match s {
        "запусти секундомер"
        | "включи секундомер"
        | "старт секундомер"
        | "секундомер"
        | "засеки время"
        | "продолжи секундомер" => Some(("stopwatch", json!({"action":"start"}))),
        "останови секундомер"
        | "стоп секундомер"
        | "выключи секундомер"
        | "пауза секундомер"
        | "поставь секундомер на паузу" => {
            Some(("stopwatch", json!({"action":"pause"})))
        }
        "сбрось секундомер" | "обнули секундомер" => {
            Some(("stopwatch", json!({"action":"reset"})))
        }
        "круг" | "отметь круг" | "новый круг" | "отсечка" => {
            Some(("stopwatch", json!({"action":"lap"})))
        }
        "сколько прошло" | "сколько на секундомере" | "сколько времени прошло" => {
            Some(("stopwatch", json!({"action":"status"})))
        }
        "сколько осталось"
        | "сколько осталось на таймере"
        | "сколько до конца таймера"
        | "сколько еще осталось" => {
            Some(("reminders_list", json!({"kind":"timer"})))
        }
        "отмени таймер"
        | "отмени мой таймер"
        | "выключи таймер"
        | "останови таймер"
        | "сбрось таймер"
        | "убери таймер" => Some(("reminder_cancel", json!({}))),
        "стоп фокус" | "останови фокус" | "выключи фокус" | "отмени фокус" | "сбрось фокус" => {
            Some(("focus_session", json!({"action":"cancel"})))
        }
        "пауза фокуса" | "фокус на паузу" | "поставь фокус на паузу" | "приостанови фокус" => {
            Some(("focus_session", json!({"action":"pause"})))
        }
        "продолжи фокус" | "возобнови фокус" | "сними фокус с паузы" => {
            Some(("focus_session", json!({"action":"resume"})))
        }
        "заверши фокус" | "фокус готов" => {
            Some(("focus_session", json!({"action":"complete"})))
        }
        "статус фокуса" | "сколько осталось фокуса" => {
            Some(("focus_session", json!({"action":"status"})))
        }
        _ => None,
    };
    if let Some((name, args)) = clock {
        return Some(call(name, args));
    }
    let read_only = match s {
        "какая громкость" | "какая сейчас громкость" | "покажи громкость" | "проверь громкость" => {
            Some(("system_volume", json!({"action":"get"})))
        }
        "какая яркость" | "покажи яркость" => {
            Some(("display_brightness", json!({})))
        }
        "погода" | "какая погода" | "погода сегодня" | "какая погода сегодня" | "что по погоде" => {
            Some(("weather", json!({})))
        }
        "погода завтра" | "какая погода завтра" | "погода на завтра" => {
            Some(("weather", json!({"day":"tomorrow"})))
        }
        "загрузка пк" | "состояние пк" | "нагрузка на пк" | "как компьютер" | "как пк" => {
            Some(("system_diagnostics", json!({})))
        }
        "сколько заряда у наушников"
        | "сколько заряда в наушниках"
        | "сколько заряда на наушниках"
        | "какой заряд у наушников"
        | "какой заряд наушников"
        | "заряд наушников"
        | "сколько процентов у наушников"
        | "сколько процентов на наушниках"
        | "сколько процентов в наушниках"
        | "батарея наушников"
        | "сколько зарядки у наушников"
        | "сколько зарядки в наушниках"
        | "проверь заряд наушников"
        | "покажи заряд наушников"
        | "сколько заряда у эйрподсов"
        | "заряд эйрподсов"
        | "сколько заряда у airpods"
        | "заряд airpods" => Some(("bluetooth_battery", json!({}))),
        "что у меня сейчас открыто"
        | "что у меня открыто"
        | "что сейчас открыто"
        | "какие окна открыты"
        | "что открыто на компьютере" => Some(("windows_list", json!({}))),
        "какие у меня напоминания"
        | "какие напоминания"
        | "покажи напоминания"
        | "список напоминаний" => Some(("reminders_list", json!({}))),
        "какие вкладки открыты в браузере"
        | "какие вкладки открыты"
        | "покажи вкладки браузера"
        | "какие у меня вкладки" => Some(("browser_tabs", json!({}))),
        "насколько загружен компьютер"
        | "как загружен компьютер"
        | "какая загрузка компьютера"
        | "покажи загрузку компьютера" => {
            Some(("system_diagnostics", json!({})))
        }
        "что у меня в буфере обмена"
        | "что в буфере обмена"
        | "покажи буфер обмена"
        | "прочитай буфер обмена" => Some(("clipboard_read", json!({}))),
        _ => None,
    };
    if let Some((name, args)) = read_only {
        return Some(call(name, args));
    }
    // A question about an action is not permission to perform it.
    if question {
        return None;
    }
    let exact = match s {
        "выключи звук"
        | "отключи звук"
        | "выключи звук совсем"
        | "отключи звук совсем"
        | "выключи звук полностью" => {
            Some(("system_volume", json!({"action":"mute"})))
        }
        "включи звук" => Some(("system_volume", json!({"action":"unmute"}))),
        "сделай потише"
        | "потише"
        | "сделай тише"
        | "тише"
        | "еще тише"
        | "звук тише"
        | "убавь звук"
        | "убавь громкость" => {
            Some(("system_volume", json!({"action":"change","delta":-10})))
        }
        "сделай погромче"
        | "погромче"
        | "сделай громче"
        | "громче"
        | "еще громче"
        | "звук громче"
        | "прибавь звук"
        | "прибавь громкость" => {
            Some(("system_volume", json!({"action":"change","delta":10})))
        }
        "громкость на максимум"
        | "максимальная громкость"
        | "громкость на полную"
        | "сделай на полную" => {
            Some(("system_volume", json!({"action":"set","percent":100})))
        }
        "сделай намного тише" | "намного тише" | "сильно тише" => {
            Some(("system_volume", json!({"action":"change","delta":-25})))
        }
        "сделай намного громче" | "намного громче" | "сильно громче" => {
            Some(("system_volume", json!({"action":"change","delta":25})))
        }
        "сделай чуть тише"
        | "сделай чуть потише"
        | "сделай немного потише"
        | "чуть тише"
        | "чуть потише"
        | "немного тише"
        | "немного потише" => {
            Some(("system_volume", json!({"action":"change","delta":-5})))
        }
        "сделай чуть громче"
        | "сделай чуть погромче"
        | "сделай немного погромче"
        | "чуть громче"
        | "чуть погромче"
        | "немного громче"
        | "немного погромче" => {
            Some(("system_volume", json!({"action":"change","delta":5})))
        }
        "открой калькулятор" => {
            Some(("app_launch", json!({"query":"Калькулятор"})))
        }
        "открой блокнот" => Some(("app_launch", json!({"query":"Блокнот"}))),
        "яркость на максимум" | "максимальная яркость" => {
            Some(("display_brightness", json!({"percent":100})))
        }
        "яркость на минимум" | "минимальная яркость" => {
            Some(("display_brightness", json!({"percent":10})))
        }
        "перезагрузка" | "открой перезагрузку" => {
            Some(("growth", json!({"action":"reset"})))
        }
        _ => None,
    };
    if let Some((name, args)) = exact {
        return Some(call(name, args));
    }
    if matches!(s, "включи фокус" | "запусти фокус" | "режим фокуса")
    {
        return Some(call(
            "focus_session",
            json!({"action":"start","minutes":25}),
        ));
    }
    for p in [
        "включи фокус на ",
        "запусти фокус на ",
        "поставь фокус на ",
        "режим фокуса на ",
        "фокус на ",
        "фокус ",
    ] {
        if let Some((secs, tail)) = s.strip_prefix(p).and_then(crate::reminders::parse_duration) {
            if tail.is_empty() {
                let mins = secs.div_ceil(60).clamp(1, 240);
                return Some(call(
                    "focus_session",
                    json!({"action":"start","minutes":mins}),
                ));
            }
        }
    }
    for p in [
        "поставь таймер на ",
        "поставь таймер ",
        "заведи таймер на ",
        "таймер на ",
        "таймер ",
        "засеки ",
    ] {
        if let Some((secs, tail)) = s.strip_prefix(p).and_then(crate::reminders::parse_duration) {
            if tail.is_empty() {
                return Some(call(
                    "reminder_create",
                    json!({"kind":"timer","in_seconds":secs}),
                ));
            }
        }
    }
    for p in [
        "скопируй в буфер фразу ",
        "скопируй в буфер обмена фразу ",
        "скопируй фразу ",
    ] {
        if let Some(text) = s.strip_prefix(p).map(str::trim).filter(|t| !t.is_empty()) {
            let text = original_clipboard_text(original, text).unwrap_or(text);
            return Some(call("clipboard_write", json!({"text":text})));
        }
    }
    if matches!(s, "подожди одну секунду" | "подожди секунду") {
        return Some(call("wait", json!({"seconds":1})));
    }
    if let Some(rest) = [
        "открой ",
        "зайди на ",
        "зайди в ",
        "перейди на ",
        "открой сайт ",
    ]
    .iter()
    .find_map(|p| s.strip_prefix(p))
    {
        if let Some(url) = site(rest.trim()).or_else(|| settings_page(rest.trim())) {
            return Some(call("open_target", json!({"target": url})));
        }
    }
    if let Some(app) = app_to_open(s) {
        return Some(call("app_launch", json!({"query": app})));
    }
    for (prefix, tool) in [
        ("поставь громкость на ", "system_volume"),
        ("установи громкость на ", "system_volume"),
        ("установи громкость ", "system_volume"),
        ("сделай громкость ", "system_volume"),
        ("громкость ", "system_volume"),
        ("поставь яркость экрана на ", "display_brightness"),
        ("поставь яркость на ", "display_brightness"),
        ("установи яркость экрана на ", "display_brightness"),
        ("установи яркость ", "display_brightness"),
        ("яркость экрана ", "display_brightness"),
        ("яркость ", "display_brightness"),
    ] {
        if let Some(value) = s.strip_prefix(prefix) {
            let n = percent(value)?;
            let args = if tool == "system_volume" {
                json!({"action":"set","percent":n})
            } else {
                json!({"percent":n})
            };
            return Some(call(tool, args));
        }
    }
    for (prefixes, sign) in [
        (
            [
                "громче на ",
                "погромче на ",
                "прибавь на ",
                "прибавь громкость на ",
            ],
            1i64,
        ),
        (
            ["тише на ", "потише на ", "убавь на ", "убавь громкость на "],
            -1,
        ),
    ] {
        if let Some(value) = prefixes.iter().find_map(|p| s.strip_prefix(p)) {
            let n = percent(value)?;
            return Some(call(
                "system_volume",
                json!({"action":"change","delta":sign * n as i64}),
            ));
        }
    }
    None
}

/// «Открой телеграм», «запусти хром»: one short app name and nothing else.
/// Files, sites, folders and anything compound go to the model; a name the
/// app index does not know fails and the model recovers from that.
fn app_to_open(s: &str) -> Option<String> {
    let rest = [
        "открой ",
        "запусти ",
        "включи приложение ",
        "открой приложение ",
    ]
    .iter()
    .find_map(|p| s.strip_prefix(p))?;
    // «Открой фигму на компьютере»: the program, not its site.
    let rest = rest.trim();
    let rest = [
        " на компьютере",
        " на моем компьютере",
        " на компе",
        " на пк",
        " на ноутбуке",
    ]
    .iter()
    .find_map(|p| rest.strip_suffix(p))
    .unwrap_or(rest)
    .trim();
    let words: Vec<&str> = rest.split_whitespace().collect();
    if words.is_empty()
        || words.len() > 3
        || rest.contains([',', ':', ';', '"', '«', '/', '\\', '.'])
    {
        return None;
    }
    const NOT_APPS: &[&str] = &[
        "и",
        "файл",
        "файлы",
        "папку",
        "папка",
        "сайт",
        "страницу",
        "ссылку",
        "вкладку",
        "документ",
        "последний",
        "последнюю",
        "последнее",
        "мне",
        "его",
        "ее",
        "это",
        "этот",
        "эту",
        "там",
        "тут",
        "новую",
        "новый",
        "окно",
        "почту",
        "письмо",
        "чат",
        "проект",
        "музыку",
        "видео",
        "фото",
        "картинку",
        "настройки",
        "диск",
        "загрузки",
        "документы",
        "игры",
        "игру",
        "шахматы",
        "шашки",
        "морской",
        "бой",
        "судоку",
        "календарь",
        "планировщик",
        "перезагрузку",
        "задачи",
        "заметку",
        "отчет",
        "таблицу",
        "презентацию",
        "код",
        "репозиторий",
        "итоги",
        "список",
    ];
    if words.iter().any(|w| NOT_APPS.contains(w)) {
        return None;
    }
    Some(rest.to_string())
}

fn call(name: &str, args: Value) -> ToolCall {
    ToolCall {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.into(),
        arguments: args.to_string(),
        extra: None,
    }
}

fn percent(s: &str) -> Option<u8> {
    let mut s = s.trim();
    for suffix in [" процентов", " процента", " процент", "%"] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest.trim();
            break;
        }
    }
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) {
        return s.parse::<u8>().ok().filter(|n| *n <= 100);
    }
    if s == "сто" {
        return Some(100);
    }
    small_number(s).filter(|n| *n <= 100)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn quick_math_requires_an_explicit_percent_and_a_finite_result() {
        assert!(
            matches!(command_with("Джарвис, сколько будет 15 процентов от 2400?", false),
            Some(Fast::Reply(answer)) if answer == "360")
        );
        assert!(matches!(command_with("Посчитай 15% от 2400", false),
            Some(Fast::Reply(answer)) if answer == "360"));
        for text in [
            "Джарвис, сколько будет 15 от 2400?",
            "Сколько будет 1e308% от 1e308?",
        ] {
            assert!(command_with(text, false).is_none(), "{text}");
        }
    }

    #[test]
    fn quick_math_formats_results_without_losing_small_fractions() {
        for (expr, expected) in [
            ("0.00001 + 0.00001", "0.00002"),
            ("100000000000 + 0.0625", "100000000000.0625"),
            ("0.000000000001 + 0.000000000001", "0.000000000002"),
            ("0.0000000000001 + 0.0000000000001", "0.0000000000002"),
            ("0.3 - 0.2", "0.1"),
            ("0.1 + 0.2", "0.3"),
            ("1000000000000000000 + 128", "1000000000000000128"),
            ("15 * 24", "360"),
            ("15 процентов от 2400", "360"),
            ("2469135780246912 / 2", "1234567890123456"),
            ("0.125 / 0.0025", "50"),
            ("1 / -40", "-0.025"),
            ("10 / 3", "3.33333333333333"),
            ("0,1 + 0,2", "0.3"),
            ("0.00001 / 2", "0.000005"),
            ("1% от 0,001", "0.00001"),
            ("0 - 0.00001", "-0.00001"),
            ("0.5 + 0.5", "1"),
            ("0.5 - 0.5", "0"),
        ] {
            assert!(
                matches!(command_with(expr, false), Some(Fast::Reply(reply)) if reply == expected),
                "{expr}"
            );
        }
    }

    #[test]
    fn knowledge_route_excludes_personal_history_and_desktop_context() {
        for text in [
            "как меня зовут",
            "что я просил вчера",
            "объясни мой проект",
            "объясни, как меня зовут",
            "расскажи о том, что я говорил",
            "объясни моё решение",
            "Переведи выделенное на английский",
            "Переведи надпись на мониторе",
            "Объясни, что написано на дисплее",
            "Переведи надпись в окне",
            "Объясни текст на снимке экрана",
            "Переведи текст на картинке",
            "Объясни надпись на изображении",
            "Переведи надпись на фотографии",
            "Переведи текст на фото",
            "переведи отсюда на английский",
            "переведи скопированный текст на английский",
            "объясни https://example.org",
            "Переведи это на английский",
            "Объясни мою ошибку",
            "Что означает это слово в этой строке?",
            "Расскажи о том, о чём мы говорили",
            "",
        ] {
            assert!(!is_pure_knowledge_question(text), "{text}");
        }
        assert!(is_pure_knowledge_question(
            "что такое квантовая запутанность"
        ));
        assert!(is_pure_knowledge_question("как работает HTTPS"));
        assert!(is_pure_knowledge_question("переведи привет на английский"));
    }

    #[test]
    fn inline_translation_ignores_desktop_cues_in_the_supplied_text_only() {
        assert!(is_pure_knowledge_question(
            "Переведи на английский: этот монитор сломан"
        ));
        assert!(is_pure_knowledge_question("Переведи: окно закрыто"));
        assert!(is_pure_knowledge_question(
            "Переведи на английский «картинка на экране»"
        ));
        assert!(!is_pure_knowledge_question("Переведи надпись на мониторе"));
        assert!(!is_pure_knowledge_question(
            "Переведи на мониторе: заголовок"
        ));
        assert!(!is_pure_knowledge_question(
            "Переведи слово «выход» на экране"
        ));
        assert!(!is_pure_knowledge_question(
            "Объясни: что написано на экране?"
        ));
    }

    #[test]
    fn inline_translation_ignores_context_references_in_the_supplied_text_only() {
        assert!(is_pure_knowledge_question(
            "Переведи „в этой строке опечатка“ на английский"
        ));
        assert!(is_pure_knowledge_question(
            "Переведи на английский: в этом тексте опечатка"
        ));
        assert!(is_pure_knowledge_question(
            "Переведи «исправь мою ошибку» на английский"
        ));
        assert!(!is_pure_knowledge_question("Переведи это"));
        assert!(!is_pure_knowledge_question(
            "Переведи слово «опечатка» в этой строке"
        ));
    }

    #[test]
    fn fast_volume_answer_speaks_verified_value_without_reading_hardware_name() {
        assert_eq!(
            answer(
                "system_volume",
                "{}",
                "Громкость 24% (Realtek Audio)",
                &json!({"volume":24,"muted":false})
            ),
            "Громкость 24%"
        );
        assert_eq!(
            answer(
                "system_volume",
                "{}",
                "Звук выключен (Realtek Audio)",
                &json!({"volume":24,"muted":true})
            ),
            "Звук выключен"
        );
        assert_eq!(
            answer("app_launch", "{}", "Калькулятор открыт", &json!({})),
            "Калькулятор открыт"
        );
    }

    #[test]
    fn media_answers_name_the_track_like_a_person() {
        let st = |title: &str, artist: &str, status: &str| json!({"state":{"available":true,"title":title,"artist":artist,"status":status}});
        let a = |action: &str, data: &Value| {
            answer(
                "media_control",
                &json!({"action":action}).to_string(),
                "Следующий трек: …",
                data,
            )
        };
        assert_eq!(
            a("next", &st("Self Aware", "Moonshine", "playing")),
            "«Self Aware» — Moonshine."
        );
        assert_eq!(
            a("play", &st("Про любовь", "Земфира", "playing")),
            "Играет «Про любовь» — Земфира."
        );
        assert_eq!(a("pause", &st("Про любовь", "Земфира", "paused")), "Пауза.");
        assert_eq!(
            a("status", &st("Про любовь", "", "paused")),
            "На паузе «Про любовь»."
        );
        assert_eq!(
            a("status", &json!({"state":{"available":false}})),
            "Сейчас ничего не играет."
        );
        assert_eq!(a("previous", &st("", "", "playing")), "Предыдущий трек.");
        assert_eq!(
            media_failure(&json!({"state":{"available":false}})),
            "Плеер не открыт — запусти музыку в своём плеере."
        );
    }

    fn media_of(text: &str, has_player: bool) -> Option<String> {
        match command_with(text, has_player) {
            Some(Fast::Call(c)) if c.name == "media_control" => {
                serde_json::from_str::<Value>(&c.arguments).unwrap()["action"]
                    .as_str()
                    .map(str::to_string)
            }
            _ => None,
        }
    }

    #[test]
    fn every_way_to_say_play_pause_next_back_is_a_local_media_command() {
        for (text, action) in [
            ("Джарвис, играй.", "play"),
            ("Играй дальше", "play"),
            ("Верни музыку", "play"),
            ("Включи музыку обратно.", "play"),
            ("Музыку!", "play"),
            ("Сними с паузы", "play"),
            ("Жарвис, продолжи музыку, пожалуйста", "play"),
            ("Пауза.", "pause"),
            ("Джарвис, пауза!", "pause"),
            ("Поставь на паузу", "pause"),
            ("Стоп музыка", "pause"),
            ("Джарвис, стоп музыка.", "pause"),
            ("Выключи музыку", "pause"),
            ("Останови видео", "pause"),
            ("Жарвис. Дальше.", "next"),
            ("Дальше", "next"),
            ("Следующий трек", "next"),
            ("Переключи песню", "next"),
            ("Скипни", "next"),
            ("Ярвис, следующую", "next"),
            ("Пропусти трек", "next"),
            ("Назад", "previous"),
            ("Джарвис, назад.", "previous"),
            ("Предыдущий трек", "previous"),
            ("Верни прошлую песню", "previous"),
            ("Что сейчас играет?", "status"),
            ("Джарвис, что это за песня?", "status"),
            ("Кто поёт?", "status"),
        ] {
            assert_eq!(media_of(text, true).as_deref(), Some(action), "{text}");
        }
    }

    #[test]
    fn repeated_words_and_start_are_player_commands() {
        // Live 2026-11-21/23: said twice or three times because the first one
        // seemed unheard.
        for (text, action) in [
            ("Дальше дальше.", "next"),
            ("Дальше, дальше, дальше!", "next"),
            ("Назад назад", "previous"),
            ("Играй, играй, играй.", "play"),
            ("Пауза пауза", "pause"),
            ("Старт.", "play"),
            ("Джарвис, старт", "play"),
            ("Вперёд!", "next"),
            ("Давай следующую", "next"),
            ("Давай назад", "previous"),
        ] {
            assert_eq!(media_of(text, true).as_deref(), Some(action), "{text}");
        }
        // With nothing open «старт» and «вперёд» are not about a player.
        for text in ["Старт", "Вперёд", "Другую"] {
            assert_eq!(media_of(text, false), None, "{text}");
        }
        // Different words are not a repeat.
        assert_eq!(media_of("Дальше назад", true), None);
    }

    #[test]
    fn bare_next_and_back_need_an_open_player_and_media_needs_the_whole_utterance() {
        // Nothing open: «дальше» more likely means «go on», «назад» — «back».
        for text in ["Дальше", "Назад", "Следующий"] {
            assert_eq!(media_of(text, false), None, "{text}");
        }
        // Unambiguous forms still work without a known player (the tool then says so).
        assert_eq!(media_of("Следующий трек", false).as_deref(), Some("next"));
        assert_eq!(media_of("Пауза", false).as_deref(), Some("pause"));
        // A question about an action, a negation or more words: the model decides.
        for text in [
            "Дальше?",
            "Не ставь на паузу",
            "Пауза и открой браузер",
            "Включи музыку на ютубе",
            "Назад в браузере",
            "Дальше рассказывай",
            "Включи музыку погромче",
            "Играй что-нибудь весёлое",
            "Что дальше?",
            "Музыку Земфиры",
        ] {
            assert_eq!(media_of(text, true), None, "{text}");
        }
    }

    #[test]
    fn sums_said_in_words_are_counted_here() {
        for (said, answer) in [
            ("сколько будет семнадцать умножить на шесть", "102"),
            ("сколько будет двадцать пять плюс семь", "32"),
            ("посчитай 90 разделить на четыре", "22.5"),
            ("сколько будет 15 * 24?", "360"),
        ] {
            assert_eq!(
                quick_math(said).map(|a| a.replace(',', ".")).as_deref(),
                Some(answer),
                "{said}"
            );
        }
        assert_eq!(quick_math("сколько будет стоить один минус кофе"), None);
    }

    #[test]
    fn exact_commands_work_without_model_including_spoken_numbers() {
        for (text, tool, args) in [
            (
                "Какая сейчас громкость?",
                "system_volume",
                json!({"action":"get"}),
            ),
            (
                "Эй, Джарвис, какая сейчас громкость?",
                "system_volume",
                json!({"action":"get"}),
            ),
            (
                "Джарвис, громкость двадцать пять процентов.",
                "system_volume",
                json!({"action":"set","percent":25}),
            ),
            (
                "Поставь громкость на 30%",
                "system_volume",
                json!({"action":"set","percent":30}),
            ),
            ("Выключи звук", "system_volume", json!({"action":"mute"})),
            ("Яркость 60", "display_brightness", json!({"percent":60})),
            ("Пауза", "media_control", json!({"action":"pause"})),
            (
                "Открой калькулятор",
                "app_launch",
                json!({"query":"Калькулятор"}),
            ),
            (
                "Сделай потише",
                "system_volume",
                json!({"action":"change","delta":-10}),
            ),
            (
                "Сделай погромче",
                "system_volume",
                json!({"action":"change","delta":10}),
            ),
            ("Включи музыку", "media_control", json!({"action":"play"})),
            ("Открой телеграм", "app_launch", json!({"query":"телеграм"})),
            (
                "Открой фигму на компьютере.",
                "app_launch",
                json!({"query":"фигму"}),
            ),
            (
                "Джарвис, запусти Visual Studio Code.",
                "app_launch",
                json!({"query":"visual studio code"}),
            ),
            (
                "Убавь звук",
                "system_volume",
                json!({"action":"change","delta":-10}),
            ),
            ("Следующая песня", "media_control", json!({"action":"next"})),
            (
                "Поставь таймер на 5 минут",
                "reminder_create",
                json!({"kind":"timer","in_seconds":300}),
            ),
            (
                "Джарвис, таймер на полчаса.",
                "reminder_create",
                json!({"kind":"timer","in_seconds":1800}),
            ),
            (
                "Напомни через 20 минут позвонить маме",
                "reminder_create",
                json!({"kind":"reminder","in_seconds":1200,"text":"позвонить маме"}),
            ),
            (
                "Джарвис. Жервис. Открой антигравити.",
                "app_launch",
                json!({"query":"антигравити"}),
            ),
            (
                "Включи, пожалуйста, музыку.",
                "media_control",
                json!({"action":"play"}),
            ),
            (
                "Открой, пожалуйста, ютуб, Джарвис",
                "open_target",
                json!({"target":"https://www.youtube.com"}),
            ),
            (
                "Зайди на кинопоиск",
                "open_target",
                json!({"target":"https://www.kinopoisk.ru"}),
            ),
            (
                "Открой настройки звука",
                "open_target",
                json!({"target":"ms-settings:sound"}),
            ),
            (
                "Останови музыку",
                "media_control",
                json!({"action":"pause"}),
            ),
            (
                "Громче на 20",
                "system_volume",
                json!({"action":"change","delta":20}),
            ),
            (
                "Сделай чуть потише",
                "system_volume",
                json!({"action":"change","delta":-5}),
            ),
            (
                "Громкость на максимум",
                "system_volume",
                json!({"action":"set","percent":100}),
            ),
            (
                "Джарвис, запусти секундомер",
                "stopwatch",
                json!({"action":"start"}),
            ),
            ("Стоп секундомер", "stopwatch", json!({"action":"pause"})),
            ("Сколько прошло?", "stopwatch", json!({"action":"status"})),
            (
                "Сколько осталось?",
                "reminders_list",
                json!({"kind":"timer"}),
            ),
            ("Отмени таймер", "reminder_cancel", json!({})),
            ("Отмени мой таймер", "reminder_cancel", json!({})),
            (
                "Фокус на 25 минут",
                "focus_session",
                json!({"action":"start","minutes":25}),
            ),
            (
                "Джарвис, фокус на сорок пять минут.",
                "focus_session",
                json!({"action":"start","minutes":45}),
            ),
            ("Стоп фокус", "focus_session", json!({"action":"cancel"})),
            ("Пауза фокуса", "focus_session", json!({"action":"pause"})),
            (
                "Продолжи фокус",
                "focus_session",
                json!({"action":"resume"}),
            ),
            ("Какая погода?", "weather", json!({})),
            ("Погода на завтра?", "weather", json!({"day":"tomorrow"})),
            ("Состояние ПК", "system_diagnostics", json!({})),
            (
                "Яркость на максимум",
                "display_brightness",
                json!({"percent":100}),
            ),
            ("Открой перезагрузку", "growth", json!({"action":"reset"})),
            (
                "Запомни, что я живу в Алматы",
                "memory_save",
                json!({"text":"Я живу в Алматы"}),
            ),
            (
                "Сделай громкость тридцать процентов",
                "system_volume",
                json!({"action":"set","percent":30}),
            ),
            (
                "Поставь яркость экрана на восемьдесят процентов",
                "display_brightness",
                json!({"percent":80}),
            ),
            (
                "Выключи звук совсем",
                "system_volume",
                json!({"action":"mute"}),
            ),
            (
                "Переключи на следующий трек",
                "media_control",
                json!({"action":"next"}),
            ),
            ("Какие у меня напоминания?", "reminders_list", json!({})),
            (
                "Какие вкладки открыты в браузере?",
                "browser_tabs",
                json!({}),
            ),
            (
                "Насколько загружен компьютер?",
                "system_diagnostics",
                json!({}),
            ),
            ("Что у меня в буфере обмена?", "clipboard_read", json!({})),
            (
                "Скопируй в буфер фразу привет мир",
                "clipboard_write",
                json!({"text":"привет мир"}),
            ),
            ("Подожди одну секунду", "wait", json!({"seconds":1})),
        ] {
            let Some(Fast::Call(call)) = command(text) else {
                panic!("not matched: {text}")
            };
            assert_eq!(call.name, tool);
            assert_eq!(
                serde_json::from_str::<Value>(&call.arguments).unwrap(),
                args
            );
        }
    }

    #[test]
    fn time_and_date_answer_locally_without_tokens() {
        let dt = chrono::NaiveDate::from_ymd_opt(2026, 11, 29)
            .unwrap()
            .and_hms_opt(19, 5, 0)
            .unwrap();
        assert_eq!(
            local_time_or_date("сколько времени", dt).as_deref(),
            Some("Сейчас 19:05.")
        );
        assert_eq!(
            local_time_or_date("какое сегодня число", dt).as_deref(),
            Some("Сегодня воскресенье, 29 ноября.")
        );
        assert!(matches!(command("Который час?"), Some(Fast::Reply(_))));
    }

    #[test]
    fn deterministic_memory_keeps_the_users_casing() {
        for (text, fact) in [
            ("Запомни, что я живу в Алматы", "Я живу в Алматы"),
            (
                "Джарвис, запомни что я работаю в KazDream",
                "Я работаю в KazDream",
            ),
            (
                "Запомни, что мой брат живёт в Берлине, Джарвис",
                "Мой брат живёт в Берлине",
            ),
            (
                "Запомни, что моего кота зовут Джарвис",
                "Моего кота зовут Джарвис",
            ),
        ] {
            let Some(Fast::Call(call)) = command(text) else {
                panic!("not matched: {text}")
            };
            let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
            assert_eq!(args["text"], fact, "{text}");
        }
    }

    #[test]
    fn deterministic_clipboard_write_keeps_the_users_casing() {
        for (text, copied) in [
            ("Скопируй фразу Привет Мир", "Привет Мир"),
            (
                "Джарвис, скопируй в буфер фразу Встреча в Office",
                "Встреча в Office",
            ),
            ("Скопируй фразу Привет!", "Привет!"),
        ] {
            let Some(Fast::Call(call)) = command(text) else {
                panic!("not matched: {text}")
            };
            assert_eq!(call.name, "clipboard_write");
            let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
            assert_eq!(args["text"], copied, "{text}");
        }
    }

    #[test]
    fn list_commands_answer_with_the_actual_short_lists() {
        let windows = json!({"windows":[
            {"title":"Настройки — JARVIS"},
            {"title":"YouTube — Chrome"},
            {"title":"YouTube — Chrome"}
        ]});
        assert_eq!(
            answer("windows_list", "{}", "Окон: 2", &windows),
            "Открыты: Настройки — JARVIS, YouTube — Chrome."
        );
        let reminders = json!({"items":[
            {"kind":"timer","text":"","due":"07.12 22:30","fired":false},
            {"kind":"reminder","text":"позвонить маме","due":"08.12 08:00","fired":false}
        ]});
        assert_eq!(
            answer(
                "reminders_list",
                "{}",
                "Активных напоминаний: 2",
                &reminders
            ),
            "Напоминания: таймер в 07.12 22:30, позвонить маме в 08.12 08:00."
        );
        assert_eq!(
            answer(
                "reminders_list",
                "{}",
                "До конца таймера 5 минут.",
                &json!({"items":[{"kind":"timer","text":"","due":"07.12 22:30","fired":false}]})
            ),
            "До конца таймера 5 минут. Напоминания: таймер в 07.12 22:30."
        );
        assert_eq!(
            answer(
                "reminders_list",
                "{\"kind\":\"timer\"}",
                "До конца таймера 5 минут.",
                &json!({"items":[{"kind":"timer","text":"","due":"07.12 22:30","fired":false}]})
            ),
            "До конца таймера 5 минут."
        );
        let tabs = json!({"windows":[{"tabs":[
            {"title":"YouTube — видео","selected":false},
            {"title":"Почта — входящие","selected":true}
        ]}]});
        assert_eq!(
            answer("browser_tabs", "{}", "Вкладок: 2", &tabs),
            "Вкладки: «Почта — входящие», «YouTube — видео»."
        );
        let clipboard = json!({"untrusted_text":"Привет,\nмир", "files":[]});
        assert_eq!(
            answer(
                "clipboard_read",
                "{}",
                "В буфере текст (10 символов)",
                &clipboard
            ),
            "В буфере: Привет, мир"
        );
        let files =
            json!({"untrusted_text":null,"files":["C:\\Users\\me\\report.pdf","/tmp/notes.txt"]});
        assert_eq!(
            answer("clipboard_read", "{}", "В буфере файлов: 2", &files),
            "В буфере файлы: report.pdf, notes.txt."
        );
    }

    #[test]
    fn offline_web_requests_are_conservative() {
        for text in [
            "Найди в интернете последние новости про искусственный интеллект",
            "Какая завтра погода в Москве?",
            "Погугли курс доллара",
            "Найди онлайн последние данные",
        ] {
            assert!(offline_web_request(text), "{text}");
        }
        for text in [
            "Найди PDF в загрузках за вчера",
            "Открой сайт погоды",
            "Открой онлайн кинотеатр",
            "Переключи на вкладку с почтой",
            "Какие вкладки открыты",
            "Найди файл Новости.docx в документах",
        ] {
            assert!(!offline_web_request(text), "{text}");
        }
    }

    #[test]
    fn common_schedule_shapes_are_deterministic() {
        let Some(Fast::Call(call)) = command("Напомни завтра в восемь утра выпить воды")
        else {
            panic!("not matched")
        };
        assert_eq!(call.name, "reminder_create");
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["kind"], "reminder");
        assert_eq!(args["text"], "выпить воды");
        let tomorrow = (Local::now().date_naive() + ChronoDuration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        assert_eq!(args["at_local"], format!("{tomorrow} 08:00"));

        for (text, kind, days, hm) in [
            (
                "Напоминай мне по будням в девять утра размяться",
                "weekdays",
                None,
                "09:00",
            ),
            (
                "Напоминай каждый день в 21:30 почитать книгу",
                "daily",
                None,
                "21:30",
            ),
            (
                "Напоминай по выходным в 11:00 позвонить маме",
                "weekly",
                Some(vec!["sat", "sun"]),
                "11:00",
            ),
        ] {
            let Some(Fast::Call(call)) = command(text) else {
                panic!("not matched: {text}")
            };
            let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
            assert_eq!(args["repeat"]["kind"], kind, "{text}");
            assert_eq!(args["repeat"]["at"], hm, "{text}");
            if let Some(days) = days {
                assert_eq!(args["repeat"]["days"], json!(days), "{text}");
            }
        }

        let Some(Fast::Call(call)) = command("Напомни завтра в двадцать один позвонить маме")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["at_local"], format!("{tomorrow} 21:00"));

        let Some(Fast::Call(call)) = command("Напомни завтра в двадцать 03 позвонить маме")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["at_local"], format!("{tomorrow} 20:03"));

        let Some(Fast::Call(call)) = command("Напомни завтра в 8: 30 позвонить маме")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["at_local"], format!("{tomorrow} 08:30"));
        assert_eq!(args["text"], "позвонить маме");

        let Some(Fast::Call(call)) = command("Напомни завтра в 8: 05 позвонить маме")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["at_local"], format!("{tomorrow} 08:05"));

        let Some(Fast::Call(call)) = command("Напомни завтра в восемь: две таблетки принять")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["at_local"], format!("{tomorrow} 08:00"));
        assert_eq!(args["text"], "две таблетки принять");

        let Some(Fast::Call(call)) = command("Напомни завтра в восемь: 2 раза проверить почту")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["at_local"], format!("{tomorrow} 08:00"));
        assert_eq!(args["text"], "2 раза проверить почту");

        let Some(Fast::Call(call)) =
            command("Напомни мне завтра утром в восемь, пожалуйста, выпить воды")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["at_local"], format!("{tomorrow} 08:00"));
        assert_eq!(args["text"], "выпить воды");

        let Some(Fast::Call(call)) = command("Напомни завтра утром в восемь, две таблетки принять")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["at_local"], format!("{tomorrow} 08:00"));
        assert_eq!(args["text"], "две таблетки принять");

        let Some(Fast::Call(call)) =
            command("Напомни мне, пожалуйста, через десять минут позвонить маме")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(
            args,
            json!({"kind":"reminder","in_seconds":600,"text":"позвонить маме"})
        );

        let Some(Fast::Call(call)) = command("Напомни через час про себя повторить текст")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["in_seconds"], 3600);
        assert_eq!(args["text"], "про себя повторить текст");

        let Some(Fast::Call(call)) =
            command("Напомни через десять минут отправить документы через секретаря")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(args["in_seconds"], 600);
        assert_eq!(args["text"], "отправить документы через секретаря");

        assert!(!has_second_delay("что поезд отправляется через час"));
        assert!(has_second_delay(
            "выйти и через двадцать минут позвонить маме"
        ));
        assert!(has_second_delay(
            "выйти через двадцать минут позвонить маме"
        ));

        let Some(Fast::Call(call)) = command("Через полчаса закрой браузер")
        else {
            panic!("not matched")
        };
        let args = serde_json::from_str::<Value>(&call.arguments).unwrap();
        assert_eq!(
            args,
            json!({"kind":"action","in_seconds":1800,"text":"закрой браузер"})
        );
    }

    #[test]
    fn ambiguous_or_incomplete_schedules_stay_with_the_model() {
        for text in [
            "Напомни завтра выпить воды",
            "Напоминай по будням размяться",
            "Напомни завтра в восемь утра",
            "Через полчаса позвонить маме",
        ] {
            assert!(command(text).is_none(), "must go to model: {text}");
        }
    }

    #[test]
    fn small_talk_is_recognised_for_the_face_and_left_to_the_model() {
        for text in [
            "Спасибо, Жервис.",
            "От души, брат.",
            "А Джарвис, как у тебя дела?",
            "Привет",
            "Джарвис, ты тут?",
        ] {
            let emote = match command(text) {
                Some(Fast::SmallTalk(e)) => Some(e),
                _ => None,
            };
            if text.contains("у тебя") {
                assert!(
                    emote.is_none(),
                    "«как у тебя дела» is not in the list: {text}"
                );
            } else {
                assert!(emote.is_some(), "not recognised: {text}");
            }
        }
        assert!(matches!(command("Спасибо"), Some(Fast::SmallTalk("wink"))));
        assert!(matches!(
            command("Привет, как дела?"),
            Some(Fast::SmallTalk("laugh"))
        ));
        assert!(matches!(
            command("Спасибо, ты молодец"),
            Some(Fast::SmallTalk("wink"))
        ));
        assert_eq!(
            small_talk_answer("Привет, как дела?", "laugh"),
            "У меня всё хорошо, я на месте."
        );
        assert_eq!(
            small_talk_answer("Спасибо, ты молодец", "wink"),
            "Приятно слышать."
        );
        assert_eq!(
            small_talk_answer("Добрый вечер", "laugh"),
            "Добрый вечер. Я на месте."
        );
    }

    #[test]
    fn ambiguous_negated_or_compound_requests_always_go_to_model() {
        for text in [
            "не выключай звук",
            "как выключить звук?",
            "пауза и открой браузер",
            "громкость 30 и яркость 40",
            "громкость 150",
            "громкость -5",
            "скажи: выключи звук",
            "открой калькулятор и посчитай 2+2",
            "яркость 60?",
            "выключи звук?",
            "громкость 30, пожалуйста, и открой почту",
            "открой последний файл",
            "открой папку загрузки",
            "открой сайт ютуб",
            "открой хром и найди погоду",
            "открой мне это",
            "спасибо, а теперь открой почту",
            "открой ютуб и включи музыку",
            "громче на 200",
            "открой настройки чего-нибудь",
            "напомни через десять минут выйти и через двадцать минут позвонить маме",
            "напомни через десять минут выйти, через двадцать минут позвонить маме",
            "напомни завтра в 8: 2 раза проверить почту",
            "напомни через час и позвонить маме",
            "напомни через час и 2 раза проверить почту",
        ] {
            assert!(command(text).is_none(), "must go to model: {text}");
        }
    }

    #[test]
    fn board_game_open_requests_go_to_model_instead_of_windows_app_launch() {
        for text in [
            "Открой шахматы",
            "Запусти шашки",
            "Открой морской бой",
            "Открой игры",
            "Джарвис, давай сыграем в шахматы",
            "Открой заметку",
            "Открой таблицу",
            "Открой список",
        ] {
            assert!(
                command(text).is_none(),
                "board game request must go to agent: {text}"
            );
        }
    }
}
