//! Repeats a task the user has shown (`crate::recipes`), step by step, with
//! no model: every window is brought up as it was, every button is found
//! again by its name or its picture, and nothing is pressed on a guess. When
//! a step can't be found the run stops, and the model goes on from there.

use std::collections::HashMap;

use super::*;
use crate::platform::capture;
use crate::recipes::patch::{Grey, Match};
use crate::recipes::record::{Act, Place, Step, Win};
use crate::recipes::{self, Recipe, Texts};
use crate::tools::str_arg;

/// A window or a button gets this long to appear.
const APPEAR: Duration = Duration::from_secs(7);
const LAUNCH: Duration = Duration::from_secs(25);
/// The user's own pauses are kept up to this: programs load meanwhile.
const LONGEST_PAUSE: u64 = 1500;

#[derive(Deserialize)]
struct RunArgs {
    name: String,
    #[serde(default)]
    texts: Texts,
    /// Goes on from this step (1 is the first).
    from: Option<usize>,
}

/// What a call would do, for the question before it starts. `None`: there is
/// no such task, the tool itself will say so.
pub fn run_effects(args: &Value, full: bool) -> Option<BTreeSet<Effect>> {
    let a: RunArgs = serde_json::from_value(args.clone()).ok()?;
    let r = recipes::shelf().ok()?.find(&a.name)?;
    Some(r.effects(full, &a.texts))
}

/// The steps in words, for the confirmation card.
pub fn run_details(args: &Value) -> Option<(String, String)> {
    let a: RunArgs = serde_json::from_value(args.clone()).ok()?;
    let r = recipes::shelf().ok()?.find(&a.name)?;
    let texts = r.texts();
    let lines: Vec<String> = r
        .steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let new = texts
                .iter()
                .find(|(_, step, _)| *step == i)
                .and_then(|(n, _, _)| a.texts.get(&n.to_string()));
            match new {
                Some(t) => format!("{}. набрать «{}»", i + 1, short(t, 200)),
                None => format!("{}. {}", i + 1, recipes::describe(s)),
            }
        })
        .collect();
    let what: Vec<&str> = r
        .effects(true, &a.texts)
        .into_iter()
        .map(Effect::label)
        .collect();
    let head = if what.is_empty() {
        String::new()
    } else {
        format!("Это: {}\n", what.join(", "))
    };
    Some((
        format!("Повторить «{}»", r.name),
        format!("{head}{}", lines.join("\n")),
    ))
}

/// The part of a class name that stays the same from run to run: toolkits add
/// versions, numbers and hashes to it.
fn kind(class: &str) -> String {
    let head = class.split(['.', '[', ';']).next().unwrap_or_default();
    head.chars().filter(|c| c.is_alphabetic()).collect()
}

/// How well an open window fits the recorded one; `None`: another program or
/// another kind of window.
fn fits(w: &winmgr::WindowInfo, want: &Win) -> Option<i32> {
    if !w.process.eq_ignore_ascii_case(&want.process) || kind(&w.class_name) != kind(&want.class) {
        return None;
    }
    let (a, b) = (plain(&w.title), plain(&want.title));
    let common = b
        .split(' ')
        .filter(|x| x.chars().count() > 2 && a.split(' ').any(|y| y == *x))
        .count() as i32;
    Some(if a == b { 1000 } else { common.min(20) })
}

/// Where the window goes: its old place, moved inside a screen that exists.
fn home(want: Rect, areas: &[Rect]) -> Option<Rect> {
    let overlap = |a: &Rect| {
        a.intersection(want)
            .map_or(0, |r| i64::from(r.width) * i64::from(r.height))
    };
    let area = areas.iter().max_by_key(|a| overlap(a))?;
    let width = want.width.min(area.width);
    let height = want.height.min(area.height);
    // A maximised window hangs a little over the edge: that is its place.
    Some(Rect {
        x: want.x.clamp(area.x, area.x + area.width - width),
        y: want.y.clamp(area.y, area.y + area.height - height),
        width,
        height,
    })
}

/// Controls whose middle is as good as the place that was clicked.
fn small(role: &str) -> bool {
    !matches!(
        role,
        "" | "document"
            | "pane"
            | "window"
            | "group"
            | "custom"
            | "other"
            | "list"
            | "tree"
            | "table"
            | "datagrid"
            | "slider"
            | "scrollbar"
            | "thumb"
    )
}

/// The control with exactly this name and role, the nearest when there are
/// several («Удалить» in every row of a list).
fn same_named<'a>(
    elements: &'a [ElementInfo],
    at: &Place,
    near: (i32, i32),
) -> Option<&'a ElementInfo> {
    let want = plain(&at.name);
    elements
        .iter()
        .filter(|e| e.enabled && e.role == at.role && plain(&e.name) == want)
        .min_by_key(|e| {
            let (x, y) = center(e.rect);
            i64::from(x - near.0).pow(2) + i64::from(y - near.1).pow(2)
        })
}

/// The windows of this run, and what the steps before have left.
#[derive(Default)]
struct Seats {
    hwnds: HashMap<usize, i64>,
}

enum Seat {
    Ready(winmgr::WindowInfo),
    /// Nothing of this program is open.
    Closed,
}

impl Stage {
    fn find_window(&self, want: &Win) -> Option<winmgr::WindowInfo> {
        winmgr::list_windows()
            .into_iter()
            .filter_map(|w| fits(&w, want).map(|s| (s, w)))
            // `max_by_key` takes the last of equals; the topmost comes first.
            .rev()
            .max_by_key(|(s, _)| *s)
            .map(|(_, w)| w)
    }

    /// Brings up the window a step is done in, the way it was.
    fn seat(
        &self,
        r: &Recipe,
        i: usize,
        seats: &mut Seats,
        patience: Duration,
    ) -> Result<Seat, Stop> {
        let want = &r.wins[i];
        let framed = |mut w: winmgr::WindowInfo| {
            w.rect = capture::window_frame(winmgr::to_hwnd(w.hwnd)).unwrap_or(w.rect);
            w
        };
        let started = Instant::now();
        loop {
            if self.halted() {
                return Err(AppError::Cancelled.into());
            }
            if want.popup {
                let size = |w: &winmgr::WindowInfo| {
                    (w.rect.width - want.rect.width).abs()
                        + (w.rect.height - want.rect.height).abs()
                };
                let open = winmgr::shown_of(&want.process)
                    .into_iter()
                    .filter(|w| kind(&w.class_name) == kind(&want.class))
                    .map(framed)
                    .min_by_key(size);
                if let Some(w) = open {
                    return Ok(Seat::Ready(w));
                }
            } else {
                let known = seats
                    .hwnds
                    .get(&i)
                    .and_then(|h| winmgr::describe(winmgr::to_hwnd(*h)));
                let taken = known.is_some();
                if let Some(w) = known.or_else(|| self.find_window(want)) {
                    if winmgr::foreground_window().is_none_or(|f| f.hwnd != w.hwnd) {
                        winmgr::focus(w.hwnd)?;
                        std::thread::sleep(Duration::from_millis(120));
                    }
                    if !taken {
                        self.restore_place(&w, want);
                        seats.hwnds.insert(i, w.hwnd);
                    }
                    let now = winmgr::describe(winmgr::to_hwnd(w.hwnd))
                        .ok_or_else(|| stop("no_window", "Окно закрылось"))?;
                    return Ok(Seat::Ready(framed(now)));
                }
                // A dialog of an open program may still be on its way; with
                // no window at all there is nothing to wait for.
                let any = winmgr::list_windows()
                    .iter()
                    .any(|w| w.process.eq_ignore_ascii_case(&want.process));
                if !any && started.elapsed() > Duration::from_millis(900) && patience <= APPEAR {
                    return Ok(Seat::Closed);
                }
            }
            if started.elapsed() > patience {
                let name = if want.title.trim().is_empty() {
                    recipes::program(&want.process)
                } else {
                    short(&want.title, 50)
                };
                return Err(stop("no_window", format!("Нет окна «{name}»")));
            }
            self.pause(POLL)?;
        }
    }

    /// The same size and place: what the program draws itself is then where
    /// it was.
    fn restore_place(&self, w: &winmgr::WindowInfo, want: &Win) {
        let moved = if want.maximized {
            if w.state == "maximized" {
                return;
            }
            winmgr::maximize(w.hwnd)
        } else {
            let areas: Vec<Rect> = platform::display::list_monitors()
                .iter()
                .map(|m| m.work_area)
                .collect();
            let now = capture::window_frame(winmgr::to_hwnd(w.hwnd)).unwrap_or(w.rect);
            match home(want.rect, &areas) {
                Some(to) if to != now => winmgr::move_resize(w.hwnd, to),
                _ => return,
            }
        };
        if let Err(e) = moved {
            tracing::info!("a window of the task keeps its size: {e}");
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    /// The place of a step on the screen now.
    fn find_place(
        &self,
        at: &Place,
        w: &winmgr::WindowInfo,
        want: &Win,
    ) -> Result<(i32, i32), Stop> {
        let same_size = (w.rect.width - want.rect.width).abs() <= 4
            && (w.rect.height - want.rect.height).abs() <= 4;
        let there = |r: Rect| (r.x + at.x, r.y + at.y);
        if at.loose {
            let (x, y) = there(w.rect);
            return if w.rect.contains(x, y) {
                Ok((x, y))
            } else {
                Err(stop(
                    "not_found",
                    "Окно стало меньше: этого места в нём нет",
                ))
            };
        }
        let named = !at.name.trim().is_empty() && !at.role.is_empty();
        let started = Instant::now();
        loop {
            if self.halted() {
                return Err(AppError::Cancelled.into());
            }
            // Pages scroll and dialogs move while they open.
            let r = capture::window_frame(winmgr::to_hwnd(w.hwnd)).unwrap_or(w.rect);
            let (x, y) = there(r);
            if named {
                let here = uia::at_point(x, y)
                    .is_some_and(|e| e.role == at.role && plain(&e.name) == plain(&at.name));
                if here {
                    return Ok((x, y));
                }
                if small(&at.role) {
                    let snap = uia::snapshot(winmgr::to_hwnd(w.hwnd), 700).ok();
                    let hit = snap
                        .as_ref()
                        .and_then(|s| same_named(&s.elements, at, (x, y)));
                    if let Some(e) = hit {
                        return Ok(center(e.rect));
                    }
                }
            }
            if let Some(p) = at.patch.as_ref().filter(|_| self.allow_screen) {
                if let Ok(f) = capture::capture_region(r, &[self.island]) {
                    let scene = Grey::from_rgba(f.width, f.height, &f.pixels);
                    match p.find(&scene, at.x, at.y) {
                        Match::At(px, py) => return Ok((r.x + px, r.y + py)),
                        // An empty canvas: the place itself is all there is.
                        Match::Flat if !named && same_size => return Ok((x, y)),
                        _ => {}
                    }
                }
            }
            if started.elapsed() >= APPEAR {
                let what = if named {
                    format!("«{}»", short(&at.name, 60))
                } else {
                    "места, куда ты нажимал".into()
                };
                return Err(stop(
                    "not_found",
                    format!("В окне «{}» не нашёл {what}", short(&w.title, 50)),
                ));
            }
            self.pause(POLL)?;
        }
    }

    fn grip(&self, button: input::Button, with: &str) -> input::Grip {
        input::Grip {
            button,
            with: with.into(),
            // Menus stay open only while the cursor is over them.
            stay: true,
        }
    }

    /// Finds the place, asks what the rules say about it, shows the cursor.
    fn reach(
        &self,
        at: &Place,
        w: &winmgr::WindowInfo,
        want: &Win,
        with: &str,
    ) -> Result<((i32, i32), Stage), Stop> {
        let mut st = self.clone();
        st.with = with.into();
        let (x, y) = st.find_place(at, w, want)?;
        input::check_point(x, y)?;
        let label = Some(at.name.as_str()).filter(|n| !n.trim().is_empty());
        let seen = st.may_touch((x, y), label)?;
        // Another button may stand there now, with another meaning.
        let (was, now) = (effects_of_label(&at.name), effects_of_label(&seen));
        if !at.loose && !now.is_subset(&was) && plain(&seen) != plain(&at.name) {
            return Err(stop(
                "not_found",
                format!("На этом месте теперь «{}»", short(&seen, 50)),
            ));
        }
        st.show_at(
            st.vcursor && !at.loose,
            x,
            y,
            Some(&short(&at.name, 40))
                .filter(|s| !s.is_empty())
                .map(String::as_str),
            true,
        );
        if st.halted() {
            return Err(AppError::Cancelled.into());
        }
        Ok(((x, y), st))
    }

    /// One recorded step in its window.
    fn repeat(
        &self,
        r: &Recipe,
        step: &Step,
        w: &winmgr::WindowInfo,
        text: Option<&str>,
        seats: &Seats,
    ) -> Done {
        let want = &r.wins[step.win];
        match &step.act {
            Act::Click {
                at,
                button,
                count,
                with,
            } => {
                let ((x, y), st) = self.reach(at, w, want, with)?;
                input::click_by(x, y, *count, &st.grip(*button, with))?;
                Ok(String::new())
            }
            Act::Hold {
                at,
                button,
                ms,
                with,
            } => {
                let ((x, y), st) = self.reach(at, w, want, with)?;
                input::hold_by(x, y, *ms, &st.grip(*button, with))?;
                Ok(String::new())
            }
            Act::Drag {
                at,
                path,
                into,
                button,
                with,
            } => {
                let ((x, y), st) = self.reach(at, w, want, with)?;
                let mut points = vec![(x, y)];
                points.extend(path.iter().map(|p| (x + p.0 - at.x, y + p.1 - at.y)));
                if let Some((other, ox, oy)) = into {
                    let goal = seats
                        .hwnds
                        .get(other)
                        .and_then(|h| winmgr::describe(winmgr::to_hwnd(*h)))
                        .or_else(|| self.find_window(&r.wins[*other]))
                        .ok_or_else(|| stop("no_window", "Нет окна, куда перетащить"))?;
                    let g = capture::window_frame(winmgr::to_hwnd(goal.hwnd)).unwrap_or(goal.rect);
                    let end = (g.x + ox, g.y + oy);
                    let over = winmgr::window_at_point(end.0, end.1);
                    if over.is_none_or(|o| o.pid != goal.pid) {
                        return Err(stop("not_found", "Окно, куда перетащить, закрыто другим"));
                    }
                    *points.last_mut().expect("has its start") = end;
                }
                let end = points[points.len() - 1];
                input::check_point(end.0, end.1)?;
                st.may_touch(end, None)?;
                input::drag_along(&points, false, &st.grip(*button, with))?;
                Ok(String::new())
            }
            Act::Scroll {
                at,
                down,
                right,
                with,
            } => {
                let (x, y) = self.find_place(at, w, want)?;
                input::scroll_by(x, y, *down, *right, &self.grip(input::Button::Left, with))?;
                Ok(String::new())
            }
            Act::Move { at } => {
                let (x, y) = self.find_place(at, w, want)?;
                input::glide_to(x, y)?;
                self.roams.store(true, Ordering::SeqCst);
                Ok(String::new())
            }
            Act::Type { text: own, field } => {
                let into = Some(field.as_str())
                    .filter(|f| !f.is_empty())
                    // The step before has put the caret there already.
                    .filter(|_| uia::focused().is_some_and(|f| !f.editable));
                self.type_text(into, text.unwrap_or(own))
            }
            Act::Key { keys, times, .. } => {
                self.key(keys)?;
                for _ in 1..*times {
                    if self.halted() {
                        return Err(AppError::Cancelled.into());
                    }
                    std::thread::sleep(Duration::from_millis(45));
                    control::note_own_keys(keys);
                    input::key_chord(keys)?;
                }
                Ok(String::new())
            }
            Act::HoldKey { keys, ms } => self.run(&Line::HoldKey(keys.clone(), *ms)),
            Act::Secret { .. } => Err(stop("failed", "secret")),
        }
    }
}

/// Opens the program of a recorded window, or its page.
async fn launch(ctx: &ToolCtx, want: &Win) -> Result<(), Stop> {
    let exe = want.exe.clone();
    let own = std::path::Path::new(&exe).is_file()
        && !want
            .process
            .eq_ignore_ascii_case("applicationframehost.exe");
    if own {
        let url = want.url.clone();
        platform::blocking(move || platform::apps::shell_open(&exe, url.as_deref(), None)).await?;
        return Ok(());
    }
    let name = if want.title.trim().is_empty() {
        recipes::program(&want.process)
    } else {
        want.title.clone()
    };
    open(ctx, &name).await.map(|_| ())
}

fn same_page(now: Option<&str>, want: &str) -> bool {
    let trim = |u: &str| u.trim_end_matches('/').to_string();
    now.and_then(recipes::live::page)
        .is_some_and(|n| trim(&n) == trim(want))
}

/// The window of step `i`, open and on the page it was on.
async fn seated(
    ctx: &ToolCtx,
    stage: &Stage,
    r: &Arc<Recipe>,
    win: usize,
    seats: &Arc<parking_lot::Mutex<Seats>>,
) -> Result<winmgr::WindowInfo, Stop> {
    let look = |patience: Duration| {
        let (st, r, seats) = (stage.clone(), r.clone(), seats.clone());
        platform::blocking(move || Ok(st.seat(&r, win, &mut seats.lock(), patience)))
    };
    let first = !seats.lock().hwnds.contains_key(&win);
    let want = &r.wins[win];
    let mut fresh = false;
    let w = match look(APPEAR).await?? {
        Seat::Ready(w) => w,
        Seat::Closed => {
            (ctx.progress)(&format!("Открываю {}", recipes::program(&want.process)));
            launch(ctx, want).await?;
            fresh = true;
            match look(LAUNCH).await?? {
                Seat::Ready(w) => w,
                Seat::Closed => return Err(stop("no_window", "Программа не открылась")),
            }
        }
    };
    let Some(url) = want.url.clone().filter(|_| first && !want.popup) else {
        return Ok(w);
    };
    let hwnd = w.hwnd;
    let address = move || platform::blocking(move || Ok(platform::browser::active_url(hwnd)));
    if !fresh && !same_page(address().await?.as_deref(), &url) {
        // A new tab in the same browser: the user's own page stays.
        let (exe, to) = (want.exe.clone(), url.clone());
        platform::blocking(move || platform::apps::shell_open(&exe, Some(&to), None)).await?;
    }
    let site = |u: &str| url::Url::parse(u).ok()?.host_str().map(str::to_string);
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        let now = address().await?.as_deref().and_then(recipes::live::page);
        // A page may move on to another address of its own.
        if now.as_deref().and_then(site) == site(&url) {
            break;
        }
        if stage.halted() {
            return Err(AppError::Cancelled.into());
        }
        if Instant::now() > until {
            return Err(stop(
                "no_window",
                format!("Не открылась страница {}", short(&url, 60)),
            ));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    match look(APPEAR).await?? {
        Seat::Ready(w) => Ok(w),
        Seat::Closed => Err(stop("no_window", "Окно закрылось")),
    }
}

async fn recipe_run(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let a: RunArgs = parse(args)?;
    let shelf = recipes::shelf()?;
    let Some(r) = shelf.find(&a.name) else {
        return Ok(ToolOutput::fail(
            format!("Дела «{}» я не знаю", a.name),
            json!({ "known": recipes::names() }),
        ));
    };
    if recipes::live::recording() {
        return Ok(ToolOutput::fail(
            "Сейчас идёт запись: сначала «готово»",
            json!({}),
        ));
    }
    let total = r.steps.len();
    let from = a.from.unwrap_or(1).max(1);
    if from > total {
        return Err(AppError::invalid(format!("В деле всего {total} шагов")));
    }
    let slots = r.texts();
    if let Some(k) = a
        .texts
        .keys()
        .find(|k| slots.iter().all(|(n, _, _)| n.to_string() != **k))
    {
        return Err(AppError::invalid(format!(
            "Текста номер {k} в этом деле нет, всего их {}",
            slots.len()
        )));
    }
    control::begin(&ctx, None)?;
    let state = ctx.state();
    let island = state.island.clone();
    let stage = Stage {
        app: Some(ctx.app.clone()),
        cancel: ctx.cancel.clone(),
        grants: ctx.consent.clone(),
        text: None,
        allow_screen: screen::screen_allowed(&ctx).is_ok(),
        vcursor: state.store.settings().agent.virtual_cursor,
        island: island.hwnd(),
        aimed: None,
        with: String::new(),
        roams: Arc::default(),
    };
    let _let_go = LetGo;
    stage.show_working("Работаю");
    let seats = Arc::new(parking_lot::Mutex::new(Seats::default()));
    let mut codes: Vec<String> = Vec::new();
    let mut quiet: Vec<usize> = Vec::new();
    let mut stopped: Option<(usize, Stop)> = None;
    island.suppress_pointer(true);
    for (i, step) in r.steps.iter().enumerate().skip(from - 1) {
        if ctx.cancel.is_cancelled() || input::aborted() {
            island.suppress_pointer(false);
            return Err(AppError::Cancelled);
        }
        control::begin(&ctx, None)?;
        (ctx.progress)(&format!("{}/{total} {}", i + 1, recipes::describe(step)));
        let new = slots
            .iter()
            .find(|(_, s, _)| *s == i)
            .and_then(|(n, _, _)| a.texts.get(&n.to_string()))
            .cloned();
        let done = one(&ctx, &stage, &r, i, new, &seats, &mut codes).await;
        match done {
            Ok(Some(false)) => quiet.push(i + 1),
            Ok(_) => {}
            Err(s) if s.code == "cancelled" => {
                island.suppress_pointer(false);
                return Err(AppError::Cancelled);
            }
            Err(s) => {
                stopped = Some((i + 1, s));
                break;
            }
        }
    }
    island.suppress_pointer(false);
    let summary = match &stopped {
        None if quiet.is_empty() => {
            format!("Готово: «{}», {}", r.name, recipes::steps_word(total + 1 - from))
        }
        None => format!(
            "Прошёл «{}» до конца, но после шага {} на экране ничего не изменилось. Проверь результат",
            r.name,
            quiet.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
        ),
        Some((n, s)) => format!("«{}» остановилось на шаге {n} из {total}: {}", r.name, s.why),
    };
    {
        let (id, ok, note) = (r.id.clone(), stopped.is_none(), summary.clone());
        platform::blocking(move || {
            shelf.note_run(&id, ok, &note);
            Ok(())
        })
        .await?;
    }
    let settings = ctx.state().store.settings();
    let look = stage.allow_screen
        && codes.is_empty()
        && crate::ai::sees_pictures(&settings.provider.effective_base_url());
    let island_hwnd = stage.island;
    let picture =
        platform::blocking(move || Ok(look.then(|| control::picture(island_hwnd)).flatten()))
            .await?;
    let mut out = ToolOutput {
        ok: stopped.is_none(),
        summary,
        data: json!({ "finished": stopped.is_none(), "steps": total }),
        images: vec![],
    };
    if !quiet.is_empty() {
        out.data["nothingChangedAfter"] = json!(quiet);
    }
    if let Some((n, s)) = stopped {
        let left: Vec<String> = r.steps[n - 1..]
            .iter()
            .take(40)
            .enumerate()
            .map(|(k, s)| format!("{}. {}", n + k, recipes::describe(s)))
            .collect();
        out.data["code"] = json!(s.code);
        out.data["left"] = json!(left);
        out.data["next"] = json!(match s.code {
            "needs_confirmation" =>
                "Do this one step with its own tool (ui_act, input_click, input_key): the app will ask the user. Then recipe_run with `from` = the step after it.",
            "declined" => "The user keeps this step: say in one sentence what is left, and stop.",
            _ => "Steps before this one are done, do not repeat them. Look at the screen, do this step yourself with computer_do, then recipe_run with `from` = the step after it. If the program looks quite different, finish `left` yourself.",
        });
    }
    let view = control::View {
        changed: None,
        capture: picture,
    };
    view.attach(&mut out);
    Ok(out)
}

/// `Some(false)`: a click that should have done something changed nothing.
/// A place that is looked for waits for itself; keys go in blind.
fn searched(step: &Step) -> bool {
    matches!(
        &step.act,
        Act::Click { at, .. } | Act::Hold { at, .. } | Act::Drag { at, .. } if !at.loose
    )
}

/// How long the screen may take to calm down before the next step.
fn patience(next: Option<&Step>) -> Duration {
    Duration::from_millis(if next.is_some_and(searched) {
        600
    } else {
        1500
    })
}

async fn one(
    ctx: &ToolCtx,
    stage: &Stage,
    r: &Arc<Recipe>,
    i: usize,
    text: Option<String>,
    seats: &Arc<parking_lot::Mutex<Seats>>,
    codes: &mut Vec<String>,
) -> Result<Option<bool>, Stop> {
    let step = &r.steps[i];
    let most = if searched(step) { 250 } else { LONGEST_PAUSE };
    let wait = Duration::from_millis(step.pause.clamp(60, most));
    let st = stage.clone();
    platform::blocking(move || Ok(st.pause(wait).and_then(|()| st.yield_to_user()))).await??;
    let w = seated(ctx, stage, r, step.win, seats).await?;
    if let Act::Secret { field } = &step.act {
        ctx.state().island.suppress_pointer(false);
        let password =
            platform::blocking(|| Ok(uia::focused().is_some_and(|f| f.password))).await?;
        let label = Some(field.as_str()).filter(|f| !f.is_empty() && !password);
        let done = secret(ctx, stage, None, !password, label, codes).await;
        ctx.state().island.suppress_pointer(true);
        return done.map(|_| None);
    }
    let (st, r, seats) = (stage.clone(), r.clone(), seats.clone());
    let settle = patience(r.steps.get(i + 1));
    platform::blocking(move || {
        let step = &r.steps[i];
        let watch = control::Watch::start(st.allow_screen, st.island, None);
        let done = st.repeat(&r, step, &w, text.as_deref(), &seats.lock());
        Ok(done.map(|_| {
            let changed = watch.finish_within(settle).changed;
            changed.filter(|_| {
                matches!(
                    &step.act,
                    Act::Click { at, button: input::Button::Left, .. } if !at.loose
                )
            })
        }))
    })
    .await?
}

pub fn tools() -> Vec<Tool> {
    vec![Tool {
        name: "recipe_run",
        description: "Repeat a task the user has shown, exactly and fast.",
        schema: object(
            json!({
                "name": { "type": "string" },
                "texts": { "type": "object", "additionalProperties": { "type": "string" }, "description": "New texts by number (recipe_manage show): {\"1\":\"Новый пост\"}" },
                "from": { "type": "integer", "description": "Go on from this step" }
            }),
            &["name"],
        ),
        risk: |a| match run_effects(a, false) {
            Some(e) if !e.is_empty() => Risk::High,
            _ => Risk::Low,
        },
        title: |a| format!("Повторяю «{}»", short(str_arg(a, "name"), 50)),
        timeout: Duration::from_secs(900),
        parallel_safe: false,
        handler: handler(recipe_run),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn open(process: &str, class: &str, title: &str) -> winmgr::WindowInfo {
        winmgr::WindowInfo {
            class_name: class.into(),
            title: title.into(),
            process: process.into(),
            ..recipes::as_window(&Win::default())
        }
    }

    #[test]
    fn the_right_window_of_the_right_program() {
        let want = Win {
            process: "Telegram.exe".into(),
            class: "Qt6101QWindowIcon".into(),
            title: "Канал про кофе".into(),
            ..Win::default()
        };
        let same = open("telegram.exe", "Qt6110QWindowIcon", "Канал про кофе");
        let other = open("telegram.exe", "Qt6110QWindowIcon", "Маша");
        assert!(fits(&same, &want) > fits(&other, &want));
        assert!(fits(&other, &want).is_some());
        assert_eq!(
            fits(&open("telegram.exe", "#32770", "Открыть"), &want),
            None
        );
        assert_eq!(
            fits(&open("chrome.exe", "Qt6QWindowIcon", "кофе"), &want),
            None
        );
    }

    #[test]
    fn a_window_comes_back_to_a_screen_that_exists() {
        let screens = [rect(0, 0, 1920, 1040)];
        let here = rect(100, 100, 800, 600);
        assert_eq!(home(here, &screens), Some(here));
        // It was on a second monitor that is gone.
        assert_eq!(
            home(rect(2500, 100, 800, 600), &screens),
            Some(rect(1120, 100, 800, 600))
        );
        assert_eq!(home(here, &[]), None);
    }

    #[test]
    fn of_equal_names_the_nearest_is_pressed() {
        let el = |id, name: &str, y| ElementInfo {
            id,
            role: "button",
            name: name.into(),
            rect: rect(500, y, 80, 20),
            enabled: true,
            value: None,
            focused: false,
            actions: Vec::new(),
        };
        let list = [
            el(1, "Удалить", 100),
            el(2, "Удалить", 200),
            el(3, "Удалить всё", 205),
        ];
        let at = Place {
            name: "удалить".into(),
            role: "button".into(),
            ..Place::default()
        };
        assert_eq!(same_named(&list, &at, (540, 215)).map(|e| e.id), Some(2));
        let gone = Place {
            name: "Сохранить".into(),
            ..at
        };
        assert!(same_named(&list, &gone, (540, 215)).is_none());
    }

    #[test]
    fn a_page_is_the_same_with_or_without_its_ending() {
        assert!(same_page(Some("a.ru/x/"), "https://a.ru/x"));
        assert!(!same_page(Some("a.ru/y"), "https://a.ru/x"));
        assert!(!same_page(None, "https://a.ru/x"));
    }

    #[test]
    fn window_classes_differ_only_in_kind() {
        assert_eq!(kind("Qt6101QWindowIcon"), kind("Qt6110QWindowIcon"));
        assert_ne!(
            kind("Qt6101QWindowIcon"),
            kind("Qt6101QWindowPopupSaveBits")
        );
        let forms = "WindowsForms10.Window.8.app.0.141b42a_r8_ad1";
        assert_eq!(
            kind(forms),
            kind("WindowsForms10.Window.808.app.0.2bf8098_r1")
        );
    }

    /// The whole way: a made-up user works in a small window with real mouse
    /// and key events, the recorder watches, the window is closed and opened
    /// somewhere else, and the task is repeated in it. What the window got both
    /// times must be the same. Takes the mouse for some 25 seconds, so it only
    /// runs when nobody has touched the computer for a minute and nothing is
    /// shown full screen:
    /// `cargo test --lib shown_task_live -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn shown_task_live() {
        use windows::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut l = LASTINPUTINFO {
                cbSize: 8,
                dwTime: 0,
            };
            let _ = GetLastInputInfo(&mut l);
            let now = windows::Win32::System::SystemInformation::GetTickCount();
            assert!(
                now.wrapping_sub(l.dwTime) > 60_000,
                "somebody is at the computer"
            );
            // A film is watched without touching anything.
            let full = winmgr::foreground_window().is_some_and(|w| {
                platform::display::monitor_for_window(winmgr::to_hwnd(w.hwnd)).is_some_and(|m| {
                    w.rect.width >= m.bounds.width && w.rect.height >= m.bounds.height
                })
            });
            assert!(!full, "a window fills the screen: somebody may be watching");
        }
        platform::com::ensure_mta();
        let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
        let dir = std::env::temp_dir().join(format!("jarvis-shown-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("events.txt");
        let title = "JARVIS shown task";
        // A program of its own: what is typed into a PowerShell window counts
        // as a terminal's and is never kept.
        let source = r#"using System; using System.Drawing; using System.IO; using System.Windows.Forms;
class Shown : Form {
  static string log;
  static void Note(string x) { File.AppendAllText(log, x + "\n"); }
  static string At(MouseEventArgs e) { return Math.Round(e.X / 6.0) + " " + Math.Round(e.Y / 6.0); }
  [STAThread] static void Main(string[] a) { log = a[0]; Application.Run(new Shown(int.Parse(a[1]), int.Parse(a[2]))); }
  Shown(int x, int y) {
    Text = "JARVIS shown task"; Width = 520; Height = 430; TopMost = true;
    StartPosition = FormStartPosition.Manual; Location = new Point(x, y);
    var t = new TextBox { Left = 20, Top = 20, Width = 300, AccessibleName = "Заголовок" };
    var p = new TextBox { Left = 20, Top = 55, Width = 300, UseSystemPasswordChar = true, AccessibleName = "Пароль" };
    var b = new Button { Text = "Сохранить", Left = 340, Top = 18, Width = 130, Height = 30 };
    var c = new Panel { Left = 20, Top = 100, Width = 450, Height = 260, BackColor = Color.White };
    var m = new ContextMenuStrip(); m.Items.Add("Первый"); m.Items.Add("Второй"); c.ContextMenuStrip = m;
    b.Click += (s, e) => Note("save " + t.Text + " / " + p.Text.Length);
    m.ItemClicked += (s, e) => Note("menu " + e.ClickedItem.Text);
    c.Paint += (s, e) => {
      e.Graphics.FillEllipse(Brushes.Crimson, 40, 30, 46, 46);
      e.Graphics.DrawString("A7", Font, Brushes.Black, 200, 120);
      e.Graphics.FillRectangle(Brushes.SteelBlue, 300, 40, 60, 25);
    };
    c.MouseDown += (s, e) => { if (e.Button == MouseButtons.Left) Note("down " + At(e) + " " + ModifierKeys); };
    c.MouseUp += (s, e) => { if (e.Button == MouseButtons.Left) Note("up " + At(e)); };
    c.MouseDoubleClick += (s, e) => Note("double");
    c.MouseWheel += (s, e) => Note("wheel " + e.Delta);
    Controls.AddRange(new Control[] { t, p, b, c });
  }
}"#;
        let exe = dir.join("shown.exe");
        std::fs::write(dir.join("shown.cs"), format!("\u{feff}{source}")).unwrap();
        let built =
            std::process::Command::new(r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe")
                .args([
                    "/nologo",
                    "/target:winexe",
                    "/r:System.Windows.Forms.dll",
                    "/r:System.Drawing.dll",
                ])
                .arg(format!("/out:{}", exe.display()))
                .arg(dir.join("shown.cs"))
                .output()
                .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stdout)
        );
        let form = |at: [&str; 2]| {
            std::process::Command::new(&exe)
                .arg(&log)
                .args(at)
                .spawn()
                .unwrap()
        };
        // The window, and the control with this name in it.
        let window = || {
            let started = Instant::now();
            loop {
                if let Some(w) = winmgr::find_windows(title).into_iter().next() {
                    nap(700);
                    return w.hwnd;
                }
                assert!(started.elapsed() < Duration::from_secs(15), "no window");
                nap(100);
            }
        };
        let send = |inputs: &[INPUT]| unsafe {
            SendInput(inputs, size_of::<INPUT>() as i32);
        };
        let mouse = |flags: MOUSE_EVENT_FLAGS, data: i32| {
            send(&[INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: flags,
                        mouseData: data as u32,
                        ..Default::default()
                    },
                },
            }]);
        };
        let go = |x: i32, y: i32| {
            // `SetCursorPos` is not seen by a hook; a real move is.
            unsafe {
                let _ = SetCursorPos(x - 1, y);
            }
            mouse(MOUSEEVENTF_MOVE, 0);
            send(&[INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 1,
                        dwFlags: MOUSEEVENTF_MOVE,
                        ..Default::default()
                    },
                },
            }]);
            nap(130);
        };
        let click = |x: i32, y: i32| {
            go(x, y);
            mouse(MOUSEEVENTF_LEFTDOWN, 0);
            nap(40);
            mouse(MOUSEEVENTF_LEFTUP, 0);
            nap(700);
        };
        let key = |vk: u16, down: bool| {
            let flags = if down {
                KEYBD_EVENT_FLAGS(0)
            } else {
                KEYEVENTF_KEYUP
            };
            send(&[INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(vk),
                        wScan: unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16,
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            }]);
            nap(35);
        };
        let tap = |vk| {
            key(vk, true);
            key(vk, false);
        };

        let mut child = form(["60", "420"]);
        let shown = std::panic::catch_unwind(|| {
            let hwnd = window();
            winmgr::focus(hwnd).unwrap();
            let snap = uia::snapshot(winmgr::to_hwnd(hwnd), 200).unwrap();
            let named = |n: &str| {
                snap.elements
                    .iter()
                    .find(|e| e.name == n)
                    .unwrap_or_else(|| panic!("no {n}"))
                    .rect
            };
            let (save, head, pass) = (named("Сохранить"), named("Заголовок"), named("Пароль"));
            let scale = f64::from(save.width) / 130.0;
            let on = |x: f64, y: f64| {
                (
                    head.x + (x * scale) as i32,
                    head.y + ((80.0 + y) * scale) as i32,
                )
            };
            let (tell, told) = std::sync::mpsc::channel();
            let (ready, is_ready) = std::sync::mpsc::channel();
            let rec =
                std::thread::spawn(move || recipes::live::record(&told, &ready, &|_| {}, &|| {}));
            is_ready.recv().unwrap().unwrap();

            let (x, y) = center(head);
            click(x, y);
            for vk in [0x41, 0x42, 0x20, 0x31, 0x32] {
                tap(vk);
            }
            let (x, y) = center(pass);
            click(x, y);
            for vk in [0x51, 0x57, 0x39] {
                tap(vk);
            }
            let (x, y) = center(save);
            click(x, y);
            // Two places with nothing but a picture.
            let (x, y) = on(63.0, 53.0);
            click(x, y);
            let (x, y) = on(330.0, 52.0);
            go(x, y);
            for _ in 0..2 {
                mouse(MOUSEEVENTF_LEFTDOWN, 0);
                nap(30);
                mouse(MOUSEEVENTF_LEFTUP, 0);
                nap(60);
            }
            nap(700);
            // A drag with Ctrl held.
            let (x, y) = on(63.0, 53.0);
            go(x, y);
            key(0xA2, true);
            mouse(MOUSEEVENTF_LEFTDOWN, 0);
            for i in 1..=20 {
                send(&[INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 5,
                            dy: if i > 10 { 4 } else { 0 },
                            dwFlags: MOUSEEVENTF_MOVE,
                            ..Default::default()
                        },
                    },
                }]);
                nap(15);
            }
            mouse(MOUSEEVENTF_LEFTUP, 0);
            key(0xA2, false);
            nap(600);
            // The menu of the right button.
            let (x, y) = on(330.0, 52.0);
            go(x, y);
            mouse(MOUSEEVENTF_RIGHTDOWN, 0);
            nap(40);
            mouse(MOUSEEVENTF_RIGHTUP, 0);
            nap(700);
            let item = winmgr::shown_of("shown.exe")
                .into_iter()
                .filter(|w| w.hwnd != hwnd && w.rect.height < 200)
                .find_map(|w| {
                    uia::snapshot(winmgr::to_hwnd(w.hwnd), 50)
                        .ok()?
                        .elements
                        .iter()
                        .find(|e| e.name == "Второй")
                        .map(|e| center(e.rect))
                })
                .expect("the menu is open");
            click(item.0, item.1);
            let (x, y) = on(200.0, 200.0);
            go(x, y);
            mouse(MOUSEEVENTF_WHEEL, -120);
            nap(120);
            mouse(MOUSEEVENTF_WHEEL, -120);
            nap(900);

            let taken = recipes::live::finish_now(&tell).expect("a recording");
            rec.join().unwrap();
            taken
        });
        let _ = child.kill();
        let _ = child.wait();
        let first = std::fs::read_to_string(&log).unwrap_or_default();
        println!("the user did:\n{first}");
        let (wins, steps, hidden) = shown.unwrap();
        let saved = serde_json::to_string(&(&wins, &steps)).unwrap();
        let r = Recipe {
            id: "1".into(),
            name: "Дело".into(),
            created: String::new(),
            wins,
            steps,
            hidden,
            runs: 0,
            last: None,
        };
        for (i, s) in r.steps.iter().enumerate() {
            println!(
                "{}. [{}] {}",
                i + 1,
                r.wins[s.win].title,
                recipes::describe(s)
            );
        }
        println!("{} bytes on disk", saved.len());
        assert_eq!(hidden, 1, "the password was left out");
        std::fs::write(&log, "").unwrap();

        let mut child = form(["700", "120"]);
        let again = std::panic::catch_unwind(|| {
            window();
            input::set_aborted(false);
            let st = Stage {
                app: None,
                cancel: CancellationToken::new(),
                grants: Grants::from_request(true, "", None),
                text: None,
                allow_screen: true,
                vcursor: false,
                island: 0,
                aimed: None,
                with: String::new(),
                roams: Arc::default(),
            };
            let mut seats = Seats::default();
            let t = Instant::now();
            for (i, step) in r.steps.iter().enumerate() {
                let began = Instant::now();
                let Ok(Seat::Ready(w)) = st.seat(&r, step.win, &mut seats, APPEAR) else {
                    panic!("step {}: no window", i + 1);
                };
                // The user types it on the island; here three letters.
                if matches!(step.act, Act::Secret { .. }) {
                    input::type_text("abc").unwrap();
                    continue;
                }
                let seated = began.elapsed();
                let watch = control::Watch::start(true, 0, None);
                let done = st.repeat(&r, step, &w, None, &seats);
                let acted = began.elapsed();
                if let Err(e) = done {
                    panic!("step {}: {}", i + 1, e.why);
                }
                watch.finish_within(patience(r.steps.get(i + 1)));
                let all = began.elapsed();
                println!(
                    "{}: window {seated:.0?}, act {acted:.0?}, settled {all:.0?}",
                    i + 1
                );
            }
            println!("repeated in {:?}", t.elapsed());
            nap(300);
        });
        input::release_all();
        let _ = child.kill();
        let _ = child.wait();
        let second = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        println!("the repeat did:\n{second}");
        again.unwrap();
        let clean = |s: &str| s.trim_start_matches('\u{feff}').trim().replace('\r', "");
        let (first, second) = (clean(&first), clean(&second));
        let words = |s: &str| s.split([' ', '\n']).map(str::to_string).collect::<Vec<_>>();
        let (a, b) = (words(&first), words(&second));
        // Places are in sixths of a pixel count: one off is the rounding.
        let same = |a: &String, b: &String| match (a.parse::<i32>(), b.parse::<i32>()) {
            (Ok(a), Ok(b)) => (a - b).abs() <= 1,
            _ => a == b,
        };
        assert!(
            a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| same(a, b)),
            "not the same"
        );
    }
}
