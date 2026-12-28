//! What the test files need: a folder of its own and made-up clips in it.
#![allow(dead_code)] // Not every file needs all of it.
use skulltape_library::*;
use skulltape_types::*;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const DAY: u64 = 24 * 60 * 60 * 1000;
pub const NOW: u64 = 1_800_000_000_000;
pub const KEYS: &str = r#"{"labels":[{"action":"jump","label":"Space"}],
    "events":[{"at":9,"action":"jump","down":false},{"at":7,"action":"jump","down":true}]}"#;

pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("skulltape-lib-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn a_match(id: &str, started_at: u64) -> Match {
    Match {
        id: id.into(),
        map: "de_mirage".into(),
        mode: "premier".into(),
        started_at,
        score: None,
        result: MatchResult::Unfinished,
        stats: None,
    }
}

/// A file of `gib` GiB that takes no space: only its length is set.
pub fn sized(file: &Path, gib: u64) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let f = fs::File::create(file).unwrap();
    let made = Command::new("fsutil")
        .args(["sparse", "setflag"])
        .arg(file)
        .output()
        .unwrap();
    assert!(made.status.success());
    f.set_len(gib << 30).unwrap();
}

/// A clip with a video of `gib` GiB, a thumbnail, keys and a round file of the same size.
pub fn add(lib: &Library, m: &Match, round: u32, age_days: u64, gib: u64) -> Clip {
    lib.put_match(m).unwrap();
    let p = lib.clip_paths(&m.id, &m.map, round, 3);
    sized(&p.clip, gib);
    sized(&p.round, gib);
    let thumbnail = p.clip.with_extension("jpg");
    fs::write(&thumbnail, b"jpg").unwrap();
    let keys = p.clip.with_extension("keys");
    fs::write(&keys, KEYS).unwrap();
    let c = Clip {
        id: format!("{}_r{round}", m.id),
        match_id: m.id.clone(),
        name: None,
        map: m.map.clone(),
        round,
        kills: vec![],
        late_kills: 0,
        started_at: NOW - age_days * DAY,
        duration_ms: 1000,
        bytes: gib << 30,
        file: p.clip,
        thumbnail: Some(thumbnail),
        round_file: Some(p.round),
        round_started_at: Some(NOW - age_days * DAY),
        round_duration_ms: Some(2000),
        favourite: false,
        kept: false,
        trim: None,
        mix: default_mix(),
        effects: None,
        keys: Some(keys),
    };
    lib.put_clip(&c).unwrap();
    c
}

pub fn settings(limit_gb: u32, keep_rounds_days: u32) -> Settings {
    Settings {
        limit_gb: Some(limit_gb),
        keep_rounds_days,
        ..Settings::default()
    }
}

pub fn add_without_round(lib: &Library, m: &Match, round: u32, age_days: u64, gib: u64) -> Clip {
    let mut c = add(lib, m, round, age_days, gib);
    fs::remove_file(c.round_file.take().unwrap()).ok();
    c.round_started_at = None;
    lib.put_clip(&c).unwrap();
    c
}
