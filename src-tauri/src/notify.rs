//! After CS2 closes: one notification with the number of new clips, or why there are none. Never
//! during play.
use crate::{own_home, windows as our_windows, App};
use anyhow::{ensure, Result};
use skulltape_types::{kills_title, map_title, now_ms, Clip, RecordingState, Status, Warning};
use std::{sync::Mutex, thread};
use tauri::{AppHandle, Manager};
use tauri_winrt_notification::Toast;
use tracing::{info, warn};
use windows::{
    core::HSTRING,
    UI::Notifications::{NotificationSetting, ToastNotificationManager},
};

/// Warnings that explain why a session gave no clips, the plainest reason first.
const SERIOUS: [&str; 8] = [
    "low-disk",
    "recorder-failed",
    "no-picture",
    "gsi-config",
    "gsi-port",
    "restart-cs2",
    "gsi-silent",
    "watching",
];

/// The time CS2 is running.
#[derive(Default)]
pub struct Playing(Mutex<Option<Session>>);

#[derive(Default)]
struct Session {
    since: u64,
    /// Serious ones seen so far, also those that went away.
    problems: Vec<Warning>,
}

impl Session {
    fn see(&mut self, warnings: &[Warning]) {
        for w in warnings
            .iter()
            .filter(|w| SERIOUS.contains(&w.code.as_str()))
        {
            self.problems.retain(|p| p.code != w.code);
            self.problems.push(w.clone());
        }
    }
}

pub fn update(app: &AppHandle, s: &Status) {
    let playing = app.state::<Playing>();
    let mut session = playing.0.lock().unwrap();
    match s.state {
        RecordingState::Starting | RecordingState::Recording | RecordingState::Failed => {
            session
                .get_or_insert_with(|| Session {
                    since: now_ms(),
                    ..Session::default()
                })
                .see(&s.warnings);
        }
        RecordingState::Waiting => {
            if let Some(session) = session.take() {
                let app = app.clone();
                thread::spawn(move || report(&app, &session));
            }
        }
        RecordingState::Paused => {}
    }
}

fn report(app: &AppHandle, session: &Session) {
    let engine = &app.state::<App>().engine;
    // The last round is still being cut when CS2 has closed.
    if !engine.settled()
        || engine.status().state != RecordingState::Waiting
        || !engine.settings().notify
    {
        return;
    }
    let groups = engine.library().groups();
    let new: Vec<Clip> = groups
        .into_iter()
        .flat_map(|g| g.clips)
        .filter(|c| c.started_at >= session.since)
        .collect();
    if let Some(note) = note(&new, &session.problems) {
        if let Err(e) = show(app, note) {
            warn!("notification: {e:#}");
        }
    }
}

#[derive(Debug, PartialEq)]
struct Note {
    title: String,
    text: String,
    /// What a click opens, besides the window.
    clip: Option<String>,
}

/// Nothing to say when there was neither a clip nor a reason to expect one.
fn note(clips: &[Clip], problems: &[Warning]) -> Option<Note> {
    let Some(best) = clips
        .iter()
        .max_by_key(|c| (c.kill_count(), c.headshots(), c.started_at))
    else {
        let reason = SERIOUS
            .iter()
            .find_map(|code| problems.iter().find(|p| p.code == *code))?;
        return Some(Note {
            title: "No clips were saved".into(),
            text: reason.message.clone(),
            clip: None,
        });
    };
    let (text, clip) = match (clips.len(), best.kill_count()) {
        (1, _) => ("Click to watch it.".into(), Some(best)),
        // Only rounds kept with the hotkey: none is better than the others.
        (_, 0) => ("Click to watch them.".into(), None),
        (_, n) => {
            let best_kills = kills_title(n);
            let text = format!("Best: R{} {best_kills}. Click to watch it.", best.round);
            (text, Some(best))
        }
    };
    Some(Note {
        title: title(clips),
        text,
        clip: clip.map(|c| c.id.clone()),
    })
}

fn title(clips: &[Clip]) -> String {
    let n = clips.len();
    let clip = if n == 1 { "clip" } else { "clips" };
    match clips {
        [first, rest @ ..] if rest.iter().all(|c| c.map == first.map) => {
            format!("{n} new {clip} from {}", map_title(&first.map))
        }
        _ => format!("{n} new {clip}"),
    }
}

/// For the button in the settings.
pub fn test(app: &AppHandle) -> Result<()> {
    ensure!(
        allowed(app),
        "notifications from Skulltape are off in Windows"
    );
    let text = "Your new clips show up here after you close CS2.".into();
    show(
        app,
        Note {
            title: "Notifications work".into(),
            text,
            clip: None,
        },
    )
}

fn show(app: &AppHandle, note: Note) -> Result<()> {
    if !allowed(app) {
        // Windows accepts it all the same, and shows nothing.
        warn!(
            "Windows blocks our notifications, so this one is not seen: {}",
            note.title
        );
    }
    let (handle, clip) = (app.clone(), note.clip);
    Toast::new(sender(app))
        .title(&note.title)
        .text1(&note.text)
        .on_activated(move |_| {
            match &clip {
                Some(id) => our_windows::show_clip(&handle, id),
                None => our_windows::show_library(&handle),
            }
            Ok(())
        })
        .show()?;
    info!("notification sent: {}", note.title);
    Ok(())
}

/// Windows shows the name behind this id. The installer registers ours, which only the installed app has.
fn sender(app: &AppHandle) -> &str {
    if cfg!(debug_assertions) || own_home().is_some() {
        Toast::POWERSHELL_APP_ID
    } else {
        &app.config().identifier
    }
}

/// False when the user or an administrator turned them off, for us or for all programs.
pub fn allowed(app: &AppHandle) -> bool {
    let id = HSTRING::from(sender(app));
    let setting =
        ToastNotificationManager::CreateToastNotifierWithId(&id).and_then(|n| n.Setting());
    // Windows may know nothing about a program that has not sent any yet.
    setting.map_or(true, |s| s == NotificationSetting::Enabled)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use skulltape_types::{default_mix, Kill};

    pub fn clip(map: &str, round: u32, kills: u32, headshots: u32) -> Clip {
        let kill = |n| Kill {
            at: 0,
            weapon: String::new(),
            headshot: n < headshots,
        };
        Clip {
            id: format!("{map}_r{round}"),
            match_id: String::new(),
            name: None,
            map: map.into(),
            round,
            kills: (0..kills).map(kill).collect(),
            late_kills: 0,
            started_at: round.into(),
            duration_ms: 0,
            bytes: 0,
            file: "".into(),
            thumbnail: None,
            round_file: None,
            round_started_at: None,
            round_duration_ms: None,
            favourite: false,
            kept: false,
            trim: None,
            mix: default_mix(),
            effects: None,
            keys: None,
        }
    }

    fn problem(code: &str) -> Warning {
        Warning {
            code: code.into(),
            message: format!("About {code}."),
        }
    }

    #[test]
    fn titles() {
        let on = |map| clip(map, 1, 1, 0);
        assert_eq!(title(&[on("de_mirage")]), "1 new clip from Mirage");
        assert_eq!(
            title(&[on("de_mirage"), on("de_mirage")]),
            "2 new clips from Mirage"
        );
        assert_eq!(title(&[on("de_mirage"), on("de_nuke")]), "2 new clips");
    }

    #[test]
    fn clips_are_announced_with_the_best_one() {
        let one = note(&[clip("de_nuke", 3, 2, 0)], &[problem("low-disk")]).unwrap();
        assert_eq!(
            (one.title.as_str(), one.text.as_str()),
            ("1 new clip from Nuke", "Click to watch it.")
        );
        assert_eq!(one.clip.as_deref(), Some("de_nuke_r3"));

        let many = [
            clip("de_nuke", 3, 4, 1),
            clip("de_nuke", 14, 4, 2),
            clip("de_nuke", 20, 1, 1),
        ];
        let many = note(&many, &[]).unwrap();
        assert_eq!(many.text, "Best: R14 4K. Click to watch it.");
        assert_eq!(many.clip.as_deref(), Some("de_nuke_r14"));

        let mut late = clip("de_nuke", 5, 4, 0);
        late.late_kills = 1;
        assert_eq!(
            note(&[late, clip("de_nuke", 6, 4, 4)], &[]).unwrap().text,
            "Best: R5 Ace. Click to watch it."
        );

        let kept = note(&[clip("de_nuke", 1, 0, 0), clip("de_nuke", 2, 0, 0)], &[]).unwrap();
        assert_eq!(
            (kept.text.as_str(), kept.clip),
            ("Click to watch them.", None)
        );
    }

    #[test]
    fn no_clips_are_only_worth_a_word_when_something_was_wrong() {
        assert_eq!(note(&[], &[]), None);
        let mut session = Session::default();
        session.see(&[problem("mic-missing"), problem("x264")]);
        assert_eq!(note(&[], &session.problems), None);

        session.see(&[problem("watching")]);
        session.see(&[]);
        session.see(&[Warning {
            message: "The first words.".into(),
            ..problem("no-picture")
        }]);
        session.see(&[problem("no-picture")]);
        let why = note(&[], &session.problems).unwrap();
        assert_eq!(
            (why.title.as_str(), why.text.as_str()),
            ("No clips were saved", "About no-picture.")
        );
        assert_eq!(session.problems.len(), 2);
    }
}
