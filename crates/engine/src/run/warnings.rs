//! What the user should know now: one plain sentence each, with what to do.
use super::{Loop, Phase};
use skulltape_library::clip_budget;
use skulltape_types::{recorder::SourceState, Warning};
use std::time::Instant;

/// Quieter than this is digital silence: no signal at all, not a quiet room.
const SILENCE: f32 = 1e-5;

impl Loop {
    pub(super) fn warnings(&mut self) -> Vec<Warning> {
        let mut out = self.recording_warnings();
        // Last: the tray shows only the first, and clips are still made without the hotkey.
        if let Some(message) = self.hotkey_problem.clone().filter(|_| self.onboarded) {
            out.push(Warning {
                code: "hotkey".into(),
                message,
            });
        }
        out
    }

    fn recording_warnings(&mut self) -> Vec<Warning> {
        let timing = &self.deps.timing;
        let mut out = vec![];
        let mut warn = |code: &str, message: String| {
            out.push(Warning {
                code: code.into(),
                message,
            })
        };

        if !self.onboarded {
            return out;
        }
        let settings = self.shared.settings();
        let (folder, limit_gb) = (settings.folder, settings.limit_gb);
        if folder != self.home.folder && self.next_home.is_none() {
            let (folder, spare) = (folder.display(), self.home.folder.display());
            warn(
                "folder-missing",
                format!("{folder} is not available, so clips go to {spare}."),
            );
        }
        if self.seen.is_some() && self.server.is_none() {
            let port = self.targets.gsi_port;
            warn(
                "gsi-port",
                format!("No clips can be made: another program is using port {port}. Close that program."),
            );
        }
        if let Some(problem) = &self.cfg_problem {
            warn("gsi-config", problem.clone());
        }
        if let Some(job) = &self.failed_job {
            warn("clip-failed", job.clone());
        }
        let exports = self.usage.exports_bytes;
        if let Some(limit) = limit_gb.filter(|gb| exports > u64::from(*gb) << 29) {
            let exports = exports as f64 / f64::from(1 << 30);
            warn(
                "exports-large",
                format!("Exports use {exports:.0} GB of your {limit} GB storage limit. Delete some, or raise the limit in Settings."),
            );
        }
        if clip_budget(limit_gb, exports).is_some_and(|b| self.usage.favourites_bytes > b) {
            // The sweep deletes everything else first, new clips too.
            warn(
                "limit-reached",
                "Favourites and clips in montages fill your storage limit, so new clips are deleted. Raise the limit in Settings, or remove some of them.".into(),
            );
        }
        let Some(game_since) = self.game_since else {
            self.lasting.clear();
            return out;
        };

        if self.restart_cs2 {
            warn("restart-cs2", "Restart CS2 to start getting clips.".into());
        } else if self.server.is_some() && self.cfg_problem.is_none() {
            // In the menu CS2 may be quiet, but it says something soon after its start.
            let silent = self.heard_cs2.unwrap_or(game_since).elapsed();
            let limit = if self.tracker.in_match() {
                timing.gsi_silent
            } else {
                timing.gsi_silent * 6
            };
            if silent > limit && (self.tracker.in_match() || self.heard_cs2.is_none()) {
                warn("gsi-silent", "No clips are being made. Restart CS2.".into());
            }
        }
        if self.tracker.watching() {
            warn(
                "watching",
                "No clips are made while you watch a demo or match. If you are playing, please report this with Help > Copy diagnostics.".into(),
            );
        }
        if self.low_disk {
            let folder = self.home.folder.display();
            let free = self.usage.free_bytes as f64 / 1e9;
            warn(
                "low-disk",
                format!("Recording is off: only {free:.1} GB is free for {folder}. Free some space, or choose another folder."),
            );
        }
        if let Some(failure) = &self.failure {
            warn(
                "recorder-failed",
                format!("{failure} Rounds may be missing. If this stays, restart the PC."),
            );
        }

        let Some(r) = self
            .recording
            .as_ref()
            .filter(|r| r.phase == Phase::Recording)
        else {
            self.lasting.clear();
            return out;
        };
        if r.encoder.as_ref().is_some_and(|e| e.contains("x264")) && !r.x264_chosen {
            warn(
                "x264",
                "Recording runs on the processor and may lower your FPS. Update your graphics driver.".into(),
            );
        }
        let Some(h) = &r.health else { return out };
        let minimised = self
            .seen
            .as_ref()
            .and_then(|s| s.game.as_ref())
            .is_some_and(|g| g.minimised);
        let launched = game_since.elapsed() > timing.launch;
        let bad = |s: SourceState| matches!(s, SourceState::Missing | SourceState::Failed);
        let silent_mic = h.mic == SourceState::Ok
            && r.mic_peak < SILENCE
            && r.since.elapsed() > timing.mic_silent;

        let now = Instant::now();
        let checks = [
            ("minimised", minimised, "CS2 is minimised, so it is not being recorded."),
            (
                "no-picture",
                !minimised && launched && bad(h.picture),
                "CS2 is not being recorded. Set it to Fullscreen Windowed.",
            ),
            (
                "no-game-audio",
                launched && bad(h.game),
                "CS2's sound is not being recorded. Restart CS2.",
            ),
            (
                "mic-missing",
                bad(h.mic),
                "Your microphone is not being recorded. Connect it, or choose another one in Settings.",
            ),
            (
                "mic-silent",
                silent_mic,
                "Your microphone is silent. Check that it is on, or choose another one in Settings.",
            ),
            (
                "no-keys",
                h.keys == SourceState::Failed,
                "Your keys are not being recorded. Start Steam and CS2 without administrator rights.",
            ),
        ];
        for (code, holds, message) in checks {
            if !holds {
                self.lasting.remove(code);
            } else if now - *self.lasting.entry(code).or_insert(now) >= timing.notice {
                warn(code, message.into());
            }
        }
        out
    }
}
