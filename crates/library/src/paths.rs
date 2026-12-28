//! Where the app's own files are, and the settings file among them.
use crate::{drives::drives, store::write_json};
use anyhow::Result;
use skulltape_types::{
    default_folder, now_ms,
    theme::{self, Theme},
    Settings,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct Paths {
    settings: PathBuf,
    cache: PathBuf,
}

impl Paths {
    /// `SKULLTAPE_HOME`, or the app-data folders. `None` if neither is set.
    pub fn from_env() -> Option<Self> {
        if let Some(home) = std::env::var_os("SKULLTAPE_HOME") {
            return Some(Self::at(Path::new(&home)));
        }
        let folder = |var| std::env::var_os(var).map(|d| PathBuf::from(d).join("Skulltape"));
        Some(Self {
            settings: folder("APPDATA")?.join("settings.json"),
            cache: folder("LOCALAPPDATA")?.join("cache"),
        })
    }

    /// Everything under one folder, as `SKULLTAPE_HOME` does.
    pub fn at(home: &Path) -> Self {
        Self {
            settings: home.join("settings.json"),
            cache: home.join("cache"),
        }
    }

    pub fn cache(&self) -> &Path {
        &self.cache
    }

    /// The user's own effect presets, one file each.
    pub fn presets(&self) -> PathBuf {
        self.settings.with_file_name("presets")
    }
}

/// The saved settings, or the defaults. A file that cannot be understood is kept under another name.
pub fn load_settings(paths: &Paths) -> Settings {
    // On a PC without settings the roomiest drive gets the recordings. A saved folder is never changed.
    let new_pc = || Settings {
        folder: roomiest(),
        ..Settings::default()
    };
    let Ok(text) = fs::read_to_string(&paths.settings).map_err(|e| {
        // Bytes that are not text are as broken as bad JSON.
        if e.kind() == std::io::ErrorKind::InvalidData {
            set_aside(&paths.settings);
        }
    }) else {
        return new_pc();
    };
    // Notepad may save with a byte order mark.
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(s) => sane(s),
        Err(e) => {
            tracing::error!("the settings file cannot be read, so it is set aside: {e}");
            set_aside(&paths.settings);
            new_pc()
        }
    }
}

fn roomiest() -> PathBuf {
    drives()
        .into_iter()
        .next()
        .map_or_else(default_folder, |d| d.folder)
}

fn set_aside(file: &Path) {
    let _ = fs::rename(
        file,
        file.with_file_name(format!("settings.broken-{}.json", now_ms())),
    );
}

pub fn save_settings(paths: &Paths, settings: &Settings) -> Result<()> {
    write_json(&paths.settings, &sane(settings.clone()))
}

fn sane(mut s: Settings) -> Settings {
    let defaults = Settings::default();
    if !s.folder.is_absolute() {
        s.folder = roomiest();
    }
    s.cs2_folder = s.cs2_folder.filter(|f| f.is_absolute());
    s.export_folder = s.export_folder.filter(|f| f.is_absolute());
    s.voice_app = s.voice_app.trim().to_owned();
    if !["auto", "none"].contains(&s.voice_app.as_str()) && !is_exe_name(&s.voice_app) {
        s.voice_app = defaults.voice_app;
    }
    s.new_clip_keys = s.new_clip_keys.map(|k| k.checked());
    s.limit_gb = s.limit_gb.map(|gb| gb.clamp(1, 100_000));
    s.keep_rounds_days = s.keep_rounds_days.min(365);
    s.min_kills = s.min_kills.clamp(1, 5);
    s.before_ms = s.before_ms.min(60_000);
    s.after_ms = s.after_ms.min(60_000);
    // Video encoders want even sizes.
    s.width = s.width.clamp(320, 7680) & !1;
    s.height = s.height.clamp(240, 4320) & !1;
    s.fps = s.fps.clamp(15, 240);
    s.bitrate_kbps = s.bitrate_kbps.clamp(1_000, 200_000);
    s.max_bitrate_kbps = s.max_bitrate_kbps.clamp(s.bitrate_kbps, 300_000);
    if !["auto", "nvenc", "amf", "qsv", "x264"].contains(&s.encoder.as_str()) {
        s.encoder = defaults.encoder;
    }
    if s.mic_device.is_empty() {
        s.mic_device = defaults.mic_device;
    }
    s.share_limit_mb = s.share_limit_mb.clamp(1, 4_000);
    if s.theme != theme::CUSTOM && !theme::THEMES.iter().any(|(name, ..)| *name == s.theme) {
        s.theme = defaults.theme;
    }
    let Theme { background, accent } = &s.custom_theme;
    if [background, accent].iter().any(|c| theme::rgb(c).is_none()) {
        s.custom_theme = defaults.custom_theme;
    }
    s
}

/// A program's file name alone, as Task Manager shows it.
fn is_exe_name(name: &str) -> bool {
    name.to_ascii_lowercase()
        .strip_suffix(".exe")
        .is_some_and(|stem| !stem.is_empty())
        && !name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
}
