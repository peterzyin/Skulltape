//! Motion blur and the frames in between of slow motion for the player: small, without sound and without the
//! other effects, in parts of about a second that are made one after another and kept.
use crate::{
    export::BT709,
    inspect,
    pipe::{Decoder, Encoder},
    render::{decode, finished_rate, lower, per_second, size, threads, Lower},
    run::{quiet, Temp, Watch},
    to_ms, Info, Tools,
};
use anyhow::{ensure, Result};
use skulltape_effects::{film::Film, moments, pool::Pool, time::TimeMap, Moment};
use skulltape_types::{effects::Effects, Span};
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    ops::Range,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::UNIX_EPOCH,
};
use windows_sys::Win32::System::Threading::THREAD_PRIORITY_LOWEST;

/// In the time of the recording.
const PART_MS: f64 = 1000.0;
/// A seek decodes from the last keyframe.
const KEYFRAMES: &str = "15";
/// Drawn before the first part and thrown away: what is HUD only shows after a few frames.
const WARM_UP: usize = 8;
/// Goes up when the same values begin to look different, so that old files are not used.
const VERSION: u32 = 1;

/// One file.
#[derive(Debug, Clone)]
pub struct Part {
    pub span: (f64, f64),
    /// Which moment of the recording each frame shows, in ms.
    pub times: Vec<f64>,
    /// The same for everything that looks the same, so it can be the name of the file.
    pub key: String,
    /// Number of its first frame in the finished video.
    first: usize,
}

/// What of a clip has to be drawn, and how.
pub struct MotionPlan {
    from: PathBuf,
    info: Info,
    size: (usize, usize),
    effects: Effects,
    time: TimeMap,
    /// Those with something to draw, in order.
    pub parts: Vec<Part>,
}

impl MotionPlan {
    /// For the whole file, at most `height` high. `trim` only says which kills count, so moving it does not
    /// make everything new.
    pub fn new(
        tools: &Tools,
        from: &Path,
        effects: &Effects,
        kills: &[Moment],
        trim: Option<Span>,
        height: u32,
    ) -> Result<Self> {
        let effects = effects.effective();
        let info = inspect(tools, from)?;
        let size = size(&info, Some(height))?;
        let finished = per_second(finished_rate(info.rate));
        let whole = Span {
            start_ms: 0,
            end_ms: to_ms(info.duration),
        };
        let kills = moments::chosen(&effects.timing, kills, trim.unwrap_or(whole));
        let length = info.duration * 1000.0;
        let time = TimeMap::new(&effects.slow, &kills, length, Some(1000.0 / finished));
        let mut plan = Self {
            from: from.into(),
            info,
            size,
            effects,
            time,
            parts: Vec::new(),
        };
        plan.parts = plan.divide()?;
        Ok(plan)
    }

    fn film(&self) -> Film {
        let rates = (
            per_second(self.info.rate),
            per_second(finished_rate(self.info.rate)),
        );
        let e = &self.effects;
        Film::new(
            self.size,
            rates,
            self.time.clone(),
            e.blur.clone(),
            e.slow.smooth,
        )
    }

    /// Cut by the time of the recording: a slow part then leaves those after it as they are.
    fn divide(&self) -> Result<Vec<Part>> {
        let film = self.film();
        let count = ((self.time.length() / 1000.0 * film.to_rate).round() as usize).max(1);
        // Rounded, or the first frame of a second could count as the last of the one before.
        let times: Vec<f64> = (0..count)
            .map(|n| self.time.to_source(n as f64 * 1000.0 / film.to_rate))
            .map(|u| (u * 100.0).round() / 100.0)
            .collect();
        let same = self.same_for_all()?;
        let mut parts = Vec::new();
        let mut first = 0;
        let all = &times;
        for times in times.chunk_by(|a, b| (a / PART_MS).floor() == (b / PART_MS).floor()) {
            let frames = first..first + times.len();
            let start = first;
            first = frames.end;
            if !frames.clone().any(|n| film.is_made(n)) {
                continue;
            }
            let mut hash = DefaultHasher::new();
            same.hash(&mut hash);
            for u in times {
                ((u * 100.0) as i64, (self.time.speed_at(*u) * 1e4) as i64).hash(&mut hash);
            }
            // Up to the next frame, which need not begin with the second: nothing may show in between.
            let end = all.get(first).copied();
            let end = end.unwrap_or(self.info.duration * 1000.0);
            parts.push(Part {
                span: (times[0], end),
                times: times.to_vec(),
                key: format!("{:016x}", hash.finish()),
                first: start,
            });
        }
        Ok(parts)
    }

    fn same_for_all(&self) -> Result<String> {
        let file = fs::metadata(&self.from)?;
        let changed = file.modified()?.duration_since(UNIX_EPOCH)?.as_millis();
        let blur = &self.effects.blur;
        let blur = if blur.on {
            serde_json::to_string(blur)?
        } else {
            String::new()
        };
        Ok(format!(
            "{VERSION} {} {} {changed} {:?} {blur} {}",
            self.from.display(),
            file.len(),
            self.size,
            self.effects.slow.smooth
        ))
    }

    /// The parts from `first` on that follow one another without a gap and are `wanted`.
    pub fn run(&self, first: usize, wanted: impl Fn(&Part) -> bool) -> Range<usize> {
        let mut end = first;
        while let Some(part) = self.parts.get(end) {
            let follows = end == first || {
                let before = &self.parts[end - 1];
                before.first + before.times.len() == part.first
            };
            if !follows || !wanted(part) {
                break;
            }
            end += 1;
        }
        first..end
    }

    /// Draws parts that follow one another. `to` is where a part goes, `done` hears of each one that is there
    /// and says whether to go on.
    pub fn render(
        &self,
        tools: &Tools,
        parts: Range<usize>,
        to: &dyn Fn(&Part) -> PathBuf,
        cancel: &AtomicBool,
        done: &mut dyn FnMut(&Part) -> bool,
    ) -> Result<()> {
        let parts = &self.parts[parts];
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
            return Ok(());
        };
        let mut watch = Watch::new(Some(cancel));
        let begin = first.first.saturating_sub(WARM_UP);
        let end = last.first + last.times.len();
        let film = self.film();
        let from = film.reach(begin).0;
        let mut until = film.reach(end - 1).1;
        for n in begin..end {
            // The speed changes, so the last frame does not always reach furthest.
            until = until.max(film.reach(n).1);
        }
        let mut film = film.starting_at(from);
        // Between two frames, so that rounding cannot take in the one before.
        let start = ((from as f64 - 0.25) / film.from_rate).max(0.0);
        let length = (until - from + 1) as f64 / film.from_rate;
        let command = decode(tools, &self.from, &self.info, (start, length), self.size);
        let mut decoder = Decoder::new(command, self.size.0 * self.size.1 * 4)?;

        let _lower = Lower::new();
        let pool = Pool::new(threads(), || lower(THREAD_PRIORITY_LOWEST));
        let mut read = false;
        let mut draw = |n: usize, frame: &mut Vec<u8>, watch: &mut Watch| -> Result<()> {
            while !film.is_ready(n) {
                match decoder.next(film.buffer(), watch)? {
                    Some(frame) => {
                        film.push(frame);
                        read = true;
                    }
                    None => {
                        ensure!(read, "the video ends too early");
                        film.end();
                    }
                }
            }
            film.draw(n, frame, &pool);
            // Drawing is progress too, however long it takes.
            watch.moved();
            Ok(())
        };
        let mut unseen = Vec::new();
        for n in begin..first.first {
            draw(n, &mut unseen, &mut watch)?;
        }
        for part in parts {
            let to = to(part);
            let out = Temp::beside(&to);
            let mut encoder = Encoder::new(self.encode(tools, &out.path))?;
            for n in part.first..part.first + part.times.len() {
                let mut frame = encoder.buffer(&mut watch)?;
                draw(n, &mut frame, &mut watch)?;
                encoder.push(frame);
            }
            encoder.finish(&mut watch)?;
            out.keep(&to)?;
            if !done(part) {
                break;
            }
        }
        Ok(())
    }

    /// Each frame can be shown as soon as it is decoded: none refers to a later one. A marker (`aud`) before
    /// each tells the player where it begins.
    fn encode(&self, tools: &Tools, to: &Path) -> Command {
        let (width, height) = self.size;
        let (n, d) = finished_rate(self.info.rate);
        let mut c = quiet(tools);
        c.args(["-f", "rawvideo", "-pix_fmt", "rgb0", "-s"]);
        c.arg(format!("{width}x{height}"));
        c.args(["-r", &format!("{n}/{d}"), "-i", "pipe:0", "-vf"]);
        c.arg(
            "scale=out_color_matrix=bt709:out_range=tv\
             :flags=bicubic+accurate_rnd+full_chroma_int,format=yuv420p",
        );
        c.args(["-c:v", "libx264", "-preset", "superfast", "-crf", "20"]);
        c.args(["-bf", "0", "-g", KEYFRAMES, "-x264-params", "aud=1"]);
        c.args(BT709).args(["-f", "h264"]).arg(to);
        c
    }
}
