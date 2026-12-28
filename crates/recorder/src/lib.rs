//! The parts of `skulltape-rec.exe` that need no OBS.
pub mod encoder;
pub mod input;
pub mod keys;
pub mod session;

use anyhow::{ensure, Result};
pub use skulltape_types::now_ms;
use skulltape_types::recorder::Config;

/// Diagnostics go to stderr. Not `eprintln!`: it panics once the app at the other end is gone.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{} {}", $crate::now_ms(), format_args!($($arg)*));
    }};
}

/// OBS only says "failure" for these, or fails much later.
pub fn check_config(c: &Config) -> Result<()> {
    let size_ok = |n: u32| (64..=8192).contains(&n) && n.is_multiple_of(2);
    ensure!(
        size_ok(c.width) && size_ok(c.height),
        "The recording cannot be {} x {} pixels.",
        c.width,
        c.height
    );
    ensure!(
        (1..=240).contains(&c.fps),
        "The recording cannot run at {} frames per second.",
        c.fps
    );
    ensure!(
        c.bitrate_kbps > 0 && c.max_bitrate_kbps >= c.bitrate_kbps,
        "The peak bitrate must not be below the average bitrate."
    );
    Ok(())
}
