//! Fake game / fake voice app with known signals, for tests/live.py.
//! Window: a barcode of the wall clock in ms, plus a white flash in the first 100 ms of each second.
//! Audio: a quiet tone, either constant or only during that flash (--burst).
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use skulltape_recorder::now_ms;
use std::{
    num::NonZeroU32,
    rc::Rc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId, WindowLevel},
};

const WIDTH: usize = 1280;
const HEIGHT: usize = 960;

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

/// `name value` on the command line.
fn arg(name: &str) -> Option<String> {
    std::env::args().skip_while(|a| a != name).nth(1)
}

fn after(name: &str) -> Option<Instant> {
    arg(name).map(|s| Instant::now() + Duration::from_secs_f64(s.parse().expect("seconds")))
}

/// True once, when the time has come. Prints when that was, for the test.
fn take_due(at: &mut Option<Instant>) -> bool {
    let due = at.take_if(|t| Instant::now() > *t).is_some();
    if due {
        println!("{}", now_ms());
    }
    due
}

struct App {
    end: Option<Instant>,
    show: Option<Instant>,
    minimise: Option<Instant>,
    restore: Option<Instant>,
    freeze: Option<Instant>,
    frozen: bool,
    noise: Vec<u32>,
    window: Option<(Rc<Window>, Surface)>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attributes = Window::default_attributes()
            .with_title(arg("--title").unwrap_or_default())
            .with_inner_size(PhysicalSize::new(WIDTH as u32, HEIGHT as u32))
            // Windows does not draw what is off the screen, and would place it there.
            .with_position(PhysicalPosition::new(0, 0))
            .with_active(false)
            .with_decorations(false)
            .with_visible(self.show.is_none())
            .with_window_level(WindowLevel::AlwaysOnBottom);
        let window = Rc::new(event_loop.create_window(attributes).unwrap());
        let context = softbuffer::Context::new(window.clone()).unwrap();
        let mut surface = softbuffer::Surface::new(&context, window.clone()).unwrap();
        let size = |n: usize| NonZeroU32::new(n as u32).unwrap();
        surface.resize(size(WIDTH), size(HEIGHT)).unwrap();
        self.window = Some((window, surface));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let WindowEvent::CloseRequested = event {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let (window, surface) = self.window.as_mut().unwrap();
        if take_due(&mut self.end) {
            return event_loop.exit();
        }
        if take_due(&mut self.show) {
            window.set_visible(true);
        }
        if take_due(&mut self.minimise) {
            window.set_minimized(true);
        }
        if take_due(&mut self.restore) {
            window.set_minimized(false);
        }
        self.frozen |= take_due(&mut self.freeze);
        if !self.frozen {
            draw(surface, &self.noise);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(4),
        ));
    }
}

fn noise() -> Vec<u32> {
    let mut r = 0x9E3779B9u32;
    let mut next = || {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        (0x60 + (r & 0x1f)) * 0x010101
    };
    (0..WIDTH * 1500).map(|_| next()).collect()
}

fn draw(surface: &mut Surface, noise: &[u32]) {
    let mut pixels = surface.buffer_mut().unwrap();
    let now = now_ms();
    let ms = now as u32;
    for (y, row) in pixels.chunks_mut(WIDTH).enumerate() {
        if y >= HEIGHT / 2 {
            // Noise, so that the encoder has to work at its full bitrate.
            let at = ((ms as usize).wrapping_mul(7919) + y * WIDTH) % (noise.len() - WIDTH);
            row.copy_from_slice(&noise[at..at + WIDTH]);
            continue;
        }
        for (x, pixel) in row.iter_mut().enumerate() {
            let bit = (ms >> (31 - x / (WIDTH / 32))) & 1 == 1;
            let on = match y {
                0..=119 => bit,
                120..=239 => !bit, // inverted copy, used as a check
                _ => now % 1000 < 100,
            };
            *pixel = if on { 0xffffff } else { 0x101010 };
        }
    }
    pixels.present().unwrap();
}

/// Keeps playing while the returned stream lives.
fn play(hz: f64, burst: bool) -> cpal::Stream {
    let device = cpal::default_host()
        .default_output_device()
        .expect("no output device");
    let config: cpal::StreamConfig = device.default_output_config().unwrap().into();
    let (rate, channels) = (config.sample_rate as f64, config.channels as usize);
    let mut n = 0u64;
    let fill = move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
        let time = info.timestamp();
        let lead = time.playback.duration_since(time.callback).as_secs_f64() * 1000.0;
        let start = now_ms() as f64 + lead;
        for (i, frame) in out.chunks_mut(channels).enumerate() {
            let at = start + i as f64 * 1000.0 / rate;
            let quiet = burst && at as u64 % 1000 >= 100;
            let tone = (n as f64 * hz * std::f64::consts::TAU / rate).sin() as f32 * 0.01;
            frame.fill(if quiet { 0.0 } else { tone });
            n += 1;
        }
    };
    let stream = device
        .build_output_stream(config, fill, |e| eprintln!("audio error {e}"), None)
        .unwrap();
    stream.play().unwrap();
    stream
}

fn main() {
    let hz = arg("--freq").expect("--freq").parse().expect("a number");
    let _stream = play(hz, std::env::args().any(|a| a == "--burst"));
    let mut app = App {
        end: after("--secs"),
        show: after("--show-after"),
        minimise: after("--minimise-after"),
        restore: after("--restore-after"),
        freeze: after("--freeze-after"),
        frozen: false,
        noise: noise(),
        window: None,
    };
    EventLoop::new().unwrap().run_app(&mut app).unwrap();
}
