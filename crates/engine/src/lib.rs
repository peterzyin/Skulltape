//! Watches CS2, records it and decides what each finished round becomes. See docs/ARCHITECTURE.md.
mod binds;
mod gsi;
mod jobs;
mod keylog;
mod recorder;
mod run;
mod stats;
mod tracker;
mod watch;

pub use gsi::{find_cs2, remove_cs2_config, CFG_NAME};
pub use jobs::Media;
pub use recorder::find as find_recorder;
pub use tracker::{Action, Round, Tracker};
pub use watch::{Game, Seen};

use anyhow::{ensure, Context, Result};
use jobs::{Home, Work, Worker};
use run::{Loop, Msg};
use serde::Deserialize;
use skulltape_library::{load_settings, save_settings, Library, Paths, Usage};
use skulltape_media::Tools;
use skulltape_types::{
    default_folder, Clip, ClipPatch, Kept, Montage, RecordingState, SessionStats, Settings, Span,
    Status,
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Sender},
        Arc, Mutex, MutexGuard,
    },
    thread,
    time::Duration,
};

/// What to record. Only tests and development change it.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Targets {
    pub game_exe: String,
    /// OBS window string, `title:class:exe`.
    pub window: String,
    /// Instead of `Settings::voice_app`.
    pub voice_exe: Option<String>,
    /// CS2's cfg folder, instead of `Settings::cs2_folder` or the one that is found.
    pub cfg_dir: Option<PathBuf>,
    /// Steam's folder, for the player's keys, instead of the one that is found.
    pub steam_dir: Option<PathBuf>,
    /// 0 picks a free one.
    pub gsi_port: u16,
}

impl Default for Targets {
    fn default() -> Self {
        Self {
            game_exe: "cs2.exe".into(),
            window: "Counter-Strike 2:SDL_app:cs2.exe".into(),
            voice_exe: None,
            cfg_dir: None,
            steam_dir: None,
            gsi_port: 3527,
        }
    }
}

impl Targets {
    /// The defaults, with the parts given in `SKULLTAPE_TARGETS`. A mistake there is an error: going on
    /// with the real CS2 folder is what a test must never do.
    pub fn from_env() -> Result<Self> {
        match std::env::var("SKULLTAPE_TARGETS") {
            Ok(json) => serde_json::from_str(&json).context("SKULLTAPE_TARGETS is not valid"),
            Err(_) => Ok(Self::default()),
        }
    }

    fn voice_exes(&self, settings: &Settings) -> Vec<String> {
        match &self.voice_exe {
            Some(exe) => vec![exe.clone()],
            None => settings.voice_exes(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    Status(Status),
    LibraryChanged,
    /// The hotkey was pressed while CS2 runs. Automatic clips never send this.
    Kept(Kept),
}

/// How often and how long. Tests use shorter times.
#[derive(Debug, Clone)]
pub struct Timing {
    /// Between looks at the running programs.
    pub poll: Duration,
    /// Between looks at what is due, while CS2 runs.
    pub tick: Duration,
    /// A recorder that says nothing for this long has hung.
    pub hang: Duration,
    /// Before the first restart of a failed recorder. Grows with every further failure.
    pub backoff: Duration,
    /// A recorder that runs this long is fine again.
    pub steady: Duration,
    /// CS2 may take this long to open its window and start its sound.
    pub launch: Duration,
    /// A problem that goes away within this time is not worth a warning.
    pub notice: Duration,
    /// A microphone without any signal for this long is switched off or the wrong one.
    pub mic_silent: Duration,
    /// CS2 sends an update at least every 5 s during a match.
    pub gsi_silent: Duration,
    /// Outside a round, start a new file this often and delete the old one.
    pub idle_split: Duration,
    /// How long to wait for a file that another program still has open.
    pub busy: Duration,
    /// OBS splits at a frame it captured shortly before it was asked, so ask this much later than the
    /// end of a clip.
    pub split_margin: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        let s = Duration::from_secs;
        Self {
            poll: s(1),
            tick: Duration::from_millis(100),
            hang: s(10),
            backoff: s(1),
            steady: s(30),
            launch: s(45),
            notice: s(5),
            mic_silent: s(60),
            gsi_silent: s(20),
            idle_split: s(600),
            busy: s(10),
            split_margin: Duration::from_millis(500),
        }
    }
}

/// Gets the programs for the voice track, best first.
pub type Watch = Box<dyn FnMut(&[String]) -> Seen + Send>;

/// The outside world. Tests replace it.
pub struct Deps {
    pub recorder: PathBuf,
    pub media: Arc<dyn Media>,
    pub watch: Watch,
    pub usage: Box<dyn Fn(&Library) -> Usage + Send>,
    /// Used while the folder in the settings is not there, for example on an unplugged drive.
    pub spare_folder: PathBuf,
    pub timing: Timing,
}

impl Deps {
    fn real(targets: &Targets) -> Result<Self> {
        Ok(Self {
            recorder: recorder::find(),
            media: Arc::new(Tools::find()?),
            watch: Box::new(watch::watcher(targets.game_exe.clone())?),
            usage: Box::new(Library::usage),
            spare_folder: default_folder(),
            timing: Timing::default(),
        })
    }
}

/// What the event loop, the worker and the callers all need. The loop owns everything else.
struct Shared {
    paths: Paths,
    settings: Mutex<Settings>,
    home: Mutex<Home>,
    status: Mutex<Status>,
    /// Whether CS2 runs, also while paused or before the setup is done.
    game: AtomicBool,
    media: Arc<dyn Media>,
    on_event: Box<dyn Fn(EngineEvent) + Send + Sync>,
}

impl Shared {
    fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    fn emit(&self, event: EngineEvent) {
        (self.on_event)(event);
    }
}

/// Every value behind these locks is replaced whole, so a panic elsewhere cannot leave it half done.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
pub struct Engine {
    shared: Arc<Shared>,
    tx: Sender<Msg>,
}

impl Engine {
    pub fn start(
        paths: Paths,
        targets: Targets,
        on_event: impl Fn(EngineEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        let deps = Deps::real(&targets)?;
        Self::start_with(paths, targets, deps, on_event)
    }

    pub fn start_with(
        paths: Paths,
        targets: Targets,
        mut deps: Deps,
        on_event: impl Fn(EngineEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        let settings = load_settings(&paths);
        // Nothing is created in the clips folder before the setup has agreed on one.
        let folder = if settings.onboarded {
            settings.folder.clone()
        } else {
            paths.cache().join("before-setup")
        };
        let home = Home::open(&folder).or_else(|e| {
            // Without a start the user could not even choose another folder.
            tracing::error!("{e:#}");
            Home::open(&deps.spare_folder)
        })?;
        let shared = Arc::new(Shared {
            paths,
            settings: Mutex::new(settings),
            home: Mutex::new(home.clone()),
            status: Mutex::new(Status {
                state: RecordingState::Waiting,
                map: None,
                round: None,
                match_id: None,
                kills: 0,
                keeping: false,
                voice_app: None,
                encoder: None,
                warnings: vec![],
                used_bytes: 0,
                free_bytes: 0,
            }),
            game: AtomicBool::new(false),
            media: deps.media.clone(),
            on_event: Box::new(on_event),
        });
        let (tx, rx) = channel();

        let (work, jobs) = channel();
        let worker = Worker::new(shared.clone(), tx.clone(), deps.timing.busy);
        let worker = thread::spawn(move || worker.run(jobs));
        let _ = work.send(Work::Recover(home));

        let (seen, poll) = (tx.clone(), deps.timing.poll);
        let mut watch = std::mem::replace(&mut deps.watch, Box::new(|_| Seen::default()));
        let (watched, wanted) = (shared.clone(), targets.clone());
        thread::spawn(move || loop {
            let now = watch(&wanted.voice_exes(&watched.settings()));
            watched.game.store(now.game.is_some(), Ordering::Relaxed);
            if seen.send(Msg::Seen(now)).is_err() {
                return;
            }
            thread::sleep(poll);
        });

        let state = Loop::new(shared.clone(), targets, deps, tx.clone(), work, worker);
        thread::spawn(move || state.run(rx));
        Ok(Self { shared, tx })
    }

    pub fn status(&self) -> Status {
        lock(&self.shared.status).clone()
    }

    /// Unlike the status, which says `Paused` either way.
    pub fn game_running(&self) -> bool {
        self.shared.game.load(Ordering::Relaxed)
    }

    pub fn library(&self) -> Arc<Library> {
        lock(&self.shared.home).library.clone()
    }

    pub fn settings(&self) -> Settings {
        self.shared.settings()
    }

    /// Applies from the next recording; a new folder too. Finishing the setup starts the work at once.
    pub fn set_settings(&self, s: Settings) -> Result<()> {
        ensure!(
            s.folder.is_absolute(),
            "Choose a full path for the clips folder."
        );
        let mut current = lock(&self.shared.settings);
        // First, so that a folder that cannot be used is never saved.
        let home = if s.folder == lock(&self.shared.home).folder {
            None
        } else {
            Some(Home::open(&s.folder)?)
        };
        save_settings(&self.shared.paths, &s)?;
        let saved = load_settings(&self.shared.paths);
        tracing::info!("settings saved, changed: {:?}", changed(&current, &saved));
        *current = saved;
        let _ = self.tx.send(Msg::Settings(home));
        Ok(())
    }

    pub fn set_paused(&self, paused: bool) {
        let _ = self.tx.send(Msg::Pause(paused));
    }

    /// The hotkey: keep the round being played even without a kill.
    pub fn keep_round(&self) {
        let _ = self.tx.send(Msg::Keep);
    }

    /// Whoever listens to the hotkey says here why it does not work, or `None` once it does.
    pub fn set_hotkey_problem(&self, problem: Option<String>) {
        let _ = self.tx.send(Msg::Hotkey(problem));
    }

    /// Cuts the clip again from its full round. `want` is in round-file time.
    pub fn recut(&self, clip_id: &str, want: Span) -> Result<Clip> {
        let library = self.library();
        let clip = library
            .clip(clip_id)
            .context("This clip no longer exists.")?;
        let gone = "The full recording of this round is no longer there.";
        let round_file = clip
            .round_file
            .as_ref()
            .filter(|f| f.exists())
            .context(gone)?;
        let round_started_at = clip.round_started_at.context(gone)?;

        // A new name: the old file may be playing, and it stays whole if anything goes wrong.
        let paths = library.clip_paths(&clip.match_id, &clip.map, clip.round, clip.kill_count());
        let file = paths.clip;
        let span = self.shared.media.cut(round_file, want, &file)?;
        let started_at = round_started_at + span.start_ms;
        let duration_ms = span.end_ms - span.start_ms;
        let thumbnail = jobs::thumbnail(
            &*self.shared.media,
            &file,
            &clip.kills,
            started_at,
            duration_ms,
        );

        // The keys are those of the whole round, so they fit the new cut too.
        let new_keys = file.with_extension("keys");
        let copied = clip.keys.as_ref().map(|old| std::fs::copy(old, &new_keys));
        if let Some(Err(e)) = &copied {
            tracing::warn!("the keys of {clip_id} are lost: {e}");
        }

        let store = || -> Result<Clip> {
            // Read again: it may have been changed during the cut, or deleted.
            let clip = library
                .clip(clip_id)
                .context("This clip no longer exists.")?;
            let clip = Clip {
                started_at,
                duration_ms,
                bytes: std::fs::metadata(&file)?.len(),
                file: file.clone(),
                thumbnail,
                keys: copied.and_then(Result::ok).map(|_| new_keys),
                // Its marks were offsets in the old file.
                trim: None,
                ..clip
            };
            library.put_clip(&clip)?;
            Ok(clip)
        };
        let stored = store();
        if stored.is_err() {
            library.discard(&clip.match_id, &file);
        }
        self.refresh_usage();
        self.shared.emit(EngineEvent::LibraryChanged);
        stored
    }

    /// Changes a clip as the user or an agent asked.
    pub fn patch(&self, clip_id: &str, patch: &ClipPatch) -> Result<Clip> {
        let clip = self.library().patch(clip_id, patch)?;
        if patch.favorite.is_some() {
            // Favorites count against the limit.
            self.refresh_usage();
        }
        Ok(clip)
    }

    /// Saves a montage as the user or an agent made it. See `Library::save_montage`.
    pub fn save_montage(&self, montage: Montage) -> Result<Montage> {
        let saved = self.library().save_montage(montage)?;
        // Its clips now count as those that stay.
        self.refresh_usage();
        Ok(saved)
    }

    pub fn delete_montage(&self, id: &str) -> Result<()> {
        self.library().delete_montage(id)?;
        self.refresh_usage();
        Ok(())
    }

    /// After files were added or deleted. The new numbers arrive with the status.
    pub fn refresh_usage(&self) {
        let _ = self.tx.send(Msg::Refresh);
    }

    /// Waits until everything recorded so far has become a clip or was dropped. False if the next
    /// recording began before that, or the engine ended.
    pub fn settled(&self) -> bool {
        let (done, wait) = channel();
        self.tx.send(Msg::Settle(done)).is_ok() && wait.recv().is_ok()
    }

    /// The last runs of the recorder, newest first.
    pub fn recent_sessions(&self, most: usize) -> Vec<SessionStats> {
        stats::recent(&stats::file(self.shared.paths.cache()), most)
    }

    /// Finishes the file and makes the clips that are left. Returns when that is done.
    pub fn shutdown(&self) {
        let (done, wait) = channel();
        if self.tx.send(Msg::Shutdown(done)).is_ok() {
            let _ = wait.recv();
        }
    }
}

/// The names of the fields that differ. Their values are nobody's business, not even in our log.
fn changed(before: &Settings, after: &Settings) -> Vec<String> {
    let (before, after) = (serde_json::json!(before), serde_json::json!(after));
    let fields = after.as_object().into_iter().flatten();
    fields
        .filter(|(name, value)| before.get(name) != Some(value))
        .map(|(name, _)| name.clone())
        .collect()
}
