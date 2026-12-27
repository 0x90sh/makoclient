use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

use crate::deferred::Deferred;
use crate::frame_uniforms::{FrameUniforms, Slot};
use crate::queue_gate::GatedQueue;

pub const OUTLINE_GROW: f32 = 0.002;
const LINE_WIDTH: f32 = 2.0;
const COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.4];
const EDGE_VERTICES: u32 = 12 * 6;
const FACE_VERTICES: u32 = 6 * 6;
pub const MAX_OUTLINE_BOXES: usize = 8;
/// More lines than the most jagged block of the game has.
const MAX_SEGMENTS: usize = 512;
const SEGMENT_VERTICES: u32 = 6;
const SEGMENT_SIZE: u64 = 24;
const SEGMENT_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: SEGMENT_SIZE,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutlineStyle {
    pub color: [f32; 4],
    pub width: f32,
    pub fill: Option<[f32; 4]>,
}

impl Default for OutlineStyle {
    fn default() -> Self {
        Self {
            color: COLOR,
            width: LINE_WIDTH,
            fill: None,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct OutlineUniform {
    view_proj: [[f32; 4]; 4],
    viewport: [f32; 4],
    color: [f32; 4],
    fill: [f32; 4],
    boxes: [[f32; 4]; MAX_OUTLINE_BOXES * 2],
}

struct Pipelines {
    edges: wgpu::RenderPipeline,
    faces: wgpu::RenderPipeline,
    segments: wgpu::RenderPipeline,
}

pub struct OutlineRenderer {
    pipelines: Deferred<Pipelines>,
    bind_group: wgpu::BindGroup,
    boxes: u32,
    segment_buffer: wgpu::Buffer,
    segments: u32,
    style: OutlineStyle,
}

impl OutlineRenderer {
    pub fn new(
        device: &wgpu::Device,
        uniforms: &FrameUniforms,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("outline"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("outline"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms
                    .binding(Slot::Outline, std::mem::size_of::<OutlineUniform>() as u64),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("outline"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = {
            let device = device.clone();
            Deferred::after_first_frame(move || {
                let shader = device.create_shader_module(wgpu::include_wgsl!("outline.wgsl"));
                let edges = Self::pipeline(
                    &device,
                    &pipeline_layout,
                    &shader,
                    ("vs_main", "fs_main"),
                    &[],
                    color_format,
                    depth_format,
                );
                let faces = Self::pipeline(
                    &device,
                    &pipeline_layout,
                    &shader,
                    ("vs_face", "fs_fill"),
                    &[],
                    color_format,
                    depth_format,
                );
                let segments = Self::pipeline(
                    &device,
                    &pipeline_layout,
                    &shader,
                    ("vs_segment", "fs_main"),
                    &[Some(SEGMENT_LAYOUT)],
                    color_format,
                    depth_format,
                );
                Pipelines {
                    edges,
                    faces,
                    segments,
                }
            })
        };
        let segment_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("outline segments"),
            size: MAX_SEGMENTS as u64 * SEGMENT_SIZE,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipelines,
            bind_group,
            boxes: 0,
            segment_buffer,
            segments: 0,
            style: OutlineStyle::default(),
        }
    }

    fn pipeline(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        (vertex, fragment): (&str, &str),
        buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("outline"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    pub fn set_style(&mut self, style: OutlineStyle) {
        self.style = style;
    }

    pub fn prepare(
        &mut self,
        uniforms: &mut FrameUniforms,
        view_proj: &Mat4,
        viewport: (u32, u32),
        target: &[(Vec3, Vec3)],
    ) {
        self.boxes = 0;
        let grow = Vec3::splat(OUTLINE_GROW);
        let origin = uniforms.origin();
        let mut boxes = [[0.0; 4]; MAX_OUTLINE_BOXES * 2];
        let usable = target
            .iter()
            .filter(|(min, max)| min.is_finite() && max.is_finite() && min.cmple(*max).all())
            .take(MAX_OUTLINE_BOXES);
        for (slot, (min, max)) in usable.enumerate() {
            boxes[slot * 2] = (*min - origin - grow).extend(0.0).to_array();
            boxes[slot * 2 + 1] = (*max - origin + grow).extend(0.0).to_array();
            self.boxes += 1;
        }
        if self.boxes == 0 && self.segments == 0 {
            return;
        }
        let uniform = OutlineUniform {
            view_proj: view_proj.to_cols_array_2d(),
            viewport: [
                viewport.0.max(1) as f32,
                viewport.1.max(1) as f32,
                self.style.width,
                0.0,
            ],
            color: self.style.color,
            fill: self.style.fill.unwrap_or([0.0; 4]),
            boxes,
        };
        uniforms.set(Slot::Outline, bytemuck::bytes_of(&uniform));
    }

    /// The lines to draw this frame, before [`Self::prepare`].
    pub fn set_segments(&mut self, queue: &GatedQueue, place: Vec3, segments: &[[Vec3; 2]]) {
        let near: Vec<[[f32; 3]; 2]> = segments
            .iter()
            .filter(|ends| ends.iter().all(|end| end.is_finite()))
            .take(MAX_SEGMENTS)
            .map(|ends| ends.map(|end| (end + place).to_array()))
            .collect();
        self.segments = near.len() as u32;
        if !near.is_empty() {
            queue.write_buffer(&self.segment_buffer, 0, bytemuck::cast_slice(&near));
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.boxes == 0 && self.segments == 0 {
            return;
        }
        pass.set_bind_group(0, &self.bind_group, &[]);
        if self.segments > 0 {
            pass.set_pipeline(&self.pipelines.segments);
            pass.set_vertex_buffer(0, self.segment_buffer.slice(..));
            pass.draw(0..SEGMENT_VERTICES, 0..self.segments);
        }
        if self.boxes == 0 {
            return;
        }
        if self.style.fill.is_some() {
            pass.set_pipeline(&self.pipelines.faces);
            pass.draw(0..FACE_VERTICES, 0..self.boxes);
        }
        pass.set_pipeline(&self.pipelines.edges);
        pass.draw(0..EDGE_VERTICES, 0..self.boxes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_validates_and_the_uniform_fits_its_slot() -> Result<(), Box<dyn std::error::Error>> {
        use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};
        let module = wgpu::naga::front::wgsl::parse_str(include_str!("outline.wgsl"))?;
        Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module)?;
        assert_eq!(std::mem::size_of::<OutlineUniform>(), 64 + 3 * 16 + 16 * 16);
        assert!(std::mem::size_of::<OutlineUniform>() <= 512);
        Ok(())
    }
}
