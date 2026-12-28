//! Montages: several clips in one timeline, one JSON file each. They name clips and never own them.
use crate::store::{entries, is_json, is_name, read_json, write_json, State};
use crate::Library;
use anyhow::{ensure, Context, Result};
use skulltape_types::{effects::Effects, now_ms, tidy_name, Clip, Montage, MontagePart, Span};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const MOST_PARTS: usize = 100;
/// Less than this is not worth keeping when a clip is cut again.
const SHORTEST_MS: u64 = 100;
const GONE: &str = "this montage no longer exists";

impl Library {
    /// Newest first, without parts whose clip is not in the library.
    pub fn montages(&self) -> Vec<Montage> {
        let state = self.lock();
        let mut all: Vec<Montage> = state
            .montages
            .values()
            .filter_map(|m| shown(&state, m))
            .collect();
        all.sort_by(|a, b| (b.created_at, &b.id).cmp(&(a.created_at, &a.id)));
        all
    }

    pub fn montage(&self, id: &str) -> Option<Montage> {
        let state = self.lock();
        shown(&state, state.montages.get(id)?)
    }

    /// Adds it if its id is empty, else replaces the one with that id. Returns it as it was saved.
    pub fn save_montage(&self, mut m: Montage) -> Result<Montage> {
        let mut state = self.lock();
        ensure!(!m.parts.is_empty(), "a montage needs at least one clip");
        ensure!(
            m.parts.len() <= MOST_PARTS,
            "a montage can have at most {MOST_PARTS} clips"
        );
        for (i, part) in m.parts.iter_mut().enumerate() {
            let clip = state.clips.get(&part.clip_id);
            let clip = clip.with_context(|| format!("clip {} no longer exists", i + 1))?;
            if let Some(trim) = &mut part.trim {
                trim.end_ms = trim.end_ms.min(clip.duration_ms);
                ensure!(
                    trim.start_ms < trim.end_ms,
                    "the trim of clip {} is outside its video",
                    i + 1
                );
            }
            part.effects = part.effects.as_ref().map(Effects::checked);
        }
        let ids: HashSet<u32> = m.parts.iter().map(|p| p.id).collect();
        if ids.len() < m.parts.len() {
            for (part, id) in m.parts.iter_mut().zip(1..) {
                part.id = id;
            }
        }
        m.name = tidy_name(&m.name).unwrap_or_else(|| "Montage".into());
        if m.id.is_empty() {
            m.created_at = now_ms();
            let first = format!("montage_{}", m.created_at);
            let next = (2..).map(|n| format!("{first}_{n}"));
            // A file we could not read keeps its name.
            let free = |id: &String| !self.montage_file(id).exists();
            let id = std::iter::once(first.clone()).chain(next).find(free);
            m.id = id.context("no free name")?;
        } else {
            m.created_at = state.montages.get(&m.id).context(GONE)?.created_at;
        }
        self.put_montage(&mut state, m.clone())?;
        Ok(m)
    }

    /// Its clips stay.
    pub fn delete_montage(&self, id: &str) -> Result<()> {
        let mut state = self.lock();
        ensure!(state.montages.contains_key(id), GONE);
        self.remove_montage(&mut state, id)
    }

    fn montage_file(&self, id: &str) -> PathBuf {
        self.folder.join("montages").join(format!("{id}.json"))
    }

    fn put_montage(&self, state: &mut State, m: Montage) -> Result<()> {
        write_json(&self.montage_file(&m.id), &m)?;
        state.montages.insert(m.id.clone(), m);
        Ok(())
    }

    fn remove_montage(&self, state: &mut State, id: &str) -> Result<()> {
        self.remove(&self.montage_file(id))?;
        state.montages.remove(id);
        Ok(())
    }

    /// A deleted clip leaves its montages, and a montage without clips goes.
    pub(crate) fn leave_montages(&self, state: &mut State, clip_id: &str) {
        self.change_parts(state, clip_id, |parts| {
            parts.retain(|p| p.clip_id != clip_id)
        });
    }

    /// `old` was cut again and became `new`: the trims stay on the same moments.
    pub(crate) fn follow_recut(&self, state: &mut State, old: &Clip, new: &Clip) {
        if (old.started_at, old.duration_ms) == (new.started_at, new.duration_ms) {
            return;
        }
        self.change_parts(state, &new.id, |parts| {
            for part in parts.iter_mut().filter(|p| p.clip_id == new.id) {
                part.trim = part.trim.and_then(|t| moved(t, old, new));
            }
        });
    }

    /// The clip itself has changed already, so a montage that cannot be written must not make that fail.
    fn change_parts(
        &self,
        state: &mut State,
        clip_id: &str,
        change: impl Fn(&mut Vec<MontagePart>),
    ) {
        let with_clip = |m: &&Montage| m.parts.iter().any(|p| p.clip_id == clip_id);
        let affected: Vec<Montage> = state.montages.values().filter(with_clip).cloned().collect();
        for mut m in affected {
            change(&mut m.parts);
            let done = if m.parts.is_empty() {
                self.remove_montage(state, &m.id)
            } else {
                self.put_montage(state, m)
            };
            if let Err(e) = done {
                tracing::warn!("{e:#}");
            }
        }
    }
}

/// The clips that are in any montage.
pub(crate) fn clips_used(state: &State) -> HashSet<String> {
    let parts = state.montages.values().flat_map(|m| &m.parts);
    parts.map(|p| p.clip_id.clone()).collect()
}

/// `None` if none of its clips is left.
fn shown(state: &State, m: &Montage) -> Option<Montage> {
    let mut m = m.clone();
    m.parts.retain(|p| state.clips.contains_key(&p.clip_id));
    (!m.parts.is_empty()).then_some(m)
}

fn moved(trim: Span, old: &Clip, new: &Clip) -> Option<Span> {
    let place = |ms: u64| {
        old.started_at
            .saturating_add(ms)
            .saturating_sub(new.started_at)
            .min(new.duration_ms)
    };
    let (start_ms, end_ms) = (place(trim.start_ms), place(trim.end_ms));
    let whole = (start_ms, end_ms) == (0, new.duration_ms);
    (end_ms >= start_ms + SHORTEST_MS && !whole).then_some(Span { start_ms, end_ms })
}

/// Reads all files. The folder is only there once a montage was saved.
pub(crate) fn load_all(folder: &Path, state: &mut State) {
    let dir = folder.join("montages");
    if !dir.exists() {
        return;
    }
    let files = entries(&dir).unwrap_or_else(|e| {
        state.skipped(&dir, &e);
        vec![]
    });
    for file in files.into_iter().filter(|f| is_json(f)) {
        match load(&file) {
            Ok(m) => {
                state.montages.insert(m.id.clone(), m);
            }
            Err(e) => state.skipped(&file, &e),
        }
    }
}

fn load(file: &Path) -> Result<Montage> {
    let m: Montage = read_json(file)?;
    let named = file.file_stem().is_some_and(|name| name == m.id.as_str());
    ensure!(is_name(&m.id) && named, "its id does not fit its name");
    ensure!(!m.parts.is_empty(), "it has no clips");
    Ok(m)
}
