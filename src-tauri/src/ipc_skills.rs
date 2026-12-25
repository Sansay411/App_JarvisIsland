//! IPC commands for Settings -> «Навыки».

use std::sync::Arc;

use tauri::State;
use tokio_util::sync::CancellationToken;

use crate::error::AppResult;
use crate::platform;
use crate::skills::{Skill, SkillInstallPreview, SkillSaveInput, SkillStore, SkillSummary};

type SkillsState<'a> = State<'a, Arc<SkillStore>>;

#[tauri::command]
pub async fn skills_list(skills: SkillsState<'_>) -> AppResult<Vec<SkillSummary>> {
    let skills = skills.inner().clone();
    platform::blocking(move || skills.list()).await
}

#[tauri::command]
pub async fn skills_read(skills: SkillsState<'_>, slug: String) -> AppResult<Skill> {
    let skills = skills.inner().clone();
    platform::blocking(move || skills.read(&slug, false)).await
}

#[tauri::command]
pub async fn skills_save(skills: SkillsState<'_>, input: SkillSaveInput) -> AppResult<Skill> {
    let skills = skills.inner().clone();
    platform::blocking(move || skills.save(input)).await
}

#[tauri::command]
pub async fn skills_set_enabled(
    skills: SkillsState<'_>,
    slug: String,
    enabled: bool,
) -> AppResult<SkillSummary> {
    let skills = skills.inner().clone();
    platform::blocking(move || skills.set_enabled(&slug, enabled)).await
}

#[tauri::command]
pub async fn skills_delete(skills: SkillsState<'_>, slug: String) -> AppResult<()> {
    let skills = skills.inner().clone();
    platform::blocking(move || skills.delete(&slug).map(|_| ())).await
}

#[tauri::command]
pub async fn skills_install_preview(
    skills: SkillsState<'_>,
    url: String,
) -> AppResult<SkillInstallPreview> {
    let cancel = CancellationToken::new();
    skills.inner().clone().preview_install(&url, &cancel).await
}

#[tauri::command]
pub async fn skills_install(skills: SkillsState<'_>, url: String) -> AppResult<SkillSummary> {
    let cancel = CancellationToken::new();
    let saved = skills.inner().clone().commit_install(&url, &cancel).await?;
    Ok(SkillSummary::from(&saved))
}
