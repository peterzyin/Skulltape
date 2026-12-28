//! Types shared by every part of Skulltape. The UI's TypeScript types are generated from here
//! (`cargo test -p skulltape-types` rewrites ui/src/lib/bindings/), so the two cannot drift.
pub mod effects;
pub mod keys;
pub mod recorder;
pub mod theme;

use effects::Effects;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use theme::Theme;
use ts_rs::TS;

/// Wall-clock milliseconds. Every `*_at` field uses this clock; every `*_ms` field is a length or an
/// offset inside a file.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Track {
    Game,
    /// The voice app, whichever it is.
    #[serde(alias = "discord")]
    Voice,
    Mic,
}

impl Track {
    pub const ALL: [Track; 3] = [Track::Game, Track::Voice, Track::Mic];
    /// Position among the file's audio streams. Stream 0 is the full mix.
    pub fn stream(self) -> usize {
        match self {
            Track::Game => 1,
            Track::Voice => 2,
            Track::Mic => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Kill {
    #[ts(type = "number")]
    pub at: u64,
    /// GSI name without `weapon_`, for example `ak47`. Empty if unknown.
    pub weapon: String,
    pub headshot: bool,
}

/// How a track sounds in this clip. Kept per clip, never written into the clip file.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrackMix {
    pub track: Track,
    pub on: bool,
    /// Linear gain, 0.0 to 2.0; 1.0 leaves the level alone.
    pub gain: f32,
}

pub fn default_mix() -> Vec<TrackMix> {
    Track::ALL
        .iter()
        .map(|&track| TrackMix {
            track,
            on: true,
            gain: 1.0,
        })
        .collect()
}

/// Offsets inside a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Span {
    #[ts(type = "number")]
    pub start_ms: u64,
    #[ts(type = "number")]
    pub end_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Clip {
    /// Stable, unique, safe in a URL and a file name.
    pub id: String,
    pub match_id: String,
    /// What the user calls it. `None` shows the map and the round.
    pub name: Option<String>,
    /// GSI map name, for example `de_mirage`.
    pub map: String,
    /// 1-based.
    pub round: u32,
    pub kills: Vec<Kill>,
    /// Kills credited after death or during a gap in the game data. They count, but nobody knows when they happened.
    pub late_kills: u32,
    /// Wall clock of the first frame, so a kill sits at `kill.at - started_at`.
    #[ts(type = "number")]
    pub started_at: u64,
    #[ts(type = "number")]
    pub duration_ms: u64,
    #[ts(type = "number")]
    pub bytes: u64,
    pub file: PathBuf,
    pub thumbnail: Option<PathBuf>,
    /// Full recording of the round. Gone after the retention period.
    pub round_file: Option<PathBuf>,
    /// Wall clock of the round file's first frame.
    #[ts(type = "number | null")]
    pub round_started_at: Option<u64>,
    #[ts(type = "number | null")]
    pub round_duration_ms: Option<u64>,
    #[serde(alias = "favourite")]
    pub favorite: bool,
    /// Kept with the hotkey.
    pub kept: bool,
    /// Marks inside the clip file. Applied on export only.
    pub trim: Option<Span>,
    pub mix: Vec<TrackMix>,
    /// Drawn on export only. `None` exports the recording as it is.
    pub effects: Option<Effects>,
    /// A `KeyLog`, if keys were recorded.
    pub keys: Option<PathBuf>,
}

impl Clip {
    pub fn kill_count(&self) -> u32 {
        self.kills.len() as u32 + self.late_kills
    }

    pub fn headshots(&self) -> usize {
        self.kills.iter().filter(|k| k.headshot).count()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum MatchResult {
    Win,
    Loss,
    Tie,
    Unfinished,
}

/// The player's own totals in a match, as on CS2's scoreboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MatchStats {
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub mvps: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Match {
    pub id: String,
    pub map: String,
    /// GSI mode: competitive, premier, casual, scrimcomp2v2.
    pub mode: String,
    #[ts(type = "number")]
    pub started_at: u64,
    /// Own team first.
    pub score: Option<(u32, u32)>,
    pub result: MatchResult,
    /// `None` for matches from before Skulltape kept them.
    pub stats: Option<MatchStats>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MatchGroup {
    #[serde(rename = "match")]
    pub info: Match,
    /// By round.
    pub clips: Vec<Clip>,
}

/// Only the given fields change.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export, optional_fields)]
pub struct ClipPatch {
    /// `Some(None)` takes the name away. It is saved as `tidy_name` gives it back.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[ts(as = "Option<Option<String>>", optional)]
    pub name: Option<Option<String>>,
    pub favorite: Option<bool>,
    pub mix: Option<Vec<TrackMix>>,
    /// `Some(None)` clears the trim.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[ts(as = "Option<Option<Span>>", optional)]
    pub trim: Option<Option<Span>>,
    /// `Some(None)` takes all effects away.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    #[ts(as = "Option<Option<Effects>>", optional)]
    pub effects: Option<Option<Effects>>,
}

/// Tells "field missing" from "field is null".
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// What the player needs. The video's own audio is never used: each track is a separate WAV file
/// whose sample 0 is the video's first frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Playback {
    pub video: PathBuf,
    #[ts(type = "number")]
    pub duration_ms: u64,
    /// Wall clock of the first frame.
    #[ts(type = "number")]
    pub started_at: u64,
    pub tracks: Vec<PlaybackTrack>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaybackTrack {
    pub track: Track,
    pub file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExportRequest {
    pub clip_id: String,
    /// Re-encoded to stay under this size. `None` copies the video as it is.
    pub limit_mb: Option<u32>,
    pub mix: Vec<TrackMix>,
    pub trim: Option<Span>,
    /// Drawn into the new file. `None`, or nothing switched on, leaves the picture alone.
    #[serde(default)]
    pub effects: Option<Effects>,
    /// Also put the finished file on the clipboard.
    pub copy: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExportResult {
    pub file: PathBuf,
    #[ts(type = "number")]
    pub bytes: u64,
}

/// One clip in a montage. What is set here counts only there: the clip itself stays as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MontagePart {
    /// Unique in its montage, because a clip may be in it twice.
    pub id: u32,
    pub clip_id: String,
    /// Offsets in the clip file, as in `Clip`.
    pub trim: Option<Span>,
    pub mix: Vec<TrackMix>,
    pub effects: Option<Effects>,
}

/// Several clips in one timeline, which play and export as one video.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Montage {
    /// Stable, unique, safe in a file name. Empty for one that was never saved.
    pub id: String,
    pub name: String,
    #[ts(type = "number")]
    pub created_at: u64,
    /// In the order they play. Never empty.
    pub parts: Vec<MontagePart>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MontageExport {
    /// As the window shows it, saved or not.
    pub montage: Montage,
    /// Stays under this size. `None` is high quality.
    pub limit_mb: Option<u32>,
    /// Also put the finished file on the clipboard.
    pub copy: bool,
}

/// Event `export-progress`, 0.0 to 1.0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExportProgress {
    /// Or the id of a montage.
    pub clip_id: String,
    pub done: f32,
}

/// Event `update`, and the answer to `get_update`: a newer version that can be installed now, or null.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateOffer {
    pub version: String,
    /// 0.0 to 1.0 while it is downloaded, else null.
    pub progress: Option<f32>,
    /// It has to wait for an export.
    pub exporting: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum RecordingState {
    /// CS2 is not running.
    Waiting,
    Starting,
    Recording,
    /// Switched off in the tray.
    Paused,
    /// CS2 is running but we cannot record; `warnings` says why.
    Failed,
}

/// Something the user should know now. One per `code`; it goes away when fixed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Warning {
    /// Stable kebab-case key, for example `no-picture`.
    pub code: String,
    /// One plain sentence for the user, with what to do.
    pub message: String,
}

/// Event `status`, and the answer to `get_status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Status {
    pub state: RecordingState,
    pub map: Option<String>,
    pub round: Option<u32>,
    /// The match that is being played. `None` once it was left.
    pub match_id: Option<String>,
    pub kills: u32,
    /// The hotkey was pressed this round.
    pub keeping: bool,
    /// Name of the voice app being recorded, or that would be. `None` while none is running.
    pub voice_app: Option<String>,
    pub encoder: Option<String>,
    pub warnings: Vec<Warning>,
    #[ts(type = "number")]
    pub used_bytes: u64,
    #[ts(type = "number")]
    pub free_bytes: u64,
}

/// What the hotkey did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Kept {
    /// The round that will become a clip. `None` if there was nothing to save.
    pub round: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Settings {
    /// First-run setup is finished. Until then nothing is recorded and nothing is written to the CS2 folder.
    pub onboarded: bool,
    pub folder: PathBuf,
    /// CS2's `game/csgo` folder, when it cannot be found through Steam.
    pub cs2_folder: Option<PathBuf>,
    /// Whose sound goes on the voice track: `auto` for the first of `VOICE_APPS` that runs, `none`, or a
    /// program such as `Discord.exe`.
    pub voice_app: String,
    /// Delete the oldest clips beyond this. `None` keeps everything.
    pub limit_gb: Option<u32>,
    pub keep_rounds_days: u32,
    pub min_kills: u32,
    pub before_ms: u32,
    pub after_ms: u32,
    pub record_mic: bool,
    /// Windows device id, or `default`.
    pub mic_device: String,
    /// Write down movement and mouse buttons while CS2 is in front, for the key overlay.
    pub record_keys: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub max_bitrate_kbps: u32,
    /// `auto`, `nvenc`, `amf`, `qsv` or `x264`.
    pub encoder: String,
    /// Fill the frame when the game is 4:3, instead of black bars.
    pub stretch: bool,
    /// Tauri accelerator, for example `Ctrl+Shift+F9`. Empty turns it off.
    pub keep_hotkey: String,
    /// Say over CS2 what the hotkey did.
    pub hotkey_note: bool,
    /// Where exports and copies go. `None` is `exports` in `folder`.
    pub export_folder: Option<PathBuf>,
    /// Size limit of a copy made for sharing.
    pub share_limit_mb: u32,
    pub start_with_windows: bool,
    /// Ask a few times a day whether there is a newer version. Off makes no request at all.
    pub check_updates: bool,
    /// Windows notification after CS2 closes: how many clips were made, or why there are none.
    pub notify: bool,
    /// Other programs on this PC, such as `skulltape-cli` and AI agents, may use the library.
    pub agent_control: bool,
    /// The name of one of `theme::THEMES`, or `theme::CUSTOM`.
    pub theme: String,
    /// The user's own colors, kept while another theme is in use.
    pub custom_theme: Theme,
    /// The key overlay that new clips start with, if their keys were recorded.
    pub new_clip_keys: Option<effects::Keys>,
}

impl Settings {
    pub fn exports(&self) -> PathBuf {
        self.export_folder
            .clone()
            .unwrap_or_else(|| self.folder.join("exports"))
    }

    /// Programs whose sound may go on the voice track, best first.
    pub fn voice_exes(&self) -> Vec<String> {
        match self.voice_app.as_str() {
            "none" => vec![],
            "auto" => VOICE_APPS.iter().map(|(exe, _)| exe.to_string()).collect(),
            exe => vec![exe.into()],
        }
    }
}

/// Voice apps we know, by program and name. To support another one, add a line.
pub const VOICE_APPS: [(&str, &str); 6] = [
    ("Discord.exe", "Discord"),
    ("DiscordPTB.exe", "Discord PTB"),
    ("DiscordCanary.exe", "Discord Canary"),
    ("TeamSpeak.exe", "TeamSpeak"),
    ("ts3client_win64.exe", "TeamSpeak 3"),
    ("mumble.exe", "Mumble"),
];

/// `Mumble` for `mumble.exe`; an unknown program without its `.exe`.
pub fn voice_name(exe: &str) -> String {
    let known = VOICE_APPS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(exe));
    match known {
        Some((_, name)) => name.to_string(),
        None => exe.strip_suffix(".exe").unwrap_or(exe).into(),
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            folder: default_folder(),
            cs2_folder: None,
            voice_app: "auto".into(),
            limit_gb: None,
            keep_rounds_days: 7,
            min_kills: 1,
            before_ms: 6000,
            after_ms: 4000,
            record_mic: true,
            mic_device: "default".into(),
            record_keys: false,
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_kbps: 30_000,
            max_bitrate_kbps: 50_000,
            encoder: "auto".into(),
            stretch: false,
            keep_hotkey: "Ctrl+Shift+F9".into(),
            hotkey_note: true,
            export_folder: None,
            share_limit_mb: 10,
            start_with_windows: true,
            check_updates: true,
            notify: true,
            agent_control: false,
            theme: theme::THEMES[0].0.into(),
            custom_theme: Theme::default(),
            new_clip_keys: None,
        }
    }
}

/// Only the fallback: `library::load_settings` suggests the roomiest internal drive on a new PC.
pub fn default_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
        .join("Videos")
        .join("Skulltape")
}

/// What first-run setup and the settings show about this PC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SystemCheck {
    /// CS2's `game/csgo` folder, if it was found.
    pub cs2_folder: Option<PathBuf>,
    pub cs2_running: bool,
    /// Usable encoders, best first: `nvenc`, `amf`, `qsv`, `x264`.
    pub encoders: Vec<String>,
    /// Voice apps we know, in the order of `VOICE_APPS`.
    pub voice_apps: Vec<VoiceApp>,
    pub mics: Vec<AudioDevice>,
    /// Internal drives, roomiest first.
    pub drives: Vec<Drive>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VoiceApp {
    pub exe: String,
    pub name: String,
    pub running: bool,
}

/// One stretch of recording, from the start of the recorder to its end. Kept on this PC only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct SessionStats {
    #[ts(type = "number")]
    pub started_at: u64,
    #[ts(type = "number")]
    pub duration_ms: u64,
    pub encoder: String,
    #[ts(type = "number")]
    pub frames: u64,
    /// Drawn too late, because the graphics card was busy.
    #[ts(type = "number")]
    pub late_frames: u64,
    /// Lost, because the encoder was too slow.
    #[ts(type = "number")]
    pub skipped_frames: u64,
    pub rounds: u32,
    pub clips: u32,
    /// Longest time from the end of a round's file to its finished clip.
    #[ts(type = "number")]
    pub slowest_clip_ms: u64,
    /// Codes of the warnings shown.
    pub warnings: Vec<String>,
    /// The recorder ended by itself.
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Drive {
    /// Suggested recording folder on this drive.
    pub folder: PathBuf,
    #[ts(type = "number")]
    pub free_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
}

/// `Mirage`, `Dust II`: map names as players say them.
pub fn map_title(map: &str) -> String {
    let base = map.rsplit('/').next().unwrap_or(map);
    let name = base
        .split_once('_')
        .filter(|(p, _)| matches!(*p, "de" | "cs" | "ar" | "dz"))
        .map_or(base, |(_, n)| n);
    if name.eq_ignore_ascii_case("dust2") {
        return "Dust II".into();
    }
    name.split('_')
        .map(|w| {
            w.chars().next().map_or(String::new(), |c| {
                c.to_uppercase()
                    .chain(w.chars().skip(1))
                    .collect::<String>()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The longest name of a clip or a montage, in characters.
pub const LONGEST_NAME: usize = 80;

/// A name as it is saved: one line, without spaces around it and not too long. `None` if nothing is left.
pub fn tidy_name(name: &str) -> Option<String> {
    let line: String = name.chars().filter(|c| !c.is_control()).collect();
    let short: String = line.trim().chars().take(LONGEST_NAME).collect();
    Some(short.trim_end().to_owned()).filter(|name| !name.is_empty())
}

pub fn kills_title(n: u32) -> String {
    if n == 5 {
        "Ace".into()
    } else {
        format!("{n}K")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(map_title("de_mirage"), "Mirage");
        assert_eq!(map_title("de_dust2"), "Dust II");
        assert_eq!(map_title("workshop/123/de_new_map"), "New Map");
        assert_eq!(
            (kills_title(3), kills_title(5)),
            ("3K".into(), "Ace".into())
        );
    }

    #[test]
    fn names_are_tidied() {
        let tidy = |name: &str| tidy_name(name).unwrap_or_default();
        assert_eq!(tidy("  Ace with\r\n one\u{7} HP\t"), "Ace with one HP");
        assert_eq!(tidy("Über 1v5 🔥"), "Über 1v5 🔥");
        assert_eq!(tidy(&"é".repeat(100)), "é".repeat(LONGEST_NAME));
        // Not a space at the end where it was cut off.
        assert_eq!(tidy(&format!("{} b", "a".repeat(79))), "a".repeat(79));
        assert_eq!(["", "  ", "\n\u{0}"].map(tidy_name), [None, None, None]);
    }

    #[test]
    fn a_patch_tells_missing_from_null() {
        let name = |s: &str| serde_json::from_str::<ClipPatch>(s).unwrap().name;
        assert_eq!(name("{}"), None);
        assert_eq!(name(r#"{"name":null}"#), Some(None));
        assert_eq!(name(r#"{"name":"Ace"}"#), Some(Some("Ace".into())));
        let p = |s: &str| serde_json::from_str::<ClipPatch>(s).unwrap().trim;
        assert_eq!(p("{}"), None);
        assert_eq!(p(r#"{"trim":null}"#), Some(None));
        assert_eq!(
            p(r#"{"trim":{"startMs":1,"endMs":2}}"#),
            Some(Some(Span {
                start_ms: 1,
                end_ms: 2
            }))
        );
    }

    #[test]
    fn old_settings_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"minKills":2,"gone":1}"#).unwrap();
        assert_eq!((s.min_kills, s.share_limit_mb), (2, 10));
    }

    #[test]
    fn clips_from_before_the_american_spelling_still_load() {
        let clip: Clip = serde_json::from_str(
            r##"{"id":"a","matchId":"m","name":null,"map":"de_nuke","round":1,"kills":[],"lateKills":0,"startedAt":0,
            "durationMs":0,"bytes":0,"file":"a.mp4","thumbnail":null,"roundFile":null,"roundStartedAt":null,
            "roundDurationMs":null,"favourite":true,"kept":false,"trim":null,"mix":[],"keys":null,
            "effects":{"flash":{"colour":"#ff8800"},"colour":{"on":true,"contrast":12}}}"##,
        )
        .unwrap();
        let effects = clip.effects.unwrap();
        assert!(clip.favorite && effects.color.on);
        assert_eq!(
            (effects.color.contrast, effects.flash.color.as_str()),
            (12.0, "#ff8800")
        );
    }

    #[test]
    fn voice_apps() {
        let with = |voice_app: &str| Settings {
            voice_app: voice_app.into(),
            ..Settings::default()
        };
        assert_eq!(with("auto").voice_exes().len(), VOICE_APPS.len());
        assert_eq!(with("none").voice_exes(), Vec::<String>::new());
        assert_eq!(with("Vesktop.exe").voice_exes(), ["Vesktop.exe"]);
        assert_eq!(voice_name("MUMBLE.EXE"), "Mumble");
        assert_eq!(voice_name("Vesktop.exe"), "Vesktop");
    }
}
