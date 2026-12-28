//! The key overlay: every value of it, and where the keys stand before anybody moves them. How it is drawn is in
//! `crates/effects/src/overlay`.
use super::*;

choice!(KeyMouse { Mouse, Keys });
choice!(KeyLabels { Keys, Arrows });
choice!(KeyCase { Mixed, Upper });
choice!(KeyWeight { Medium, Bold });
choice!(KeyFont {
    Inter,
    BarlowCondensed,
    Rajdhani,
    ChakraPetch,
    Nunito,
    JetBrainsMono
});

/// How far a key was moved from its place, and how much wider it was made. In percent of a key.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KeyMove {
    pub action: KeyAction,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub w: f32,
}

/// Limits of a `KeyMove`: to any side, and the change of the width.
pub const MOST_MOVED: f32 = 2000.0;
pub const WIDER: (f32, f32) = (-70.0, 400.0);

effect!(Keys {
    on: bool = false,
    hidden: Vec<KeyAction> = vec![KeyAction::Use, KeyAction::Reload],
    mouse: KeyMouse = KeyMouse::Mouse,
    /// Where the row of W stands against A, S and D, in percent of a key. Real keyboards: a quarter to the left.
    top_offset: f32 = -25.0,
    /// The same for the row of the space bar.
    bottom_offset: f32 = -50.0,
    moved: Vec<KeyMove> = Vec::new(),
    /// Percent of a key, as everything here without another unit.
    corners: f32 = 22.0,
    gap: f32 = 8.0,
    row_gap: f32 = 8.0,
    slant: f32 = 0.0,
    depth: f32 = 0.0,
    fill: String = "#0b0d10".into(),
    fill_opacity: f32 = 64.0,
    pressed_fill: String = "#ffffff".into(),
    pressed_fill_opacity: f32 = 100.0,
    line: String = "#ffffff".into(),
    line_opacity: f32 = 0.0,
    pressed_line: String = "#ffffff".into(),
    pressed_line_opacity: f32 = 0.0,
    line_width: f32 = 4.0,
    text: String = "#ffffff".into(),
    text_opacity: f32 = 92.0,
    /// Black or white on a pressed key, whichever can be read.
    auto_text: bool = true,
    pressed_text: String = "#ffffff".into(),
    pressed_text_opacity: f32 = 100.0,
    shadow: f32 = 35.0,
    shadow_size: f32 = 9.0,
    shadow_drop: f32 = 3.0,
    font: KeyFont = KeyFont::Inter,
    weight: KeyWeight = KeyWeight::Bold,
    text_size: f32 = 42.0,
    word_size: f32 = 31.0,
    spacing: f32 = 0.0,
    case: KeyCase = KeyCase::Mixed,
    labels: KeyLabels = KeyLabels::Keys,
    glow: f32 = 0.0,
    glow_size: f32 = 16.0,
    grow: f32 = 0.0,
    /// How long a key takes to go dark.
    fade_ms: f32 = 80.0,
    /// Moves the keys against the picture.
    offset_ms: f32 = 0.0,
    /// Height of one key, in percent of the picture's height.
    size: f32 = 5.4,
    opacity: f32 = 100.0,
    turn: f32 = 0.0,
    /// The middle of the overlay, in percent of the picture.
    x: f32 = 50.0,
    y: f32 = 80.0,
});

/// What belongs to a clip or a player rather than to a look. Our own presets leave these alone.
pub const KEY_LAYOUT: &[&str] = &[
    "on",
    "hidden",
    "mouse",
    "topOffset",
    "bottomOffset",
    "moved",
    "offsetMs",
    "size",
    "opacity",
    "turn",
    "x",
    "y",
];

const fn part(key: &'static str, name: &'static str, hint: &'static str) -> Param {
    number(key, name, hint, PERCENT, "%")
}

const fn colour(key: &'static str, name: &'static str) -> Param {
    other(key, name, "", Kind::Colour)
}

pub(super) const SECTION: Section = section(
    "keys",
    "Key overlay",
    "Shows the keys you pressed.",
    (true, false),
    &[
        other("hidden", "Hidden keys", "", Kind::Keys),
        other(
            "mouse",
            "Mouse",
            "",
            Kind::Choice {
                options: &[("mouse", "Mouse"), ("keys", "M1 M2")],
            },
        ),
        number(
            "topOffset",
            "Top row",
            "Sideways, against A S D. -25% is a real keyboard, 0% a grid.",
            (-100.0, 100.0, 1.0),
            "%",
        ),
        number(
            "bottomOffset",
            "Bottom row",
            "Sideways, against A S D. -50% is a real keyboard, 0% a grid.",
            (-100.0, 100.0, 1.0),
            "%",
        ),
        other("moved", "Moved keys", "", Kind::Moves),
        number("corners", "Corners", "", (0.0, 50.0, 1.0), "%"),
        number(
            "gap",
            "Gap",
            "Between keys in a row.",
            (0.0, 50.0, 1.0),
            "%",
        ),
        number(
            "rowGap",
            "Row gap",
            "Between the rows.",
            (0.0, 50.0, 1.0),
            "%",
        ),
        number("slant", "Slant", "", (-30.0, 30.0, 1.0), "°"),
        number(
            "depth",
            "Depth",
            "Makes them keycaps that go down.",
            (0.0, 30.0, 1.0),
            "%",
        ),
        colour("fill", "Fill"),
        part("fillOpacity", "Fill opacity", ""),
        colour("pressedFill", "Pressed fill"),
        part("pressedFillOpacity", "Pressed fill opacity", ""),
        colour("line", "Outline"),
        part("lineOpacity", "Outline opacity", ""),
        colour("pressedLine", "Pressed outline"),
        part("pressedLineOpacity", "Pressed outline opacity", ""),
        number("lineWidth", "Line width", "", (0.5, 20.0, 0.5), "%"),
        colour("text", "Letters"),
        part("textOpacity", "Letters opacity", ""),
        other(
            "autoText",
            "Auto",
            "Black or white, whichever can be read.",
            Kind::Switch,
        ),
        colour("pressedText", "Pressed letters"),
        part("pressedTextOpacity", "Pressed letters opacity", ""),
        part("shadow", "Shadow", ""),
        number("shadowSize", "Softness", "", (0.0, 40.0, 1.0), "%"),
        number("shadowDrop", "Distance", "", (0.0, 40.0, 1.0), "%"),
        other(
            "font",
            "Font",
            "",
            Kind::Choice {
                options: &[
                    ("inter", "Inter"),
                    ("barlowCondensed", "Barlow Condensed"),
                    ("rajdhani", "Rajdhani"),
                    ("chakraPetch", "Chakra Petch"),
                    ("nunito", "Nunito"),
                    ("jetBrainsMono", "JetBrains Mono"),
                ],
            },
        ),
        other(
            "weight",
            "Weight",
            "",
            Kind::Choice {
                options: &[("medium", "Medium"), ("bold", "Bold")],
            },
        ),
        number(
            "textSize",
            "Letters",
            "W, A, S and D.",
            (15.0, 120.0, 1.0),
            "%",
        ),
        number(
            "wordSize",
            "Words",
            "Shift and Ctrl.",
            (15.0, 120.0, 1.0),
            "%",
        ),
        number(
            "spacing",
            "Spacing",
            "Between the letters of a word.",
            (-20.0, 60.0, 1.0),
            "%",
        ),
        other(
            "case",
            "Case",
            "",
            Kind::Choice {
                options: &[("mixed", "Shift"), ("upper", "SHIFT")],
            },
        ),
        other(
            "labels",
            "Direction",
            "",
            Kind::Choice {
                options: &[("keys", "Keys"), ("arrows", "Arrows")],
            },
        ),
        part("glow", "Glow", ""),
        number("glowSize", "Glow size", "", (2.0, 60.0, 1.0), "%"),
        number("grow", "Grow", "", (-30.0, 50.0, 1.0), "%"),
        number(
            "fadeMs",
            "Fade",
            "How long a key takes to go dark.",
            (0.0, 1000.0, 10.0),
            "ms",
        ),
        number(
            "offsetMs",
            "Offset",
            "Moves the keys earlier or later.",
            (-500.0, 500.0, 5.0),
            "ms",
        ),
        number("size", "Size", "Height of a key.", (1.5, 20.0, 0.1), "%"),
        number("opacity", "Opacity", "", (5.0, 100.0, 1.0), "%"),
        number("turn", "Turn", "", (-180.0, 180.0, 1.0), "°"),
        number("x", "Across", "", (0.0, 100.0, 0.1), "%"),
        number("y", "Down", "", (0.0, 100.0, 0.1), "%"),
    ],
);

impl Keys {
    /// Each key once, and nothing out of reach. The numbers and colours are checked with those of the effects.
    pub(super) fn tidy(&mut self) {
        let mut seen = Vec::new();
        self.hidden.retain(|a| {
            let new = !seen.contains(a);
            seen.push(*a);
            new
        });
        seen.clear();
        self.moved.retain_mut(|m| {
            let inside = |v: f32, min, max| {
                if v.is_finite() {
                    v.clamp(min, max)
                } else {
                    0.0
                }
            };
            m.x = inside(m.x, -MOST_MOVED, MOST_MOVED);
            m.y = inside(m.y, -MOST_MOVED, MOST_MOVED);
            m.w = inside(m.w, WIDER.0, WIDER.1);
            let new = !seen.contains(&m.action);
            seen.push(m.action);
            new && (m.x, m.y, m.w) != (0.0, 0.0, 0.0)
        });
    }

    /// Every value inside its limits, whoever wrote it.
    pub fn checked(self) -> Self {
        let all = Effects {
            keys: self,
            ..Effects::default()
        };
        all.checked().keys
    }

    /// These keys with a preset put on, and shown. Ours change the look; the user's own also the layout.
    pub fn dressed(&self, preset: &Preset) -> Self {
        let mut now = json!(self);
        let new = json!(preset.effects.keys);
        for (key, value) in new.as_object().into_iter().flatten() {
            if !preset.built_in || !KEY_LAYOUT.contains(&key.as_str()) {
                now[key] = value.clone();
            }
        }
        now["on"] = true.into();
        serde_json::from_value(now).expect("the same fields")
    }
}

fn action(name: &str) -> Result<KeyAction, String> {
    let name = name.trim();
    KeyAction::ALL
        .into_iter()
        .find(|a| format!("{a:?}").eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            let all: Vec<_> = KeyAction::ALL
                .iter()
                .map(|a| json!(a).as_str().unwrap_or_default().to_owned())
                .collect();
            format!("made of these names: {}", all.join(", "))
        })
}

/// `use reload`, or `none`.
pub(super) fn read_keys(text: &str) -> Result<Value, String> {
    if text.eq_ignore_ascii_case("none") {
        return Ok(json!([]));
    }
    let all: Result<Vec<_>, _> = text.split_whitespace().map(action).collect();
    all.map(|a| json!(a))
}

/// `forward 0 -20; jump 10 0 50`, or `none`.
pub(super) fn read_moves(text: &str) -> Result<Value, String> {
    if text.eq_ignore_ascii_case("none") {
        return Ok(json!([]));
    }
    let one = |text: &str| {
        let mut parts = text.split_whitespace();
        let action = action(parts.next().unwrap_or_default())?;
        let numbers: Option<Vec<f32>> = parts
            .map(|p| p.parse().ok().filter(|v: &f32| v.is_finite()))
            .collect();
        match numbers.as_deref() {
            Some([x, y]) => Ok(json!({"action": action, "x": x, "y": y})),
            Some([x, y, w]) => Ok(json!({"action": action, "x": x, "y": y, "w": w})),
            _ => {
                Err("of the form `forward 0 -20; jump 10 0 50`: across, down and wider".to_owned())
            }
        }
    };
    let all: Result<Vec<_>, _> = text.split(';').map(one).collect();
    all.map(|a| json!(a))
}

/// The looks of the overlay that come with Skulltape. To add one, add its file here.
pub fn built_in_keys() -> Vec<Preset> {
    const FILES: [&str; 8] = [
        include_str!("../../key-presets/clean.json"),
        include_str!("../../key-presets/wire.json"),
        include_str!("../../key-presets/slant.json"),
        include_str!("../../key-presets/dots.json"),
        include_str!("../../key-presets/keycap.json"),
        include_str!("../../key-presets/letters.json"),
        include_str!("../../key-presets/neon.json"),
        include_str!("../../key-presets/blocks.json"),
    ];
    read_built_in(&FILES)
}
