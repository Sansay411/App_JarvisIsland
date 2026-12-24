//! Tauri commands for files dropped on the island (see `filekit`).

use std::sync::Arc;

use tauri::{AppHandle, State};

use crate::error::AppResult;
use crate::filekit::{self, FileJobs, Inspection};

#[tauri::command]
pub async fn files_inspect(paths: Vec<String>) -> AppResult<Inspection> {
    *filekit::SHOWN.lock() = paths.clone();
    crate::platform::blocking(move || filekit::inspect(&paths)).await
}

/// Start an action; progress and the verified result arrive as `files:job`.
#[tauri::command]
pub fn files_action(
    app: AppHandle,
    jobs: State<'_, Arc<FileJobs>>,
    paths: Vec<String>,
    action: String,
) -> String {
    tracing::info!(action = %action, files = paths.len(), "file action requested");
    jobs.start(app, paths, action)
}

/// The card was closed: «этот файл» no longer points anywhere.
#[tauri::command]
pub fn files_clear() {
    filekit::SHOWN.lock().clear();
}

#[tauri::command]
pub fn files_cancel(jobs: State<'_, Arc<FileJobs>>, job_id: String) -> bool {
    jobs.cancel(&job_id)
}

#[tauri::command]
pub async fn reminders_list(
    reminders: State<'_, Arc<crate::reminders::Reminders>>,
) -> AppResult<Vec<crate::store::Reminder>> {
    let reminders = reminders.inner().clone();
    crate::platform::blocking(move || Ok(reminders.list())).await
}

/// «Готово» on an alert (advances a fired repeating reminder to its next time).
#[tauri::command]
pub async fn reminder_done(
    reminders: State<'_, Arc<crate::reminders::Reminders>>,
    id: i64,
) -> AppResult<()> {
    let reminders = reminders.inner().clone();
    crate::platform::blocking(move || reminders.done(id)).await
}

/// Cancel a reminder or stop the entire repeating series.
#[tauri::command]
pub async fn reminder_cancel(
    reminders: State<'_, Arc<crate::reminders::Reminders>>,
    id: i64,
) -> AppResult<()> {
    let reminders = reminders.inner().clone();
    crate::platform::blocking(move || reminders.cancel(id)).await
}

/// Skip only the next occurrence of a repeating reminder.
#[tauri::command]
pub async fn reminder_skip(
    reminders: State<'_, Arc<crate::reminders::Reminders>>,
    id: i64,
) -> AppResult<Option<String>> {
    let reminders = reminders.inner().clone();
    crate::platform::blocking(move || Ok(reminders.skip(id)?.map(|d| d.to_rfc3339()))).await
}

/// «+1 мин» / «−1 мин» on a running timer.
#[tauri::command]
pub async fn reminder_extend(
    reminders: State<'_, Arc<crate::reminders::Reminders>>,
    id: i64,
    seconds: i64,
) -> AppResult<()> {
    let reminders = reminders.inner().clone();
    crate::platform::blocking(move || reminders.extend(id, seconds)).await
}

#[tauri::command]
pub fn stopwatch_get(sw: State<'_, Arc<crate::stopwatch::Stopwatch>>) -> crate::stopwatch::Status {
    sw.status()
}

/// Buttons on the island: start | pause | lap | reset.
#[tauri::command]
pub fn stopwatch_action(
    sw: State<'_, Arc<crate::stopwatch::Stopwatch>>,
    action: String,
) -> crate::stopwatch::Status {
    match action.as_str() {
        "start" => sw.start(),
        "pause" => sw.pause(),
        "lap" => sw.lap(),
        "reset" => sw.reset(),
        _ => sw.status(),
    }
}

/// «Позже»: fire again in `minutes`.
#[tauri::command]
pub async fn reminder_snooze(
    reminders: State<'_, Arc<crate::reminders::Reminders>>,
    id: i64,
    minutes: u32,
) -> AppResult<()> {
    let reminders = reminders.inner().clone();
    crate::platform::blocking(move || reminders.snooze(id, minutes)).await
}
