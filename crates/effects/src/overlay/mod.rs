//! The key overlay. It must look like the player's, `ui/src/components/effects/KeyOverlay.svelte`.
pub mod keycap;
pub mod layout;
pub mod path;

use ab_glyph::FontRef;
use layout::{Block, KeyBox, Presses};
use path::Affine;
use skulltape_types::{effects::Keys, keys::KeyLog};

struct Cap {
    shape: KeyBox,
    label: String,
    /// Dark and fully lit, once they were needed. Only in between is a key drawn anew.
    drawn: [Option<Sprite>; 2],
}

/// A part of the canvas. Colours are already multiplied with the opacity, which comes last.
struct Sprite {
    left: usize,
    top: usize,
    width: usize,
    pixels: Vec<[f32; 4]>,
}

pub struct Overlay {
    style: Keys,
    fonts: [FontRef<'static>; 2],
    caps: Vec<Cap>,
    presses: Presses,
    /// From units to the pixels of the canvas.
    place: Affine,
    unit: f64,
    /// Where the canvas lies in the picture. It may stick out.
    left: i64,
    top: i64,
    width: usize,
    height: usize,
    /// Width of the picture.
    across: usize,
    /// The whole overlay as it was drawn last, and how lit each key was.
    pixels: Vec<[f32; 4]>,
    levels: Vec<f64>,
}

impl Overlay {
    /// `None` when every key is hidden.
    pub fn new(e: &Keys, log: &KeyLog, width: u32, height: u32) -> Option<Self> {
        let boxes = layout::boxes(e);
        let block = layout::block(e, &boxes, width, height)?;
        let (sin, cos) = f64::from(e.turn).to_radians().sin_cos();
        let (wide, high) = (
            block.width * cos.abs() + block.height * sin.abs(),
            block.width * sin.abs() + block.height * cos.abs(),
        );
        let room = room(e) * block.unit + 2.0;
        let edge = |at: f64, size: f64| {
            let half = size * block.unit / 2.0 + room;
            let from = (at - half).floor();
            (from as i64, (at + half - from).ceil() as usize + 1)
        };
        let ((left, wide), (top, high)) = (edge(block.x, wide), edge(block.y, high));
        let caps = boxes.into_iter().map(|shape| Cap {
            shape,
            label: shape
                .action
                .map_or(String::new(), |a| keycap::label(e, log, a)),
            drawn: [None, None],
        });
        Some(Self {
            fonts: keycap::fonts(e),
            caps: caps.collect(),
            presses: Presses::new(e, log),
            place: place(&block, (sin, cos), (left as f64, top as f64)),
            unit: block.unit,
            left,
            top,
            width: wide,
            height: high,
            across: width as usize,
            pixels: Vec::new(),
            levels: Vec::new(),
            style: e.clone(),
        })
    }

    /// `clock` is the wall clock of what the picture shows, in ms.
    pub fn draw(&mut self, clock: f64, picture: &mut [u8]) {
        let level = |c: &Cap| c.shape.action.map_or(0.0, |a| self.presses.level(a, clock));
        let levels: Vec<f64> = self.caps.iter().map(level).collect();
        // Most of the time nobody presses or lets go.
        if levels != self.levels {
            self.compose(&levels);
            self.levels = levels;
        }
        let opacity = self.style.opacity / 100.0;
        let height = (picture.len() / 4 / self.across) as i64;
        let from = (-self.left).max(0) as usize;
        let to = (self.across as i64 - self.left).clamp(0, self.width as i64) as usize;
        for (y, row) in self.pixels.chunks_exact(self.width).enumerate() {
            let y = self.top + y as i64;
            if from >= to || !(0..height).contains(&y) {
                continue;
            }
            let start = y as usize * self.across + (self.left + from as i64) as usize;
            let out = &mut picture.as_chunks_mut::<4>().0[start..];
            for (out, p) in out
                .iter_mut()
                .zip(&row[from..to])
                .filter(|(_, p)| p[3] > 0.0)
            {
                for c in 0..3 {
                    let under = f32::from(out[c]) / 255.0;
                    let over = under + (p[c] - under * p[3]) * opacity;
                    out[c] = (over.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
    }

    fn compose(&mut self, levels: &[f64]) {
        self.pixels.clear();
        self.pixels.resize(self.width * self.height, [0.0; 4]);
        // Pressed keys glow over the others.
        let mut order: Vec<usize> = (0..self.caps.len()).collect();
        order.sort_by(|a, b| levels[*a].total_cmp(&levels[*b]));
        for i in order {
            let still = [0.0, 1.0].iter().position(|l| *l == levels[i]);
            let kept = still.and_then(|s| self.caps[i].drawn[s].take());
            let sprite = kept.unwrap_or_else(|| self.sprite(&self.caps[i], levels[i]));
            for (y, row) in sprite.pixels.chunks_exact(sprite.width).enumerate() {
                let start = (sprite.top + y) * self.width + sprite.left;
                for (out, p) in self.pixels[start..].iter_mut().zip(row) {
                    over(out, *p);
                }
            }
            if let Some(s) = still {
                self.caps[i].drawn[s] = Some(sprite);
            }
        }
        if self.style.shadow > 0.0 {
            let mut shade: Vec<f32> = self.pixels.iter().map(|p| p[3]).collect();
            let size = f64::from(self.style.shadow_size) / 100.0 * self.unit;
            let drop = f64::from(self.style.shadow_drop) / 100.0 * self.unit;
            path::blur(&mut shade, self.width, size, drop);
            for (p, shade) in self.pixels.iter_mut().zip(shade) {
                // Black, below what is there.
                p[3] += (1.0 - p[3]) * shade * self.style.shadow / 100.0;
            }
        }
    }

    fn sprite(&self, cap: &Cap, level: f64) -> Sprite {
        let to = self
            .place
            .after(keycap::placed(&self.style, &cap.shape, level));
        let KeyBox { x, y, w, h, .. } = cap.shape;
        let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|(x, y)| to.at(x, y));
        let room = (glow_room(&self.style) * self.unit) as f32 + 2.0;
        let edge = |of: fn(&ab_glyph::Point) -> f32, most: usize| {
            let from = corners.iter().map(of).fold(f32::MAX, f32::min) - room;
            let end = corners.iter().map(of).fold(f32::MIN, f32::max) + room;
            let from = (from.floor().max(0.0) as usize).min(most - 1);
            (from, (end.ceil().max(0.0) as usize).clamp(from + 1, most))
        };
        let ((left, right), (top, bottom)) =
            (edge(|p| p.x, self.width), edge(|p| p.y, self.height));
        let (width, height) = (right - left, bottom - top);
        let inside = Affine([1.0, 0.0, 0.0, 1.0, -(left as f64), -(top as f64)]).after(to);
        let mut pixels = vec![[0.0; 4]; width * height];
        for paint in keycap::paints(&self.style, &cap.shape, &cap.label, level, &self.fonts) {
            let mut cover = paint.path.cover(inside, width, height);
            if paint.blur > 0.0 {
                path::blur(&mut cover, width, paint.blur * self.unit, 0.0);
            }
            let [r, g, b] = paint.colour;
            for (out, cover) in pixels.iter_mut().zip(cover).filter(|(_, c)| *c > 0.0) {
                let a = cover * paint.opacity;
                over(out, [r * a, g * a, b * a, a]);
            }
        }
        Sprite {
            left,
            top,
            width,
            pixels,
        }
    }
}

fn over(under: &mut [f32; 4], p: [f32; 4]) {
    let left = 1.0 - p[3];
    for c in 0..4 {
        under[c] = p[c] + under[c] * left;
    }
}

/// How far a glow reaches out of its key, in units. Letters may be larger than their key.
fn glow_room(e: &Keys) -> f64 {
    let glow = if e.glow > 0.0 {
        3.0 * f64::from(e.glow_size) / 100.0 + 0.05
    } else {
        0.0
    };
    let letters = (f64::from(e.text_size.max(e.word_size)) / 100.0 - 0.7).max(0.0);
    (glow + letters) * (1.0 + f64::from(e.grow.max(0.0)) / 100.0) + 0.05
}

/// The same for the whole overlay: also what leans or grows out of it, and the shadow.
fn room(e: &Keys) -> f64 {
    let lean = 1.5 * f64::from(e.slant.abs()).to_radians().tan();
    let grow = 2.5 * f64::from(e.grow.max(0.0)) / 100.0;
    let shadow = f64::from(3.0 * e.shadow_size + e.shadow_drop) / 100.0;
    glow_room(e) + lean + grow + if e.shadow > 0.0 { shadow } else { 0.0 }
}

fn place(block: &Block, (sin, cos): (f64, f64), (left, top): (f64, f64)) -> Affine {
    let u = block.unit;
    let turn = Affine([
        cos * u,
        sin * u,
        -sin * u,
        cos * u,
        block.x - left,
        block.y - top,
    ]);
    let (x, y) = block.middle;
    turn.after(Affine([1.0, 0.0, 0.0, 1.0, -x, -y]))
}
