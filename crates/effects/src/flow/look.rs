//! The first look at each block of 8 x 8 pixels: does it move with the world, or on its own in front of it?
use super::{field::BLOCK, luma::Luma, motion::Inputs, patches::Vector};

/// A block with a pixel more on each side, for the mean around each pixel.
const WIDE: usize = BLOCK + 2;
/// Where nothing can be compared: neither a good fit nor a bad one.
const UNKNOWN: Around = [[16; WIDE]; WIDE];
/// In quarters of a level. Below it the difference is only noise.
const PERFECT: i16 = 16;
type Around = [[i16; WIDE]; WIDE];
pub type Inner<T> = [[T; BLOCK]; BLOCK];
/// Ways that the pixels of a block may move: standing still, the four squares over it, and with the world.
pub const WAYS: usize = 6;

/// Colours are told apart in 16 steps of brightness and 4 of tint.
pub const COLOURS: usize = 64;

#[inline(always)]
pub fn colour(a: &Luma, i: usize) -> usize {
    usize::from(a.full[i] >> 4) * 4 + usize::from(a.tint[i] >> 6)
}

/// Proof that pixels of each colour are in front, and that they are not. A stroke that runs along the motion
/// looks the same either way, and the strokes across, of the same colour, decide for it.
#[derive(Clone, Copy)]
pub struct Proof {
    pub stays: [i16; COLOURS],
    pub moves: [i16; COLOURS],
}

/// How badly the best of several ways fits each pixel, in quarters of a level, and which one it is.
#[derive(Clone, Copy)]
pub struct Fit {
    pub misfit: Inner<i16>,
    pub way: Inner<u8>,
}

/// What is known about a block after the first look.
#[derive(Clone, Copy)]
pub struct Seen {
    pub vectors: [Vector; WAYS],
    /// The four squares agree, so that the motion runs smoothly between them.
    pub even: bool,
    /// The ways that go with the world, and those that do not: standing still, or moving on its own.
    pub world: Fit,
    pub front: Fit,
    /// How badly standing still and going with the world fit each pixel alone, without those around it.
    pub alone: Inner<i16>,
    pub alone_with_world: Inner<i16>,
    /// Proof that pixels are in front, and that they are not.
    pub stays: f32,
    pub moves: f32,
    pub colours: Proof,
    /// How badly the best motion fits, and how much there is to see.
    pub misfit: f32,
    pub detail: f32,
}

impl Fit {
    const NONE: Self = Self {
        misfit: [[MOST; BLOCK]; BLOCK],
        way: [[0; BLOCK]; BLOCK],
    };

    #[inline(always)]
    fn offer(&mut self, misfit: &Inner<i16>, way: usize) {
        for y in 0..BLOCK {
            for x in 0..BLOCK {
                let better = misfit[y][x] < self.misfit[y][x];
                self.misfit[y][x] = self.misfit[y][x].min(misfit[y][x]);
                self.way[y][x] = if better { way as u8 } else { self.way[y][x] };
            }
        }
    }
}

/// More than any real misfit.
const MOST: i16 = 4096;

impl Seen {
    pub const NOTHING: Self = Self {
        vectors: [[0.0; 2]; WAYS],
        even: true,
        world: Fit::NONE,
        front: Fit::NONE,
        alone: [[0; BLOCK]; BLOCK],
        alone_with_world: [[0; BLOCK]; BLOCK],
        stays: 0.0,
        moves: 0.0,
        colours: Proof {
            stays: [0; COLOURS],
            moves: [0; COLOURS],
        },
        misfit: 0.0,
        detail: 0.0,
    };
}

/// Difference between `a` here and `b` moved by `v`, in quarters of a level. None outside the picture.
#[inline(always)]
fn compare(a: &Luma, b: &Luma, x: i32, y: i32, v: Vector) -> Option<Around> {
    let (width, height) = (a.width as i32, a.height as i32);
    let whole = [v[0].floor(), v[1].floor()];
    let part = [v[0] - whole[0], v[1] - whole[1]].map(|p| (p * 16.0) as i16);
    let (bx, by) = (x + whole[0] as i32, y + whole[1] as i32);
    let side = WIDE as i32;
    let mut out = [[0; WIDE]; WIDE];
    let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x + side < width && y + side < height;
    if inside(x, y) && inside(bx, by) {
        for (row, out) in out.iter_mut().enumerate() {
            let from = (y as usize + row) * a.width + x as usize;
            let to = (by as usize + row) * a.width + bx as usize;
            for (p, q) in [(&a.full, &b.full), (&a.tint, &b.tint)] {
                let ours: &[u8; WIDE] = p[from..][..WIDE].try_into().unwrap();
                let top: &[u8; WIDE + 1] = q[to..][..WIDE + 1].try_into().unwrap();
                let bottom: &[u8; WIDE + 1] = q[to + b.width..][..WIDE + 1].try_into().unwrap();
                for i in 0..WIDE {
                    let mix = |r: &[u8; WIDE + 1]| {
                        i16::from(r[i]) * (16 - part[0]) + i16::from(r[i + 1]) * part[0]
                    };
                    // Sixteenths first, then with room for the second mix.
                    let (t, b) = (mix(top) >> 2, mix(bottom) >> 2);
                    let theirs = ((t * (16 - part[1])) >> 4) + ((b * part[1]) >> 4);
                    out[i] += (theirs - i16::from(ours[i]) * 4).abs();
                }
            }
        }
        return Some(out);
    }
    let reach = side / 2;
    if bx < -reach || by < -reach || bx + reach >= width || by + reach >= height {
        return None;
    }
    let at = |p: &[u8], x: i32, y: i32| {
        i16::from(p[y.clamp(0, height - 1) as usize * a.width + x.clamp(0, width - 1) as usize])
    };
    for (row, out) in out.iter_mut().enumerate() {
        for (i, out) in out.iter_mut().enumerate() {
            let (dx, dy) = (i as i32, row as i32);
            for (p, q) in [(&a.full, &b.full), (&a.tint, &b.tint)] {
                // The nearest pixel is near enough at the edge.
                let theirs = at(q, bx + dx, by + dy);
                *out += (theirs - at(p, x + dx, y + dy)).abs() * 4;
            }
        }
    }
    Some(out)
}

/// The mean of the 3 x 3 pixels around each, the middle counting most.
#[inline(always)]
fn soften(d: &Around) -> Inner<i16> {
    let mut across = [[0i16; BLOCK]; WIDE];
    for (row, out) in across.iter_mut().enumerate() {
        for i in 0..BLOCK {
            out[i] = (d[row][i] + 2 * d[row][i + 1] + d[row][i + 2]) >> 2;
        }
    }
    let mut out = [[0; BLOCK]; BLOCK];
    for (row, out) in out.iter_mut().enumerate() {
        for i in 0..BLOCK {
            out[i] = (across[row][i] + 2 * across[row + 1][i] + across[row + 2][i]) >> 2;
        }
    }
    out
}

/// The motion of what gets here in the second frame. In a flick the sides move much faster than the middle, so
/// that it is not the motion of what was here in the first.
#[inline(always)]
fn arriving(i: &Inputs, v: Vector, world: bool, x: i32, y: i32) -> Vector {
    let place = |p: i32, v: f32| (p + (BLOCK / 2) as i32) as f32 - v;
    let (width, height) = (i.a.width as f32, i.a.height as f32);
    let mut out = v;
    // Each step comes about twice as near.
    for _ in 0..10 {
        let (px, py) = (place(x, out[0]), place(y, out[1]));
        if px < 0.0 || py < 0.0 || px >= width || py >= height {
            break;
        }
        let there = if world {
            i.world.near(px, py)
        } else {
            i.grid.near(px, py)
        };
        let far = (there[0] - out[0]).abs().max((there[1] - out[1]).abs());
        // Something else is there. The world runs on behind everything.
        if !world && far > 0.6 * v[0].abs().max(v[1].abs()) {
            break;
        }
        out = there;
        if far < 0.2 {
            break;
        }
    }
    out
}

#[inline(always)]
fn middle(d: &Around) -> Inner<i16> {
    std::array::from_fn(|y| std::array::from_fn(|x| d[y + 1][x + 1]))
}

/// How well each way of moving fits the pixels of one block.
#[inline(always)]
pub fn look(i: &Inputs, column: usize, row: usize) -> Seen {
    let grid = i.grid;
    let near = |i: usize, count: usize| [i.saturating_sub(1), i.min(count - 1)];
    let ([l, r], [t, b]) = (near(column, grid.columns), near(row, grid.rows));
    let squares = [(l, t), (r, t), (l, b), (r, b)].map(|(c, r)| grid.at(c, r));
    let with_world = i.world.at(column, row);
    let apart = |a: Vector, b: Vector| (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
    let size = squares[0][0].abs().max(squares[0][1].abs());
    let even = squares[1..]
        .iter()
        .all(|s| apart(*s, squares[0]) < 1.0 + 0.08 * size);
    let [v0, v1, v2, v3] = squares;
    let mut vectors = [[0.0; 2], v0, v1, v2, v3, with_world];
    if even {
        let mean = [0, 1].map(|n| (v0[n] + v1[n] + v2[n] + v3[n]) / 4.0);
        vectors[1..5].fill(mean);
    }
    let far = with_world[0].hypot(with_world[1]);
    // Near things move a little differently from the rest when the player walks.
    let of_world = |v: Vector| {
        let along = v[0] * with_world[0] + v[1] * with_world[1];
        apart(v, with_world) < 1.0 + 0.35 * far && along >= 0.5 * far * far
    };

    let (x, y) = ((column * BLOCK) as i32 - 1, (row * BLOCK) as i32 - 1);
    let same = compare(i.a, i.b, x, y, [0.0; 2]).unwrap_or(UNKNOWN);
    let alone = middle(&same);
    let mut alone_with_world = [[MOST; BLOCK]; BLOCK];
    let (mut world, mut front) = (Fit::NONE, Fit::NONE);
    if far < 1.0 {
        world.offer(&soften(&same), 0);
        alone_with_world = alone;
    } else {
        front.offer(&soften(&same), 0);
    }
    for way in 1..WAYS {
        let v = vectors[way];
        let new = |o: &Vector| apart(*o, v) >= 0.5;
        if v == [0.0; 2] || !vectors[1..way].iter().all(new) {
            continue;
        }
        // Forwards or backwards: one of them is hidden where something stands in front.
        let ahead = compare(i.a, i.b, x, y, v);
        let fits = |d: &Around| d.as_flattened().iter().fold(0, |m, d| m.max(*d)) < PERFECT;
        let behind = if ahead.as_ref().is_some_and(fits) {
            None
        } else {
            let from = arriving(i, v, way == WAYS - 1, x, y);
            compare(i.b, i.a, x, y, from.map(|v| -v))
        };
        let either = match (ahead, behind) {
            (Some(mut either), Some(behind)) => {
                let both = either.as_flattened_mut().iter_mut();
                for (e, b) in both.zip(behind.as_flattened()) {
                    *e = (*e).min(*b);
                }
                either
            }
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => UNKNOWN,
        };
        if of_world(v) {
            world.offer(&soften(&either), way);
            let lone = middle(&either);
            for (a, b) in alone_with_world
                .as_flattened_mut()
                .iter_mut()
                .zip(lone.as_flattened())
            {
                *a = (*a).min(*b);
            }
            // Nothing can fit better.
            if fits(&either) {
                break;
            }
        } else {
            front.offer(&soften(&either), way);
        }
    }

    let (mut stays, mut moves, mut misfit) = (0i32, 0i32, 0i32);
    let mut colours = Seen::NOTHING.colours;
    for n in 0..BLOCK * BLOCK {
        let (px, py) = (n % BLOCK, n / BLOCK);
        let (front, world) = (front.misfit[py][px], world.misfit[py][px]);
        // From 3 levels on it is more than noise.
        let proof = i32::from(world) - i32::from(front);
        let (stay, moved) = ((proof - 12).clamp(0, 32), (-proof - 12).clamp(0, 32));
        stays += stay;
        moves += moved;
        misfit += i32::from(world.min(front));
        let (x, y) = (column * BLOCK + px, row * BLOCK + py);
        if stay + moved > 0 && x < i.a.width && y < i.a.height {
            let c = colour(i.a, y * i.a.width + x);
            colours.stays[c] += stay as i16;
            // One that has not changed proves nothing: the ones beside it did.
            let changed = alone[py][px] > 8;
            colours.moves[c] += if changed { moved as i16 } else { 0 };
        }
    }
    let pixels = (BLOCK * BLOCK) as f32;
    Seen {
        vectors,
        even,
        world,
        front,
        alone,
        alone_with_world,
        stays: stays as f32 / 32.0,
        moves: moves as f32 / 32.0,
        colours,
        misfit: misfit as f32 / 4.0 / pixels,
        detail: detail(i.a, column, row),
    }
}

/// How much the pixels of a block differ from their mean.
#[inline(always)]
fn detail(a: &Luma, column: usize, row: usize) -> f32 {
    let (left, top) = (column * BLOCK, row * BLOCK);
    let (right, bottom) = ((left + BLOCK).min(a.width), (top + BLOCK).min(a.height));
    let rows = || (top..bottom).map(|y| &a.full[y * a.width + left..y * a.width + right]);
    let pixels = ((right - left) * (bottom - top)) as i32;
    let sum: i32 = rows().flatten().map(|p| i32::from(*p)).sum();
    let mean = sum / pixels;
    let off: i32 = rows().flatten().map(|p| (i32::from(*p) - mean).abs()).sum();
    off as f32 / pixels as f32
}
