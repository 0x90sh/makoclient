//! Sends mouse reports at a chosen rate to a window of its own and counts how many simulated
//! frames the event loop still gets through: `mouse_rate <winit|batched> <reports a second>`.
//! A frame is half a millisecond of busy work, about 2000 frames a second on an idle queue.

#[cfg(not(windows))]
fn main() {
    eprintln!("this measurement is for Windows");
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    harness::run()
}

#[cfg(windows)]
mod harness {
    #![allow(unsafe_code)]

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_MOUSE, MOUSEEVENTF_MOVE, SendInput,
    };
    use winit::application::ApplicationHandler;
    use winit::dpi::PhysicalPosition;
    use winit::event::{DeviceEvent, DeviceId, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, DeviceEvents, EventLoop};
    use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

    const FRAME: Duration = Duration::from_micros(500);
    const WARMUP: Duration = Duration::from_secs(1);
    const MEASURE: Duration = Duration::from_secs(4);

    #[derive(Default)]
    struct Counts {
        frames: u64,
        reports: u64,
        cursor: u64,
        total: f64,
    }

    struct App {
        window: Option<Window>,
        motion: Option<mako_rawinput::Motion>,
        counts: Counts,
        sent: Arc<AtomicU64>,
        sent_before: u64,
        started: Instant,
        measuring: Option<Instant>,
        stop: Arc<AtomicBool>,
        mode: String,
        rate: u64,
    }

    fn inject(rate: u64, sent: &AtomicU64, stop: &AtomicBool) {
        let period = Duration::from_nanos(1_000_000_000 / rate);
        let mut next = Instant::now();
        let mut step = 0u64;
        while !stop.load(Ordering::Relaxed) {
            while Instant::now() < next {
                std::hint::spin_loop();
            }
            next += period;
            step += 1;
            // SAFETY: all-zero bytes are a valid `INPUT`.
            let mut input: INPUT = unsafe { std::mem::zeroed() };
            input.r#type = INPUT_MOUSE;
            let way = if (step / 64).is_multiple_of(2) { 6 } else { -6 };
            input.Anonymous.mi.dx = way;
            input.Anonymous.mi.dy = way;
            input.Anonymous.mi.dwFlags = MOUSEEVENTF_MOVE;
            // SAFETY: one `INPUT` of the size passed.
            if unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1 {
                sent.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let covers =
                Window::default_attributes().with_fullscreen(Some(Fullscreen::Borderless(None)));
            match event_loop.create_window(covers) {
                Ok(window) => {
                    window.focus_window();
                    if let Err(error) = window.set_cursor_grab(CursorGrabMode::Confined) {
                        eprintln!("cannot grab the cursor: {error}");
                    }
                    let size = window.inner_size();
                    let middle = PhysicalPosition::new(size.width / 2, size.height / 2);
                    if let Err(error) = window.set_cursor_position(middle) {
                        eprintln!("cannot place the cursor: {error}");
                    }
                    window.set_cursor_visible(false);
                    self.window = Some(window);
                    self.started = Instant::now();
                    if self.rate > 0 {
                        let (rate, sent, stop) = (self.rate, self.sent.clone(), self.stop.clone());
                        std::thread::spawn(move || inject(rate, &sent, &stop));
                    }
                }
                Err(error) => {
                    eprintln!("cannot open a window: {error}");
                    event_loop.exit();
                }
            }
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            match event {
                WindowEvent::CursorMoved { .. } => self.counts.cursor += 1,
                WindowEvent::CloseRequested => event_loop.exit(),
                _ => {}
            }
        }

        fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
            if let DeviceEvent::MouseMotion { delta } = event {
                self.counts.reports += 1;
                self.counts.total += delta.0.abs();
            }
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            if let Some(motion) = &self.motion {
                let counts = &mut self.counts;
                motion.drain(|delta| {
                    counts.reports += 1;
                    counts.total += delta.0.abs();
                });
            }
            let frame = Instant::now();
            while frame.elapsed() < FRAME {
                std::hint::spin_loop();
            }
            self.counts.frames += 1;
            match self.measuring {
                None if self.started.elapsed() >= WARMUP => {
                    self.counts = Counts::default();
                    self.sent_before = self.sent.load(Ordering::Relaxed);
                    self.measuring = Some(Instant::now());
                }
                Some(from) if from.elapsed() >= MEASURE => {
                    let seconds = from.elapsed().as_secs_f64();
                    let sent = self.sent.load(Ordering::Relaxed) - self.sent_before;
                    let per = |n: u64| n as f64 / seconds;
                    println!(
                        "| {} | {} | {:.0} | {:.0} | {:.0} | {:.0} | {:.1} | {} |",
                        self.mode,
                        self.rate,
                        per(sent),
                        per(self.counts.reports),
                        per(self.counts.cursor),
                        per(self.counts.frames),
                        1e6 / per(self.counts.frames) - FRAME.as_secs_f64() * 1e6,
                        self.window.as_ref().is_some_and(Window::has_focus),
                    );
                    self.stop.store(true, Ordering::Relaxed);
                    self.measuring = Some(Instant::now() + Duration::from_secs(3600));
                    event_loop.exit();
                }
                _ => {}
            }
        }
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut args = std::env::args().skip(1);
        let mode = args.next().unwrap_or_else(|| "winit".to_owned());
        let rate: u64 = args.next().map_or(Ok(8000), |rate| rate.parse())?;
        let (event_loop, motion) = if mode == "batched" {
            let (event_loop, motion) = mako_rawinput::event_loop()?;
            (event_loop, Some(motion))
        } else {
            (EventLoop::new()?, None)
        };
        event_loop.set_control_flow(ControlFlow::Poll);
        event_loop.listen_device_events(DeviceEvents::Always);
        event_loop.run_app(&mut App {
            window: None,
            motion,
            counts: Counts::default(),
            sent: Arc::default(),
            sent_before: 0,
            started: Instant::now(),
            measuring: None,
            stop: Arc::default(),
            mode,
            rate,
        })?;
        Ok(())
    }
}
