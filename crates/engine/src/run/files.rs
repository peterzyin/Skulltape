//! Which rounds are in which file. A file becomes a job once all its rounds are settled.
use crate::{
    jobs::{Home, Job, Part, Rules, Session, Work},
    tracker::{Round, Tracker},
};
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    sync::{mpsc::Sender, Arc},
    time::{Duration, Instant},
};

pub struct OpenFile {
    session: Arc<Session>,
    rules: Rules,
    name: String,
    started_at: u64,
    since: Instant,
    /// Set when it is closed.
    rounds: Vec<u64>,
    /// The job file as it is on disk.
    saved: Option<Job>,
}

impl OpenFile {
    pub fn new(session: Arc<Session>, rules: Rules, file: &Path, started_at: u64) -> Self {
        Self {
            session,
            rules,
            name: super::name(file).into_owned(),
            started_at,
            since: Instant::now(),
            rounds: vec![],
            saved: None,
        }
    }
}

#[derive(Default)]
pub struct Files {
    open: Option<OpenFile>,
    /// Complete, but a round in it can still change.
    closed: Vec<OpenFile>,
    /// Splits to ask for, each after this round.
    splits: VecDeque<u64>,
    /// The first round that can be in the open file.
    first: u64,
    done: BTreeMap<u64, Round>,
    /// When the files holding a round start. More than one if the recorder was restarted during it.
    starts: BTreeMap<u64, Vec<u64>>,
}

impl Files {
    pub fn is_empty(&self) -> bool {
        self.open.is_none() && self.closed.is_empty()
    }

    /// The first file of a recording.
    pub fn begin(&mut self, file: OpenFile, tracker: &Tracker) {
        self.splits.clear();
        self.first = tracker.current().map_or(tracker.seq() + 1, |r| r.seq);
        self.open = Some(file);
        self.note_starts(tracker.seq());
    }

    /// The recorder went on in a new file.
    pub fn switch(&mut self, through: u64, next: OpenFile, tracker: &Tracker) {
        // Splitting takes up to a second. A kill in that time is still in the old file.
        let early = |r: &&Round| r.kills.first().is_some_and(|k| k.at < next.started_at);
        let last = self
            .done
            .values()
            .chain(tracker.open_rounds())
            .filter(early)
            .map(|r| r.seq)
            .max();
        self.close(through.max(last.unwrap_or(0)));
        self.first = self.first.max(through + 1);
        self.open = Some(next);
    }

    /// The recording is over. A round still being played can go on in the next one.
    pub fn end(&mut self, tracker: &Tracker) {
        self.close(tracker.seq());
        self.splits.clear();
    }

    fn close(&mut self, through: u64) {
        self.note_starts(through);
        if let Some(mut file) = self.open.take() {
            file.rounds = (self.first..=through).collect();
            self.closed.push(file);
        }
    }

    fn note_starts(&mut self, through: u64) {
        let Some(file) = &self.open else { return };
        for seq in self.first..=through {
            let starts = self.starts.entry(seq).or_default();
            if starts.last() != Some(&file.started_at) {
                starts.push(file.started_at);
            }
        }
    }

    pub fn split_after(&mut self, seq: u64) {
        if self.open.is_some() {
            self.splits.push_back(seq);
        }
    }

    pub fn next_split(&mut self) -> Option<u64> {
        self.splits.pop_front()
    }

    /// How long the open file has been growing.
    pub fn open_for(&self, now: Instant) -> Duration {
        self.open.as_ref().map_or(Duration::ZERO, |f| now - f.since)
    }

    pub fn settled(&mut self, round: Round) {
        self.done.insert(round.seq, round);
    }

    /// Writes down every round with something to lose, also the one being played.
    pub fn save(&mut self, tracker: &Tracker) {
        self.note_starts(tracker.seq());
        let playing: Vec<u64> = (self.first..=tracker.seq()).collect();
        let (done, starts) = (&self.done, &self.starts);
        let find = |seq: &u64| {
            done.get(seq)
                .or_else(|| tracker.open_rounds().find(|r| r.seq == *seq))
        };
        let open = self.open.iter_mut().map(|f| (f, Some(&playing)));
        for (file, rounds) in self.closed.iter_mut().map(|f| (f, None)).chain(open) {
            let rounds = rounds.unwrap_or(&file.rounds).iter().filter_map(find);
            let job = job(file, rounds, starts);
            save(file, &job);
        }
    }

    /// Gives the files whose rounds are all settled to the worker.
    pub fn hand_over(&mut self, work: &Sender<Work>, home: &Home) {
        let settled = |f: &OpenFile| f.rounds.iter().all(|seq| self.done.contains_key(seq));
        let (ready, waiting) = std::mem::take(&mut self.closed)
            .into_iter()
            .partition(settled);
        self.closed = waiting;
        for mut file in ready {
            let job = job(
                &file,
                file.rounds.iter().filter_map(|seq| self.done.get(seq)),
                &self.starts,
            );
            save(&mut file, &job);
            let _ = work.send(Work::Job(file.session, job, home.clone()));
        }
        let open = self.open.iter().map(|_| self.first);
        let needed = self
            .closed
            .iter()
            .flat_map(|f| f.rounds.first().copied())
            .chain(open)
            .min();
        self.done.retain(|seq, _| needed.is_some_and(|n| *seq >= n));
        self.starts
            .retain(|seq, _| needed.is_some_and(|n| *seq >= n));
    }
}

fn save(file: &mut OpenFile, job: &Job) {
    let worth_it = job
        .rounds
        .iter()
        .any(|p| p.round.kept || p.round.total() > 0);
    if worth_it && file.saved.as_ref() != Some(job) {
        if let Err(e) = file.session.save(job) {
            // The job still runs from memory; only a crash would lose it.
            tracing::warn!("{e:#}");
        }
        file.saved = Some(job.clone());
    }
}

fn job<'a>(
    file: &OpenFile,
    rounds: impl Iterator<Item = &'a Round>,
    starts: &BTreeMap<u64, Vec<u64>>,
) -> Job {
    let part = |r: &Round| {
        let next = starts
            .get(&r.seq)
            .and_then(|s| s.iter().find(|at| **at > file.started_at));
        let mut round = r.clone();
        round
            .kills
            .retain(|k| k.at >= file.started_at && next.is_none_or(|n| k.at < *n));
        if next.is_some() {
            // Their time is unknown, so they go to the last file.
            round.late_kills = 0;
            round.late_after = None;
        }
        Part {
            elsewhere: r.total() - round.total(),
            round,
        }
    };
    Job {
        file: file.name.clone(),
        started_at: file.started_at,
        rules: file.rules,
        rounds: rounds.map(part).collect(),
        round_file: None,
        clips: vec![],
    }
}
