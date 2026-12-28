use crate::queue_gate::GatedQueue;

const ALIGN: u64 = 16;
const INITIAL_CAPACITY: u64 = 2 * 1024 * 1024;
/// Flushes in a row that need less than a quarter of the room before the arena halves.
const SHRINK_AFTER: u32 = 3600;

#[derive(Clone)]
pub struct ArenaSlice {
    buffer: wgpu::Buffer,
    block: usize,
    offset: u64,
    len: u64,
}

impl ArenaSlice {
    pub fn slice(&self) -> wgpu::BufferSlice<'_> {
        self.buffer.slice(self.offset..self.offset + self.len)
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }
}

struct Block {
    buffer: wgpu::Buffer,
    capacity: u64,
    bytes: Vec<u8>,
    used: u64,
}

impl Block {
    fn new(device: &wgpu::Device, capacity: u64) -> Self {
        Self {
            buffer: create(device, capacity),
            capacity,
            bytes: Vec::new(),
            used: 0,
        }
    }
}

/// The vertices of one frame. A frame that needs more room than there is goes on in a second,
/// larger block, which is the only one kept for the next frame.
pub struct FrameArena {
    device: wgpu::Device,
    limit: u64,
    blocks: Vec<Block>,
    quiet: u32,
}

fn create(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("frame arena"),
        size: capacity,
        usage: wgpu::BufferUsages::VERTEX
            | wgpu::BufferUsages::INDEX
            | wgpu::BufferUsages::INDIRECT
            | wgpu::BufferUsages::COPY_DST
            | crate::entities::read_back_in_tests(),
        mapped_at_creation: false,
    })
}

impl FrameArena {
    pub fn new(device: &wgpu::Device) -> Self {
        let limit = device.limits().max_buffer_size;
        Self {
            device: device.clone(),
            limit,
            blocks: vec![Block::new(device, INITIAL_CAPACITY.min(limit))],
            quiet: 0,
        }
    }

    /// `None` only for more than the largest buffer the GPU allows.
    pub fn reserve(&mut self, len: u64) -> Option<ArenaSlice> {
        if len > self.limit {
            return None;
        }
        let fits = |block: &Block| block.used.next_multiple_of(ALIGN) + len <= block.capacity;
        if !self.blocks.last().is_some_and(fits) {
            let wanted = self.used() + len;
            let capacity = wanted.next_power_of_two().min(self.limit);
            log::info!("the frame arena grows to {capacity} bytes");
            self.blocks.push(Block::new(&self.device, capacity));
        }
        let index = self.blocks.len() - 1;
        let block = self.blocks.last_mut()?;
        let offset = block.used.next_multiple_of(ALIGN);
        block.used = offset + len;
        Some(ArenaSlice {
            buffer: block.buffer.clone(),
            block: index,
            offset,
            len,
        })
    }

    fn used(&self) -> u64 {
        self.blocks.iter().map(|block| block.used).sum()
    }

    pub fn write(&mut self, slice: &ArenaSlice, at: u64, data: &[u8]) {
        debug_assert!(at + data.len() as u64 <= slice.len);
        let Some(block) = self.blocks.get_mut(slice.block) else {
            return;
        };
        let bytes = &mut block.bytes;
        let start = (slice.offset + at) as usize;
        let end = start + data.len();
        if bytes.len() <= start {
            // Appending needs no zero fill first: only the alignment gap is filled.
            // Room for the whole slice at once, so a fresh buffer does not grow step by step.
            let last = (slice.offset + slice.len) as usize;
            bytes.reserve(last - bytes.len());
            bytes.resize(start, 0);
            bytes.extend_from_slice(data);
            return;
        }
        if bytes.len() < end {
            bytes.resize(end, 0);
        }
        bytes[start..end].copy_from_slice(data);
    }

    pub fn upload(&mut self, data: &[u8]) -> Option<ArenaSlice> {
        let slice = self.reserve(data.len() as u64)?;
        self.write(&slice, 0, data);
        Some(slice)
    }

    pub fn flush(&mut self, device: &wgpu::Device, queue: &GatedQueue) {
        let used = self.used();
        for block in &mut self.blocks {
            if !block.bytes.is_empty() {
                block.bytes.resize(block.bytes.len().next_multiple_of(4), 0);
                queue.write_buffer_owned(&block.buffer, 0, &mut block.bytes);
                block.bytes.clear();
            }
            block.used = 0;
        }
        let spilled = self.blocks.len() - 1;
        self.blocks.drain(..spilled);
        let capacity = self.blocks.last().map_or(0, |block| block.capacity);
        if used >= capacity / 4 || capacity <= INITIAL_CAPACITY {
            self.quiet = 0;
            return;
        }
        self.quiet += 1;
        if self.quiet >= SHRINK_AFTER {
            self.quiet = 0;
            self.blocks = vec![Block::new(device, capacity / 2)];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noop_device() -> (wgpu::Device, GatedQueue) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::NOOP,
            backend_options: wgpu::BackendOptions {
                noop: wgpu::NoopBackendOptions {
                    enable: true,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        (device, GatedQueue::new(queue, Default::default()))
    }

    #[test]
    fn a_frame_too_large_for_the_arena_goes_on_in_a_second_block() {
        let (device, queue) = noop_device();
        let mut arena = FrameArena::new(&device);
        let first = arena.upload(&[1; 100]).unwrap();
        let big = arena.reserve(INITIAL_CAPACITY).unwrap();
        arena.write(&big, INITIAL_CAPACITY - 8, &[2; 8]);
        let last = arena.upload(&[3; 16]).unwrap();
        assert_eq!((first.block, big.block, last.block), (0, 1, 1));
        assert!(first.buffer != big.buffer && big.buffer == last.buffer);
        assert_eq!(arena.blocks[0].bytes, [1; 100]);
        assert_eq!(last.offset, INITIAL_CAPACITY);
        arena.flush(&device, &queue);
        assert_eq!(arena.blocks.len(), 1);
        assert_eq!(arena.blocks[0].capacity, 2 * INITIAL_CAPACITY);
        assert_eq!(arena.used(), 0);
        let next = arena.reserve(INITIAL_CAPACITY + 100).unwrap();
        assert!(next.buffer == big.buffer && next.offset == 0);
    }

    #[test]
    fn only_more_than_the_largest_buffer_is_refused() {
        let (device, _) = noop_device();
        let mut arena = FrameArena::new(&device);
        arena.limit = 4 * INITIAL_CAPACITY;
        assert!(arena.reserve(4 * INITIAL_CAPACITY + 1).is_none());
        assert!(arena.reserve(4 * INITIAL_CAPACITY).is_some());
        assert!(arena.reserve(16).is_some());
    }

    #[test]
    fn a_burst_is_given_back_after_a_quiet_minute() {
        let (device, queue) = noop_device();
        let mut arena = FrameArena::new(&device);
        arena.reserve(2 * INITIAL_CAPACITY).unwrap();
        arena.flush(&device, &queue);
        let grown = arena.blocks[0].capacity;
        for _ in 0..SHRINK_AFTER - 1 {
            arena.reserve(64).unwrap();
            arena.flush(&device, &queue);
        }
        assert_eq!(arena.blocks[0].capacity, grown);
        arena.flush(&device, &queue);
        assert_eq!(arena.blocks[0].capacity, grown / 2);
    }
}
