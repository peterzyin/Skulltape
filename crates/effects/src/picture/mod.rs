//! Everything that happens to one finished frame after its motion: the steps 2 to 10 of docs/EFFECTS.md.
//! A step that is not switched on costs nothing.
mod glow;
mod place;

use crate::{
    grade::{self, Grade},
    moments,
    overlay::Overlay,
    pool::Pool,
    wide::wide,
};
use place::Place;
use skulltape_types::{effects::*, keys::KeyLog};

pub struct Painter {
    effects: Effects,
    /// Of the source.
    size: (usize, usize),
    /// Left edge, width and height of the part that is kept.
    kept: (usize, usize, usize),
    /// Places in the finished video, in ms.
    kills: Vec<f64>,
    grade: Option<Grade>,
    overlay: Option<Overlay>,
    spare: Vec<u8>,
}

/// Width and height of a finished frame. `effects` must be `effective`.
pub fn finished_size(effects: &Effects, (width, height): (usize, usize)) -> (usize, usize) {
    let (_, width, height) = grade::crop(effects.frame.shape, width as u32, height as u32);
    (width as usize, height as usize)
}

impl Painter {
    /// `effects` must be `effective`. `kills` are places in the finished video.
    pub fn new(
        effects: &Effects,
        (width, height): (usize, usize),
        kills: Vec<f64>,
        keys: Option<&KeyLog>,
    ) -> Self {
        let e = effects.clone();
        let (left, kept, rows) = grade::crop(e.frame.shape, width as u32, height as u32);
        let overlay = keys
            .filter(|_| e.keys.on)
            .and_then(|log| Overlay::new(&e.keys, log, kept, rows));
        let grade = e.colour.on.then(|| Grade::new(&e.colour));
        Self {
            size: (width, height),
            kept: (left as usize, kept as usize, rows as usize),
            kills,
            grade,
            overlay,
            spare: Vec::new(),
            effects: e,
        }
    }

    /// Width and height of the result.
    pub fn size(&self) -> (usize, usize) {
        (self.kept.1, self.kept.2)
    }

    /// `t` is the time in the finished video and `clock` the wall clock of what it shows, both in ms.
    pub fn draw(&mut self, from: &[u8], t: f64, clock: f64, out: &mut Vec<u8>, pool: &Pool) {
        let (width, height) = self.size();
        let e = &self.effects;
        out.resize(width * height * 4, 0);

        let mut at = Place {
            scale: 1.0,
            x: 0.0,
            y: 0.0,
        };
        if e.zoom.on {
            at.scale = moments::zoom(&e.zoom, &self.kills, t);
        }
        if e.shake.on {
            let s = moments::shake(&e.shake, &self.kills, t, height as f64);
            at = Place {
                scale: at.scale * s.scale,
                x: s.x,
                y: s.y,
            };
        }
        place::draw(from, self.size, self.kept, at, out, pool);

        if e.split.on {
            let shift = moments::split(&e.split, &self.kills, t, height as f64);
            if shift > 0.01 {
                place::split(out, width, shift, pool);
            }
        }
        if e.sharpen.on && e.sharpen.amount > 0.0 {
            self.spare.resize(out.len(), 0);
            sharpen(out, &mut self.spare, width, e.sharpen.amount, pool);
            std::mem::swap(out, &mut self.spare);
        }
        self.tone(t, out, pool);
        if let Some(overlay) = &mut self.overlay {
            overlay.draw(clock, out);
        }
    }

    /// Glow, colour, vignette, flash and bars, rounded once at the end.
    fn tone(&self, t: f64, out: &mut [u8], pool: &Pool) {
        let (width, height) = self.size();
        let e = &self.effects;
        let glow = (e.glow.on && e.glow.amount > 0.0)
            .then(|| glow::shine(out, width, height, &e.glow, pool));
        let vignette = (e.vignette.on && e.vignette.amount > 0.0).then_some(&e.vignette);
        let flash = if e.flash.on {
            moments::flash(&e.flash, &self.kills, t) as f32
        } else {
            0.0
        };
        let colour = rgb(&e.flash.colour).unwrap_or([255; 3]).map(f32::from);
        let bar = grade::bar(e.frame.bars, height as u32) as usize;
        let same = glow.is_none() && self.grade.is_none() && vignette.is_none() && flash < 0.001;
        if same && bar == 0 {
            return;
        }
        // Squares of the distances from the centre. The corners are 1 away.
        let square = |i: usize, length: usize| {
            let d = (2.0 * i as f32 + 1.0) / length as f32 - 1.0;
            d * d / 2.0
        };
        let across: Vec<f32> = (0..width).map(|x| square(x, width)).collect();
        const ROWS: usize = 16;
        pool.parts(out, width * 4 * ROWS, |part, out| {
            let mut line = [0; 3].map(|_| vec![0.0f32; width]);
            let mut shine = line.clone();
            for (y, out) in out.chunks_exact_mut(width * 4).enumerate() {
                let y = part * ROWS + y;
                if y < bar || y >= height - bar {
                    out.fill(0);
                    continue;
                }
                if same {
                    continue;
                }
                let out = out.as_chunks_mut::<4>().0;
                if let Some(glow) = &glow {
                    glow.row(y, &mut shine);
                }
                wide(|| {
                    read(out, &mut line);
                    if glow.is_some() {
                        let amount = e.glow.amount / 100.0;
                        for (line, shine) in line.iter_mut().zip(&shine) {
                            for (c, b) in line.iter_mut().zip(shine) {
                                *c = 1.0 - (1.0 - *c) * (1.0 - amount * b);
                            }
                        }
                    }
                    if let Some(grade) = &self.grade {
                        colours(grade, &mut line);
                    }
                    if let Some(vignette) = vignette {
                        darken(vignette, &across, square(y, height), &mut line);
                    }
                    if flash >= 0.001 {
                        for (line, colour) in line.iter_mut().zip(colour) {
                            for c in line.iter_mut() {
                                *c += (colour / 255.0 - *c) * flash;
                            }
                        }
                    }
                    write(&line, out);
                });
            }
        });
    }
}

type Line = [Vec<f32>; 3];

#[inline(always)]
fn read(from: &[[u8; 4]], line: &mut Line) {
    for (c, line) in line.iter_mut().enumerate() {
        for (v, p) in line.iter_mut().zip(from) {
            let p = u32::from_le_bytes(*p) >> (8 * c) & 255;
            *v = p as i32 as f32 * (1.0 / 255.0);
        }
    }
}

#[inline(always)]
fn write([r, g, b]: &Line, out: &mut [[u8; 4]]) {
    let whole = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as i32 as u32;
    for (((out, r), g), b) in out.iter_mut().zip(r).zip(g).zip(b) {
        *out = (whole(*r) | whole(*g) << 8 | whole(*b) << 16).to_le_bytes();
    }
}

#[inline(always)]
fn colours(grade: &Grade, [r, g, b]: &mut Line) {
    for ((r, g), b) in r.iter_mut().zip(g).zip(b) {
        [*r, *g, *b] = grade.apply([*r, *g, *b]);
    }
}

#[inline(always)]
fn darken(e: &Vignette, across: &[f32], down: f32, line: &mut Line) {
    let inner = 0.95 * (1.0 - e.size / 100.0);
    let (steep, amount) = (1.0 / (1.0 - inner), e.amount / 100.0);
    let [r, g, b] = line;
    for (((a, r), g), b) in across.iter().zip(r).zip(g).zip(b) {
        let x = (((a + down).sqrt() - inner) * steep).clamp(0.0, 1.0);
        let by = 1.0 - amount * (x * x * (3.0 - 2.0 * x));
        (*r, *g, *b) = (*r * by, *g * by, *b * by);
    }
}

fn sharpen(from: &[u8], out: &mut [u8], width: usize, amount: f32, pool: &Pool) {
    let height = from.len() / width / 4;
    let by = 1.5 * amount / 100.0;
    pool.parts(out, width * 4 * 16, |part, out| {
        // The sum of three rows, with a pixel repeated at each end.
        let mut sums = vec![0i16; width * 4 + 8];
        for (y, out) in out.chunks_exact_mut(width * 4).enumerate() {
            let y = part * 16 + y;
            let row = |y: usize| &from[y * width * 4..][..width * 4];
            let (above, here, below) = (row(y.max(1) - 1), row(y), row((y + 1).min(height - 1)));
            wide(|| {
                let inner = sums[4..].iter_mut();
                for (((s, a), h), b) in inner.zip(above).zip(here).zip(below) {
                    *s = i16::from(*a) + i16::from(*h) + i16::from(*b);
                }
            });
            sums.copy_within(4..8, 0);
            sums.copy_within(width * 4..width * 4 + 4, width * 4 + 4);
            wide(|| {
                let (left, middle, right) = (&sums[..], &sums[4..], &sums[8..]);
                let near = left.iter().zip(middle).zip(right);
                for ((out, c), ((l, m), r)) in out.iter_mut().zip(here).zip(near) {
                    let mean = f32::from(l + m + r) * (1.0 / 9.0);
                    let c = f32::from(*c);
                    *out = (c + by * (c - mean) + 0.5).clamp(0.0, 255.0) as i32 as u8;
                }
            });
        }
    });
}
