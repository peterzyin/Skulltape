//! The bright parts of a picture, blurred. Done on a smaller picture: the blur leaves nothing fine in it.
use crate::{pool::Pool, wide::wide};
use skulltape_types::effects::Glow;

pub struct Shine {
    /// How many times smaller it is.
    by: usize,
    width: usize,
    height: usize,
    data: Vec<[f32; 4]>,
}

pub fn shine(picture: &[u8], width: usize, height: usize, e: &Glow, pool: &Pool) -> Shine {
    let sigma = e.size / 100.0 * height as f32;
    let mut by = 1;
    while by < 32 && sigma / (by * 2) as f32 >= 2.5 {
        by *= 2;
    }
    let small = [width.div_ceil(by), height.div_ceil(by)];
    let threshold = (e.threshold / 100.0).min(0.99);
    let bright: [f32; 256] =
        std::array::from_fn(|c| (c as f32 / 255.0 - threshold).max(0.0) / (1.0 - threshold));
    let picture = picture.as_chunks::<4>().0;
    let mut data = vec![[0.0f32; 4]; small[0] * small[1]];
    pool.parts(&mut data, small[0], |row, out| {
        let lines = row * by..(row * by + by).min(height);
        let share = 1.0 / lines.len() as f32;
        for y in lines {
            let line = picture[y * width..][..width].chunks(by);
            for (out, near) in out.iter_mut().zip(line) {
                let share = share / near.len() as f32;
                for p in near {
                    for c in 0..3 {
                        out[c] += bright[p[c] as usize] * share;
                    }
                }
            }
        }
    });
    // Making the picture smaller and larger again blurs a little too.
    let b = by as f32;
    let own = (b * b - 1.0) / 12.0 + if by > 1 { b * b / 6.0 } else { 0.0 };
    let sigma = (sigma * sigma - own).max(0.01).sqrt() / b;
    let reach = (3.0 * sigma).ceil() as i32;
    let bell = (-reach..=reach).map(|i| (-(i as f32 / sigma).powi(2) / 2.0).exp());
    let sum: f32 = bell.clone().sum();
    let bell: Vec<f32> = bell.map(|w| w / sum).collect();
    let data = across(&data, small[0], &bell, pool);
    let data = down(&data, small[0], &bell, pool);
    Shine {
        by,
        width: small[0],
        height: small[1],
        data,
    }
}

fn across(from: &[[f32; 4]], width: usize, bell: &[f32], pool: &Pool) -> Vec<[f32; 4]> {
    let reach = bell.len() / 2;
    let mut out = vec![[0.0f32; 4]; from.len()];
    pool.parts(&mut out, width, |y, out| {
        let row = &from[y * width..][..width];
        // With the edges repeated, so that no pixel needs to ask where it is.
        let mut line = vec![row[0]; reach];
        line.extend_from_slice(row);
        line.resize(width + 2 * reach, row[width - 1]);
        wide(|| {
            for (x, out) in out.iter_mut().enumerate() {
                for (p, w) in line[x..].iter().zip(bell) {
                    for c in 0..4 {
                        out[c] += p[c] * w;
                    }
                }
            }
        });
    });
    out
}

fn down(from: &[[f32; 4]], width: usize, bell: &[f32], pool: &Pool) -> Vec<[f32; 4]> {
    let reach = bell.len() as i64 / 2;
    let last = (from.len() / width) as i64 - 1;
    let mut out = vec![[0.0f32; 4]; from.len()];
    pool.parts(&mut out, width, |y, out| {
        wide(|| {
            for (i, w) in bell.iter().enumerate() {
                let line = (y as i64 + i as i64 - reach).clamp(0, last) as usize;
                let row = &from[line * width..][..width];
                for (o, p) in out.as_flattened_mut().iter_mut().zip(row.as_flattened()) {
                    *o += p * w;
                }
            }
        });
    });
    out
}

impl Shine {
    /// One row at the size of the picture, a list for each colour.
    pub fn row(&self, y: usize, out: &mut [Vec<f32>; 3]) {
        let place = |i: usize, count: usize| {
            let at = ((i as f32 + 0.5) / self.by as f32 - 0.5).clamp(0.0, (count - 1) as f32);
            let first = (at as usize).min(count.max(2) - 2);
            (first, (first + 1).min(count - 1), at - first as f32)
        };
        let (top, bottom, fy) = place(y, self.height);
        let (top, bottom) = (
            &self.data[top * self.width..],
            &self.data[bottom * self.width..],
        );
        let length = out[0].len();
        for x in 0..length {
            let (l, r, fx) = place(x, self.width);
            for (c, out) in out.iter_mut().enumerate() {
                let above = top[l][c] + (top[r][c] - top[l][c]) * fx;
                let below = bottom[l][c] + (bottom[r][c] - bottom[l][c]) * fx;
                out[x] = above + (below - above) * fy;
            }
        }
    }
}
