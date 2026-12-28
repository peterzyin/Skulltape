//! Colour and the shape of the picture as plain formulas.
use crate::moments::smooth;
use skulltape_types::effects::{Colour, Shape, Vignette};

/// The part of the colour formula that works on each channel alone, and the saturation that mixes them.
#[derive(Debug, Clone, Copy)]
pub struct Grade {
    gain: [f32; 3],
    contrast: f32,
    lift: f32,
    saturation: f32,
}

impl Grade {
    pub fn new(e: &Colour) -> Self {
        let exposure = 2f32.powf(e.exposure / 2.2);
        let white = [
            1.0 + 0.2 * e.temperature / 100.0,
            1.0 - 0.1 * e.tint / 100.0,
            1.0 - 0.2 * e.temperature / 100.0,
        ];
        Self {
            gain: white.map(|w| w * exposure),
            contrast: 1.0 + e.contrast / 100.0,
            lift: 0.25 * e.fade / 100.0,
            saturation: e.saturation / 100.0,
        }
    }

    pub fn channel(&self, i: usize, c: f32) -> f32 {
        let c = (c * self.gain[i] - 0.5) * self.contrast + 0.5;
        (self.lift + c * (1.0 - self.lift)).clamp(0.0, 1.0)
    }

    #[inline(always)]
    pub fn saturate(&self, [r, g, b]: [f32; 3]) -> [f32; 3] {
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        [r, g, b].map(|c| (l + self.saturation * (c - l)).clamp(0.0, 1.0))
    }

    pub fn apply(&self, [r, g, b]: [f32; 3]) -> [f32; 3] {
        self.saturate([self.channel(0, r), self.channel(1, g), self.channel(2, b)])
    }
}

/// What the picture is multiplied by at a distance `r` from its centre, which is 1 in the corners.
pub fn vignette(e: &Vignette, r: f64) -> f64 {
    let inner = 0.95 * (1.0 - f64::from(e.size) / 100.0);
    1.0 - f64::from(e.amount) / 100.0 * smooth((r - inner) / (1.0 - inner))
}

/// The part of a picture that a shape keeps: its left edge and size. Both sides are even, as video needs.
pub fn crop(shape: Shape, width: u32, height: u32) -> (u32, u32, u32) {
    let height = height & !1;
    let sides = match shape {
        Shape::Original => None,
        Shape::Vertical => Some((9.0, 16.0)),
        Shape::Portrait => Some((4.0, 5.0)),
        Shape::Square => Some((1.0, 1.0)),
    };
    let wanted = sides.map_or(width, |(w, h)| {
        (f64::from(height) * w / h / 2.0).round() as u32 * 2
    });
    let kept = wanted.min(width) & !1;
    ((width - kept) / 2, kept, height)
}

/// Height of one black bar in pixels.
pub fn bar(bars: f32, height: u32) -> u32 {
    (f64::from(bars) / 200.0 * f64::from(height)).round() as u32
}
