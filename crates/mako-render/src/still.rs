//! Keeps the picture of the solid terrain while the view stands still. Terrain is most of the graphics card's
//! work, and between two ticks nothing in it changes: the frames of that time copy the picture and its depth
//! and draw only what moves on top. Entities, water, particles, the sky and the hand are drawn in every frame.

use std::time::{Duration, Instant};

use crate::daylight::FogUniform;
use crate::deferred::Deferred;
use crate::gpu_timing::{GpuTimer, Readback, Section, TimingMode};
use crate::world_renderer::TerrainKey;

/// How long the view has to stand still first. In a fight it rests for single frames only, and those would
/// pay for a copy that nobody uses.
const CALM: Duration = Duration::from_millis(250);
/// The picture gives its memory back after this time without a use.
const UNUSED: Duration = Duration::from_secs(3);
/// How many frames of each kind a trial takes the time of.
const TRIAL_FRAMES: usize = 5;
/// A trial whose times do not come back ends after so many frames, without a picture.
const TRIAL_ENDS: u32 = 240;
/// Flicker and animated textures ask for a new picture on every tick.
const REDRAWS_PER_SECOND: f32 = 20.0;
/// Frames with a picture may take this share of the time without one.
const WORTH: f32 = 0.9;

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
}

impl Watch {
    fn is_calm(&self, now: Instant) -> bool {
        self.calm_since
            .is_some_and(|since| now.saturating_duration_since(since) >= CALM)
    }

    /// `None` for a frame whose terrain cannot be kept.
    fn step(&mut self, key: Option<StillKey>, now: Instant) -> Step {
        let last = std::mem::replace(&mut self.last, key);
        let Some(key) = key else {
            (self.calm_since, self.kept) = (None, None);
            return Step::Draw;
        };
        // The world only tells of changes that this view sees, so a picture is not taken up again from another one.
        if !last.is_some_and(|last| last.same_view(&key)) {
            (self.calm_since, self.kept) = (Some(now), None);
        }
        if !key.terrain.settled {
            return Step::Draw;
        }
        if self.kept == Some(key) {
            return Step::Show;
        }
        // The frame that changed something has the work of the tick already, so the one after it does the keeping.
        // And when every frame looks different, nothing is kept.
        if !self.is_calm(now) || last != Some(key) {
            return Step::Draw;
        }
        self.kept = Some(key);
        Step::Keep
    }
}

/// Finds out for every new view whether the picture is worth it. Copying takes about as long on every view of one
/// size, but a plain is drawn faster than that.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Trial {
    /// The next calm view starts one.
    Open,
    Drawing(Sample),
    /// With the time of a frame that draws the terrain.
    Showing(f32, Sample),
    Done(bool),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    /// The timer's number of the first frame that belongs to it.
    from: u64,
    times: [f32; TRIAL_FRAMES],
    taken: usize,
    frames: u32,
    began: Instant,
}

impl Sample {
    fn new(from: u64, began: Instant) -> Self {
        Self {
            from,
            times: [0.0; TRIAL_FRAMES],
            taken: 0,
            frames: 0,
            began,
        }
    }

    fn add(&mut self, frame: u64, ms: f32) {
        if frame >= self.from && self.taken < TRIAL_FRAMES {
            self.times[self.taken] = ms;
            self.taken += 1;
        }
    }

    /// The middle one, once all are there.
    fn time(mut self) -> Option<f32> {
        self.times.sort_unstable_by(f32::total_cmp);
        (self.taken == TRIAL_FRAMES).then(|| self.times[TRIAL_FRAMES / 2])
    }

    fn frame_seconds(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.began).as_secs_f32() / self.frames.max(1) as f32
    }
}

fn worth_it(drawn: f32, shown: f32, frame_seconds: f32) -> bool {
    let redraws = (REDRAWS_PER_SECOND * frame_seconds).min(1.0);
    shown + drawn * redraws < drawn * WORTH
}

impl Trial {
    fn sample(&mut self) -> Option<&mut Sample> {
        match self {
            Self::Drawing(sample) | Self::Showing(_, sample) => Some(sample),
            Self::Open | Self::Done(_) => None,
        }
    }

    /// One frame of a calm view that could use the picture. `next` is the number the timer gives this frame.
    /// Returns whether the frame may use it, and whether its time counts.
    fn step(&mut self, wanted: Step, next: u64, now: Instant) -> (bool, bool) {
        if *self == Self::Open {
            *self = Self::Drawing(Sample::new(next, now));
        }
        if let Some(sample) = self.sample() {
            sample.frames += 1;
            if sample.frames > TRIAL_ENDS {
                *self = Self::Done(false);
            }
        }
        match *self {
            Self::Drawing(sample) => {
                if let Some(time) = sample.time() {
                    *self = Self::Showing(time, Sample::new(next, now));
                    return (true, wanted == Step::Show);
                }
                (false, true)
            }
            Self::Showing(drawn, sample) => {
                if let Some(shown) = sample.time() {
                    let worth = worth_it(drawn, shown, sample.frame_seconds(now));
                    *self = Self::Done(worth);
                    return (worth, false);
                }
                (true, wanted == Step::Show)
            }
            Self::Done(worth) => (worth, false),
            Self::Open => (false, false),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    Never,
    /// Where a trial says that it is faster.
    Measured,
    Always,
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
    /// `None` where the terrain cannot be kept.
    pipeline: Option<Deferred<wgpu::RenderPipeline>>,
    formats: (wgpu::TextureFormat, wgpu::TextureFormat),
    wanted: Use,
    trial: Trial,
    timer: GpuTimer,
    /// The timer takes the time of this frame.
    timed: bool,
    /// Frames that drew into the kept picture, and frames that showed it again.
    counts: (u64, u64),
}

impl StillTerrain {
    pub fn new(
        device: &wgpu::Device,
        period_ns: f32,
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
        let timer = GpuTimer::new(device, period_ns);
        let possible = crate::opengl::reads_depth_texels(backend);
        let switch = std::env::var("MAKO_STILL_TERRAIN");
        let wanted = match switch.as_deref() {
            _ if !possible => Use::Never,
            Ok("0") => Use::Never,
            Ok("1") => Use::Always,
            _ if timer.mode() == TimingMode::Sections => Use::Measured,
            _ => Use::Never,
        };
        let pipeline = possible.then(|| {
            let device = device.clone();
            Deferred::after_first_frame(move || pipeline(&device, &pipeline_layout, color, depth))
        });
        Self {
            watch: Watch::default(),
            kept: None,
            layout,
            pipeline,
            formats: (color, depth),
            wanted,
            trial: Trial::Open,
            timer,
            timed: false,
            counts: (0, 0),
        }
    }

    /// Decides about this frame. Before `Step::Keep` there is a picture to draw into.
    pub fn step(&mut self, device: &wgpu::Device, key: Option<StillKey>, now: Instant) -> Step {
        self.timed = false;
        if self.wanted == Use::Never {
            return Step::Draw;
        }
        let mut step = self.watch.step(key, now);
        if self.wanted == Use::Measured {
            step = self.tried(device, step, now);
        }
        if step == Step::Draw {
            if self
                .kept
                .as_ref()
                .is_some_and(|kept| now.saturating_duration_since(kept.used) >= UNUSED)
            {
                (self.kept, self.watch.kept) = (None, None);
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

    /// What the trial of this view makes of the step.
    fn tried(&mut self, device: &wgpu::Device, step: Step, now: Instant) -> Step {
        if !self.watch.is_calm(now) {
            self.trial = Trial::Open;
        }
        if step == Step::Draw {
            return step;
        }
        if self.trial == Trial::Open {
            self.timer.set_enabled(device, true);
        }
        if let Some(sample) = self.trial.sample() {
            self.timer.collect();
            self.timer
                .drain_frames(|frame| sample.add(frame.frame, frame.total_ms));
        }
        let (keep, timed) = self.trial.step(step, self.timer.frame() + 1, now);
        if timed {
            self.timer.begin_frame();
            self.timed = true;
        }
        if keep {
            return step;
        }
        self.watch.kept = None;
        Step::Draw
    }

    /// The frame starts and ends the part that a trial takes the time of.
    pub fn start_timing(&self, encoder: &mut wgpu::CommandEncoder) {
        if self.timed {
            self.timer.start(encoder);
        }
    }

    pub fn end_timing(&self, encoder: &mut wgpu::CommandEncoder) {
        if self.timed {
            self.timer.mark_encoder(encoder, Section::World);
        }
    }

    pub fn finish_timing(&mut self, encoder: &mut wgpu::CommandEncoder) -> Option<Readback> {
        std::mem::take(&mut self.timed).then(|| self.timer.finish(encoder))?
    }

    pub fn can_keep(&self) -> bool {
        self.pipeline.is_some()
    }

    pub fn use_always(&mut self) {
        if self.can_keep() {
            self.wanted = Use::Always;
        }
    }

    pub fn counts(&self) -> (u64, u64) {
        self.counts
    }

    /// Drops the picture, for a world that is gone or drawn into other textures.
    pub fn forget(&mut self) {
        self.kept = None;
        self.watch = Watch::default();
        self.trial = Trial::Open;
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

    /// Puts the kept terrain and its depth into the pass.
    pub fn show(&self, pass: &mut wgpu::RenderPass<'_>) {
        let (Some(kept), Some(pipeline)) = (&self.kept, &self.pipeline) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &kept.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    color: wgpu::TextureFormat,
    depth: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("still.wgsl"));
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
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(color.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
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
        assert_eq!(watch.step(key(1.0, 2), clock.at(302)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 2), clock.at(303)), Step::Keep);
        assert_eq!(watch.step(key(1.0, 2), clock.at(304)), Step::Show);
    }

    #[test]
    fn a_picture_is_not_taken_up_again_after_another_view() {
        let (mut watch, clock) = (Watch::default(), Clock(Instant::now()));
        watch.step(key(1.0, 1), clock.at(0));
        assert_eq!(watch.step(key(1.0, 1), clock.at(300)), Step::Keep);
        assert_eq!(watch.step(key(1.0, 1), clock.at(301)), Step::Show);
        assert_eq!(watch.step(key(2.0, 1), clock.at(302)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(303)), Step::Draw);
        assert_eq!(watch.step(key(1.0, 1), clock.at(553)), Step::Keep);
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

    /// Runs a trial with frames of these times, which come back two frames later, and returns what it decided.
    fn trial(drawn: f32, shown: f32, frame_ms: u64) -> (bool, u32) {
        let clock = Clock(Instant::now());
        let (mut trial, mut wanted) = (Trial::Open, Step::Keep);
        let (mut number, mut frames) = (7, 0);
        let mut under_way = std::collections::VecDeque::from([None, None]);
        loop {
            if let (Some((frame, ms)), Some(sample)) =
                (under_way.pop_front().flatten(), trial.sample())
            {
                sample.add(frame, ms);
            }
            let (keep, timed) =
                trial.step(wanted, number + 1, clock.at(u64::from(frames) * frame_ms));
            under_way.push_back(timed.then(|| {
                number += 1;
                (number, if keep { shown } else { drawn })
            }));
            wanted = if keep { Step::Show } else { Step::Keep };
            frames += 1;
            if let Trial::Done(worth) = trial {
                return (worth, frames);
            }
        }
    }

    #[test]
    fn a_trial_keeps_the_picture_only_where_it_is_faster() {
        let (worth, frames) = trial(2.8, 1.3, 3);
        assert!(worth && frames < 20, "{frames}");
        assert!(!trial(0.6, 0.8, 1).0, "a plain is drawn faster than copied");
        assert!(!trial(1.0, 0.85, 3).0, "too little to be sure of");
        assert!(
            !trial(14.0, 6.0, 40).0,
            "nearly every frame would need a new picture"
        );
        assert!(trial(14.0, 3.0, 16).0);
    }

    #[test]
    fn a_trial_without_times_ends_without_a_picture() {
        let clock = Clock(Instant::now());
        let mut trial = Trial::Open;
        for frame in 0..u64::from(TRIAL_ENDS) + 1 {
            assert_eq!(
                trial.step(Step::Keep, frame, clock.at(frame)),
                (false, frame < u64::from(TRIAL_ENDS))
            );
        }
        assert_eq!(trial, Trial::Done(false));
    }

    #[test]
    fn one_slow_frame_does_not_decide_a_trial() {
        let mut sample = Sample::new(3, Instant::now());
        sample.add(2, 99.0);
        for (frame, ms) in (3..).zip([1.0, 50.0, 1.2, 1.1, 0.9]) {
            assert_eq!(sample.time(), None);
            sample.add(frame, ms);
        }
        sample.add(8, 99.0);
        assert_eq!(sample.time(), Some(1.1));
    }
}
