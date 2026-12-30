pub use super::data_input::{Hand, Seen};
use crate::error::{AppError, AppResult};

/// Dropping it ends the watch, as on Windows.
pub struct Watching;

impl Drop for Watching {
    fn drop(&mut self) {}
}

pub fn watch(_to: std::sync::mpsc::Sender<Seen>) -> AppResult<Watching> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
