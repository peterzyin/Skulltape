//! How the app talks to `skulltape-rec.exe`: one JSON object per line. Commands go to its stdin,
//! events come from its stdout, free-form logging goes to stderr. When stdin closes (the app quit or
//! crashed) the recorder finishes its file and exits.
use crate::keys::{KeyAction, KeyEvent, KeyLabel};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Always the first line, sent once.
    Start(Box<Config>),
    /// Continue in a new file from the next keyframe. Answered by one `FileClosed`, in order.
    Split,
    /// Finish the file, send `Stopped`, exit with code 0.
    Stop,
    /// The player's keys turned out to be other ones than `Config::keys` says.
    Keys(Keys),
    /// Whether the player is in the game, and not in a menu, the chat or the console, as CS2 said at `at`.
    /// Until this is said for the first time, no key is written down.
    Playing { at: u64, playing: bool },
    /// CS2 said at `at` that the player's own weapon was fired, so CS2 is getting their input.
    Shot { at: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// Work folder for the files of this session. The recorder creates it.
    pub out_dir: PathBuf,
    /// OBS window string, `title:class:exe`. Matched by exe.
    pub window: String,
    pub game_exe: String,
    /// Programs for the voice track; the first that runs is recorded. Empty for a silent track.
    pub voice_exes: Vec<String>,
    /// Windows device id, `default`, or none for a silent track.
    pub mic_device: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub max_bitrate_kbps: u32,
    pub encoder: String,
    pub stretch: bool,
    /// What to write into `KEYS_FILE`. `None` leaves the keyboard and the mouse alone.
    pub keys: Option<Keys>,
}

/// A physical key, wherever its letter is on this keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    /// Scan code, with 0xE000 added for the keys that Windows marks as extended.
    Scan(u16),
    /// 1 is left, 2 right, 3 the wheel, 4 and 5 are on the side.
    Mouse(u8),
    WheelUp,
    WheelDown,
}

/// The keys that mean something. Every other key is dropped where it is read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    pub actions: Vec<(Key, KeyAction)>,
    /// They open the chat, so nothing is written down until it is closed.
    pub chat: Vec<Key>,
    pub console: Vec<Key>,
    /// Not used by the recorder, only passed on.
    pub labels: Vec<KeyLabel>,
}

/// In `Config::out_dir`, one `KeyLine` per line, for the whole session.
pub const KEYS_FILE: &str = "keys.jsonl";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeyLine {
    Event(KeyEvent),
    /// What the keys are called from here on.
    Labels {
        labels: Vec<KeyLabel>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceState {
    /// Delivering audio or picture. Silence from a working source is still `Ok`.
    Ok,
    /// The app or device is not there. Normal for the voice app.
    Missing,
    /// It is there but capture fails.
    Failed,
    /// Switched off in the settings.
    Off,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The first keyframe is in the file. `started_at` is its wall clock.
    Started {
        file: PathBuf,
        started_at: u64,
        encoder: String,
    },
    /// `file` is complete and can be read; recording goes on in `next`.
    FileClosed {
        file: PathBuf,
        next: PathBuf,
        next_started_at: u64,
    },
    /// About every 2 s, and at once when a state changes.
    Health(Health),
    /// The last file is complete.
    Stopped { file: PathBuf },
    /// Recording is over and the process will exit with a code other than 0. One plain sentence.
    Failed { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Health {
    pub picture: SourceState,
    /// Size of the captured window, 0 x 0 when there is none.
    pub window: (u32, u32),
    pub game: SourceState,
    pub voice: SourceState,
    pub mic: SourceState,
    /// `Failed` when the player shoots and yet Windows hands us no input.
    #[serde(default = "off")]
    pub keys: SourceState,
    /// Loudest sample since the last report for game, voice, mic. 0.0 is digital silence.
    pub peaks: [f32; 3],
    /// Totals since the start.
    pub frames: u64,
    pub late_frames: u64,
    pub skipped_frames: u64,
}

fn off() -> SourceState {
    SourceState::Off
}
