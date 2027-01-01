//! IPC of the widgets. The commands a widget window may call check that it
//! speaks about itself (`widgets::own`); the rest are refused to it earlier, in
//! `widgets::guard`.

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Window};

use crate::error::AppResult;
use crate::platform;
use crate::widgets::{self, menu, page, window, NewWidget, Patch, Widget};

/// A widget as its window needs it.
#[derive(Debug, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    widget: Widget,
    /// The address of the page, empty for built-in widgets.
    src: String,
}

pub fn src_of(w: &Widget) -> String {
    if w.kind == widgets::HTML {
        format!(
            "{}/{}?v={}-{}-{}",
            page::ORIGIN,
            w.id,
            w.rev,
            w.color,
            w.net as u8
        )
    } else {
        String::new()
    }
}

fn shown(widget: Widget) -> Shown {
    let src = src_of(&widget);
    Shown { widget, src }
}

/// Windows are opened and closed off the main thread, or it waits for itself.
async fn sync(app: &AppHandle) -> AppResult<()> {
    let app = app.clone();
    platform::blocking(move || {
        window::sync(&app);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn widgets_list(app: AppHandle) -> AppResult<Vec<Shown>> {
    Ok(widgets::of(&app).list().into_iter().map(shown).collect())
}

#[tauri::command]
pub async fn widget_get(app: AppHandle, window: Window, id: String) -> AppResult<Shown> {
    widgets::own(window.label(), &id)?;
    widgets::of(&app).get(&id).map(shown)
}

#[tauri::command]
pub async fn widget_create(app: AppHandle, input: NewWidget) -> AppResult<Shown> {
    let w = widgets::of(&app).create(input, None)?;
    sync(&app).await?;
    Ok(shown(w))
}

async fn apply(app: &AppHandle, id: &str, patch: Patch) -> AppResult<Widget> {
    let resized = patch.size.is_some();
    let w = widgets::of(app).update(id, patch)?;
    sync(app).await?;
    if resized {
        window::resize(app, &w);
    }
    Ok(w)
}

#[tauri::command]
pub async fn widget_update(
    app: AppHandle,
    window: Window,
    id: String,
    patch: Patch,
) -> AppResult<Shown> {
    widgets::own(window.label(), &id)?;
    apply(&app, &id, patch).await.map(shown)
}

/// The menu of a widget window, at the pointer.
#[tauri::command]
pub async fn widget_menu(app: AppHandle, window: Window, id: String) -> AppResult<()> {
    widgets::own(window.label(), &id)?;
    let w = widgets::of(&app).get(&id)?;
    menu::open(&app, &w)
}

/// A line of that menu was chosen; lines of other menus are left alone.
pub fn on_menu(app: &AppHandle, line: &str) {
    let Some((id, pick)) = menu::picked(line) else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let done = match pick {
            menu::Pick::Change(patch) => apply(&app, &id, patch).await.map(|_| ()),
            menu::Pick::Settings => {
                crate::ipc_agent::settings_open(app, Some("widgets".into()), None).await
            }
        };
        if let Err(e) = done {
            tracing::warn!("widget menu: {e}");
        }
    });
}

#[tauri::command]
pub async fn widget_delete(app: AppHandle, id: String) -> AppResult<()> {
    widgets::of(&app).delete(&id)?;
    sync(&app).await
}

#[tauri::command]
pub async fn widgets_reorder(app: AppHandle, ids: Vec<String>) -> AppResult<()> {
    widgets::of(&app).reorder(&ids)
}

#[tauri::command]
pub async fn widget_save_data(
    app: AppHandle,
    window: Window,
    id: String,
    data: Value,
) -> AppResult<()> {
    widgets::own(window.label(), &id)?;
    widgets::of(&app).save_data(&id, data)
}

#[tauri::command]
pub async fn widget_report(
    app: AppHandle,
    window: Window,
    id: String,
    rev: u32,
    error: Option<String>,
) -> AppResult<()> {
    widgets::own(window.label(), &id)?;
    if let Some(e) = &error {
        tracing::info!("widget {id}: {}", e.chars().take(200).collect::<String>());
    }
    widgets::of(&app).report(&id, rev, error);
    Ok(())
}
