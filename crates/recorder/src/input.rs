//! Reads the keyboard and the mouse with Raw Input, on a thread of its own.
//!
//! It only listens: no hook, nothing sent, and other programs get their input as before. While the game is not
//! in front we are not registered with Windows, so nothing the player does elsewhere even reaches us. If
//! anything here fails there are no keys, and the recording goes on.
use crate::{
    keys::{buttons, keyboard, Filter},
    log, now_ms,
};
use anyhow::{ensure, Result};
use skulltape_types::{
    keys::KeyEvent,
    recorder::{Command, Config, Key, KeyLine, Keys, KEYS_FILE},
};
use std::{
    fs::{self, File},
    io::{Error, Write},
    path::Path,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{channel, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, WAIT_FAILED},
    UI::{
        Input::{
            GetRawInputBuffer, RegisterRawInputDevices, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
            RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
        },
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, GetQueueStatus,
            MsgWaitForMultipleObjects, PeekMessageW, HWND_MESSAGE, MSG, PM_REMOVE, QS_ALLINPUT,
            RI_MOUSE_WHEEL, WM_INPUT,
        },
    },
};

/// A panic on a thread with this name does not end the recording.
pub const THREAD: &str = "keys";

/// How often to look which window is in front, take orders and write.
const TICK: Duration = Duration::from_millis(100);
/// A mouse can report 8000 times a second. This collects its reports, and is less than half a frame.
const BATCH: Duration = Duration::from_millis(4);
/// So many shots without any input at all are no accident.
const SHOTS: u32 = 3;
/// Long enough for shots from before we listened.
const LISTENED: Duration = Duration::from_secs(2);

/// The player shoots, yet we get no input. Windows keeps it from us when CS2 runs as administrator.
pub static UNSEEN: AtomicBool = AtomicBool::new(false);

pub struct Reader {
    orders: Sender<Command>,
    /// Closed when the thread is over.
    done: Receiver<()>,
}

impl Reader {
    /// `None` when no keys are wanted. `game_in_front` is asked a few times a second and at every key.
    pub fn start(
        config: &Config,
        game_in_front: impl FnMut() -> bool + Send + 'static,
    ) -> Option<Self> {
        let keys = config.keys.clone()?;
        let dir = config.out_dir.clone();
        let (orders, received) = channel();
        let (running, done) = channel::<()>();
        let run = move || {
            let _running = running;
            if let Err(e) = run(&dir, keys, game_in_front, &received) {
                log!("no more keys: {e:#}");
            }
        };
        match thread::Builder::new().name(THREAD.into()).spawn(run) {
            Ok(_) => Some(Self { orders, done }),
            Err(e) => {
                log!("no keys: {e}");
                None
            }
        }
    }

    pub fn orders(&self) -> Sender<Command> {
        self.orders.clone()
    }

    /// Writes what is left. Does not wait long, whatever is wrong.
    pub fn finish(self) {
        let _ = self.orders.send(Command::Stop);
        let _ = self.done.recv_timeout(Duration::from_secs(1));
    }
}

fn run(
    dir: &Path,
    keys: Keys,
    mut game_in_front: impl FnMut() -> bool,
    orders: &Receiver<Command>,
) -> Result<()> {
    // OBS starts later and would make it too.
    fs::create_dir_all(dir)?;
    let mut out = File::options()
        .create(true)
        .append(true)
        .open(dir.join(KEYS_FILE))?;
    let mut listener = Listener::new()?;
    let mut lines = String::new();
    add(&mut lines, &labels(&keys));
    let mut filter = Filter::new(keys);
    // Raw Input wants its records aligned to 8 bytes.
    let mut buffer = vec![0u64; 8 << 10];
    let mut heard = false;
    let mut shots = 0;
    let mut ticked: Option<Instant> = None;
    loop {
        // SAFETY: waits for this thread's own messages, with no handles.
        let woken = unsafe {
            MsgWaitForMultipleObjects(0, null_mut(), 0, TICK.as_millis() as u32, QS_ALLINPUT)
        };
        if woken == WAIT_FAILED {
            thread::sleep(TICK); // never a loop at full speed beside the game
        }
        if listener.since.is_some() {
            thread::sleep(BATCH);
        }
        // Forget what has arrived so far, so that the next wait ends with what comes after it.
        // SAFETY: a call without pointers.
        unsafe { GetQueueStatus(QS_ALLINPUT) };

        let at = now_ms();
        let mut front = None;
        let count = read(&mut buffer, |input| {
            // Asked now, not remembered: the player may have changed windows a moment ago.
            if *front.get_or_insert_with(&mut game_in_front) {
                match input {
                    Input::Key(key, pressed) => filter.key(at, key, pressed),
                    Input::Wheel(delta) => filter.wheel(at, delta),
                }
            }
        });
        if count > 0 && !heard {
            heard = true;
            UNSEEN.store(false, Relaxed);
        }
        other_messages();
        if front != Some(false) && ticked.is_some_and(|t| t.elapsed() < TICK) {
            continue;
        }
        ticked = Some(Instant::now());

        loop {
            match orders.try_recv() {
                Ok(Command::Keys(keys)) => {
                    add(&mut lines, &labels(&keys));
                    filter.set_keys(at, keys);
                }
                Ok(Command::Playing { at, playing }) => filter.playing(at, playing),
                Ok(Command::Shot { at }) => {
                    filter.shot(at);
                    let listening = listener.since.is_some_and(|s| s.elapsed() > LISTENED);
                    if listening && !heard {
                        shots += 1;
                        if shots == SHOTS {
                            log!("the player shoots, but Windows sends us no input");
                            UNSEEN.store(true, Relaxed);
                        }
                    }
                }
                Ok(Command::Stop) | Err(TryRecvError::Disconnected) => {
                    listener.listen(false);
                    filter.finish(at).for_each(|e| add_event(&mut lines, e));
                    out.write_all(lines.as_bytes())?;
                    return Ok(());
                }
                Ok(Command::Start(_) | Command::Split) => {}
                Err(TryRecvError::Empty) => break,
            }
        }
        // A key that was left out may have been a release, so then everything starts again.
        let front = front != Some(false) && game_in_front();
        if front != listener.since.is_some() {
            listener.listen(front);
            filter.front(at, listener.since.is_some());
        }
        while let Some(e) = filter.next(at) {
            add_event(&mut lines, e);
        }
        if !lines.is_empty() {
            // Whole lines at once: what is there after a crash can be read.
            out.write_all(lines.as_bytes())?;
            lines.clear();
        }
    }
}

fn labels(keys: &Keys) -> KeyLine {
    KeyLine::Labels {
        labels: keys.labels.clone(),
    }
}

fn add_event(lines: &mut String, event: KeyEvent) {
    add(lines, &KeyLine::Event(event));
}

fn add(lines: &mut String, line: &KeyLine) {
    if let Ok(json) = serde_json::to_string(line) {
        lines.push_str(&json);
        lines.push('\n');
    }
}

/// Our registration with Windows. It ends with this.
struct Listener {
    window: HWND,
    /// Registered since.
    since: Option<Instant>,
    refused: bool,
}

impl Listener {
    fn new() -> Result<Self> {
        let class: Vec<u16> = "Message\0".encode_utf16().collect();
        // A window that only gets messages: it is never shown.
        // SAFETY: the class name ends in zero and outlives the call.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                null_mut(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        ensure!(!window.is_null(), Error::last_os_error());
        Ok(Self {
            window,
            since: None,
            refused: false,
        })
    }

    /// If Windows refuses, the next tick tries again.
    fn listen(&mut self, on: bool) {
        let (flags, target) = if on {
            (RIDEV_INPUTSINK, self.window)
        } else {
            (RIDEV_REMOVE, null_mut())
        };
        let (keyboard, mouse) = (6, 2);
        let devices = [keyboard, mouse].map(|usage| RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: usage,
            dwFlags: flags,
            hwndTarget: target,
        });
        let size = size_of::<RAWINPUTDEVICE>() as u32;
        // SAFETY: the pointer, the count and the size describe `devices`.
        let ok = unsafe { RegisterRawInputDevices(devices.as_ptr(), 2, size) } != 0;
        self.since = (on && ok).then(Instant::now);
        if !ok && !std::mem::replace(&mut self.refused, true) {
            log!("Windows refuses Raw Input: {}", Error::last_os_error());
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if self.since.is_some() {
            self.listen(false);
        }
        // SAFETY: our own window, on the thread that made it.
        unsafe { DestroyWindow(self.window) };
    }
}

#[derive(Debug, PartialEq)]
enum Input {
    Key(Key, bool),
    Wheel(i16),
}

/// Takes everything that has arrived and returns how much it was.
fn read(buffer: &mut [u64], mut each: impl FnMut(Input)) -> u32 {
    let mut total = 0;
    loop {
        let mut size = size_of_val(buffer) as u32;
        let start = buffer.as_mut_ptr().cast::<RAWINPUT>();
        // SAFETY: `size` is the size of the buffer.
        let count =
            unsafe { GetRawInputBuffer(start, &mut size, size_of::<RAWINPUTHEADER>() as u32) };
        // u32::MAX is an error; whatever it was, the next round starts afresh.
        if count == 0 || count == u32::MAX {
            return total;
        }
        total += count;
        // SAFETY: Windows wrote this many records.
        unsafe { walk(start, count, &mut each) };
    }
}

/// Movements of the mouse, nearly all there is, go no further than this.
///
/// # Safety
/// There are `count` records, each `dwSize` long and padded to 8 bytes.
unsafe fn walk(mut record: *const RAWINPUT, count: u32, each: &mut impl FnMut(Input)) {
    for _ in 0..count {
        // Only the part that belongs to the record's type is read, because the last one may end the buffer.
        let header = (*record).header;
        match header.dwType {
            RIM_TYPEMOUSE => {
                let mouse = (*record).data.mouse.Anonymous.Anonymous;
                if mouse.usButtonFlags != 0 {
                    for (key, pressed) in buttons(mouse.usButtonFlags) {
                        each(Input::Key(key, pressed));
                    }
                    if u32::from(mouse.usButtonFlags) & RI_MOUSE_WHEEL != 0 {
                        each(Input::Wheel(mouse.usButtonData as i16));
                    }
                }
            }
            RIM_TYPEKEYBOARD => {
                let k = (*record).data.keyboard;
                if let Some((key, pressed)) = keyboard(k.MakeCode, k.Flags) {
                    each(Input::Key(key, pressed));
                }
            }
            _ => {}
        }
        let next = (header.dwSize as usize).next_multiple_of(size_of::<u64>());
        record = record.byte_add(next);
    }
}

/// Every window has to answer its messages. Raw Input stays, because `read` takes it in batches.
fn other_messages() {
    let mut message = MSG::default();
    for (first, last) in [(0, WM_INPUT - 1), (WM_INPUT + 1, u32::MAX)] {
        // SAFETY: `message` outlives the calls.
        unsafe {
            while PeekMessageW(&mut message, null_mut(), first, last, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skulltape_types::keys::{KeyAction, KeyLabel};
    use windows_sys::Win32::UI::Input::{RAWKEYBOARD, RAWMOUSE};

    /// Records as Windows packs them: a mouse takes 48 bytes, a keyboard 40.
    #[derive(Default)]
    struct Packed(Vec<u64>);

    impl Packed {
        fn add(&mut self, kind: u32, bytes: usize) -> *mut RAWINPUT {
            let start = self.0.len();
            // Windows gives the size without padding.
            self.0.resize(start + bytes.div_ceil(8), 0);
            let record = self.0[start..].as_mut_ptr().cast::<RAWINPUT>();
            // SAFETY: the header fits into what was just added.
            unsafe {
                (*record).header.dwType = kind;
                (*record).header.dwSize = bytes as u32;
            }
            record
        }
        fn mouse(&mut self, flags: u32, data: i16) {
            let size = size_of::<RAWINPUTHEADER>() + size_of::<RAWMOUSE>();
            let record = self.add(RIM_TYPEMOUSE, size);
            // SAFETY: so does the mouse part.
            unsafe {
                (*record).data.mouse.lLastX = -1;
                (*record).data.mouse.Anonymous.Anonymous.usButtonFlags = flags as u16;
                (*record).data.mouse.Anonymous.Anonymous.usButtonData = data as u16;
            }
        }
        fn key(&mut self, code: u16, flags: u16) {
            let size = size_of::<RAWINPUTHEADER>() + size_of::<RAWKEYBOARD>();
            let record = self.add(RIM_TYPEKEYBOARD, size);
            // SAFETY: and the keyboard part.
            unsafe {
                (*record).data.keyboard.MakeCode = code;
                (*record).data.keyboard.Flags = flags;
            }
        }
    }

    #[test]
    fn a_batch_of_made_up_records() {
        let mut batch = Packed::default();
        batch.mouse(0, 0);
        batch.key(0x11, 0);
        batch.mouse(0x1, 0);
        batch.mouse(RI_MOUSE_WHEEL, -120);
        batch.add(2, 33); // some other device, of an odd size
        batch.key(0x1D, 3);
        let mut seen = vec![];
        // SAFETY: six records were added.
        unsafe { walk(batch.0.as_ptr().cast(), 6, &mut |i| seen.push(i)) };
        assert_eq!(
            seen,
            [
                Input::Key(Key::Scan(0x11), true),
                Input::Key(Key::Mouse(1), true),
                Input::Wheel(-120),
                Input::Key(Key::Scan(0xE01D), false),
            ]
        );
    }

    /// The game is never in front here, so this does not listen to anything.
    #[test]
    fn takes_orders_and_ends_at_once() {
        let label = |label: &str| Keys {
            labels: vec![KeyLabel {
                action: KeyAction::Jump,
                label: label.into(),
            }],
            ..Keys::default()
        };
        let dir = std::env::temp_dir().join(format!("skulltape-input-{}", std::process::id()));
        let mut config = Config {
            out_dir: dir.clone(),
            window: String::new(),
            game_exe: String::new(),
            voice_exes: vec![],
            mic_device: None,
            width: 0,
            height: 0,
            fps: 0,
            bitrate_kbps: 0,
            max_bitrate_kbps: 0,
            encoder: String::new(),
            stretch: false,
            keys: None,
        };
        assert!(Reader::start(&config, || false).is_none());
        assert!(!dir.exists());

        config.keys = Some(label("Space"));
        let reader = Reader::start(&config, || false).unwrap();
        let orders = reader.orders();
        for order in [
            Command::Playing {
                at: 1,
                playing: true,
            },
            Command::Shot { at: 2 },
            Command::Keys(label("V")),
        ] {
            orders.send(order).unwrap();
        }
        let start = Instant::now();
        reader.finish();
        assert!(start.elapsed() < Duration::from_millis(900));
        let text = fs::read_to_string(dir.join(KEYS_FILE)).unwrap();
        let lines: Vec<KeyLine> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines, [labels(&label("Space")), labels(&label("V"))]);
        assert!(!UNSEEN.load(Relaxed));
        fs::remove_dir_all(dir).unwrap();
    }
}
