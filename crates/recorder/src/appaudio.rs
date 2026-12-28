//! Audio of one app by process, as an OBS source. Unlike OBS's own application capture it needs no
//! visible window, so it also works while the app sits in the tray. Waits for the app and reattaches.
use anyhow::{anyhow, Context, Result};
use libobs_wrapper::sys;
use skulltape_recorder::log;
use skulltape_types::recorder::SourceState;
use std::{
    collections::VecDeque,
    ffi::{c_char, c_void, CStr},
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError},
        Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};

pub const ID: &CStr = c"skulltape_app_audio";
/// Between program names in the `exes` setting. Windows allows it in no file name.
pub const SEPARATOR: &str = "|";
const CHECK_EVERY: Duration = Duration::from_millis(500);
const RATE: u64 = 48_000;
const BYTES_PER_FRAME: usize = 8; // stereo f32

/// State of the game's and the voice app's audio, indexed by the source's `slot` setting.
pub static STATES: Mutex<[SourceState; 2]> = Mutex::new([SourceState::Missing; 2]);

struct Source {
    /// Never sent on: dropping it tells the thread to stop, at once even while it sleeps.
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

unsafe extern "C" fn name(_: *mut c_void) -> *const c_char {
    c"App audio by process".as_ptr()
}

unsafe extern "C" fn create(
    settings: *mut sys::obs_data_t,
    source: *mut sys::obs_source_t,
) -> *mut c_void {
    let exes = CStr::from_ptr(sys::obs_data_get_string(settings, c"exes".as_ptr()));
    let exes = exes.to_string_lossy();
    let app = App {
        exes: exes.split(SEPARATOR).map(String::from).collect(),
        slot: sys::obs_data_get_int(settings, c"slot".as_ptr()) as usize,
        source: source as usize,
    };
    let (stop, stopped) = channel();
    let thread = std::thread::spawn(move || app.run(&stopped));
    Box::into_raw(Box::new(Source { stop, thread })).cast()
}

/// OBS frees the source right after this, so the thread must be gone when it returns.
unsafe extern "C" fn destroy(data: *mut c_void) {
    let Source { stop, thread } = *Box::from_raw(data.cast::<Source>());
    drop(stop);
    let _ = thread.join();
}

/// Must run on the OBS thread.
pub unsafe fn register() {
    let mut info: sys::obs_source_info = std::mem::zeroed();
    info.id = ID.as_ptr();
    info.type_ = sys::obs_source_type_OBS_SOURCE_TYPE_INPUT;
    info.output_flags = sys::OBS_SOURCE_AUDIO;
    info.get_name = Some(name);
    info.create = Some(create);
    info.destroy = Some(destroy);
    sys::obs_register_source_s(&info, std::mem::size_of_val(&info));
}

struct App {
    /// The first one that runs is recorded, until it quits.
    exes: Vec<String>,
    slot: usize,
    source: usize,
}

impl App {
    fn run(&self, stopped: &Receiver<()>) {
        let _ = wasapi::initialize_mta();
        let mut system = System::new().expect("the process list");
        let mut last_error = String::new();
        loop {
            if let Some((exe, pid)) = first_running(&mut system, &self.exes) {
                match self.capture(exe, pid, stopped, &mut system) {
                    Ok(()) => last_error.clear(),
                    Err(e) => {
                        self.set_state(SourceState::Failed);
                        let error = format!("{e:#}");
                        if error != last_error {
                            log!("{exe}: no audio: {error}");
                            last_error = error;
                        }
                    }
                }
            } else {
                self.set_state(SourceState::Missing);
            }
            if stopped.recv_timeout(CHECK_EVERY) == Err(RecvTimeoutError::Disconnected) {
                return;
            }
        }
    }

    fn set_state(&self, state: SourceState) {
        STATES.lock().unwrap()[self.slot] = state;
    }

    /// Returns when the process is gone or the source is being destroyed.
    fn capture(
        &self,
        exe: &str,
        pid: Pid,
        stopped: &Receiver<()>,
        system: &mut System,
    ) -> Result<()> {
        let e = |e: wasapi::WasapiError| anyhow!("{e}");
        let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: 0,
        };
        let mut client = AudioClient::new_application_loopback_client(pid.as_u32(), true)
            .map_err(e)
            .context("attach")?;
        client
            .initialize_client(&format, Direction::Capture, mode, None)
            .map_err(e)?;
        let event = client.set_get_eventhandle().map_err(e)?;
        let packets = client.get_audiocaptureclient().map_err(e)?;
        client.start_stream().map_err(e)?;
        self.set_state(SourceState::Ok);
        log!("{exe}: recording the audio of process {pid}");

        let mut buffer: VecDeque<u8> = VecDeque::new();
        let mut checked = Instant::now();
        while stopped.try_recv() != Err(TryRecvError::Disconnected) {
            let _ = event.wait_for_event(200); // a timeout is normal
            while packets.get_next_packet_size().map_err(e)?.unwrap_or(0) > 0 {
                let info = packets.read_from_device_to_deque(&mut buffer).map_err(e)?;
                self.output(buffer.make_contiguous(), info.timestamp * 100);
                buffer.clear();
            }
            if checked.elapsed() > CHECK_EVERY {
                checked = Instant::now();
                system.refresh_processes_specifics(
                    ProcessesToUpdate::Some(&[pid]),
                    true,
                    ProcessRefreshKind::nothing(),
                );
                if system.process(pid).is_none() {
                    self.set_state(SourceState::Missing);
                    log!("{exe}: process {pid} is gone");
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// `at` is the time of the first sample in ns on the QPC clock, or 0 if Windows gave none.
    fn output(&self, samples: &[u8], at: u64) {
        let frames = samples.len() / BYTES_PER_FRAME;
        let length = frames as u64 * 1_000_000_000 / RATE;
        // SAFETY: OBS copies the samples before it returns, and the source outlives this thread
        // because `destroy` joins it.
        unsafe {
            let mut audio: sys::obs_source_audio = std::mem::zeroed();
            audio.data[0] = samples.as_ptr();
            audio.frames = frames as u32;
            audio.speakers = sys::speaker_layout_SPEAKERS_STEREO;
            audio.format = sys::audio_format_AUDIO_FORMAT_FLOAT;
            audio.samples_per_sec = RATE as u32;
            audio.timestamp = if at > 0 {
                at
            } else {
                crate::obs::os_gettime_ns() - length
            };
            sys::obs_source_output_audio(self.source as *mut _, &audio);
        }
    }
}

fn first_running<'a>(system: &mut System, exes: &'a [String]) -> Option<(&'a str, Pid)> {
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    exes.iter()
        .find_map(|exe| Some((exe.as_str(), root_pid(system, exe)?)))
}

/// The app's top process. Its children, which may be the ones that play the sound, are captured along
/// with it.
fn root_pid(system: &System, exe: &str) -> Option<Pid> {
    let same_exe = |p: &&sysinfo::Process| p.name().eq_ignore_ascii_case(exe);
    let is_child = |p: &sysinfo::Process| {
        p.parent()
            .and_then(|parent| system.process(parent))
            .as_ref()
            .is_some_and(same_exe)
    };
    // Prefer, not require, a top process: Windows reuses process ids, so the id of a parent that
    // has quit can belong to one of the app's own children.
    let all = system.processes().values().filter(same_exe);
    all.min_by_key(|p| (is_child(p), p.start_time()))
        .map(|p| p.pid())
}
