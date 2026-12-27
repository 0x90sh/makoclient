pub const MIN_PERCENT: u8 = 50;
pub const FULL_PERCENT: u8 = 100;

pub fn clamp_percent(percent: u8) -> u8 {
    percent.clamp(MIN_PERCENT, FULL_PERCENT)
}

pub fn scaled_size(size: (u32, u32), percent: u8) -> (u32, u32) {
    let percent = u64::from(clamp_percent(percent));
    let scale = |side: u32| ((u64::from(side) * percent + 50) / 100).max(1) as u32;
    (scale(size.0), scale(size.1))
}

/// The part of the render scale that does not depend on the window size. Keep one across resizes:
/// building it compiles a shader.
#[derive(Clone)]
pub(crate) struct UpscalePipeline {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
}

pub(crate) struct ScaledScene {
    pub color: wgpu::TextureView,
    pub depth: wgpu::TextureView,
    size: (u32, u32),
    input: wgpu::BindGroup,
    pipeline: UpscalePipeline,
}

impl UpscalePipeline {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render scale"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("render_scale.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("render scale"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("render scale"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("upscale"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            format,
            layout,
            sampler,
            pipeline,
        }
    }
}

impl ScaledScene {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        depth: wgpu::TextureView,
    ) -> Self {
        Self::with_pipeline(device, &UpscalePipeline::new(device, format), size, depth)
    }

    /// [`Self::new`] with a pipeline from before, which only makes the texture.
    pub fn with_pipeline(
        device: &wgpu::Device,
        pipeline: &UpscalePipeline,
        size: (u32, u32),
        depth: wgpu::TextureView,
    ) -> Self {
        let color = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("render scale scene"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: pipeline.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let input = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render scale input"),
            layout: &pipeline.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                },
            ],
        });
        Self {
            color,
            depth,
            size,
            input,
            pipeline: pipeline.clone(),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn draw(&self, encoder: &mut wgpu::CommandEncoder, output: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("render scale"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        self.show(&mut pass);
    }

    /// Covers the target with the scaled scene. The pass needs one colour target and no depth, so
    /// it can be the one that draws the HUD on top.
    pub fn show(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline.pipeline);
        pass.set_bind_group(0, &self.input, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_scale_keeps_the_window_size() {
        assert_eq!(scaled_size((1280, 720), 100), (1280, 720));
        assert_eq!(scaled_size((1, 1), 100), (1, 1));
    }

    #[test]
    fn sizes_round_to_the_nearest_pixel() {
        assert_eq!(scaled_size((1280, 720), 50), (640, 360));
        assert_eq!(scaled_size((1920, 1080), 70), (1344, 756));
        assert_eq!(scaled_size((1001, 999), 60), (601, 599));
        assert_eq!(scaled_size((1005, 5), 90), (905, 5));
    }

    #[test]
    fn a_side_never_drops_below_one_pixel() {
        assert_eq!(scaled_size((1, 1), 50), (1, 1));
        assert_eq!(scaled_size((2, 1), 50), (1, 1));
        assert_eq!(scaled_size((1, 100), 50), (1, 50));
        assert_eq!(scaled_size((0, 0), 50), (1, 1));
    }

    #[test]
    fn out_of_range_percentages_are_clamped() {
        assert_eq!(scaled_size((1000, 500), 0), (500, 250));
        assert_eq!(scaled_size((1000, 500), 200), (1000, 500));
        assert_eq!(clamp_percent(10), 50);
        assert_eq!(clamp_percent(75), 75);
    }

    #[test]
    fn large_windows_do_not_overflow() {
        assert_eq!(scaled_size((u32::MAX, u32::MAX), 100), (u32::MAX, u32::MAX));
    }
}
