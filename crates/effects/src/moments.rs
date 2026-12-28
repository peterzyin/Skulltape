//! When the effects of a kill happen, and how strongly. All times are in ms.
use skulltape_types::effects::{Flash, OnKills, Shake, Split, Timing, Zoom};
use skulltape_types::Span;

/// A kill. The time is an offset inside the source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub at_ms: u64,
    pub headshot: bool,
}

/// The kills inside `clip` that get effects, as offsets inside the file with `timing.offset_ms` worked in.
pub fn chosen(timing: &Timing, kills: &[Moment], clip: Span) -> Vec<f64> {
    let mut inside: Vec<_> = kills
        .iter()
        .filter(|k| (clip.start_ms..=clip.end_ms).contains(&k.at_ms))
        .collect();
    inside.sort_by_key(|k| k.at_ms);
    match timing.on_kills {
        OnKills::All => {}
        OnKills::Headshots => inside.retain(|k| k.headshot),
        OnKills::Last => {
            inside.drain(..inside.len().saturating_sub(1));
        }
    }
    let offset = f64::from(timing.offset_ms);
    inside.iter().map(|k| k.at_ms as f64 + offset).collect()
}

pub fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Rises over `rise`, stays for `stay`, falls over `out`.
pub fn hold(d: f64, rise: f64, stay: f64, out: f64) -> f64 {
    if d < 0.0 {
        0.0
    } else if d < rise {
        1.0 - (1.0 - d / rise).powi(3)
    } else if d < rise + stay {
        1.0
    } else if d < rise + stay + out {
        1.0 - smooth((d - rise - stay) / out)
    } else {
        0.0
    }
}

/// Starts at 1 and dies away.
pub fn fall(d: f64, length: f64) -> f64 {
    if (0.0..length).contains(&d) {
        (1.0 - d / length).powi(2)
    } else {
        0.0
    }
}

/// The largest value of any kill. `kills` are places in the finished video, as is `t`.
fn largest(kills: &[f64], t: f64, value: impl Fn(f64) -> f64) -> f64 {
    kills.iter().map(|k| value(t - k)).fold(0.0, f64::max)
}

/// How much larger the picture is.
pub fn zoom(e: &Zoom, kills: &[f64], t: f64) -> f64 {
    let [rise, stay, out] = [e.in_ms, e.hold_ms, e.out_ms].map(f64::from);
    1.0 + f64::from(e.amount) / 100.0 * largest(kills, t, |d| hold(d, rise, stay, out))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shaken {
    /// Pixels to the right and down.
    pub x: f64,
    pub y: f64,
    /// Hides the edges.
    pub scale: f64,
}

pub fn shake(e: &Shake, kills: &[f64], t: f64, height: f64) -> Shaken {
    let length = f64::from(e.length_ms);
    let s = f64::from(e.amount) * height / 1080.0 * largest(kills, t, |d| fall(d, length));
    let p = std::f64::consts::TAU * f64::from(e.speed) * t / 1000.0;
    Shaken {
        x: s * (0.6 * p.sin() + 0.4 * (1.7 * p + 1.3).sin()),
        y: s * (0.6 * (1.2 * p + 2.1).sin() + 0.4 * (2.1 * p + 0.7).sin()),
        scale: 1.0 + 2.0 * s / height,
    }
}

/// Pixels that red moves right and blue left.
pub fn split(e: &Split, kills: &[f64], t: f64, height: f64) -> f64 {
    let length = f64::from(e.length_ms);
    let level = if e.always {
        1.0
    } else {
        largest(kills, t, |d| fall(d, length))
    };
    f64::from(e.amount) * height / 1080.0 * level
}

/// Share of the flash's colour, 0 to 1.
pub fn flash(e: &Flash, kills: &[f64], t: f64) -> f64 {
    let length = f64::from(e.length_ms);
    f64::from(e.amount) / 100.0 * largest(kills, t, |d| fall(d, length))
}
