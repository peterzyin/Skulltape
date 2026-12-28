//! The tray app. The engine records whether or not a window is open; closing the window frees it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod control;
mod exports;
mod logs;
mod motion;
mod note;
mod notify;
mod presets;
mod system;
mod tray;
mod update;
mod windows;

use anyhow::{Context, Result};
use skulltape_engine::{Engine, EngineEvent, Targets};
use skulltape_library::Paths;
use skulltape_media::Tools;
use skulltape_types::{effects::PresetKind, Settings};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc, Mutex},
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, Shortcut, ShortcutState};
use tracing::{info, warn};

pub struct App {
    pub engine: Engine,
    pub tools: Tools,
    pub paths: Paths,
    /// Running exports by the id of the clip or montage; set to true to cancel.
    pub exports: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pub motion: motion::Jobs,
}

impl App {
    pub fn presets(&self, kind: PresetKind) -> presets::Presets {
        presets::Presets::new(&self.paths.presets(), kind)
    }
}

/// `SKULLTAPE_HOME`. The app then runs beside a normal one, and shares nothing with it.
pub fn own_home() -> Option<PathBuf> {
    std::path::absolute(std::env::var_os("SKULLTAPE_HOME")?).ok()
}

fn main() {
    // The uninstaller runs this. It must work without a window, a tray or an engine.
    if std::env::args().any(|a| a == "--remove-cs2-config") {
        let folder = Paths::from_env()
            .and_then(|p| skulltape_library::load_settings(&p).cs2_folder)
            .or_else(skulltape_engine::find_cs2);
        let removed = folder.map_or(Ok(()), |f| skulltape_engine::remove_cs2_config(&f));
        std::process::exit(removed.is_err() as i32);
    }
    let mut context = tauri::generate_context!();
    if let Some(home) = own_home() {
        // Whether another one is running is asked by this name.
        let mut hash = DefaultHasher::new();
        home.hash(&mut hash);
        context.config_mut().identifier += &format!(".{:x}", hash.finish());
    }
    let app = tauri::Builder::default()
        // First, so that a second start only opens the window of the first.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            // From the installer, which cannot replace files in use.
            if args.iter().any(|a| a == update::FAILED) {
                update::gave_up(app);
            }
            if args.iter().any(|a| a == "--quit") {
                if !update::is_unpacked(app) {
                    windows::quit_anyway(app);
                }
            } else if !args.iter().any(|a| a == "--hidden") {
                windows::show_library(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            Default::default(),
            Some(vec!["--hidden"]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, event| {
                    if event.state == ShortcutState::Pressed {
                        app.state::<App>().engine.keep_round();
                    }
                })
                .build(),
        )
        .invoke_handler(commands::handler())
        .on_window_event(|window, event| {
            if let WindowEvent::Destroyed = event {
                windows::closed(window.app_handle(), window.label());
            }
        })
        .setup(|app| {
            // Nothing was running.
            if std::env::args().any(|a| a == "--quit") {
                std::process::exit(0);
            }
            let handle = app.handle();
            if let Err(e) = start(handle) {
                use tauri_plugin_dialog::DialogExt;
                handle
                    .dialog()
                    .message(format!("Skulltape cannot start: {e:#}"))
                    .title("Skulltape")
                    .blocking_show();
                return Err(e.into());
            }
            if !std::env::args().any(|a| a == "--hidden") {
                windows::show_library(handle);
            }
            Ok(())
        })
        .build(context)
        .expect("a valid Tauri configuration");
    app.run(|app, event| match event {
        // No code means the last window closed. The recorder goes on in the tray.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        RunEvent::Exit => {
            if let Some(s) = app.try_state::<App>() {
                s.engine.shutdown();
                info!("ended");
            }
            update::finish(app);
        }
        _ => {}
    });
}

fn start(app: &AppHandle) -> Result<()> {
    let paths = Paths::from_env().context("no folder for the settings")?;
    logs::start(paths.cache())?;
    info!("Skulltape {} started", env!("CARGO_PKG_VERSION"));
    let tools = Tools::find()?;
    commands::clear_cache(&paths);
    tray::create(app)?;
    app.manage(note::Note::default());
    app.manage(notify::Playing::default());
    app.manage(windows::Requested::default());
    app.manage(update::Updates::default());
    let handle = app.clone();
    let engine = Engine::start(
        paths.clone(),
        Targets::from_env()?,
        move |event| match event {
            EngineEvent::Status(s) => {
                tray::update(&handle, &s);
                notify::update(&handle, &s);
                note::prepare(&handle);
                let _ = handle.emit("status", s);
            }
            EngineEvent::LibraryChanged => {
                let _ = handle.emit("library-changed", ());
            }
            EngineEvent::Kept(kept) => note::show(&handle, kept),
        },
    )?;
    tray::update(app, &engine.status());
    let settings = engine.settings();
    app.manage(App {
        engine,
        tools,
        paths,
        exports: Mutex::default(),
        motion: motion::Jobs::default(),
    });
    if let Err(e) = apply(app, &settings) {
        warn!("settings not fully applied: {e:#}");
    }
    register_hotkey(app);
    let handle = app.clone();
    thread::spawn(move || loop {
        thread::sleep(Duration::from_secs(5));
        let warnings = handle.state::<App>().engine.status().warnings;
        // The other program may have been closed.
        if warnings.iter().any(|w| w.code == "hotkey") {
            register_hotkey(&handle);
        }
    });
    if let Err(e) = control::start(app) {
        warn!("other programs cannot reach Skulltape: {e:#}");
    }
    update::start(app);
    Ok(())
}

/// The parts of the settings that Windows or the window handle, not the engine.
pub fn apply(app: &AppHandle, s: &Settings) -> Result<()> {
    let state = app.state::<App>();
    let scope = app.asset_protocol_scope();
    scope.allow_directory(&s.folder, true)?;
    scope.allow_directory(state.paths.cache(), true)?;
    note::prepare(app);

    // Not before the setup has shown this setting. And Windows must not start a copy made for development or
    // a test, in place of the installed one.
    if s.onboarded && own_home().is_none() && !cfg!(debug_assertions) {
        let auto = app.autolaunch();
        if auto.is_enabled().unwrap_or(false) != s.start_with_windows {
            if s.start_with_windows {
                auto.enable()
            } else {
                auto.disable()
            }
            .context("start with Windows could not be changed")?;
        }
    }

    Ok(())
}

/// Registers the hotkey from the settings in place of the last one. If that fails, the reason becomes a
/// warning and is returned.
pub fn register_hotkey(app: &AppHandle) -> Option<String> {
    // So that a retry with the old key cannot undo a change of the settings.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());

    let engine = &app.state::<App>().engine;
    let key = engine.settings().keep_hotkey;
    let keys = app.global_shortcut();
    let _ = keys.unregister_all();
    let problem = if key.is_empty() {
        None
    } else if key.parse::<Shortcut>().is_err() {
        Some(format!(
            "{key} cannot be used as a hotkey. Choose another one in Settings."
        ))
    } else if keys.register(key.as_str()).is_err() {
        Some(format!(
            "{key} is used by another program. Choose another hotkey in Settings."
        ))
    } else {
        None
    };
    engine.set_hotkey_problem(problem.clone());
    problem
}
