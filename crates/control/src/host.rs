//! What the operations need from the app. The app implements it in src-tauri/src/control.rs; tests use `fake`.
use anyhow::Result;
use skulltape_types::{effects::Preset, *};
use std::sync::atomic::AtomicBool;

/// Errors reach a person or an agent, so they are plain sentences.
pub trait Host: Send + Sync {
    fn status(&self) -> Status;
    fn settings(&self) -> Settings;
    fn matches(&self) -> Vec<MatchGroup>;
    /// Like every change here, it must reach an open window too.
    fn patch(&self, id: &str, patch: &ClipPatch) -> Result<Clip>;
    /// Cuts the clip again from its full round. `want` is in round-file time.
    fn recut(&self, id: &str, want: Span) -> Result<Clip>;
    /// Stops soon after `cancel` becomes true.
    fn export(
        &self,
        request: &ExportRequest,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<ExportResult>;
    /// Newest first.
    fn montages(&self) -> Vec<Montage>;
    /// Adds it if its id is empty, else replaces the one with that id.
    fn save_montage(&self, montage: Montage) -> Result<Montage>;
    /// Stops soon after `cancel` becomes true.
    fn export_montage(
        &self,
        request: &MontageExport,
        progress: &mut dyn FnMut(f32),
        cancel: &AtomicBool,
    ) -> Result<ExportResult>;
    /// Those that come with Skulltape, then the user's own.
    fn presets(&self) -> Vec<Preset>;
    /// The same for the key overlay.
    fn key_presets(&self) -> Vec<Preset>;
    /// Opens the window on this clip.
    fn show(&self, id: &str) -> Result<()>;
    /// A JPEG of the picture at an offset inside the clip.
    fn frame(&self, clip: &Clip, at_ms: u64, width: u32) -> Result<Vec<u8>>;
    fn set_paused(&self, paused: bool);
    /// Newest first.
    fn sessions(&self) -> Vec<SessionStats>;
}
