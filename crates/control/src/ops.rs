//! The operations. An entry in `OPS` is all it takes: the pipe, the CLI command with its help, and the MCP
//! tool with its schema all come from it.
//!
//! What is missing here is missing on purpose: deleting, changing settings, uploading, paths of the caller's choice.
use crate::{
    args::{schema, Arg, Args, Kind},
    protocol::Image,
    time, Host,
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Map, Value};
use skulltape_types::{
    effects::{self, Effects, Section, TABLE},
    *,
};
use std::sync::atomic::AtomicBool;

pub struct Op {
    /// Also the name of the MCP tool.
    pub name: &'static str,
    /// The command of `skulltape-cli`.
    pub cli: &'static str,
    pub title: &'static str,
    /// Written for a model that has never seen the app.
    pub what: &'static str,
    pub effect: Effect,
    pub args: &'static [Arg],
    pub run: fn(&mut Call) -> Result<Answer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Changes nothing.
    Read,
    /// Sets something; doing it twice is the same as once.
    Set,
    /// Does something new each time.
    Make,
}

pub struct Call<'a> {
    pub host: &'a dyn Host,
    pub args: Args,
    pub progress: &'a mut dyn FnMut(f32),
    pub cancel: &'a AtomicBool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub data: Value,
    pub image: Option<Image>,
}

impl From<Value> for Answer {
    fn from(data: Value) -> Self {
        Self { data, image: None }
    }
}

impl Op {
    pub fn input_schema(&self) -> Value {
        schema(self.args)
    }
}

pub fn find(name: &str) -> Option<&'static Op> {
    OPS.iter().find(|op| op.name == name)
}

const CLIP: Arg = Arg::required(
    "clip",
    Kind::Text,
    "Clip id from list_clips, or `latest` for the newest of all clips.",
);
const LIMIT_MB: Arg = Arg::optional(
    "limit_mb",
    Kind::Whole(1, 4000),
    "Largest size in whole MB. Default: the user's limit for sharing.",
);
const ORIGINAL: Arg = Arg::optional(
    "original",
    Kind::Flag,
    "true: full quality of any size, instead of a limit.",
);
const COPY: Arg = Arg::optional(
    "copy",
    Kind::Flag,
    "true: also put the file on the clipboard, so that the user can paste it into a chat. Replaces what is there.",
);
/// As many as the library takes.
const MOST_PARTS: usize = 100;
const FRAME_WIDTH: u32 = 960;
const SHORTEST_TRIM_MS: u64 = 500;

pub const OPS: &[Op] = &[
    Op {
        name: "status",
        cli: "status",
        title: "Recording status",
        what: "What Skulltape is doing now: recording state (waiting = CS2 is not running), current map and round, \
               warnings, number of clips, disk space.",
        effect: Effect::Read,
        args: &[],
        run: status,
    },
    Op {
        name: "list_clips",
        cli: "list",
        title: "List clips",
        what: "Clips of CS2 rounds, newest first, one short line each. A clip is one round in which the user got kills. \
               Use get_clip for the kills of one clip. Times are local.",
        effect: Effect::Read,
        args: &[
            Arg::optional("limit", Kind::Whole(1, 50), "How many at most. Default 10."),
            Arg::optional("name", Kind::Text, "Only clips with this in the name they were given."),
            Arg::optional("map", Kind::Text, "Only this map, for example `mirage`."),
            Arg::optional("min_kills", Kind::Whole(1, 50), "Only rounds with at least this many kills; 5 for aces."),
            Arg::optional("min_headshots", Kind::Whole(1, 50), "Only rounds with at least this many headshots."),
            Arg::optional("weapon", Kind::Text, "Only rounds with a kill by this weapon, for example `awp` or `ak47`."),
            Arg::optional("favourites", Kind::Flag, "true: only favourites."),
            Arg::optional("since", Kind::Text, "`today`, `yesterday`, `2026-12-23` or `2026-12-23 19:05`."),
            Arg::optional("until", Kind::Text, "Same forms as since; a day counts to its end."),
        ],
        run: list_clips,
    },
    Op {
        name: "get_clip",
        cli: "get",
        title: "Clip details",
        what: "One clip in detail: match and score, every kill with its second in the clip, weapon and headshot, the \
               trim, sound tracks, effects, how many seconds extend_clip could add, and the file.",
        effect: Effect::Read,
        args: &[CLIP],
        run: get_clip,
    },
    Op {
        name: "clip_frame",
        cli: "frame",
        title: "Picture from a clip",
        what: "One still picture from a clip, to see what happens at a moment.",
        effect: Effect::Read,
        args: &[
            CLIP,
            Arg::optional("at", Kind::Seconds, "Second in the clip. Default: the first kill."),
        ],
        run: clip_frame,
    },
    Op {
        name: "trim_clip",
        cli: "trim",
        title: "Trim a clip",
        what: "Sets the part of a clip that is exported, by kills or by seconds. The video file stays whole, and a new \
               trim replaces the old one. For the last two kills: first_kill -2. Give kills, or start/end, or clear.",
        effect: Effect::Set,
        args: &[
            CLIP,
            Arg::optional("first_kill", Kind::Whole(-50, 50), "First kill to keep: 1 is the first of the clip, -1 the last."),
            Arg::optional("last_kill", Kind::Whole(-50, 50), "Last kill to keep, counted the same way. Default: the last."),
            Arg::optional("before", Kind::Seconds, "Seconds kept before the first kill. Default 3."),
            Arg::optional("after", Kind::Seconds, "Seconds kept after the last kill. Default 2."),
            Arg::optional("start", Kind::Seconds, "Start, in seconds from the beginning of the clip."),
            Arg::optional("end", Kind::Seconds, "End, in seconds from the beginning of the clip."),
            Arg::optional("clear", Kind::Flag, "true: remove the trim."),
        ],
        run: trim_clip,
    },
    Op {
        name: "extend_clip",
        cli: "extend",
        title: "Extend a clip",
        what: "Makes a clip longer at its start or end, from the recording of the full round, while that is kept (some \
               days). Clears the trim and moves the kills' seconds, so use the times in this answer afterwards.",
        effect: Effect::Make,
        args: &[
            CLIP,
            Arg::optional("before", Kind::Seconds, "Seconds to add at the start."),
            Arg::optional("after", Kind::Seconds, "Seconds to add at the end."),
        ],
        run: extend_clip,
    },
    Op {
        name: "set_tracks",
        cli: "tracks",
        title: "Sound tracks of a clip",
        what: "Switches the sound tracks of a clip on or off and sets their volume, for playback and export: game, \
               voice (the voice chat app) and mic (the user). What is not given stays.",
        effect: Effect::Set,
        args: &[
            CLIP,
            Arg::optional("game", Kind::Flag, "Game sound on or off."),
            Arg::optional("voice", Kind::Flag, "Voice chat on or off."),
            Arg::optional("mic", Kind::Flag, "Microphone on or off."),
            Arg::optional("game_volume", Kind::Whole(0, 200), "Percent; 100 is as recorded."),
            Arg::optional("voice_volume", Kind::Whole(0, 200), "Percent; 100 is as recorded."),
            Arg::optional("mic_volume", Kind::Whole(0, 200), "Percent; 100 is as recorded."),
        ],
        run: set_tracks,
    },
    Op {
        name: "rename_clip",
        cli: "rename",
        title: "Name a clip",
        what: "Names a clip in the app and in the file names of its exports. Also answers with the name from before.",
        effect: Effect::Set,
        args: &[CLIP, Arg::required("name", Kind::Text, "At most 80 characters. Empty takes the name away.")],
        run: rename_clip,
    },
    Op {
        name: "set_favourite",
        cli: "favourite",
        title: "Mark as favourite",
        what: "Marks a clip as a favourite, or not. Favourites are never deleted to make room.",
        effect: Effect::Set,
        args: &[CLIP, Arg::required("favourite", Kind::Flag, "true or false.")],
        run: set_favourite,
    },
    Op {
        name: "list_effects",
        cli: "presets",
        title: "Presets and effects",
        what: "What an export can look like: the presets, and the effects such as motion blur, slow motion, zoom on \
               kills, colour or a key overlay. Give effect for its values with their limits.",
        effect: Effect::Read,
        args: &[Arg::optional("effect", Kind::Text, "One effect, for example `zoom`.")],
        run: list_effects,
    },
    Op {
        name: "set_effects",
        cli: "effects",
        title: "Effects of a clip",
        what: "Sets the effects that a clip is exported with. A preset replaces all but the key overlay; set then \
               changes single values. Names and limits: list_effects.",
        effect: Effect::Set,
        args: &[
            CLIP,
            Arg::optional("preset", Kind::Text, "Name of a preset, for example `Clean`."),
            Arg::optional("keys", Kind::Text, "Look of the recorded keys, for example `Keycap`."),
            Arg::optional("set", Kind::Pairs, "For example `zoom.amount=20, blur=off`."),
            Arg::optional("clear", Kind::Flag, "true: no effects."),
        ],
        run: set_effects,
    },
    Op {
        name: "export_clip",
        cli: "export",
        title: "Export a clip",
        what: "Writes a new video file of a clip with its trim, sound tracks and effects, into the user's export folder, \
               and answers with its path. Takes seconds to a minute, with effects some minutes. Nothing is uploaded.",
        effect: Effect::Make,
        args: &[CLIP, LIMIT_MB, ORIGINAL, COPY],
        run: export_clip,
    },
    Op {
        name: "list_montages",
        cli: "montages",
        title: "List montages",
        what: "Montages, newest first. One is several clips in a row, which export as one video.",
        effect: Effect::Read,
        args: &[Arg::optional("limit", Kind::Whole(1, 50), "How many at most. Default 10.")],
        run: list_montages,
    },
    Op {
        name: "make_montage",
        cli: "montage",
        title: "Make a montage",
        what: "Puts clips one after another into a new montage, with the trim, tracks and effects each has now, so set \
               those first: later changes to a clip do not reach it. The clips stay as they are.",
        effect: Effect::Make,
        args: &[
            Arg::required("clips", Kind::List(MOST_PARTS), "Clip ids from list_clips, or `latest`, in playing order."),
            Arg::optional("name", Kind::Text, "Name of the montage and of its exports."),
        ],
        run: make_montage,
    },
    Op {
        name: "export_montage",
        cli: "export-montage",
        title: "Export a montage",
        what: "Writes a montage as one new video file into the user's export folder, and answers with its path. Can take \
               minutes. Nothing is uploaded.",
        effect: Effect::Make,
        args: &[
            Arg::required("montage", Kind::Text, "Montage id from list_montages, or `latest`."),
            LIMIT_MB,
            ORIGINAL,
            COPY,
        ],
        run: export_montage,
    },
    Op {
        name: "show_clip",
        cli: "show",
        title: "Show a clip",
        what: "Opens the Skulltape window on a clip, for the user to watch.",
        effect: Effect::Set,
        args: &[CLIP],
        run: show_clip,
    },
    Op {
        name: "set_recording",
        cli: "recording",
        title: "Pause or resume recording",
        what: "Pauses or resumes the recording of CS2. No clips are made while it is paused, so only when the user asks.",
        effect: Effect::Set,
        args: &[Arg::required("on", Kind::Flag, "false pauses, true resumes.")],
        run: set_recording,
    },
    Op {
        name: "recent_sessions",
        cli: "sessions",
        title: "Recent recording sessions",
        what: "How recent recording sessions went, newest first: length, rounds, clips, lost frames, warnings. For \
               questions about recording quality.",
        effect: Effect::Read,
        args: &[Arg::optional("limit", Kind::Whole(1, 20), "How many at most. Default 5.")],
        run: recent_sessions,
    },
];

fn status(call: &mut Call) -> Result<Answer> {
    let (s, clips) = (call.host.status(), newest_first(call.host));
    let mut out = object(json!({"state": s.state}));
    put(&mut out, "map", s.map.as_deref().map(map_title));
    put(&mut out, "round", s.round);
    if s.state == RecordingState::Recording {
        out.insert("kills_this_round".into(), s.kills.into());
    }
    put(&mut out, "voice_app", s.voice_app);
    put(&mut out, "encoder", s.encoder);
    let warnings: Vec<_> = s.warnings.into_iter().map(|w| w.message).collect();
    out.insert("warnings".into(), json!(warnings));
    out.insert("clips".into(), clips.len().into());
    put(&mut out, "latest_clip", clips.first().map(|c| c.id.clone()));
    out.insert("used_gb".into(), gb(s.used_bytes));
    out.insert("free_gb".into(), gb(s.free_bytes));
    Ok(Value::Object(out).into())
}

fn list_clips(call: &mut Call) -> Result<Answer> {
    let args = &call.args;
    let day = |name| {
        args.text(name)
            .map(time::parse)
            .transpose()
            .map_err(anyhow::Error::msg)
    };
    let (since, until) = (day("since")?, day("until")?);
    let called = args.text("name");
    let (map, weapon) = (args.text("map").map(plain), args.text("weapon").map(plain));
    let at_least = |name| args.whole(name).unwrap_or(0) as usize;
    let all = newest_first(call.host);
    let found: Vec<&Clip> = all
        .iter()
        .filter(|c| {
            called.is_none_or(|text| is_called(c, text))
                && map.as_ref().is_none_or(|m| {
                    plain(&c.map).contains(m) || plain(&map_title(&c.map)).contains(m)
                })
                && weapon
                    .as_ref()
                    .is_none_or(|w| c.kills.iter().any(|k| plain(&k.weapon).contains(w)))
                && c.kill_count() as usize >= at_least("min_kills")
                && c.headshots() >= at_least("min_headshots")
                && (c.favourite || args.flag("favourites") != Some(true))
                && since.is_none_or(|(start, _)| c.started_at >= start)
                && until.is_none_or(|(_, end)| c.started_at < end)
        })
        .collect();
    let limit = args.whole("limit").unwrap_or(10) as usize;
    let mut out = object(json!({
        "found": found.len(),
        "clips": found.iter().take(limit).map(|c| line(c)).collect::<Vec<_>>(),
    }));
    if found.len() > limit {
        out.insert(
            "note".into(),
            format!("Only the newest {limit} are listed.").into(),
        );
    } else if found.is_empty() && !all.is_empty() {
        let seen = |mut names: Vec<String>| {
            names.retain(|n| !n.is_empty());
            names.sort();
            names.dedup();
            names.join(", ")
        };
        let maps = seen(all.iter().map(|c| map_title(&c.map)).collect());
        let weapons = seen(
            all.iter()
                .flat_map(|c| &c.kills)
                .map(|k| k.weapon.clone())
                .collect(),
        );
        let note = format!(
            "None of the {} clips fits. Maps: {maps}. Weapons: {weapons}.",
            all.len()
        );
        out.insert("note".into(), note.into());
    }
    Ok(Value::Object(out).into())
}

fn get_clip(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    Ok(Value::Object(details(call.host, &c)).into())
}

fn clip_frame(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    let at = match call.args.ms("at") {
        Some(at) => inside(&c, "at", at)?,
        None => kill_times(&c)
            .into_iter()
            .flatten()
            .next()
            .unwrap_or(c.duration_ms / 2),
    };
    let jpeg = call.host.frame(&c, at, FRAME_WIDTH)?;
    Ok(Answer {
        data: json!({"id": c.id, "at": seconds(at)}),
        image: Some(Image {
            mime: "image/jpeg".into(),
            base64: crate::to_base64(&jpeg),
        }),
    })
}

fn trim_clip(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    let args = &call.args;
    let by_kills = args.any(&["first_kill", "last_kill", "before", "after"]);
    let by_time = args.any(&["start", "end"]);
    let clear = args.flag("clear") == Some(true);
    ensure!(
        [by_kills, by_time, clear].iter().filter(|b| **b).count() == 1,
        "Give exactly one of these: kills (first_kill, last_kill, before, after), times (start, end), or clear."
    );
    let mut note = None;
    let span = if clear {
        None
    } else if by_time {
        let start = args
            .ms("start")
            .map_or(Ok(0), |at| inside(&c, "start", at))?;
        let end = args
            .ms("end")
            .map_or(Ok(c.duration_ms), |at| inside(&c, "end", at))?;
        Some((start, end))
    } else {
        let times = kill_times(&c);
        let first = kill(&times, args.whole("first_kill").unwrap_or(1), "first_kill")?;
        let last = kill(&times, args.whole("last_kill").unwrap_or(-1), "last_kill")?;
        ensure!(first <= last, "first_kill comes after last_kill.");
        let before = args.ms("before").unwrap_or(3000);
        let after = args.ms("after").unwrap_or(2000);
        if first < before || last + after > c.duration_ms {
            note = Some(format!(
                "The clip has only {} s before the first and {} s after the last of these kills. {}",
                seconds(first),
                seconds(c.duration_ms - last),
                if room(&c).is_some() { "extend_clip can add more." } else { "The full round is no longer kept, so it cannot be extended." }
            ));
        }
        Some((
            first.saturating_sub(before),
            (last + after).min(c.duration_ms),
        ))
    };
    if let Some((start, end)) = span {
        ensure!(
            end >= start + SHORTEST_TRIM_MS.min(c.duration_ms),
            "The end must be at least half a second after the start."
        );
    }
    // A trim of everything is no trim.
    let trim = span
        .filter(|s| *s != (0, c.duration_ms))
        .map(|(start_ms, end_ms)| Span { start_ms, end_ms });
    let c = call.host.patch(
        &c.id,
        &ClipPatch {
            trim: Some(trim),
            ..ClipPatch::default()
        },
    )?;
    let (start, end) = c
        .trim
        .map_or((0, c.duration_ms), |t| (t.start_ms, t.end_ms));
    let kills: Vec<usize> = kill_times(&c)
        .iter()
        .enumerate()
        .filter(|(_, at)| at.is_some_and(|at| (start..=end).contains(&at)))
        .map(|(i, _)| i + 1)
        .collect();
    let mut out = object(json!({
        "id": c.id, "title": title(&c), "trim": trim_of(&c), "seconds": seconds(end - start), "kills_inside": kills,
    }));
    put(&mut out, "note", note);
    Ok(Value::Object(out).into())
}

fn extend_clip(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    let (before, after) = (
        call.args.ms("before").unwrap_or(0),
        call.args.ms("after").unwrap_or(0),
    );
    ensure!(
        before + after > 0,
        "Say how many seconds to add: before, after, or both."
    );
    let (room_before, room_after) = room(&c).context(
        "The recording of the full round is no longer kept, so this clip cannot be extended.",
    )?;
    ensure!(
        before.min(room_before) + after.min(room_after) > 0,
        "The round has nothing more there: {} s before and {} s after this clip.",
        seconds(room_before),
        seconds(room_after)
    );
    let want = Span {
        start_ms: room_before - before.min(room_before),
        end_ms: room_before + c.duration_ms + after.min(room_after),
    };
    let had_trim = c.trim.is_some();
    let c = call.host.recut(&c.id, want)?;
    let mut out = details(call.host, &c);
    let mut notes = vec![];
    if before > room_before || after > room_after {
        notes.push(
            "The round had less than you asked for; the clip now has all of it on that side.",
        );
    }
    if had_trim {
        notes.push("The trim was removed; set it again if it is still wanted.");
    }
    put(
        &mut out,
        "note",
        (!notes.is_empty()).then(|| notes.join(" ")),
    );
    Ok(Value::Object(out).into())
}

fn set_tracks(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    let mut mix = full_mix(&c);
    let mut given = false;
    for m in &mut mix {
        let name = track_name(m.track);
        if let Some(on) = call.args.flag(name) {
            (m.on, given) = (on, true);
        }
        if let Some(percent) = call.args.whole(&format!("{name}_volume")) {
            (m.gain, given) = (percent as f32 / 100.0, true);
        }
    }
    ensure!(
        given,
        "Say what to change, for example mic false or voice_volume 50."
    );
    let c = call.host.patch(
        &c.id,
        &ClipPatch {
            mix: Some(mix),
            ..ClipPatch::default()
        },
    )?;
    Ok(json!({"id": c.id, "title": title(&c), "tracks": tracks(&c)}).into())
}

fn rename_clip(call: &mut Call) -> Result<Answer> {
    let before = clip(call)?;
    let c = call.host.patch(
        &before.id,
        &ClipPatch {
            name: Some(call.args.text("name").and_then(tidy_name)),
            ..ClipPatch::default()
        },
    )?;
    Ok(json!({"id": c.id, "title": title(&c), "name": c.name, "name_before": before.name}).into())
}

fn set_favourite(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    let c = call.host.patch(
        &c.id,
        &ClipPatch {
            favourite: call.args.flag("favourite"),
            ..ClipPatch::default()
        },
    )?;
    Ok(json!({"id": c.id, "title": title(&c), "favourite": c.favourite}).into())
}

fn list_effects(call: &mut Call) -> Result<Answer> {
    if let Some(name) = call.args.text("effect") {
        let s = TABLE
            .iter()
            .find(|s| plain(s.key) == plain(name) || plain(s.name) == plain(name))
            .with_context(|| {
                let all: Vec<_> = TABLE.iter().map(|s| s.key).collect();
                format!("There is no effect {name:?}. Possible: {}.", all.join(", "))
            })?;
        return Ok(json!({"effect": s.key, "what": s.hint, "values": values(s)}).into());
    }
    let presets: Vec<Value> = call
        .host
        .presets()
        .iter()
        .map(|p| json!({"name": p.name, "effects": switched_on(&p.effects).join(", ")}))
        .collect();
    let all: Vec<Value> = TABLE
        .iter()
        .map(|s| {
            let names: Vec<_> = s.values.iter().map(|p| p.key).collect();
            json!({"name": s.key, "what": s.hint, "values": names.join(", ")})
        })
        .collect();
    let keys: Vec<String> = call
        .host
        .key_presets()
        .into_iter()
        .map(|p| p.name)
        .collect();
    Ok(json!({"presets": presets, "key_presets": keys, "effects": all}).into())
}

fn values(s: &Section) -> Vec<Value> {
    let defaults = json!(Effects::default());
    let one = |p: &effects::Param| {
        let mut out = object(json!({"name": format!("{}.{}", s.key, p.key)}));
        let possible = match p.kind {
            effects::Kind::Number { min, max, unit, .. } => format!("{min} to {max} {unit}"),
            effects::Kind::Switch => "on, off".into(),
            effects::Kind::Colour => "#rrggbb".into(),
            effects::Kind::Keys => "none, or names such as `use reload`: forward, back, left, right, jump, duck, walk, \
                                    use, reload, fire, altFire"
                .into(),
            effects::Kind::Moves => "none, or `forward 0 -20; jump 10 0 50`: across, down and wider, in % of a key".into(),
            effects::Kind::Choice { options } => {
                let all: Vec<_> = options.iter().map(|(value, _)| *value).collect();
                all.join(", ")
            }
        };
        out.insert("possible".into(), possible.trim_end().into());
        out.insert("default".into(), tidy(&defaults[s.key][p.key]));
        if !p.hint.is_empty() {
            out.insert("what".into(), p.hint.into());
        }
        out.into()
    };
    s.values.iter().map(one).collect()
}

/// Effect values are single precision: 0.1 would come out as 0.10000000149.
fn tidy(value: &Value) -> Value {
    value.as_f64().map_or(value.clone(), |v| round(v, 2).into())
}

fn switched_on(e: &Effects) -> Vec<&'static str> {
    let value = json!(e);
    let default = json!(Effects::default());
    TABLE
        .iter()
        .filter(|s| match s.switch {
            true => value[s.key]["on"] == true,
            false => value[s.key] != default[s.key],
        })
        .map(|s| s.key)
        .collect()
}

/// What is on, with the values that are not the default.
fn effects_of(c: &Clip) -> Value {
    let Some(e) = &c.effects else {
        return Value::Null;
    };
    let (value, default) = (json!(e), json!(Effects::default()));
    let mut out = Map::new();
    for name in switched_on(e) {
        let changed: Map<String, Value> = object(value[name].clone())
            .iter()
            .filter(|(key, v)| *key != "on" && default[name][key.as_str()] != **v)
            .map(|(key, v)| (key.clone(), tidy(v)))
            .collect();
        out.insert(name.into(), changed.into());
    }
    out.into()
}

fn preset(all: Vec<effects::Preset>, name: &str) -> Result<effects::Preset> {
    let names: Vec<_> = all.iter().map(|p| p.name.clone()).collect();
    let found = all.into_iter().find(|p| plain(&p.name) == plain(name));
    found.with_context(|| {
        format!(
            "There is no preset {name:?}. Possible: {}.",
            names.join(", ")
        )
    })
}

fn set_effects(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    let args = &call.args;
    let clear = args.flag("clear") == Some(true);
    ensure!(
        clear != args.any(&["preset", "keys", "set"]),
        "Give preset, keys or set, also together; or only clear."
    );
    let mut e = c.effects.clone().unwrap_or_default();
    if let Some(name) = args.text("preset") {
        e = Effects {
            keys: e.keys,
            ..preset(call.host.presets(), name)?.effects
        };
    }
    if let Some(name) = args.text("keys") {
        e.keys = e.keys.dressed(&preset(call.host.key_presets(), name)?);
    }
    for pair in args.text("set").unwrap_or_default().split(',') {
        if pair.trim().is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').with_context(|| {
            format!(
                "`{}` is not of the form name=value, for example zoom.amount=20.",
                pair.trim()
            )
        })?;
        e.set(name, value).map_err(anyhow::Error::msg)?;
    }
    let c = call.host.patch(
        &c.id,
        &ClipPatch {
            effects: Some((!clear).then_some(e)),
            ..ClipPatch::default()
        },
    )?;
    let mut out = object(json!({"id": c.id, "title": title(&c), "effects": effects_of(&c)}));
    let on = |key| {
        c.effects
            .as_ref()
            .is_some_and(|e| switched_on(e).contains(&key))
    };
    let note = if on("keys") && c.keys.is_none() {
        Some("No keys were recorded with this clip, so the key overlay stays away.")
    } else if c.kills.is_empty() && TABLE.iter().any(|s| s.at_kills && on(s.key)) {
        Some("This clip has no kill with a known time, so effects on kills do nothing.")
    } else {
        None
    };
    put(&mut out, "note", note);
    Ok(Value::Object(out).into())
}

fn export_clip(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    let (limit_mb, copy) = size_and_copy(call)?;
    let request = ExportRequest {
        clip_id: c.id.clone(),
        limit_mb,
        mix: full_mix(&c),
        trim: c.trim,
        effects: c.effects.clone(),
        copy,
    };
    let done = call.host.export(&request, call.progress, call.cancel)?;
    let length = length(&c, c.trim);
    Ok(json!({
        "id": c.id, "title": title(&c), "file": done.file, "size_mb": mb(done.bytes), "seconds": seconds(length),
        "on_clipboard": copy,
    })
    .into())
}

/// What the arguments LIMIT_MB, ORIGINAL and COPY say.
fn size_and_copy(call: &Call) -> Result<(Option<u32>, bool)> {
    let limit = call.args.whole("limit_mb").map(|mb| mb as u32);
    let original = call.args.flag("original") == Some(true);
    ensure!(
        !(original && limit.is_some()),
        "Give limit_mb or original, not both."
    );
    let limit = (!original).then(|| limit.unwrap_or(call.host.settings().share_limit_mb));
    Ok((limit, call.args.flag("copy") == Some(true)))
}

fn list_montages(call: &mut Call) -> Result<Answer> {
    let all = call.host.montages();
    let clips = newest_first(call.host);
    let limit = call.args.whole("limit").unwrap_or(10) as usize;
    let lines: Vec<Value> = all
        .iter()
        .take(limit)
        .map(|m| montage_line(m, &clips))
        .collect();
    let mut out = object(json!({"found": all.len(), "montages": lines}));
    let note = (all.len() > limit).then(|| format!("Only the newest {limit} are listed."));
    put(&mut out, "note", note);
    Ok(Value::Object(out).into())
}

fn make_montage(call: &mut Call) -> Result<Answer> {
    let clips = newest_first(call.host);
    let mut parts = vec![];
    for (id, name) in (1..).zip(call.args.list("clips")) {
        let c = named(&clips, name)?;
        parts.push(MontagePart {
            id,
            clip_id: c.id.clone(),
            trim: c.trim,
            mix: full_mix(c),
            effects: c.effects.clone(),
        });
    }
    let m = call.host.save_montage(Montage {
        id: String::new(),
        name: call.args.text("name").unwrap_or_default().into(),
        created_at: 0,
        parts,
    })?;
    Ok(montage_line(&m, &clips).into())
}

fn export_montage(call: &mut Call) -> Result<Answer> {
    let id = call.args.text("montage").unwrap_or_default().trim();
    let mut all = call.host.montages();
    let index = if id.eq_ignore_ascii_case("latest") {
        (!all.is_empty()).then_some(0)
    } else {
        all.iter().position(|m| m.id == id)
    };
    let index = index.with_context(|| match all.is_empty() {
        true => "There are no montages yet. Make one with make_montage.".into(),
        false => format!("There is no montage {id:?}. Use an id from list_montages, or `latest`."),
    })?;
    let (limit_mb, copy) = size_and_copy(call)?;
    let request = MontageExport {
        montage: all.swap_remove(index),
        limit_mb,
        copy,
    };
    let done = call
        .host
        .export_montage(&request, call.progress, call.cancel)?;
    Ok(json!({
        "id": request.montage.id, "name": request.montage.name, "file": done.file, "size_mb": mb(done.bytes),
        "on_clipboard": copy,
    })
    .into())
}

/// Seconds are those of the recordings: slow motion makes the video longer.
fn montage_line(m: &Montage, clips: &[Clip]) -> Value {
    let ids: Vec<&str> = m.parts.iter().map(|p| p.clip_id.as_str()).collect();
    let part_length = |p: &MontagePart| {
        let clip = clips.iter().find(|c| c.id == p.clip_id);
        clip.map_or(0, |c| length(c, p.trim))
    };
    json!({
        "id": m.id, "name": m.name, "when": time::show(m.created_at),
        "seconds": seconds(m.parts.iter().map(part_length).sum()), "clips": ids,
    })
}

fn show_clip(call: &mut Call) -> Result<Answer> {
    let c = clip(call)?;
    call.host.show(&c.id)?;
    Ok(json!({"id": c.id, "title": title(&c), "shown": true}).into())
}

fn set_recording(call: &mut Call) -> Result<Answer> {
    let on = call.args.flag("on").unwrap_or(true);
    call.host.set_paused(!on);
    let note = if on {
        "Skulltape records whenever CS2 runs."
    } else {
        "Nothing is recorded until recording is resumed or Skulltape restarts."
    };
    Ok(json!({"recording": if on { "on" } else { "paused" }, "note": note}).into())
}

fn recent_sessions(call: &mut Call) -> Result<Answer> {
    let limit = call.args.whole("limit").unwrap_or(5) as usize;
    let percent = |part: u64, all: u64| round(part as f64 * 100.0 / all.max(1) as f64, 2);
    let sessions: Vec<Value> = call
        .host
        .sessions()
        .iter()
        .take(limit)
        .map(|s| {
            let mut out = object(json!({
                "when": time::show(s.started_at),
                "minutes": round(s.duration_ms as f64 / 60_000.0, 1),
                "rounds": s.rounds,
                "clips": s.clips,
                "encoder": s.encoder,
                "late_frames_percent": percent(s.late_frames, s.frames),
                "skipped_frames_percent": percent(s.skipped_frames, s.frames),
                "slowest_clip_seconds": seconds(s.slowest_clip_ms),
            }));
            if !s.warnings.is_empty() {
                out.insert("warnings".into(), s.warnings.join(", ").into());
            }
            if s.failed {
                out.insert("recorder_crashed".into(), true.into());
            }
            Value::Object(out)
        })
        .collect();
    Ok(json!({"sessions": sessions}).into())
}

// What the operations share.

fn newest_first(host: &dyn Host) -> Vec<Clip> {
    let mut clips: Vec<Clip> = host.matches().into_iter().flat_map(|g| g.clips).collect();
    clips.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
    clips
}

/// The clip the call names.
fn clip(call: &Call) -> Result<Clip> {
    let id = call.args.text("clip").unwrap_or_default();
    named(&newest_first(call.host), id).cloned()
}

/// `clips` are newest first.
fn named<'a>(clips: &'a [Clip], id: &str) -> Result<&'a Clip> {
    let id = id.trim();
    let newest = clips
        .first()
        .context("There are no clips yet. Skulltape makes them while the user plays CS2.")?;
    if id.eq_ignore_ascii_case("latest") {
        return Ok(newest);
    }
    clips.iter().find(|c| c.id == id).with_context(|| {
        format!("There is no clip {id:?}. Use an id from list_clips, or `latest`.")
    })
}

/// Of the part that a trim keeps, in ms.
fn length(c: &Clip, trim: Option<Span>) -> u64 {
    trim.map_or(c.duration_ms, |t| t.end_ms.saturating_sub(t.start_ms))
}

/// What an answer about a clip begins with.
fn head(c: &Clip) -> Map<String, Value> {
    let mut out = object(json!({"id": c.id, "title": title(c)}));
    put(&mut out, "name", c.name.clone());
    out
}

fn line(c: &Clip) -> Value {
    let mut weapons: Vec<&str> = vec![];
    for k in c.kills.iter().filter(|k| !k.weapon.is_empty()) {
        if !weapons.contains(&k.weapon.as_str()) {
            weapons.push(&k.weapon);
        }
    }
    let mut out = head(c);
    out.extend(object(json!({
        "when": time::show(c.started_at), "seconds": seconds(c.duration_ms),
        "kills": c.kill_count(), "headshots": c.headshots(), "weapons": weapons.join(", "),
    })));
    if c.favourite {
        out.insert("favourite".into(), true.into());
    }
    out.into()
}

fn details(host: &dyn Host, c: &Clip) -> Map<String, Value> {
    let mut out = head(c);
    out.extend(object(json!({
        "when": time::show(c.started_at), "map": map_title(&c.map), "round": c.round,
    })));
    if let Some(m) = host
        .matches()
        .into_iter()
        .map(|g| g.info)
        .find(|m| m.id == c.match_id)
    {
        let mut info = object(json!({"mode": m.mode, "result": m.result}));
        put(
            &mut info,
            "score",
            m.score.map(|(own, other)| format!("{own}:{other}")),
        );
        out.insert("match".into(), info.into());
    }
    let kills: Vec<Value> = c
        .kills
        .iter()
        .zip(kill_times(c))
        .enumerate()
        .map(|(i, (k, at))| {
            json!({"number": i + 1, "at": at.map(seconds), "weapon": k.weapon, "headshot": k.headshot})
        })
        .collect();
    out.insert("seconds".into(), seconds(c.duration_ms).into());
    out.insert("kills".into(), kills.into());
    if c.late_kills > 0 {
        out.insert("kills_at_unknown_time".into(), c.late_kills.into());
    }
    out.insert("trim".into(), trim_of(c));
    out.insert("tracks".into(), tracks(c));
    out.insert("effects".into(), effects_of(c));
    out.insert("keys_recorded".into(), c.keys.is_some().into());
    out.insert("favourite".into(), c.favourite.into());
    let can_extend =
        room(c).map(|(before, after)| json!({"before": seconds(before), "after": seconds(after)}));
    out.insert("can_extend".into(), json!(can_extend));
    out.insert("file".into(), json!(c.file));
    out.insert("size_mb".into(), mb(c.bytes));
    out
}

/// How much of the full round lies before and after the clip. `None` once the round is gone.
fn room(c: &Clip) -> Option<(u64, u64)> {
    let (_, started_at, duration) = (
        c.round_file.as_ref()?,
        c.round_started_at?,
        c.round_duration_ms?,
    );
    let before = c.started_at.saturating_sub(started_at);
    Some((before, duration.saturating_sub(before + c.duration_ms)))
}

/// Where each kill is in the clip. `None` if it is outside the file.
fn kill_times(c: &Clip) -> Vec<Option<u64>> {
    c.kills
        .iter()
        .map(|k| {
            k.at.checked_sub(c.started_at)
                .filter(|at| *at <= c.duration_ms)
        })
        .collect()
}

/// The time of kill `number`: 1 is the first, -1 the last.
fn kill(times: &[Option<u64>], number: i64, name: &str) -> Result<u64> {
    let count = times.len() as i64;
    ensure!(
        count > 0,
        "This clip has no kill with a known time. Trim it by start and end instead."
    );
    let index = if number < 0 {
        count + number
    } else {
        number - 1
    };
    let found = usize::try_from(index).ok().and_then(|i| times.get(i));
    let time = found.with_context(|| {
        format!("{name} must be 1 to {count}, or -1 to -{count} counted from the end: this clip has {count} with a known time.")
    })?;
    time.with_context(|| format!("Kill {} is not inside the clip.", index + 1))
}

/// Our answers round, so a value a little past the end is the end.
fn inside(c: &Clip, name: &str, at: u64) -> Result<u64> {
    ensure!(
        at <= c.duration_ms + 500,
        "{name} is {} s, but the clip is only {} s long.",
        seconds(at),
        seconds(c.duration_ms)
    );
    Ok(at.min(c.duration_ms))
}

fn title(c: &Clip) -> String {
    let title = format!("{} R{}", map_title(&c.map), c.round);
    match c.kill_count() {
        0 => title,
        n => format!("{title} {}", kills_title(n)),
    }
}

fn trim_of(c: &Clip) -> Value {
    json!(c
        .trim
        .map(|t| json!({"start": seconds(t.start_ms), "end": seconds(t.end_ms)})))
}

/// All three tracks, even if the clip's file names fewer.
fn full_mix(c: &Clip) -> Vec<TrackMix> {
    let own = |d: &TrackMix| c.mix.iter().find(|m| m.track == d.track).copied();
    default_mix().iter().map(|d| own(d).unwrap_or(*d)).collect()
}

fn tracks(c: &Clip) -> Value {
    let mut out = Map::new();
    for m in full_mix(c) {
        let volume = (m.gain * 100.0).round() as u32;
        out.insert(
            track_name(m.track).into(),
            json!({"on": m.on, "volume": volume}),
        );
    }
    out.into()
}

fn track_name(track: Track) -> &'static str {
    match track {
        Track::Game => "game",
        Track::Voice => "voice",
        Track::Mic => "mic",
    }
}

/// `Dust II`, `de_dust2` and `dust 2` should all find each other.
fn plain(name: &str) -> String {
    let letters: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    letters.to_lowercase().replace("dustii", "dust2")
}

/// Also finds `1v3 clutch` in `The 1v3, clutch!`.
fn is_called(c: &Clip, text: &str) -> bool {
    let Some(name) = &c.name else {
        return false;
    };
    let letters = plain(text);
    name.to_lowercase().contains(&text.trim().to_lowercase())
        || (!letters.is_empty() && plain(name).contains(&letters))
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// Leaves out what is not known.
fn put(out: &mut Map<String, Value>, name: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        out.insert(name.into(), value.into());
    }
}

fn seconds(ms: u64) -> f64 {
    round(ms as f64 / 1000.0, 2)
}

/// As the size limit counts them.
fn mb(bytes: u64) -> Value {
    round(bytes as f64 / 1_048_576.0, 1).into()
}

fn gb(bytes: u64) -> Value {
    round(bytes as f64 / 1_073_741_824.0, 1).into()
}

fn round(value: f64, digits: i32) -> f64 {
    let scale = 10f64.powi(digits);
    (value * scale).round() / scale
}
