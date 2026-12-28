//! FFmpeg work on clips. See docs/ARCHITECTURE.md.
mod export;
mod frame;
mod montage;
mod motion;
mod pipe;
mod render;
mod run;

pub use export::{export_full, export_sized, Export};
pub use frame::frame;
pub use montage::{export_montage, Piece};
pub use motion::{MotionPlan, Part};
pub use render::{export_effects, Look};
pub use skulltape_effects::Moment;

use anyhow::{bail, ensure, Context, Result};
pub use run::is_leftover;
use run::{ffmpeg, ffprobe, Temp};
use skulltape_types::{PlaybackTrack, Span, Track};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    pub fn find() -> Result<Self> {
        let find = |name| program(name).with_context(|| format!("{name} was not found"));
        Ok(Self {
            ffmpeg: find("ffmpeg.exe")?,
            ffprobe: find("ffprobe.exe")?,
        })
    }
}

/// A program that comes with Skulltape: beside this one, or in a `runtime` folder above it, as in the repo.
pub fn program(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let above = exe.ancestors().skip(2).map(|dir| dir.join("runtime"));
    std::iter::once(exe.parent()?.to_path_buf())
        .chain(above)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

pub struct Probe {
    pub duration_ms: u64,
    pub audio_streams: usize,
    pub width: u32,
    pub height: u32,
}

pub fn probe(tools: &Tools, file: &Path) -> Result<Probe> {
    let info = inspect(tools, file)?;
    Ok(Probe {
        duration_ms: to_ms(info.duration),
        audio_streams: info.audio_streams,
        width: info.width,
        height: info.height,
    })
}

/// What ffprobe says about a file. Times are in seconds.
struct Info {
    /// Timestamp of the first video frame.
    video_start: f64,
    /// What FFmpeg's input `-ss` counts from.
    file_start: f64,
    /// Length of the video, or of the file if it has none.
    duration: f64,
    width: u32,
    height: u32,
    audio_streams: usize,
    /// Frames per second, as a fraction like `60/1`.
    rate: (u32, u32),
    /// Says how its colours are stored. Without it, players take the matrix for HD, and so do we.
    knows_colours: bool,
    /// Name of every video and audio stream, in the order `-map 0:v -map 0:a` writes them.
    names: Vec<Option<String>>,
}

impl Info {
    /// Where an offset inside the video sits for input `-ss`.
    fn seek(&self, offset: f64) -> f64 {
        (self.video_start - self.file_start + offset).max(0.0)
    }

    /// Of its colours, for the filter `scale`.
    fn matrix(&self) -> &'static str {
        if self.knows_colours {
            "auto"
        } else {
            "bt709"
        }
    }
}

fn inspect(tools: &Tools, file: &Path) -> Result<Info> {
    let out = ffprobe(tools, |c| {
        c.args(["-of", "json", "-show_entries"])
            .arg("format=start_time,duration:stream=codec_type,width,height,start_time,duration,r_frame_rate,avg_frame_rate,color_space:stream_tags=name,title")
            .arg(file);
    })?;
    let json: serde_json::Value = serde_json::from_str(&out)?;
    let number = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok());
    let streams = json["streams"].as_array().context("no streams in file")?;
    let of_type = |kind| streams.iter().filter(move |s| s["codec_type"] == kind);
    let video = of_type("video").next();
    let format = &json["format"];
    let file_start = number(&format["start_time"]).unwrap_or(0.0);
    Ok(Info {
        video_start: video
            .and_then(|v| number(&v["start_time"]))
            .unwrap_or(file_start),
        file_start,
        duration: video
            .and_then(|v| number(&v["duration"]))
            .or_else(|| number(&format["duration"]))
            .context("file has no length")?,
        width: video.and_then(|v| v["width"].as_u64()).unwrap_or(0) as u32,
        height: video.and_then(|v| v["height"].as_u64()).unwrap_or(0) as u32,
        audio_streams: of_type("audio").count(),
        rate: video.map_or((60, 1), rate),
        knows_colours: video
            .and_then(|v| v["color_space"].as_str())
            .is_some_and(|c| c != "unknown"),
        names: of_type("video")
            .chain(of_type("audio"))
            .map(|s| {
                let tags = &s["tags"];
                tags["name"]
                    .as_str()
                    .or(tags["title"].as_str())
                    .map(String::from)
            })
            .collect(),
    })
}

/// The first rate is the one the file was made with. Dropped frames can make it a very high number, and then
/// the average is near the truth.
fn rate(video: &serde_json::Value) -> (u32, u32) {
    let fraction = |key: &str| {
        let (n, d) = video[key].as_str()?.split_once('/')?;
        let (n, d) = (n.parse::<u32>().ok()?, d.parse::<u32>().ok()?);
        (n > 0 && d > 0).then_some((n, d))
    };
    let per_second = |(n, d): (u32, u32)| f64::from(n) / f64::from(d);
    match fraction("r_frame_rate") {
        Some(made) if (5.0..=250.0).contains(&per_second(made)) => made,
        _ => {
            let average = fraction("avg_frame_rate").map_or(60.0, per_second);
            let usual = [
                24.0, 25.0, 30.0, 50.0, 60.0, 90.0, 120.0, 144.0, 165.0, 240.0,
            ];
            let near = usual.into_iter().find(|u| (average / u - 1.0).abs() < 0.03);
            (near.unwrap_or(average.clamp(5.0, 240.0).round()) as u32, 1)
        }
    }
}

/// Timestamp of the last keyframe at or before `target`, or of the first one.
fn keyframe(tools: &Tools, file: &Path, target: f64) -> Result<f64> {
    // Reading a window is fast; the whole file is only read if the window had no keyframe.
    let window = format!("{:.6}%{:.6}", (target - 5.0).max(0.0), target + 1.0);
    let keys = |interval: Option<&str>| -> Result<Vec<f64>> {
        let out = ffprobe(tools, |c| {
            if let Some(i) = interval {
                c.args(["-read_intervals", i]);
            }
            c.args([
                "-select_streams",
                "v:0",
                "-show_entries",
                "packet=pts_time,flags",
                "-of",
                "csv=p=0",
            ])
            .arg(file);
        })?;
        let keys = out.lines().filter_map(|line| {
            let (pts, flags) = line.split_once(',')?;
            // `D` marks a frame that an edit list hides.
            (flags.starts_with('K') && !flags.contains('D')).then(|| pts.parse().ok())?
        });
        Ok(keys.collect())
    };
    let before = |keys: &[f64]| {
        let before = keys.iter().copied().filter(|&k| k <= target + 0.0005);
        before.reduce(f64::max)
    };
    if let Some(k) = before(&keys(Some(&window))?) {
        return Ok(k);
    }
    let all = keys(None)?;
    before(&all)
        .or_else(|| all.into_iter().reduce(f64::min))
        .context("no keyframe in the video")
}

/// The span a stream copy of `want` covers: `-ss` value, offset of its first frame and length asked for.
fn copy_span(tools: &Tools, from: &Path, info: &Info, want: Span) -> Result<(f64, f64, f64)> {
    ensure!(
        want.end_ms > want.start_ms,
        "the end of the cut is not after its start"
    );
    let key = keyframe(tools, from, info.video_start + seconds(want.start_ms))?;
    let offset = (key - info.video_start).max(0.0);
    let length = seconds(want.end_ms) - offset;
    ensure!(
        length > 0.0 && offset < info.duration,
        "the cut is outside the video"
    );
    // Rounded up to FFmpeg's microsecond: any earlier and it would seek to the keyframe before.
    let seek = ((key - info.file_start) * 1e6 - 0.01).ceil().max(0.0) / 1e6;
    Ok((seek, offset, length))
}

/// Copies all streams. Returns the actual span in the source: start is the keyframe at or before `want.start_ms`.
pub fn cut(tools: &Tools, from: &Path, want: Span, to: &Path) -> Result<Span> {
    let info = inspect(tools, from)?;
    let (seek, offset, length) = copy_span(tools, from, &info, want)?;
    let out = Temp::beside(to);
    ffmpeg(tools, None, &mut |_| {}, |c| {
        c.args(["-ss", &format!("{seek:.6}"), "-i"]).arg(from);
        c.args([
            "-t",
            &format!("{length:.6}"),
            "-map",
            "0:v",
            "-map",
            "0:a?",
            "-c",
            "copy",
        ]);
        for (i, name) in info.names.iter().enumerate() {
            if let Some(name) = name {
                c.arg(format!("-metadata:s:{i}"))
                    .arg(format!("title={name}"));
            }
        }
        c.args(["-movflags", "+faststart"]).arg(&out.path);
    })?;
    let written = inspect(tools, &out.path)?.duration;
    out.keep(to)?;
    let start_ms = to_ms(offset);
    Ok(Span {
        start_ms,
        end_ms: start_ms + to_ms(written),
    })
}

/// 480 px wide JPEG.
pub fn thumbnail(tools: &Tools, from: &Path, at_ms: u64, to: &Path) -> Result<()> {
    frame(tools, from, at_ms, 480, to)
}

/// One WAV per track (48 kHz stereo s16), sample 0 at the first video frame, as long as the video.
pub fn wav_tracks(tools: &Tools, from: &Path, to_dir: &Path) -> Result<Vec<PlaybackTrack>> {
    let info = inspect(tools, from)?;
    if info.width == 0 {
        bail!("{} has no video", from.display());
    }
    let samples = (info.duration * 48_000.0).round() as u64;
    fs::create_dir_all(to_dir)?;
    let files: Vec<_> = Track::ALL
        .iter()
        .map(|&track| {
            let name = match track {
                Track::Game => "game.wav",
                Track::Voice => "voice.wav",
                Track::Mic => "mic.wav",
            };
            let file = to_dir.join(name);
            (track, Temp::beside(&file), file)
        })
        .collect();

    let graph: Vec<String> = Track::ALL
        .iter()
        .enumerate()
        .map(|(i, &track)| {
            if track.stream() < info.audio_streams {
                format!(
                    "[0:a:{}]asetpts=PTS-({:.6})/TB,aresample=48000:async=1:first_pts=0,\
                     apad=whole_len={samples},atrim=end_sample={samples}[t{i}]",
                    track.stream(),
                    info.video_start
                )
            } else {
                format!("anullsrc=r=48000:cl=stereo,atrim=end_sample={samples}[t{i}]")
            }
        })
        .collect();
    ffmpeg(tools, None, &mut |_| {}, |c| {
        c.arg("-copyts")
            .arg("-i")
            .arg(from)
            .args(["-filter_complex", &graph.join(";")]);
        for (i, (_, temp, _)) in files.iter().enumerate() {
            c.args(["-map", &format!("[t{i}]"), "-ac", "2", "-c:a", "pcm_s16le"])
                .arg(&temp.path);
        }
    })?;

    files
        .into_iter()
        .map(|(track, temp, file)| {
            temp.keep(&file)?;
            Ok(PlaybackTrack { track, file })
        })
        .collect()
}

fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

fn to_ms(seconds: f64) -> u64 {
    (seconds * 1000.0).round().max(0.0) as u64
}
