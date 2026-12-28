//! The drives of this PC: which can hold recordings and how much room they have.
use skulltape_types::Drive;
use std::{
    fs,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
    System::{
        Ioctl::{
            PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY,
            STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
        },
        IO::DeviceIoControl,
    },
};

/// `GetDriveTypeW` for a disk that is not a stick, a share, an optical or a RAM drive.
const DRIVE_FIXED: u32 = 3;
/// `STORAGE_BUS_TYPE` of disks that are plugged in from outside: 1394, USB, SD card.
const EXTERNAL_BUSES: [i32; 3] = [4, 7, 12];

/// Internal drives the user can record to, roomiest first. Leaves no files behind.
pub fn drives() -> Vec<Drive> {
    let windows = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    // SAFETY: takes nothing.
    let mask = unsafe { GetLogicalDrives() };
    let mut drives: Vec<Drive> = (b'A'..=b'Z')
        .filter(|letter| mask & (1 << (letter - b'A')) != 0)
        .filter_map(|letter| {
            let volume = format!("{}:", letter as char);
            let folder = if volume.eq_ignore_ascii_case(&windows) {
                // The root of the Windows drive is no place for a user's files.
                PathBuf::from(std::env::var_os("USERPROFILE")?)
                    .join("Videos")
                    .join("Skulltape")
            } else if internal(&volume) {
                PathBuf::from(format!("{volume}\\Skulltape"))
            } else {
                return None;
            };
            writable(&folder).then(|| Drive {
                free_bytes: free_bytes(&folder),
                folder,
            })
        })
        .collect();
    drives.sort_by(|a, b| {
        b.free_bytes
            .cmp(&a.free_bytes)
            .then_with(|| a.folder.cmp(&b.folder))
    });
    drives
}

/// USB hard disks also count as fixed, so the bus is asked too. Cloud and RAM drives do not answer.
fn internal(volume: &str) -> bool {
    let root = wide(Path::new(&format!("{volume}\\")));
    // SAFETY: the path ends in zero.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return false;
    }
    // No access rights are needed, or given, to ask what a volume is.
    let Ok(device) = fs::OpenOptions::new()
        .access_mode(0)
        .open(format!(r"\\.\{volume}"))
    else {
        return false;
    };
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // SAFETY: plain data for which all zeros is valid.
    let mut answer: STORAGE_DEVICE_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let mut written = 0;
    // SAFETY: both buffers are given with their own sizes and outlive the call.
    let ok = unsafe {
        DeviceIoControl(
            device.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of_val(&query) as u32,
            (&raw mut answer).cast(),
            size_of_val(&answer) as u32,
            &mut written,
            std::ptr::null_mut(),
        )
    };
    ok != 0 && !EXTERNAL_BUSES.contains(&answer.BusType)
}

/// Tries it, in the folder or in the nearest one that exists, and takes it all away again.
fn writable(folder: &Path) -> bool {
    let Some(existing) = folder.ancestors().find(|p| p.is_dir()) else {
        return false;
    };
    // A folder first: at the root of a drive a user may make folders but not files.
    let dir = existing.join(format!(".skulltape-test-{}", std::process::id()));
    if fs::create_dir(&dir).is_err() {
        return false;
    }
    let ok = can_write(&dir);
    let _ = fs::remove_dir(&dir);
    ok
}

/// Whether a file can be made in an existing folder.
pub(crate) fn can_write(dir: &Path) -> bool {
    let file = dir.join(format!(".skulltape-test-{}.tmp", std::process::id()));
    let ok = fs::write(&file, b"x").is_ok();
    let _ = fs::remove_file(&file);
    ok
}

pub(crate) fn free_bytes(folder: &Path) -> u64 {
    let wide = wide(folder.ancestors().find(|p| p.is_dir()).unwrap_or(folder));
    let mut free = 0;
    // SAFETY: the path ends in zero, and the unused outputs may be null.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        0
    } else {
        free
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
