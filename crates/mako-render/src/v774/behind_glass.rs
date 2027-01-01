//! The 1.21.11 option Improved Transparency: clouds, rain and particles behind stained glass, ice
//! and water are seen through them. Without it they are hidden there, because these blocks are
//! drawn first and are in the depth of the picture.
//!
//! With the option the depth of the nearest see-through block of every pixel is drawn into a
//! texture of its own. What is farther away than that is drawn before the see-through blocks, the
//! rest after them as always (`1.21.11-shots-video-rest/d_transparency_*`, run 52342294031).

/// The depth of the nearest see-through block, 1 where there is none.
pub(crate) struct BehindGlass {
    device: wgpu::Device,
    layout: wgpu::BindGroupLayout,
    target: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

impl BehindGlass {
    pub fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("behind glass"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        Self {
            device: device.clone(),
            layout,
            target: None,
        }
    }

    /// The texture for a picture of this size, to draw the depth into.
    pub fn target(
        &mut self,
        (width, height): (u32, u32),
        format: wgpu::TextureFormat,
    ) -> &wgpu::TextureView {
        let fits = |view: &wgpu::TextureView| {
            (view.texture().width(), view.texture().height()) == (width, height)
        };
        if self.target.as_ref().is_some_and(|(view, _)| !fits(view)) {
            self.target = None;
        }
        let (view, _) = self.target.get_or_insert_with(|| {
            let view = self
                .device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("behind glass"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("behind glass"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            });
            (view, group)
        });
        view
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The bind group for `see_through` in the shaders, once there is a picture.
    pub fn group(&self) -> Option<&wgpu::BindGroup> {
        self.target.as_ref().map(|(_, group)| group)
    }
}
