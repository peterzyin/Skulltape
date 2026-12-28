//! Recorded GSI data through the tracker. Lines are `{"t": ms, "gsi": {...}}`.
//! `tests/data/match.jsonl` is made up. To replay a real one, which holds Steam IDs and so is not in the
//! repo, set `SKULLTAPE_REPLAY` to its `gsi.jsonl`; a `rounds.jsonl` beside it is compared.
use serde_json::Value;
use skulltape_engine::{Action, Round, Tracker};
use skulltape_types::{Match, MatchResult, MatchStats};
use std::path::Path;

fn lines(file: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(file).unwrap();
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

struct Replayed {
    rounds: Vec<Round>,
    /// When the file of each round was split off.
    splits: Vec<u64>,
    matches: Vec<Match>,
}

fn replay(file: &Path) -> Replayed {
    let mut tracker = Tracker::new(4_000);
    let mut out = Replayed {
        rounds: vec![],
        splits: vec![],
        matches: vec![],
    };
    let mut now = 0;
    let mut last = 0;
    let mut take = |t: u64, actions: Vec<Action>| {
        for a in actions {
            match a {
                Action::Split(seq) if seq > last => {
                    last = seq;
                    out.splits.push(t);
                }
                Action::Split(_) => {}
                Action::Done(r) => out.rounds.push(r),
                Action::Match(m) => out.matches.push(m),
            }
        }
    };
    for line in lines(file) {
        let t = line["t"].as_u64().unwrap();
        now = if now == 0 { t } else { now };
        while now < t {
            now += 10;
            take(now, tracker.tick(now));
        }
        take(t, tracker.update(t, &line["gsi"]));
    }
    take(now + 5_000, tracker.leave(now + 5_000));
    out
}

#[test]
fn a_made_up_match() {
    let r = replay(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/match.jsonl"));
    let facts: Vec<_> = r
        .rounds
        .iter()
        .map(|r| (r.number, r.kills.len(), r.late_kills))
        .collect();
    assert_eq!(
        facts,
        [
            (1, 1, 0),
            (2, 0, 0),
            (3, 3, 0),
            (4, 1, 1),
            (5, 2, 0),
            (6, 0, 0),
            (7, 5, 0),
            (8, 1, 0)
        ]
    );
    let headshots: Vec<_> = r
        .rounds
        .iter()
        .map(|r| r.kills.iter().filter(|k| k.headshot).count())
        .collect();
    assert_eq!(headshots, [1, 0, 1, 0, 1, 0, 2, 0]);
    assert_eq!(r.rounds[2].kills[1].weapon, "knife");
    assert_eq!(r.splits.len(), 8);
    let last = r.matches.last().unwrap();
    assert_eq!(
        (last.map.as_str(), last.score, last.result),
        ("de_nuke", Some((6, 2)), MatchResult::Win)
    );
    let stats = MatchStats {
        kills: 13,
        deaths: 3,
        assists: 0,
        mvps: 0,
    };
    assert_eq!(last.stats, Some(stats));
    assert!(r.matches.iter().all(|m| m.id == last.id));
}

#[test]
fn a_real_match() {
    let Some(file) = std::env::var_os("SKULLTAPE_REPLAY") else {
        return;
    };
    let file = Path::new(&file);
    let r = replay(file);
    for (round, split) in r.rounds.iter().zip(&r.splits) {
        println!(
            "round {}: {} kills, {} headshots, {} late, {} s, split {} ms after the last kill",
            round.number,
            round.kills.len(),
            round.kills.iter().filter(|k| k.headshot).count(),
            round.late_kills,
            (round.ended.unwrap() - round.started) / 1000,
            round.kills.last().map_or(0, |k| split - k.at),
        );
    }
    println!("{:?}", r.matches.last());
    let m0 = file.with_file_name("rounds.jsonl");
    if !m0.exists() {
        return;
    }
    let m0 = lines(&m0);
    assert_eq!(r.rounds.len(), m0.len());
    for ((round, split), m0) in r.rounds.iter().zip(&r.splits).zip(&m0) {
        let kills: Vec<_> = round
            .kills
            .iter()
            .map(|k| (k.at, k.weapon.as_str()))
            .collect();
        let expected = m0["kills"].as_array().unwrap().iter();
        let expected: Vec<_> = expected
            .map(|k| (k["t"].as_u64().unwrap(), k["weapon"].as_str().unwrap()))
            .collect();
        assert_eq!(kills, expected);
        let headshots = round.kills.iter().filter(|k| k.headshot).count() as u64;
        assert_eq!(Some(round.number.into()), m0["round"].as_u64());
        assert_eq!(Some(headshots), m0["headshots"].as_u64());
        assert_eq!(Some(round.late_kills.into()), m0["late_kills"].as_u64());
        assert_eq!(
            (Some(round.started), round.ended),
            (m0["started"].as_u64(), m0["ended"].as_u64())
        );
        assert!(split.abs_diff(m0["split_asked"].as_u64().unwrap()) < 50);
    }
}
