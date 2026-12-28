//! OBS graph: the game window (Windows Graphics Capture, no hook) plus game, voice and mic audio
//! on their own tracks, written as Hybrid MP4 that can be split on request.
use crate::appaudio;
use anyhow::{ensure, Context, Result};
use libobs_wrapper::{
    context::ObsContext,
    data::{
        audio::{AudioEncoderSlot, AudioMixIndex, AudioMixMask, ObsAudioInfo},
        output::{ObsOutputRef, ObsOutputTrait},
        video::ObsVideoInfoBuilder,
        ObsDataSetters,
    },
    enums::{ObsBoundsType, ObsLogLevel, ObsSamplesPerSecond, ObsSpeakerLayout},
    logger::ObsLogger,
    scenes::{ObsTransformInfoBuilder, SceneItemTrait},
    sources::{ObsSourceAudioExt, ObsSourceRef},
    sys,
    utils::{ObsPath, StartupInfo},
};
use skulltape_recorder::{encoder, log, now_ms, session::Input};
use skulltape_types::recorder::Config;
use std::{
    ffi::{c_void, CStr},
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
        mpsc::Sender,
        Mutex,
    },
    time::Duration,
};
use windows_sys::{
    Wdk::Graphics::Direct3D::{
        D3DKMTSetProcessSchedulingPriorityClass, D3DKMT_SCHEDULINGPRIORITYCLASS_ABOVE_NORMAL,
        D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH,
    },
    Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS},
};

const OUTPUT: &CStr = c"rounds";
const WINDOW: &CStr = c"window";
/// Audio sources in the order of `Health::peaks`. Track 1 is the full mix, so source n is on track n + 2.
const AUDIO: [&CStr; 3] = [c"game", c"voice", c"mic"];
const TRACKS: [&str; 4] = ["Full mix", "CS2", "Voice", "Mic"];
/// A packet below this is a frame in which nothing changed: 82 bytes with NVENC, while real
/// CS2 frames at 30 Mbps stay above 3,000.
const UNCHANGED_FRAME_BYTES: usize = 1000;
const CHANGED_FRAME_WEIGHT: u32 = 20;

/// `STILL` at 3 s without change. Real CS2 stayed below half of that in a 12-minute match.
pub fn still_limit(fps: u32) -> u32 {
    3 * fps
}

extern "C" {
    // Exported by obs.dll but missing from the generated bindings.
    pub fn os_gettime_ns() -> u64;
}

/// Video packets so far.
pub static PACKETS: AtomicU64 = AtomicU64::new(0);
/// Rises by 1 with each unchanged frame, up to `still_limit`, and falls with each changed one. An
/// encoder still sends a large frame now and then while the picture stands still, so counting
/// unchanged frames in a row is not enough. Keyframes are always large and do not count.
pub static STILL: AtomicU32 = AtomicU32::new(0);
/// Loudest sample since the last look, as the bits of an f32. For positive numbers, bits sort like values.
pub static PEAKS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
/// Audio packets from the mic. They keep coming when it is silent, and stop when it is gone.
pub static MIC_PACKETS: AtomicU64 = AtomicU64::new(0);

/// What the callbacks know. OBS calls them one at a time for an output, but on changing threads.
struct Tap {
    answers: Sender<Input>,
    keyframe_at: u64,
    /// OBS signals a new file in the middle of handling a packet: the file is still empty, and a
    /// split asked for now would be forgotten. So the answer waits until the packet after that.
    held: Option<Input>,
    stop_code: i32,
    still_limit: u32,
}

static TAP: Mutex<Option<Tap>> = Mutex::new(None);

impl Tap {
    fn release(&mut self) {
        if let Some(answer) = self.held.take() {
            let _ = self.answers.send(answer);
        }
    }
}

unsafe extern "C" fn on_packet(
    _: *mut sys::obs_output_t,
    packet: *mut sys::encoder_packet,
    time: *mut sys::encoder_packet_time,
    _: *mut c_void,
) {
    let mut tap = TAP.lock().unwrap();
    let Some(tap) = tap.as_mut() else { return };
    tap.release();
    let packet = &*packet;
    if packet.type_ != sys::obs_encoder_type_OBS_ENCODER_VIDEO {
        return;
    }
    PACKETS.fetch_add(1, Relaxed);
    if packet.keyframe {
        // When the frame was drawn, not when it left the encoder.
        let drawn_ns = if time.is_null() {
            packet.sys_dts_usec as u64 * 1000
        } else {
            (*time).cts
        };
        let first = tap.keyframe_at == 0;
        tap.keyframe_at = now_ms() - os_gettime_ns().saturating_sub(drawn_ns) / 1_000_000;
        if first {
            tap.held = Some(Input::FirstKeyframe {
                at: tap.keyframe_at,
            });
        }
    } else {
        let still = STILL.load(Relaxed);
        let unchanged = packet.size < UNCHANGED_FRAME_BYTES;
        let next = if unchanged {
            still + 1
        } else {
            still.saturating_sub(CHANGED_FRAME_WEIGHT)
        };
        STILL.store(next.min(tap.still_limit), Relaxed);
    }
}

/// The old file is closed at this point, and `keyframe_at` is the frame that starts the new one.
unsafe extern "C" fn on_file_changed(_: *mut c_void, data: *mut sys::calldata_t) {
    let mut next = std::ptr::null();
    if sys::calldata_get_string(data, c"next_file".as_ptr(), &mut next) && !next.is_null() {
        let next = PathBuf::from(CStr::from_ptr(next).to_string_lossy().into_owned());
        if let Some(tap) = TAP.lock().unwrap().as_mut() {
            tap.held = Some(Input::FileChanged {
                next,
                at: tap.keyframe_at,
            });
        }
    }
}

unsafe extern "C" fn on_stop(_: *mut c_void, data: *mut sys::calldata_t) {
    let mut code = 0i64;
    sys::calldata_get_data(
        data,
        c"code".as_ptr(),
        (&raw mut code).cast(),
        size_of::<i64>(),
    );
    if let Some(tap) = TAP.lock().unwrap().as_mut() {
        tap.stop_code = code as i32;
    }
}

/// Comes after `on_stop`. Only now is the last file closed.
unsafe extern "C" fn on_deactivate(_: *mut c_void, _: *mut sys::calldata_t) {
    if let Some(tap) = TAP.lock().unwrap().as_mut() {
        tap.release();
        let _ = tap.answers.send(Input::Ended {
            code: tap.stop_code,
        });
    }
}

unsafe extern "C" fn on_audio(
    index: *mut c_void,
    _: *mut sys::obs_source_t,
    audio: *const sys::audio_data,
    _: bool,
) {
    let (index, audio) = (index as usize, &*audio);
    let mut peak = 0f32;
    for channel in audio.data.iter().take_while(|c| !c.is_null()) {
        let samples = std::slice::from_raw_parts(channel.cast::<f32>(), audio.frames as usize);
        peak = samples.iter().fold(peak, |p, s| p.max(s.abs()));
    }
    PEAKS[index].fetch_max(peak.to_bits(), Relaxed);
    if index == 2 {
        MIC_PACKETS.fetch_add(1, Relaxed);
    }
}

/// Writes to obs.log, or nowhere for `probe`.
#[derive(Debug)]
struct Log(Option<File>);

impl ObsLogger for Log {
    fn log(&mut self, level: ObsLogLevel, text: String) {
        if let Some(file) = &mut self.0 {
            let _ = writeln!(file, "{} {level:?} {text}", now_ms());
        }
    }
}

fn obs_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Totals since the output started.
#[derive(Clone, Copy, Default)]
pub struct Frames {
    pub encoded: u32,
    pub late: u32,
    pub skipped: u32,
}

pub struct Recorder {
    context: ObsContext,
    output: ObsOutputRef,
    before: Frames,
    pub first_file: PathBuf,
    /// OBS id of the encoder in use.
    pub encoder: String,
    _sources: Vec<ObsSourceRef>,
}

impl Recorder {
    /// Error messages from here are shown to the user, so each step has a plain sentence.
    pub fn start(config: &Config, answers: Sender<Input>) -> Result<Self> {
        let folder = &config.out_dir;
        let cannot_write = || format!("Cannot write to the folder {}.", folder.display());
        std::fs::create_dir_all(folder).with_context(cannot_write)?;
        let log = Log(Some(
            File::create(folder.join("obs.log")).with_context(cannot_write)?,
        ));
        let mut context = start_obs(config.width, config.height, config.fps, log)
            .context("OBS could not start.")?;
        let sources =
            add_sources(&mut context, config).context("OBS could not set up the capture.")?;

        let have = context.encoder_types()?;
        let encoder = encoder::pick(&config.encoder, |id| have.iter().any(|e| e.id() == id))?;
        let first_file = folder.join(format!("round_first_{}.mp4", now_ms()));
        let output = build_output(&context, config, &encoder, &first_file)
            .context("OBS could not set up the recording.")?;
        let still_limit = still_limit(config.fps);
        *TAP.lock().unwrap() = Some(Tap {
            answers,
            keyframe_at: 0,
            held: None,
            stop_code: 0,
            still_limit,
        });
        context
            .runtime()
            .run_with_obs_result(|| unsafe { connect() })?;
        raise_gpu_priority();
        if encoder != "obs_x264" {
            raise_cpu_priority();
        }

        let mut recorder = Self {
            context,
            output,
            before: Frames::default(),
            first_file,
            encoder,
            _sources: sources,
        };
        // Give capture a moment to deliver its first frame, so that the file does not start black.
        for _ in 0..75 {
            if recorder.window_size()?.0 > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        recorder.before = recorder.frames()?;
        recorder
            .output
            .start()
            .context("The video encoder could not start.")?;
        Ok(recorder)
    }

    /// Continue in a new file from the next keyframe.
    pub fn split(&self) -> Result<()> {
        let accepted = self.context.runtime().run_with_obs_result(|| unsafe {
            let output = sys::obs_get_output_by_name(OUTPUT.as_ptr());
            let handler = sys::obs_output_get_proc_handler(output);
            let mut data: sys::calldata_t = std::mem::zeroed();
            let mut enabled = false;
            let called = sys::proc_handler_call(handler, c"split_file".as_ptr(), &mut data);
            sys::calldata_get_data(
                &data,
                c"split_file_enabled".as_ptr(),
                (&raw mut enabled).cast(),
                1,
            );
            sys::bfree(data.stack.cast());
            sys::obs_output_release(output);
            called && enabled
        })?;
        ensure!(accepted, "OBS refused to start a new file.");
        Ok(())
    }

    /// Only asks. `Input::Ended` follows once the file is closed.
    pub fn stop(&self) -> Result<()> {
        self.context.runtime().run_with_obs_result(|| unsafe {
            let output = sys::obs_get_output_by_name(OUTPUT.as_ptr());
            sys::obs_output_stop(output);
            sys::obs_output_release(output);
        })?;
        Ok(())
    }

    pub fn frames(&self) -> Result<Frames> {
        let now = self.context.runtime().run_with_obs_result(|| unsafe {
            let video = sys::obs_get_video();
            Frames {
                encoded: sys::video_output_get_total_frames(video),
                late: sys::obs_get_lagged_frames(),
                skipped: sys::video_output_get_skipped_frames(video),
            }
        })?;
        Ok(Frames {
            encoded: now.encoded.saturating_sub(self.before.encoded),
            late: now.late.saturating_sub(self.before.late),
            skipped: now.skipped.saturating_sub(self.before.skipped),
        })
    }

    /// Size of the captured picture, 0 x 0 before its first frame. Keeps its last value while the
    /// window is minimised, and for about a second after it closed.
    pub fn window_size(&self) -> Result<(u32, u32)> {
        Ok(self.context.runtime().run_with_obs_result(|| unsafe {
            let source = sys::obs_get_source_by_name(WINDOW.as_ptr());
            let size = (
                sys::obs_source_get_width(source),
                sys::obs_source_get_height(source),
            );
            sys::obs_source_release(source);
            size
        })?)
    }
}

/// Short names of the video encoders this PC has, best first.
pub fn probe() -> Result<Vec<&'static str>> {
    // OBS wants a picture size even though nothing is drawn.
    let context = start_obs(640, 360, 30, Log(None))?;
    let have = context.encoder_types()?;
    let names = encoder::available(|id| have.iter().any(|e| e.id() == id));
    std::mem::forget(context); // the process ends right away, taking OBS apart is wasted time
    Ok(names)
}

fn start_obs(width: u32, height: u32, fps: u32, log: Log) -> Result<ObsContext> {
    let video = ObsVideoInfoBuilder::new()
        .fps_num(fps)
        .fps_den(1)
        .base_width(width)
        .base_height(height)
        .output_width(width)
        .output_height(height)
        .build();
    let audio = ObsAudioInfo::new(
        ObsSamplesPerSecond::F48000,
        ObsSpeakerLayout::Stereo,
        0,
        false,
    );
    // Two OBS plugins look for updates on the internet and store them in this folder, by default
    // inside the current one. No folder can be made below a file, and without one they do neither.
    let no_folder = ObsPath::new(&obs_path(&std::env::current_exe()?));
    let context = StartupInfo::new()
        .set_logger(Box::new(log))
        .set_video_info(video)
        .set_audio_info(audio)
        .set_module_config_path(no_folder)
        .start()?;
    context
        .runtime()
        .run_with_obs_result(|| unsafe { appaudio::register() })?;
    Ok(context)
}

fn add_sources(context: &mut ObsContext, config: &Config) -> Result<Vec<ObsSourceRef>> {
    let mut scene = context.scene("main", Some(0))?;
    let make = |id: &str, name: &CStr, texts: &[(&str, &str)], ints: &[(&str, i64)]| {
        let kind = context
            .source_type(id)?
            .with_context(|| format!("no source type {id}"))?;
        let mut settings = kind.default_settings_mut()?;
        for (key, value) in texts {
            settings.set_string(*key, *value)?;
        }
        for (key, value) in ints {
            settings.set_int(*key, *value)?;
        }
        anyhow::Ok(context.create_source(&kind, name.to_str()?, Some(settings))?)
    };

    // method 2 = Windows Graphics Capture, priority 2 = match by exe
    let ints = [("method", 2), ("priority", 2)];
    let window = make(
        "window_capture",
        WINDOW,
        &[("window", &config.window)],
        &ints,
    )?;
    let bounds = if config.stretch {
        ObsBoundsType::Stretch
    } else {
        ObsBoundsType::ScaleInner
    };
    let transform = ObsTransformInfoBuilder::new()
        .set_bounds_type(bounds)
        .build(config.width, config.height);
    scene.add(window.clone())?.set_transform_info(&transform)?;

    let app = appaudio::ID.to_str()?;
    let voice = config.voice_exes.join(appaudio::SEPARATOR);
    let mut audio = vec![(
        0,
        make(app, AUDIO[0], &[("exes", &config.game_exe)], &[("slot", 0)])?,
    )];
    // Without a source a track is silent.
    if !voice.is_empty() {
        audio.push((1, make(app, AUDIO[1], &[("exes", &voice)], &[("slot", 1)])?));
    }
    if let Some(device) = &config.mic_device {
        audio.push((
            2,
            make(
                "wasapi_input_capture",
                AUDIO[2],
                &[("device_id", device)],
                &[],
            )?,
        ));
    }
    for (i, source) in &audio {
        let tracks = AudioMixMask::empty()
            .with_mix(AudioMixIndex::new(0)?)
            .with_mix(AudioMixIndex::new(i + 1)?);
        source.set_audio_mixes(tracks)?;
        scene.add(source.clone())?;
    }
    let mut sources: Vec<_> = audio.into_iter().map(|(_, source)| source).collect();
    sources.push(window);
    Ok(sources)
}

fn build_output(
    context: &ObsContext,
    config: &Config,
    encoder: &str,
    first_file: &Path,
) -> Result<ObsOutputRef> {
    let kind = context.encoder_type(encoder)?.context("no encoder")?;
    let mut settings = kind.default_settings_mut()?;
    for (key, value) in encoder::settings(encoder, config.bitrate_kbps, config.max_bitrate_kbps) {
        match value {
            encoder::Value::Text(v) => settings.set_string(key, v)?,
            encoder::Value::Int(v) => settings.set_int(key, v)?,
            encoder::Value::Bool(v) => settings.set_bool(key, v)?,
        };
    }
    let video = context.create_video_encoder(&kind, "video", Some(settings))?;

    let kind = context
        .output_type("mp4_output")?
        .context("no mp4_output")?;
    let mut settings = kind.default_settings_mut()?;
    settings.set_string("path", obs_path(first_file).as_str())?;
    settings.set_bool("split_file", true)?;
    settings.set_string("directory", obs_path(&config.out_dir).as_str())?;
    // OBS adds _2, _3 and so on when the name is taken.
    settings.set_string("format", "round_%hh-%mm-%ss")?;
    settings.set_string("extension", "mp4")?;
    settings.set_bool("allow_spaces", false)?;

    let mut pipeline = context
        .output_pipeline(&kind, OUTPUT.to_str()?, Some(settings))
        .video_encoder(video);
    let aac = context.encoder_type("ffmpeg_aac")?.context("no aac")?;
    for (i, track) in TRACKS.iter().enumerate() {
        let mut settings = aac.default_settings_mut()?;
        settings.set_int("bitrate", 160)?;
        let encoder = context.create_audio_encoder_for_mix(
            &aac,
            *track,
            Some(settings),
            AudioMixIndex::new(i)?,
        )?;
        pipeline = pipeline.audio_encoder_at_slot(AudioEncoderSlot::new(i)?, encoder);
    }
    Ok(pipeline.build()?.into_output())
}

/// Must run on the OBS thread.
unsafe fn connect() {
    let nothing = std::ptr::null_mut();
    let output = sys::obs_get_output_by_name(OUTPUT.as_ptr());
    let signals = sys::obs_output_get_signal_handler(output);
    sys::signal_handler_connect(
        signals,
        c"file_changed".as_ptr(),
        Some(on_file_changed),
        nothing,
    );
    sys::signal_handler_connect(signals, c"stop".as_ptr(), Some(on_stop), nothing);
    sys::signal_handler_connect(
        signals,
        c"deactivate".as_ptr(),
        Some(on_deactivate),
        nothing,
    );
    sys::obs_output_add_packet_callback(output, Some(on_packet), nothing);
    sys::obs_output_release(output);

    for (i, name) in AUDIO.iter().enumerate() {
        let source = sys::obs_get_source_by_name(name.as_ptr());
        if !source.is_null() {
            sys::obs_source_add_audio_capture_callback(source, Some(on_audio), i as *mut c_void);
            sys::obs_source_release(source);
        }
    }
}

/// With every core busy, 10 s of recording lost 505 frames without this and none with it. It costs the game
/// next to nothing while the GPU encodes, but the CPU encoder would take its time from the game.
fn raise_cpu_priority() {
    // SAFETY: no pointers are involved.
    if unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) } == 0 {
        log!("could not raise the CPU priority");
    }
}

/// Lets OBS draw and encode on time while the game keeps the GPU full. OBS does this itself only on
/// some GPUs, and may ask for a class that needs admin rights.
fn raise_gpu_priority() {
    let classes = [
        D3DKMT_SCHEDULINGPRIORITYCLASS_HIGH,
        D3DKMT_SCHEDULINGPRIORITYCLASS_ABOVE_NORMAL,
    ];
    // SAFETY: no pointers are involved.
    let set = |class: &i32| unsafe { D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), *class) } == 0;
    match classes.into_iter().find(set) {
        Some(class) => log!("GPU priority class {class} (2 is normal)"),
        None => log!("could not raise the GPU priority"),
    }
}
