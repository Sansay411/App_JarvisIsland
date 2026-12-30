pub use super::data_input::{Hand, Seen};
use crate::error::{AppError, AppResult};

pub struct Watching;

pub fn watch(_to: std::sync::mpsc::Sender<Seen>) -> AppResult<Watching> {
    Err(AppError::unsupported("Пока не поддерживается на macOS"))
}
