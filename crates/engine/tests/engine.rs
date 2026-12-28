//! The real engine against a scripted match over real HTTP, with a fake recorder process and fake videos.
mod support;

use serde_json::{json, Value};
use skulltape_engine::EngineEvent;
use skulltape_library::Usage;
use skulltape_types::{
    default_mix,
    keys::KeyAction,
    now_ms,
    recorder::{Config, Key, KEYS_FILE},
    ClipPatch, Kept, MatchResult, Montage, MontagePart, RecordingState, Settings, Span,
};
use std::{
    fs,
    io::Write,
    net::{TcpListener, TcpStream},
    sync::atomic::Ordering,
};
use support::*;

#[test]
fn a_match_becomes_clips() {
    let w = World::new("match");
    let (engine, mut cs2) = w.recording();
    w.buy_time(&mut cs2, 2); // round 1: one kill
    cs2.kill();
    w.record(30);
    cs2.win();
    w.buy_time(&mut cs2, 3); // round 2: none
    cs2.win();
    w.buy_time(&mut cs2, 4); // round 3: three, the last one after the round was decided
    cs2.headshots = 1;
    cs2.kill();
    cs2.kill();
    cs2.win();
    w.record(20);
    cs2.kills += 1;
    cs2.kill_times.push(now_ms());
    cs2.state("live", "over");
    w.buy_time(&mut cs2, 5); // round 4: dies, then a grenade kills
    cs2.dead = true;
    cs2.state("live", "live");
    cs2.win();
    cs2.freeze();
    cs2.dead = false;
    cs2.kills += 1;
    w.buy_time(&mut cs2, 6); // round 5: kept with the hotkey, and the match ends
    engine.keep_round();
    wait_for("the hotkey", || engine.status().keeping);
    w.record(60);
    cs2.round += 1;
    cs2.score.0 += 1;
    cs2.state("gameover", "over");
    assert_eq!(engine.status().state, RecordingState::Recording);
    cs2.menu();

    wait_for("4 clips", || clips(&engine).len() == 4);
    w.run_game(false);
    wait_for_state(&engine, RecordingState::Waiting);
    engine.shutdown();

    let groups = engine.library().groups();
    assert_eq!(groups.len(), 1);
    assert_eq!(
        (groups[0].info.score, groups[0].info.result),
        (Some((5, 0)), MatchResult::Win)
    );
    let stats = groups[0].info.stats.unwrap();
    assert_eq!(
        (stats.kills, stats.deaths, stats.assists, stats.mvps),
        (cs2.kills, 1, 2, 5)
    );
    let clips = clips(&engine);
    let facts: Vec<_> = clips
        .iter()
        .map(|c| (c.round, c.kills.len(), c.late_kills, c.kept))
        .collect();
    assert_eq!(
        facts,
        [
            (1, 1, 0, false),
            (3, 3, 0, false),
            (4, 0, 1, false),
            (5, 0, 0, true)
        ]
    );
    assert!(clips[0].id.ends_with("_mirage_r1"));
    let marks: Vec<_> = clips[1]
        .kills
        .iter()
        .map(|k| (k.headshot, k.weapon.as_str()))
        .collect();
    assert_eq!(marks, [(true, "ak47"), (false, "ak47"), (false, "ak47")]);

    let mut kills = 0..;
    for c in &clips {
        assert_eq!(video(&c.file), (c.started_at, c.started_at + c.duration_ms));
        let round = c.round_file.as_ref().unwrap();
        assert_eq!(video(round).0, c.round_started_at.unwrap());
        assert!(c.thumbnail.as_ref().unwrap().exists());
        for k in &c.kills {
            // The clock of the kill, and margins on both sides of it inside the clip.
            assert!(cs2.is_kill(kills.next().unwrap(), k));
            assert!(
                c.started_at + 100 <= k.at && k.at + 60 <= c.started_at + c.duration_ms,
                "{c:?}"
            );
        }
    }
    // Each clip only shows its own round.
    for pair in clips.windows(2) {
        assert!(
            pair[0].started_at + pair[0].duration_ms
                <= pair[1].kills.first().map_or(u64::MAX, |k| k.at)
        );
    }
    assert_eq!(
        w.files()
            .iter()
            .filter(|f| f.starts_with("rounds/"))
            .count(),
        4
    );
    assert!(w.work_files().is_empty(), "{:?}", w.work_files());
    assert!(clips.iter().all(|c| c.keys.is_none()), "nobody asked");
    let events = w.events.lock().unwrap();
    assert!(events.contains(&EngineEvent::LibraryChanged));
    assert!(events
        .iter()
        .any(|e| matches!(e, EngineEvent::Status(s) if s.round == Some(3) && s.kills == 2)));
    // Four clips, but only the hotkey says so in the game.
    let kept: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, EngineEvent::Kept(_)))
        .collect();
    assert_eq!(kept, [&EngineEvent::Kept(Kept { round: Some(5) })]);
}

#[test]
fn min_kills_drops_smaller_rounds() {
    let mut w = World::new("minkills");
    w.settings.min_kills = 2;
    let (engine, mut cs2) = w.recording();
    for kills in [1, 2] {
        w.buy_time(&mut cs2, kills + 1);
        (0..kills).for_each(|_| cs2.kill());
        cs2.win();
    }
    cs2.menu();
    engine.shutdown();
    assert_eq!(
        clips(&engine).iter().map(|c| c.round).collect::<Vec<_>>(),
        [2]
    );
    assert!(w.work_files().is_empty());
}

#[test]
fn closing_the_game_or_the_app_mid_round_loses_nothing() {
    for close_app in [false, true] {
        let w = World::new(&format!("close-{close_app}"));
        let (engine, mut cs2) = w.recording();
        cs2.live();
        cs2.kill();
        wait_for("the kill", || engine.status().kills == 1);
        if !close_app {
            w.run_game(false);
            wait_for("the clip", || clips(&engine).len() == 1);
        }
        engine.shutdown();
        assert_eq!(clips(&engine).len(), 1);
        assert!(w.work_files().is_empty());
        engine.shutdown(); // twice is fine
    }
}

#[test]
fn a_recorder_crash_splits_the_round_in_two_clips() {
    let mut w = World::new("crash");
    w.settings.min_kills = 2; // counts the whole round, not its parts
    let (engine, mut cs2) = w.recording();
    cs2.live();
    w.record(60);
    cs2.kill();
    w.record(40);
    w.order("crash");
    wait_for("the warning", || warns(&engine, "recorder-failed"));
    wait_for_state(&engine, RecordingState::Recording);
    w.record(60);
    cs2.kill();
    w.record(80);
    cs2.win();
    cs2.menu();
    wait_for("both clips", || clips(&engine).len() == 2);
    wait_for("the warning to go", || !warns(&engine, "recorder-failed"));
    engine.shutdown();
    let clips = clips(&engine);
    for (i, c) in clips.iter().enumerate() {
        assert_eq!((c.round, c.kills.len(), c.late_kills), (1, 1, 0));
        assert!(cs2.is_kill(i, &c.kills[0]));
    }
    assert!(clips[0].id != clips[1].id && clips[0].file != clips[1].file);
    assert!(w.work_files().is_empty());
}

#[test]
fn a_hung_recorder_is_replaced() {
    let w = World::new("hang");
    let (engine, mut cs2) = w.recording();
    cs2.live();
    cs2.kill();
    w.record(80);
    w.order("hang");
    wait_for("the warning", || warns(&engine, "recorder-failed"));
    wait_for_state(&engine, RecordingState::Recording);
    cs2.menu();
    wait_for("the clip", || clips(&engine).len() == 1);
    engine.shutdown();
}

#[test]
fn a_recorder_that_fails_says_why() {
    let w = World::new("fail");
    let (engine, _) = w.recording();
    w.order("fail");
    wait_for("its own words", || {
        engine
            .status()
            .warnings
            .iter()
            .any(|w| w.message.starts_with("The encoder broke."))
    });
    engine.shutdown();
}

#[test]
fn a_missing_recorder_is_a_warning() {
    let mut w = World::new("norec");
    w.recorder = w.dir.join("nothing.exe");
    let engine = w.start();
    w.run_game(true);
    wait_for("the failure", || {
        engine.status().state == RecordingState::Failed && warns(&engine, "recorder-failed")
    });
    engine.shutdown();
    assert!(w.work_files().is_empty());
}

/// The app dies at some moment; a new one starts on the same disk.
fn recovered(copy: &World) -> Vec<skulltape_types::Clip> {
    let engine = copy.start();
    engine.shutdown();
    assert!(copy.work_files().is_empty(), "{:?}", copy.work_files());
    clips(&engine)
}

#[test]
fn recovers_a_round_that_was_being_played() {
    let w = World::new("midround");
    let (engine, mut cs2) = w.recording();
    cs2.live();
    w.record(60);
    cs2.kill();
    let job = |w: &World| {
        w.work_files()
            .iter()
            .any(|f| f.contains("/jobs/") && f.ends_with(".json"))
    };
    wait_for("the job file", || job(&w));
    w.record(80);
    let copy = w.crash_copy("midround-copy");
    let clips = recovered(&copy);
    assert_eq!(clips.len(), 1);
    assert_eq!((clips[0].round, clips[0].kills.len()), (1, 1));
    assert!(cs2.is_kill(0, &clips[0].kills[0]));
    engine.shutdown();
}

#[test]
fn recovers_from_a_crash_during_the_cut_and_after_it() {
    for after_cut in [false, true] {
        let w = World::new(&format!("cut-{after_cut}"));
        let (hook, wait, go) = blocker();
        let point = if after_cut {
            &w.media.before_thumbnail
        } else {
            &w.media.before_cut
        };
        *point.lock().unwrap() = Some(hook);
        let (engine, mut cs2) = w.recording();
        cs2.live();
        cs2.kill();
        cs2.menu();
        wait.recv().unwrap();
        // The recording is already in rounds/, and nothing but the job knows it.
        assert!(w.files().iter().any(|f| f.starts_with("rounds/")));
        let copy = w.crash_copy(&format!("cut-{after_cut}-copy"));
        go.send(()).unwrap();
        engine.shutdown();

        assert_eq!(recovered(&copy).len(), 1);
        let kinds = |k: &str| {
            copy.files()
                .iter()
                .filter(|f| f.starts_with(k) && f.ends_with(".mp4"))
                .count()
        };
        assert_eq!(
            (kinds("rounds/"), kinds("clips/")),
            (1, 1),
            "{:?}",
            copy.files()
        );
        // And once more, with nothing left to do.
        assert_eq!(recovered(&copy).len(), 1);
    }
}

#[test]
fn a_failed_cut_is_kept_and_tried_again() {
    let w = World::new("retry");
    w.media.broken.store(true, Ordering::Relaxed);
    let (engine, mut cs2) = w.recording();
    cs2.live();
    cs2.kill();
    cs2.menu();
    wait_for("the warning", || warns(&engine, "clip-failed"));
    assert!(clips(&engine).is_empty());
    w.media.broken.store(false, Ordering::Relaxed);
    // The next recording tries again.
    w.run_game(false);
    wait_for_state(&engine, RecordingState::Waiting);
    w.run_game(true);
    wait_for("the clip", || clips(&engine).len() == 1);
    wait_for("the warning to go", || !warns(&engine, "clip-failed"));
    engine.shutdown();
    assert!(w.work_files().is_empty());
}

#[test]
fn cleaning_up_only_touches_our_own_files() {
    let w = World::new("leftovers");
    let work = w.settings.folder.join("work");
    let old = work.join("2026-12-01_10-00-00");
    fs::create_dir_all(old.join("jobs")).unwrap();
    fs::create_dir_all(work.join("holiday")).unwrap();
    for f in [
        "2026-12-01_10-00-00/round_1.mp4",
        "2026-12-01_10-00-00/notes.txt",
        "holiday/film.mp4",
        "film.mp4",
    ] {
        fs::write(work.join(f), "x").unwrap();
    }
    // A job that cannot be read keeps its recording.
    fs::create_dir_all(work.join("2026-12-02_10-00-00/jobs")).unwrap();
    fs::write(work.join("2026-12-02_10-00-00/jobs/round_2.json"), "{").unwrap();
    fs::write(work.join("2026-12-02_10-00-00/round_2.mp4"), "x").unwrap();
    let engine = w.start();
    wait_for("the warning", || warns(&engine, "clip-failed"));
    engine.shutdown();
    assert_eq!(
        w.work_files(),
        [
            "work/2026-12-01_10-00-00/notes.txt",
            "work/2026-12-02_10-00-00/jobs/round_2.json",
            "work/2026-12-02_10-00-00/round_2.mp4",
            "work/film.mp4",
            "work/holiday/film.mp4"
        ]
    );
}

#[test]
fn a_second_engine_leaves_the_running_one_alone() {
    let w = World::new("two");
    let (engine, mut cs2) = w.recording();
    cs2.live();
    cs2.kill();
    wait_for("the kill", || engine.status().kills == 1);
    let mut other = World::new("two-other");
    other.settings.folder = w.settings.folder.clone();
    let second = other.start();
    second.shutdown();
    assert!(clips(&second).is_empty());
    cs2.menu();
    wait_for("the clip", || clips(&engine).len() == 1);
    engine.shutdown();
}

#[test]
fn pausing_stops_and_starts_the_recording() {
    let w = World::new("pause");
    let (engine, mut cs2) = w.recording();
    cs2.live();
    cs2.kill();
    wait_for("the kill", || engine.status().kills == 1);
    engine.set_paused(true);
    wait_for("the pause", || {
        engine.status().state == RecordingState::Paused && engine.status().encoder.is_none()
    });
    cs2.kill(); // not recorded
    cs2.win();
    cs2.menu();
    wait_for("the clip", || clips(&engine).len() == 1);
    assert_eq!(clips(&engine)[0].kills.len(), 1);
    engine.set_paused(false);
    wait_for_state(&engine, RecordingState::Recording);
    engine.shutdown();
}

#[test]
fn stops_before_the_disk_is_full_and_goes_on_after() {
    let w = World::new("disk");
    let (engine, mut cs2) = w.recording();
    cs2.live();
    cs2.kill();
    wait_for("the kill", || engine.status().kills == 1);
    w.free.store(1 << 20, Ordering::Relaxed);
    wait_for("the warning", || {
        warns(&engine, "low-disk") && engine.status().state == RecordingState::Failed
    });
    cs2.menu();
    wait_for("the clip", || clips(&engine).len() == 1);
    w.free.store(1 << 40, Ordering::Relaxed);
    wait_for("recording", || {
        engine.status().state == RecordingState::Recording && !warns(&engine, "low-disk")
    });
    engine.shutdown();
}

#[test]
fn a_storage_limit_warns_about_what_only_the_user_can_delete() {
    let mut w = World::new("limit");
    let gb = |n: u64| n << 30;
    *w.usage.lock().unwrap() = Usage {
        used_bytes: gb(90),
        exports_bytes: gb(60),
        favorites_bytes: gb(30),
        free_bytes: 0,
    };
    let engine = w.start();
    wait_for("the numbers", || engine.status().used_bytes == gb(90));
    assert!(engine.status().warnings.is_empty(), "there is no limit");
    engine.shutdown();

    w.settings.limit_gb = Some(100);
    let engine = w.start();
    wait_for("the warning", || warns(&engine, "exports-large"));
    assert!(!warns(&engine, "limit-reached"), "50 GB are left for clips");
    *w.usage.lock().unwrap() = Usage {
        used_bytes: gb(91),
        exports_bytes: gb(20),
        favorites_bytes: gb(81),
        free_bytes: 0,
    };
    engine.refresh_usage();
    wait_for("the other warning", || {
        warns(&engine, "limit-reached") && !warns(&engine, "exports-large")
    });
    engine.shutdown();
}

#[test]
fn changes_to_a_clip_count_while_cs2_is_closed() {
    let mut w = World::new("usage");
    w.settings.limit_gb = Some(1);
    let (engine, mut cs2) = w.recording();
    cs2.live();
    w.record(100);
    cs2.kill();
    cs2.menu();
    wait_for("the clip", || clips(&engine).len() == 1);
    let clip = clips(&engine).remove(0);
    let uses = |used_bytes: u64, favorites_bytes: u64| {
        *w.usage.lock().unwrap() = Usage {
            used_bytes,
            favorites_bytes,
            ..Usage::default()
        };
    };
    w.run_game(false);
    wait_for_state(&engine, RecordingState::Waiting);
    assert!(engine.settled());
    uses(3 << 30, 2 << 30);
    engine.refresh_usage();
    // Everything that makes the engine look again is behind us, or it would hide a change nobody tells it of.
    assert!(engine.settled());
    wait_for("the warning", || warns(&engine, "limit-reached"));

    uses(2 << 30, 0);
    let patch = ClipPatch {
        favorite: Some(false),
        ..ClipPatch::default()
    };
    engine.patch(&clip.id, &patch).unwrap();
    wait_for("no warning", || !warns(&engine, "limit-reached"));

    uses(5 << 30, 0);
    let end_ms = clip.round_duration_ms.unwrap();
    let whole = Span {
        start_ms: 0,
        end_ms,
    };
    engine.recut(&clip.id, whole).unwrap();
    wait_for("the new size", || engine.status().used_bytes == 5 << 30);

    // A clip in a montage stays like a favorite.
    uses(6 << 30, 6 << 30);
    let part = MontagePart {
        id: 1,
        clip_id: clip.id.clone(),
        trim: None,
        mix: default_mix(),
        effects: None,
    };
    let montage = Montage {
        id: String::new(),
        name: "Best".into(),
        created_at: 0,
        parts: vec![part],
    };
    let saved = engine.save_montage(montage).unwrap();
    wait_for("the warning", || warns(&engine, "limit-reached"));
    uses(6 << 30, 0);
    engine.delete_montage(&saved.id).unwrap();
    wait_for("no warning", || !warns(&engine, "limit-reached"));
    engine.shutdown();
}

#[test]
fn each_run_of_the_recorder_leaves_one_line_of_numbers() {
    let w = World::new("stats");
    w.health(json!({"mic": "missing", "frames": 500, "late_frames": 3, "skipped_frames": 2}));
    let (engine, mut cs2) = w.recording();
    w.buy_time(&mut cs2, 2); // a round with a clip and one without
    cs2.kill();
    cs2.win();
    w.buy_time(&mut cs2, 3);
    cs2.win();
    wait_for("a warning", || warns(&engine, "mic-missing"));
    w.order("crash");
    cs2.menu();
    wait_for("the end of the first run", || {
        engine.recent_sessions(20).len() == 1
    });
    wait_for_state(&engine, RecordingState::Recording);
    w.run_game(false);
    wait_for_state(&engine, RecordingState::Waiting);
    assert!(engine.settled());
    wait_for("the second run", || engine.recent_sessions(20).len() == 2);
    engine.shutdown();

    let runs = engine.recent_sessions(20);
    let (last, first) = (&runs[0], &runs[1]);
    assert!(first.started_at <= last.started_at && first.duration_ms > 0);
    assert_eq!((first.failed, last.failed), (true, false));
    assert_eq!(
        (first.frames, first.late_frames, first.skipped_frames),
        (500, 3, 2)
    );
    assert_eq!((first.rounds, first.clips), (2, 1));
    assert_eq!((last.rounds, last.clips), (0, 0));
    assert_eq!(first.encoder, "fake");
    assert!(first.warnings.contains(&"mic-missing".into()), "{first:?}");
    assert_eq!(engine.recent_sessions(1), runs[..1]);
}

#[test]
fn settled_waits_for_the_last_clip() {
    let w = World::new("settled");
    let (hook, wait, go) = blocker();
    *w.media.before_cut.lock().unwrap() = Some(hook);
    let (engine, mut cs2) = w.recording();
    assert!(!engine.settled(), "a recording is on");
    cs2.live();
    cs2.kill();
    wait_for("the kill", || engine.status().kills == 1);
    w.run_game(false);
    wait_for_state(&engine, RecordingState::Waiting);
    let waiting = {
        let engine = engine.clone();
        std::thread::spawn(move || (engine.settled(), clips(&engine).len()))
    };
    wait.recv().unwrap();
    std::thread::sleep(MS(50));
    assert!(!waiting.is_finished());
    go.send(()).unwrap();
    assert_eq!(waiting.join().unwrap(), (true, 1));
    engine.shutdown();
}

#[test]
fn a_port_in_use_is_only_a_warning() {
    let mut w = World::new("port");
    let other = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    w.port = other.local_addr().unwrap().port();
    let engine = w.start();
    wait_for("the warning", || warns(&engine, "gsi-port"));
    drop(other);
    wait_for("the warning to go", || !warns(&engine, "gsi-port"));
    engine.shutdown();
}

#[test]
fn a_hotkey_that_does_not_work_is_a_warning_after_all_others() {
    let mut w = World::new("hotkey");
    let other = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    w.port = other.local_addr().unwrap().port();
    let engine = w.start();
    engine.set_hotkey_problem(Some("F9 is taken.".into()));
    wait_for("both warnings", || engine.status().warnings.len() == 2);
    let last = engine.status().warnings.pop().unwrap();
    assert_eq!((&*last.code, &*last.message), ("hotkey", "F9 is taken."));
    engine.set_hotkey_problem(None);
    wait_for("the warning to go", || !warns(&engine, "hotkey"));
    engine.shutdown();
}

#[test]
fn a_running_game_must_restart_for_a_new_config() {
    let w = World::new("cfg");
    w.run_game(true);
    let engine = w.start();
    wait_for("the warning", || warns(&engine, "restart-cs2"));
    w.cs2().menu(); // it does report, so all is well
    wait_for("the warning to go", || !warns(&engine, "restart-cs2"));
    engine.shutdown();
    // Now the file is there.
    let mut again = World::new("cfg-again");
    fs::copy(
        w.dir.join("cfg").join(skulltape_engine::CFG_NAME),
        again.dir.join("cfg").join(skulltape_engine::CFG_NAME),
    )
    .unwrap();
    again.port = w.cs2().port;
    again.run_game(true);
    let engine = again.start();
    wait_for_state(&engine, RecordingState::Recording);
    assert!(!warns(&engine, "restart-cs2"));
    engine.shutdown();
}

#[test]
fn junk_and_strangers_change_nothing() {
    let w = World::new("junk");
    let (engine, mut cs2) = w.recording();
    // Never finishes its request.
    let mut stuck = TcpStream::connect(("127.0.0.1", cs2.port)).unwrap();
    write!(
        stuck,
        "POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 5000\r\n\r\nabc"
    )
    .unwrap();
    assert_eq!(cs2.post(b"junk"), 400);
    assert_eq!(cs2.post(b"[1,2]"), 400);
    assert_eq!(cs2.post(b""), 400);
    assert_eq!(cs2.post(&vec![b' '; 2 << 20]), 413);
    let token = std::mem::replace(&mut cs2.token, "wrong".into());
    cs2.live();
    cs2.token = token;
    cs2.send(json!({"provider": 7, "map": [], "player": "x"}));
    cs2.menu();
    assert_eq!(engine.status().round, None);
    cs2.live();
    wait_for("the round", || engine.status().round == Some(1));
    engine.shutdown();
}

#[test]
fn settings_apply_from_the_next_recording() {
    let w = World::new("settings");
    let (engine, mut cs2) = w.recording();
    assert_eq!(w.config()["fps"], 60);
    let folder = w.dir.join("elsewhere");
    let old = engine.library();
    engine
        .set_settings(Settings {
            fps: 120,
            folder: folder.clone(),
            record_mic: false,
            ..engine.settings()
        })
        .unwrap();
    assert!(engine
        .set_settings(Settings {
            folder: "Z:/no/such/drive".into(),
            ..engine.settings()
        })
        .is_err());
    assert_eq!(
        (engine.settings().fps, engine.settings().folder),
        (120, folder.clone())
    );
    cs2.live();
    cs2.kill();
    cs2.menu();
    wait_for("the clip in the old folder", || old.groups().len() == 1);
    assert_eq!(w.config()["fps"], 60);

    w.run_game(false);
    wait_for("the end", || {
        engine.status().state == RecordingState::Waiting && engine.library().groups().is_empty()
    });
    w.run_game(true);
    wait_for_state(&engine, RecordingState::Recording);
    assert_eq!(
        (&w.config()["fps"], &w.config()["mic_device"]),
        (&json!(120), &Value::Null)
    );
    cs2.live();
    cs2.kill();
    cs2.menu();
    wait_for("the clip in the new folder", || clips(&engine).len() == 1);
    let new = clips(&engine).remove(0);
    assert!(new.file.starts_with(&folder));
    // The match goes on there, so the new folder knows it too.
    assert_eq!(new.match_id, old.groups()[0].info.id);
    assert!(new.file.with_file_name("match.json").exists());
    engine.shutdown();
}

#[test]
fn says_what_is_wrong_with_the_sources() {
    let w = World::new("sources");
    w.health(json!({"peaks": [0.5, 0.0, 0.0]}));
    let (engine, _) = w.recording();
    wait_for("mic silence", || warns(&engine, "mic-silent"));
    w.health(json!({"mic": "missing", "picture": "failed", "game": "failed", "keys": "failed"}));
    for code in ["mic-missing", "no-picture", "no-game-audio", "no-keys"] {
        wait_for(code, || warns(&engine, code));
    }
    w.seen.lock().unwrap().game.as_mut().unwrap().minimized = true;
    wait_for("minimized", || {
        warns(&engine, "minimized") && !warns(&engine, "no-picture")
    });
    w.seen.lock().unwrap().game.as_mut().unwrap().minimized = false;
    w.health(json!({}));
    wait_for("all well", || engine.status().warnings.is_empty());
    engine.shutdown();
}

#[test]
fn warns_when_cs2_goes_quiet_in_a_match() {
    let mut w = World::new("quiet");
    w.timing.gsi_silent = MS(100);
    let (engine, mut cs2) = w.recording();
    cs2.live();
    wait_for("the warning", || warns(&engine, "gsi-silent"));
    cs2.menu();
    wait_for("the warning to go", || !warns(&engine, "gsi-silent"));
    engine.shutdown();
}

#[test]
fn warns_about_the_cpu_encoder() {
    for chosen in [false, true] {
        let mut w = World::new(&format!("x264-{chosen}"));
        if chosen {
            w.settings.encoder = "x264".into();
        } else {
            fs::write(w.dir.join("orders/no-gpu"), "").unwrap();
        }
        let (engine, _) = w.recording();
        assert_eq!(engine.status().encoder.as_deref(), Some("obs_x264"));
        assert_eq!(
            warns(&engine, "x264"),
            !chosen,
            "no warning for what was chosen on purpose"
        );
        engine.shutdown();
    }
}

#[test]
fn time_in_the_menu_does_not_fill_the_disk() {
    let mut w = World::new("idle");
    w.timing.idle_split = MS(50);
    let (engine, mut cs2) = w.recording();
    let files = || {
        w.work_files()
            .into_iter()
            .filter(|f| f.ends_with(".mp4"))
            .collect::<Vec<_>>()
    };
    wait_for(
        "a new file and no old one",
        || matches!(&files()[..], [f] if f.ends_with("round_4.mp4")),
    );
    cs2.live();
    wait_for("the round", || engine.status().round == Some(1));
    w.record(30);
    let during = files();
    w.record(150);
    assert_eq!(files(), during, "never during a round");
    engine.shutdown();
}

#[test]
fn a_clip_can_be_cut_again() {
    let w = World::new("recut");
    let (engine, mut cs2) = w.recording();
    cs2.live();
    w.record(200);
    cs2.kill();
    cs2.win();
    w.record(150);
    cs2.menu();
    wait_for("the clip", || clips(&engine).len() == 1);
    let patch = ClipPatch {
        name: Some(Some("Clutch".into())),
        ..ClipPatch::default()
    };
    let old = engine.patch(&clips(&engine)[0].id, &patch).unwrap();
    let length = old.round_duration_ms.unwrap();
    let new = engine
        .recut(
            &old.id,
            Span {
                start_ms: 70,
                end_ms: length,
            },
        )
        .unwrap();
    assert_eq!(
        new.started_at,
        old.round_started_at.unwrap() + 50,
        "the keyframe before"
    );
    assert_eq!(
        video(&new.file),
        (new.started_at, new.started_at + new.duration_ms)
    );
    assert_eq!((&new.round_file, &new.name), (&old.round_file, &old.name));
    assert_eq!(engine.library().clip(&old.id), Some(new.clone()));
    assert!(new.file != old.file && !old.file.exists() && new.thumbnail.unwrap().exists());
    fs::remove_file(old.round_file.unwrap()).unwrap();
    assert!(engine
        .recut(
            &old.id,
            Span {
                start_ms: 0,
                end_ms: 100
            }
        )
        .is_err());
    engine.shutdown();
}

#[test]
fn a_clip_deleted_while_it_is_cut_again_leaves_nothing() {
    let w = World::new("recut-deleted");
    let (engine, mut cs2) = w.recording();
    cs2.live();
    w.record(100);
    cs2.kill();
    cs2.menu();
    wait_for("the clip", || clips(&engine).len() == 1);
    let clip = clips(&engine).remove(0);
    let (hook, wait, go) = blocker();
    *w.media.before_thumbnail.lock().unwrap() = Some(hook);
    let end_ms = clip.round_duration_ms.unwrap();
    let whole = Span {
        start_ms: 0,
        end_ms,
    };
    let cut = {
        let (engine, id) = (engine.clone(), clip.id.clone());
        std::thread::spawn(move || engine.recut(&id, whole))
    };
    wait.recv().unwrap();
    engine.library().delete(&clip.id).unwrap();
    go.send(()).unwrap();
    let error = cut.join().unwrap().unwrap_err();
    assert_eq!(error.to_string(), "This clip no longer exists.");
    let left: Vec<_> = w
        .files()
        .into_iter()
        .filter(|f| f.starts_with("clips/"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    engine.shutdown();
}

#[test]
fn recorded_keys_go_beside_the_clip() {
    let mut w = World::new("keys");
    w.settings.record_keys = true;
    w.settings.new_clip_keys = Some(skulltape_types::effects::Keys {
        on: true,
        slant: 12.0,
        ..Default::default()
    });
    w.bind(1, &[("w", "<unbound>"), ("UPARROW", "+forward")]);
    std::thread::sleep(MS(30));
    w.bind(2, &[("MOUSE5", "+jump")]); // another account on this PC, used last
    let (engine, mut cs2) = w.recording();
    let config: Config = serde_json::from_value(w.config()).unwrap();
    let keys = config.keys.unwrap();
    assert!(keys.actions.contains(&(Key::Mouse(5), KeyAction::Jump)));

    w.buy_time(&mut cs2, 2);
    w.record(40);
    cs2.kill();
    w.record(80);
    cs2.win();
    w.buy_time(&mut cs2, 3);
    cs2.kill();
    w.record(80);
    cs2.win();
    cs2.menu();
    wait_for("the clips", || clips(&engine).len() == 2);
    let library = engine.library();
    let made = clips(&engine);
    for c in &made {
        assert_eq!(c.keys, Some(c.file.with_extension("keys")));
        let look = &c.effects.as_ref().unwrap().keys;
        assert!(look.on && look.slant == 12.0);
        let log = library.key_log(&c.id).unwrap().unwrap();
        // The keys of the account that plays.
        let label = |action| log.labels.iter().find(|l| l.action == action);
        assert_eq!(label(KeyAction::Forward).unwrap().label, "Up");
        let start = c.round_started_at.unwrap();
        let end = start + c.round_duration_ms.unwrap();
        assert!(log.events.iter().all(|e| (start..=end).contains(&e.at)));
        let of = |action| log.events.iter().filter(move |e| e.action == action);
        assert_eq!(of(KeyAction::Fire).count(), 2, "{log:?}");
        assert_eq!(of(KeyAction::Fire).next().unwrap().at, c.kills[0].at);
        let forward: Vec<_> = of(KeyAction::Forward).map(|e| e.down).collect();
        assert_eq!(forward, [true, false], "{log:?}");
    }
    // Held through the split, so the second round starts with it.
    let second = library.key_log(&made[1].id).unwrap().unwrap();
    assert_eq!(second.events[0].at, made[1].round_started_at.unwrap());

    // They follow the clip to its new file.
    let old = &made[0];
    let want = Span {
        start_ms: 0,
        end_ms: old.round_duration_ms.unwrap(),
    };
    let log = library.key_log(&old.id).unwrap();
    let new = engine.recut(&old.id, want).unwrap();
    assert!(new.keys != old.keys && !old.keys.as_ref().unwrap().exists());
    assert_eq!(library.key_log(&new.id).unwrap(), log);
    // And a clip without them can still be cut.
    fs::remove_file(new.keys.unwrap()).unwrap();
    assert_eq!(engine.recut(&old.id, want).unwrap().keys, None);
    engine.shutdown();
    assert!(w.work_files().is_empty(), "{:?}", w.work_files());
}

#[test]
fn keys_survive_a_crash_and_broken_ones_cost_no_clip() {
    let mut w = World::new("keycrash");
    w.settings.record_keys = true;
    let (engine, mut cs2) = w.recording();
    cs2.live();
    w.record(60);
    cs2.kill();
    let keys = |w: &World| {
        let files = w.work_files();
        let file = files.iter().find(|f| f.ends_with(KEYS_FILE)).cloned();
        file.map(|f| w.settings.folder.join(f))
    };
    let jobs = |w: &World| w.work_files().iter().any(|f| f.ends_with("round_1.json"));
    let fired = |w: &World| {
        fs::read_to_string(keys(w).unwrap())
            .unwrap()
            .contains("\"fire\",\"down\"")
    };
    wait_for("the job file and the shot", || jobs(&w) && fired(&w));
    w.record(80);
    // Copied once: that holds up the fake recorder's files, and it may crash over it.
    let whole = w.crash_copy("keycrash-whole");
    let broken = whole.crash_copy("keycrash-broken");
    fs::write(keys(&broken).unwrap(), b"\xff\0{\n[]\n").unwrap();
    for (copy, has_keys) in [(whole, true), (broken, false)] {
        let clips = recovered(&copy);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].keys.is_some(), has_keys);
        assert!(clips[0].keys.iter().all(|k| k.exists()));
    }
    engine.shutdown();
}

#[test]
fn the_key_recorder_hears_when_the_player_types() {
    let mut w = World::new("typing");
    w.settings.record_keys = true;
    let (engine, mut cs2) = w.recording();
    // One of each recorder so far.
    let keys = || -> Vec<String> {
        let files = w
            .work_files()
            .into_iter()
            .filter(|f| f.ends_with(KEYS_FILE));
        let read = |f| fs::read_to_string(w.settings.folder.join(f)).unwrap();
        files.map(read).collect()
    };
    let last = |down: bool| {
        let end = format!("\"down\":{down}}}");
        keys().iter().all(|k| k.trim_end().ends_with(&end))
    };
    cs2.live();
    wait_for("playing", || last(true));
    let typing =
        json!({"provider": {"steamid": "1"}, "player": {"steamid": "1", "activity": "textinput"}});
    cs2.send(typing);
    wait_for("typing", || last(false));
    // A recorder that starts in the middle of it all is told where things are.
    cs2.live();
    wait_for("playing again", || last(true));
    w.order("crash");
    wait_for("the restart", || {
        engine.status().state == RecordingState::Recording && !warns(&engine, "recorder-failed")
    });
    wait_for("its first key", || keys().len() == 2 && last(true));
    engine.shutdown();
}

#[test]
fn does_nothing_until_the_setup_is_done() {
    let mut w = World::new("setup");
    w.settings.onboarded = false;
    let suggested = w.dir.join("suggested");
    w.settings.folder = suggested.clone();
    let cfg = w.dir.join("cfg").join(skulltape_engine::CFG_NAME);
    w.run_game(true);
    let engine = w.start();
    w.seen.lock().unwrap().voice = Some("ts3client_win64.exe".into());
    wait_for("a look at the programs", || {
        engine.status().voice_app.as_deref() == Some("TeamSpeak 3")
    });
    assert_eq!(
        (engine.status().state, engine.status().warnings.len()),
        (RecordingState::Waiting, 0)
    );
    assert!(!cfg.exists() && w.work_files().is_empty());
    assert!(!suggested.exists(), "nobody agreed to this folder yet");

    let folder = w.dir.join("chosen");
    engine
        .set_settings(Settings {
            onboarded: true,
            folder: folder.clone(),
            ..engine.settings()
        })
        .unwrap();
    wait_for_state(&engine, RecordingState::Recording);
    assert!(cfg.exists());
    wait_for("the warning", || warns(&engine, "restart-cs2"));
    assert!(
        folder.join("work").exists() && !suggested.exists(),
        "the suggested folder was not used"
    );
    engine.shutdown();
}

#[test]
fn the_settings_name_the_cs2_folder_and_the_voice_app() {
    let mut w = World::new("named");
    w.cfg_dir = None;
    let csgo = w.dir.join("My CS2/game/csgo");
    w.settings.cs2_folder = Some(csgo.clone());
    w.settings.voice_app = "mumble.exe".into();
    w.run_game(true);
    let engine = w.start();
    wait_for("the warning", || warns(&engine, "gsi-config"));
    let voice = || w.config()["voice_exes"].clone();
    wait_for("the voice app", || voice() == json!(["mumble.exe"]));

    // Fixed while everything runs.
    let right = w.dir.join("Other/game/csgo");
    fs::create_dir_all(right.join("cfg")).unwrap();
    let settings = Settings {
        cs2_folder: Some(right.clone()),
        voice_app: "none".into(),
        ..engine.settings()
    };
    engine.set_settings(settings).unwrap();
    wait_for("the config file", || {
        right.join("cfg").join(skulltape_engine::CFG_NAME).exists()
    });
    wait_for("the warning to go", || !warns(&engine, "gsi-config"));
    assert_eq!(
        voice(),
        json!(["mumble.exe"]),
        "the voice app waits for the next recording"
    );
    w.run_game(false);
    wait_for("the end", || {
        engine.status().state == RecordingState::Waiting && engine.status().encoder.is_none()
    });
    w.run_game(true);
    wait_for("the new choice", || voice() == json!([]));
    engine.shutdown();
}

#[test]
fn the_targets_win_over_the_settings() {
    let mut w = World::new("targets");
    w.voice = Some("fake.exe".into());
    w.settings.cs2_folder = Some(w.dir.join("elsewhere"));
    let (engine, _) = w.recording(); // finds the config file in `cfg_dir`
    assert_eq!(w.config()["voice_exes"], json!(["fake.exe"]));
    engine.shutdown();
}

#[test]
fn an_unplugged_drive_is_a_warning_and_comes_back() {
    let mut w = World::new("drive");
    // A file where the folder should be is as unusable as a missing drive.
    let folder = w.dir.join("drive");
    fs::write(&folder, "").unwrap();
    w.settings.folder = folder.clone();
    let (engine, mut cs2) = w.recording();
    assert!(warns(&engine, "folder-missing"));
    cs2.live();
    cs2.kill();
    cs2.menu();
    wait_for("the clip in the spare folder", || clips(&engine).len() == 1);
    assert!(clips(&engine)[0].file.starts_with(w.dir.join("spare")));
    fs::remove_file(&folder).unwrap();
    w.run_game(false);
    wait_for("the end", || {
        engine.status().state == RecordingState::Waiting && engine.status().encoder.is_none()
    });
    w.run_game(true);
    wait_for("the warning to go", || !warns(&engine, "folder-missing"));
    wait_for_state(&engine, RecordingState::Recording);
    assert!(folder.join("work").exists());
    engine.shutdown();
}

#[test]
fn changing_the_folder_back_during_a_recording_changes_nothing() {
    let w = World::new("back");
    let (engine, mut cs2) = w.recording();
    let library = engine.library();
    for folder in [w.dir.join("elsewhere"), w.settings.folder.clone()] {
        engine
            .set_settings(Settings {
                folder,
                ..engine.settings()
            })
            .unwrap();
    }
    cs2.live();
    cs2.kill();
    cs2.menu();
    w.run_game(false);
    wait_for("the clip", || clips(&engine).len() == 1);
    engine.shutdown();
    assert!(std::sync::Arc::ptr_eq(&library, &engine.library()));
}
