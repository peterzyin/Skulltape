//! The frames of the recording that are in use, and the frames of the finished video made from them.
use crate::{
    blur::{self, Exposed, Exposure, Picture, Tap},
    flow::{self, Luma, Memory, Motion},
    pool::Pool,
    time::TimeMap,
};
use skulltape_types::effects::Blur;
use std::collections::VecDeque;

/// Pictures are packed, 4 bytes for each pixel: red, green, blue and one that is not used.
pub struct Film {
    pub width: usize,
    pub height: usize,
    /// Frames per second of the recording and of the finished video.
    pub from_rate: f64,
    pub to_rate: f64,
    pub time: TimeMap,
    pub blur: Blur,
    /// Make the frames in between in slow motion.
    pub between: bool,
    frames: VecDeque<Frame>,
    /// Number of the first of `frames`.
    first: i64,
    /// Known once the recording has ended.
    last: Option<i64>,
    motions: VecDeque<(i64, Motion)>,
    memory: Memory,
    spare: Vec<Vec<u8>>,
    spare_light: Vec<Exposed>,
}

struct Frame {
    rgb: Vec<u8>,
    luma: Option<Luma>,
    exposed: Option<Exposed>,
}

impl Film {
    pub fn new(
        (width, height): (usize, usize),
        (from_rate, to_rate): (f64, f64),
        time: TimeMap,
        blur: Blur,
        between: bool,
    ) -> Self {
        Self {
            width,
            height,
            from_rate,
            to_rate,
            time,
            blur,
            between,
            frames: VecDeque::new(),
            first: 0,
            last: None,
            motions: VecDeque::new(),
            memory: Memory::default(),
            spare: Vec::new(),
            spare_light: Vec::new(),
        }
    }

    /// The first frame that comes is number `first` of the recording, not its beginning.
    pub fn starting_at(mut self, first: i64) -> Self {
        self.first = first;
        self
    }

    /// The frames of the recording that frame `n` of the finished video can need: the first and the last.
    pub fn reach(&self, n: usize) -> (i64, i64) {
        let e = self.exposure(n);
        // One more on each side, because a motion leads from one frame to the next.
        let away = e.open / 2.0 + 2.0;
        (
            ((e.at - away).floor() as i64).max(0),
            (e.at + away).ceil() as i64,
        )
    }

    /// Whether frame `n` of the finished video is anything but a frame of the recording as it is.
    pub fn is_made(&self, n: usize) -> bool {
        let e = self.exposure(n);
        e.follow || e.open > 0.0
    }

    /// An empty buffer for the next frame of the recording, used again where possible.
    pub fn buffer(&mut self) -> Vec<u8> {
        self.spare.pop().unwrap_or_default()
    }

    /// The next frame of the recording.
    pub fn push(&mut self, rgb: Vec<u8>) {
        assert_eq!(
            rgb.len(),
            self.width * self.height * 4,
            "a frame has the wrong size"
        );
        self.frames.push_back(Frame {
            rgb,
            luma: None,
            exposed: None,
        });
    }

    /// There are no more frames. At least one must have come.
    pub fn end(&mut self) {
        self.last = Some(self.first + self.frames.len() as i64 - 1);
    }

    fn exposure(&self, n: usize) -> Exposure {
        let t = n as f64 * 1000.0 / self.to_rate;
        let u = self.time.to_source(t);
        let speed = self.time.speed_at(u);
        let ratio = self.from_rate / self.to_rate;
        let at = u * self.from_rate / 1000.0;
        let open = f64::from(self.blur.amount) / 100.0 * ratio * speed;
        // Far more than any clip has.
        let last = self.last.unwrap_or(i64::MAX / 4);
        blur::exposure(&self.blur, at, open, speed < 0.999, self.between, last)
    }

    fn taps(&self, n: usize) -> Vec<Tap> {
        blur::taps(&self.exposure(n), &self.blur)
    }

    /// Whether frame `n` of the finished video can be drawn, or more of the recording has to come first.
    pub fn is_ready(&self, n: usize) -> bool {
        let here = self.first + self.frames.len() as i64 - 1;
        self.last.is_some()
            || self
                .taps(n)
                .iter()
                .all(|t| t.frame <= here && t.step.is_none_or(|s| s < here))
    }

    /// Frame `n` of the finished video. They must be asked for in order.
    pub fn draw(&mut self, n: usize, out: &mut Vec<u8>, pool: &Pool) {
        let mut taps = self.taps(n);
        let oldest = taps.iter().map(|t| t.step.unwrap_or(t.frame).min(t.frame));
        self.forget_before(oldest.min().expect("there is always a tap"));
        out.resize(self.width * self.height * 4, 0);
        if let [Tap {
            frame, after: 0.0, ..
        }] = taps[..]
        {
            out.copy_from_slice(&self.frames[(frame - self.first) as usize].rgb);
            return;
        }
        for step in taps.iter().filter_map(|t| t.step) {
            self.find_motion(step, pool);
        }
        self.stay_in_scene(&mut taps, n);
        let (width, height) = (self.width, self.height);
        for t in &taps {
            let frame = &mut self.frames[(t.frame - self.first) as usize];
            if frame.exposed.is_none() {
                let near = |s: i64| s == t.frame || s == t.frame - 1;
                let motions = self.motions.iter().filter(|(s, _)| near(*s));
                let old = self.spare_light.pop().unwrap_or_default();
                let motions: Vec<&Motion> = motions.map(|(_, m)| m).collect();
                frame.exposed = Some(Exposed::new(
                    &frame.rgb,
                    &motions,
                    (width, height),
                    old,
                    pool,
                ));
            }
        }
        let frame = |i: i64| {
            let frame = &self.frames[(i - self.first) as usize];
            Picture {
                rgb: &frame.rgb,
                light: frame.exposed.as_ref().expect("made above"),
            }
        };
        blur::draw(
            &taps,
            (width, height),
            frame,
            |step| self.motion(step),
            out,
            pool,
        );
    }

    fn motion(&self, step: i64) -> &Motion {
        let found = self.motions.iter().find(|(s, _)| *s == step);
        &found.expect("found before drawing").1
    }

    /// Nothing from the other side of a cut may shine through.
    fn stay_in_scene(&self, taps: &mut Vec<Tap>, n: usize) {
        let at = self.exposure(n).at;
        let cuts: Vec<i64> = self
            .motions
            .iter()
            .filter(|(_, m)| m.cut)
            .map(|(s, _)| *s)
            .collect();
        for cut in cuts {
            let after = at > cut as f64 + 0.5;
            let home = if after { cut + 1 } else { cut };
            if taps.iter().any(|t| (t.frame > cut) == after) {
                taps.retain(|t| (t.frame > cut) == after);
            } else {
                taps.iter_mut().for_each(|t| t.frame = home);
            }
        }
        let sum: f32 = taps.iter().map(|t| t.weight).sum();
        taps.iter_mut().for_each(|t| t.weight /= sum);
    }

    fn find_motion(&mut self, step: i64, pool: &Pool) {
        if self.motions.iter().any(|(s, _)| *s == step) {
            return;
        }
        let i = (step - self.first) as usize;
        for frame in self.frames.range_mut(i..i + 2) {
            if frame.luma.is_none() {
                frame.luma = Some(Luma::new(&frame.rgb, self.width, self.height, pool));
            }
        }
        let luma = |i: usize| self.frames[i].luma.as_ref().expect("made above");
        let motion = flow::estimate(luma(i), luma(i + 1), &mut self.memory, pool);
        self.motions.push_back((step, motion));
    }

    fn forget_before(&mut self, oldest: i64) {
        while self.first < oldest && self.frames.len() > 1 {
            let frame = self.frames.pop_front().expect("there is one");
            self.first += 1;
            let mut rgb = frame.rgb;
            rgb.clear();
            self.spare.push(rgb);
            self.spare_light.extend(frame.exposed);
        }
        self.motions.retain(|(s, _)| *s >= self.first);
    }
}
