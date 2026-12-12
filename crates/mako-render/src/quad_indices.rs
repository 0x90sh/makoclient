use wgpu::util::DeviceExt;

pub(crate) const QUAD_WINDING: [u32; 6] = [0, 1, 2, 0, 2, 3];
pub(crate) const ENTITY_QUAD_WINDING: [u32; 6] = [0, 3, 2, 0, 2, 1];
const INDICES_PER_QUAD: u32 = 6;
const BYTES_PER_QUAD: u64 = INDICES_PER_QUAD as u64 * 4;

fn build_quad_indices(quads: u32, winding: [u32; 6]) -> Vec<u32> {
    let mut indices = Vec::with_capacity(quads as usize * INDICES_PER_QUAD as usize);
    for quad in 0..quads {
        let base = quad * 4;
        indices.extend_from_slice(&[
            base + winding[0],
            base + winding[1],
            base + winding[2],
            base + winding[3],
            base + winding[4],
            base + winding[5],
        ]);
    }
    indices
}

fn create_index_buffer(
    device: &wgpu::Device,
    label: &str,
    quads: u32,
    winding: [u32; 6],
) -> wgpu::Buffer {
    let indices = build_quad_indices(quads, winding);
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    })
}

pub(crate) struct QuadIndices {
    buffer: wgpu::Buffer,
    capacity_quads: u32,
    label: &'static str,
    winding: [u32; 6],
}

impl QuadIndices {
    pub(crate) fn new(
        device: &wgpu::Device,
        label: &'static str,
        initial_quads: u32,
        winding: [u32; 6],
    ) -> Self {
        let max_quads = max_quad_capacity(device);
        let capacity_quads = initial_quads.clamp(1, max_quads);
        let buffer = create_index_buffer(device, label, capacity_quads, winding);
        Self {
            buffer,
            capacity_quads,
            label,
            winding,
        }
    }

    pub(crate) fn ensure(&mut self, device: &wgpu::Device, quads: u32) -> &wgpu::Buffer {
        if quads > self.capacity_quads {
            let max_quads = max_quad_capacity(device);
            let grown = quads
                .checked_next_power_of_two()
                .unwrap_or(max_quads)
                .max(self.capacity_quads.saturating_mul(2))
                .min(max_quads);
            if grown > self.capacity_quads {
                self.buffer = create_index_buffer(device, self.label, grown, self.winding);
                self.capacity_quads = grown;
            }
        }
        &self.buffer
    }

    pub(crate) fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }
}

fn max_quad_capacity(device: &wgpu::Device) -> u32 {
    (device.limits().max_buffer_size / BYTES_PER_QUAD).min(u64::from(u32::MAX / 4)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_index_pattern_matches_both_windings() {
        assert_eq!(
            build_quad_indices(2, QUAD_WINDING),
            [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]
        );
        assert_eq!(
            build_quad_indices(2, ENTITY_QUAD_WINDING),
            [0, 3, 2, 0, 2, 1, 4, 7, 6, 4, 6, 5]
        );
    }
}
