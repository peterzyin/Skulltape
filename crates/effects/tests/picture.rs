//! What happens to a single frame.
use skulltape_effects::{grade, overlay::layout, picture::Painter, pool::Pool};
use skulltape_types::{effects::*, keys::*};

const WIDTH: usize = 640;
const HEIGHT: usize = 360;

type Pixel = [i32; 3];

fn picture(f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    (0..WIDTH * HEIGHT)
        .flat_map(|i| {
            let [r, g, b] = f(i % WIDTH, i / WIDTH);
            [r, g, b, 0]
        })
        .collect()
}

struct Drawn {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Drawn {
    fn at(&self, x: usize, y: usize) -> Pixel {
        let i = (y * self.width + x) * 4;
        [0, 1, 2].map(|c| i32::from(self.data[i + c]))
    }
}

/// `t` ms after a kill.
fn draw(e: &Effects, from: &[u8], t: f64, keys: Option<&KeyLog>) -> Drawn {
    let mut painter = Painter::new(&e.effective(), (WIDTH, HEIGHT), vec![1000.0], keys);
    let mut data = Vec::new();
    let at = 1000.0 + t;
    painter.draw(from, at, at, &mut data, &Pool::new(3, || {}));
    let (width, height) = painter.size();
    assert_eq!(data.len(), width * height * 4);
    Drawn {
        width,
        height,
        data,
    }
}

fn close(a: Pixel, b: Pixel, by: i32) {
    assert!(
        a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by),
        "{a:?} is not {b:?}"
    );
}

fn noise(x: usize, y: usize) -> [u8; 3] {
    let n = (x * 7919 + y * 104_729) % 251;
    [n as u8, (n * 3 % 256) as u8, (n * 7 % 256) as u8]
}

#[test]
fn nothing_on_changes_nothing() {
    let from = picture(noise);
    let out = draw(&Effects::default(), &from, 0.0, None);
    assert!(out.data == from);
}

#[test]
fn colours_follow_the_formula() {
    let e = Effects {
        colour: Colour {
            on: true,
            exposure: 0.4,
            contrast: 25.0,
            saturation: 140.0,
            temperature: 30.0,
            tint: -20.0,
            fade: 15.0,
        },
        vignette: Vignette {
            on: true,
            amount: 60.0,
            size: 70.0,
        },
        ..Effects::default()
    };
    let from = picture(noise);
    let out = draw(&e, &from, 0.0, None);
    for (x, y) in [(0, 0), (5, 200), (320, 180), (600, 20), (639, 359)] {
        let p = noise(x, y).map(|c| f32::from(c) / 255.0);
        let far = |i: usize, n: usize| (2.0 * i as f64 + 1.0) / n as f64 - 1.0;
        let r = (far(x, WIDTH).powi(2) / 2.0 + far(y, HEIGHT).powi(2) / 2.0).sqrt();
        let by = grade::vignette(&e.vignette, r) as f32;
        let right = grade::Grade::new(&e.colour)
            .apply(p)
            .map(|c| (c * by * 255.0).round() as i32);
        close(out.at(x, y), right, 1);
    }
}

#[test]
fn a_kill_flashes_and_zooms() {
    let mut e = Effects::default();
    e.flash.on = true;
    e.flash.amount = 50.0;
    e.flash.colour = "#ff0000".into();
    let grey = picture(|_, _| [100; 3]);
    close(draw(&e, &grey, 0.0, None).at(300, 200), [178, 50, 50], 1);
    close(draw(&e, &grey, -1.0, None).at(300, 200), [100; 3], 0);

    let mut e = Effects::default();
    e.zoom.on = true;
    e.zoom.amount = 25.0;
    // A white square 100 wide is 125 wide in the middle of the zoom.
    let square = picture(|x, y| {
        let inside = x.abs_diff(320) < 50 && y.abs_diff(180) < 50;
        [if inside { 255 } else { 0 }; 3]
    });
    let t = f64::from(e.zoom.in_ms + e.zoom.hold_ms / 2.0);
    let out = draw(&e, &square, t, None);
    let wide = (0..WIDTH)
        .map(|x| f64::from(out.at(x, 180)[0]) / 255.0)
        .sum::<f64>();
    assert!((wide - 99.0 * 1.25).abs() < 0.5, "{wide}");
}

#[test]
fn a_shake_never_shows_the_edge() {
    let mut e = Effects::default();
    e.shake.on = true;
    e.shake.amount = 40.0;
    let white = picture(|_, _| [255; 3]);
    let ramp = picture(|x, _| [(x * 255 / WIDTH) as u8; 3]);
    let mut moved = false;
    for t in 0..20 {
        let t = f64::from(t) * 12.0;
        let out = draw(&e, &white, t, None);
        assert!(out.data.chunks(4).all(|p| p[..3] == [255; 3]));
        moved |= (draw(&e, &ramp, t, None).at(320, 180)[0] - 127).abs() > 2;
    }
    assert!(moved);
}

#[test]
fn split_moves_red_right_and_blue_left() {
    let mut e = Effects::default();
    e.split.on = true;
    e.split.always = true;
    e.split.amount = 12.0;
    let line = picture(|x, _| [if x == 300 { 255 } else { 0 }; 3]);
    let out = draw(&e, &line, 0.0, None);
    // 12 pixels at 1080 lines are 4 here.
    close(out.at(304, 100), [255, 0, 0], 2);
    close(out.at(300, 100), [0, 255, 0], 2);
    close(out.at(296, 100), [0, 0, 255], 2);
}

#[test]
fn sharpening_keeps_flat_parts_and_lifts_edges() {
    let mut e = Effects::default();
    e.sharpen.on = true;
    e.sharpen.amount = 50.0;
    let edge = picture(|x, _| [if x < 300 { 100 } else { 160 }; 3]);
    let out = draw(&e, &edge, 0.0, None);
    close(out.at(0, 0), [100; 3], 0);
    close(out.at(600, 359), [160; 3], 0);
    // 0.75 of what a pixel differs from its mean: a third of its neighbours are 60 away.
    close(out.at(299, 50), [85; 3], 1);
    close(out.at(300, 50), [175; 3], 1);
}

#[test]
fn glow_spreads_from_bright_parts_only() {
    let mut e = Effects::default();
    e.glow.on = true;
    e.glow.amount = 100.0;
    e.glow.threshold = 50.0;
    let spot = picture(|x, y| {
        let lit = x.abs_diff(320) < 30 && y.abs_diff(180) < 30;
        [if lit { 255 } else { 60 }; 3]
    });
    for size in [0.5, 3.0, 10.0] {
        e.glow.size = size;
        let out = draw(&e, &spot, 0.0, None);
        // Just outside the spot, whose last row is 209.
        assert!(out.at(320, 211)[0] > 70, "{size}");
        close(out.at(5, 5), [60; 3], 1);
        // The same on both sides.
        close(out.at(320 - 35, 180), out.at(320 + 35, 180), 4);
    }
}

#[test]
fn shapes_keep_the_middle_and_bars_are_black() {
    let ramp = picture(|x, _| [(x / 4) as u8; 3]);
    let mut e = Effects::default();
    e.frame.bars = 20.0;
    for (shape, width) in [
        (Shape::Vertical, 202),
        (Shape::Portrait, 288),
        (Shape::Square, 360),
    ] {
        e.frame.shape = shape;
        let out = draw(&e, &ramp, 0.0, None);
        assert_eq!((out.width, out.height), (width, HEIGHT));
        close(out.at(width / 2, 180), [80; 3], 1);
        close(out.at(9, 35), [0; 3], 0);
        close(out.at(9, 324), [0; 3], 0);
        assert!(out.at(9, 36)[0] > 0 && out.at(9, 323)[0] > 0);
    }
}

fn log() -> KeyLog {
    let label = |action, label: &str| KeyLabel {
        action,
        label: label.into(),
    };
    let event = |at, action, down| KeyEvent { at, action, down };
    KeyLog {
        labels: vec![
            label(KeyAction::Forward, "W"),
            label(KeyAction::Duck, "Left Control key"),
        ],
        events: vec![
            event(1000, KeyAction::Forward, true),
            event(1010, KeyAction::Fire, true),
            event(1020, KeyAction::Fire, false),
            event(1500, KeyAction::Forward, false),
        ],
    }
}

fn keys() -> Effects {
    let keys = Keys {
        on: true,
        hidden: vec![],
        // In the upper left corner, in units of 36 pixels.
        x: 0.0,
        y: 0.0,
        size: 10.0,
        corners: 0.0,
        gap: 0.0,
        row_gap: 0.0,
        shadow: 0.0,
        fill: "#000000".into(),
        fill_opacity: 50.0,
        pressed_fill: "#ff0000".into(),
        fade_ms: 100.0,
        ..Keys::default()
    };
    Effects {
        keys,
        ..Effects::default()
    }
}

/// A place inside a key, near its upper left, in units from the key's corner.
fn inside(e: &Effects, action: KeyAction, x: f64, y: f64) -> (usize, usize) {
    let all = layout::boxes(&e.keys);
    let key = all.iter().find(|k| k.action == Some(action)).unwrap();
    (((key.x + x) * 36.0) as usize, ((key.y + y) * 36.0) as usize)
}

#[test]
fn keys_light_up_while_they_are_held() {
    let grey = picture(|_, _| [200; 3]);
    let e = keys();
    let at = |t: f64, (x, y): (usize, usize)| draw(&e, &grey, t, Some(&log())).at(x, y);
    let forward = inside(&e, KeyAction::Forward, 0.2, 0.2);
    close(at(-5.0, forward), [100; 3], 1);
    close(at(10.0, forward), [255, 0, 0], 1);
    close(at(499.0, forward), [255, 0, 0], 1);
    // Half way through the fade.
    close(at(550.0, forward), [203, 75, 75], 2);
    close(at(700.0, forward), [100; 3], 1);
    // A tap of 10 ms still shows for 90.
    close(
        at(80.0, inside(&e, KeyAction::Fire, 0.6, 0.6)),
        [255, 0, 0],
        1,
    );
    // Outside the keys nothing changes.
    close(at(10.0, (500, 300)), [200; 3], 0);
    close(at(10.0, (3, 3)), [200; 3], 0);
}

#[test]
fn an_outline_lies_inside_its_key() {
    let grey = picture(|_, _| [50; 3]);
    let mut e = keys();
    e.keys.fill_opacity = 0.0;
    e.keys.line_opacity = 100.0;
    e.keys.line_width = 10.0;
    let out = draw(&e, &grey, -5.0, Some(&log()));
    let at = |x, y| {
        let (x, y) = inside(&e, KeyAction::Reload, x, y);
        out.at(x, y)
    };
    close(at(0.3, 0.2), [50; 3], 0);
    close(at(0.5, 0.04), [255; 3], 1);
    close(at(0.04, 0.5), [255; 3], 1);
    close(at(1.05, 0.5), [50; 3], 0);
}

#[test]
fn labels_fit_in_their_keys() {
    let black = picture(|_, _| [0; 3]);
    let e = keys();
    let out = draw(&e, &black, -5.0, Some(&log()));
    // A long label shows, and leaves its margin free.
    let row = |from: f64, to: f64| {
        let (x0, y0) = inside(&e, KeyAction::Duck, from, 0.05);
        let (x1, y1) = inside(&e, KeyAction::Duck, to, 0.95);
        (y0..y1).flat_map(move |y| (x0..x1).map(move |x| (x, y)))
    };
    assert!(row(0.2, 1.05).any(|(x, y)| out.at(x, y)[0] > 100));
    assert!(row(0.0, 0.08)
        .chain(row(1.17, 1.25))
        .all(|(x, y)| out.at(x, y)[0] < 5));
}

#[test]
fn a_moved_key_leaves_the_others() {
    let grey = picture(|_, _| [200; 3]);
    let mut e = keys();
    let before = inside(&e, KeyAction::Reload, 0.2, 0.2);
    e.set("keys.moved", "reload 0 550").unwrap();
    let after = inside(&e, KeyAction::Reload, 0.2, 0.2);
    let out = draw(&e, &grey, -5.0, Some(&log()));
    close(out.at(before.0, before.1), [200; 3], 0);
    close(out.at(after.0, after.1), [100; 3], 1);
    let (x, y) = inside(&e, KeyAction::Walk, 0.1, 0.1);
    close(out.at(x, y), [100; 3], 1);
}

#[test]
fn a_shadow_and_a_glow_reach_out_of_the_keys() {
    let grey = picture(|_, _| [128; 3]);
    let mut e = keys();
    e.keys.x = 50.0;
    e.keys.y = 50.0;
    e.keys.hidden = KeyAction::ALL
        .into_iter()
        .filter(|a| *a != KeyAction::Forward)
        .collect();
    // One key of 36 pixels in the middle, and a place just above it.
    let above = |e: &Effects, t| draw(e, &grey, t, Some(&log())).at(WIDTH / 2, HEIGHT / 2 - 21);
    close(above(&e, 10.0), [128; 3], 0);
    e.keys.shadow = 100.0;
    e.keys.shadow_drop = 0.0;
    assert!(above(&e, 10.0)[0] < 110);
    e.keys.shadow = 0.0;
    e.keys.glow = 100.0;
    let lit = above(&e, 10.0);
    assert!(lit[0] > 150 && lit[1] < 110, "{lit:?}");
    close(above(&e, -5.0), [128; 3], 0);
}

#[test]
fn every_layout_fits_every_picture() {
    let black = picture(|_, _| [90; 3]);
    let every = KeyAction::ALL.to_vec();
    let only = |a| every.iter().copied().filter(|b| *b != a).collect();
    for hidden in [vec![], only(KeyAction::Fire), only(KeyAction::Duck)] {
        for shape in [Shape::Original, Shape::Vertical] {
            for (x, y, turn) in [(0.0, 0.0, 0.0), (100.0, 100.0, 45.0), (50.0, 0.0, -90.0)] {
                let mut e = keys();
                e.keys.hidden = hidden.clone();
                (e.keys.x, e.keys.y, e.keys.turn) = (x, y, turn);
                (e.keys.size, e.keys.glow, e.keys.slant) = (100.0, 100.0, 20.0);
                e.frame.shape = shape;
                let out = draw(&e, &black, 10.0, Some(&log()));
                assert!(out.data.iter().any(|p| *p > 100 || *p < 80));
            }
        }
    }
    let mut e = keys();
    e.keys.hidden = every;
    assert_eq!(draw(&e, &black, 10.0, Some(&log())).data, black);
}

/// Not a test: draws every look of ours into the file `KEYS_SHEET`, to compare with the window.
#[test]
#[ignore]
fn sheet_of_the_looks() {
    let to = std::env::var("KEYS_SHEET").unwrap();
    let ground = picture(|x, y| {
        let (x, y) = (x as f64 / WIDTH as f64, y as f64 / HEIGHT as f64);
        [
            (230.0 - 170.0 * y) as u8,
            (200.0 - 150.0 * y) as u8,
            (160.0 - 60.0 * x) as u8,
        ]
    });
    let names = [
        (KeyAction::Forward, "W"),
        (KeyAction::Left, "A"),
        (KeyAction::Back, "S"),
        (KeyAction::Right, "D"),
        (KeyAction::Walk, "Shift"),
        (KeyAction::Duck, "Ctrl"),
        (KeyAction::Jump, "Space"),
        (KeyAction::Use, "E"),
        (KeyAction::Reload, "R"),
        (KeyAction::Fire, "Mouse 1"),
        (KeyAction::AltFire, "Mouse 2"),
    ];
    let mut log = log();
    log.labels = names
        .map(|(action, label)| KeyLabel {
            action,
            label: label.into(),
        })
        .to_vec();
    let mut all = Vec::new();
    for (i, p) in built_in_keys().into_iter().enumerate() {
        let mut e = p.effects;
        e.keys.size = 17.0;
        e.keys.y = 50.0;
        if i % 2 == 1 {
            e.keys.turn = -8.0;
            e.keys.hidden = vec![];
            e.set("keys.moved", "reload 20 -15 40").unwrap();
        }
        all.extend(draw(&e, &ground, 25.0, Some(&log)).data);
    }
    std::fs::write(to, all).unwrap();
}
