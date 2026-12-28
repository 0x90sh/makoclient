//! The flashes in the End's sky: when they come, how bright they are and where they stand, and the
//! glow itself.
//!
//! Measured on ten flashes in a row (`1.21.11-dimension-endflash`, run 52121594704). Every 600 ticks
//! of the world's age have one. Its start, length and place are the second to fifth draw of Java's
//! `Random` (the generator `java.util.Random` documents) seeded with the number of the 600 ticks:
//! all ten fit to half a tick and a tenth of a degree.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use mako_assets::Image;

use crate::deferred::Deferred;

const EVERY: f64 = 600.0;
const STARTS: i32 = 201;
const SHORTEST: i32 = 100;
const LENGTHS: i32 = 281;
/// The glow's place above the horizon goes from this many degrees down over so many.
const HIGHEST: f32 = 60.0;
const HEIGHTS: f32 = 70.0;
/// Half the width of the picture, seen from a distance of 1.
const HALF: f32 = 0.6;
/// What a flash at its height gives as sky light, next to a day in the overworld.
const LIGHT: f32 = 1.3084;
/// The fog of the ender dragon leaves a third of that light, and nothing of the glow.
const DRAGON_SHARE: f32 = 1.0 / 3.0;

struct JavaRandom(u64);

impl JavaRandom {
    const MASK: u64 = (1 << 48) - 1;

    fn new(seed: i64) -> Self {
        Self((seed as u64 ^ 0x5_DEEC_E66D) & Self::MASK)
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = self.0.wrapping_mul(0x5_DEEC_E66D).wrapping_add(0xB) & Self::MASK;
        (self.0 >> (48 - bits)) as i32
    }

    fn below(&mut self, bound: i32) -> i32 {
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }

    fn unit(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }
}

/// The flash of one stretch of 600 ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndFlash {
    /// The first tick of the world's age it is there, and for how many ticks.
    pub start: f64,
    pub length: f64,
    /// Degrees above the horizon, and around it like a player's yaw.
    pub height: f32,
    pub yaw: f32,
}

impl EndFlash {
    pub fn at(world_age: f64) -> Self {
        let stretch = (world_age / EVERY).floor();
        let mut random = JavaRandom::new(stretch as i64);
        random.unit();
        let start = random.below(STARTS);
        let length = SHORTEST + random.below(LENGTHS);
        Self {
            start: stretch * EVERY + f64::from(start),
            length: f64::from(length),
            height: HIGHEST - HEIGHTS * random.unit(),
            yaw: -180.0 + 360.0 * random.unit(),
        }
    }

    /// How far it has come up, 0 to 1.
    pub fn strength(&self, world_age: f64) -> f32 {
        let part = ((world_age - self.start) / self.length).clamp(0.0, 1.0);
        (part * std::f64::consts::PI).sin().max(0.0) as f32
    }

    pub fn direction(&self) -> Vec3 {
        let (up, around) = (self.height.to_radians(), self.yaw.to_radians());
        Vec3::new(-around.sin() * up.cos(), up.sin(), around.cos() * up.cos())
    }

    /// The four corners of the glow in clip space, in the order of the picture's.
    fn corners(&self, sky_view_proj: &Mat4) -> [[f32; 4]; 4] {
        let middle = self.direction();
        let around = self.yaw.to_radians();
        let right = Vec3::new(-around.cos(), 0.0, -around.sin());
        let up = right.cross(middle);
        [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, y)| {
            let corner = middle + (right * x + up * y) * HALF;
            (*sky_view_proj * corner.extend(0.0)).to_array()
        })
    }
}

/// The sky light a flash of `strength` gives, as a factor of its colour.
pub fn light(strength: f32, dragon: bool) -> f32 {
    strength * LIGHT * if dragon { DRAGON_SHARE } else { 1.0 }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Uniform {
    corners: [[f32; 4]; 4],
    strength: [f32; 4],
}

/// Draws the glow over the End's sky.
pub struct FlashRenderer {
    queue: wgpu::Queue,
    uniform: wgpu::Buffer,
    group: wgpu::BindGroup,
    pipeline: Deferred<wgpu::RenderPipeline>,
    shown: bool,
}

impl FlashRenderer {
    /// `None` when `end_flash.png` is no picture.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        picture: &Image,
    ) -> Option<Self> {
        let texture = crate::v774::starfield::picture(device, queue, picture)?;
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("end flash"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("end flash"),
            ..Default::default()
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("end flash"),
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
            label: Some("end flash"),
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
            label: Some("end flash"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let device = device.clone();
        let pipeline = Deferred::now(move || {
            let shader = device.create_shader_module(wgpu::include_wgsl!("end_flash.wgsl"));
            let add = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("end flash"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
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
            group,
            pipeline,
            shown: false,
        })
    }

    /// The flash of this frame and its strength; `None` where the sky is not to be seen.
    pub fn prepare(&mut self, sky_view_proj: &Mat4, flash: Option<(EndFlash, f32)>) {
        let flash = flash.filter(|(_, strength)| *strength > 0.0);
        self.shown = flash.is_some();
        if let Some((flash, strength)) = flash {
            let uniform = Uniform {
                corners: flash.corners(sky_view_proj),
                strength: [strength, 0.0, 0.0, 0.0],
            };
            self.queue
                .write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        }
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.shown {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start and length of nine flashes of run 52121594704 as fitted to the light on white
    /// concrete, and the places of six fitted to the glow.
    #[test]
    fn the_flashes_come_when_and_where_the_real_ones_do() {
        for (stretch, start, length) in [
            (1, 133.7, 309.8),
            (2, 138.6, 294.8),
            (3, 86.6, 287.8),
            (4, 178.5, 203.2),
            (5, 76.4, 197.2),
            (6, 81.4, 181.3),
            (7, 29.7, 332.7),
            (8, 121.8, 370.4),
            (9, 19.6, 241.0),
        ] {
            let flash = EndFlash::at(f64::from(stretch) * 600.0 + 300.0);
            assert!((flash.start - f64::from(stretch) * 600.0 - start).abs() < 1.0);
            assert!((flash.length - length).abs() < 2.0, "{stretch}: {flash:?}");
        }
        for (stretch, height, yaw) in [(6, 45.4, 100.08), (4, 3.24, 150.7)] {
            let flash = EndFlash::at(f64::from(stretch) * 600.0);
            assert!((flash.height - height).abs() < 0.05, "{flash:?}");
            assert!((flash.yaw - yaw).abs() < 0.05, "{flash:?}");
        }
    }

    #[test]
    fn a_flash_comes_and_goes_within_its_stretch() {
        for stretch in 0..2000 {
            let flash = EndFlash::at(f64::from(stretch) * 600.0);
            assert!(flash.start + flash.length <= f64::from(stretch + 1) * 600.0);
            assert_eq!(flash.strength(flash.start), 0.0);
            assert!(flash.strength(flash.start + flash.length / 2.0) > 0.999);
            assert!(flash.strength(flash.start + flash.length) < 1e-6);
        }
    }

    /// The sound of the first flash came from 10 blocks away towards it, at (8.23, 5.22) east and up.
    #[test]
    fn its_direction_is_that_of_its_sound() {
        let direction = EndFlash::at(600.0).direction() * 10.0;
        assert!((direction.x - 8.23).abs() < 0.02, "{direction}");
        assert!((direction.y - 5.22).abs() < 0.02, "{direction}");
    }
}
