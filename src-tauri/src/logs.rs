//! What happened, for a problem report: `skulltape.log` in the cache folder, and that of the run before.
use anyhow::Result;
use std::{
    fs::{self, File},
    os::windows::io::IntoRawHandle,
    path::{Path, PathBuf},
};
use tracing_subscriber::{
    filter::{LevelFilter, Targets},
    fmt::{layer, time::ChronoLocal},
    layer::SubscriberExt,
    util::SubscriberInitExt,
};
use windows_sys::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE};

/// `SKULLTAPE_LOG` chooses what is written, for example `debug` or `info,skulltape_engine=trace`.
pub fn start(cache: &Path) -> Result<()> {
    if !cfg!(debug_assertions) {
        to_file(cache)?;
    }
    let wanted = std::env::var("SKULLTAPE_LOG")
        .ok()
        .and_then(|w| w.parse().ok());
    let filter = wanted.unwrap_or_else(|| Targets::new().with_default(LevelFilter::INFO));
    let time = ChronoLocal::new("%Y-%m-%d %H:%M:%S%.3f".into());
    let lines = layer()
        .with_ansi(false)
        .with_timer(time)
        .with_writer(std::io::stderr);
    tracing_subscriber::registry()
        .with(lines)
        .with(filter)
        .try_init()?;
    Ok(())
}

pub fn file(cache: &Path) -> PathBuf {
    cache.join("skulltape.log")
}

pub fn old_file(cache: &Path) -> PathBuf {
    file(cache).with_extension("old.log")
}

/// All of stderr, because a window app has no console, and a panic is printed there too.
fn to_file(cache: &Path) -> Result<()> {
    fs::create_dir_all(cache)?;
    // The last run may be the one that went wrong.
    let _ = fs::rename(file(cache), old_file(cache));
    let handle = File::create(file(cache))?.into_raw_handle();
    // SAFETY: the handle is valid and stays open until the process ends.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, handle as _) };
    Ok(())
}
