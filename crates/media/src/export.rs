//! The two exports of a plain clip: video copied, or re-encoded to fit a size limit.
use crate::{
    copy_span, inspect,
    run::{ffmpeg, Temp, PASS_LOGS},
    seconds, Info, Tools,
};
use anyhow::{bail, ensure, Result};
use skulltape_types::{Span, TrackMix};
use std::{fs, path::Path, process::Command, sync::atomic::AtomicBool};

pub struct Export<'a> {
    pub from: &'a Path,
    pub to: &'a Path,
    pub trim: Option<Span>,
    pub mix: &'a [TrackMix],
    pub cancel: &'a AtomicBool,
}

/// The chosen tracks mixed to `[a]`, `length` seconds long, with levels left as they are.
pub(crate) fn mix_graph(info: &Info, mix: &[TrackMix], length: f64) -> String {
    let on: Vec<_> = mix
        .iter()
        .filter(|m| m.on && m.gain > 0.0 && m.track.stream() < info.audio_streams)
        .collect();
    let end = format!("atrim=end={length:.6}[a]");
    if on.is_empty() {
        return format!("anullsrc=r=48000:cl=stereo,{end}");
    }
    let mut graph = String::new();
    for (i, m) in on.iter().enumerate() {
        let gain = m.gain.min(2.0);
        graph += &format!(
            "[0:a:{}]aresample=48000:async=1:first_pts=0,volume={gain}[t{i}];",
            m.track.stream()
        );
    }
    for i in 0..on.len() {
        graph += &format!("[t{i}]");
    }
    graph
        + &format!(
            "amix=inputs={}:normalize=0:duration=longest,apad,{end}",
            on.len()
        )
}

/// Video copied, so a trim starts at the keyframe before it.
pub fn export_full(tools: &Tools, export: &Export, progress: &mut dyn FnMut(f32)) -> Result<()> {
    let info = inspect(tools, export.from)?;
    let (seek, length) = match export.trim {
        Some(trim) => {
            let (seek, offset, length) = copy_span(tools, export.from, &info, trim)?;
            (seek, length.min(info.duration - offset))
        }
        None => (0.0, info.duration),
    };
    let out = Temp::beside(export.to);
    let mut on_time = |t: f64| progress((t / length).clamp(0.0, 1.0) as f32);
    ffmpeg(tools, Some(export.cancel), &mut on_time, |c| {
        if export.trim.is_some() {
            c.args(["-ss", &format!("{seek:.6}")]);
        }
        c.arg("-i").arg(export.from);
        c.args(["-filter_complex", &mix_graph(&info, export.mix, length)]);
        c.args([
            "-t",
            &format!("{length:.6}"),
            "-map",
            "0:v:0",
            "-map",
            "[a]",
        ]);
        c.args([
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-metadata:s:a:0",
            "title=Mix",
        ]);
        c.args(["-movflags", "+faststart"]).arg(&out.path);
    })?;
    out.keep(export.to)?;
    progress(1.0);
    Ok(())
}

/// How much care the encoder takes.
#[derive(Clone, Copy)]
pub(crate) enum Quality {
    /// To keep.
    High,
    /// To be encoded again.
    Between,
}

/// The video of an export without a size limit, or of the file that `fit` reads.
pub(crate) fn encode_video(c: &mut Command, quality: Quality) {
    let (preset, crf) = match quality {
        Quality::High => ("fast", "17"),
        Quality::Between => ("veryfast", "12"),
    };
    c.args(["-c:v", "libx264", "-profile:v", "high"]);
    c.args(["-preset", preset, "-crf", crf]).args(BT709);
}

/// Says how the colours are stored.
pub(crate) const BT709: [&str; 6] = [
    "-colorspace",
    "bt709",
    "-color_primaries",
    "bt709",
    "-color_trc",
    "bt709",
];

/// Picture size and rate for an export under a size limit.
struct Shape {
    height: u32,
    fps: u32,
    video_kbps: u32,
    audio_kbps: u32,
}

/// Fast footage needs frame rate more than pixels.
fn shape(total_kbps: f64) -> Shape {
    let audio_kbps = if total_kbps >= 900.0 {
        128
    } else if total_kbps >= 400.0 {
        96
    } else {
        48
    };
    // More than 40 Mbps adds nothing, and a clip of a fraction of a second would ask for far more.
    let video_kbps = (total_kbps - f64::from(audio_kbps)).clamp(30.0, 40_000.0) as u32;
    // Picked by VMAF on CS2 footage; below 60 fps, flicks suffer more than fewer pixels would.
    let (height, fps) = match video_kbps {
        7000.. => (1080, 60),
        1800.. => (720, 60),
        600.. => (540, 60),
        300.. => (360, 60),
        _ => (360, 30),
    };
    Shape {
        height,
        fps,
        video_kbps,
        audio_kbps,
    }
}

/// Re-encoded to stay under `limit_mb` (of 1024 * 1024 bytes), trimmed to the frame.
pub fn export_sized(
    tools: &Tools,
    export: &Export,
    limit_mb: u32,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let info = inspect(tools, export.from)?;
    let (start, length) = part(export.from, export.trim, &info)?;
    let source = Source {
        from: export.from,
        start: info.seek(start),
        length,
        sound: mix_graph(&info, export.mix, length),
        cancel: export.cancel,
    };
    let height = |shape: &Shape| shape.height.min(info.height);
    fit(tools, &source, export.to, limit_mb, &height, progress)
}

/// Start and length of the wanted part in seconds.
pub(crate) fn part(from: &Path, trim: Option<Span>, info: &Info) -> Result<(f64, f64)> {
    ensure!(info.width > 0, "{} has no video", from.display());
    let (start, length) = match trim {
        Some(t) => {
            let start = seconds(t.start_ms);
            (start, seconds(t.end_ms).min(info.duration) - start)
        }
        None => (0.0, info.duration),
    };
    ensure!(length > 0.0, "the trim is outside the video");
    Ok((start, length))
}

/// The same for a file that has its effects and its mixed sound already.
pub(crate) fn fit_rendered(
    tools: &Tools,
    from: &Path,
    to: &Path,
    cancel: &AtomicBool,
    limit_mb: u32,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let info = inspect(tools, from)?;
    let source = Source {
        from,
        start: 0.0,
        length: info.duration,
        sound: "[0:a:0]anull[a]".into(),
        cancel,
    };
    // As many pixels as a wide picture gets at the same bitrate.
    let wide = 16.0 / 9.0 / (f64::from(info.width) / f64::from(info.height));
    let height = |shape: &Shape| {
        let height = (f64::from(shape.height) * wide.sqrt() / 2.0).round() as u32 * 2;
        height.min(info.height)
    };
    fit(tools, &source, to, limit_mb, &height, progress)
}

/// What `fit` encodes. Times are in seconds.
struct Source<'a> {
    from: &'a Path,
    /// For input `-ss`.
    start: f64,
    length: f64,
    /// The filter graph that makes `[a]`.
    sound: String,
    cancel: &'a AtomicBool,
}

fn fit(
    tools: &Tools,
    source: &Source,
    to: &Path,
    limit_mb: u32,
    height: &dyn Fn(&Shape) -> u32,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let limit = u64::from(limit_mb) * 1024 * 1024;
    // 4% spare, then room for the MP4 index.
    let mut total_kbps = limit as f64 * 0.96 * 8.0 / 1000.0 / source.length - 12.0;
    let out = Temp::beside(to);
    let mut reached = 0.0f32;
    for _ in 0..6 {
        let shape = shape(total_kbps);
        let mut report = |done: f64| {
            reached = reached.max(done.clamp(0.0, 0.99) as f32);
            progress(reached);
        };
        encode(
            tools,
            source,
            &shape,
            height(&shape),
            &out.path,
            &mut report,
        )?;
        let size = fs::metadata(&out.path)?.len();
        if size <= limit {
            out.keep(to)?;
            progress(1.0);
            return Ok(());
        }
        total_kbps *= limit as f64 / size as f64 * 0.92;
    }
    bail!("it does not fit in {limit_mb} MB; trim it shorter")
}

/// Two passes of x264: at these bitrates it looked at least as good as NVENC, and it works on every PC,
/// whatever its graphics card and driver.
fn encode(
    tools: &Tools,
    source: &Source,
    shape: &Shape,
    height: u32,
    to: &Path,
    progress: &mut dyn FnMut(f64),
) -> Result<()> {
    let length = source.length;
    let video = format!(
        "fps={},scale=-2:{height}:flags=lanczos,format=yuv420p",
        shape.fps
    );
    let log = Temp::beside(&to.with_extension("log"));
    let pass = |c: &mut Command, n: &str| {
        c.args(["-ss", &format!("{:.6}", source.start), "-i"])
            .arg(source.from);
        c.args([
            "-t",
            &format!("{length:.6}"),
            "-map",
            "0:v:0",
            "-vf",
            &video,
        ]);
        c.args(["-c:v", "libx264", "-preset", "fast", "-profile:v", "high"]);
        c.args(["-b:v", &format!("{}k", shape.video_kbps)]);
        c.args(["-maxrate", &format!("{}k", shape.video_kbps * 3 / 2)]);
        c.args(["-bufsize", &format!("{}k", shape.video_kbps * 2)]);
        c.args(BT709);
        c.args(["-pass", n, "-passlogfile"]).arg(&log.path);
    };
    let cancel = Some(source.cancel);
    let result = ffmpeg(tools, cancel, &mut |t| progress(t / length / 2.0), |c| {
        pass(c, "1");
        c.args(["-an", "-f", "null", "-"]);
    })
    .and_then(|()| {
        ffmpeg(
            tools,
            cancel,
            &mut |t| progress(0.5 + t / length / 2.0),
            |c| {
                pass(c, "2");
                c.args(["-filter_complex", &source.sound, "-map", "[a]"]);
                c.args(["-c:a", "aac", "-b:a", &format!("{}k", shape.audio_kbps)]);
                c.args(["-movflags", "+faststart"]).arg(to);
            },
        )
    });
    for suffix in PASS_LOGS {
        let mut name = log.path.clone().into_os_string();
        name.push(suffix);
        let _ = fs::remove_file(name);
    }
    result
}
