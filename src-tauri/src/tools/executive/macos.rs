use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::tools::{ToolCtx, ToolOutput};

pub(super) async fn mission_plan(_ctx: ToolCtx, _args: Value) -> AppResult<ToolOutput> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}

pub(super) async fn tasks_manage(_ctx: ToolCtx, _args: Value) -> AppResult<ToolOutput> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}

pub(super) async fn focus_session(_ctx: ToolCtx, _args: Value) -> AppResult<ToolOutput> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}

pub(super) async fn selection_grab(_ctx: ToolCtx, _args: Value) -> AppResult<ToolOutput> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}

pub(super) async fn window_layout(_ctx: ToolCtx, _args: Value) -> AppResult<ToolOutput> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}

pub(super) async fn system_diagnostics(_ctx: ToolCtx, _args: Value) -> AppResult<ToolOutput> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}

pub(super) async fn speak_aloud(_ctx: ToolCtx, _args: Value) -> AppResult<ToolOutput> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
