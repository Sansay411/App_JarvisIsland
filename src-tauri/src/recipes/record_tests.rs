use super::*;
use crate::platform::hand::Hand;

/// A made-up desktop: Telegram, a page with a password field, Blender, the
/// taskbar (4) and Jarvis itself, side by side.
#[derive(Default)]
struct Desk {
    /// Which one has the keyboard.
    front: i64,
    field: &'static str,
    password: bool,
}

const TG: i64 = 1;
const WEB: i64 = 2;
const BLENDER: i64 = 3;
const JARVIS: i64 = 5;

fn win_of(hwnd: i64) -> Win {
    let (process, class) = match hwnd {
        TG => ("telegram.exe", "Qt"),
        WEB => ("chrome.exe", "Chrome_WidgetWin_1"),
        BLENDER => ("blender.exe", "GHOST_WindowClass"),
        _ => ("explorer.exe", "Shell_TrayWnd"),
    };
    Win {
        process: process.into(),
        class: class.into(),
        rect: Rect {
            x: (hwnd as i32 - 1) * 1000,
            y: 0,
            width: 1000,
            height: 1000,
        },
        ..Win::default()
    }
}

impl Eyes for Desk {
    fn look(&mut self, x: i32, y: i32) -> Spot {
        let hwnd = i64::from(x / 1000 + 1);
        Spot {
            own: hwnd == JARVIS,
            hwnd,
            win: win_of(hwnd),
            name: match y {
                100 => "Отправить".into(),
                200 => "Файл".into(),
                300 => "Экспорт".into(),
                _ => String::new(),
            },
            role: match y {
                100 => "button".into(),
                200 | 300 => "menuitem".into(),
                _ => "pane".into(),
            },
            ..Spot::default()
        }
    }

    fn focus(&mut self) -> Focus {
        Focus {
            own: self.front == JARVIS,
            hwnd: self.front,
            win: win_of(self.front),
            text: self.front != BLENDER,
            secret: self.password,
            name: self.field.into(),
        }
    }

    fn url(&mut self, hwnd: i64) -> Option<String> {
        (hwnd == WEB).then(|| "https://a.ru/".to_string())
    }
}

struct Show {
    rec: Recorder,
    desk: Desk,
    at: u64,
}

impl Show {
    fn new(front: i64) -> Show {
        Show {
            rec: Recorder::default(),
            desk: Desk {
                front,
                ..Desk::default()
            },
            at: 0,
        }
    }

    fn put(&mut self, after: u64, what: Hand) -> &mut Self {
        self.at += after;
        let seen = Seen { at: self.at, what };
        self.rec.feed(&seen, self.at, &mut self.desk);
        self
    }

    fn press(&mut self, after: u64, button: Button, x: i32, y: i32, ms: u64) -> &mut Self {
        self.put(after, Hand::Move { x, y });
        self.put(
            1,
            Hand::Button {
                button,
                down: true,
                x,
                y,
            },
        );
        self.put(
            ms,
            Hand::Button {
                button,
                down: false,
                x,
                y,
            },
        )
    }

    fn click(&mut self, after: u64, x: i32, y: i32) -> &mut Self {
        self.press(after, Button::Left, x, y, 60)
    }

    fn key(&mut self, after: u64, vk: u16, down: bool, text: Option<&str>) -> &mut Self {
        let text = text.map(str::to_string);
        self.put(after, Hand::Key { vk, down, text })
    }

    fn tap(&mut self, after: u64, vk: u16, text: Option<&str>) -> &mut Self {
        self.key(after, vk, true, text);
        self.key(30, vk, false, None)
    }

    fn say(&mut self, words: &str) -> &mut Self {
        for c in words.chars() {
            self.tap(60, 0x41, Some(&c.to_string()));
        }
        self
    }

    fn rest(&mut self) -> &mut Self {
        self.at += 200;
        self.rec.idle(self.at, &mut self.desk);
        self
    }

    fn done(mut self) -> (Vec<Win>, Vec<Step>, usize) {
        self.at += 100;
        self.rec.finish(self.at, &mut self.desk)
    }

    fn told(self) -> Vec<String> {
        self.done().1.iter().map(crate::recipes::describe).collect()
    }
}

#[test]
fn a_post_in_telegram_is_seen_as_a_person_would_tell_it() {
    let mut s = Show::new(TG);
    s.click(500, 300, 200);
    s.desk.field = "Сообщение";
    s.say("Привет").tap(80, 0x08, None).say("!");
    // Shift+Enter breaks the line, Enter sends.
    s.tap(200, 0x0D, None).click(400, 900, 100);
    assert_eq!(
        s.told(),
        [
            "нажать «Файл»",
            "набрать «Приве!» в поле «Сообщение»",
            "клавиши enter",
            "нажать «Отправить»",
        ]
    );
}

#[test]
fn clicks_double_long_right_and_with_keys() {
    let mut s = Show::new(TG);
    s.click(0, 10, 100).click(100, 11, 101);
    s.press(900, Button::Right, 500, 500, 50);
    s.press(900, Button::Left, 700, 500, 1200);
    s.key(500, 0xA2, true, None).key(20, 0x10, true, None);
    s.click(100, 600, 100);
    s.key(20, 0x10, false, None).key(20, 0xA2, false, None);
    assert_eq!(
        s.told(),
        [
            "нажать дважды «Отправить»",
            "нажать правой кнопкой место 500,500",
            "держать место 700,500 1.2 с",
            "нажать «Отправить» с ctrl+shift",
        ]
    );
}

#[test]
fn a_drag_keeps_its_way_and_the_window_it_ends_in() {
    let mut s = Show::new(TG);
    s.put(0, Hand::Move { x: 100, y: 500 });
    let b = |down, x| Hand::Button {
        button: Button::Left,
        down,
        x,
        y: 500,
    };
    s.put(10, b(true, 100));
    for x in (110..=1500).step_by(10) {
        s.put(4, Hand::Move { x, y: 500 });
    }
    s.put(10, b(false, 1500));
    let (wins, steps, _) = s.done();
    assert_eq!(wins.len(), 2);
    let Act::Drag { at, path, into, .. } = &steps[0].act else {
        panic!("{steps:?}");
    };
    // A straight line needs only its end.
    assert_eq!(
        (at.x, at.y, path.as_slice()),
        (100, 500, &[(1500, 500)][..])
    );
    assert_eq!(*into, Some((1, 500, 500)));
}

#[test]
fn passwords_and_cards_are_never_kept() {
    let mut s = Show::new(WEB);
    s.desk.password = true;
    s.say("qwerty123").tap(100, 0x0D, None);
    s.desk.password = false;
    s.desk.field = "Номер";
    s.click(900, 1200, 700).say("4111 1111 1111 1111");
    s.click(900, 1300, 700);
    s.desk.field = "CVC";
    s.say("123");
    s.click(900, 1300, 750);
    s.desk.field = "Город";
    s.say("Алматы");
    let (wins, steps, hidden) = s.done();
    let all = serde_json::to_string(&(&wins, &steps)).unwrap();
    assert!(!all.contains("qwerty") && !all.contains("4111") && !all.contains("123"));
    assert!(all.contains("Алматы"));
    assert_eq!(hidden, 3);
    assert_eq!(wins[0].url.as_deref(), Some("https://a.ru/"));
}

#[test]
fn a_late_look_at_the_focus_hides_the_text() {
    let mut s = Show::new(TG);
    let seen = Seen {
        at: 100,
        what: Hand::Key {
            vk: 0x41,
            down: true,
            text: Some("ф".into()),
        },
    };
    s.rec.feed(&seen, 1500, &mut s.desk);
    s.at = 1500;
    assert_eq!(s.done().2, 1);
}

#[test]
fn blender_keys_are_commands_with_the_hand_where_it_was() {
    let mut s = Show::new(BLENDER);
    s.put(0, Hand::Move { x: 2500, y: 500 });
    s.tap(300, 0x47, Some("g")).tap(80, 0x5A, Some("z"));
    s.tap(80, 0x32, Some("2")).tap(80, 0x0D, None);
    // Moves the object by hand and puts it down with a click.
    s.tap(900, 0x47, Some("g"));
    s.click(400, 2600, 400);
    // The middle button turns the view.
    s.put(500, Hand::Move { x: 2400, y: 600 });
    let b = |down, x, y| Hand::Button {
        button: Button::Middle,
        down,
        x,
        y,
    };
    s.put(5, b(true, 2400, 600));
    s.put(50, Hand::Move { x: 2450, y: 650 });
    s.put(50, b(false, 2500, 700));
    let (_, steps, hidden) = s.done();
    let told: Vec<String> = steps.iter().map(crate::recipes::describe).collect();
    assert_eq!(
        told,
        [
            "навести на место 500,500",
            "клавиши g",
            "клавиши z",
            "клавиши 2",
            "клавиши enter",
            "клавиши g",
            "нажать место 600,400",
            "перетащить место 400,600",
        ]
    );
    assert!(matches!(&steps[6].act, Act::Click { at, .. } if at.loose));
    assert_eq!(hidden, 0);
}

#[test]
fn many_letters_in_a_silent_program_are_a_text() {
    let mut s = Show::new(BLENDER);
    s.say("моя сцена");
    assert_eq!(s.told(), ["набрать «моя сцена»"]);
    let mut s = Show::new(BLENDER);
    s.say("hunter2abc");
    let (_, steps, hidden) = s.done();
    assert_eq!(hidden, 1);
    assert!(matches!(steps[0].act, Act::Secret { .. }));
}

#[test]
fn chords_repeat_and_held_keys() {
    let mut s = Show::new(BLENDER);
    s.key(0, 0xA2, true, None);
    s.tap(50, 0x5A, None).tap(100, 0x5A, None);
    s.key(50, 0xA2, false, None);
    s.key(900, 0x57, true, Some("w"));
    for _ in 0..20 {
        s.key(50, 0x57, true, Some("w"));
    }
    s.key(50, 0x57, false, None);
    assert_eq!(s.told(), ["клавиши ctrl+z × 2", "держать w 1.1 с"]);
}

#[test]
fn the_wheel_is_one_step_and_a_submenu_is_opened_by_hovering() {
    let mut s = Show::new(TG);
    let wheel = |down| Hand::Wheel {
        down,
        right: 0,
        x: 500,
        y: 500,
    };
    s.put(0, wheel(120))
        .put(100, wheel(120))
        .put(100, wheel(120));
    s.put(900, Hand::Move { x: 300, y: 200 }).rest();
    s.click(300, 400, 300);
    assert_eq!(
        s.told(),
        [
            "прокрутить вниз на 3",
            "навести на «Файл»",
            "нажать «Экспорт»"
        ]
    );
}

#[test]
fn the_way_between_programs_is_left_out() {
    let mut s = Show::new(TG);
    s.click(0, 500, 100);
    // The taskbar, then Alt+Tab: the repeat brings windows up by itself.
    s.click(900, 3500, 500).click(900, 1500, 100);
    s.desk.front = WEB;
    s.key(500, 0xA4, true, None).tap(50, 0x09, None);
    s.key(50, 0xA4, false, None);
    s.click(900, 500, 100);
    // The shortcut and the click that end the recording.
    s.key(900, 0xA2, true, None).key(20, 0xA4, true, None);
    s.tap(20, 0x20, None);
    s.key(20, 0xA4, false, None).key(20, 0xA2, false, None);
    s.click(300, 4500, 500);
    let (wins, steps, _) = s.done();
    let told: Vec<(&str, String)> = steps
        .iter()
        .map(|s| (wins[s.win].process.as_str(), crate::recipes::describe(s)))
        .collect();
    let send = || "нажать «Отправить»".to_string();
    assert_eq!(
        told,
        [
            ("telegram.exe", send()),
            ("chrome.exe", send()),
            ("telegram.exe", send()),
        ]
    );
}
