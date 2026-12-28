//! Values for blocks of the picture, read as a smooth surface.

/// Side of a block. It is also the distance between the squares of the search.
pub const BLOCK: usize = 8;

pub struct Field {
    pub values: Vec<f32>,
    pub columns: usize,
    pub rows: usize,
}

impl Field {
    pub fn new(values: Vec<f32>, columns: usize, rows: usize) -> Self {
        Self {
            values,
            columns,
            rows,
        }
    }

    /// Values at the four corners of a block, each the mean of the blocks that meet there.
    pub fn corners(&self, column: usize, row: usize) -> [f32; 4] {
        let v = |c: usize, r: usize| {
            self.values[r.min(self.rows - 1) * self.columns + c.min(self.columns - 1)]
        };
        let (left, top) = (column.saturating_sub(1), row.saturating_sub(1));
        let corner =
            |c: usize, r: usize| 0.25 * (v(c, r) + v(c + 1, r) + v(c, r + 1) + v(c + 1, r + 1));
        [
            corner(left, top),
            corner(column, top),
            corner(left, row),
            corner(column, row),
        ]
    }

    /// Each block as the mean of those up to `by` away.
    pub fn softened(&self, by: usize) -> Self {
        let across = |values: &[f32]| -> Vec<f32> {
            let row = |row: &[f32]| -> Vec<f32> {
                (0..row.len())
                    .map(|c| {
                        let near = &row[c.saturating_sub(by)..(c + by + 1).min(row.len())];
                        near.iter().sum::<f32>() / near.len() as f32
                    })
                    .collect()
            };
            values.chunks_exact(self.columns).flat_map(row).collect()
        };
        let values = across(&self.values);
        let mut out = vec![0.0; values.len()];
        for (r, out) in out.chunks_exact_mut(self.columns).enumerate() {
            let near = r.saturating_sub(by)..(r + by + 1).min(self.rows);
            let share = 1.0 / near.len() as f32;
            for r in near {
                let from = &values[r * self.columns..][..self.columns];
                out.iter_mut().zip(from).for_each(|(o, v)| *o += v * share);
            }
        }
        Self::new(out, self.columns, self.rows)
    }
}

/// The values inside a block from those at its corners.
#[inline(always)]
pub fn inside([a, b, c, d]: [f32; 4]) -> [[f32; BLOCK]; BLOCK] {
    let at = |p: usize| (p as f32 + 0.5) / BLOCK as f32;
    let mut out = [[0.0; BLOCK]; BLOCK];
    for (y, row) in out.iter_mut().enumerate() {
        let (left, right) = (a + (c - a) * at(y), b + (d - b) * at(y));
        for (x, out) in row.iter_mut().enumerate() {
            *out = left + (right - left) * at(x);
        }
    }
    out
}

/// A vector between the four around it in a table of `columns` x `rows`.
#[inline(always)]
pub fn between(
    x: f32,
    y: f32,
    columns: usize,
    rows: usize,
    at: impl Fn(usize, usize) -> [f32; 2],
) -> [f32; 2] {
    let (x, y) = (
        x.clamp(0.0, (columns - 1) as f32),
        y.clamp(0.0, (rows - 1) as f32),
    );
    let (c, r) = (x as usize, y as usize);
    let (fx, fy) = (x - c as f32, y - r as f32);
    let (right, below) = ((c + 1).min(columns - 1), (r + 1).min(rows - 1));
    let [a, b, d, e] = [at(c, r), at(right, r), at(c, below), at(right, below)];
    [0, 1].map(|i| {
        let (top, bottom) = (a[i] + (b[i] - a[i]) * fx, d[i] + (e[i] - d[i]) * fx);
        top + (bottom - top) * fy
    })
}
