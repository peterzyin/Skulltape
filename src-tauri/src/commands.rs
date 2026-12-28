//! What the UI may ask for. Errors reach the user, so they are plain sentences.
use crate::{
    apply, exports, logs, motion, note, notify, register_hotkey, system, update, windows, App,
};
use anyhow::{bail, Context, Result};
use skulltape_library::Paths;
use skulltape_media as media;
use skulltape_types::{
    effects::{Effects, MotionEnd, MotionPart, Preset, PresetKind},
    keys::KeyLog,
    *,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::{ipc::Invoke, AppHandle, Emitter, State, Wry};

type Answer<T> = std::result::Result<T, String>;

fn say<T>(r: Result<T>) -> Answer<T> {
    r.map_err(|e| format!("{e:#}"))
}

pub fn handler() -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        get_status,
        list_library,
        open_clip,
        open_round,
        patch_clip,
        recut_clip,
        delete_clip,
        export_clip,
        cancel_export,
        list_montages,
        save_montage,
        delete_montage,
        export_montage,
        motion_parts,
        render_motion,
        stop_motion,
        clip_keys,
        list_presets,
        save_preset,
        delete_preset,
        import_preset,
        reveal_preset,
        reveal,
        get_settings,
        set_settings,
        set_paused,
        check_system,
        copy_diagnostics,
        pick_folder,
        open_window,
        open_clips_folder,
        app_info,
        quit,
        close_settings,
        notifications_allowed,
        open_notification_settings,
        test_notification,
        requested_clip,
        get_note,
        agent_info,
        recent_sessions,
        open_logs_folder,
        get_update,
        check_update,
        install_update,
        update_failed
    ]
}

#[tauri::command]
fn get_status(app: State<App>) -> Status {
    app.engine.status()
}

#[tauri::command]
fn list_library(app: State<App>) -> Vec<MatchGroup> {
    app.engine.library().groups()
}

#[tauri::command(async)]
fn open_clip(app: State<App>, id: String) -> Answer<Playback> {
    say((|| {
        let c = exports::clip(&app, &id)?;
        playback(&app, &id, &c.file, c.started_at, c.duration_ms)
    })())
}

#[tauri::command(async)]
fn open_round(app: State<App>, id: String) -> Answer<Playback> {
    say((|| {
        let c = exports::clip(&app, &id)?;
        let (Some(file), Some(at), Some(len)) =
            (c.round_file, c.round_started_at, c.round_duration_ms)
        else {
            bail!("the full round is no longer on disk");
        };
        playback(&app, &format!("{id}_round"), &file, at, len)
    })())
}

fn playback(
    app: &App,
    name: &str,
    video: &Path,
    started_at: u64,
    duration_ms: u64,
) -> Result<Playback> {
    if !video.exists() {
        bail!("the file {} is missing", video.display());
    }
    // A recut clip gets a new start, so it never meets the old tracks.
    let dir = app
        .paths
        .cache()
        .join("tracks")
        .join(format!("{name}_{started_at}_{duration_ms}"));
    let tracks: Vec<_> = Track::ALL
        .iter()
        .map(|&track| PlaybackTrack {
            track,
            file: dir.join(format!("{track:?}.wav").to_lowercase()),
        })
        .collect();
    let tracks = if tracks.iter().all(|t| t.file.exists()) {
        tracks
    } else {
        prune(
            &app.paths.cache().join("tracks"),
            TRACKS_BYTES,
            TRACKS_CLIPS,
        );
        fs::create_dir_all(&dir)?;
        media::wav_tracks(&app.tools, video, &dir)?
    };
    Ok(Playback {
        video: video.into(),
        duration_ms,
        started_at,
        tracks,
    })
}

/// Tracks are about 35 MB per minute of clip, so only those of the last clips stay.
const TRACKS_BYTES: u64 = 1 << 30;
/// Whatever their size: a montage opens many clips in a row and loads their files a little later.
const TRACKS_CLIPS: usize = 20;

/// Deletes the oldest folders in `dir`, down to `most` bytes, but never one of the `least` newest.
fn prune(dir: &Path, most: u64, least: usize) {
    let folders = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten();
    let mut old: Vec<_> = folders(dir).collect();
    old.sort_by_key(|e| std::cmp::Reverse(e.metadata().and_then(|m| m.modified()).ok()));
    let mut bytes = 0;
    for (i, e) in old.into_iter().enumerate() {
        let files = folders(&e.path()).filter_map(|f| f.metadata().ok());
        bytes += files.map(|m| m.len()).sum::<u64>();
        if i >= least && bytes > most {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

/// At start, because the last run may not have ended well.
pub fn clear_cache(paths: &Paths) {
    let _ = fs::remove_dir_all(paths.cache().join("tracks"));
    motion::clean(paths.cache());
}

#[tauri::command(async)]
fn patch_clip(app: State<App>, id: String, patch: ClipPatch) -> Answer<Clip> {
    say(app.engine.patch(&id, &patch))
}

#[tauri::command(async)]
fn recut_clip(app: State<App>, id: String, want: Span) -> Answer<Clip> {
    say(app.engine.recut(&id, want))
}

#[tauri::command(async)]
fn delete_clip(app: State<App>, id: String) -> Answer<()> {
    let deleted = app.engine.library().recycle(&id);
    app.engine.refresh_usage();
    say(deleted)
}

#[tauri::command(async)]
fn export_clip(handle: AppHandle, app: State<App>, request: ExportRequest) -> Answer<ExportResult> {
    say(exports::run(&app, &request, &mut |done| {
        let clip_id = request.clip_id.clone();
        let _ = handle.emit("export-progress", ExportProgress { clip_id, done });
    }))
}

#[tauri::command]
fn list_montages(app: State<App>) -> Vec<Montage> {
    app.engine.library().montages()
}

/// An empty id adds a new one. Answers with the montage as it was saved.
#[tauri::command(async)]
fn save_montage(app: State<App>, montage: Montage) -> Answer<Montage> {
    say(app.engine.save_montage(montage))
}

#[tauri::command(async)]
fn delete_montage(app: State<App>, id: String) -> Answer<()> {
    say(app.engine.delete_montage(&id))
}

/// Progress and `cancel_export` go by the id of the montage.
#[tauri::command(async)]
fn export_montage(
    handle: AppHandle,
    app: State<App>,
    request: MontageExport,
) -> Answer<ExportResult> {
    say(exports::run_montage(&app, &request, &mut |done| {
        let clip_id = request.montage.id.clone();
        let _ = handle.emit("export-progress", ExportProgress { clip_id, done });
    }))
}

/// What of the clip has motion blur, or frames that slow motion lacks, and which of it is there.
#[tauri::command(async)]
fn motion_parts(
    app: State<App>,
    id: String,
    effects: Effects,
    trim: Option<Span>,
) -> Answer<Vec<MotionPart>> {
    say(motion::parts(&app, &id, &effects, trim))
}

/// Makes `from` and the parts after it. The event `motion-part` names each file as soon as it is there.
#[tauri::command(async)]
fn render_motion(
    handle: AppHandle,
    app: State<App>,
    id: String,
    effects: Effects,
    trim: Option<Span>,
    from: PathBuf,
) -> Answer<MotionEnd> {
    say(motion::render(&app, &id, &effects, trim, &from, &|file| {
        let _ = handle.emit("motion-part", file);
    }))
}

#[tauri::command]
fn stop_motion(app: State<App>) {
    app.motion.stop();
}

#[tauri::command(async)]
fn clip_keys(app: State<App>, id: String) -> Answer<Option<KeyLog>> {
    say(app.engine.library().key_log(&id))
}

#[tauri::command(async)]
fn list_presets(app: State<App>, kind: PresetKind) -> Vec<Preset> {
    app.presets(kind).list()
}

#[tauri::command(async)]
fn save_preset(
    app: State<App>,
    kind: PresetKind,
    name: String,
    effects: Effects,
) -> Answer<Vec<Preset>> {
    let all = app.presets(kind);
    say(all.save(&name, &effects).map(|()| all.list()))
}

#[tauri::command(async)]
fn delete_preset(app: State<App>, kind: PresetKind, name: String) -> Answer<Vec<Preset>> {
    let all = app.presets(kind);
    say(all.delete(&name).map(|()| all.list()))
}

/// `None` when no file was chosen.
#[tauri::command(async)]
fn import_preset(handle: AppHandle, app: State<App>, kind: PresetKind) -> Answer<Option<Preset>> {
    use tauri_plugin_dialog::DialogExt;
    let dialog = handle.dialog().file().add_filter("Preset", &["json"]);
    let chosen = dialog.blocking_pick_file().and_then(|f| f.into_path().ok());
    say(chosen
        .map(|file| app.presets(kind).import(&file))
        .transpose())
}

#[tauri::command(async)]
fn reveal_preset(app: State<App>, kind: PresetKind, name: String) -> Answer<()> {
    say(app
        .presets(kind)
        .find(&name)
        .context("this preset no longer exists")
        .and_then(|file| system::reveal(&file)))
}

#[tauri::command]
fn cancel_export(app: State<App>, id: String) {
    exports::cancel(&app, &id);
}

#[tauri::command(async)]
fn reveal(path: PathBuf) -> Answer<()> {
    if !path.exists() {
        return Err(format!("{} no longer exists", path.display()));
    }
    say(system::reveal(&path))
}

#[tauri::command]
fn get_settings(app: State<App>) -> Settings {
    app.engine.settings()
}

#[tauri::command(async)]
fn set_settings(handle: AppHandle, app: State<App>, settings: Settings) -> Answer<Settings> {
    say((|| {
        let old_key = app.engine.settings().keep_hotkey;
        app.engine.set_settings(settings)?;
        let now = app.engine.settings();
        // Saved either way, so the other window must know even if Windows refuses a part of it.
        let _ = handle.emit("settings-changed", &now);
        let hotkey_problem = register_hotkey(&handle);
        apply(&handle, &now)?;
        // Otherwise it is an old problem, and a warning is enough.
        if let Some(problem) = hotkey_problem.filter(|_| now.keep_hotkey != old_key) {
            bail!(problem);
        }
        Ok(now)
    })())
}

#[tauri::command]
fn set_paused(app: State<App>, paused: bool) {
    app.engine.set_paused(paused);
}

#[tauri::command(async)]
fn check_system(app: State<App>) -> SystemCheck {
    system::check(&app)
}

#[tauri::command(async)]
fn copy_diagnostics(app: State<App>) -> Answer<()> {
    let text = system::diagnostics(&app);
    say(clipboard_win::set_clipboard_string(&text)
        .map_err(|e| anyhow::anyhow!("the clipboard is in use: {e}")))
}

#[tauri::command(async)]
fn pick_folder(handle: AppHandle) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    handle
        .dialog()
        .file()
        .blocking_pick_folder()?
        .into_path()
        .ok()
}

/// Async, because a window must not be created on the main thread.
#[tauri::command(async)]
fn open_window(handle: AppHandle, name: String) -> Answer<()> {
    say(windows::open(&handle, &name))
}

#[tauri::command(async)]
fn open_clips_folder(app: State<App>) -> Answer<()> {
    let folder = app.engine.settings().folder.join("clips");
    if !folder.is_dir() {
        return Err("there are no clips yet".into());
    }
    say(system::open(folder))
}

#[tauri::command(async)]
fn open_logs_folder(app: State<App>) -> Answer<()> {
    let log = logs::file(app.paths.cache());
    say(if log.exists() {
        system::reveal(&log)
    } else {
        system::open(app.paths.cache())
    })
}

#[tauri::command(async)]
fn recent_sessions(app: State<App>) -> Vec<SessionStats> {
    app.engine.recent_sessions(20)
}

#[tauri::command(async)]
fn notifications_allowed(handle: AppHandle) -> bool {
    notify::allowed(&handle)
}

#[tauri::command(async)]
fn open_notification_settings() -> Answer<()> {
    say(system::open("ms-settings:notifications"))
}

#[tauri::command(async)]
fn test_notification(handle: AppHandle) -> Answer<()> {
    say(notify::test(&handle))
}

#[tauri::command]
fn requested_clip(handle: AppHandle) -> Option<String> {
    windows::take_requested(&handle)
}

/// Async, because it waits for the answer of the page.
#[tauri::command(async)]
fn close_settings(handle: AppHandle) -> bool {
    windows::close_settings(&handle)
}

#[tauri::command(async)]
fn agent_info() -> serde_json::Value {
    serde_json::json!({ "cli": system::cli() })
}

#[tauri::command]
fn app_info() -> serde_json::Value {
    serde_json::json!({ "version": env!("CARGO_PKG_VERSION") })
}

/// What the note over CS2 says. The event `note` tells of every change.
#[tauri::command]
fn get_note(handle: AppHandle) -> Option<Kept> {
    note::current(&handle)
}

/// The newer version that can be installed now. The event `update` tells of every change.
#[tauri::command]
fn get_update(handle: AppHandle) -> Option<UpdateOffer> {
    update::offered(&handle)
}

/// Asks now, because the user wants to know. Also with `Settings::check_updates` off.
#[tauri::command]
async fn check_update(handle: AppHandle) -> Answer<Option<UpdateOffer>> {
    say(update::check(&handle).await)
}

/// Ends Skulltape when all goes well. Does nothing when there is no newer version, or CS2 runs.
#[tauri::command]
async fn install_update(handle: AppHandle) -> Answer<()> {
    // Not on a thread of the async runtime: it waits for the download, which may be queued on that very thread.
    let work = tauri::async_runtime::spawn_blocking(move || update::install(&handle));
    say(work.await.map_err(Into::into).flatten())
}

/// Why the last update was not installed. Answers only once.
#[tauri::command]
fn update_failed(handle: AppHandle) -> Option<String> {
    update::take_failed(&handle)
}

#[tauri::command]
fn quit(handle: AppHandle) {
    windows::quit(&handle);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_tracks_stay() {
        let dir = std::env::temp_dir().join(format!("skulltape-tracks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let now = std::time::SystemTime::now();
        for n in 0..6u64 {
            let folder = dir.join(format!("clip{n}"));
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("game.wav"), [0; 100]).unwrap();
            // The highest number is the newest.
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            let handle = fs::OpenOptions::new()
                .write(true)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(&folder)
                .unwrap();
            let age = std::time::Duration::from_secs(60 * (6 - n));
            handle.set_modified(now - age).unwrap();
        }
        let left = || {
            let mut names: Vec<_> = fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names.join(" ")
        };
        prune(&dir, 600, 2);
        assert_eq!(left(), "clip0 clip1 clip2 clip3 clip4 clip5", "all fit");
        prune(&dir, 450, 2);
        assert_eq!(left(), "clip2 clip3 clip4 clip5");
        prune(&dir, 0, 2);
        assert_eq!(left(), "clip4 clip5", "too large, but in use");
        fs::remove_dir_all(&dir).unwrap();
    }
}
