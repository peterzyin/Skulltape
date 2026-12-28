//! Zoom, shake and shape in one step, and the RGB split.
use crate::{pool::Pool, wide::wide};

/// Weights of the four pixels around a place, `part` of the way from the second to the third. A cubic keeps
/// edges sharp and moves smoothly by less than a pixel, which a slow zoom needs.
fn cubic(part: f32) -> [f32; 4] {
    let (a, b, c) = (part, part * part, part * part * part);
    [
        -0.5 * a + b - 0.5 * c,
        1.0 - 2.5 * b + 1.5 * c,
        0.5 * a + 2.0 * b - 1.5 * c,
        -0.5 * b + 0.5 * c,
    ]
}

/// For each pixel along one side of the result: the four pixels it is made of and their weights.
struct Steps {
    from: Vec<[u32; 4]>,
    weights: Vec<[f32; 4]>,
}

impl Steps {
    fn new(count: usize, length: usize, place: impl Fn(f64) -> f64) -> Self {
        let mut steps = Self {
            from: Vec::with_capacity(count),
            weights: Vec::with_capacity(count),
        };
        for i in 0..count {
            let at = place(i as f64);
            let whole = at.floor();
            let first = whole as i64 - 1;
            let near = |n: i64| (first + n).clamp(0, length as i64 - 1) as u32;
            steps.from.push([near(0), near(1), near(2), near(3)]);
            steps.weights.push(cubic((at - whole) as f32));
        }
        steps
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub scale: f64,
    /// Pixels to the right and down.
    pub x: f64,
    pub y: f64,
}

/// The part of the picture that a shape keeps, moved and enlarged around its centre.
pub fn draw(
    from: &[u8],
    (width, height): (usize, usize),
    (left, kept, rows): (usize, usize, usize),
    place: Place,
    out: &mut [u8],
    pool: &Pool,
) {
    if place.scale == 1.0 && place.x == 0.0 && place.y == 0.0 {
        pool.parts(out, kept * 4 * 32, |part, out| {
            for (y, out) in out.chunks_exact_mut(kept * 4).enumerate() {
                let start = ((part * 32 + y) * width + left) * 4;
                out.copy_from_slice(&from[start..start + kept * 4]);
            }
        });
        return;
    }
    // Pixel centres lie half a pixel in.
    let side = |offset: f64, size: usize, by: f64| {
        let middle = size as f64 / 2.0;
        move |i: f64| offset + middle + (i + 0.5 - middle - by) / place.scale - 0.5
    };
    let across = Steps::new(kept, width, side(left as f64, kept, place.x));
    let down = Steps::new(rows, height, side(0.0, rows, place.y));
    let from = from.as_chunks::<4>().0;
    pool.parts(out, kept * 4 * 16, |part, out| {
        let mut row = vec![[0.0f32; 4]; width];
        for (y, out) in out.chunks_exact_mut(kept * 4).enumerate() {
            let y = part * 16 + y;
            let lines = down.from[y].map(|y| &from[y as usize * width..][..width]);
            wide(|| {
                mix_rows(lines, down.weights[y], &mut row);
                mix_columns(&row, &across, out.as_chunks_mut().0);
            });
        }
    });
}

#[inline(always)]
fn mix_rows([a, b, c, d]: [&[[u8; 4]]; 4], w: [f32; 4], out: &mut [[f32; 4]]) {
    for ((((out, a), b), c), d) in out.iter_mut().zip(a).zip(b).zip(c).zip(d) {
        for i in 0..4 {
            out[i] = f32::from(a[i]) * w[0]
                + f32::from(b[i]) * w[1]
                + f32::from(c[i]) * w[2]
                + f32::from(d[i]) * w[3];
        }
    }
}

#[inline(always)]
fn mix_columns(row: &[[f32; 4]], steps: &Steps, out: &mut [[u8; 4]]) {
    for ((out, from), w) in out.iter_mut().zip(&steps.from).zip(&steps.weights) {
        let mut sum = [0.5f32; 4];
        for (i, w) in from.iter().zip(w) {
            let p = &row[*i as usize];
            for c in 0..4 {
                sum[c] += p[c] * w;
            }
        }
        *out = sum.map(|s| s.clamp(0.0, 255.0) as i32 as u8);
    }
}

/// Red moves right by `shift` pixels, blue left.
pub fn split(picture: &mut [u8], width: usize, shift: f64, pool: &Pool) {
    let red = Steps::new(width, width, |x| x - shift);
    let blue = Steps::new(width, width, |x| x + shift);
    pool.parts(picture, width * 4 * 32, |_, rows| {
        let mut row = vec![[0u8; 4]; width];
        for out in rows.as_chunks_mut::<4>().0.chunks_exact_mut(width) {
            row.copy_from_slice(out);
            for (c, steps) in [(0, &red), (2, &blue)] {
                for ((out, from), w) in out.iter_mut().zip(&steps.from).zip(&steps.weights) {
                    let mut sum = 0.5;
                    for (i, w) in from.iter().zip(w) {
                        sum += f32::from(row[*i as usize][c]) * w;
                    }
                    out[c] = sum.clamp(0.0, 255.0) as i32 as u8;
                }
            }
        }
    });
}
