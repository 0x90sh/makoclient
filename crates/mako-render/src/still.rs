//! Keeps the picture of the solid terrain while the view stands still. Terrain is most of the graphics card's
//! work, and between two ticks nothing in it changes: the frames of that time copy the picture and its depth
//! and draw only what moves on top. Entities, water, particles, the sky and the hand are drawn in every frame.

use std::time::{Duration, Instant};

use crate::daylight::FogUniform;
use crate::deferred::Deferred;
use crate::world_renderer::TerrainKey;

/// How long the view has to stand still first. In a fight it rests for single frames only, and those would
/// pay for a copy that nobody uses.
const CALM: Duration = Duration::from_millis(250);
/// The picture gives its memory back after this time without a use.
const UNUSED: Duration = Duration::from_secs(3);

/// All that decides how the solid terrain looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StillKey {
    pub terrain: TerrainKey,
    pub fog: FogUniform,
    pub backdrop: [f32; 3],
    pub size: (u32, u32),
}

impl StillKey {
    fn same_view(&self, other: &Self) -> bool {
        self.size == other.size && self.terrain.same_view(&other.terrain)
    }
}

/// What a frame does with the terrain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Draws it as always.
    Draw,
    /// Draws it into the kept picture and shows that.
    Keep,
    /// Shows the kept picture.
    Show,
}

#[derive(Debug, Default)]
struct Watch {
    last: Option<StillKey>,
    calm_since: Option<Instant>,
    kept: Option<StillKey>,
    /// How many frames used the kept picture.
    shows: u32,
    /// The picture before that was used at all. When every frame looks different, keeping is only extra work.
    paid: bool,
}

impl Watch {
    /// `None` for a frame whose terrain cannot be kept.
    fn step(&mut self, key: Option<StillKey>, now: Instant) -> Step {
        let last = std::mem::replace(&mut self.last, key);
        let Some(key) = key else {
            self.calm_since = None;
            return Step::Draw;
        };
        if !last.is_some_and(|last| last.same_view(&key)) {
            self.calm_since = Some(now);
        }
        if !key.terrain.settled {
            return Step::Draw;
        }
        if self.kept == Some(key) {
            self.shows += 1;
            return Step::Show;
        }
        let calm = self
            .calm_since
            .is_some_and(|since| now.saturating_duration_since(since) >= CALM);
        if !calm || (last != Some(key) && !self.paid) {
            return Step::Draw;
        }
        self.paid = self.shows > 0;
        self.shows = 0;
        self.kept = Some(key);
        Step::Keep
    }
}

struct Pipelines {
    show: wgpu::RenderPipeline,
    depth: wgpu::RenderPipeline,
}

struct Kept {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    group: wgpu::BindGroup,
    used: Instant,
}

pub(crate) struct StillTerrain {
    watch: Watch,
    kept: Option<Kept>,
    layout: wgpu::BindGroupLayout,
    pipelines: Deferred<Pipelines>,
    formats: (wgpu::TextureFormat, wgpu::TextureFormat),
    on: bool,
    /// Frames that drew into the kept picture, and frames that showed it again.
    counts: (u64, u64),
}

impl StillTerrain {
    pub fn new(
        device: &wgpu::Device,
        backend: wgpu::Backend,
        color: wgpu::TextureFormat,
        depth: wgpu::TextureFormat,
    ) -> Self {
        let entry = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("still terrain"),
            entries: &[
                entry(0, wgpu::TextureSampleType::Float { filterable: false }),
                entry(1, wgpu::TextureSampleType::Depth),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("still terrain"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // OpenGL cannot read single texels of a depth picture.
        let on = backend != wgpu::Backend::Gl
            && std::env::var_os("MAKO_STILL_TERRAIN").is_none_or(|value| value != "0");
        let pipelines = {
            let device = device.clone();
            Deferred::after_first_frame(move || pipelines(&device, &pipeline_layout, color, depth))
        };
        Self {
            watch: Watch::default(),
            kept: None,
            layout,
            pipelines,
            formats: (color, depth),
            on,
            counts: (0, 0),
        }
    }

    /// Decides about this frame. Before `Step::Keep` there is a picture to draw into.
    pub fn step(&mut self, device: &wgpu::Device, key: Option<StillKey>, now: Instant) -> Step {
        if !self.on {
            return Step::Draw;
        }
        let step = self.watch.step(key, now);
        if step == Step::Draw {
            if self
                .kept
                .as_ref()
                .is_some_and(|kept| now.saturating_duration_since(kept.used) >= UNUSED)
            {
                self.forget();
            }
            return step;
        }
        if let (Step::Keep, Some(key)) = (step, key)
            && self.kept.as_ref().is_none_or(|kept| kept.size != key.size)
        {
            self.kept = Some(self.make(device, key.size, now));
        }
        match &mut self.kept {
            Some(kept) => {
                kept.used = now;
                match step {
                    Step::Show => self.counts.1 += 1,
                    _ => self.counts.0 += 1,
                }
                step
            }
            None => {
                self.watch.kept = None;
                Step::Draw
            }
        }
    }

    pub fn counts(&self) -> (u64, u64) {
        self.counts
    }

    /// Drops the picture, for a world that is gone or drawn into other textures.
    pub fn forget(&mut self) {
        self.kept = None;
        self.watch = Watch::default();
    }

    fn make(&self, device: &wgpu::Device, size: (u32, u32), used: Instant) -> Kept {
        let texture = |label, format| {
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
        let color = texture("still terrain", self.formats.0);
        let depth = texture("still terrain depth", self.formats.1);
        Kept {
            size,
            group: self.group(device, &color, &depth),
            color,
            depth,
            used,
        }
    }

    fn group(
        &self,
        device: &wgpu::Device,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("still terrain"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
            ],
        })
    }

    /// The colour and depth of the picture, to draw into.
    pub fn target(&self) -> Option<(&wgpu::TextureView, &wgpu::TextureView)> {
        self.kept.as_ref().map(|kept| (&kept.color, &kept.depth))
    }

    /// Takes the depth over from the buffer the terrain was drawn with.
    pub fn take_depth(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::TextureView,
    ) {
        let Some(kept) = &self.kept else {
            return;
        };
        let group = self.group(device, &kept.color, from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("still terrain depth"),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &kept.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipelines.depth);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Puts the kept terrain and its depth into the pass.
    pub fn show(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(kept) = &self.kept else {
            return;
        };
        pass.set_pipeline(&self.pipelines.show);
        pass.set_bind_group(0, &kept.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn pipelines(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    color: wgpu::TextureFormat,
    depth: wgpu::TextureFormat,
) -> Pipelines {
    let shader = device.create_shader_module(wgpu::include_wgsl!("still.wgsl"));
    let make = |entry, targets: &[Option<wgpu::ColorTargetState>]| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("still terrain"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets,
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    Pipelines {
        show: make("fs_show", &[Some(color.into())]),
        depth: make("fs_depth", &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    fn key(view: f32, contents: u64) -> Option<StillKey> {
        Some(StillKey {
            terrain: TerrainKey::for_tests(view, contents),
            fog: FogUniform::zeroed(),
            backdrop: [0.0; 3],
            size: (854, 480),
        })
    }

    struct Clock(Instant);

    impl Clock {
        fn at(&self, ms: u64) -> Instant {
            self.0 + Duration::from_millis(ms)
        }
    }

    #[test]
    fn terrain_is_kept_once_the_view_was_calm_and_shown_until_it_changes() {
        let (mut watch, clock) = (Watch::default(), Clock(Instant::now()));
        assert_eq!(watch.step(key(1.0, 1), clock.at(0)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(100)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(250)), Step::Keep);
        assert_eq!(watch.step(key(1.0, 1), clock.at(251)), Step::Show);
        assert_eq!(watch.step(key(1.0, 1), clock.at(252)), Step::Show);
        assert_eq!(watch.step(key(2.0, 1), clock.at(253)), Step::Draw);
        assert_eq!(watch.step(key(2.0, 1), clock.at(400)), Step::Draw);
    }

    #[test]
    fn a_change_in_the_world_is_drawn_at_once() {
        let (mut watch, clock) = (Watch::default(), Clock(Instant::now()));
        watch.step(key(1.0, 1), clock.at(0));
        assert_eq!(watch.step(key(1.0, 1), clock.at(300)), Step::Keep);
        assert_eq!(watch.step(key(1.0, 1), clock.at(301)), Step::Show);
        // The first picture was the first of all, so the next one waits for a second equal frame.
        assert_eq!(watch.step(key(1.0, 2), clock.at(302)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 2), clock.at(303)), Step::Keep);
        assert_eq!(watch.step(key(1.0, 2), clock.at(304)), Step::Show);
        // From here on every picture was worth it, and a change goes straight into a new one.
        assert_eq!(watch.step(key(1.0, 3), clock.at(305)), Step::Keep);
        assert_eq!(watch.step(key(1.0, 3), clock.at(306)), Step::Show);
    }

    #[test]
    fn nothing_is_kept_while_every_frame_looks_different() {
        let (mut watch, clock) = (Watch::default(), Clock(Instant::now()));
        let mut kept = 0;
        for frame in 0..1000 {
            let step = watch.step(key(1.0, frame), clock.at(frame));
            assert_ne!(step, Step::Show);
            kept += u32::from(step == Step::Keep);
        }
        assert_eq!(kept, 0);
        // After a while with a use, it stops again after one picture too many.
        watch.step(key(1.0, 2000), clock.at(2000));
        assert_eq!(watch.step(key(1.0, 2000), clock.at(2001)), Step::Keep);
        assert_eq!(watch.step(key(1.0, 2000), clock.at(2002)), Step::Show);
        let steps: Vec<Step> = (0..20)
            .map(|frame| watch.step(key(1.0, 3000 + frame), clock.at(3000 + frame)))
            .collect();
        assert!(steps.iter().filter(|step| **step == Step::Keep).count() <= 2);
        assert!(steps[2..].iter().all(|step| *step == Step::Draw));
    }

    #[test]
    fn terrain_that_still_changes_is_drawn_without_ending_the_calm() {
        let (mut watch, clock) = (Watch::default(), Clock(Instant::now()));
        let settling = key(1.0, 1).map(|mut key| {
            key.terrain.settled = false;
            key
        });
        assert_eq!(watch.step(settling, clock.at(0)), Step::Draw);
        assert_eq!(watch.step(settling, clock.at(300)), Step::Draw);
        assert_eq!(watch.step(settling, clock.at(301)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(302)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(303)), Step::Keep);
        assert_eq!(watch.step(settling, clock.at(304)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(305)), Step::Show);
    }

    #[test]
    fn a_frame_without_a_key_ends_the_calm() {
        let (mut watch, clock) = (Watch::default(), Clock(Instant::now()));
        watch.step(key(1.0, 1), clock.at(0));
        assert_eq!(watch.step(None, clock.at(300)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(301)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(551)), Step::Keep);
    }
}
