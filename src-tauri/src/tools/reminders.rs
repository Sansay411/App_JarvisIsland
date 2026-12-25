//! Timers and reminders for the agent («поставь таймер на 25 минут»,
//! «напомни в 18:30 позвонить в банк»).

use std::sync::Arc;
use std::time::Duration;

use chrono::{Local, Utc};
use serde_json::{json, Value};
use tauri::Manager;

use super::{handler, low, object, str_arg, Tool, ToolCtx, ToolOutput};
use crate::error::{AppError, AppResult};
use crate::reminders::{local_hm, parse_local, spoken_duration, Reminders};
use crate::repeat::{capitalize_first, describe_rule, format_next_local, next_after, RepeatRule};

async fn reminder_create(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let kind = match str_arg(&args, "kind") {
        "timer" => "timer",
        "action" => "action",
        _ => "reminder",
    };
    let text = str_arg(&args, "text").trim().to_string();
    let repeat: Option<RepeatRule> = match args.get("repeat").filter(|v| !v.is_null()) {
        Some(v) => {
            let mut rule: RepeatRule = serde_json::from_value(v.clone())
                .map_err(|e| AppError::invalid(format!("Некорректное правило повторения: {e}")))?;
            rule.validate_and_normalize().map_err(AppError::invalid)?;
            Some(rule)
        }
        None => None,
    };

    let now_local = Local::now();
    let due = if let Some(secs) = args
        .get("in_seconds")
        .and_then(Value::as_u64)
        .filter(|s| *s > 0)
    {
        Utc::now() + chrono::Duration::seconds(secs.min(366 * 24 * 3600) as i64)
    } else if let Some(at) = args
        .get("at_local")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        parse_local(at)
            .ok_or_else(|| AppError::invalid("Время нужно в виде «ГГГГ-ММ-ДД ЧЧ:ММ» или «ЧЧ:ММ»"))?
    } else if let Some(rule) = repeat.as_ref() {
        next_after(rule, now_local, 0)
            .ok_or_else(|| {
                AppError::invalid("У этого правила повторения нет будущих срабатываний")
            })?
            .with_timezone(&Utc)
    } else {
        return Err(AppError::invalid("Нужно in_seconds, at_local или repeat"));
    };

    if kind != "timer" && text.is_empty() {
        return Err(AppError::invalid(if kind == "action" {
            "Что сделать?"
        } else {
            "О чём напомнить?"
        }));
    }

    let r =
        ctx.app
            .state::<Arc<Reminders>>()
            .create_with_repeat(kind, &text, due, repeat.as_ref())?;
    let summary = if let Some(rule) = repeat.as_ref() {
        let rule_desc = describe_rule(rule);
        let next_str = format_next_local(due.with_timezone(&Local), now_local);
        match kind {
            "action" => format!(
                "{} сделаю: {}. Ближайшее — {}",
                capitalize_first(&rule_desc),
                text,
                next_str
            ),
            "timer" if text.is_empty() => format!(
                "Повторяющийся таймер ({}). Ближайшее — {}",
                rule_desc, next_str
            ),
            "timer" => format!(
                "Повторяющийся таймер ({}): {}. Ближайшее — {}",
                rule_desc, text, next_str
            ),
            _ => format!(
                "Буду напоминать {}: {}. Ближайшее — {}",
                rule_desc, text, next_str
            ),
        }
    } else {
        let left = (due - Utc::now()).num_seconds().max(1) as u64;
        match kind {
            "timer" => format!(
                "Таймер на {} — до {}",
                spoken_duration(left.div_ceil(5) * 5),
                local_hm(&due)
            ),
            "action" => format!("В {} сделаю: {}", local_hm(&due), text),
            _ => format!("Напомню в {}: {}", local_hm(&due), text),
        }
    };
    let note = (kind == "action")
        .then_some("Runs by itself at dueAt. Do not do it now or in any later turn before then.");
    Ok(ToolOutput::ok(
        summary,
        json!({ "id": r.id, "dueAt": r.due_at, "repeat": r.repeat_label, "note": note }),
    ))
}

fn reminders_list_summary(kind: &str, next_timer_left: Option<u64>, active_count: usize) -> String {
    if kind.is_empty() || kind == "timer" {
        match next_timer_left {
            Some(left) => {
                let more = if active_count > 1 {
                    format!(" Всего активных: {active_count}.")
                } else {
                    String::new()
                };
                format!("До конца таймера {}.{more}", spoken_duration(left.max(1)))
            }
            None if active_count == 0 => match kind {
                "timer" => "Активных таймеров нет".to_string(),
                _ => "Активных таймеров и напоминаний нет".to_string(),
            },
            None => format!("Активных напоминаний: {active_count}"),
        }
    } else if active_count == 0 {
        match kind {
            "action" => "Запланированных действий нет".to_string(),
            _ => "Активных напоминаний нет".to_string(),
        }
    } else {
        format!("Активных напоминаний: {active_count}")
    }
}

async fn reminders_list(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let kind = str_arg(&args, "kind");
    if !matches!(kind, "" | "timer" | "reminder" | "action") {
        return Err(AppError::invalid(
            "kind должен быть timer, reminder или action",
        ));
    }
    let list = ctx.app.state::<Arc<Reminders>>().list();
    let items: Vec<Value> = list
        .iter()
        .filter(|r| kind.is_empty() || r.kind == kind)
        .map(|r| {
            let due = chrono::DateTime::parse_from_rfc3339(&r.due_at)
                .map(|d| d.with_timezone(&Local).format("%d.%m %H:%M").to_string())
                .unwrap_or_default();
            json!({
                "id": r.id,
                "kind": r.kind,
                "text": r.text,
                "due": due,
                "fired": r.fired_at.is_some(),
                "repeat": r.repeat_label,
                "repeating": r.repeat.is_some()
            })
        })
        .collect();
    let reminders = ctx.app.state::<Arc<Reminders>>();
    // A fired alert can stay in the list until the user closes it, but it is
    // no longer an active countdown/reminder and must not inflate the count.
    let active_count = items
        .iter()
        .filter(|item| item.get("fired").and_then(Value::as_bool) != Some(true))
        .count();
    let next_timer_left = reminders.next_timer().map(|t| {
        chrono::DateTime::parse_from_rfc3339(&t.due_at)
            .map(|d| (d.with_timezone(&Utc) - Utc::now()).num_seconds().max(0) as u64)
            .unwrap_or(0)
    });
    let summary = reminders_list_summary(kind, next_timer_left, active_count);
    Ok(ToolOutput::ok(summary, json!({ "items": items })))
}

async fn reminder_cancel(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let reminders = ctx.app.state::<Arc<Reminders>>();
    // No id: «отмени таймер» means the running timer that ends first.
    let id = match args.get("id").and_then(Value::as_i64) {
        Some(id) => id,
        None => reminders
            .next_timer()
            .map(|t| t.id)
            .ok_or_else(|| AppError::not_found("Запущенных таймеров нет"))?,
    };
    let existing = reminders
        .list()
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| AppError::not_found("Такого активного напоминания нет"))?;
    reminders.cancel(id)?;
    let msg = if existing.repeat.is_some() {
        "Отменил серию"
    } else {
        "Отменил"
    };
    Ok(ToolOutput::ok(msg, json!({ "id": id })))
}

async fn reminder_skip(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let id = args
        .get("id")
        .and_then(Value::as_i64)
        .ok_or_else(|| AppError::invalid("Укажи id повторяющегося напоминания"))?;
    let next = ctx.app.state::<Arc<Reminders>>().skip(id)?;
    let summary = match next {
        Some(n) => format!(
            "Пропустил ближайшее. Следующее — {}",
            format_next_local(n.with_timezone(&Local), Local::now())
        ),
        None => "Это было последнее срабатывание, серия завершена".to_string(),
    };
    Ok(ToolOutput::ok(
        summary,
        json!({ "id": id, "nextDueAt": next.map(|n| n.to_rfc3339()) }),
    ))
}

async fn stopwatch(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let sw = ctx.app.state::<Arc<crate::stopwatch::Stopwatch>>();
    let s = match str_arg(&args, "action") {
        "start" => sw.start(),
        "pause" => sw.pause(),
        "lap" => sw.lap(),
        "reset" => sw.reset(),
        _ => sw.status(),
    };
    let time = crate::stopwatch::spoken(s.elapsed_ms());
    let summary = match str_arg(&args, "action") {
        "start" if s.accumulated_ms == 0 => "Секундомер запущен".to_string(),
        "start" => format!("Секундомер продолжает: {time}"),
        "pause" if s.active => format!("Секундомер остановлен: {time}"),
        "lap" if s.active => format!("Круг {}: {time}", s.laps.len()),
        "reset" => "Секундомер сброшен".to_string(),
        _ if !s.active => "Секундомер не запущен".to_string(),
        _ => format!(
            "На секундомере {time}{}",
            if s.running {
                ""
            } else {
                ", он на паузе"
            }
        ),
    };
    Ok(ToolOutput::ok(
        summary,
        json!({ "running": s.running, "elapsed_ms": s.elapsed_ms(), "laps": s.laps }),
    ))
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "reminder_create",
            description: "Set one-shot or repeating timer/reminder/scheduled action. Give in_seconds, at_local ('HH:MM'/'YYYY-MM-DD HH:MM') or repeat.",
            schema: object(
                json!({
                    "kind": { "type": "string", "enum": ["timer", "reminder", "action"] },
                    "text": { "type": "string" },
                    "in_seconds": { "type": "integer", "minimum": 1 },
                    "at_local": { "type": "string", "description": "'YYYY-MM-DD HH:MM' or 'HH:MM'" },
                    "repeat": {
                        "type": "object",
                        "description": "Local recurrence rule",
                        "properties": {
                            "kind": { "type": "string", "enum": ["daily", "weekdays", "weekly", "monthly", "interval"] },
                            "at": { "type": "string", "description": "'HH:MM' (daily/weekdays/weekly/monthly)" },
                            "days": {
                                "type": "array",
                                "items": { "type": "string", "enum": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] },
                                "description": "Weekdays (for weekly or interval)"
                            },
                            "day": { "type": "integer", "minimum": 1, "maximum": 31, "description": "Day of month 1..31" },
                            "every_minutes": { "type": "integer", "minimum": 5, "description": "Interval minutes (min 5)" },
                            "from": { "type": "string", "description": "Start 'HH:MM'" },
                            "to": { "type": "string", "description": "End 'HH:MM'" },
                            "until": { "type": "string", "description": "End date 'YYYY-MM-DD'" },
                            "count": { "type": "integer", "minimum": 1, "description": "Max occurrences" }
                        },
                        "required": ["kind"],
                        "additionalProperties": false
                    }
                }),
                &["kind"],
            ),
            risk: low,
            title: |a| {
                let repeating = a.get("repeat").is_some_and(|v| !v.is_null());
                match str_arg(a, "kind") {
                    "timer" => "Таймер".into(),
                    "action" if repeating => "Задача по расписанию".into(),
                    "action" => "Отложенное действие".into(),
                    _ if repeating => "Повтор напоминания".into(),
                    _ => "Напоминание".into(),
                }
            },
            timeout: Duration::from_secs(5),
            parallel_safe: false,
            handler: handler(reminder_create),
        },
        Tool {
            name: "reminders_list",
            description: "List active timers, reminders and scheduled actions (id, kind, text, local due time, repeat rule, whether it already fired). Optional kind filters to timer, reminder or action.",
            // Keep the allowed values in the description rather than an enum:
            // Qwen's XML tool parser in Ollama can emit malformed markup for
            // this otherwise parameterless optional enum call, and the backend
            // validates the value anyway.
            schema: object(json!({ "kind": { "type": "string", "description": "timer, reminder or action; omit for all" } }), &[]),
            risk: low,
            title: |_| "Напоминания".into(),
            timeout: Duration::from_secs(5),
            parallel_safe: true,
            handler: handler(reminders_list),
        },
        Tool {
            name: "reminder_cancel",
            description: "Cancel a timer, reminder or the entire repeating series by id from reminders_list; without id — the running timer that ends first.",
            schema: object(json!({ "id": { "type": "integer" } }), &[]),
            risk: low,
            title: |_| "Отменить напоминание".into(),
            timeout: Duration::from_secs(5),
            parallel_safe: false,
            handler: handler(reminder_cancel),
        },
        Tool {
            name: "reminder_skip",
            description: "Skip only the next occurrence of a repeating reminder or scheduled action by id, keeping the rest of the series.",
            schema: object(json!({ "id": { "type": "integer" } }), &["id"]),
            risk: low,
            title: |_| "Пропустить напоминание".into(),
            timeout: Duration::from_secs(5),
            parallel_safe: false,
            handler: handler(reminder_skip),
        },
        Tool {
            name: "stopwatch",
            description: "The stopwatch on the island: start (or resume), pause, lap, reset, status (elapsed time).",
            schema: object(json!({ "action": { "type": "string", "enum": ["start", "pause", "lap", "reset", "status"] } }), &["action"]),
            risk: low,
            title: |a| match str_arg(a, "action") {
                "start" => "Запустить секундомер".into(),
                "pause" => "Остановить секундомер".into(),
                "lap" => "Отметить круг".into(),
                "reset" => "Сбросить секундомер".into(),
                _ => "Секундомер".into(),
            },
            timeout: Duration::from_secs(5),
            parallel_safe: false,
            handler: handler(stopwatch),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::reminders_list_summary;

    #[test]
    fn fired_alerts_do_not_count_as_active_reminders() {
        assert_eq!(
            reminders_list_summary("timer", None, 0),
            "Активных таймеров нет"
        );
        assert_eq!(
            reminders_list_summary("", None, 0),
            "Активных таймеров и напоминаний нет"
        );
        assert_eq!(
            reminders_list_summary("timer", None, 1),
            "Активных напоминаний: 1"
        );
        assert_eq!(
            reminders_list_summary("timer", Some(300), 2),
            "До конца таймера 5 минут. Всего активных: 2."
        );
    }
}
