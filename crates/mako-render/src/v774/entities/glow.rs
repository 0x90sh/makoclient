//! The outline of glowing entities (`1.21.11-shots-glow`). What such an entity pushes is copied
//! into a mesh of its own, drawn in its outline's colour into a mask that nothing of the world
//! hides, and the rim of that mask is smeared and laid over the frame.
//!
//! How the smear works is read off the recorded pixels: the colour is the mean of a cross of five
//! pixels, then of five across and of five down. The cover is one next to a rim and spreads by the
//! same steps, half as thick with each and never over one. This gives every pixel of a cube, a
//! cobweb, glass and armour stands from 6 to 40 blocks away within one of 255.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{
    EntitiesV774, EntityMeshV774, EntityVertex, MobQuad, QUAD_LAYOUT, SOLID_ALPHA, quad_vertices,
    shader_source, sheet_cell,
};
use crate::deferred::Deferred;

pub const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[derive(Debug, Default)]
pub(super) struct GlowMesh {
    color: Option<[f32; 3]>,
    /// What is pushed is a block, seen from the front of its faces only.
    block: bool,
    /// How many quads of the bodies, the worn things and the translucent faces are not the
    /// entity's.
    from: [usize; 3],
    /// Four a quad, like those of the other batches.
    pub(super) vertices: Vec<EntityVertex>,
}

impl GlowMesh {
    pub(super) fn clear(&mut self) {
        self.color = None;
        self.block = false;
        self.vertices.clear();
    }

    pub(super) fn toggle_worn(&mut self) {
        self.from.swap(0, 1);
    }

    fn copy(&mut self, color: [f32; 3], vertices: impl Iterator<Item = EntityVertex>) {
        let block = self.block;
        self.vertices.extend(vertices.map(|vertex| {
            let kind = if vertex.color[3] == SOLID_ALPHA {
                SOLID_ALPHA
            } else if block {
                FRONT_ONLY
            } else {
                CUT_OUT
            };
            EntityVertex {
                color: outline_color(color, kind),
                hurt: [0; 4],
                ..vertex
            }
        }));
    }
}

/// The vertex alpha of a face with the holes of its texture, and of one that is also seen from its
/// front only.
const CUT_OUT: f32 = 1.0;
const FRONT_ONLY: f32 = 0.0;

fn outline_color([r, g, b]: [f32; 3], kind: f32) -> [f32; 4] {
    [r, g, b, kind]
}

impl EntityMeshV774 {
    pub fn has_outline(&self) -> bool {
        self.glow.color.is_some()
    }

    /// What is pushed from now on has an outline of the colour `rgb`, or none.
    pub fn set_outline(&mut self, rgb: Option<u32>) {
        if let Some(color) = self.glow.color {
            let [bodies, worn, translucent] = self.glow.from;
            self.glow.copy(color, self.opaque.vertices_after(bodies));
            self.glow.copy(color, self.worn.vertices_after(worn));
            let translucent = &self.translucent_vertices[translucent * 4..];
            self.glow.copy(color, translucent.iter().copied());
        }
        self.glow.color =
            rgb.map(|rgb| [16, 8, 0].map(|shift| f32::from((rgb >> shift) as u8) / 255.0));
        self.mark_outline();
    }

    fn mark_outline(&mut self) {
        if self.glow.color.is_none() {
            return;
        }
        self.glow.from = [
            self.opaque.quad_count(),
            self.worn.quad_count(),
            self.translucent_vertices.len() / 4,
        ];
    }

    /// Pushes something the outline leaves out: a shadow, flames.
    pub fn without_outline(&mut self, push: impl FnOnce(&mut Self)) {
        let color = self.glow.color;
        self.set_outline(None);
        push(self);
        self.glow.color = color;
        self.mark_outline();
    }

    /// Pushes a block: through its holes the outline does not see the back of its other faces.
    pub fn with_block_outline(&mut self, push: impl FnOnce(&mut Self)) {
        self.without_outline(|mesh| mesh.glow.block = true);
        push(self);
        self.without_outline(|mesh| mesh.glow.block = false);
    }

    /// A body that is not drawn but still has its outline: an invisible entity's. `overlay`: the
    /// faces of the model's outer layer, else those of the body.
    pub fn push_outline_only(
        &mut self,
        quads: &[MobQuad],
        overlay: bool,
        slot: u16,
        tex_size: [u32; 2],
    ) {
        let Some(color) = self.glow.color else {
            return;
        };
        let cell = sheet_cell(slot, tex_size);
        let colors = [outline_color(color, CUT_OUT); 4];
        self.glow.vertices.extend(
            quads
                .iter()
                .filter(|quad| quad.overlay == overlay)
                .filter_map(|quad| quad_vertices(quad, cell, colors, [0; 4]))
                .flatten(),
        );
    }
}

/// The passes from the mask to the frame.
pub(crate) struct GlowOutline {
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    built: Option<Built>,
    targets: Option<Targets>,
}

/// What the passes need. It is built when something glows for the first time, which never happens
/// on 1.8.9.
struct Built {
    layout: wgpu::BindGroupLayout,
    pipelines: Deferred<Pipelines>,
    ready: Arc<AtomicBool>,
}

struct Pipelines {
    mask: wgpu::RenderPipeline,
    steps: [wgpu::RenderPipeline; 3],
}

struct Targets {
    size: (u32, u32),
    /// The mask, its rim, and the rim smeared across, each with the way to read it.
    steps: [(wgpu::TextureView, wgpu::BindGroup); 3],
}

impl Built {
    fn new(
        device: &wgpu::Device,
        entities: &EntitiesV774,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glow outline"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let [mask_layout, step_layout] = [&entities.layout, &layout].map(|layout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("glow outline"),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            })
        });
        let device = device.clone();
        let ready = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&ready);
        let pipelines = Deferred::now(move || {
            let pipelines = Pipelines {
                mask: mask_pipeline(&device, &mask_layout, depth_format),
                steps: step_pipelines(&device, &step_layout, color_format),
            };
            done.store(true, Ordering::Release);
            pipelines
        });
        Self {
            layout,
            pipelines,
            ready,
        }
    }
}

fn mask_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    depth_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("v774 entities"),
        source: wgpu::ShaderSource::Wgsl(shader_source().into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glow mask"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_quad"),
            compilation_options: Default::default(),
            buffers: &[Some(QUAD_LAYOUT)],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_glowing"),
            compilation_options: Default::default(),
            targets: &[Some(MASK_FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn step_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    color_format: wgpu::TextureFormat,
) -> [wgpu::RenderPipeline; 3] {
    let shader = device.create_shader_module(wgpu::include_wgsl!("glow.wgsl"));
    let keep_alpha = wgpu::BlendState {
        color: wgpu::BlendState::ALPHA_BLENDING.color,
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    };
    [
        ("fs_rim", MASK_FORMAT, None),
        ("fs_across", MASK_FORMAT, None),
        ("fs_down", color_format, Some(keep_alpha)),
    ]
    .map(|(fragment, format, blend)| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glow outline"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    })
}

impl GlowOutline {
    pub fn new(color_format: wgpu::TextureFormat, depth_format: wgpu::TextureFormat) -> Self {
        Self {
            color_format,
            depth_format,
            built: None,
            targets: None,
        }
    }

    /// Drops the mask of the last glowing entity.
    pub fn rest(&mut self) {
        self.targets = None;
    }

    /// Whether this frame has the outline. The first time something glows its pipelines are built in
    /// the background and the outline comes a few frames later, unless the frame has to `wait` for
    /// it because it is saved as a picture.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        entities: &EntitiesV774,
        size: (u32, u32),
        wait: bool,
    ) -> bool {
        let formats = (self.color_format, self.depth_format);
        let built = self
            .built
            .get_or_insert_with(|| Built::new(device, entities, formats.0, formats.1));
        if !wait && !built.ready.load(Ordering::Acquire) {
            return false;
        }
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return true;
        }
        let step = |label| {
            let view = device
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
                    format: MASK_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let read = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &built.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            });
            (view, read)
        };
        self.targets = Some(Targets {
            size,
            steps: ["glow mask", "glow rim", "glow across"].map(step),
        });
        true
    }

    /// Lays the outlines over `frame`. `depth` has the frame's size and is overwritten.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        entities: &EntitiesV774,
        frame: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        let (Some(targets), Some(built)) = (&self.targets, &self.built) else {
            return;
        };
        let pipelines = &*built.pipelines;
        let [mask, rim, across] = &targets.steps;
        let mut pass = begin(encoder, &mask.0, Some(depth), true);
        entities.draw_glowing(&mut pass, &pipelines.mask);
        drop(pass);
        let steps = [
            (&mask.1, &rim.0, true),
            (&rim.1, &across.0, true),
            (&across.1, frame, false),
        ];
        for (pipeline, (source, target, fresh)) in pipelines.steps.iter().zip(steps) {
            let mut pass = begin(encoder, target, None, fresh);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, source, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn begin<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    depth: Option<&wgpu::TextureView>,
    fresh: bool,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("glow outline"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: if fresh {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

impl EntitiesV774 {
    pub(crate) fn has_glowing(&self) -> bool {
        self.glowing.quads > 0
    }

    fn draw_glowing(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline) {
        self.begin(pass, &self.bind_groups().world);
        pass.set_pipeline(pipeline);
        self.glowing.draw(pass);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn quad(x: f32, translucent: bool) -> MobQuad {
        MobQuad {
            corners: [Vec3::ZERO, Vec3::X, Vec3::ONE, Vec3::Y].map(|c| c + Vec3::X * x),
            uvs: [[0.0; 2]; 4],
            normal: Vec3::Y,
            part: "body",
            overlay: false,
            translucent,
        }
    }

    fn push(mesh: &mut EntityMeshV774, x: f32, translucent: bool) {
        mesh.push(&[quad(x, translucent)], false, 0, [64, 64], 1.0, true);
    }

    fn outlined(mesh: &EntityMeshV774) -> Vec<(f32, [f32; 4])> {
        let faces = mesh.glow.vertices.as_chunks::<4>().0;
        faces
            .iter()
            .map(|face| (face[0].pos[0], face[0].color))
            .collect()
    }

    #[test]
    fn only_glowing_entities_are_copied_each_in_its_colour() {
        let mut mesh = EntityMeshV774::default();
        push(&mut mesh, 0.0, false);
        mesh.set_outline(Some(0xff0000));
        push(&mut mesh, 1.0, false);
        push(&mut mesh, 2.0, true);
        mesh.toggle_worn();
        push(&mut mesh, 3.0, false);
        mesh.toggle_worn();
        mesh.without_outline(|mesh| push(mesh, 4.0, false));
        mesh.push_outline_only(&[quad(5.0, true)], false, 0, [64, 64]);
        mesh.push_outline_only(&[quad(5.5, false)], true, 0, [64, 64]);
        mesh.set_outline(Some(0x0000ff));
        mesh.with_block_outline(|mesh| push(mesh, 6.0, false));
        mesh.set_outline(None);
        push(&mut mesh, 7.0, false);
        let red = [1.0, 0.0, 0.0, 1.0];
        let blue = [0.0, 0.0, 1.0, FRONT_ONLY];
        assert_eq!(
            outlined(&mesh),
            [(1.0, red), (3.0, red), (2.0, red), (5.0, red), (6.0, blue)]
        );
        assert_eq!(mesh.quad_count(), 7);
        mesh.clear();
        assert!(mesh.glow.vertices.is_empty());
    }

    /// 1.8.9 never gets here: nothing of it glows.
    #[test]
    fn the_pipelines_are_built_when_something_glows_for_the_first_time() {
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
        let (device, _) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        // Background builds are skipped once the last renderer of the process, here one of another
        // test, is gone.
        crate::deferred::renderer_opened(wgpu::Backend::Noop);
        let color = wgpu::TextureFormat::Bgra8Unorm;
        let depth = wgpu::TextureFormat::Depth32Float;
        let uniforms = crate::frame_uniforms::FrameUniforms::new(&device);
        let entities = EntitiesV774::new(&device, &uniforms, color, depth);
        let mut outline = GlowOutline::new(color, depth);
        outline.rest();
        assert!(outline.built.is_none());
        let start = std::time::Instant::now();
        while !outline.prepare(&device, &entities, (64, 32), false) {
            assert!(outline.targets.is_none());
            // Other tests may keep the threads that build busy for a while.
            assert!(start.elapsed().as_secs() < 300, "never ready");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(outline.targets.is_some());
        let mut picture = GlowOutline::new(color, depth);
        assert!(picture.prepare(&device, &entities, (64, 32), true));
        crate::deferred::renderer_closed();
    }

    #[test]
    fn a_mesh_of_nothing_glowing_holds_no_outline() {
        let mut mesh = EntityMeshV774::default();
        for x in 0..50 {
            mesh.set_outline(None);
            push(&mut mesh, x as f32, false);
        }
        assert_eq!(mesh.glow.vertices.capacity(), 0);
    }
}
