//! What an export can look like. `TABLE` describes every effect and every value once: the limits, the
//! names in the window and what an agent is told all come from it. To add a value, add a field and a line.
//!
//! The clip's own file never changes. How each value is drawn is in `crates/effects`.
use crate::keys::KeyAction;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ts_rs::TS;

macro_rules! effect {
    ($(#[$doc:meta])* $name:ident { $($(#[$fdoc:meta])* $field:ident: $type:ty = $default:expr,)* }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[serde(rename_all = "camelCase", default)]
        #[ts(export)]
        pub struct $name { $($(#[$fdoc])* pub $field: $type,)* }

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }
    };
}

macro_rules! choice {
    ($name:ident { $($option:ident),* }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
        #[serde(rename_all = "camelCase")]
        #[ts(export)]
        pub enum $name { $($option),* }
    };
}

choice!(OnKills {
    All,
    Headshots,
    Last
});
choice!(BlurMethod { Smooth, Blend });
choice!(Weighting { Even, Soft, Trail });
choice!(SlowSound {
    Slowed,
    KeepPitch,
    Mute
});
choice!(Shape {
    Original,
    Vertical,
    Portrait,
    Square
});

mod keys;
pub use keys::*;

effect!(Timing {
    /// Percent. Scales every value of the table with a `neutral`.
    strength: f32 = 100.0,
    on_kills: OnKills = OnKills::All,
    /// Moves the effects against the kill times, which CS2 reports a little late.
    offset_ms: f32 = 0.0,
});
effect!(Blur {
    on: bool = false,
    /// How long the shutter is open, in percent of a frame. 50 is a film camera's 180 degrees.
    amount: f32 = 60.0,
    method: BlurMethod = BlurMethod::Smooth,
    weighting: Weighting = Weighting::Even,
    /// Pictures mixed for one frame.
    samples: f32 = 16.0,
});
effect!(Zoom {
    on: bool = false,
    amount: f32 = 12.0,
    in_ms: f32 = 80.0,
    hold_ms: f32 = 60.0,
    out_ms: f32 = 350.0,
});
effect!(Slow {
    on: bool = false,
    /// Percent of the normal speed.
    speed: f32 = 40.0,
    before_ms: f32 = 100.0,
    /// After the kill, in the time of the recording.
    hold_ms: f32 = 350.0,
    ease_ms: f32 = 200.0,
    /// Makes the frames in between instead of showing some twice.
    smooth: bool = true,
    sound: SlowSound = SlowSound::Slowed,
});
effect!(Flash {
    on: bool = false,
    amount: f32 = 35.0,
    length_ms: f32 = 140.0,
    #[serde(alias = "colour")]
    color: String = "#ffffff".into(),
});
effect!(Shake {
    on: bool = false,
    /// Pixels in a picture 1080 high.
    amount: f32 = 12.0,
    speed: f32 = 18.0,
    length_ms: f32 = 300.0,
});
effect!(Split {
    on: bool = false,
    /// Pixels in a picture 1080 high.
    amount: f32 = 6.0,
    length_ms: f32 = 250.0,
    /// All the time instead of on kills.
    always: bool = false,
});
effect!(Color {
    on: bool = false,
    /// Stops.
    exposure: f32 = 0.0,
    contrast: f32 = 0.0,
    saturation: f32 = 100.0,
    temperature: f32 = 0.0,
    tint: f32 = 0.0,
    fade: f32 = 0.0,
});
effect!(Glow {
    on: bool = false,
    amount: f32 = 30.0,
    /// Percent of the picture's height.
    size: f32 = 3.0,
    threshold: f32 = 60.0,
});
effect!(Sharpen {
    on: bool = false,
    amount: f32 = 30.0,
});
effect!(Vignette {
    on: bool = false,
    amount: f32 = 35.0,
    size: f32 = 50.0,
});
effect!(Frame {
    shape: Shape = Shape::Original,
    /// Black bars above and below, together, in percent of the height.
    bars: f32 = 0.0,
});
effect!(
    /// All effects of one export.
    Effects {
        timing: Timing = Timing::default(),
        blur: Blur = Blur::default(),
        slow: Slow = Slow::default(),
        zoom: Zoom = Zoom::default(),
        shake: Shake = Shake::default(),
        flash: Flash = Flash::default(),
        split: Split = Split::default(),
        #[serde(alias = "colour")]
        color: Color = Color::default(),
        glow: Glow = Glow::default(),
        sharpen: Sharpen = Sharpen::default(),
        vignette: Vignette = Vignette::default(),
        frame: Frame = Frame::default(),
        keys: Keys = Keys::default(),
    }
);

/// One section of the effects panel. `key` is the field in `Effects`.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Section {
    pub key: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    /// Has a switch (`on`).
    pub switch: bool,
    /// Happens at the kills, so it does nothing in a clip without any.
    pub at_kills: bool,
    pub values: &'static [Param],
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Param {
    /// The field, in camel case as in JSON.
    pub key: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Kind {
    Number {
        min: f32,
        max: f32,
        step: f32,
        unit: &'static str,
        /// The value that changes nothing. `strength` moves the value towards or away from it.
        neutral: Option<f32>,
    },
    Switch,
    /// `#rrggbb`
    Color,
    Choice {
        /// Value and name.
        options: &'static [(&'static str, &'static str)],
    },
    /// Some of the `KeyAction`s.
    Keys,
    /// A list of `KeyMove`.
    Moves,
}

const fn number(
    key: &'static str,
    name: &'static str,
    hint: &'static str,
    (min, max, step): (f32, f32, f32),
    unit: &'static str,
) -> Param {
    let kind = Kind::Number {
        min,
        max,
        step,
        unit,
        neutral: None,
    };
    other(key, name, hint, kind)
}

/// A value that `strength` scales.
const fn amount(
    key: &'static str,
    name: &'static str,
    hint: &'static str,
    (min, max, step): (f32, f32, f32),
    unit: &'static str,
    neutral: f32,
) -> Param {
    let kind = Kind::Number {
        min,
        max,
        step,
        unit,
        neutral: Some(neutral),
    };
    other(key, name, hint, kind)
}

const fn other(key: &'static str, name: &'static str, hint: &'static str, kind: Kind) -> Param {
    Param {
        key,
        name,
        hint,
        kind,
    }
}

const fn section(
    key: &'static str,
    name: &'static str,
    hint: &'static str,
    (switch, at_kills): (bool, bool),
    values: &'static [Param],
) -> Section {
    Section {
        key,
        name,
        hint,
        switch,
        at_kills,
        values,
    }
}

const PERCENT: (f32, f32, f32) = (0.0, 100.0, 1.0);
const BOTH_WAYS: (f32, f32, f32) = (-100.0, 100.0, 1.0);

/// In the order of the panel.
pub const TABLE: &[Section] = &[
    section(
        "timing",
        "Kills",
        "",
        (false, false),
        &[
            number(
                "strength",
                "Strength",
                "Turns all effects up or down together.",
                (0.0, 200.0, 1.0),
                "%",
            ),
            other(
                "onKills",
                "Apply to",
                "Which kills get the kill effects.",
                Kind::Choice {
                    options: &[
                        ("all", "Every kill"),
                        ("headshots", "Headshots"),
                        ("last", "Last kill"),
                    ],
                },
            ),
            number(
                "offsetMs",
                "Offset",
                "Moves the kill effects earlier or later.",
                (-500.0, 500.0, 5.0),
                "ms",
            ),
        ],
    ),
    section(
        "blur",
        "Motion blur",
        "Blurs what moves, like a camera. Makes exports slower.",
        (true, false),
        &[
            amount(
                "amount",
                "Shutter",
                "How long each frame is exposed. 50% is a film camera.",
                (0.0, 200.0, 5.0),
                "%",
                0.0,
            ),
            other(
                "method",
                "Method",
                "Smooth follows the motion. Blend mixes frames, best for 120 fps and up.",
                Kind::Choice {
                    options: &[("smooth", "Smooth"), ("blend", "Blend")],
                },
            ),
            other(
                "weighting",
                "Weighting",
                "Even is a real shutter. Soft fades at both ends. Trail fades behind the motion.",
                Kind::Choice {
                    options: &[("even", "Even"), ("soft", "Soft"), ("trail", "Trail")],
                },
            ),
            number(
                "samples",
                "Samples",
                "More is finer and slower.",
                (4.0, 32.0, 1.0),
                "",
            ),
        ],
    ),
    section(
        "slow",
        "Slow motion",
        "Slows down around each kill.",
        (true, true),
        &[
            amount("speed", "Speed", "", (10.0, 100.0, 1.0), "%", 100.0),
            number("beforeMs", "Before kill", "", (0.0, 2000.0, 10.0), "ms"),
            number("holdMs", "After kill", "", (0.0, 3000.0, 10.0), "ms"),
            number(
                "easeMs",
                "Ease",
                "How gently the speed changes.",
                (0.0, 1000.0, 10.0),
                "ms",
            ),
            other(
                "smooth",
                "Smooth frames",
                "Makes the missing frames in between.",
                Kind::Switch,
            ),
            other(
                "sound",
                "Sound",
                "",
                Kind::Choice {
                    options: &[
                        ("slowed", "Slowed"),
                        ("keepPitch", "Keep pitch"),
                        ("mute", "Mute"),
                    ],
                },
            ),
        ],
    ),
    section(
        "zoom",
        "Punch zoom",
        "Zooms in on each kill.",
        (true, true),
        &[
            amount("amount", "Amount", "", (0.0, 60.0, 1.0), "%", 0.0),
            number("inMs", "In", "", (0.0, 1000.0, 10.0), "ms"),
            number("holdMs", "Hold", "", (0.0, 2000.0, 10.0), "ms"),
            number("outMs", "Out", "", (0.0, 2000.0, 10.0), "ms"),
        ],
    ),
    section(
        "shake",
        "Shake",
        "Shakes the picture on each kill.",
        (true, true),
        &[
            amount("amount", "Amount", "", (0.0, 60.0, 1.0), "px", 0.0),
            number("speed", "Speed", "", (2.0, 40.0, 1.0), "Hz"),
            number("lengthMs", "Length", "", (50.0, 2000.0, 10.0), "ms"),
        ],
    ),
    section(
        "flash",
        "Flash",
        "A flash of color on each kill.",
        (true, true),
        &[
            amount("amount", "Amount", "", PERCENT, "%", 0.0),
            number("lengthMs", "Length", "", (20.0, 1000.0, 10.0), "ms"),
            other("color", "Color", "", Kind::Color),
        ],
    ),
    section(
        "split",
        "RGB split",
        "Pulls red and blue apart on each kill.",
        (true, true),
        &[
            amount("amount", "Amount", "", (0.0, 40.0, 1.0), "px", 0.0),
            number("lengthMs", "Length", "", (50.0, 2000.0, 10.0), "ms"),
            other(
                "always",
                "Always on",
                "For the whole clip, not only on kills.",
                Kind::Switch,
            ),
        ],
    ),
    section(
        "color",
        "Color",
        "Changes the colors of the whole clip.",
        (true, false),
        &[
            amount("exposure", "Exposure", "", (-2.0, 2.0, 0.05), "", 0.0),
            amount("contrast", "Contrast", "", BOTH_WAYS, "", 0.0),
            amount(
                "saturation",
                "Saturation",
                "",
                (0.0, 200.0, 1.0),
                "%",
                100.0,
            ),
            amount(
                "temperature",
                "Temperature",
                "Left is cooler, right is warmer.",
                BOTH_WAYS,
                "",
                0.0,
            ),
            amount(
                "tint",
                "Tint",
                "Left is greener, right is pinker.",
                BOTH_WAYS,
                "",
                0.0,
            ),
            amount(
                "fade",
                "Fade",
                "Lifts the blacks for a washed-out look.",
                PERCENT,
                "%",
                0.0,
            ),
        ],
    ),
    section(
        "glow",
        "Glow",
        "Lets bright parts shine.",
        (true, false),
        &[
            amount("amount", "Amount", "", PERCENT, "%", 0.0),
            number("size", "Size", "", (0.5, 10.0, 0.5), "%"),
            number(
                "threshold",
                "Threshold",
                "Only what is brighter than this glows.",
                PERCENT,
                "%",
            ),
        ],
    ),
    section(
        "sharpen",
        "Sharpen",
        "Makes edges crisper.",
        (true, false),
        &[amount("amount", "Amount", "", PERCENT, "%", 0.0)],
    ),
    section(
        "vignette",
        "Vignette",
        "Darkens the corners.",
        (true, false),
        &[
            amount("amount", "Amount", "", PERCENT, "%", 0.0),
            number(
                "size",
                "Size",
                "How far it reaches into the picture.",
                PERCENT,
                "%",
            ),
        ],
    ),
    section(
        "frame",
        "Frame",
        "",
        (false, false),
        &[
            other(
                "shape",
                "Shape",
                "Crops the sides, for phones.",
                Kind::Choice {
                    options: &[
                        ("original", "Original"),
                        ("vertical", "9:16"),
                        ("portrait", "4:5"),
                        ("square", "1:1"),
                    ],
                },
            ),
            number("bars", "Black bars", "", (0.0, 40.0, 1.0), "%"),
        ],
    ),
    keys::SECTION,
];

impl Effects {
    /// Nothing is switched on, so an export needs no rendering.
    pub fn is_plain(&self) -> bool {
        let value = json!(self);
        let on = |s: &Section| value[s.key]["on"] == true;
        !TABLE.iter().any(on) && self.frame == Frame::default()
    }

    /// With every value inside its limits. Presets come from other people, and requests from agents.
    pub fn checked(&self) -> Self {
        let mut tidy = self.clone();
        // First: a number that is none would not come back from JSON.
        tidy.keys.tidy();
        tidy.with_numbers(|v, min, max, _| v.clamp(min, max))
    }

    /// The values to draw: checked, with `strength` worked in.
    pub fn effective(&self) -> Self {
        let checked = self.checked();
        let strength = checked.timing.strength / 100.0;
        let mut e = checked.with_numbers(|v, min, max, neutral| match neutral {
            Some(n) => (n + (v - n) * strength).clamp(min, max),
            None => v,
        });
        e.timing.strength = 100.0;
        e
    }

    /// Changes one value named as in `TABLE`, for example `zoom.amount` to `20`. `zoom` alone is its switch.
    /// The error is a sentence that says what is possible.
    pub fn set(&mut self, name: &str, text: &str) -> Result<(), String> {
        let plain = |s: &str| s.trim().replace(['_', '-', ' '], "").to_lowercase();
        let (section, key) = name.split_once('.').unwrap_or((name, "on"));
        let names = |all: Vec<&str>| all.join(", ");
        let s = TABLE
            .iter()
            .find(|s| plain(s.key) == plain(section))
            .ok_or_else(|| {
                let all = names(TABLE.iter().map(|s| s.key).collect());
                format!("There is no effect `{}`. Possible: {all}.", section.trim())
            })?;
        let text = text.trim();
        let truth = match text.to_lowercase().as_str() {
            "on" | "true" | "yes" => Some(true),
            "off" | "false" | "no" => Some(false),
            _ => None,
        };
        let is_switch = plain(key) == "on" && s.switch;
        let param = s.values.iter().find(|p| plain(p.key) == plain(key));
        let (key, value) = match (is_switch, param) {
            (true, _) => ("on", truth.map(Value::from).ok_or("on or off".to_owned())),
            (_, Some(p)) => (
                p.key,
                match p.kind {
                    Kind::Number { min, max, unit, .. } => text
                        .strip_suffix(unit)
                        .unwrap_or(text)
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|v| (min..=max).contains(v))
                        .map(|v| json!(v))
                        .ok_or(format!("a number from {min} to {max}")),
                    Kind::Switch => truth.map(Value::from).ok_or("on or off".into()),
                    Kind::Color => rgb(text)
                        .map(|_| text.into())
                        .ok_or("a color such as #ff8800".into()),
                    Kind::Choice { options } => options
                        .iter()
                        .find(|(value, name)| [plain(value), plain(name)].contains(&plain(text)))
                        .map(|(value, _)| (*value).into())
                        .ok_or(names(options.iter().map(|(value, _)| *value).collect())),
                    Kind::Keys => keys::read_keys(text),
                    Kind::Moves => keys::read_moves(text),
                },
            ),
            _ => {
                let own = s.values.iter().map(|p| p.key);
                let all = names(own.chain(s.switch.then_some("on")).collect());
                return Err(format!(
                    "`{}` has no value `{}`. Possible: {all}.",
                    s.key,
                    key.trim()
                ));
            }
        };
        let value = value.map_err(|wants| format!("`{}.{key}` must be {wants}.", s.key))?;
        let mut all = json!(self);
        all[s.key][key] = value;
        *self = serde_json::from_value(all).map_err(|e| e.to_string())?;
        self.keys.tidy();
        Ok(())
    }

    fn with_numbers(&self, change: impl Fn(f32, f32, f32, Option<f32>) -> f32) -> Self {
        let mut value = json!(self);
        let default = json!(Self::default());
        for (s, p) in TABLE
            .iter()
            .flat_map(|s| s.values.iter().map(move |p| (s, p)))
        {
            let v = &mut value[s.key][p.key];
            match p.kind {
                Kind::Number {
                    min, max, neutral, ..
                } => {
                    // What is not a number becomes null in JSON.
                    let number = v.as_f64().or(default[s.key][p.key].as_f64());
                    *v = json!(change(number.unwrap_or(0.0) as f32, min, max, neutral));
                }
                Kind::Color if rgb(v.as_str().unwrap_or_default()).is_none() => {
                    *v = default[s.key][p.key].clone();
                }
                _ => {}
            }
        }
        serde_json::from_value(value).expect("only numbers and colors changed")
    }
}

/// `#rrggbb`
pub fn rgb(color: &str) -> Option<[u8; 3]> {
    let hex = color
        .strip_prefix('#')
        .filter(|h| h.len() == 6 && h.is_ascii())?;
    let part = |i| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

/// Looks of the key overlay are a list of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PresetKind {
    Effects,
    Keys,
}

/// A look with a name. The file that people share holds `name` and `effects`; values it leaves out are the
/// defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Preset {
    pub name: String,
    /// Comes with Skulltape and cannot be changed.
    #[serde(default)]
    pub built_in: bool,
    pub effects: Effects,
}

/// About a second of a clip with motion blur and the frames in between of slow motion, and nothing else: the
/// player draws the other effects itself. Made in the background, small, and kept for the next time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MotionPart {
    /// The part of the clip it shows.
    pub start_ms: f64,
    pub end_ms: f64,
    /// Which moment of the clip each frame shows, in ms. Each stays until the next.
    pub times: Vec<f64>,
    /// Plain H.264 without a container. Another look has another name, so one that is there is right.
    pub file: std::path::PathBuf,
    pub ready: bool,
}

/// How `render_motion` ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum MotionEnd {
    Done,
    /// CS2 runs, and gets the processor to itself.
    Game,
}

/// The presets that come with Skulltape. To add one, add its file here.
pub fn built_in() -> Vec<Preset> {
    const FILES: [&str; 5] = [
        include_str!("../presets/clean.json"),
        include_str!("../presets/impact.json"),
        include_str!("../presets/velocity.json"),
        include_str!("../presets/cinematic.json"),
        include_str!("../presets/phone.json"),
    ];
    read_built_in(&FILES)
}

fn read_built_in(files: &[&str]) -> Vec<Preset> {
    files
        .iter()
        .map(|text| Preset {
            built_in: true,
            ..serde_json::from_str(text).expect("a test reads them all")
        })
        .collect()
}

/// The table as the window reads it.
pub fn table() -> Value {
    json!({
        "sections": TABLE,
        "defaults": Effects::default(),
        "keyLayout": KEY_LAYOUT,
        "keyMoves": { "most": MOST_MOVED, "wider": WIDER },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Also writes the table for the window, as ts-rs does with the types.
    #[test]
    fn the_table_fits_the_fields() {
        let defaults = json!(Effects::default());
        let sections = defaults.as_object().unwrap();
        assert_eq!(TABLE.len(), sections.len());
        for s in TABLE {
            let fields = sections[s.key].as_object().unwrap();
            assert_eq!(fields.contains_key("on"), s.switch, "{}", s.key);
            assert_eq!(
                fields.len(),
                s.values.len() + s.switch as usize,
                "{}",
                s.key
            );
            for p in s.values {
                let name = format!("{}.{}", s.key, p.key);
                let v = fields.get(p.key).unwrap_or_else(|| panic!("no {name}"));
                match p.kind {
                    Kind::Number { min, max, .. } => {
                        let v = v.as_f64().unwrap() as f32;
                        assert!((min..=max).contains(&v), "{name}");
                    }
                    Kind::Switch => assert!(v.is_boolean(), "{name}"),
                    Kind::Keys | Kind::Moves => assert!(v.is_array(), "{name}"),
                    Kind::Color => assert!(rgb(v.as_str().unwrap()).is_some(), "{name}"),
                    Kind::Choice { options } => {
                        for (option, _) in options {
                            let mut e = defaults.clone();
                            e[s.key][p.key] = json!(option);
                            let read: Effects = serde_json::from_value(e.clone()).unwrap();
                            assert_eq!(json!(read), e, "{name} {option}");
                        }
                    }
                }
            }
        }
        let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/bindings");
        let mut text = serde_json::to_string_pretty(&table()).unwrap();
        text.push('\n');
        std::fs::write(to.join("effects.json"), text).unwrap();
    }

    #[test]
    fn values_from_outside_are_limited() {
        let e: Effects = serde_json::from_str(
            r#"{"zoom":{"on":true,"amount":9999},"flash":{"color":"red; x"},"new":1}"#,
        )
        .unwrap();
        let e = e.checked();
        assert_eq!((e.zoom.amount, e.zoom.in_ms), (60.0, 80.0));
        assert_eq!(e.flash.color, "#ffffff");
        let mut e = Effects::default();
        e.shake.amount = f32::NAN;
        assert_eq!(e.checked().shake.amount, Shake::default().amount);
    }

    #[test]
    fn strength_scales_around_what_changes_nothing() {
        let mut e = Effects::default();
        e.timing.strength = 50.0;
        e.zoom.amount = 20.0;
        e.slow.speed = 40.0;
        e.color.saturation = 140.0;
        let half = e.effective();
        assert_eq!(
            (
                half.zoom.amount,
                half.slow.speed,
                half.color.saturation,
                half.zoom.in_ms
            ),
            (10.0, 70.0, 120.0, 80.0)
        );
        assert_eq!(half.effective(), half, "only once");
    }

    #[test]
    fn values_by_name() {
        let mut e = Effects::default();
        for (name, text) in [
            ("zoom", "on"),
            ("zoom.in_ms", "120 ms"),
            ("Slow.sound", "keep pitch"),
            ("frame.shape", "9:16"),
            ("flash.color", "#FF8800"),
            ("blur.samples", "20"),
            ("keys.hidden", "use altFire use"),
            ("keys.moved", "forward 0 -20; jump 10 0 9999"),
        ] {
            e.set(name, text).unwrap();
        }
        assert_eq!(e.keys.hidden, [KeyAction::Use, KeyAction::AltFire]);
        assert_eq!((e.keys.moved[0].y, e.keys.moved[1].w), (-20.0, WIDER.1));
        e.set("keys.moved", "none").unwrap();
        assert!(e.keys.moved.is_empty());
        assert!(e.zoom.on && e.zoom.in_ms == 120.0 && e.slow.sound == SlowSound::KeepPitch);
        assert_eq!(
            (e.frame.shape, e.flash.color.as_str()),
            (Shape::Vertical, "#FF8800")
        );
        for (name, text, says) in [
            ("zom", "on", "Possible: timing, blur"),
            ("zoom.x", "1", "Possible: amount, inMs"),
            ("frame", "on", "no value `on`"),
            ("zoom.amount", "61", "0 to 60"),
            ("zoom.amount", "NaN", "0 to 60"),
            ("keys.font", "comic", "inter, barlowCondensed"),
            ("keys.hidden", "use jmp", "forward, back"),
            ("keys.moved", "jump 10", "jump 10 0 50"),
        ] {
            let error = e.set(name, text).unwrap_err();
            assert!(error.contains(says), "{error}");
        }
    }

    #[test]
    fn our_presets_are_within_the_limits() {
        for p in built_in().into_iter().chain(built_in_keys()) {
            assert!(p.built_in && !p.effects.is_plain(), "{}", p.name);
            assert_eq!(p.effects, p.effects.checked(), "{}", p.name);
        }
    }

    #[test]
    fn a_look_leaves_the_layout_alone() {
        let mut mine = Keys {
            x: 10.0,
            hidden: vec![],
            ..Keys::default()
        };
        let slant = &built_in_keys()[2];
        mine = mine.dressed(slant);
        assert!(mine.on && mine.x == 10.0 && mine.hidden.is_empty());
        assert_eq!((mine.slant, mine.font), (14.0, KeyFont::BarlowCondensed));
        let own = Preset {
            built_in: false,
            ..slant.clone()
        };
        assert_eq!(mine.dressed(&own), slant.effects.keys);
        // Every name in the list is a field.
        for name in KEY_LAYOUT {
            assert!(!json!(mine)[name].is_null(), "{name}");
        }
    }

    #[test]
    fn a_move_from_outside_is_limited() {
        let e: Effects = serde_json::from_str(
            r#"{"keys":{"style":"solid","moved":[{"action":"jump","x":1e300},{"action":"jump","x":1},{"action":"use"}]}}"#,
        )
        .unwrap();
        assert!(e.checked().keys.moved.is_empty());
    }

    #[test]
    fn plain_means_nothing_to_draw() {
        let mut e = Effects::default();
        e.zoom.amount = 50.0;
        assert!(e.is_plain());
        e.frame.shape = Shape::Vertical;
        assert!(!e.is_plain());
        e = Effects::default();
        e.keys.on = true;
        assert!(!e.is_plain());
    }
}
