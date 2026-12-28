//! `skulltape-rec.exe`: records one session. The protocol is in `skulltape_types::recorder`.
//! `skulltape-rec.exe --probe` only prints which video encoders this PC has.
mod appaudio;
mod health;
mod obs;

use anyhow::{bail, Result};
use skulltape_recorder::{
    check_config, input, log,
    session::{Input, Session, Step},
};
use skulltape_types::recorder::{Command, Config, Event};
use std::{
    io::{BufRead, Write},
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{channel, Receiver, Sender},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::Threading::{GetCurrentProcess, TerminateProcess},
};

const TICK: Duration = Duration::from_millis(250);
/// Closing a long file on a busy hard disk may hold everything up for seconds.
const STALLED_AFTER: Duration = Duration::from_secs(20);

fn main() {
    let events = Events::new();
    let on_panic = events.clone();
    std::panic::set_hook(Box::new(move |info| {
        log!("{info}");
        if std::thread::current().name() == Some(input::THREAD) {
            return; // there are no more keys, but no clip is worth less
        }
        on_panic.exit(failed("The recorder hit an internal error."), 1);
    }));
    if std::env::args().nth(1).as_deref() == Some("--probe") {
        watch_for_hang(events);
        terminate(match obs::probe() {
            Ok(encoders) => {
                println!("{}", serde_json::json!({ "encoders": encoders }));
                0
            }
            Err(e) => {
                log!("{e:#}");
                1
            }
        });
    }
    match run(&events) {
        Ok(stopped) => events.exit(stopped, 0),
        Err(e) => {
            log!("{e:#}");
            events.exit(failed(&e.to_string()), 1)
        }
    }
}

fn failed(message: &str) -> Event {
    Event::Failed {
        message: message.into(),
    }
}

fn run(events: &Events) -> Result<Event> {
    let config = match read_command() {
        Some(Command::Start(config)) => *config,
        _ => bail!("The recorder was started without its settings."),
    };
    check_config(&config)?;
    watch_for_hang(events.clone());

    let (inputs, received) = channel();
    let commands = inputs.clone();
    let keys = input::Reader::start(&config, health::game_in_front(&config));
    let orders = keys.as_ref().map(input::Reader::orders);
    std::thread::spawn(move || read_commands(&commands, orders.as_ref()));
    let recorder = obs::Recorder::start(&config, inputs)?;
    let ended = record(events, &config, &recorder, &received);
    if let Some(keys) = keys {
        keys.finish();
    }
    ended
}

/// Until the recording is over.
fn record(
    events: &Events,
    config: &Config,
    recorder: &obs::Recorder,
    received: &Receiver<Input>,
) -> Result<Event> {
    let mut session = Session::new(recorder.first_file.clone(), recorder.encoder.clone());
    let mut monitor = None;
    let mut stalled = Stalled::default();
    let mut checked = Instant::now();
    loop {
        BEATS.fetch_add(1, Relaxed);
        if let Ok(input) = received.recv_timeout(TICK) {
            stalled.reset();
            for step in session.handle(input) {
                match step {
                    Step::AskSplit => recorder.split()?,
                    Step::AskStop => recorder.stop()?,
                    Step::Tell(event) => {
                        if let Event::Started { .. } = event {
                            monitor = Some(health::Monitor::new(config));
                        }
                        events.send(event);
                    }
                    Step::Finish(event) => return Ok(event),
                    Step::Broken { code } => {
                        log!("the output stopped with code {code}");
                        bail!(why_it_stopped(code, &config.out_dir));
                    }
                }
            }
        }
        if checked.elapsed() < TICK {
            continue;
        }
        checked = Instant::now();
        if stalled.check(session.waiting()) {
            bail!("The recording got stuck.");
        }
        if let Some(monitor) = &mut monitor {
            if let Some(health) = monitor.check(recorder)? {
                events.send(Event::Health(health));
            }
        }
    }
}

/// None at the end of stdin. A line that makes no sense is logged and skipped.
fn read_command() -> Option<Command> {
    let mut line = vec![];
    loop {
        line.clear();
        match std::io::stdin().lock().read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return None,
            Ok(_) => {}
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        match serde_json::from_slice(&line) {
            Ok(command) => return Some(command),
            Err(e) => log!("unreadable command: {e}"),
        }
    }
}

fn read_commands(inputs: &Sender<Input>, keys: Option<&Sender<Command>>) {
    loop {
        let input = match read_command() {
            Some(c @ (Command::Keys(_) | Command::Playing { .. } | Command::Shot { .. })) => {
                if let Some(keys) = keys {
                    let _ = keys.send(c);
                }
                continue;
            }
            Some(Command::Split) => Input::Split,
            Some(Command::Stop) | None => Input::Stop,
            Some(Command::Start(_)) => {
                log!("ignored a second start");
                continue;
            }
        };
        let last = matches!(input, Input::Stop);
        if inputs.send(input).is_err() || last {
            return;
        }
    }
}

/// Writes events on a thread of its own, so that a slow reader never holds up the recording.
#[derive(Clone)]
struct Events(Sender<(Event, Option<u32>)>);

impl Events {
    fn new() -> Self {
        let (events, received) = channel::<(Event, Option<u32>)>();
        std::thread::spawn(move || {
            for (event, exit_code) in received {
                let mut line = serde_json::to_string(&event).expect("events are plain data");
                line.push('\n');
                let mut out = std::io::stdout();
                // Once the app is gone nobody reads this, but the file still has to be finished.
                let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
                if let Some(code) = exit_code {
                    terminate(code);
                }
            }
        });
        Self(events)
    }

    fn send(&self, event: Event) {
        let _ = self.0.send((event, None));
    }

    /// Sends the last event and ends the process.
    fn exit(&self, event: Event, code: u32) -> ! {
        let _ = self.0.send((event, Some(code)));
        // The writer ends the process first, unless the app has stopped reading.
        std::thread::sleep(Duration::from_secs(10));
        terminate(code)
    }
}

/// The last file is closed by now, so taking OBS apart could only add a crash or a hang.
fn terminate(code: u32) -> ! {
    // SAFETY: a call without pointers.
    unsafe { TerminateProcess(GetCurrentProcess(), code) };
    std::process::abort()
}

static BEATS: AtomicU64 = AtomicU64::new(0);

/// Every call into OBS can hang in a graphics driver, and then `run` cannot report it.
/// Counts its own steps instead of time, so that a PC waking from sleep does not trip it.
fn watch_for_hang(events: Events) {
    std::thread::spawn(move || {
        let (mut seen, mut same) = (0, 0);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let beats = BEATS.load(Relaxed);
            same = if beats == seen { same + 1 } else { 0 };
            seen = beats;
            if same == 60 {
                events.exit(failed("OBS stopped responding."), 1);
            }
        }
    });
}

/// Notices when OBS owes an answer for too long, or no longer delivers any video.
#[derive(Default)]
struct Stalled {
    packets: u64,
    ticks: u32,
}

impl Stalled {
    fn reset(&mut self) {
        self.ticks = 0;
    }

    /// Call once per tick. Counts ticks for the same reason as `watch_for_hang`.
    fn check(&mut self, waiting: bool) -> bool {
        let packets = obs::PACKETS.load(Relaxed);
        let fine = !waiting && packets != self.packets;
        self.packets = packets;
        self.ticks = if fine { 0 } else { self.ticks + 1 };
        TICK * self.ticks > STALLED_AFTER
    }
}

fn why_it_stopped(code: i32, folder: &Path) -> String {
    const ENCODE_ERROR: i32 = -8;
    const NEARLY_FULL: u64 = 50 << 20;
    if code == ENCODE_ERROR {
        "The video encoder stopped working.".into()
    } else if free_bytes(folder).is_some_and(|free| free < NEARLY_FULL) {
        format!(
            "The recording stopped because the disk of {} is full.",
            folder.display()
        )
    } else {
        format!(
            "The recording stopped because {} could not be written to.",
            folder.display()
        )
    }
}

fn free_bytes(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    let none = std::ptr::null_mut();
    // SAFETY: `path` ends in a zero and `free` outlives the call.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, none, none) } != 0;
    ok.then_some(free)
}
