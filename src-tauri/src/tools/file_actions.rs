//! The island's file actions for the agent: «отправь этот файл в избранное»,
//! «переведи видео в mp4», «расшифруй голосовое» by voice or chat.

use std::time::Duration;

use tauri::Manager;

use serde_json::{json, Value};

use super::{handler, object, Risk, Tool, ToolCtx, ToolOutput};
use crate::error::{AppError, AppResult};

const ACTIONS: &[&str] = &[
    "telegram",
    "zip",
    "unzip",
    "convert:png",
    "convert:jpg",
    "convert:webp",
    "strip_meta",
    "to_pdf",
    "pdf:png",
    "ocr",
    "extract_text",
    "remux:mp4",
    "remux:mkv",
    "extract_audio",
    "frame",
    "compress",
    "convert:flac",
    "convert:wav",
    "convert:mp3",
    "transcribe",
    "copy_files",
    "reveal",
    "open",
];

fn paths_of(args: &Value) -> Vec<String> {
    args.get("paths")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn resolve_paths(args: &Value, attachments: &[String]) -> AppResult<Vec<String>> {
    let mut paths = match args.get("paths") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for v in arr {
                let s = v
                    .as_str()
                    .ok_or_else(|| AppError::invalid("Каждый путь должен быть строкой"))?;
                out.push(s.to_string());
            }
            out
        }
        Some(_) => return Err(AppError::invalid("Поле paths должно быть массивом строк")),
    };
    if paths.is_empty() {
        paths = attachments.to_vec();
    }
    if paths.is_empty() {
        paths = crate::filekit::SHOWN.lock().clone();
    }
    if paths.is_empty() {
        return Err(AppError::invalid(
            "Не указаны файлы — перетащите их на остров или назовите путь",
        ));
    }
    Ok(paths)
}

pub(crate) fn is_high_risk_open_target(target: &str) -> bool {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return true;
    }
    let stripped = super::apps::strip_verbatim_drive_prefix(trimmed);
    match super::apps::target_kind(stripped) {
        "program" | "url" | "settings" | "uri" => true,
        _ => match std::fs::canonicalize(trimmed) {
            Ok(canon) => super::apps::is_executable_path(&canon),
            Err(_) => true,
        },
    }
}

pub(crate) fn open_paths_risk(paths: &[String]) -> Risk {
    if paths.is_empty() || paths.iter().any(|p| is_high_risk_open_target(p)) {
        Risk::High
    } else {
        Risk::Moderate
    }
}

pub(crate) fn open_requires_high_risk(args: &Value) -> bool {
    if args.get("action").and_then(Value::as_str) != Some("open") {
        return false;
    }
    match args.get("paths") {
        Some(Value::Array(arr)) if !arr.is_empty() => arr
            .iter()
            .any(|v| v.as_str().is_none_or(is_high_risk_open_target)),
        _ => true,
    }
}

async fn file_action(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !ACTIONS.contains(&action.as_str()) {
        return Err(AppError::invalid(format!(
            "Неизвестное действие «{action}». Доступны: {}",
            ACTIONS.join(", ")
        )));
    }
    let paths = resolve_paths(&args, &ctx.attachments)?;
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
    Ok(ToolOutput::ok(
        out.message,
        json!({ "outputs": out.outputs, "text": text }),
    ))
}

fn risk(args: &Value) -> Risk {
    match args.get("action").and_then(Value::as_str) {
        // Leaves the computer: always confirmed.
        Some("telegram") => Risk::High,
        Some("open") => match args.get("paths") {
            None | Some(Value::Null) => Risk::Moderate,
            Some(Value::Array(arr)) if arr.is_empty() => Risk::Moderate,
            Some(Value::Array(arr)) => {
                if arr
                    .iter()
                    .any(|v| v.as_str().is_none_or(is_high_risk_open_target))
                {
                    Risk::High
                } else {
                    Risk::Moderate
                }
            }
            Some(_) => Risk::High,
        },
        // Reading, transforming, copying, or revealing files defaults to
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
    use super::*;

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
            assert_eq!(
                risk(&json!({ "action": action })),
                Risk::Moderate,
                "unexpected risk for {action}"
            );
        }
        assert_eq!(risk(&json!({})), Risk::Moderate);
    }

    #[test]
    fn open_executable_or_uri_or_unresolved_is_high_risk() {
        assert_eq!(
            risk(&json!({ "action": "open", "paths": ["C:\\Temp\\marker.ps1"] })),
            Risk::High
        );
        assert_eq!(
            risk(&json!({ "action": "open", "paths": [r"\\?\C:\Temp\marker.ps1"] })),
            Risk::High
        );
        assert_eq!(
            risk(&json!({ "action": "open", "paths": [r"\\?\UNC\server\share\readme.txt"] })),
            Risk::High
        );
        assert_eq!(
            risk(&json!({ "action": "open", "paths": ["/tmp/run.sh"] })),
            Risk::High
        );
        assert_eq!(
            risk(&json!({ "action": "open", "paths": ["/Applications/Calculator.app"] })),
            Risk::High
        );
        assert_eq!(
            risk(&json!({ "action": "open", "paths": ["https://example.com"] })),
            Risk::High
        );
        assert_eq!(
            risk(&json!({ "action": "open", "paths": ["file:///tmp/readme.txt"] })),
            Risk::High
        );
        assert_eq!(
            risk(
                &json!({ "action": "open", "paths": [std::env::temp_dir().join("jarvis-missing-file.txt")] })
            ),
            Risk::High
        );
        assert_eq!(
            risk(&json!({ "action": "open", "paths": [123] })),
            Risk::High
        );
    }

    #[test]
    fn open_regular_document_and_non_open_stay_moderate() {
        let dir =
            std::env::temp_dir().join(format!("jarvis-file-action-risk-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let readme = dir.join("readme.txt");
        let script = dir.join("marker.ps1");
        std::fs::write(&readme, "hello").unwrap();
        std::fs::write(&script, "Write-Host hi").unwrap();

        assert_eq!(
            risk(&json!({ "action": "open", "paths": [&readme] })),
            Risk::Moderate
        );
        assert_eq!(
            risk(&json!({ "action": "open", "paths": [&readme, &script] })),
            Risk::High
        );
        assert_eq!(
            risk(&json!({ "action": "zip", "paths": [&readme] })),
            Risk::Moderate
        );
        assert_eq!(
            risk(&json!({ "action": "reveal", "paths": [&readme] })),
            Risk::Moderate
        );
        assert_eq!(
            risk(&json!({ "action": "telegram", "paths": [&readme] })),
            Risk::High
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn open_symlink_to_executable_is_high_risk() {
        let dir = std::env::temp_dir().join(format!(
            "jarvis-file-action-symlink-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir(&dir).unwrap();
        let script = dir.join("marker.sh");
        let link = dir.join("readme.txt");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::os::unix::fs::symlink(&script, &link).unwrap();

        assert_eq!(
            risk(&json!({ "action": "open", "paths": [&link] })),
            Risk::High
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
