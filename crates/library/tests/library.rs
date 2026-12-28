mod common;

use common::*;
use skulltape_library::*;
use skulltape_types::{theme::Theme, *};
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};

#[test]
fn clips_survive_a_reload_and_a_moved_folder() {
    let t = Temp::new("move");
    let (a, b) = (t.0.join("a"), t.0.join("b"));
    let lib = Library::open(&a).unwrap();
    let old = a_match("2026-12-22_10-00-00_mirage", 1);
    let new = a_match("2026-12-23_10-00-00_mirage", 2);
    let c2 = add(&lib, &old, 2, 1, 0);
    add(&lib, &new, 9, 1, 0);
    add(&lib, &new, 4, 1, 0);
    assert!(c2.file.ends_with("Mirage R2 3K.mp4"));
    let json = fs::read_to_string(c2.file.with_extension("json")).unwrap();
    assert!(
        json.contains("\"clips/2026-12-22_10-00-00_mirage/Mirage R2 3K.mp4\""),
        "{json}"
    );
    drop(lib);

    fs::rename(&a, &b).unwrap();
    let lib = Library::open(&b).unwrap();
    assert!(lib.problems().is_empty(), "{:?}", lib.problems());
    let groups = lib.groups();
    let order: Vec<_> = groups
        .iter()
        .flat_map(|g| g.clips.iter().map(|c| (g.info.started_at, c.round)))
        .collect();
    assert_eq!(order, [(2, 4), (2, 9), (1, 2)]);
    let moved = lib.clip(&c2.id).unwrap();
    assert!(moved.file.starts_with(&b) && moved.file.exists());
    assert!(moved.round_file.unwrap().exists());
    assert!(moved.keys.unwrap().starts_with(&b));
}

#[test]
fn the_keys_of_a_clip() {
    let t = Temp::new("keys");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let mut c = add(&lib, &m, 1, 1, 0);
    let file = c.keys.clone().unwrap();
    let log = lib.key_log(&c.id).unwrap().unwrap();
    assert_eq!(log.labels[0].label, "Space");
    assert_eq!(log.events.iter().map(|e| e.at).collect::<Vec<_>>(), [7, 9]);
    let small = lib.usage().used_bytes;
    fs::write(&file, vec![b' '; 5000]).unwrap();
    assert_eq!(lib.usage().used_bytes, small - KEYS.len() as u64 + 5000);

    // Whatever happens to the file, the clip stays.
    assert!(lib.key_log(&c.id).is_err(), "nothing but spaces");
    let huge = fs::File::create(&file).unwrap();
    huge.set_len(1 << 30).unwrap();
    drop(huge);
    assert!(lib.key_log(&c.id).is_err());
    fs::write(&file, "junk").unwrap();
    let again = Library::open(&t.0).unwrap();
    assert!(again.problems().is_empty() && again.clip(&c.id).is_some());
    fs::remove_file(&file).unwrap();
    assert_eq!(lib.key_log(&c.id).unwrap(), None);
    assert!(lib.key_log("gone").is_err());

    // A name with keys beside it is taken.
    let next = lib.clip_paths(&m.id, &m.map, 2, 3).clip;
    fs::write(next.with_extension("keys"), KEYS).unwrap();
    assert_ne!(lib.clip_paths(&m.id, &m.map, 2, 3).clip, next);

    // The clip moves to new files, and the old ones go.
    fs::write(&file, KEYS).unwrap();
    let old = c.clone();
    c.file = lib.clip_paths(&m.id, &m.map, 1, 3).clip;
    c.thumbnail = None;
    c.keys = Some(c.file.with_extension("keys"));
    fs::write(&c.file, "mp4").unwrap();
    fs::write(c.keys.as_ref().unwrap(), KEYS).unwrap();
    lib.put_clip(&c).unwrap();
    assert!(!old.file.exists() && !file.exists());
    assert!(lib.key_log(&c.id).unwrap().is_some());
    // Only the clip's own keys can be named.
    c.keys = Some(file.with_file_name("other.keys"));
    assert!(lib.put_clip(&c).is_err());

    // The sweep takes them too.
    let c = lib.clip(&c.id).unwrap();
    let big = add(&lib, &a_match("m2", 2), 1, 1, 2);
    lib.sweep(NOW, &settings(1, 30)).unwrap();
    assert!(!c.keys.unwrap().exists() && !big.keys.unwrap().exists());
}

#[test]
fn names_are_never_reused_and_are_safe() {
    let t = Temp::new("names");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let first = add(&lib, &m, 14, 1, 0);
    let next = lib.clip_paths(&m.id, &m.map, 14, 3);
    assert!(next.clip.ends_with("Mirage R14 3K (2).mp4"));
    assert!(next.round.ends_with("R14 (2).mp4"));
    assert_ne!(next.round, first.round_file.unwrap());
    assert!(lib
        .clip_paths(&m.id, &m.map, 1, 5)
        .clip
        .ends_with("Mirage R1 Ace.mp4"));
    assert!(lib
        .clip_paths(&m.id, &m.map, 1, 0)
        .clip
        .ends_with("Mirage R1.mp4"));

    let odd = Match {
        map: "workshop/1/de_a:b?*".into(),
        ..a_match("m2", 1)
    };
    assert!(lib
        .clip_paths(&odd.id, &odd.map, 1, 2)
        .clip
        .ends_with("A_b__ R1 2K.mp4"));
    for bad in ["..", "a/b", "CON", ""] {
        assert!(lib.put_match(&a_match(bad, 1)).is_err(), "{bad:?}");
    }
}

#[test]
fn patch_changes_only_what_is_given_and_is_saved() {
    let t = Temp::new("patch");
    let lib = Library::open(&t.0).unwrap();
    let c = add(&lib, &a_match("m1", 1), 1, 1, 0);
    let trim = Span {
        start_ms: 1,
        end_ms: 2,
    };
    lib.patch(
        &c.id,
        &ClipPatch {
            trim: Some(Some(trim)),
            ..Default::default()
        },
    )
    .unwrap();
    lib.patch(
        &c.id,
        &ClipPatch {
            favourite: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let saved = Library::open(&t.0).unwrap().clip(&c.id).unwrap();
    assert_eq!((saved.favourite, saved.trim), (true, Some(trim)));
    let cleared = lib
        .patch(
            &c.id,
            &ClipPatch {
                trim: Some(None),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!((cleared.favourite, cleared.trim), (true, None));
}

#[test]
fn a_name_is_saved_and_leaves_the_files_alone() {
    let t = Temp::new("name");
    let lib = Library::open(&t.0).unwrap();
    let c = add(&lib, &a_match("m1", 1), 1, 1, 0);
    let rename = |name: Option<&str>| {
        let patch = ClipPatch {
            name: Some(name.map(Into::into)),
            ..Default::default()
        };
        lib.patch(&c.id, &patch).unwrap().name
    };
    assert_eq!(
        rename(Some("  The 1v3:\r\nB/site? \t")).as_deref(),
        Some("The 1v3:B/site?")
    );
    let read = || Library::open(&t.0).unwrap().clip(&c.id).unwrap();
    let saved = read();
    assert_eq!(saved.name.as_deref(), Some("The 1v3:B/site?"));
    assert_eq!((&saved.file, &saved.keys), (&c.file, &c.keys));
    assert!(c.file.exists());
    let other = ClipPatch {
        favourite: Some(true),
        ..Default::default()
    };
    assert!(lib.patch(&c.id, &other).unwrap().name.is_some());

    assert_eq!(rename(Some(&"x".repeat(200))), Some("x".repeat(80)));
    for nothing in [Some(""), Some(" \n "), None] {
        rename(Some("Ace"));
        assert_eq!(rename(nothing), None, "{nothing:?}");
        assert_eq!(read().name, None);
    }
}

#[test]
fn clips_from_before_there_were_names_still_load() {
    let t = Temp::new("no-name");
    let c = add(&Library::open(&t.0).unwrap(), &a_match("m1", 1), 1, 1, 0);
    let json = c.file.with_extension("json");
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
    assert!(saved.as_object_mut().unwrap().remove("name").is_some());
    fs::write(&json, saved.to_string()).unwrap();
    let lib = Library::open(&t.0).unwrap();
    assert_eq!(lib.problems(), Vec::<String>::new());
    assert_eq!(lib.clip(&c.id).unwrap(), c);
}

#[test]
fn broken_json_is_reported_and_kept() {
    let t = Temp::new("broken");
    let lib = Library::open(&t.0).unwrap();
    let c = add(&lib, &a_match("m1", 1), 1, 1, 0);
    let dir = c.file.parent().unwrap();
    fs::write(dir.join("half.json"), "{\"id\":").unwrap();
    fs::write(dir.join("match.json"), "nonsense").unwrap();
    let lib = Library::open(&t.0).unwrap();
    assert_eq!(lib.problems().len(), 2);
    assert_eq!(lib.groups()[0].clips.len(), 1);
    lib.sweep(NOW, &settings(1, 0)).unwrap();
    assert!(dir.join("half.json").exists() && dir.join("match.json").exists());
}

#[test]
fn old_rounds_expire_but_clips_stay() {
    let t = Temp::new("expire");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let old = add(&lib, &m, 1, 8, 1);
    let young = add(&lib, &m, 2, 6, 1);
    let swept = lib.sweep(NOW, &settings(100, 7)).unwrap();
    assert_eq!((swept.rounds, swept.clips, swept.bytes), (1, 0, 1 << 30));
    assert!(!old.round_file.unwrap().exists() && old.file.exists());
    assert!(young.round_file.unwrap().exists());
    let saved = Library::open(&t.0).unwrap().clip(&old.id).unwrap();
    assert_eq!(
        (
            saved.round_file,
            saved.round_started_at,
            saved.round_duration_ms
        ),
        (None, None, None)
    );
}

#[test]
fn over_the_limit_rounds_go_first_then_the_oldest_clips() {
    let t = Temp::new("limit");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let favourite = add(&lib, &m, 1, 5, 2);
    lib.patch(
        &favourite.id,
        &ClipPatch {
            favourite: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let older = add(&lib, &m, 2, 4, 2);
    let newer = add(&lib, &m, 3, 3, 2);

    // 12 GiB: dropping the two oldest rounds is enough for 9.
    let swept = lib.sweep(NOW, &settings(9, 30)).unwrap();
    assert_eq!((swept.rounds, swept.clips), (2, 0));
    assert!(newer.round_file.as_ref().unwrap().exists());

    let swept = lib.sweep(NOW, &settings(5, 30)).unwrap();
    assert_eq!((swept.rounds, swept.clips), (1, 1));
    assert!(favourite.file.exists() && newer.file.exists());
    for file in [
        &older.file,
        older.thumbnail.as_ref().unwrap(),
        &older.file.with_extension("json"),
    ] {
        assert!(!file.exists(), "{file:?}");
    }

    lib.sweep(NOW, &settings(1, 30)).unwrap();
    assert!(favourite.file.exists() && !newer.file.exists());
    assert_eq!(lib.groups()[0].clips.len(), 1);
    assert!(lib.usage().used_bytes >= 2 << 30);
    assert!(lib.usage().free_bytes > 0);
}

#[test]
fn without_a_limit_only_old_rounds_go() {
    let t = Temp::new("nolimit");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let old = add(&lib, &m, 1, 400, 3000);
    let new = add(&lib, &m, 2, 1, 3000);
    let unlimited = Settings {
        limit_gb: None,
        ..settings(1, 7)
    };
    let swept = lib.sweep(NOW, &unlimited).unwrap();
    assert_eq!((swept.rounds, swept.clips), (1, 0));
    assert!(old.file.exists() && new.file.exists() && new.round_file.unwrap().exists());
    assert_eq!(clip_budget(None, 5 << 30), None);
}

#[test]
fn exports_take_at_most_half_of_the_limit_and_are_never_deleted() {
    let t = Temp::new("exports");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let clips: Vec<_> = (1..=4)
        .map(|n| add_without_round(&lib, &m, n, 10 - u64::from(n), 2))
        .collect();
    let left = || clips.iter().map(|c| c.file.exists()).collect::<Vec<_>>();
    let export = t.0.join("exports").join("Mirage R1 3K.mp4");

    // Somewhere else than beside the clips they do not count.
    sized(&t.0.join("elsewhere").join("a.mp4"), 50);
    assert_eq!(lib.usage().exports_bytes, 0);
    assert_eq!(lib.sweep(NOW, &settings(9, 30)).unwrap().clips, 0);

    sized(&export, 2);
    let usage = lib.usage();
    assert_eq!(
        (usage.used_bytes >> 30, usage.exports_bytes >> 30),
        (10, 2),
        "clips and exports"
    );
    // 7 of 9 GiB are left for 8 GiB of clips.
    assert_eq!(lib.sweep(NOW, &settings(9, 30)).unwrap().clips, 1);
    assert_eq!(left(), [false, true, true, true]);

    // Far more than the whole limit, and still half of it is for clips.
    sized(&export, 100);
    assert_eq!(clip_budget(Some(9), 100 << 30), Some(9 << 29));
    assert_eq!(lib.sweep(NOW, &settings(9, 30)).unwrap().clips, 1);
    assert_eq!(left(), [false, false, true, true]);
    assert_eq!(lib.sweep(NOW, &settings(9, 30)).unwrap(), Sweep::default());
    assert!(export.exists());
}

#[test]
fn an_empty_match_folder_goes_unless_something_else_is_in_it() {
    let t = Temp::new("empty");
    let lib = Library::open(&t.0).unwrap();
    let a = add(&lib, &a_match("m1", 1), 1, 1, 0);
    let b = add(&lib, &a_match("m2", 1), 1, 1, 0);
    let mine = b.file.parent().unwrap().join("notes.txt");
    fs::write(&mine, "mine").unwrap();
    lib.delete(&a.id).unwrap();
    lib.delete(&b.id).unwrap();
    assert!(!a.file.parent().unwrap().exists());
    assert!(!a.round_file.unwrap().parent().unwrap().exists());
    assert!(mine.exists() && mine.with_file_name("match.json").exists());
    assert!(lib.groups().is_empty());
}

/// What the Recycle Bin holds from this folder: the old path, and the file that says so.
fn in_the_bin(folder: &Path) -> Vec<(PathBuf, PathBuf)> {
    // The bin knows the long names, and the folder for temporary files may be given as `C:\Users\RUNNER~1`.
    let long = fs::canonicalize(folder).unwrap();
    let folder = Path::new(long.to_str().unwrap().trim_start_matches(r"\\?\"));
    let drive: PathBuf = folder.components().take(2).collect();
    let bin = drive.join("$Recycle.Bin");
    let all = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten();
    // The folders of other users cannot be read.
    all(&bin)
        .flat_map(|user| all(&user.path()).map(|e| e.path()).collect::<Vec<_>>())
        .filter(|f| f.file_name().unwrap().to_string_lossy().starts_with("$I"))
        .filter_map(|note| {
            let bytes = fs::read(&note).ok()?;
            let units: Vec<u16> = bytes
                .get(28..)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .take_while(|&c| c != 0)
                .collect();
            let old = PathBuf::from(String::from_utf16(&units).ok()?);
            old.starts_with(folder).then_some((old, note))
        })
        .collect()
}

#[test]
fn a_recycled_clip_can_come_back() {
    let t = Temp::new("recycle");
    let lib = Library::open(&t.0).unwrap();
    let c = add(&lib, &a_match("m1", 1), 1, 1, 0);
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&c.file)
        .unwrap();
    assert!(lib.recycle(&c.id).is_err(), "in use");
    assert!(lib.clip(&c.id).is_some() && c.file.exists());
    drop(open);
    lib.recycle(&c.id).unwrap();
    assert!(lib.groups().is_empty());
    assert!(!c.file.parent().unwrap().exists());

    // Put back as Windows does it, which also leaves nothing of this test in there.
    let mut names = vec![];
    for (old, note) in in_the_bin(&t.0) {
        let name = note
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replacen("$I", "$R", 1);
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::rename(note.with_file_name(name), &old).unwrap();
        fs::remove_file(note).unwrap();
        names.push(old.extension().unwrap().to_string_lossy().into_owned());
    }
    names.sort();
    // The round went first, and the clip was in use then.
    assert_eq!(names, ["jpg", "json", "json", "keys", "mp4", "mp4"]);
    let back = Library::open(&t.0).unwrap();
    assert!(back.problems().is_empty(), "{:?}", back.problems());
    assert_eq!(back.clip(&c.id).unwrap().file, c.file);
    assert_eq!(back.groups()[0].info.started_at, 1);
}

#[test]
fn a_shared_round_file_lasts_as_long_as_any_clip_needs_it() {
    let t = Temp::new("shared");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let a = add(&lib, &m, 1, 1, 1);
    let mut b = add(&lib, &m, 2, 1, 1);
    fs::remove_file(b.round_file.take().unwrap()).unwrap();
    b.round_file = a.round_file.clone();
    lib.put_clip(&b).unwrap();
    // Two clips and one round, counted once.
    assert_eq!(lib.usage().used_bytes >> 30, 3);
    lib.delete(&a.id).unwrap();
    assert!(a.round_file.as_ref().unwrap().exists());
    assert_eq!(lib.sweep(NOW, &settings(100, 0)).unwrap().rounds, 1);
    assert_eq!(lib.clip(&b.id).unwrap().round_file, None);
}

#[test]
fn a_file_in_use_waits_for_next_time() {
    let t = Temp::new("locked");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let playing = add(&lib, &m, 1, 9, 2);
    let other = add(&lib, &m, 2, 8, 2);
    // No FILE_SHARE_DELETE, as a player that holds the file open.
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&playing.file)
        .unwrap();

    let swept = lib.sweep(NOW, &settings(1, 30)).unwrap();
    assert_eq!(swept.clips, 1);
    assert!(playing.file.exists() && !other.file.exists());
    assert!(lib.clip(&playing.id).is_some());
    assert!(lib.delete(&playing.id).is_err());

    drop(open);
    assert_eq!(lib.sweep(NOW, &settings(1, 30)).unwrap().clips, 1);
    assert!(!playing.file.exists());
}

#[test]
fn a_hostile_json_cannot_delete_outside_the_folder() {
    let t = Temp::new("hostile");
    let root = t.0.join("library");
    let lib = Library::open(&root).unwrap();
    let c = add(&lib, &a_match("m1", 1), 1, 30, 2);
    let victim = t.0.join("victim.mp4");
    fs::write(&victim, "keep me").unwrap();
    let dir = c.file.parent().unwrap();
    let good = fs::read_to_string(c.file.with_extension("json")).unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&good).unwrap();
    let absolute = victim.to_str().unwrap();
    for (i, (field, path)) in [
        ("file", "../victim.mp4"),
        ("file", absolute),
        ("roundFile", "rounds/m1/../../../victim.mp4"),
        ("roundFile", absolute),
        ("thumbnail", "../victim.mp4"),
        ("keys", "../victim.mp4"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut bad = json.clone();
        bad["id"] = format!("bad{i}").into();
        bad["file"] = format!("clips/m1/bad{i}.mp4").into();
        bad["thumbnail"] = serde_json::Value::Null;
        bad["keys"] = serde_json::Value::Null;
        bad[field] = path.into();
        fs::write(dir.join(format!("bad{i}.json")), bad.to_string()).unwrap();
    }
    // A second JSON must not be able to take another clip's files with it.
    json["id"] = "twin".into();
    fs::write(dir.join("twin.json"), json.to_string()).unwrap();

    let lib = Library::open(&root).unwrap();
    assert_eq!(lib.problems().len(), 7, "{:?}", lib.problems());
    lib.sweep(NOW, &settings(1, 1)).unwrap();
    assert!(victim.exists());

    // Nor may a junction inside the library lead out of it.
    let outside = t.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("R1.mp4"), "keep me").unwrap();
    let link = root.join("rounds").join("m3");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&outside)
        .output()
        .unwrap();
    assert!(made.status.success());
    let lib = Library::open(&root).unwrap();
    let mut c = add_without_round(&lib, &a_match("m3", 1), 7, 30, 0);
    c.round_file = Some(link.join("R1.mp4"));
    c.round_started_at = Some(0);
    lib.put_clip(&c).unwrap();
    assert!(lib.delete(&c.id).is_err());
    lib.sweep(NOW, &settings(1, 1)).unwrap();
    assert!(outside.join("R1.mp4").exists());
    // The junction itself, so that cleaning up does not follow it.
    fs::remove_dir(&link).unwrap();
}

#[test]
fn settings_are_kept_clamped_and_never_lost() {
    let t = Temp::new("settings");
    let paths = Paths::at(&t.0);
    let new = load_settings(&paths);
    let roomiest = drives().first().unwrap().folder.clone();
    assert_eq!(
        new,
        Settings {
            folder: roomiest,
            ..Settings::default()
        }
    );
    assert!(!new.onboarded);
    // A saved folder stays, even on a drive that is not there.
    let away = Settings {
        folder: r"Q:\clips".into(),
        voice_app: "DiscordPTB.exe".into(),
        export_folder: Some(r"Q:\exports".into()),
        limit_gb: Some(50),
        ..new.clone()
    };
    save_settings(&paths, &away).unwrap();
    assert_eq!(load_settings(&paths), away);
    for bad in [r"C:\x\Discord.exe", "Discord", ".exe", ""] {
        save_settings(
            &paths,
            &Settings {
                voice_app: bad.into(),
                cs2_folder: Some("csgo".into()),
                export_folder: Some("exports".into()),
                ..new.clone()
            },
        )
        .unwrap();
        let s = load_settings(&paths);
        assert_eq!(
            (s.voice_app.as_str(), s.cs2_folder, s.export_folder),
            ("auto", None, None),
            "{bad:?}"
        );
    }
    let silent = Settings {
        voice_app: " none ".into(),
        ..new.clone()
    };
    save_settings(&paths, &silent).unwrap();
    assert_eq!(load_settings(&paths).voice_app, "none");
    let wild = Settings {
        limit_gb: Some(0),
        share_limit_mb: 5000,
        fps: 10_000,
        width: 1281,
        encoder: "magic".into(),
        theme: "Plaid".into(),
        custom_theme: Theme {
            background: "red".into(),
            accent: "#ffffff".into(),
        },
        ..Settings::default()
    };
    save_settings(&paths, &wild).unwrap();
    let s = load_settings(&paths);
    assert_eq!(
        (s.limit_gb, s.fps, s.width, s.encoder.as_str()),
        (Some(1), 240, 1280, "auto")
    );
    assert_eq!(s.share_limit_mb, 4000);
    assert_eq!(
        (s.theme, s.custom_theme),
        ("Graphite".into(), Theme::default())
    );

    fs::write(t.0.join("settings.json"), "{ broken").unwrap();
    assert_eq!(load_settings(&paths), new);
    let kept = fs::read_dir(&t.0)
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().contains("broken"));
    assert_eq!(
        fs::read_to_string(kept.unwrap().path()).unwrap(),
        "{ broken"
    );
}

#[test]
fn drives_are_roomiest_first_and_nothing_is_left_on_them() {
    let leftovers = |d: &Path| {
        let existing = d.ancestors().find(|p| p.is_dir()).unwrap();
        fs::read_dir(existing).unwrap().flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(".skulltape-test")
        })
    };
    let all = drives();
    assert!(!all.is_empty());
    assert!(
        all.windows(2).all(|w| w[0].free_bytes >= w[1].free_bytes),
        "{all:?}"
    );
    for d in &all {
        assert!(d.folder.ends_with("Skulltape") && d.free_bytes > 0, "{d:?}");
        assert!(!leftovers(&d.folder), "{d:?}");
    }
}

#[test]
fn a_folder_that_cannot_be_used_is_one_plain_sentence() {
    let t = Temp::new("unusable");
    let file = t.0.join("a file");
    fs::write(&file, "").unwrap();
    let denied = t.0.join("read only");
    fs::create_dir_all(denied.join("clips")).unwrap();
    let icacls = |args: &[&str]| {
        assert!(Command::new("icacls")
            .arg(&denied)
            .args(args)
            .output()
            .unwrap()
            .status
            .success())
    };
    let user = std::env::var("USERNAME").unwrap();
    icacls(&["/deny", &format!("{user}:(OI)(CI)W")]);
    let unplugged = PathBuf::from(r"Q:\Skulltape");
    for folder in [&file, &denied, &unplugged] {
        let error = Library::open(folder).err().unwrap();
        let text = format!("{error:#}");
        assert!(
            text.starts_with("Skulltape cannot write to the recording folder"),
            "{text}"
        );
    }
    icacls(&["/remove:d", &user]);

    // Gone while the app runs: nothing is forgotten.
    let gone = t.0.join("gone");
    let lib = Library::open(&gone).unwrap();
    let c = add(&lib, &a_match("m1", 1), 1, 30, 0);
    fs::rename(&gone, t.0.join("elsewhere")).unwrap();
    assert!(lib.sweep(NOW, &settings(1, 1)).is_err());
    assert!(lib.delete(&c.id).is_err());
    assert!(lib.clip(&c.id).unwrap().round_file.is_some());
}

#[test]
fn a_match_saved_before_there_were_stats_still_opens() {
    let t = Temp::new("old-match");
    let lib = Library::open(&t.0).unwrap();
    let m = Match {
        score: Some((13, 9)),
        ..a_match("m1", 1)
    };
    add(&lib, &m, 1, 1, 0);
    let file = t.0.join("clips/m1/match.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("stats").unwrap();
    fs::write(&file, json.to_string()).unwrap();
    let again = Library::open(&t.0).unwrap();
    assert!(again.problems().is_empty());
    assert_eq!(again.groups()[0].info, m);
}
