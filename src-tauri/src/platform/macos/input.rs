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
pub fn check_point(_x: i32, _y: i32) -> AppResult<()> {
    Ok(())
}
pub fn check_chord(chord: &str) -> AppResult<()> {
    if chord_parts(chord).is_empty() {
        return Err(AppError::invalid("Пустое сочетание клавиш"));
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Grip {
    pub button: Button,
    pub with: String,
    pub stay: bool,
}
impl Default for Grip {
    fn default() -> Self {
        Grip {
            button: Button::Left,
            with: String::new(),
            stay: false,
        }
    }
}
pub fn click_by(_x: i32, _y: i32, _count: u32, _grip: &Grip) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn hold_by(_x: i32, _y: i32, _ms: u64, _grip: &Grip) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn scroll_by(_x: i32, _y: i32, _down: i32, _right: i32, _grip: &Grip) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn drag_along(_points: &[(i32, i32)], _curve: bool, _grip: &Grip) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn glide_to(_x: i32, _y: i32) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn nudge(_dx: i32, _dy: i32) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn held_keys() -> Vec<String> {
    Vec::new()
}
pub fn press_down(_chord: &str) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
pub fn release(_chord: &str) -> AppResult<()> {
    Ok(())
}
pub fn release_all() {}
pub fn touch(_fingers: &[Vec<(i32, i32)>], _ms: u64) -> AppResult<()> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
