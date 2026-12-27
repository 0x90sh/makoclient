//! Choices that only Metal, the graphics API of macOS, needs.

/// What a window's surface is used for. On Metal it stays draw-only: its pictures can then keep
/// the compressed form the display reads, and a screenshot is drawn into a texture of its own.
pub(crate) fn surface_usage(
    backend: wgpu::Backend,
    offered: wgpu::TextureUsages,
) -> wgpu::TextureUsages {
    let copied = if backend == wgpu::Backend::Metal {
        wgpu::TextureUsages::empty()
    } else {
        offered & wgpu::TextureUsages::COPY_SRC
    };
    wgpu::TextureUsages::RENDER_ATTACHMENT | copied
}

/// Whether the graphics device can open before there is a window. wgpu is built with only Metal
/// on macOS, and every Metal adapter can draw to every window.
pub(crate) fn opens_without_window(backends: wgpu::Backends, macos: bool) -> bool {
    macos && backends.contains(wgpu::Backends::METAL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::Backend;

    #[test]
    fn only_a_metal_surface_is_draw_only() {
        use wgpu::TextureUsages;
        let offered = TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::COPY_SRC
            | TextureUsages::TEXTURE_BINDING;
        assert_eq!(
            surface_usage(Backend::Metal, offered),
            TextureUsages::RENDER_ATTACHMENT
        );
        for backend in [Backend::Dx12, Backend::Vulkan, Backend::Gl] {
            assert_eq!(
                surface_usage(backend, offered),
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC
            );
        }
        assert_eq!(
            surface_usage(Backend::Gl, TextureUsages::RENDER_ATTACHMENT),
            TextureUsages::RENDER_ATTACHMENT
        );
    }

    #[test]
    fn the_device_opens_early_only_on_macos() {
        use wgpu::Backends;
        assert!(opens_without_window(Backends::all(), true));
        assert!(opens_without_window(Backends::METAL, true));
        assert!(!opens_without_window(Backends::VULKAN, true));
        assert!(!opens_without_window(Backends::all(), false));
    }
}
