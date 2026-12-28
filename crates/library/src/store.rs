//! The JSON files beside the clips, read once and kept in memory.
use crate::{drives::can_write, montages, recycle_bin};
use anyhow::{anyhow, ensure, Context, Result};
use serde::{de::DeserializeOwned, Serialize};
use skulltape_types::{effects::Effects, keys::KeyLog, *};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// A round has a few hundred kB of keys at most. A bigger file is none of ours.
const MAX_KEYS: u64 = 16 << 20;

/// Names nobody uses yet for a new clip.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipPaths {
    pub clip: PathBuf,
    pub round: PathBuf,
}

#[derive(Default)]
pub(crate) struct State {
    pub matches: BTreeMap<String, Match>,
    /// By id, with absolute paths.
    pub clips: HashMap<String, Clip>,
    /// By id.
    pub montages: HashMap<String, Montage>,
    problems: Vec<String>,
}

impl State {
    pub fn skipped(&mut self, file: &Path, why: &anyhow::Error) {
        let problem = format!("skipped {}: {why:#}", file.display());
        tracing::warn!("{problem}");
        self.problems.push(problem);
    }
}

/// What becomes of the files of a deleted clip.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum To {
    /// The space is free at once.
    Nowhere,
    RecycleBin,
}

pub struct Library {
    /// Absolute.
    pub(crate) folder: PathBuf,
    state: Mutex<State>,
}

impl Library {
    /// Reads the JSON files. A broken one is skipped and reported, never deleted.
    pub fn open(folder: &Path) -> Result<Self> {
        // One sentence, whatever is wrong: no such drive, read-only, or a file in the way.
        let chosen = folder;
        let unusable = || {
            anyhow!(
                "Skulltape cannot write to the recording folder {}; connect its drive or choose another folder",
                chosen.display()
            )
        };
        let folder = std::path::absolute(folder).map_err(|_| unusable())?;
        let clips = folder.join("clips");
        fs::create_dir_all(&clips).map_err(|_| unusable())?;
        ensure!(can_write(&clips), unusable());
        let mut state = State::default();
        for dir in entries(&clips)? {
            if !dir.is_dir() {
                continue;
            }
            for file in entries(&dir)?.into_iter().filter(|f| is_json(f)) {
                if let Err(e) = load(&folder, &file, &mut state) {
                    state.skipped(&file, &e);
                }
            }
        }
        montages::load_all(&folder, &mut state);
        Ok(Self {
            folder,
            state: Mutex::new(state),
        })
    }

    /// The files `open` skipped, as sentences.
    pub fn problems(&self) -> Vec<String> {
        self.lock().problems.clone()
    }

    /// Newest match first, clips by round.
    pub fn groups(&self) -> Vec<MatchGroup> {
        let state = self.lock();
        let mut by_match: HashMap<&str, Vec<Clip>> = HashMap::new();
        for c in state.clips.values() {
            by_match.entry(&c.match_id).or_default().push(c.clone());
        }
        let mut groups: Vec<MatchGroup> = by_match
            .into_iter()
            .map(|(id, mut clips)| {
                clips.sort_by_key(|c| (c.round, c.started_at));
                // Clips stay visible when their match.json is lost.
                let info = state.matches.get(id).cloned().unwrap_or_else(|| Match {
                    id: id.into(),
                    map: clips[0].map.clone(),
                    mode: String::new(),
                    started_at: clips[0].started_at,
                    score: None,
                    result: MatchResult::Unfinished,
                    stats: None,
                });
                MatchGroup { info, clips }
            })
            .collect();
        groups
            .sort_by(|a, b| (b.info.started_at, &b.info.id).cmp(&(a.info.started_at, &a.info.id)));
        groups
    }

    pub fn clip(&self, id: &str) -> Option<Clip> {
        self.lock().clips.get(id).cloned()
    }

    /// The keys recorded with a clip, by time. `None` if there are none, or their file is gone.
    pub fn key_log(&self, id: &str) -> Result<Option<KeyLog>> {
        let clip = self.clip(id).context("This clip no longer exists.")?;
        let Some(file) = clip.keys else {
            return Ok(None);
        };
        let read = || -> Result<KeyLog> {
            ensure!(fs::metadata(&file)?.len() <= MAX_KEYS, "it is too large");
            read_json(&file)
        };
        match read() {
            Ok(mut log) => {
                log.events.sort_by_key(|e| e.at);
                Ok(Some(log))
            }
            Err(_) if !file.exists() => Ok(None),
            Err(e) => {
                tracing::warn!("{}: {e:#}", file.display());
                Err(anyhow!("The recorded keys of this clip cannot be read."))
            }
        }
    }

    pub fn put_match(&self, m: &Match) -> Result<()> {
        ensure!(is_name(&m.id), "bad match id {:?}", m.id);
        let mut state = self.lock();
        write_json(&self.match_dir(&m.id).join("match.json"), m)?;
        state.matches.insert(m.id.clone(), m.clone());
        Ok(())
    }

    /// Adds or replaces a clip. Its files must be where `clip_paths` puts them. Montages keep the moments
    /// they show when it was cut again.
    pub fn put_clip(&self, c: &Clip) -> Result<()> {
        let mut state = self.lock();
        let stored = relative(&self.folder, c)?;
        check_layout(&stored)?;
        if let Some(m) = state.matches.get(&c.match_id) {
            // Deleting a match's last clip removes its match.json.
            let file = self.match_dir(&m.id).join("match.json");
            if !file.exists() {
                write_json(&file, m)?;
            }
        }
        write_json(&c.file.with_extension("json"), &stored)?;
        if let Some(old) = state.clips.insert(c.id.clone(), c.clone()) {
            self.follow_recut(&mut state, &old, c);
            // The clip moved to new files: the old ones would never be cleaned up.
            if old.file != c.file {
                for file in [old.file.with_extension("json"), old.file]
                    .into_iter()
                    .chain(old.thumbnail)
                    .chain(old.keys)
                {
                    if ![&c.thumbnail, &c.keys].contains(&&Some(file.clone())) {
                        let _ = self.remove(&file);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn patch(&self, id: &str, patch: &ClipPatch) -> Result<Clip> {
        let mut state = self.lock();
        let mut c = state
            .clips
            .get(id)
            .context("this clip no longer exists")?
            .clone();
        if let Some(name) = &patch.name {
            c.name = name.as_deref().and_then(tidy_name);
        }
        if let Some(favourite) = patch.favourite {
            c.favourite = favourite;
        }
        if let Some(mix) = &patch.mix {
            c.mix = mix.clone();
        }
        if let Some(trim) = patch.trim {
            c.trim = trim;
        }
        if let Some(effects) = &patch.effects {
            c.effects = effects.as_ref().map(Effects::checked);
        }
        self.save(&c)?;
        state.clips.insert(c.id.clone(), c.clone());
        Ok(c)
    }

    /// For good.
    pub fn delete(&self, id: &str) -> Result<()> {
        self.delete_locked(&mut self.lock(), id, To::Nowhere)
    }

    /// Into the Recycle Bin. With all its files back in their place, `open` finds the clip again.
    pub fn recycle(&self, id: &str) -> Result<()> {
        self.delete_locked(&mut self.lock(), id, To::RecycleBin)
    }

    /// Unused names for a clip and its round file. Those of its JSON, thumbnail and keys are unused too.
    pub fn clip_paths(&self, match_id: &str, map: &str, round: u32, kills: u32) -> ClipPaths {
        let mut stem = format!("{} R{round}", safe_name(&map_title(map)));
        if kills > 0 {
            stem = format!("{stem} {}", kills_title(kills));
        }
        let state = self.lock();
        let dir = self.match_dir(&safe_name(match_id));
        let clip = unused(&dir, &stem, |clip| {
            !["mp4", "json", "jpg", "keys"]
                .iter()
                .any(|e| clip.with_extension(e).exists())
                && !state.clips.values().any(|c| same_file(&c.file, clip))
        });
        let rounds = self.folder.join("rounds").join(safe_name(match_id));
        let round = unused(&rounds, &format!("R{round}"), |file| {
            !file.exists()
                && !state
                    .clips
                    .values()
                    .any(|c| c.round_file.as_deref().is_some_and(|r| same_file(r, file)))
        });
        ClipPaths { clip, round }
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        // Every change is written to disk before the map is touched, so a panic leaves it usable.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn match_dir(&self, id: &str) -> PathBuf {
        self.folder.join("clips").join(id)
    }

    pub(crate) fn save(&self, c: &Clip) -> Result<()> {
        write_json(&c.file.with_extension("json"), &relative(&self.folder, c)?)
    }

    /// Deletes a file inside the library folder. One that is already gone is fine.
    pub(crate) fn remove(&self, file: &Path) -> Result<()> {
        self.remove_to(file, To::Nowhere)
    }

    fn remove_to(&self, file: &Path, to: To) -> Result<()> {
        let parent = file.parent().context("no parent folder")?;
        if !parent.exists() {
            ensure!(
                self.folder.is_dir(),
                "the recording folder {} is not there",
                self.folder.display()
            );
            return Ok(());
        }
        // Resolved, so that a junction cannot lead out of the library.
        ensure!(
            parent
                .canonicalize()?
                .starts_with(self.folder.canonicalize()?),
            "{} is outside the library folder",
            file.display()
        );
        if to == To::RecycleBin {
            return if file.exists() {
                recycle_bin::recycle(file)
            } else {
                Ok(())
            };
        }
        match fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e)
                .with_context(|| format!("could not delete {}; is it in use?", file.display())),
            _ => Ok(()),
        }
    }

    /// Video and round first: if one of them is in use, the clip stays in the library.
    pub(crate) fn delete_locked(&self, state: &mut State, id: &str, to: To) -> Result<()> {
        let mut c = state
            .clips
            .get(id)
            .context("this clip no longer exists")?
            .clone();
        // Rounds that ended up in one recording share a round file.
        let shared = state
            .clips
            .values()
            .any(|o| o.id != c.id && o.round_file == c.round_file);
        if let Some(round) = c.round_file.clone().filter(|_| !shared) {
            self.remove_to(&round, to)?;
            let _ = fs::remove_dir(round.parent().unwrap_or(&round));
        }
        if let Err(e) = self.remove_to(&c.file, to) {
            if c.round_file.is_some() {
                forget_round(&mut c);
                self.save(&c)?;
                state.clips.insert(c.id.clone(), c);
            }
            return Err(e);
        }
        for file in c.thumbnail.iter().chain(&c.keys) {
            // A leftover picture is harmless; a clip without a video is not.
            let _ = self.remove_to(file, to);
        }
        self.remove_to(&c.file.with_extension("json"), to)?;
        state.clips.remove(id);
        self.leave_montages(state, id);
        self.tidy_match(state, &c.match_id, to);
        Ok(())
    }

    /// Deletes the files of a new clip that could not be added.
    pub fn discard(&self, match_id: &str, clip: &Path) {
        let state = self.lock();
        for extension in ["mp4", "jpg", "keys", "json"] {
            if let Err(e) = self.remove(&clip.with_extension(extension)) {
                tracing::warn!("{e:#}");
            }
        }
        self.tidy_match(&state, match_id, To::Nowhere);
    }

    /// Removes the folder of a match without clips, but only when nothing else is left in it.
    fn tidy_match(&self, state: &State, match_id: &str, to: To) {
        if state.clips.values().any(|c| c.match_id == match_id) {
            return;
        }
        let dir = self.match_dir(match_id);
        if entries(&dir).is_ok_and(|e| e.iter().all(|f| f.ends_with("match.json"))) {
            let _ = self.remove_to(&dir.join("match.json"), to);
            let _ = fs::remove_dir(&dir);
        }
    }
}

pub(crate) fn forget_round(c: &mut Clip) {
    c.round_file = None;
    c.round_started_at = None;
    c.round_duration_ms = None;
}

pub(crate) fn entries(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = fs::read_dir(dir)?
        .map(|e| Ok(e?.path()))
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

pub(crate) fn is_json(file: &Path) -> bool {
    file.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

pub(crate) fn read_json<T: DeserializeOwned>(file: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}

/// Through a temporary file, so that the real one is always whole.
pub fn write_json(file: &Path, value: &impl Serialize) -> Result<()> {
    let dir = file.parent().context("no parent folder")?;
    fs::create_dir_all(dir)?;
    let mut temp = file.as_os_str().to_owned();
    temp.push(".tmp");
    let write = || -> Result<()> {
        let mut out = fs::File::create(&temp)?;
        out.write_all(&serde_json::to_vec_pretty(value)?)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&temp, file)?;
        Ok(())
    };
    write().with_context(|| format!("could not write {}", file.display()))
}

fn load(folder: &Path, file: &Path, state: &mut State) -> Result<()> {
    let dir = file
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .context("odd folder name")?;
    if file.file_name().is_some_and(|n| n == "match.json") {
        let m: Match = read_json(file)?;
        ensure!(m.id == dir, "its match id does not fit its folder");
        state.matches.insert(m.id.clone(), m);
        return Ok(());
    }
    let mut c: Clip = read_json(file)?;
    check_layout(&c)?;
    let rel = file.strip_prefix(folder)?;
    ensure!(
        same_file(&c.file.with_extension("json"), rel),
        "it describes another file"
    );
    ensure!(
        !state.clips.contains_key(&c.id),
        "another file has the same clip id"
    );
    let paths = [
        Some(&mut c.file),
        c.thumbnail.as_mut(),
        c.round_file.as_mut(),
        c.keys.as_mut(),
    ];
    for p in paths.into_iter().flatten() {
        // The files hold `/`. Other programs get these paths, and not all of them take that.
        *p = folder.join(&*p).components().collect();
    }
    state.clips.insert(c.id.clone(), c);
    Ok(())
}

/// Sweeping deletes what a clip names, so a clip may only name its own kind of file in its own place.
/// `c` has relative paths.
fn check_layout(c: &Clip) -> Result<()> {
    let fits = |p: &Path, top: &str, dir: Option<&str>| {
        let parts: Vec<_> = p.components().collect();
        parts.len() == 3
            && parts.iter().all(|p| matches!(p, Component::Normal(_)))
            && parts[0].as_os_str() == top
            && dir.is_none_or(|d| parts[1].as_os_str() == d)
            && p.extension().is_some_and(|e| e == "mp4")
    };
    ensure!(is_name(&c.match_id), "bad match id {:?}", c.match_id);
    ensure!(
        fits(&c.file, "clips", Some(&c.match_id)),
        "the clip file is not in its match folder"
    );
    ensure!(
        c.thumbnail
            .as_ref()
            .is_none_or(|t| *t == c.file.with_extension("jpg")),
        "the thumbnail does not belong to the clip"
    );
    ensure!(
        c.keys
            .as_ref()
            .is_none_or(|k| *k == c.file.with_extension("keys")),
        "the recorded keys do not belong to the clip"
    );
    ensure!(
        c.round_file
            .as_ref()
            .is_none_or(|r| fits(r, "rounds", None)),
        "the round file is not in the rounds folder"
    );
    Ok(())
}

/// The clip as it is written to disk: paths relative to the folder, so that the folder can move.
fn relative(folder: &Path, c: &Clip) -> Result<Clip> {
    let strip = |p: &Path| -> Result<PathBuf> {
        let rel = p
            .strip_prefix(folder)
            .with_context(|| format!("{} is outside the library", p.display()))?;
        Ok(rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
            .into())
    };
    let mut out = c.clone();
    out.file = strip(&c.file)?;
    out.thumbnail = c.thumbnail.as_deref().map(strip).transpose()?;
    out.round_file = c.round_file.as_deref().map(strip).transpose()?;
    out.keys = c.keys.as_deref().map(strip).transpose()?;
    Ok(out)
}

/// Windows ignores case in names.
fn same_file(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect::<Vec<_>>()
    };
    key(a) == key(b)
}

/// Usable as one folder or file name.
pub(crate) fn is_name(s: &str) -> bool {
    !s.is_empty() && s == safe_name(s)
}

/// Without the characters Windows refuses, and never a device name or a way up.
pub fn safe_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned: String = cleaned
        .trim()
        .trim_end_matches(['.', ' '])
        .chars()
        .take(80)
        .collect();
    let base = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.ends_with(|c: char| c.is_ascii_digit()));
    if cleaned.is_empty() || device {
        format!("_{cleaned}")
    } else {
        cleaned
    }
}

/// `dir/stem.mp4`, or `stem (2).mp4` and so on until `free` says yes.
fn unused(dir: &Path, stem: &str, free: impl Fn(&Path) -> bool) -> PathBuf {
    let mut file = dir.join(format!("{stem}.mp4"));
    let mut n = 2;
    while !free(&file) {
        file = dir.join(format!("{stem} ({n}).mp4"));
        n += 1;
    }
    file
}
