//! AI provider layer. Most providers speak the OpenAI-compatible Chat
//! Completions protocol; Claude ([`anthropic`]), the ChatGPT subscription
//! ([`chatgpt`]) and Gemini by account ([`antigravity`]) have adapters of their own behind the same client, chosen by
//! its address. The agent depends only on [`types`].

pub mod anthropic;
pub mod antigravity;
pub mod chatgpt;
pub mod gemini;
pub mod openai;
pub mod probe;
pub mod types;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::store::{
    secrets,
    settings::{self, Settings},
    Store,
};

pub use openai::OpenAiCompatible;

/// Where the LLM key may be sent: the origin it was saved for.
const KEY_ORIGIN: &str = "llm_key_origin";
const KEY_BINDING: &str = "llm_key_binding";
static LLM_KEY_EDIT: parking_lot::Mutex<()> = parking_lot::const_mutex(());

#[derive(Deserialize, Serialize)]
struct KeyBinding {
    slot: uuid::Uuid,
    origin: String,
}

impl KeyBinding {
    fn target(&self) -> String {
        format!("JARVIS/llm-api-key/{}", self.slot)
    }
}

fn key_metadata(store: &Store, name: &str) -> AppResult<Option<String>> {
    store.with_conn(|conn| {
        Ok(conn
            .query_row("SELECT value FROM kv WHERE key = ?1", [name], |row| {
                row.get(0)
            })
            .optional()?)
    })
}

fn stored_key_binding(store: &Store) -> AppResult<Option<KeyBinding>> {
    key_metadata(store, KEY_BINDING)?
        .map(|value| serde_json::from_str(&value).map_err(AppError::from))
        .transpose()
}

pub fn llm_key_binding(store: &Store) -> AppResult<(Option<String>, String)> {
    let _edit = LLM_KEY_EDIT.lock();
    read_llm_key_binding(store)
}

fn read_llm_key_binding(store: &Store) -> AppResult<(Option<String>, String)> {
    read_key_binding(store, secrets::get)
}

fn read_key_binding(
    store: &Store,
    read: impl FnOnce(&str) -> AppResult<Option<String>>,
) -> AppResult<(Option<String>, String)> {
    let (slot, origin) = match stored_key_binding(store)? {
        Some(binding) => (binding.target(), binding.origin),
        None => (
            secrets::LLM_API_KEY.into(),
            key_metadata(store, KEY_ORIGIN)?.unwrap_or_default(),
        ),
    };
    Ok((read(&slot)?.filter(|k| !k.trim().is_empty()), origin))
}

pub fn save_llm_key(store: &Store, base_url: &str, key: &str) -> AppResult<()> {
    let _edit = LLM_KEY_EDIT.lock();
    replace_key_binding(store, base_url, key, secrets::set, secrets::delete)
}

fn replace_key_binding(
    store: &Store,
    base_url: &str,
    key: &str,
    write: impl FnOnce(&str, &str) -> AppResult<()>,
    delete: impl FnOnce(&str) -> AppResult<()>,
) -> AppResult<()> {
    let previous = stored_key_binding(store)?;
    let binding = KeyBinding {
        slot: uuid::Uuid::new_v4(),
        origin: origin_of(base_url),
    };
    let staged = binding.target();
    let metadata = serde_json::to_string(&binding)?;
    write(&staged, key)?;
    // Publish slot and origin together, only after the credential store accepts the key.
    if let Err(error) = store.kv_set(KEY_BINDING, &metadata) {
        let _ = delete(&staged);
        return Err(error);
    }
    let retired = previous.map_or_else(|| secrets::LLM_API_KEY.into(), |binding| binding.target());
    let _ = delete(&retired);
    Ok(())
}

pub fn clear_llm_key(store: &Store) -> AppResult<()> {
    let _edit = LLM_KEY_EDIT.lock();
    if let Some(binding) = stored_key_binding(store)? {
        secrets::delete(secrets::LLM_API_KEY)?;
        secrets::delete(&binding.target())
    } else {
        secrets::delete(secrets::LLM_API_KEY)?;
        store.kv_set(KEY_ORIGIN, "")
    }
}

/// `scheme://host[:port]` of an API base URL.
pub fn origin_of(base_url: &str) -> String {
    match url::Url::parse(base_url.trim()) {
        Ok(u) => u.origin().ascii_serialization(),
        Err(_) => base_url.trim().trim_end_matches('/').to_lowercase(),
    }
}

/// Whether `base_url` points to this machine or a `.local` mDNS host (where
/// OpenAI-compatible servers commonly run without an API key).
pub fn is_local_url(base_url: &str) -> bool {
    url::Url::parse(base_url.trim()).ok().is_some_and(|u| {
        matches!(
            u.host_str(),
            Some("localhost" | "127.0.0.1" | "::1" | "[::1]")
        ) || u.host_str().is_some_and(|h| h.ends_with(".local"))
    })
}

pub fn is_loopback_url(base_url: &str) -> bool {
    url::Url::parse(base_url.trim()).ok().is_some_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && match u.host() {
                Some(url::Host::Domain("localhost")) => true,
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                _ => false,
            }
    })
}

/// Keep JARVIS-managed compact Ollama models warm during active use without
/// pinning several gigabytes indefinitely.
pub const OLLAMA_OFFLINE_KEEP_ALIVE: &str = "15m";

/// Ollama's OpenAI-compatible endpoint on the standard local port. A custom
/// local server on another port (notably LM Studio) is intentionally not
/// treated as Ollama: it does not accept Ollama's `keep_alive` extension.
pub fn is_ollama_url(base_url: &str) -> bool {
    url::Url::parse(base_url.trim())
        .ok()
        .is_some_and(|u| is_local_url(base_url) && u.port_or_known_default() == Some(11434))
}

/// Resolve the optional API key for `base_url`, checking its saved origin so
/// a saved key never leaks to a different origin.
pub fn resolve_key_for_url(
    preset_id: &str,
    base_url: &str,
    store: &Store,
    require_for_remote: bool,
) -> AppResult<Option<String>> {
    let preset = settings::preset(preset_id);
    if !preset.needs_key {
        return Ok(None);
    }
    // Gemini has its own key (shared with the Gemini voices), bound to
    // Google's origin by construction.
    if preset.id == "gemini" && gemini::is_gemini_url(base_url) {
        if let Some(k) = gemini::key() {
            return Ok(Some(k));
        }
    }
    // So does Claude.
    if preset.id == "anthropic" && anthropic::is_anthropic_url(base_url) {
        if let Some(k) = anthropic::key() {
            return Ok(Some(k));
        }
    }
    let _edit = LLM_KEY_EDIT.lock();
    let (key, stored_origin) = read_llm_key_binding(store)?;
    let origin = origin_of(base_url);
    let stored_origin = (!stored_origin.is_empty()).then_some(stored_origin);
    match (key, stored_origin) {
        (Some(k), Some(owner)) if owner == origin => Ok(Some(k)),
        (_, _) if preset.id == "custom" && is_local_url(base_url) => Ok(None),
        (None, _) if !require_for_remote => Ok(None),
        (None, _) => Err(AppError::invalid(
            "Добавьте API-ключ провайдера в настройках",
        )),
        (Some(_), Some(_owner)) if !require_for_remote => Ok(None),
        (Some(_), Some(owner)) => Err(AppError::invalid(format!(
            "Сохранённый ключ относится к {owner}. Добавьте ключ для {origin} в настройках"
        ))),
        (Some(k), None) => {
            store.kv_set(KEY_ORIGIN, &origin)?;
            Ok(Some(k))
        }
    }
}

/// Build the configured client, or explain what is missing.
///
/// The API key is sent only to the origin it was saved for and never to
/// presets that need no key, so switching providers (or pointing at a local
/// server) can't leak it elsewhere.
pub fn client_from_settings(s: &Settings, store: &Store) -> AppResult<OpenAiCompatible> {
    if s.local_mode()
        && (!matches!(s.provider.preset.as_str(), "ollama" | "lmstudio" | "custom")
            || !is_loopback_url(&s.provider.effective_base_url()))
    {
        return Err(AppError::invalid("Локальный режим требует адрес модели на этом компьютере, например http://localhost:11434/v1"));
    }
    if s.provider.mode == "own"
        && matches!(
            s.provider.preset.as_str(),
            "auto" | "jarvis-cloud" | "ollama" | "lmstudio"
        )
    {
        return Err(AppError::invalid(
            "Выберите провайдера для режима «Свой аккаунт»",
        ));
    }
    if s.provider.preset == "auto" {
        let key = gemini::key();
        let preset = settings::preset(auto_preset(key.is_some()));
        return Ok(OpenAiCompatible::new(
            preset.base_url.into(),
            key,
            preset.default_model.into(),
            false,
            s.provider.temperature,
        ));
    }
    let preset = settings::preset(&s.provider.preset);
    let base_url = s.provider.effective_base_url();
    if base_url.is_empty() {
        return Err(AppError::invalid(
            "Укажите адрес API провайдера в настройках",
        ));
    }
    if s.provider.model.trim().is_empty() {
        return Err(AppError::invalid("Укажите модель в настройках"));
    }
    if preset.id == "deepseek" && s.provider.mode != "own" && s.provider.base_url.trim().is_empty()
    {
        let (key, _) = llm_key_binding(store)?;
        if key.is_none() {
            // DeepSeek without an own key (installs from before Jarvis
            // Cloud): the same model through the cloud.
            return Ok(OpenAiCompatible::new(
                crate::cloud::API.into(),
                None,
                settings::preset("jarvis-cloud").default_model.into(),
                false,
                s.provider.temperature,
            ));
        }
    }
    let key = resolve_key_for_url(&s.provider.preset, &base_url, store, true)?;
    Ok(OpenAiCompatible::new(
        base_url,
        key,
        s.provider.model.trim().to_string(),
        preset.dashscope,
        s.provider.temperature,
    ))
}

fn auto_preset(has_gemini_key: bool) -> &'static str {
    if has_gemini_key {
        "gemini"
    } else {
        "jarvis-cloud"
    }
}

pub fn use_auto_provider(s: &mut Settings) {
    if s.provider.mode.is_empty() {
        s.provider = settings::ProviderSettings {
            temperature: s.provider.temperature,
            ..Default::default()
        };
    }
}

/// Whether a failed request means the model can't serve right now (limit,
/// key, balance, provider down, model gone), so a backup model should take
/// the step. Cancels and request problems a backup wouldn't fix are not.
pub fn unavailable(e: &AppError) -> bool {
    match e {
        AppError::RateLimited(_)
        | AppError::CloudLimit { .. }
        | AppError::CloudPaid(_)
        | AppError::Network(_)
        | AppError::Timeout(_) => true,
        AppError::Provider(m) => {
            let m = m.to_lowercase();
            [
                "ключ",
                "временно",
                "средств",
                "лимит",
                "не найдены",
                "недоступ",
                "high demand",
                "quota",
                "exhausted",
                "overloaded",
                "429",
                "rate limit",
            ]
            .iter()
            .any(|k| m.contains(k))
        }
        _ => false,
    }
}

pub(crate) fn can_fallback(s: &Settings, client: &OpenAiCompatible, error: &AppError) -> bool {
    unavailable(error)
        || (s.provider.preset == "auto"
            && gemini::is_gemini_url(&client.base_url)
            && matches!(error, AppError::Provider(_) | AppError::Unsupported(_)))
}

pub(crate) fn gemini_vision_client(
    active: &OpenAiCompatible,
    vision_model: &str,
) -> Option<OpenAiCompatible> {
    gemini::is_gemini_url(&active.base_url).then(|| {
        if vision_model.is_empty() {
            active.clone()
        } else {
            active.with_model(vision_model)
        }
    })
}

/// Services whose every model takes pictures: a request about the screen can
/// start with one already attached.
pub fn sees_pictures(base_url: &str) -> bool {
    gemini::is_gemini_url(base_url)
        || chatgpt::is_chatgpt_url(base_url)
        || antigravity::is_antigravity_url(base_url)
        || anthropic::is_anthropic_url(base_url)
}

pub(crate) fn vision_model(settings: &Settings) -> &str {
    if settings.provider.preset == "auto" {
        ""
    } else {
        settings.provider.vision_model.trim()
    }
}

fn is_cloud_without_plan(c: &OpenAiCompatible) -> bool {
    crate::cloud::is_cloud(&c.base_url) && crate::cloud::known_unpaid()
}

/// What to tell when every model has failed. A backup that needs a subscription
/// says nothing about why the user's own model did not answer.
pub(crate) fn worth_telling(first: Option<AppError>, last: AppError) -> AppError {
    match (first, last) {
        (Some(first), AppError::CloudPaid(_)) => first,
        (_, last) => last,
    }
}

/// Clients for the backup models in `s.provider.fallbacks`, in order:
/// each built like the main one (so keys stay bound to their origins),
/// skipping the ones that can't be built and the main model itself.
pub fn fallback_clients(
    s: &Settings,
    store: &Store,
    primary: &OpenAiCompatible,
) -> Vec<(String, OpenAiCompatible)> {
    let mut out: Vec<(String, OpenAiCompatible)> = Vec::new();
    if s.local_mode() {
        return out;
    }
    let compact_offline = settings::is_compact_offline_model(&primary.model);
    if s.provider.preset == "auto" {
        let cloud = settings::preset("jarvis-cloud");
        if !compact_offline && primary.base_url != cloud.base_url && !crate::cloud::known_unpaid() {
            let client = OpenAiCompatible::new(
                cloud.base_url.into(),
                None,
                cloud.default_model.into(),
                false,
                s.provider.temperature,
            );
            out.push(("Jarvis Cloud".into(), client));
        }
        return out;
    }
    for fb in s.provider.fallbacks.iter().take(3) {
        let preset = settings::preset(&fb.preset);
        if preset.id != fb.preset {
            continue;
        }
        let model = if fb.model.trim().is_empty() {
            preset.default_model.to_string()
        } else {
            fb.model.trim().to_string()
        };
        if model.is_empty() {
            continue;
        }
        let mut alt = s.clone();
        if matches!(s.provider.mode.as_str(), "own" | "cloud")
            && matches!(preset.id, "jarvis-cloud" | "auto")
        {
            continue;
        }
        if matches!(preset.id, "ollama" | "lmstudio") {
            alt.provider.mode.clear();
        } else if s.provider.mode == "cloud" {
            alt.provider.mode = "own".into();
        }
        alt.provider.preset = preset.id.to_string();
        // The main provider's own URL override applies to its other models.
        alt.provider.base_url = if preset.id == s.provider.preset {
            s.provider.base_url.clone()
        } else {
            String::new()
        };
        alt.provider.model = model.clone();
        alt.provider.vision_model = String::new();
        if compact_offline && !is_local_url(&alt.provider.effective_base_url()) {
            continue;
        }
        let Ok(c) = client_from_settings(&alt, store) else {
            continue;
        };
        if is_cloud_without_plan(&c)
            || (c.base_url == primary.base_url && c.model == primary.model)
            || out
                .iter()
                .any(|(_, o)| o.base_url == c.base_url && o.model == c.model)
        {
            continue;
        }
        let label = preset
            .label
            .split(['—', '('])
            .next()
            .unwrap_or(preset.label)
            .trim()
            .to_string();
        out.push((format!("{label}: {model}"), c));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{origin_of, read_key_binding, replace_key_binding, AppError, Store};

    #[test]
    fn rejected_key_replacement_preserves_previous_key_and_origin() {
        let store = Store::in_memory().unwrap();
        let vault = std::cell::RefCell::new(std::collections::HashMap::<String, String>::new());
        let write = |slot: &str, key: &str| {
            vault.borrow_mut().insert(slot.into(), key.into());
            Ok(())
        };
        let delete = |slot: &str| {
            vault.borrow_mut().remove(slot);
            Ok(())
        };
        let read =
            || read_key_binding(&store, |slot| Ok(vault.borrow().get(slot).cloned())).unwrap();
        replace_key_binding(&store, "https://old.example/v1", "old", write, delete).unwrap();
        assert!(replace_key_binding(
            &store,
            "https://new.example/v1",
            "new",
            |_, _| Err(AppError::Storage("credential rejected".into())),
            delete
        )
        .is_err());
        assert_eq!(read(), (Some("old".into()), "https://old.example".into()));
        replace_key_binding(&store, "https://new.example/v1", "new", write, delete).unwrap();
        assert_eq!(read(), (Some("new".into()), "https://new.example".into()));
        assert_eq!(vault.borrow().len(), 1);
    }

    #[test]
    fn explicit_local_mode_rejects_remote_provider_and_backups() {
        let store = crate::store::Store::in_memory().unwrap();
        let mut settings = crate::store::settings::Settings::default();
        settings.provider.mode = "local".into();
        settings.provider.preset = "ollama".into();
        settings.provider.base_url = "http://remote.local:11434/v1".into();
        assert!(super::client_from_settings(&settings, &store).is_err());
        settings.provider.base_url = "http://[::1]:11434/v1".into();
        let primary = super::client_from_settings(&settings, &store).unwrap();
        assert!(super::fallback_clients(&settings, &store, &primary).is_empty());
        assert!(!super::is_loopback_url("https://localhost.example/v1"));
    }

    #[test]
    fn legacy_compact_ollama_only_allows_local_backups() {
        let store = Store::in_memory().unwrap();
        let mut settings = crate::store::settings::Settings::default();
        settings.provider.preset = "ollama".into();
        settings.provider.model = "jarvis-qwen3.5:2b".into();
        settings.provider.fallbacks = vec![
            crate::store::settings::FallbackModel {
                preset: "jarvis-cloud".into(),
                model: String::new(),
            },
            crate::store::settings::FallbackModel {
                preset: "ollama".into(),
                model: "qwen3.5:2b".into(),
            },
        ];
        let primary = super::client_from_settings(&settings, &store).unwrap();
        assert!(super::can_fallback(
            &settings,
            &primary,
            &AppError::Network("Ollama unavailable".into())
        ));
        let backups = super::fallback_clients(&settings, &store, &primary);
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].1.model, "qwen3.5:2b");
        assert!(super::is_local_url(&backups[0].1.base_url));
    }

    #[test]
    fn auto_uses_gemini_only_with_its_key() {
        assert_eq!(super::auto_preset(true), "gemini");
        assert_eq!(super::auto_preset(false), "jarvis-cloud");
        let store = crate::store::Store::in_memory().unwrap();
        let settings = crate::store::settings::Settings::default();
        let primary = super::OpenAiCompatible::new(
            super::gemini::OPENAI_BASE.into(),
            None,
            "gemini-3.1-flash-lite".into(),
            false,
            0.3,
        );
        let backups = super::fallback_clients(&settings, &store, &primary);
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].1.base_url, crate::cloud::API);
        assert!(super::fallback_clients(&settings, &store, &backups[0].1).is_empty());
        let bad_schema =
            crate::error::AppError::Provider("Запрос отклонён (HTTP 400): invalid schema".into());
        assert!(super::can_fallback(&settings, &primary, &bad_schema));
        assert!(!super::can_fallback(&settings, &backups[0].1, &bad_schema));
        assert!(!super::can_fallback(
            &settings,
            &primary,
            &crate::error::AppError::Cancelled
        ));
    }

    #[test]
    fn auto_ignores_a_stored_vision_model_override() {
        let mut settings = crate::store::settings::Settings::default();
        settings.provider.vision_model = " qwen-vl ".into();
        assert_eq!(super::vision_model(&settings), "");
        settings.provider.preset = "ollama".into();
        assert_eq!(super::vision_model(&settings), "qwen-vl");
    }

    #[test]
    fn crop_analysis_only_uses_the_active_gemini_client() {
        let client = |base: &str| {
            super::OpenAiCompatible::new(base.into(), None, "default".into(), false, 0.3)
        };
        assert!(
            super::gemini_vision_client(&client("http://localhost:11434/v1"), "local-vision")
                .is_none()
        );
        assert!(super::gemini_vision_client(&client(crate::cloud::API), "").is_none());
        let gemini = client(super::gemini::OPENAI_BASE);
        assert_eq!(
            super::gemini_vision_client(&gemini, "").unwrap().model,
            "default"
        );
        assert_eq!(
            super::gemini_vision_client(&gemini, "other").unwrap().model,
            "other"
        );
    }

    #[test]
    fn unavailable_errors_switch_to_a_backup() {
        use super::unavailable;
        use crate::error::AppError;
        assert!(unavailable(&AppError::RateLimited(20)));
        assert!(unavailable(&AppError::CloudLimit {
            message: "Дневной лимит Jarvis Cloud исчерпан.".into(),
            retry_after_secs: Some(3600),
        }));
        assert!(unavailable(&AppError::CloudPaid("По подписке.".into())));
        assert!(unavailable(&AppError::Provider(
            "Провайдер временно недоступен (HTTP 503)".into()
        )));
        assert!(unavailable(&AppError::Provider(
            "Провайдер отклонил API-ключ. Проверьте ключ".into()
        )));
        assert!(unavailable(&AppError::Provider(
            "Дневной лимит Jarvis Cloud исчерпан.".into()
        )));
        assert!(unavailable(&AppError::Network("reset".into())));
        assert!(!unavailable(&AppError::Cancelled));
        assert!(!unavailable(&AppError::Provider(
            "Модель «x» не поддерживает вызов инструментов".into()
        )));
    }

    #[test]
    fn a_backup_by_subscription_does_not_hide_the_first_error() {
        use super::worth_telling;
        use crate::error::AppError;
        let key = || AppError::Provider("Провайдер отклонил API-ключ".into());
        let paid = || AppError::CloudPaid("По подписке.".into());
        assert_eq!(worth_telling(Some(key()), paid()).code(), "provider");
        assert_eq!(worth_telling(None, paid()).code(), "jarvis_paid");
        assert_eq!(worth_telling(Some(paid()), key()).code(), "provider");
    }

    #[test]
    fn only_the_standard_local_ollama_endpoint_is_ollama() {
        assert!(super::is_ollama_url("http://localhost:11434/v1"));
        assert!(super::is_ollama_url("http://127.0.0.1:11434/v1"));
        assert!(!super::is_ollama_url("http://localhost:1234/v1"));
        assert!(!super::is_ollama_url("https://ollama.example.com:11434/v1"));
    }

    #[test]
    fn cloud_mode_resolves_non_cloud_fallbacks_and_skips_self_fallback() {
        let store = Store::in_memory().unwrap();
        let mut settings = crate::store::settings::Settings::default();
        settings.provider.mode = "cloud".into();
        settings.provider.preset = "jarvis-cloud".into();
        settings.provider.model = "deepseek-flash".into();
        settings.provider.fallbacks = vec![
            crate::store::settings::FallbackModel {
                preset: "jarvis-cloud".into(),
                model: "deepseek-flash".into(),
            },
            crate::store::settings::FallbackModel {
                preset: "auto".into(),
                model: String::new(),
            },
            crate::store::settings::FallbackModel {
                preset: "ollama".into(),
                model: "qwen3.5:2b".into(),
            },
        ];
        let primary = super::client_from_settings(&settings, &store).unwrap();
        let backups = super::fallback_clients(&settings, &store, &primary);
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].1.model, "qwen3.5:2b");
        assert!(super::is_local_url(&backups[0].1.base_url));
    }

    #[test]
    fn origins() {
        assert_eq!(
            origin_of("https://api.deepseek.com/v1"),
            "https://api.deepseek.com"
        );
        assert_eq!(
            origin_of("https://API.deepseek.com/v1/"),
            "https://api.deepseek.com"
        );
        assert_eq!(
            origin_of("http://localhost:11434/v1"),
            "http://localhost:11434"
        );
        assert_ne!(
            origin_of("https://api.openai.com/v1"),
            origin_of("https://api.deepseek.com/v1")
        );
    }
}
