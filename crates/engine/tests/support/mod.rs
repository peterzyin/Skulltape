//! A whole engine in a temporary folder, with CS2, the recorder and FFmpeg replaced.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use skulltape_engine::{Deps, Engine, EngineEvent, Game, Media, Seen, Targets, Timing, CFG_NAME};
use skulltape_library::{save_settings, Paths, Usage};
use skulltape_types::{now_ms, Clip, Kill, RecordingState, Settings, Span};
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

pub const MS: fn(u64) -> Duration = Duration::from_millis;

pub fn wait_for(what: &str, mut holds: impl FnMut() -> bool) {
    let start = Instant::now();
    while !holds() {
        assert!(start.elapsed() < MS(10_000), "waited too long for: {what}");
        thread::sleep(MS(3));
    }
}

pub fn wait_for_state(engine: &Engine, state: RecordingState) {
    wait_for(&format!("{state:?}"), || engine.status().state == state);
}

/// Start and end of a fake video.
pub fn video(file: &Path) -> (u64, u64) {
    read_video(file).unwrap()
}

/// `None` while the recorder is writing it.
fn read_video(file: &Path) -> Option<(u64, u64)> {
    let v: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    Some((v["started_at"].as_u64()?, v["ended_at"].as_u64()?))
}

pub type Hook = Box<dyn Fn() + Send>;

/// A hook that says when it is reached and then waits to be let go.
pub fn blocker() -> (Hook, Receiver<()>, Sender<()>) {
    let (reached, wait) = channel();
    let (go, blocked) = channel();
    let hook = move || {
        reached.send(()).unwrap();
        blocked.recv().unwrap();
    };
    (Box::new(hook), wait, go)
}

/// Works on the fake recorder's files. Keyframes are 50 ms apart.
#[derive(Default)]
pub struct FakeMedia {
    pub broken: AtomicBool,
    pub before_cut: Mutex<Option<Hook>>,
    pub before_thumbnail: Mutex<Option<Hook>>,
}

impl Media for FakeMedia {
    fn duration_ms(&self, file: &Path) -> Result<u64> {
        let (start, end) = video(file);
        Ok(end - start)
    }
    fn cut(&self, from: &Path, want: Span, to: &Path) -> Result<Span> {
        if let Some(hook) = &*self.before_cut.lock().unwrap() {
            hook();
        }
        ensure!(!self.broken.load(Ordering::Relaxed), "ffmpeg is broken");
        ensure!(want.start_ms < want.end_ms, "empty cut");
        let (start, end) = video(from);
        let span = Span {
            start_ms: want.start_ms / 50 * 50,
            end_ms: want.end_ms.min(end - start),
        };
        let text = json!({"started_at": start + span.start_ms, "ended_at": start + span.end_ms})
            .to_string();
        fs::write(to, text)?;
        Ok(span)
    }
    fn thumbnail(&self, _: &Path, _: u64, to: &Path) -> Result<()> {
        if let Some(hook) = &*self.before_thumbnail.lock().unwrap() {
            hook();
        }
        Ok(fs::write(to, "jpg")?)
    }
}

pub struct World {
    pub dir: PathBuf,
    pub settings: Settings,
    pub timing: Timing,
    pub recorder: PathBuf,
    pub port: u16,
    /// These two are what `SKULLTAPE_TARGETS` can set.
    pub voice: Option<String>,
    pub cfg_dir: Option<PathBuf>,
    pub seen: Arc<Mutex<Seen>>,
    pub media: Arc<FakeMedia>,
    pub free: Arc<AtomicU64>,
    /// What the library takes up. `free_bytes` in it is not used.
    pub usage: Arc<Mutex<Usage>>,
    pub events: Arc<Mutex<Vec<EngineEvent>>>,
}

impl World {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir()
            .join("skulltape-engine-tests")
            .join(format!("{name}-{}", std::process::id()));
        Self::at(dir)
    }

    fn at(dir: PathBuf) -> Self {
        for sub in ["cfg", "orders", "videos"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let settings = Settings {
            onboarded: true,
            folder: dir.join("videos"),
            before_ms: 100,
            after_ms: 60,
            ..Settings::default()
        };
        let timing = Timing {
            poll: MS(10),
            tick: MS(5),
            hang: MS(1_000),
            backoff: MS(20),
            steady: MS(300),
            launch: MS(50),
            notice: MS(20),
            mic_silent: MS(100),
            split_margin: MS(0),
            ..Timing::default()
        };
        Self {
            settings,
            timing,
            recorder: env!("CARGO_BIN_EXE_fake-rec").into(),
            port: 0,
            voice: None,
            cfg_dir: Some(dir.join("cfg")),
            seen: Arc::default(),
            media: Arc::default(),
            free: Arc::new(AtomicU64::new(1 << 40)),
            usage: Arc::default(),
            events: Arc::default(),
            dir,
        }
    }

    pub fn paths(&self) -> Paths {
        Paths::at(&self.dir.join("home"))
    }

    pub fn start(&self) -> Engine {
        save_settings(&self.paths(), &self.settings).unwrap();
        let targets = Targets {
            game_exe: "no-such-game.exe".into(),
            window: self.dir.join("orders").to_str().unwrap().into(),
            voice_exe: self.voice.clone(),
            cfg_dir: self.cfg_dir.clone(),
            steam_dir: Some(self.dir.join("steam")),
            gsi_port: self.port,
        };
        let (seen, free, events) = (self.seen.clone(), self.free.clone(), self.events.clone());
        let usage = self.usage.clone();
        let deps = Deps {
            recorder: self.recorder.clone(),
            media: self.media.clone(),
            watch: Box::new(move |_| seen.lock().unwrap().clone()),
            usage: Box::new(move |_| Usage {
                free_bytes: free.load(Ordering::Relaxed),
                ..*usage.lock().unwrap()
            }),
            spare_folder: self.dir.join("spare"),
            timing: self.timing.clone(),
        };
        Engine::start_with(self.paths(), targets, deps, move |e| {
            events.lock().unwrap().push(e)
        })
        .unwrap()
    }

    pub fn run_game(&self, running: bool) {
        self.seen.lock().unwrap().game = running.then(Game::default);
    }

    /// Engine and game are up and recording, and the game is in the menu.
    pub fn recording(&self) -> (Engine, Cs2) {
        let engine = self.start();
        let cs2 = self.cs2();
        self.run_game(true);
        wait_for_state(&engine, RecordingState::Recording);
        (engine, cs2)
    }

    pub fn cs2(&self) -> Cs2 {
        let mut cfg = String::new();
        wait_for("the config file", || {
            cfg = fs::read_to_string(self.dir.join("cfg").join(CFG_NAME)).unwrap_or_default();
            cfg.ends_with("}\n") && !cfg.contains(":0/")
        });
        let between = |a: &str, b: &str| {
            cfg.split(a)
                .nth(1)
                .unwrap()
                .split(b)
                .next()
                .unwrap()
                .to_string()
        };
        Cs2 {
            port: between("127.0.0.1:", "/").parse().unwrap(),
            token: between("\"token\" \"", "\""),
            ..Cs2::default()
        }
    }

    /// The next round, which starts in this file. As in CS2, buy time is long enough for the split.
    pub fn buy_time(&self, cs2: &mut Cs2, file: u32) {
        cs2.freeze();
        wait_for("the split", || {
            self.work_files()
                .iter()
                .any(|f| f.ends_with(&format!("round_{file}.mp4")))
        });
        self.record(120);
        cs2.live();
    }

    /// Waits until the recording is this much longer.
    pub fn record(&self, ms: u64) {
        let until = now_ms() + ms;
        let reached =
            |f: &String| read_video(&self.settings.folder.join(f)).is_some_and(|v| v.1 >= until);
        wait_for("the recording", || self.work_files().iter().any(reached));
    }

    /// Tells the fake recorder to do something.
    pub fn order(&self, what: &str) {
        fs::write(self.dir.join("orders").join(what), "").unwrap();
        wait_for("the order to be taken", || {
            !self.dir.join("orders").join(what).exists()
        });
    }

    /// What the fake recorder was started with. Null before that.
    pub fn config(&self) -> Value {
        let config = fs::read(self.dir.join("orders/config.json")).unwrap_or_default();
        serde_json::from_slice(&config).unwrap_or_default()
    }

    /// Binds keys in the settings of this Steam account.
    pub fn bind(&self, account: u32, binds: &[(&str, &str)]) {
        let dir = format!("steam/userdata/{account}/730/local/cfg");
        let dir = self.dir.join(dir);
        fs::create_dir_all(&dir).unwrap();
        let lines = binds
            .iter()
            .map(|(k, c)| format!("\t\t\"{k}\"\t\t\"{c}\"\r\n"));
        let lines: String = lines.collect();
        let text = format!("\"config\"\r\n{{\r\n\t\"bindings\"\r\n\t{{\r\n{lines}\t}}\r\n}}\r\n");
        fs::write(dir.join("cs2_user_keys_0_slot0.vcfg"), text).unwrap();
    }

    pub fn health(&self, health: Value) {
        let mut all = json!({"picture": "ok", "window": [1920, 1080], "game": "ok", "voice": "ok", "mic": "ok",
            "peaks": [0.5, 0.5, 0.5], "frames": 1, "late_frames": 0, "skipped_frames": 0});
        all.as_object_mut()
            .unwrap()
            .extend(health.as_object().unwrap().clone());
        let temp = self.dir.join("orders/health.tmp");
        fs::write(&temp, all.to_string()).unwrap();
        // The recorder may be reading the old one.
        wait_for("health.json", || {
            fs::rename(&temp, self.dir.join("orders/health.json")).is_ok()
        });
    }

    /// The disk as it would be if the app died at this moment.
    pub fn crash_copy(&self, name: &str) -> World {
        let copy = World::new(name);
        copy_folder(&self.settings.folder, &copy.settings.folder);
        copy
    }

    /// Every file in the clips folder, relative, but not the recorder's log.
    pub fn files(&self) -> Vec<String> {
        let mut out = vec![];
        list(&self.settings.folder, &mut out);
        let root = self.settings.folder.to_str().unwrap().len() + 1;
        let mut out: Vec<_> = out
            .iter()
            .map(|p| p.to_str().unwrap()[root..].replace('\\', "/"))
            .collect();
        out.retain(|f| !f.ends_with(".log"));
        out.sort();
        out
    }

    pub fn work_files(&self) -> Vec<String> {
        self.files()
            .into_iter()
            .filter(|f| f.starts_with("work/"))
            .collect()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if !thread::panicking() {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

fn list(dir: &Path, out: &mut Vec<PathBuf>) {
    for path in fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
    {
        if path.is_dir() {
            list(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn copy_folder(from: &Path, to: &Path) {
    let mut files = vec![];
    list(from, &mut files);
    for file in files {
        let target = to.join(file.strip_prefix(from).unwrap());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        // The lock cannot be read, and after a crash it would hold nothing back.
        let _ = fs::copy(&file, target);
    }
}

pub fn clips(engine: &Engine) -> Vec<Clip> {
    let mut clips: Vec<_> = engine
        .library()
        .groups()
        .into_iter()
        .flat_map(|g| g.clips)
        .collect();
    clips.sort_by_key(|c| c.started_at);
    clips
}

pub fn warns(engine: &Engine, code: &str) -> bool {
    engine.status().warnings.iter().any(|w| w.code == code)
}

/// Plays a match over HTTP, as CS2 reports it.
#[derive(Default)]
pub struct Cs2 {
    pub port: u16,
    pub token: String,
    /// Finished rounds.
    pub round: u32,
    pub kills: u32,
    pub headshots: u32,
    pub dead: bool,
    pub score: (u32, u32),
    /// When each kill was sent.
    pub kill_times: Vec<u64>,
}

impl Cs2 {
    pub fn send(&self, mut update: Value) -> u16 {
        update["auth"] = json!({"token": self.token});
        self.post(update.to_string().as_bytes())
    }

    pub fn post(&self, body: &[u8]) -> u16 {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        write!(
            s,
            "POST / HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        // A server that refuses the body closes early.
        let _ = s.write_all(body);
        let mut answer = String::new();
        let _ = s.read_to_string(&mut answer);
        answer
            .split(' ')
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0)
    }

    pub fn state(&self, map_phase: &str, round_phase: &str) {
        let player = if self.dead {
            json!({"steamid": "2", "team": "CT", "match_stats": {"kills": 40}, "state": {"round_killhs": 0}})
        } else {
            json!({"steamid": "1", "team": "CT", "activity": "playing",
                "match_stats": {"kills": self.kills, "deaths": 1, "assists": 2, "mvps": self.score.0},
                "state": {"round_killhs": self.headshots},
                "weapons": {"weapon_1": {"name": "weapon_ak47", "state": "active", "ammo_clip": 500 - self.kills}}})
        };
        let code = self.send(json!({
            "provider": {"steamid": "1"},
            "map": {"mode": "competitive", "name": "de_mirage", "phase": map_phase, "round": self.round,
                "team_ct": {"score": self.score.0}, "team_t": {"score": self.score.1}},
            "round": {"phase": round_phase},
            "player": player,
        }));
        assert_eq!(code, 200);
    }

    pub fn freeze(&mut self) {
        self.state("live", "freezetime");
    }

    pub fn live(&mut self) {
        self.headshots = 0;
        self.state("live", "live");
    }

    pub fn kill(&mut self) {
        self.kills += 1;
        self.kill_times.push(now_ms());
        self.state("live", "live");
    }

    /// Whether the engine's kill is the one sent as number `i`.
    pub fn is_kill(&self, i: usize, k: &Kill) -> bool {
        self.kill_times[i] <= k.at
            && self
                .kill_times
                .get(i + 1)
                .is_none_or(|next| k.at <= next + 5)
    }

    /// Our team wins the round.
    pub fn win(&mut self) {
        self.round += 1;
        self.score.0 += 1;
        self.state("live", "over");
    }

    pub fn menu(&self) {
        self.send(
            json!({"provider": {"steamid": "1"}, "player": {"steamid": "1", "activity": "menu"}}),
        );
    }
}
