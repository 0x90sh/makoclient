use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::queue_gate::GatedQueue;

#[derive(Default)]
struct State {
    texture: Option<wgpu::Texture>,
    /// It was made or freed since the bind group last looked.
    changed: bool,
}

/// An RGBA texture that takes no memory until the first picture is written to it.
pub(super) struct LazyTexture {
    device: wgpu::Device,
    label: &'static str,
    size: (u32, u32),
    state: Mutex<State>,
}

impl LazyTexture {
    pub(super) fn new(device: &wgpu::Device, label: &'static str, size: (u32, u32)) -> Self {
        Self {
            device: device.clone(),
            label,
            size,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes a picture that lies inside the texture. A new texture is clear, so clear pixels alone do not make one.
    pub(super) fn write(&self, queue: &GatedQueue, [x, y, width, height]: [u32; 4], rgba: &[u8]) {
        let mut state = self.state();
        if state.texture.is_none() {
            if is_clear(rgba) {
                return;
            }
            state.changed = true;
        }
        let texture = state.texture.get_or_insert_with(|| self.create());
        let mut destination = texture.as_image_copy();
        destination.origin = wgpu::Origin3d { x, y, z: 0 };
        queue.write_texture(
            destination,
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Clears it by giving its memory back.
    pub(super) fn free(&self) {
        let mut state = self.state();
        if state.texture.take().is_some() {
            state.changed = true;
        }
    }

    /// Writes the whole texture, or frees it when the picture is clear.
    pub(super) fn replace(&self, queue: &GatedQueue, rgba: &[u8]) {
        if is_clear(rgba) {
            self.free();
        } else {
            self.write(queue, [0, 0, self.size.0, self.size.1], rgba);
        }
    }

    pub(super) fn view(&self) -> Option<wgpu::TextureView> {
        let state = self.state();
        let texture = state.texture.as_ref()?;
        Some(texture.create_view(&Default::default()))
    }

    pub(super) fn take_changed(&mut self) -> bool {
        let state = self.state.get_mut().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut state.changed)
    }

    fn create(&self) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(self.label),
            size: wgpu::Extent3d {
                width: self.size.0,
                height: self.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }
}

/// Whole blocks at once, so that a sheet of several megabytes is checked quickly.
fn is_clear(rgba: &[u8]) -> bool {
    rgba.chunks(4096)
        .all(|block| block.iter().fold(0u8, |seen, byte| seen | byte) == 0)
}

#[cfg(test)]
mod tests {
    use super::is_clear;

    #[test]
    fn a_single_set_byte_anywhere_is_found() {
        let mut rgba = vec![0; 10_000];
        assert!(is_clear(&rgba));
        for at in [0, 4095, 4096, 9999] {
            rgba[at] = 1;
            assert!(!is_clear(&rgba), "{at}");
            rgba[at] = 0;
        }
        assert!(is_clear(&[]));
    }
}
