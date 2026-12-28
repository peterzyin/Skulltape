//! Writes sample values of every formula that the window draws live, so that its TypeScript copy can be
//! checked against this crate. Where a sample has effects, only the values that differ from the defaults are
//! given; they are already `effective`.
use serde_json::{json, Value};
use skulltape_effects::{
    grade, moments,
    overlay::{
        keycap,
        layout::{self, Presses},
    },
    time::TimeMap,
    Moment,
};
use skulltape_types::Span;

/// Six decimals are plenty to compare with, and keep the file readable.
fn n(v: f64) -> Value {
    // Adding zero turns -0 into 0.
    json!((v * 1e6).round() / 1e6 + 0.0)
}

fn read<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

const TIMES: [f64; 14] = [
    -10.0, 0.0, 20.0, 60.0, 80.0, 100.0, 140.0, 200.0, 300.0, 400.0, 480.0, 490.0, 700.0, 2000.0,
];

fn envelopes() -> Value {
    let mut hold = Vec::new();
    for [rise, stay, out] in [[80.0, 60.0, 350.0], [0.0, 0.0, 300.0], [100.0, 0.0, 0.0]] {
        for d in TIMES {
            hold.push(json!({ "d": d, "in": rise, "hold": stay, "out": out,
                "result": n(moments::hold(d, rise, stay, out)) }));
        }
    }
    let fall: Vec<_> = TIMES
        .iter()
        .map(|&d| json!({ "d": d, "length": 300, "result": n(moments::fall(d, 300.0)) }))
        .collect();
    json!({ "hold": hold, "fall": fall })
}

/// `kills` and `t` are in the finished video, in ms; `height` is the finished picture's.
fn at_kills() -> Value {
    let kills = [1000.0, 1250.0];
    let times = [
        990.0, 1000.0, 1040.0, 1100.0, 1240.0, 1260.0, 1400.0, 1900.0,
    ];
    let mut out = json!({ "zoom": [], "shake": [], "split": [], "flash": [] });
    let mut add = |key: &str, effects: &Value, t: f64, height: f64, result: Value| {
        out[key].as_array_mut().unwrap().push(json!({
            "effects": { key: effects }, "kills": kills, "t": t, "height": height, "result": result,
        }));
    };
    for t in times {
        for e in [
            json!({}),
            json!({ "amount": 40, "inMs": 200, "holdMs": 0, "outMs": 600 }),
        ] {
            let scale = moments::zoom(&read(&e), &kills, t);
            add("zoom", &e, t, 1080.0, n(scale));
        }
        for (e, height) in [
            (json!({}), 1080.0),
            (json!({ "amount": 30, "speed": 7 }), 540.0),
        ] {
            let s = moments::shake(&read(&e), &kills, t, height);
            let result = json!({ "x": n(s.x), "y": n(s.y), "scale": n(s.scale) });
            add("shake", &e, t, height, result);
        }
        for (e, height) in [(json!({}), 1080.0), (json!({ "always": true }), 720.0)] {
            let shift = moments::split(&read(&e), &kills, t, height);
            add("split", &e, t, height, n(shift));
        }
        let e = json!({});
        add(
            "flash",
            &e,
            t,
            1080.0,
            n(moments::flash(&read(&e), &kills, t)),
        );
    }
    out
}

fn chosen_kills() -> Value {
    let kills = [(500, true), (3000, false), (9000, true), (6000, false)];
    let list = kills.map(|(at_ms, headshot)| Moment { at_ms, headshot });
    let clip = Span {
        start_ms: 1000,
        end_ms: 8000,
    };
    let mut out = Vec::new();
    for (on_kills, offset, clip) in [
        ("all", 0, clip),
        ("all", -120, clip),
        ("headshots", 0, clip),
        ("last", 40, clip),
        (
            "headshots",
            0,
            Span {
                start_ms: 0,
                end_ms: 9000,
            },
        ),
        (
            "last",
            0,
            Span {
                start_ms: 0,
                end_ms: 400,
            },
        ),
    ] {
        let timing = json!({ "onKills": on_kills, "offsetMs": offset });
        out.push(json!({
            "effects": { "timing": timing },
            "kills": kills.map(|(at, headshot)| json!({ "atMs": at, "headshot": headshot })),
            "clip": clip,
            "result": moments::chosen(&read(&timing), &list, clip),
        }));
    }
    json!(out)
}

fn colour() -> Value {
    let inputs = [
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0],
        [0.5, 0.5, 0.5],
        [0.8, 0.3, 0.1],
        [0.1, 0.4, 0.9],
        [0.2, 0.25, 0.15],
    ];
    let mut out = Vec::new();
    for e in [
        json!({}),
        json!({ "exposure": 0.5 }),
        json!({ "contrast": 30 }),
        json!({ "saturation": 0 }),
        json!({ "saturation": 160 }),
        json!({ "temperature": 40, "tint": -30 }),
        json!({ "fade": 50 }),
        json!({ "exposure": -0.4, "contrast": 20, "saturation": 130, "temperature": -25, "tint": 15, "fade": 20 }),
    ] {
        let grade = grade::Grade::new(&read(&e));
        for rgb in inputs {
            let result = grade.apply(rgb.map(|c: f64| c as f32));
            out.push(json!({ "effects": { "colour": e }, "rgb": rgb,
                "result": result.map(|c| n(f64::from(c))) }));
        }
    }
    json!(out)
}

fn vignette() -> Value {
    let mut out = Vec::new();
    for e in [
        json!({}),
        json!({ "amount": 80, "size": 100 }),
        json!({ "amount": 60, "size": 0 }),
    ] {
        for r in [0.0, 0.3, 0.5, 0.7, 0.9, 0.97, 1.0] {
            let result = n(grade::vignette(&read(&e), r));
            out.push(json!({ "effects": { "vignette": e }, "r": r, "result": result }));
        }
    }
    json!(out)
}

fn shapes() -> Value {
    let mut out = Vec::new();
    for shape in ["original", "vertical", "portrait", "square"] {
        for (width, height) in [
            (1920, 1080),
            (1440, 1080),
            (1280, 960),
            (2560, 1440),
            (854, 480),
        ] {
            let (x, w, h) = grade::crop(read(&json!(shape)), width, height);
            out.push(json!({ "shape": shape, "width": width, "height": height,
                "result": { "x": x, "width": w, "height": h } }));
        }
    }
    let bars: Vec<_> = [0.0, 10.0, 24.0, 33.0]
        .iter()
        .map(|&b| json!({ "bars": b, "height": 1080, "result": grade::bar(b, 1080) }))
        .collect();
    json!({ "crop": out, "bar": bars })
}

fn slow() -> Value {
    let kills = [1000.0, 1800.0];
    let mut out = Vec::new();
    for e in [
        json!({ "on": true }),
        json!({ "on": true, "speed": 25, "easeMs": 0 }),
    ] {
        let map = TimeMap::new(&read(&e), &kills, 4000.0, None);
        for u in [0.0, 650.0, 800.0, 1000.0, 1400.0, 2000.0, 2300.0, 4000.0] {
            out.push(json!({ "effects": { "slow": e }, "kills": kills, "u": u,
                "result": { "speed": n(map.speed_at(u)), "t": (map.to_output(u) * 10.0).round() / 10.0 } }));
        }
    }
    json!(out)
}

fn keys() -> Value {
    let event = |at, action, down| json!({ "at": at, "action": action, "down": down });
    let log = json!({ "labels": [], "events": [
        event(10_000, "forward", true),
        event(10_020, "fire", true),
        event(10_030, "fire", false),
        event(10_200, "forward", true),
        event(10_400, "forward", false),
        event(10_440, "forward", true),
        event(10_500, "reload", false),
        event(10_600, "forward", false),
        event(10_700, "jump", true),
    ] });
    let mut lit = Vec::new();
    for e in [
        json!({}),
        json!({ "fadeMs": 0 }),
        json!({ "fadeMs": 200, "offsetMs": 50 }),
    ] {
        let presses = Presses::new(&read(&e), &read(&log));
        for (action, times) in [
            (
                "forward",
                &[9990, 10_000, 10_300, 10_399, 10_420, 10_445, 10_640, 10_900][..],
            ),
            ("fire", &[10_019, 10_025, 10_100, 10_130, 10_175, 10_250]),
            ("reload", &[10_490, 10_510]),
            ("jump", &[10_690, 10_750, 60_000]),
        ] {
            for &at in times {
                let level = presses.level(read(&json!(action)), f64::from(at));
                lit.push(
                    json!({ "effects": { "keys": e }, "action": action, "at": at,
                    "result": n(level) }),
                );
            }
        }
    }
    let mut placed = Vec::new();
    for (width, height) in [(1920, 1080), (608, 1080), (1280, 720)] {
        for e in [
            json!({}),
            json!({ "x": 0, "y": 100, "mouse": "keys", "topOffset": -12.5, "bottomOffset": 30 }),
            json!({ "hidden": ["walk", "duck", "altFire"], "size": 20, "turn": 30, "x": 97 }),
            json!({ "hidden": [], "fillOpacity": 0, "size": 3 }),
            json!({ "moved": [{ "action": "jump", "x": 10, "y": 25, "w": -40 }, { "action": "fire", "x": 60, "y": -20 }] }),
        ] {
            let e_ = read(&e);
            let boxes = layout::boxes(&e_);
            let b = layout::block(&e_, &boxes, width, height).unwrap();
            let boxes: Vec<_> = boxes
                .iter()
                .map(|k| json!([k.action, n(k.x), n(k.y), n(k.w), n(k.h)]))
                .collect();
            placed.push(
                json!({ "effects": { "keys": e }, "width": width, "height": height,
                "result": { "x": n(b.x), "y": n(b.y), "unit": n(b.unit), "width": n(b.width),
                    "height": n(b.height), "boxes": boxes } }),
            );
        }
    }
    let mut paints = Vec::new();
    for preset in skulltape_types::effects::built_in_keys() {
        let mut e = preset.effects.keys;
        (e.slant, e.grow) = (e.slant + 10.0, 20.0);
        for i in [0, 4, 6] {
            for level in [0.0, 0.4, 1.0] {
                let k = layout::boxes(&e)[i];
                let list: Vec<_> = keycap::paints(&e, &k, "Ab", level, &keycap::fonts(&e))
                    .iter()
                    .map(|p| {
                        let [r, g, b] = p.colour.map(|c| n(f64::from(c)));
                        json!([r, g, b, n(f64::from(p.opacity)), n(p.blur)])
                    })
                    .collect();
                let place = keycap::placed(&e, &k, level).0.map(n);
                paints.push(json!({ "effects": { "keys": e }, "key": i, "level": level,
                    "result": { "place": place, "paints": list } }));
            }
        }
    }
    json!({ "log": log, "lit": lit, "block": placed, "paints": paints })
}

#[test]
fn write_samples_for_the_window() {
    let samples = json!({
        "about": "Written by crates/effects/tests/samples.rs. Inputs and results of the formulas in \
            docs/EFFECTS.md. `effects` holds only what differs from the defaults and is already effective. \
            Times are ms. In `kills.chosen`, results are offsets in the file; elsewhere `kills` and `t` are \
            in the finished video, and in `slow` `kills` and `u` are in the recording. In `keys.block`, x and \
            y are the middle in pixels, and `boxes` hold action, x, y, width and height in units. In \
            `keys.paints`, `key` is the place in that list, and each paint is colour, opacity and blur.",
        "envelopes": envelopes(),
        "kills": { "chosen": chosen_kills() },
        "atKills": at_kills(),
        "colour": colour(),
        "vignette": vignette(),
        "frame": shapes(),
        "slow": slow(),
        "keys": keys(),
    });
    // One sample per line: a changed formula then shows as a readable change.
    let mut text = String::new();
    write(&samples, 0, &mut text);
    text.push('\n');
    let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/effects");
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(to.join("samples.json"), text).unwrap();
}

/// Objects and lists of samples on lines of their own, each sample on one.
fn write(v: &Value, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth + 1);
    let end = "  ".repeat(depth);
    match v {
        Value::Object(map)
            if depth < 2 || map.values().any(is_list) && !map.contains_key("result") =>
        {
            out.push_str("{\n");
            for (i, (k, v)) in map.iter().enumerate() {
                out.push_str(&format!("{pad}{}: ", json!(k)));
                write(v, depth + 1, out);
                out.push_str(if i + 1 < map.len() { ",\n" } else { "\n" });
            }
            out.push_str(&format!("{end}}}"));
        }
        v if is_list(v) => {
            let list = v.as_array().unwrap();
            out.push_str("[\n");
            for (i, v) in list.iter().enumerate() {
                out.push_str(&format!("{pad}{v}"));
                out.push_str(if i + 1 < list.len() { ",\n" } else { "\n" });
            }
            out.push_str(&format!("{end}]"));
        }
        v => out.push_str(&v.to_string()),
    }
}

fn is_list(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|l| l.first().is_some_and(Value::is_object))
}
