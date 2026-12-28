//! Where the key overlay stands, and how brightly each key is lit.
use skulltape_types::effects::{KeyMouse, Keys};
use skulltape_types::keys::{KeyAction, KeyLog};

/// The shortest time a key is lit. A tap can be shorter than a frame.
const SHORTEST_MS: f64 = 90.0;
/// Between the keyboard and the mouse, and the size of the mouse.
const MOUSE_GAP: f64 = 0.45;
const MOUSE_HALF: f64 = 0.92;
const MOUSE_SPLIT: f64 = 1.5;

/// A drawn mouse has three parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Key,
    Left,
    Right,
    Body,
}

/// One key in units, the height of a key. The gap around it is part of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyBox {
    /// `None` is the body of the mouse, which is never lit.
    pub action: Option<KeyAction>,
    pub part: Part,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The whole overlay. `x` and `y` are its middle in pixels, `middle` the same place in units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub x: f64,
    pub y: f64,
    pub unit: f64,
    pub middle: (f64, f64),
    pub width: f64,
    pub height: f64,
}

/// Without boxes nothing of a mouse would show, so its buttons are letters then.
fn draws_mouse(e: &Keys) -> bool {
    e.mouse == KeyMouse::Mouse && e.fill_opacity + e.line_opacity >= 8.0
}

/// The keys that are shown, as they stand on a keyboard, and moved by hand.
pub fn boxes(e: &Keys) -> Vec<KeyBox> {
    use KeyAction::*;
    let (top, bottom) = (
        f64::from(e.top_offset) / 100.0,
        f64::from(e.bottom_offset) / 100.0,
    );
    let shown = |a: KeyAction| !e.hidden.contains(&a);
    let moved = |a: KeyAction| {
        let m = e.moved.iter().find(|m| m.action == a);
        m.map_or([0.0; 3], |m| [m.x, m.y, m.w].map(|v| f64::from(v) / 100.0))
    };
    let key = |action, x, y, w| KeyBox {
        action: Some(action),
        part: Part::Key,
        x,
        y,
        w,
        h: 1.0,
    };
    let mut keys = vec![
        key(Forward, 2.75 + top, 0.0, 1.0),
        key(Use, 3.75 + top, 0.0, 1.0),
        key(Reload, 4.75 + top, 0.0, 1.0),
        key(Walk, 0.0, 1.0, 1.75),
        key(Left, 1.75, 1.0, 1.0),
        key(Back, 2.75, 1.0, 1.0),
        key(Right, 3.75, 1.0, 1.0),
        key(Duck, 0.0, 2.0, 1.75 + bottom),
        key(Jump, 1.75 + bottom, 2.0, 3.0 - bottom),
    ];
    keys.retain(|k| k.action.is_some_and(shown));
    let end = keys.iter().map(|k| k.x + k.w).reduce(f64::max);
    let far = end.map_or(0.0, |x| x + MOUSE_GAP);
    let mouse = draws_mouse(e);
    if !mouse {
        let buttons = [(Fire, far), (AltFire, far + 1.0)].map(|(a, x)| key(a, x, 1.0, 1.0));
        keys.extend(buttons.into_iter().filter(|k| k.action.is_some_and(shown)));
    }
    for k in &mut keys {
        let [x, y, w] = k.action.map_or([0.0; 3], moved);
        k.x += x;
        k.y += y;
        k.w = (k.w + w).max(0.3);
    }
    if mouse && (shown(Fire) || shown(AltFire)) {
        // It is moved as one.
        let [x, y, _] = moved(Fire);
        let part = |action, part, left, top, w, h| KeyBox {
            action,
            part,
            x: far + x + left,
            y: y + top,
            w,
            h,
        };
        let (half, split) = (MOUSE_HALF, MOUSE_SPLIT);
        if shown(Fire) {
            keys.push(part(Some(Fire), Part::Left, 0.0, 0.0, half, split));
        }
        if shown(AltFire) {
            keys.push(part(Some(AltFire), Part::Right, half, 0.0, half, split));
        }
        keys.push(part(None, Part::Body, 0.0, split, 2.0 * half, 3.0 - split));
    }
    keys
}

/// `None` when every key is hidden. It always fits into the picture, whatever its shape.
pub fn block(e: &Keys, boxes: &[KeyBox], width: u32, height: u32) -> Option<Block> {
    let least = |f: fn(&KeyBox) -> f64| boxes.iter().map(f).reduce(f64::min);
    let most = |f: fn(&KeyBox) -> f64| boxes.iter().map(f).reduce(f64::max);
    let (left, top) = (least(|k| k.x)?, least(|k| k.y)?);
    let (w, h) = (most(|k| k.x + k.w)? - left, most(|k| k.y + k.h)? - top);
    let (sin, cos) = f64::from(e.turn).to_radians().sin_cos();
    // What it takes up once it is turned.
    let (wide, high) = (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs());
    let (width, height) = (f64::from(width), f64::from(height));
    let unit = (f64::from(e.size) / 100.0 * height)
        .min(0.94 * width / wide)
        .min(0.94 * height / high);
    let place = |at: f32, size: f64, room: f64| {
        let half = size * unit / 2.0;
        (f64::from(at) / 100.0 * room).clamp(half, room - half)
    };
    Some(Block {
        x: place(e.x, wide, width),
        y: place(e.y, high, height),
        unit,
        middle: (left + w / 2.0, top + h / 2.0),
        width: w,
        height: h,
    })
}

/// When each key was held, by wall clock.
pub struct Presses {
    /// Press and release of every action, in the order of `KeyAction::ALL`.
    held: Vec<Vec<(f64, f64)>>,
    fade_ms: f64,
    offset_ms: f64,
}

impl Presses {
    pub fn new(e: &Keys, log: &KeyLog) -> Self {
        let held = KeyAction::ALL
            .iter()
            .map(|&action| {
                let mut spans: Vec<(f64, f64)> = Vec::new();
                let mut down = false;
                for event in log.events.iter().filter(|e| e.action == action) {
                    let at = event.at as f64;
                    match (down, event.down) {
                        (false, true) => spans.push((at, f64::INFINITY)),
                        (true, false) => spans.last_mut().expect("it is down").1 = at,
                        // Windows repeats a key that is held.
                        _ => {}
                    }
                    down = event.down;
                }
                spans
            })
            .collect();
        Self {
            held,
            fade_ms: f64::from(e.fade_ms),
            offset_ms: f64::from(e.offset_ms),
        }
    }

    /// 1 while the key is lit, then down to 0. `at` is a wall clock time in ms.
    pub fn level(&self, action: KeyAction, at: f64) -> f64 {
        let i = KeyAction::ALL.iter().position(|a| *a == action);
        let spans = &self.held[i.expect("ALL has every action")];
        let at = at - self.offset_ms;
        let level = |&(press, release): &(f64, f64)| {
            let end = f64::max(release, press + SHORTEST_MS);
            if at < press {
                0.0
            } else if at < end {
                1.0
            } else if at < end + self.fade_ms {
                1.0 - (at - end) / self.fade_ms
            } else {
                0.0
            }
        };
        spans.iter().map(level).fold(0.0, f64::max)
    }
}
