//! Lets `skulltape-cli` and AI agents use the app. What they may do is in crates/control; this is how it is done.
use crate::{exports, windows, App};
use anyhow::{Context, Result};
use skulltape_control::{home, pipe_name, serve, Host};
use skulltape_types::{
    effects::{Preset, PresetKind},
    *,
};
use std::{
    fs,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
};
use tauri::{AppHandle, Emitter, Manager, State};

/// The switch in the settings is asked at every request, so it needs no restart.
pub fn start(app: &AppHandle) -> Result<()> {
    serve(
        &pipe_name(&home().context("no folder for the settings")?),
        Arc::new(Control(app.clone())),
    )
}

struct Control(AppHandle);

impl Control {
    fn app(&self) -> State<'_, App> {
        self.0.state()
    }
}

impl Host for Control {
    fn status(&self) -> Status {
        self.app().engine.status()
    }

    fn settings(&self) -> Settings {
        self.app().engine.settings()
    }

    fn matches(&self) -> Vec<MatchGroup> {
        self.app().engine.library().groups()
    }

    fn patch(&self, id: &str, patch: &ClipPatch) -> Result<Clip> {
        let clip = self.app().engine.patch(id, patch)?;
        // The window only knows of its own changes.
        let _ = self.0.emit("library-changed", ());
        Ok(clip)
    }

    fn recut(&self, id: &str, want: Span) -> Result<Clip> {
        self.app().engine.recut(id, want)
    }

    fn export(
        &self,
        request: &ExportRequest,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<ExportResult> {
        let app = self.app();
        exports::run(&app, request, &mut |done| {
            progress(done);
            if cancel.load(Ordering::Relaxed) {
                exports::cancel(&app, &request.clip_id);
            }
        })
    }

    fn montages(&self) -> Vec<Montage> {
        self.app().engine.library().montages()
    }

    fn save_montage(&self, montage: Montage) -> Result<Montage> {
        let saved = self.app().engine.save_montage(montage)?;
        let _ = self.0.emit("library-changed", ());
        Ok(saved)
    }

    fn export_montage(
        &self,
        request: &MontageExport,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<ExportResult> {
        let app = self.app();
        exports::run_montage(&app, request, &mut |done| {
            progress(done);
            if cancel.load(Ordering::Relaxed) {
                exports::cancel(&app, &request.montage.id);
            }
        })
    }

    fn presets(&self) -> Vec<Preset> {
        self.app().presets(PresetKind::Effects).list()
    }

    fn key_presets(&self) -> Vec<Preset> {
        self.app().presets(PresetKind::Keys).list()
    }

    fn show(&self, id: &str) -> Result<()> {
        windows::show_clip(&self.0, id);
        Ok(())
    }

    fn frame(&self, clip: &Clip, at_ms: u64, width: u32) -> Result<Vec<u8>> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let app = self.app();
        let dir = app.paths.cache().join("frames");
        fs::create_dir_all(&dir)?;
        let file = dir.join(format!("{}.jpg", COUNT.fetch_add(1, Ordering::Relaxed)));
        skulltape_media::frame(&app.tools, &clip.file, at_ms, width, &file)?;
        let jpeg = fs::read(&file)?;
        let _ = fs::remove_file(&file);
        Ok(jpeg)
    }

    fn set_paused(&self, paused: bool) {
        self.app().engine.set_paused(paused);
    }

    fn sessions(&self) -> Vec<SessionStats> {
        self.app().engine.recent_sessions(20)
    }
}
