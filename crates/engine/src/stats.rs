//! One line per recorder run in `stats.jsonl`: numbers for a problem report. They stay on this PC.
use skulltape_types::SessionStats;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

const KEEP: usize = 200;

pub fn file(cache: &Path) -> PathBuf {
    cache.join("stats.jsonl")
}

/// Adds a run and forgets the oldest ones.
pub fn add(file: &Path, stats: &SessionStats) -> io::Result<()> {
    // The event loop and the worker can both be the last to let go of a session.
    static WRITING: Mutex<()> = Mutex::new(());
    let _one = crate::lock(&WRITING);
    let old = fs::read_to_string(file).unwrap_or_default();
    let new = serde_json::to_string(stats)?;
    let lines: Vec<&str> = old.lines().chain([new.as_str()]).collect();
    let mut text = lines[lines.len().saturating_sub(KEEP)..].join("\n");
    text.push('\n');
    fs::create_dir_all(file.parent().unwrap_or(file))?;
    fs::write(file, text)
}

/// Newest first. Lines that make no sense are skipped.
pub fn recent(file: &Path, most: usize) -> Vec<SessionStats> {
    let text = fs::read_to_string(file).unwrap_or_default();
    let mut all: Vec<SessionStats> = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    // A run is written after its last clip, which may be later than the start of the next run.
    all.sort_by_key(|s| std::cmp::Reverse(s.started_at));
    all.truncate(most);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_and_survives_a_broken_line() {
        let dir = std::env::temp_dir().join(format!("skulltape-stats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = file(&dir);
        assert_eq!(recent(&file, 20), []);
        for started_at in 1..=KEEP as u64 + 5 {
            let stats = SessionStats {
                started_at,
                ..SessionStats::default()
            };
            add(&file, &stats).unwrap();
        }
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text.lines().count(), KEEP);
        fs::write(&file, format!("{text}{{\"startedAt\":")).unwrap();
        let newest: Vec<_> = recent(&file, 2).iter().map(|s| s.started_at).collect();
        assert_eq!(newest, [205, 204]);
        fs::remove_dir_all(&dir).unwrap();
    }
}
