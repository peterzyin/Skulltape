//! The exports with effects: FFmpeg decodes, `skulltape-effects` draws each frame, FFmpeg encodes.
use crate::{
    export::{encode_video, fit_rendered, mix_graph, part, Quality},
    inspect,
    pipe::{output, Decoder, Encoder},
    run::{quiet, Temp, Watch},
    to_ms, Export, Info, Tools,
};
use anyhow::{ensure, Result};
use skulltape_effects::{
    film::Film,
    moments,
    picture::{finished_size, Painter},
    pool::Pool,
    sound,
    time::TimeMap,
    Moment,
};
use skulltape_types::{
    effects::{BlurMethod, Effects},
    keys::KeyLog,
    Span, TrackMix,
};
use std::{fs, path::Path, process::Command, thread};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_LOWEST,
};

/// What the effects need to know about the clip. Times are offsets inside the source file.
pub struct Look<'a> {
    /// As stored: limits and strength are worked in here.
    pub effects: &'a Effects,
    /// All kills of the file, in any order.
    pub kills: &'a [Moment],
    /// Events by time.
    pub keys: Option<&'a KeyLog>,
    /// Wall clock in ms of the file's first frame, for the key log.
    pub started_at: u64,
}

/// With all effects, trimmed to the frame. Without `limit_mb` in high quality, else under that size.
pub fn export_effects(
    tools: &Tools,
    export: &Export,
    look: &Look,
    limit_mb: Option<u32>,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let Some(limit_mb) = limit_mb else {
        return render(tools, export, look, Quality::High, export.to, progress);
    };
    let between = Temp::beside(export.to);
    // Following the motion takes far longer than encoding twice.
    let first = if follows_motion(&look.effects.effective()) {
        0.8
    } else {
        0.5
    };
    let quality = Quality::Between;
    render(tools, export, look, quality, &between.path, &mut |p| {
        progress(p * first)
    })?;
    let mut second = |p: f32| progress(first + p * (1.0 - first));
    let (from, to) = (&between.path, export.to);
    fit_rendered(tools, from, to, export.cancel, limit_mb, &mut second)
}

/// The slowest thing there is, all through the clip.
pub(crate) fn follows_motion(effective: &Effects) -> bool {
    effective.blur.on && effective.blur.method == BlurMethod::Smooth
}

/// Smooth to the eye, and what phones and chats play without trouble.
const FASTEST: u32 = 60;

/// Frames per second of the finished video.
pub(crate) fn finished_rate(from: (u32, u32)) -> (u32, u32) {
    if from.0 > FASTEST * from.1 {
        (FASTEST, 1)
    } else {
        from
    }
}

pub(crate) fn per_second((n, d): (u32, u32)) -> f64 {
    f64::from(n) / f64::from(d)
}

fn render(
    tools: &Tools,
    export: &Export,
    look: &Look,
    quality: Quality,
    to: &Path,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let mut watch = Watch::new(Some(export.cancel));
    let info = inspect(tools, export.from)?;
    let part = part(export.from, export.trim, &info)?;
    let drawing = Drawing::new(export.from, export.trim, part, look, info)?;
    let mut slowed = None;
    if !drawing.time.is_plain() {
        let samples = drawing.sound(tools, export.mix, drawing.length(), &mut watch)?;
        let made = Temp::beside(&to.with_extension("f32"));
        fs::write(&made.path, to_bytes(&samples))?;
        slowed = Some(made);
    }
    let out = Temp::beside(to);
    let slowed_file = slowed.as_ref().map(|made| made.path.as_path());
    let encode = encode(tools, &drawing, export.mix, slowed_file, quality, &out.path);
    drawing.draw(tools, encode, &mut watch, progress)?;
    drop(slowed);
    out.keep(to)?;
    progress(1.0);
    Ok(())
}

/// A clip with effects before it is drawn: how large, how fast and how long it comes out.
pub(crate) struct Drawing<'a> {
    from: &'a Path,
    look: &'a Look<'a>,
    info: Info,
    /// Start and length in the source, in seconds.
    part: (f64, f64),
    effects: Effects,
    /// Places in the finished video, in ms.
    kills: Vec<f64>,
    time: TimeMap,
    /// Of the source.
    size: (usize, usize),
    pub finished_size: (usize, usize),
    pub finished_rate: (u32, u32),
    /// Frames of the finished video.
    count: usize,
}

impl<'a> Drawing<'a> {
    /// `trim` as the user set it says which kills count, and `part` what is drawn: start and length in seconds.
    pub fn new(
        from: &'a Path,
        trim: Option<Span>,
        (start, length): (f64, f64),
        look: &'a Look,
        info: Info,
    ) -> Result<Self> {
        let effects = look.effects.effective();
        let size = size(&info, None)?;
        let finished_rate = finished_rate(info.rate);
        let finished = per_second(finished_rate);
        let clip = trim.unwrap_or(Span {
            start_ms: 0,
            end_ms: to_ms(info.duration),
        });
        let start_ms = start * 1000.0;
        let mut kills = moments::chosen(&effects.timing, look.kills, clip);
        kills.iter_mut().for_each(|k| *k -= start_ms);
        let length_ms = length * 1000.0;
        let time = TimeMap::new(&effects.slow, &kills, length_ms, Some(1000.0 / finished));
        Ok(Self {
            from,
            look,
            part: (start, length),
            kills: kills.iter().map(|k| time.to_output(*k)).collect(),
            size,
            finished_size: finished_size(&effects, size),
            finished_rate,
            count: ((time.length() / 1000.0 * finished).round() as usize).max(1),
            info,
            effects,
            time,
        })
    }

    /// Of the finished video, in seconds.
    pub fn length(&self) -> f64 {
        self.count as f64 / per_second(self.finished_rate)
    }

    pub fn follows_motion(&self) -> bool {
        follows_motion(&self.effects)
    }

    /// The mixed sound with slow motion worked in, `length` seconds of it.
    pub fn sound(
        &self,
        tools: &Tools,
        mix: &[TrackMix],
        length: f64,
        watch: &mut Watch,
    ) -> Result<Vec<Sample>> {
        if self.time.is_plain() {
            let part = (self.part.0, length);
            return mixed(tools, self.from, &self.info, part, mix, watch);
        }
        let sound = mixed(tools, self.from, &self.info, self.part, mix, watch)?;
        let (how, count) = (self.effects.slow.sound, samples(length));
        Ok(sound::retime(&sound, &self.time, how, count))
    }

    /// Every frame goes to `encode`, which takes them packed as rgb0 from its input.
    pub fn draw(
        self,
        tools: &Tools,
        encode: Command,
        watch: &mut Watch,
        progress: &mut dyn FnMut(f32),
    ) -> Result<()> {
        let (effects, size, count) = (&self.effects, self.size, self.count);
        let finished = per_second(self.finished_rate);
        let mut painter = Painter::new(effects, size, self.kills, self.look.keys);
        let decode = decode(tools, self.from, &self.info, self.part, size);
        let mut decoder = Decoder::new(decode, size.0 * size.1 * 4)?;
        let mut encoder = Encoder::new(encode)?;

        let _lower = Lower::new();
        let pool = Pool::new(threads(), || lower(THREAD_PRIORITY_LOWEST));
        let rates = (per_second(self.info.rate), finished);
        let (blur, smooth) = (effects.blur.clone(), effects.slow.smooth);
        let mut film = Film::new(size, rates, self.time, blur, smooth);
        let mut picture = Vec::new();
        let mut read = 0;
        for n in 0..count {
            while !film.is_ready(n) {
                match decoder.next(film.buffer(), watch)? {
                    Some(frame) => {
                        film.push(frame);
                        read += 1;
                    }
                    None => {
                        ensure!(read > 0, "the trim is outside the video");
                        film.end();
                    }
                }
            }
            let mut frame = encoder.buffer(watch)?;
            film.draw(n, &mut picture, &pool);
            let t = n as f64 * 1000.0 / finished;
            let start = self.look.started_at as f64 + self.part.0 * 1000.0;
            let clock = start + film.time.to_source(t);
            painter.draw(&picture, t, clock, &mut frame, &pool);
            encoder.push(frame);
            // Drawing is progress too, however long it takes.
            watch.moved();
            progress((n + 1) as f32 / (count + 1) as f32);
        }
        drop(decoder);
        encoder.finish(watch)
    }

    /// What `draw` sends, as the next input of `c`.
    pub fn frames_input(&self, c: &mut Command) {
        let ((width, height), (n, d)) = (self.finished_size, self.finished_rate);
        c.args(["-f", "rawvideo", "-pix_fmt", "rgb0"]);
        c.args(["-s", &format!("{width}x{height}")]);
        c.args(["-r", &format!("{n}/{d}"), "-i", "pipe:0"]);
    }
}

/// Leaves some of the processor to the game and to FFmpeg.
pub(crate) fn threads() -> usize {
    let all = thread::available_parallelism().map_or(4, |n| n.get());
    all.saturating_sub(2).max(1)
}

/// What the lowest priority in this process comes to is that of FFmpeg's.
pub(crate) fn lower(to: i32) {
    // SAFETY: the handle of the current thread is always valid.
    unsafe { SetThreadPriority(GetCurrentThread(), to) };
}

/// Lowers the priority of the calling thread, which draws too, until it is dropped.
pub(crate) struct Lower(i32);

impl Lower {
    pub(crate) fn new() -> Self {
        // SAFETY: the handle of the current thread is always valid.
        let before = unsafe { GetThreadPriority(GetCurrentThread()) };
        lower(THREAD_PRIORITY_LOWEST);
        Self(before)
    }
}

impl Drop for Lower {
    fn drop(&mut self) {
        lower(self.0);
    }
}

/// Of the frames to draw. They are only made smaller, never larger.
pub(crate) fn size(info: &Info, height: Option<u32>) -> Result<(usize, usize)> {
    let (width, full) = (info.width as usize, info.height as usize);
    let size = match height.map(|h| h as usize & !1) {
        Some(height) if height < full => {
            let width = width as f64 * height as f64 / full as f64;
            ((width / 2.0).round() as usize * 2, height)
        }
        _ => (width, full),
    };
    ensure!(
        size.0 >= 16 && size.1 >= 16,
        "the picture is too small for effects"
    );
    Ok(size)
}

/// The wanted part of the source.
pub(crate) fn input(c: &mut Command, from: &Path, info: &Info, (start, length): (f64, f64)) {
    c.args(["-ss", &format!("{:.6}", info.seek(start))]);
    c.args(["-t", &format!("{length:.6}"), "-i"]).arg(from);
}

pub(crate) fn decode(
    tools: &Tools,
    from: &Path,
    info: &Info,
    part: (f64, f64),
    (width, height): (usize, usize),
) -> Command {
    let mut c = quiet(tools);
    input(&mut c, from, info, part);
    let (n, d) = info.rate;
    let matrix = info.matrix();
    c.args(["-map", "0:v:0", "-vf"]).arg(format!(
        "fps={n}/{d}:start_time=0,scale={width}:{height}:in_color_matrix={matrix}:out_range=pc\
         :flags=bicubic+accurate_rnd+full_chroma_int,format=rgb0"
    ));
    c.args(["-f", "rawvideo", "pipe:1"]);
    c
}

fn encode(
    tools: &Tools,
    drawing: &Drawing,
    mix: &[TrackMix],
    slowed: Option<&Path>,
    quality: Quality,
    to: &Path,
) -> Command {
    let mut c = quiet(tools);
    let graph = if let Some(file) = slowed {
        samples_input(&mut c, file);
        "[0:a:0]anull[a]".into()
    } else {
        input(&mut c, drawing.from, &drawing.info, drawing.part);
        mix_graph(&drawing.info, mix, drawing.length())
    };
    drawing.frames_input(&mut c);
    c.arg("-filter_complex").arg(format!(
        "{graph};[1:v]scale=out_color_matrix=bt709:out_range=tv\
         :flags=bicubic+accurate_rnd+full_chroma_int,format=yuv420p[v]"
    ));
    c.args(["-map", "[v]", "-map", "[a]"]);
    encode_video(&mut c, quality);
    let sound = match quality {
        Quality::High => "192k",
        Quality::Between => "256k",
    };
    c.args(["-c:a", "aac", "-b:a", sound, "-metadata:s:a:0", "title=Mix"]);
    c.args(["-movflags", "+faststart"]).arg(to);
    c
}

/// Left and right.
pub(crate) type Sample = [f32; 2];

/// How many there are in so many seconds.
pub(crate) fn samples(seconds: f64) -> usize {
    (seconds * sound::RATE as f64).round() as usize
}

pub(crate) fn to_bytes(samples: &[Sample]) -> Vec<u8> {
    let numbers = samples.as_flattened().iter();
    numbers.flat_map(|s| s.to_le_bytes()).collect()
}

/// A file of what `to_bytes` made, as the next input of `c`.
pub(crate) fn samples_input(c: &mut Command, file: &Path) {
    c.args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i"])
        .arg(file);
}

/// The chosen tracks of a part of the source, mixed.
pub(crate) fn mixed(
    tools: &Tools,
    from: &Path,
    info: &Info,
    part: (f64, f64),
    mix: &[TrackMix],
    watch: &mut Watch,
) -> Result<Vec<Sample>> {
    let mut c = quiet(tools);
    input(&mut c, from, info, part);
    c.args(["-filter_complex", &mix_graph(info, mix, part.1)]);
    c.args([
        "-map", "[a]", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1",
    ]);
    let bytes = output(c, watch)?;
    let numbers = bytes.as_chunks::<4>().0.iter();
    let numbers: Vec<f32> = numbers.map(|b| f32::from_le_bytes(*b)).collect();
    Ok(numbers.as_chunks::<2>().0.to_vec())
}
