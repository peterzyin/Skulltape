//! Runs the engine without a window and prints every event as a JSON line. Ctrl-C or the end of stdin
//! ends it.
use anyhow::{Context, Result};
use serde_json::json;
use skulltape_engine::{Engine, EngineEvent, Targets};
use skulltape_library::Paths;
use std::sync::{
    mpsc::{channel, Sender},
    OnceLock,
};
use windows_sys::{core::BOOL, Win32::System::Console::SetConsoleCtrlHandler};

static STOP: OnceLock<Sender<()>> = OnceLock::new();

unsafe extern "system" fn on_ctrl(_: u32) -> BOOL {
    if let Some(stop) = STOP.get() {
        let _ = stop.send(());
    }
    1
}

fn main() -> Result<()> {
    let (stop, stopped) = channel();
    STOP.get_or_init(|| stop.clone());
    // SAFETY: the handler only uses STOP, which is set and never changes.
    unsafe { SetConsoleCtrlHandler(Some(on_ctrl), 1) };
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        let _ = stop.send(());
    });

    let paths = Paths::from_env().context("no app-data folder")?;
    let engine = Engine::start(paths, Targets::from_env()?, |event| match event {
        EngineEvent::Status(s) => println!("{}", json!({"event": "status", "status": s})),
        EngineEvent::LibraryChanged => println!("{}", json!({"event": "library-changed"})),
        EngineEvent::Kept(k) => println!("{}", json!({"event": "kept", "round": k.round})),
    })?;
    let _ = stopped.recv();
    engine.shutdown();
    Ok(())
}
