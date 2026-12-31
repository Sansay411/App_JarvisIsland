//! Windows UI Automation: structured inspection of unfamiliar interfaces
//! and pattern-based actions (Invoke, Value, Toggle, SelectionItem,
//! ExpandCollapse, ScrollItem). Preferred over pixel clicking; the visual
//! fallback lives in `input`.
//!
//! A snapshot keeps the element references so a later action can target
//! "[12]" from the list the model saw. Elements are re-validated before use.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;

use super::display::Rect;
use super::input;
use crate::error::{AppError, AppResult};

struct Element(IUIAutomationElement);
// UIA client objects are free-threaded (MTA); JARVIS only touches them from
// COM-initialised blocking-pool threads.
unsafe impl Send for Element {}

pub use super::data_uia::{AtPoint, ElementInfo};

use super::data_uia::interactive;
pub use super::data_uia::Snapshot;

struct Stored {
    id: u64,
    elements: Vec<Element>,
    infos: Vec<ElementInfo>,
}

static LAST: Mutex<VecDeque<Stored>> = Mutex::new(VecDeque::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
const MAX_SNAPSHOTS: usize = 6;

fn automation() -> AppResult<IUIAutomation> {
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        // Don't hang on unresponsive apps.
        if let Ok(u2) = uia.cast::<IUIAutomation2>() {
            let _ = u2.SetConnectionTimeout(2000);
            let _ = u2.SetTransactionTimeout(4000);
        }
        Ok(uia)
    }
}

fn role_name(ct: UIA_CONTROLTYPE_ID) -> &'static str {
    match ct.0 {
        50000 => "button",
        50001 => "calendar",
        50002 => "checkbox",
        50003 => "combobox",
        50004 => "edit",
        50005 => "link",
        50006 => "image",
        50007 => "listitem",
        50008 => "list",
        50009 => "menu",
        50010 => "menubar",
        50011 => "menuitem",
        50012 => "progressbar",
        50013 => "radio",
        50014 => "scrollbar",
        50015 => "slider",
        50016 => "spinner",
        50017 => "statusbar",
        50018 => "tab",
        50019 => "tabitem",
        50020 => "text",
        50021 => "toolbar",
        50022 => "tooltip",
        50023 => "tree",
        50024 => "treeitem",
        50025 => "custom",
        50026 => "group",
        50027 => "thumb",
        50028 => "datagrid",
        50029 => "dataitem",
        50030 => "document",
        50031 => "splitbutton",
        50032 => "window",
        50033 => "pane",
        50034 => "header",
        50035 => "headeritem",
        50036 => "table",
        50037 => "titlebar",
        50038 => "separator",
        _ => "other",
    }
}

fn cached_bool(e: &IUIAutomationElement, prop: UIA_PROPERTY_ID) -> bool {
    unsafe {
        e.GetCachedPropertyValue(prop)
            .ok()
            .and_then(|v| bool::try_from(&v).ok())
            .unwrap_or(false)
    }
}

/// Inspect a window (default: the foreground window).
pub fn snapshot(hwnd: HWND, budget: usize) -> AppResult<Snapshot> {
    let started = Instant::now();
    let uia = automation()?;
    unsafe {
        let root = uia
            .ElementFromHandle(hwnd)
            .map_err(|_| AppError::not_found("Окно недоступно для UI Automation"))?;
        let title = root
            .CurrentName()
            .map(|b| b.to_string())
            .unwrap_or_default();
        let cache = uia.CreateCacheRequest()?;
        for p in [
            UIA_NamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_HasKeyboardFocusPropertyId,
            UIA_ValueValuePropertyId,
            UIA_IsInvokePatternAvailablePropertyId,
            UIA_IsValuePatternAvailablePropertyId,
            UIA_IsTogglePatternAvailablePropertyId,
            UIA_IsSelectionItemPatternAvailablePropertyId,
            UIA_IsExpandCollapsePatternAvailablePropertyId,
            UIA_IsScrollItemPatternAvailablePropertyId,
        ] {
            cache.AddProperty(p)?;
        }
        let on_screen =
            uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        let control = uia.ControlViewCondition()?;
        let cond = uia.CreateAndCondition(&on_screen, &control)?;
        let found = root.FindAllBuildCache(TreeScope_Descendants, &cond, &cache)?;
        let total = found.Length()? as usize;

        let mut primary = Vec::new();
        let mut secondary = Vec::new();
        for i in 0..total as i32 {
            let Ok(e) = found.GetElement(i) else { continue };
            let role = role_name(e.CachedControlType().unwrap_or_default());
            let name = e
                .CachedName()
                .map(|b| b.to_string())
                .unwrap_or_default()
                .trim()
                .to_string();
            let r = e.CachedBoundingRectangle().unwrap_or_default();
            let rect: Rect = r.into();
            if rect.width <= 1 || rect.height <= 1 {
                continue;
            }
            let is_interactive = interactive(role);
            if !is_interactive && name.is_empty() {
                continue;
            }
            let mut actions = Vec::new();
            if cached_bool(&e, UIA_IsInvokePatternAvailablePropertyId) {
                actions.push("invoke");
            }
            if cached_bool(&e, UIA_IsValuePatternAvailablePropertyId) {
                actions.push("set_value");
            }
            if cached_bool(&e, UIA_IsTogglePatternAvailablePropertyId) {
                actions.push("toggle");
            }
            if cached_bool(&e, UIA_IsSelectionItemPatternAvailablePropertyId) {
                actions.push("select");
            }
            if cached_bool(&e, UIA_IsExpandCollapsePatternAvailablePropertyId) {
                actions.push("expand");
            }
            if cached_bool(&e, UIA_IsScrollItemPatternAvailablePropertyId) {
                actions.push("scroll_into_view");
            }
            actions.push("click");
            let value = e
                .GetCachedPropertyValue(UIA_ValueValuePropertyId)
                .ok()
                .and_then(|v| BSTR::try_from(&v).ok())
                .map(|b| b.to_string())
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(200).collect());
            let info = ElementInfo {
                id: 0,
                role,
                name: name.chars().take(120).collect(),
                value,
                rect,
                enabled: cached_bool(&e, UIA_IsEnabledPropertyId),
                focused: cached_bool(&e, UIA_HasKeyboardFocusPropertyId),
                actions,
            };
            if is_interactive {
                primary.push((i, e, info));
            } else {
                secondary.push((i, e, info));
            }
        }
        // Interactive elements first, labels fill the remaining budget; keep
        // document order within the final list.
        let mut chosen: Vec<_> = primary.into_iter().take(budget).collect();
        let room = budget.saturating_sub(chosen.len());
        chosen.extend(secondary.into_iter().take(room));
        chosen.sort_by_key(|(i, _, _)| *i);

        let mut elements = Vec::with_capacity(chosen.len());
        let mut infos = Vec::with_capacity(chosen.len());
        for (idx, (_, e, mut info)) in chosen.into_iter().enumerate() {
            info.id = idx;
            elements.push(Element(e));
            infos.push(info);
        }
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        {
            let mut last = LAST.lock();
            last.push_front(Stored {
                id,
                elements,
                infos: infos.clone(),
            });
            while last.len() > MAX_SNAPSHOTS {
                last.pop_back();
            }
        }
        Ok(Snapshot {
            snapshot_id: id,
            hwnd: hwnd.0 as isize as i64,
            window_title: title,
            elements: infos,
            total_found: total,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }
}

/// Compact, token-efficient rendering for the model.
pub fn render(s: &Snapshot) -> String {
    let mut out = String::new();
    for e in &s.elements {
        let mut line = format!("[{}] {}", e.id, e.role);
        if !e.name.is_empty() {
            line.push_str(&format!(" \"{}\"", e.name.replace('\n', " ")));
        }
        if let Some(v) = &e.value {
            line.push_str(&format!(" value=\"{}\"", v.replace('\n', " ")));
        }
        if !e.enabled {
            line.push_str(" disabled");
        }
        if e.focused {
            line.push_str(" focused");
        }
        let acts: Vec<&str> = e
            .actions
            .iter()
            .copied()
            .filter(|a| *a != "click")
            .collect();
        if !acts.is_empty() {
            line.push_str(&format!(" {{{}}}", acts.join(",")));
        }
        line.push_str(&format!(
            " @{},{} {}x{}\n",
            e.rect.x, e.rect.y, e.rect.width, e.rect.height
        ));
        out.push_str(&line);
    }
    out
}

/// Names of the element under a screen point and of its nearest ancestors,
/// so a click can be judged by what is really there rather than by the
/// model's description of it. `None` when UI Automation cannot see it.
pub fn names_at_point(x: i32, y: i32) -> Option<Vec<String>> {
    super::com::ensure_mta();
    let uia = automation().ok()?;
    unsafe {
        let mut el = uia
            .ElementFromPoint(windows::Win32::Foundation::POINT { x, y })
            .ok()?;
        let walker = uia.ControlViewWalker().ok()?;
        let mut names = Vec::new();
        for _ in 0..4 {
            if let Ok(n) = el.CurrentName() {
                let n = n.to_string();
                if !n.trim().is_empty() {
                    names.push(n);
                }
            }
            match walker.GetParentElement(&el) {
                Ok(p) => el = p,
                Err(_) => break,
            }
        }
        Some(names)
    }
}

/// The control a click at this point goes to: the button, not the caption
/// drawn on it.
pub fn at_point(x: i32, y: i32) -> Option<AtPoint> {
    super::com::ensure_mta();
    let uia = automation().ok()?;
    unsafe {
        let leaf = uia
            .ElementFromPoint(windows::Win32::Foundation::POINT { x, y })
            .ok()?;
        let read = |e: &IUIAutomationElement| AtPoint {
            role: role_name(e.CurrentControlType().unwrap_or_default()),
            name: e.CurrentName().map(|n| n.to_string()).unwrap_or_default(),
            password: e.CurrentIsPassword().is_ok_and(|b| b.as_bool()),
        };
        let first = read(&leaf);
        if interactive(first.role) {
            return Some(first);
        }
        let walker = uia.ControlViewWalker().ok()?;
        let mut el = leaf;
        for _ in 0..4 {
            let Ok(p) = walker.GetParentElement(&el) else {
                break;
            };
            let up = read(&p);
            // A page or a text around the point is not what was clicked.
            if interactive(up.role) && !matches!(up.role, "document" | "edit") {
                return Some(up);
            }
            el = p;
        }
        Some(first)
    }
}

/// Bounds of the UI elements at these screen points (physical pixels), each
/// once, for pulling a guessed mark onto the real control. A button's icon or
/// caption is often an element of its own, so its parent is listed too.
pub fn rects_around(points: &[(i32, i32)]) -> Vec<Rect> {
    super::com::ensure_mta();
    let mut out: Vec<Rect> = Vec::new();
    let Ok(uia) = automation() else {
        return out;
    };
    let mut add = |r: windows::Win32::Foundation::RECT| {
        let r: Rect = r.into();
        if r.width > 0 && r.height > 0 && !out.contains(&r) {
            out.push(r);
        }
    };
    let started = std::time::Instant::now();
    unsafe {
        let walker = uia.ControlViewWalker().ok();
        for &(x, y) in points {
            // A window that answers slowly must not hold up the mark.
            if started.elapsed() > std::time::Duration::from_millis(900) {
                break;
            }
            let Ok(el) = uia.ElementFromPoint(windows::Win32::Foundation::POINT { x, y }) else {
                continue;
            };
            if let Ok(b) = el.CurrentBoundingRectangle() {
                add(b);
            }
            let parent = walker.as_ref().and_then(|w| w.GetParentElement(&el).ok());
            if let Some(Ok(b)) = parent.map(|p| p.CurrentBoundingRectangle()) {
                add(b);
            }
        }
    }
    out
}

/// The Windows taskbar, which is no app's window but holds things people ask
/// about («где у меня Телеграм?»).
pub fn taskbar() -> Option<i64> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    let h = unsafe { FindWindowW(windows::core::w!("Shell_TrayWnd"), None) }.ok()?;
    (!h.is_invalid()).then_some(h.0 as i64)
}

/// Name of an element in a recent snapshot (for risk assessment).
pub fn element_name(snapshot_id: u64, id: usize) -> Option<String> {
    let last = LAST.lock();
    let s = last.iter().find(|s| s.id == snapshot_id)?;
    s.infos.get(id).map(|i| i.name.clone())
}

pub use super::data_uia::{
    normalize_role, score_element_match, ActOutcome, ElementMatch, ElementQuery, Focused,
};

/// The control in keyboard focus right now.
pub fn focused() -> Option<Focused> {
    super::com::ensure_mta();
    let uia = automation().ok()?;
    unsafe {
        let el = uia.GetFocusedElement().ok()?;
        let role = role_name(el.CurrentControlType().unwrap_or_default());
        let password = el.CurrentIsPassword().is_ok_and(|b| b.as_bool());
        let value = el
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()
            .filter(|_| !password)
            .map(|p| {
                let read_only = p.CurrentIsReadOnly().is_ok_and(|b| b.as_bool());
                let text = p.CurrentValue().map(|b| b.to_string()).unwrap_or_default();
                (text, read_only)
            });
        // Rich text (Notepad, Word, web editors) has no value, only text.
        let text = || {
            el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                .and_then(|p| p.DocumentRange())
                .and_then(|r| r.GetText(4000))
                .ok()
                .map(|b| b.to_string())
        };
        let editable = password
            || matches!(role, "edit" | "document")
            || (role == "combobox" && value.as_ref().is_some_and(|(_, ro)| !ro));
        Some(Focused {
            role,
            name: el.CurrentName().map(|b| b.to_string()).unwrap_or_default(),
            value: match value {
                Some((v, _)) if !v.is_empty() => Some(v),
                _ if editable && !password => text(),
                other => other.map(|(v, _)| v),
            },
            password,
            editable,
        })
    }
}

/// Re-read the live bounding rectangle of an element from a recent `ui_inspect` snapshot.
pub fn element_rect(snapshot_id: u64, id: usize) -> AppResult<ElementMatch> {
    let (el, info) = {
        let last = LAST.lock();
        let s = last.iter().find(|s| s.id == snapshot_id).ok_or_else(|| {
            AppError::invalid("Снимок интерфейса устарел — сделайте новый ui_inspect")
        })?;
        let el = s
            .elements
            .get(id)
            .ok_or_else(|| AppError::invalid(format!("Элемента [{id}] нет в снимке")))?;
        (el.0.clone(), s.infos[id].clone())
    };
    unsafe {
        let current = el.CurrentBoundingRectangle().map_err(|_| {
            AppError::not_found(format!(
                "{} «{}» больше не существует",
                info.role, info.name
            ))
        })?;
        let rect: Rect = current.into();
        if rect.width <= 1 || rect.height <= 1 {
            return Err(AppError::not_found(format!(
                "{} «{}» не видно на экране",
                info.role, info.name
            )));
        }
        let automation_id = el
            .CurrentAutomationId()
            .map(|b| b.to_string())
            .unwrap_or_default();
        Ok(ElementMatch {
            role: info.role,
            name: info.name,
            automation_id,
            rect,
        })
    }
}

/// Find the best matching on-screen UIA element inside `hwnd`.
pub fn find_element(hwnd: HWND, query: &ElementQuery) -> AppResult<ElementMatch> {
    let uia = automation()?;
    unsafe {
        let root = uia
            .ElementFromHandle(hwnd)
            .map_err(|_| AppError::not_found("Окно недоступно для UI Automation"))?;
        let cache = uia.CreateCacheRequest()?;
        for p in [
            UIA_NamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_AutomationIdPropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
        ] {
            cache.AddProperty(p)?;
        }
        let on_screen =
            uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
        let control = uia.ControlViewCondition()?;
        let cond = uia.CreateAndCondition(&on_screen, &control)?;
        let found = root.FindAllBuildCache(TreeScope_Descendants, &cond, &cache)?;
        let total = found.Length()? as i32;

        let mut best: Option<(i32, ElementMatch)> = None;
        for i in 0..total {
            let Ok(e) = found.GetElement(i) else { continue };
            let role = role_name(e.CachedControlType().unwrap_or_default());
            let name = e
                .CachedName()
                .map(|b| b.to_string())
                .unwrap_or_default()
                .trim()
                .to_string();
            let automation_id = e
                .CachedAutomationId()
                .map(|b| b.to_string())
                .unwrap_or_default()
                .trim()
                .to_string();
            let rect: Rect = e.CachedBoundingRectangle().unwrap_or_default().into();
            let enabled = cached_bool(&e, UIA_IsEnabledPropertyId);
            if let Some(score) =
                score_element_match(role, &name, &automation_id, enabled, rect, query)
            {
                if best.as_ref().is_none_or(|(s, _)| score > *s) {
                    best = Some((
                        score,
                        ElementMatch {
                            role,
                            name,
                            automation_id,
                            rect,
                        },
                    ));
                }
            }
        }
        best.map(|(_, m)| m)
            .ok_or_else(|| AppError::not_found("Элемент интерфейса не найден в активном окне"))
    }
}

pub fn act(
    snapshot_id: u64,
    id: usize,
    action: &str,
    value: Option<&str>,
) -> AppResult<ActOutcome> {
    let (el, info) = {
        let last = LAST.lock();
        let s = last.iter().find(|s| s.id == snapshot_id).ok_or_else(|| {
            AppError::invalid("Снимок интерфейса устарел — сделайте новый ui_inspect")
        })?;
        let el = s
            .elements
            .get(id)
            .ok_or_else(|| AppError::invalid(format!("Элемента [{id}] нет в снимке")))?;
        (el.0.clone(), s.infos[id].clone())
    };
    let label = format!("{} \"{}\"", info.role, info.name);
    unsafe {
        // Re-validate: the element must still exist.
        let current = el.CurrentBoundingRectangle().map_err(|_| {
            AppError::not_found(format!(
                "{label} больше не существует — интерфейс изменился"
            ))
        })?;
        let after = match action {
            "invoke" => {
                el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
                    .Invoke()?;
                None
            }
            "set_value" => {
                let v = value.ok_or_else(|| AppError::invalid("Для set_value нужен value"))?;
                let p = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?;
                p.SetValue(&BSTR::from(v))?;
                std::thread::sleep(Duration::from_millis(80));
                p.CurrentValue().ok().map(|b| {
                    format!(
                        "value=\"{}\"",
                        b.to_string().chars().take(200).collect::<String>()
                    )
                })
            }
            "toggle" => {
                let p =
                    el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?;
                p.Toggle()?;
                std::thread::sleep(Duration::from_millis(80));
                p.CurrentToggleState().ok().map(|s| {
                    format!(
                        "toggle={}",
                        match s.0 {
                            0 => "off",
                            1 => "on",
                            _ => "indeterminate",
                        }
                    )
                })
            }
            "select" => {
                let p = el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )?;
                p.Select()?;
                std::thread::sleep(Duration::from_millis(80));
                p.CurrentIsSelected()
                    .ok()
                    .map(|b| format!("selected={}", b.as_bool()))
            }
            "expand" | "collapse" => {
                let p = el.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )?;
                if action == "expand" {
                    p.Expand()?
                } else {
                    p.Collapse()?
                }
                std::thread::sleep(Duration::from_millis(120));
                p.CurrentExpandCollapseState().ok().map(|s| {
                    format!(
                        "state={}",
                        match s.0 {
                            0 => "collapsed",
                            1 => "expanded",
                            2 => "partial",
                            _ => "leaf",
                        }
                    )
                })
            }
            "scroll_into_view" => {
                el.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)?
                    .ScrollIntoView()?;
                None
            }
            "focus" => {
                el.SetFocus()?;
                None
            }
            "click" => {
                // Try pattern-based background activation first so we don't steal focus or pull the cursor.
                if let Ok(p) =
                    el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                {
                    if p.Invoke().is_ok() {
                        return Ok(ActOutcome {
                            action: action.to_string(),
                            element: label,
                            after: Some("invoked".into()),
                        });
                    }
                }
                if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                ) {
                    if p.Select().is_ok() {
                        return Ok(ActOutcome {
                            action: action.to_string(),
                            element: label,
                            after: Some("selected".into()),
                        });
                    }
                }
                if let Ok(p) =
                    el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                {
                    if p.Toggle().is_ok() {
                        return Ok(ActOutcome {
                            action: action.to_string(),
                            element: label,
                            after: Some("toggled".into()),
                        });
                    }
                }
                let r: Rect = current.into();
                if r.width <= 0 || r.height <= 0 {
                    return Err(AppError::invalid(format!("{label} не видно на экране")));
                }
                let (cx, cy) = (r.x + r.width / 2, r.y + r.height / 2);
                input::click_preserving_cursor(cx, cy, input::Button::Left, 1)?;
                None
            }
            "double_click" | "right_click" => {
                let r: Rect = current.into();
                if r.width <= 0 || r.height <= 0 {
                    return Err(AppError::invalid(format!("{label} не видно на экране")));
                }
                let (cx, cy) = (r.x + r.width / 2, r.y + r.height / 2);
                let button = if action == "right_click" {
                    input::Button::Right
                } else {
                    input::Button::Left
                };
                input::click_preserving_cursor(
                    cx,
                    cy,
                    button,
                    if action == "double_click" { 2 } else { 1 },
                )?;
                None
            }
            other => return Err(AppError::invalid(format!("Неизвестное действие «{other}»"))),
        };
        Ok(ActOutcome {
            action: action.to_string(),
            element: label,
            after,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uia_role_normalization_handles_common_aliases() {
        assert_eq!(normalize_role("Button"), "button");
        assert_eq!(normalize_role("push_button"), "button");
        assert_eq!(normalize_role("TextBox"), "edit");
        assert_eq!(normalize_role("menu_item"), "menuitem");
        assert_eq!(normalize_role("Check_Box"), "checkbox");
        assert_eq!(normalize_role("tab"), "tabitem");
    }

    #[test]
    fn uia_element_scoring_prefers_exact_id_and_name_over_containers() {
        let btn_rect = Rect {
            x: 200,
            y: 120,
            width: 96,
            height: 32,
        };
        let pane_rect = Rect {
            x: 0,
            y: 0,
            width: 1200,
            height: 800,
        };

        let q_name = ElementQuery {
            name: Some("Сохранить".into()),
            control_type: Some("button".into()),
            automation_id: None,
        };
        let exact =
            score_element_match("button", "Сохранить", "", true, btn_rect, &q_name).unwrap();
        let partial =
            score_element_match("button", "Сохранить как…", "", true, btn_rect, &q_name).unwrap();
        assert!(exact > partial);
        assert!(score_element_match("text", "Сохранить", "", true, btn_rect, &q_name).is_none());

        let q_any = ElementQuery {
            name: Some("Настройки".into()),
            control_type: None,
            automation_id: None,
        };
        let small_btn =
            score_element_match("button", "Настройки", "", true, btn_rect, &q_any).unwrap();
        let huge_pane =
            score_element_match("pane", "Настройки", "", true, pane_rect, &q_any).unwrap();
        assert!(small_btn > huge_pane);

        let q_id = ElementQuery {
            name: None,
            control_type: None,
            automation_id: Some("SaveButton".into()),
        };
        assert!(
            score_element_match("button", "", "savebutton", true, btn_rect, &q_id).unwrap() >= 120
        );
        assert!(
            score_element_match("button", "SaveButton", "OtherId", true, btn_rect, &q_id).is_none()
        );
    }
}
