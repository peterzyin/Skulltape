//! The library window, and the small windows that belong to it.
use crate::{own_home, App};
use anyhow::{bail, Context, Result};
use std::{
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
use tracing::{error, info, warn};

/// The clip that something outside the window asked to see.
#[derive(Default)]
pub struct Requested(Mutex<Request>);

#[derive(Default)]
struct Request {
    /// Waits here for a window that is not there yet.
    clip: Option<String>,
    /// The library window has asked for it once, so from then on it listens to `open-clip`.
    listening: bool,
}

pub fn show_library(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        focus(&w);
        return;
    }
    let app = app.clone();
    // Creating a window inside an event handler deadlocks on Windows.
    thread::spawn(move || {
        let made = page(&app, "main", "Skulltape", "index.html")
            .inner_size(1280.0, 820.0)
            .min_inner_size(960.0, 620.0)
            .build();
        if let Err(e) = made {
            error!("window: {e}");
        }
    });
}

/// Opens or focuses the library with this clip in the player.
pub fn show_clip(app: &AppHandle, id: &str) {
    {
        let requested = app.state::<Requested>();
        let mut request = requested.0.lock().unwrap();
        if request.listening {
            let _ = app.emit("open-clip", id);
        } else {
            request.clip = Some(id.into());
        }
    }
    show_library(app);
}

/// The library window asks this once it can show a clip.
pub fn take_requested(app: &AppHandle) -> Option<String> {
    let requested = app.state::<Requested>();
    let mut request = requested.0.lock().unwrap();
    request.listening = true;
    request.clip.take()
}

/// Call when the window of this name is gone.
pub fn closed(app: &AppHandle, name: &str) {
    if let Some(requested) = app.try_state::<Requested>().filter(|_| name == "main") {
        requested.0.lock().unwrap().listening = false;
        // Nobody looks at it any more.
        if let Some(app) = app.try_state::<App>() {
            app.motion.stop();
        }
    }
}

/// `settings` or `about`. Must not run on the main thread, for the same reason as above.
pub fn open(app: &AppHandle, name: &str) -> Result<()> {
    let (title, width, height) = match name {
        "settings" => ("Skulltape settings", 780.0, 600.0),
        "about" => ("About Skulltape", 560.0, 460.0),
        _ => bail!("there is no window {name}"),
    };
    if let Some(w) = app.get_webview_window(name) {
        focus(&w);
        return Ok(());
    }
    let mut window = page(app, name, title, &format!("index.html?window={name}"))
        .inner_size(width, height)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center();
    // Above the library, and closed with it. From the tray it may be open alone.
    if let Some(main) = app.get_webview_window("main") {
        window = window.parent(&main)?;
    }
    window
        .build()
        .with_context(|| format!("the window {name} could not be opened"))?;
    Ok(())
}

/// Asks the settings window to close, as its X does. False when it stays, because it asks about unsaved
/// changes. Waits, so not on the main thread.
pub fn close_settings(app: &AppHandle) -> bool {
    let Some(settings) = app.get_webview_window("settings") else {
        return true;
    };
    let _ = settings.close();
    // The page answers at once; it cannot say that it stays.
    let closed = is_gone_within(app, "settings", Duration::from_secs(1));
    if !closed {
        focus(&settings);
    }
    closed
}

/// The user quits. A question about unsaved settings comes first, and then nothing is quit.
pub fn quit(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        if close_settings(&app) {
            exit(&app);
        } else {
            info!("not quitting: the settings have unsaved changes");
        }
    });
}

/// For the installer, which cannot replace files in use. The user has a moment to answer about unsaved
/// settings, but nothing stops this. The installer waits 30 s, and the last clip needs some of them.
pub fn quit_anyway(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        if !close_settings(&app) && !is_gone_within(&app, "settings", Duration::from_secs(10)) {
            warn!("quitting for the installer with unsaved settings");
            if let Some(settings) = app.get_webview_window("settings") {
                let _ = settings.destroy();
            }
            is_gone_within(&app, "settings", Duration::from_secs(1));
        }
        exit(&app);
    });
}

/// Closes the library first, so that the page can save edits and carry out a pending deletion.
pub fn exit(app: &AppHandle) {
    info!("quitting");
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.close();
        if !is_gone_within(app, "main", Duration::from_secs(3)) {
            warn!("the library window did not close in time");
        }
    }
    app.exit(0);
}

pub fn is_gone_within(app: &AppHandle, name: &str, time: Duration) -> bool {
    let started = Instant::now();
    while app.get_webview_window(name).is_some() {
        if started.elapsed() > time {
            return false;
        }
        thread::sleep(Duration::from_millis(30));
    }
    true
}

/// Without a system frame: the page draws its own title bar with the menus in it.
pub fn page<'a>(
    app: &'a AppHandle,
    label: &str,
    title: &str,
    url: &str,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    // So that a window does not flash in another color before its page is there.
    let settings = app.try_state::<App>().map(|a| a.engine.settings());
    let [red, green, blue] = settings.unwrap_or_default().background();
    let page = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(title)
        .decorations(false)
        .shadow(true)
        .background_color(tauri::window::Color(red, green, blue, 255));
    match own_home() {
        Some(home) => page.data_directory(home.join("webview")),
        None => page,
    }
}

fn focus(w: &WebviewWindow) {
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
}
