//! `skulltape-rec.exe` as a child process.
use crate::run::Msg;
use anyhow::{Context, Result};
use skulltape_types::recorder::{Command, Config, Event};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{self, Child, ChildStdin, Stdio},
    sync::mpsc::Sender,
    thread,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const NAME: &str = "skulltape-rec.exe";

/// When dropped, its stdin closes, which tells it to finish and exit.
pub struct Recorder {
    child: Child,
    stdin: ChildStdin,
}

/// The bare name if it is nowhere, so that starting it says so.
pub fn find() -> PathBuf {
    skulltape_media::program(NAME).unwrap_or_else(|| NAME.into())
}

impl Recorder {
    /// Its events arrive as `Msg::Recorder` with this `run` number, and `Msg::RecorderGone` comes last.
    pub fn start(
        exe: &Path,
        config: Config,
        log: &Path,
        run: u32,
        tx: Sender<Msg>,
    ) -> Result<Self> {
        // The log of the run before stays, because that one may have crashed.
        let _ = fs::rename(log, log.with_extension("old.log"));
        let mut child = process::Command::new(exe)
            .current_dir(exe.parent().context("no folder")?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(File::create(log).map_or(Stdio::null(), Stdio::from))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .with_context(|| format!("could not start {}", exe.display()))?;
        let stdin = child.stdin.take().context("no stdin")?;
        let stdout = child.stdout.take().context("no stdout")?;
        thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                match serde_json::from_slice::<Event>(&line) {
                    Ok(event) => drop(tx.send(Msg::Recorder(run, event))),
                    Err(e) => tracing::warn!(
                        "the recorder said {:?}: {e}",
                        String::from_utf8_lossy(&line)
                    ),
                }
            }
            let _ = tx.send(Msg::RecorderGone(run));
        });
        let mut recorder = Self { child, stdin };
        recorder.send(&Command::Start(Box::new(config)))?;
        Ok(recorder)
    }

    pub fn send(&mut self, command: &Command) -> Result<()> {
        let mut line = serde_json::to_vec(command)?;
        line.push(b'\n');
        self.stdin.write_all(&line)?;
        Ok(self.stdin.flush()?)
    }

    pub fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
