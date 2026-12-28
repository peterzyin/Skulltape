use super::*;
use serde_json::json;

fn st(map_phase: &str, round: u64, phase: &str, me: bool, kills: u64) -> Value {
    json!({
        "provider": {"steamid": "1"},
        "map": {"mode": "competitive", "name": "de_mirage", "phase": map_phase, "round": round},
        "round": {"phase": phase},
        "player": {"steamid": if me {"1"} else {"2"}, "team": "CT",
            "state": {"round_killhs": 0}, "match_stats": {"kills": kills},
            "weapons": {"weapon_0": {"name": "weapon_ak47", "state": "active"}}},
    })
}

fn with(mut v: Value, path: &str, to: Value) -> Value {
    *v.pointer_mut(path).unwrap() = to;
    v
}

fn scored(v: Value, team: &str, ct: u64, t: u64) -> Value {
    let mut v = with(v, "/player/team", json!(team));
    v["map"]["team_ct"] = json!({ "score": ct });
    v["map"]["team_t"] = json!({ "score": t });
    v
}

fn menu() -> Value {
    json!({"provider": {"steamid": "1"}, "player": {"steamid": "1", "activity": "menu"}})
}

#[derive(Default)]
struct Out {
    /// Time and round of every split that ends a round.
    splits: Vec<(u64, u64)>,
    done: Vec<Round>,
    matches: Vec<Match>,
    /// When each round was settled.
    done_at: Vec<u64>,
}

impl Out {
    fn times(&self) -> Vec<u64> {
        self.splits.iter().map(|s| s.0).collect()
    }
    /// Round number, timed kills, late kills.
    fn rounds(&self) -> Vec<(u32, usize, u32)> {
        self.done
            .iter()
            .map(|r| (r.number, r.kills.len(), r.late_kills))
            .collect()
    }
    fn match_ids(&self) -> usize {
        self.matches
            .iter()
            .map(|m| &m.id)
            .collect::<std::collections::HashSet<_>>()
            .len()
    }
}

struct Sim {
    tracker: Tracker,
    out: Out,
    now: u64,
    last: Option<Value>,
}

impl Sim {
    fn new() -> Self {
        Self {
            tracker: Tracker::new(4_000),
            out: Out::default(),
            now: 0,
            last: None,
        }
    }
    fn take(&mut self, t: u64, actions: Vec<Action>) {
        for a in actions {
            match a {
                Action::Split(seq) if self.out.splits.last().map_or(0, |s| s.1) < seq => {
                    self.out.splits.push((t, seq))
                }
                Action::Split(_) => {}
                Action::Done(r) => {
                    self.out.done.push(r);
                    self.out.done_at.push(t);
                }
                Action::Match(m) => self.out.matches.push(m),
            }
        }
    }
    /// Lets time pass; `heartbeat` repeats the last update every 5 s, as CS2 does.
    fn pass(&mut self, to: u64, heartbeat: bool) {
        while self.now < to {
            self.now += 100;
            let mut actions = self.tracker.tick(self.now);
            if let (true, Some(v)) = (
                heartbeat && self.now.is_multiple_of(5_000) && self.now < to,
                &self.last,
            ) {
                actions.extend(self.tracker.update(self.now, v));
            }
            self.take(self.now, actions);
        }
    }
    fn step(&mut self, t: u64, v: Value) {
        let actions = self.tracker.update(t, &v);
        self.take(t, actions);
        self.last = Some(v);
    }
}

fn run(steps: Vec<(u64, Value)>) -> Out {
    let mut sim = Sim::new();
    for (t, v) in steps {
        sim.pass(t, true);
        sim.step(t, v);
    }
    let end = sim.now + 10_000;
    sim.pass(end, true);
    sim.out
}

#[test]
fn two_rounds() {
    let out = run(vec![
        (0, st("live", 0, "freezetime", true, 0)),
        (20_000, st("live", 0, "live", true, 0)),
        (30_000, st("live", 0, "live", true, 1)),
        (31_000, st("live", 0, "live", true, 3)),
        (50_000, st("live", 1, "over", true, 3)),
        (57_000, st("live", 1, "freezetime", true, 3)),
        (72_000, st("live", 1, "live", true, 3)),
        (100_000, st("live", 2, "over", true, 3)),
        (107_000, st("live", 2, "freezetime", true, 3)),
    ]);
    assert_eq!(out.times(), [57_000, 107_000]);
    assert_eq!(out.rounds(), [(1, 3, 0), (2, 0, 0)]);
    assert_eq!(
        out.done[0].kills[0],
        Kill {
            at: 30_000,
            weapon: "ak47".into(),
            headshot: false
        }
    );
    assert_eq!(out.done_at, [59_000, 109_000]);
}

#[test]
fn exit_kill_delays_the_split_and_stays_in_its_round() {
    let out = run(vec![
        (0, st("live", 4, "live", true, 7)),
        (50_000, st("live", 5, "over", true, 7)),
        (56_000, st("live", 5, "over", true, 8)),
        (57_000, st("live", 5, "freezetime", true, 8)),
    ]);
    assert_eq!(out.times(), [60_000]);
    assert_eq!(out.rounds(), [(5, 1, 0)]);
}

#[test]
fn a_long_tail_ends_when_the_next_round_goes_live() {
    let mut sim = Sim::new();
    sim.tracker.set_tail(60_000);
    for (t, v) in [
        (0, st("live", 0, "live", true, 0)),
        (5_000, st("live", 0, "live", true, 1)),
        (6_000, st("live", 1, "over", true, 1)),
        (13_000, st("live", 1, "freezetime", true, 1)),
        (28_000, st("live", 1, "live", true, 1)),
        (30_000, st("live", 1, "live", true, 2)),
    ] {
        sim.pass(t, true);
        sim.step(t, v);
    }
    assert_eq!(sim.out.times(), [28_000]);
}

#[test]
fn kill_after_death_is_credited_late() {
    let out = run(vec![
        (0, st("live", 0, "live", true, 0)),
        (10_000, st("live", 0, "live", false, 20)), // dead, watching a teammate with 20 kills
        (57_000, st("live", 1, "freezetime", false, 20)),
        (57_200, st("live", 1, "freezetime", true, 1)),
    ]);
    assert_eq!(out.rounds(), [(1, 0, 1)]);
    assert_eq!(out.done[0].late_after, Some(5_000));
}

#[test]
fn a_round_waits_for_our_own_data() {
    let out = run(vec![
        (0, st("live", 0, "live", true, 0)),
        (10_000, st("live", 0, "live", false, 20)),
        (57_000, st("live", 1, "freezetime", false, 20)),
        (72_000, st("live", 1, "live", false, 20)),
        (73_000, st("live", 1, "live", true, 1)),
    ]);
    assert_eq!((out.rounds(), out.done_at), (vec![(1, 0, 1)], vec![73_000]));
}

#[test]
fn a_kill_reported_in_the_next_buy_time_belongs_to_the_last_round() {
    let out = run(vec![
        (0, st("live", 0, "live", true, 0)),
        (30_000, st("live", 1, "over", true, 0)),
        (37_000, st("live", 1, "freezetime", true, 0)),
        (37_300, st("live", 1, "freezetime", true, 1)),
        (60_000, st("live", 2, "over", true, 1)),
        (67_000, st("live", 2, "freezetime", true, 1)),
    ]);
    assert_eq!(out.rounds(), [(1, 0, 1), (2, 0, 0)]);
}

#[test]
fn a_kill_in_the_same_update_as_the_round_change_keeps_its_time() {
    let out = run(vec![
        (0, st("live", 0, "live", true, 0)),
        (30_000, st("live", 1, "freezetime", true, 1)),
        (45_000, st("live", 1, "live", true, 1)),
        (60_000, st("gameover", 2, "over", true, 2)),
    ]);
    assert_eq!(out.rounds(), [(1, 1, 0), (2, 1, 0)]);
    assert_eq!(out.times(), [34_000, 64_000]);
}

#[test]
fn joining_mid_match_is_only_a_baseline() {
    let out = run(vec![
        (0, st("live", 9, "live", true, 14)),
        (9_000, st("live", 9, "live", true, 15)),
        (57_000, st("live", 10, "freezetime", true, 15)),
    ]);
    assert_eq!(out.rounds(), [(10, 1, 0)]);
}

#[test]
fn last_round_ends_on_gameover() {
    let out = run(vec![
        (0, st("live", 23, "live", true, 14)),
        (9_000, st("live", 23, "live", true, 16)),
        (10_000, st("gameover", 24, "over", true, 16)),
        (12_000, st("gameover", 24, "over", true, 16)),
    ]);
    assert_eq!(out.times(), [13_000]);
    assert_eq!(out.rounds(), [(24, 2, 0)]);
}

#[test]
fn warmup_demos_and_deathmatch_are_ignored() {
    let mut demo = st("live", 5, "live", true, 3);
    demo["allplayers"] = json!({"1": {}, "2": {}});
    let out = run(vec![
        (0, st("warmup", 0, "live", true, 3)),
        (1_000, st("warmup", 0, "live", true, 5)),
        (
            2_000,
            with(
                st("live", 0, "live", true, 3),
                "/map/mode",
                json!("deathmatch"),
            ),
        ),
        (3_000, st("live", 3, "live", false, 3)),
        (4_000, st("live", 3, "live", false, 5)),
        (5_000, st("live", 4, "freezetime", false, 5)),
        (6_000, menu()),
        (7_000, demo.clone()),
        (8_000, with(demo, "/player/match_stats/kills", json!(4))),
        (9_000, menu()),
    ]);
    assert!(out.splits.is_empty() && out.done.is_empty() && out.matches.is_empty());
}

#[test]
fn says_that_it_ignores_a_demo() {
    let mut demo = st("live", 5, "live", true, 3);
    demo["allplayers"] = json!({"1": {}, "2": {}});
    let mut t = Tracker::new(0);
    t.update(0, &demo);
    assert!(t.watching());
    t.update(1_000, &menu());
    assert!(!t.watching());
    t.update(2_000, &demo);
    t.leave(3_000);
    assert!(!t.watching());
}

#[test]
fn a_player_who_only_gets_their_own_entry_is_not_a_spectator() {
    let mut v = st("live", 0, "live", true, 0);
    v["allplayers"] = json!({"1": {}});
    let mut t = Tracker::new(0);
    t.update(0, &v);
    assert!(t.current().is_some());
}

#[test]
fn repeated_updates_change_nothing() {
    let mut steps = vec![];
    for (t, v) in [
        (0, st("live", 0, "freezetime", true, 0)),
        (10_000, st("live", 0, "live", true, 1)),
        (20_000, st("live", 1, "over", true, 1)),
        (27_000, st("live", 1, "freezetime", true, 1)),
        (40_000, st("gameover", 2, "over", true, 1)),
    ] {
        steps.extend([(t, v.clone()), (t, v.clone()), (t + 50, v)]);
    }
    let out = run(steps);
    assert_eq!(out.rounds(), [(1, 1, 0), (2, 0, 0)]);
    assert_eq!(out.times(), [27_000, 40_000]);
}

#[test]
fn headshots_come_from_the_difference() {
    let hs = |v, n: u64| with(v, "/player/state/round_killhs", json!(n));
    let out = run(vec![
        (0, st("live", 0, "live", true, 0)),
        (1_000, hs(st("live", 0, "live", true, 1), 1)),
        (2_000, hs(st("live", 0, "live", true, 2), 1)),
        (3_000, hs(st("live", 0, "live", true, 4), 2)),
        (9_000, st("live", 1, "freezetime", true, 4)),
        (20_000, hs(st("live", 1, "live", true, 5), 1)),
        (30_000, st("live", 2, "freezetime", true, 5)),
    ]);
    let marks = |i: usize| {
        out.done[i]
            .kills
            .iter()
            .map(|k: &Kill| k.headshot)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (marks(0), marks(1)),
        (vec![true, false, true, false], vec![true])
    );
}

#[test]
fn a_team_kill_does_not_swallow_the_next_kill() {
    let out = run(vec![
        (0, st("live", 0, "live", true, 5)),
        (1_000, st("live", 0, "live", true, 4)),
        (2_000, st("live", 0, "live", true, 5)),
        (9_000, st("live", 1, "freezetime", true, 5)),
    ]);
    assert_eq!(out.rounds(), [(1, 1, 0)]);
}

#[test]
fn a_restart_is_a_new_match() {
    let out = run(vec![
        (0, st("live", 0, "live", true, 0)),
        (5_000, st("live", 0, "live", true, 2)),
        (10_000, st("live", 1, "over", true, 2)),
        (17_000, st("live", 1, "freezetime", true, 2)),
        (20_000, st("live", 0, "freezetime", true, 0)), // no phase change to see
        (35_000, st("live", 0, "live", true, 0)),
        (40_000, st("live", 0, "live", true, 1)),
        (45_000, st("live", 0, "freezetime", true, 0)), // and again, in round 1
        (60_000, st("live", 0, "live", true, 1)),
        (70_000, menu()),
    ]);
    assert_eq!(out.rounds(), [(1, 2, 0), (2, 0, 0), (1, 1, 0), (1, 1, 0)]);
    assert_eq!(out.match_ids(), 3);
}

#[test]
fn a_restored_backup_stays_in_the_match() {
    let out = run(vec![
        (0, st("live", 7, "live", true, 9)),
        (10_000, st("live", 8, "freezetime", true, 9)),
        (20_000, st("live", 5, "freezetime", true, 6)),
        (40_000, st("live", 5, "live", true, 7)),
        (50_000, menu()),
    ]);
    assert_eq!(out.rounds(), [(8, 0, 0), (9, 0, 0), (6, 1, 0)]);
    assert_eq!(out.match_ids(), 1);
}

#[test]
fn leaving_mid_round_finishes_it() {
    let out = run(vec![
        (0, st("live", 2, "live", true, 3)),
        (5_000, st("live", 2, "live", true, 4)),
        (6_000, menu()),
    ]);
    assert_eq!((out.rounds(), out.times()), (vec![(3, 1, 0)], vec![9_000]));
    assert_eq!(out.done_at, [6_000]);
}

#[test]
fn a_reconnect_goes_on_with_the_same_match() {
    let out = run(vec![
        (0, st("live", 2, "live", true, 3)),
        (5_000, st("live", 2, "live", true, 4)),
        (6_000, menu()),
        (120_000, st("live", 3, "live", true, 4)),
        (125_000, st("live", 3, "live", true, 5)),
        (130_000, st("live", 4, "freezetime", true, 5)),
    ]);
    assert_eq!(out.rounds(), [(3, 1, 0), (4, 1, 0)]);
    assert_eq!(out.match_ids(), 1);
}

#[test]
fn the_same_map_again_is_a_new_match() {
    let match_on = |from: u64, warmup: bool| {
        let mut steps = vec![
            (from + 1_000, st("live", 0, "freezetime", true, 0)),
            (from + 10_000, st("live", 0, "live", true, 1)),
            (from + 20_000, st("gameover", 1, "over", true, 1)),
        ];
        if warmup {
            steps.insert(0, (from, st("warmup", 0, "live", true, 0)));
        }
        steps
    };
    for (menu_between, warmup) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut steps = match_on(0, true);
        if menu_between {
            steps.push((30_000, menu()));
        }
        steps.extend(match_on(40_000, warmup));
        let out = run(steps);
        assert_eq!(
            out.rounds(),
            [(1, 1, 0), (1, 1, 0)],
            "{menu_between} {warmup}"
        );
        assert_eq!(out.match_ids(), 2, "{menu_between} {warmup}");
    }
}

#[test]
fn warmup_kills_do_not_count() {
    let out = run(vec![
        (0, st("warmup", 0, "live", true, 0)),
        (5_000, st("warmup", 0, "live", true, 8)),
        (6_000, st("live", 0, "freezetime", true, 0)),
        (21_000, st("live", 0, "live", true, 0)),
        (30_000, st("live", 1, "freezetime", true, 0)),
    ]);
    assert_eq!(out.rounds(), [(1, 0, 0)]);
}

#[test]
fn what_came_before_the_match_gets_its_own_file() {
    let mut t = Tracker::new(4_000);
    t.update(0, &st("warmup", 0, "live", true, 0));
    let actions = t.update(1_000, &st("live", 0, "freezetime", true, 0));
    assert!(actions.contains(&Action::Split(0)), "{actions:?}");
}

#[test]
fn overtime_goes_on_in_the_same_match() {
    let mut steps = vec![];
    for r in 23..27u64 {
        let t = (r - 23) * 100_000;
        steps.push((t, st("live", r, "freezetime", true, r)));
        steps.push((t + 20_000, st("live", r, "live", true, r)));
        steps.push((t + 40_000, st("live", r, "live", true, r + 1)));
        // Between regular time and overtime the map is in intermission.
        steps.push((
            t + 60_000,
            st(
                if r == 23 { "intermission" } else { "live" },
                r + 1,
                "over",
                true,
                r + 1,
            ),
        ));
    }
    steps.push((399_000, st("gameover", 27, "over", true, 27)));
    let out = run(steps);
    assert_eq!(
        out.rounds(),
        [(24, 1, 0), (25, 1, 0), (26, 1, 0), (27, 1, 0)]
    );
    assert_eq!(out.match_ids(), 1);
}

#[test]
fn kills_during_a_gsi_pause_have_no_time() {
    let mut sim = Sim::new();
    sim.step(0, st("live", 0, "live", true, 0));
    sim.pass(20_000, false);
    sim.step(20_000, st("live", 0, "live", true, 2));
    sim.pass(21_000, false);
    sim.step(21_000, st("live", 0, "live", true, 3));
    sim.step(22_000, st("live", 1, "freezetime", true, 3));
    sim.pass(30_000, true);
    assert_eq!(sim.out.rounds(), [(1, 1, 2)]);
    assert_eq!(sim.out.done[0].late_after, Some(0));
}

#[test]
fn a_gsi_pause_over_a_round_change_still_ends_the_round() {
    for (round, phase) in [(1, "live"), (1, "freezetime"), (4, "live")] {
        let mut sim = Sim::new();
        sim.step(0, st("live", 0, phase, true, 0));
        sim.pass(60_000, false);
        sim.step(60_000, st("live", round, phase, true, 1));
        sim.pass(70_000, true);
        sim.step(70_000, menu());
        assert_eq!(
            sim.out.rounds(),
            [(1, 0, 1), (round as u32 + 1, 0, 0)],
            "{phase}"
        );
    }
}

#[test]
fn rounds_without_buy_time_are_still_rounds() {
    let out = run(vec![
        (0, st("live", 0, "live", true, 0)),
        (10_000, st("live", 0, "live", true, 1)),
        (20_000, st("live", 1, "over", true, 1)),
        (27_000, st("live", 1, "live", true, 1)),
        (30_000, st("live", 1, "live", true, 2)),
        (40_000, st("live", 2, "over", true, 2)),
        (47_000, st("live", 2, "live", true, 2)),
    ]);
    assert_eq!(out.rounds(), [(1, 1, 0), (2, 1, 0)]);
}

#[test]
fn the_score_has_our_team_first_through_the_side_switch() {
    let out = run(vec![
        (0, scored(st("live", 0, "freezetime", true, 0), "CT", 0, 0)),
        (10_000, scored(st("live", 1, "over", true, 0), "CT", 1, 0)),
        (
            17_000,
            scored(st("live", 1, "freezetime", true, 0), "CT", 1, 0),
        ),
        (
            30_000,
            scored(st("intermission", 2, "over", false, 0), "CT", 2, 0),
        ),
        // Sides switch while we still watch a teammate.
        (
            37_000,
            scored(st("live", 2, "freezetime", false, 0), "T", 0, 2),
        ),
        (
            38_000,
            scored(st("live", 2, "freezetime", true, 0), "T", 0, 2),
        ),
        (50_000, scored(st("live", 3, "over", true, 0), "T", 1, 2)),
        (
            57_000,
            scored(st("live", 3, "freezetime", true, 0), "T", 1, 2),
        ),
        (
            70_000,
            scored(st("gameover", 4, "over", false, 0), "T", 1, 3),
        ),
        (90_000, menu()),
    ]);
    let scores: Vec<_> = out.matches.iter().filter_map(|m| m.score).collect();
    assert_eq!(scores, [(0, 0), (1, 0), (2, 0), (2, 1), (3, 1)]);
    let results: Vec<_> = out.matches.iter().map(|m| m.result).collect();
    assert_eq!(results.last(), Some(&MatchResult::Win));
    assert!(results[..results.len() - 1]
        .iter()
        .all(|r| *r == MatchResult::Unfinished));
    assert_eq!(out.done.last().unwrap().info.score, Some((3, 1)));
}

fn totals(v: Value, kills: u32, deaths: u32, assists: u32, mvps: u32) -> Value {
    let stats = json!({"kills": kills, "deaths": deaths, "assists": assists, "mvps": mvps});
    with(v, "/player/match_stats", stats)
}

fn stats(kills: u32, deaths: u32, assists: u32, mvps: u32) -> Option<MatchStats> {
    Some(MatchStats {
        kills,
        deaths,
        assists,
        mvps,
    })
}

#[test]
fn own_stats_are_those_of_the_scoreboard() {
    let out = run(vec![
        (0, totals(st("live", 0, "freezetime", true, 0), 0, 0, 0, 0)),
        (20_000, totals(st("live", 0, "live", true, 0), 0, 0, 0, 0)),
        (30_000, totals(st("live", 0, "live", true, 0), 1, 0, 0, 0)),
        (31_000, totals(st("live", 0, "live", true, 0), 2, 0, 1, 0)),
        (35_000, totals(st("live", 0, "live", true, 0), 2, 1, 1, 0)),
        // The player we watch has other numbers.
        (38_000, totals(st("live", 0, "live", false, 0), 9, 9, 9, 9)),
        (50_000, totals(st("live", 1, "over", false, 0), 9, 9, 9, 9)),
        // The MVP comes with the end of the round.
        (
            57_000,
            totals(st("live", 1, "freezetime", true, 0), 2, 1, 1, 0),
        ),
        (72_000, totals(st("live", 1, "live", true, 0), 3, 1, 1, 0)),
        (
            90_000,
            totals(st("gameover", 2, "over", true, 0), 3, 1, 1, 1),
        ),
        // CS2 starts from 0 while the next map is chosen.
        (99_000, totals(st("warmup", 0, "live", true, 0), 0, 0, 0, 0)),
        (105_000, menu()),
    ]);
    assert_eq!(out.match_ids(), 1);
    let told: Vec<_> = out.matches.iter().map(|m| m.stats).collect();
    assert_eq!(
        told,
        [
            None,
            stats(0, 0, 0, 0),
            stats(2, 1, 1, 0),
            stats(3, 1, 1, 1)
        ]
    );
    assert_eq!(out.done.last().unwrap().info.stats, stats(3, 1, 1, 1));
}

#[test]
fn stats_are_kept_when_the_match_is_left_during_a_round() {
    let out = run(vec![
        (0, totals(st("live", 3, "live", true, 0), 4, 2, 0, 1)),
        (9_000, totals(st("live", 3, "live", true, 0), 5, 2, 0, 1)),
        (12_000, menu()),
    ]);
    assert_eq!(out.matches.last().unwrap().stats, stats(5, 2, 0, 1));
    assert_eq!(out.done.last().unwrap().info.stats, stats(5, 2, 0, 1));
}

#[test]
fn a_teamkill_does_not_give_negative_kills() {
    let v = with(
        st("live", 0, "freezetime", true, 0),
        "/player/match_stats",
        json!({"kills": -1, "deaths": 0, "assists": 0, "mvps": 0}),
    );
    assert_eq!(
        run(vec![(0, v)]).matches.last().unwrap().stats,
        stats(0, 0, 0, 0)
    );
}

#[test]
fn a_lost_and_a_tied_match() {
    for (ct, t, want) in [(3, 13, MatchResult::Loss), (12, 12, MatchResult::Tie)] {
        let out = run(vec![
            (0, scored(st("live", 0, "live", true, 0), "CT", 0, 0)),
            (
                9_000,
                scored(st("gameover", 1, "over", true, 0), "CT", ct, t),
            ),
        ]);
        assert_eq!(out.matches.last().unwrap().result, want);
    }
}

#[test]
fn the_hotkey_keeps_the_round_being_played() {
    let mut sim = Sim::new();
    assert_eq!(sim.tracker.keep(), None);
    sim.step(0, st("live", 0, "live", true, 0));
    assert_eq!(sim.tracker.keep(), Some(1));
    sim.step(1_000, st("live", 1, "freezetime", true, 0));
    sim.step(9_000, st("live", 2, "freezetime", true, 0));
    sim.step(9_100, menu());
    assert_eq!(
        sim.out.done.iter().map(|r| r.kept).collect::<Vec<_>>(),
        [true, false, false]
    );
}

#[test]
fn a_match_is_on_until_it_is_left() {
    let mut sim = Sim::new();
    assert_eq!(sim.tracker.match_id(), None);
    sim.step(0, st("live", 0, "live", true, 0));
    let id = sim.tracker.match_id().map(str::to_owned);
    assert_eq!(id, sim.out.matches.last().map(|m| m.id.clone()));
    sim.step(1_000, menu());
    assert_eq!(sim.tracker.match_id(), None);
    // Back after a disconnect: the same one goes on.
    sim.step(9_000, st("live", 0, "live", true, 0));
    assert_eq!(sim.tracker.match_id().map(str::to_owned), id);
}

#[test]
fn match_ids_are_safe_names() {
    assert!(match_id(0, "de_mirage").ends_with("_mirage"));
    assert!(match_id(0, "workshop/123/de_New Map").ends_with("_newmap"));
}
