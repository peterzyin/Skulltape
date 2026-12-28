//! Several clips in one file: made-up clips whose frames say which one they are, with a beep and a lamp that
//! come at the same moment.
mod common;

use common::{run, tools, Temp};
use skulltape_media::*;
use skulltape_types::{effects::*, *};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

const FRAME: f64 = 1000.0 / 60.0;

/// 3 s of grey whose brightness is 40 plus the number of the 60th of a second, with a lamp on the right that
/// goes on at 1.5 s, when a beep of 50 ms comes over a quiet tone.
fn make(name: &str, (width, height): (u32, u32), fps: u32) -> PathBuf {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("montage-{name}.mp4"));
    let picture = format!(
        "color=black:s={width}x{height}:r={fps}:d=3,format=gray,geq=lum='if(gt(X,W*0.9),\
         if(gte(T,1.4999),250,10),40+floor(N*60/{fps}))',format=yuvj420p"
    );
    let sound =
        "aevalsrc='0.05*sin(2*PI*440*t)+0.7*sin(2*PI*1000*t)*between(t,1.5,1.55)':s=48000:d=3";
    let mut args = vec![
        "-v", "error", "-y", "-f", "lavfi", "-i", &picture, "-f", "lavfi", "-i", sound,
    ];
    args.extend("-map 0:v -map 1:a -map 1:a -map 1:a -map 1:a".split(' '));
    args.extend("-c:v libx264 -preset ultrafast -crf 10 -g 60 -vf scale=out_color_matrix=bt709:out_range=tv,format=yuv420p -c:a aac -ac 2".split(' '));
    args.push(file.to_str().unwrap());
    run(&tools().ffmpeg, &args);
    file
}

/// 640 x 360 at 60 fps.
fn source() -> &'static Path {
    static SOURCE: OnceLock<PathBuf> = OnceLock::new();
    SOURCE.get_or_init(|| make("60", (640, 360), 60))
}

/// Only the game's sound: the others are the same.
fn game() -> Vec<TrackMix> {
    let mut mix = default_mix();
    mix.iter_mut().for_each(|m| m.on = m.track == Track::Game);
    mix
}

fn span(start_ms: u64, end_ms: u64) -> Option<Span> {
    Some(Span { start_ms, end_ms })
}

struct Made {
    width: usize,
    height: usize,
    /// Packed red, green and blue.
    frames: Vec<Vec<u8>>,
    /// Mono.
    sound: Vec<f32>,
    /// How the colours of each frame are said to be stored.
    tags: Vec<String>,
    /// Of every packet of the video in the order they are shown, in seconds.
    times: Vec<f64>,
}

impl Made {
    fn at(&self, frame: usize, x: usize, y: usize) -> [i32; 3] {
        let i = (y * self.width + x) * 3;
        [0, 1, 2].map(|c| i32::from(self.frames[frame][i + c]))
    }

    /// Which 60th of a second of its source a frame shows, read near the middle.
    fn number(&self, frame: usize) -> f64 {
        f64::from(self.at(frame, self.width / 2, self.height / 2)[1]) - 40.0
    }
}

/// Exports the pieces and reads the result back.
fn export(name: &str, pieces: &[Piece], limit_mb: Option<u32>) -> Made {
    let dir = Temp::new(name);
    let to = dir.0.join("Zoë's best, 50% [1].mp4");
    let never = AtomicBool::new(false);
    let mut last = 0.0;
    let mut progress = |p: f32| {
        assert!((last..=1.0).contains(&p), "from {last} to {p}");
        last = p;
    };
    let started = Instant::now();
    export_montage(&tools(), pieces, &to, limit_mb, &never, &mut progress).unwrap();
    println!("{name}: {} parts in {:?}", pieces.len(), started.elapsed());
    assert_eq!(last, 1.0);
    assert_eq!(dir.files().len(), 1, "left behind: {:?}", dir.files());
    if let Some(mb) = limit_mb {
        assert!(fs::metadata(&to).unwrap().len() <= u64::from(mb) << 20);
    }
    read(&to)
}

fn read(file: &Path) -> Made {
    let Probe { width, height, .. } = probe(&tools(), file).unwrap();
    let (width, height) = (width as usize, height as usize);
    let file = file.to_str().unwrap();
    let decode = |args: &str| {
        // Any flaw in the joined video is an error.
        let mut all = vec!["-v", "error", "-xerror", "-i", file];
        all.extend(args.split(' '));
        run(&tools().ffmpeg, &all)
    };
    let pictures = decode("-map 0:v -fps_mode passthrough -f rawvideo -pix_fmt rgb24 -");
    let sound = decode("-map 0:a -ac 1 -f f32le -");
    let times = run(
        &tools().ffprobe,
        &[
            "-v",
            "error",
            "-select_streams",
            "v",
            "-show_entries",
            "packet=pts_time",
            "-of",
            "csv=p=0",
            file,
        ],
    );
    let times = String::from_utf8(times).unwrap();
    let mut times: Vec<f64> = times
        .lines()
        .map(|l| l.trim_end_matches(',').parse().unwrap())
        .collect();
    times.sort_by(f64::total_cmp);
    let tags = run(
        &tools().ffprobe,
        &[
            "-v",
            "error",
            "-select_streams",
            "v",
            "-show_entries",
            "frame=color_range,color_space,color_primaries,color_transfer",
            "-of",
            "csv=p=0",
            file,
        ],
    );
    let tags = String::from_utf8(tags).unwrap();
    Made {
        width,
        height,
        frames: pictures
            .chunks(width * height * 3)
            .map(<[u8]>::to_vec)
            .collect(),
        sound: sound
            .as_chunks()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
        tags: tags
            .lines()
            .map(|l| l.trim_end_matches(',').into())
            .collect(),
        times,
    }
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

/// As many frames as wanted, evenly spaced, and as much sound.
fn whole(made: &Made, frames: usize) {
    assert_eq!((made.frames.len(), made.times.len()), (frames, frames));
    for (n, time) in made.times.iter().enumerate() {
        close(time * 1000.0, n as f64 * FRAME, 0.1);
    }
    close(made.sound.len() as f64 / 48.0, frames as f64 * FRAME, 22.0);
}

#[test]
fn twenty_parts_stay_in_sync_without_gaps() {
    let mix = game();
    // Of odd lengths, which are no whole number of frames.
    let trims: Vec<(u64, u64)> = (0..20)
        .map(|i| (1203 + 7 * i, 1611 + 13 * (i % 7)))
        .collect();
    let pieces: Vec<_> = trims
        .iter()
        .map(|&(start, end)| Piece {
            from: source(),
            trim: span(start, end),
            mix: &mix,
            look: None,
        })
        .collect();
    let made = export("many", &pieces, None);
    assert_eq!((made.width, made.height), (640, 360));
    let counts = trims
        .iter()
        .map(|(a, b)| ((b - a) as f64 / FRAME).round() as usize);
    let counts: Vec<usize> = counts.collect();
    whole(&made, counts.iter().sum());

    let mut first = 0;
    for (&(start, _), count) in trims.iter().zip(counts) {
        // The frame at the mark, and then every one.
        let begin = (start as f64 / FRAME).round();
        for n in 0..count - 1 {
            close(made.number(first + n), begin + n as f64, 2.0);
        }
        // The lamp and the beep.
        let lit = (first..first + count)
            .find(|n| made.at(*n, 620, 180)[1] > 128)
            .unwrap();
        let from = (first as f64 * 800.0) as usize;
        let beep = made.sound[from..]
            .iter()
            .position(|s| s.abs() > 0.3)
            .unwrap();
        let beep = (from + beep) as f64 / 48.0;
        close(lit as f64 * FRAME, beep, 5.0);

        // Around the cut the quiet tone is there, and it does not click.
        if first > 0 {
            let around = &made.sound[from - 960..from + 960];
            for part in around.chunks(480) {
                let loudest = part.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(loudest > 0.03, "a gap before frame {first}: {loudest}");
            }
            let step = around.windows(2).map(|w| (w[1] - w[0]).abs());
            let step = step.fold(0.0, f32::max);
            assert!(step < 0.012, "a click before frame {first}: {step}");
        }
        first += count;
    }
}

#[test]
fn sizes_and_rates_meet_in_the_largest() {
    let mix = game();
    let tall = make("tall", (360, 480), 60);
    let calm = make("30", (640, 360), 30);
    let fast = make("120", (320, 180), 120);
    let piece = |from| Piece {
        from,
        trim: span(1000, 2000),
        mix: &mix,
        look: None,
    };
    let pieces = [piece(&*tall), piece(&*calm), piece(&*fast), piece(source())];
    let made = export("shapes", &pieces, None);
    assert_eq!((made.width, made.height), (640, 360));
    whole(&made, 240);
    // 270 x 360 in the middle, black beside it.
    for x in [0, 90, 182, 458, 550, 639] {
        assert!(made.at(30, x, 180).iter().all(|c| *c < 3), "at {x}");
    }
    for x in [190, 400] {
        close(f64::from(made.at(30, x, 5)[1]), 130.0, 3.0);
    }
    // Twice each frame, every second frame, and the small one fills the picture.
    close(made.number(60 + 30), 90.0, 2.0);
    close(made.number(60 + 31), 90.0, 2.0);
    close(made.number(120 + 31), 91.0, 2.0);
    close(f64::from(made.at(150, 2, 2)[1]), 130.0, 3.0);
    close(made.number(239), 119.0, 2.0);
}

/// A lamp at the kill, seen by the effects.
const KILLS: [Moment; 1] = [Moment {
    at_ms: 1500,
    headshot: false,
}];

fn look(effects: &Effects) -> Option<Look<'_>> {
    Some(Look {
        effects,
        kills: &KILLS,
        keys: None,
        started_at: 0,
    })
}

#[test]
fn drawn_and_plain_parts_fit_together() {
    let mix = game();
    let mut slow = Effects::default();
    slow.slow.on = true;
    slow.slow.speed = 50.0;
    slow.vignette.on = false;
    let mut phone = Effects::default();
    phone.frame.shape = Shape::Vertical;
    let piece = |look| Piece {
        from: source(),
        trim: span(1000, 2000),
        mix: &mix,
        look,
    };
    let pieces = [
        piece(None),
        piece(look(&slow)),
        piece(look(&phone)),
        piece(None),
    ];
    let made = export("mixed", &pieces, None);
    assert_eq!((made.width, made.height), (640, 360));
    let count = made.frames.len();
    assert!(count > 260, "slow motion makes it longer: {count}");
    whole(&made, count);
    // The same moment looks the same however it was made.
    close(made.number(0), 60.0, 2.0);
    close(made.number(60), 60.0, 2.0);
    close(made.number(count - 120), 60.0, 2.0);
    close(made.number(count - 60), 60.0, 2.0);
    close(made.number(count - 1), 119.0, 2.0);
    assert!(made.at(count - 90, 100, 180).iter().all(|c| *c < 3));
    // The last part still has its beep in the right place.
    let last = &made.sound[(count - 60) * 800..];
    let beep = last.iter().position(|s| s.abs() > 0.3).unwrap() as f64 / 48.0;
    close(beep, 500.0, 5.0);

    // Alone, a phone part decides the size.
    let made = export("phone", &pieces[2..3], None);
    assert_eq!((made.width, made.height), (202, 360));
    whole(&made, 60);
}

#[test]
fn colours_do_not_depend_on_how_a_clip_stores_them() {
    let mix = game();
    let colour = |name: &str, matrix: &str, tag: &str| {
        let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("montage-{name}.mp4"));
        let filter = format!(
            "scale=out_color_matrix={matrix}:out_range=tv,format=yuv420p,\
             setparams=color_primaries={tag}:color_trc={tag}"
        );
        let mut args = vec!["-v", "error", "-y", "-f", "lavfi", "-i"];
        args.extend(["color=0xC83020:s=320x180:r=60:d=1,format=rgb24", "-vf"]);
        args.extend([&filter, "-c:v", "libx264", "-crf", "5"]);
        args.extend(["-colorspace", tag, file.to_str().unwrap()]);
        run(&tools().ffmpeg, &args);
        file
    };
    let old = colour("601", "bt601", "smpte170m");
    let new = colour("709", "bt709", "bt709");
    let untold = colour("untold", "bt709", "unknown");
    let pieces = [&old, &new, &untold].map(|from| Piece {
        from,
        trim: None,
        mix: &mix,
        look: None,
    });
    let made = export("colours", &pieces, None);
    whole(&made, 180);
    assert_eq!(made.tags.len(), 180);
    let one = |tags: &String| tags == "tv,bt709,bt709,bt709";
    assert!(made.tags.iter().all(one), "{:?}", made.tags[0]);
    for n in [30, 90, 150] {
        let [r, g, b] = made.at(n, 160, 90).map(f64::from);
        close(r, 200.0, 4.0);
        close(g, 48.0, 4.0);
        close(b, 32.0, 4.0);
    }
}

#[test]
fn a_montage_stays_under_a_size_limit() {
    let mix = game();
    let mut e = Effects::default();
    e.flash.on = true;
    let piece = |look| Piece {
        from: source(),
        trim: None,
        mix: &mix,
        look,
    };
    let made = export(
        "limit",
        &[piece(None), piece(look(&e)), piece(None)],
        Some(1),
    );
    whole(&made, 540);
    let last = &made.sound[360 * 800..];
    let beep = last.iter().position(|s| s.abs() > 0.3).unwrap() as f64 / 48.0;
    close(beep, 1500.0, 5.0);
}

#[test]
fn cancelling_leaves_nothing() {
    let mix = game();
    let mut e = Effects::default();
    e.blur.on = true;
    // In a plain part, in a drawn one, and while the whole is made smaller.
    for (name, drawn, limit, at) in [
        ("cancel-plain", false, None, 0.05),
        ("cancel-drawn", true, None, 0.1),
        ("cancel-fit", false, Some(1), 0.6),
    ] {
        let dir = Temp::new(name);
        let to = dir.0.join("out.mp4");
        let pieces: Vec<_> = (0..4)
            .map(|_| Piece {
                from: source(),
                trim: None,
                mix: &mix,
                look: look(&e).filter(|_| drawn),
            })
            .collect();
        let stop = AtomicBool::new(false);
        let mut asked = None;
        let mut progress = |p: f32| {
            if p > at && asked.is_none() {
                assert!(dir.files().len() > 1, "{:?}", dir.files());
                asked = Some(Instant::now());
                stop.store(true, Ordering::Relaxed);
            }
        };
        let result = export_montage(&tools(), &pieces, &to, limit, &stop, &mut progress);
        assert_eq!(format!("{:#}", result.unwrap_err()), "cancelled");
        let took = asked.unwrap().elapsed();
        assert!(took < Duration::from_secs(3), "{name}: {took:?}");
        assert_eq!(dir.files(), Vec::<String>::new());
    }
}

#[test]
fn problems_name_the_clip_and_leave_nothing() {
    let dir = Temp::new("montage-bad");
    let to = dir.0.join("out.mp4");
    let mix = game();
    let never = AtomicBool::new(false);
    let piece = |from, trim| Piece {
        from,
        trim,
        mix: &mix,
        look: None,
    };
    let says = |pieces: &[Piece], limit| {
        let done = export_montage(&tools(), pieces, &to, limit, &never, &mut |_| {});
        format!("{:#}", done.unwrap_err())
    };
    let good = || piece(source(), None);
    assert_eq!(
        says(&[good(), piece(source(), span(5000, 6000))], None),
        "clip 2: the trim is outside the video"
    );
    let error = says(&[piece(Path::new("missing.mp4"), None), good()], None);
    assert!(error.starts_with("clip 1: ") && error.contains("missing.mp4"));
    assert_eq!(says(&[], None), "a montage needs at least one clip");
    assert_eq!(dir.files().len(), 0);

    // A crash leaves files that are recognised later. Ours are in use until then.
    let stop = AtomicBool::new(false);
    thread::scope(|s| {
        let pieces = [good(), good(), good()];
        let (to, stop) = (&to, &stop);
        let work = s.spawn(move || {
            export_montage(&tools(), &pieces, to, None, stop, &mut |_| {}).unwrap_err()
        });
        let started = Instant::now();
        while dir.files().len() < 3 && started.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(2));
        }
        let names = dir.files();
        stop.store(true, Ordering::Relaxed);
        work.join().unwrap();
        assert!(names.len() >= 3);
        for name in names {
            let later = name.replace(&std::process::id().to_string(), "4000000000");
            assert!(is_leftover(Path::new(&later)), "{later}");
        }
    });
}
