//! Exports, for the window and for anything else that asks: nothing here needs a window.
use crate::App;
use anyhow::{bail, ensure, Context, Result};
use skulltape_library::safe_name;
use skulltape_media::{self as media, Export, Look, Moment, Piece};
use skulltape_types::{
    effects::Effects, keys::KeyLog, tidy_name, Clip, ExportRequest, ExportResult, MontageExport,
    MontagePart,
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

/// A cancelled job needs a moment to end its FFmpeg.
const HAND_OVER: Duration = Duration::from_secs(3);

/// Blocks until the file is there. `progress` gets 0 to 1. While it runs, `cancel` with the clip's id ends it,
/// and the error is then `cancelled`.
pub fn run(
    app: &App,
    request: &ExportRequest,
    progress: &mut dyn FnMut(f32),
) -> Result<ExportResult> {
    let limit = limit_text(request.limit_mb);
    let effects = drawn(&request.effects).map_or("", |_| ", with effects");
    let what = format!("export of {}, {limit}{effects}", request.clip_id);
    let result = alone(app, &request.clip_id, &what, |cancel| {
        export(app, request, cancel, progress)
    })?;
    app.engine.refresh_usage();
    Ok(result)
}

/// The same for a montage as it is in the request, saved or not. `cancel` takes the montage's id.
pub fn run_montage(
    app: &App,
    request: &MontageExport,
    progress: &mut dyn FnMut(f32),
) -> Result<ExportResult> {
    let id = &request.montage.id;
    let (limit, count) = (limit_text(request.limit_mb), request.montage.parts.len());
    let what = format!("export of montage {id:?} with {count} clips, {limit}");
    let result = alone(app, id, &what, |cancel| {
        export_montage(app, request, cancel, progress)
    })?;
    app.engine.refresh_usage();
    Ok(result)
}

fn limit_text(limit_mb: Option<u32>) -> String {
    limit_mb.map_or("original quality".into(), |mb| format!("at most {mb} MB"))
}

/// Runs the only job of this clip or montage, which `cancel` with its id ends.
fn alone<T>(
    app: &App,
    id: &str,
    what: &str,
    job: impl FnOnce(&AtomicBool) -> Result<T>,
) -> Result<T> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let asked = Instant::now();
    loop {
        let mut running = app.exports.lock().unwrap();
        match running.get(id) {
            None => {
                running.insert(id.into(), cancelled.clone());
                break;
            }
            Some(other) => ensure!(
                other.load(Ordering::Relaxed) && asked.elapsed() < HAND_OVER,
                "this is already being exported"
            ),
        }
        drop(running);
        thread::sleep(Duration::from_millis(20));
    }
    // Blur for the player can wait, and begins again when this is done.
    app.motion.stop();
    info!("{what}: started");
    let started = Instant::now();
    let result = job(&cancelled);
    app.exports.lock().unwrap().remove(id);
    let took = started.elapsed().as_millis();
    match &result {
        Ok(_) => info!("{what}: done in {took} ms"),
        Err(_) if cancelled.load(Ordering::Relaxed) => {
            info!("{what}: cancelled after {took} ms");
            bail!("cancelled");
        }
        Err(e) => warn!("{what}: failed after {took} ms: {e:#}"),
    }
    result
}

pub fn running(app: &App) -> bool {
    !app.exports.lock().unwrap().is_empty()
}

/// Does nothing when no export of this clip or montage runs.
pub fn cancel(app: &App, id: &str) {
    if let Some(c) = app.exports.lock().unwrap().get(id) {
        c.store(true, Ordering::Relaxed);
    }
}

pub fn clip(app: &App, id: &str) -> Result<Clip> {
    let clip = app.engine.library().clip(id);
    clip.context("this clip no longer exists")
}

/// The effects, if there is anything to draw.
fn drawn(effects: &Option<Effects>) -> Option<&Effects> {
    effects.as_ref().filter(|e| !e.is_plain())
}

/// The kills as offsets in the file. One from before it is not in it.
pub fn moments(c: &Clip) -> Vec<Moment> {
    let moment = |k: &skulltape_types::Kill| {
        let at_ms = k.at.checked_sub(c.started_at)?;
        let headshot = k.headshot;
        Some(Moment { at_ms, headshot })
    };
    c.kills.iter().filter_map(moment).collect()
}

/// Only read when they are drawn.
fn key_log(app: &App, c: &Clip, effects: &Effects) -> Result<Option<KeyLog>> {
    if !effects.keys.on {
        return Ok(None);
    }
    app.engine.library().key_log(&c.id)
}

/// Passes on only the steps that can be seen.
fn steps(progress: &mut dyn FnMut(f32)) -> impl FnMut(f32) + '_ {
    let mut last = -1.0;
    move |done| {
        if done - last >= 0.01 || done >= 1.0 {
            last = done;
            progress(done);
        }
    }
}

fn export(
    app: &App,
    rq: &ExportRequest,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<ExportResult> {
    let c = clip(app, &rq.clip_id)?;
    let effects = drawn(&rq.effects);
    let name = clip_name(&c, effects.is_some(), rq.limit_mb)?;
    write(app, &name, rq.limit_mb, rq.copy, |to| {
        let mut progress = steps(progress);
        let job = Export {
            from: &c.file,
            to,
            trim: rq.trim,
            mix: &rq.mix,
            cancel,
        };
        match (effects, rq.limit_mb) {
            (Some(effects), limit) => {
                let keys = key_log(app, &c, effects)?;
                let look = Look {
                    effects,
                    kills: &moments(&c),
                    keys: keys.as_ref(),
                    started_at: c.started_at,
                };
                media::export_effects(&app.tools, &job, &look, limit, &mut progress)
            }
            (None, Some(mb)) => media::export_sized(&app.tools, &job, mb, &mut progress),
            (None, None) => media::export_full(&app.tools, &job, &mut progress),
        }
    })
}

/// What a part of a montage needs of its clip.
struct Source<'a> {
    part: &'a MontagePart,
    clip: Clip,
    kills: Vec<Moment>,
    keys: Option<KeyLog>,
}

impl<'a> Source<'a> {
    fn new(app: &App, part: &'a MontagePart, number: usize) -> Result<Self> {
        let clip = app.engine.library().clip(&part.clip_id);
        let clip = clip.with_context(|| format!("clip {number} no longer exists"))?;
        let keys = match drawn(&part.effects) {
            Some(effects) => key_log(app, &clip, effects)?,
            None => None,
        };
        Ok(Self {
            part,
            kills: moments(&clip),
            keys,
            clip,
        })
    }

    fn piece(&self) -> Piece<'_> {
        Piece {
            from: &self.clip.file,
            trim: self.part.trim,
            mix: &self.part.mix,
            look: drawn(&self.part.effects).map(|effects| Look {
                effects,
                kills: &self.kills,
                keys: self.keys.as_ref(),
                started_at: self.clip.started_at,
            }),
        }
    }
}

fn export_montage(
    app: &App,
    rq: &MontageExport,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<ExportResult> {
    let parts = rq.montage.parts.iter().zip(1..);
    let sources: Vec<Source> = parts
        .map(|(part, number)| Source::new(app, part, number))
        .collect::<Result<_>>()?;
    let pieces: Vec<Piece> = sources.iter().map(Source::piece).collect();
    let name = montage_name(&rq.montage.name, rq.limit_mb);
    write(app, &name, rq.limit_mb, rq.copy, |to| {
        let mut progress = steps(progress);
        media::export_montage(&app.tools, &pieces, to, rq.limit_mb, cancel, &mut progress)
    })
}

/// People name clips and montages as they like, and Windows does not take every name. `None` for one without a name.
fn own_name(name: &str) -> Option<String> {
    tidy_name(name).map(|name| safe_name(&name))
}

/// The user's name for the clip, else that of its file.
fn clip_name(c: &Clip, effects: bool, limit_mb: Option<u32>) -> Result<String> {
    let name = match c.name.as_deref().and_then(own_name) {
        Some(name) => name,
        None => {
            let stem = c.file.file_stem().context("the clip has no name")?;
            stem.to_string_lossy().into_owned()
        }
    };
    Ok(match (effects, limit_mb) {
        (true, Some(mb)) => format!("{name} (effects, {mb} MB)"),
        (true, None) => format!("{name} (effects)"),
        (false, Some(mb)) => format!("{name} ({mb} MB)"),
        (false, None) => name,
    })
}

fn montage_name(name: &str, limit_mb: Option<u32>) -> String {
    let name = own_name(name).unwrap_or_else(|| "Montage".into());
    match limit_mb {
        Some(mb) => format!("{name} ({mb} MB)"),
        None => name,
    }
}

/// Finds a free name in the export folder for what `job` writes.
fn write(
    app: &App,
    name: &str,
    limit_mb: Option<u32>,
    copy: bool,
    job: impl FnOnce(&Path) -> Result<()>,
) -> Result<ExportResult> {
    if let Some(mb) = limit_mb {
        ensure!(
            (1..=4000).contains(&mb),
            "the size limit must be 1 to 4000 MB"
        );
    }
    let dir = app.engine.settings().exports();
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let to = Name::free(&dir, name);
    job(&to.0)?;
    let bytes = fs::metadata(&to.0)?.len();
    if copy {
        copy_file(&to.0)?;
    }
    Ok(ExportResult {
        file: to.0.clone(),
        bytes,
    })
}

/// A file name for one export. The file only appears at the end, and two matches can have clips of the same
/// name, so it is held until then.
struct Name(PathBuf);

static HELD: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);

impl Name {
    fn free(dir: &Path, name: &str) -> Self {
        let mut held = HELD.lock().unwrap();
        let first = dir.join(format!("{name}.mp4"));
        let next = (2..).map(|n| dir.join(format!("{name} ({n}).mp4")));
        let file = std::iter::once(first)
            .chain(next)
            .find(|p| !p.exists() && !held.contains(p));
        let file = file.expect("numbers do not run out");
        held.push(file.clone());
        Self(file)
    }
}

impl Drop for Name {
    fn drop(&mut self) {
        HELD.lock().unwrap().retain(|p| *p != self.0);
    }
}

/// Puts the file itself on the clipboard, as Explorer does, so that a chat uploads it when it is pasted.
fn copy_file(file: &Path) -> Result<()> {
    use clipboard_win::{formats::FileList, Clipboard, Setter};
    let file = file.to_str().context("the file name is not valid text")?;
    // Another program may hold the clipboard for a moment.
    let _open =
        Clipboard::new_attempts(10).map_err(|e| anyhow::anyhow!("the clipboard is in use: {e}"))?;
    let set = FileList.write_clipboard(&[file]);
    set.map_err(|e| anyhow::anyhow!("the file could not be put on the clipboard: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_montage_gets_a_name_that_windows_takes() {
        assert_eq!(montage_name("Best of", None), "Best of");
        assert_eq!(montage_name(" a/b: c? ", Some(10)), "a_b_ c_ (10 MB)");
        assert_eq!(montage_name("CON", None), "_CON");
        assert_eq!(montage_name("..", Some(5)), "_ (5 MB)");
        assert_eq!(montage_name(" ", None), "Montage");
    }

    #[test]
    fn an_export_has_the_name_of_its_clip() {
        let mut c = crate::notify::tests::clip("de_mirage", 14, 3, 0);
        c.file = r"D:\clips\m1\Mirage R14 3K.mp4".into();
        let name = |c: &Clip, effects, limit| clip_name(c, effects, limit).unwrap();
        assert_eq!(name(&c, false, None), "Mirage R14 3K");
        assert_eq!(name(&c, true, Some(10)), "Mirage R14 3K (effects, 10 MB)");
        let mut named = |own: &str| {
            c.name = Some(own.into());
            name(&c, false, Some(10))
        };
        assert_eq!(named("The 1v3"), "The 1v3 (10 MB)");
        assert_eq!(named(r"..\..\what? <no>"), ".._.._what_ _no_ (10 MB)");
        assert_eq!(named("wow..."), "wow (10 MB)");
        assert_eq!(named("..."), "_ (10 MB)");
        assert_eq!(named("nul"), "_nul (10 MB)");
        assert_eq!(
            named(&"é".repeat(300)),
            format!("{} (10 MB)", "é".repeat(80))
        );
        assert_eq!(named(" "), "Mirage R14 3K (10 MB)", "as if it had none");
        c.name = Some("The 1v3".into());
        assert_eq!(name(&c, true, None), "The 1v3 (effects)");
    }

    #[test]
    fn a_name_is_never_used_twice() {
        let dir = std::env::temp_dir().join(format!("skulltape-names-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let name = |n: &Name| n.0.file_name().unwrap().to_str().unwrap().to_owned();
        let first = Name::free(&dir, "Mirage R1 3K (10 MB)");
        let second = Name::free(&dir, "Mirage R1 3K (10 MB)");
        assert_eq!(name(&first), "Mirage R1 3K (10 MB).mp4");
        assert_eq!(
            name(&second),
            "Mirage R1 3K (10 MB) (2).mp4",
            "the first is still being written"
        );
        fs::write(&first.0, "").unwrap();
        drop((first, second));
        assert_eq!(
            name(&Name::free(&dir, "Mirage R1 3K (10 MB)")),
            "Mirage R1 3K (10 MB) (2).mp4"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
