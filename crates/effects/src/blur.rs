//! One frame of the finished video from several of the recording: motion blur and the frames in between of
//! slow motion are the same step. A frame is the sum of `Tap`s, moments that the shutter sees.
use crate::{
    flow::{Motion, FINE},
    light::{self, Light, Stored, FULL},
    moments::smooth,
    pool::Pool,
    wide::wide,
};
use skulltape_types::effects::{Blur, BlurMethod, Weighting};

/// One moment, taken from one frame of the recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tap {
    /// Number of the frame.
    pub frame: i64,
    /// Which motion leads there: from frame `step` to the next. None shows the frame as it is.
    pub step: Option<i64>,
    /// How much later than the frame, in frames of the recording. Often negative.
    pub after: f32,
    pub weight: f32,
}

/// Weight of a moment while the shutter is open, from 0 (opens) to 1 (closes).
pub fn weight(kind: Weighting, x: f64) -> f64 {
    match kind {
        Weighting::Even => 1.0,
        Weighting::Soft => (-((x - 0.5) / 0.25).powi(2) / 2.0).exp(),
        Weighting::Trail => 0.1 + 0.9 * x,
    }
}

/// The moment to draw, in frames of the recording.
#[derive(Debug, Clone, Copy)]
pub struct Exposure {
    pub at: f64,
    /// How long the shutter is open. 0 without blur.
    pub open: f64,
    /// Follow the motion to moments between frames.
    pub follow: bool,
    /// Number of the last frame of the recording.
    pub last: i64,
}

/// The moments of one frame. Weights add up to 1.
pub fn taps(e: &Exposure, blur: &Blur) -> Vec<Tap> {
    let mut taps = if e.follow {
        followed(e, blur)
    } else {
        mixed(e, blur)
    };
    let sum: f32 = taps.iter().map(|t| t.weight).sum();
    taps.iter_mut().for_each(|t| t.weight /= sum);
    // What would not show only takes time.
    taps.retain(|t| t.weight > 0.002);
    let sum: f32 = taps.iter().map(|t| t.weight).sum();
    taps.iter_mut().for_each(|t| t.weight /= sum);
    taps
}

fn followed(e: &Exposure, blur: &Blur) -> Vec<Tap> {
    let count = if e.open > 0.0 {
        blur.samples.round().max(1.0) as usize
    } else {
        1
    };
    let mut taps = Vec::with_capacity(count * 2);
    for i in 0..count {
        let x = (i as f64 + 0.5) / count as f64;
        let at = (e.at + (x - 0.5) * e.open).clamp(-0.5, e.last as f64 + 0.5);
        let weight = weight(blur.weighting, x) as f32;
        let step = (at.floor() as i64).clamp(0, (e.last - 1).max(0));
        let part = at - step as f64;
        // Close to a frame, only that one is used: mixing two is never quite as sharp.
        let second = smooth((part - 0.25) / 0.5) as f32;
        for (frame, share) in [(step, 1.0 - second), (step + 1, second)] {
            if share > 0.0 && frame <= e.last {
                taps.push(Tap {
                    frame,
                    step: (e.last > 0).then_some(step),
                    after: (at - frame as f64) as f32,
                    weight: weight * share,
                });
            }
        }
    }
    taps
}

/// Real frames only, mixed as if the picture faded from each to the next.
fn mixed(e: &Exposure, blur: &Blur) -> Vec<Tap> {
    let (from, to) = (e.at - e.open / 2.0, e.at + e.open / 2.0);
    let near = |frame: f64, at: f64| (1.0 - (at - frame).abs()).max(0.0);
    let mut taps: Vec<Tap> = Vec::new();
    for frame in from.floor() as i64..=to.ceil() as i64 {
        const PARTS: usize = 64;
        let share: f64 = (0..PARTS)
            .map(|i| {
                let x = (i as f64 + 0.5) / PARTS as f64;
                weight(blur.weighting, x) * near(frame as f64, from + (to - from) * x)
            })
            .sum();
        let frame = frame.clamp(0, e.last);
        match taps.iter_mut().find(|t| t.frame == frame) {
            Some(tap) => tap.weight += share as f32,
            None => taps.push(Tap {
                frame,
                step: None,
                after: 0.0,
                weight: share as f32,
            }),
        }
    }
    taps
}

/// How the frame at `at` is made. `slowed` is whether time runs slower than normal there.
pub fn exposure(
    blur: &Blur,
    at: f64,
    open: f64,
    slowed: bool,
    between: bool,
    last: i64,
) -> Exposure {
    let last_at = last as f64;
    let near = at.round();
    let on_a_frame = (at - near).abs() < 0.01;
    // Outside slow motion a frame is at most half a frame away, and a real one is sharper than a made one.
    let at = if on_a_frame || !(slowed && between) {
        near
    } else {
        at
    };
    let open = if blur.on { open } else { 0.0 };
    let made = at != near;
    Exposure {
        at: at.clamp(0.0, last_at),
        open,
        follow: made || (open > 0.0 && blur.method == BlurMethod::Smooth),
        last,
    }
}

/// A frame of the recording as light, at four sizes. Far apart samples of a long streak are taken from a
/// smaller picture, or they would show as separate copies.
#[derive(Default)]
pub struct Exposed {
    sizes: [Light; 4],
    world: Vec<u8>,
}

impl Exposed {
    /// `motions` are those from and to this frame that are known.
    /// The memory of `old` is used again.
    pub fn new(
        rgb: &[u8],
        motions: &[&Motion],
        size: (usize, usize),
        old: Exposed,
        pool: &Pool,
    ) -> Self {
        let (width, height) = size;
        let mut world = old.world;
        world.resize(width * height, 255);
        pool.parts(&mut world, width * BLOCK, |part, rows| {
            rows.fill(255);
            for motion in motions {
                for (y, row) in rows.chunks_exact_mut(width).enumerate() {
                    shrink(&motion.world, part * BLOCK + y, row);
                }
            }
        });
        let [full, half, quarter, eighth] = old.sizes;
        let full = Light::new(rgb, &world, size, full, pool);
        let half = full.half(half, pool);
        let quarter = half.half(quarter, pool);
        let eighth = quarter.half(eighth, pool);
        Self {
            sizes: [full, half, quarter, eighth],
            world,
        }
    }
}

/// Takes a pixel off the edges of the world: there the picture already has some of what is in front.
fn shrink(world: &[u8], y: usize, out: &mut [u8]) {
    let width = out.len();
    let last = world.len() / width - 1;
    let row = |y: usize| &world[y * width..][..width];
    let (above, here, below) = (row(y.max(1) - 1), row(y), row((y + 1).min(last)));
    wide(|| {
        for x in 0..width {
            out[x] = out[x].min(above[x]).min(here[x]).min(below[x]);
        }
        for x in 1..width - 1 {
            out[x] = out[x].min(here[x - 1]).min(here[x + 1]);
        }
    });
}

/// A frame as it is stored and as light.
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub rgb: &'a [u8],
    pub light: &'a Exposed,
}

/// Moments taken from one frame along one motion.
struct Group<'a> {
    rgb: &'a [[u8; 4]],
    light: &'a Exposed,
    /// Index into the motions in use.
    path: usize,
    /// How much later than the frame, and the weight.
    moments: Vec<(f32, f32)>,
}

impl<'a> Group<'a> {
    /// With one moment for every two.
    fn halved(&self) -> Group<'a> {
        let both = |m: &[(f32, f32)]| {
            let weight: f32 = m.iter().map(|m| m.1).sum();
            (m.iter().map(|m| m.0 * m.1).sum::<f32>() / weight, weight)
        };
        Group {
            moments: self.moments.chunks(2).map(both).collect(),
            ..*self
        }
    }
}

/// A motion in use, with the middle of the moments it leads to.
struct Path<'a> {
    motion: &'a Motion,
    middle: f32,
}

const BLOCK: usize = 8;

pub fn draw<'a>(
    taps: &[Tap],
    (width, height): (usize, usize),
    frame: impl Fn(i64) -> Picture<'a>,
    motion: impl Fn(i64) -> &'a Motion,
    out: &mut [u8],
    pool: &Pool,
) {
    let mut steps: Vec<i64> = taps.iter().filter_map(|t| t.step).collect();
    steps.sort();
    steps.dedup();
    let paths: Vec<Path> = steps
        .iter()
        .map(|&s| {
            let of = taps.iter().filter(|t| t.step == Some(s));
            let (sum, weight) = of.fold((0.0, 0.0), |(sum, weight), t| {
                let part = (t.frame - s) as f32 + t.after;
                (sum + part * t.weight, weight + t.weight)
            });
            Path {
                motion: motion(s),
                middle: sum / weight,
            }
        })
        .collect();
    let mut groups: Vec<(i64, Group)> = Vec::new();
    for t in taps {
        let path = steps.iter().position(|s| Some(*s) == t.step).unwrap_or(0);
        let moment = (t.after, t.weight);
        match groups
            .iter_mut()
            .find(|(f, g)| *f == t.frame && g.path == path)
        {
            Some((_, g)) => g.moments.push(moment),
            None => {
                let picture = frame(t.frame);
                let group = Group {
                    rgb: picture.rgb.as_chunks().0,
                    light: picture.light,
                    path,
                    moments: vec![moment],
                };
                groups.push((t.frame, group));
            }
        }
    }
    // The same moments with the frames only, for what does not move.
    let mut still: Vec<(i64, Picture, f32)> = Vec::new();
    for t in taps {
        match still.iter_mut().find(|(f, ..)| *f == t.frame) {
            Some((.., weight)) => *weight += t.weight,
            None => still.push((t.frame, frame(t.frame), t.weight)),
        }
    }
    let at = |t: &Tap| t.frame as f32 + t.after;
    let first = taps.iter().map(at).fold(f32::MAX, f32::min);
    let last = taps.iter().map(at).fold(f32::MIN, f32::max);
    let centre: f32 = taps.iter().map(|t| at(t) * t.weight).sum();
    let home = steps.iter().position(|s| *s == centre.round() as i64);
    let home = home.unwrap_or(steps.len().saturating_sub(1));
    // Games repeat a frame now and then. Between the two nothing moves, and nothing can be told apart.
    let far = |p: &Path| {
        let places = (1..16).map(|i| (i % 4 * width / 4, i / 4 * height / 4));
        let ways = places.map(|(x, y)| p.motion.behind.near(x as f32, y as f32));
        ways.fold(0.0f32, |m, v| m.max(v[0].abs()).max(v[1].abs()))
    };
    let home = if paths.get(home).is_some_and(|p| far(p) < 1.0) {
        (0..paths.len())
            .max_by(|a, b| far(&paths[*a]).total_cmp(&far(&paths[*b])))
            .unwrap_or(home)
    } else {
        home
    };
    let drawing = Drawing {
        home,
        width,
        height,
        paths,
        still: still
            .into_iter()
            .map(|(_, p, weight)| (p.rgb.as_chunks().0, weight))
            .collect(),
        sets: fewer(groups.into_iter().map(|(_, g)| g).collect()),
        reach: taps.iter().map(|t| t.after.abs()).fold(0.0, f32::max),
        spread: last - first,
        stored: Stored::table(),
    };
    pool.parts(out, width * 4 * BLOCK, |band, out| {
        wide(|| drawing.rows(band * BLOCK, out.as_chunks_mut::<4>().0))
    });
}

/// The moments, then every two of a group as one, and so on.
fn fewer(groups: Vec<Group>) -> Vec<Vec<Group>> {
    let mut sets = vec![groups];
    loop {
        let last = &sets[sets.len() - 1];
        if last.iter().all(|g| g.moments.len() < 2) {
            return sets;
        }
        let next = last.iter().map(Group::halved).collect();
        sets.push(next);
    }
}

struct Drawing<'a> {
    /// The path that starts at the frame shown, if the world moves in it. Only it knows where things are in it: the others know where they
    /// were a frame before.
    home: usize,
    width: usize,
    height: usize,
    paths: Vec<Path<'a>>,
    still: Vec<(&'a [[u8; 4]], f32)>,
    /// Each with about half as many moments as the one before.
    sets: Vec<Vec<Group<'a>>>,
    /// The farthest a moment is from its frame.
    reach: f32,
    /// From the first moment to the last.
    spread: f32,
    stored: Stored,
}

/// More frames than one exposure ever reaches: twice a frame at 30 fps from a recording of 240.
const PATHS: usize = 20;
type Ways = [[f32; 2]; PATHS];
/// Below this share of the world, in 1/255, a pixel is only what is in front.
const HIDDEN: u8 = 5;

impl Drawing<'_> {
    #[inline(always)]
    fn rows(&self, top: usize, out: &mut [[u8; 4]]) {
        let rows = out.len() / self.width;
        for left in (0..self.width).step_by(BLOCK) {
            let right = (left + BLOCK).min(self.width);
            // The longest way in this block, in 1/16 pixels, and whether all of it moves alike.
            let (mut far, mut alike) = (0i16, true);
            for path in &self.paths {
                let (mut low, mut high) = ([i16::MAX; 2], [i16::MIN; 2]);
                let (mut least, mut most) = (255, 0);
                for y in top..top + rows {
                    let row = y * self.width;
                    for v in &path.motion.vectors[row + left..row + right] {
                        low = [low[0].min(v[0]), low[1].min(v[1])];
                        high = [high[0].max(v[0]), high[1].max(v[1])];
                    }
                    for w in &path.motion.world[row + left..row + right] {
                        least = least.min(*w);
                        most = most.max(*w);
                    }
                }
                let ends = [low[0], low[1], high[0], high[1]].map(i16::saturating_abs);
                let longest = ends.into_iter().fold(0, i16::max);
                far = far.max(longest);
                // Along an edge the world behind it shows too.
                if least < 255 && most > HIDDEN {
                    let v = path.motion.behind.near(left as f32, top as f32);
                    far = far.max((v[0].abs().max(v[1].abs()) * FINE) as i16);
                }
                let apart = [0, 1].map(|i| i32::from(high[i]) - i32::from(low[i]));
                let limit = 12 + i32::from(longest) / 16;
                alike &= least == 255 && apart[0].max(apart[1]) < limit;
            }
            let far = f32::from(far) / FINE;
            if far * self.reach < 0.2 {
                for y in 0..rows {
                    let i = (top + y) * self.width + left;
                    self.standing(i, &mut out[y * self.width + left..y * self.width + right]);
                }
                continue;
            }
            // Fewest moments that are no more than a pixel apart.
            let way = far * self.spread;
            let count = |s: &[Group]| s.iter().map(|g| g.moments.len()).sum::<usize>() as f32;
            let set = self.sets.iter().rev().find(|s| count(s) >= way);
            let set = set.unwrap_or(&self.sets[0]);
            let gap = way / count(set);
            if alike {
                // The ways at the corners are enough, the others lie between them.
                let corner = |x: usize, y: usize| self.ways(x, top + y);
                let (x1, y1) = (right - 1, rows - 1);
                let corners = [
                    corner(left, 0),
                    corner(x1, 0),
                    corner(left, y1),
                    corner(x1, y1),
                ];
                let across = 1.0 / (x1 - left).max(1) as f32;
                let down = 1.0 / y1.max(1) as f32;
                let mut ways = [[0.0f32; 2]; PATHS];
                for y in 0..rows {
                    let fy = y as f32 * down;
                    for x in left..right {
                        let fx = (x - left) as f32 * across;
                        for (i, way) in ways[..self.paths.len()].iter_mut().enumerate() {
                            for (n, way) in way.iter_mut().enumerate() {
                                let c = corners.each_ref().map(|c| c[i][n]);
                                let top = c[0] + (c[1] - c[0]) * fx;
                                let bottom = c[2] + (c[3] - c[2]) * fx;
                                *way = top + (bottom - top) * fy;
                            }
                        }
                        out[y * self.width + x] = self.streak(x, top + y, &ways, set, gap);
                    }
                }
                continue;
            }
            for y in 0..rows {
                for x in left..right {
                    out[y * self.width + x] = self.moving(x, top + y, set, gap);
                }
            }
        }
    }

    #[inline(always)]
    fn standing(&self, i: usize, out: &mut [[u8; 4]]) {
        if let [(rgb, _)] = self.still[..] {
            out.copy_from_slice(&rgb[i..i + out.len()]);
            return;
        }
        for (x, out) in out.iter_mut().enumerate() {
            *out = self.pixel(i + x);
        }
    }

    /// A pixel that does not move.
    fn pixel(&self, i: usize) -> [u8; 4] {
        let mut sum = [0.0f32; 4];
        for (rgb, weight) in &self.still {
            let p = light::pixel(rgb[i]);
            for c in 0..4 {
                sum[c] += f32::from(p[c]) * weight;
            }
        }
        self.stored.pixel(sum)
    }

    #[inline(always)]
    fn vector(&self, motion: &Motion, x: f32, y: f32) -> [f32; 2] {
        let x = (x + 0.5).max(0.0).min((self.width - 1) as f32) as i32 as usize;
        let y = (y + 0.5).max(0.0).min((self.height - 1) as f32) as i32 as usize;
        motion.vectors[y * self.width + x].map(|v| f32::from(v) / FINE)
    }

    /// Where each motion leads what is at this pixel in the finished frame.
    #[inline(always)]
    fn ways(&self, x: usize, y: usize) -> Ways {
        let i = y * self.width + x;
        let (fx, fy) = (x as f32, y as f32);
        let mut ways = [[0.0f32; 2]; PATHS];
        for (way, path) in ways.iter_mut().zip(&self.paths) {
            let mut v = path.motion.vectors[i].map(|v| f32::from(v) / FINE);
            // What is here now was elsewhere in the frame that the motion was measured in.
            for _ in 0..3 {
                let length = v[0] * v[0] + v[1] * v[1];
                // Short ways hardly differ from place to place.
                if length < 64.0 {
                    break;
                }
                let (px, py) = (fx - v[0] * path.middle, fy - v[1] * path.middle);
                let there = self.vector(path.motion, px, py);
                let along = v[0] * there[0] + v[1] * there[1];
                if along > 0.6 * length && along < 1.7 * length {
                    v = there;
                }
                if length < 1024.0 {
                    break;
                }
            }
            *way = v;
        }
        ways
    }

    #[inline(always)]
    fn moving(&self, x: usize, y: usize, set: &[Group], gap: f32) -> [u8; 4] {
        let i = y * self.width + x;
        let ways = self.ways(x, y);
        let used = &ways[..self.paths.len()];
        let longest = used
            .iter()
            .map(|v| v[0] * v[0] + v[1] * v[1])
            .fold(0.0, f32::max);
        let world = self.paths[self.home].motion.world[i];
        let still = longest * self.reach * self.reach < 0.02;
        if still && world <= HIDDEN {
            return self.pixel(i);
        }
        let behind = || {
            let mut behind = ways;
            for (way, path) in behind.iter_mut().zip(&self.paths) {
                if path.motion.world[i] <= 127 {
                    *way = path.motion.behind.near(x as f32, y as f32);
                }
            }
            behind
        };
        if world > 250 {
            return self.streak(x, y, &behind(), set, gap);
        }
        // The weapon or a player: they move on their own, with all that is around them.
        let mut front = [0.0f32; 4];
        for g in set {
            let own = self.paths[g.path].motion.world[i] <= 127;
            let [vx, vy] = ways[if own { g.path } else { self.home }];
            for (after, weight) in &g.moments {
                let (px, py) = (x as f32 - after * vx, y as f32 - after * vy);
                let p = light::whole(g.rgb, px, py, self.width, self.height);
                for c in 0..4 {
                    front[c] += p[c] * weight;
                }
            }
        }
        if world <= HIDDEN {
            return self.stored.pixel(front);
        }
        // Along the edge both show.
        let streak = self.streak_light(x, y, &behind(), set, gap);
        let share = f32::from(world) / 255.0 * (streak[3] / (FULL * 0.2)).min(1.0);
        let whole = FULL / streak[3].max(1.0);
        self.stored.pixel(std::array::from_fn(|c| {
            front[c] + (streak[c] * whole - front[c]) * share
        }))
    }

    /// A pixel of the world, without what stands in front of it.
    #[inline(always)]
    fn streak(&self, x: usize, y: usize, ways: &Ways, set: &[Group], gap: f32) -> [u8; 4] {
        let sum = self.streak_light(x, y, ways, set, gap);
        // Nearly all of it is hidden.
        if sum[3] < FULL * 0.03 {
            return self.pixel(y * self.width + x);
        }
        let whole = FULL / sum[3];
        self.stored.pixel(sum.map(|s| s * whole))
    }

    /// Multiplied by how much of it is not hidden, which is the fourth value.
    #[inline(always)]
    fn streak_light(&self, x: usize, y: usize, ways: &Ways, set: &[Group], gap: f32) -> [f32; 4] {
        // Changes from size to size at a slightly different place for each pixel, so that no line shows.
        let dither = ((x * 7 + y * 13) % 16) as f32 / 16.0;
        let size = match gap * (0.8 + 0.4 * dither) {
            g if g < 1.6 => 0,
            g if g < 3.2 => 1,
            g if g < 6.4 => 2,
            _ => 3,
        };
        let scale = 1.0 / (1 << size) as f32;
        let shift = 0.5 * scale - 0.5;
        let from = [x as f32 * scale + shift, y as f32 * scale + shift];
        let mut sum = [0.0f32; 4];
        for g in set {
            let way = ways[g.path].map(|v| v * scale);
            let part = g.light.sizes[size].along(from, way, &g.moments);
            for c in 0..4 {
                sum[c] += part[c];
            }
        }
        sum
    }
}
