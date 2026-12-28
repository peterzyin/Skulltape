//! The motion of the world as if nothing stood in front of it.
use super::{
    camera::Camera,
    field::{between, Field, BLOCK},
    patches::{Grid, Vector},
};
use crate::pool::Pool;

/// Squares that hardly move while the view turns belong to the weapon or the HUD. They are filled in from
/// those around them.
pub struct World {
    fields: Option<[Field; 2]>,
}

impl World {
    pub fn new(camera: &Camera, grid: &Grid, width: usize, height: usize, pool: &Pool) -> Self {
        if camera.is_still(height) {
            return Self { fields: None };
        }
        let (columns, rows) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
        let turn = camera.over(width, height);
        let middle = |i: usize| (i * BLOCK + BLOCK / 2) as f32;
        // The sum of the vectors that belong to the world, and how many there are.
        let mut sums = vec![[0.0f32; 3]; columns * rows];
        pool.parts(&mut sums, columns, |row, sums| {
            for (column, sum) in sums.iter_mut().enumerate() {
                let camera = turn.motion(middle(column), middle(row));
                let length = camera[0].hypot(camera[1]);
                // Near things move faster or slower than the turn alone when the player walks.
                let play = 0.15 * length + 0.028 * height as f32;
                for r in row.saturating_sub(1)..=row.min(grid.rows - 1) {
                    for c in column.saturating_sub(1)..=column.min(grid.columns - 1) {
                        let v = grid.at(c, r);
                        let along = (v[0] * camera[0] + v[1] * camera[1]) / length;
                        let off = (v[0] - camera[0]).hypot(v[1] - camera[1]);
                        if along > 0.4 * length && off < play {
                            *sum = [sum[0] + v[0], sum[1] + v[1], sum[2] + 1.0];
                        }
                    }
                }
            }
        });
        let part = |n: usize| sums.iter().map(|s| s[n]).collect();
        let mut parts = [0, 1, 2].map(|n| Field::new(part(n), columns, rows));
        let mut out = [vec![0.0; columns * rows], vec![0.0; columns * rows]];
        let mut open = vec![1.0f32; columns * rows];
        for by in [1, 2, 4, 8] {
            for n in 0..open.len() {
                let count = parts[2].values[n];
                if count > 0.0 {
                    let sure = (count / 2.0).min(1.0) * open[n];
                    out[0][n] += parts[0].values[n] / count * sure;
                    out[1][n] += parts[1].values[n] / count * sure;
                    open[n] -= sure;
                }
            }
            parts = parts.map(|p| p.softened(by));
        }
        for n in 0..open.len() {
            let camera = turn.motion(middle(n % columns), middle(n / columns));
            out[0][n] += camera[0] * open[n];
            out[1][n] += camera[1] * open[n];
        }
        Self {
            fields: Some(out.map(|o| Field::new(o, columns, rows))),
        }
    }

    /// Across and down at the corners of a block.
    pub fn corners(&self, column: usize, row: usize) -> [[f32; 4]; 2] {
        match &self.fields {
            Some([x, y]) => [x.corners(column, row), y.corners(column, row)],
            None => [[0.0; 4]; 2],
        }
    }

    /// Read smoothly between the blocks.
    #[inline(always)]
    pub fn near(&self, x: f32, y: f32) -> Vector {
        let Some([across, down]) = &self.fields else {
            return [0.0; 2];
        };
        let place = |p: f32| p / BLOCK as f32 - 0.5;
        between(place(x), place(y), across.columns, across.rows, |c, r| {
            let i = r * across.columns + c;
            [across.values[i], down.values[i]]
        })
    }

    /// In the middle of a block.
    pub fn at(&self, column: usize, row: usize) -> Vector {
        match &self.fields {
            Some([x, y]) => [x, y].map(|f| f.values[row * f.columns + column]),
            None => [0.0; 2],
        }
    }
}
