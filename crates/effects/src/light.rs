//! Pictures as amounts of light. What a camera adds up while its shutter is open is light, not the values a
//! video stores: only so do bright streaks look right.
use crate::{pool::Pool, wide::wide};
use std::sync::LazyLock;

/// Full light. It fits 15 bits, so that every stored value comes back exactly.
pub const FULL: f32 = 32767.0;

struct Tables {
    to: [i16; 256],
    from: Vec<u8>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let light = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let stored = |l: f32| {
        if l <= 0.0031308 {
            l * 12.92
        } else {
            1.055 * l.powf(1.0 / 2.4) - 0.055
        }
    };
    Tables {
        to: std::array::from_fn(|i| (light(i as f32 / 255.0) * FULL).round() as i16),
        from: (0..1 << 15)
            .map(|i| (stored(i as f32 / FULL) * 255.0).round() as u8)
            .collect(),
    }
});

/// Back to the values of a video.
pub struct Stored(&'static [u8; 1 << 15]);

impl Stored {
    pub fn table() -> Self {
        Self(TABLES.from.as_slice().try_into().expect("it has 15 bits"))
    }

    #[inline(always)]
    pub fn pixel(&self, light: [f32; 4]) -> [u8; 4] {
        let c = |v: f32| self.0[(v + 0.5) as i32 as usize & 0x7fff];
        [c(light[0]), c(light[1]), c(light[2]), 255]
    }
}

/// Red, green and blue as light, multiplied by the fourth value: how much a pixel belongs to the world. What
/// stands in front of it, like the HUD, is left out and so cannot smear.
#[derive(Default)]
pub struct Light {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[i16; 4]>,
}

impl Light {
    /// `world` has a value for each pixel, 255 being all of it.
    /// `old` is one that is not needed any more: its memory is used again.
    pub fn new(
        rgb: &[u8],
        world: &[u8],
        (width, height): (usize, usize),
        old: Light,
        pool: &Pool,
    ) -> Self {
        let to = &TABLES.to;
        let mut data = old.data;
        data.resize(width * height, [0; 4]);
        pool.parts(&mut data, width * 16, |i, out| {
            let from = rgb[i * width * 16 * 4..].as_chunks::<4>().0;
            let world = &world[i * width * 16..];
            for ((out, p), w) in out.iter_mut().zip(from).zip(world) {
                let light = [to[p[0] as usize], to[p[1] as usize], to[p[2] as usize]];
                *out = match w {
                    255 => [light[0], light[1], light[2], FULL as i16],
                    0 => [0; 4],
                    w => {
                        let part = |l: i16| (i32::from(l) * i32::from(*w) / 255) as i16;
                        let [r, g, b] = light.map(part);
                        [r, g, b, part(FULL as i16)]
                    }
                };
            }
        });
        Self {
            width,
            height,
            data,
        }
    }

    pub fn half(&self, old: Light, pool: &Pool) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        let mut data = old.data;
        data.resize(width * height, [0; 4]);
        pool.parts(&mut data, width * 16, |part, rows| {
            wide(|| {
                for (y, row) in rows.chunks_exact_mut(width).enumerate() {
                    let i = (part * 16 + y) * 2 * self.width;
                    let a = self.data[i..][..self.width].as_chunks::<2>().0;
                    let b = self.data[i + self.width..][..self.width].as_chunks::<2>().0;
                    for ((out, a), b) in row.iter_mut().zip(a).zip(b) {
                        for c in 0..4 {
                            let sum = i32::from(a[0][c])
                                + i32::from(a[1][c])
                                + i32::from(b[0][c])
                                + i32::from(b[1][c]);
                            out[c] = ((sum + 2) >> 2) as i16;
                        }
                    }
                }
            })
        });
        Self {
            width,
            height,
            data,
        }
    }

    /// The sum of what lies at `from - after * way` for each moment, times its weight. Outside the picture the
    /// nearest edge counts. This is where nearly all the time of a blur goes.
    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    pub fn along(&self, from: [f32; 2], way: [f32; 2], moments: &[(f32, f32)]) -> [f32; 4] {
        use std::arch::x86_64::*;
        assert!(self.width > 1 && self.height > 1 && self.data.len() >= self.width * self.height);
        // SAFETY: SSE2 is part of x86-64. The place is limited to the picture less one pixel, so that the
        // four pixels around it are all inside `data`, which was checked above. NaN becomes 0 in `max`.
        unsafe {
            let from = _mm_set_ps(0.0, 0.0, from[1], from[0]);
            let way = _mm_set_ps(0.0, 0.0, way[1], way[0]);
            // A little less than the last pixel, so that there is always a next one.
            let end = |length: usize| (length - 1) as f32 * (1.0 - 1e-6) - 1e-3;
            let last = _mm_set_ps(0.0, 0.0, end(self.height), end(self.width));
            let mut sum = _mm_setzero_ps();
            for &(after, weight) in moments {
                let at = _mm_sub_ps(from, _mm_mul_ps(way, _mm_set1_ps(after)));
                let at = _mm_min_ps(_mm_max_ps(at, _mm_setzero_ps()), last);
                let whole = _mm_cvttps_epi32(at);
                let part = _mm_sub_ps(at, _mm_cvtepi32_ps(whole));
                let x = _mm_cvtsi128_si32(whole) as usize;
                let y = _mm_cvtsi128_si32(_mm_shuffle_epi32::<1>(whole)) as usize;
                // Weights of the four pixels in 1/16384: across first, then down.
                let fx = _mm_shuffle_ps::<0>(part, part);
                let fy = _mm_shuffle_ps::<0b01010101>(part, part);
                let across = _mm_add_ps(
                    _mm_set_ps(0.0, 1.0, 0.0, 1.0),
                    _mm_mul_ps(fx, _mm_set_ps(1.0, -1.0, 1.0, -1.0)),
                );
                let down = _mm_add_ps(
                    _mm_set_ps(0.0, 0.0, 16384.0, 16384.0),
                    _mm_mul_ps(fy, _mm_set_ps(16384.0, 16384.0, -16384.0, -16384.0)),
                );
                let w = _mm_cvtps_epi32(_mm_mul_ps(across, down));
                let w = _mm_packs_epi32(w, w);
                let above = _mm_shuffle_epi32::<0>(w);
                let below = _mm_shuffle_epi32::<0b01010101>(w);
                let row = |y: usize, w: __m128i| {
                    let at = self.data.as_ptr().add(y * self.width + x);
                    let two = _mm_loadu_si128(at.cast());
                    _mm_madd_epi16(_mm_unpacklo_epi16(two, _mm_unpackhi_epi64(two, two)), w)
                };
                let p = _mm_add_epi32(row(y, above), row(y + 1, below));
                let weight = _mm_set1_ps(weight);
                sum = _mm_add_ps(sum, _mm_mul_ps(_mm_cvtepi32_ps(p), weight));
            }
            let mut out = [0.0; 4];
            _mm_storeu_ps(
                out.as_mut_ptr(),
                _mm_mul_ps(sum, _mm_set1_ps(1.0 / 16384.0)),
            );
            out
        }
    }

    #[cfg(not(target_arch = "x86_64"))]
    pub fn along(&self, from: [f32; 2], way: [f32; 2], moments: &[(f32, f32)]) -> [f32; 4] {
        let mut sum = [0.0; 4];
        for &(after, weight) in moments {
            let at = [0, 1].map(|i| from[i] - after * way[i]);
            let (i, w) = corner(at[0], at[1], self.width, self.height);
            let p = [i, i + 1, i + self.width, i + self.width + 1].map(|i| self.data[i]);
            let p = mix(p, w);
            (0..4).for_each(|c| sum[c] += p[c] * weight);
        }
        sum
    }
}

/// The upper left of the four pixels around a place, and how much each counts.
#[inline(always)]
fn corner(x: f32, y: f32, width: usize, height: usize) -> (usize, [f32; 4]) {
    let x = x.max(0.0).min((width - 1) as f32);
    let y = y.max(0.0).min((height - 1) as f32);
    // Going through i32 is a single step for the processor.
    let ix = (x as i32 as usize).min(width - 2);
    let iy = (y as i32 as usize).min(height - 2);
    let (fx, fy) = (x - ix as i32 as f32, y - iy as i32 as f32);
    let both = fx * fy;
    (
        iy * width + ix,
        [1.0 - fx - fy + both, fx - both, fy - both, both],
    )
}

#[inline(always)]
fn mix(p: [[i16; 4]; 4], w: [f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for (p, w) in p.iter().zip(w) {
        for c in 0..4 {
            out[c] += f32::from(p[c]) * w;
        }
    }
    out
}

#[inline(always)]
pub fn pixel(p: [u8; 4]) -> [i16; 4] {
    let to = &TABLES.to;
    [
        to[p[0] as usize],
        to[p[1] as usize],
        to[p[2] as usize],
        FULL as i16,
    ]
}

/// Light of a stored picture between its pixels, with everything that is in it.
#[inline(always)]
pub fn whole(rgb: &[[u8; 4]], x: f32, y: f32, width: usize, height: usize) -> [f32; 4] {
    let (i, w) = corner(x, y, width, height);
    let at = [i, i + 1, i + width, i + width + 1];
    mix(at.map(|i| pixel(rgb[i])), w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_value_comes_back() {
        let stored = Stored::table();
        for (v, light) in TABLES.to.iter().enumerate() {
            let l = f32::from(*light);
            assert_eq!(stored.pixel([l; 4])[0], v as u8);
        }
    }
}
