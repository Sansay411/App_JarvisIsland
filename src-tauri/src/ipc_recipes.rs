//! IPC for the tasks the user has shown: Settings → «Действия» and the pill
//! on screen while a task is being shown.

use tauri::AppHandle;

use crate::error::AppResult;
use crate::platform;
use crate::recipes::{live, shelf, Summary};

#[tauri::command]
pub async fn recipes_list() -> AppResult<Vec<Summary>> {
    platform::blocking(|| Ok(shelf()?.list().iter().map(|r| r.summary()).collect())).await
}

#[tauri::command]
pub async fn recipe_rename(id: String, name: String) -> AppResult<Summary> {
    platform::blocking(move || Ok(shelf()?.rename(&id, &name)?.summary())).await
}

#[tauri::command]
pub async fn recipe_delete(id: String) -> AppResult<()> {
    platform::blocking(move || shelf()?.delete(&id).map(|_| ())).await
}

#[tauri::command]
pub async fn recipe_record_start(app: AppHandle, name: Option<String>) -> AppResult<()> {
    let name = name.filter(|n| !n.trim().is_empty());
    platform::blocking(move || live::start(&app, name)).await
}

/// «Готово» on the pill: nobody is there to answer, so the screen says it.
#[tauri::command]
pub async fn recipe_record_stop(app: AppHandle) -> AppResult<()> {
    platform::blocking(move || {
        live::announce(&app, &live::stop(&app, None));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn recipe_record_cancel(app: AppHandle) -> AppResult<()> {
    platform::blocking(move || {
        live::cancel(&app);
        Ok(())
    })
    .await
}
