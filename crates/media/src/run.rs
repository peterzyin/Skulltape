//! Running FFmpeg and ffprobe, and the temporary files they write.
use crate::Tools;
use anyhow::{bail, Context, Result};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
        OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};

const POLL: Duration = Duration::from_millis(50);
/// A child that makes no progress for this long is hung.
const STALL: Duration = Duration::from_secs(120);

pub fn quiet(tools: &Tools) -> Command {
    let mut c = Command::new(&tools.ffmpeg);
    c.args(["-hide_banner", "-v", "error", "-nostdin", "-nostats", "-y"]);
    c
}

/// Runs FFmpeg with the arguments `args` adds. `on_time` gets the output time reached, in seconds.
pub fn ffmpeg(
    tools: &Tools,
    cancel: Option<&AtomicBool>,
    on_time: &mut dyn FnMut(f64),
    args: impl FnOnce(&mut Command),
) -> Result<()> {
    let mut command = quiet(tools);
    command.args(["-progress", "pipe:1"]);
    args(&mut command);
    // Progress keeps coming from a stuck FFmpeg, so only changed values count.
    let mut seen = [String::new(), String::new(), String::new()];
    run(command, cancel, STALL, |line| {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        if key == "out_time_us" {
            if let Ok(us) = value.parse::<i64>() {
                on_time(us.max(0) as f64 / 1e6);
            }
        }
        let Some(i) = ["out_time_us", "total_size", "frame"]
            .iter()
            .position(|k| *k == key)
        else {
            return false;
        };
        let changed = seen[i] != value;
        seen[i] = value.to_owned();
        changed
    })
}

pub fn ffprobe(tools: &Tools, args: impl FnOnce(&mut Command)) -> Result<String> {
    let mut command = Command::new(&tools.ffprobe);
    command.args(["-hide_banner", "-v", "error"]);
    args(&mut command);
    let mut out = String::new();
    run(command, None, STALL, |line| {
        out.push_str(line);
        out.push('\n');
        true
    })?;
    Ok(out)
}

/// A child process. It is ended however this is dropped.
pub struct Running {
    child: Killed,
    program: String,
    errors: Option<thread::JoinHandle<String>>,
}

/// Starts it without a window and below the priority of a game.
pub fn start(mut command: Command, stdin: Stdio, stdout: Stdio) -> Result<Running> {
    command
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .stdin(stdin)
        .stdout(stdout)
        .stderr(Stdio::piped());
    let program = Path::new(command.get_program())
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut child = Killed(
        command
            .spawn()
            .with_context(|| format!("could not start {program}"))?,
    );
    end_with_us(&child.0);
    let mut stderr = child.0.stderr.take().context("no stderr")?;
    let errors = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    Ok(Running {
        child,
        program,
        errors: Some(errors),
    })
}

impl Running {
    pub fn stdin(&mut self) -> Result<ChildStdin> {
        self.child.0.stdin.take().context("no stdin")
    }

    pub fn stdout(&mut self) -> Result<ChildStdout> {
        self.child.0.stdout.take().context("no stdout")
    }

    /// None while it runs. An error if it failed, with the last line it wrote.
    pub fn ended(&mut self) -> Result<Option<()>> {
        let Some(status) = self.child.0.try_wait()? else {
            return Ok(None);
        };
        if status.success() {
            return Ok(Some(()));
        }
        let errors = self.errors.take().and_then(|e| e.join().ok());
        let errors = errors.unwrap_or_default();
        let last = errors
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty() && *l != "Conversion failed!");
        bail!(
            "{}: {}",
            self.program,
            last.map_or_else(|| status.to_string(), str::to_owned)
        );
    }
}

/// Says when to give up on children: when the user cancels, or when nothing has moved for too long.
pub struct Watch<'a> {
    cancel: Option<&'a AtomicBool>,
    stall: Duration,
    moved: Instant,
}

impl<'a> Watch<'a> {
    pub fn new(cancel: Option<&'a AtomicBool>) -> Self {
        Self {
            cancel,
            stall: STALL,
            moved: Instant::now(),
        }
    }

    pub fn moved(&mut self) {
        self.moved = Instant::now();
    }

    pub fn check(&self, program: &str) -> Result<()> {
        if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            bail!("cancelled");
        }
        if self.moved.elapsed() > self.stall {
            bail!("{program} stopped responding");
        }
        Ok(())
    }

    /// Waits for something from a thread that serves a child. None if that thread has ended.
    pub fn wait<T>(&mut self, from: &Receiver<T>, program: &str) -> Result<Option<T>> {
        // Also when there is always something: a cancel must not wait for the end.
        self.check(program)?;
        loop {
            match from.recv_timeout(POLL) {
                Ok(v) => {
                    self.moved();
                    return Ok(Some(v));
                }
                Err(RecvTimeoutError::Timeout) => self.check(program)?,
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
            }
        }
    }

    /// Waits for a child that has nothing more to read or write.
    pub fn finish(&self, child: &mut Running) -> Result<()> {
        while child.ended()?.is_none() {
            self.check(&child.program)?;
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}

/// `line` gets each line of stdout and says whether it shows progress.
fn run(
    command: Command,
    cancel: Option<&AtomicBool>,
    stall: Duration,
    mut line: impl FnMut(&str) -> bool,
) -> Result<()> {
    let mut watch = Watch {
        stall,
        ..Watch::new(cancel)
    };
    watch.check("")?;
    let mut child = start(command, Stdio::null(), Stdio::piped())?;
    let stdout = child.stdout()?;
    let (send, lines) = mpsc::channel();
    thread::spawn(move || {
        for l in BufReader::new(stdout).lines() {
            if l.map_or(true, |l| send.send(l).is_err()) {
                break;
            }
        }
    });
    loop {
        match lines.recv_timeout(POLL) {
            Ok(l) => {
                if line(&l) {
                    watch.moved();
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return watch.finish(&mut child),
        }
        watch.check(&child.program)?;
    }
}

/// Windows ends the child when this process ends, even if that is a crash.
fn end_with_us(child: &Child) {
    // Never closed: closing it is what ends the children.
    static JOB: OnceLock<usize> = OnceLock::new();
    let job = *JOB.get_or_init(|| {
        // SAFETY: `limits` is a plain struct for which zero is valid, and it outlives the call.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = size_of_val(&limits) as u32;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size,
            );
            job as usize
        }
    });
    // SAFETY: both handles are open.
    if unsafe { AssignProcessToJobObject(job as _, child.as_raw_handle() as _) } == 0 {
        tracing::warn!("a child process is not tied to this one");
    }
}

/// Kills and reaps the child however it is left.
struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// What x264 adds to the name of its log. It leaves the .temp ones when it is killed.
pub const PASS_LOGS: [&str; 4] = [
    "-0.log",
    "-0.log.temp",
    "-0.log.mbtree",
    "-0.log.mbtree.temp",
];

/// A `Temp` file of a process that ended without removing it, or x264's logs beside one. Only one Skulltape runs
/// at a time.
pub fn is_leftover(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let log = PASS_LOGS.iter().find_map(|end| name.strip_suffix(end));
    let file = Path::new(log.unwrap_or(&name));
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let Some((pid, n)) = stem
        .rsplit_once(".tmp")
        .and_then(|(_, t)| t.split_once('-'))
    else {
        return false;
    };
    pid.parse::<u32>()
        .is_ok_and(|pid| pid != std::process::id())
        && n.parse::<u32>().is_ok()
}

/// A file under a temporary name, removed unless `keep` renames it.
pub struct Temp {
    pub path: PathBuf,
}

impl Temp {
    /// Next to `to`, with the same extension so that FFmpeg picks the same format.
    pub fn beside(to: &Path) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let stem = to.file_stem().unwrap_or_default().to_string_lossy();
        let ext = to.extension().unwrap_or_default().to_string_lossy();
        Self {
            path: to.with_file_name(format!("{stem}.tmp{}-{n}.{ext}", std::process::id())),
        }
    }

    pub fn keep(self, to: &Path) -> Result<()> {
        fs::rename(&self.path, to).with_context(|| format!("could not write {}", to.display()))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftovers_are_only_files_we_name() {
        let ours = Temp::beside(Path::new("a/Mirage R14 3K.mp4"));
        assert!(!is_leftover(&ours.path), "still in use");
        assert!(is_leftover(Path::new(
            "a/Mirage R14 3K.tmp4000000000-2.mp4"
        )));
        // As x264 names its logs, seen after it was killed.
        for end in [".log", ".log.temp", ".log.mbtree", ".log.mbtree.temp"] {
            let log = format!("a/Clip (10 MB).tmp4000000000-0.tmp4000000000-1.log-0{end}");
            assert!(is_leftover(Path::new(&log)), "{log}");
            let used = format!("a/Clip.tmp{}-1.log-0{end}", std::process::id());
            assert!(!is_leftover(Path::new(&used)), "{used}");
        }
        for other in [
            "a/my notes-0.log",
            "a/x.tmp1-2.log-0 of mine.mp4",
            "a/Mirage R14 3K.mp4",
            "a/my.tmp-1.mp4",
            "a/x.tmp12.mp4",
            "a/x.tmp1-b.mp4",
        ] {
            assert!(!is_leftover(Path::new(other)), "{other}");
        }
    }

    fn sleeper() -> Command {
        let mut c = Command::new("ping");
        c.args(["-n", "30", "127.0.0.1"]);
        c
    }

    #[test]
    fn a_hung_child_is_killed() {
        let start = Instant::now();
        let err = run(sleeper(), None, Duration::from_millis(300), |_| false).unwrap_err();
        assert!(err.to_string().contains("stopped responding"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn cancel_is_quick() {
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        thread::scope(|s| {
            s.spawn(|| {
                thread::sleep(Duration::from_millis(300));
                cancel.store(true, Ordering::Relaxed);
            });
            let err = run(sleeper(), Some(&cancel), STALL, |_| false).unwrap_err();
            assert_eq!(err.to_string(), "cancelled");
        });
        assert!(
            start.elapsed() < Duration::from_millis(600),
            "{:?}",
            start.elapsed()
        );
    }
}
