//! The outline of glowing entities (`1.21.11-shots-glow`). What such an entity pushes is copied
//! into a mesh of its own, drawn in its outline's colour into a mask that nothing of the world
//! hides, and the rim of that mask is smeared and laid over the frame.
//!
//! How the smear works is read off the recorded pixels: the colour is the mean of a cross of five
//! pixels, then of five across and of five down. The cover is one next to a rim and spreads by the
//! same steps, half as thick with each and never over one. This gives every pixel of a cube, a
//! cobweb, glass and armour stands from 6 to 40 blocks away within one of 255.

use super::{Batch, EntitiesV774, EntityMeshV774, EntityVertex, MobQuad, SOLID_ALPHA, sheet_uv};
use crate::deferred::Deferred;

pub const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How many vertices and indices a batch had.
type Mark = [usize; 2];

#[derive(Debug, Default)]
pub(super) struct GlowMesh {
    color: Option<[f32; 3]>,
    /// What is pushed is a block, seen from the front of its faces only.
    block: bool,
    /// Where the entity's share of the bodies, the worn things and the translucent faces starts.
    from: [Mark; 3],
    pub(super) vertices: Vec<EntityVertex>,
    pub(super) indices: Vec<u32>,
}

impl GlowMesh {
    pub(super) fn clear(&mut self) {
        self.color = None;
        self.block = false;
        self.vertices.clear();
        self.indices.clear();
    }

    pub(super) fn toggle_worn(&mut self) {
        self.from.swap(0, 1);
    }

    fn copy(&mut self, color: [f32; 3], from: Mark, vertices: &[EntityVertex], indices: &[u32]) {
        let base = self.vertices.len() as u32;
        let first = from[0] as u32;
        let block = self.block;
        self.vertices
            .extend(vertices[from[0]..].iter().map(|vertex| {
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
                    ..*vertex
                }
            }));
        self.indices
            .extend(indices[from[1]..].iter().map(|index| index - first + base));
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
            let batches = [
                (&self.vertices, &self.indices),
                (&self.worn_vertices, &self.worn_indices),
                (&self.translucent_vertices, &self.translucent_indices),
            ];
            for (from, (vertices, indices)) in self.glow.from.into_iter().zip(batches) {
                self.glow.copy(color, from, vertices, indices);
            }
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
            [self.vertices.len(), self.indices.len()],
            [self.worn_vertices.len(), self.worn_indices.len()],
            [
                self.translucent_vertices.len(),
                self.translucent_indices.len(),
            ],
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
        for quad in quads {
            if quad.overlay != overlay || !quad.corners.iter().all(|c| c.is_finite()) {
                continue;
            }
            let base = self.glow.vertices.len() as u32;
            for (corner, uv) in quad.corners.iter().zip(quad.uvs) {
                self.glow.vertices.push(EntityVertex {
                    pos: corner.to_array(),
                    uv: sheet_uv(slot, tex_size, uv),
                    color: outline_color(color, CUT_OUT),
                    hurt: [0; 4],
                });
            }
            self.glow
                .indices
                .extend([0, 3, 2, 0, 2, 1].map(|corner| base + corner));
        }
    }
}

/// The passes from the mask to the frame.
pub(crate) struct GlowOutline {
    pipelines: Deferred<[wgpu::RenderPipeline; 3]>,
    layout: wgpu::BindGroupLayout,
    targets: Option<Targets>,
}

struct Targets {
    size: (u32, u32),
    /// The mask, its rim, and the rim smeared across, each with the way to read it.
    steps: [(wgpu::TextureView, wgpu::BindGroup); 3],
}

impl GlowOutline {
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glow outline"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let device = device.clone();
        let pipelines = Deferred::after_first_frame(move || {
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
                    layout: Some(&pipeline_layout),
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
        });
        Self {
            pipelines,
            layout,
            targets: None,
        }
    }

    /// Drops the mask of the last glowing entity.
    pub fn rest(&mut self) {
        self.targets = None;
    }

    pub fn prepare(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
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
                layout: &self.layout,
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
    }

    /// Lays the outlines over `frame`. `depth` has the frame's size and is overwritten.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        entities: &EntitiesV774,
        frame: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        let Some(targets) = &self.targets else {
            return;
        };
        let [mask, rim, across] = &targets.steps;
        let mut pass = begin(encoder, &mask.0, Some(depth), true);
        entities.draw_glowing(&mut pass);
        drop(pass);
        let steps = [
            (&mask.1, &rim.0, true),
            (&rim.1, &across.0, true),
            (&across.1, frame, false),
        ];
        for (pipeline, (source, target, fresh)) in self.pipelines.iter().zip(steps) {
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
        self.glowing.index_count > 0
    }

    fn draw_glowing(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_pipeline(&self.pipelines.glowing);
        self.glowing.draw(pass);
    }
}

impl GlowMesh {
    pub(super) fn batch(&self, arena: &mut crate::frame_arena::FrameArena) -> Batch {
        let mut batch = Batch::EMPTY;
        batch.prepare(arena, &self.vertices, &self.indices);
        batch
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
        let corners = mesh.glow.indices.chunks(6).map(|face| face[0] as usize);
        corners
            .map(|corner| &mesh.glow.vertices[corner])
            .map(|vertex| (vertex.pos[0], vertex.color))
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
        assert!(mesh.glow.indices.is_empty());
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
