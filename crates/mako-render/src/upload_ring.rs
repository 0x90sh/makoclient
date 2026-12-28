//! Mapped buffers for the uploads of a frame, one per submit and used again once the GPU has read
//! it. `Queue::write_buffer` creates, maps and frees a buffer of its own for every single write.

use std::sync::mpsc;

const MIN_BYTES: u64 = 256 * 1024;
/// A larger batch (loading, a pack change) takes the queue's own path, so it leaves nothing behind.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FREE: usize = 4;
const TRIM_EVERY: u32 = 600;

pub struct UploadRing {
    device: wgpu::Device,
    free: Vec<wgpu::Buffer>,
    submitted: Option<wgpu::Buffer>,
    sender: mpsc::Sender<wgpu::Buffer>,
    receiver: mpsc::Receiver<wgpu::Buffer>,
    peak: u64,
    takes: u32,
}

fn capacity_for(size: u64) -> u64 {
    size.next_power_of_two().max(MIN_BYTES)
}

/// The smallest of `sizes` that holds `size`.
fn best_fit(sizes: impl Iterator<Item = u64>, size: u64) -> Option<usize> {
    sizes
        .enumerate()
        .filter(|&(_, capacity)| capacity >= size)
        .min_by_key(|&(_, capacity)| capacity)
        .map(|(index, _)| index)
}

impl UploadRing {
    /// `None` on OpenGL, where a driver without persistent mapping copies the whole buffer on
    /// every unmap, and with `MAKO_UPLOAD_RING=0`.
    pub fn new(device: &wgpu::Device, backend: wgpu::Backend) -> Option<Self> {
        let off = std::env::var_os("MAKO_UPLOAD_RING").is_some_and(|value| value == "0");
        (!off && backend != wgpu::Backend::Gl).then(|| Self::create(device))
    }

    fn create(device: &wgpu::Device) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            device: device.clone(),
            free: Vec::new(),
            submitted: None,
            sender,
            receiver,
            peak: 0,
            takes: 0,
        }
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// A buffer mapped for writing with room for `size` bytes.
    pub fn take(&mut self, size: u64) -> wgpu::Buffer {
        self.free.extend(self.receiver.try_iter());
        self.trim(size);
        if let Some(index) = best_fit(self.free.iter().map(wgpu::Buffer::size), size) {
            return self.free.swap_remove(index);
        }
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame uploads"),
            size: capacity_for(size),
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        })
    }

    /// Frees what a burst left behind once frames are small again.
    fn trim(&mut self, size: u64) {
        self.peak = self.peak.max(size);
        self.takes += 1;
        if self.takes < TRIM_EVERY {
            return;
        }
        let keep = capacity_for(self.peak);
        self.free.retain(|buffer| buffer.size() <= keep);
        self.free.truncate(MAX_FREE);
        self.peak = 0;
        self.takes = 0;
    }

    /// Unmaps a buffer from `take`, so the commands that read it can be submitted.
    pub fn close(&mut self, buffer: wgpu::Buffer) {
        buffer.unmap();
        self.submitted = Some(buffer);
    }

    /// Call after the submit: the buffer comes back once the GPU is done with it.
    pub fn recall(&mut self) {
        let Some(buffer) = self.submitted.take() else {
            return;
        };
        let sender = self.sender.clone();
        let mapped = buffer.clone();
        buffer.map_async(wgpu::MapMode::Write, .., move |result| {
            if result.is_ok() {
                let _ = sender.send(mapped);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacities_start_small_and_double() {
        assert_eq!(capacity_for(1), MIN_BYTES);
        assert_eq!(capacity_for(MIN_BYTES), MIN_BYTES);
        assert_eq!(capacity_for(MIN_BYTES + 1), 2 * MIN_BYTES);
        assert_eq!(capacity_for(MAX_BYTES), MAX_BYTES);
    }

    #[test]
    fn the_smallest_buffer_with_room_is_taken() {
        assert_eq!(best_fit([8, 2, 4].into_iter(), 3), Some(2));
        assert_eq!(best_fit([8, 2, 4].into_iter(), 2), Some(1));
        assert_eq!(best_fit([8, 2, 4].into_iter(), 9), None);
        assert_eq!(best_fit(std::iter::empty(), 1), None);
    }
}
