use bytemuck::{Pod, Zeroable};

use crate::deferred::Deferred;
use crate::queue_gate::GatedQueue;

/// The smooth look is a Gaussian with this deviation in screen pixels per unit of radius. Fitted
/// to the real menu blur: its frames at Menu Background Blurriness 5 and 10 are its frame at 0
/// under sigma 5.5 and 11.
const SIGMA_PER_RADIUS: f32 = 1.375;
/// Entries of `Look::taps` in blur.wgsl, enough for [`BlurLook::MAX_RADIUS`].
const TAPS: usize = 10;

/// `Look` in blur.wgsl.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
struct LookUniform {
    radius: f32,
    saturation: f32,
    brightness: f32,
    pairs: u32,
    taps: [[f32; 4]; TAPS],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlurLook {
    pub radius: f32,
    pub saturation: f32,
    pub brightness: f32,
    /// A Gaussian over every pixel at half size instead of the five tap kernel of the
    /// older looks, which streaks sharp detail (the HUD under the 1.21.11 menus).
    pub smooth: bool,
}

impl Default for BlurLook {
    fn default() -> Self {
        Self {
            radius: 1.0,
            saturation: 0.45,
            brightness: 0.72,
            smooth: false,
        }
    }
}

impl BlurLook {
    pub const MODS_MENU: Self = Self {
        radius: 4.0,
        saturation: 0.3,
        brightness: 0.5,
        smooth: false,
    };
    /// The 1.21.11 menu background: Menu Background Blurriness 5; the darkening is drawn on top by
    /// the menu.
    pub const MENU: Self = Self {
        radius: 4.0,
        saturation: 1.0,
        brightness: 1.0,
        smooth: true,
    };
    /// Twice [`Self::MENU`]'s, for Menu Background Blurriness 10.
    pub const MAX_RADIUS: f32 = 8.0;
    pub const MAX_SATURATION: f32 = 2.0;

    /// The menu background at this Menu Background Blurriness (0 to 10); none at 0.
    pub fn menu(blurriness: i32) -> Option<Self> {
        (blurriness > 0).then(|| Self {
            radius: Self::MENU.radius * blurriness.min(10) as f32 / 5.0,
            ..Self::MENU
        })
    }

    pub fn clamped(self) -> Self {
        let clamp = |value: f32, fallback: f32, max: f32| {
            if value.is_finite() {
                value.clamp(0.0, max)
            } else {
                fallback
            }
        };
        let base = Self::default();
        Self {
            radius: clamp(self.radius, base.radius, Self::MAX_RADIUS),
            saturation: clamp(self.saturation, base.saturation, Self::MAX_SATURATION),
            brightness: clamp(self.brightness, base.brightness, 1.0),
            smooth: self.smooth,
        }
    }

    fn is_smooth(self) -> bool {
        self.smooth && self.radius > 0.0
    }

    /// Half of the smooth look's kernel: the middle pixel, then pairs of neighbours, each read with
    /// one filtered sample placed between them by their weights. Returns the number of pairs too.
    fn taps(self) -> (u32, [[f32; 4]; TAPS]) {
        let mut taps = [[0.0; 4]; TAPS];
        // Both passes run at half size.
        let sigma = 0.5 * SIGMA_PER_RADIUS * self.radius;
        if !self.is_smooth() {
            return (0, taps);
        }
        let reach = ((3.0 * sigma).ceil() as usize).min(2 * (TAPS - 1));
        let weight = |at: usize| {
            if at > reach {
                return 0.0;
            }
            let t = at as f32 / sigma;
            (-0.5 * t * t).exp()
        };
        let total = 1.0 + 2.0 * (1..=reach).map(weight).sum::<f32>();
        taps[0][1] = 1.0 / total;
        let pairs = reach.div_ceil(2);
        for (pair, tap) in taps.iter_mut().enumerate().skip(1).take(pairs) {
            let far = weight(2 * pair);
            let both = weight(2 * pair - 1) + far;
            tap[0] = (2 * pair - 1) as f32 + far / both;
            tap[1] = both / total;
        }
        (pairs as u32, taps)
    }

    fn uniform(self) -> LookUniform {
        let (pairs, taps) = self.taps();
        LookUniform {
            radius: self.radius,
            saturation: self.saturation,
            brightness: self.brightness,
            pairs,
            taps,
        }
    }
}

/// The part of the blur that does not depend on the window size.
pub(crate) struct BlurPipelines {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    horizontal: wgpu::RenderPipeline,
    vertical: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
}

impl BlurPipelines {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, plain: bool) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("menu blur"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("blur.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("menu blur"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |fragment| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("menu blur"),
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
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            horizontal: pipeline("horizontal"),
            vertical: pipeline(if plain { "vertical_plain" } else { "vertical" }),
            copy: pipeline("copy"),
            layout,
            sampler,
        }
    }
}

/// Blurs at half size in both directions and lets the last pass stretch the result: a full-size
/// vertical pass would only read between the same half-size rows.
pub(crate) struct BackgroundBlur {
    pub scene: wgpu::TextureView,
    size: (u32, u32),
    half: wgpu::TextureView,
    blurred: wgpu::TextureView,
    scene_input: wgpu::BindGroup,
    half_input: wgpu::BindGroup,
    blurred_input: wgpu::BindGroup,
    pipelines: Deferred<BlurPipelines>,
    look_buffer: wgpu::Buffer,
    look: BlurLook,
}

impl BackgroundBlur {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        pipelines: Deferred<BlurPipelines>,
    ) -> Self {
        let texture = |label, (width, height)| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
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
        let half_size = (size.0.div_ceil(2), size.1.div_ceil(2));
        let scene = texture("menu background", size);
        let half = texture("menu blur intermediate", half_size);
        let blurred = texture("menu blur result", half_size);
        let look = BlurLook::default();
        let look_buffer = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("menu blur look"),
                contents: bytemuck::bytes_of(&look.uniform()),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        let input = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("menu blur input"),
                layout: &pipelines.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&pipelines.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: look_buffer.as_entire_binding(),
                    },
                ],
            })
        };
        Self {
            scene_input: input(&scene),
            half_input: input(&half),
            blurred_input: input(&blurred),
            scene,
            size,
            half,
            blurred,
            pipelines,
            look_buffer,
            look,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn set_look(&mut self, queue: &GatedQueue, look: BlurLook) {
        let look = look.clamped();
        if look != self.look {
            self.look = look;
            queue.write_buffer(&self.look_buffer, 0, bytemuck::bytes_of(&look.uniform()));
        }
    }

    /// Half the size of the window.
    pub fn blurred(&self) -> &wgpu::TextureView {
        &self.blurred
    }

    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        full: bool,
        // The callers' switch for a second full-size picture that is no longer needed.
        _keep_backdrop: bool,
    ) {
        self.blur(encoder);
        self.show(&mut begin_pass(encoder, output), full);
    }

    /// Fills [`Self::blurred`] from the scene.
    pub fn blur(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut run_pass = |view, pipeline, input| {
            fill(&mut begin_pass(encoder, view), pipeline, input);
        };
        let source = if self.look.is_smooth() {
            run_pass(&self.blurred, &self.pipelines.copy, &self.scene_input);
            &self.blurred_input
        } else {
            &self.scene_input
        };
        run_pass(&self.half, &self.pipelines.horizontal, source);
        run_pass(&self.blurred, &self.pipelines.vertical, &self.half_input);
    }

    /// Covers the target with the blurred scene, or with the plain one when only regions of the
    /// screen are blurred. The pass needs one colour target and no depth, so it can be the one
    /// that draws the HUD on top.
    pub fn show(&self, pass: &mut wgpu::RenderPass<'_>, full: bool) {
        let shown = if full {
            &self.blurred_input
        } else {
            &self.scene_input
        };
        fill(pass, &self.pipelines.copy, shown);
    }
}

fn begin_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("menu blur"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

fn fill(pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline, input: &wgpu::BindGroup) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, input, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_blur_follows_the_blurriness() {
        assert_eq!(BlurLook::menu(0), None);
        assert_eq!(BlurLook::menu(5), Some(BlurLook::MENU));
        let most = BlurLook::menu(10).map(BlurLook::clamped);
        assert_eq!(most.map(|look| look.radius), Some(8.0));
    }

    #[test]
    fn the_default_look_is_the_existing_menu_blur() {
        let look = BlurLook::default();
        let uniform = look.uniform();
        assert_eq!(
            [uniform.radius, uniform.saturation, uniform.brightness],
            [1.0, 0.45, 0.72]
        );
        assert_eq!(uniform.pairs, 0);
        assert_eq!(look.clamped(), look);
    }

    #[test]
    fn the_smooth_taps_are_the_gaussian_read_two_pixels_at_a_time() {
        for blurriness in 1..=10 {
            let look = BlurLook::menu(blurriness).map(BlurLook::clamped);
            let look = look.expect("a blur from blurriness 1 on");
            let (pairs, taps) = look.taps();
            let pairs = pairs as usize;
            assert!(pairs > 0 && pairs < TAPS);
            assert!(taps[pairs + 1..].iter().all(|tap| *tap == [0.0; 4]));
            let sum = taps[0][1] + 2.0 * taps[1..].iter().map(|tap| tap[1]).sum::<f32>();
            assert!((sum - 1.0).abs() < 1e-5, "{sum}");
            // What a filtered read gives each of its two pixels is that pixel's own weight.
            let sigma = 0.5 * SIGMA_PER_RADIUS * look.radius;
            for (pair, tap) in taps.iter().enumerate().take(pairs).skip(1) {
                let first = (2 * pair - 1) as f32;
                let share = tap[0] - first;
                for (at, weight) in [(first, 1.0 - share), (first + 1.0, share)] {
                    let expected = taps[0][1] * (-0.5 * (at / sigma) * (at / sigma)).exp();
                    assert!((weight * tap[1] - expected).abs() < 1e-5);
                }
            }
        }
        assert_eq!(BlurLook::default().taps().0, 0);
        let none = BlurLook {
            radius: 0.0,
            ..BlurLook::MENU
        };
        assert_eq!(none.taps().0, 0);
    }

    #[test]
    fn shader_parses_and_validates_with_the_look_uniform() -> Result<(), Box<dyn std::error::Error>>
    {
        use wgpu::naga::valid::{Capabilities, ValidationFlags, Validator};
        let source = include_str!("blur.wgsl");
        let module = wgpu::naga::front::wgsl::parse_str(source)?;
        Validator::new(ValidationFlags::all(), Capabilities::all()).validate(&module)?;
        let names: Vec<_> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "fullscreen",
                "horizontal",
                "vertical",
                "vertical_plain",
                "copy"
            ]
        );
        assert!(source.contains("mix(vec3<f32>(gray), color, look.saturation) * look.brightness"));
        assert!(source.contains(&format!("taps: array<vec4<f32>, {TAPS}>")));
        assert_eq!(std::mem::size_of::<LookUniform>(), 16 + 16 * TAPS);
        Ok(())
    }

    #[test]
    fn looks_are_clamped_and_reject_bad_numbers() {
        let wild = BlurLook {
            radius: 99.0,
            saturation: f32::NAN,
            brightness: -1.0,
            smooth: false,
        };
        assert_eq!(
            wild.clamped(),
            BlurLook {
                radius: BlurLook::MAX_RADIUS,
                saturation: 0.45,
                brightness: 0.0,
                smooth: false,
            }
        );
    }
}
