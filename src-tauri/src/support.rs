//! Support utilities: allowlisted path reveal, log/path redaction, and
//! redacted diagnostic ZIP bundle export.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::Serialize;
use zip::write::SimpleFileOptions;

use crate::error::{AppError, AppResult};
use crate::logging::MAX_LOG_BYTES;
use crate::store::TaskRecord;

/// Allowlisted directories that Settings → About is permitted to reveal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportPathTarget {
    Logs,
    Data,
}

impl SupportPathTarget {
    pub fn parse(raw: &str) -> AppResult<Self> {
        match raw.trim() {
            "logs" => Ok(Self::Logs),
            "data" => Ok(Self::Data),
            _ => Err(AppError::invalid("Недопустимая цель для открытия папки")),
        }
    }
}

/// Resolve an allowlisted target (`"logs"` or `"data"`) strictly to the
/// backend-computed directory (or `jarvis.log` inside `logs` when present).
/// Arbitrary filesystem paths from the frontend are rejected.
pub fn resolve_allowlisted_path(
    target: &str,
    log_dir: Option<PathBuf>,
    data_dir: Option<PathBuf>,
) -> AppResult<PathBuf> {
    match SupportPathTarget::parse(target)? {
        SupportPathTarget::Logs => {
            let dir = log_dir.ok_or_else(|| AppError::not_found("Папка журнала недоступна"))?;
            let log_file = dir.join("jarvis.log");
            if log_file.is_file() {
                Ok(log_file)
            } else {
                Ok(dir)
            }
        }
        SupportPathTarget::Data => {
            data_dir.ok_or_else(|| AppError::not_found("Папка данных недоступна"))
        }
    }
}

/// Reveal `path` in the OS file manager (`explorer.exe /select` on Windows,
/// `open -R` on macOS).
pub fn reveal_in_file_manager(path: &Path) -> AppResult<()> {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let arg = format!("/select,\"{}\"", abs.display());
        std::process::Command::new("explorer.exe")
            .raw_arg(&arg)
            .spawn()
            .map_err(|e| AppError::platform(format!("Проводник: {e}")))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&abs)
            .spawn()
            .map_err(|e| AppError::platform(format!("Finder: {e}")))?;
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = abs;
        Err(AppError::unsupported(
            "Открытие папки не поддерживается на этой ОС",
        ))
    }
}

/// Choose the destination folder for exported diagnostic ZIP archives:
/// Downloads → Desktop → temp directory.
pub fn choose_export_dir(
    downloads: Option<PathBuf>,
    desktop: Option<PathBuf>,
    temp: PathBuf,
) -> PathBuf {
    if let Some(d) = downloads.filter(|p| p.is_dir()) {
        return d;
    }
    if let Some(d) = desktop.filter(|p| p.is_dir()) {
        return d;
    }
    temp
}

/// Read up to `max_bytes` from the tail of `path` so oversized log files cannot
/// stall or bloat the diagnostic export.
pub fn read_capped_tail(path: &Path, max_bytes: u64) -> io::Result<String> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let truncated = len > max_bytes;
    if truncated {
        file.seek(SeekFrom::Start(len - max_bytes))?;
    }
    let mut buf = Vec::with_capacity(len.min(max_bytes) as usize);
    file.take(max_bytes).read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    if truncated {
        let body = match text.find('\n') {
            Some(idx) if idx + 1 < text.len() => &text[idx + 1..],
            _ => &text,
        };
        Ok(format!("[truncated to last {max_bytes} bytes]\n{body}"))
    } else {
        Ok(text.into_owned())
    }
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn is_key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}

fn is_path_segment_char(b: u8) -> bool {
    !matches!(
        b,
        b'\\'
            | b'/'
            | b' '
            | b'\t'
            | b'\r'
            | b'\n'
            | b'"'
            | b'\''
            | b','
            | b';'
            | b')'
            | b']'
            | b'}'
            | b'>'
            | b':'
    )
}

/// Replace all occurrences of `needle` with `replacement` (ASCII case-insensitive
/// when `ignore_case` is true).
fn replace_literal(input: &str, needle: &str, replacement: &str, ignore_case: bool) -> String {
    if needle.is_empty() {
        return input.to_string();
    }
    if !ignore_case {
        return input.replace(needle, replacement);
    }
    let hay_lower = input.to_ascii_lowercase();
    let needle_lower = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while let Some(rel) = hay_lower[pos..].find(&needle_lower) {
        let idx = pos + rel;
        out.push_str(&input[pos..idx]);
        out.push_str(replacement);
        pos = idx + needle.len();
    }
    out.push_str(&input[pos..]);
    out
}

/// Redact user home directories, including forward/backslash and JSON-escaped
/// forms, plus generic Windows/macOS/Linux home path prefixes.
fn redact_home_paths(input: &str, home_dir: Option<&Path>) -> String {
    let mut text = input.to_string();
    if let Some(home) = home_dir {
        let raw = home.to_string_lossy();
        let trimmed = raw.trim_end_matches(['\\', '/']);
        if !trimmed.is_empty() {
            let variants = [
                trimmed.replace('\\', "\\\\"),
                trimmed.replace('/', "\\\\"),
                trimmed.replace('/', "\\"),
                trimmed.replace('\\', "/"),
                trimmed.to_string(),
            ];
            for variant in variants {
                if variant.len() >= 3 {
                    text = replace_literal(
                        &text,
                        &variant,
                        "<HOME>",
                        cfg!(windows) || variant.contains(":\\") || variant.contains(":/"),
                    );
                }
            }
        }
    }
    // Generic fallback for any user home paths (Windows, macOS, Linux).
    text = redact_user_segment(&text, "C:\\\\Users\\\\", "C:\\\\Users\\\\<USER>", true);
    text = redact_user_segment(&text, "C:\\Users\\", "C:\\Users\\<USER>", true);
    text = redact_user_segment(&text, "C:/Users/", "C:/Users/<USER>", true);
    text = redact_user_segment(&text, "/Users/", "/Users/<USER>", false);
    text = redact_user_segment(&text, "/home/", "/home/<USER>", false);
    text
}

fn redact_user_segment(
    input: &str,
    prefix: &str,
    replacement_prefix: &str,
    ignore_case: bool,
) -> String {
    let hay = if ignore_case {
        input.to_ascii_lowercase()
    } else {
        input.to_string()
    };
    let needle = if ignore_case {
        prefix.to_ascii_lowercase()
    } else {
        prefix.to_string()
    };
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while let Some(rel) = hay[pos..].find(&needle) {
        let start = pos + rel;
        let seg_start = start + prefix.len();
        let mut seg_end = seg_start;
        while seg_end < bytes.len() && is_path_segment_char(bytes[seg_end]) {
            seg_end += 1;
        }
        if seg_end > seg_start {
            let seg = &input[seg_start..seg_end];
            if seg != "<USER>" && seg != "<HOME>" {
                out.push_str(&input[pos..start]);
                out.push_str(replacement_prefix);
                pos = seg_end;
                continue;
            }
        }
        out.push_str(&input[pos..seg_start]);
        pos = seg_start;
    }
    out.push_str(&input[pos..]);
    out
}

/// Redact `Bearer <token>` headers/strings (case-insensitive).
fn redact_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("bearer ") {
        let start = pos + rel;
        let tok_start = start + "bearer ".len();
        let mut tok_end = tok_start;
        while tok_end < bytes.len() && is_token_char(bytes[tok_end]) {
            tok_end += 1;
        }
        if tok_end - tok_start >= 8 {
            out.push_str(&input[pos..start]);
            out.push_str("Bearer [REDACTED]");
            pos = tok_end;
        } else {
            out.push_str(&input[pos..tok_start]);
            pos = tok_start;
        }
    }
    out.push_str(&input[pos..]);
    out
}

/// Redact Telegram Bot API tokens (`bot123456789:AAH...` or `123456789:AAH...`).
fn redact_telegram_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let mut start = i;
        let has_bot_prefix = i + 3 < bytes.len()
            && input[i..].len() >= 3
            && input.is_char_boundary(i)
            && input.is_char_boundary(i + 3)
            && input[i..i + 3].eq_ignore_ascii_case("bot")
            && bytes[i + 3].is_ascii_digit();

        let digits_start = if has_bot_prefix { i + 3 } else { i };
        if digits_start < bytes.len() && bytes[digits_start].is_ascii_digit() {
            // Ensure we're not in the middle of a longer number unless prefixed by `bot`.
            let boundary_ok = has_bot_prefix
                || digits_start == 0
                || !bytes[digits_start - 1].is_ascii_alphanumeric();
            if boundary_ok {
                let mut d = digits_start;
                while d < bytes.len() && bytes[d].is_ascii_digit() {
                    d += 1;
                }
                let digit_count = d - digits_start;
                if (7..=12).contains(&digit_count) && d < bytes.len() && bytes[d] == b':' {
                    let mut t = d + 1;
                    while t < bytes.len() && is_key_char(bytes[t]) {
                        t += 1;
                    }
                    let token_len = t - (d + 1);
                    if token_len >= 20 {
                        if has_bot_prefix {
                            out.push_str("bot[REDACTED_TELEGRAM_TOKEN]");
                        } else {
                            out.push_str("[REDACTED_TELEGRAM_TOKEN]");
                        }
                        i = t;
                        continue;
                    }
                }
            }
        }
        // Advance one UTF-8 char.
        let ch = input[start..].chars().next().unwrap();
        out.push(ch);
        start += ch.len_utf8();
        i = start;
    }
    out
}

/// Redact well-known API key prefixes (`sk-...`, `AIza...`, `AKIA...`,
/// `ghp_...`, `github_pat_...`, `j1.<uuid>.<hmac>`).
fn redact_prefixed_keys(input: &str) -> String {
    const PREFIXES: &[(&str, usize)] = &[
        ("sk-proj-", 16),
        ("sk-ant-", 16),
        ("sk-", 16),
        ("AIza", 20),
        ("AKIA", 16),
        ("github_pat_", 20),
        ("ghp_", 20),
        ("gho_", 20),
        ("ghu_", 20),
        ("ghs_", 20),
        ("ghr_", 20),
    ];

    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let boundary_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if boundary_ok && input.is_char_boundary(i) {
            let rest = &input[i..];
            // Jarvis Cloud device token: j1.<uuid>.<hmac>
            if rest.starts_with("j1.") {
                let mut end = i + 3;
                while end < bytes.len() && (is_key_char(bytes[end]) || bytes[end] == b'.') {
                    end += 1;
                }
                let candidate = &input[i..end];
                if candidate.matches('.').count() >= 2 && candidate.len() >= 20 {
                    out.push_str("[REDACTED_KEY]");
                    i = end;
                    continue;
                }
            }
            let mut matched = None;
            for &(prefix, min_tail) in PREFIXES {
                if rest.starts_with(prefix) {
                    let mut end = i + prefix.len();
                    while end < bytes.len() && is_key_char(bytes[end]) {
                        end += 1;
                    }
                    if end - (i + prefix.len()) >= min_tail {
                        matched = Some(end);
                        break;
                    }
                }
            }
            if let Some(end) = matched {
                out.push_str("[REDACTED_KEY]");
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Redact key-value assignments such as `api_key=...`, `x-goog-api-key: ...`,
/// `authorization: ...`, `token=...`, `secret=...`, `password=...`.
fn redact_key_value_secrets(input: &str) -> String {
    const KEYS: &[&str] = &[
        "x-goog-api-key",
        "x-api-key",
        "authorization",
        "api_key",
        "apikey",
        "api-key",
        "access_token",
        "refresh_token",
        "bot_token",
        "client_secret",
        "secret",
        "password",
        "token",
    ];

    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let boundary_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if boundary_ok && input.is_char_boundary(i) {
            let rest_lower = &lower[i..];
            let mut matched_key: Option<usize> = None;
            for &key in KEYS {
                if rest_lower.starts_with(key) {
                    matched_key = Some(key.len());
                    break;
                }
            }
            if let Some(klen) = matched_key {
                let mut j = i + klen;
                // Optional closing quote in JSON `"api_key": "..."`
                if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                    j += 1;
                }
                while j < bytes.len() && bytes[j] == b' ' {
                    j += 1;
                }
                if j < bytes.len() && matches!(bytes[j], b'=' | b':') {
                    j += 1;
                    while j < bytes.len() && bytes[j] == b' ' {
                        j += 1;
                    }
                    let quote = if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
                        let q = bytes[j];
                        j += 1;
                        Some(q)
                    } else {
                        None
                    };
                    let val_start = j;
                    let mut val_end = j;
                    if let Some(q) = quote {
                        while val_end < bytes.len()
                            && bytes[val_end] != q
                            && bytes[val_end] != b'\n'
                            && bytes[val_end] != b'\r'
                        {
                            val_end += 1;
                        }
                    } else {
                        while val_end < bytes.len() && is_token_char(bytes[val_end]) {
                            val_end += 1;
                        }
                    }
                    let val = &input[val_start..val_end];
                    // Avoid redacting placeholders or very short non-secret words like `null`/`true`/`false`.
                    let is_benign = val.is_empty()
                        || val.eq_ignore_ascii_case("null")
                        || val.eq_ignore_ascii_case("none")
                        || val.eq_ignore_ascii_case("true")
                        || val.eq_ignore_ascii_case("false")
                        || val.eq_ignore_ascii_case("bearer")
                        || val.starts_with("[REDACTED");
                    if !is_benign && val.len() >= 6 {
                        out.push_str(&input[i..val_start]);
                        out.push_str("[REDACTED]");
                        i = val_end;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Redact secrets (API keys, bearer tokens, Telegram bot tokens, key-value
/// credentials) and local user home directory paths from text before export.
pub fn redact_text(input: &str, home_dir: Option<&Path>) -> String {
    let s = redact_home_paths(input, home_dir);
    let s = redact_bearer_tokens(&s);
    let s = redact_telegram_tokens(&s);
    let s = redact_prefixed_keys(&s);
    redact_key_value_secrets(&s)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedTaskSummary {
    pub id: String,
    pub status: String,
    pub steps: i64,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSummary {
    pub exported_at_utc: String,
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub os_info: String,
    pub included_files: Vec<String>,
    pub failed_tasks: Vec<FailedTaskSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub files: usize,
    pub bytes: u64,
}

pub fn os_info_string() -> String {
    format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH)
}

fn unique_zip_path(dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.zip"));
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let candidate = dir.join(format!("{stem}-{n}.zip"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}.zip", uuid::Uuid::new_v4()))
}

/// Build a redacted diagnostic ZIP bundle in `out_dir` containing:
/// - `jarvis.log` (if present, capped to `MAX_LOG_BYTES`, redacted)
/// - `jarvis.log.1` (if present, capped to `MAX_LOG_BYTES`, redacted)
/// - `diagnostics.json` (redacted JSON of `diagnostics_json`)
/// - `summary.json` (app version, OS info, and redacted recent failed task errors)
pub fn build_diagnostics_zip(
    log_dir: Option<&Path>,
    out_dir: &Path,
    home_dir: Option<&Path>,
    app_version: &str,
    os_info: &str,
    diagnostics_json: &str,
    recent_tasks: &[TaskRecord],
) -> AppResult<ExportResult> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| AppError::Storage(format!("Не удалось создать папку для архива: {e}")))?;

    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let zip_path = unique_zip_path(out_dir, &format!("jarvis-diagnostics-{stamp}"));

    let failed_tasks: Vec<FailedTaskSummary> = recent_tasks
        .iter()
        .filter(|t| {
            t.status == "failed" || t.error.as_deref().is_some_and(|e| !e.trim().is_empty())
        })
        .filter_map(|t| {
            let err = t.error.as_deref()?.trim();
            if err.is_empty() {
                return None;
            }
            Some(FailedTaskSummary {
                id: t.id.clone(),
                status: t.status.clone(),
                steps: t.steps,
                started_at: t.started_at.clone(),
                finished_at: t.finished_at.clone(),
                error: redact_text(err, home_dir),
            })
        })
        .collect();

    let file = File::create(&zip_path)
        .map_err(|e| AppError::Storage(format!("Не удалось создать архив: {e}")))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut included_files = Vec::new();

    if let Some(dir) = log_dir {
        for name in ["jarvis.log", "jarvis.log.1"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                let raw = read_capped_tail(&candidate, MAX_LOG_BYTES)
                    .map_err(|e| AppError::Storage(format!("Не удалось прочитать {name}: {e}")))?;
                let clean = redact_text(&raw, home_dir);
                zip.start_file(name, opts)
                    .map_err(|e| AppError::Storage(format!("Архив: {e}")))?;
                zip.write_all(clean.as_bytes())
                    .map_err(|e| AppError::Storage(format!("Архив: {e}")))?;
                included_files.push(name.to_string());
            }
        }
    }

    let clean_diag = redact_text(diagnostics_json, home_dir);
    zip.start_file("diagnostics.json", opts)
        .map_err(|e| AppError::Storage(format!("Архив: {e}")))?;
    zip.write_all(clean_diag.as_bytes())
        .map_err(|e| AppError::Storage(format!("Архив: {e}")))?;
    included_files.push("diagnostics.json".to_string());

    included_files.push("summary.json".to_string());
    let summary = ExportSummary {
        exported_at_utc: Utc::now().to_rfc3339(),
        app_version: app_version.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        os_info: os_info.to_string(),
        included_files: included_files.clone(),
        failed_tasks,
    };
    let summary_json = serde_json::to_string_pretty(&summary)
        .map_err(|e| AppError::internal(format!("Сериализация сводки: {e}")))?;
    let clean_summary = redact_text(&summary_json, home_dir);
    zip.start_file("summary.json", opts)
        .map_err(|e| AppError::Storage(format!("Архив: {e}")))?;
    zip.write_all(clean_summary.as_bytes())
        .map_err(|e| AppError::Storage(format!("Архив: {e}")))?;

    zip.finish()
        .map_err(|e| AppError::Storage(format!("Архив: {e}")))?;

    let bytes = std::fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
    Ok(ExportResult {
        path: zip_path.display().to_string(),
        files: included_files.len(),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("jarvis-support-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn allowlist_accepts_logs_and_data_and_rejects_arbitrary_paths() {
        let dir = temp_test_dir("allowlist");
        let log_dir = dir.join("logs");
        let data_dir = dir.join("data");
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();

        // Without jarvis.log yet, resolves to log_dir.
        assert_eq!(
            resolve_allowlisted_path("logs", Some(log_dir.clone()), Some(data_dir.clone()))
                .unwrap(),
            log_dir
        );

        // Once jarvis.log exists, resolves to jarvis.log.
        let log_file = log_dir.join("jarvis.log");
        std::fs::write(&log_file, b"hello").unwrap();
        assert_eq!(
            resolve_allowlisted_path("logs", Some(log_dir.clone()), Some(data_dir.clone()))
                .unwrap(),
            log_file
        );

        // Data resolves to data_dir.
        assert_eq!(
            resolve_allowlisted_path("data", Some(log_dir.clone()), Some(data_dir.clone()))
                .unwrap(),
            data_dir
        );

        // Arbitrary paths or unknown targets are rejected.
        for bad in [
            "",
            "C:\\Windows",
            "/etc/passwd",
            "../logs",
            "logs/jarvis.log",
            "secrets",
        ] {
            assert!(
                resolve_allowlisted_path(bad, Some(log_dir.clone()), Some(data_dir.clone()))
                    .is_err(),
                "expected {bad:?} to be rejected"
            );
        }

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn redacts_api_keys_bearer_telegram_and_home_paths() {
        let home = PathBuf::from(r"C:\Users\Alice");
        let sample = concat!(
            "Opening C:\\Users\\Alice\\AppData\\Local\\dev.jarvis.desktop\\logs\\jarvis.log\n",
            "JSON path: \"C:\\\\Users\\\\Alice\\\\Documents\\\\notes.md\"\n",
            "Unix path: /Users/bob/Library/Application Support/dev.jarvis.desktop\n",
            "Linux path: /home/charlie/.config/jarvis\n",
            "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.payload.sig\n",
            "OpenAI key: sk-proj-1234567890abcdef1234567890abcdef\n",
            "Gemini key: AIzaSyD-1234567890abcdef1234567890abcd\n",
            "Cloud token: j1.550e8400-e29b-41d4-a716-446655440000.abcdef1234567890\n",
            "Telegram URL: https://api.telegram.org/bot123456789:AAH1234567890abcdefGHIJKLmnopQRST/getUpdates\n",
            "Raw TG: 987654321:BBH1234567890abcdefGHIJKLmnopQRST\n",
            "Header x-goog-api-key: supersecretvalue12345\n",
            "Query api_key=my_secret_key_987654&foo=bar\n",
        );

        let cleaned = redact_text(sample, Some(&home));

        assert!(
            !cleaned.contains("Alice"),
            "Windows home username leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("bob"),
            "macOS home username leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("charlie"),
            "Linux home username leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("eyJhbGci"),
            "Bearer token leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("sk-proj-1234"),
            "OpenAI key leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("AIzaSyD-"),
            "Gemini key leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("550e8400-e29b"),
            "Jarvis cloud token leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("123456789:AAH"),
            "Telegram URL token leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("987654321:BBH"),
            "Telegram raw token leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("supersecretvalue12345"),
            "x-goog-api-key leaked: {cleaned}"
        );
        assert!(
            !cleaned.contains("my_secret_key_987654"),
            "api_key query param leaked: {cleaned}"
        );
        assert!(
            cleaned.contains("<HOME>"),
            "expected <HOME> marker: {cleaned}"
        );
        assert!(
            cleaned.contains("Bearer [REDACTED]"),
            "expected redacted bearer: {cleaned}"
        );
        assert!(
            cleaned.contains("[REDACTED_TELEGRAM_TOKEN]"),
            "expected redacted telegram token: {cleaned}"
        );
        assert!(
            cleaned.contains("[REDACTED_KEY]"),
            "expected redacted key: {cleaned}"
        );
        assert!(
            cleaned.contains("&foo=bar"),
            "non-secret query param should remain: {cleaned}"
        );
    }

    #[test]
    fn capped_tail_reads_only_recent_bytes_when_oversized() {
        let dir = temp_test_dir("capped");
        let file = dir.join("big.log");
        let content = "line1-old-data\nline2-old-data\nline3-newest\n";
        std::fs::write(&file, content).unwrap();

        let tail = read_capped_tail(&file, 20).unwrap();
        assert!(tail.starts_with("[truncated to last 20 bytes]\n"));
        assert!(tail.contains("line3-newest"));
        assert!(!tail.contains("line1-old-data"));

        let full = read_capped_tail(&file, 1024).unwrap();
        assert_eq!(full, content);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn choose_export_dir_falls_back_from_downloads_to_desktop_to_temp() {
        let dir = temp_test_dir("outdir");
        let dl = dir.join("downloads");
        let desk = dir.join("desktop");
        let tmp = dir.join("temp");
        std::fs::create_dir_all(&desk).unwrap();
        std::fs::create_dir_all(&tmp).unwrap();

        // Missing downloads falls back to desktop.
        assert_eq!(
            choose_export_dir(Some(dl.clone()), Some(desk.clone()), tmp.clone()),
            desk
        );
        // Existing downloads wins.
        std::fs::create_dir_all(&dl).unwrap();
        assert_eq!(
            choose_export_dir(Some(dl.clone()), Some(desk.clone()), tmp.clone()),
            dl
        );
        // Missing both falls back to temp.
        assert_eq!(choose_export_dir(None, None, tmp.clone()), tmp);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn builds_redacted_diagnostics_zip_with_logs_diagnostics_and_failed_tasks() {
        let dir = temp_test_dir("zip");
        let log_dir = dir.join("logs");
        let out_dir = dir.join("out");
        std::fs::create_dir_all(&log_dir).unwrap();
        std::fs::write(
            log_dir.join("jarvis.log"),
            "INFO token=sk-1234567890abcdef1234567890abcdef path=/Users/secretuser/file.txt\n",
        )
        .unwrap();
        std::fs::write(
            log_dir.join("jarvis.log.1"),
            "WARN Authorization: Bearer supersecretbearertoken12345\n",
        )
        .unwrap();

        let tasks = vec![
            TaskRecord {
                id: "t-ok".into(),
                request: "Sensitive user request that must not be exported".into(),
                status: "completed".into(),
                steps: 2,
                error: None,
                started_at: "2026-12-24T10:00:00Z".into(),
                finished_at: Some("2026-12-24T10:00:05Z".into()),
            },
            TaskRecord {
                id: "t-fail".into(),
                request: "Private prompt text".into(),
                status: "failed".into(),
                steps: 3,
                error: Some("Provider failed with key AIzaSyD-1234567890abcdef1234567890abcd in /Users/secretuser/app".into()),
                started_at: "2026-12-24T10:05:00Z".into(),
                finished_at: Some("2026-12-24T10:05:02Z".into()),
            },
        ];

        let home = PathBuf::from("/Users/secretuser");
        let res = build_diagnostics_zip(
            Some(&log_dir),
            &out_dir,
            Some(&home),
            "0.13.0",
            "windows (x86_64)",
            r#"{"uptimeSecs":120,"trackerHz":60.0,"monitors":[],"workingSetMb":95.2}"#,
            &tasks,
        )
        .unwrap();

        assert_eq!(res.files, 4);
        assert!(res.bytes > 0);

        let file = File::open(&res.path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        assert_eq!(archive.len(), 4);

        let mut read_entry = |name: &str| {
            let mut f = archive.by_name(name).unwrap();
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            s
        };

        let log_main = read_entry("jarvis.log");
        assert!(!log_main.contains("sk-123456"));
        assert!(!log_main.contains("secretuser"));

        let log_prev = read_entry("jarvis.log.1");
        assert!(!log_prev.contains("supersecretbearertoken12345"));

        let diag = read_entry("diagnostics.json");
        assert!(diag.contains("\"uptimeSecs\":120"));

        let summary = read_entry("summary.json");
        assert!(summary.contains("\"appVersion\": \"0.13.0\""));
        assert!(summary.contains("\"t-fail\""));
        assert!(!summary.contains("\"t-ok\""));
        assert!(!summary.contains("Private prompt text"));
        assert!(!summary.contains("Sensitive user request"));
        assert!(!summary.contains("AIzaSyD-"));
        assert!(!summary.contains("secretuser"));

        let _ = std::fs::remove_dir_all(dir);
    }
}
