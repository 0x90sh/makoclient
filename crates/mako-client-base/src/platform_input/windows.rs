use std::rc::Rc;

use mako_sysmem::quit;
use mako_sysmem::raw_mouse::{RawMouse, hook};
use winit::application::ApplicationHandler;
use winit::error::EventLoopError;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::window::WindowId;

/// The event loop of the game window. winit handles every report of the mouse on its own, up to 8000 a second.
/// This one reads them in batches and gives the game their sum as one `DeviceEvent::MouseMotion`: before a frame,
/// and before a click or a key, so that those still come after the movement that led to them.
#[derive(Debug)]
pub struct GameLoop {
    events: EventLoop<()>,
    mouse: Option<Rc<RawMouse>>,
}

impl GameLoop {
    pub fn new() -> Result<Self, EventLoopError> {
        let mut builder = EventLoop::builder();
        let mouse = batches_allowed().then(Rc::<RawMouse>::default);
        let mut movement = mouse.as_ref().map(|mouse| hook(Rc::clone(mouse)));
        let mut request = quit::hook();
        builder.with_msg_hook(move |message| {
            request(message);
            movement.as_mut().is_some_and(|read| read(message))
        });
        Ok(Self {
            events: builder.build()?,
            mouse,
        })
    }

    pub fn set_control_flow(&self, flow: ControlFlow) {
        self.events.set_control_flow(flow);
    }

    pub fn run_app(self, app: &mut impl ApplicationHandler) -> Result<(), EventLoopError> {
        match self.mouse {
            Some(mouse) => self.events.run_app(&mut Batched { app, mouse }),
            None => self.events.run_app(app),
        }
    }
}

/// `MAKO_RAW_BATCH=0` leaves the mouse to winit, for comparing the two.
fn batches_allowed() -> bool {
    std::env::var_os("MAKO_RAW_BATCH").is_none_or(|value| value != "0")
}

struct Batched<'a, A> {
    app: &'a mut A,
    mouse: Rc<RawMouse>,
}

impl<A: ApplicationHandler> Batched<'_, A> {
    fn give_movement(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(delta) = self.mouse.take() {
            let event = DeviceEvent::MouseMotion { delta };
            self.app.device_event(event_loop, DeviceId::dummy(), event);
        }
    }
}

impl<A: ApplicationHandler> ApplicationHandler for Batched<'_, A> {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        self.app.new_events(event_loop, cause);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.app.resumed(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: ()) {
        self.app.user_event(event_loop, event);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window: WindowId, event: WindowEvent) {
        self.give_movement(event_loop);
        self.app.window_event(event_loop, window, event);
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, device: DeviceId, event: DeviceEvent) {
        self.give_movement(event_loop);
        self.app.device_event(event_loop, device, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.give_movement(event_loop);
        self.app.about_to_wait(event_loop);
        self.mouse.next_frame(match event_loop.control_flow() {
            ControlFlow::WaitUntil(at) => Some(at),
            ControlFlow::Poll | ControlFlow::Wait => None,
        });
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.app.suspended(event_loop);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.app.exiting(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.app.memory_warning(event_loop);
    }
}
