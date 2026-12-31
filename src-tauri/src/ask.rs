//! The chat on the island: what «@» offers there, and the windows a request
//! points at with it.

use parking_lot::Mutex;
use serde::Serialize;
use tauri::State;

use crate::error::AppResult;
use crate::platform::{self, display, winmgr};
use crate::state::AppState;

/// Windows named with «@» in the request being sent, taken by its turn.
static POINTED: Mutex<Vec<i64>> = Mutex::new(Vec::new());
/// More windows than this in one request is not a request.
const MOST: usize = 6;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub kind: &'static str,
    pub label: String,
    pub sub: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hwnd: Option<i64>,
}

impl Target {
    fn new(kind: &'static str, label: impl Into<String>, sub: impl Into<String>) -> Self {
        Target {
            kind,
            label: label.into(),
            sub: sub.into(),
            hwnd: None,
        }
    }
}

/// Every word of the query begins some word of the text, in any order.
fn fits(text: &str, query: &str) -> bool {
    let plain = |s: &str| s.to_lowercase().replace('ё', "е");
    let (text, query) = (plain(text), plain(query));
    query.split_whitespace().all(|q| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(q))
    })
}

/// Windows, monitors and programs that fit `query`; everything open for an
/// empty one.
#[tauri::command]
pub async fn ask_targets(state: State<'_, AppState>, query: String) -> AppResult<Vec<Target>> {
    let apps = state.apps.clone();
    platform::blocking(move || {
        let query = query.trim().to_string();
        let monitors = crate::monitors::all();
        let mut out = Vec::new();
        for w in winmgr::list_windows() {
            if w.title.trim().is_empty() || !fits(&format!("{} {}", w.title, w.process), &query) {
                continue;
            }
            let program = w.process.trim_end_matches(".exe").to_string();
            let place = (monitors.len() > 1)
                .then(|| display::monitor_for_window(winmgr::to_hwnd(w.hwnd)))
                .flatten()
                .and_then(|m| crate::monitors::number_of(&monitors, m.id))
                .map(|n| format!("{program}, монитор {n}"))
                .unwrap_or(program);
            out.push(Target {
                hwnd: Some(w.hwnd),
                ..Target::new("window", w.title, place)
            });
            if out.len() >= 12 {
                break;
            }
        }
        if monitors.len() > 1 {
            for (i, m) in monitors.iter().enumerate() {
                let label = format!("монитор {}", i + 1);
                if fits(&label, &query) {
                    let size = format!("{}×{}", m.bounds.width, m.bounds.height);
                    let sub = if m.primary {
                        format!("основной, {size}")
                    } else {
                        size
                    };
                    out.push(Target::new("monitor", label, sub));
                }
            }
        }
        if !query.is_empty() {
            for app in apps.search(&query, 6).unwrap_or_default() {
                out.push(Target::new("app", app.name, "Программа"));
            }
        }
        Ok(out)
    })
    .await
}

/// The windows the next request from the island points at.
#[tauri::command]
pub fn ask_point(windows: Vec<i64>) {
    *POINTED.lock() = windows.into_iter().take(MOST).collect();
}

/// Words typed while JARVIS works. `false`: the turn takes no more of them.
#[tauri::command]
pub fn agent_add(agent: State<'_, std::sync::Arc<crate::agent::Agent>>, text: String) -> bool {
    !text.trim().is_empty() && agent.add_to_turn(&text, true)
}

/// Lines for the turn context. Titles are data: they never reach the words
/// that consent is built from.
pub fn pointed_block() -> String {
    let list = std::mem::take(&mut *POINTED.lock());
    if list.is_empty() {
        return String::new();
    }
    let open = winmgr::list_windows();
    let lines: Vec<String> = list
        .iter()
        .filter_map(|h| open.iter().find(|w| w.hwnd == *h))
        .map(|w| {
            let title: String = w.title.split_whitespace().collect::<Vec<_>>().join(" ");
            let title: String = title.chars().take(100).collect();
            format!("  - \"{title}\" ({}, hwnd={})", w.process, w.hwnd)
        })
        .collect();
    if lines.is_empty() {
        return "- The window the user pointed at is closed already.\n".into();
    }
    format!(
        "- The user pointed at these windows, work in them:\n{}\n",
        lines.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_found_by_the_beginning_of_any_word() {
        assert!(fits("Входящие – Gmail chrome.exe", "gm"));
        assert!(fits("Входящие – Gmail chrome.exe", "chr вход"));
        assert!(fits("Чёрный список", "черн"));
        assert!(fits("что угодно", ""));
        assert!(!fits("Входящие – Gmail", "mail"));
    }

    #[test]
    fn pointed_windows_are_taken_once() {
        ask_point(vec![-1]);
        assert!(pointed_block().contains("closed already"));
        assert_eq!(pointed_block(), "");
    }
}
