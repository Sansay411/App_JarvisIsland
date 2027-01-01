//! IPC for the agent, settings, secrets, memories and history.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tokio_util::sync::CancellationToken;

use crate::agent::{Agent, AgentStatus, HistoryItem, SendResult};
use crate::ai::{
    self,
    types::{ChatMessage, Completion, Role},
};
use crate::error::{AppError, AppResult};
use crate::platform;
use crate::state::AppState;
use crate::store::{
    secrets,
    settings::{
        should_auto_open_onboarding, ProviderPreset, Settings, ONBOARDING_VERSION, PRESETS,
    },
    ConversationSearchHit, ConversationSummary, Memory, TaskRecord,
};

// ---------- agent ----------

#[tauri::command]
pub async fn agent_status(agent: State<'_, Arc<Agent>>) -> AppResult<AgentStatus> {
    let agent = agent.inner().clone();
    platform::blocking(move || Ok(agent.status())).await
}

#[tauri::command]
pub async fn agent_send(
    agent: State<'_, Arc<Agent>>,
    text: String,
    attachments: Vec<String>,
    turn_id: Option<uuid::Uuid>,
    display_text: Option<String>,
) -> AppResult<SendResult> {
    let agent = agent.inner().clone();
    platform::blocking(move || agent.send(text, attachments, turn_id, display_text)).await
}

#[tauri::command]
pub fn agent_cancel(agent: State<'_, Arc<Agent>>) {
    agent.cancel();
}

#[tauri::command]
pub fn agent_confirm(
    agent: State<'_, Arc<Agent>>,
    call_id: String,
    approved: bool,
) -> AppResult<()> {
    agent.confirm(&call_id, approved)
}

#[tauri::command]
pub async fn agent_new_conversation(agent: State<'_, Arc<Agent>>) -> AppResult<()> {
    let agent = agent.inner().clone();
    platform::blocking(move || agent.new_conversation()).await
}

#[tauri::command]
pub async fn agent_history(agent: State<'_, Arc<Agent>>) -> AppResult<Vec<HistoryItem>> {
    let agent = agent.inner().clone();
    platform::blocking(move || Ok(agent.history())).await
}

async fn set_full_control_in_store(
    store: Arc<crate::store::Store>,
    enabled: bool,
) -> AppResult<bool> {
    platform::blocking(move || {
        let mut settings = store.settings();
        settings.agent.full_control = enabled;
        store.save_settings(&settings)?;
        Ok(enabled)
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationsList {
    pub active_id: String,
    pub conversations: Vec<ConversationSummary>,
}

#[tauri::command]
pub async fn agent_conversations_list(
    state: State<'_, AppState>,
    agent: State<'_, Arc<Agent>>,
    limit: Option<u32>,
) -> AppResult<ConversationsList> {
    let store = state.store.clone();
    let agent = agent.inner().clone();
    let limit = limit.unwrap_or(50);
    platform::blocking(move || {
        let active_id = agent.conversation_id();
        let conversations = store.list_conversations(limit)?;
        Ok(ConversationsList {
            active_id,
            conversations,
        })
    })
    .await
}

#[tauri::command]
pub async fn agent_conversations_search(
    state: State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> AppResult<Vec<ConversationSearchHit>> {
    let store = state.store.clone();
    let limit = limit.unwrap_or(30);
    platform::blocking(move || store.search_conversations(&query, limit)).await
}

#[tauri::command]
pub async fn agent_conversation_switch(
    state: State<'_, AppState>,
    agent: State<'_, Arc<Agent>>,
    id: String,
) -> AppResult<Vec<HistoryItem>> {
    let store = state.store.clone();
    let agent = agent.inner().clone();
    platform::blocking(move || {
        if !store.conversation_exists(&id)? {
            return Err(AppError::not_found("Разговор не найден"));
        }
        agent.use_conversation(id)?;
        Ok(agent.history())
    })
    .await
}

#[tauri::command]
pub async fn agent_conversation_rename(
    state: State<'_, AppState>,
    id: String,
    title: String,
) -> AppResult<()> {
    let store = state.store.clone();
    platform::blocking(move || {
        if !store.rename_conversation(&id, &title)? {
            return Err(AppError::not_found("Разговор не найден"));
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn agent_conversation_delete(
    agent: State<'_, Arc<Agent>>,
    id: String,
) -> AppResult<Option<String>> {
    let agent = agent.inner().clone();
    platform::blocking(move || agent.delete_conversation(&id)).await
}

#[tauri::command]
pub async fn agent_conversation_export(
    agent: State<'_, Arc<Agent>>,
    id: Option<String>,
) -> AppResult<String> {
    let agent = agent.inner().clone();
    platform::blocking(move || agent.export_conversation_markdown(id.as_deref())).await
}

#[tauri::command]
pub async fn agent_set_full_control(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> AppResult<bool> {
    let enabled = set_full_control_in_store(state.store.clone(), enabled).await?;
    let _ = app.emit("settings:changed", ());
    Ok(enabled)
}

// ---------- settings ----------

static SECRET_EDIT: parking_lot::Mutex<()> = parking_lot::const_mutex(());

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub settings: Settings,
    pub presets: &'static [ProviderPreset],
    pub has_llm_key: bool,
    pub llm_key_matches_origin: bool,
    pub llm_key_origin: String,
    pub has_gemini_key: bool,
    /// Claude Console key.
    pub has_anthropic_key: bool,
    /// Claude Code is installed: coding tasks can go there.
    pub has_claude_code: bool,
    pub gemini_usage: Option<crate::voice::gemini_live::Usage>,
    pub log_path: Option<String>,
    pub data_path: Option<String>,
    pub app_version: String,
    pub os_info: String,
}

#[tauri::command]
pub async fn settings_get(app: AppHandle, state: State<'_, AppState>) -> AppResult<SettingsView> {
    let store = state.store.clone();
    platform::blocking(move || Ok(settings_view(&app, &store))).await
}

#[tauri::command]
pub async fn settings_read(state: State<'_, AppState>) -> AppResult<Settings> {
    let store = state.store.clone();
    platform::blocking(move || Ok(store.settings())).await
}

fn settings_view(app: &AppHandle, store: &crate::store::Store) -> SettingsView {
    let settings = store.settings();
    let (llm_key, key_origin) = ai::llm_key_binding(store).unwrap_or_default();
    let has_llm_key = llm_key.is_some();
    let active_origin = ai::origin_of(&settings.provider.effective_base_url());
    let llm_key_matches_origin =
        has_llm_key && (key_origin.is_empty() || key_origin == active_origin);
    let log_file = crate::logging::log_file_path().map(|p| p.display().to_string());
    SettingsView {
        settings,
        presets: PRESETS,
        has_llm_key,
        llm_key_matches_origin,
        llm_key_origin: key_origin,
        has_gemini_key: crate::ai::gemini::configured(),
        has_anthropic_key: crate::ai::anthropic::configured(),
        has_claude_code: crate::tools::claude_exe().is_some(),
        gemini_usage: app
            .state::<Arc<crate::voice::VoiceManager>>()
            .gemini_usage
            .lock()
            .clone(),
        log_path: log_file,
        data_path: app
            .path()
            .app_local_data_dir()
            .ok()
            .map(|p| p.display().to_string()),
        app_version: app.package_info().version.to_string(),
        os_info: crate::support::os_info_string(),
    }
}

#[tauri::command]
pub async fn settings_save(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> AppResult<()> {
    let store = state.store.clone();
    platform::blocking(move || save_settings(app, &store, settings)).await
}

fn voice_refresh_needed(old: &Settings, settings: &Settings) -> bool {
    serde_json::to_value(&old.voice).ok() != serde_json::to_value(&settings.voice).ok()
        || old.persona.address != settings.persona.address
        || old.local_speech_only() != settings.local_speech_only()
        || old.provider.mode != settings.provider.mode
}

fn live_voice_restart_needed(old: &Settings, settings: &Settings) -> bool {
    matches!(settings.voice.engine.as_str(), "auto" | "gemini-live")
        && (old.voice.live_model != settings.voice.live_model
            || old.voice.live_voice != settings.voice.live_voice)
}

fn validate_settings_for_save(settings: &Settings) -> AppResult<()> {
    if settings.local_mode() {
        if !ai::is_loopback_url(&settings.provider.effective_base_url()) {
            return Err(AppError::invalid(
                "Для локального режима укажите адрес модели на этом компьютере",
            ));
        }
        if settings.provider.model.trim().is_empty() {
            return Err(AppError::invalid(
                "Выберите модель для ответов в разделе «Режим работы»",
            ));
        }
    }
    Ok(())
}

fn save_settings(
    app: AppHandle,
    store: &crate::store::Store,
    mut settings: Settings,
) -> AppResult<()> {
    static SETTINGS_EDIT: parking_lot::Mutex<()> = parking_lot::const_mutex(());
    let _edit = SETTINGS_EDIT.lock();
    let old = store.settings();
    settings.apply_mode();
    validate_settings_for_save(&settings)?;
    if old.launch_at_startup != settings.launch_at_startup {
        crate::sync_autostart(&app, settings.launch_at_startup)
            .map_err(|e| AppError::platform(format!("Автозапуск: {e}")))?;
    }
    store.save_settings(&settings)?;
    if settings.local_speech_only() && !old.local_speech_only() {
        app.state::<Arc<crate::voice::VoiceManager>>()
            .stop_speaking();
    }
    if old.shortcuts.workspace != settings.shortcuts.workspace
        || old.shortcuts.voice != settings.shortcuts.voice
        || old.shortcuts.clipboard != settings.shortcuts.clipboard
        || old.shortcuts.area != settings.shortcuts.area
        || !crate::shortcuts::problems().is_empty()
    {
        crate::shortcuts::apply(&app, &settings.shortcuts);
    }
    crate::learn::set_enabled(settings.agent.self_learning);
    app.state::<Arc<crate::area::AreaManager>>()
        .sync_settings(&settings);
    if settings.clipboard.max_items < old.clipboard.max_items
        || settings.clipboard.keep_days < old.clipboard.keep_days
    {
        app.state::<Arc<crate::clips::Clips>>().prune_now();
    }
    if settings.provider.preset == "chatgpt" && old.provider.preset != "chatgpt" {
        tauri::async_runtime::spawn(ai::chatgpt::warm_up());
    }
    if settings.provider.preset == "antigravity" && old.provider.preset != "antigravity" {
        tauri::async_runtime::spawn(ai::antigravity::warm_up());
    }
    let voice_changed = voice_refresh_needed(&old, &settings);
    let _ = app.emit("settings:changed", ());
    if voice_changed {
        app.state::<Arc<crate::voice::VoiceManager>>()
            .apply_edited_settings(
                live_voice_restart_needed(&old, &settings)
                    || old.provider.mode != settings.provider.mode,
            );
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SecretKind {
    Llm,
    /// Google AI Studio key: the Gemini chat preset and Gemini Live.
    Gemini,
    /// Claude Console key: the Claude chat preset.
    Anthropic,
}

fn target(kind: &SecretKind) -> &'static str {
    match kind {
        SecretKind::Llm => secrets::LLM_API_KEY,
        SecretKind::Gemini => secrets::GEMINI_KEY,
        SecretKind::Anthropic => secrets::ANTHROPIC_KEY,
    }
}

/// `base_url`: the API address shown in Settings when the key is saved; the
/// LLM key is bound to its origin and never sent anywhere else.
#[tauri::command]
pub async fn secret_set(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: SecretKind,
    value: String,
    base_url: Option<String>,
) -> AppResult<()> {
    let store = state.store.clone();
    platform::blocking(move || save_secret(&app, &store, kind, &value, base_url)).await
}

fn save_secret(
    app: &AppHandle,
    store: &crate::store::Store,
    kind: SecretKind,
    value: &str,
    base_url: Option<String>,
) -> AppResult<()> {
    let _edit = SECRET_EDIT.lock();
    let v = value.trim();
    if v.is_empty() {
        return Err(AppError::invalid("Пустой ключ"));
    }
    if matches!(kind, SecretKind::Llm) {
        let url = base_url
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| store.settings().provider.effective_base_url());
        if url.trim().is_empty() {
            return Err(AppError::invalid("Сначала укажите адрес API провайдера"));
        }
        ai::save_llm_key(store, &url, v)?;
    } else {
        secrets::set(target(&kind), v)?;
    }
    let _ = app.emit("settings:changed", ());
    Ok(())
}

#[tauri::command]
pub async fn secret_clear(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: SecretKind,
) -> AppResult<()> {
    let store = state.store.clone();
    platform::blocking(move || clear_secret(&app, &store, kind)).await
}

fn clear_secret(app: &AppHandle, store: &crate::store::Store, kind: SecretKind) -> AppResult<()> {
    let _edit = SECRET_EDIT.lock();
    if matches!(kind, SecretKind::Llm) {
        ai::clear_llm_key(store)?;
    } else {
        secrets::delete(target(&kind))?;
    }
    let _ = app.emit("settings:changed", ());
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTest {
    pub ok: bool,
    pub latency_ms: u64,
    pub model: String,
    pub reply: Option<String>,
}

/// Send a tiny request to verify endpoint, key and model.
#[tauri::command]
pub async fn provider_test(
    state: State<'_, AppState>,
    settings: Option<Settings>,
) -> AppResult<ProviderTest> {
    let mut settings = settings.unwrap_or_else(|| state.store.settings());
    settings.apply_mode();
    let client = ai::client_from_settings(&settings, &state.store)?;
    let started = Instant::now();
    let cancel = tokio_util::sync::CancellationToken::new();
    let msgs = vec![ChatMessage::text(
        Role::User,
        "Ответь одним словом: «готов».",
    )];
    let gemini = ai::gemini::is_gemini_url(&client.base_url);
    let budget = if gemini { 256 } else { 16 };
    let c = client
        .complete(&msgs, &[], &cancel, Some(budget), |_| {})
        .await?;
    Ok(ProviderTest {
        ok: true,
        latency_ms: started.elapsed().as_millis() as u64,
        model: client.model.clone(),
        reply: provider_probe_reply(&c, !gemini)?,
    })
}

fn provider_probe_reply(completion: &Completion, allow_length: bool) -> AppResult<Option<String>> {
    let reply = completion.message.joined_text();
    if !reply.trim().is_empty() {
        return Ok(Some(reply.chars().take(80).collect()));
    }
    if allow_length && completion.finish_reason.as_deref() == Some("length") {
        return Ok(None);
    }
    Err(AppError::Provider(
        "Модель не вернула текст в ответ на проверочный запрос".into(),
    ))
}

fn effective_probe_url(preset: &str, base_url: &str) -> String {
    let trimmed = base_url.trim();
    if trimmed.is_empty() {
        crate::store::settings::preset(preset).base_url.to_string()
    } else {
        trimmed.trim_end_matches('/').to_string()
    }
}

/// Probe a local or custom model for vision, tool-calling, and context window.
#[tauri::command]
pub async fn model_probe(
    state: State<'_, AppState>,
    agent: State<'_, Arc<Agent>>,
    preset: String,
    base_url: String,
    model: String,
    active: Option<bool>,
    refresh: Option<bool>,
) -> AppResult<ai::probe::ModelProbe> {
    let url = effective_probe_url(&preset, &base_url);
    ai::probe::probe_model(
        &state,
        agent.registry(),
        &preset,
        &url,
        &model,
        active.unwrap_or(false),
        refresh.unwrap_or(false),
    )
    .await
}

/// List models exposed by a local or custom OpenAI-compatible server.
#[tauri::command]
pub async fn models_list(
    state: State<'_, AppState>,
    agent: State<'_, Arc<Agent>>,
    preset: String,
    base_url: String,
) -> AppResult<ai::probe::ModelsListResult> {
    let url = effective_probe_url(&preset, &base_url);
    if preset == "ollama" {
        ai::probe::ensure_ollama_running(&ai::probe::native_api_root(&url)).await;
    }
    ai::probe::list_models(&state, agent.registry(), &preset, &url).await
}

// ---------- ChatGPT account ----------

/// Whether ChatGPT is connected on this computer, its plan and limits.
#[tauri::command]
pub async fn chatgpt_account() -> AppResult<ai::chatgpt::Account> {
    Ok(ai::chatgpt::account().await)
}

/// Opens OpenAI's sign-in page and returns once the user is done there.
#[tauri::command]
pub async fn chatgpt_login(app: AppHandle) -> AppResult<ai::chatgpt::Account> {
    ai::chatgpt::login(|url| crate::platform::apps::shell_open(&url, None, None)).await?;
    let _ = app.emit("settings:changed", ());
    Ok(ai::chatgpt::account().await)
}

#[tauri::command]
pub async fn chatgpt_login_cancel() -> AppResult<()> {
    ai::chatgpt::cancel_login();
    Ok(())
}

/// Signs Codex on this computer out of ChatGPT.
#[tauri::command]
pub async fn chatgpt_logout(app: AppHandle) -> AppResult<()> {
    ai::chatgpt::logout().await?;
    let _ = app.emit("settings:changed", ());
    Ok(())
}

// ---------- Google account, through Antigravity ----------

/// Whether Gemini is connected by account on this computer, its plan and limits.
#[tauri::command]
pub async fn antigravity_account() -> AppResult<ai::chatgpt::Account> {
    Ok(ai::antigravity::account().await)
}

/// Antigravity opens Google's sign-in page; returns once the user is done there.
#[tauri::command]
pub async fn antigravity_login(app: AppHandle) -> AppResult<ai::chatgpt::Account> {
    ai::antigravity::login().await?;
    let _ = app.emit("settings:changed", ());
    Ok(ai::antigravity::account().await)
}

#[tauri::command]
pub async fn antigravity_login_cancel() -> AppResult<()> {
    ai::antigravity::cancel_login();
    Ok(())
}

/// Signs Antigravity CLI on this computer out of Google.
#[tauri::command]
pub async fn antigravity_logout(app: AppHandle) -> AppResult<()> {
    ai::antigravity::logout().await?;
    let _ = app.emit("settings:changed", ());
    Ok(())
}

/// The Jarvis Cloud plan of this computer and today's use of it.
#[tauri::command]
pub async fn cloud_status() -> AppResult<crate::cloud::CloudStatus> {
    crate::cloud::status().await
}

/// Opens Jarvis Cloud on this computer with an access code from the bot.
#[tauri::command]
pub async fn cloud_activate(code: String) -> AppResult<crate::cloud::CloudStatus> {
    crate::cloud::activate(code.trim()).await
}

// ---------- Ollama model downloads ----------

pub const EVT_OLLAMA_PULL: &str = "ollama:pull";
static OLLAMA_PULL: LazyLock<Mutex<Option<CancellationToken>>> = LazyLock::new(|| Mutex::new(None));

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaPullEvent {
    pub model: String,
    pub status: String,
    pub done: u64,
    pub total: u64,
    pub state: &'static str,
    pub error: Option<String>,
}

fn emit_pull(
    app: &AppHandle,
    model: &str,
    status: impl Into<String>,
    done: u64,
    total: u64,
    state: &'static str,
    error: Option<String>,
) {
    let _ = app.emit(
        EVT_OLLAMA_PULL,
        OllamaPullEvent {
            model: model.into(),
            status: status.into(),
            done,
            total,
            state,
            error,
        },
    );
}

async fn ensure_ollama_running_cancellable(
    root: &str,
    cancel: &CancellationToken,
) -> AppResult<()> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(AppError::Cancelled),
        _ = ai::probe::ensure_ollama_running(root) => Ok(()),
    }
}

fn pull_line_value(line: &[u8]) -> Option<Value> {
    let line = std::str::from_utf8(line).ok()?.trim();
    if line.is_empty() {
        return None;
    }
    serde_json::from_str(line).ok()
}

async fn cancel_prepare(root: &str, target: &str) -> AppError {
    let _ = ai::openai::http_client()
        .delete(format!("{root}/api/delete"))
        .timeout(Duration::from_secs(5))
        .json(&json!({ "model": target }))
        .send()
        .await;
    AppError::Cancelled
}

async fn finish_ollama_pull<T>(
    work: impl std::future::Future<Output = AppResult<T>>,
    emit: impl FnOnce(&str, &'static str, Option<String>),
) -> AppResult<T> {
    let result = work.await;
    match &result {
        Ok(_) => emit("Готово", "done", None),
        Err(AppError::Cancelled) => emit("Отменено", "cancelled", None),
        Err(e) => emit("Ошибка", "error", Some(e.to_string())),
    }
    result
}

fn emit_pull_finished(
    app: &AppHandle,
    model: &str,
    status: &str,
    state: &'static str,
    error: Option<String>,
) {
    let mut current = OLLAMA_PULL.lock();
    *current = None;
    emit_pull(app, model, status, 0, 0, state, error);
}

#[tauri::command]
pub fn ollama_pull_cancel() {
    if let Some(token) = OLLAMA_PULL.lock().as_ref() {
        token.cancel();
    }
}

#[tauri::command]
pub async fn ollama_open_download() -> AppResult<()> {
    crate::platform::blocking(|| {
        crate::platform::apps::shell_open("https://ollama.com/download", None, None)
    })
    .await
}

async fn check_prepared_model_starts(root: &str, target: &str) -> Result<(), String> {
    let check = ai::openai::http_client()
        .post(format!("{root}/v1/chat/completions"))
        .json(&json!({
            "model": target,
            "messages": [{"role": "user", "content": "Ответь одним словом: готово"}],
            "stream": false,
            "max_tokens": 8,
            "temperature": 0,
            "reasoning_effort": "none"
        }))
        .send();
    match tokio::time::timeout(Duration::from_secs(120), check).await {
        Ok(Ok(response)) if response.status().is_success() => Ok(()),
        Ok(Ok(response)) => {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            Err(serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| {
                    v.get("error").and_then(|e| {
                        e.get("message")
                            .or(Some(e))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                })
                .unwrap_or_else(|| format!("Ollama ответила HTTP {status}")))
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("модель не ответила за 120 секунд".into()),
    }
}

async fn prepared_model_exists(
    cancel: &CancellationToken,
    timeout: Duration,
    show: impl std::future::Future<Output = reqwest::Result<reqwest::StatusCode>>,
) -> AppResult<bool> {
    let status = await_pull(cancel, timeout, show).await??;
    if status.is_success() {
        Ok(true)
    } else if status == reqwest::StatusCode::NOT_FOUND {
        Ok(false)
    } else {
        Err(AppError::Network(format!(
            "Не удалось проверить установленную модель: HTTP {status}"
        )))
    }
}

/// Pull a base Ollama model and create JARVIS's derived variant with the
/// larger context the desktop agent needs. The derived model reuses the same
/// weights, so this costs only a few megabytes of metadata after the base pull.
#[tauri::command]
pub async fn ollama_prepare(
    app: AppHandle,
    base_url: String,
    model: String,
    target: String,
    num_ctx: Option<u32>,
) -> AppResult<String> {
    let model = model.trim().to_string();
    let target = target.trim().to_string();
    if model.is_empty() || target.is_empty() {
        return Err(AppError::invalid("Укажите модель для скачивания"));
    }
    if target == model {
        return Err(AppError::invalid(
            "Имя локальной модели JARVIS должно отличаться от базовой",
        ));
    }
    if !crate::store::settings::is_compact_offline_model(&target) {
        return Err(AppError::invalid(
            "Автоматическая установка предназначена только для офлайн-моделей JARVIS",
        ));
    }
    let base = if base_url.trim().is_empty() {
        "http://localhost:11434/v1"
    } else {
        base_url.trim()
    };
    let root = ai::probe::native_api_root(base);
    if !crate::ai::is_local_url(&root) {
        return Err(AppError::invalid(
            "Скачивание доступно только на локальном сервере Ollama",
        ));
    }
    let cancel = {
        let mut current = OLLAMA_PULL.lock();
        if current.is_some() {
            return Err(AppError::invalid("Модель уже скачивается"));
        }
        let token = CancellationToken::new();
        *current = Some(token.clone());
        token
    };

    emit_pull(&app, &target, "Подключаюсь…", 0, 0, "downloading", None);
    finish_ollama_pull(
        async {
            ensure_ollama_running_cancellable(&root, &cancel).await?;
            // Reuse an already prepared JARVIS model instead of overwriting it:
            // deleting a model that existed before this command would destroy user data.
            let existing = prepared_model_exists(&cancel, Duration::from_secs(10), async {
                ai::openai::http_client()
                    .post(format!("{root}/api/show"))
                    .json(&json!({ "model": target }))
                    .send()
                    .await
                    .map(|r| r.status())
            })
            .await?;
            if existing {
                emit_pull(&app, &target, "Проверяю запуск…", 0, 0, "downloading", None);
                let checked = tokio::select! {
                    _ = cancel.cancelled() => return Err(AppError::Cancelled),
                    r = check_prepared_model_starts(&root, &target) => r,
                };
                match checked {
                    Ok(()) => return Ok(target.clone()),
                    Err(_) => {
                        // A partial or stale JARVIS-managed derivative is cheap to
                        // recreate: its weights remain shared with the base model.
                        let _ = ai::openai::http_client()
                            .delete(format!("{root}/api/delete"))
                            .timeout(Duration::from_secs(5))
                            .json(&json!({ "model": target }))
                            .send()
                            .await;
                    }
                }
            }
            pull_ollama_model(&app, &root, &model, &target, &cancel).await?;
            if cancel.is_cancelled() {
                return Err(AppError::Cancelled);
            }
            emit_pull(
                &app,
                &target,
                "Настраиваю контекст…",
                0,
                0,
                "downloading",
                None,
            );
            let create = ai::openai::http_client()
                .post(format!("{root}/api/create"))
                .timeout(Duration::from_secs(120))
                .json(&json!({
                    "model": target,
                    "from": model,
                    "parameters": {
                        "num_ctx": num_ctx.unwrap_or(16_384).clamp(8_192, 32_768),
                        "temperature": 0.3
                    },
                    "stream": false
                }))
                .send();
            let response = tokio::select! {
                _ = cancel.cancelled() => return Err(cancel_prepare(&root, &target).await),
                r = create => r.map_err(AppError::from)?,
            };
            let status = response.status();
            let body = tokio::select! {
                _ = cancel.cancelled() => return Err(cancel_prepare(&root, &target).await),
                r = response.text() => r?,
            };
            if !status.is_success() {
                let detail = serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_else(|| format!("Ollama ответила HTTP {status}"));
                return Err(AppError::Network(detail));
            }
            emit_pull(&app, &target, "Проверяю запуск…", 0, 0, "downloading", None);
            let checked = tokio::select! {
                _ = cancel.cancelled() => return Err(cancel_prepare(&root, &target).await),
                r = check_prepared_model_starts(&root, &target) => r,
            };
            let check_error = checked.err();
            if let Some(detail) = check_error {
                let _ = ai::openai::http_client()
                    .delete(format!("{root}/api/delete"))
                    .timeout(Duration::from_secs(5))
                    .json(&json!({ "model": target }))
                    .send()
                    .await;
                let detail = format!("Модель скачалась, но не запустилась: {detail}");
                return Err(AppError::Network(detail));
            }
            Ok(target.clone())
        },
        |status, state, error| emit_pull_finished(&app, &target, status, state, error),
    )
    .await
}

fn track_layer_progress(
    layers: &mut HashMap<String, (u64, u64)>,
    digest: &str,
    status: &str,
    done: u64,
    total: u64,
) -> (u64, u64) {
    let entry = layers.entry(digest.to_string()).or_insert((0, 0));
    entry.0 = entry.0.max(done);
    entry.1 = entry.1.max(total);
    let status_lower = status.to_lowercase();
    if (status_lower.contains("already exists") || status_lower.contains("using existing"))
        && entry.1 > 0
    {
        entry.0 = entry.1;
    }
    let aggregate_done = layers
        .values()
        .map(|(done, _)| *done)
        .fold(0, u64::saturating_add);
    let aggregate_total = layers
        .values()
        .map(|(_, total)| *total)
        .fold(0, u64::saturating_add);
    if aggregate_total > 0 {
        (aggregate_done.min(aggregate_total), aggregate_total)
    } else {
        (done, total)
    }
}

async fn await_pull<T>(
    cancel: &CancellationToken,
    timeout: Duration,
    work: impl std::future::Future<Output = T>,
) -> AppResult<T> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(AppError::Cancelled),
        result = tokio::time::timeout(timeout, work) => result
            .map_err(|_| AppError::Timeout("Ollama не прислала данные вовремя".into())),
    }
}

async fn pull_ollama_model(
    app: &AppHandle,
    root: &str,
    model: &str,
    event_model: &str,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let request = ai::openai::http_client()
        .post(format!("{root}/api/pull"))
        .json(&json!({ "model": model, "stream": true }))
        .send();
    let response = await_pull(cancel, Duration::from_secs(60), request).await??;
    let status = response.status();
    if !status.is_success() {
        let body = await_pull(cancel, Duration::from_secs(10), response.text())
            .await?
            .unwrap_or_default();
        let detail = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| format!("Ollama ответила HTTP {status}"));
        return Err(AppError::Network(detail));
    }

    let mut stream = response.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut last_percent = None::<u64>;
    // Ollama reports every layer independently. Aggregate them so the UI does
    // not jump backwards when another digest starts or finishes.
    let mut layers: HashMap<String, (u64, u64)> = HashMap::new();

    loop {
        let chunk = await_pull(cancel, Duration::from_secs(120), stream.next()).await?;
        let Some(chunk) = chunk else { break };
        let chunk = chunk.map_err(AppError::from)?;
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let Some(v) = pull_line_value(&line) else {
                continue;
            };
            if let Some(error) = v.get("error").and_then(Value::as_str) {
                let error = error.chars().take(240).collect::<String>();
                return Err(AppError::Network(error));
            }
            let status_text = v
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut done = v.get("completed").and_then(Value::as_u64).unwrap_or(0);
            let mut total = v.get("total").and_then(Value::as_u64).unwrap_or(0);
            if let Some(digest) = v.get("digest").and_then(Value::as_str) {
                (done, total) =
                    track_layer_progress(&mut layers, digest, &status_text, done, total);
            }
            if !status_text.eq_ignore_ascii_case("success") {
                let percent = done.saturating_mul(100).checked_div(total).unwrap_or(0);
                if Some(percent) != last_percent || total == 0 {
                    emit_pull(
                        app,
                        event_model,
                        if status_text.is_empty() {
                            "Скачиваю…"
                        } else {
                            status_text.as_str()
                        },
                        done,
                        total,
                        "downloading",
                        None,
                    );
                    last_percent = Some(percent);
                }
            }
        }
    }

    if !buf.is_empty() {
        if let Some(v) = pull_line_value(&buf) {
            if let Some(error) = v.get("error").and_then(Value::as_str) {
                let error = error.chars().take(240).collect::<String>();
                return Err(AppError::Network(error));
            }
        }
    }
    if cancel.is_cancelled() {
        return Err(AppError::Cancelled);
    }
    // Ollama sometimes ends an already-present pull without an explicit success line.
    Ok(())
}

// ---------- memory & history ----------

fn norm_memory(t: &str) -> String {
    t.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[tauri::command]
pub async fn memories_list(state: State<'_, AppState>) -> AppResult<Vec<Memory>> {
    let store = state.store.clone();
    platform::blocking(move || store.memories()).await
}

#[tauri::command]
pub async fn memory_add(state: State<'_, AppState>, text: String) -> AppResult<Memory> {
    let store = state.store.clone();
    platform::blocking(move || add_memory(&store, &text)).await
}

fn add_memory(store: &crate::store::Store, text: &str) -> AppResult<Memory> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid("Пустая заметка"));
    }
    let key = norm_memory(trimmed);
    let existing = store.memories()?;
    if let Some(known) = existing.into_iter().find(|m| norm_memory(&m.text) == key) {
        return Ok(known);
    }
    let id = store.add_memory(trimmed)?;
    store
        .memories()?
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| AppError::internal("Не удалось сохранить заметку"))
}

#[tauri::command]
pub async fn memory_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let store = state.store.clone();
    platform::blocking(move || store.delete_memory(id)).await
}

/// What JARVIS learned about working with the user (Settings → «Память»).
#[tauri::command]
pub async fn lessons_list(state: State<'_, AppState>) -> AppResult<Vec<crate::learn::Lesson>> {
    let store = state.store.clone();
    platform::blocking(move || crate::learn::list(&store)).await
}

#[tauri::command]
pub async fn lesson_delete(app: AppHandle, state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let store = state.store.clone();
    platform::blocking(move || {
        crate::learn::forget(&store, id)?;
        let _ = app.emit(crate::learn::EVT, ());
        Ok(())
    })
    .await
}

/// «Разобрать разговоры сейчас»: the daily review on demand. Returns how
/// many lessons and facts changed.
#[tauri::command]
pub async fn learn_reflect_now(app: AppHandle) -> AppResult<usize> {
    crate::learn::reflect::run_now(&app).await
}

#[tauri::command]
pub async fn history_clear(
    state: State<'_, AppState>,
    agent: State<'_, Arc<Agent>>,
) -> AppResult<()> {
    let store = state.store.clone();
    let agent = agent.inner().clone();
    platform::blocking(move || {
        store.clear_history()?;
        let _ = agent.new_conversation();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn tasks_recent(state: State<'_, AppState>) -> AppResult<Vec<TaskRecord>> {
    let store = state.store.clone();
    platform::blocking(move || store.recent_tasks(50)).await
}

#[tauri::command]
pub async fn open_url(url: String) -> AppResult<()> {
    let u = url.trim().to_string();
    let parsed = url::Url::parse(&u).map_err(|_| AppError::invalid("Некорректный адрес ссылки"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::PermissionDenied(
            "Разрешены только http/https ссылки".into(),
        ));
    }
    crate::platform::blocking(move || crate::platform::apps::shell_open(&u, None, None)).await
}

// ---------- windows ----------

const SETTINGS_SECTIONS: &[&str] = &[
    "general",
    "model",
    "voice",
    "persona",
    "behaviour",
    "mentor",
    "calendar",
    "telegram",
    "privacy",
    "memory",
    "skills",
    "widgets",
    "mcp",
];

fn normalize_settings_section(section: Option<&str>) -> Option<&'static str> {
    let candidate = section?.trim();
    if candidate.is_empty() {
        return None;
    }
    SETTINGS_SECTIONS
        .iter()
        .copied()
        .find(|id| id.eq_ignore_ascii_case(candidate))
}

#[cfg(test)]
fn settings_window_url(section: Option<&str>) -> String {
    match normalize_settings_section(section) {
        Some(id) => format!("index.html?section={id}"),
        None => "index.html".to_string(),
    }
}

#[tauri::command]
pub async fn settings_open(
    app: AppHandle,
    section: Option<String>,
    focus: Option<String>,
) -> AppResult<()> {
    let target = normalize_settings_section(section.as_deref());
    let focus = focus.filter(|s| !s.trim().is_empty());
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        w.show()?;
        w.set_focus()?;
        if target.is_some() || focus.is_some() {
            let _ = app.emit_to(
                "settings",
                "settings:navigate",
                serde_json::json!({ "section": target, "focus": focus }),
            );
        }
        return Ok(());
    }
    let mut query = Vec::new();
    if let Some(sec) = target {
        query.push(format!("section={sec}"));
    }
    if let Some(f) = focus {
        query.push(format!("focus={f}"));
    }
    let url = if query.is_empty() {
        "index.html".to_string()
    } else {
        format!("index.html?{}", query.join("&"))
    };
    WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App(url.into()))
        .title("JARVIS — настройки")
        .inner_size(960.0, 700.0)
        .min_inner_size(780.0, 560.0)
        .center()
        // No theme of its own: the page asks for the one of the computer.
        .background_color(tauri::webview::Color(8, 8, 10, 255))
        // Our own title band (TitleBar.tsx) in the page's colour; the
        // shadow keeps Windows' rounded corners and resize edges.
        .decorations(false)
        .shadow(true)
        .build()?;
    Ok(())
}

// ---------- welcome (onboarding) ----------

pub const WELCOME_LABEL: &str = "welcome";

static WELCOME_AUTO_CHECKED: AtomicBool = AtomicBool::new(false);
static WELCOME_HANDLED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WelcomeGreeting {
    pub title: String,
    pub sub: String,
    pub chat_line: String,
}

pub(crate) fn welcome_greeting(user_name: &str, address: &str, shortcut: &str) -> WelcomeGreeting {
    let name = user_name.trim();
    let vy = address == "vy";
    let key = if shortcut.trim().is_empty() {
        "Ctrl+Alt+J"
    } else {
        shortcut.trim()
    };
    let title = if name.is_empty() {
        "Приятно познакомиться!".to_string()
    } else if vy {
        format!("Рад знакомству, {name}!")
    } else {
        format!("Привет, {name}!")
    };
    let sub = format!("Я всё запомнил · чат по {key}");
    let chat_line = if name.is_empty() {
        if vy {
            format!("Приятно познакомиться! Я готов к работе — нажмите {key} или просто позовите меня, когда понадоблюсь.")
        } else {
            format!("Приятно познакомиться! Я готов к работе — нажми {key} или просто позови меня, когда понадоблюсь.")
        }
    } else if vy {
        format!("Рад знакомству, {name}! Я всё запомнил — нажмите {key} или просто позовите меня, когда понадоблюсь.")
    } else {
        format!("Привет, {name}! Я всё запомнил — нажми {key} или просто позови меня, когда понадоблюсь.")
    };
    WelcomeGreeting {
        title,
        sub,
        chat_line,
    }
}

pub fn open_welcome_window(app: &AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window(WELCOME_LABEL) {
        let _ = w.unminimize();
        w.show()?;
        w.set_focus()?;
        return Ok(());
    }
    WELCOME_HANDLED.store(false, Ordering::Release);
    WebviewWindowBuilder::new(app, WELCOME_LABEL, WebviewUrl::App("index.html".into()))
        .title("JARVIS — знакомство")
        .inner_size(640.0, 560.0)
        .min_inner_size(580.0, 520.0)
        .center()
        .theme(Some(tauri::Theme::Dark))
        .background_color(tauri::webview::Color(8, 8, 10, 255))
        .decorations(false)
        .shadow(true)
        .build()?;
    Ok(())
}

/// Open the first-run «Знакомство» window once per launch if the user has not
/// completed it, dismissed it fewer than 3 times, and has no existing name or
/// saved memories.
pub fn maybe_open_welcome(app: &AppHandle) {
    if WELCOME_AUTO_CHECKED.swap(true, Ordering::AcqRel) {
        return;
    }
    let state = app.state::<AppState>();
    let settings = state.store.settings();
    let memories_count = state.store.memories().map(|m| m.len()).unwrap_or(0);
    if !should_auto_open_onboarding(&settings, memories_count) {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(650)).await;
        if let Err(e) = open_welcome_window(&handle) {
            tracing::warn!("welcome window not opened: {e}");
        }
    });
}

fn persist_welcome_dismiss(store: &crate::store::Store) -> bool {
    let mut settings = store.settings();
    if settings.onboarding.done {
        return false;
    }
    settings.onboarding.dismissed_count = settings.onboarding.dismissed_count.saturating_add(1);
    if let Err(e) = store.save_settings(&settings) {
        tracing::warn!("onboarding dismiss not saved: {e}");
        false
    } else {
        true
    }
}

fn record_welcome_dismiss(app: &AppHandle, store: &crate::store::Store) {
    if WELCOME_HANDLED.swap(true, Ordering::AcqRel) {
        return;
    }
    if persist_welcome_dismiss(store) {
        let _ = app.emit("settings:changed", ());
    }
}

async fn dismiss_welcome_in_store(
    store: Arc<crate::store::Store>,
    handled: &AtomicBool,
) -> AppResult<bool> {
    if handled.swap(true, Ordering::AcqRel) {
        return Ok(false);
    }
    platform::blocking(move || Ok(persist_welcome_dismiss(&store))).await
}

async fn complete_welcome_in_store(
    store: Arc<crate::store::Store>,
    handled: &AtomicBool,
) -> AppResult<WelcomeGreeting> {
    handled.store(true, Ordering::Release);
    platform::blocking(move || {
        let mut settings = store.settings();
        settings.onboarding.done = true;
        settings.onboarding.version = ONBOARDING_VERSION;
        store.save_settings(&settings)?;
        Ok(welcome_greeting(
            &settings.persona.user_name,
            &settings.persona.address,
            &settings.shortcuts.workspace,
        ))
    })
    .await
}

pub fn on_welcome_destroyed(app: &AppHandle) {
    record_welcome_dismiss(app, &app.state::<AppState>().store);
}

#[tauri::command]
pub async fn welcome_open(app: AppHandle) -> AppResult<()> {
    open_welcome_window(&app)
}

#[tauri::command]
pub async fn welcome_dismiss(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    if dismiss_welcome_in_store(state.store.clone(), &WELCOME_HANDLED).await? {
        let _ = app.emit("settings:changed", ());
    }
    if let Some(w) = app.get_webview_window(WELCOME_LABEL) {
        let _ = w.close();
    }
    Ok(())
}

#[tauri::command]
pub async fn welcome_complete(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let greeting = complete_welcome_in_store(state.store.clone(), &WELCOME_HANDLED).await?;
    let _ = app.emit("settings:changed", ());

    let _ = app.emit_to(crate::platform::island::LABEL, "island:emote", "heart");
    let _ = app.emit_to(
        crate::platform::island::LABEL,
        "island:greet",
        serde_json::json!({ "title": greeting.title, "sub": greeting.sub }),
    );
    let agent = app.state::<Arc<Agent>>().inner().clone();
    let chat_line = greeting.chat_line;
    platform::blocking(move || {
        agent.post_report(chat_line, true);
        Ok(())
    })
    .await?;

    if let Some(w) = app.get_webview_window(WELCOME_LABEL) {
        let _ = w.close();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn pull_emits_a_terminal_state_even_before_the_first_response() {
        let cancel = CancellationToken::new();
        let work = await_pull(
            &cancel,
            Duration::from_secs(60),
            std::future::pending::<()>(),
        );
        let stop = async {
            tokio::task::yield_now().await;
            cancel.cancel()
        };
        let mut events = Vec::new();
        let (result, ()) = tokio::join!(
            finish_ollama_pull(work, |_, state, error| events.push((state, error))),
            stop
        );
        assert!(matches!(result, Err(AppError::Cancelled)));
        assert_eq!(events, [("cancelled", None)]);

        let result = finish_ollama_pull(
            await_pull(
                &CancellationToken::new(),
                Duration::ZERO,
                std::future::pending::<()>(),
            ),
            |_, state, error| events.push((state, error)),
        )
        .await;
        assert!(matches!(result, Err(AppError::Timeout(_))));
        assert!(matches!(&events[1..], [("error", Some(_))]));

        finish_ollama_pull(std::future::ready(Ok(())), |_, state, error| {
            events.push((state, error))
        })
        .await
        .unwrap();
        assert_eq!(events[2..], [("done", None)]);
    }

    #[tokio::test]
    async fn only_a_not_found_response_marks_the_prepared_model_absent() {
        let cancel = CancellationToken::new();
        let timeout = Duration::from_secs(10);
        let absent = prepared_model_exists(
            &cancel,
            timeout,
            std::future::ready(Ok(reqwest::StatusCode::NOT_FOUND)),
        )
        .await;
        assert!(!absent.unwrap());
        let found = prepared_model_exists(
            &cancel,
            timeout,
            std::future::ready(Ok(reqwest::StatusCode::OK)),
        )
        .await;
        assert!(found.unwrap());
        let failed = prepared_model_exists(
            &cancel,
            timeout,
            std::future::ready(Ok(reqwest::StatusCode::SERVICE_UNAVAILABLE)),
        )
        .await;
        assert!(matches!(failed, Err(AppError::Network(_))));
        let delayed = prepared_model_exists(&cancel, Duration::ZERO, std::future::pending()).await;
        assert!(matches!(delayed, Err(AppError::Timeout(_))));
    }

    #[tokio::test]
    async fn silent_ollama_request_has_a_deadline_and_can_be_cancelled() {
        let cancel = tokio_util::sync::CancellationToken::new();
        let result = super::await_pull(
            &cancel,
            std::time::Duration::ZERO,
            std::future::pending::<()>(),
        )
        .await;
        assert!(matches!(result, Err(crate::error::AppError::Timeout(_))));
        cancel.cancel();
        let result = super::await_pull(
            &cancel,
            std::time::Duration::from_secs(60),
            std::future::ready(()),
        )
        .await;
        assert!(matches!(result, Err(crate::error::AppError::Cancelled)));
    }

    #[test]
    fn oversized_ollama_counters_saturate() {
        let mut layers = std::collections::HashMap::new();
        super::track_layer_progress(&mut layers, "a", "", u64::MAX, u64::MAX);
        assert_eq!(
            super::track_layer_progress(&mut layers, "b", "", 1, 2),
            (u64::MAX, u64::MAX)
        );
    }
    use super::*;

    #[test]
    fn saving_local_settings_requires_a_model() {
        let mut settings = Settings::default();
        settings.provider.mode = "local".into();
        settings.provider.preset = "ollama".into();
        for model in ["", "   "] {
            settings.provider.model = model.into();
            let error = validate_settings_for_save(&settings).unwrap_err();
            assert_eq!(
                error.to_string(),
                "Выберите модель для ответов в разделе «Режим работы»"
            );
        }
        settings.provider.model = "qwen:7b".into();
        assert!(validate_settings_for_save(&settings).is_ok());
    }

    #[test]
    fn live_voice_selection_needs_another_session_but_chat_voice_does_not() {
        let mut old = Settings::default();
        old.voice.engine = "gemini-live".into();
        let mut new = old.clone();
        new.voice.tts_rate = 1.5;
        assert!(voice_refresh_needed(&old, &new));
        assert!(!live_voice_restart_needed(&old, &new));
        new.voice.live_voice = "Aoede".into();
        assert!(live_voice_restart_needed(&old, &new));
        new.voice.engine = "local".into();
        assert!(!live_voice_restart_needed(&old, &new));
    }

    #[test]
    fn compact_mode_switch_refreshes_voice_even_when_voice_settings_are_unchanged() {
        let mut offline = Settings::default();
        offline.provider.model = "jarvis-qwen3.5:2b".into();
        let mut online = offline.clone();
        online.provider.model = "deepseek-flash".into();
        assert!(voice_refresh_needed(&offline, &online));
        assert!(voice_refresh_needed(&online, &offline));

        let mut other_offline = offline.clone();
        other_offline.provider.model = "jarvis-qwen3.5:0.8b".into();
        assert!(!voice_refresh_needed(&offline, &other_offline));
    }

    #[test]
    fn provider_probe_accepts_a_token_limited_reasoning_reply_but_not_an_empty_stop() {
        let mut completion = Completion {
            message: ChatMessage::text(Role::Assistant, ""),
            usage: None,
            finish_reason: Some("length".into()),
            first_token_ms: None,
        };
        assert_eq!(provider_probe_reply(&completion, true).unwrap(), None);
        assert!(provider_probe_reply(&completion, false).is_err());
        completion.finish_reason = Some("stop".into());
        assert!(provider_probe_reply(&completion, true).is_err());
        completion.message = ChatMessage::text(Role::Assistant, "готов");
        assert_eq!(
            provider_probe_reply(&completion, true).unwrap().as_deref(),
            Some("готов")
        );
    }

    #[test]
    fn welcome_greeting_uses_name_and_address() {
        let ty = welcome_greeting("Алексей", "ty", "Ctrl+Alt+J");
        assert_eq!(ty.title, "Привет, Алексей!");
        assert!(ty.chat_line.contains("нажми Ctrl+Alt+J"));

        let vy = welcome_greeting("Мария", "vy", "Alt+Space");
        assert_eq!(vy.title, "Рад знакомству, Мария!");
        assert!(vy.chat_line.contains("нажмите Alt+Space"));

        let anon = welcome_greeting("  ", "ty", "");
        assert_eq!(anon.title, "Приятно познакомиться!");
        assert!(anon.sub.contains("Ctrl+Alt+J"));
    }

    #[test]
    fn memory_normalization_deduplicates_yo_and_punctuation() {
        assert_eq!(
            norm_memory("Пользователь — студент, изучает Rust!"),
            norm_memory("пользователь студент изучает rust")
        );
        assert_eq!(norm_memory("Учёба и режим"), norm_memory("учеба и режим"));
    }

    #[tokio::test]
    async fn ollama_startup_wait_honours_an_already_cancelled_download() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let started = Instant::now();
        let result = ensure_ollama_running_cancellable("http://127.0.0.1:9", &cancel).await;
        assert!(matches!(result, Err(AppError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn ollama_layer_progress_is_aggregated_without_backwards_jumps() {
        let mut layers = HashMap::new();
        assert_eq!(
            track_layer_progress(&mut layers, "a", "pulling a", 50, 100),
            (50, 100)
        );
        assert_eq!(
            track_layer_progress(&mut layers, "a", "pulling a", 100, 100),
            (100, 100)
        );
        assert_eq!(
            track_layer_progress(&mut layers, "b", "pulling b", 10, 100),
            (110, 200)
        );
        // A repeated/stale line for the first layer must not erase its completion.
        assert_eq!(
            track_layer_progress(&mut layers, "a", "pulling a", 20, 100),
            (110, 200)
        );
        assert_eq!(
            track_layer_progress(&mut layers, "b", "already exists", 0, 100),
            (200, 200)
        );
    }

    fn hold_store_lock(
        store: Arc<crate::store::Store>,
    ) -> (std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>) {
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let _ = store.with_conn(|_| {
                let _ = locked_tx.send(());
                let _ = release_rx.recv_timeout(Duration::from_secs(5));
                Ok(())
            });
        });
        locked_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        (release_tx, handle)
    }

    #[tokio::test]
    async fn agent_set_full_control_offloads_when_store_is_locked() {
        let store = Arc::new(crate::store::Store::in_memory().unwrap());
        let (release_tx, holder) = hold_store_lock(store.clone());

        let mut fut = Box::pin(set_full_control_in_store(store.clone(), true));
        // On a current_thread runtime, timeout only fires if the handler yields
        // instead of blocking the calling thread on Store's mutex.
        assert!(tokio::time::timeout(Duration::from_millis(25), &mut fut)
            .await
            .is_err());

        let _ = release_tx.send(());
        holder.join().unwrap();

        assert!(fut.await.unwrap());
        assert!(store.settings().agent.full_control);

        assert!(!set_full_control_in_store(store.clone(), false)
            .await
            .unwrap());
        assert!(!store.settings().agent.full_control);
    }

    #[tokio::test]
    async fn welcome_dismiss_and_complete_offload_when_store_is_locked() {
        let store = Arc::new(crate::store::Store::in_memory().unwrap());
        let handled = AtomicBool::new(false);

        let (release_tx, holder) = hold_store_lock(store.clone());
        let mut dismiss_fut = Box::pin(dismiss_welcome_in_store(store.clone(), &handled));
        assert!(
            tokio::time::timeout(Duration::from_millis(25), &mut dismiss_fut)
                .await
                .is_err()
        );
        // WELCOME_HANDLED is marked before awaiting the blocking save so a
        // concurrent window-destroy event cannot double-count dismissal.
        assert!(handled.load(Ordering::Acquire));

        let _ = release_tx.send(());
        holder.join().unwrap();

        assert!(dismiss_fut.await.unwrap());
        assert_eq!(store.settings().onboarding.dismissed_count, 1);
        // Second dismissal with the same flag is a no-op.
        assert!(!dismiss_welcome_in_store(store.clone(), &handled)
            .await
            .unwrap());
        assert_eq!(store.settings().onboarding.dismissed_count, 1);

        let complete_handled = AtomicBool::new(false);
        let (release_tx, holder) = hold_store_lock(store.clone());
        let mut complete_fut =
            Box::pin(complete_welcome_in_store(store.clone(), &complete_handled));
        assert!(
            tokio::time::timeout(Duration::from_millis(25), &mut complete_fut)
                .await
                .is_err()
        );
        assert!(complete_handled.load(Ordering::Acquire));

        let _ = release_tx.send(());
        holder.join().unwrap();

        let greeting = complete_fut.await.unwrap();
        assert!(!greeting.title.is_empty());
        let saved = store.settings();
        assert!(saved.onboarding.done);
        assert_eq!(saved.onboarding.version, ONBOARDING_VERSION);
    }

    #[test]
    fn settings_section_validation_accepts_known_ids_and_rejects_unknown_ones() {
        for &id in SETTINGS_SECTIONS {
            assert_eq!(normalize_settings_section(Some(id)), Some(id));
            assert_eq!(
                normalize_settings_section(Some(&format!("  {}  ", id.to_uppercase()))),
                Some(id)
            );
            assert_eq!(
                settings_window_url(Some(id)),
                format!("index.html?section={id}")
            );
        }
        for invalid in [
            None,
            Some(""),
            Some("   "),
            Some("unknown"),
            Some("../voice"),
            Some("voice&x=1"),
        ] {
            assert_eq!(normalize_settings_section(invalid), None);
            assert_eq!(settings_window_url(invalid), "index.html");
        }
    }
}
