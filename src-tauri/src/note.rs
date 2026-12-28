//! The note over CS2 after the hotkey, and only then: whether the round will be saved. It is a window of its own
//! on top of the others, which cannot be clicked and never takes the focus. Nothing is put into the game.
use crate::{windows as our_windows, App};
use anyhow::{Context, Result};
use skulltape_types::Kept;
use std::{
    sync::{Mutex, MutexGuard},
    thread,
    time::Duration,
};
use tauri::{window::Color, AppHandle, Emitter, Manager, WebviewWindow};
use tracing::warn;
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY},
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WS_EX_APPWINDOW,
        WS_EX_TOOLWINDOW,
    },
};

const LABEL: &str = "note";
const SHOWN_FOR: Duration = Duration::from_secs(2);
/// At a screen height of `SCREEN`, and larger on a larger screen, as CS2 does it. The page fills the window,
/// see ui/src/windows/NoteWindow.svelte.
const SIZE: (f64, f64) = (236.0, 52.0);
const SCREEN: f64 = 940.0;
const MARGIN: f64 = 12.0;
/// Below the kills, above the ammunition: a share of the screen's height.
const TOP: f64 = 0.36;

#[derive(Default)]
pub struct Note {
    shown: Mutex<Shown>,
    /// Held while the window is made or taken away.
    window: Mutex<()>,
}

#[derive(Default)]
struct Shown {
    note: Option<Kept>,
    /// Counts the presses, so that only the last one takes the note away.
    press: u64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the page shows now.
pub fn current(app: &AppHandle) -> Option<Kept> {
    lock(&app.state::<Note>().shown).note
}

fn wanted(app: &AppHandle) -> bool {
    app.try_state::<App>().is_some_and(|app| {
        let s = app.engine.settings();
        s.onboarded && s.hotkey_note && !s.keep_hotkey.is_empty() && app.engine.game_running()
    })
}

/// Has the hidden window ready while CS2 runs, because making one in the middle of a round would cost frames.
pub fn prepare(app: &AppHandle) {
    if wanted(app) == app.get_webview_window(LABEL).is_some() {
        return;
    }
    let app = app.clone();
    // Not on the thread of an event, see `windows::show_library`.
    thread::spawn(move || {
        if let Err(e) = window(&app) {
            warn!("the note over CS2: {e:#}");
        }
    });
}

/// The window if it is wanted. Takes it away if not.
fn window(app: &AppHandle) -> Result<Option<WebviewWindow>> {
    let note = app.state::<Note>();
    let _one_at_a_time = lock(&note.window);
    let there = app.get_webview_window(LABEL);
    if !wanted(app) {
        if let Some(w) = there {
            w.destroy()?;
        }
        return Ok(None);
    }
    if there.is_some() {
        return Ok(there);
    }
    let w = our_windows::page(app, LABEL, "Skulltape note", "index.html?window=note")
        .inner_size(SIZE.0, SIZE.1)
        .background_color(Color(0, 0, 0, 0))
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .focused(false)
        .focusable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .build()?;
    w.set_ignore_cursor_events(true)?;
    Ok(Some(w))
}

/// The hotkey was pressed.
pub fn show(app: &AppHandle, kept: Kept) {
    let app = app.clone();
    thread::spawn(move || {
        if let Err(e) = show_for_a_while(&app, kept) {
            warn!("the note over CS2: {e:#}");
        }
    });
}

fn show_for_a_while(app: &AppHandle, kept: Kept) -> Result<()> {
    let Some(w) = window(app)? else {
        return Ok(());
    };
    let note = app.state::<Note>();
    let press = {
        let mut shown = lock(&note.shown);
        shown.note = Some(kept);
        shown.press += 1;
        shown.press
    };
    app.emit_to(LABEL, "note", Some(kept))?;
    // The page draws it before it is seen.
    thread::sleep(Duration::from_millis(30));
    let hwnd = w.hwnd()?.0;
    put_on_top(hwnd)?;
    thread::sleep(SHOWN_FOR);
    let mut shown = lock(&note.shown);
    if shown.press == press {
        shown.note = None;
        // SAFETY: a window that is gone by now makes it fail, and nothing else.
        unsafe { ShowWindow(hwnd, SW_HIDE) };
        app.emit_to(LABEL, "note", None::<Kept>)?;
    }
    Ok(())
}

/// Tauri's own `show` would take the focus away from CS2.
fn put_on_top(hwnd: HWND) -> Result<()> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` has its size set and outlives the call.
    let known = unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info)
    };
    (known != 0).then_some(()).context("no screen")?;
    let (x, y, width, height) = place(info.rcMonitor);
    // Keeps it out of Alt+Tab. Each time, because the window library writes its own styles.
    // SAFETY: takes numbers only. A window that is gone by now makes them fail.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let ours = style & !(WS_EX_APPWINDOW as isize) | WS_EX_TOOLWINDOW as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ours);
    }
    // Twice: on a screen with another scale, Windows changes the size when it gets there.
    for flags in [SWP_NOACTIVATE, SWP_NOACTIVATE | SWP_SHOWWINDOW] {
        // SAFETY: takes numbers only. A window that is gone by now makes it fail.
        let done = unsafe { SetWindowPos(hwnd, HWND_TOPMOST, x, y, width, height, flags) };
        (done != 0).then_some(()).context("the window is gone")?;
    }
    Ok(())
}

/// Left, top, width and height at the right edge of this screen.
fn place(screen: RECT) -> (i32, i32, i32, i32) {
    let (width, height) = (screen.right - screen.left, screen.bottom - screen.top);
    let scale = f64::from(width.min(height)) / SCREEN;
    let px = |n: f64| (n * scale).round() as i32;
    (
        screen.right - px(MARGIN) - px(SIZE.0),
        screen.top + (f64::from(height) * TOP).round() as i32,
        px(SIZE.0),
        px(SIZE.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stands_at_the_right_edge_of_any_screen() {
        let screen = |left, top, width, height| RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        };
        assert_eq!(place(screen(0, 0, 1920, 1080)), (1635, 389, 271, 60));
        // Twice as large in 4K, and also on a screen to the left of the main one.
        let (x, y, width, height) = place(screen(-3840, -200, 3840, 2160));
        assert_eq!((width, height, y), (542, 119, 578));
        assert_eq!(x + width, -28);
    }
}
