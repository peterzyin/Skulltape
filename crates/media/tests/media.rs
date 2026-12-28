//! Against a small synthetic clip shaped like an OBS round: 60 fps, a keyframe each second, four
//! named AAC tracks. Each of tracks 1 to 3 is a tone that doubles in level for 20 ms at x.5 s.
mod common;

use common::{run, tools, Temp};
use skulltape_media::*;
use skulltape_types::*;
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

const TONES: [f64; 3] = [500.0, 1100.0, 2300.0];
const NAMES: [&str; 5] = ["video", "Full mix", "CS2", "Voice", "Mic"];

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// 8 s long, made once per run.
fn source() -> &'static Path {
    static SOURCE: OnceLock<PathBuf> = OnceLock::new();
    SOURCE.get_or_init(|| {
        let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("round.mp4");
        let tone = |f: f64| {
            let e = format!("0.2*sin(2*PI*{f}*t)*(1+between(mod(t,1),0.5,0.52))");
            format!("aevalsrc='{e}|{e}':s=48000:d=8")
        };
        let mut args: Vec<String> = ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=60:d=8"].map(String::from).into();
        for f in TONES {
            args.extend(["-f".into(), "lavfi".into(), "-i".into(), tone(f)]);
        }
        args.extend(["-filter_complex".into(), "[1:a][2:a][3:a]amix=inputs=3:normalize=0[full]".into()]);
        for map in ["0:v", "[full]", "1:a", "2:a", "3:a"] {
            args.extend(["-map".into(), map.into()]);
        }
        args.extend(
            "-c:v libx264 -preset ultrafast -g 60 -keyint_min 60 -sc_threshold 0 -bf 0 -pix_fmt yuv420p -c:a aac -ac 2"
                .split(' ')
                .map(String::from),
        );
        for (i, name) in NAMES.iter().enumerate().skip(1) {
            args.extend([format!("-metadata:s:{i}"), format!("title={name}")]);
        }
        args.extend(["-y".into(), text(&file).into()]);
        run(&tools().ffmpeg, &args.iter().map(String::as_str).collect::<Vec<_>>());
        file
    })
}

/// One hash per decoded frame, in the order a player shows them.
fn frames(file: &Path, extra: &[&str]) -> Vec<String> {
    let mut args = vec!["-v", "error"];
    args.extend(extra);
    args.extend([
        "-i",
        text(file),
        "-map",
        "0:v",
        "-fps_mode",
        "passthrough",
        "-f",
        "framemd5",
        "-",
    ]);
    let out = String::from_utf8(run(&tools().ffmpeg, &args)).unwrap();
    out.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.rsplit(',').next().unwrap().trim().into())
        .collect()
}

fn samples(file: &Path, stream: usize) -> Vec<i16> {
    let map = format!("0:a:{stream}");
    let out = run(
        &tools().ffmpeg,
        &[
            "-v",
            "error",
            "-i",
            text(file),
            "-map",
            &map,
            "-ac",
            "1",
            "-f",
            "s16le",
            "-",
        ],
    );
    out.as_chunks()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect()
}

/// Amplitude of one frequency, 1.0 being full scale.
fn level(samples: &[i16], frequency: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &s) in samples.iter().enumerate() {
        let phase = std::f64::consts::TAU * frequency * i as f64 / 48_000.0;
        re += f64::from(s) / 32768.0 * phase.cos();
        im += f64::from(s) / 32768.0 * phase.sin();
    }
    2.0 * re.hypot(im) / samples.len() as f64
}

/// Where the first loud burst starts, in seconds.
fn onset(wav: &[i16]) -> f64 {
    // AAC smears a step over a few ms, so look for the middle of the rise.
    let i = wav
        .windows(96)
        .position(|w| w.iter().any(|&s| s.unsigned_abs() > 9800))
        .unwrap();
    i as f64 / 48_000.0
}

fn stream_names(file: &Path) -> Vec<String> {
    let args = [
        "-v",
        "error",
        "-show_entries",
        "stream_tags=name",
        "-of",
        "csv=p=0",
        text(file),
    ];
    String::from_utf8(run(&tools().ffprobe, &args))
        .unwrap()
        .lines()
        .map(String::from)
        .collect()
}

fn span(start_ms: u64, end_ms: u64) -> Span {
    Span { start_ms, end_ms }
}

fn mix(on: [bool; 3], gain: f32) -> Vec<TrackMix> {
    Track::ALL
        .iter()
        .zip(on)
        .map(|(&track, on)| TrackMix { track, on, gain })
        .collect()
}

#[test]
fn probe_reads_the_shape() {
    let p = probe(&tools(), source()).unwrap();
    assert_eq!(
        (p.duration_ms, p.audio_streams, p.width, p.height),
        (8000, 4, 640, 360)
    );
    let err = probe(&tools(), Path::new("no such file.mp4"))
        .err()
        .unwrap();
    assert!(err.to_string().contains("No such file"), "{err}");
}

#[test]
fn cut_starts_on_the_keyframe_and_reports_it() {
    let t = Temp::new("cut");
    let all = frames(source(), &[]);
    let wav = Temp::new("cutwav");
    // Wanted start and end, then what a copy can give.
    for (want, got) in [
        (span(2500, 5250), span(2000, 5250)),
        (span(3000, 4000), span(3000, 4000)),
        (span(2999, 4010), span(2000, 4017)),
        (span(0, 1500), span(0, 1500)),
        (span(6100, 20_000), span(6000, 8000)),
        (span(7999, 8000), span(7000, 8000)),
    ] {
        let to = t.0.join("cut.mp4");
        let actual = cut(&tools(), source(), want, &to).unwrap();
        assert_eq!(actual, got, "{want:?}");
        let first = (got.start_ms * 60 / 1000) as usize;
        let count = ((got.end_ms - got.start_ms) as f64 * 0.06).round() as usize;
        assert_eq!(frames(&to, &[]), all[first..first + count], "{want:?}");
        // A player that ignores edit lists must see the same picture.
        assert_eq!(
            frames(&to, &["-ignore_editlist", "1"]),
            all[first..first + count],
            "{want:?}"
        );
        assert_eq!(stream_names(&to)[1..], NAMES[1..]);

        if got.end_ms - got.start_ms < 1500 {
            continue;
        }
        for track in wav_tracks(&tools(), &to, &wav.0).unwrap() {
            let at = onset(&samples(&track.file, 0));
            assert!((at - 0.5).abs() < 0.01, "{want:?} {:?}: {at}", track.track);
        }
    }
    assert_eq!(t.files(), ["cut.mp4"]);
}

#[test]
fn wav_tracks_match_the_video_and_fill_in_missing_tracks() {
    let t = Temp::new("wav");
    let tracks = wav_tracks(&tools(), source(), &t.0).unwrap();
    assert_eq!(
        tracks.iter().map(|t| t.track).collect::<Vec<_>>(),
        Track::ALL
    );
    for (track, tone) in tracks.iter().zip(TONES) {
        let wav = samples(&track.file, 0);
        assert_eq!(wav.len(), 8 * 48_000);
        assert!(level(&wav, tone) > 0.18, "{:?}", track.track);
    }

    // Only the full mix and CS2: the others become silence.
    let two = t.0.join("two.mp4");
    let args = [
        "-v",
        "error",
        "-i",
        text(source()),
        "-map",
        "0:0",
        "-map",
        "0:1",
        "-map",
        "0:2",
        "-c",
        "copy",
        text(&two),
    ];
    run(&tools().ffmpeg, &args);
    let tracks = wav_tracks(&tools(), &two, &t.0.join("two")).unwrap();
    assert!(level(&samples(&tracks[0].file, 0), TONES[0]) > 0.18);
    for track in &tracks[1..] {
        let wav = samples(&track.file, 0);
        assert_eq!((wav.len(), wav.iter().all(|&s| s == 0)), (8 * 48_000, true));
    }
}

#[test]
fn thumbnail_is_480_wide_even_past_the_end() {
    let t = Temp::new("thumb");
    let to = t.0.join("a.jpg");
    for at in [1000, 60_000] {
        thumbnail(&tools(), source(), at, &to).unwrap();
        assert_eq!(probe_size(&to), "480,270");
    }
    frame(&tools(), source(), 1000, 960, &to).unwrap();
    assert_eq!(probe_size(&to), "960,540");
    assert_eq!(t.files(), ["a.jpg"]);
}

fn probe_size(file: &Path) -> String {
    let args = [
        "-v",
        "error",
        "-show_entries",
        "stream=width,height",
        "-of",
        "csv=p=0",
        text(file),
    ];
    String::from_utf8(run(&tools().ffprobe, &args))
        .unwrap()
        .trim()
        .into()
}

#[test]
fn full_export_copies_the_video_and_mixes_the_chosen_tracks() {
    let t = Temp::new("full");
    let all = frames(source(), &[]);
    let never = AtomicBool::new(false);
    let to = t.0.join("full.mp4");
    let cases = [
        (mix([true, true, true], 1.0), [0.2, 0.2, 0.2]),
        (mix([true, false, true], 0.5), [0.1, 0.0, 0.1]),
        (mix([false, false, false], 1.0), [0.0, 0.0, 0.0]),
    ];
    for (mix, expected) in cases {
        let export = Export {
            from: source(),
            to: &to,
            trim: Some(span(2500, 5000)),
            mix: &mix,
            cancel: &never,
        };
        let mut done = 0.0;
        export_full(&tools(), &export, &mut |p| done = p).unwrap();
        assert_eq!(done, 1.0);
        let p = probe(&tools(), &to).unwrap();
        assert_eq!((p.audio_streams, p.duration_ms), (1, 3000));
        assert_eq!(frames(&to, &[]), all[120..300]);
        let audio = samples(&to, 0);
        assert!((audio.len() as f64 / 48_000.0 - 3.0).abs() < 0.05);
        // Away from the bursts.
        for (tone, want) in TONES.iter().zip(expected) {
            let got = level(&audio[4800..19_200], *tone);
            assert!(
                (got - want).abs() < 0.015,
                "{tone} Hz: {got} instead of {want}"
            );
        }
    }
    assert_eq!(t.files(), ["full.mp4"]);
}

#[test]
fn sized_export_trims_exactly_and_stays_under_the_limit() {
    let t = Temp::new("sized");
    let never = AtomicBool::new(false);
    let to = t.0.join("small.mp4");
    let mix = mix([true, false, false], 1.0);
    for limit_mb in [10, 1] {
        let export = Export {
            from: source(),
            to: &to,
            trim: Some(span(1250, 6750)),
            mix: &mix,
            cancel: &never,
        };
        let mut seen = Vec::new();
        export_sized(&tools(), &export, limit_mb, &mut |p| seen.push(p)).unwrap();
        assert!(
            seen.windows(2).all(|w| w[0] <= w[1]) && seen.last() == Some(&1.0),
            "{seen:?}"
        );
        assert!(fs::metadata(&to).unwrap().len() <= u64::from(limit_mb) << 20);
        let p = probe(&tools(), &to).unwrap();
        assert_eq!((p.audio_streams, p.duration_ms), (1, 5500));
        assert!((onset(&samples(&to, 0)) - 0.25).abs() < 0.02);
    }
    assert_eq!(t.files(), ["small.mp4"]);
}

#[test]
fn cancel_stops_quickly_and_leaves_nothing() {
    let t = Temp::new("cancel");
    // Long enough that no encoder is done before the cancel.
    let long = Temp::new("long");
    let from = long.0.join("long.mp4");
    let args = [
        "-v",
        "error",
        "-stream_loop",
        "14",
        "-i",
        text(source()),
        "-map",
        "0",
        "-c",
        "copy",
        text(&from),
    ];
    run(&tools().ffmpeg, &args);
    let cancel = AtomicBool::new(false);
    let mix = default_mix();
    let to = t.0.join("small.mp4");
    let export = Export {
        from: &from,
        to: &to,
        trim: None,
        mix: &mix,
        cancel: &cancel,
    };
    let mut cancelled_at = Instant::now();
    let result = thread::scope(|s| {
        let canceller = s.spawn(|| {
            thread::sleep(Duration::from_millis(700));
            cancel.store(true, Ordering::Relaxed);
            Instant::now()
        });
        let result = export_sized(&tools(), &export, 10, &mut |_| {});
        cancelled_at = canceller.join().unwrap();
        result
    });
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    // Usually well under 0.1 s, but GitHub's PCs are slow at ending a program. The whole export takes far longer.
    assert!(
        cancelled_at.elapsed() < Duration::from_secs(2),
        "{:?}",
        cancelled_at.elapsed()
    );
    assert_eq!(t.files(), Vec::<String>::new());
}

#[test]
fn folders_with_spaces_apostrophes_and_non_ascii_letters_work() {
    let t = Temp::new("Zoë's clips, Ünïcode 測試 [1];x");
    let from = t.0.join("Round d'été.mp4");
    fs::copy(source(), &from).unwrap();
    let clip = t.0.join("Mirage R1 3K – ñ.mp4");
    assert_eq!(
        cut(&tools(), &from, span(1000, 4000), &clip).unwrap(),
        span(1000, 4000)
    );
    assert_eq!(probe(&tools(), &clip).unwrap().duration_ms, 3000);
    thumbnail(&tools(), &clip, 100, &t.0.join("é.jpg")).unwrap();
    assert_eq!(
        wav_tracks(&tools(), &clip, &t.0.join("pistes d'écoute"))
            .unwrap()
            .len(),
        3
    );
    let never = AtomicBool::new(false);
    let mix = default_mix();
    let to = t.0.join("petit d'été.mp4");
    let export = Export {
        from: &clip,
        to: &to,
        trim: None,
        mix: &mix,
        cancel: &never,
    };
    export_full(&tools(), &export, &mut |_| {}).unwrap();
    export_sized(&tools(), &export, 10, &mut |_| {}).unwrap();
    assert_eq!(t.files().len(), 5);
}
