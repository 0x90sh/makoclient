//! Draws the render-scale image as the first thing of the interface pass. A pass of its own would
//! store the full-size picture and load it again right after, which costs a tile-based GPU the
//! bandwidth the lower render scale is meant to save.

use crate::deferred::Deferred;

struct Pipelines {
    plain: wgpu::RenderPipeline,
    in_depth_pass: wgpu::RenderPipeline,
}

pub(crate) struct Upscaler {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipelines: Deferred<Pipelines>,
    source: Option<wgpu::BindGroup>,
}

impl Upscaler {
    pub fn new(
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("upscale"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("upscale"),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("upscale"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = {
            let device = device.clone();
            Deferred::now(move || {
                let shader = device.create_shader_module(wgpu::include_wgsl!("render_scale.wgsl"));
                let pipeline = |depth_stencil: Option<wgpu::DepthStencilState>| {
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("upscale"),
                        layout: Some(&pipeline_layout),
                        vertex: wgpu::VertexState {
                            module: &shader,
                            entry_point: Some("fullscreen"),
                            compilation_options: Default::default(),
                            buffers: &[],
                        },
                        primitive: Default::default(),
                        depth_stencil,
                        multisample: Default::default(),
                        fragment: Some(wgpu::FragmentState {
                            module: &shader,
                            entry_point: Some("upscale"),
                            compilation_options: Default::default(),
                            targets: &[Some(color_format.into())],
                        }),
                        multiview_mask: None,
                        cache: None,
                    })
                };
                Pipelines {
                    plain: pipeline(None),
                    in_depth_pass: pipeline(Some(wgpu::DepthStencilState {
                        format: depth_format,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::Always),
                        stencil: Default::default(),
                        bias: Default::default(),
                    })),
                }
            })
        };
        Self {
            layout,
            sampler,
            pipelines,
            source: None,
        }
    }

    pub fn set_source(&mut self, device: &wgpu::Device, view: &wgpu::TextureView) {
        self.source = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("upscale"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        }));
    }

    /// Lets go of the image, so its memory is freed.
    pub fn clear_source(&mut self) {
        self.source = None;
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, in_depth_pass: bool) {
        let Some(source) = &self.source else {
            return;
        };
        pass.set_pipeline(if in_depth_pass {
            &self.pipelines.in_depth_pass
        } else {
            &self.pipelines.plain
        });
        pass.set_bind_group(0, source, &[]);
        pass.draw(0..3, 0..1);
    }
}
