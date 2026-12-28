//! Slow motion: the map of time, and the sound along it.
use skulltape_effects::{
    moments::{fall, hold},
    sound::{retime, Sample, RATE},
    time::TimeMap,
};
use skulltape_types::effects::{Slow, SlowSound};

const FRAME: f64 = 1000.0 / 60.0;

fn slow(speed: f32) -> Slow {
    Slow {
        on: true,
        speed,
        ..Slow::default()
    }
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

#[test]
fn time_stretches_only_around_kills() {
    let e = slow(50.0);
    let map = TimeMap::new(&e, &[2000.0], 6000.0, None);
    // Half speed for the slow part, and between normal and half in the eases.
    let slowed = f64::from(e.before_ms + e.hold_ms);
    let least = slowed + 2.0 * f64::from(e.ease_ms) * 0.2;
    let most = slowed + 2.0 * f64::from(e.ease_ms) * 0.8;
    let added = map.length() - 6000.0;
    assert!(added > least && added < most, "{added}");
    let begin = 2000.0 - f64::from(e.before_ms + e.ease_ms);
    close(map.to_output(begin), begin, 0.01);
    close(map.speed_at(2000.0), 0.5, 1e-9);
    close(map.speed_at(5500.0), 1.0, 1e-9);
}

#[test]
fn both_directions_agree_and_never_run_backwards() {
    // The slow parts of the first two overlap, and one kill is outside.
    let map = TimeMap::new(
        &slow(25.0),
        &[900.0, 1300.0, 4000.0, 99_000.0],
        5000.0,
        Some(FRAME),
    );
    let mut before = -1.0;
    for i in 0..5000 {
        let u = f64::from(i);
        let t = map.to_output(u);
        assert!(t > before, "{u}");
        close(map.to_source(t), u, 1e-6);
        before = t;
    }
}

#[test]
fn frames_after_a_slow_part_are_real_ones_again() {
    let map = TimeMap::new(&slow(30.0), &[1000.0], 5000.0, Some(FRAME));
    let added = (map.length() - 5000.0) / FRAME;
    close(added, added.round(), 1e-6);
}

#[test]
fn no_kill_no_change() {
    let map = TimeMap::new(&slow(30.0), &[], 5000.0, Some(FRAME));
    assert!(map.is_plain());
    close(map.length(), 5000.0, 0.0);
    let off = Slow::default();
    assert!(TimeMap::new(&off, &[1000.0], 5000.0, None).is_plain());
}

#[test]
fn envelopes_start_and_end_at_nothing() {
    for (d, wanted) in [
        (-1.0, 0.0),
        (0.0, 0.0),
        (100.0, 1.0),
        (250.0, 1.0),
        (400.0, 0.5),
        (500.0, 0.0),
    ] {
        close(hold(d, 100.0, 200.0, 200.0), wanted, 1e-9);
    }
    for (d, wanted) in [(-1.0, 0.0), (0.0, 1.0), (50.0, 0.25), (100.0, 0.0)] {
        close(fall(d, 100.0), wanted, 1e-9);
    }
    // Without a rise it starts at once, and nothing divides by it.
    close(hold(0.0, 0.0, 0.0, 100.0), 1.0, 1e-9);
}

fn tone(seconds: f64) -> Vec<Sample> {
    (0..(seconds * RATE as f64) as usize)
        .map(|i| [0.5 * (std::f64::consts::TAU * 440.0 * i as f64 / RATE as f64).sin() as f32; 2])
        .collect()
}

/// From how often it crosses zero.
fn pitch(sound: &[Sample]) -> f64 {
    let crossed = sound
        .windows(2)
        .filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0)
        .count();
    crossed as f64 * RATE as f64 / sound.len() as f64
}

fn part(sound: &[Sample], from_ms: f64, to_ms: f64) -> &[Sample] {
    let at = |ms: f64| (ms * RATE as f64 / 1000.0) as usize;
    &sound[at(from_ms)..at(to_ms)]
}

/// A tone through a slow part around 1 s, with the place of that part in the result.
fn retimed(how: SlowSound) -> (Vec<Sample>, f64, f64) {
    let e = Slow {
        before_ms: 100.0,
        hold_ms: 500.0,
        ..slow(50.0)
    };
    let map = TimeMap::new(&e, &[1000.0], 3000.0, Some(FRAME));
    let length = (map.length() * RATE as f64 / 1000.0).round() as usize;
    let out = retime(&tone(3.0), &map, how, length);
    assert_eq!(out.len(), length);
    (out, map.to_output(920.0), map.to_output(1480.0))
}

/// No step is larger than the tone's own, give or take.
fn no_clicks(sound: &[Sample], most: f32) {
    let worst = sound
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).abs())
        .fold(0.0, f32::max);
    assert!(worst < most, "a step of {worst}");
}

#[test]
fn slowed_sound_falls_in_pitch() {
    let (out, from, to) = retimed(SlowSound::Slowed);
    close(pitch(part(&out, from, to)), 220.0, 3.0);
    close(pitch(part(&out, 0.0, 500.0)), 440.0, 3.0);
    close(pitch(&out[out.len() - RATE / 2..]), 440.0, 3.0);
    no_clicks(&out[..out.len() - 50], 0.0315);
}

#[test]
fn pitch_can_stay() {
    let (out, from, to) = retimed(SlowSound::KeepPitch);
    close(pitch(part(&out, from, to)), 440.0, 6.0);
    close(pitch(part(&out, 0.0, 500.0)), 440.0, 3.0);
    no_clicks(&out[..out.len() - 50], 0.034);
    let power =
        |s: &[Sample]| s.iter().map(|s| f64::from(s[0] * s[0])).sum::<f64>() / s.len() as f64;
    close(power(part(&out, from, to)) / 0.125, 1.0, 0.1);
}

#[test]
fn sound_with_its_pitch_stays_beside_the_picture() {
    // Short clicks, one every 100 ms, must land where the picture puts them.
    let map = TimeMap::new(&slow(50.0), &[1000.0], 3000.0, Some(FRAME));
    let mut sound = vec![[0.0f32; 2]; 3 * RATE];
    for i in 1..30 {
        sound[i * RATE / 10..][..48].fill([0.8; 2]);
    }
    let length = (map.length() * RATE as f64 / 1000.0).round() as usize;
    for how in [SlowSound::Slowed, SlowSound::KeepPitch] {
        let out = retime(&sound, &map, how, length);
        for i in 1..30 {
            let at = map.to_output(f64::from(i) * 100.0);
            let near = part(&out, at - 11.0, at + 12.0);
            let heard = near.iter().any(|s| s[0] > 0.15);
            assert!(heard, "{how:?}: nothing at {at}");
        }
    }
}

#[test]
fn slow_parts_can_be_silent() {
    let (out, from, to) = retimed(SlowSound::Mute);
    assert!(part(&out, from, to).iter().all(|s| s[0].abs() < 1e-4));
    close(pitch(part(&out, 0.0, 500.0)), 440.0, 3.0);
    no_clicks(&out[..out.len() - 50], 0.0315);
}

#[test]
fn sound_is_untouched_without_slow_motion() {
    let map = TimeMap::new(&slow(50.0), &[], 1000.0, Some(FRAME));
    let sound = tone(1.0);
    let out = retime(&sound, &map, SlowSound::Slowed, sound.len() + 10);
    assert!(out[..sound.len()] == sound[..]);
}
