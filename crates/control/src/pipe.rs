//! A named pipe for the current user on this PC. No port, nothing on the network.
use anyhow::{bail, ensure, Context, Result};
use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Path, PathBuf},
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, LocalFree, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
        },
        GetTokenInformation, TokenUser, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    },
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
    },
    System::{
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        },
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

/// The folder with settings.json: `SKULLTAPE_HOME`, or the one in the app-data folder.
pub fn home() -> Option<PathBuf> {
    match std::env::var_os("SKULLTAPE_HOME") {
        Some(home) => Some(home.into()),
        None => std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Skulltape")),
    }
}

/// Each settings folder has a pipe of its own, so that a test never talks to the user's app.
pub fn pipe_name(home: &Path) -> String {
    let full = std::path::absolute(home).unwrap_or_else(|_| home.into());
    // Windows ignores case, and `components` drops a slash at the end.
    let full = full
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .to_lowercase();
    // FNV-1a: std's hasher may change between Rust versions.
    let hash = full.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!(r"\\.\pipe\skulltape-{hash:016x}")
}

/// One end waiting for a client. `first` fails if the name is taken.
pub fn create(name: &str, first: bool) -> Result<File> {
    let user = current_user()?;
    // Owned by and open to this user only.
    let security = wide(&format!("O:{user}D:P(A;;GA;;;{user})"));
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: the text ends in a zero, and the descriptor is freed below.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            security.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error())
            .context("the pipe's access rights could not be made");
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let open = PIPE_ACCESS_DUPLEX
        | if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
    let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    // SAFETY: the name ends in a zero and the attributes live until the call returns.
    let handle = unsafe {
        CreateNamedPipeW(
            wide(name).as_ptr(),
            open,
            mode,
            PIPE_UNLIMITED_INSTANCES,
            65_536,
            65_536,
            0,
            &attributes,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: Windows allocated it with LocalAlloc.
    unsafe { LocalFree(descriptor) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(error).with_context(|| format!("{name} could not be opened"));
    }
    // SAFETY: a new handle that nothing else owns.
    Ok(unsafe { File::from_raw_handle(handle) })
}

/// Blocks until a client opens this end.
pub fn wait_for_client(pipe: &File) -> io::Result<()> {
    // SAFETY: the handle is open, and it was made for blocking calls.
    if unsafe { ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) } == 0 {
        let error = io::Error::last_os_error();
        // It came between creating and waiting.
        if error.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32) {
            return Err(error);
        }
    }
    Ok(())
}

/// `Ok(None)` if nobody serves the pipe.
pub fn open(name: &str) -> Result<Option<File>> {
    let started = Instant::now();
    loop {
        // The server may learn who we are, but not act as us.
        match OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(name)
        {
            Ok(pipe) => {
                ensure!(
                    owner(&pipe)? == current_user()?,
                    "Another user of this PC has taken the name of Skulltape's connection."
                );
                return Ok(Some(pipe));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                ensure!(
                    started.elapsed() < Duration::from_secs(5),
                    "Skulltape is busy with other requests. Try again."
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(e).context("Skulltape does not accept the connection"),
        }
    }
}

/// The user's id as text, `S-1-5-21-...`.
fn current_user() -> Result<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: the process handle is always valid, and the token is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error()).context("the current user is unknown");
    }
    // The answer is a TOKEN_USER and the id behind it; u64 gives it the alignment it needs.
    let mut buffer = [0u64; 32];
    let mut length = 0;
    // SAFETY: the buffer is as long as stated.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: opened above.
    unsafe { CloseHandle(token) };
    if ok == 0 {
        return Err(error).context("the current user is unknown");
    }
    // SAFETY: Windows filled the buffer with a TOKEN_USER, whose id points into the same buffer.
    sid_text(unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid })
}

fn owner(pipe: &File) -> Result<String> {
    let mut sid: PSID = null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: the handle is open; `sid` points into the descriptor, which is freed after its last use.
    let failed = unsafe {
        GetSecurityInfo(
            pipe.as_raw_handle(),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut sid,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if failed != 0 {
        bail!("the owner of Skulltape's connection is unknown");
    }
    let text = sid_text(sid);
    // SAFETY: Windows allocated it with LocalAlloc.
    unsafe { LocalFree(descriptor) };
    text
}

fn sid_text(sid: PSID) -> Result<String> {
    let mut text = null_mut();
    // SAFETY: callers pass a valid id. The text ends in a zero and is freed once.
    unsafe {
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(io::Error::last_os_error()).context("a user id could not be read");
        }
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(out)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pipe_per_settings_folder() {
        let name = |p: &str| pipe_name(Path::new(p));
        assert_eq!(name(r"C:\Some Where\rc"), name(r"c:\some where\RC\"));
        assert_ne!(name(r"C:\a"), name(r"C:\b"));
        // The CLI and the app may be different builds.
        assert_eq!(name(r"C:\a"), r"\\.\pipe\skulltape-7f89de91ebb8dc77");
    }

    #[test]
    fn the_pipe_belongs_to_the_user_and_its_name_is_taken_once() {
        let name =
            pipe_name(&std::env::temp_dir().join(format!("skulltape-pipe-{}", std::process::id())));
        assert!(open(&name).unwrap().is_none());
        let server = create(&name, true).unwrap();
        assert!(create(&name, true).is_err());
        assert_eq!(owner(&server).unwrap(), current_user().unwrap());
        assert!(open(&name).unwrap().is_some());
    }
}
