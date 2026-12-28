# Architecture

What each part does and how the parts meet. The types in `crates/types` are the exact contract.

```
src-tauri  (skulltape.exe)      tray, windows, hotkey, clipboard, notifications, commands for the UI
  |- engine                     watches CS2, reads GSI, decides what each finished round becomes
  |    |- skulltape-rec.exe     separate process: OBS, files, track audio (crates/recorder)
  |    |- media                 FFmpeg: cut, WAV tracks, thumbnail, export
  |    |    `- effects          draws the effects of an export, frame by frame
  |    `- library               clips on disk, settings, limits
  `- control                    what other programs may ask for, when switched on
cli        (skulltape-cli.exe)  command line and MCP server, talks to the app over a named pipe
ui/                             Svelte + TypeScript, talks to src-tauri only
```

## On disk

```
<clips folder>/
  clips/<match id>/match.json
  clips/<match id>/Mirage R14 3K.mp4        plus .json (a Clip), .jpg and, if keys were recorded, .keys (a KeyLog)
  rounds/<match id>/R14.mp4                 full round, kept 7 days by default
  montages/<montage id>.json                a Montage: clips by id, each with a trim, mix and effects of its own
  work/<session id>/                        files being recorded, keys.jsonl if keys are recorded, and jobs/ (see Engine)
  exports/                                  exports and copies, unless another folder is chosen
%APPDATA%/Skulltape/settings.json
%APPDATA%/Skulltape/presets/              effect presets you saved, one JSON file each, and those of the key overlay in keys/
%LOCALAPPDATA%/Skulltape/cache/             WAV tracks for playback and other things that can be made again
```

Environment overrides, for tests and development: `SKULLTAPE_HOME` replaces both app-data folders.
`SKULLTAPE_TARGETS` is a JSON object that replaces parts of `engine::Targets` (game exe, window string,
voice app, CS2 cfg folder, Steam folder, GSI port). **Tests must set the cfg folder, so that they never write into the
real CS2 folder.**

Match id: `2026-12-23_19-05-12_mirage`. Clip id: `<match id>_r14`. Local time. Montage id: `montage_<ms>`.

## Time

All times are wall-clock milliseconds. A file knows the wall clock of its first frame, so a moment inside
it is `at - started_at`. A copy without re-encoding starts at the keyframe at or before the wanted start
(one per second), so `Clip::started_at` must be the *actual* first frame, not the requested one. Kill
markers depend on it.

## Any PC

Nothing about one PC may be assumed: drive letters, the Steam folder, the GPU vendor, the monitor, a
microphone, a voice app.

- **First run.** `Settings::onboarded` is false on a new PC. Until setup is finished, the engine neither
  records nor writes the GSI file into the CS2 folder: setup tells the user about that file first.
- **`check_system`** gathers what setup and settings need: the CS2 folder, the internal drives (roomiest
  first), the encoders, the microphones and the known voice apps.
- `skulltape-rec.exe --probe` prints one line, `{"encoders":["nvenc","x264"]}`, and exits without recording.
- `Settings::cs2_folder` and `Settings::voice_app` override what is found. `SKULLTAPE_TARGETS` overrides
  both, for tests.
- The installer carries everything: the app, the recorder, the OBS runtime and FFmpeg. Nothing is
  downloaded on first run.

## Updates

`src-tauri/src/update.rs`, with Tauri's updater plugin.

- **Where from.** `plugins.updater` in `tauri.conf.json` holds the address of `latest.json` and the public key. While
  either is empty, nothing is asked and no button appears. The same goes for a copy without `uninstall.exe` beside it,
  such as one built from source.
- **When.** 30 s after the start, then every 6 hours, or an hour after an attempt that failed. Never while CS2 runs, before
  the setup is done or with `Settings::check_updates` off. **Check for updates** in the Help menu and the about window
  asks at once, also with the setting off, but not while CS2 runs. `Engine::game_running` says whether CS2 runs, also while
  recording is paused.
- **A click** downloads the installer, checks its signature and the version in it, and starts it. Skulltape stays open while
  the installer unpacks. If CS2 starts before the new files are complete, the update is dropped and the button comes back
  later. Quitting Skulltape drops it too.
- **The installer** gets `/S /UPDATE /D=<folder>`. It unpacks beside the old version, and then runs `skulltape.exe --quit`.
  Skulltape looks once more for CS2, an export and unsaved settings (`update::is_unpacked`): it either stops the installer,
  or ends as Quit does. The installer swaps the two folders and starts the new version. If anything fails, the old
  version stays. When it had ended already, it is started with `--update-failed`, which makes it say so.

## Voice

Track 0 of a recording is the full mix, 1 is CS2, 2 is the voice app (`voice`), 3 is the microphone. The
voice track is there even when nothing is recorded on it. `Settings::voice_app` is `auto` (the first of
`types::VOICE_APPS` that runs), `none`, or a program such as `Mumble.exe`. `Status::voice_app` is the name
of the one that is running, or null. The app may start, restart or be missing at any time.

## Exports

`ExportRequest::limit_mb` is null for original quality (the video is copied), or a size that the clip is
re-encoded to stay under. Every export and every copy goes to `Settings::exports()`: the chosen folder, or
`<clips folder>/exports`. Names are `<clip>.mp4`, `<clip> (10 MB).mp4`, `<clip> (effects).mp4` and
`<clip> (effects, 10 MB).mp4`, then ` (2)` and so on. `<clip>` is the name the user gave it (`Clip::name`), as far as
Windows takes it, else that of the clip's file. A file is never overwritten. An export never changes the clip.

With `ExportRequest::effects` every frame is drawn again, at 60 fps at most, and the trim is exact. Under a size limit
the drawn video goes into a temporary file first. Motion blur for the player waits until every export is done.

**Montages.** `MontageExport` holds the montage as the window shows it, saved or not. The files are `<name>.mp4` and
`<name> (10 MB).mp4`. The largest finished picture and the highest rate among the parts (60 at most) count for all;
smaller ones are scaled up to fit, with black bars. Every part is encoded once, to a whole number of frames, and the
parts are joined without encoding them again. Their sound stays uncompressed until it is joined, so it cannot drift,
and fades for 4 ms at each cut, so that it does not click. Under a size limit the joined video is encoded once more.

## Storage

`Settings::limit_gb` is null by default, which keeps every clip. Full rounds are deleted after
`keep_rounds_days` either way. With a limit, the oldest full rounds go first, then the oldest clips;
favorites and clips in a montage stay. Exports in the default exports folder count as used space and are never deleted by
Skulltape, but take at most half of the limit away from clips. When they take more than half, the warning
`exports-large` says so. Only files that the library itself knows are ever deleted.

## crates/recorder: `skulltape-rec.exe`

The protocol is in `types::recorder`: one JSON object per line, commands on stdin, events on stdout,
free-form logging on stderr.

With `Config::keys` it also writes the player's actions to `keys.jsonl` in the session folder, on a thread of its
own (`input.rs` reads, `keys.rs` decides what counts). If that fails, the recording goes on. The rules are in
[FAQ.md](FAQ.md#what-does-record-keys-save).

## crates/media

FFmpeg and ffprobe run as separate programs, without a console window and below normal priority. It probes,
cuts without re-encoding (and returns the span it really got), makes thumbnails, decodes one WAV per track
(sample 0 at the first video frame) and exports clips and montages. Every function writes to a temporary name in the target
folder and renames at the end, so a crash never leaves half a file under a real name.

## crates/effects

Pictures and samples in, pictures and samples out; it knows neither files nor FFmpeg. `crates/media` pipes raw frames
from one FFmpeg through it into another, with only a few frames waiting on each side. The order of the effects, the
formulas and how to add one are in [EFFECTS.md](EFFECTS.md).

## crates/library

Opens the clips folder, reads the JSON files (a broken one is skipped and reported, never deleted), patches
and deletes clips, chooses unused file names, applies the retention rules above and reports used and free
space. It also loads and saves the settings.

A clip that the user deletes goes to the Recycle Bin with all its files (`recycle`). Put back in their place, they are a
clip again at the next start. The retention rules delete for good (`delete`). Where a drive has no Recycle Bin, as a USB
stick or a network folder, Windows deletes for good too.

A montage names clips and never owns them. A deleted clip leaves every montage, and a montage without clips goes. When
a clip is cut again, the trims of its parts move with it, so that they show the same moments. A part whose clip cannot
be read is left out, but stays in the file.

## crates/engine

- Watches for the game process, starts the recorder, and stops it when the game exits.
- Holds the round logic, tested against replayed GSI data. The first update of a new buy time ends the round before it.
  Then OBS splits the recording at its next keyframe, and the finished file is cut or deleted. A clip never holds
  another round's kills.
- After your death GSI describes the player you watch, so a round is only dropped once your own kill total was seen again
  in the next one.
- **No lost clip:** before a round is processed its job is written to `work/<session>/jobs/`, and the round
  in progress is saved there on every kill. After a crash, the next start finishes those jobs. Work files
  that no job needs are deleted only once their round is settled.
- Demos and spectating are recognized by `allplayers`. While a match is ignored for that reason, a warning
  says so, because a wrong guess would otherwise lose every clip in silence.
- With `Settings::record_keys` it reads the player's binds from CS2's and Steam's files, never writes them, and tells
  the recorder when CS2 says that the player is typing or in a menu. Each clip gets the keys of its whole round, so a
  new cut keeps them.
- `src/bin/headless.rs` runs the engine without a window and prints events, for the simulated match.

## Agent interface: crates/control and crates/cli

`crates/control` holds one table of operations (`ops::OPS`) and serves it on a named pipe. `skulltape-cli.exe`
shows it to people and scripts as a command line, and to AI agents as an MCP server (`skulltape-cli mcp`). It is off until
`Settings::agent_control` is switched on, and it can never delete clips or montages, change settings or send anything
anywhere. When an agent changes a clip or makes a montage the app emits `library-changed`, and the open clip's name, trim, mix
and favorite follow in the player. The details are in
[AGENTS-INTERFACE.md](AGENTS-INTERFACE.md).

## Logs and statistics

The app logs with `tracing` to files on the PC, and keeps one line per recording session in `stats.jsonl`
(a `SessionStats`: frames, late and skipped frames, rounds, clips, slowest clip, warnings, whether the
recorder failed). Nothing of this leaves the PC. **Copy diagnostics** puts versions, hardware, settings and
recent logs on the clipboard, without user or PC names, Steam IDs or tokens, for the user to paste where
they choose.

## UI commands (src-tauri)

| Command | What it does |
|---|---|
| `get_status() -> Status`, `set_paused({paused})` | Recording state and warnings |
| `list_library() -> MatchGroup[]`, `open_clips_folder()` | The library |
| `open_clip({id}) -> Playback`, `open_round({id}) -> Playback` | Video and WAV tracks for the player |
| `patch_clip({id, patch}) -> Clip`, `recut_clip({id, want}) -> Clip`, `delete_clip({id})` | Changes to a clip |
| `export_clip({request}) -> ExportResult`, `cancel_export({id})`, `reveal({path})` | Exports |
| `list_montages() -> Montage[]`, `save_montage({montage}) -> Montage`, `delete_montage({id})` | Montages, newest first. An empty id adds a new one; the answer is as it was saved |
| `export_montage({request}) -> ExportResult` | Progress and `cancel_export` go by the montage's id |
| `get_settings() -> Settings`, `set_settings({settings}) -> Settings`, `pick_folder() -> string \| null` | Settings |
| `motion_parts({id, effects, trim}) -> MotionPart[]`, `render_motion({id, effects, trim, from}) -> MotionEnd`, `stop_motion()` | Motion blur for the player, see [EFFECTS.md](EFFECTS.md#in-the-player) |
| `clip_keys({id}) -> KeyLog \| null` | The keys recorded with a clip |
| `list_presets({kind}) -> Preset[]`, `save_preset({kind, name, effects}) -> Preset[]`, `delete_preset({kind, name}) -> Preset[]`, `import_preset({kind}) -> Preset \| null`, `reveal_preset({kind, name})` | Presets, of the effects or of the key overlay |
| `check_system() -> SystemCheck` | What this PC has |
| `open_window({name})`, `close_settings() -> boolean` | The settings and about windows. `close_settings` acts as the window's own close button and is false if it stays open to ask about unsaved changes |
| `notifications_allowed() -> boolean`, `open_notification_settings()`, `test_notification()` | Windows notifications |
| `get_note() -> Kept \| null` | What the note over CS2 says |
| `requested_clip() -> string \| null` | The clip that something outside asked to show, once |
| `agent_info() -> { cli }` | Path of `skulltape-cli.exe` |
| `recent_sessions() -> SessionStats[]`, `open_logs_folder()` | Statistics (newest first, at most 20) and logs |
| `get_update() -> UpdateOffer \| null`, `check_update() -> UpdateOffer \| null`, `install_update()`, `update_failed() -> string \| null` | A newer version, see [Updates](#updates). `check_update` asks at once. `install_update` ends the app. `update_failed` says once why the last one was not installed |
| `copy_diagnostics()`, `app_info() -> { version }`, `quit()` | The rest |

Errors are plain sentences. Events: `status` (Status), `library-changed`, `settings-changed` (Settings),
`export-progress` (ExportProgress), `update` (UpdateOffer or null), `note` (Kept or null), `motion-part` (the file of a finished part) and `open-clip` (a clip id, when
the main window is already open). Files are loaded through Tauri's asset protocol (`convertFileSrc`).

**Windows.** Settings and about are real windows, loaded from the same page with `?window=settings` or
`?window=about`; they stay above the main window and close with it, and settings asks first when there are
unsaved changes. First-run setup stays in the main window. No window has a system title bar: the page draws
its own.

**Theme.** `Settings::theme` names one, or stands for `Settings::custom_theme`. The settings window shows a theme in every
window while it is only being tried, through `localStorage` (`ui/src/lib/colors.svelte.ts`), and takes it back when it is
not saved. New windows open in its background color, so that they do not flash.

**Note over CS2.** The hotkey, and nothing else, shows for 2 s whether the round will be saved (`EngineEvent::Kept`,
`src-tauri/src/note.rs`). It is a page of ours (`?window=note`) in a see-through window on top, which lets clicks through
and never takes the focus. The recorder captures CS2's window alone, so the note is not in the clip. The window is made
when CS2 starts and stays hidden, and `Settings::hotkey_note` turns it off.

**Notification.** After CS2 closes and the last clip is done, one Windows notification says how many clips
were made, or why there are none; a click opens the library. Never during play. It can be turned off, and
the app says when Windows itself would not show it.

**Playback.** The video element is muted. Each track's WAV is decoded into memory and played through Web
Audio with its own gain, locked to the video's clock, so a toggle is only a change of volume.
