//! The menu of a widget window: an ordinary menu in words, whatever the size of
//! the window. Every line carries in its id what it does, so nothing has to be
//! remembered between the opening of the menu and the choice.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Wry};

use super::{valid_id, Patch, Place, Size, Widget, COLORS};
use crate::error::{AppError, AppResult};

const PREFIX: &str = "widget:";

const SIZES: [(&str, &str, Size); 3] = [
    ("s", "Маленький", Size::S),
    ("m", "Средний", Size::M),
    ("l", "Большой", Size::L),
];

fn color_name(color: &str) -> &'static str {
    match color {
        "graphite" => "Обычный",
        "black" => "Чёрный",
        "clear" => "Прозрачный",
        "sky" => "Синий",
        "violet" => "Фиолетовый",
        "coral" => "Красный",
        "sun" => "Янтарный",
        "mint" => "Зелёный",
        _ => "Без фона",
    }
}

#[derive(Debug, Clone)]
pub enum Pick {
    Change(Patch),
    Settings,
}

/// What a chosen line asks for; `None` when it is not a line of ours.
pub fn picked(id: &str) -> Option<(String, Pick)> {
    let mut parts = id.strip_prefix(PREFIX)?.splitn(3, ':');
    let (widget, what, value) = (parts.next()?, parts.next()?, parts.next()?);
    if !valid_id(widget) {
        return None;
    }
    let mut p = Patch::default();
    match what {
        "size" => p.size = Some(SIZES.iter().find(|s| s.0 == value)?.2),
        "color" => p.color = Some((*COLORS.iter().find(|c| **c == value)?).into()),
        "locked" => p.locked = Some(value == "true"),
        "top" => p.on_top = Some(value == "true"),
        "island" => p.place = Some(Place::Island),
        "hide" => p.shown = Some(false),
        "settings" => return Some((widget.into(), Pick::Settings)),
        _ => return None,
    }
    Some((widget.into(), Pick::Change(p)))
}

fn build(app: &AppHandle, w: &Widget) -> tauri::Result<Menu<Wry>> {
    let id = |what: &str, value: &str| format!("{PREFIX}{}:{what}:{value}", w.id);
    let line =
        |what: &str, text: &str| MenuItem::with_id(app, id(what, "1"), text, true, None::<&str>);
    let check = |what: &str, value: &str, text: &str, on: bool| {
        CheckMenuItem::with_id(app, id(what, value), text, true, on, None::<&str>)
    };
    let sizes = Submenu::new(app, "Размер", true)?;
    for (value, name, size) in SIZES {
        sizes.append(&check("size", value, name, w.size == size)?)?;
    }
    let colors = Submenu::new(app, "Цвет", true)?;
    for c in COLORS.iter().filter(|c| **c != "none") {
        colors.append(&check("color", c, color_name(c), w.color == *c)?)?;
    }
    let bare = w.color == "none";
    Menu::with_items(
        app,
        &[
            &sizes,
            &colors,
            &check(
                "color",
                if bare { "graphite" } else { "none" },
                color_name("none"),
                bare,
            )?,
            &PredefinedMenuItem::separator(app)?,
            &check(
                "locked",
                &(!w.locked).to_string(),
                "Закрепить на месте",
                w.locked,
            )?,
            &check(
                "top",
                &(!w.on_top).to_string(),
                "Поверх всех окон",
                w.on_top,
            )?,
            &PredefinedMenuItem::separator(app)?,
            &line("island", "Переставить в остров")?,
            &line("settings", "Все настройки")?,
            &PredefinedMenuItem::separator(app)?,
            &line("hide", "Убрать с экрана")?,
        ],
    )
}

/// Opens the menu at the pointer. It closes by itself; the choice comes through
/// the app's menu events.
pub fn open(app: &AppHandle, w: &Widget) -> AppResult<()> {
    let win =
        super::window::find(app, w).ok_or_else(|| AppError::invalid("Окно виджета уже закрыто"))?;
    let menu = build(app, w)?;
    win.popup_menu(&menu)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_menu_says_what_it_does() {
        let patch = |id: &str| match picked(id) {
            Some((w, Pick::Change(p))) if w == "ab12" => p,
            other => panic!("{id}: {other:?}"),
        };
        assert_eq!(patch("widget:ab12:size:l").size, Some(Size::L));
        assert_eq!(
            patch("widget:ab12:color:none").color.as_deref(),
            Some("none")
        );
        assert_eq!(patch("widget:ab12:locked:true").locked, Some(true));
        assert_eq!(patch("widget:ab12:top:false").on_top, Some(false));
        assert_eq!(patch("widget:ab12:island:1").place, Some(Place::Island));
        assert_eq!(patch("widget:ab12:hide:1").shown, Some(false));
        assert!(matches!(
            picked("widget:ab12:settings:1"),
            Some((_, Pick::Settings))
        ));
    }

    #[test]
    fn lines_of_the_tray_and_nonsense_are_not_ours() {
        for id in [
            "quit",
            "widget:",
            "widget:ab12",
            "widget:../x:hide:1",
            "widget:ab12:size:xl",
            "widget:ab12:color:pink",
        ] {
            assert!(picked(id).is_none(), "{id}");
        }
    }

    #[test]
    fn every_colour_has_a_name_of_its_own() {
        let names: std::collections::HashSet<_> = COLORS.iter().map(|c| color_name(c)).collect();
        assert_eq!(names.len(), COLORS.len());
    }
}
