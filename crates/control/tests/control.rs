//! Every operation against a library in memory, called as a client would.
use serde_json::{json, Value};
use skulltape_control::{
    answer, ask, connect,
    fake::{Fake, JPEG},
    from_base64, ops, pipe_name, serve, Code, Done, Failure, Reply, Request, Trouble,
};
use skulltape_types::{Span, Track};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

fn request(op: &str, args: Value) -> Request {
    Request {
        op: op.into(),
        args: args.as_object().cloned().unwrap_or_default(),
    }
}

fn reply(host: &Fake, op: &str, args: Value) -> Reply {
    answer(
        host,
        request(op, args),
        &mut |_| {},
        &AtomicBool::new(false),
    )
}

#[track_caller]
fn ok(host: &Fake, op: &str, args: Value) -> Value {
    match reply(host, op, args) {
        Reply::Ok(done) => done.data,
        other => panic!("{op}: {other:?}"),
    }
}

#[track_caller]
fn no(host: &Fake, op: &str, args: Value) -> Failure {
    match reply(host, op, args) {
        Reply::Error(failure) => failure,
        other => panic!("{op}: {other:?}"),
    }
}

fn ids(list: &Value) -> Vec<&str> {
    list["clips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect()
}

#[test]
fn nothing_works_until_it_is_switched_on() {
    let host = Fake::default();
    host.settings.lock().unwrap().agent_control = false;
    for op in ops::OPS {
        let failure = no(&host, op.name, json!({}));
        assert_eq!(failure.code, Code::Off, "{}", op.name);
        assert!(failure.message.contains("Settings > App"));
    }
    // The switch counts at once.
    host.settings.lock().unwrap().agent_control = true;
    ok(&host, "status", json!({}));
}

#[test]
fn what_an_agent_must_not_do_does_not_exist() {
    let host = Fake::default();
    for op in [
        "delete_clip",
        "delete_montage",
        "set_settings",
        "reveal",
        "upload",
        "",
    ] {
        let failure = no(&host, op, json!({}));
        assert_eq!(failure.code, Code::BadRequest);
        assert!(failure.message.contains("list_clips"));
    }
    // No operation takes a file or folder.
    for arg in ops::OPS.iter().flat_map(|op| op.args) {
        assert!(
            !["file", "path", "folder", "out", "to"].contains(&arg.name),
            "{}",
            arg.name
        );
    }
}

#[test]
fn arguments_are_checked() {
    let host = Fake::default();
    let says = |op, args, text: &str| {
        let failure = no(&host, op, args);
        assert!(failure.message.contains(text), "{}", failure.message);
        assert_eq!(failure.code, Code::BadRequest);
    };
    says(
        "get_clip",
        json!({}),
        "`clip` is missing: Clip id from list_clips",
    );
    says("get_clip", json!({"clip": 3}), "`clip` must be text");
    says("get_clip", json!({"clip": "x".repeat(300)}), "too long");
    says(
        "get_clip",
        json!({"clip": "latest", "id": 1}),
        "no argument `id` here. Possible: `clip`",
    );
    says("status", json!({"a": 1}), "Possible: none");
    says("list_clips", json!({"limit": 0}), "from 1 to 50");
    says("list_clips", json!({"limit": 1.5}), "whole number");
    says(
        "clip_frame",
        json!({"clip": "latest", "at": -1}),
        "0 or more",
    );
    says(
        "clip_frame",
        json!({"clip": "latest", "at": 1e300}),
        "number of seconds",
    );
    says(
        "export_clip",
        json!({"clip": "latest", "copy": "yes"}),
        "true or false",
    );
    // Harmless differences are fine.
    ok(&host, "list_clips", json!({"limit": 2.0, "map": null}));
    let failure = no(&host, "get_clip", json!({"clip": "..\\..\\secret"}));
    assert!(failure.code == Code::Refused && failure.message.contains("list_clips"));
}

#[test]
fn list() {
    let host = Fake::default();
    let all = ok(&host, "list_clips", json!({}));
    assert_eq!(ids(&all), ["m2_r7", "m1_r14", "m1_r3"]);
    assert_eq!(all["found"], 3);
    let line = &all["clips"][1];
    assert_eq!(line["title"], "Mirage R14 3K");
    assert_eq!(
        (&line["weapons"], &line["headshots"]),
        (&json!("ak47, awp"), &json!(1))
    );
    assert!(
        serde_json::to_string(line).unwrap().len() < 200,
        "a line must stay short"
    );

    let find = |args| ids(&ok(&host, "list_clips", args)).join(" ");
    assert_eq!(find(json!({"map": "Dust 2"})), "m2_r7");
    assert_eq!(find(json!({"map": "de_mirage", "min_kills": 2})), "m1_r14");
    assert_eq!(find(json!({"weapon": "AK-47"})), "m1_r14 m1_r3");
    assert_eq!(find(json!({"min_headshots": 5})), "m2_r7");
    assert_eq!(find(json!({"favourites": true})), "");
    // Local days, whatever the time zone of this PC.
    let day = |i: usize| all["clips"][i]["when"].as_str().unwrap()[..10].to_owned();
    assert_eq!(find(json!({"until": day(1)})), "m1_r14 m1_r3");
    assert_eq!(find(json!({"since": day(0)})), "m2_r7");
    let short = ok(&host, "list_clips", json!({"limit": 1}));
    assert_eq!((ids(&short).len(), &short["found"]), (1, &json!(3)));
    let none = ok(&host, "list_clips", json!({"weapon": "negev"}));
    assert!(none["note"]
        .as_str()
        .unwrap()
        .contains("Weapons: ak47, awp, deagle"));
    assert!(no(&host, "list_clips", json!({"since": "Tuesday"}))
        .message
        .contains("yesterday"));

    host.groups.lock().unwrap().clear();
    assert_eq!(ok(&host, "list_clips", json!({}))["found"], 0);
    assert!(no(&host, "get_clip", json!({"clip": "latest"}))
        .message
        .contains("no clips yet"));
}

#[test]
fn details() {
    let host = Fake::default();
    host.change("m1_r14", |c| c.late_kills = 1).unwrap();
    let c = ok(&host, "get_clip", json!({"clip": "m1_r14"}));
    assert_eq!(c["title"], "Mirage R14 4K");
    assert_eq!(
        c["match"],
        json!({"mode": "competitive", "result": "win", "score": "13:9"})
    );
    assert_eq!(c["seconds"], 20.0);
    assert_eq!(
        c["kills"][1],
        json!({"number": 2, "at": 9.5, "weapon": "awp", "headshot": false})
    );
    assert_eq!(c["kills_at_unknown_time"], 1);
    assert_eq!(c["trim"], Value::Null);
    assert_eq!(c["can_extend"], json!({"before": 10.0, "after": 30.0}));
    assert_eq!(c["tracks"]["voice"], json!({"on": true, "volume": 100}));
    assert_eq!(c["file"], r"C:\clips\m1_r14.mp4");
    // The order it was written in.
    assert_eq!(c.as_object().unwrap().keys().next().unwrap(), "id");

    host.change("m1_r14", |c| c.round_file = None).unwrap();
    assert_eq!(
        ok(&host, "get_clip", json!({"clip": "m1_r14"}))["can_extend"],
        Value::Null
    );
}

#[test]
fn trim_by_kills() {
    let host = Fake::default();
    let trim = |mut args: Value| {
        args["clip"] = "m1_r14".into();
        ok(&host, "trim_clip", args)
    };
    // Kills at 6, 9.5 and 15 s.
    let two = trim(json!({"first_kill": -2}));
    assert_eq!(two["trim"], json!({"start": 6.5, "end": 17.0}));
    assert_eq!(
        (&two["kills_inside"], &two["seconds"]),
        (&json!([2, 3]), &json!(10.5))
    );
    assert_eq!(two.get("note"), None);
    let first = trim(json!({"first_kill": 1, "last_kill": 1, "before": 1, "after": 0.5}));
    assert_eq!(first["trim"], json!({"start": 5.0, "end": 6.5}));
    // Also the neighbour that is caught by a long lead.
    assert_eq!(
        trim(json!({"first_kill": 2, "before": 4}))["kills_inside"],
        json!([1, 2, 3])
    );
    let long = trim(json!({"before": 8}));
    assert_eq!(long["trim"], json!({"start": 0.0, "end": 17.0}));
    assert!(long["note"].as_str().unwrap().contains("only 6 s before"));
    // All of it is no trim.
    assert_eq!(
        trim(json!({"before": 60, "after": 60}))["trim"],
        Value::Null
    );

    let says = |mut args: Value, text: &str| {
        args["clip"] = "m1_r14".into();
        let failure = no(&host, "trim_clip", args);
        assert!(failure.message.contains(text), "{}", failure.message);
    };
    says(
        json!({"first_kill": 4}),
        "first_kill must be 1 to 3, or -1 to -3",
    );
    says(json!({"last_kill": 0}), "last_kill must be");
    says(json!({"first_kill": -4}), "first_kill must be");
    says(
        json!({"first_kill": 3, "last_kill": 1}),
        "first_kill comes after last_kill",
    );
    host.change("m1_r14", |c| c.kills.clear()).unwrap();
    says(json!({"first_kill": 1}), "no kill with a known time");
}

#[test]
fn trim_by_time() {
    let host = Fake::default();
    let span = |start_ms, end_ms| Some(Span { start_ms, end_ms });
    let saved = || host.groups.lock().unwrap()[0].clips[0].trim;
    ok(
        &host,
        "trim_clip",
        json!({"clip": "latest", "start": 2.25, "end": 9}),
    );
    assert_eq!(saved(), span(2250, 9000));
    // The length as we showed it may be rounded up.
    ok(
        &host,
        "trim_clip",
        json!({"clip": "latest", "start": 5, "end": 20.004}),
    );
    assert_eq!(saved(), span(5000, 20_000));
    for (args, text) in [
        (
            json!({"clip": "latest", "start": 5, "end": 25}),
            "only 20 s long",
        ),
        (
            json!({"clip": "latest", "start": 9, "end": 5}),
            "at least half a second",
        ),
        (
            json!({"clip": "latest", "start": 5, "first_kill": 1}),
            "exactly one",
        ),
        (
            json!({"clip": "latest", "clear": true, "end": 5}),
            "exactly one",
        ),
        (json!({"clip": "latest"}), "exactly one"),
    ] {
        let message = no(&host, "trim_clip", args).message;
        assert!(message.contains(text), "{message}");
    }
    assert_eq!(
        saved(),
        span(5000, 20_000),
        "a refused trim changes nothing"
    );
    ok(&host, "trim_clip", json!({"clip": "latest", "clear": true}));
    assert_eq!(saved(), None);
}

#[test]
fn extend() {
    let host = Fake::default();
    ok(
        &host,
        "trim_clip",
        json!({"clip": "latest", "start": 2, "end": 9}),
    );
    let c = ok(
        &host,
        "extend_clip",
        json!({"clip": "latest", "before": 4, "after": 100}),
    );
    // The clip was 10 to 30 s of the round of 60 s.
    assert_eq!(host.calls.lock().unwrap().as_slice(), ["recut 6000-60000"]);
    assert_eq!(
        (&c["seconds"], &c["kills"][0]["at"]),
        (&json!(54.0), &json!(8.0))
    );
    assert_eq!(c["can_extend"], json!({"before": 6.0, "after": 0.0}));
    let note = c["note"].as_str().unwrap();
    assert!(
        note.contains("less than you asked") && note.contains("trim was removed"),
        "{note}"
    );

    let nothing_left = no(&host, "extend_clip", json!({"clip": "latest", "after": 1})).message;
    assert!(
        nothing_left.contains("6 s before and 0 s after"),
        "{nothing_left}"
    );
    assert!(no(&host, "extend_clip", json!({"clip": "latest"}))
        .message
        .contains("how many seconds"));
    host.change("m2_r7", |c| c.round_file = None).unwrap();
    assert!(
        no(&host, "extend_clip", json!({"clip": "latest", "before": 1}))
            .message
            .contains("no longer kept")
    );
}

#[test]
fn tracks_and_favourite() {
    let host = Fake::default();
    // An old clip may lack a track.
    host.change("m2_r7", |c| c.mix.retain(|m| m.track != Track::Mic))
        .unwrap();
    let c = ok(
        &host,
        "set_tracks",
        json!({"clip": "latest", "voice": false, "mic_volume": 50}),
    );
    let want = json!({"game": {"on": true, "volume": 100}, "voice": {"on": false, "volume": 100}, "mic": {"on": true, "volume": 50}});
    assert_eq!(c["tracks"], want);
    ok(
        &host,
        "set_tracks",
        json!({"clip": "latest", "game": false}),
    );
    assert_eq!(
        ok(&host, "get_clip", json!({"clip": "latest"}))["tracks"]["voice"]["on"],
        false
    );
    assert!(no(&host, "set_tracks", json!({"clip": "latest"}))
        .message
        .contains("what to change"));

    ok(
        &host,
        "set_favourite",
        json!({"clip": "m1_r3", "favourite": true}),
    );
    let list = ok(&host, "list_clips", json!({"favourites": true}));
    assert_eq!(
        (ids(&list), &list["clips"][0]["favourite"]),
        (vec!["m1_r3"], &json!(true))
    );
}

#[test]
fn names() {
    let host = Fake::default();
    let rename = |mut args: Value| {
        args["clip"] = "m1_r14".into();
        ok(&host, "rename_clip", args)
    };
    let find = |name: &str| ids(&ok(&host, "list_clips", json!({"name": name}))).join(" ");
    let details = || ok(&host, "get_clip", json!({"clip": "m1_r14"}));
    assert_eq!(find("1v3"), "", "clips without a name");
    assert_eq!(details().get("name"), None);

    let first = rename(json!({"name": " The 1v3,\nclutch! "}));
    assert_eq!(first["name"], "The 1v3,clutch!");
    assert_eq!(first["name_before"], Value::Null);
    assert_eq!(first["title"], "Mirage R14 3K", "still says which round");
    assert_eq!(details()["name"], "The 1v3,clutch!");
    let line = &ok(&host, "list_clips", json!({}))["clips"][1];
    assert_eq!(line["name"], "The 1v3,clutch!");
    for text in ["the 1V3", "1v3 clutch", "clutch!", " The "] {
        assert_eq!(find(text), "m1_r14", "{text}");
    }
    assert_eq!(find("clutch?1"), "");
    assert_eq!(find("🔥"), "", "nothing to compare is not a match");

    // The answer is enough to put it back.
    let second = rename(json!({"name": "Ace 🔥"}));
    assert_eq!(second["name_before"], "The 1v3,clutch!");
    assert_eq!(find("🔥"), "m1_r14");
    rename(json!({"name": second["name_before"]}));
    assert_eq!(details()["name"], "The 1v3,clutch!");
    assert_eq!(
        rename(json!({"name": "x".repeat(150)}))["name"],
        "x".repeat(80)
    );

    let cleared = rename(json!({"name": " "}));
    assert_eq!(cleared["name"], Value::Null);
    assert_eq!(cleared["name_before"], "x".repeat(80));
    assert_eq!(details().get("name"), None);
    // Not by leaving it out.
    let message = no(&host, "rename_clip", json!({"clip": "m1_r14"})).message;
    assert!(message.contains("`name` is missing"), "{message}");
}

#[test]
fn effects() {
    let host = Fake::default();
    let all = ok(&host, "list_effects", json!({}));
    assert_eq!(all["presets"][0]["name"], "Clean");
    assert!(
        all.to_string().len() < 4000,
        "{} is much for a model",
        all.to_string().len()
    );
    let zoom = ok(&host, "list_effects", json!({"effect": "Punch zoom"}));
    assert_eq!(
        zoom["values"][0],
        json!({"name": "zoom.amount", "possible": "0 to 60 %", "default": 12.0})
    );

    let set = ok(
        &host,
        "set_effects",
        json!({"clip": "latest", "preset": "clean", "set": "zoom.amount=20, blur=off,"}),
    );
    assert_eq!(set["effects"]["zoom"]["amount"], 20.0);
    assert_eq!(set["effects"]["blur"], Value::Null, "switched off");
    assert_eq!(set["effects"]["colour"]["saturation"], 108.0);
    ok(
        &host,
        "set_effects",
        json!({"clip": "latest", "set": "keys=on"}),
    );
    let clip = ok(&host, "get_clip", json!({"clip": "latest"}));
    assert_eq!(clip["effects"]["zoom"]["amount"], 20.0, "the rest stays");
    assert!(clip["effects"]["keys"].is_object());
    ok(
        &host,
        "set_effects",
        json!({"clip": "latest", "keys": "slant", "set": "keys.x=20, keys.hidden=none, keys.moved=jump 0 12.5"}),
    );
    let both = ok(
        &host,
        "set_effects",
        json!({"clip": "latest", "preset": "clean", "set": "zoom.amount=20"}),
    );
    let keys = &both["effects"]["keys"];
    assert_eq!((&keys["slant"], &keys["x"]), (&json!(14.0), &json!(20.0)));
    assert_eq!(
        (&keys["hidden"], &keys["moved"][0]["y"]),
        (&json!([]), &json!(12.5))
    );
    ok(&host, "export_clip", json!({"clip": "latest"}));
    let sent = host.exports.lock().unwrap()[0].effects.clone().unwrap();
    assert!(sent.zoom.on && sent.zoom.amount == 20.0);

    for (args, says) in [
        (json!({"clip": "latest"}), "Give preset, keys or set"),
        (
            json!({"clip": "latest", "keys": "x"}),
            "Possible: Clean, Wire",
        ),
        (
            json!({"clip": "latest", "clear": true, "set": "zoom=on"}),
            "Give preset, keys or set",
        ),
        (
            json!({"clip": "latest", "preset": "x"}),
            "Possible: Clean, Impact",
        ),
        (json!({"clip": "latest", "set": "zoom"}), "name=value"),
        (
            json!({"clip": "latest", "set": "zoom.amount=900"}),
            "0 to 60",
        ),
    ] {
        let failure = no(&host, "set_effects", args);
        assert!(failure.message.contains(says), "{}", failure.message);
    }
    let cleared = ok(
        &host,
        "set_effects",
        json!({"clip": "latest", "clear": true}),
    );
    assert_eq!(cleared["effects"], Value::Null);
}

#[test]
fn export() {
    let host = Fake::default();
    ok(
        &host,
        "trim_clip",
        json!({"clip": "latest", "start": 2, "end": 9}),
    );
    ok(&host, "set_tracks", json!({"clip": "latest", "mic": false}));
    let done = ok(&host, "export_clip", json!({"clip": "latest"}));
    assert_eq!(
        (&done["seconds"], &done["size_mb"], &done["on_clipboard"]),
        (&json!(7.0), &json!(9.0), &json!(false))
    );
    ok(
        &host,
        "export_clip",
        json!({"clip": "latest", "original": true, "copy": true}),
    );
    ok(
        &host,
        "export_clip",
        json!({"clip": "latest", "limit_mb": 25}),
    );
    let both = no(
        &host,
        "export_clip",
        json!({"clip": "latest", "original": true, "limit_mb": 25}),
    );
    assert!(both.message.contains("not both"));
    let exports = host.exports.lock().unwrap();
    // The user's own limit unless told otherwise.
    assert_eq!(
        exports
            .iter()
            .map(|e| (e.limit_mb, e.copy))
            .collect::<Vec<_>>(),
        [(Some(10), false), (None, true), (Some(25), false)]
    );
    assert_eq!(
        exports[0].trim,
        Some(Span {
            start_ms: 2000,
            end_ms: 9000
        })
    );
    assert!(!exports[0].mix[2].on);
}

#[test]
fn montages() {
    let host = Fake::default();
    let none = ok(&host, "list_montages", json!({}));
    assert_eq!(none, json!({"found": 0, "montages": []}));
    let failure = no(&host, "export_montage", json!({"montage": "latest"}));
    assert!(failure.message.contains("make_montage"));

    ok(
        &host,
        "trim_clip",
        json!({"clip": "m1_r14", "start": 2, "end": 9}),
    );
    ok(
        &host,
        "set_effects",
        json!({"clip": "m1_r14", "set": "zoom=on"}),
    );
    // An old clip may lack a track.
    host.change("m1_r14", |c| c.mix.retain(|m| m.track != Track::Mic))
        .unwrap();
    let made = ok(
        &host,
        "make_montage",
        json!({"clips": ["m1_r14", "latest", "m1_r14"], "name": "Best"}),
    );
    assert_eq!(made["clips"], json!(["m1_r14", "m2_r7", "m1_r14"]));
    assert_eq!(
        (&made["name"], &made["seconds"]),
        (&json!("Best"), &json!(34.0))
    );
    let saved = host.montages.lock().unwrap()[0].clone();
    assert_eq!(
        saved.parts.iter().map(|p| p.id).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let first = &saved.parts[0];
    let trim = Span {
        start_ms: 2000,
        end_ms: 9000,
    };
    assert_eq!((first.trim, first.mix.len()), (Some(trim), 3));
    assert!(first.effects.as_ref().unwrap().zoom.on && saved.parts[1].effects.is_none());

    ok(&host, "make_montage", json!({"clips": ["m1_r3"]}));
    let list = ok(&host, "list_montages", json!({"limit": 1}));
    assert_eq!(
        (&list["found"], &list["montages"][0]["name"]),
        (&json!(2), &json!("Montage"))
    );
    assert!(list["note"].as_str().unwrap().contains("newest 1"));

    let done = ok(
        &host,
        "export_montage",
        json!({"montage": saved.id, "original": true, "copy": true}),
    );
    assert_eq!(done["file"], r"C:\exports\Best.mp4");
    ok(&host, "export_montage", json!({"montage": "latest"}));
    let exports = host.montage_exports.lock().unwrap();
    assert_eq!(exports[0].montage, saved);
    assert_eq!((exports[0].limit_mb, exports[0].copy), (None, true));
    assert_eq!((exports[1].limit_mb, exports[1].copy), (Some(10), false));

    for (op, args, says) in [
        ("make_montage", json!({"clips": []}), "1 to 100"),
        (
            "make_montage",
            json!({"clips": "latest"}),
            "a list of texts",
        ),
        ("make_montage", json!({"clips": [1]}), "a list of texts"),
        (
            "make_montage",
            json!({"clips": ["latest", "x"]}),
            "no clip \"x\"",
        ),
        ("export_montage", json!({"montage": "x"}), "list_montages"),
        (
            "export_montage",
            json!({"montage": "latest", "original": true, "limit_mb": 5}),
            "not both",
        ),
    ] {
        let failure = no(&host, op, args);
        assert!(failure.message.contains(says), "{}", failure.message);
    }
}

#[test]
fn the_rest() {
    let host = Fake::default();
    let Reply::Ok(Done {
        data,
        image: Some(image),
    }) = reply(&host, "clip_frame", json!({"clip": "latest"}))
    else {
        panic!("no picture");
    };
    assert_eq!(
        (data["at"].as_f64(), image.mime.as_str()),
        (Some(4.0), "image/jpeg")
    );
    assert_eq!(from_base64(&image.base64).unwrap(), JPEG);
    assert!(no(&host, "clip_frame", json!({"clip": "latest", "at": 30}))
        .message
        .contains("only 20 s long"));
    ok(&host, "show_clip", json!({"clip": "m1_r3"}));
    ok(&host, "set_recording", json!({"on": false}));
    assert_eq!(
        host.calls.lock().unwrap().as_slice(),
        ["frame m2_r7 4000 960", "show m1_r3", "pause true"]
    );
    let status = ok(&host, "status", json!({}));
    assert_eq!(
        (&status["state"], &status["latest_clip"], &status["clips"]),
        (&json!("waiting"), &json!("m2_r7"), &json!(3))
    );
    let sessions = ok(&host, "recent_sessions", json!({}));
    assert_eq!(sessions["sessions"][0]["late_frames_percent"], 0.05);
}

/// What every operation owes its three doors.
#[test]
fn the_table_is_sound() {
    let mut names: Vec<_> = ops::OPS.iter().flat_map(|op| [op.name, op.cli]).collect();
    names.sort();
    let before = names.len();
    names.dedup();
    // `status` is called the same everywhere.
    assert_eq!(names.len(), before - 1);
    for op in ops::OPS {
        assert!(
            op.what.len() < 330 && op.what.ends_with('.'),
            "{}: {}",
            op.name,
            op.what.len()
        );
        assert!(!op.what.contains("  "), "{}", op.name);
        for arg in op.args {
            assert!(
                !arg.what.is_empty() && !arg.what.contains("  "),
                "{} {}",
                op.name,
                arg.name
            );
        }
    }
}

#[test]
fn over_the_pipe() {
    let name =
        pipe_name(&std::env::temp_dir().join(format!("skulltape-control-{}", std::process::id())));
    assert!(connect(&name).unwrap().is_none());
    let host = Arc::new(Fake::default());
    serve(&name, host.clone()).unwrap();
    assert!(
        serve(&name, host.clone()).is_err(),
        "only one app per settings folder"
    );
    let call = |op: &str, args: Value, progress: &mut dyn FnMut(f32) -> bool| {
        ask(
            connect(&name).unwrap().unwrap(),
            &request(op, args),
            progress,
        )
    };

    let list = call("list_clips", json!({}), &mut |_| true).unwrap();
    assert_eq!(ids(&list.data), ["m2_r7", "m1_r14", "m1_r3"]);
    let Err(Trouble::App(failure)) = call("get_clip", json!({"clip": "x"}), &mut |_| true) else {
        panic!()
    };
    assert_eq!(failure.code, Code::Refused);

    let mut steps = vec![];
    call("export_clip", json!({"clip": "latest"}), &mut |done| {
        steps.push(done);
        true
    })
    .unwrap();
    assert!(steps.len() > 50 && steps.is_sorted(), "{steps:?}");

    // Hanging up stops an export.
    *host.export_step.lock().unwrap() = Duration::from_millis(5);
    let stopped = call("export_clip", json!({"clip": "latest"}), &mut |done| {
        done < 0.1
    });
    assert_eq!(stopped, Err(Trouble::Stopped));
    let started = std::time::Instant::now();
    while !host.cancelled.load(Ordering::Relaxed) {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the export went on"
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    // Many at once.
    std::thread::scope(|s| {
        for _ in 0..12 {
            s.spawn(|| call("status", json!({}), &mut |_| true).unwrap());
        }
    });

    // Nonsense gets an answer, and a line without an end does not fill the memory.
    use std::io::{Read, Write};
    let mut pipe = connect(&name).unwrap().unwrap();
    pipe.write_all(b"hello\n").unwrap();
    let mut buffer = [0; 200];
    let n = pipe.read(&mut buffer).unwrap();
    assert!(String::from_utf8_lossy(&buffer[..n]).contains("bad_request"));
    let mut pipe = connect(&name).unwrap().unwrap();
    pipe.write_all(&vec![b'x'; 64 * 1024]).unwrap();
    let mut rest = String::new();
    let _ = pipe.read_to_string(&mut rest);
    assert!(rest.contains("at most 64 KB"), "{rest}");
}
