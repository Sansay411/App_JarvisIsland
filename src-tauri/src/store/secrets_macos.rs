use crate::error::{AppError, AppResult};
pub const LLM_API_KEY: &str = "JARVIS/llm-api-key";
/// Google AI Studio key: Gemini chat models and Gemini Live.
pub const GEMINI_KEY: &str = "JARVIS/gemini-key";
/// Claude Console key.
pub const ANTHROPIC_KEY: &str = "JARVIS/anthropic-key";
/// Keys of voice services earlier versions used; only ever deleted now.
pub const RETIRED: [&str; 4] = [
    "JARVIS/azure-speech-key",
    "JARVIS/azure-speech-region",
    "JARVIS/elevenlabs-key",
    "JARVIS/yandex-speech-key",
];
/// Google Calendar OAuth client secret (the user's own Cloud project).
pub const GOOGLE_CLIENT_SECRET: &str = "JARVIS/google-client-secret";
pub const GOOGLE_REFRESH_TOKEN: &str = "JARVIS/google-refresh-token";
/// Telegram bot token from @BotFather.
pub const TELEGRAM_BOT_TOKEN: &str = "JARVIS/telegram-bot-token";
/// Jarvis Cloud device token (signed by the service, not a provider key).
pub const CLOUD_TOKEN: &str = "JARVIS/cloud-token";

fn entry(target: &str) -> AppResult<keyring::Entry> {
    keyring::Entry::new(target, "jarvis")
        .map_err(|_| AppError::Storage("Не удалось открыть Связку ключей macOS".into()))
}
pub fn set(target: &str, secret: &str) -> AppResult<()> {
    entry(target)?
        .set_password(secret)
        .map_err(|_| AppError::Storage("Не удалось сохранить ключ в Связке ключей macOS".into()))
}
pub fn get(target: &str) -> AppResult<Option<String>> {
    match entry(target)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(AppError::Storage(
            "Не удалось прочитать ключ из Связки ключей macOS".into(),
        )),
    }
}
pub fn exists(target: &str) -> bool {
    matches!(get(target), Ok(Some(s)) if !s.is_empty())
}
pub fn delete(target: &str) -> AppResult<()> {
    match entry(target)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(AppError::Storage(
            "Не удалось удалить ключ из Связки ключей macOS".into(),
        )),
    }
}
