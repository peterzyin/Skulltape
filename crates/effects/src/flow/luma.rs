//! Brightness of a picture at several sizes, which motion is searched in.
use crate::{pool::Pool, wide::wide};

/// Brightness from 0 to 255.
#[derive(Clone, Default)]
pub struct Plane {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

impl Plane {
    /// Between pixels, and at the nearest edge outside.
    #[inline(always)]
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0.0, (self.width - 1) as f32);
        let y = y.clamp(0.0, (self.height - 1) as f32);
        let (ix, iy) = (
            (x as usize).min(self.width - 2),
            (y as usize).min(self.height - 2),
        );
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let i = iy * self.width + ix;
        let (a, b) = (&self.data[i..i + 2], &self.data[i + self.width..][..2]);
        let top = a[0] + (a[1] - a[0]) * fx;
        let bottom = b[0] + (b[1] - b[0]) * fx;
        top + (bottom - top) * fy
    }

    fn half(from: &Plane, pool: &Pool) -> Plane {
        let (width, height) = (from.width / 2, from.height / 2);
        let mut data = vec![0.0; width * height];
        pool.parts(&mut data, width * 16, |part, rows| {
            for (y, row) in rows.chunks_exact_mut(width).enumerate() {
                let i = (part * 16 + y) * 2 * from.width;
                let a = from.data[i..][..from.width].as_chunks::<2>().0;
                let b = from.data[i + from.width..][..from.width].as_chunks::<2>().0;
                for ((out, a), b) in row.iter_mut().zip(a).zip(b) {
                    *out = (a[0] + a[1] + b[0] + b[1]) * 0.25;
                }
            }
        });
        Plane {
            width,
            height,
            data,
        }
    }
}

/// The smallest side a level may have.
const SMALLEST: usize = 30;

pub struct Luma {
    pub width: usize,
    pub height: usize,
    pub full: Vec<u8>,
    /// Greener than gray above 128, redder or bluer below. A crosshair can be as bright as the wall behind it.
    pub tint: Vec<u8>,
    /// How much brighter each pixel is than those around it. Thin letters keep that while the wall behind them
    /// shines through.
    pub edges: Vec<i8>,
    /// Half the size of the picture, a quarter, and so on.
    pub levels: Vec<Plane>,
}

impl Luma {
    /// `rgb` has four bytes for each pixel.
    pub fn new(rgb: &[u8], width: usize, height: usize, pool: &Pool) -> Self {
        let mut both = vec![[0u8; 2]; width * height];
        pool.parts(&mut both, width * 16, |i, out| {
            let rgb = rgb[i * width * 16 * 4..].as_chunks::<4>().0;
            wide(|| {
                for (out, p) in out.iter_mut().zip(rgb) {
                    let [r, g, b, _] = p.map(i32::from);
                    *out = [
                        ((54 * r + 183 * g + 19 * b + 128) >> 8) as u8,
                        (128 + (2 * g - r - b) / 4) as u8,
                    ];
                }
            })
        });
        let [mut full, mut tint] = [0; 2].map(|_| vec![0u8; width * height]);
        for (n, to) in [&mut full, &mut tint].into_iter().enumerate() {
            pool.parts(to, 1 << 16, |i, to| {
                to.iter_mut()
                    .zip(&both[i << 16..])
                    .for_each(|(t, b)| *t = b[n])
            });
        }

        let edges = edges(&full, width, height, pool);
        let (w, h) = (width / 2, height / 2);
        let mut data = vec![0.0; w * h];
        pool.parts(&mut data, w * 16, |part, rows| {
            for (y, row) in rows.chunks_exact_mut(w).enumerate() {
                let i = (part * 16 + y) * 2 * width;
                let a = full[i..][..width].as_chunks::<2>().0;
                let b = full[i + width..][..width].as_chunks::<2>().0;
                for ((out, a), b) in row.iter_mut().zip(a).zip(b) {
                    let sum = u16::from(a[0]) + u16::from(a[1]) + u16::from(b[0]) + u16::from(b[1]);
                    *out = f32::from(sum) * 0.25;
                }
            }
        });
        let mut levels = vec![Plane {
            width: w,
            height: h,
            data,
        }];
        loop {
            let last = &levels[levels.len() - 1];
            if last.width.min(last.height) < SMALLEST * 2 {
                break;
            }
            levels.push(Plane::half(last, pool));
        }
        Self {
            width,
            height,
            full,
            tint,
            edges,
            levels,
        }
    }
}

/// Each pixel without the mean of the 9 x 9 around it.
fn edges(full: &[u8], width: usize, height: usize, pool: &Pool) -> Vec<i8> {
    const REACH: usize = 4;
    const SIDE: usize = 2 * REACH + 1;
    const ROWS: usize = 32;
    let row = |y: i64| &full[y.clamp(0, height as i64 - 1) as usize * width..][..width];
    let mut out = vec![0i8; width * height];
    pool.parts(&mut out, width * ROWS, |part, out| {
        wide(|| {
            let reach = REACH as i64;
            let first = (part * ROWS) as i64;
            // Sums of the columns, with some more on both sides.
            let mut sums = vec![0u16; width + 2 * REACH];
            for y in first - reach..=first + reach {
                let sums = sums[REACH..].iter_mut();
                sums.zip(row(y)).for_each(|(s, p)| *s += u16::from(*p));
            }
            for (y, out) in out.chunks_exact_mut(width).enumerate() {
                let y = first + y as i64;
                let (left, right) = (sums[REACH], sums[REACH + width - 1]);
                sums[..REACH].fill(left);
                sums[REACH + width..].fill(right);
                for (x, (out, p)) in out.iter_mut().zip(row(y)).enumerate() {
                    let near: &[u16; SIDE] = sums[x..][..SIDE].try_into().unwrap();
                    let mut sum = 0u16;
                    for s in near {
                        sum += s;
                    }
                    let mean = (u32::from(sum) * 809) >> 16;
                    *out = (i32::from(*p) - mean as i32).clamp(-127, 127) as i8;
                }
                let (new, old) = (row(y + reach + 1), row(y - reach));
                for ((s, new), old) in sums[REACH..].iter_mut().zip(new).zip(old) {
                    *s = *s + u16::from(*new) - u16::from(*old);
                }
            }
        })
    });
    out
}
