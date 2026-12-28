//! From the motion of squares to the motion of each pixel, which is what keeps the crosshair and the HUD
//! sharp while the world behind them moves.
use super::{
    field::{inside, Field, BLOCK},
    look::{colour, look, Proof, Seen, COLOURS, WAYS},
    luma::Luma,
    patches::Grid,
    world::World,
};
use crate::{moments::smooth, pool::Pool, wide::wide};

/// Motion is kept in sixteenths of a pixel.
pub const FINE: f32 = 16.0;

/// How each pixel moves from one frame to the next.
pub struct Motion {
    pub vectors: Vec<[i16; 2]>,
    /// 255 where a pixel belongs to the world, 0 where it is in front of it, like the HUD and the weapon. In
    /// between along their edges.
    pub world: Vec<u8>,
    /// The motion of the world, also behind what is in front.
    pub behind: World,
    /// The frames show different scenes.
    pub cut: bool,
}

/// What one pair of frames leaves for the next.
#[derive(Default)]
pub struct Memory {
    /// How sure it is that each pixel belongs to the HUD: it stays the same while the world moves behind it.
    hud: Vec<u8>,
    /// How much of each block was in front, as far as it could be told. The weapon is hard to follow in a fast
    /// turn, but it stays about where it was.
    front: Vec<f32>,
    /// Used again, because so much new memory for each frame takes longer than the work in it.
    blocks: Vec<Seen>,
    guesses: Vec<Guess>,
    evidence: Vec<i16>,
}

/// What is known about a pixel before asking those around it.
#[derive(Clone, Copy, Default)]
struct Guess {
    /// Its motion if it goes with the world, and if it does not.
    world: [i16; 2],
    front: [i16; 2],
    /// Above 0 it is in front. In eighths of a level.
    evidence: i8,
    hud: u8,
    /// How sure it is that it belongs to the HUD, no matter what is around it.
    held: u8,
}

pub struct Inputs<'a> {
    pub a: &'a Luma,
    pub b: &'a Luma,
    pub grid: &'a Grid,
    pub world: &'a World,
}

pub fn per_pixel(
    a: &Luma,
    b: &Luma,
    grid: &Grid,
    world: World,
    memory: &mut Memory,
    pool: &Pool,
) -> Motion {
    let i = &Inputs {
        a,
        b,
        grid,
        world: &world,
    };
    let (width, height) = (a.width, a.height);
    let (columns, rows) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
    memory.hud.resize(width * height, 0);
    if grid.left_over > 0.6 {
        return Motion {
            vectors: vec![[0; 2]; width * height],
            world: vec![255; width * height],
            behind: world,
            cut: true,
        };
    }
    let Memory {
        hud,
        front,
        blocks,
        guesses,
        evidence,
    } = memory;
    blocks.resize(columns * rows, Seen::NOTHING);
    front.resize(columns * rows, 0.0);
    pool.parts(blocks, columns, |row, blocks| {
        wide(|| {
            for (column, block) in blocks.iter_mut().enumerate() {
                *block = look(i, column, row);
            }
        })
    });
    let field = |f: fn(&Seen) -> f32| Field::new(blocks.iter().map(f).collect(), columns, rows);
    let (misfit, detail) = (
        field(|b| b.misfit).softened(1),
        field(|b| b.detail).softened(1),
    );
    let trust: Vec<f32> = misfit
        .values
        .iter()
        .zip(&detail.values)
        .map(|(m, d)| 1.0 - smooth(f64::from((m / (d * 1.3 + 8.0) - 0.4) / 0.3)) as f32)
        .collect();
    let trust = Field::new(trust, columns, rows).softened(1);
    let still = stillness(field(|b| b.stays), field(|b| b.moves));

    let mut before = surrounded(blocks, &trust);
    before
        .values
        .iter_mut()
        .zip(front.iter())
        .for_each(|(b, f)| *b = b.max(*f));
    let before = before.softened(1);
    guesses.resize(width * height, Default::default());
    pool.parts(guesses, width * BLOCK, |row, out| {
        wide(|| {
            for column in 0..columns {
                let block = &blocks[row * columns + column];
                let leaning = leaning(blocks, (columns, rows), column, row);
                let known = still.corners(column, row);
                let trust = trust.corners(column, row);
                let before = before.corners(column, row);
                guess(
                    i,
                    block,
                    (column, row),
                    (known, &leaning),
                    (trust, before),
                    hud,
                    out,
                );
            }
        })
    });
    let mut world_map = vec![0; width * height];
    decide(guesses, evidence, width, &mut world_map, pool);
    for (n, front) in front.iter_mut().enumerate() {
        let (column, row) = (n % columns, n / columns);
        let v = world.at(column, row);
        // Behind a world that stands still nothing can be told apart.
        if v[0].hypot(v[1]) < 3.0 {
            continue;
        }
        let (x, y) = (column * BLOCK, row * BLOCK);
        let (right, bottom) = ((x + BLOCK).min(width), (y + BLOCK).min(height));
        let sum: u32 = (y..bottom)
            .flat_map(|y| &world_map[y * width + x..y * width + right])
            .map(|w| 255 - u32::from(*w))
            .sum();
        let now = sum as f32 / 255.0 / ((right - x) * (bottom - y)) as f32;
        *front += (now - *front) * trust.values[n] * 0.7;
    }
    let mut vectors = vec![[0; 2]; width * height];
    pool.parts(&mut vectors, 1 << 15, |n, to| {
        let from = guesses[n << 15..].iter().zip(&world_map[n << 15..]);
        for (v, (g, w)) in to.iter_mut().zip(from) {
            *v = if *w > 127 { g.world } else { g.front };
        }
    });
    pool.parts(hud, 1 << 15, |n, to| {
        let from = &guesses[n << 15..];
        to.iter_mut().zip(from).for_each(|(m, g)| *m = g.hud)
    });
    Motion {
        vectors,
        world: world_map,
        behind: world,
        cut: false,
    }
}

/// How sure it is that the pixels of a block stand still, from proof in and around it.
fn stillness(mut stays: Field, mut moves: Field) -> Field {
    let mut out = vec![0.0; stays.values.len()];
    let mut open = vec![1.0f32; out.len()];
    // Blocks without proof of their own ask further and further away.
    for by in [1, 2, 4, 4] {
        for i in 0..out.len() {
            let (s, m) = (stays.values[i], moves.values[i]);
            let sure = ((s + m) / 4.0).min(1.0) * open[i];
            out[i] += sure * s / (s + m + 0.01);
            open[i] -= sure;
        }
        (stays, moves) = (stays.softened(by), moves.softened(by));
    }
    Field::new(out, stays.columns, stays.rows)
}

/// For each colour, from the proof in the blocks around: above 0 it stands still, below it moves.
#[inline(always)]
fn leaning(
    blocks: &[Seen],
    (columns, rows): (usize, usize),
    column: usize,
    row: usize,
) -> [f32; COLOURS] {
    let mut sum = Proof {
        stays: [0; COLOURS],
        moves: [0; COLOURS],
    };
    let mut any = false;
    for r in row.saturating_sub(1)..(row + 2).min(rows) {
        for c in column.saturating_sub(1)..(column + 2).min(columns) {
            let b = &blocks[r * columns + c];
            any |= b.stays > 0.0;
            for i in 0..COLOURS {
                sum.stays[i] += b.colours.stays[i];
                sum.moves[i] += b.colours.moves[i];
            }
        }
    }
    let mut out = [0.0; COLOURS];
    if any {
        for i in 0..COLOURS {
            let (s, m) = (f32::from(sum.stays[i]), f32::from(sum.moves[i]));
            // A few pixels of proof are enough.
            out[i] = (s - m) / (s + m).max(128.0);
        }
    }
    out
}

/// How much each block has something in front on all four sides, not far away. Inside the radar or a plain part
/// of the weapon nothing else tells what a block belongs to.
fn surrounded(blocks: &[Seen], trust: &Field) -> Field {
    let (columns, rows) = (trust.columns, trust.rows);
    let step = |last: f32, i: usize| {
        let (b, trust) = (&blocks[i], trust.values[i]);
        if b.stays > 6.0 && b.stays > 3.0 * b.moves {
            1.0
        } else if b.moves > 6.0 && b.moves > 3.0 * b.stays && trust > 0.5 {
            (last - 0.35).max(0.0)
        } else {
            (last - 0.06).max(0.0)
        }
    };
    let mut out = vec![1.0f32; blocks.len()];
    let mut line = |cells: &mut dyn Iterator<Item = usize>| {
        let mut seen = 0.0;
        for i in cells {
            seen = step(seen, i);
            out[i] = out[i].min(seen);
        }
    };
    for r in 0..rows {
        line(&mut (0..columns).map(|c| r * columns + c));
        line(&mut (0..columns).rev().map(|c| r * columns + c));
    }
    for c in 0..columns {
        line(&mut (0..rows).map(|r| r * columns + c));
        line(&mut (0..rows).rev().map(|r| r * columns + c));
    }
    Field::new(out, columns, rows)
}

/// What the pixels of one block say for themselves.
#[inline(always)]
fn guess(
    i: &Inputs,
    block: &Seen,
    (column, row): (usize, usize),
    (known, leaning): ([f32; 4], &[f32; COLOURS]),
    (trust, before): ([f32; 4], [f32; 4]),
    hud: &[u8],
    out: &mut [Guess],
) {
    let width = i.a.width;
    let near = |i: usize, count: usize| [i.saturating_sub(1), i.min(count - 1)];
    let ([l, r], [t, b]) = (near(column, i.grid.columns), near(row, i.grid.rows));
    let squares = [(l, t), (r, t), (l, b), (r, b)].map(|(c, r)| i.grid.at(c, r));
    let left = column * BLOCK;
    let columns = left..(left + BLOCK).min(width);
    let own = [0, 1].map(|n| inside(squares.map(|s| s[n])));
    let world = i.world.corners(column, row).map(inside);

    // Most blocks are plainly of the world.
    let plain = block.stays == 0.0
        && known.iter().chain(&before).all(|v| *v < 0.2)
        && trust.iter().all(|t| *t > 0.8)
        && block
            .alone_with_world
            .as_flattened()
            .iter()
            .all(|d| *d < 32)
        && (hud[row * BLOCK * width..].chunks(width).take(BLOCK))
            .all(|line| line[columns.clone()].iter().all(|h| *h == 0));
    if plain {
        for (y, out) in out.chunks_exact_mut(width).enumerate() {
            for (x, out) in out[columns.clone()].iter_mut().enumerate() {
                let v = match block.world.way[y][x] as usize {
                    0 => [0.0; 2],
                    n if n == WAYS - 1 => [world[0][y][x], world[1][y][x]],
                    _ if block.even => [own[0][y][x], own[1][y][x]],
                    n => block.vectors[n],
                };
                // In eighths of a level, as below.
                let evidence = (block.world.misfit[y][x] - block.front.misfit[y][x]) * 2 - 24;
                *out = Guess {
                    world: v.map(|v| (v * FINE + 0.5).floor() as i16),
                    evidence: evidence.clamp(-96, 96) as i8,
                    ..Guess::default()
                };
            }
        }
        return;
    }
    let [known, trust, before] = [known, trust, before].map(inside);
    for (y, out) in out.chunks_exact_mut(width).enumerate() {
        for (x, out) in out[columns.clone()].iter_mut().enumerate() {
            let place = (row * BLOCK + y) * width + left + x;
            let with_world = [world[0][y][x], world[1][y][x]];
            let trust = trust[y][x];
            let vector = |way: u8| match way as usize {
                0 => [0.0; 2],
                n if n == WAYS - 1 => with_world,
                _ if block.even => [own[0][y][x], own[1][y][x]],
                n => block.vectors[n],
            };
            // Where nothing fits, the motion of the world around is the best there is.
            let v = vector(block.world.way[y][x]);
            let v = [0, 1].map(|n| with_world[n] + (v[n] - with_world[n]) * trust);

            let levels = |d: i16| f32::from(d) / 4.0;
            let alone = levels(block.alone[y][x]);
            let leaning = leaning[colour(i.a, place)];
            // What the pixels of its colour do counts where it has not changed itself.
            let unchanged = if alone < 4.0 { 1.0 } else { 0.0 };
            let front = levels(block.front.misfit[y][x]);
            let share = (2.0 * leaning).clamp(0.0, 1.0) * unchanged;
            let front = front + (alone - front).min(0.0) * share;
            let mut evidence = levels(block.world.misfit[y][x]) - front;
            evidence += 3.0 * (2.0 * known[y][x] - 1.0) + 10.0 * leaning * unchanged;
            // Without a good fit, what was in front before still is, and all else goes with the world. A little
            // too soft looks better than torn.
            let before = 2.0 * before[y][x] - 1.0;
            evidence = evidence.clamp(-12.0, 12.0) * trust
                + before.max(0.0) * 3.0
                + before * 10.0 * (1.0 - trust);

            // Only a world that clearly moves can tell the HUD from a plain wall.
            let before = hud[place];
            let far = with_world[0] * with_world[0] + with_world[1] * with_world[1];
            let gone = levels(block.alone_with_world[y][x]);
            let beside = leaning > 0.45 && block.front.way[y][x] == 0 && evidence > 0.0;
            // Letters stay brighter or darker than what is around them, even where the world shines through.
            let edge = [i.a, i.b].map(|l| i32::from(l.edges[place]));
            let least = edge[0].abs().min(edge[1].abs());
            let lasts = least > 14 && (edge[0] > 0) == (edge[1] > 0);
            let same = lasts && (edge[0] - edge[1]).abs() * 2 < least;
            let hud = if far < 9.0 {
                before
            } else if same && (gone > 8.0 || leaning > 0.2) {
                before.saturating_add(100)
            } else if lasts {
                before.saturating_sub(5)
            } else if alone > gone + 3.0 || alone > 20.0 {
                before / 2
            } else if alone < 5.0 && (gone - alone > 5.0 || beside) {
                before.saturating_add(50)
            } else if gone < alone + 1.5 {
                // It goes with the world just as well.
                before - before / 8
            } else {
                before.saturating_sub(1)
            };
            // Compression changes even what stands still.
            let held = if alone < 14.0 || lasts { hud } else { 0 };
            let fine = |v: [f32; 2]| v.map(|v| (v * FINE + 0.5).floor() as i16);
            *out = Guess {
                world: fine(v),
                front: fine(vector(block.front.way[y][x]).map(|v| v * trust)),
                evidence: (evidence.clamp(-12.0, 12.0) * 8.0) as i8,
                hud,
                held: (held.saturating_sub(75)).saturating_mul(5),
            };
        }
    }
}

/// How far pixels ask around them, and how much each distance counts.
const REACH: usize = 4;
const BELL: [i16; 2 * REACH + 1] = [1, 2, 3, 4, 5, 4, 3, 2, 1];

/// What belongs to the world. A pixel goes with those around it unless it is sure to be of the HUD, so that no
/// single ones stand out and edges are smooth.
fn decide(guesses: &[Guess], across: &mut Vec<i16>, width: usize, out: &mut [u8], pool: &Pool) {
    const ROWS: usize = 8;
    let last = guesses.len() / width - 1;
    across.resize(guesses.len(), 0);
    pool.parts(across, width * ROWS, |part, out| {
        let mut line = vec![0i16; width + 2 * REACH];
        for (y, out) in out.chunks_exact_mut(width).enumerate() {
            let row = &guesses[(part * ROWS + y) * width..][..width];
            for (l, g) in line[REACH..].iter_mut().zip(row) {
                *l = i16::from(g.evidence);
            }
            line[..REACH].fill(i16::from(row[0].evidence));
            line[REACH + width..].fill(i16::from(row[width - 1].evidence));
            wide(|| {
                for (x, out) in out.iter_mut().enumerate() {
                    let near: &[i16; BELL.len()] = line[x..][..BELL.len()].try_into().unwrap();
                    let mut sum = 0;
                    for i in 0..BELL.len() {
                        sum += near[i] * BELL[i];
                    }
                    *out = sum;
                }
            });
        }
    });
    let across = &across[..];
    pool.parts(out, width * ROWS, |part, out| {
        let mut sums = vec![0i32; width];
        let mut held = vec![0u8; width + 2];
        for (y, out) in out.chunks_exact_mut(width).enumerate() {
            let y = part * ROWS + y;
            let row = |by: i64| (y as i64 + by).clamp(0, last as i64) as usize * width;
            wide(|| {
                sums.fill(0);
                for (i, weight) in BELL.iter().enumerate() {
                    let from = &across[row(i as i64 - REACH as i64)..][..width];
                    for (s, v) in sums.iter_mut().zip(from) {
                        *s += i32::from(*v) * i32::from(*weight);
                    }
                }
                // Letters have smooth edges of their own, a pixel wide, which change with what is behind.
                held.fill(0);
                for (by, share) in [(-1, 7), (0, 8), (1, 7)] {
                    let from = &guesses[row(by)..][..width];
                    for (h, g) in held[1..].iter_mut().zip(from) {
                        *h = (*h).max((u16::from(g.held) * share / 8) as u8);
                    }
                }
                let own = &guesses[row(0)..][..width];
                for x in 0..width {
                    let beside = u16::from(held[x].max(held[x + 2])) * 7 / 8;
                    let held = i32::from(held[x + 1]).max(i32::from(beside));
                    // Both in eighths of a level.
                    let around = sums[x] / 625;
                    let evidence = (around * 12 + i32::from(own[x].evidence) * 4) / 10;
                    // From 2.5 levels against it to 2.5 for it.
                    let front = ((evidence + 20) * 255 / 40).clamp(0, 255);
                    out[x] = 255 - front.max(held) as u8;
                }
            });
        }
    });
}
