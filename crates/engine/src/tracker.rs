//! Turns CS2 Game State Integration updates into rounds. Knows nothing about files.
//! Written from notes on how CS2 behaves, not translated from Segra.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use skulltape_types::{Kill, Match, MatchResult, MatchStats};
use std::collections::VecDeque;

const ROUND_MODES: [&str; 4] = ["competitive", "premier", "casual", "scrimcomp2v2"];
/// CS2 sends something at least every 5 s; real data has gaps up to 5.6 s. After a longer one nobody
/// knows when things happened.
const GAP_MS: u64 = 7_000;
/// How long a finished round waits for a kill that GSI reports late.
const SETTLE_MS: u64 = 2_000;
/// Coming back to the same map within this time can be the same match.
const RECONNECT_MS: u64 = 15 * 60_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Round {
    /// Counts up over all matches.
    pub seq: u64,
    pub info: Match,
    /// 1-based, as in `Clip`.
    pub number: u32,
    pub started: u64,
    /// `None` while it is being played.
    pub ended: Option<u64>,
    pub kills: Vec<Kill>,
    /// Kills of unknown time: credited after death, or while GSI was silent.
    pub late_kills: u32,
    /// The late kills happened after this.
    pub late_after: Option<u64>,
    /// Kept with the hotkey.
    pub kept: bool,
}

impl Round {
    pub fn total(&self) -> u32 {
        self.kills.len() as u32 + self.late_kills
    }
}

#[derive(Debug, PartialEq)]
pub enum Action {
    /// Start a new file now. The one being closed holds the rounds up to this number, if any.
    Split(u64),
    /// Nothing about this round will change any more.
    Done(Round),
    /// The match began, or its score, result or stats changed.
    Match(Match),
}

/// The match being played, or the one just left.
struct Game {
    info: Match,
    /// `info` as it was last passed on.
    told: Match,
    round: u32,
    left: Option<Left>,
}

struct Left {
    at: u64,
    kills: u64,
    over: bool,
}

pub struct Tracker {
    tail_ms: u64,
    /// Number of the newest round.
    seq: u64,
    game: Option<Game>,
    /// `CT` or `T`. Changes at half-time.
    side: Option<String>,
    /// Between a live match's first update and leaving it.
    in_match: bool,
    /// CS2 says this is a demo or that we only watch.
    watching: bool,
    seen_at: u64,
    /// Our own data was last seen then.
    own_at: Option<u64>,
    /// The last update was about ourselves, not a player we watch.
    own_last: bool,
    kills: Option<u64>,
    headshots: u64,
    round_phase: String,
    over: bool,
    current: Option<Round>,
    /// Finished, but a late kill may still come.
    pending: Option<Round>,
    /// Our own kill total was seen after `pending` ended.
    settled: bool,
    /// When to split, and after which round.
    splits: VecDeque<(u64, u64)>,
}

impl Tracker {
    pub fn new(tail_ms: u64) -> Self {
        Self {
            tail_ms,
            seq: 0,
            game: None,
            side: None,
            in_match: false,
            watching: false,
            seen_at: 0,
            own_at: None,
            own_last: false,
            kills: None,
            headshots: 0,
            round_phase: String::new(),
            over: false,
            current: None,
            pending: None,
            settled: false,
            splits: VecDeque::new(),
        }
    }

    /// How long to go on recording after the last kill. For rounds that end from now on.
    pub fn set_tail(&mut self, tail_ms: u64) {
        self.tail_ms = tail_ms;
    }

    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn in_match(&self) -> bool {
        self.in_match
    }

    /// A match is on, but nothing of it becomes a clip.
    pub fn watching(&self) -> bool {
        self.watching
    }

    pub fn current(&self) -> Option<&Round> {
        self.current.as_ref()
    }

    /// No round is being played or waiting for anything.
    pub fn is_idle(&self) -> bool {
        self.current.is_none() && self.pending.is_none() && self.splits.is_empty()
    }

    /// The rounds that can still change.
    pub fn open_rounds(&self) -> impl Iterator<Item = &Round> {
        self.pending.iter().chain(&self.current)
    }

    /// The match being played, by its id.
    pub fn match_id(&self) -> Option<&str> {
        let game = self.game.as_ref().filter(|_| self.in_match)?;
        Some(&game.info.id)
    }

    /// The hotkey. After the last round of a match it still means that round. Gives the number of the round.
    pub fn keep(&mut self) -> Option<u32> {
        let round = self.current.as_mut().or(self.pending.as_mut())?;
        round.kept = true;
        Some(round.number)
    }

    /// Call often: splits and finished rounds become due without a new update.
    pub fn tick(&mut self, t: u64) -> Vec<Action> {
        let mut out = vec![];
        while self.splits.front().is_some_and(|(due, _)| *due <= t) {
            out.extend(self.splits.pop_front().map(|(_, seq)| Action::Split(seq)));
        }
        let ended = self.pending.as_ref().and_then(|p| p.ended);
        if self.settled && ended.is_some_and(|e| t >= e + SETTLE_MS) {
            out.extend(self.pending.take().map(Action::Done));
        }
        out
    }

    pub fn update(&mut self, t: u64, v: &Value) -> Vec<Action> {
        let mut out = self.tick(t);
        let map = &v["map"];
        let phase = map["phase"].as_str().unwrap_or("");
        let mode = map["mode"].as_str().unwrap_or("");
        let me = &v["player"];
        let own = me["steamid"].is_string() && me["steamid"] == v["provider"]["steamid"];

        self.watching = ROUND_MODES.contains(&mode) && watching_everyone(v);
        if phase == "warmup" {
            // A reconnect never goes through warmup, so this is a new match.
            self.leave_into(t, &mut out);
            self.game = None;
            return out;
        }
        if !ROUND_MODES.contains(&mode) || self.watching {
            self.leave_into(t, &mut out);
            return out;
        }

        let team = me["team"]
            .as_str()
            .filter(|t| own && matches!(*t, "CT" | "T"));
        let kills = me["match_stats"]["kills"].as_u64().filter(|_| own);
        let stats = own_stats(me).filter(|_| own);
        let headshots = me["state"]["round_killhs"].as_u64().unwrap_or(0);
        let number = map["round"].as_u64().unwrap_or(0) as u32 + 1;
        let round_phase = v["round"]["phase"].as_str().unwrap_or("");
        let gap = self.in_match && t.saturating_sub(self.seen_at) > GAP_MS;
        let ends = phase == "gameover" && !self.over;
        let starts = phase != "gameover" && self.starts_round(round_phase, number, gap);

        // Kills first: those in the update that ends a round belong to that round.
        if let (Some(before), Some(now)) = (self.kills, kills) {
            let gained = now.saturating_sub(before) as u32;
            if gained > 0 {
                // Nobody can kill in buy time or after the match, so then it is one from before.
                let after = !starts && !ends && (round_phase == "freezetime" || self.over);
                let timed = self.own_last && !gap && !after;
                // Our total was not seen since the last round ended, so that is where this comes from.
                let unsettled = !timed && self.pending.is_some() && !self.settled;
                let last = after || unsettled || self.current.is_none();
                if let Some(r) = if last {
                    &mut self.pending
                } else {
                    &mut self.current
                } {
                    if timed {
                        let headshots = headshots.saturating_sub(self.headshots) as u32;
                        let weapon = active_weapon(me);
                        r.kills.extend((0..gained).map(|i| Kill {
                            at: t,
                            weapon: weapon.clone(),
                            headshot: i < headshots,
                        }));
                    } else {
                        r.late_kills += gained;
                        r.late_after = r.late_after.or(self.own_at);
                    }
                }
            }
        }

        self.over = phase == "gameover";
        if ends {
            self.finish(t, &mut out);
        }
        if starts {
            let first = self.current.is_none();
            self.finish(t, &mut out);
            // Only matches we play in: someone else's never has our own kill total.
            if team.is_some() || self.kills.is_some() {
                if first && round_phase == "freezetime" {
                    // What came before the match is not part of its first round. Not when joining during
                    // a round: the first kill may be only a second away.
                    self.splits.push_back((t, self.seq));
                }
                self.start(t, number, map, kills, &mut out);
            }
        }
        if round_phase == "live" {
            // A long tail must not reach into the next round's kills.
            self.splits
                .iter_mut()
                .for_each(|(due, _)| *due = t.min(*due));
        }

        self.in_match = true;
        self.seen_at = t;
        if !round_phase.is_empty() {
            self.round_phase = round_phase.into();
        }
        self.own_last = kills.is_some();
        if let Some(k) = kills {
            self.kills = Some(k);
            self.headshots = headshots;
            self.own_at = Some(t);
            self.settled = self.pending.is_some();
        }
        if let Some(team) = team {
            self.side = Some(team.into());
        }
        if let (Some(g), Some(stats)) = (&mut self.game, stats) {
            if g.left.is_none() {
                g.info.stats = Some(stats);
            }
        }
        // At half-time the scores change places before we know our new side.
        if round_phase != "freezetime" || team.is_some() {
            self.score(map);
        }
        self.tell(round_phase == "live", &mut out);
        out.extend(self.tick(t));
        out
    }

    /// The match was left or the game closed: whatever is known now is final.
    pub fn leave(&mut self, t: u64) -> Vec<Action> {
        self.watching = false;
        let mut out = vec![];
        self.leave_into(t, &mut out);
        out
    }

    fn leave_into(&mut self, t: u64, out: &mut Vec<Action>) {
        if !self.in_match {
            return;
        }
        self.tell(false, out);
        self.finish(t, out);
        out.extend(self.pending.take().map(Action::Done));
        if let Some(g) = &mut self.game {
            let left = Left {
                at: t,
                kills: self.kills.unwrap_or(0),
                over: self.over,
            };
            g.left.get_or_insert(left);
        }
        self.in_match = false;
        self.over = false;
        self.side = None;
        self.kills = None;
        self.own_at = None;
        self.own_last = false;
        self.headshots = 0;
        self.round_phase.clear();
    }

    fn starts_round(&self, phase: &str, number: u32, gap: bool) -> bool {
        if !matches!(phase, "freezetime" | "live") {
            return false;
        }
        let Some(current) = &self.current else {
            return true;
        };
        let edge = match phase {
            "freezetime" => self.round_phase != "freezetime",
            // Buy time can be switched off.
            _ => self.round_phase == "over",
        };
        // Without an edge: a restart during buy time, or GSI was silent between two rounds.
        edge || number < current.number
            || number > current.number + 1
            || (gap && number != current.number)
    }

    fn start(
        &mut self,
        t: u64,
        number: u32,
        map: &Value,
        kills: Option<u64>,
        out: &mut Vec<Action>,
    ) {
        let name = map["name"].as_str().unwrap_or("");
        let mode = map["mode"].as_str().unwrap_or("");
        let same = self.game.as_ref().is_some_and(|g| {
            g.info.map == name
                && g.info.mode == mode
                && match &g.left {
                    // Back after a disconnect: rounds and kills can only have gone up.
                    Some(left) => {
                        !left.over
                            && t.saturating_sub(left.at) < RECONNECT_MS
                            && number >= g.round
                            && kills.is_none_or(|k| k >= left.kills)
                    }
                    // Round 1 again is a restart. Going back to a later round is a restored backup.
                    None => number > 1,
                }
        });
        if !same {
            let info = Match {
                id: match_id(t, name),
                map: name.into(),
                mode: mode.into(),
                started_at: t,
                score: None,
                result: MatchResult::Unfinished,
                stats: None,
            };
            out.push(Action::Match(info.clone()));
            self.game = Some(Game {
                told: info.clone(),
                info,
                round: number,
                left: None,
            });
            self.side = None;
        }
        let Some(g) = &mut self.game else { return };
        g.round = number;
        g.left = None;
        self.seq += 1;
        self.headshots = 0;
        self.current = Some(Round {
            seq: self.seq,
            info: g.info.clone(),
            number,
            started: t,
            ended: None,
            kills: vec![],
            late_kills: 0,
            late_after: None,
            kept: false,
        });
    }

    fn finish(&mut self, t: u64, out: &mut Vec<Action>) {
        if let Some(mut r) = self.current.take() {
            r.ended = Some(t);
            let last = r.kills.last().map_or(0, |k| k.at + self.tail_ms);
            self.splits.push_back((t.max(last), r.seq));
            out.extend(self.pending.replace(r).map(Action::Done));
            self.settled = false;
        }
    }

    fn score(&mut self, map: &Value) {
        let (Some(g), Some(side)) = (&mut self.game, &self.side) else {
            return;
        };
        if g.left.is_some() {
            return;
        }
        let of = |team: &str| map[team]["score"].as_u64().map(|s| s as u32);
        let score = match (of("team_ct"), of("team_t")) {
            (Some(ct), Some(t)) if side == "CT" => Some((ct, t)),
            (Some(ct), Some(t)) => Some((t, ct)),
            _ => g.info.score,
        };
        let result = match score {
            Some((own, other)) if self.over => match own.cmp(&other) {
                std::cmp::Ordering::Greater => MatchResult::Win,
                std::cmp::Ordering::Less => MatchResult::Loss,
                std::cmp::Ordering::Equal => MatchResult::Tie,
            },
            _ => MatchResult::Unfinished,
        };
        g.info.score = score;
        g.info.result = result;
    }

    /// Passes the match on if it changed. New stats alone wait for the end of the round: each time writes
    /// a file, and nobody looks at it while they play.
    fn tell(&mut self, live: bool, out: &mut Vec<Action>) {
        let Some(g) = &mut self.game else { return };
        let same_score = (g.info.score, g.info.result) == (g.told.score, g.told.result);
        if g.info == g.told || (live && same_score) {
            return;
        }
        g.told = g.info.clone();
        for r in self.pending.iter_mut().chain(&mut self.current) {
            if r.info.id == g.info.id {
                r.info = g.info.clone();
            }
        }
        out.push(Action::Match(g.info.clone()));
    }
}

/// Only demos and spectators get everyone's data; as far as we know a player never does. Without this,
/// a demo of an own match would look like playing it. If it is ever wrong, a warning shows that.
fn watching_everyone(v: &Value) -> bool {
    let own = v["provider"]["steamid"].as_str();
    v["allplayers"]
        .as_object()
        .is_some_and(|all| all.keys().any(|id| Some(id.as_str()) != own))
}

fn own_stats(me: &Value) -> Option<MatchStats> {
    let of = |name: &str| me["match_stats"][name].as_i64();
    // Killing a teammate counts as minus one.
    let count = |n: i64| n.max(0) as u32;
    Some(MatchStats {
        kills: count(of("kills")?),
        deaths: count(of("deaths")?),
        assists: count(of("assists")?),
        mvps: count(of("mvps")?),
    })
}

fn active_weapon(me: &Value) -> String {
    me["weapons"]
        .as_object()
        .and_then(|w| w.values().find(|w| w["state"] == "active"))
        .and_then(|w| w["name"].as_str())
        .unwrap_or("")
        .trim_start_matches("weapon_")
        .to_string()
}

/// `2026-12-23_19-05-12_mirage`, local time.
fn match_id(t: u64, map: &str) -> String {
    let base = map.rsplit('/').next().unwrap_or(map);
    let name = base
        .strip_prefix("de_")
        .or(base.strip_prefix("cs_"))
        .unwrap_or(base);
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    format!("{}_{}", local_time(t), name.to_lowercase())
}

pub fn local_time(t: u64) -> String {
    let utc = chrono::DateTime::from_timestamp_millis(t as i64).unwrap_or_default();
    utc.with_timezone(&chrono::Local)
        .format("%Y-%m-%d_%H-%M-%S")
        .to_string()
}

#[cfg(test)]
#[path = "tracker_tests.rs"]
mod tests;
