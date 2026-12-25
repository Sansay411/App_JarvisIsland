//! Universal TTS Tauri IPC commands (`tts_speak`, `tts_stop`, `tts_status`).
//!
//! Thin adapters over `VoiceManager` so any frontend surface (Dynamic Island,
//! Command Workspace per-message readout, auto-speak replies, Settings HD Voice
//! Studio preview) can drive speech synthesis cleanly.

use std::sync::Arc;

use tauri::State;

use crate::error::AppResult;
use crate::platform;
use crate::voice::{TtsSpeakOutcome, TtsStatusPayload, VoiceManager};

#[tauri::command]
pub async fn tts_speak(
    voice_mgr: State<'_, Arc<VoiceManager>>,
    text: String,
    voice: Option<String>,
    rate: Option<f32>,
    interrupt: Option<bool>,
    output_device: Option<String>,
    local_only: Option<bool>,
) -> AppResult<TtsSpeakOutcome> {
    let vm = voice_mgr.inner().clone();
    let interrupt = interrupt.unwrap_or(true);
    platform::blocking(move || {
        vm.speak_with_options(text, voice, rate, interrupt, output_device, local_only)
    })
    .await
}

#[tauri::command]
pub fn tts_stop(voice_mgr: State<'_, Arc<VoiceManager>>) -> AppResult<()> {
    voice_mgr.stop_speaking();
    Ok(())
}

#[tauri::command]
pub fn tts_status(voice_mgr: State<'_, Arc<VoiceManager>>) -> AppResult<TtsStatusPayload> {
    Ok(voice_mgr.tts_status())
}
