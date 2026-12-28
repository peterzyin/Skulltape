//! A library in memory, for the tests of this crate and of the CLI.
use crate::Host;
use anyhow::{bail, Context, Result};
use skulltape_types::{
    effects::{built_in, built_in_keys, Preset},
    *,
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard,
    },
    time::Duration,
};

/// 2026-12-23 12:00 UTC.
pub const NOON: u64 = 1_798_027_200_000;
pub const JPEG: &[u8] = b"\xff\xd8 a picture \xff\xd9";

pub struct Fake {
    pub settings: Mutex<Settings>,
    pub groups: Mutex<Vec<MatchGroup>>,
    /// What was asked, in order: `show <id>`, `pause true`, `recut 1000-2000`.
    pub calls: Mutex<Vec<String>>,
    pub exports: Mutex<Vec<ExportRequest>>,
    /// In the order they were saved.
    pub montages: Mutex<Vec<Montage>>,
    pub montage_exports: Mutex<Vec<MontageExport>>,
    /// Between the hundred steps of an export.
    pub export_step: Mutex<Duration>,
    pub cancelled: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 20 s long, in a round of 60 s that begins 10 s earlier. Kills by second in the clip.
pub fn clip(
    match_id: &str,
    map: &str,
    round: u32,
    started_at: u64,
    kills: &[(f64, &str, bool)],
) -> Clip {
    let id = format!("{match_id}_r{round}");
    Clip {
        file: PathBuf::from(format!(r"C:\clips\{id}.mp4")),
        id,
        match_id: match_id.into(),
        name: None,
        map: map.into(),
        round,
        kills: kills
            .iter()
            .map(|(at, weapon, headshot)| Kill {
                at: started_at + (at * 1000.0) as u64,
                weapon: weapon.to_string(),
                headshot: *headshot,
            })
            .collect(),
        late_kills: 0,
        started_at,
        duration_ms: 20_000,
        bytes: 80 << 20,
        thumbnail: None,
        round_file: Some(format!(r"C:\rounds\{round}.mp4").into()),
        round_started_at: Some(started_at - 10_000),
        round_duration_ms: Some(60_000),
        favorite: false,
        kept: false,
        trim: None,
        mix: default_mix(),
        effects: None,
        keys: None,
    }
}

impl Default for Fake {
    /// Two matches: Mirage yesterday evening with a 3K and a 1K, and an ace on Dust II, the newest.
    fn default() -> Self {
        let group = |id: &str, map: &str, started_at, clips| MatchGroup {
            info: Match {
                id: id.into(),
                map: map.into(),
                mode: "competitive".into(),
                started_at,
                score: Some((13, 9)),
                result: MatchResult::Win,
                stats: None,
            },
            clips,
        };
        let (old, new) = (NOON - 86_400_000, NOON);
        let mirage = vec![
            clip("m1", "de_mirage", 3, old + 100_000, &[(6.0, "ak47", true)]),
            clip(
                "m1",
                "de_mirage",
                14,
                old + 900_000,
                &[
                    (6.0, "ak47", false),
                    (9.5, "awp", false),
                    (15.0, "awp", true),
                ],
            ),
        ];
        let ace: Vec<_> = (0..5)
            .map(|i| (4.0 + 3.0 * i as f64, "deagle", true))
            .collect();
        let dust = vec![clip("m2", "de_dust2", 7, new, &ace)];
        Self {
            settings: Mutex::new(Settings {
                agent_control: true,
                ..Settings::default()
            }),
            groups: Mutex::new(vec![
                group("m2", "de_dust2", new, dust),
                group("m1", "de_mirage", old, mirage),
            ]),
            calls: Mutex::default(),
            exports: Mutex::default(),
            montages: Mutex::default(),
            montage_exports: Mutex::default(),
            export_step: Mutex::default(),
            cancelled: AtomicBool::default(),
        }
    }
}

impl Fake {
    pub fn change(&self, id: &str, change: impl FnOnce(&mut Clip)) -> Result<Clip> {
        let mut groups = lock(&self.groups);
        let c = groups
            .iter_mut()
            .flat_map(|g| &mut g.clips)
            .find(|c| c.id == id)
            .context("this clip no longer exists")?;
        change(c);
        Ok(c.clone())
    }

    fn note(&self, call: String) {
        lock(&self.calls).push(call);
    }

    fn write(
        &self,
        name: &str,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<ExportResult> {
        let step = *lock(&self.export_step);
        for i in 1..=100 {
            std::thread::sleep(step);
            progress(i as f32 / 100.0);
            if cancel.load(Ordering::Relaxed) {
                self.cancelled.store(true, Ordering::Relaxed);
                bail!("cancelled");
            }
        }
        Ok(ExportResult {
            file: format!(r"C:\exports\{name}.mp4").into(),
            bytes: 9 << 20,
        })
    }
}

impl Host for Fake {
    fn status(&self) -> Status {
        Status {
            state: RecordingState::Waiting,
            map: None,
            round: None,
            match_id: None,
            kills: 0,
            keeping: false,
            voice_app: Some("Mumble".into()),
            encoder: None,
            warnings: vec![],
            used_bytes: 3 << 30,
            free_bytes: 500 << 30,
        }
    }
    fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }
    fn matches(&self) -> Vec<MatchGroup> {
        lock(&self.groups).clone()
    }
    fn patch(&self, id: &str, patch: &ClipPatch) -> Result<Clip> {
        self.change(id, |c| {
            if let Some(name) = &patch.name {
                c.name = name.as_deref().and_then(tidy_name);
            }
            c.favorite = patch.favorite.unwrap_or(c.favorite);
            c.mix = patch.mix.clone().unwrap_or(c.mix.clone());
            c.trim = patch.trim.unwrap_or(c.trim);
            c.effects = patch.effects.clone().unwrap_or(c.effects.clone());
        })
    }
    fn recut(&self, id: &str, want: Span) -> Result<Clip> {
        self.note(format!("recut {}-{}", want.start_ms, want.end_ms));
        self.change(id, |c| {
            c.started_at = c.round_started_at.unwrap_or_default() + want.start_ms;
            c.duration_ms = want.end_ms - want.start_ms;
            c.trim = None;
        })
    }
    fn export(
        &self,
        request: &ExportRequest,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<ExportResult> {
        lock(&self.exports).push(request.clone());
        self.write(&request.clip_id, progress, cancel)
    }
    fn montages(&self) -> Vec<Montage> {
        lock(&self.montages).iter().rev().cloned().collect()
    }
    fn save_montage(&self, mut montage: Montage) -> Result<Montage> {
        let mut all = lock(&self.montages);
        let n = all.len() as u64;
        montage.id = format!("montage_{}", n + 1);
        montage.created_at = NOON + n * 1000;
        if montage.name.is_empty() {
            montage.name = "Montage".into();
        }
        all.push(montage.clone());
        Ok(montage)
    }
    fn export_montage(
        &self,
        request: &MontageExport,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<ExportResult> {
        lock(&self.montage_exports).push(request.clone());
        self.write(&request.montage.name, progress, cancel)
    }
    fn presets(&self) -> Vec<Preset> {
        built_in()
    }
    fn key_presets(&self) -> Vec<Preset> {
        built_in_keys()
    }
    fn show(&self, id: &str) -> Result<()> {
        self.note(format!("show {id}"));
        Ok(())
    }
    fn frame(&self, clip: &Clip, at_ms: u64, width: u32) -> Result<Vec<u8>> {
        self.note(format!("frame {} {at_ms} {width}", clip.id));
        Ok(JPEG.into())
    }
    fn set_paused(&self, paused: bool) {
        self.note(format!("pause {paused}"));
    }
    fn sessions(&self) -> Vec<SessionStats> {
        vec![SessionStats {
            started_at: NOON,
            duration_ms: 2_700_000,
            encoder: "nvenc".into(),
            frames: 162_000,
            late_frames: 81,
            rounds: 22,
            clips: 9,
            ..SessionStats::default()
        }]
    }
}
