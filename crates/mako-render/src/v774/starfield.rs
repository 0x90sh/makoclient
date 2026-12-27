//! The End's starfield: copies of `end_portal.png` over `end_sky.png`, each with its own colour, size
//! and turn, laid over the screen and moving with the world's age.
//!
//! Every number is measured on frames of the real client that show textures of our own, cosine waves in
//! place of the two pictures: the spectrum of one frame holds each copy's colour, size, turn and place
//! (`1.21.11-loading-starfield`, run 52103571643).

use bytemuck::{Pod, Zeroable};
use mako_assets::Image;

use crate::deferred::Deferred;

const LAYERS: usize = 16;

/// The colours of the copies, from the smallest stars to the largest. The last one is only on gateways.
const TINTS: [[f32; 3]; LAYERS] = [
    [0.0221, 0.0984, 0.1108],
    [0.0119, 0.0959, 0.0895],
    [0.0276, 0.1017, 0.1003],
    [0.0466, 0.1099, 0.1149],
    [0.0649, 0.1177, 0.0972],
    [0.0638, 0.0869, 0.1236],
    [0.0848, 0.1119, 0.1664],
    [0.0976, 0.1541, 0.0910],
    [0.1061, 0.1312, 0.1952],
    [0.0977, 0.1102, 0.1872],
    [0.1335, 0.1383, 0.1486],
    [0.0700, 0.2433, 0.2358],
    [0.1967, 0.1429, 0.2147],
    [0.0473, 0.3153, 0.3219],
    [0.2047, 0.3900, 0.3021],
    [0.0810, 0.3130, 0.6600],
];
const GROUND_TINT: [f32; 3] = [0.0221, 0.0984, 0.1108];

/// The movement starts again after this many ticks (the frames of ticks 0, 24000 and 48000 are equal).
const PERIOD: f64 = 24_000.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Layer {
    across: [f32; 4],
    down: [f32; 4],
    tint: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Uniform {
    layers: [Layer; LAYERS],
    ground: [f32; 4],
}

/// Copy `n` (from 1): repeats over the screen, turn in degrees, and the texture's place at the bottom
/// left corner after `ticks`. The laws fit all fifteen measured copies, and the gateway's sixteenth.
fn placement(n: usize, ticks: f64) -> (f64, f64, [f64; 2]) {
    let n = n as f64;
    let repeats = (18.0 - n) / 4.0;
    let turn = (2.0 * n * n + 18.0 * n) % 360.0;
    let climb = (n + 3.0) * ticks.rem_euclid(PERIOD) / 48_000.0;
    (
        repeats,
        turn,
        [(0.25 + 8.5 / n).fract(), (0.25 + climb).fract()],
    )
}

fn uniform(ticks: f64) -> Uniform {
    let opaque = |[r, g, b]: [f32; 3]| [r, g, b, 1.0];
    Uniform {
        layers: std::array::from_fn(|i| {
            let (repeats, turn, [u, v]) = placement(i + 1, ticks);
            let (sin, cos) = turn.to_radians().sin_cos();
            let row = |x: f64, y: f64, at: f64| {
                [(repeats * x) as f32, (repeats * y) as f32, at as f32, 0.0]
            };
            Layer {
                across: row(cos, -sin, u),
                down: row(sin, cos, v),
                tint: opaque(TINTS[i]),
            }
        }),
        ground: opaque(GROUND_TINT),
    }
}

pub struct Starfield {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    group: Option<wgpu::BindGroup>,
    backdrop: Deferred<wgpu::RenderPipeline>,
}

impl Starfield {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("starfield"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("starfield"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let picture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("starfield"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, picture),
                entry(2, picture),
                entry(
                    3,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("starfield"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let backdrop = {
            let device = device.clone();
            Deferred::now(move || {
                let shader = device.create_shader_module(wgpu::include_wgsl!("starfield.wgsl"));
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("starfield backdrop"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_backdrop"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_backdrop"),
                        compilation_options: Default::default(),
                        targets: &[Some(format.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
        };
        Self {
            device: device.clone(),
            queue: queue.clone(),
            layout,
            sampler,
            uniform,
            group: None,
            backdrop,
        }
    }

    /// `end_portal.png` and `end_sky.png`. False when one of them is no picture.
    pub fn set_textures(&mut self, stars: &Image, ground: &Image) -> bool {
        let (Some(stars), Some(ground)) = (self.picture(stars), self.picture(ground)) else {
            return false;
        };
        let view = |binding, view| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        };
        self.group = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("starfield"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                view(1, &stars),
                view(2, &ground),
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        }));
        true
    }

    fn picture(&self, image: &Image) -> Option<wgpu::TextureView> {
        let limit = self.device.limits().max_texture_dimension_2d;
        let pixels = (image.width as usize).checked_mul(image.height as usize)?;
        if pixels == 0
            || image.width.max(image.height) > limit
            || pixels.checked_mul(4) != Some(image.rgba.len())
        {
            return None;
        }
        let size = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("starfield"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            texture.as_image_copy(),
            &image.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width * 4),
                rows_per_image: Some(image.height),
            },
            size,
        );
        Some(texture.create_view(&Default::default()))
    }

    /// Fills `output` with the sky as it looks after `ticks` of the world's age.
    pub fn draw_backdrop(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        ticks: f64,
    ) {
        let Some(group) = &self.group else {
            return;
        };
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform(ticks)));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("starfield"),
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
        pass.set_pipeline(&self.backdrop);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Turn in degrees (fitted to `wave_1000`), and the texture's place at the bottom left corner at tick 1
    /// (from the waves' phases in `wave_0`), of the copies in run 52103571643. The recording machine's
    /// software renderer turns some of them by up to 0.08 degrees more or less than the law.
    const MEASURED: [(f64, [f64; 2]); 15] = [
        (20.000, [0.75003, 0.25006]),
        (44.000, [0.50011, 0.25015]),
        (72.000, [0.08327, 0.25009]),
        (104.005, [0.37488, 0.25009]),
        (140.005, [0.95001, 0.24999]),
        (179.990, [0.66641, 0.25049]),
        (224.005, [0.46448, 0.25018]),
        (271.990, [0.31222, 0.24998]),
        (323.995, [0.19453, 0.25009]),
        (20.020, [0.09962, 0.25046]),
        (79.955, [0.02338, 0.25086]),
        (143.970, [0.95825, 0.25086]),
        (211.950, [0.90311, 0.25051]),
        (284.010, [0.85715, 0.25047]),
        (359.920, [0.81720, 0.24985]),
    ];

    #[test]
    fn the_copies_lie_where_the_real_client_puts_them() {
        for (i, (turn, place)) in MEASURED.into_iter().enumerate() {
            let (_, ours, at) = placement(i + 1, 1.0);
            let off = (ours - turn + 180.0).rem_euclid(360.0) - 180.0;
            assert!(off.abs() < 0.1, "copy {}: {ours} against {turn}", i + 1);
            for (ours, real) in at.into_iter().zip(place) {
                assert!((ours - real).abs() < 1.0e-3, "copy {}: {at:?}", i + 1);
            }
        }
    }

    #[test]
    fn the_copies_climb_as_recorded_and_start_again_after_a_day() {
        // From tick 0 to 1000, and the half repeat every second copy jumps at 24000.
        for (n, climbed) in [(1, 0.0833), (8, 0.2291), (15, 0.3750)] {
            let moved = placement(n, 1_000.0).2[1] - placement(n, 0.0).2[1];
            assert!((moved - climbed).abs() < 1.0e-3, "copy {n}: {moved}");
        }
        assert_eq!(placement(2, 24_000.0), placement(2, 0.0));
        let before = placement(2, 23_999.0).2[1];
        assert!((before - 0.75).abs() < 1.0e-3, "{before}");
    }

    #[test]
    fn the_shader_takes_the_layers_and_a_picture_must_be_whole() {
        let (device, queue) = crate::v774::entities::noop_device();
        let mut field = Starfield::new(&device, &queue, wgpu::TextureFormat::Bgra8Unorm);
        let whole = Image {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        };
        let torn = Image {
            width: 2,
            height: 2,
            rgba: vec![255; 15],
        };
        assert!(!field.set_textures(&whole, &torn));
        assert!(field.set_textures(&whole, &whole));
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        field.draw_backdrop(&mut encoder, &target.create_view(&Default::default()), 5.0);
        queue.submit([encoder.finish()]);
    }
}
