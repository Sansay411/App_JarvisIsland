use super::display::Rect;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementInfo {
    pub id: usize,
    pub role: &'static str,
    pub name: String,
    pub value: Option<String>,
    pub rect: Rect,
    pub enabled: bool,
    pub focused: bool,
    pub actions: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub snapshot_id: u64,
    pub hwnd: i64,
    pub window_title: String,
    pub elements: Vec<ElementInfo>,
    pub total_found: usize,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActOutcome {
    pub action: String,
    pub element: String,
    /// State read back after the action, where the pattern exposes one.
    pub after: Option<String>,
}

/// The control the keyboard goes to.
#[derive(Debug, Clone)]
pub struct Focused {
    pub role: &'static str,
    pub name: String,
    pub value: Option<String>,
    pub password: bool,
    /// Text goes in here.
    pub editable: bool,
}

/// Criteria for finding a live UI Automation element in a window.
#[derive(Debug, Clone, Default)]
pub struct ElementQuery {
    pub name: Option<String>,
    pub control_type: Option<String>,
    pub automation_id: Option<String>,
}

/// Resolved UI Automation control with its current physical screen rectangle.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementMatch {
    pub role: &'static str,
    pub name: String,
    pub automation_id: String,
    pub rect: Rect,
}

/// Normalise a caller-supplied control type name to match [`role_name`].
pub fn normalize_role(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    match cleaned.as_str() {
        "btn" | "pushbutton" => "button".into(),
        "textbox" | "textfield" | "input" | "textinput" | "searchbox" => "edit".into(),
        "hyperlink" | "anchor" => "link".into(),
        "check" | "toggle" => "checkbox".into(),
        "dropdown" | "select" | "combo" => "combobox".into(),
        "radiobutton" => "radio".into(),
        "menu" | "popupmenu" => "menu".into(),
        "menuitem" | "option" => "menuitem".into(),
        "tab" => "tabitem".into(),
        "label" | "static" => "text".into(),
        "list" => "list".into(),
        "item" => "listitem".into(),
        other => other.to_string(),
    }
}

/// Score a UIA element candidate against `query`. Returns `None` if it fails
/// any supplied criterion.
pub fn score_element_match(
    role: &str,
    name: &str,
    automation_id: &str,
    enabled: bool,
    rect: Rect,
    query: &ElementQuery,
) -> Option<i32> {
    if rect.width <= 1 || rect.height <= 1 {
        return None;
    }
    let want_id = query
        .automation_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_type = query
        .control_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let want_name = query
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if want_id.is_none() && want_type.is_none() && want_name.is_none() {
        return None;
    }

    let mut score = 0i32;

    if let Some(target_id) = want_id {
        let aid = automation_id.trim();
        if aid.eq_ignore_ascii_case(target_id) {
            score += 120;
        } else if aid.to_lowercase().contains(&target_id.to_lowercase()) {
            score += 70;
        } else {
            return None;
        }
    }

    if let Some(target_type) = want_type {
        let norm = normalize_role(target_type);
        let role_matches = role == norm
            || (norm == "tabitem" && role == "tab")
            || (norm == "button" && role == "splitbutton")
            || (norm == "listitem" && matches!(role, "dataitem" | "treeitem"));
        if !role_matches {
            return None;
        }
        score += 45;
    }

    if let Some(target_name) = want_name {
        let n_low = name.trim().to_lowercase();
        let q_low = target_name.to_lowercase();
        if n_low.is_empty() {
            return None;
        }
        if n_low == q_low {
            score += 100;
        } else if n_low.starts_with(&q_low) {
            score += 75;
        } else if n_low.contains(&q_low) {
            score += 55;
        } else {
            let words: Vec<&str> = q_low.split_whitespace().collect();
            if !words.is_empty() && words.iter().all(|w| n_low.contains(w)) {
                score += 45;
            } else {
                return None;
            }
        }
    }

    if interactive(role) {
        score += 15;
    }
    if enabled {
        score += 5;
    }
    // Prefer compact controls over giant enclosing containers of the same name.
    let area = (rect.width as i64).saturating_mul(rect.height as i64);
    if area > 400_000 {
        score -= 20;
    }
    Some(score)
}

/// Roles a person can press, choose or type into.
/// The control at a point of the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct AtPoint {
    pub role: &'static str,
    pub name: String,
    pub password: bool,
}

pub(super) fn interactive(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "checkbox"
            | "combobox"
            | "edit"
            | "link"
            | "listitem"
            | "menuitem"
            | "radio"
            | "slider"
            | "spinner"
            | "tabitem"
            | "treeitem"
            | "splitbutton"
            | "dataitem"
            | "document"
            | "headeritem"
    )
}
