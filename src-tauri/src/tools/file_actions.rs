//! The island's file actions for the agent: «отправь этот файл в избранное»,
//! «переведи видео в mp4», «расшифруй голосовое» by voice or chat.

use std::time::Duration;

use tauri::Manager;

use serde_json::{json, Value};

use super::{handler, object, Risk, Tool, ToolCtx, ToolOutput};
use crate::error::{AppError, AppResult};

const ACTIONS: &[&str] = &[
    "telegram", "zip", "unzip", "convert:png", "convert:jpg", "convert:webp", "strip_meta", "to_pdf", "pdf:png", "ocr", "extract_text",
    "remux:mp4", "remux:mkv", "extract_audio", "frame", "compress", "convert:flac", "convert:wav", "convert:mp3", "transcribe", "copy_files",
    "reveal", "open",
];

fn paths_of(args: &Value) -> Vec<String> {
    args.get("paths").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

async fn file_action(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let action = args.get("action").and_then(Value::as_str).unwrap_or("").to_string();
    if !ACTIONS.contains(&action.as_str()) {
        return Err(AppError::invalid(format!("Неизвестное действие «{action}». Доступны: {}", ACTIONS.join(", "))));
    }
    let mut paths = paths_of(&args);
    if paths.is_empty() {
        paths = ctx.attachments.iter().cloned().collect();
    }
    if paths.is_empty() {
        paths = crate::filekit::SHOWN.lock().clone();
    }
    if paths.is_empty() {
        return Err(AppError::invalid("Не указаны файлы — перетащите их на остров или назовите путь"));
    }
    let app = ctx.app.clone();
    let cancel = ctx.cancel.clone();
    let act = action.clone();
    let out = crate::platform::blocking(move || {
        let mut progress = |_x: f32| !cancel.is_cancelled();
        let voice = app.state::<std::sync::Arc<crate::voice::VoiceManager>>();
        crate::filekit::execute(Some(voice.inner().as_ref()), &paths, &act, &mut progress)
    })
    .await?;
    let text = out.text.map(|t| t.chars().take(6000).collect::<String>());
    Ok(ToolOutput::ok(out.message, json!({ "outputs": out.outputs, "text": text })))
}

fn risk(args: &Value) -> Risk {
    match args.get("action").and_then(Value::as_str) {
        // Leaves the computer: always confirmed.
        Some("telegram") => Risk::High,
        // Reading, transforming, copying, or opening files defaults to
        // Moderate; `Agent::effective_risk` downgrades non-`open` actions to
        // Low only when every canonical target path is attached or shown.
        _ => Risk::Moderate,
    }
}

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "file_action",
        description: "Act on `paths` (or attached/shown files): telegram, zip/unzip, convert:png|jpg|webp|flac|wav|mp3, strip_meta, to_pdf, pdf:png, ocr, extract_text, remux:mp4|mkv, extract_audio, frame, compress, transcribe, copy_files, reveal, open.",
        schema: object(
            json!({
                "action": { "type": "string", "enum": ACTIONS },
                "paths": { "type": "array", "items": { "type": "string" }, "description": "Paths (empty = attached)" }
            }),
            &["action"],
        ),
        risk,
        title: |a| crate::filekit::title_for(a.get("action").and_then(Value::as_str).unwrap_or(""), paths_of(a).len().max(1)),
        timeout: Duration::from_secs(1800),
        parallel_safe: false,
        handler: handler(file_action),
    }]
}

#[cfg(test)]
mod tests {
    use super::risk;
    use crate::tools::Risk;
    use serde_json::json;

    #[test]
    fn file_action_risk_defaults_to_moderate_and_keeps_telegram_high() {
        assert_eq!(risk(&json!({ "action": "telegram" })), Risk::High);
        for action in [
            "extract_text",
            "ocr",
            "zip",
            "unzip",
            "copy_files",
            "transcribe",
            "convert:png",
            "convert:jpg",
            "convert:webp",
            "strip_meta",
            "to_pdf",
            "pdf:png",
            "remux:mp4",
            "extract_audio",
            "compress",
            "open",
            "reveal",
        ] {
            assert_eq!(risk(&json!({ "action": action })), Risk::Moderate, "unexpected risk for {action}");
        }
        assert_eq!(risk(&json!({})), Risk::Moderate);
    }
}
