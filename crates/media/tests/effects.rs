//! Exports with effects, through FFmpeg and back, of a small synthetic round with a kill 1.5 s in.
mod common;

use common::{run, tools, Temp};
use skulltape_media::*;
use skulltape_types::{effects::*, keys::*, *};
use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

const WIDTH: usize = 640;
const HEIGHT: usize = 360;
const KILL: u64 = 1500;
/// Wall clock of the first frame.
const STARTED: u64 = 1_700_000_000_000;

/// 3 s of a grey picture whose brightness is 40 plus the number of the frame, so that a frame says which one
/// it is, with a bright square in the middle and a lamp on the right that goes on at the kill. The game track beeps for 50 ms at the kill, over a quiet tone.
fn make(name: &str, fps: u32, tracks: usize) -> PathBuf {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.mp4"));
    let picture = format!(
        "color=black:s={WIDTH}x{HEIGHT}:r={fps}:d=3,format=gray,\
         geq=lum='if(lt(abs(X-320),40)*lt(abs(Y-180),40),250,\
         if(lt(abs(X-560),20)*lt(abs(Y-180),20),if(gte(T,1.4999),250,10),40+floor(N*60/{fps})))',format=yuvj420p"
    );
    let sound =
        "aevalsrc='0.05*sin(2*PI*440*t)+0.7*sin(2*PI*1000*t)*between(t,1.5,1.55)':s=48000:d=3";
    let mut args = vec![
        "-v", "error", "-y", "-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i", sound,
    ];
    args.extend(["-map", "0:v"]);
    args.extend(vec!["-map"; tracks].into_iter().flat_map(|m| [m, "1:a"]));
    args.extend("-c:v libx264 -preset ultrafast -crf 10 -g 60 -vf scale=out_color_matrix=bt709:out_range=tv,format=yuv420p -c:a aac -ac 2".split(' '));
    args.push(file.to_str().unwrap());
    run(&tools().ffmpeg, &args);
    file
}

/// 60 fps with the four tracks of a recording.
fn source() -> &'static Path {
    static SOURCE: OnceLock<PathBuf> = OnceLock::new();
    SOURCE.get_or_init(|| make("effects-60", 60, 4))
}

struct Case<'a> {
    from: &'a Path,
    trim: Option<Span>,
    keys: Option<&'a KeyLog>,
    limit_mb: Option<u32>,
}

impl Default for Case<'_> {
    fn default() -> Self {
        Self {
            from: source(),
            trim: None,
            keys: None,
            limit_mb: None,
        }
    }
}

struct Made {
    probe: Probe,
    /// Brightness-like red, green and blue of every frame, packed.
    frames: Vec<Vec<u8>>,
    /// Mono.
    sound: Vec<f32>,
}

impl Made {
    fn at(&self, frame: usize, x: usize, y: usize) -> [i32; 3] {
        let i = (y * self.probe.width as usize + x) * 3;
        [0, 1, 2].map(|c| i32::from(self.frames[frame][i + c]))
    }

    /// The number of the source frame that a frame shows, read from a corner.
    fn number(&self, frame: usize) -> f64 {
        f64::from(self.at(frame, 100, 60)[1]) - 40.0
    }

    /// When the beep starts, in ms.
    fn beep(&self) -> f64 {
        let i = self
            .sound
            .iter()
            .position(|s| s.abs() > 0.3)
            .expect("no beep");
        i as f64 / 48.0
    }
}

/// Every frame as red, green and blue, `size` bytes each.
fn pictures(file: &Path, size: usize) -> Vec<Vec<u8>> {
    let mut args = vec!["-v", "error", "-i", file.to_str().unwrap()];
    args.extend("-map 0:v -fps_mode passthrough -f rawvideo -pix_fmt rgb24 -".split(' '));
    let raw = run(&tools().ffmpeg, &args);
    raw.chunks(size).map(<[u8]>::to_vec).collect()
}

fn export(name: &str, e: &Effects, case: Case) -> Made {
    let dir = Temp::new(name);
    let to = dir.0.join("out.mp4");
    let never = AtomicBool::new(false);
    let mix = default_mix();
    let export = Export {
        from: case.from,
        to: &to,
        trim: case.trim,
        mix: &mix,
        cancel: &never,
    };
    let kills = [Moment {
        at_ms: KILL,
        headshot: true,
    }];
    let look = Look {
        effects: e,
        kills: &kills,
        keys: case.keys,
        started_at: STARTED,
    };
    let mut last = 0.0;
    let mut progress = |p: f32| {
        assert!(
            (last..=1.0).contains(&p),
            "progress went from {last} to {p}"
        );
        last = p;
    };
    export_effects(&tools(), &export, &look, case.limit_mb, &mut progress).unwrap();
    assert_eq!(last, 1.0);
    assert_eq!(dir.files().len(), 1, "something was left behind");
    if let Some(mb) = case.limit_mb {
        assert!(fs::metadata(&to).unwrap().len() <= u64::from(mb) * 1024 * 1024);
    }

    let probe = probe(&tools(), &to).unwrap();
    let file = to.to_str().unwrap();
    let size = probe.width as usize * probe.height as usize * 3;
    let sound = run(
        &tools().ffmpeg,
        &[
            "-v", "error", "-i", file, "-map", "0:a", "-ac", "1", "-f", "f32le", "-",
        ],
    );
    Made {
        frames: pictures(&to, size),
        sound: sound
            .as_chunks()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
        probe,
    }
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

/// Picture and sound end together.
fn same_length(made: &Made, ms: f64) {
    close(made.probe.duration_ms as f64, ms, 25.0);
    close(made.sound.len() as f64 / 48.0, ms, 25.0);
}

#[test]
fn picture_effects_start_at_the_kill() {
    let mut e = Effects::default();
    e.flash.on = true;
    e.flash.amount = 80.0;
    e.zoom.on = true;
    e.zoom.amount = 30.0;
    let made = export("kill", &e, Case::default());
    assert_eq!(made.frames.len(), 180);
    same_length(&made, 3000.0);
    // Frame for frame the source, up to the kill.
    for n in [0, 30, 89] {
        close(made.number(n), n as f64, 2.0);
    }
    assert!(made.number(90) > 90.0 + 80.0, "no flash");
    close(made.number(170), 170.0, 2.0);
    // The square is 80 wide, and larger in the zoom.
    let wide = |n: usize| (0..WIDTH).filter(|x| made.at(n, *x, 180)[1] > 245).count() as f64;
    close(wide(80), 80.0, 3.0);
    assert!(wide(100) > 90.0, "{}", wide(100));
    close(made.beep(), 1500.0, 12.0);
}

#[test]
fn a_trim_is_exact_and_moves_the_kill() {
    let mut e = Effects::default();
    e.flash.on = true;
    e.flash.amount = 80.0;
    let trim = Some(Span {
        start_ms: 1000,
        end_ms: 2000,
    });
    let made = export(
        "trim",
        &e,
        Case {
            trim,
            ..Case::default()
        },
    );
    assert_eq!(made.frames.len(), 60);
    same_length(&made, 1000.0);
    close(made.number(0), 60.0, 2.0);
    close(made.number(29), 89.0, 2.0);
    assert!(made.number(30) > 150.0);
    close(made.beep(), 500.0, 12.0);
}

#[test]
fn slow_motion_keeps_sound_and_picture_together() {
    let mut beeps = Vec::new();
    for (sound, smooth) in [(SlowSound::Slowed, true), (SlowSound::KeepPitch, false)] {
        let mut e = Effects::default();
        e.slow.on = true;
        e.slow.speed = 40.0;
        e.slow.sound = sound;
        e.slow.smooth = smooth;
        let made = export(&format!("slow-{smooth}"), &e, Case::default());
        let length = made.frames.len() as f64 / 0.06;
        assert!(length > 3300.0, "{length}");
        same_length(&made, length);
        // The lamp goes on when the beep comes. A frame of the recording lasts 42 ms at this speed.
        let lit = (0..made.frames.len())
            .position(|n| made.at(n, 560, 180)[1] > 128)
            .unwrap();
        close(lit as f64 / 0.06, made.beep(), 25.0);
        beeps.push(made.beep());
        // It never goes back, and it ends with the last frame.
        let numbers: Vec<f64> = (0..made.frames.len()).map(|n| made.number(n)).collect();
        assert!(numbers.windows(2).all(|w| w[1] >= w[0] - 1.5));
        close(numbers[numbers.len() - 1], 179.0, 2.5);
    }
    close(beeps[0], beeps[1], 10.0);
}

#[test]
fn muted_slow_motion_is_silent_at_the_kill() {
    let mut e = Effects::default();
    e.slow.on = true;
    e.slow.sound = SlowSound::Mute;
    let made = export("mute", &e, Case::default());
    assert!(
        made.sound.iter().all(|s| s.abs() < 0.2),
        "the beep is there"
    );
}

#[test]
fn both_kinds_of_blur_go_through() {
    for method in [BlurMethod::Smooth, BlurMethod::Blend] {
        let mut e = Effects::default();
        e.blur.on = true;
        e.blur.amount = 100.0;
        e.blur.method = method;
        let made = export(&format!("blur-{method:?}"), &e, Case::default());
        assert_eq!(made.frames.len(), 180);
        close(made.number(60), 60.0, 2.5);
        close(f64::from(made.at(60, 320, 180)[1]), 250.0, 3.0);
        close(made.beep(), 1500.0, 12.0);
    }
}

#[test]
fn faster_recordings_come_out_at_60() {
    let from = make("effects-120", 120, 4);
    let mut e = Effects::default();
    e.blur.on = true;
    let made = export(
        "fast",
        &e,
        Case {
            from: &from,
            ..Case::default()
        },
    );
    assert_eq!(made.frames.len(), 180);
    same_length(&made, 3000.0);
    close(made.number(100), 100.0, 2.5);

    let from = make("effects-30", 30, 4);
    let mut e = Effects::default();
    e.vignette.on = true;
    let made = export(
        "calm",
        &e,
        Case {
            from: &from,
            ..Case::default()
        },
    );
    assert_eq!(made.frames.len(), 90);
}

#[test]
fn shapes_fit_under_a_size_limit() {
    let mut e = Effects::default();
    e.frame.shape = Shape::Vertical;
    e.frame.bars = 10.0;
    e.zoom.on = true;
    let made = export(
        "limit",
        &e,
        Case {
            limit_mb: Some(1),
            ..Case::default()
        },
    );
    same_length(&made, 3000.0);
    let (width, height) = (f64::from(made.probe.width), f64::from(made.probe.height));
    close(width / height, 9.0 / 16.0, 0.02);
    let (width, height) = (width as usize, height as usize);
    // The square from the middle, and black above and below.
    assert!(made.at(60, width / 2, height / 2)[1] > 240);
    assert!(made.at(60, width / 2, 4)[1] < 4);
    close(made.beep(), 1500.0, 12.0);
}

/// The frames of the parts `wanted`, by the number of the part.
fn parts(
    name: &str,
    from: &Path,
    e: &Effects,
    wanted: Range<usize>,
) -> (MotionPlan, Vec<Vec<Vec<u8>>>) {
    let kills = [Moment {
        at_ms: KILL,
        headshot: true,
    }];
    let dir = Temp::new(name);
    let never = AtomicBool::new(false);
    let plan = MotionPlan::new(&tools(), from, e, &kills, None, 181).unwrap();
    let to = |p: &Part| dir.0.join(format!("{}.h264", p.key));
    let mut heard = Vec::new();
    let mut done = |p: &Part| {
        heard.push(p.key.clone());
        true
    };
    plan.render(&tools(), wanted.clone(), &to, &never, &mut done)
        .unwrap();
    let frames = plan.parts[wanted.clone()].iter().map(|p| {
        let frames = pictures(&to(p), 320 * 180 * 3);
        assert_eq!(frames.len(), p.times.len(), "one frame for each time");
        frames
    });
    let frames = frames.collect();
    assert_eq!(heard.len(), wanted.len());
    assert_eq!(dir.files().len(), wanted.len(), "something was left behind");
    (plan, frames)
}

/// Which frame of the source a small frame shows.
fn number(frame: &[u8]) -> f64 {
    f64::from(frame[(30 * 320 + 50) * 3 + 1]) - 40.0
}

#[test]
fn the_player_gets_the_blur_in_parts() {
    let mut e = Effects::default();
    e.blur.on = true;
    // Drawn by the player itself.
    e.colour.on = true;
    e.colour.saturation = 0.0;
    let (plan, all) = parts("parts", source(), &e, 0..3);
    assert_eq!(plan.parts.len(), 3);
    for (i, part) in plan.parts.iter().enumerate() {
        assert_eq!(part.span, (i as f64 * 1000.0, (i + 1) as f64 * 1000.0));
        assert_eq!(part.times.len(), 60);
        for (time, frame) in part.times.iter().zip(&all[i]) {
            // Against the first one, which can only be the beginning: colours come back one darker.
            close(number(frame) - number(&all[0][0]), time * 0.06, 1.01);
        }
    }
    // Started in the middle, a part is the same as in a row, but for what the encoder does to it.
    let (_, alone) = parts("alone", source(), &e, 1..2);
    for (a, b) in alone[0].iter().zip(&all[1]) {
        close(number(a), number(b), 0.0);
        let far = a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 12);
        assert!(far.count() < 200);
    }
}

#[test]
fn slow_motion_only_renews_its_own_parts() {
    let mut e = Effects::default();
    e.blur.on = true;
    let from = source();
    let keys = |e: &Effects| {
        let (plan, _) = parts("names", from, e, 0..0);
        plan.parts.into_iter().map(|p| p.key).collect::<Vec<_>>()
    };
    let plain = keys(&e);
    assert_eq!(plain, keys(&e));
    e.colour.on = true;
    assert_eq!(plain, keys(&e), "the player draws the colours");
    e.slow.on = true;
    e.slow.before_ms = 100.0;
    e.slow.hold_ms = 100.0;
    e.slow.ease_ms = 100.0;
    for pair in parts("spans", from, &e, 0..0).0.parts.windows(2) {
        assert_eq!(pair[0].span.1, pair[1].span.0, "a gap between two parts");
    }
    let slowed = keys(&e);
    assert_eq!((&plain[0], &plain[2]), (&slowed[0], &slowed[2]));
    assert_ne!(plain[1], slowed[1]);
    e.blur.amount += 10.0;
    assert!(keys(&e).iter().all(|k| !slowed.contains(k)));
}

#[test]
fn slow_motion_alone_only_makes_the_missing_frames() {
    let mut e = Effects::default();
    e.slow.on = true;
    e.slow.speed = 25.0;
    e.slow.before_ms = 100.0;
    e.slow.hold_ms = 100.0;
    e.slow.ease_ms = 0.0;
    let (plan, frames) = parts("slow", source(), &e, 0..1);
    let [part] = &plan.parts[..] else {
        panic!("{} parts", plan.parts.len());
    };
    assert_eq!(part.span, (1000.0, 2000.0));
    // 200 ms take four times as long.
    close(part.times.len() as f64, 60.0 + 36.0, 1.0);
    assert!(part.times.is_sorted());
    for (time, frame) in part.times.iter().zip(&frames[0]) {
        close(number(frame), time * 0.06, 2.5);
    }
    e.slow.smooth = false;
    assert!(parts("rough", source(), &e, 0..0).0.parts.is_empty());
}

#[test]
fn keys_are_drawn_by_the_wall_clock() {
    let log = KeyLog {
        labels: vec![],
        events: [(2000, true), (2500, false)]
            .map(|(at, down)| KeyEvent {
                at: STARTED + at,
                action: KeyAction::Fire,
                down,
            })
            .to_vec(),
    };
    let mut e = Effects::default();
    e.keys.on = true;
    // Only the mouse, in the upper left corner.
    e.keys.hidden = KeyAction::ALL[..9].to_vec();
    assert!(!e.keys.hidden.contains(&KeyAction::Fire));
    e.keys.pressed_fill = "#ff0000".into();
    e.keys.size = 10.0;
    (e.keys.x, e.keys.y) = (0.0, 0.0);
    let trim = Some(Span {
        start_ms: 1000,
        end_ms: 3000,
    });
    let made = export(
        "keys",
        &e,
        Case {
            keys: Some(&log),
            trim,
            ..Case::default()
        },
    );
    let red = |n: usize| made.at(n, 22, 28)[0] > 200 && made.at(n, 22, 28)[1] < 60;
    assert!(!red(58) && red(62) && red(88) && !red(110));
    // Without a key log nothing is drawn.
    let made = export("no-keys", &e, Case::default());
    close(f64::from(made.at(30, 22, 28)[1]), 70.0, 2.0);
}

#[test]
fn a_file_without_the_wanted_tracks_is_silent() {
    let from = make("effects-one-track", 60, 1);
    let mut e = Effects::default();
    e.vignette.on = true;
    let made = export(
        "silent",
        &e,
        Case {
            from: &from,
            ..Case::default()
        },
    );
    same_length(&made, 3000.0);
}

#[test]
fn cancelling_stops_at_once_and_leaves_nothing() {
    let dir = Temp::new("cancel");
    let to = dir.0.join("out.mp4");
    let stop = AtomicBool::new(false);
    let mix = default_mix();
    let mut e = Effects::default();
    e.blur.on = true;
    let export = Export {
        from: source(),
        to: &to,
        trim: None,
        mix: &mix,
        cancel: &stop,
    };
    let look = Look {
        effects: &e,
        kills: &[],
        keys: None,
        started_at: 0,
    };
    let asked = thread::scope(|s| {
        let work = s.spawn(|| export_effects(&tools(), &export, &look, None, &mut |_| {}));
        thread::sleep(Duration::from_millis(700));
        let asked = Instant::now();
        stop.store(true, Ordering::Relaxed);
        let err = work.join().unwrap().unwrap_err();
        assert_eq!(err.to_string(), "cancelled");
        asked.elapsed()
    });
    // It takes a fraction of a second, but not on a PC that is busy.
    assert!(asked < Duration::from_secs(6), "{asked:?}");
    assert_eq!(dir.files().len(), 0);
}

#[test]
fn problems_are_told_plainly() {
    let dir = Temp::new("bad");
    let never = AtomicBool::new(false);
    let mix = default_mix();
    let e = Effects::default();
    let look = Look {
        effects: &e,
        kills: &[],
        keys: None,
        started_at: 0,
    };
    let try_with = |from: &Path, to: &Path, start_ms| {
        let export = Export {
            from,
            to,
            trim: Some(Span {
                start_ms,
                end_ms: start_ms + 500,
            }),
            mix: &mix,
            cancel: &never,
        };
        let done = export_effects(&tools(), &export, &look, None, &mut |_| {});
        done.unwrap_err().to_string()
    };
    let out = dir.0.join("out.mp4");
    assert_eq!(
        try_with(source(), &out, 5000),
        "the trim is outside the video"
    );
    assert!(try_with(Path::new("missing.mp4"), &out, 0).contains("missing.mp4"));
    // The encoder's own words when it cannot write.
    let err = try_with(source(), &dir.0.join("no folder/out.mp4"), 0);
    assert!(err.starts_with("ffmpeg: "), "{err}");
    assert_eq!(dir.files().len(), 0);
}
