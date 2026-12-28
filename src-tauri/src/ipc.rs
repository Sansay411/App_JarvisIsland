//! Tauri IPC commands. Commands are thin: they validate input, run the
//! blocking platform call off the async runtime and return typed results.
//! Business logic lives in `platform`, `tools` and `agent`.

use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::State;

use crate::error::AppResult;
use crate::platform::{self, apps, audio, brightness, display, island::ShapeRect, media};
use crate::state::AppState;

// ---------- island ----------

#[tauri::command]
pub fn island_notch_geometry() -> serde_json::Value {
    #[cfg(target_os = "macos")]
    {
        objc2::MainThreadMarker::new()
            .and_then(platform::island::notch::read)
            .map(|screen| serde_json::to_value(screen.notch).unwrap_or_default())
            .unwrap_or(serde_json::Value::Null)
    }
    #[cfg(not(target_os = "macos"))]
    serde_json::Value::Null
}

#[tauri::command]
pub fn island_set_shape(state: State<'_, AppState>, shape: ShapeRect) {
    state.island.set_shape(shape);
}

#[tauri::command]
pub fn island_begin_input(state: State<'_, AppState>) -> AppResult<()> {
    state.island.begin_input()
}

#[tauri::command]
pub fn island_end_input(state: State<'_, AppState>, restore: bool) -> AppResult<()> {
    state.island.end_input(restore)
}

// ---------- updates ----------

#[tauri::command]
pub fn update_status(updates: State<'_, crate::updater::Updates>) -> crate::updater::UpdateStatus {
    updates.status()
}

#[tauri::command]
pub async fn update_check(app: tauri::AppHandle) -> AppResult<Option<crate::updater::UpdateInfo>> {
    use tauri::Manager;
    app.state::<crate::updater::Updates>().check(&app).await
}

/// Download, verify and install the new version, then restart.
#[tauri::command]
pub async fn update_install(app: tauri::AppHandle) -> AppResult<()> {
    use tauri::Manager;
    app.state::<crate::updater::Updates>().install(&app).await
}

// ---------- bluetooth ----------

#[tauri::command]
pub fn bluetooth_devices(
    bt: State<'_, std::sync::Arc<crate::bluetooth::Bluetooth>>,
) -> Vec<crate::bluetooth::BtView> {
    bt.snapshot()
}

/// The island opened the headphones deck: read the batteries again now.
#[tauri::command]
pub fn bluetooth_refresh(bt: State<'_, std::sync::Arc<crate::bluetooth::Bluetooth>>) {
    bt.refresh_soon();
}

// ---------- audio ----------

#[tauri::command]
pub async fn audio_get() -> AppResult<audio::AudioState> {
    platform::blocking(audio::get_state).await
}

#[tauri::command]
pub async fn audio_set_volume(percent: u8) -> AppResult<audio::AudioState> {
    platform::blocking(move || audio::set_volume(percent)).await
}

#[tauri::command]
pub async fn audio_set_mute(muted: bool) -> AppResult<audio::AudioState> {
    platform::blocking(move || audio::set_mute(muted)).await
}

// ---------- brightness ----------

#[tauri::command]
pub async fn brightness_list() -> AppResult<Vec<brightness::DisplayBrightness>> {
    platform::blocking(brightness::list).await
}

#[tauri::command]
pub async fn brightness_set(
    percent: u8,
    target: Option<String>,
) -> AppResult<Vec<brightness::DisplayBrightness>> {
    platform::blocking(move || brightness::set(percent, target.as_deref())).await
}

// ---------- media ----------

#[tauri::command]
pub async fn media_get() -> AppResult<media::MediaState> {
    platform::blocking(media::snapshot).await
}

#[tauri::command]
pub async fn media_artwork() -> AppResult<media::ArtworkEvent> {
    platform::blocking(media::artwork).await
}

#[tauri::command]
pub async fn media_app_icon(aumid: String) -> AppResult<Option<String>> {
    platform::blocking(move || Ok(platform::appicon::app_icon(&aumid))).await
}

#[tauri::command]
pub async fn media_control(action: media::MediaAction) -> AppResult<media::ControlOutcome> {
    platform::blocking(move || media::control(action)).await
}

#[tauri::command]
pub async fn media_seek(position_ms: i64) -> AppResult<()> {
    platform::blocking(move || media::seek(position_ms)).await
}

// ---------- windows & apps ----------

#[tauri::command]
pub async fn app_launch(state: State<'_, AppState>, id: String) -> AppResult<apps::LaunchOutcome> {
    let index = state.apps.clone();
    platform::blocking(move || {
        let app = index
            .by_id(&id)?
            .ok_or_else(|| crate::error::AppError::not_found("Приложение не найдено"))?;
        apps::launch(&app, Duration::from_secs(12))
    })
    .await
}

#[tauri::command]
pub fn shortcut_problems() -> Vec<crate::shortcuts::ShortcutProblem> {
    crate::shortcuts::problems()
}

#[tauri::command]
pub fn shortcut_pause(app: tauri::AppHandle) {
    crate::shortcuts::pause(&app);
}

#[tauri::command]
pub fn shortcut_resume(app: tauri::AppHandle) {
    crate::shortcuts::resume(&app);
}

#[tauri::command]
pub fn shortcut_probe(
    app: tauri::AppHandle,
    action: String,
    shortcut: String,
    all: crate::store::settings::ShortcutSettings,
) -> crate::shortcuts::ShortcutProbeResult {
    crate::shortcuts::probe(&app, &action, &shortcut, &all)
}

// ---------- diagnostics ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub uptime_secs: u64,
    pub tracker_hz: f64,
    pub monitors: Vec<display::MonitorInfo>,
    pub working_set_mb: f64,
}

pub async fn sample_diagnostics(state: &AppState) -> Diagnostics {
    // Sample the pointer tracker rate over half a second.
    let ticks = state
        .island
        .tracker_ticks
        .load(std::sync::atomic::Ordering::Relaxed);
    let t0 = Instant::now();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let tracker_hz = state.island.tracker_rate(t0, ticks);
    Diagnostics {
        uptime_secs: state.started_at.elapsed().as_secs(),
        tracker_hz,
        monitors: display::list_monitors(),
        working_set_mb: crate::util::working_set_mb(),
    }
}

#[tauri::command]
pub async fn diagnostics_get(state: State<'_, AppState>) -> AppResult<Diagnostics> {
    Ok(sample_diagnostics(&state).await)
}

#[tauri::command]
pub async fn support_reveal_path(app: tauri::AppHandle, target: String) -> AppResult<()> {
    use tauri::Manager;
    let log_dir = crate::logging::log_dir();
    let data_dir = app.path().app_local_data_dir().ok();
    let path = crate::support::resolve_allowlisted_path(&target, log_dir, data_dir)?;
    platform::blocking(move || {
        if !path.exists() {
            let dir = if path.extension().is_some() {
                path.parent().unwrap_or(&path)
            } else {
                &path
            };
            let _ = std::fs::create_dir_all(dir);
        }
        crate::support::reveal_in_file_manager(&path)
    })
    .await
}

#[tauri::command]
pub async fn support_export_logs(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<crate::support::ExportResult> {
    let diag = sample_diagnostics(&state).await;
    let diag_json = serde_json::to_string_pretty(&diag)
        .map_err(|e| crate::error::AppError::internal(format!("Сериализация диагностики: {e}")))?;
    let store = state.store.clone();
    let app_version = app.package_info().version.to_string();
    let os_info = crate::support::os_info_string();

    platform::blocking(move || {
        let tasks = store.recent_tasks(50).unwrap_or_default();
        let log_dir = crate::logging::log_dir();
        let out_dir = crate::support::choose_export_dir(
            dirs::download_dir(),
            dirs::desktop_dir(),
            std::env::temp_dir(),
        );
        let home_dir = dirs::home_dir();
        let res = crate::support::build_diagnostics_zip(
            log_dir.as_deref(),
            &out_dir,
            home_dir.as_deref(),
            &app_version,
            &os_info,
            &diag_json,
            &tasks,
        )?;
        let _ = crate::support::reveal_in_file_manager(std::path::Path::new(&res.path));
        Ok(res)
    })
    .await
}

// ---------- background jobs ----------

#[tauri::command]
pub fn jobs_list(
    jobs: State<'_, std::sync::Arc<crate::jobs::JobManager>>,
) -> Vec<crate::jobs::JobView> {
    jobs.list()
}

#[tauri::command]
pub fn job_cancel(
    jobs: State<'_, std::sync::Arc<crate::jobs::JobManager>>,
    id: String,
) -> AppResult<()> {
    jobs.cancel(&id)
}

// ---------- voice ----------

#[tauri::command]
pub async fn voice_toggle(
    voice: State<'_, std::sync::Arc<crate::voice::VoiceManager>>,
) -> AppResult<bool> {
    let voice = voice.inner().clone();
    crate::platform::blocking(move || voice.toggle()).await
}

#[tauri::command]
pub fn voice_stop(voice: State<'_, std::sync::Arc<crate::voice::VoiceManager>>) {
    voice.end_conversation();
}

/// Settings → Голос: keep the processed microphone meter running (`on`,
/// repeated every couple of seconds) or let it stop.
#[tauri::command]
pub fn voice_mic_monitor(
    voice: State<'_, std::sync::Arc<crate::voice::VoiceManager>>,
    on: bool,
    mic: crate::voice::miclab::MicParams,
) {
    voice.mic_lab.monitor(&voice, on, &mic);
}

/// Settings → «Проверить микрофон»: ~6.5 s guided test, then levels and advice.
#[tauri::command]
pub async fn voice_mic_test(
    voice: State<'_, std::sync::Arc<crate::voice::VoiceManager>>,
    mic: crate::voice::miclab::MicParams,
) -> AppResult<crate::voice::conditioner::MicTestResult> {
    let vm = voice.inner().clone();
    vm.mic_lab.test(&vm, &mic).await
}

#[tauri::command]
pub async fn audio_devices() -> AppResult<crate::voice::audio::AudioDevices> {
    tokio::task::spawn_blocking(crate::voice::audio::list_devices)
        .await
        .map_err(|e| crate::error::AppError::internal(e.to_string()))
}

#[tauri::command]
pub async fn stt_models() -> AppResult<Vec<crate::voice::models::AssetInfo>> {
    platform::blocking(|| Ok(crate::voice::models::list())).await
}

#[tauri::command]
pub fn stt_download(
    voice: State<'_, std::sync::Arc<crate::voice::VoiceManager>>,
    id: String,
) -> AppResult<()> {
    voice.download_model(&id)
}

#[tauri::command]
pub fn stt_download_offline_pack(
    voice: State<'_, std::sync::Arc<crate::voice::VoiceManager>>,
) -> AppResult<()> {
    voice.download_offline_pack()
}

#[tauri::command]
pub fn stt_download_cancel(voice: State<'_, std::sync::Arc<crate::voice::VoiceManager>>) {
    voice.cancel_download();
}

/// What earlier versions left behind: models and voice service keys that
/// nothing opens any more.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceLeftovers {
    pub bytes: u64,
    pub keys: usize,
}

#[tauri::command]
pub async fn voice_leftovers() -> AppResult<VoiceLeftovers> {
    use crate::store::secrets;
    platform::blocking(|| {
        Ok(VoiceLeftovers {
            bytes: crate::voice::models::retired_size(),
            keys: secrets::RETIRED
                .iter()
                .filter(|k| matches!(secrets::get(k), Ok(Some(_))))
                .count(),
        })
    })
    .await
}

/// Delete them; Settings asks first.
#[tauri::command]
pub async fn voice_leftovers_clear() -> AppResult<()> {
    use crate::store::secrets;
    platform::blocking(|| {
        crate::voice::models::remove_retired()?;
        for key in secrets::RETIRED {
            if matches!(secrets::get(key), Ok(Some(_))) {
                secrets::delete(key)?;
            }
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn tts_voices() -> AppResult<Vec<crate::voice::tts::TtsVoice>> {
    platform::blocking(crate::voice::tts::voices).await
}

#[tauri::command]
pub fn island_context(state: State<'_, AppState>) -> serde_json::Value {
    serde_json::json!({ "topCovered": state.island.top_covered() })
}

/// Frame pacing measured by the island during shape transitions.
#[tauri::command]
pub fn perf_report(label: String, fps: u32, worst_ms: u32, frames: u32) {
    tracing::info!(label, fps, worst_ms, frames, "island animation");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stt_models_returns_all_catalog_assets() {
        let models = stt_models().await.unwrap();
        let expected_ids: Vec<&str> = crate::voice::models::ASSETS.iter().map(|a| a.id).collect();
        let actual_ids: Vec<&str> = models.iter().map(|m| m.id).collect();
        assert_eq!(actual_ids, expected_ids);
    }
}
