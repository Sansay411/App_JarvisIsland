//! Executive "Take-Control" tools: live multi-step mission plans, Notch Hub
//! tasks & focus sessions, non-destructive foreground selection grab, verified
//! multi-window layout management, real Win32 PC diagnostics, and neural TTS readout.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

use std::time::Duration;

use serde_json::{json, Value};

use super::{handler, low, object, str_arg, Risk, Tool};

fn moderate(_: &Value) -> Risk {
    Risk::Moderate
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "mission_plan",
            description: "Publish/update live multi-step checklist on the Island & Workspace (for 5+ step tasks). Mark current 'running', upcoming 'pending', finished 'done'/'failed'.",
            schema: object(
                json!({
                    "steps": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "title": { "type": "string" },
                                "status": { "type": "string", "enum": ["pending", "running", "done", "failed"] }
                            },
                            "required": ["id", "title", "status"],
                            "additionalProperties": false
                        }
                    }
                }),
                &["steps"],
            ),
            risk: low,
            title: |a| {
                let n = a.get("steps").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
                format!("План выполнения ({n} шаг.)")
            },
            timeout: Duration::from_secs(5),
            parallel_safe: true,
            handler: handler(imp::mission_plan),
        },
        Tool {
            name: "tasks_manage",
            description: "Manage Notch Hub tasks: list, create (optional scheduled_date YYYY-MM-DD/today/tomorrow, scheduled_time HH:MM, color), complete, toggle, delete.",
            schema: object(
                json!({
                    "action": { "type": "string", "enum": ["list", "create", "complete", "toggle", "delete"] },
                    "id": { "type": "string" },
                    "title": { "type": "string" },
                    "notes": { "type": "string" },
                    "scheduled_date": { "type": "string" },
                    "scheduled_time": { "type": "string" },
                    "color": { "type": "string", "enum": ["blue", "amber", "coral", "emerald", "violet"] }
                }),
                &["action"],
            ),
            risk: low,
            title: |a| match str_arg(a, "action") {
                "create" => format!("Добавить задачу «{}»", str_arg(a, "title")),
                "complete" => "Отметить задачу выполненной".into(),
                "toggle" => "Переключить статус задачи".into(),
                "delete" => "Удалить задачу".into(),
                _ => "Список задач".into(),
            },
            timeout: Duration::from_secs(8),
            parallel_safe: false,
            handler: handler(imp::tasks_manage),
        },
        Tool {
            name: "focus_session",
            description: "Control focus timer (start with `minutes`, `title`, `task_id`, pause, resume, complete, cancel, status).",
            schema: object(
                json!({
                    "action": { "type": "string", "enum": ["status", "start", "pause", "resume", "complete", "cancel"] },
                    "title": { "type": "string" },
                    "minutes": { "type": "integer", "minimum": 1, "maximum": 240 },
                    "task_id": { "type": "string" }
                }),
                &["action"],
            ),
            risk: low,
            title: |a| match str_arg(a, "action") {
                "start" => format!("Фокус на {} мин", a.get("minutes").and_then(Value::as_u64).unwrap_or(25)),
                "pause" => "Пауза фокуса".into(),
                "resume" => "Продолжить фокус".into(),
                "complete" => "Завершить фокус".into(),
                "cancel" => "Остановить фокус".into(),
                _ => "Статус фокуса".into(),
            },
            timeout: Duration::from_secs(8),
            parallel_safe: false,
            handler: handler(imp::focus_session),
        },
        Tool {
            name: "selection_grab",
            description: "Read currently selected text in active window (preserves clipboard).",
            schema: object(json!({}), &[]),
            risk: low,
            title: |_| "Прочитать выделенный текст".into(),
            timeout: Duration::from_secs(6),
            parallel_safe: false,
            handler: handler(imp::selection_grab),
        },
        Tool {
            name: "window_layout",
            description: "Arrange windows: snapshot, restore, tile_pair (`left`/`right`, `ratio`), focus_clean (`keep`).",
            schema: object(
                json!({
                    "action": { "type": "string", "enum": ["snapshot", "restore", "tile_pair", "focus_clean"] },
                    "left": { "type": "string", "description": "Left window query" },
                    "right": { "type": "string", "description": "Right window query" },
                    "ratio": { "type": "string", "enum": ["50-50", "65-35", "60-40"] },
                    "keep": { "type": "array", "items": { "type": "string" }, "description": "Windows to keep" }
                }),
                &["action"],
            ),
            risk: moderate,
            title: |a| match str_arg(a, "action") {
                "snapshot" => "Сохранить расположение окон".into(),
                "restore" => "Восстановить расположение окон".into(),
                "tile_pair" => "Разложить два окна рядом".into(),
                "focus_clean" => "Свернуть лишние окна".into(),
                _ => "Управление раскладкой окон".into(),
            },
            timeout: Duration::from_secs(12),
            parallel_safe: false,
            handler: handler(imp::window_layout),
        },
        Tool {
            name: "system_diagnostics",
            description: "Read PC CPU %, RAM, C: free space, battery/AC, uptime, top 5 memory processes.",
            schema: object(json!({}), &[]),
            risk: low,
            title: |_| "Диагностика системы".into(),
            timeout: Duration::from_secs(10),
            parallel_safe: true,
            handler: handler(imp::system_diagnostics),
        },
        Tool {
            name: "speak_aloud",
            description: "Speak Russian text out loud via TTS.",
            schema: object(
                json!({
                    "text": { "type": "string" },
                    "voice": { "type": "string" },
                    "rate": { "type": "number", "minimum": 0.5, "maximum": 2.0 },
                    "interrupt": { "type": "boolean", "default": true }
                }),
                &["text"],
            ),
            risk: low,
            title: |_| "Озвучить вслух".into(),
            timeout: Duration::from_secs(15),
            parallel_safe: false,
            handler: handler(imp::speak_aloud),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executive_tools_schemas_risks_and_titles_are_valid() {
        let list = tools();
        let names: Vec<&str> = list.iter().map(|t| t.name).collect();
        assert_eq!(
            names,
            [
                "mission_plan",
                "tasks_manage",
                "focus_session",
                "selection_grab",
                "window_layout",
                "system_diagnostics",
                "speak_aloud"
            ]
        );
        for t in &list {
            assert_eq!(t.schema["type"], "object");
            assert_eq!(t.schema["additionalProperties"], false);
            let sample =
                json!({ "action": "tile_pair", "steps": [], "title": "Тест", "minutes": 25 });
            assert!(!(t.title)(&sample).is_empty());
        }
        let wl = list.iter().find(|t| t.name == "window_layout").unwrap();
        assert_eq!((wl.risk)(&json!({"action": "tile_pair"})), Risk::Moderate);
        let mp = list.iter().find(|t| t.name == "mission_plan").unwrap();
        assert_eq!((mp.risk)(&json!({})), Risk::Low);
        assert!(mp.parallel_safe);
        let sd = list
            .iter()
            .find(|t| t.name == "system_diagnostics")
            .unwrap();
        assert_eq!((sd.risk)(&json!({})), Risk::Low);
        assert!(sd.parallel_safe);
    }
}
