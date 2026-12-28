//! Slow motion: which moment of the recording each moment of the finished video shows. All times are in ms
//! from the start of the exported part.
use crate::moments::smooth;
use skulltape_types::effects::Slow;

/// Fine enough that a sound resampled along it has no steps.
const STEP: f64 = 0.25;

/// Speed of the recording at `u`, 1 being normal. `kills` are times in the recording.
pub fn speed(e: &Slow, kills: &[f64], u: f64) -> f64 {
    let [slow, before, stay, ease] =
        [e.speed / 100.0, e.before_ms, e.hold_ms, e.ease_ms].map(f64::from);
    kills
        .iter()
        .map(|q| {
            // How far outside the slow part.
            let away = (q - before - u).max(u - q - stay);
            if away <= 0.0 {
                slow
            } else if away < ease {
                slow + (1.0 - slow) * smooth(away / ease)
            } else {
                1.0
            }
        })
        .fold(1.0, f64::min)
}

/// Turns times of the recording into times of the finished video and back.
#[derive(Clone)]
pub struct TimeMap {
    slow: Option<Slow>,
    kills: Vec<f64>,
    length: f64,
    /// Finished time at each `STEP` of the recording. Empty without slow motion.
    out: Vec<f64>,
}

impl TimeMap {
    /// `frame_ms` is the length of a frame of the finished video. With it, what each slow part adds is rounded
    /// to whole frames, so that the frames after it are frames of the recording again and need not be made.
    pub fn new(slow: &Slow, kills: &[f64], length_ms: f64, frame_ms: Option<f64>) -> Self {
        let on = slow.on && slow.speed < 100.0;
        // Only kills that slow something down inside the exported part.
        let reach = f64::from(slow.ease_ms);
        let kills: Vec<f64> = kills
            .iter()
            .copied()
            .filter(|q| {
                on && q - f64::from(slow.before_ms) - reach < length_ms
                    && q + f64::from(slow.hold_ms) + reach > 0.0
            })
            .collect();
        let mut out = Vec::new();
        if !kills.is_empty() {
            let steps = (length_ms / STEP).ceil() as usize + 1;
            // What each step adds. The speed in its middle stands for all of it.
            let mut added: Vec<f64> = (0..steps)
                .map(|i| STEP / speed(slow, &kills, (i as f64 + 0.5) * STEP) - STEP)
                .collect();
            if let Some(frame) = frame_ms {
                for part in added.chunk_by_mut(|a, b| (*a > 0.0) == (*b > 0.0)) {
                    let sum: f64 = part.iter().sum();
                    if sum > frame {
                        let by = (sum / frame).round() * frame / sum;
                        part.iter_mut().for_each(|a| *a *= by);
                    }
                }
            }
            out.reserve(steps + 1);
            let mut sum = 0.0;
            out.push(sum);
            for a in added {
                sum += STEP + a;
                out.push(sum);
            }
        }
        Self {
            slow: (!kills.is_empty()).then(|| slow.clone()),
            kills,
            length: length_ms,
            out,
        }
    }

    /// Nothing is slowed down.
    pub fn is_plain(&self) -> bool {
        self.slow.is_none()
    }

    /// Length of the finished video.
    pub fn length(&self) -> f64 {
        self.to_output(self.length)
    }

    pub fn speed_at(&self, u: f64) -> f64 {
        self.slow.as_ref().map_or(1.0, |s| speed(s, &self.kills, u))
    }

    /// Outside the exported part time runs at normal speed.
    pub fn to_output(&self, u: f64) -> f64 {
        let Some(last) = self.out.last() else {
            return u;
        };
        let place = u / STEP;
        let end = (self.out.len() - 1) as f64;
        if place <= 0.0 {
            u
        } else if place >= end {
            last + (place - end) * STEP
        } else {
            let i = place as usize;
            self.out[i] + (self.out[i + 1] - self.out[i]) * place.fract()
        }
    }

    pub fn to_source(&self, t: f64) -> f64 {
        let Some(&last) = self.out.last() else {
            return t;
        };
        if t <= 0.0 {
            return t;
        }
        if t >= last {
            return (self.out.len() - 1) as f64 * STEP + t - last;
        }
        let i = self.out.partition_point(|&o| o <= t) - 1;
        (i as f64 + (t - self.out[i]) / (self.out[i + 1] - self.out[i])) * STEP
    }
}
