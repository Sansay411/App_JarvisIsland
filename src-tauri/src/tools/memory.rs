//! Explicit user memories ("запомни, что …"). Only what the user asked to
//! remember is stored; the list is visible and deletable in settings.

use std::time::Duration;

use serde_json::{json, Value};

use super::{handler, low, object, str_arg, Tool, ToolCtx, ToolOutput};
use crate::error::{AppError, AppResult};

fn looks_secret(text: &str) -> bool {
    let lower = text.to_lowercase();
    let digits = lower.chars().filter(|c| c.is_ascii_digit()).count();
    // API tokens and most passwords are ASCII or contain digits. This keeps
    // real credentials out while allowing harmless facts such as a job in a
    // passport office or development work with API tokens.
    let ascii_code = lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.len() >= 6 && word.is_ascii() && word.chars().any(|c| c.is_alphabetic()));
    let credential_word = [
        "парол",
        "password",
        "passwd",
        "токен",
        "token",
        "секрет",
        "secret",
        "api key",
        "apikey",
        "access key",
        "ключ доступа",
        "cvv",
        "cvc",
        "пин-код",
        "pin code",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    if credential_word && (digits > 0 || ascii_code || lower.contains(':')) {
        return true;
    }
    digits >= 4
        && ["паспорт", "passport", "номер карты", "card number"]
            .iter()
            .any(|needle| lower.contains(needle))
}

fn normalize_text(text: &str) -> String {
    text.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn looks_transient(text: &str) -> bool {
    matches!(
        normalize_text(text).as_str(),
        "спасибо"
            | "спасибо большое"
            | "большое спасибо"
            | "благодарю"
            | "ты молодец"
            | "молодец"
            | "отличная работа"
            | "хорошая работа"
            | "спасибо ты молодец"
    )
}

async fn memory_save(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let text = str_arg(&args, "text").trim().to_string();
    if text.is_empty() {
        return Err(AppError::invalid("Пустая заметка"));
    }
    if looks_secret(&text) {
        return Err(AppError::invalid(
            "Пароли, ключи и документы не сохраняются в память",
        ));
    }
    if looks_transient(&text) {
        return Err(AppError::invalid(
            "Благодарности и мимолётные реплики не сохраняются в память",
        ));
    }
    let store = &ctx.state().store;
    // The same fact twice is noise in every later prompt.
    if let Some(known) = store
        .memories()?
        .into_iter()
        .find(|m| normalize_text(&m.text) == normalize_text(&text))
    {
        return Ok(ToolOutput::ok(
            format!("Уже помню: {}", known.text),
            json!({ "id": known.id, "existing": true }),
        ));
    }
    let id = store.add_memory(&text)?;
    Ok(ToolOutput::ok(
        format!("Запомнил: {text}"),
        json!({ "id": id }),
    ))
}

async fn memory_forget(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let id = args
        .get("id")
        .and_then(Value::as_i64)
        .ok_or_else(|| AppError::invalid("Нужен id"))?;
    ctx.state().store.delete_memory(id)?;
    Ok(ToolOutput::ok("Забыл", json!({ "id": id })))
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "memory_save",
            description: "Save a lasting fact about the user (1 short Russian sentence; no secrets or passing moods).",
            schema: object(json!({ "text": { "type": "string" } }), &["text"]),
            risk: low,
            title: |_| "Запомнить".into(),
            timeout: Duration::from_secs(3),
            parallel_safe: false,
            handler: handler(memory_save),
        },
        Tool {
            name: "memory_forget",
            description: "Delete a saved memory by id.",
            schema: object(json!({ "id": { "type": "integer" } }), &["id"]),
            risk: low,
            title: |_| "Забыть".into(),
            timeout: Duration::from_secs(3),
            parallel_safe: false,
            handler: handler(memory_forget),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::{looks_secret, looks_transient};

    #[test]
    fn secrets_are_not_saved_as_memories() {
        for text in [
            "мой пароль от почты 12345",
            "мой пароль qwerty",
            "API key: abcdef",
            "номер карты 1234 5678",
            "паспорт 1234567890",
        ] {
            assert!(looks_secret(text), "{text}");
        }
        for text in [
            "живёт в Алматы",
            "любит чай без сахара",
            "работает дизайнером",
            "работает в паспортном столе",
            "разрабатывает API с токенами",
        ] {
            assert!(!looks_secret(text), "{text}");
        }
    }

    #[test]
    fn compliments_are_not_saved_as_memories() {
        for text in [
            "Спасибо, ты молодец",
            "спасибо",
            "благодарю",
            "отличная работа",
        ] {
            assert!(looks_transient(text), "{text}");
        }
        for text in ["живёт в Алматы", "любит чай без сахара"] {
            assert!(!looks_transient(text), "{text}");
        }
    }
}
