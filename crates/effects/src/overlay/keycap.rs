//! What one key is made of. It must be the same as in `ui/src/lib/effects/keycap.ts`.
use super::{
    layout::{KeyBox, Part},
    path::{Affine, Path},
};
use ab_glyph::{Font, FontRef};
use skulltape_types::{
    effects::{rgb, KeyCase, KeyFont, KeyLabels, KeyWeight, Keys},
    keys::{KeyAction, KeyLog},
};

/// A shape in one colour. With `blur` (in units) it is a glow.
pub struct Paint {
    pub path: Path,
    pub colour: [f32; 3],
    pub opacity: f32,
    pub blur: f64,
}

/// Free beside a label, on both sides together.
const SIDES: f64 = 0.2;
/// Below this a fill does not count as one: the letters glow instead of the key.
const FAINT: f32 = 40.0;

macro_rules! font {
    ($name:literal) => {
        [
            include_bytes!(concat!("../../assets/", $name, "-Medium.ttf")).as_slice(),
            include_bytes!(concat!("../../assets/", $name, "-Bold.ttf")).as_slice(),
        ]
    };
}

/// The chosen font, and Inter for the letters that it does not have.
pub fn fonts(e: &Keys) -> [FontRef<'static>; 2] {
    let files = match e.font {
        KeyFont::Inter => font!("Inter"),
        KeyFont::BarlowCondensed => font!("BarlowCondensed"),
        KeyFont::Rajdhani => font!("Rajdhani"),
        KeyFont::ChakraPetch => font!("ChakraPetch"),
        KeyFont::Nunito => font!("Nunito"),
        KeyFont::JetBrainsMono => font!("JetBrainsMono"),
    };
    let weight = usize::from(e.weight == KeyWeight::Bold);
    [files, font!("Inter")].map(|files| {
        FontRef::try_from_slice(files[weight]).expect("the fonts are part of the program")
    })
}

/// Empty for a space bar and for what has no name.
pub fn label(e: &Keys, log: &KeyLog, action: KeyAction) -> String {
    let named = log.labels.iter().find(|l| l.action == action);
    let name = named.map_or("", |l| l.label.as_str());
    let name = match name.strip_prefix("Mouse ") {
        Some(button) => format!("M{button}"),
        // The long bar says enough.
        None if name == "Space" && action == KeyAction::Jump => String::new(),
        None => name.to_owned(),
    };
    match e.case {
        KeyCase::Mixed => name,
        KeyCase::Upper => name.to_uppercase(),
    }
}

/// Which way an arrow points instead of a label.
fn way(e: &Keys, action: Option<KeyAction>) -> Option<(f64, f64)> {
    match action.filter(|_| e.labels == KeyLabels::Arrows)? {
        KeyAction::Forward => Some((0.0, -1.0)),
        KeyAction::Back => Some((0.0, 1.0)),
        KeyAction::Left => Some((-1.0, 0.0)),
        KeyAction::Right => Some((1.0, 0.0)),
        _ => None,
    }
}

/// An arrow around `middle` that points along `way`, with the height of a capital of this size.
fn arrow(middle: (f64, f64), way: (f64, f64), size: f64, bold: bool) -> Path {
    let (half, wing) = (0.36 * size, 0.34 * size);
    let t = if bold { 0.13 } else { 0.095 } * size;
    let slope = t * std::f64::consts::SQRT_2;
    // Pointing up, its right side from the tip down; the left one is the same.
    let side = [
        (wing, wing - half),
        (wing - slope / 2.0, wing - half + slope / 2.0),
        (t / 2.0, slope - half + t / 2.0),
        (t / 2.0, half),
    ];
    let left = side.iter().rev().map(|(x, y)| (-x, *y));
    let all: Vec<_> = std::iter::once((0.0, -half))
        .chain(side)
        .chain(left)
        .map(|(x, y)| {
            (
                middle.0 - x * way.1 - y * way.0,
                middle.1 + x * way.0 - y * way.1,
            )
        })
        .collect();
    Path::polygon(&all)
}

/// Dark writing on a light colour.
fn is_light(c: [f32; 3]) -> bool {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] > 0.45
}

fn colour(text: &str) -> [f32; 3] {
    rgb(text).unwrap_or_default().map(|c| f32::from(c) / 255.0)
}

fn darker(c: [f32; 3], by: f32) -> [f32; 3] {
    c.map(|c| c * by)
}

/// Where a key is drawn, before the overlay is turned. `level` says how far it is pressed.
pub fn placed(e: &Keys, k: &KeyBox, level: f64) -> Affine {
    let middle = (k.x + k.w / 2.0, k.y + k.h / 2.0);
    // The parts of the mouse lean as one.
    let lean = match k.part {
        Part::Key => middle,
        Part::Left => (k.x + k.w, k.y + k.h),
        Part::Right => (k.x, k.y + k.h),
        Part::Body => (middle.0, k.y),
    };
    let skew = -f64::from(e.slant).to_radians().tan();
    let grow = 1.0 + f64::from(e.grow) / 100.0 * if k.action.is_some() { level } else { 0.0 };
    let grown = Affine::around(middle, [grow, 0.0, 0.0, grow]);
    grown.after(Affine::around(lean, [1.0, 0.0, skew, 1.0]))
}

/// From the lowest to the highest.
pub fn paints(e: &Keys, k: &KeyBox, label: &str, level: f64, fonts: &[FontRef; 2]) -> Vec<Paint> {
    let part = |v: f32| f64::from(v) / 100.0;
    let on = if k.action.is_some() {
        level as f32
    } else {
        0.0
    };
    let off = 1.0 - on;
    let (gap, row_gap, depth) = (part(e.gap), part(e.row_gap), part(e.depth));
    let middle = (k.x + k.w / 2.0, k.y + k.h / 2.0);

    let round = part(e.corners) * (1.0 - gap).min(1.0 - row_gap);
    let round = {
        let large = 0.2 + 0.62 * (f64::from(e.corners) / 22.0).min(1.0);
        let small = round.min(0.22);
        match k.part {
            Part::Key => [round; 4],
            Part::Left => [large, small, small, small],
            Part::Right => [small, large, small, small],
            Part::Body => [small, small, large, large],
        }
    };
    let (x, y) = (k.x + gap / 2.0, k.y + row_gap / 2.0);
    let (w, h) = (k.w - gap, k.h - row_gap - depth);
    let down = depth * 0.8 * f64::from(on * 2.0).min(1.0);
    let round = round.map(|r| r.min(w / 2.0).min(h / 2.0));
    // The face of the key, smaller by `by` on each side.
    let face = |by: f64| {
        let round = round.map(|r| if r > 0.0 { (r - by).max(0.0) } else { 0.0 });
        Path::rounded(x + by, y + by + down, w - 2.0 * by, h - 2.0 * by, round)
    };

    let (fill, pressed) = (colour(&e.fill), colour(&e.pressed_fill));
    let text = colour(&e.text);
    let pressed_text = if !e.auto_text {
        colour(&e.pressed_text)
    } else if e.pressed_fill_opacity >= FAINT && is_light(pressed) {
        colour("#0b0d10")
    } else {
        [1.0; 3]
    };

    let empty = Path::default;
    let writing = match (way(e, k.action), k.part) {
        (_, Part::Left | Part::Right | Part::Body) => None,
        (Some(way), _) => Some(arrow(
            (middle.0, middle.1 - depth / 2.0 + down),
            way,
            part(e.text_size),
            e.weight == KeyWeight::Bold,
        )),
        _ if !label.is_empty() => {
            let at = (middle.0, middle.1 - depth / 2.0 + down);
            Some(write(e, label, at, k.w - gap - SIDES, fonts))
        }
        // A space bar without a box still needs a mark.
        _ if e.fill_opacity + e.line_opacity < 8.0 => Some(Path::rounded(
            k.x + 0.14,
            middle.1 - 0.045,
            (k.w - 0.28).max(0.1),
            0.09,
            [0.045; 4],
        )),
        _ => None,
    };

    let mut all = Vec::new();
    let mut add = |path: Path, colour, percent: f32, share: f32, blur| {
        let opacity = percent / 100.0 * share;
        if opacity > 0.002 {
            all.push(Paint {
                path,
                colour,
                opacity,
                blur,
            });
        }
    };
    let glow = match &writing {
        _ if e.pressed_fill_opacity >= FAINT => Some((face(-0.05), pressed)),
        Some(writing) => Some((writing.clone(), pressed_text)),
        None => None,
    };
    if let Some((path, colour)) = glow {
        add(path, colour, e.glow, on, part(e.glow_size));
    }
    if depth > 0.0 {
        let lift = depth * 0.4;
        let side = || Path::rounded(x, y + lift, w, h + depth - lift, round);
        add(side(), darker(fill, 0.5), e.fill_opacity, off, 0.0);
        add(
            side(),
            darker(pressed, 0.55),
            e.pressed_fill_opacity,
            on,
            0.0,
        );
    }
    add(face(0.0), fill, e.fill_opacity, off, 0.0);
    add(face(0.0), pressed, e.pressed_fill_opacity, on, 0.0);
    // Inside the edge. Where it is thicker than the key, there is no hole.
    let line = part(e.line_width);
    let ring = || {
        face(0.0).without(if 2.0 * line < w.min(h) {
            face(line)
        } else {
            empty()
        })
    };
    add(ring(), colour(&e.line), e.line_opacity, off, 0.0);
    add(
        ring(),
        colour(&e.pressed_line),
        e.pressed_line_opacity,
        on,
        0.0,
    );
    if let Some(writing) = writing {
        add(writing.clone(), text, e.text_opacity, off, 0.0);
        add(writing, pressed_text, e.pressed_text_opacity, on, 0.0);
    }
    all
}

/// Text around `at`, made smaller to fit in `room`.
fn write(e: &Keys, text: &str, at: (f64, f64), room: f64, fonts: &[FontRef; 2]) -> Path {
    // Letters that no font has are left out rather than shown as boxes.
    let letters: Vec<_> = text
        .chars()
        .filter_map(|c| Some((fonts.iter().find(|f| f.glyph_id(c).0 != 0)?, c)))
        .collect();
    let word = letters.len() > 1;
    let size = f64::from(if word { e.word_size } else { e.text_size }) / 100.0;
    let space = if word {
        f64::from(e.spacing) / 100.0
    } else {
        0.0
    };
    let gaps = letters.len().saturating_sub(1) as f64;
    let width = |font: &FontRef, c| {
        let em = f64::from(font.units_per_em().unwrap_or(1000.0));
        f64::from(font.h_advance_unscaled(font.glyph_id(c))) / em
    };
    let wide = letters.iter().map(|(f, c)| width(f, *c)).sum::<f64>() + space * gaps;
    let size = size.min(room.max(0.05) / wide.max(0.01));
    // The capitals must look centred.
    let base = at.1 + capital(&fonts[0]) * size / 2.0;
    let mut x = at.0 - wide * size / 2.0;
    let mut path = Path::default();
    for (font, c) in letters {
        x += path.letter(font, c, (x, base), size) + space * size;
    }
    path
}

/// Height of a capital in a font of size 1.
fn capital(font: &FontRef) -> f64 {
    let em = f64::from(font.units_per_em().unwrap_or(1000.0));
    let high = font.outline(font.glyph_id('H')).map(|o| o.bounds);
    high.map_or(0.7, |b| f64::from(b.min.y.max(b.max.y)) / em)
}
