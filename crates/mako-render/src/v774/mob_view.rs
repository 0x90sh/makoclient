//! The views of a spectator through a creeper, a spider or an enderman: the finished picture of the
//! world, without the HUD, goes through `mob_view.wgsl`.

/// Whose eyes the picture is seen through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobEyes {
    Creeper,
    /// The cave spider sees the same.
    Spider,
    Enderman,
}

impl MobEyes {
    /// `None` for all others, whose view is the usual one.
    pub fn of(entity: &str) -> Option<Self> {
        match entity.strip_prefix("minecraft:").unwrap_or(entity) {
            "creeper" => Some(Self::Creeper),
            "spider" | "cave_spider" => Some(Self::Spider),
            "enderman" => Some(Self::Enderman),
            _ => None,
        }
    }
}

struct Pass {
    label: &'static str,
    pipeline: wgpu::RenderPipeline,
    input: wgpu::BindGroup,
    /// `None` draws on the screen.
    output: Option<wgpu::TextureView>,
}

pub(crate) struct MobView {
    /// The world is drawn here.
    pub scene: wgpu::TextureView,
    eyes: MobEyes,
    size: (u32, u32),
    passes: Vec<Pass>,
}

impl MobView {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        eyes: MobEyes,
    ) -> Self {
        let picture = |label| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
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
                .create_view(&Default::default())
        };
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mob view"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(2),
                texture_entry(3),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("mob_view.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mob view"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // The passes that need no blurred pictures get the scene in their place.
        let pass = |label: &'static str,
                    [scene, narrow, wide]: [&wgpu::TextureView; 3],
                    output: Option<&wgpu::TextureView>| Pass {
            label,
            pipeline: device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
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
                    entry_point: Some(label),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            }),
            input: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(scene),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(narrow),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(wide),
                    },
                ],
            }),
            output: output.cloned(),
        };
        let scene = picture("mob view scene");
        let plain = [&scene; 3];
        let passes = match eyes {
            MobEyes::Creeper => vec![pass("creeper", plain, None)],
            MobEyes::Enderman => vec![pass("enderman", plain, None)],
            MobEyes::Spider => {
                let half = picture("mob view half blurred");
                let (narrow, wide) = (
                    picture("mob view narrow blur"),
                    picture("mob view wide blur"),
                );
                vec![
                    pass("narrow_across", plain, Some(&half)),
                    pass("narrow_down", [&half; 3], Some(&narrow)),
                    pass("wide_across", plain, Some(&half)),
                    pass("wide_down", [&half; 3], Some(&wide)),
                    pass("spider", [&scene, &narrow, &wide], None),
                ]
            }
        };
        Self {
            scene,
            eyes,
            size,
            passes,
        }
    }

    pub fn is_for(&self, eyes: Option<MobEyes>, size: (u32, u32)) -> bool {
        (Some(self.eyes), self.size) == (eyes, size)
    }

    pub fn draw(&self, encoder: &mut wgpu::CommandEncoder, screen: &wgpu::TextureView) {
        for pass in &self.passes {
            let mut drawing = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(pass.label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: pass.output.as_ref().unwrap_or(screen),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            drawing.set_pipeline(&pass.pipeline);
            drawing.set_bind_group(0, &pass.input, &[]);
            drawing.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_three_kinds_of_mobs_see_differently() {
        for (entity, eyes) in [
            ("minecraft:creeper", Some(MobEyes::Creeper)),
            ("minecraft:spider", Some(MobEyes::Spider)),
            ("minecraft:cave_spider", Some(MobEyes::Spider)),
            ("minecraft:enderman", Some(MobEyes::Enderman)),
            ("minecraft:cow", None),
            ("minecraft:player", None),
        ] {
            assert_eq!(MobEyes::of(entity), eyes, "{entity}");
        }
    }
}
