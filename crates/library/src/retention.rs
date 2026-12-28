//! What the library takes up, and what goes when that is too much or too old.
use crate::{
    drives::free_bytes,
    montages::clips_used,
    store::{forget_round, State, To},
    Library,
};
use anyhow::{ensure, Result};
use skulltape_types::{Clip, Settings};
use std::{collections::HashSet, fs, path::Path};

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// What one sweep removed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sweep {
    /// Full rounds that went while their clip stayed.
    pub rounds: u32,
    pub clips: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    /// Clips, full rounds and the exports beside them.
    pub used_bytes: u64,
    /// The part in the library's own `exports` folder, which only the user cleans up.
    pub exports_bytes: u64,
    /// The part that is clips the sweep never deletes: favourites, and those in a montage.
    pub favourites_bytes: u64,
    pub free_bytes: u64,
}

/// What `limit_gb` leaves for clips and rounds. Exports take their part of it, but at most half: we never
/// delete them, and they must not push all clips out. `None` without a limit.
pub fn clip_budget(limit_gb: Option<u32>, exports_bytes: u64) -> Option<u64> {
    let limit = u64::from(limit_gb?) << 30;
    Some(limit - exports_bytes.min(limit / 2))
}

impl Library {
    /// Removes full rounds older than `keep_rounds_days`. Then, while over the `clip_budget`, the oldest
    /// full rounds and after them the oldest clips, but never a favourite clip or one in a montage, and never
    /// an export. A file in use stays for next time.
    pub fn sweep(&self, now: u64, settings: &Settings) -> Result<Sweep> {
        // With the drive unplugged every file looks deleted.
        ensure!(
            self.folder.is_dir(),
            "the recording folder {} is not there",
            self.folder.display()
        );
        let mut state = self.lock();
        let mut done = Sweep::default();
        let limit = clip_budget(settings.limit_gb, self.exports_bytes()).unwrap_or(u64::MAX);
        let keep_ms = u64::from(settings.keep_rounds_days) * DAY_MS;
        let mut used = clip_bytes(&state);

        let mut oldest: Vec<(u64, String)> = state
            .clips
            .values()
            .map(|c| (c.started_at, c.id.clone()))
            .collect();
        oldest.sort();

        for (_, id) in &oldest {
            let c = &state.clips[id];
            let expired = now.saturating_sub(c.round_started_at.unwrap_or(c.started_at)) > keep_ms;
            if expired || used > limit {
                if let Some(freed) = self.drop_round(&mut state, id) {
                    used = used.saturating_sub(freed);
                    done.rounds += 1;
                    done.bytes += freed;
                }
            }
        }
        let in_montages = clips_used(&state);
        for (_, id) in &oldest {
            if used <= limit {
                break;
            }
            if state.clips[id].favourite || in_montages.contains(id) {
                continue;
            }
            let before = clip_bytes(&state);
            match self.delete_locked(&mut state, id, To::Nowhere) {
                Ok(()) => {
                    used = clip_bytes(&state);
                    done.clips += 1;
                    done.bytes += before.saturating_sub(used);
                }
                Err(e) => tracing::warn!("{e:#}"),
            }
        }
        Ok(done)
    }

    /// The bytes freed, or `None` if there is no round or it has to stay for now.
    fn drop_round(&self, state: &mut State, id: &str) -> Option<u64> {
        let file = state.clips[id].round_file.clone()?;
        let size = file_size(&file);
        if let Err(e) = self.remove(&file) {
            tracing::warn!("{e:#}");
            return None;
        }
        let _ = fs::remove_dir(file.parent()?);
        for c in state
            .clips
            .values_mut()
            .filter(|c| c.round_file.as_ref() == Some(&file))
        {
            forget_round(c);
            if let Err(e) = self.save(c) {
                tracing::warn!("{e:#}");
            }
        }
        Some(size)
    }

    /// Bytes taken by the library's own files and exports, and free bytes on its drive.
    pub fn usage(&self) -> Usage {
        let exports_bytes = self.exports_bytes();
        let state = self.lock();
        let in_montages = clips_used(&state);
        let stays = |c: &&Clip| c.favourite || in_montages.contains(&c.id);
        let favourites = state.clips.values().filter(stays);
        Usage {
            used_bytes: clip_bytes(&state) + exports_bytes,
            exports_bytes,
            favourites_bytes: favourites.map(|c| file_size(&c.file)).sum(),
            free_bytes: free_bytes(&self.folder),
        }
    }

    /// Only the folder beside the clips. Another one that the user chose is not ours to count.
    fn exports_bytes(&self) -> u64 {
        let files = fs::read_dir(self.folder.join("exports"));
        let files = files.into_iter().flatten().flatten();
        files
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum()
    }
}

fn clip_bytes(state: &State) -> u64 {
    let rounds: HashSet<_> = state
        .clips
        .values()
        .filter_map(|c| c.round_file.as_deref())
        .collect();
    let clips = state.clips.values().flat_map(|c| {
        [
            Some(c.file.as_path()),
            c.thumbnail.as_deref(),
            c.keys.as_deref(),
        ]
    });
    clips.flatten().chain(rounds).map(file_size).sum()
}

fn file_size(file: &Path) -> u64 {
    fs::metadata(file).map_or(0, |m| m.len())
}
