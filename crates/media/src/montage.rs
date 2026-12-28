//! Several clips in one video. Each part becomes a file of the same shape and exactly a whole number of frames,
//! and the parts are joined without encoding them again. Their sound stays uncompressed until the end: every AAC
//! file begins with a little silence, and twenty of them in a row would drift.
use crate::{
    export::{encode_video, fit_rendered, part, Quality},
    inspect,
    render::{
        finished_rate, input, mixed, per_second, samples, samples_input, to_bytes, Drawing, Sample,
    },
    run::{ffmpeg, quiet, Temp, Watch},
    Info, Look, Tools,
};
use anyhow::{bail, Context, Result};
use skulltape_types::{Span, TrackMix};
use std::{
    fs::{self, File},
    io::Write,
    ops::Range,
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

/// One part of a montage.
pub struct Piece<'a> {
    pub from: &'a Path,
    pub trim: Option<Span>,
    pub mix: &'a [TrackMix],
    /// `None` leaves the picture alone.
    pub look: Option<Look<'a>>,
}

/// Fades the sound over a cut. Shorter clicks, longer can be heard.
const FADE: usize = 192;

/// How long a second takes to make, against one of a plain part. From exports in 1080p, for the progress only.
const DRAWN: f64 = 4.0;
const WITH_MOTION: f64 = 12.0;
/// To fit under a size limit.
const ENCODED_AGAIN: f64 = 1.0;

/// All pieces in one file, with hard cuts, trimmed to the frame. The largest picture and the highest rate among
/// them count for all. Without `limit_mb` in high quality, else under that size.
pub fn export_montage(
    tools: &Tools,
    pieces: &[Piece],
    to: &Path,
    limit_mb: Option<u32>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let result = export(tools, pieces, to, limit_mb, cancel, progress);
    if result.is_err() && cancel.load(Ordering::Relaxed) {
        // Whichever clip it was at.
        bail!("cancelled");
    }
    result
}

fn export(
    tools: &Tools,
    pieces: &[Piece],
    to: &Path,
    limit_mb: Option<u32>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let mut watch = Watch::new(Some(cancel));
    let mut plans = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        watch.check("ffprobe")?;
        plans.push(Plan::new(tools, piece).with_context(|| clip(i))?);
    }
    let shape = Shape::of(&plans).context("a montage needs at least one clip")?;
    let job = Job {
        tools,
        shape,
        quality: match limit_mb {
            Some(_) => Quality::Between,
            None => Quality::High,
        },
        cancel,
    };

    let weights: Vec<f64> = plans.iter().map(Plan::weight).collect();
    let again = match limit_mb {
        Some(_) => ENCODED_AGAIN * plans.iter().map(|p| p.seconds).sum::<f64>(),
        None => 0.0,
    };
    // The last hundredth is for joining.
    let all = (weights.iter().sum::<f64>() + again) / 0.99;
    let mut reached = 0.0f32;
    let mut report = |at: f64| {
        reached = reached.max((at / all) as f32);
        progress(reached);
    };

    let sound = Temp::beside(&to.with_extension("f32"));
    let mut sound_file = File::create(&sound.path).context("could not write the sound")?;
    let count = plans.len();
    let mut videos = Vec::new();
    let (mut frames, mut done) = (0, 0.0);
    for (i, plan) in plans.into_iter().enumerate() {
        let end = frames + job.shape.frames(plan.seconds);
        // By the place in the whole, so that rounding does not add up.
        let length = samples(job.shape.time(end)) - samples(job.shape.time(frames));
        let heard = plan.sound(tools, length, &mut watch);
        let mut heard = heard.with_context(|| clip(i))?;
        fade(&mut heard, i > 0, i + 1 < count);
        let written = sound_file.write_all(&to_bytes(&heard));
        written.context("could not write the sound")?;

        let video = Temp::beside(to);
        let mut part = |p: f64| report(done + p * weights[i]);
        job.video(plan, end - frames, &video.path, &mut watch, &mut part)
            .with_context(|| clip(i))?;
        done += weights[i];
        videos.push((video, frames..end));
        frames = end;
    }
    drop(sound_file);

    let list = Temp::beside(&to.with_extension("txt"));
    fs::write(&list.path, job.shape.list(&videos)?).context("could not write the list of parts")?;
    if let Some(limit_mb) = limit_mb {
        let joined = Temp::beside(&to.with_extension("mov"));
        job.join(&list.path, &sound.path, &joined.path)?;
        // They can be large, and are not needed any more.
        drop((videos, sound));
        let mut second = |p: f32| report(done + f64::from(p) * again);
        fit_rendered(tools, &joined.path, to, cancel, limit_mb, &mut second)?;
    } else {
        let out = Temp::beside(to);
        job.join(&list.path, &sound.path, &out.path)?;
        out.keep(to)?;
    }
    progress(1.0);
    Ok(())
}

/// Says in an error which one it was.
fn clip(index: usize) -> String {
    format!("clip {}", index + 1)
}

/// A piece, and what it comes to on its own.
struct Plan<'a> {
    piece: &'a Piece<'a>,
    how: How<'a>,
    size: (usize, usize),
    rate: (u32, u32),
    seconds: f64,
}

enum How<'a> {
    /// Start and length in seconds.
    Plain(Info, (f64, f64)),
    Drawn(Box<Drawing<'a>>),
}

impl<'a> Plan<'a> {
    fn new(tools: &Tools, piece: &'a Piece<'a>) -> Result<Self> {
        let info = inspect(tools, piece.from)?;
        let part = on_a_frame(part(piece.from, piece.trim, &info)?, &info);
        Ok(match &piece.look {
            Some(look) => {
                let d = Drawing::new(piece.from, piece.trim, part, look, info)?;
                Self {
                    piece,
                    size: d.finished_size,
                    rate: d.finished_rate,
                    seconds: d.length(),
                    how: How::Drawn(Box::new(d)),
                }
            }
            None => Self {
                piece,
                size: (info.width as usize & !1, info.height as usize & !1),
                rate: finished_rate(info.rate),
                seconds: part.1,
                how: How::Plain(info, part),
            },
        })
    }

    /// How long it takes, in seconds of a plain part.
    fn weight(&self) -> f64 {
        let each = match &self.how {
            How::Plain(..) => 1.0,
            How::Drawn(d) if d.follows_motion() => WITH_MOTION,
            How::Drawn(_) => DRAWN,
        };
        each * self.seconds
    }

    /// `count` samples of its sound.
    fn sound(&self, tools: &Tools, count: usize, watch: &mut Watch) -> Result<Vec<Sample>> {
        let (piece, length) = (self.piece, count as f64 / samples(1.0) as f64);
        let mut sound = match &self.how {
            How::Plain(info, (start, _)) => {
                mixed(tools, piece.from, info, (*start, length), piece.mix, watch)?
            }
            How::Drawn(d) => d.sound(tools, piece.mix, length, watch)?,
        };
        sound.resize(count, [0.0; 2]);
        Ok(sound)
    }
}

/// Moves the start of a part to the nearest frame. Between two frames, the first picture would be shown twice.
fn on_a_frame((start, length): (f64, f64), info: &Info) -> (f64, f64) {
    let rate = per_second(info.rate);
    let last = (info.duration * rate).round() - 1.0;
    // A little early, so that no rounding on the way loses the frame.
    let start = (start * rate).round().min(last) - 0.1;
    ((start / rate).max(0.0), length)
}

struct Job<'a> {
    tools: &'a Tools,
    shape: Shape,
    quality: Quality,
    cancel: &'a AtomicBool,
}

impl Job<'_> {
    /// The picture of a part alone, `frames` long, in a file of the common shape.
    fn video(
        &self,
        plan: Plan,
        frames: usize,
        to: &Path,
        watch: &mut Watch,
        progress: &mut dyn FnMut(f64),
    ) -> Result<()> {
        let output = |c: &mut Command, filters: String| {
            c.args(["-map", "0:v:0", "-vf", &filters, "-an"]);
            encode_video(c, self.quality);
            // The same headers for every part, whatever is in it: joined, they are one video.
            c.args(["-x264-params", "stitchable=1"]);
            c.args(["-chroma_sample_location", "left"]);
            c.args(self.shape.clock()).arg(to);
        };
        match plan.how {
            How::Plain(info, part) => {
                let filters = self.shape.filters(plan.size, frames, info.matrix());
                let mut on_time = |t: f64| progress((t / plan.seconds).min(1.0));
                ffmpeg(self.tools, Some(self.cancel), &mut on_time, |c| {
                    input(c, plan.piece.from, &info, part);
                    output(c, filters);
                })
            }
            How::Drawn(drawing) => {
                let mut c = quiet(self.tools);
                drawing.frames_input(&mut c);
                output(&mut c, self.shape.filters(plan.size, frames, "auto"));
                drawing.draw(self.tools, c, watch, &mut |p| progress(f64::from(p)))
            }
        }
    }

    /// The joined pictures with the whole sound.
    fn join(&self, list: &Path, sound: &Path, to: &Path) -> Result<()> {
        ffmpeg(self.tools, Some(self.cancel), &mut |_| {}, |c| {
            c.args(["-f", "concat", "-safe", "0", "-i"]).arg(list);
            samples_input(c, sound);
            // More sound, such as music, would be another input here, mixed into `[a]`.
            c.args(["-filter_complex", "[1:a:0]anull[a]"]);
            c.args(["-map", "0:v:0", "-map", "[a]", "-c:v", "copy"]);
            match self.quality {
                Quality::High => c.args(["-c:a", "aac", "-b:a", "192k"]),
                Quality::Between => c.args(["-c:a", "pcm_f32le"]),
            };
            c.args(["-metadata:s:a:0", "title=Mix"]);
            c.args(self.shape.clock());
            c.args(["-movflags", "+faststart"]).arg(to);
        })
    }
}

/// What all parts have in common.
struct Shape {
    size: (usize, usize),
    rate: (u32, u32),
}

impl Shape {
    fn of(plans: &[Plan]) -> Option<Self> {
        let first = plans.first()?;
        let mut shape = Self {
            size: first.size,
            rate: first.rate,
        };
        for plan in plans {
            if plan.size.0 * plan.size.1 > shape.size.0 * shape.size.1 {
                shape.size = plan.size;
            }
            if per_second(plan.rate) > per_second(shape.rate) {
                shape.rate = plan.rate;
            }
        }
        Some(shape)
    }

    /// At least one, so that no part disappears.
    fn frames(&self, seconds: f64) -> usize {
        ((seconds * per_second(self.rate)).round() as usize).max(1)
    }

    /// When a frame begins, in seconds.
    fn time(&self, frame: usize) -> f64 {
        frame as f64 / per_second(self.rate)
    }

    /// Makes `frames` pictures of this shape from pictures of the size `from`, with black bars where needed.
    fn filters(&self, from: (usize, usize), frames: usize, matrix: &str) -> String {
        let ((width, height), (n, d)) = (self.size, self.rate);
        let (w, h) = inside(from, self.size);
        let mut out = format!(
            "fps={n}/{d}:start_time=0,scale={w}:{h}:in_color_matrix={matrix}:out_color_matrix=bt709:out_range=tv\
             :flags=bicubic+accurate_rnd+full_chroma_int,format=yuv420p"
        );
        if (w, h) != self.size {
            // Even, or the colours would move against the brightness.
            let (x, y) = ((width - w) / 4 * 2, (height - h) / 4 * 2);
            out += &format!(",pad={width}:{height}:{x}:{y}");
        }
        // What a source says about its colours would otherwise go into the headers of its part.
        out +=
            ",setsar=1,setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709";
        // The last picture stays when the source has one less than its length says.
        out + &format!(",tpad=stop=-1:stop_mode=clone,trim=end_frame={frames}")
    }

    /// Lets files hold the length of a frame without rounding it.
    fn clock(&self) -> [String; 4] {
        let n = self.rate.0;
        let ticks = if n < 1000 { n * 1000 } else { n }.to_string();
        [
            "-video_track_timescale".into(),
            ticks.clone(),
            "-movie_timescale".into(),
            ticks,
        ]
    }

    /// For FFmpeg's concat demuxer: the files with the frames that are theirs.
    fn list(&self, videos: &[(Temp, Range<usize>)]) -> Result<String> {
        let mut out = String::from("ffconcat version 1.0\n");
        let time = |frame| (self.time(frame) * 1e6).round();
        for (video, frames) in videos {
            let path = std::path::absolute(&video.path)?;
            let path = path.to_str().context("the file name is not valid text")?;
            out += &format!("file 'file:{}'\n", path.replace('\'', r"'\''"));
            out += &format!(
                "duration {:.6}\n",
                (time(frames.end) - time(frames.start)) / 1e6
            );
        }
        Ok(out)
    }
}

/// The largest even size of the same proportions inside `frame`.
fn inside(size: (usize, usize), frame: (usize, usize)) -> (usize, usize) {
    let [w, h] = [size.0, size.1].map(|v| v.max(1) as f64);
    let scale = (frame.0 as f64 / w).min(frame.1 as f64 / h);
    let even = |v: f64, most: usize| ((v * scale / 2.0).round() as usize * 2).clamp(2, most);
    (even(w, frame.0), even(h, frame.1))
}

/// Two sounds that have nothing to do with each other click where they meet.
fn fade(sound: &mut [Sample], start: bool, end: bool) {
    let length = FADE.min(sound.len() / 2);
    let gain = |i: usize| (i as f32 + 0.5) / length as f32;
    if start {
        for (i, s) in sound.iter_mut().take(length).enumerate() {
            *s = s.map(|v| v * gain(i));
        }
    }
    if end {
        for (i, s) in sound.iter_mut().rev().take(length).enumerate() {
            *s = s.map(|v| v * gain(i));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fit_inside_without_hairlines() {
        let full = (1920, 1080);
        assert_eq!(inside(full, full), full);
        assert_eq!(inside((1280, 960), full), (1440, 1080));
        assert_eq!(inside((608, 1080), full), (608, 1080));
        assert_eq!(inside((1366, 768), full), full, "nearly the same");
        assert_eq!(inside((3440, 1440), full), (1920, 804));
        assert_eq!(inside(full, (608, 1080)), (608, 342));
    }

    #[test]
    fn only_cuts_are_faded() {
        let mut sound = vec![[1.0; 2]; 1000];
        fade(&mut sound, false, true);
        assert_eq!((sound[0], sound[1000 - FADE - 1]), ([1.0; 2], [1.0; 2]));
        assert!(sound[999][0] < 0.01);
        let mut short = vec![[1.0; 2]; 3];
        fade(&mut short, true, true);
        assert!(short[0][0] < 1.0 && short[1] == [1.0; 2]);
        fade(&mut [], true, true);
    }
}
