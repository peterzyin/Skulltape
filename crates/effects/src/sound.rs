//! Sound that follows slow motion.
use crate::time::TimeMap;
use skulltape_types::effects::SlowSound;

/// Left and right.
pub type Sample = [f32; 2];
pub const RATE: usize = 48_000;
const PER_MS: f64 = RATE as f64 / 1000.0;

/// The sound of the finished video, `length` samples long. `sound` starts and ends with the exported part.
pub fn retime(sound: &[Sample], time: &TimeMap, how: SlowSound, length: usize) -> Vec<Sample> {
    if time.is_plain() {
        let mut out = sound.to_vec();
        out.resize(length, [0.0; 2]);
        return out;
    }
    match how {
        SlowSound::Slowed => slowed(sound, time, length),
        SlowSound::KeepPitch => keep_pitch(sound, time, length),
        SlowSound::Mute => {
            let mut out = slowed(sound, time, length);
            mute(&mut out, time);
            out
        }
    }
}

/// Place in the recording, in samples, of sample `i` of the finished video.
fn source(time: &TimeMap, i: usize) -> f64 {
    time.to_source(i as f64 / PER_MS) * PER_MS
}

const TAPS: usize = 16;
const PHASES: usize = 2048;

/// Played slower, so the pitch falls.
fn slowed(sound: &[Sample], time: &TimeMap, length: usize) -> Vec<Sample> {
    let table = sinc();
    (0..length)
        .map(|i| {
            let at = source(time, i) + 1e-6;
            let whole = at.floor();
            let phase = ((at - whole) * PHASES as f64) as usize;
            let first = whole as i64 - (TAPS as i64 / 2 - 1);
            let mut sum = [0.0; 2];
            for (n, w) in table[phase].iter().enumerate() {
                if let Some(s) = usize::try_from(first + n as i64)
                    .ok()
                    .and_then(|i| sound.get(i))
                {
                    sum = [sum[0] + s[0] * w, sum[1] + s[1] * w];
                }
            }
            sum
        })
        .collect()
}

/// Weights of the samples around a place, for many places between two samples.
fn sinc() -> Vec<[f32; TAPS]> {
    let middle = (TAPS / 2 - 1) as f64;
    (0..PHASES)
        .map(|p| {
            let part = p as f64 / PHASES as f64;
            let weights: [f64; TAPS] = std::array::from_fn(|i| {
                let x = i as f64 - middle - part;
                let round = std::f64::consts::PI * x;
                let sinc = if x == 0.0 { 1.0 } else { round.sin() / round };
                sinc * (round / TAPS as f64).cos().powi(2)
            });
            let sum: f64 = weights.iter().sum();
            weights.map(|w| (w / sum) as f32)
        })
        .collect()
}

/// Half of a piece, 10 ms. Each piece fades into the next one over this many samples. A sound inside a piece
/// comes a little early or late, so longer pieces would leave the picture behind.
const HALF: usize = 480;
/// How far a piece may be moved to fit the one before, 5 ms: a whole wave of a low voice, both ways together.
const PLAY: i64 = 240;

/// Built from short pieces of the recording at its own speed, each placed where it continues the one before
/// best. So the pitch stays.
fn keep_pitch(sound: &[Sample], time: &TimeMap, length: usize) -> Vec<Sample> {
    let at = |i: i64| {
        usize::try_from(i)
            .ok()
            .and_then(|i| sound.get(i).copied())
            .unwrap_or_default()
    };
    let mono = |i: i64| {
        let [l, r] = at(i);
        l + r
    };
    let fade: Vec<f32> = (0..2 * HALF)
        .map(|i| {
            let x = (i as f64 + 0.5) / (2 * HALF) as f64;
            (std::f64::consts::PI * x).sin().powi(2) as f32
        })
        .collect();
    let mut out = vec![[0.0f32; 2]; length + 2 * HALF];
    let mut before: Option<i64> = None;
    for piece in 0..=length.div_ceil(HALF) {
        // Pieces start half before the first sample, so that the sound does not fade in.
        let middle = piece * HALF;
        let wanted = source(time, middle).round() as i64 - HALF as i64;
        let start = match before {
            // Straight on, as long as nothing is slowed down.
            Some(b) if b + HALF as i64 != wanted => fitting(&mono, b + HALF as i64, wanted),
            _ => wanted,
        };
        before = Some(start);
        for (i, fade) in fade.iter().enumerate() {
            let to = middle + i;
            if to >= HALF {
                if let Some(out) = out.get_mut(to - HALF) {
                    let s = at(start + i as i64);
                    *out = [out[0] + s[0] * fade, out[1] + s[1] * fade];
                }
            }
        }
    }
    out.truncate(length);
    out
}

/// The start near `wanted` that sounds most like going on from `next`.
fn fitting(mono: &impl Fn(i64) -> f32, next: i64, wanted: i64) -> i64 {
    let ours: Vec<f32> = (0..HALF as i64)
        .step_by(2)
        .map(|i| mono(next + i))
        .collect();
    let near: Vec<f32> = (-PLAY..PLAY + HALF as i64 + 1)
        .map(|i| mono(wanted + i))
        .collect();
    let own = ours.iter().map(|a| a * a).sum::<f32>() + 1e-6;
    let score = |by: i64| {
        let theirs = near[(by + PLAY) as usize..].iter().step_by(2);
        let (mut both, mut power) = (0.0f32, 1e-6f32);
        for (a, b) in ours.iter().zip(theirs) {
            both += a * b;
            power += b * b;
        }
        // Of two that fit alike, the one closer to its place. This also brings the sound back after a slow
        // part.
        both / (power * own).sqrt() - 0.05 * by.abs() as f32 / PLAY as f32
    };
    let best = |of: &mut dyn Iterator<Item = i64>| {
        of.map(|by| (score(by), by))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0, |b| b.1)
    };
    let rough = best(&mut (-PLAY..=PLAY).step_by(6));
    wanted + best(&mut ((rough - 5).max(-PLAY)..=(rough + 5).min(PLAY)))
}

/// Silent wherever time runs slower, with short fades.
fn mute(sound: &mut [Sample], time: &TimeMap) {
    let step = 1.0 / (0.02 * RATE as f32);
    let mut level = 1.0f32;
    for (i, s) in sound.iter_mut().enumerate() {
        let wanted = if time.speed_at(time.to_source(i as f64 / PER_MS)) < 0.98 {
            0.0
        } else {
            1.0
        };
        level += (wanted - level).clamp(-step, step);
        *s = s.map(|s| s * level);
    }
}
