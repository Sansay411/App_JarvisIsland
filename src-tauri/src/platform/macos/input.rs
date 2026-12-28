pub use super::data_input::*;
use crate::error::AppError;
use crate::error::AppResult;
pub fn move_to(_x: i32, _y: i32) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn cursor_pos() -> AppResult<(i32, i32)> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn click(_x: i32, _y: i32, _button: Button, _count: u32) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn click_preserving_cursor(_x: i32, _y: i32, _button: Button, _count: u32) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn background_click(_x: i32, _y: i32, _button: Button, _count: u32) -> AppResult<bool> {
    Ok(false)
}
pub fn scroll(_x: i32, _y: i32, _dy_notches: i32, _dx_notches: i32) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn scroll_preserving_cursor(
    _x: i32,
    _y: i32,
    _dy_notches: i32,
    _dx_notches: i32,
) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn drag(_from_x: i32, _from_y: i32, _to_x: i32, _to_y: i32, _button: Button) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn type_text(_text: &str) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn key_chord(_chord: &str) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn click_with(
    _x: i32,
    _y: i32,
    _button: Button,
    _count: u32,
    _modifiers: &str,
) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn press_and_hold(_x: i32, _y: i32, _button: Button, _ms: u64) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn hold_keys(_chord: &str, _ms: u64) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
