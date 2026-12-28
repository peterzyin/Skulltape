//! Montages: what is saved, and what happens to them when their clips change.
mod common;

use common::*;
use skulltape_library::*;
use skulltape_types::{effects::Effects, *};
use std::fs;

fn part(id: u32, clip: &Clip, trim: Option<(u64, u64)>) -> MontagePart {
    MontagePart {
        id,
        clip_id: clip.id.clone(),
        trim: trim.map(|(start_ms, end_ms)| Span { start_ms, end_ms }),
        mix: default_mix(),
        effects: None,
    }
}

fn montage(name: &str, parts: Vec<MontagePart>) -> Montage {
    Montage {
        id: String::new(),
        name: name.into(),
        created_at: 0,
        parts,
    }
}

fn trims(lib: &Library, id: &str) -> Vec<Option<(u64, u64)>> {
    let parts = lib.montage(id).unwrap().parts;
    let trims = parts.iter().map(|p| p.trim);
    trims.map(|t| t.map(|t| (t.start_ms, t.end_ms))).collect()
}

/// A library with two clips of 1000 ms.
fn two(name: &str) -> (Temp, Library, Clip, Clip) {
    let t = Temp::new(name);
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let (a, b) = (add(&lib, &m, 1, 5, 0), add(&lib, &m, 2, 4, 0));
    (t, lib, a, b)
}

#[test]
fn a_montage_survives_a_reload_and_can_change() {
    let (t, lib, a, b) = two("montage-save");
    assert!(lib.montages().is_empty());
    let mut wild = Effects::default();
    wild.zoom.amount = 9000.0;
    let mut first = part(4, &a, Some((100, 5000)));
    first.effects = Some(wild);
    let saved = lib
        .save_montage(montage("  Best of  ", vec![first, part(2, &b, None)]))
        .unwrap();
    assert_eq!(saved.name, "Best of");
    assert!(saved.created_at > 0 && t.0.join(format!("montages/{}.json", saved.id)).exists());
    let effects = saved.parts[0].effects.as_ref().unwrap();
    assert!(effects.zoom.amount <= 60.0, "inside the limits");
    assert_eq!(
        trims(&lib, &saved.id),
        [Some((100, 1000)), None],
        "ends with the clip"
    );

    // Two in the same millisecond, and the same clip twice.
    let twice = vec![part(1, &a, None), part(1, &a, None)];
    let second = lib.save_montage(montage(" ", twice.clone())).unwrap();
    let third = lib.save_montage(montage(" ", twice)).unwrap();
    assert!(saved.id != second.id && second.id != third.id);
    assert_eq!(second.name, "Montage");
    let ids: Vec<_> = second.parts.iter().map(|p| p.id).collect();
    assert_eq!(ids, [1, 2]);

    let again = lib
        .save_montage(Montage {
            name: "ä".repeat(200),
            created_at: 7,
            parts: vec![part(2, &b, None)],
            ..saved.clone()
        })
        .unwrap();
    assert_eq!(again.name.chars().count(), 80);
    assert_eq!(again.created_at, saved.created_at);

    let reloaded = Library::open(&t.0).unwrap();
    assert!(reloaded.problems().is_empty());
    assert_eq!(reloaded.montages(), lib.montages());
    assert_eq!(reloaded.montage(&saved.id), Some(again.clone()));
    let times: Vec<_> = lib.montages().iter().map(|m| m.created_at).collect();
    assert!(times.is_sorted_by(|a, b| a >= b), "newest first: {times:?}");

    lib.delete_montage(&saved.id).unwrap();
    assert!(lib.montage(&saved.id).is_none() && lib.delete_montage(&saved.id).is_err());
    assert!(lib.save_montage(again).is_err(), "it no longer exists");
    assert_eq!(Library::open(&t.0).unwrap().montages().len(), 2);
    assert!(a.file.exists() && b.file.exists());
}

#[test]
fn what_cannot_be_saved_is_refused() {
    let (_t, lib, a, _b) = two("montage-refuse");
    let no = |parts: Vec<MontagePart>, says: &str| {
        let error = lib.save_montage(montage("x", parts)).unwrap_err();
        assert!(error.to_string().contains(says), "{error}");
    };
    no(vec![], "at least one");
    no(vec![part(1, &a, None); 101], "at most 100");
    no(vec![part(1, &a, Some((500, 500)))], "trim of clip 1");
    no(vec![part(1, &a, Some((2000, 3000)))], "trim of clip 1");
    let mut unknown = part(2, &a, None);
    unknown.clip_id = "gone".into();
    no(vec![part(1, &a, None), unknown], "clip 2 no longer exists");
    assert!(lib.montages().is_empty());
    let odd = Montage {
        id: "../clips/m1/match".into(),
        ..montage("x", vec![part(1, &a, None)])
    };
    assert!(lib.save_montage(odd).is_err());
}

#[test]
fn a_broken_montage_is_reported_and_kept() {
    let (t, lib, a, b) = two("montage-broken");
    let saved = lib
        .save_montage(montage("x", vec![part(1, &a, None), part(2, &b, None)]))
        .unwrap();
    let dir = t.0.join("montages");
    let good = fs::read_to_string(dir.join(format!("{}.json", saved.id))).unwrap();
    fs::write(dir.join("half.json"), "{\"id\":").unwrap();
    fs::write(dir.join("other name.json"), &good).unwrap();
    fs::write(dir.join("notes.txt"), "mine").unwrap();
    // A clip that cannot be read is left out, but not forgotten.
    let json = b.file.with_extension("json");
    let clip = fs::read(&json).unwrap();
    fs::write(&json, "junk").unwrap();
    let lib = Library::open(&t.0).unwrap();
    assert_eq!(lib.problems().len(), 3, "{:?}", lib.problems());
    assert_eq!(lib.montages().len(), 1);
    assert_eq!(lib.montages()[0].parts.len(), 1);
    fs::write(&json, clip).unwrap();
    let lib = Library::open(&t.0).unwrap();
    assert_eq!(lib.montages(), [saved]);
    assert!(dir.join("half.json").exists() && dir.join("other name.json").exists());
}

#[test]
fn a_deleted_clip_leaves_its_montages() {
    let (t, lib, a, b) = two("montage-delete");
    let parts = vec![part(1, &a, None), part(2, &b, None), part(3, &a, None)];
    let both = lib.save_montage(montage("both", parts)).unwrap();
    let only = lib
        .save_montage(montage("only", vec![part(1, &a, None)]))
        .unwrap();
    lib.delete(&a.id).unwrap();
    for lib in [&lib, &Library::open(&t.0).unwrap()] {
        assert_eq!(lib.montage(&both.id).unwrap().parts, [part(2, &b, None)]);
        assert!(lib.montage(&only.id).is_none());
    }
    assert!(!t.0.join(format!("montages/{}.json", only.id)).exists());
}

#[test]
fn trims_stay_on_their_moments_when_a_clip_is_cut_again() {
    let (t, lib, a, b) = two("montage-recut");
    let parts = vec![
        part(1, &a, Some((200, 900))),
        part(2, &b, Some((200, 900))),
        part(3, &a, None),
        part(4, &a, Some((0, 350))),
    ];
    let id = lib.save_montage(montage("x", parts)).unwrap().id;
    let recut = |started_at: u64, duration_ms: u64| {
        let old = lib.clip(&a.id).unwrap();
        let file = lib.clip_paths("m1", "de_mirage", 1, 3).clip;
        fs::write(&file, "mp4").unwrap();
        lib.put_clip(&Clip {
            started_at,
            duration_ms,
            file,
            thumbnail: None,
            keys: None,
            ..old
        })
        .unwrap();
        trims(&lib, &id)
    };
    // Half a second more at the start.
    let other = Some((200, 900));
    assert_eq!(
        recut(a.started_at - 500, 1500),
        [Some((700, 1400)), other, None, Some((500, 850))]
    );
    // Begins later and ends sooner: what is left of the first, and nothing useful of the last.
    assert_eq!(
        recut(a.started_at + 300, 400),
        [None, other, None, None],
        "the first is now the whole clip"
    );
    let saved = Library::open(&t.0).unwrap();
    assert_eq!(trims(&saved, &id), trims(&lib, &id));
}

#[test]
fn the_limit_never_takes_a_clip_out_of_a_montage() {
    let t = Temp::new("montage-limit");
    let lib = Library::open(&t.0).unwrap();
    let m = a_match("m1", 1);
    let used = add(&lib, &m, 1, 5, 2);
    let other = add(&lib, &m, 2, 4, 2);
    let id = lib
        .save_montage(montage("x", vec![part(1, &used, None)]))
        .unwrap()
        .id;
    assert_eq!(lib.usage().favourites_bytes >> 30, 2);
    let swept = lib.sweep(NOW, &settings(1, 30)).unwrap();
    // Its full round is not part of it.
    assert_eq!((swept.rounds, swept.clips), (2, 1));
    assert!(used.file.exists() && !other.file.exists());

    lib.delete_montage(&id).unwrap();
    assert_eq!(lib.usage().favourites_bytes, 0);
    assert_eq!(lib.sweep(NOW, &settings(1, 30)).unwrap().clips, 1);
    assert!(!used.file.exists());
}
