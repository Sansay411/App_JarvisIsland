//! Tools over the user's notes folder («второй мозг», `crate::brain`).

use std::time::Duration;

use serde_json::{json, Value};

use super::{handler, low, object, str_arg, Risk, Tool, ToolCtx, ToolOutput};
use crate::brain::{self, WriteMode};
use crate::error::{AppError, AppResult};

fn root_of(ctx: &ToolCtx) -> AppResult<std::path::PathBuf> {
    brain::root(&ctx.state().store.settings()).ok_or_else(|| {
        AppError::invalid("Папка заметок не подключена: Настройки → Память → «Второй мозг»")
    })
}

async fn brain_search(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let root = root_of(&ctx)?;
    let query = str_arg(&args, "query").trim().to_string();
    if query.is_empty() {
        return Err(AppError::invalid("Пустой запрос"));
    }
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
    let hits = tokio::task::spawn_blocking(move || brain::search(&root, &query, limit))
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;
    if hits.is_empty() {
        return Ok(ToolOutput::ok(
            "В заметках ничего не нашёл",
            json!({ "hits": [] }),
        ));
    }
    let data: Vec<Value> = hits
        .iter()
        .map(|h| json!({ "path": h.path, "lines": h.lines.iter().map(|(n, t)| format!("{n}: {t}")).collect::<Vec<_>>() }))
        .collect();
    Ok(ToolOutput::ok(
        format!("Нашёл в заметках: {}", hits.len()),
        json!({ "hits": data }),
    ))
}

async fn brain_read(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let root = root_of(&ctx)?;
    let rel = str_arg(&args, "path").trim().to_string();
    let from = args
        .get("from_line")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1) as usize;
    tokio::task::spawn_blocking(move || -> AppResult<ToolOutput> {
        let path = brain::resolve(&root, &rel)?;
        if path.is_dir() || rel.is_empty() {
            let dir = if rel.is_empty() { root.clone() } else { path };
            let mut items: Vec<String> = std::fs::read_dir(&dir)?
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        return None;
                    }
                    Some(if e.file_type().ok()?.is_dir() {
                        format!("{name}/")
                    } else {
                        name
                    })
                })
                .collect();
            items.sort();
            items.truncate(200);
            return Ok(ToolOutput::ok(
                format!(
                    "Папка {}: {} элементов",
                    brain::rel_of(&root, &dir),
                    items.len()
                ),
                json!({ "dir": brain::rel_of(&root, &dir), "items": items }),
            ));
        }
        if !path.is_file() {
            return Err(AppError::not_found(format!("Заметки «{rel}» нет")));
        }
        let bytes = std::fs::read(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        let mut out = String::new();
        let mut last = from;
        for (i, line) in text.lines().enumerate().skip(from - 1) {
            if out.len() + line.len() > brain::MAX_READ_BYTES {
                break;
            }
            out.push_str(line);
            out.push('\n');
            last = i + 1;
        }
        let total = text.lines().count();
        let more = last < total;
        Ok(ToolOutput::ok(
            format!("Прочитал {}", brain::rel_of(&root, &path)),
            json!({
                "path": brain::rel_of(&root, &path),
                "text": out,
                "lines": format!("{from}-{last} of {total}"),
                "more": if more { json!({ "from_line": last + 1 }) } else { Value::Null },
            }),
        ))
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?
}

fn mode_of(args: &Value) -> WriteMode {
    match str_arg(args, "mode") {
        "append" => WriteMode::Append,
        "replace" => WriteMode::Replace,
        _ => WriteMode::Create,
    }
}

async fn brain_write(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let root = root_of(&ctx)?;
    let rel = str_arg(&args, "path").trim().to_string();
    let content = str_arg(&args, "content").to_string();
    if rel.is_empty() || content.trim().is_empty() {
        return Err(AppError::invalid("Нужны путь и текст заметки"));
    }
    let mode = mode_of(&args);
    let written = tokio::task::spawn_blocking(move || brain::write(&root, &rel, &content, mode))
        .await
        .map_err(|e| AppError::internal(e.to_string()))??;
    let verb = match mode {
        WriteMode::Append => "Дописал",
        WriteMode::Replace => "Переписал",
        WriteMode::Create => "Сохранил",
    };
    Ok(ToolOutput::ok(
        format!("{verb} заметку {written}"),
        json!({ "path": written }),
    ))
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "brain_search",
            description: "Search the user's notes folder (second brain) by words; returns note paths and matching lines.",
            schema: object(json!({ "query": { "type": "string" }, "limit": { "type": "integer" } }), &["query"]),
            risk: low,
            title: |a| format!("Ищу в заметках: {}", str_arg(a, "query")),
            timeout: Duration::from_secs(20),
            parallel_safe: true,
            handler: handler(brain_search),
        },
        Tool {
            name: "brain_read",
            description: "Read a note (or list a folder) of the user's notes by relative path; empty path lists the root.",
            schema: object(json!({ "path": { "type": "string" }, "from_line": { "type": "integer" } }), &["path"]),
            risk: low,
            title: |a| format!("Читаю заметку {}", str_arg(a, "path")),
            timeout: Duration::from_secs(10),
            parallel_safe: true,
            handler: handler(brain_read),
        },
        Tool {
            name: "brain_write",
            description: "Write a Markdown note into the user's notes (default folder _research/; _raw/ is read-only). mode: create (default, never overwrites), append, replace.",
            schema: object(
                json!({
                    "path": { "type": "string", "description": "Relative path, e.g. _research/итоги встречи.md" },
                    "content": { "type": "string" },
                    "mode": { "type": "string", "enum": ["create", "append", "replace"] }
                }),
                &["path", "content"],
            ),
            risk: |a| if str_arg(a, "mode") == "replace" { Risk::Moderate } else { Risk::Low },
            title: |a| format!("Записываю заметку {}", str_arg(a, "path")),
            timeout: Duration::from_secs(10),
            parallel_safe: false,
            handler: handler(brain_write),
        },
    ]
}
