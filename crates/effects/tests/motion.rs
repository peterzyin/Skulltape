//! Following the motion: blur and the frames in between.
use skulltape_effects::{film::Film, pool::Pool, time::TimeMap};
use skulltape_types::effects::{Blur, BlurMethod, Slow, Weighting};

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;

/// Smooth noise with detail of several sizes, like the walls of a map. It never repeats.
fn wall(x: f64, y: f64) -> f64 {
    let hash = |x: i64, y: i64| {
        let n = (x.wrapping_mul(0x1f12_3bb5) ^ y.wrapping_mul(0x5f35_6495)) as u32;
        let n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
        f64::from((n ^ (n >> 12)) & 1023) / 1023.0
    };
    let noise = |x: f64, y: f64| {
        let (cx, cy) = (x.floor(), y.floor());
        let ease = |f: f64| f * f * (3.0 - 2.0 * f);
        let (fx, fy) = (ease(x - cx), ease(y - cy));
        let (cx, cy) = (cx as i64, cy as i64);
        let row = |y: i64| hash(cx, y) * (1.0 - fx) + hash(cx + 1, y) * fx;
        row(cy) * (1.0 - fy) + row(cy + 1) * fy
    };
    40.0 + 80.0 * noise(x / 60.0, y / 60.0)
        + 60.0 * noise(x / 14.0, y / 14.0)
        + 40.0 * noise(x / 5.0, y / 5.0)
}

fn frame(pixel: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    (0..WIDTH * HEIGHT)
        .flat_map(|i| {
            let [r, g, b] = pixel(i % WIDTH, i / WIDTH);
            [r, g, b, 0]
        })
        .collect()
}

/// Crosshair arms 2 pixels wide in the middle, and strokes like small white text. None is the world.
fn hud(x: usize, y: usize) -> Option<[u8; 3]> {
    let (dx, dy) = (x.abs_diff(WIDTH / 2), y.abs_diff(HEIGHT / 2));
    if (dx < 2 && (5..14).contains(&dy)) || (dy < 2 && (5..14).contains(&dx)) {
        return Some([80, 255, 120]);
    }
    let stroke = text(x.wrapping_sub(900), y.wrapping_sub(600), 3);
    stroke.then_some([240, 240, 230])
}

/// "27 / 90 HP", 5 x 7 dots for each letter, and `dot` pixels for each dot.
fn text(x: usize, y: usize, dot: usize) -> bool {
    const LETTERS: [[u8; 7]; 8] = [
        [14, 17, 1, 2, 4, 8, 31],
        [31, 1, 2, 4, 8, 8, 8],
        [1, 1, 2, 4, 8, 16, 16],
        [14, 17, 17, 15, 1, 2, 12],
        [14, 17, 19, 21, 25, 17, 14],
        [0; 7],
        [17, 17, 17, 31, 17, 17, 17],
        [30, 17, 17, 30, 16, 16, 16],
    ];
    let (x, y) = (x / dot, y / dot);
    x < 6 * 8 && y < 7 && x % 6 < 5 && (LETTERS[x / 6][y] >> (4 - x % 6)) & 1 == 1
}

/// The wall moved by `shift` with the HUD over it.
fn scene(shift: f64) -> Vec<u8> {
    let whole = |x: usize, y: usize| {
        let v = wall(x as f64 + 5000.0 - shift, y as f64) as u8;
        hud(x, y).unwrap_or([v, (f64::from(v) * 0.9) as u8, (f64::from(v) * 0.7) as u8])
    };
    frame(whole)
}

fn blur(amount: f32, samples: f32) -> Blur {
    Blur {
        on: true,
        amount,
        samples,
        method: BlurMethod::Smooth,
        weighting: Weighting::Even,
    }
}

fn film(blur: Blur, slow: &Slow) -> Film {
    let time = TimeMap::new(slow, &[50.0], 400.0, None);
    Film::new((WIDTH, HEIGHT), (60.0, 60.0), time, blur, true)
}

/// Frame `n` of the finished video, drawn after all before it.
fn drawn(mut film: Film, frames: &[Vec<u8>], n: usize) -> Vec<u8> {
    let pool = Pool::new(4, || {});
    let mut out = Vec::new();
    let mut frames = frames.iter();
    for n in 0..=n {
        while !film.is_ready(n) {
            match frames.next() {
                Some(f) => film.push(f.clone()),
                None => film.end(),
            }
        }
        film.draw(n, &mut out, &pool);
    }
    out
}

fn off(a: &[u8], b: &[u8], x: usize, y: usize) -> i32 {
    let i = (y * WIDTH + x) * 4;
    (0..3)
        .map(|c| (i32::from(a[i + c]) - i32::from(b[i + c])).abs())
        .max()
        .unwrap()
}

/// Mean step from pixel to pixel along the rows: what blur takes away.
fn detail(picture: &[u8]) -> f64 {
    let at = |x: usize, y: usize| f64::from(picture[(y * WIDTH + x) * 4]);
    let places = (100..500).flat_map(|y| (100..1100).map(move |x| (x, y)));
    places
        .map(|(x, y)| (at(x + 1, y) - at(x, y)).abs())
        .sum::<f64>()
        / 400_000.0
}

/// How many pixels of the HUD are no longer what they were.
fn hud_damage(blurred: &[u8], frame: &[u8]) -> (usize, usize) {
    let places = || (0..WIDTH * HEIGHT).map(|i| (i % WIDTH, i / WIDTH));
    let all = places().filter(|(x, y)| hud(*x, *y).is_some());
    let bad = all
        .clone()
        .filter(|(x, y)| off(blurred, frame, *x, *y) > 25)
        .count();
    (bad, all.count())
}

#[test]
fn a_thin_crosshair_and_text_stay_whole_in_a_fast_pan() {
    // 40 pixels each frame, and a flick of 160 in the last step.
    for (step, last) in [(40.0, 40.0), (40.0, 160.0)] {
        let shifts = [
            0.0,
            step,
            2.0 * step,
            3.0 * step,
            3.0 * step + last,
            3.0 * step + 2.0 * last,
        ];
        let frames = shifts.map(scene);
        let at = if last > step { 4 } else { 3 };
        let out = drawn(film(blur(100.0, 16.0), &Slow::default()), &frames, at);
        let (bad, all) = hud_damage(&out, &frames[at]);
        assert!(
            bad * 50 <= all,
            "{bad} of {all} pixels of the HUD changed, steps of {last}"
        );
        let (sharp, soft) = (detail(&frames[at]), detail(&out));
        assert!(soft < sharp * 0.35, "hardly blurred: {soft} of {sharp}");
    }
}

#[test]
fn thin_letters_that_the_world_shines_through_stay_whole() {
    // Strokes of 2 pixels like the name of the place under the radar, over light and dark parts of the wall.
    let letter = |x: usize, y: usize| text(x.wrapping_sub(200), y.wrapping_sub(300), 2);
    let scene = |shift: f64| {
        frame(|x, y| {
            let at = x as f64 + 5000.0 - shift;
            let v = wall(at, y as f64) * 0.5 + 60.0 * (0.5 + 0.5 * (at / 90.0).sin());
            let own = if letter(x, y) { 0.75 } else { 0.0 };
            [150.0, 190.0, 250.0].map(|c| (v + (c - v) * own) as u8)
        })
    };
    let frames: Vec<_> = (0..8).map(|i| scene(f64::from(i) * 70.0)).collect();
    let out = drawn(film(blur(60.0, 16.0), &Slow::default()), &frames, 5);
    let places = (200..296).flat_map(|x| (300..314).map(move |y| (x, y)));
    let letters = places.filter(|(x, y)| letter(*x, *y));
    let bad = letters
        .clone()
        .filter(|(x, y)| off(&out, &frames[5], *x, *y) > 25);
    let (bad, all) = (bad.count(), letters.count());
    assert!(
        bad * 20 <= all,
        "{bad} of {all} pixels of the letters changed"
    );
}

#[test]
fn a_weapon_that_moves_slowly_keeps_a_clean_edge() {
    // Above 0 inside, in pixels from the edge. The weapon moves by 3 and 2 pixels, the wall by 60.
    let inside = |x: usize, y: usize, n: f64| {
        let (x, y) = (x as f64 + 3.0 * n, y as f64 + 2.0 * n);
        ((x - 800.0) * 0.5 + (y - 500.0) * 0.866).min(y - 380.0)
    };
    let scene = |n: f64, weapon: bool| {
        frame(|x, y| {
            let v = wall(x as f64 + 5000.0 - 60.0 * n, y as f64);
            if weapon && inside(x, y, n) > 0.0 {
                let v = wall(x as f64 + 3.0 * n, y as f64 + 2.0 * n + 900.0) * 0.3 + 20.0;
                return [v, v, v * 1.1].map(|v| v as u8);
            }
            [v, v * 0.9, v * 0.7].map(|v| v as u8)
        })
    };
    let blurred = |weapon: bool| {
        let frames: Vec<_> = (0..8).map(|n| scene(f64::from(n), weapon)).collect();
        drawn(film(blur(60.0, 16.0), &Slow::default()), &frames, 5)
    };
    let (out, world) = (blurred(true), blurred(false));
    let weapon = scene(5.0, true);
    let near = |from: f64, to: f64, right: &[u8]| {
        let places = (300..700).flat_map(|y| (200..1200).map(move |x| (x, y)));
        let places = places.filter(|(x, y)| (from..to).contains(&inside(*x, *y, 5.0)));
        let bad = places
            .clone()
            .filter(|(x, y)| off(&out, right, *x, *y) > 30);
        (bad.count(), places.count())
    };
    let (holes, all) = near(3.0, 30.0, &weapon);
    assert!(holes * 100 <= all, "{holes} of {all} pixels in the weapon");
    let (flecks, all) = near(-30.0, -4.0, &world);
    assert!(flecks * 50 <= all, "{flecks} of {all} pixels beside it");
}

#[test]
fn blur_is_as_long_as_the_shutter_is_open() {
    // An edge that moves 32 pixels a frame with half of the time open fades over 16.
    let bar = |shift: usize| {
        frame(|x, y| {
            let edge = 400 + shift;
            let v = wall(x as f64 + 5000.0 - shift as f64, y as f64) * 0.05;
            let lit = x >= edge && x < edge + 300;
            [(v + if lit { 230.0 } else { 10.0 }) as u8; 3]
        })
    };
    let frames = [0, 32, 64, 96, 128].map(bar);
    let out = drawn(film(blur(50.0, 32.0), &Slow::default()), &frames, 2);
    let at = |x: usize| f64::from(out[(360 * WIDTH + x) * 4]);
    // From a tenth to nine tenths of the light.
    let light = |v: f64| (v / 255.0).powf(2.2);
    let (low, high) = (light(15.0), light(235.0));
    let part = |x: usize| (light(at(x)) - low) / (high - low);
    let from = (400..540).find(|x| part(*x) > 0.1).unwrap();
    let to = (from..540).find(|x| part(*x) > 0.9).unwrap();
    let wide = (to - from) as f64 / 0.8;
    assert!((wide - 16.0).abs() < 3.0, "{wide} pixels wide");
    // Centered on where the edge is in the frame.
    assert!(
        ((from + to) as f64 / 2.0 - 464.0).abs() < 2.5,
        "{from} to {to}"
    );
}

#[test]
fn a_picture_that_stands_still_does_not_change() {
    let frames = [0; 4].map(|_| scene(0.0));
    let out = drawn(film(blur(100.0, 16.0), &Slow::default()), &frames, 2);
    let worst = (0..WIDTH * HEIGHT)
        .map(|i| off(&out, &frames[0], i % WIDTH, i / WIDTH))
        .max();
    assert!(worst.unwrap() <= 1);
}

#[test]
fn nothing_shines_through_a_cut() {
    let other = frame(|x, y| [0, 0, 200 + (wall(x as f64, y as f64 * 3.0) / 5.0) as u8]);
    let frames = [scene(0.0), scene(10.0), other.clone(), other];
    let out = drawn(film(blur(200.0, 16.0), &Slow::default()), &frames, 1);
    assert!(
        out.chunks(4).all(|p| p[0] > 20),
        "the next scene is in the picture"
    );
}

#[test]
fn frames_in_between_show_things_half_way() {
    let slow = Slow {
        on: true,
        speed: 50.0,
        before_ms: 1000.0,
        hold_ms: 2000.0,
        ..Slow::default()
    };
    let off_blur = Blur::default();
    let frames: Vec<_> = (0..6).map(|i| scene(f64::from(i) * 24.0)).collect();
    // At half speed every second frame lies between two of the recording.
    let out = drawn(film(off_blur, &slow), &frames, 5);
    let right = scene(2.5 * 24.0);
    let places = (0..HEIGHT)
        .step_by(3)
        .flat_map(|y| (60..WIDTH - 60).step_by(3).map(move |x| (x, y)));
    let count = places.clone().count();
    let mean = places
        .clone()
        .map(|(x, y)| f64::from(off(&out, &right, x, y)))
        .sum::<f64>()
        / count as f64;
    // The next frame shown as it is would be this far off.
    let lazy = places
        .map(|(x, y)| f64::from(off(&frames[3], &right, x, y)))
        .sum::<f64>()
        / count as f64;
    assert!(
        mean < 4.0 && mean < lazy / 5.0,
        "{mean}, and {lazy} without following"
    );
    let (bad, all) = hud_damage(&out, &right);
    assert!(bad * 50 <= all, "{bad} of {all}");
}

#[test]
fn blending_mixes_real_frames() {
    let mut e = blur(200.0, 16.0);
    e.method = BlurMethod::Blend;
    let frames = [0u8, 0, 255, 0, 0].map(|v| frame(|_, _| [v; 3]));
    let out = drawn(film(e, &Slow::default()), &frames, 2);
    // Half of the light, which is not half of the stored number.
    assert!((i32::from(out[0]) - 188).abs() < 3, "{}", out[0]);
}
