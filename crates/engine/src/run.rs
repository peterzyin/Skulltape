//! The event loop. One thread owns the state; everything reaches it as a message.
mod files;
mod keys;
mod warnings;

use crate::{
    gsi::{self, Server},
    jobs::{Home, Rules, Session, Work},
    lock,
    recorder::Recorder,
    stats,
    tracker::{Action, Tracker},
    watch::Seen,
    Deps, EngineEvent, Shared, Targets,
};
use anyhow::Result;
use files::{Files, OpenFile};
use keys::Player;
use serde_json::Value;
use skulltape_library::Usage;
use skulltape_types::{
    now_ms,
    recorder::{Command, Config, Event, Health, Keys},
    voice_name, Kept, RecordingState, SessionStats, Status, Warning,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        mpsc::{Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread::JoinHandle,
    time::Instant,
};
use tracing::{info, warn};

pub enum Msg {
    /// An update from CS2, and when it came. Not checked yet.
    Gsi(u64, Value),
    Seen(Seen),
    /// From the recorder with this run number.
    Recorder(u32, Event),
    RecorderGone(u32),
    Keep,
    /// Why the hotkey does not work, as a sentence.
    Hotkey(Option<String>),
    Pause(bool),
    /// The settings changed. If the folder is not the one in use, the new one comes with its library.
    Settings(Option<Home>),
    /// The worker finished something. `failed` is a sentence about a job that did not work.
    Worked {
        failed: Option<String>,
    },
    /// Files were added or deleted by somebody else.
    Refresh,
    /// Answer once nothing recorded so far still waits to become a clip.
    Settle(Sender<()>),
    Shutdown(Sender<()>),
}

#[derive(PartialEq)]
enum Phase {
    Starting,
    Recording,
    Stopping,
}

/// One recorder process.
struct Recording {
    recorder: Recorder,
    session: Arc<Session>,
    rules: Rules,
    phase: Phase,
    since: Instant,
    heard: Instant,
    /// The split that was asked for: its last round, and when.
    split: Option<(u64, Instant)>,
    /// It said itself why it ends.
    failure: Option<String>,
    encoder: Option<String>,
    /// The user chose the CPU encoder, so it needs no warning.
    x264_chosen: bool,
    health: Option<Health>,
    /// Loudest microphone sample so far.
    mic_peak: f32,
    /// As the recorder knows them. `None` if it leaves the keys alone.
    keys: Option<Keys>,
}

pub struct Loop {
    shared: Arc<Shared>,
    targets: Targets,
    deps: Deps,
    tx: Sender<Msg>,
    work: Sender<Work>,
    worker: JoinHandle<()>,
    home: Home,
    /// Waits until nothing is being recorded.
    next_home: Option<Home>,

    /// Setup is finished. Before that CS2 is treated as not running.
    onboarded: bool,
    seen: Option<Seen>,
    game_since: Option<Instant>,
    paused: bool,
    shutdown: Vec<Sender<()>>,
    settling: Vec<Sender<()>>,

    tracker: Tracker,
    player: Player,
    files: Files,
    recording: Option<Recording>,
    run: u32,
    /// Failures of the recorder in a row, and the last one as a sentence.
    failures: u32,
    failure: Option<String>,
    retry_at: Instant,

    server: Option<Server>,
    token: Option<String>,
    /// Why CS2 cannot send its data to us.
    cfg_problem: Option<String>,
    hotkey_problem: Option<String>,
    restart_cs2: bool,
    heard_cs2: Option<Instant>,

    usage: Usage,
    usage_at: Option<Instant>,
    low_disk: bool,
    failed_job: Option<String>,
    /// Since when each warning's condition holds.
    lasting: HashMap<&'static str, Instant>,
}

impl Loop {
    pub fn new(
        shared: Arc<Shared>,
        targets: Targets,
        deps: Deps,
        tx: Sender<Msg>,
        work: Sender<Work>,
        worker: JoinHandle<()>,
    ) -> Self {
        let settings = shared.settings();
        let home = lock(&shared.home).clone();
        Self {
            shared,
            targets,
            deps,
            tx,
            work,
            worker,
            home,
            next_home: None,
            onboarded: settings.onboarded,
            seen: None,
            game_since: None,
            paused: false,
            shutdown: vec![],
            settling: vec![],
            // The real tail is set when a recording starts.
            tracker: Tracker::new(0),
            player: Player::default(),
            files: Files::default(),
            recording: None,
            run: 0,
            failures: 0,
            failure: None,
            retry_at: Instant::now(),
            server: None,
            token: None,
            cfg_problem: None,
            hotkey_problem: None,
            restart_cs2: false,
            heard_cs2: None,
            usage: Usage::default(),
            usage_at: None,
            low_disk: false,
            failed_job: None,
            lasting: HashMap::new(),
        }
    }

    pub fn run(mut self, rx: Receiver<Msg>) {
        let mut last = Instant::now();
        loop {
            let busy = self.game_since.is_some() || self.recording.is_some();
            let wait = if busy {
                self.deps.timing.tick
            } else {
                self.deps.timing.poll
            };
            let msg = match rx.recv_timeout(wait) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if last.elapsed() > wait + self.deps.timing.hang / 2 {
                // The PC slept, so the recorder's silence means nothing.
                self.not_hung();
            }
            last = Instant::now();
            if let Some(msg) = msg {
                self.handle(msg);
            }
            let actions = self.tracker.tick(now_ms());
            self.act(actions);
            self.drive();
            self.settle();
            self.files.save(&self.tracker);
            self.publish();
            if !self.shutdown.is_empty() && self.recording.is_none() {
                break;
            }
        }
        // Closing the channel ends the worker after its last job.
        drop(self.work);
        let _ = self.worker.join();
        for done in self.shutdown {
            let _ = done.send(());
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Gsi(at, v) => {
                if self.token.is_none() || v["auth"]["token"].as_str() != self.token.as_deref() {
                    return;
                }
                self.heard_cs2 = Some(Instant::now());
                self.restart_cs2 = false;
                self.tell_about_keys(at, &v);
                let actions = self.tracker.update(at, &v);
                self.act(actions);
            }
            Msg::Seen(seen) => self.look(seen),
            Msg::Recorder(run, event) if run == self.run => self.recorder_said(event),
            Msg::RecorderGone(run) if run == self.run => {
                self.recording_over("The recorder stopped by itself.");
            }
            // From a recorder we have given up on.
            Msg::Recorder(..) | Msg::RecorderGone(_) => {}
            Msg::Keep => {
                let round = self.tracker.keep();
                if self.game_since.is_some() {
                    // Without a recording there will be no clip either.
                    let round = round.filter(|_| self.state() == RecordingState::Recording);
                    self.shared.emit(EngineEvent::Kept(Kept { round }));
                }
            }
            Msg::Hotkey(problem) => self.hotkey_problem = problem,
            Msg::Pause(paused) => self.paused = paused,
            Msg::Settings(home) => {
                self.next_home = home.filter(|h| h.folder != self.home.folder);
                self.onboarded = self.shared.settings().onboarded;
                // As if just started: the setup may be done now, or name another CS2 folder.
                if let Some(seen) = self.seen.take() {
                    self.look(seen);
                }
            }
            Msg::Worked { failed } => {
                self.failed_job = failed;
                self.usage_at = None;
            }
            Msg::Refresh => self.usage_at = None,
            Msg::Settle(done) => self.settling.push(done),
            Msg::Shutdown(done) => {
                self.shutdown.push(done);
                let actions = self.tracker.leave(now_ms());
                self.act(actions);
            }
        }
    }

    fn look(&mut self, seen: Seen) {
        let running = self.onboarded && seen.game.is_some();
        let first = self.seen.is_none();
        let was_running = self.game_since.is_some();
        if !running {
            if was_running {
                info!("the game was closed");
                let actions = self.tracker.leave(now_ms());
                self.act(actions);
            }
            self.game_since = None;
            self.heard_cs2 = None;
            self.restart_cs2 = false;
            self.player.left();
        } else if !was_running {
            info!("the game is running");
            self.game_since = Some(Instant::now());
            self.failures = 0;
            self.failure = None;
            self.retry_at = Instant::now();
        }
        let started = !was_running && running;
        self.seen = Some(seen);
        if !self.onboarded {
            return;
        }

        let folder = self.shared.settings().folder;
        if started && folder != self.home.folder && self.next_home.is_none() {
            // The drive may be back.
            self.next_home = Home::open(&folder).ok();
        }
        let mut install = first || started;
        if self.server.is_none() {
            self.server = Server::start(self.targets.gsi_port, self.tx.clone()).ok();
            // Port 0 is only known now.
            install |= self.server.is_some();
        }
        if install {
            self.install_cfg();
        }
    }

    /// Not a test with another game.
    fn is_cs2(&self) -> bool {
        self.targets.game_exe.eq_ignore_ascii_case("cs2.exe")
    }

    fn cfg_dir(&self) -> Option<PathBuf> {
        let exe = self
            .seen
            .as_ref()
            .and_then(|s| s.game.as_ref()?.exe.clone());
        let find = || {
            gsi::find_cs2()
                .or_else(|| gsi::cs2_folder_of(&exe?))
                // A test must name its folder.
                .filter(|_| self.is_cs2())
        };
        let named = self.shared.settings().cs2_folder;
        let dir = self
            .targets
            .cfg_dir
            .clone()
            .or_else(|| Some(named.or_else(find)?.join("cfg")));
        dir.filter(|d| d.is_dir())
    }

    fn install_cfg(&mut self) {
        let Some(dir) = self.cfg_dir() else {
            self.cfg_problem = Some(
                "No clips can be made: CS2 was not found. Choose its folder in Settings.".into(),
            );
            return;
        };
        let port = self
            .server
            .as_ref()
            .map_or(self.targets.gsi_port, |s| s.port);
        match gsi::install(&dir, port) {
            Ok(cfg) => {
                self.token = Some(cfg.token);
                self.cfg_problem = None;
                self.restart_cs2 |= cfg.written && self.game_since.is_some();
            }
            Err(e) => {
                self.cfg_problem = Some(format!(
                    "No clips can be made: {e:#}. Check that the folder can be written to."
                ));
            }
        }
    }

    fn act(&mut self, actions: Vec<Action>) {
        for a in actions {
            match a {
                // Without a recording there is nothing to split; one that starts later has its own first file.
                Action::Split(seq) => self.files.split_after(seq),
                Action::Done(round) => self.files.settled(round),
                Action::Match(m) => drop(self.work.send(Work::Match(m))),
            }
        }
    }

    /// Brings the recorder to where it should be.
    fn drive(&mut self) {
        let now = Instant::now();
        let timing = self.deps.timing.clone();
        self.check_disk(now);
        // Before a new recording starts, because that also retries the jobs of finished sessions.
        self.files.hand_over(&self.work, &self.home);
        let want =
            self.game_since.is_some() && !self.paused && !self.low_disk && self.shutdown.is_empty();

        if self.recording.is_none() && self.files.is_empty() {
            if let Some(home) = self.next_home.take() {
                *lock(&self.shared.home) = home.clone();
                let old = std::mem::replace(&mut self.home, home);
                // The folder suggested before the setup was never used. These fail if anything is in it.
                let _ = std::fs::remove_dir(old.folder.join("clips"));
                let _ = std::fs::remove_dir(&old.folder);
                self.usage_at = None;
                let _ = self.work.send(Work::Recover(self.home.clone()));
                self.shared.emit(EngineEvent::LibraryChanged);
            }
        }
        if want && self.recording.is_none() && now >= self.retry_at {
            if let Err(e) = self.start_recording() {
                self.recording_failed(format!("Recording could not start: {e:#}."));
            }
        }

        let Some(r) = &mut self.recording else { return };
        let mut sent = Ok(());
        if !want && r.phase != Phase::Stopping {
            r.phase = Phase::Stopping;
            r.heard = now;
            sent = r.recorder.send(&Command::Stop);
        } else if r.phase == Phase::Recording && r.split.is_none() {
            let idle = self.tracker.is_idle() && self.files.open_for(now) > timing.idle_split;
            // One at a time: two requests before the same keyframe would be one split.
            let next = self.files.next_split().or(idle.then(|| self.tracker.seq()));
            if let Some(seq) = next {
                r.split = Some((seq, now));
                sent = r.recorder.send(&Command::Split);
            }
        }
        let patience = match r.phase {
            // Starting OBS and finishing a file take longer.
            Phase::Starting | Phase::Stopping => timing.hang * 3,
            Phase::Recording => timing.hang,
        };
        let split_lost =
            r.phase == Phase::Recording && r.split.is_some_and(|(_, at)| now - at > timing.hang);
        if now - r.heard > patience || split_lost {
            if let Some(hung) = self.recording_over("The recorder stopped answering.") {
                hung.kill();
            }
        } else if sent.is_err() {
            // It is on its way out; `RecorderGone` follows.
        } else if r.phase == Phase::Recording && now - r.since > timing.steady {
            self.failures = 0;
            self.failure = None;
        }
    }

    fn settle(&mut self) {
        match &self.recording {
            // It ends, and then its last file still has to be cut.
            Some(r) if r.phase == Phase::Stopping => {}
            Some(_) => self.settling.clear(),
            None if self.files.is_empty() => {
                for done in self.settling.drain(..) {
                    let _ = self.work.send(Work::Tell(done));
                }
            }
            None => {}
        }
    }

    fn start_recording(&mut self) -> Result<()> {
        let s = self.shared.settings();
        let session = Arc::new(Session::create(&self.home.work())?);
        // Jobs that failed before get another chance. Only now, when the new folder is locked: `recover` would
        // take it for one that was left behind.
        let _ = self.work.send(Work::Recover(self.home.clone()));
        let config = Config {
            out_dir: session.dir.clone(),
            window: self.targets.window.clone(),
            game_exe: self.targets.game_exe.clone(),
            voice_exes: self.targets.voice_exes(&s),
            mic_device: s.record_mic.then_some(s.mic_device),
            width: s.width,
            height: s.height,
            fps: s.fps,
            bitrate_kbps: s.bitrate_kbps,
            max_bitrate_kbps: s.max_bitrate_kbps,
            encoder: s.encoder.clone(),
            stretch: s.stretch,
            keys: s.record_keys.then(|| self.binds()),
        };
        let keys = config.keys.clone();
        self.run += 1;
        let log = self.home.work().join("recorder.log");
        let mut recorder =
            Recorder::start(&self.deps.recorder, config, &log, self.run, self.tx.clone())?;
        if keys.is_some() && self.player.playing {
            // CS2 said it before this recorder was there to hear it.
            let (at, playing) = (now_ms(), true);
            let _ = recorder.send(&Command::Playing { at, playing });
        }
        session.start_stats(stats::file(self.shared.paths.cache()));
        let margin = self.deps.timing.split_margin.as_millis() as u64;
        self.tracker.set_tail(u64::from(s.after_ms) + margin);
        let now = Instant::now();
        self.recording = Some(Recording {
            recorder,
            session,
            rules: Rules {
                min_kills: s.min_kills,
                before_ms: s.before_ms.into(),
                after_ms: s.after_ms.into(),
            },
            phase: Phase::Starting,
            since: now,
            heard: now,
            split: None,
            failure: None,
            encoder: None,
            x264_chosen: s.encoder == "x264",
            health: None,
            mic_peak: 0.0,
            keys,
        });
        Ok(())
    }

    fn recorder_said(&mut self, event: Event) {
        let Some(r) = &mut self.recording else { return };
        r.heard = Instant::now();
        let open = |file: PathBuf, started_at| {
            OpenFile::new(r.session.clone(), r.rules, &file, started_at)
        };
        match event {
            Event::Started {
                file,
                started_at,
                encoder,
            } => {
                info!("recording with {encoder} into {}", name(&file));
                self.files.begin(open(file, started_at), &self.tracker);
                r.session.count(|s| s.encoder = encoder.clone());
                r.encoder = Some(encoder);
                r.since = r.heard;
                if r.phase == Phase::Starting {
                    r.phase = Phase::Recording;
                }
            }
            Event::FileClosed {
                next,
                next_started_at,
                ..
            } => {
                info!("split: going on in {}", name(&next));
                let through = r.split.take().map_or(self.tracker.seq(), |(seq, _)| seq);
                self.files
                    .switch(through, open(next, next_started_at), &self.tracker);
            }
            Event::Health(h) => {
                r.mic_peak = r.mic_peak.max(h.peaks[2]);
                r.session.count(|s| {
                    s.frames = h.frames;
                    s.late_frames = h.late_frames;
                    s.skipped_frames = h.skipped_frames;
                });
                r.health = Some(h);
            }
            // The process ends next.
            Event::Stopped { .. } => {}
            Event::Failed { message } => r.failure = Some(message),
        }
    }

    /// The recorder is gone, or has hung and has to go. What it wrote is used as far as possible.
    fn recording_over(&mut self, why: &str) -> Option<Recorder> {
        let r = self.recording.take()?;
        // Anything it still says is about a file we no longer follow.
        self.run += 1;
        self.files.end(&self.tracker);
        let failed = r.phase != Phase::Stopping || r.failure.is_some();
        r.session.count(|s| {
            s.duration_ms = now_ms().saturating_sub(s.started_at);
            s.failed = failed;
            let SessionStats {
                duration_ms,
                frames,
                late_frames,
                skipped_frames,
                ..
            } = s;
            info!("the recorder ended after {duration_ms} ms: {frames} frames, {late_frames} late, {skipped_frames} skipped");
        });
        if failed {
            self.recording_failed(r.failure.unwrap_or_else(|| why.into()));
        }
        Some(r.recorder)
    }

    fn recording_failed(&mut self, why: String) {
        warn!("recording failed: {why}");
        let factor = [1, 2, 5, 10, 30, 60][self.failures.min(5) as usize];
        self.retry_at = Instant::now() + self.deps.timing.backoff * factor;
        self.failures += 1;
        self.failure = Some(why);
    }

    fn not_hung(&mut self) {
        if let Some(r) = &mut self.recording {
            let now = Instant::now();
            r.heard = now;
            r.split = r.split.map(|(seq, _)| (seq, now));
        }
    }

    fn check_disk(&mut self, now: Instant) {
        if self
            .usage_at
            .is_some_and(|at| now - at < self.deps.timing.poll * 5)
        {
            return;
        }
        // Nothing uses space while nothing is recorded, except the worker, which resets this.
        if self.usage_at.is_some() && self.game_since.is_none() {
            return;
        }
        self.usage_at = Some(now);
        self.usage = (self.deps.usage)(&self.home.library);
        // Three minutes at full bitrate: enough to finish the file and cut the clips.
        let stop = u64::from(self.shared.settings().max_bitrate_kbps) * 1000 / 8 * 180;
        self.low_disk = self.usage.free_bytes < if self.low_disk { stop * 2 } else { stop };
    }

    fn state(&self) -> RecordingState {
        let phase = self.recording.as_ref().map(|r| &r.phase);
        if self.paused {
            RecordingState::Paused
        } else if self.game_since.is_none() {
            RecordingState::Waiting
        } else if phase == Some(&Phase::Recording) {
            RecordingState::Recording
        } else if self.failures > 0 || self.low_disk {
            RecordingState::Failed
        } else {
            RecordingState::Starting
        }
    }

    fn publish(&mut self) {
        let round = self.tracker.current();
        let status = Status {
            state: self.state(),
            map: round.map(|r| r.info.map.clone()),
            round: round.map(|r| r.number),
            match_id: self.tracker.match_id().map(Into::into),
            kills: round.map_or(0, |r| r.total()),
            keeping: round.is_some_and(|r| r.kept),
            voice_app: self
                .seen
                .as_ref()
                .and_then(|s| Some(voice_name(s.voice.as_ref()?))),
            encoder: self.recording.as_ref().and_then(|r| r.encoder.clone()),
            warnings: self.warnings(),
            used_bytes: self.usage.used_bytes,
            free_bytes: self.usage.free_bytes,
        };
        if let Some(r) = self
            .recording
            .as_ref()
            .filter(|_| !status.warnings.is_empty())
        {
            r.session.count(|s| {
                for w in &status.warnings {
                    if !s.warnings.contains(&w.code) {
                        s.warnings.push(w.code.clone());
                    }
                }
            });
        }
        let mut last = lock(&self.shared.status);
        if *last != status {
            log_warnings(&last.warnings, &status.warnings);
            *last = status.clone();
            drop(last);
            self.shared.emit(EngineEvent::Status(status));
        }
    }
}

fn log_warnings(before: &[Warning], now: &[Warning]) {
    let new = |w: &&Warning, old: &[Warning]| !old.iter().any(|o| o.code == w.code);
    for w in now.iter().filter(|w| new(w, before)) {
        warn!("warning {}: {}", w.code, w.message);
    }
    for w in before.iter().filter(|w| new(w, now)) {
        info!("warning {} is over", w.code);
    }
}

pub fn name(file: &Path) -> std::borrow::Cow<'_, str> {
    file.file_name().unwrap_or_default().to_string_lossy()
}
