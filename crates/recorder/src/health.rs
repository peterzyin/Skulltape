//! Says whether picture and sound really arrive, so that the app can warn while the match runs
//! instead of leaving the user with black or silent clips.
use crate::{appaudio, obs};
use anyhow::Result;
use skulltape_recorder::input;
use skulltape_types::recorder::{Config, Health, SourceState};
use std::{
    sync::atomic::Ordering::Relaxed,
    time::{Duration, Instant},
};
use wasapi::{DeviceEnumerator, DeviceState, Direction, Role};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM},
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
        IsWindowVisible,
    },
};

const REPORT_EVERY: Duration = Duration::from_secs(2);
/// OBS looks for a new window once a second, then needs a moment for the first picture.
const PICTURE_GRACE: Duration = Duration::from_millis(2500);
const MIC_GRACE: Duration = Duration::from_secs(1);

pub struct Monitor {
    game_exe: String,
    records_voice: bool,
    records_keys: bool,
    mic_device: Option<String>,
    fps: u32,
    window: HWND,
    /// Last time there was nothing to complain about: no picture expected, or one there.
    picture_fine: Instant,
    picture: SourceState,
    mic_packets: u64,
    mic_heard: Instant,
    last: Option<(Health, Instant)>,
}

impl Monitor {
    pub fn new(config: &Config) -> Self {
        let _ = wasapi::initialize_mta(); // for the mic lookup, on this thread
        Self {
            game_exe: config.game_exe.clone(),
            records_voice: !config.voice_exes.is_empty(),
            records_keys: config.keys.is_some(),
            mic_device: config.mic_device.clone(),
            fps: config.fps,
            window: std::ptr::null_mut(),
            picture_fine: Instant::now(),
            picture: SourceState::Missing,
            mic_packets: 0,
            mic_heard: Instant::now(),
            last: None,
        }
    }

    /// A report, if one is due or a state has changed.
    pub fn check(&mut self, recorder: &obs::Recorder) -> Result<Option<Health>> {
        let window = self.check_picture(recorder.window_size()?);
        let mic = self.check_mic();
        let [game, mut voice] = *appaudio::STATES.lock().unwrap();
        if !self.records_voice {
            voice = SourceState::Off;
        }
        let keys = match (self.records_keys, input::UNSEEN.load(Relaxed)) {
            (false, _) => SourceState::Off,
            (true, false) => SourceState::Ok,
            (true, true) => SourceState::Failed,
        };
        let states = (self.picture, window, game, voice, mic, keys);
        let same = |h: &Health| (h.picture, h.window, h.game, h.voice, h.mic, h.keys) == states;
        if self
            .last
            .as_ref()
            .is_some_and(|(h, sent)| same(h) && sent.elapsed() < REPORT_EVERY)
        {
            return Ok(None);
        }
        let frames = recorder.frames()?;
        let health = Health {
            picture: self.picture,
            window,
            game,
            voice,
            mic,
            keys,
            peaks: std::array::from_fn(|i| f32::from_bits(obs::PEAKS[i].swap(0, Relaxed))),
            frames: frames.encoded.into(),
            late_frames: frames.late.into(),
            skipped_frames: frames.skipped.into(),
        };
        self.last = Some((health.clone(), Instant::now()));
        Ok(Some(health))
    }

    /// Updates `picture` and returns the size to report: 0 x 0 when missing or minimised.
    fn check_picture(&mut self, size: (u32, u32)) -> (u32, u32) {
        // SAFETY: these accept any value, also the handle of a window that is gone.
        let usable = unsafe { IsWindow(self.window) != 0 && IsWindowVisible(self.window) != 0 };
        if !usable {
            self.window = find_window(&self.game_exe);
        }
        if self.window.is_null() {
            self.picture = SourceState::Missing;
        } else if unsafe { IsIconic(self.window) } != 0 {
            self.picture = SourceState::Failed;
        } else if size.0 == 0 {
            if self.picture_fine.elapsed() > PICTURE_GRACE {
                self.picture = SourceState::Failed;
            }
            return size;
        } else {
            // The lower limit on the way back keeps the state from flickering.
            let limit = obs::still_limit(self.fps)
                / if self.picture == SourceState::Failed {
                    2
                } else {
                    1
                };
            let frozen = obs::STILL.load(Relaxed) >= limit;
            self.picture = if frozen {
                SourceState::Failed
            } else {
                SourceState::Ok
            };
            self.picture_fine = Instant::now();
            return size;
        }
        // A picture that stands still is expected here and must not count once the window is back.
        obs::STILL.store(0, Relaxed);
        self.picture_fine = Instant::now();
        (0, 0)
    }

    fn check_mic(&mut self) -> SourceState {
        let Some(device) = &self.mic_device else {
            return SourceState::Off;
        };
        let packets = obs::MIC_PACKETS.load(Relaxed);
        if packets != self.mic_packets {
            self.mic_packets = packets;
            self.mic_heard = Instant::now();
        }
        if self.mic_heard.elapsed() < MIC_GRACE {
            SourceState::Ok
        } else if mic_exists(device) {
            SourceState::Failed
        } else {
            SourceState::Missing
        }
    }
}

fn mic_exists(id: &str) -> bool {
    let Ok(devices) = DeviceEnumerator::new() else {
        return false;
    };
    if id == "default" {
        // The role OBS uses.
        return devices
            .get_default_device_for_role(Direction::Capture, Role::Communications)
            .is_ok();
    }
    devices
        .get_device(id)
        .and_then(|d| d.get_state())
        .is_ok_and(|s| matches!(s, DeviceState::Active))
}

struct Search<'a> {
    exe: &'a str,
    found: HWND,
}

/// The visible window of the game, as OBS picks it, or null.
fn find_window(exe: &str) -> HWND {
    let mut search = Search {
        exe,
        found: std::ptr::null_mut(),
    };
    // SAFETY: `visit` runs only during this call, while `search` is alive.
    unsafe { EnumWindows(Some(visit), &raw mut search as LPARAM) };
    search.found
}

unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> i32 {
    let search = &mut *(search as *mut Search);
    if IsWindowVisible(window) != 0 && exe_name(window).eq_ignore_ascii_case(search.exe) {
        search.found = window;
        return 0; // stop looking
    }
    1
}

/// Tells whether the window in front is the game's.
pub fn game_in_front(config: &Config) -> impl FnMut() -> bool + Send {
    let exe = config.game_exe.clone();
    // Its program is only looked up when another window comes to the front.
    let (mut last, mut is_game) = (0, false);
    move || {
        // SAFETY: these take any window, also one that is gone.
        unsafe {
            let window = GetForegroundWindow();
            if window as usize != last {
                last = window as usize;
                is_game = !window.is_null() && exe_name(window).eq_ignore_ascii_case(&exe);
            }
        }
        is_game
    }
}

/// The file name of the program a window belongs to.
unsafe fn exe_name(window: HWND) -> String {
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return String::new();
    }
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length) != 0;
    CloseHandle(process);
    let path = String::from_utf16_lossy(&path[..if ok { length as usize } else { 0 }]);
    path.rsplit('\\').next().unwrap_or_default().to_owned()
}
