//! Finds the running app, or starts it.
use skulltape_control::{connect, home, pipe_name};
use std::{
    fs::File,
    io,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT},
    System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
};

pub const LOST: &str = "Skulltape was closed or failed while it worked on this. Try again.";
const APP: &str = "skulltape.exe";
const START_TIME: Duration = Duration::from_secs(20);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

/// A connection to the app of this user and settings folder. Errors are for the user or the agent.
pub fn reach() -> Result<File, String> {
    // Calls of an agent may come together, and one start is enough.
    static STARTING: Mutex<()> = Mutex::new(());
    let _one = STARTING.lock().unwrap_or_else(|e| e.into_inner());
    let name = pipe_name(
        &home().ok_or("There is no folder for Skulltape's settings (APPDATA is not set).")?,
    );
    let look = || connect(&name).map_err(|e| format!("{e:#}"));
    if let Some(pipe) = look()? {
        return Ok(pipe);
    }
    if !app().is_some_and(|app| app.is_file()) {
        return Err(format!("Skulltape is not running, and {APP} is not beside skulltape-cli. Start Skulltape, then try again."));
    }
    start_apart().map_err(|e| format!("Skulltape is not running and could not be started: {e}"))?;
    let started = Instant::now();
    while started.elapsed() < START_TIME {
        std::thread::sleep(Duration::from_millis(100));
        if let Some(pipe) = look()? {
            return Ok(pipe);
        }
    }
    Err("Skulltape was started but does not answer. Ask the user to open Skulltape and see what it says, then try again.".into())
}

fn app() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(APP))
}

/// Through a helper that ends at once. An agent that quits ends the programs it started and those they
/// started, and the app would be among them, perhaps while it records.
fn start_apart() -> io::Result<()> {
    keep_our_pipes();
    let helper = command(std::env::current_exe()?)
        .arg("start-app")
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    if helper.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{APP} did not start")))
    }
}

/// The helper's work.
pub fn start() -> io::Result<()> {
    let app = app().ok_or(io::ErrorKind::NotFound)?;
    let start = |flags| {
        command(app.clone())
            .arg("--hidden")
            .creation_flags(flags)
            .spawn()
    };
    // Not every job lets its programs go.
    start(CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| start(0))
        .map(drop)
}

/// Otherwise the app would inherit the pipes to an agent and keep them open.
fn keep_our_pipes() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: changes a flag of our own handles; one that does not exist is refused.
        unsafe { SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0) };
    }
}

fn command(exe: PathBuf) -> Command {
    let mut command = Command::new(&exe);
    if let Some(folder) = exe.parent() {
        command.current_dir(folder);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}
