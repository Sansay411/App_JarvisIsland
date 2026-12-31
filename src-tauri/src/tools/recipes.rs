//! `recipe_manage`: showing a task, and keeping the list of shown ones.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{handler, object, parse, str_arg, Risk, Tool, ToolCtx, ToolOutput};
use crate::error::{AppError, AppResult};
use crate::platform;
use crate::recipes::{self, live, Recipe};

#[derive(Deserialize)]
struct Args {
    action: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    to: String,
}

fn pick(name: &str) -> AppResult<Arc<Recipe>> {
    let shelf = recipes::shelf()?;
    let found = if name.trim().is_empty() {
        shelf.latest()
    } else {
        shelf.find(name)
    };
    found.ok_or_else(|| {
        AppError::not_found(match recipes::names().as_slice() {
            [] => "Мне ещё ничего не показывали".to_string(),
            all => format!("Такого дела нет. Я знаю: {}", all.join(", ")),
        })
    })
}

fn known(list: &[Arc<Recipe>]) -> String {
    match list {
        [] => "Пока ни одного. Скажи «смотри, как я делаю» и покажи".into(),
        [one] => format!("Знаю одно дело: «{}»", one.name),
        many => {
            let names: Vec<String> = many
                .iter()
                .take(6)
                .map(|r| format!("«{}»", r.name))
                .collect();
            let more = many.len().saturating_sub(6);
            let tail = if more > 0 {
                format!(" и ещё {more}")
            } else {
                String::new()
            };
            format!("Знаю дела: {}{tail}", names.join(", "))
        }
    }
}

async fn recipe_manage(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: Args = parse(args)?;
    let app = ctx.app.clone();
    platform::blocking(move || {
        Ok(match a.action.as_str() {
            "start" => {
                let name = Some(a.name.trim().to_string()).filter(|n| !n.is_empty());
                live::start(&app, name)?;
                ToolOutput::ok(
                    "Смотрю. Делай как обычно, а в конце скажи «готово»",
                    json!({ "recording": true }),
                )
            }
            "stop" => {
                let r = live::stop(&app, Some(&a.name))?;
                ToolOutput::ok(
                    live::saved_words(&r),
                    json!({ "name": r.name, "steps": r.steps.len() }),
                )
            }
            "cancel" => {
                if live::cancel(&app) {
                    ToolOutput::ok("Запись отменена, ничего не сохранил", json!({}))
                } else {
                    ToolOutput::fail("Сейчас ничего не записывается", json!({}))
                }
            }
            "list" => {
                let list = recipes::shelf()?.list();
                let all: Vec<Value> = list
                    .iter()
                    .map(|r| {
                        json!({ "name": r.name, "programs": r.programs(), "steps": r.steps.len() })
                    })
                    .collect();
                ToolOutput::ok(known(&list), json!({ "tasks": all }))
            }
            "show" => {
                let r = pick(&a.name)?;
                let texts: Vec<Value> = r
                    .texts()
                    .iter()
                    .map(|(n, step, t)| json!({ "number": n, "step": step + 1, "text": t }))
                    .collect();
                let steps: Vec<String> = r.steps.iter().map(recipes::describe).collect();
                ToolOutput::ok(
                    format!("«{}», {}", r.name, recipes::steps_word(steps.len())),
                    json!({ "steps": steps, "texts": texts, "asksUser": r.hidden }),
                )
            }
            "rename" => {
                let r = recipes::shelf()?.rename(&pick(&a.name)?.id, &a.to)?;
                ToolOutput::ok(format!("Теперь это «{}»", r.name), json!({}))
            }
            "delete" => {
                if a.name.trim().is_empty() {
                    return Err(AppError::invalid("Какое дело удалить?"));
                }
                let r = recipes::shelf()?.delete(&pick(&a.name)?.id)?;
                ToolOutput::ok(format!("Дело «{}» удалено", r.name), json!({}))
            }
            other => return Err(AppError::invalid(format!("Неизвестное действие: {other}"))),
        })
    })
    .await
}

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "recipe_manage",
        description: "Tasks the user shows once: start watching (only when asked), stop, cancel, list, show (steps, numbered texts), rename, delete.",
        schema: object(
            json!({
                "action": { "type": "string", "enum": ["start", "stop", "cancel", "list", "show", "rename", "delete"] },
                "name": { "type": "string", "description": "Empty: the latest" },
                "to": { "type": "string", "description": "New name" }
            }),
            &["action"],
        ),
        risk: |a| match str_arg(a, "action") {
            "delete" => Risk::High,
            _ => Risk::Low,
        },
        title: |a| {
            match str_arg(a, "action") {
                "start" => "Смотрю, как ты делаешь",
                "stop" => "Запоминаю дело",
                "cancel" => "Отменяю запись",
                "rename" => "Переименовываю дело",
                "delete" => "Удаляю дело",
                _ => "Записанные дела",
            }
            .into()
        },
        timeout: Duration::from_secs(40),
        parallel_safe: false,
        handler: handler(recipe_manage),
    }]
}
