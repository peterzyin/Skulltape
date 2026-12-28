//! From a finished file to clips. Everything a job needs is in its job file before anything is moved,
//! so that a crash at any point only means doing the rest later.
use crate::{
    keylog,
    run::{self, Msg},
    stats,
    tracker::{local_time, Round},
    EngineEvent, Shared,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use skulltape_library::{write_json, Library};
use skulltape_media::Tools;
use skulltape_types::{
    default_mix, effects::Effects, map_title, now_ms, recorder::KEYS_FILE, Clip, Match,
    SessionStats, Span,
};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        mpsc::{Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tracing::{info, warn};

/// The parts of `skulltape-media` a job needs. Tests replace it, because their files are no videos.
pub trait Media: Send + Sync {
    fn duration_ms(&self, file: &Path) -> Result<u64>;
    fn cut(&self, from: &Path, want: Span, to: &Path) -> Result<Span>;
    fn thumbnail(&self, from: &Path, at_ms: u64, to: &Path) -> Result<()>;
}

impl Media for Tools {
    fn duration_ms(&self, file: &Path) -> Result<u64> {
        Ok(skulltape_media::probe(self, file)?.duration_ms)
    }
    fn cut(&self, from: &Path, want: Span, to: &Path) -> Result<Span> {
        skulltape_media::cut(self, from, want, to)
    }
    fn thumbnail(&self, from: &Path, at_ms: u64, to: &Path) -> Result<()> {
        skulltape_media::thumbnail(self, from, at_ms, to)
    }
}

/// The clips folder and its library.
#[derive(Clone)]
pub struct Home {
    pub folder: PathBuf,
    pub library: Arc<Library>,
}

impl Home {
    pub fn open(folder: &Path) -> Result<Self> {
        Ok(Self {
            folder: folder.into(),
            library: Arc::new(Library::open(folder)?),
        })
    }

    pub fn work(&self) -> PathBuf {
        self.folder.join("work")
    }
}

/// The settings a recording was started with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    pub min_kills: u32,
    pub before_ms: u64,
    pub after_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    /// Name inside the session folder.
    pub file: String,
    /// Wall clock of its first frame.
    pub started_at: u64,
    pub rules: Rules,
    pub rounds: Vec<Part>,
    /// Where the round file goes, relative to the clips folder. Set before it is moved.
    pub round_file: Option<PathBuf>,
    pub clips: Vec<PlannedClip>,
}

/// What one file has of a round. Normally all of it, but a round goes on in a new file when the
/// recorder crashes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub round: Round,
    /// Kills of the same round in other files.
    pub elsewhere: u32,
}

impl Part {
    pub fn wanted(&self, rules: &Rules) -> bool {
        let here = self.round.total();
        self.round.kept || (here > 0 && here + self.elsewhere >= rules.min_kills)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedClip {
    seq: u64,
    id: String,
    /// Relative to the clips folder.
    file: PathBuf,
}

/// `work/<session id>/`: the files of one recorder run. Locked while an engine uses it, so that another
/// one leaves it alone. Removes the folder at the end if nothing is left in it.
pub struct Session {
    pub dir: PathBuf,
    lock: Option<File>,
    /// Written to this file at the end, which is after the last clip. `None` for a run of the past.
    stats: Mutex<Option<(PathBuf, SessionStats)>>,
}

impl Session {
    pub fn create(work: &Path) -> Result<Self> {
        let name = local_time(now_ms());
        let free = |n: &u32| !work.join(numbered(&name, *n)).exists();
        let n = (1..).find(free).context("no free name")?;
        let dir = work.join(numbered(&name, n));
        fs::create_dir_all(&dir).with_context(|| format!("could not create {}", dir.display()))?;
        Self::claim(&dir)
    }

    fn claim(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir.join("jobs"))?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(true)
            .share_mode(0)
            .open(dir.join("lock"))?;
        Ok(Self {
            dir: dir.into(),
            lock: Some(lock),
            stats: Mutex::default(),
        })
    }

    /// The recorder runs from now on.
    pub fn start_stats(&self, file: PathBuf) {
        let stats = SessionStats {
            started_at: now_ms(),
            ..SessionStats::default()
        };
        *crate::lock(&self.stats) = Some((file, stats));
    }

    pub fn count(&self, change: impl FnOnce(&mut SessionStats)) {
        if let Some((_, stats)) = &mut *crate::lock(&self.stats) {
            change(stats);
        }
    }

    pub fn job_path(&self, file: &str) -> PathBuf {
        self.dir.join("jobs").join(file).with_extension("json")
    }

    pub fn save(&self, job: &Job) -> Result<()> {
        // Also makes `jobs` again: another `Session` that had this folder for a moment may have tidied it away.
        write_json(&self.job_path(&job.file), job)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some((file, stats)) = crate::lock(&self.stats).take() {
            if let Err(e) = stats::add(&file, &stats) {
                warn!("could not write {}: {e}", file.display());
            }
        }
        drop(self.lock.take());
        let _ = fs::remove_file(self.dir.join("lock"));
        // Fails when a job is left, which is the point.
        if fs::remove_dir(self.dir.join("jobs")).is_ok() {
            // Every clip has its part by now.
            let _ = fs::remove_file(self.dir.join(KEYS_FILE));
            // Only the newest OBS log is worth keeping.
            let _ = fs::rename(self.dir.join("obs.log"), self.dir.with_file_name("obs.log"));
            let _ = fs::remove_dir(&self.dir);
        }
    }
}

fn numbered(name: &str, n: u32) -> String {
    if n == 1 {
        name.into()
    } else {
        format!("{name}-{n}")
    }
}

pub enum Work {
    /// A finished file. It is deleted if no round in it is worth keeping.
    Job(Arc<Session>, Job, Home),
    /// Its score, result or stats changed.
    Match(Match),
    /// Finish what earlier runs left behind.
    Recover(Home),
    /// Answer when everything before this is done.
    Tell(Sender<()>),
}

/// Does the slow file work, one thing at a time.
pub struct Worker {
    shared: Arc<Shared>,
    tx: Sender<Msg>,
    /// How long to wait for a file that another program still has open.
    busy: Duration,
    matches: HashMap<String, Match>,
    /// The library that has this match, the newest one if there are several.
    stored: HashMap<String, Arc<Library>>,
    failed: BTreeMap<PathBuf, String>,
}

impl Worker {
    pub fn new(shared: Arc<Shared>, tx: Sender<Msg>, busy: Duration) -> Self {
        Self {
            shared,
            tx,
            busy,
            matches: HashMap::new(),
            stored: HashMap::new(),
            failed: BTreeMap::new(),
        }
    }

    /// Ends when the sender is dropped.
    pub fn run(mut self, work: Receiver<Work>) {
        for w in work {
            match w {
                Work::Job(session, job, home) => self.job(&session, job, &home),
                Work::Match(m) => {
                    if let Some(library) = self.stored.get(&m.id) {
                        if let Err(e) = library.put_match(&m) {
                            warn!("{e:#}");
                        }
                        self.shared.emit(EngineEvent::LibraryChanged);
                    }
                    self.matches.insert(m.id.clone(), m);
                }
                Work::Recover(home) => {
                    self.recover(&home);
                    self.sweep(&home);
                }
                Work::Tell(done) => {
                    let _ = done.send(());
                    continue;
                }
            }
            let _ = self.tx.send(Msg::Worked {
                failed: self.failed.values().next().cloned(),
            });
        }
    }

    fn job(&mut self, session: &Session, mut job: Job, home: &Home) {
        let path = session.job_path(&job.file);
        match self.process(session, &mut job, home) {
            Ok(()) => {
                self.failed.remove(&path);
                if let Err(e) = fs::remove_file(&path) {
                    if e.kind() != io::ErrorKind::NotFound {
                        warn!("could not delete {}: {e}", path.display());
                    }
                }
            }
            Err(e) => {
                warn!("no clip from {}: {e:#}", path.display());
                let round = job.rounds.first().map_or("A round".into(), |p| {
                    format!(
                        "Round {} on {}",
                        p.round.number,
                        map_title(&p.round.info.map)
                    )
                });
                self.failed.insert(
                    path,
                    format!("{round} could not be saved as a clip yet ({e:#}). The recording is safe and will be tried again."),
                );
            }
        }
        self.sweep(home);
    }

    fn process(&mut self, session: &Session, job: &mut Job, home: &Home) -> Result<()> {
        let source = session.dir.join(&job.file);
        let rules = job.rules;
        session.count(|s| s.rounds += job.rounds.len() as u32);
        for p in job.rounds.iter().filter(|p| !p.wanted(&rules)) {
            let (map, n, kills) = (&p.round.info.map, p.round.number, p.round.total());
            let min = rules.min_kills;
            info!("no clip of round {n} on {map}: {kills} kills here, {min} needed");
        }
        let wanted: Vec<Part> = job
            .rounds
            .iter()
            .filter(|p| p.wanted(&rules))
            .cloned()
            .collect();
        let Some(first) = wanted.first() else {
            if let Err(e) = self.patiently(|| fs::remove_file(&source)) {
                // Without a job, `recover` deletes it later.
                warn!("could not delete {}: {e}", source.display());
            }
            return Ok(());
        };

        let relative = |p: &Path| {
            p.strip_prefix(std::path::absolute(&home.folder)?)
                .map(PathBuf::from)
                .context("odd path")
        };
        let round_file = match &job.round_file {
            Some(file) => home.folder.join(file),
            None => {
                let r = &first.round;
                let (id, map) = (&r.info.id, &r.info.map);
                let file = home.library.clip_paths(id, map, r.number, r.total()).round;
                job.round_file = Some(relative(&file)?);
                session.save(job)?;
                file
            }
        };
        if source.exists() {
            fs::create_dir_all(round_file.parent().context("no folder")?)?;
            self.patiently(|| fs::rename(&source, &round_file))
                .context("could not move the recording")?;
        }
        if !round_file.exists() {
            // Deleted by hand. There is nothing left to do.
            return Ok(());
        }

        let duration = self.shared.media.duration_ms(&round_file)?;
        for part in &wanted {
            let r = in_file(&part.round, job.started_at, duration);
            let planned = match job.clips.iter().find(|c| c.seq == r.seq) {
                Some(c) => c.clone(),
                None => {
                    let base = format!("{}_r{}", r.info.id, r.number);
                    let free = |id: &String| home.library.clip(id).is_none();
                    let id = (1..)
                        .map(|n| numbered(&base, n))
                        .find(free)
                        .context("no free id")?;
                    let library = &home.library;
                    let paths = library.clip_paths(&r.info.id, &r.info.map, r.number, r.total());
                    let file = relative(&paths.clip)?;
                    let planned = PlannedClip {
                        seq: r.seq,
                        id,
                        file,
                    };
                    job.clips.push(planned.clone());
                    session.save(job)?;
                    planned
                }
            };
            if home.library.clip(&planned.id).is_some() {
                // The app died right after this one was finished.
                continue;
            }
            let began = Instant::now();
            let file = std::path::absolute(home.folder.join(&planned.file))?;
            fs::create_dir_all(file.parent().context("no folder")?)?;
            let span = self.shared.media.cut(
                &round_file,
                clip_span(&r, job.started_at, duration, &rules),
                &file,
            )?;
            let started_at = job.started_at + span.start_ms;
            let length = span.end_ms - span.start_ms;
            let keys = write_keys(&session.dir, &file, job.started_at, duration);
            let look = self.shared.settings().new_clip_keys;
            let look = look.filter(|_| keys.is_some());
            let clip = Clip {
                id: planned.id,
                match_id: r.info.id.clone(),
                name: None,
                map: r.info.map.clone(),
                round: r.number,
                late_kills: r.late_kills,
                started_at,
                duration_ms: length,
                bytes: fs::metadata(&file)?.len(),
                thumbnail: thumbnail(&*self.shared.media, &file, &r.kills, started_at, length),
                keys,
                file,
                round_file: Some(std::path::absolute(&round_file)?),
                round_started_at: Some(job.started_at),
                round_duration_ms: Some(duration),
                favourite: false,
                kept: r.kept,
                trim: None,
                mix: default_mix(),
                effects: look.map(|keys| Effects {
                    keys,
                    ..Effects::default()
                }),
                kills: r.kills,
            };
            self.store_match(&r.info, home)?;
            home.library.put_clip(&clip)?;
            let took = began.elapsed().as_millis();
            let waited = now_ms().saturating_sub(job.started_at + duration);
            info!(
                "clip {} made in {took} ms, {waited} ms after its file ended",
                clip.id
            );
            session.count(|s| {
                s.clips += 1;
                s.slowest_clip_ms = s.slowest_clip_ms.max(waited);
            });
            self.shared.emit(EngineEvent::LibraryChanged);
        }
        Ok(())
    }

    /// The match as it is by now, not as it was when the round ended.
    fn store_match(&mut self, at_round_end: &Match, home: &Home) -> Result<()> {
        let id = &at_round_end.id;
        let stored = self.stored.get(id);
        // The clips folder can change in the middle of a match.
        if stored.is_some_and(|library| Arc::ptr_eq(library, &home.library)) {
            return Ok(());
        }
        let newest = self.matches.get(id);
        // After a crash the library knows more than the job.
        if newest.is_some() || !home.library.groups().iter().any(|g| g.info.id == *id) {
            home.library.put_match(newest.unwrap_or(at_round_end))?;
        }
        self.stored.insert(id.clone(), home.library.clone());
        Ok(())
    }

    fn sweep(&self, home: &Home) {
        let settings = self.shared.settings();
        match home.library.sweep(now_ms(), &settings) {
            Ok(s) if s.rounds + s.clips > 0 => {
                let (rounds, clips, mb) = (s.rounds, s.clips, s.bytes >> 20);
                info!("sweep: deleted {rounds} full rounds and {clips} clips, {mb} MB");
                self.shared.emit(EngineEvent::LibraryChanged);
            }
            Ok(_) => {}
            Err(e) => warn!("sweep: {e:#}"),
        }
    }

    fn recover(&mut self, home: &Home) {
        self.failed.retain(|path, _| path.exists());
        // What FFmpeg was writing when the app was killed.
        for dir in entries(&home.folder.join("clips")).into_iter().chain([
            home.folder.join("exports"),
            self.shared.settings().exports(),
        ]) {
            for file in entries(&dir)
                .iter()
                .filter(|f| skulltape_media::is_leftover(f))
            {
                let _ = fs::remove_file(file);
            }
        }
        for dir in entries(&home.work()) {
            let name = run::name(&dir);
            // Only folders with a name we give.
            if name.len() < 19
                || !name
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '-' || c == '_')
            {
                continue;
            }
            // Locked: another engine, or this one, still uses it.
            let Ok(session) = Session::claim(&dir) else {
                continue;
            };
            for path in with_extension(&dir.join("jobs"), "json") {
                match fs::read(&path)
                    .map_err(anyhow::Error::from)
                    .and_then(|b| Ok(serde_json::from_slice(&b)?))
                {
                    Ok(job) => self.job(&session, job, home),
                    Err(e) => {
                        let text = format!("The job file {} cannot be read ({e:#}). The recordings beside it are kept.", path.display());
                        self.failed.insert(path, text);
                    }
                }
            }
            if with_extension(&dir.join("jobs"), "json").is_empty() {
                let left = with_extension(&dir.join("jobs"), "tmp")
                    .into_iter()
                    .chain(with_extension(&dir, "mp4"));
                for file in left {
                    // One that is still being written goes next time.
                    let _ = fs::remove_file(file);
                }
            }
        }
    }

    /// The recorder of a crashed app may still be finishing its file, and virus scanners like new ones.
    fn patiently(&self, mut action: impl FnMut() -> io::Result<()>) -> io::Result<()> {
        let start = Instant::now();
        loop {
            match action() {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(_) if start.elapsed() < self.busy => thread::sleep(Duration::from_millis(50)),
                result => return result,
            }
        }
    }
}

/// At the first kill, or in the middle when nobody knows when it was. A clip without one is still a clip.
pub fn thumbnail(
    media: &dyn Media,
    clip: &Path,
    kills: &[skulltape_types::Kill],
    started_at: u64,
    length: u64,
) -> Option<PathBuf> {
    let to = clip.with_extension("jpg");
    let first = kills
        .iter()
        .map(|k| k.at.saturating_sub(started_at))
        .find(|at| *at < length);
    match media.thumbnail(clip, first.unwrap_or(length / 2), &to) {
        Ok(()) => Some(to),
        Err(e) => {
            warn!("no thumbnail: {e:#}");
            None
        }
    }
}

/// The keys of the whole round go beside the clip. Without them it is still a clip.
fn write_keys(session: &Path, clip: &Path, started_at: u64, duration: u64) -> Option<PathBuf> {
    let to = clip.with_extension("keys");
    let write = || -> Result<bool> {
        let Some(log) = keylog::cut(session, started_at, started_at + duration)? else {
            return Ok(false);
        };
        fs::write(&to, serde_json::to_vec(&log)?)?;
        Ok(true)
    };
    match write() {
        Ok(written) => written.then_some(to),
        Err(e) => {
            warn!("no keys: {e:#}");
            let _ = fs::remove_file(&to);
            None
        }
    }
}

/// A kill the file does not reach (the recorder had hung, or the clock was changed) has no known time.
fn in_file(round: &Round, started_at: u64, duration: u64) -> Round {
    let mut r = round.clone();
    let end = started_at + duration;
    let (inside, outside): (Vec<_>, Vec<_>) = r
        .kills
        .into_iter()
        .partition(|k| (started_at..=end).contains(&k.at));
    r.kills = inside;
    if let Some(first) = outside.first() {
        r.late_kills += outside.len() as u32;
        r.late_after = Some(r.late_after.unwrap_or(first.at).min(end));
    }
    r
}

/// What to cut, as offsets inside the file.
fn clip_span(r: &Round, started_at: u64, duration: u64, rules: &Rules) -> Span {
    let first = r
        .kills
        .first()
        .map(|k| k.at)
        .into_iter()
        .chain(r.late_after)
        .min();
    let start = match first {
        Some(at) => at.saturating_sub(rules.before_ms),
        None => r.started,
    };
    let last = r.kills.last().map_or(0, |k| k.at + rules.after_ms);
    // Without an end it was still being played when the app died.
    let ended = r.ended.unwrap_or(u64::MAX);
    let end = if r.late_kills > 0 {
        last.max(ended.saturating_add(rules.after_ms))
    } else if r.kills.is_empty() {
        ended
    } else {
        last
    };
    let inside = |at: u64| at.saturating_sub(started_at).min(duration);
    let span = Span {
        start_ms: inside(start),
        end_ms: inside(end),
    };
    if span.start_ms < span.end_ms {
        span
    } else {
        Span {
            start_ms: 0,
            end_ms: duration,
        }
    }
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    paths.sort();
    paths
}

fn with_extension(dir: &Path, extension: &str) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == extension))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use skulltape_types::{Kill, MatchResult};

    const RULES: Rules = Rules {
        min_kills: 1,
        before_ms: 6_000,
        after_ms: 4_000,
    };

    /// A round from 100 s to 160 s in a file that starts at 98 s and is 65 s long.
    fn span(kills: &[u64], late: Option<u64>, ended: Option<u64>) -> (u64, u64) {
        let info = Match {
            id: "m".into(),
            map: "de_dust2".into(),
            mode: "competitive".into(),
            started_at: 0,
            score: None,
            result: MatchResult::Unfinished,
            stats: None,
        };
        let round = Round {
            seq: 1,
            info,
            number: 1,
            started: 100_000,
            ended,
            kills: kills
                .iter()
                .map(|&at| Kill {
                    at,
                    weapon: String::new(),
                    headshot: false,
                })
                .collect(),
            late_kills: late.is_some() as u32,
            late_after: late,
            kept: false,
        };
        let s = clip_span(&in_file(&round, 98_000, 65_000), 98_000, 65_000, &RULES);
        (s.start_ms, s.end_ms)
    }

    #[test]
    fn a_job_is_saved_even_if_its_folder_was_tidied_away() {
        let work = std::env::temp_dir().join(format!("skulltape-session-{}", std::process::id()));
        let session = Session::create(&work).unwrap();
        fs::remove_dir(session.dir.join("jobs")).unwrap();
        let job = Job {
            file: "round_1.mp4".into(),
            started_at: 0,
            rules: RULES,
            rounds: vec![],
            round_file: None,
            clips: vec![],
        };
        session.save(&job).unwrap();
        assert!(session.job_path(&job.file).exists());
        drop(session);
        fs::remove_dir_all(work).unwrap();
    }

    #[test]
    fn a_clip_goes_around_its_kills() {
        let ended = Some(160_000);
        assert_eq!(span(&[120_000, 130_000], None, ended), (16_000, 36_000));
        assert_eq!(
            span(&[101_000], None, ended),
            (0, 7_000),
            "clamped to the start of the file"
        );
        assert_eq!(
            span(&[161_000], None, ended),
            (57_000, 65_000),
            "clamped to its end"
        );
    }

    #[test]
    fn a_late_kill_extends_it_to_the_end_of_the_round() {
        assert_eq!(
            span(&[120_000], Some(125_000), Some(160_000)),
            (16_000, 65_000)
        );
        assert_eq!(span(&[], Some(125_000), Some(150_000)), (21_000, 56_000));
        assert_eq!(
            span(&[150_000], Some(125_000), Some(160_000)),
            (21_000, 65_000),
            "the late one may be first"
        );
    }

    #[test]
    fn a_kept_round_without_kills_is_the_whole_round() {
        assert_eq!(span(&[], None, Some(160_000)), (2_000, 62_000));
    }

    #[test]
    fn a_round_cut_short_by_a_crash() {
        assert_eq!(span(&[120_000], None, None), (16_000, 26_000));
        assert_eq!(span(&[], None, None), (2_000, 65_000));
    }

    #[test]
    fn a_kill_the_file_does_not_reach_still_gives_a_clip() {
        assert_eq!(span(&[170_000], None, Some(180_000)), (59_000, 65_000));
    }
}
