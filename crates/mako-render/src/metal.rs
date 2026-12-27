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
}
