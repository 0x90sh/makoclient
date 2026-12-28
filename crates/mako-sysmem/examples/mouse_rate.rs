//! Sends mouse reports at a chosen rate to a window of its own and counts how many simulated
//! frames the event loop still gets through:
//! `mouse_rate <winit|batched> <reports a second> <frames a second, 0 for no limit>`.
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

    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use mako_sysmem::raw_mouse::{RawMouse, hook};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_MOUSE, MOUSEEVENTF_MOVE, SendInput,
    };
    use winit::application::ApplicationHandler;
    use winit::dpi::PhysicalPosition;
    use winit::event::{DeviceEvent, DeviceId, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, ControlFlow, DeviceEvents, EventLoop};
    use winit::platform::windows::EventLoopBuilderExtWindows;
    use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

    const FRAME: Duration = Duration::from_micros(500);
    const WARMUP: Duration = Duration::from_secs(1);
    const MEASURE: Duration = Duration::from_secs(4);
    /// Reports under way when the measurement starts and ends.
    const TOLERANCE: f64 = 0.02;
    /// With a frame limit the reports pile up until the next frame: one wake for the first of them, one for the frame.
    const WAKES_PER_FRAME: f64 = 4.0;

    #[derive(Default)]
    struct Counts {
        frames: u64,
        wakes: u64,
        cursor: u64,
        /// Every report moves down by one, so this is also the number of reports.
        down: f64,
    }

    struct App {
        window: Option<Window>,
        mouse: Option<Rc<RawMouse>>,
        counts: Counts,
        sent: Arc<AtomicU64>,
        sent_before: u64,
        started: Instant,
        measuring: Option<Instant>,
        stop: Arc<AtomicBool>,
        rate: u64,
        limit: u64,
        next: Instant,
        lost: Option<String>,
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
            input.Anonymous.mi.dx = if (step / 64).is_multiple_of(2) { 6 } else { -6 };
            input.Anonymous.mi.dy = 1;
            input.Anonymous.mi.dwFlags = MOUSEEVENTF_MOVE;
            // SAFETY: one `INPUT` of the size passed.
            if unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1 {
                sent.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    impl App {
        fn frame(&mut self, event_loop: &ActiveEventLoop) {
            let frame = Instant::now();
            if frame < self.next {
                return;
            }
            while frame.elapsed() < FRAME {
                std::hint::spin_loop();
            }
            self.counts.frames += 1;
            let at = (self.limit > 0).then(|| {
                self.next = frame + Duration::from_nanos(1_000_000_000 / self.limit);
                self.next
            });
            event_loop.set_control_flow(at.map_or(ControlFlow::Poll, ControlFlow::WaitUntil));
            if let Some(mouse) = &self.mouse {
                mouse.next_frame(at);
            }
        }

        fn report(&mut self, seconds: f64) {
            let sent = (self.sent.load(Ordering::Relaxed) - self.sent_before) as f64;
            let frames = self.counts.frames as f64 / seconds;
            let name = if self.mouse.is_some() {
                "batched"
            } else {
                "winit"
            };
            println!(
                "| {name} | {} | {} | {:.0} | {:.0} | {:.0} | {:.0} | {:.0} | {} |",
                self.limit,
                self.rate,
                sent / seconds,
                self.counts.down / seconds,
                self.counts.cursor as f64 / seconds,
                self.counts.wakes as f64 / seconds,
                frames,
                self.window.as_ref().is_some_and(Window::has_focus),
            );
            if self.mouse.is_some() && (self.counts.down - sent).abs() > sent * TOLERANCE {
                self.lost = Some(format!("{sent} reports sent, {} read", self.counts.down));
            }
            let wakes = self.counts.wakes as f64 / seconds;
            if self.mouse.is_some() && self.limit > 0 && wakes > frames * WAKES_PER_FRAME {
                self.lost = Some(format!("{wakes:.0} wakes a second for {frames:.0} frames"));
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
                self.counts.down += delta.1;
            }
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.counts.wakes += 1;
            if let Some((_, down)) = self.mouse.as_ref().and_then(|mouse| mouse.take()) {
                self.counts.down += down;
            }
            self.frame(event_loop);
            match self.measuring {
                None if self.started.elapsed() >= WARMUP => {
                    self.counts = Counts::default();
                    self.sent_before = self.sent.load(Ordering::Relaxed);
                    self.measuring = Some(Instant::now());
                }
                Some(from) if from.elapsed() >= MEASURE && !self.stop.load(Ordering::Relaxed) => {
                    self.report(from.elapsed().as_secs_f64());
                    self.stop.store(true, Ordering::Relaxed);
                    event_loop.exit();
                }
                _ => {}
            }
        }
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut args = std::env::args().skip(1);
        let batched = args.next().is_some_and(|mode| mode == "batched");
        let rate: u64 = args.next().map_or(Ok(8000), |rate| rate.parse())?;
        let limit: u64 = args.next().map_or(Ok(0), |limit| limit.parse())?;
        let mouse = batched.then(Rc::<RawMouse>::default);
        let mut builder = EventLoop::builder();
        if let Some(mouse) = &mouse {
            builder.with_msg_hook(hook(Rc::clone(mouse)));
        }
        let event_loop = builder.build()?;
        event_loop.set_control_flow(ControlFlow::Poll);
        event_loop.listen_device_events(DeviceEvents::Always);
        let mut app = App {
            window: None,
            mouse,
            counts: Counts::default(),
            sent: Arc::default(),
            sent_before: 0,
            started: Instant::now(),
            measuring: None,
            stop: Arc::default(),
            rate,
            limit,
            next: Instant::now(),
            lost: None,
        };
        event_loop.run_app(&mut app)?;
        match app.lost {
            Some(lost) => Err(lost.into()),
            None => Ok(()),
        }
    }
}
