//! The wall of the world border.
//!
//! Colours, strength, reach and the way the texture lies are measured in the black void under the
//! world, with a white texture and one that shows its own coordinates (`1.21.11-shots-border2` and
//! `-border3`, oracle runs 52213609028 and 52213642815): the strength fits to one level of 255 at
//! render distances of 8, 12 and 16 chunks.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, IVec3, Mat4};
use mako_assets::Image;

use crate::deferred::Deferred;

/// The colours of a border that stands, shrinks and grows.
pub const STANDS: [u8; 3] = [32, 160, 255];
pub const SHRINKS: [u8; 3] = [255, 48, 48];
pub const GROWS: [u8; 3] = [64, 255, 128];
/// Blocks a tile of the texture covers, and the seconds in which it moves by one.
const TILE: f64 = 2.0;
const SCROLL_SECONDS: f64 = 3.0;
/// How many tiles the texture lies further down than sideways: 0.19 in 74 pictures of two runs, with
/// the eye between -108 and 192, at 8, 12 and 16 chunks.
const DOWN: f64 = 0.192;
/// How far the wall goes up and down from the eye. In the real client it goes on for more than
/// 1700 blocks.
const HEIGHT: f64 = 2048.0;

/// Where two walls meet, the one behind shines through the one in front for three pixels, however
/// steep they are (`06_small-out90` and `-tiny` in `1.21.11-shots-border3`): a depth offset by the
/// slope.
const NEARER: f32 = -3.0;

const WALLS: usize = 4;
const CORNERS: usize = 6;

/// The border as it is drawn in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderView {
    /// The smallest x and z and the largest x and z inside.
    pub edges: [f64; 4],
    pub color: [u8; 3],
    /// The render distance in blocks.
    pub reach: f64,
    /// The time the texture moves with.
    pub seconds: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
struct Vertex {
    at: [f32; 3],
    uv: [f32; 2],
}

impl BorderView {
    /// How far the nearest edge is from the eye, negative outside.
    fn distance(&self, eye: DVec3) -> f64 {
        let [min_x, min_z, max_x, max_z] = self.edges;
        (eye.x - min_x)
            .min(max_x - eye.x)
            .min(eye.z - min_z)
            .min(max_z - eye.z)
    }

    /// The strength of all walls, which is that of the nearest one.
    fn strength(&self, eye: DVec3) -> f32 {
        let near = 1.0 - self.distance(eye).max(0.0) / self.reach;
        near.clamp(0.0, 1.0).powi(4) as f32
    }

    /// The walls near `eye`, seen from the block `origin`, those the eye is outside of first: they
    /// hide the others. The texture runs around the border without a seam at the corners.
    fn walls(&self, eye: DVec3, origin: IVec3) -> [Option<[Vertex; CORNERS]>; WALLS] {
        let [min_x, min_z, max_x, max_z] = self.edges;
        let mut sides = [
            (true, min_x, eye.x - min_x, false),
            (false, max_z, max_z - eye.z, false),
            (true, max_x, max_x - eye.x, true),
            (false, min_z, eye.z - min_z, true),
        ];
        sides.sort_by_key(|&(_, _, distance, _)| distance >= 0.0);
        let origin = origin.as_dvec3();
        let moved = (self.seconds / SCROLL_SECONDS).rem_euclid(1.0);
        let [low, high] = [eye.y - HEIGHT, eye.y + HEIGHT];
        let bottom = (moved + DOWN - low / TILE).rem_euclid(1.0);
        let top = bottom - (high - low) / TILE;
        sides.map(|(along_z, at, distance, back)| {
            let (eye, first, last) = if along_z {
                (eye.z, min_z, max_z)
            } else {
                (eye.x, min_x, max_x)
            };
            let from = first.max((eye - self.reach).floor());
            let to = last.min((eye + self.reach).ceil());
            // Also turns away what is no number.
            if !(distance.abs() < self.reach && from < to) {
                return None;
            }
            // The texture begins at one end of the wall, half a tile further when the low end is in
            // an odd block. So it stays in place while the eye moves, and jumps by half a tile when
            // the corners of a moving border pass a block (`06_small-moving4` and `-moving5` in
            // `1.21.11-shots-border3`).
            let begins = if back { to } else { from };
            let moved = moved + 0.5 * from.floor().rem_euclid(2.0);
            let corner = |along: f64, up: bool| {
                let (y, v) = if up { (high, top) } else { (low, bottom) };
                let (x, z) = if along_z { (at, along) } else { (along, at) };
                Vertex {
                    at: (DVec3::new(x, y, z) - origin).as_vec3().to_array(),
                    uv: [((along - begins).abs() / TILE + moved) as f32, v as f32],
                }
            };
            let [a, b, c, d] = [
                corner(from, false),
                corner(to, false),
                corner(to, true),
                corner(from, true),
            ];
            Some([a, b, c, a, c, d])
        })
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Uniform {
    view_proj: [[f32; 4]; 4],
    color: [f32; 4],
}

/// Draws the walls over what is behind them. They hide what is drawn later and further away.
pub struct BorderRenderer {
    queue: wgpu::Queue,
    uniform: wgpu::Buffer,
    vertices: wgpu::Buffer,
    group: wgpu::BindGroup,
    pipeline: Deferred<wgpu::RenderPipeline>,
    shown: u32,
}

impl BorderRenderer {
    /// `None` when `forcefield.png` is no picture.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        picture: &Image,
    ) -> Option<Self> {
        let texture = super::starfield::picture(device, queue, picture)?;
        let buffer = |size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("world border"),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let uniform = buffer(std::mem::size_of::<Uniform>(), wgpu::BufferUsages::UNIFORM);
        let vertices = buffer(
            WALLS * CORNERS * std::mem::size_of::<Vertex>(),
            wgpu::BufferUsages::VERTEX,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("world border"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("world border"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world border"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&texture),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world border"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let device = device.clone();
        let pipeline = Deferred::now(move || {
            let shader = device.create_shader_module(wgpu::include_wgsl!("border.wgsl"));
            let add = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("world border"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2],
                    })],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState {
                        slope_scale: NEARER,
                        ..Default::default()
                    },
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState {
                            color: add,
                            alpha: add,
                        }),
                        write_mask: wgpu::ColorWrites::COLOR,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        });
        Some(Self {
            queue: queue.clone(),
            uniform,
            vertices,
            group,
            pipeline,
            shown: 0,
        })
    }

    /// The border of this frame; `None` where there is none to be seen.
    pub fn prepare(
        &mut self,
        view_proj: &Mat4,
        eye: DVec3,
        origin: IVec3,
        border: Option<&BorderView>,
    ) {
        self.shown = 0;
        let Some(border) = border else {
            return;
        };
        let strength = border.strength(eye);
        if strength <= 0.0 {
            return;
        }
        let mut vertices = [Vertex::zeroed(); WALLS * CORNERS];
        let mut count = 0;
        for wall in border.walls(eye, origin).into_iter().flatten() {
            vertices[count..count + CORNERS].copy_from_slice(&wall);
            count += CORNERS;
        }
        if count == 0 {
            return;
        }
        let [r, g, b] = border.color.map(|c| f32::from(c) / 255.0 * strength);
        let uniform = Uniform {
            view_proj: view_proj.to_cols_array_2d(),
            color: [r, g, b, 0.0],
        };
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        self.queue
            .write_buffer(&self.vertices, 0, bytemuck::cast_slice(&vertices[..count]));
        self.shown = count as u32;
    }

    pub fn is_shown(&self) -> bool {
        self.shown > 0
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.shown == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.draw(0..self.shown, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn border(edges: [f64; 4], chunks: f64) -> BorderView {
        BorderView {
            edges,
            color: STANDS,
            reach: chunks * 16.0,
            seconds: 0.0,
        }
    }

    const FAR: f64 = 1.0e7;

    #[test]
    fn the_wall_is_as_strong_as_the_real_one() {
        // Blue in the black void with a white texture, at a distance and a render distance.
        for (distance, chunks, recorded) in [
            (0.75, 12.0, 251.0),
            (6.5, 12.0, 222.0),
            (32.5, 12.0, 121.0),
            (96.5, 12.0, 16.0),
            (160.5, 12.0, 0.0),
            (200.0, 12.0, 0.0),
            (-31.5, 12.0, 255.0),
            (16.5, 8.0, 147.0),
            (64.5, 8.0, 15.0),
            (16.5, 16.0, 195.0),
            (128.5, 16.0, 16.0),
        ] {
            let border = border([-FAR, -FAR, 40.5, FAR], chunks);
            let blue = 255.0 * border.strength(DVec3::new(40.5 - distance, 0.0, 0.0));
            assert!((blue - recorded).abs() < 1.0, "{distance} {chunks}: {blue}");
        }
    }

    #[test]
    fn a_second_wall_is_as_strong_as_the_nearest_and_ends_at_the_corner() {
        let border = border([-FAR, -FAR, 40.5, 20.5], 12.0);
        let eye = DVec3::new(0.5, -108.38, 0.5);
        // Recorded: 164 of 255 on both walls, 20 and 40 blocks away.
        assert!((255.0 * border.strength(eye) - 164.0).abs() < 1.0);
        let walls = border.walls(eye, IVec3::ZERO);
        assert_eq!(walls.map(|wall| wall.is_some()), [false, true, true, false]);
        let south = walls[1].unwrap();
        assert_eq!((south[0].at[0], south[1].at[0]), (-192.0, 40.5));
        assert!(south.iter().all(|corner| corner.at[2] == 20.5));
    }

    #[test]
    fn the_texture_stays_in_place_while_the_eye_moves_and_turns_the_corners() {
        let place = |border: &BorderView, eye: f64, wall: usize, along: f64| {
            let corners = border.walls(DVec3::new(eye, 64.0, eye), IVec3::ZERO)[wall].unwrap();
            let axis = if wall.is_multiple_of(2) { 2 } else { 0 };
            let [a, b] =
                [corners[0], corners[1]].map(|c| (f64::from(c.at[axis]), f64::from(c.uv[0])));
            let u = a.1 + (along - a.0) / (b.0 - a.0) * (b.1 - a.1);
            (u + 1.0e-3).rem_euclid(1.0) - 1.0e-3
        };
        let far = border([-100.0, -FAR, FAR, FAR], 12.0);
        let first = place(&far, 0.0, 0, 10.5);
        for eye in [0.3, 1.0, 1.7, 5.9] {
            assert!((place(&far, eye, 0, 10.5) - first).abs() < 1.0e-3, "{eye}");
        }
        // Recorded while a border shrank around the player.
        for (low, high, recorded) in [(-7.045, 8.045, 0.0), (-6.945, 7.945, 0.5)] {
            let small = border([low, low, high, high], 12.0);
            for (wall, corner) in [(0, low), (1, low), (2, high), (3, high)] {
                let u = place(&small, 0.5, wall, corner);
                assert!((u - recorded).abs() < 1.0e-3, "{low} {wall}: {u}");
            }
        }
    }

    #[test]
    fn from_outside_the_near_wall_comes_first_and_ends_at_the_reach() {
        let small = border([-8.0, -8.0, 8.0, 8.0], 12.0);
        let first = |eye: f64| {
            let walls = small.walls(DVec3::new(eye, 64.0, 0.0), IVec3::ZERO);
            walls.into_iter().flatten().next().map(|wall| wall[0].at[0])
        };
        assert_eq!(first(68.0), Some(8.0));
        assert_eq!(first(-68.0), Some(-8.0));
        let wall = border([-FAR, -FAR, 0.0, FAR], 12.0);
        let seen = |eye: f64| wall.walls(DVec3::new(eye, 64.0, 0.0), IVec3::ZERO)[0].is_some();
        // Recorded: full strength up to 191.25 blocks outside, nothing at 193.25.
        assert!(seen(191.25) && !seen(193.25));
    }

    #[test]
    fn a_border_that_is_no_number_or_empty_has_no_walls() {
        for edges in [[f64::NAN; 4], [0.0; 4], [5.0, 5.0, -5.0, -5.0]] {
            let border = border(edges, 12.0);
            let walls = border.walls(DVec3::ZERO, IVec3::ZERO);
            assert!(walls.iter().all(Option::is_none), "{edges:?}");
        }
    }
}
