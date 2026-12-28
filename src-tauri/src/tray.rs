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
        .icon(skull(GRAY))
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

const GRAY: [u8; 3] = [0x9a, 0x9a, 0x9a];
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
    let color = match s.state {
        RecordingState::Failed => AMBER,
        RecordingState::Recording if s.warnings.is_empty() => RED,
        RecordingState::Recording => AMBER,
        _ => GRAY,
    };
    let _ = items.pause.set_checked(s.state == RecordingState::Paused);
    let next = Some((text.clone(), color));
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
    let _ = tray.set_icon(Some(skull(color)));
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

/// The skull of the logo in one color, readable on light and dark taskbars.
fn skull([r, g, b]: [u8; 3]) -> Image<'static> {
    const N: u32 = 32;
    /// Points per pixel and direction, for smooth edges.
    const FINE: u32 = 8;
    /// The skull is 200 wide in the logo, and leaves one pixel free on both sides here.
    const SCALE: f32 = 200.0 / (N - 2) as f32;
    let point =
        |at: u32, i: u32| (at as f32 + (i as f32 + 0.5) / FINE as f32 - N as f32 / 2.0) * SCALE;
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

/// The shapes and measures of ui/src/assets/logo.svg, from the middle of the skull.
fn in_skull(x: f32, y: f32) -> bool {
    let (x, y) = (x.abs(), y + 129.0); // both halves are the same
    let corner = (x - 78.0)
        .max(0.0)
        .hypot((y - 108.0).abs().max(40.0) - 40.0);
    let head = corner < 22.0;
    let jaw = (160.0..212.0).contains(&y) && x < 62.0 - (y - 160.0) * 0.25;
    // The eye is a reel: a hole with six teeth.
    let (dx, dy) = (x - 48.0, y - 106.0);
    let tooth = (0..6).any(|n| {
        let (sin, cos) = (n as f32 * 60.0).to_radians().sin_cos();
        (dx * cos + dy * sin).abs() < 5.0 && dx * sin - dy * cos > 22.0
    });
    let eye = dx.hypot(dy) < 33.0 && !tooth;
    let nose = (131.0..155.0).contains(&y) && x < 3.0 + (y - 131.0) * 0.45;
    let gap = y > 180.0 && (x < 4.5 || (17.5..26.5).contains(&x));
    (head || jaw) && !(eye || nose || gap)
}
