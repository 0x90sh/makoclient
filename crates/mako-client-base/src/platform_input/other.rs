use winit::application::ApplicationHandler;
use winit::error::EventLoopError;
use winit::event_loop::{ControlFlow, EventLoop};

/// The event loop of the game window. Only the one of Windows does more than winit.
#[derive(Debug)]
pub struct GameLoop(EventLoop<()>);

impl GameLoop {
    pub fn new() -> Result<Self, EventLoopError> {
        EventLoop::new().map(Self)
    }

    pub fn set_control_flow(&self, flow: ControlFlow) {
        self.0.set_control_flow(flow);
    }

    pub fn run_app(self, app: &mut impl ApplicationHandler) -> Result<(), EventLoopError> {
        self.0.run_app(app)
    }
}
