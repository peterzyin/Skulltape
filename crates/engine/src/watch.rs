//! Which of the programs we care about are running.
use anyhow::{Context, Result};
use std::path::PathBuf;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows_sys::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        },
    },
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    pub game: Option<Game>,
    /// The first of the wanted voice apps that runs, by its program name.
    pub voice: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Game {
    pub exe: Option<PathBuf>,
    pub minimized: bool,
}

/// Looks once per call.
pub fn watcher(game: String) -> Result<impl FnMut(&[String]) -> Seen + Send> {
    let mut sys = System::new().context("no process list")?;
    Ok(move |voice: &[String]| {
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        let find = |exe: &str| {
            sys.processes()
                .values()
                .find(|p| p.name().eq_ignore_ascii_case(exe))
                .map(|p| p.pid())
        };
        let voice = voice.iter().find(|exe| find(exe).is_some()).cloned();
        let game = find(&game).map(|pid| {
            let path = ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet);
            sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), false, path);
            let exe = sys.process(pid).and_then(|p| p.exe()).map(PathBuf::from);
            Game {
                exe,
                minimized: is_minimized(pid.as_u32()),
            }
        });
        Seen { game, voice }
    })
}

struct Search {
    pid: u32,
    minimized: bool,
}

fn is_minimized(pid: u32) -> bool {
    let mut search = Search {
        pid,
        minimized: false,
    };
    // SAFETY: the callback only runs during this call, while `search` is alive.
    unsafe { EnumWindows(Some(check_window), &mut search as *mut Search as LPARAM) };
    search.minimized
}

unsafe extern "system" fn check_window(window: HWND, search: LPARAM) -> BOOL {
    let search = &mut *(search as *mut Search);
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    if pid == search.pid && IsWindowVisible(window) != 0 {
        search.minimized |= IsIconic(window) != 0;
    }
    1
}
