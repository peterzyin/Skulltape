//! From the recorder's file with the keys of a whole session to the ones of a round.
use anyhow::Result;
use skulltape_types::{
    keys::{KeyAction, KeyEvent, KeyLog},
    recorder::{KeyLine, KEYS_FILE},
};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{BufRead, BufReader, ErrorKind},
    path::Path,
};

/// The keys between two moments. A key that is down at the start or the end is pressed or released there.
/// `None` if no keys were recorded or none was pressed.
pub fn cut(session: &Path, start: u64, end: u64) -> Result<Option<KeyLog>> {
    let file = match File::open(session.join(KEYS_FILE)) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let mut log = KeyLog::default();
    let mut held = BTreeSet::<KeyAction>::new();
    let mut over = false;
    for line in BufReader::new(file).split(b'\n') {
        // The last line may be half written.
        match serde_json::from_slice(&line?) {
            Ok(KeyLine::Labels { labels }) if !over => log.labels = labels,
            Ok(KeyLine::Event(e)) if e.at < start => change(&mut held, &e),
            Ok(KeyLine::Event(e)) if e.at <= end => {
                if log.events.is_empty() {
                    log.events.extend(held.iter().map(|&action| KeyEvent {
                        at: start,
                        action,
                        down: true,
                    }));
                }
                change(&mut held, &e);
                log.events.push(e);
            }
            Ok(KeyLine::Event(_)) => over = true,
            _ => {}
        }
    }
    if log.events.is_empty() {
        // Without a single event the recorder had stopped, so what was held before says nothing.
        return Ok(None);
    }
    log.events.extend(held.into_iter().map(|action| KeyEvent {
        at: end,
        action,
        down: false,
    }));
    Ok(Some(log))
}

fn change(held: &mut BTreeSet<KeyAction>, e: &KeyEvent) {
    if e.down {
        held.insert(e.action);
    } else {
        held.remove(&e.action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyAction::*;

    #[test]
    fn a_round_gets_its_own_part() {
        let dir = std::env::temp_dir().join(format!("skulltape-keylog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(cut(&dir, 0, 100).unwrap(), None, "no file");
        let label = |l: &str| format!(r#"{{"labels":[{{"action":"jump","label":"{l}"}}]}}"#);
        let event = |at: u64, action: &str, down: bool| {
            format!(r#"{{"at":{at},"action":"{action}","down":{down}}}"#)
        };
        let lines = [
            label("Space"),
            event(50, "forward", true),
            event(60, "jump", true),
            event(70, "jump", false),
            event(120, "fire", true),
            "junk".into(),
            event(130, "fire", false),
            event(200, "walk", true),
            label("V"),
            event(320, "walk", false),
            event(330, "forward", false),
            r#"{"at":340,"act"#.into(),
        ];
        std::fs::write(dir.join(KEYS_FILE), lines.join("\n")).unwrap();
        let part = |start, end| {
            let log = cut(&dir, start, end).unwrap()?;
            let events: Vec<_> = log
                .events
                .iter()
                .map(|e| (e.at, e.action, e.down))
                .collect();
            Some((log.labels[0].label.clone(), events))
        };
        let first = [
            (100, Forward, true),
            (120, Fire, true),
            (130, Fire, false),
            (200, Walk, true),
            (250, Forward, false),
            (250, Walk, false),
        ];
        // The new name came before the next event, but nobody can tell whether before 250.
        assert_eq!(part(100, 250), Some(("V".into(), first.to_vec())));
        assert_eq!(part(0, 65).unwrap().1.len(), 4);
        assert_eq!(part(0, 65).unwrap().0, "Space");
        assert_eq!(part(250, 300), None);
        assert_eq!(part(400, 500), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
