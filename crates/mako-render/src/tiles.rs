use std::ops::Range;
use std::sync::OnceLock;

use bytemuck::{Pod, Zeroable};
use glam::{IVec3, Mat4};
use mako_assets::{Image, SheetRect, TILE_SHEET_HEIGHT, TILE_SHEET_WIDTH, tile_banner_rect};
use wgpu::util::DeviceExt;

use crate::daylight::FogUniform;
use crate::deferred::Deferred;
use crate::frame_uniforms::{FrameUniforms, Slot, slot_binding};
use crate::queue_gate::GatedQueue;
use crate::tile_mesh::TileVertex;

const VERTEX_SIZE: u64 = std::mem::size_of::<TileVertex>() as u64;
const QUAD_SIZE: u64 = 4 * VERTEX_SIZE;
/// The most quads one draw can hold with 16-bit indices. Index 65,535 stays unused: Metal reads it
/// as the end of a primitive.
const MAX_DRAW_QUADS: u32 = 16_383;
const MIN_INDEX_QUADS: u32 = 256;
const MIN_STREAM_BYTES: u64 = 16 * 1024;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    light: [f32; 4],
    extra: [f32; 4],
    origin: [f32; 4],
}

/// The shared index list, two triangles per quad.
#[derive(Default)]
struct Indices {
    buffer: Option<wgpu::Buffer>,
    quads: u32,
}

fn quad_indices(quads: u32) -> Vec<u16> {
    (0..quads)
        .flat_map(|quad| [0, 1, 2, 0, 2, 3].map(|corner| (quad * 4 + corner) as u16))
        .collect()
}

impl Indices {
    fn reserve(&mut self, device: &wgpu::Device, quads: u32) {
        if quads == 0 || quads.min(MAX_DRAW_QUADS) <= self.quads {
            return;
        }
        let quads = quads
            .min(MAX_DRAW_QUADS)
            .next_power_of_two()
            .clamp(MIN_INDEX_QUADS, MAX_DRAW_QUADS);
        self.buffer = Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tile quad indices"),
                contents: bytemuck::cast_slice(&quad_indices(quads)),
                usage: wgpu::BufferUsages::INDEX,
            }),
        );
        self.quads = quads;
    }
}

/// Splits a run of quads into draws that 16-bit indices can reach: the first quad and how many.
fn draws(run: Range<u32>) -> impl Iterator<Item = (u32, u32)> {
    let end = run.end;
    run.step_by(MAX_DRAW_QUADS as usize)
        .map(move |first| (first, (end - first).min(MAX_DRAW_QUADS)))
}

fn draw_quads(pass: &mut wgpu::RenderPass<'_>, run: Range<u32>) {
    for (first, quads) in draws(run) {
        pass.draw_indexed(0..quads * 6, (first * 4) as i32, 0..1);
    }
}

#[derive(Default)]
struct Stream {
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
    quads: u32,
}

/// The size of the buffer for `len` bytes: the present one while it fits and is not mostly empty.
fn stream_capacity(present: u64, len: u64) -> u64 {
    let roomy = (4 * len).max(2 * MIN_STREAM_BYTES);
    if (len..=roomy).contains(&present) {
        return present;
    }
    (len + len / 4)
        .next_multiple_of(QUAD_SIZE)
        .max(MIN_STREAM_BYTES)
}

impl Stream {
    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &GatedQueue,
        label: &str,
        vertices: &[TileVertex],
    ) {
        self.quads = (vertices.len() / 4) as u32;
        if vertices.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice::<_, u8>(vertices);
        let capacity = stream_capacity(self.capacity, bytes.len() as u64);
        if self.buffer.is_none() || capacity != self.capacity {
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: capacity,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.capacity = capacity;
        }
        if let Some(buffer) = &self.buffer {
            queue.write_buffer(buffer, 0, bytes);
        }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let (Some(buffer), true) = (&self.buffer, self.quads > 0) {
            pass.set_vertex_buffer(0, buffer.slice(..u64::from(self.quads) * QUAD_SIZE));
            draw_quads(pass, 0..self.quads);
        }
    }
}

struct Pipelines {
    opaque: wgpu::RenderPipeline,
    beams: wgpu::RenderPipeline,
}

struct Sheet {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

pub struct TileRenderer {
    device: wgpu::Device,
    layout: wgpu::BindGroupLayout,
    pipelines: Deferred<Pipelines>,
    /// Made with the first picture, so a game that draws its block entities elsewhere (1.21.11)
    /// does not pay for these 9 MB.
    sheet: OnceLock<Sheet>,
    uniforms: wgpu::Buffer,
    fog: wgpu::Buffer,
    indices: Indices,
    statics: Stream,
    dynamics: Stream,
    beams: Stream,
    /// The integer block all tile vertices are relative to (`StaticMesh::origin`).
    origin: IVec3,
}

impl TileRenderer {
    pub fn new(
        device: &wgpu::Device,
        uniforms: &FrameUniforms,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let fog = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tile fog"),
            size: std::mem::size_of::<FogUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_entry = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tile entities"),
            entries: &[
                uniform_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform_entry(3, wgpu::ShaderStages::VERTEX_FRAGMENT),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tile entities"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = {
            let device = device.clone();
            Deferred::after_first_frame(move || {
                let shader = device.create_shader_module(wgpu::include_wgsl!("tiles.wgsl"));
                let make = |label, vertex, fragment, blend, depth_write| {
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(&pipeline_layout),
                        vertex: wgpu::VertexState {
                            module: &shader,
                            entry_point: Some(vertex),
                            compilation_options: Default::default(),
                            buffers: &[Some(wgpu::VertexBufferLayout {
                                array_stride: VERTEX_SIZE,
                                step_mode: wgpu::VertexStepMode::Vertex,
                                attributes: &wgpu::vertex_attr_array![
                                    0 => Float32x3, 1 => Float32x2, 2 => Unorm16x4, 3 => Unorm16x2
                                ],
                            })],
                        },
                        primitive: wgpu::PrimitiveState::default(),
                        depth_stencil: Some(wgpu::DepthStencilState {
                            format: depth_format,
                            depth_write_enabled: Some(depth_write),
                            depth_compare: Some(wgpu::CompareFunction::LessEqual),
                            stencil: Default::default(),
                            bias: Default::default(),
                        }),
                        multisample: Default::default(),
                        fragment: Some(wgpu::FragmentState {
                            module: &shader,
                            entry_point: Some(fragment),
                            compilation_options: Default::default(),
                            targets: &[Some(wgpu::ColorTargetState {
                                format: color_format,
                                blend,
                                write_mask: wgpu::ColorWrites::ALL,
                            })],
                        }),
                        multiview_mask: None,
                        cache: None,
                    })
                };
                let opaque = make("tile entities", "vs_main", "fs_main", None, true);
                let beams = make(
                    "beacon beams",
                    "vs_beam",
                    "fs_beam",
                    Some(wgpu::BlendState::ALPHA_BLENDING),
                    false,
                );
                Pipelines { opaque, beams }
            })
        };
        Self {
            device: device.clone(),
            layout,
            pipelines,
            sheet: OnceLock::new(),
            uniforms: uniforms.buffer().clone(),
            fog,
            indices: Indices::default(),
            statics: Stream::default(),
            dynamics: Stream::default(),
            beams: Stream::default(),
            origin: IVec3::ZERO,
        }
    }

    fn sheet(&self) -> &Sheet {
        self.sheet.get_or_init(|| {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("tile entity sheet"),
                size: wgpu::Extent3d {
                    width: TILE_SHEET_WIDTH,
                    height: TILE_SHEET_HEIGHT,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("tile entity sheet"),
                mag_filter: wgpu::FilterMode::Nearest,
                min_filter: wgpu::FilterMode::Nearest,
                ..Default::default()
            });
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tile entities"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: slot_binding(
                            &self.uniforms,
                            Slot::Tiles,
                            std::mem::size_of::<FrameUniform>() as u64,
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.fog.as_entire_binding(),
                    },
                ],
            });
            Sheet {
                texture,
                bind_group,
            }
        })
    }

    pub fn set_sheet(&self, queue: &GatedQueue, image: &Image) -> bool {
        if image.width != TILE_SHEET_WIDTH
            || image.height != TILE_SHEET_HEIGHT
            || image.rgba.len() != (image.width * image.height * 4) as usize
        {
            return false;
        }
        // The rows below hold banners and sign glyphs, each written when it is first drawn.
        let rows = tile_banner_rect(0).map_or(image.height, |rect| rect.y);
        let filled = (rows * image.width * 4) as usize;
        self.write(
            queue,
            SheetRect {
                x: 0,
                y: 0,
                width: image.width,
                height: rows,
            },
            &image.rgba[..filled],
        );
        true
    }

    pub fn set_region(&self, queue: &GatedQueue, rect: SheetRect, image: &Image) -> bool {
        if image.width != rect.width
            || image.height != rect.height
            || rect.x + rect.width > TILE_SHEET_WIDTH
            || rect.y + rect.height > TILE_SHEET_HEIGHT
            || image.rgba.len() != (image.width * image.height * 4) as usize
        {
            return false;
        }
        self.write(queue, rect, &image.rgba);
        true
    }

    fn write(&self, queue: &GatedQueue, rect: SheetRect, rgba: &[u8]) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.sheet().texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: rect.x,
                    y: rect.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(rect.width * 4),
                rows_per_image: Some(rect.height),
            },
            wgpu::Extent3d {
                width: rect.width,
                height: rect.height,
                depth_or_array_layers: 1,
            },
        );
    }

    pub fn set_fog(&self, queue: &GatedQueue, fog: &FogUniform) {
        queue.write_buffer(&self.fog, 0, bytemuck::bytes_of(fog));
    }

    /// Uploads the static tile mesh. Its vertices, and those of every
    /// dynamic upload after it, are relative to `origin`.
    pub fn upload_static(
        &mut self,
        device: &wgpu::Device,
        queue: &GatedQueue,
        (opaque, beams): (&[TileVertex], &[TileVertex]),
        origin: IVec3,
    ) {
        self.origin = origin;
        self.statics.upload(device, queue, "tile entities", opaque);
        self.beams.upload(device, queue, "beacon beams", beams);
        self.indices
            .reserve(device, self.statics.quads.max(self.beams.quads));
    }

    pub fn upload_dynamic(
        &mut self,
        device: &wgpu::Device,
        queue: &GatedQueue,
        vertices: &[TileVertex],
    ) {
        self.dynamics
            .upload(device, queue, "animated tile entities", vertices);
        self.indices.reserve(device, self.dynamics.quads);
    }

    pub fn prepare(
        &self,
        uniforms: &mut FrameUniforms,
        view_proj: &Mat4,
        light: [f32; 4],
        extra: [f32; 4],
    ) {
        if self.statics.quads == 0 && self.dynamics.quads == 0 && self.beams.quads == 0 {
            return;
        }
        let uniform = FrameUniform {
            view_proj: view_proj.to_cols_array_2d(),
            light,
            extra,
            origin: uniforms.offset(self.origin).extend(0.0).to_array(),
        };
        uniforms.set(Slot::Tiles, bytemuck::bytes_of(&uniform));
    }

    pub fn draw_opaque(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.statics.quads == 0 && self.dynamics.quads == 0 {
            return;
        }
        let (Some(sheet), Some(indices)) = (self.sheet.get(), &self.indices.buffer) else {
            return;
        };
        pass.set_pipeline(&self.pipelines.opaque);
        pass.set_bind_group(0, &sheet.bind_group, &[]);
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint16);
        self.statics.draw(pass);
        self.dynamics.draw(pass);
    }

    pub fn draw_beams(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.beams.quads == 0 {
            return;
        }
        let (Some(sheet), Some(indices)) = (self.sheet.get(), &self.indices.buffer) else {
            return;
        };
        pass.set_pipeline(&self.pipelines.beams);
        pass.set_bind_group(0, &sheet.bind_group, &[]);
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint16);
        self.beams.draw(pass);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quads_share_one_index_list() {
        assert_eq!(quad_indices(2), [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
        let all = quad_indices(MAX_DRAW_QUADS);
        assert!(all.iter().all(|&index| index < u16::MAX));
        assert_eq!(all.len(), MAX_DRAW_QUADS as usize * 6);
    }

    #[test]
    fn long_runs_are_split_into_draws() {
        let split = |run| draws(run).collect::<Vec<_>>();
        assert!(split(5..5).is_empty());
        assert_eq!(split(3..10), [(3, 7)]);
        let max = MAX_DRAW_QUADS;
        assert_eq!(split(1..max + 1), [(1, max)]);
        assert_eq!(
            split(1..2 * max + 6),
            [(1, max), (max + 1, max), (2 * max + 1, 5)]
        );
    }

    #[test]
    fn buffers_grow_with_room_and_shrink_when_mostly_empty() {
        assert_eq!(stream_capacity(0, QUAD_SIZE), MIN_STREAM_BYTES);
        assert_eq!(
            stream_capacity(MIN_STREAM_BYTES, QUAD_SIZE),
            MIN_STREAM_BYTES
        );
        let len = 1000 * QUAD_SIZE;
        let big = stream_capacity(MIN_STREAM_BYTES, len);
        assert_eq!(big, 1250 * QUAD_SIZE);
        assert_eq!(stream_capacity(big, len + QUAD_SIZE), big);
        assert_eq!(stream_capacity(big, len / 2), big);
        assert_eq!(
            stream_capacity(big, 100 * QUAD_SIZE),
            stream_capacity(0, 100 * QUAD_SIZE)
        );
    }
}
