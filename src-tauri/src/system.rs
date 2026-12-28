//! What this PC has, for setup and the settings, and what a problem report needs.
use crate::{logs, App};
use anyhow::{bail, Context, Result};
use skulltape_engine::{find_cs2, find_recorder};
use skulltape_types::{
    AudioDevice, SessionStats, Settings, Status, SystemCheck, VoiceApp, VOICE_APPS,
};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};
use tracing::warn;

const CLI: &str = "skulltape-cli.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn check(app: &App) -> SystemCheck {
    let settings = app.engine.settings();
    let runs = running();
    SystemCheck {
        cs2_folder: cs2_folder(&settings),
        cs2_running: runs("cs2.exe"),
        encoders: encoders(),
        voice_apps: VOICE_APPS
            .into_iter()
            .map(|(exe, name)| VoiceApp {
                exe: exe.into(),
                name: name.into(),
                running: runs(exe),
            })
            .collect(),
        // Without microphones the rest is still useful.
        mics: mics().unwrap_or_else(|e| {
            warn!("microphones: {e:#}");
            vec![]
        }),
        drives: skulltape_library::drives(),
    }
}

/// Tells whether a program runs, as of now.
pub fn running() -> impl Fn(&str) -> bool {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let mut system = System::new().ok();
    if let Some(s) = &mut system {
        s.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    }
    move |exe| {
        let mut all = system.iter().flat_map(|s| s.processes().values());
        all.any(|p| p.name().eq_ignore_ascii_case(exe))
    }
}

/// Asked once: it starts OBS, and the graphics card does not change while we run.
fn encoders() -> Vec<String> {
    static FOUND: OnceLock<Vec<String>> = OnceLock::new();
    let ask = || -> Result<Vec<String>> {
        let exe = find_recorder();
        let out = Command::new(&exe)
            .arg("--probe")
            .current_dir(exe.parent().context("no folder")?)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .with_context(|| format!("{} did not start", exe.display()))?;
        let answer: serde_json::Value =
            serde_json::from_slice(&out.stdout).context("the recorder gave no list")?;
        Ok(serde_json::from_value(answer["encoders"].clone())?)
    };
    if let Some(e) = FOUND.get() {
        return e.clone();
    }
    match ask() {
        Ok(e) => FOUND.get_or_init(|| e).clone(),
        Err(e) => {
            warn!("encoders: {e:#}");
            vec![]
        }
    }
}

fn mics() -> Result<Vec<AudioDevice>> {
    // On a thread of its own, because COM must be set up per thread and Tauri's threads are shared.
    let list = || -> Result<Vec<AudioDevice>> {
        wasapi::initialize_mta().ok()?;
        let all =
            wasapi::DeviceEnumerator::new()?.get_device_collection(wasapi::Direction::Capture)?;
        (0..all.get_nbr_devices()?)
            .map(|i| {
                let d = all.get_device_at_index(i)?;
                Ok(AudioDevice {
                    id: d.get_id()?,
                    name: d.get_friendlyname()?,
                })
            })
            .collect()
    };
    std::thread::spawn(list)
        .join()
        .unwrap_or_else(|_| bail!("the list could not be read"))
}

fn cs2_folder(settings: &Settings) -> Option<PathBuf> {
    settings
        .cs2_folder
        .clone()
        .filter(|f| f.is_dir())
        .or_else(find_cs2)
}

/// The command line program. Beside this one, or where cargo puts it in the repo.
pub fn cli() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let beside = exe.with_file_name(CLI);
    let kinds =
        |dir: &Path| ["debug", "release"].map(|kind| dir.join("target").join(kind).join(CLI));
    let built = exe.ancestors().skip(2).flat_map(kinds);
    let found = std::iter::once(beside.clone())
        .chain(built)
        .find(|p| p.is_file());
    found.unwrap_or(beside)
}

/// Shows a file in Explorer.
pub fn reveal(file: &Path) -> Result<()> {
    // Explorer wants the quotes inside the argument, after the comma.
    let arg = format!(
        "/select,\"{}\"",
        file.display().to_string().replace('/', "\\")
    );
    explorer(|c| c.raw_arg(arg))
}

/// Opens a folder, or a `ms-settings:` page.
pub fn open(what: impl AsRef<OsStr>) -> Result<()> {
    explorer(|c| c.arg(what))
}

fn explorer(add: impl FnOnce(&mut Command) -> &mut Command) -> Result<()> {
    add(&mut Command::new("explorer.exe"))
        .spawn()
        .map(drop)
        .context("Explorer did not start")
}

/// A report without anything that says who it is from.
pub fn diagnostics(app: &App) -> String {
    let (settings, status) = (app.engine.settings(), app.engine.status());
    let cache = app.paths.cache();
    let mut logs = vec![logs::file(cache), logs::old_file(cache)];
    let work = settings.folder.join("work");
    logs.push(work.join("obs.log"));
    // A session that is running or did not end well still has its own folder.
    let mut sessions: Vec<_> = fs::read_dir(&work)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    sessions.sort();
    if let Some(last) = sessions.last() {
        logs.extend(
            fs::read_dir(last)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "log")),
        );
    }
    let text = report(&settings, &status, &app.engine.recent_sessions(10), &logs);
    hide(
        &text,
        &std::env::var("USERNAME").unwrap_or_default(),
        &std::env::var("COMPUTERNAME").unwrap_or_default(),
    )
}

fn report(
    settings: &Settings,
    status: &Status,
    sessions: &[SessionStats],
    logs: &[PathBuf],
) -> String {
    let mut out = format!(
        "Skulltape {}\n{}\nGraphics: {}\nEncoders: {}\n\nStatus: {status:#?}\n\nSettings: {settings:#?}\n",
        env!("CARGO_PKG_VERSION"),
        sysinfo::System::long_os_version().unwrap_or_else(|_| "Windows, unknown version".into()),
        graphics().join(", "),
        encoders().join(", "),
    );
    out.push_str("\nLast recordings, newest first:\n");
    for s in sessions {
        out.push_str(&serde_json::to_string(s).unwrap_or_default());
        out.push('\n');
    }
    for log in logs {
        if let Ok(text) = tail(log, 30_000) {
            let name = log.file_name().unwrap_or_default().to_string_lossy();
            out.push_str(&format!("\n--- {name}\n{text}\n"));
        }
    }
    out
}

fn tail(file: &Path, bytes: u64) -> Result<String> {
    let mut f = File::open(file)?;
    let start = f.metadata()?.len().saturating_sub(bytes);
    f.seek(SeekFrom::Start(start))?;
    let mut all = vec![];
    f.read_to_end(&mut all)?;
    let text = String::from_utf8_lossy(&all).into_owned();
    // Not half a line at the start.
    Ok(if start == 0 {
        text
    } else {
        text.split_once('\n')
            .map_or(String::new(), |(_, rest)| rest.into())
    })
}

fn graphics() -> Vec<String> {
    use windows_registry::LOCAL_MACHINE;
    let class = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    (0..10)
        .filter_map(|n| {
            let key = LOCAL_MACHINE.open(format!(r"{class}\{n:04}")).ok()?;
            Some(format!(
                "{} ({})",
                key.get_string("DriverDesc").ok()?,
                key.get_string("DriverVersion").ok()?
            ))
        })
        .collect()
}

/// Takes out the user and PC names, Steam ids and tokens.
fn hide(text: &str, user: &str, pc: &str) -> String {
    let mut text = text.to_owned();
    for (name, instead) in [(user, "<user>"), (pc, "<pc>")] {
        // Shorter names would tear ordinary words apart; the folder below still covers them.
        if name.chars().count() >= 3 {
            text = replace_ignoring_case(&text, name, instead);
        }
    }
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    for c in text.chars().chain(['\0']) {
        if c.is_ascii_alphanumeric() {
            word.push(c);
            continue;
        }
        let steam = word.len() == 17
            && word.starts_with("7656")
            && word.bytes().all(|b| b.is_ascii_digit());
        let token = word.len() >= 32 && word.bytes().all(|b| b.is_ascii_hexdigit());
        out.push_str(if steam {
            "<steam id>"
        } else if token {
            "<token>"
        } else {
            &word
        });
        word.clear();
        if c != '\0' {
            out.push(c);
        }
    }
    // `C:\Users\x\` for names too short for the first step.
    let mut lines = String::with_capacity(out.len());
    for line in out.split_inclusive('\n') {
        let mut rest = line;
        while let Some(at) = rest.find("Users") {
            let (before, after) = rest.split_at(at + 5);
            lines.push_str(before);
            let slashes = after.len() - after.trim_start_matches(['\\', '/']).len();
            let (sep, name) = after.split_at(slashes);
            lines.push_str(sep);
            rest = name;
            if slashes > 0 {
                let end = name.find(['\\', '/', '"', '\n']).unwrap_or(name.len());
                lines.push_str("<user>");
                rest = &name[end..];
            }
        }
        lines.push_str(rest);
    }
    lines
}

fn replace_ignoring_case(text: &str, what: &str, with: &str) -> String {
    // Lowercasing may change the length outside ASCII, so only ASCII case is ignored.
    let (hay, needle) = (text.to_ascii_lowercase(), what.to_ascii_lowercase());
    let (mut out, mut from) = (String::with_capacity(text.len()), 0);
    while let Some(at) = hay[from..].find(&needle) {
        out.push_str(&text[from..from + at]);
        out.push_str(with);
        from += at + needle.len();
    }
    out + &text[from..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_does_not_say_who_it_is_from() {
        let text = "C:\\Users\\Zoë Example\\Videos on GAMER-PC\nid 76561198000000001, token \"0123456789abcdef0123456789abcdef\"\nzoë example";
        let hidden = hide(text, "Zoë Example", "GAMER-PC");
        assert_eq!(
            hidden,
            "C:\\Users\\<user>\\Videos on <pc>\nid <steam id>, token \"<token>\"\nzoë example"
                .replace("zoë example", "<user>")
        );
    }

    #[test]
    fn a_short_user_name_is_hidden_in_folders_only() {
        let hidden = hide(
            "folder: \"C:\\\\Users\\\\Al\\\\Videos\", also c:/Users/Al\nAlso normal",
            "Al",
            "",
        );
        assert_eq!(
            hidden,
            "folder: \"C:\\\\Users\\\\<user>\\\\Videos\", also c:/Users/<user>\nAlso normal"
        );
    }
}
