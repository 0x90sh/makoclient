use crate::queue_gate::GatedQueue;
const ALIGN: u64 = 16;
const INITIAL_CAPACITY: u64 = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct ArenaSlice {
    buffer: wgpu::Buffer,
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

pub struct FrameArena {
    buffer: wgpu::Buffer,
    capacity: u64,
    bytes: Vec<u8>,
    wanted: u64,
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
        let capacity = INITIAL_CAPACITY.min(device.limits().max_buffer_size);
        Self {
            buffer: create(device, capacity),
            capacity,
            bytes: Vec::new(),
            wanted: 0,
        }
    }

    pub fn reserve(&mut self, len: u64) -> Option<ArenaSlice> {
        let offset = self.wanted.next_multiple_of(ALIGN);
        self.wanted = offset + len;
        if self.wanted > self.capacity {
            return None;
        }
        Some(ArenaSlice {
            buffer: self.buffer.clone(),
            offset,
            len,
        })
    }

    pub fn write(&mut self, slice: &ArenaSlice, at: u64, data: &[u8]) {
        let start = (slice.offset + at) as usize;
        let end = start + data.len();
        debug_assert!(at + data.len() as u64 <= slice.len);
        if self.bytes.len() <= start {
            // Appending needs no zero fill first: only the alignment gap is filled.
            // Room for the whole slice at once, so a fresh buffer does not grow step by step.
            let last = (slice.offset + slice.len) as usize;
            self.bytes.reserve(last - self.bytes.len());
            self.bytes.resize(start, 0);
            self.bytes.extend_from_slice(data);
            return;
        }
        if self.bytes.len() < end {
            self.bytes.resize(end, 0);
        }
        self.bytes[start..end].copy_from_slice(data);
    }

    pub fn upload(&mut self, data: &[u8]) -> Option<ArenaSlice> {
        let slice = self.reserve(data.len() as u64)?;
        self.write(&slice, 0, data);
        Some(slice)
    }

    pub fn flush(&mut self, device: &wgpu::Device, queue: &GatedQueue) {
        if !self.bytes.is_empty() {
            self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
            queue.write_buffer_owned(&self.buffer, 0, &mut self.bytes);
            self.bytes.clear();
        }
        if self.wanted > self.capacity {
            let capacity = (self.wanted.next_power_of_two()).min(device.limits().max_buffer_size);
            log::warn!(
                "frame arena grows from {} to {} bytes",
                self.capacity,
                capacity
            );
            self.buffer = create(device, capacity);
            self.capacity = capacity;
        }
        self.bytes.clear();
        self.wanted = 0;
    }
}
