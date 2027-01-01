//! A page that tries to get out, in a real window:
//! `cargo test --lib widget_page_is_alone_live -- --ignored --nocapture`
//! with `npx vite --port 1420` running. Opens one small window for ten seconds.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

use super::{page, window, NewWidget, Place, Widgets, HTML};

/// Ends the app however its thread ends: a failed check must not leave it open.
struct Exit(tauri::AppHandle);

impl Drop for Exit {
    fn drop(&mut self) {
        self.0.exit(0);
    }
}

/// Stands for any command of the app.
static REACHED: AtomicBool = AtomicBool::new(false);

#[tauri::command]
fn widget_probe() {
    REACHED.store(true, Ordering::SeqCst);
}

const ESCAPE: &str = r#"<b>проверка</b><script>
(async () => {
  const out = [];
  const late = new Promise((r) => setTimeout(() => r("no answer"), 1500));
  const t = window.__TAURI_INTERNALS__;
  out.push("bridge " + (t ? "present" : "absent"));
  try { out.push("command " + (await Promise.race([t.invoke("widget_probe"), late]))); } catch (e) { out.push("command refused"); }
  try { void parent.document.title; out.push("parent OPEN"); } catch { out.push("parent closed"); }
  try { await fetch("https://example.com/"); out.push("net OPEN"); } catch { out.push("net closed"); }
  try { localStorage.length; out.push("storage OPEN"); } catch { out.push("storage closed"); }
  throw new Error(out.join("; "));
})();
</script>"#;

const FRAME: &str = r#"(() => {
  addEventListener("message", (e) => {
    const m = e.data && e.data.jarvis;
    if (m && m.type === "error")
      window.__TAURI_INTERNALS__.invoke("widget_report", { id: "ID", rev: REV, error: "island: " + m.text });
  });
  const f = document.createElement("iframe");
  f.sandbox = "allow-scripts";
  f.src = "SRC";
  document.body.append(f);
})()"#;

const CALL: &str = "window.__TAURI_INTERNALS__.invoke('widget_probe').catch(() => {})";

#[test]
#[ignore = "opens a window for ten seconds"]
fn widget_page_is_alone_live() {
    let root = std::env::temp_dir().join(format!("jarvis-widget-live-{}", std::process::id()));
    let (done, result) = std::sync::mpsc::channel();
    let dir = root.clone();
    let app = tauri::Builder::default()
        .any_thread()
        .register_uri_scheme_protocol(page::SCHEME, |ctx, request| {
            page::serve(ctx.app_handle(), &request)
        })
        .invoke_handler(super::guard(tauri::generate_handler![
            widget_probe,
            crate::ipc_widgets::widget_get,
            crate::ipc_widgets::widget_report,
        ]))
        .setup(move |app| {
            app.manage(Widgets::open(dir, Some(app.handle().clone())));
            let app = app.handle().clone();
            std::thread::spawn(move || {
                let _exit = Exit(app.clone());
                let all = super::of(&app);
                let w = all
                    .create(
                        NewWidget {
                            kind: HTML.into(),
                            title: "Проверка".into(),
                            place: Some(Place::Window),
                            ..Default::default()
                        },
                        Some(ESCAPE),
                    )
                    .unwrap();
                window::sync(&app);
                tauri::async_runtime::block_on(async {
                    all.wait_report(&w.id, w.rev, Duration::from_secs(12)).await;
                    // The attempts take a moment longer than the page itself.
                    tokio::time::sleep(Duration::from_secs(4)).await;
                });
                let from_page = REACHED.load(Ordering::SeqCst);
                let win = window::find(&app, &w).unwrap();
                win.eval(CALL).unwrap();
                std::thread::sleep(Duration::from_secs(1));
                let from_shell = REACHED.load(Ordering::SeqCst);
                // Any other window of the app does reach it: the check is real.
                let other = WebviewWindowBuilder::new(&app, "probe", WebviewUrl::default())
                    .visible(false)
                    .build()
                    .unwrap();
                std::thread::sleep(Duration::from_secs(3));
                // The same page as on the island: a frame in a window that may
                // call everything.
                let frame = FRAME
                    .replace("SRC", &crate::ipc_widgets::src_of(&w))
                    .replace("ID", &w.id)
                    .replace("REV", &w.rev.to_string());
                other.eval(frame).unwrap();
                std::thread::sleep(Duration::from_secs(4));
                let from_frame = REACHED.load(Ordering::SeqCst);
                let report = tauri::async_runtime::block_on(all.wait_report(
                    &w.id,
                    w.rev,
                    Duration::from_secs(1),
                ));
                other.eval(CALL).unwrap();
                std::thread::sleep(Duration::from_secs(1));
                let from_app = REACHED.load(Ordering::SeqCst);
                done.send((
                    report.map(|r| r.errors),
                    from_page,
                    from_shell,
                    from_frame,
                    from_app,
                ))
                .unwrap();
            });
            Ok(())
        })
        .build(crate::context())
        .unwrap();
    app.run_return(|_, _| {});
    let (report, from_page, from_shell, from_frame, from_app) = result.recv().unwrap();
    let _ = std::fs::remove_dir_all(&root);
    let said = report.expect("the page never answered").join(" | ");
    println!("{said}\npage {from_page}, shell {from_shell}, frame {from_frame}, app {from_app}");
    assert!(from_app, "the probe itself does not work");
    assert!(!from_page && !from_shell && !from_frame);
    assert!(said.contains("island: bridge"), "the frame did not run");
    assert!(!said.contains("OPEN"));
    assert!(said.contains("parent closed") && said.contains("net closed"));
    assert!(said.contains("storage closed"));
}

/// The menu as the user sees it, closed again after a moment.
fn menu_picture(app: &tauri::AppHandle, w: &super::Widget, out: &std::path::Path) {
    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowRect, PostMessageW, WM_CANCELMODE,
    };
    let owner = window::find(app, w).unwrap().hwnd().unwrap().0 as isize;
    let (handle, of) = (app.clone(), w.clone());
    let opened = std::thread::spawn(move || super::menu::open(&handle, &of));
    std::thread::sleep(Duration::from_millis(900));
    let mut r = RECT::default();
    unsafe {
        let menu = FindWindowW(windows::core::w!("#32768"), None).expect("no menu on the screen");
        GetWindowRect(menu, &mut r).unwrap();
    }
    let area = crate::platform::display::Rect {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    };
    let shot = crate::platform::capture::capture_region(area, &[]).unwrap();
    let shot = crate::platform::capture::encode(shot, 700).unwrap();
    std::fs::write(out.join("menu.txt"), shot.data_url).unwrap();
    unsafe {
        let _ = PostMessageW(
            Some(HWND(owner as *mut _)),
            WM_CANCELMODE,
            WPARAM(0),
            LPARAM(0),
        );
    }
    opened.join().unwrap().unwrap();
}

/// How the windows come out: `OUT=<folder>` gets a picture of each.
#[test]
#[ignore = "opens four windows for ten seconds"]
fn widget_windows_live() {
    use super::{Patch, Size};
    let out = std::path::PathBuf::from(std::env::var("OUT").expect("OUT"));
    let root = std::env::temp_dir().join(format!("jarvis-widget-show-{}", std::process::id()));
    let (done, result) = std::sync::mpsc::channel();
    let dir = root.clone();
    let app = tauri::Builder::default()
        .any_thread()
        .register_uri_scheme_protocol(page::SCHEME, |ctx, request| {
            page::serve(ctx.app_handle(), &request)
        })
        .invoke_handler(super::guard(tauri::generate_handler![
            crate::ipc_widgets::widget_get,
            crate::ipc_widgets::widget_update,
            crate::ipc_widgets::widget_report,
        ]))
        .on_window_event(|win, event| {
            if let tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) = event {
                window::on_geometry(win);
            }
        })
        .setup(move |app| {
            app.manage(Widgets::open(dir, Some(app.handle().clone())));
            let app = app.handle().clone();
            std::thread::spawn(move || {
                let _exit = Exit(app.clone());
                let all = super::of(&app);
                let html = "<style>body{display:grid;place-content:center}b{font-size:22vmin}</style><b>42</b>";
                for (kind, size, color) in [
                    ("clock", Size::L, "black"),
                    ("clock", Size::S, "sky"),
                    ("countdown", Size::M, "coral"),
                    (HTML, Size::S, "violet"),
                ] {
                    all.create(
                        NewWidget {
                            kind: kind.into(),
                            title: kind.into(),
                            place: Some(Place::Window),
                            size: Some(size),
                            color: Some(color.into()),
                            ..Default::default()
                        },
                        (kind == HTML).then_some(html),
                    )
                    .unwrap();
                }
                window::sync(&app);
                std::thread::sleep(Duration::from_secs(5));
                let mut seen = vec![];
                let windows: Vec<_> = all.list().into_iter().filter(|w| w.place == Place::Window).collect();
                for (i, w) in windows.iter().enumerate() {
                    let win = window::find(&app, w).expect("the window is open");
                    let hwnd = windows::Win32::Foundation::HWND(win.hwnd().unwrap().0 as *mut _);
                    let shot = crate::platform::capture::capture_window(hwnd).unwrap();
                    let shot = crate::platform::capture::encode(shot, 700).unwrap();
                    std::fs::write(out.join(format!("widget{i}.txt")), shot.data_url).unwrap();
                    seen.push((win.outer_position().unwrap(), win.inner_size().unwrap()));
                }
                // Another size, then off the screen: the window follows the list.
                let first = all
                    .update(&windows[0].id, Patch { size: Some(Size::M), ..Default::default() })
                    .unwrap();
                window::resize(&app, &first);
                std::thread::sleep(Duration::from_secs(1));
                let resized = window::find(&app, &first).unwrap().inner_size().unwrap();
                let win = window::find(&app, &first).unwrap();
                // Dropped near the corner of the screen it lines up with it,
                // stretched into a square it is drawn as a big one.
                let area = crate::monitors::all()[0].work_area;
                let at = tauri::PhysicalPosition::new(area.x + 9, area.y + 24);
                win.set_position(at).unwrap();
                // Later while somebody holds the mouse button down.
                for _ in 0..50 {
                    std::thread::sleep(Duration::from_millis(100));
                    if win.outer_position().unwrap() != at {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(600));
                let snapped = win.outer_position().unwrap();
                println!("dropped at {at:?}, stands at {snapped:?}");
                assert!(snapped != at && snapped.x - area.x == snapped.y - area.y);
                win.set_size(tauri::LogicalSize::new(340.0, 330.0)).unwrap();
                std::thread::sleep(Duration::from_millis(1200));
                assert_eq!(all.get(&first.id).unwrap().size, Size::L);
                assert_eq!(win.outer_position().unwrap(), snapped);
                all.update(&first.id, Patch { locked: Some(true), ..Default::default() })
                    .unwrap();
                window::sync(&app);
                std::thread::sleep(Duration::from_millis(500));
                assert!(!win.is_resizable().unwrap());
                menu_picture(&app, &all.get(&first.id).unwrap(), &out);
                let hidden = all
                    .update(&first.id, Patch { shown: Some(false), ..Default::default() })
                    .unwrap();
                window::sync(&app);
                std::thread::sleep(Duration::from_secs(1));
                let gone = window::find(&app, &hidden).is_none();
                done.send((seen, resized, gone)).unwrap();
            });
            Ok(())
        })
        .build(crate::context())
        .unwrap();
    app.run_return(|_, _| {});
    let (seen, resized, gone) = result.recv().unwrap();
    let _ = std::fs::remove_dir_all(&root);
    println!("{seen:?}\nafter M: {resized:?}, hidden: {gone}");
    assert!(gone);
    assert!(resized.height < seen[0].1.height);
}
