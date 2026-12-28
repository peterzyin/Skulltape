//! Speaks the recorder's protocol without OBS. Its "videos" are JSON: when they start and end.
//! The window string is a folder. A test puts files there to make things go wrong:
//! `crash`, `hang`, `fail` or `no-gpu` (deleted once seen), and `health.json` with the health to report.
//! Instead of reading keys it holds "forward" while the player plays, and presses "fire" at every shot.
use skulltape_types::{
    keys::{KeyAction, KeyEvent},
    now_ms,
    recorder::{Command, Event, Health, KeyLine, Keys, SourceState, KEYS_FILE},
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{channel, RecvTimeoutError},
    time::Duration,
};

fn say(event: Event) {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, &event).unwrap();
    out.write_all(b"\n").unwrap();
}

struct Video {
    file: PathBuf,
    started_at: u64,
}

impl Video {
    fn new(dir: &Path, n: u32) -> Self {
        let video = Self {
            file: dir.join(format!("round_{n}.mp4")),
            started_at: now_ms(),
        };
        video.write();
        video
    }
    fn write(&self) {
        let text =
            serde_json::json!({"started_at": self.started_at, "ended_at": now_ms()}).to_string();
        fs::write(&self.file, text).unwrap();
    }
}

struct KeyFile(Option<fs::File>);

impl KeyFile {
    fn new(dir: &Path, keys: Option<Keys>) -> Self {
        let mut file = Self(
            keys.as_ref()
                .map(|_| fs::File::create(dir.join(KEYS_FILE)).unwrap()),
        );
        file.names(keys.unwrap_or_default());
        file
    }
    fn write(&mut self, line: KeyLine) {
        if let Some(file) = &mut self.0 {
            let line = serde_json::to_string(&line).unwrap() + "\n";
            file.write_all(line.as_bytes()).unwrap();
        }
    }
    fn names(&mut self, keys: Keys) {
        self.write(KeyLine::Labels {
            labels: keys.labels,
        });
    }
    fn event(&mut self, at: u64, action: KeyAction, down: bool) {
        self.write(KeyLine::Event(KeyEvent { at, action, down }));
    }
}

fn main() {
    let (tx, commands) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            tx.send(serde_json::from_str::<Command>(&line).unwrap())
                .unwrap();
        }
    });
    let Ok(Command::Start(config)) = commands.recv() else {
        panic!("the first command must be start")
    };
    let orders = PathBuf::from(&config.window);
    let ordered = |what: &str| fs::remove_file(orders.join(what)).is_ok();
    fs::write(
        orders.join("config.json"),
        serde_json::to_vec(&config).unwrap(),
    )
    .unwrap();
    fs::create_dir_all(&config.out_dir).unwrap();

    fs::write(config.out_dir.join("obs.log"), "").unwrap();
    let no_gpu = config.encoder == "x264" || ordered("no-gpu");
    let encoder = if no_gpu { "obs_x264" } else { "fake" }.to_string();

    let mut keys = KeyFile::new(&config.out_dir, config.keys);
    let mut n = 1;
    let mut video = Video::new(&config.out_dir, n);
    say(Event::Started {
        file: video.file.clone(),
        started_at: video.started_at,
        encoder,
    });
    loop {
        match commands.recv_timeout(Duration::from_millis(10)) {
            Ok(Command::Split) => {
                video.write();
                n += 1;
                let next = Video::new(&config.out_dir, n);
                say(Event::FileClosed {
                    file: video.file,
                    next: next.file.clone(),
                    next_started_at: next.started_at,
                });
                video = next;
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => {
                video.write();
                say(Event::Stopped { file: video.file });
                return;
            }
            Ok(Command::Start(_)) => panic!("started twice"),
            Ok(Command::Keys(new)) => keys.names(new),
            Ok(Command::Playing { at, playing }) => keys.event(at, KeyAction::Forward, playing),
            Ok(Command::Shot { at }) => {
                keys.event(at, KeyAction::Fire, true);
                keys.event(at, KeyAction::Fire, false);
            }
            Err(RecvTimeoutError::Timeout) => video.write(),
        }
        if ordered("crash") {
            std::process::exit(3);
        }
        if ordered("hang") {
            std::thread::sleep(Duration::from_secs(60));
        }
        if ordered("fail") {
            say(Event::Failed {
                message: "The encoder broke.".into(),
            });
            std::process::exit(1);
        }
        let ok = SourceState::Ok;
        let fine = Health {
            picture: ok,
            window: (1920, 1080),
            game: ok,
            voice: SourceState::Missing,
            mic: if config.mic_device.is_some() {
                ok
            } else {
                SourceState::Off
            },
            keys: SourceState::Off,
            peaks: [0.5, 0.0, 0.5],
            frames: 0,
            late_frames: 0,
            skipped_frames: 0,
        };
        let set = fs::read(orders.join("health.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        say(Event::Health(set.unwrap_or(fine)));
    }
}
