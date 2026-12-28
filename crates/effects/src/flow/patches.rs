//! Finds how small squares of the picture move, from the smallest size of the picture to the largest.
use super::field::between;
use super::{
    camera::{Camera, Turn},
    luma::{Luma, Plane},
};
use crate::{pool::Pool, wide::wide};

/// Side of a square, and the distance from one to the next: each point is covered by four.
const SIDE: usize = 8;
const STEP: usize = 4;
const AREA: usize = SIDE * SIDE;
type Square = [f32; AREA];
pub type Vector = [f32; 2];

/// The motion of each square at one size of the picture.
pub struct Grid {
    pub columns: usize,
    pub rows: usize,
    pub vectors: Vec<Vector>,
    /// How much of the detail is still there after the first picture is taken from the moved second one.
    /// Above 0.6 or so they have nothing to do with each other.
    pub left_over: f32,
}

impl Grid {
    /// In pixels of the full size. At that size the squares lie 8 pixels apart.
    #[inline(always)]
    pub fn at(&self, column: usize, row: usize) -> Vector {
        self.vectors[row * self.columns + column].map(|v| v * 2.0)
    }

    /// Read smoothly between the squares, at a place in the full size. Square 0 is around 7.5.
    #[inline(always)]
    pub fn near(&self, x: f32, y: f32) -> Vector {
        let place = |p: f32| p / STEP as f32 / 2.0 - 1.0;
        between(place(x), place(y), self.columns, self.rows, |c, r| {
            self.at(c, r)
        })
    }
}

fn count(length: usize) -> usize {
    (length - SIDE).div_ceil(STEP) + 1
}

/// The first point of square `i`. The last one ends at the edge.
fn start(i: usize, length: usize) -> usize {
    (i * STEP).min(length - SIDE)
}

/// The square at a place between pixels.
#[inline(always)]
fn sample(p: &Plane, x: f32, y: f32) -> Square {
    let mut out = [0.0; AREA];
    let (fx, fy) = (x.floor(), y.floor());
    let inside = fx >= 0.0
        && fy >= 0.0
        && fx + (SIDE as f32) < p.width as f32
        && fy + (SIDE as f32) < p.height as f32;
    if !inside {
        for (i, o) in out.iter_mut().enumerate() {
            *o = p.at(x + (i % SIDE) as f32, y + (i / SIDE) as f32);
        }
        return out;
    }
    let (wx, wy) = (x - fx, y - fy);
    let w = [
        (1.0 - wx) * (1.0 - wy),
        wx * (1.0 - wy),
        (1.0 - wx) * wy,
        wx * wy,
    ];
    let at = fy as usize * p.width + fx as usize;
    for (row, out) in out.as_chunks_mut::<SIDE>().0.iter_mut().enumerate() {
        let a: &[f32; SIDE + 1] = p.data[at + row * p.width..][..SIDE + 1].try_into().unwrap();
        let b: &[f32; SIDE + 1] = p.data[at + (row + 1) * p.width..][..SIDE + 1]
            .try_into()
            .unwrap();
        for i in 0..SIDE {
            out[i] = a[i] * w[0] + a[i + 1] * w[1] + b[i] * w[2] + b[i + 1] * w[3];
        }
    }
    out
}

/// Adds up in eight lanes, which the compiler can do at once.
#[inline(always)]
fn sum(square: &Square, f: impl Fn(usize, f32) -> f32) -> f32 {
    let mut lanes = [0.0f32; SIDE];
    for row in 0..SIDE {
        for (i, lane) in lanes.iter_mut().enumerate() {
            *lane += f(row * SIDE + i, square[row * SIDE + i]);
        }
    }
    lanes.iter().sum()
}

/// A square of the first picture, ready to be compared with places in the second. Its brightness is measured
/// against its own mean, so that a flash does not look like motion.
struct Target {
    square: Square,
    dx: Square,
    dy: Square,
    /// Inverse of the matrix that turns a difference into a step.
    inverse: [f32; 3],
}

impl Target {
    #[inline(always)]
    fn new(p: &Plane, x: usize, y: usize) -> Self {
        let (fx, fy) = (x as f32, y as f32);
        let mut square = sample(p, fx, fy);
        let [left, right, above, below] = [
            sample(p, fx - 1.0, fy),
            sample(p, fx + 1.0, fy),
            sample(p, fx, fy - 1.0),
            sample(p, fx, fy + 1.0),
        ];
        let mut dx = [0.0; AREA];
        let mut dy = [0.0; AREA];
        for i in 0..AREA {
            dx[i] = (right[i] - left[i]) * 0.5;
            dy[i] = (below[i] - above[i]) * 0.5;
        }
        for s in [&mut square, &mut dx, &mut dy] {
            let mean = sum(s, |_, v| v) / AREA as f32;
            s.iter_mut().for_each(|v| *v -= mean);
        }
        // The damping keeps a square without texture where it was put.
        let damping = AREA as f32 * 1.5;
        let xx = sum(&dx, |_, v| v * v) + damping;
        let yy = sum(&dy, |_, v| v * v) + damping;
        let xy = sum(&dx, |i, v| v * dy[i]);
        let det = xx * yy - xy * xy;
        Self {
            square,
            dx,
            dy,
            inverse: [yy / det, -xy / det, xx / det],
        }
    }

    /// The second picture minus this square, both against their means.
    #[inline(always)]
    fn difference(&self, p: &Plane, x: f32, y: f32) -> Square {
        let mut other = sample(p, x, y);
        let mean = sum(&other, |_, v| v) / AREA as f32;
        for (o, s) in other.iter_mut().zip(&self.square) {
            *o -= mean + s;
        }
        other
    }

    #[inline(always)]
    fn misfit(&self, p: &Plane, x: f32, y: f32) -> f32 {
        sum(&self.difference(p, x, y), |_, v| v.abs())
    }

    /// Follows the slope of the brightness to the best place near `v`.
    #[inline(always)]
    fn refine(&self, p: &Plane, at: Vector, mut v: Vector) -> (f32, Vector) {
        let from = v;
        let mut best = (f32::INFINITY, v);
        for _ in 0..10 {
            let d = self.difference(p, at[0] + v[0], at[1] + v[1]);
            let fit = sum(&d, |_, v| v.abs());
            if fit >= best.0 {
                break;
            }
            best = (fit, v);
            let (bx, by) = (
                sum(&d, |i, v| v * self.dx[i]),
                sum(&d, |i, v| v * self.dy[i]),
            );
            let [a, b, c] = self.inverse;
            let step = [a * bx + b * by, b * bx + c * by];
            v = [v[0] - step[0], v[1] - step[1]];
            let far = (v[0] - from[0]).abs().max((v[1] - from[1]).abs());
            if step[0].abs().max(step[1].abs()) < 0.02 || far > SIDE as f32 * 0.75 {
                break;
            }
        }
        best
    }
}

/// How much worse a vector must fit to be passed over for one that is `far` away from what the smaller
/// picture says. Without it, squares with little texture wander off.
fn doubt(a: Vector, b: Vector) -> f32 {
    let far = (a[0] - b[0]).hypot(a[1] - b[1]);
    (0.15 * far).min(0.9) * AREA as f32
}

pub fn search(a: &Luma, b: &Luma, camera: &Camera, pool: &Pool) -> Grid {
    let mut known: Option<Grid> = None;
    for level in (0..a.levels.len()).rev() {
        let turn = camera.over(a.levels[level].width, a.levels[level].height);
        let grid = one_size(
            &a.levels[level],
            &b.levels[level],
            known.as_ref(),
            &turn,
            pool,
        );
        known = Some(grid);
    }
    known.expect("there is always a level")
}

/// Rows of squares that one thread does in a row. Neighbours above are only asked within them, so that the
/// result does not depend on which thread is faster.
const BAND: usize = 6;

fn one_size(a: &Plane, b: &Plane, coarse: Option<&Grid>, turn: &Turn, pool: &Pool) -> Grid {
    let (columns, rows) = (count(a.width), count(a.height));
    let mut found = vec![(0.0f32, [0.0f32; 2], 0.0f32); columns * rows];
    pool.parts(&mut found, columns * BAND, |band, found| {
        wide(|| {
            for i in 0..found.len() {
                let (column, row) = (i % columns, band * BAND + i / columns);
                let (x, y) = (start(column, a.width), start(row, a.height));
                let at = [x as f32, y as f32];
                let target = Target::new(a, x, y);

                let middle = SIDE as f32 / 2.0 - 0.5;
                let camera = turn.motion(at[0] + middle, at[1] + middle);
                // Nothing to compare with where the view turned away, except for what stands still.
                let to = [at[0] + camera[0] + middle, at[1] + camera[1] + middle];
                let gone = to[0] < 0.0
                    || to[1] < 0.0
                    || to[0] >= b.width as f32
                    || to[1] >= b.height as f32;
                if gone {
                    let still = target.misfit(b, at[0], at[1]);
                    let stands = still < AREA as f32 * 2.0;
                    found[i] = (0.0, if stands { [0.0; 2] } else { camera }, 0.0);
                    continue;
                }
                let above = coarse.map_or([camera; 4], |c| {
                    let (l, t) = ((column.max(1) - 1) / 2, (row.max(1) - 1) / 2);
                    let (r, b) = (l + 1, t + 1);
                    [(l, t), (r, t), (l, b), (r, b)].map(|(x, y)| {
                        let v = c.vectors[y.min(c.rows - 1) * c.columns + x.min(c.columns - 1)];
                        [v[0] * 2.0, v[1] * 2.0]
                    })
                });
                let nearest = above[(column.max(1) - 1) % 2 + (row.max(1) - 1) % 2 * 2];
                let left = if column > 0 { found[i - 1].1 } else { nearest };
                let up = if i >= columns {
                    found[i - columns].1
                } else {
                    nearest
                };

                let mut best = (f32::INFINITY, nearest);
                let mut tried = [[f32::NAN; 2]; 8];
                let all = [
                    nearest,
                    camera,
                    [0.0; 2],
                    left,
                    up,
                    above[0],
                    above[3],
                    if nearest == above[1] {
                        above[2]
                    } else {
                        above[1]
                    },
                ];
                for (n, v) in all.into_iter().enumerate() {
                    if tried[..n]
                        .iter()
                        .any(|t| (t[0] - v[0]).abs().max((t[1] - v[1]).abs()) < 0.1)
                    {
                        continue;
                    }
                    tried[n] = v;
                    let fit = target.misfit(b, at[0] + v[0], at[1] + v[1]) + doubt(v, nearest);
                    if fit < best.0 {
                        best = (fit, v);
                    }
                }
                let (fit, v) = target.refine(b, at, best.1);
                found[i] = (fit, v, sum(&target.square, |_, v| v.abs()));
            }
        })
    });
    // Squares without detail fit anywhere and say nothing.
    let sums = found
        .iter()
        .fold((0.0, 1000.0), |sums, f| (sums.0 + f.0, sums.1 + f.2));
    // A square that disagrees with all around it is usually wrong, unless it fits much better.
    let mut vectors = vec![[0.0; 2]; columns * rows];
    pool.parts(&mut vectors, columns * BAND, |band, out| {
        wide(|| {
            for (i, out) in out.iter_mut().enumerate() {
                let (column, row) = (i % columns, band * BAND + i / columns);
                let (fit, v, _) = found[row * columns + column];
                *out = v;
                let mut near = [[0.0f32; 9]; 2];
                for n in 0..9 {
                    let c = (column + n % 3).saturating_sub(1).min(columns - 1);
                    let r = (row + n / 3).saturating_sub(1).min(rows - 1);
                    let v = found[r * columns + c].1;
                    near[0][n] = v[0];
                    near[1][n] = v[1];
                }
                let usual = near.map(|mut n| *n.select_nth_unstable_by(4, f32::total_cmp).1);
                let far = (v[0] - usual[0]).hypot(v[1] - usual[1]);
                if far > 0.5 + 0.1 * usual[0].hypot(usual[1]) {
                    let (x, y) = (start(column, a.width), start(row, a.height));
                    let other =
                        Target::new(a, x, y).misfit(b, x as f32 + usual[0], y as f32 + usual[1]);
                    if other < fit * 1.2 + AREA as f32 * 0.7 {
                        *out = usual;
                    }
                }
            }
        })
    });
    Grid {
        columns,
        rows,
        vectors,
        left_over: sums.0 / sums.1,
    }
}
