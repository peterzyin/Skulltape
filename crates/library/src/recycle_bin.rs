//! The Recycle Bin of Windows.
use anyhow::{ensure, Result};
use std::{os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
    SHFILEOPSTRUCTW,
};

/// Moves a file there. Where a drive has no Recycle Bin, or the file does not fit into it, Windows deletes it.
pub fn recycle(file: &Path) -> Result<()> {
    ensure!(file.is_absolute(), "{} is not absolute", file.display());
    // The shell knows no other separator. It takes a list, and an empty name ends it.
    let from: Vec<u16> = file
        .as_os_str()
        .encode_wide()
        .map(|c| {
            if c == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                c
            }
        })
        .chain([0, 0])
        .collect();
    let mut job = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        ..Default::default()
    };
    // SAFETY: `from` ends with two zeros and outlives the call.
    let code = unsafe { SHFileOperationW(&mut job) };
    ensure!(
        code == 0 && job.fAnyOperationsAborted == 0,
        "could not delete {}; is it in use? ({code:#x})",
        file.display()
    );
    Ok(())
}
