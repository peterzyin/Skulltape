//! Motion blur for the player, made in the background and kept in the cache. One job at a time, and it stands
//! aside: for CS2, and for every export.
use crate::{exports, system, App};
use anyhow::{bail, Context, Result};
use skulltape_media::{MotionPlan, Part};
use skulltape_types::{
    effects::{Effects, MotionEnd, MotionPart},
    Span,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tracing::{info, warn};

/// The player rarely shows more, and half of it is made about four times as fast as all of 1080.
const HEIGHT: u32 = 540;
/// About half an hour of clips.
const KEEP_BYTES: u64 = 1 << 30;

#[derive(Default)]
pub struct Jobs {
    /// Held by the one that runs.
    turn: Mutex<()>,
    /// Ends the newest one.
    cancel: Mutex<Arc<AtomicBool>>,
}

impl Jobs {
    pub fn stop(&self) {
        self.cancel.lock().unwrap().store(true, Ordering::Relaxed);
    }

    /// Ends the one before and takes its place.
    fn next(&self) -> Arc<AtomicBool> {
        let mine = Arc::new(AtomicBool::new(false));
        let mut newest = self.cancel.lock().unwrap();
        newest.store(true, Ordering::Relaxed);
        *newest = mine.clone();
        mine
    }
}

pub fn folder(cache: &Path) -> PathBuf {
    cache.join("motion")
}

fn plan(app: &App, id: &str, effects: &Effects, trim: Option<Span>) -> Result<MotionPlan> {
    let clip = exports::clip(app, id)?;
    let kills = exports::moments(&clip);
    MotionPlan::new(&app.tools, &clip.file, effects, &kills, trim, HEIGHT)
}

fn file(dir: &Path, part: &Part) -> PathBuf {
    dir.join(format!("{}.h264", part.key))
}

/// What the player cannot draw itself, in order. Empty if there is nothing.
pub fn parts(
    app: &App,
    id: &str,
    effects: &Effects,
    trim: Option<Span>,
) -> Result<Vec<MotionPart>> {
    let dir = folder(app.paths.cache());
    let parts = plan(app, id, effects, trim)?.parts;
    let part = |p: Part| {
        let file = file(&dir, &p);
        MotionPart {
            start_ms: p.span.0,
            end_ms: p.span.1,
            ready: file.exists(),
            times: p.times,
            file,
        }
    };
    Ok(parts.into_iter().map(part).collect())
}

/// Makes the part `from` and those after it, up to one that is there or the end of the trim. `made` hears of
/// each. Another call, or `Jobs::stop`, ends it with the error `cancelled`.
pub fn render(
    app: &App,
    id: &str,
    effects: &Effects,
    trim: Option<Span>,
    from: &Path,
    made: &dyn Fn(PathBuf),
) -> Result<MotionEnd> {
    let mine = app.motion.next();
    let _turn = app.motion.turn.lock().unwrap_or_else(|e| e.into_inner());
    // What waits here for an export begins when that is done.
    while !mine.load(Ordering::Relaxed) && exports::running(app) {
        thread::sleep(Duration::from_millis(100));
    }
    if mine.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    if game_runs() {
        return Ok(MotionEnd::Game);
    }
    let dir = folder(app.paths.cache());
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let plan = plan(app, id, effects, trim)?;
    let first = plan.parts.iter().position(|p| file(&dir, p) == from);
    let first = first.context("the clip has changed")?;
    let inside = |p: &Part| trim.is_none_or(|t| p.span.0 < t.end_ms as f64);
    let run = plan.run(first, |p| inside(p) && !file(&dir, p).exists());
    prune(&dir, &plan.parts);

    let started = Instant::now();
    let mut count = 0;
    let mut end = MotionEnd::Done;
    let mut done = |p: &Part| {
        count += 1;
        made(file(&dir, p));
        if game_runs() {
            end = MotionEnd::Game;
        }
        end == MotionEnd::Done
    };
    let result = plan.render(&app.tools, run, &|p| file(&dir, p), &mine, &mut done);
    let took = started.elapsed().as_millis();
    if mine.load(Ordering::Relaxed) {
        info!("motion blur of {id}: stopped after {count} parts, {took} ms");
        bail!("cancelled");
    }
    match &result {
        Ok(()) => info!("motion blur of {id}: {count} parts in {took} ms"),
        Err(e) => warn!("motion blur of {id}: failed after {count} parts, {took} ms: {e:#}"),
    }
    result.map(|()| end)
}

fn game_runs() -> bool {
    system::running()("cs2.exe")
}

/// Oldest first, but none of the clip that is being drawn.
fn prune(dir: &Path, needed: &[Part]) {
    let files = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<_> = files
        .filter_map(|f| {
            let about = f.metadata().ok()?;
            Some((about.modified().ok()?, about.len(), f.path()))
        })
        .collect();
    let mut bytes: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, size, path) in files {
        if bytes <= KEEP_BYTES {
            break;
        }
        if !needed.iter().any(|p| file(dir, p) == path) && fs::remove_file(&path).is_ok() {
            bytes -= size;
        }
    }
}

/// At start: what a run that did not end well left half written.
pub fn clean(cache: &Path) {
    let files = fs::read_dir(folder(cache)).into_iter().flatten().flatten();
    for file in files.filter(|f| skulltape_media::is_leftover(&f.path())) {
        let _ = fs::remove_file(file.path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_job_ends_the_one_before() {
        let jobs = Jobs::default();
        let first = jobs.next();
        assert!(!first.load(Ordering::Relaxed));
        let second = jobs.next();
        assert!(first.load(Ordering::Relaxed) && !second.load(Ordering::Relaxed));
        jobs.stop();
        assert!(second.load(Ordering::Relaxed));
    }
}
