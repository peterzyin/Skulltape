//! Newer versions of Skulltape: looks for one on its own, and installs it when the user says so.
//!
//! Where to look and whose signature counts is in `tauri.conf.json` under `plugins.updater`. While either is empty
//! nothing here runs. See .github/workflows/release.yml.
use crate::{exports, windows, App};
use anyhow::{anyhow, bail, Context, Result};
use skulltape_types::UpdateOffer;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        mpsc::{channel, RecvTimeoutError},
        Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{async_runtime, AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Error, Update, Updater, UpdaterExt};
use tracing::{info, warn};

/// The installer starts the old version with this when it could not replace it.
pub const FAILED: &str = "--update-failed";
const NOT_INSTALLED: &str = "The update was not installed. Restart your PC and try again.";

/// Not during the rush after Windows has started.
const FIRST: Duration = Duration::from_secs(30);
const AGAIN: Duration = Duration::from_secs(6 * 3600);
/// After an attempt that failed. The PC may have been offline.
const RETRY: Duration = Duration::from_secs(3600);

#[derive(Default)]
pub struct Updates(Mutex<State>);

#[derive(Default)]
struct State {
    /// Newer than this one, as of the last answer.
    found: Option<Update>,
    /// A request is on its way.
    asking: bool,
    /// The user has asked, so what was found is shown also with the setting off.
    by_hand: bool,
    /// When we last had an answer or gave up, and whether it worked.
    asked: Option<(Instant, bool)>,
    /// 0 to 1 from the click on.
    progress: Option<f32>,
    /// What the window was last told.
    shown: Option<UpdateOffer>,
    /// Unpacks the new version beside this one.
    installer: Option<Child>,
    /// It is done with that, and waits for us to end.
    unpacked: bool,
    /// When it was stopped. It may have asked us to end just before.
    stopped: Option<Instant>,
    failed: Option<String>,
}

/// What the decisions depend on.
#[derive(Clone, Copy)]
struct Now {
    /// The setting is on, and the first setup is done.
    wanted: bool,
    /// CS2 runs, recorded or not.
    game: bool,
    exporting: bool,
}

/// `asked` is how long ago the last attempt was, and whether it worked.
fn may_ask(now: Now, running_for: Duration, asked: Option<(Duration, bool)>) -> bool {
    let due = match asked {
        None => running_for >= FIRST,
        Some((ago, true)) => ago >= AGAIN,
        Some((ago, false)) => ago >= RETRY,
    };
    now.wanted && !now.game && due
}

fn offer(now: Now, version: Option<&str>, progress: Option<f32>) -> Option<UpdateOffer> {
    // Switching the setting off does not stop what was asked for.
    let shown = !now.game && (now.wanted || progress.is_some());
    version.filter(|_| shown).map(|version| UpdateOffer {
        version: version.into(),
        progress,
        exporting: now.exporting,
    })
}

#[derive(Debug, PartialEq)]
enum May {
    Go,
    /// CS2 runs. The button is back when it is closed.
    Later,
    AfterExport,
}

fn may_install(now: Now) -> May {
    match now {
        Now { game: true, .. } => May::Later,
        Now {
            exporting: true, ..
        } => May::AfterExport,
        _ => May::Go,
    }
}

/// The address and the key are both filled in.
fn configured(updater: &serde_json::Value) -> bool {
    let filled = |v: &serde_json::Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
    let endpoints = updater["endpoints"].as_array();
    endpoints.is_some_and(|all| !all.is_empty() && all.iter().all(filled))
        && filled(&updater["pubkey"])
}

/// A sentence for the user. The log gets the rest.
fn explain(e: &Error) -> &'static str {
    match e {
        Error::Reqwest(_) | Error::Network(_) => {
            "The update could not be downloaded. Check your connection and try again."
        }
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => {
            "The update is damaged or not from Skulltape, so it was not installed. Try again later."
        }
        _ => "The update could not be installed. Try again later.",
    }
}

fn state(app: &AppHandle) -> MutexGuard<'_, State> {
    let updates = app.state::<Updates>().inner();
    updates.0.lock().unwrap_or_else(|e| e.into_inner())
}

fn now(app: &AppHandle) -> Now {
    let state = app.state::<App>();
    let settings = state.engine.settings();
    Now {
        wanted: settings.check_updates && settings.onboarded,
        game: state.engine.game_running(),
        exporting: exports::running(&state),
    }
}

/// Beside its uninstaller. Any other copy, such as one built from source, would not be the one that gets replaced.
fn installed_in() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?;
    let installed = folder.join("uninstall.exe").is_file();
    installed.then(|| folder.into())
}

fn config(app: &AppHandle) -> &serde_json::Value {
    let plugins = &app.config().plugins.0;
    plugins.get("updater").unwrap_or(&serde_json::Value::Null)
}

pub fn start(app: &AppHandle) {
    if std::env::args().any(|a| a == FAILED) {
        warn!("the update was not installed");
        state(app).failed = Some(NOT_INSTALLED.into());
    }
    if !configured(config(app)) || installed_in().is_none() {
        info!("this copy does not update itself");
        return;
    }
    let app = app.clone();
    let started = Instant::now();
    thread::spawn(move || {
        let mut cleaned = false;
        loop {
            // Not while the user's own click has a new one on its way.
            if !cleaned && started.elapsed() >= FIRST && state(&app).progress.is_none() {
                clean();
                cleaned = true;
            }
            look(&app, started);
            show(&app);
            thread::sleep(Duration::from_secs(1));
        }
    });
}

/// Deletes the installers of earlier updates. The last one still ran when it started us.
fn clean() {
    let files = fs::read_dir(std::env::temp_dir());
    for file in files.into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.starts_with("skulltape-") && name.contains("-updater-") {
            let _ = fs::remove_dir_all(file.path());
        }
    }
}

/// Asks for a newer version when it is time to.
fn look(app: &AppHandle, started: Instant) {
    let now = now(app);
    let mut s = state(app);
    if s.asking || s.progress.is_some() {
        return;
    }
    if !now.wanted {
        // Switched on again, it asks at once.
        s.asked = None;
        if !s.by_hand {
            s.found = None;
        }
        return;
    }
    let asked = s.asked.map(|(at, worked)| (at.elapsed(), worked));
    if !may_ask(now, started.elapsed(), asked) {
        return;
    }
    s.asking = true;
    drop(s);
    let app = app.clone();
    async_runtime::spawn(async move { ask(&app).await });
}

/// False when there was no answer.
async fn ask(app: &AppHandle) -> bool {
    let answer = match updater(app) {
        Ok(updater) => updater.check().await,
        Err(e) => Err(e),
    };
    let worked = answer.is_ok();
    let mut s = state(app);
    s.asking = false;
    s.asked = Some((Instant::now(), worked));
    match answer {
        Ok(found) => {
            let version = found.as_ref().map(|u| u.version.as_str());
            info!("newest version: {}", version.unwrap_or("this one"));
            // The download that runs keeps what it began with.
            if s.progress.is_none() {
                s.found = found;
            }
        }
        Err(e) => warn!("could not ask for a newer version: {e}"),
    }
    worked
}

/// The user asks, whatever the setting says. None when this is the newest version.
pub async fn check(app: &AppHandle) -> Result<Option<UpdateOffer>> {
    if !configured(config(app)) || installed_in().is_none() {
        bail!("This copy does not update itself.");
    }
    if now(app).game {
        bail!("Close CS2 to check.");
    }
    {
        let mut s = state(app);
        (s.asking, s.by_hand) = (true, true);
    }
    if !ask(app).await {
        bail!("No answer. Check your connection.");
    }
    show(app);
    Ok(offered(app))
}

fn updater(app: &AppHandle) -> std::result::Result<Updater, Error> {
    // Only a test, with a server on this PC, may do without.
    let https = config(app)["dangerousInsecureTransportProtocol"] != true;
    app.updater_builder()
        .timeout(Duration::from_secs(30))
        .configure_client(move |client| {
            client
                .https_only(https)
                .user_agent("skulltape")
                .connect_timeout(Duration::from_secs(20))
                .read_timeout(Duration::from_secs(30))
        })
        .build()
}

pub fn offered(app: &AppHandle) -> Option<UpdateOffer> {
    let now = now(app);
    current(&state(app), now)
}

fn current(s: &State, now: Now) -> Option<UpdateOffer> {
    let now = Now {
        wanted: now.wanted || s.by_hand,
        ..now
    };
    let version = s.found.as_ref().map(|u| u.version.as_str());
    offer(now, version, s.progress)
}

/// Tells the window, if anything has changed.
fn show(app: &AppHandle) {
    let now = now(app);
    let mut s = state(app);
    let next = current(&s, now);
    if s.shown != next {
        s.shown = next;
        let _ = app.emit("update", &s.shown);
    }
}

pub fn take_failed(app: &AppHandle) -> Option<String> {
    state(app).failed.take()
}

/// The user wants the newer version. When all goes well, Skulltape ends and the installer starts the new one.
pub fn install(app: &AppHandle) -> Result<()> {
    let may = may_install(now(app));
    let update = {
        let mut s = state(app);
        let (None, Some(update), true) = (s.progress, s.found.clone(), may != May::Later) else {
            return Ok(());
        };
        if may == May::AfterExport {
            bail!(AFTER_EXPORT);
        }
        s.progress = Some(0.0);
        update
    };
    show(app);
    info!("update to {}: started", update.version);
    let result = get_and_quit(app, update);
    if !matches!(result, Ok(true)) {
        info!("update: stopped");
        state(app).progress = None;
        show(app);
    }
    result.map(drop)
}

const AFTER_EXPORT: &str = "Wait for the export to finish, then update again.";

/// False when it has to wait, and the user knows or need not know why.
fn get_and_quit(app: &AppHandle, update: Update) -> Result<bool> {
    // Unsaved changes are better asked about now than after the download.
    if !windows::close_settings(app) {
        return Ok(false);
    }
    let Some(bytes) = download(app, &update)? else {
        info!("update: CS2 was started");
        return Ok(false);
    };
    if !may_go_on(app, Duration::from_secs(60))? {
        return Ok(false);
    }
    info!("starting the installer of {}", update.version);
    let installer = launch(&update.version, &bytes).map_err(|e| {
        warn!("the installer did not start: {e:#}");
        anyhow!("The update could not be installed. Try again later.")
    })?;
    {
        let mut s = state(app);
        (s.installer, s.unpacked) = (Some(installer), false);
    }
    let result = unpack(app);
    if matches!(result, Ok(true)) {
        // From here on it only waits for us to end.
        state(app).installer = None;
        windows::exit(app);
    } else {
        stop_installer(app);
    }
    result
}

/// False when CS2 runs. `patience` is for the question about unsaved settings, which may have been opened since.
fn may_go_on(app: &AppHandle, patience: Duration) -> Result<bool> {
    if !windows::close_settings(app) && !windows::is_gone_within(app, "settings", patience) {
        bail!("Save your settings, then update again.");
    }
    match may_install(now(app)) {
        May::Go => Ok(true),
        May::Later => Ok(false),
        May::AfterExport => bail!(AFTER_EXPORT),
    }
}

/// Writes the installer to a folder that nobody else knows, and starts it. It needs half a minute to unpack, beside this
/// version, and this one goes on meanwhile.
fn launch(version: &str, bytes: &[u8]) -> Result<Child> {
    let folder = installed_in().context("not installed")?;
    let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let name = format!("skulltape-{version}-updater-{:x}", since_1970.as_nanos());
    let temp = std::env::temp_dir().join(name);
    fs::create_dir(&temp)?;
    let exe = temp.join(format!("skulltape-{version}-installer.exe"));
    fs::write(&exe, bytes)?;
    Ok(Command::new(exe)
        .args(["/S", "/UPDATE"])
        // NSIS wants it last, and without quotes.
        .raw_arg(format!("/D={}", folder.display()))
        // Or it would keep our folder in use.
        .current_dir(temp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?)
}

/// Waits until the new files are complete. False when CS2 was started.
fn unpack(app: &AppHandle) -> Result<bool> {
    loop {
        thread::sleep(Duration::from_millis(100));
        if app.state::<App>().engine.game_running() {
            info!("update: CS2 was started");
            return Ok(false);
        }
        let mut s = state(app);
        if s.unpacked {
            drop(s);
            // The installer waits 30 s for us, and the last clip needs some of them.
            return may_go_on(app, Duration::from_secs(10));
        }
        // None when Skulltape is being quit.
        let Some(installer) = &mut s.installer else {
            return Ok(false);
        };
        if let Some(status) = installer.try_wait()? {
            warn!("update: the installer gave up, {status}");
            bail!(NOT_INSTALLED);
        }
    }
}

/// An installer has asked us to end. True when it is ours: `unpack` decides, or has just decided against it.
pub fn is_unpacked(app: &AppHandle) -> bool {
    let mut s = state(app);
    s.unpacked = s.installer.is_some();
    s.unpacked
        || s.stopped
            .is_some_and(|at| at.elapsed() < Duration::from_secs(5))
}

/// It has not touched this version yet, because it cannot while we run.
fn stop_installer(app: &AppHandle) {
    let mut installer = {
        let mut s = state(app);
        let Some(installer) = s.installer.take() else {
            return;
        };
        s.stopped = Some(Instant::now());
        installer
    };
    let _ = installer.kill();
    let _ = installer.wait();
    clean();
    if let Some(folder) = installed_in() {
        // What it unpacked, see scripts/installer.nsi. Only here: another installer may be at work at any other time.
        let _ = fs::remove_dir_all(format!("{}.new", folder.display()));
    }
}

/// The installer, checked against our key. None when CS2 was started, which needs the connection more.
fn download(app: &AppHandle, update: &Update) -> Result<Option<Vec<u8>>> {
    let (done, wait) = channel();
    let (handle, update) = (app.clone(), update.clone());
    let job = async_runtime::spawn(async move {
        let (mut got, mut last) = (0, 0.0);
        let progress = |bytes: usize, all: Option<u64>| {
            got += bytes as u64;
            let share = all.map_or(0.0, |all| got as f32 / all.max(1) as f32);
            // Only the steps that can be seen.
            let share = (share.min(1.0) * 100.0).floor() / 100.0;
            if share > last {
                last = share;
                state(&handle).progress = Some(share);
                show(&handle);
            }
        };
        let _ = done.send(update.download(progress, || ()).await);
    });
    loop {
        match wait.recv_timeout(Duration::from_millis(200)) {
            Ok(Ok(bytes)) => return Ok(Some(bytes)),
            Ok(Err(e)) => {
                warn!("update: {e}");
                bail!(explain(&e));
            }
            Err(RecvTimeoutError::Timeout) if app.state::<App>().engine.game_running() => {
                job.abort();
                return Ok(None);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => bail!("The update could not be downloaded."),
        }
    }
}

/// Skulltape ends. When that is not for the update, there is none.
pub fn finish(app: &AppHandle) {
    if app.try_state::<Updates>().is_some() {
        stop_installer(app);
    }
}

/// The installer gave up while we were running, and wants us to say so. An open window hears it from `install`.
pub fn gave_up(app: &AppHandle) {
    if app.get_webview_window("main").is_none() {
        state(app).failed = Some(NOT_INSTALLED.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const IDLE: Now = Now {
        wanted: true,
        game: false,
        exporting: false,
    };
    const GAME: Now = Now { game: true, ..IDLE };
    const OFF: Now = Now {
        wanted: false,
        ..IDLE
    };
    const EXPORTING: Now = Now {
        exporting: true,
        ..IDLE
    };

    #[test]
    fn asks_soon_after_the_start_and_then_a_few_times_a_day() {
        let hours = |h: u64| Duration::from_secs(h * 3600);
        assert!(!may_ask(IDLE, Duration::from_secs(5), None));
        assert!(may_ask(IDLE, FIRST, None));
        assert!(!may_ask(IDLE, hours(9), Some((hours(5), true))));
        assert!(may_ask(IDLE, hours(9), Some((hours(6), true))));
        assert!(may_ask(IDLE, hours(9), Some((hours(1), false))));
        assert!(!may_ask(IDLE, hours(9), Some((hours(0), false))));
    }

    #[test]
    fn never_asks_during_a_game_or_when_switched_off() {
        let day = Duration::from_secs(86_400);
        for asked in [None, Some((day, true)), Some((day, false))] {
            assert!(!may_ask(GAME, day, asked));
            assert!(!may_ask(OFF, day, asked));
        }
    }

    #[test]
    fn the_button_is_there_only_when_it_can_be_used() {
        let shown = |now, version, progress| offer(now, version, progress).is_some();
        assert!(!shown(IDLE, None, None));
        assert!(shown(IDLE, Some("0.2.0"), None));
        assert!(!shown(GAME, Some("0.2.0"), None));
        assert!(!shown(GAME, Some("0.2.0"), Some(0.5)));
        assert!(!shown(OFF, Some("0.2.0"), None));
        assert!(shown(OFF, Some("0.2.0"), Some(0.5)), "already asked for");
        assert!(offer(EXPORTING, Some("0.2.0"), None).unwrap().exporting);
    }

    #[test]
    fn a_game_and_an_export_come_first() {
        assert_eq!(may_install(IDLE), May::Go);
        assert_eq!(may_install(OFF), May::Go);
        assert_eq!(may_install(EXPORTING), May::AfterExport);
        let both = Now {
            game: true,
            ..EXPORTING
        };
        assert_eq!(
            (may_install(GAME), may_install(both)),
            (May::Later, May::Later)
        );
    }

    #[test]
    fn does_nothing_without_an_address_and_a_key() {
        let with = |endpoints: &[&str], key: &str| {
            configured(&json!({ "endpoints": endpoints, "pubkey": key }))
        };
        assert!(!configured(&serde_json::Value::Null));
        assert!(!with(&[], ""));
        assert!(!with(&["https://example.com/latest.json"], " "));
        assert!(!with(&[], "key"));
        assert!(!with(&[""], "key"));
        assert!(with(&["https://example.com/latest.json"], "key"));
    }

    /// Whatever is filled in later, a build from this repository must not be open to others.
    #[test]
    fn the_configuration_is_safe() {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &all["plugins"]["updater"];
        let config: tauri_plugin_updater::Config = serde_json::from_value(updater.clone()).unwrap();
        assert!(config.endpoints.iter().all(|url| url.scheme() == "https"));
        assert_eq!(config.endpoints.is_empty(), config.pubkey.is_empty());
        assert!(config.require_signed_version && !config.allow_downgrades);
        assert!(!config.dangerous_insecure_transport_protocol);
        assert!(!config.dangerous_accept_invalid_certs);
        assert!(!config.dangerous_accept_invalid_hostnames);
    }

    /// The updater goes by the version there, and the window shows the one in Cargo.toml.
    #[test]
    fn the_same_things_are_written_in_different_files() {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(all["version"], env!("CARGO_PKG_VERSION"));
        let id = format!("!define ID {}", all["identifier"]);
        assert!(include_str!("../../scripts/installer.nsi").contains(&id));
    }
}
