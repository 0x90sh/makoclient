use super::quad::Quad;
use crate::queue_gate::GatedQueue;

/// An interface that stayed the same for this many frames moves to a buffer of its own.
const SETTLED_FRAMES: u32 = 3;

#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// Goes out with the vertices of the frame.
    Send,
    /// Goes to the buffer of its own, once.
    Keep,
    /// Is in that buffer already.
    Reuse,
}

/// The interface of the last frame, so that an unchanged one is not sent to the graphics card again.
pub(super) struct Retained {
    on: bool,
    last: Vec<Quad>,
    same_frames: u32,
    buffer: Option<wgpu::Buffer>,
}

impl Retained {
    /// `MAKO_UI_RETAIN=0` sends the interface every frame.
    pub(super) fn from_env() -> Self {
        Self::new(std::env::var_os("MAKO_UI_RETAIN").is_none_or(|value| value != "0"))
    }

    fn new(on: bool) -> Self {
        Self {
            on,
            last: Vec::new(),
            same_frames: 0,
            buffer: None,
        }
    }

    fn step(&mut self, quads: &[Quad]) -> Step {
        if !self.on {
            return Step::Send;
        }
        if bytemuck::cast_slice::<Quad, u8>(&self.last) != bytemuck::cast_slice::<Quad, u8>(quads) {
            self.last.clear();
            self.last.extend_from_slice(quads);
            self.same_frames = 0;
            return Step::Send;
        }
        self.same_frames = self.same_frames.saturating_add(1);
        match self.same_frames.cmp(&SETTLED_FRAMES) {
            std::cmp::Ordering::Less => Step::Send,
            std::cmp::Ordering::Equal => Step::Keep,
            std::cmp::Ordering::Greater => Step::Reuse,
        }
    }

    /// The buffer that holds `quads` from its start, or `None` when they have to be sent with the frame.
    pub(super) fn buffer_for(
        &mut self,
        device: &wgpu::Device,
        queue: &GatedQueue,
        quads: &[Quad],
    ) -> Option<&wgpu::Buffer> {
        match self.step(quads) {
            Step::Send => None,
            Step::Keep => {
                let bytes: &[u8] = bytemuck::cast_slice(quads);
                let wanted = bytes.len() as u64;
                if self
                    .buffer
                    .as_ref()
                    .is_none_or(|buffer| buffer.size() < wanted)
                {
                    self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("ui retained quads"),
                        size: wanted.next_power_of_two(),
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }));
                }
                let buffer = self.buffer.as_ref()?;
                queue.write_buffer(buffer, 0, bytes);
                Some(buffer)
            }
            Step::Reuse => self.buffer.as_ref(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::quad::{Cut, FLAT, pack_color};
    use super::*;

    fn quad(x: f32) -> Quad {
        Quad::new(
            FLAT,
            [x, 0.0, x + 1.0, 1.0],
            pack_color([1.0; 4]),
            Cut::NONE,
        )
    }

    #[test]
    fn an_unchanged_interface_is_sent_once_more_and_then_reused() {
        let mut retained = Retained::new(true);
        let hud = [quad(0.0), quad(4.0)];
        for _ in 0..SETTLED_FRAMES {
            assert_eq!(retained.step(&hud), Step::Send);
        }
        assert_eq!(retained.step(&hud), Step::Keep);
        assert_eq!(retained.step(&hud), Step::Reuse);
        assert_eq!(retained.step(&hud), Step::Reuse);

        let changed = [quad(0.0), quad(5.0)];
        assert_eq!(retained.step(&changed), Step::Send);
        assert_eq!(retained.step(&hud), Step::Send);
        assert_eq!(retained.step(&hud[..1]), Step::Send);
    }

    #[test]
    fn switched_off_it_always_sends() {
        let mut retained = Retained::new(false);
        for _ in 0..SETTLED_FRAMES + 3 {
            assert_eq!(retained.step(&[quad(0.0)]), Step::Send);
        }
        assert!(retained.last.is_empty());
    }
}
