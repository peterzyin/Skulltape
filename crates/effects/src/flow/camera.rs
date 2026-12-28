//! The motion of the whole picture. In a shooter most of it comes from turning the view, and a flick can move
//! the picture by hundreds of pixels in one frame, far more than a search around each point can follow.
use super::luma::{Luma, Plane};
use crate::{pool::Pool, wide::wide};
use std::sync::Mutex;

/// Focal length of CS2's view as a share of the picture's height: 90 degrees wide in a 4:3 picture.
const FOCAL: f32 = 2.0 / 3.0;

/// How the picture moves from one frame to the next when the view turns. `dx` and `dy` are the motion in the
/// middle, as shares of the picture's height. Turning moves the sides faster than the middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub dx: f32,
    pub dy: f32,
    lens: Lens,
}

/// Focal lengths across and down as shares of the height. A stretched 4:3 picture has a longer one across.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lens {
    fx: f32,
    fy: f32,
}

impl Camera {
    pub const STILL: Camera = Camera {
        dx: 0.0,
        dy: 0.0,
        lens: Lens { fx: 1e6, fy: 1e6 },
    };

    /// For a picture of this size, ready to be asked about many points.
    #[inline(always)]
    pub fn over(&self, width: usize, height: usize) -> Turn {
        let h = height as f32;
        let (fx, fy) = (self.lens.fx * h, self.lens.fy * h);
        // Yaw then pitch, as rows of a rotation for points on the plane z = 1.
        let (ty, tp) = (self.dx * h / fx, self.dy * h / fy);
        let (cy, cp) = (1.0 / ty.hypot(1.0), 1.0 / tp.hypot(1.0));
        let (sy, sp) = (ty * cy, tp * cp);
        Turn {
            middle: [(width as f32 - 1.0) / 2.0, (h - 1.0) / 2.0],
            fx,
            fy,
            x: [cy, 0.0, sy],
            y: [-sp * sy, cp, sp * cy],
            z: [-cp * sy, -sp, cp * cy],
        }
    }

    pub fn is_still(&self, height: usize) -> bool {
        self.dx.hypot(self.dy) * (height as f32) < 0.7
    }
}

pub struct Turn {
    middle: [f32; 2],
    fx: f32,
    fy: f32,
    x: [f32; 3],
    y: [f32; 3],
    z: [f32; 3],
}

impl Turn {
    /// How far the point moves until the next frame.
    #[inline(always)]
    pub fn motion(&self, x: f32, y: f32) -> [f32; 2] {
        let (px, py) = (x - self.middle[0], y - self.middle[1]);
        let (u, v) = (px / self.fx, py / self.fy);
        let along = |r: &[f32; 3]| r[0] * u + r[1] * v + r[2];
        // Points that turn behind the view are kept far outside the picture.
        let z = 1.0 / along(&self.z).max(0.05);
        [
            along(&self.x) * z * self.fx - px,
            along(&self.y) * z * self.fy - py,
        ]
    }
}

/// A difference larger than this counts as wrong, no matter how large. It keeps the weapon, the HUD and
/// whatever else does not turn with the view from having a say.
const WRONG: f32 = 24.0;

/// Mean difference between `a` and `b` moved back, looking at every `step`th point.
#[inline(always)]
fn misfit(a: &Plane, b: &Plane, camera: &Camera, step: usize) -> f32 {
    let turn = camera.over(a.width, a.height);
    let (mut sum, mut inside, mut all) = (0.0, 0u32, 0u32);
    let (w, h) = ((b.width - 1) as f32, (b.height - 1) as f32);
    for y in (step / 2..a.height).step_by(step) {
        for x in (step / 2..a.width).step_by(step) {
            let [dx, dy] = turn.motion(x as f32, y as f32);
            let (tx, ty) = (x as f32 + dx, y as f32 + dy);
            all += 1;
            if tx >= 0.0 && ty >= 0.0 && tx <= w && ty <= h {
                inside += 1;
                sum += (a.data[y * a.width + x] - b.at(tx, ty)).abs().min(WRONG);
            }
        }
    }
    // A small overlap can fit by chance.
    if inside * 5 < all {
        return f32::INFINITY;
    }
    let outside = 1.0 - inside as f32 / all as f32;
    sum / inside as f32 * (1.0 + 0.3 * outside)
}

/// The turn that explains most of the change from `a` to `b`.
pub fn find(a: &Luma, b: &Luma, pool: &Pool) -> Camera {
    let coarse = a.levels.len() - 1;
    let (small, next) = (&a.levels[coarse], &b.levels[coarse]);
    let aspect = small.width as f32 / small.height as f32;
    let native = Lens {
        fx: FOCAL,
        fy: FOCAL,
    };
    let lenses = [
        native,
        // 4:3 stretched to the shape of the picture.
        Lens {
            fx: FOCAL * aspect * 3.0 / 4.0,
            fy: FOCAL,
        },
        // Looking through a scope, where all of it moves nearly alike.
        Lens { fx: 4.0, fy: 4.0 },
    ];

    // Every whole step at the smallest size, up to half the width.
    let h = small.height as f32;
    let (far_x, far_y) = (small.width as i32 / 2, small.height as i32 / 3);
    let found = Mutex::new(Vec::new());
    pool.run((2 * far_y + 1) as usize, &|row| {
        let dy = (row as i32 - far_y) as f32 / h;
        let mut best: Vec<(f32, Camera)> = Vec::new();
        for lens in [lenses[0], lenses[2]] {
            for dx in -far_x..=far_x {
                let dx = dx as f32 / h;
                let camera = Camera { dx, dy, lens };
                // Of two that fit alike, the smaller motion is more likely.
                let far = 1.0 + 0.05 * dx.hypot(dy);
                best.push((wide(|| misfit(small, next, &camera, 2)) * far, camera));
            }
        }
        best.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.lock().unwrap().extend(best.into_iter().take(4));
    });
    let mut found = found.into_inner().unwrap();
    // Threads finish in any order, so ties need an order of their own to give the same result every time.
    found.sort_by(|(a, p), (b, q)| {
        a.total_cmp(b)
            .then(p.dy.total_cmp(&q.dy))
            .then(p.dx.total_cmp(&q.dx))
    });
    // The best ones are often the same motion a step apart.
    let mut starts = vec![Camera {
        lens: native,
        ..Camera::STILL
    }];
    for (_, camera) in &found {
        let apart = |o: &Camera| (o.dx - camera.dx).hypot(o.dy - camera.dy) * h > 1.5;
        if starts.len() < 13 && starts[1..].iter().all(apart) {
            starts.extend(lenses.map(|lens| Camera { lens, ..*camera }));
        }
    }
    // Then in smaller steps, down to an eighth of the picture's size, with fewer and fewer left.
    let mut fits: Vec<(f32, Camera)> = starts.into_iter().map(|c| (0.0, c)).collect();
    for level in (2.min(coarse)..=coarse).rev() {
        let (a, b) = (&a.levels[level], &b.levels[level]);
        let step = 2 << (coarse - level).min(1);
        pool.parts(&mut fits, 1, |_, fit| {
            wide(|| fit[0].0 = improve(a, b, &mut fit[0].1, step));
        });
        fits.sort_by(|a, b| a.0.total_cmp(&b.0));
        fits.truncate(3);
    }
    match fits[0] {
        (fit, camera) if fit.is_finite() => camera,
        _ => Camera::STILL,
    }
}

/// Steps to a better neighbour until there is none, first by a pixel and then by less.
#[inline(always)]
fn improve(a: &Plane, b: &Plane, camera: &mut Camera, step: usize) -> f32 {
    let mut fit = misfit(a, b, camera, step);
    let mut by = 1.0 / a.height as f32;
    for _ in 0..3 {
        for _ in 0..4 {
            let around = [(-by, 0.0), (by, 0.0), (0.0, -by), (0.0, by)].map(|(x, y)| Camera {
                dx: camera.dx + x,
                dy: camera.dy + y,
                ..*camera
            });
            let mut better = false;
            for next in around {
                let f = misfit(a, b, &next, step);
                if f < fit {
                    (fit, *camera, better) = (f, next, true);
                }
            }
            if !better {
                break;
            }
        }
        by *= 0.4;
    }
    fit
}
