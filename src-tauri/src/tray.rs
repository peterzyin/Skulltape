use crate::{windows, App};
use anyhow::Result;
use skulltape_types::{map_title, RecordingState, Status};
use std::sync::Mutex;
use tauri::{
    image::Image,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Wry,
};

struct Items {
    status: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
    shown: Mutex<Option<(String, [u8; 3])>>,
}

pub fn create(app: &AppHandle) -> Result<()> {
    let status = MenuItem::with_id(app, "status", "Starting", false, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open Skulltape", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", "Pause recording", true, false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let line = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[&status, &line()?, &open, &pause, &settings, &line()?, &quit],
    )?;
    TrayIconBuilder::with_id("main")
        .icon(skull(GREY))
        .tooltip("Skulltape")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => windows::show_library(app),
            "settings" => {
                let app = app.clone();
                std::thread::spawn(move || {
                    if let Err(e) = windows::open(&app, "settings") {
                        tracing::error!("{e:#}");
                    }
                });
            }
            "pause" => {
                // The menu is there a moment before the engine is.
                if let Some(s) = app.try_state::<App>() {
                    s.engine
                        .set_paused(s.engine.status().state != RecordingState::Paused);
                }
            }
            "quit" => windows::quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                windows::show_library(tray.app_handle());
            }
        })
        .build(app)?;
    app.manage(Items {
        status,
        pause,
        shown: Mutex::default(),
    });
    Ok(())
}

const GREY: [u8; 3] = [0x9a, 0x9a, 0x9a];
const RED: [u8; 3] = [0xe5, 0x48, 0x4d];
const AMBER: [u8; 3] = [0xe8, 0xa3, 0x3d];

/// Does not wait. The tray only changes on the main thread, and at the end that waits for the engine, which
/// calls this.
pub fn update(app: &AppHandle, s: &Status) {
    let (handle, s) = (app.clone(), s.clone());
    let _ = app.run_on_main_thread(move || draw(&handle, &s));
}

fn draw(app: &AppHandle, s: &Status) {
    let (Some(items), Some(tray)) = (app.try_state::<Items>(), app.tray_by_id("main")) else {
        return;
    };
    let text = describe(s);
    let colour = match s.state {
        RecordingState::Failed => AMBER,
        RecordingState::Recording if s.warnings.is_empty() => RED,
        RecordingState::Recording => AMBER,
        _ => GREY,
    };
    let _ = items.pause.set_checked(s.state == RecordingState::Paused);
    let next = Some((text.clone(), colour));
    let mut shown = items.shown.lock().unwrap();
    if *shown == next {
        return;
    }
    *shown = next;
    let _ = items.status.set_text(&text);
    // Windows cuts tooltips off at 127 characters.
    let tip = match s.warnings.first() {
        Some(w) => format!("Skulltape: {}", w.message),
        None => format!("Skulltape: {text}"),
    };
    let _ = tray.set_tooltip(Some(tip.chars().take(127).collect::<String>()));
    let _ = tray.set_icon(Some(skull(colour)));
}

fn describe(s: &Status) -> String {
    match s.state {
        RecordingState::Waiting => "Waiting for CS2".into(),
        RecordingState::Starting => "Starting to record".into(),
        RecordingState::Paused => "Paused".into(),
        RecordingState::Failed => "Not recording".into(),
        RecordingState::Recording => match (&s.map, s.round) {
            (Some(m), Some(r)) => format!("Recording {} R{r:02}", map_title(m)),
            _ => "Recording".into(),
        },
    }
}

/// The skull of the logo in one colour, readable at tray size on light and dark taskbars.
fn skull([r, g, b]: [u8; 3]) -> Image<'static> {
    const N: u32 = 32;
    /// Points per pixel and direction, for smooth edges.
    const FINE: u32 = 4;
    let point = |at: u32, i: u32| (at as f32 + (i as f32 + 0.5) / FINE as f32) / 2.0;
    let mut px = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let hit = (0..FINE * FINE)
                .filter(|i| in_skull(point(x, i % FINE), point(y, i / FINE)))
                .count() as u32;
            px.extend([r, g, b, (hit * 255 / (FINE * FINE)) as u8]);
        }
    }
    Image::new_owned(px, N, N)
}

/// On a square of 16 by 16, so that the edges fall on whole pixels.
fn in_skull(x: f32, y: f32) -> bool {
    let x = (x - 8.0).abs(); // both halves are the same
    let near = |cx: f32, cy: f32, r: f32| (x - cx).hypot(y - cy) < r;
    let corner = x > 5.5 && !(3.5..8.5).contains(&y);
    let head =
        x < 7.0 && (2.0..10.0).contains(&y) && (!corner || near(5.5, y.clamp(3.5, 8.5), 1.5));
    let jaw = x < 4.5 && (10.0..14.0).contains(&y) && !(x < 1.0 && y > 11.5);
    (head || jaw) && !near(3.0, 6.0, 2.0)
}
