use std::f32::consts::FRAC_PI_4;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_queue::ArrayQueue;

use crate::catalog::bare;
use crate::category::{Category, Volumes};
use crate::decode::Sample;
use crate::live::{Followed, Live};

pub const MAX_VOICES: usize = 32;
/// Voices only followed sounds may take on top, so that a loop starts among many short sounds.
const LIVE_VOICES: usize = 8;
pub const STREAM_QUEUE_FRAMES: usize = 1 << 15;
pub const MIN_PITCH: f32 = 0.5;
pub const MAX_PITCH: f32 = 2.0;
pub const BASE_RANGE: f32 = 16.0;

const I16_SCALE: f32 = 1.0 / 32768.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Listener {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spatial {
    pub pos: [f64; 3],
    pub range: f32,
}

impl Spatial {
    pub fn new(pos: [f64; 3], volume: f32) -> Self {
        Self::with_distance(pos, volume, BASE_RANGE)
    }

    /// A sound whose sounds.json entry has its own `attenuation_distance`: a volume above 1
    /// stretches that distance.
    pub fn with_distance(pos: [f64; 3], volume: f32, distance: f32) -> Self {
        Self {
            pos,
            range: distance * volume.max(1.0),
        }
    }
}

#[derive(Debug)]
pub struct StreamBuffer {
    pub queue: ArrayQueue<[f32; 2]>,
    pub finished: AtomicBool,
    pub stopped: AtomicBool,
}

impl StreamBuffer {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            queue: ArrayQueue::new(STREAM_QUEUE_FRAMES),
            finished: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
        })
    }
}

enum Source {
    Sample {
        sample: Arc<Sample>,
        frames: usize,
        pos: f64,
        looping: bool,
    },
    Stream {
        buffer: Arc<StreamBuffer>,
        a: [f32; 2],
        b: [f32; 2],
        have: u8,
        frac: f64,
    },
}

pub struct Voice {
    source: Source,
    step: f64,
    volume: f32,
    category: Category,
    spatial: Option<Spatial>,
    event: Option<Arc<str>>,
    last_gains: Option<[f32; 2]>,
    live: Option<Followed>,
    /// `step` at pitch 1 and the pitch of the file's entry, for a pitch that changes.
    plain_step: f64,
    file_pitch: f32,
}

pub fn clamp_pitch(pitch: f32) -> f32 {
    if pitch.is_finite() {
        pitch.clamp(MIN_PITCH, MAX_PITCH)
    } else {
        1.0
    }
}

impl Voice {
    pub fn sample(
        sample: Arc<Sample>,
        out_rate: u32,
        pitch: f32,
        volume: f32,
        category: Category,
        spatial: Option<Spatial>,
    ) -> Self {
        let plain_step = f64::from(sample.rate) / f64::from(out_rate);
        let step = plain_step * f64::from(clamp_pitch(pitch));
        Self {
            source: Source::Sample {
                frames: sample.frames(),
                sample,
                pos: 0.0,
                looping: false,
            },
            step,
            volume,
            category,
            spatial,
            event: None,
            last_gains: None,
            live: None,
            plain_step,
            file_pitch: 1.0,
        }
    }

    pub fn stream(
        buffer: Arc<StreamBuffer>,
        rate: u32,
        out_rate: u32,
        volume: f32,
        category: Category,
    ) -> Self {
        Self::stream_at(buffer, rate, out_rate, volume, category, None)
    }

    pub fn stream_at(
        buffer: Arc<StreamBuffer>,
        rate: u32,
        out_rate: u32,
        volume: f32,
        category: Category,
        spatial: Option<Spatial>,
    ) -> Self {
        Self {
            source: Source::Stream {
                buffer,
                a: [0.0; 2],
                b: [0.0; 2],
                have: 0,
                frac: 0.0,
            },
            step: f64::from(rate) / f64::from(out_rate),
            volume,
            category,
            spatial,
            event: None,
            last_gains: None,
            live: None,
            plain_step: f64::from(rate) / f64::from(out_rate),
            file_pitch: 1.0,
        }
    }

    /// Lets the owner of `live` steer this voice, and repeats a sample without end if `repeat`.
    pub(crate) fn followed(mut self, live: Arc<Live>, repeat: bool, file_pitch: f32) -> Self {
        self.file_pitch = file_pitch;
        if let Source::Sample { looping, .. } = &mut self.source {
            *looping = repeat;
        }
        self.live = Some(Followed(live));
        self
    }

    /// Takes over what the owner set since the last piece; false once the owner let go.
    fn follow(&mut self) -> bool {
        let Some(Followed(live)) = &self.live else {
            return true;
        };
        let state = live.state();
        self.step = self.plain_step * f64::from(clamp_pitch(state.pitch * self.file_pitch));
        if let Some(spatial) = &mut self.spatial {
            spatial.pos = state.at;
        }
        !live.stopped()
    }

    /// The volume its owner gives it, 1 for a sound nobody follows.
    fn live_volume(&self) -> f32 {
        self.live.as_ref().map_or(1.0, |Followed(live)| {
            let volume = live.state().volume;
            if volume.is_finite() {
                volume.clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
    }

    pub fn named(self, event: &str) -> Self {
        self.named_shared(Arc::from(event))
    }

    pub(crate) fn named_shared(mut self, event: Arc<str>) -> Self {
        self.event = Some(event);
        self
    }

    pub fn is_stream(&self) -> bool {
        matches!(self.source, Source::Stream { .. })
    }

    fn stream_stopped(&self) -> bool {
        match &self.source {
            Source::Stream { buffer, .. } => buffer.stopped.load(Ordering::Acquire),
            Source::Sample { .. } => false,
        }
    }

    fn matches_stop(&self, category: Option<Category>, name: Option<&str>) -> bool {
        if let Some(category) = category
            && self.category != category
        {
            return false;
        }
        match name {
            None => true,
            Some(want) => self
                .event
                .as_deref()
                .is_some_and(|have| bare(want) == bare(have)),
        }
    }
}

enum Pulled {
    Frame([f32; 2]),
    Wait,
    Done,
}

impl Source {
    fn pull(&mut self, step: f64) -> Pulled {
        match self {
            Source::Sample {
                sample,
                frames,
                pos,
                looping,
            } => {
                let frames = *frames;
                if *looping && frames > 0 && *pos as usize >= frames {
                    *pos %= frames as f64;
                }
                let index = *pos as usize;
                if index >= frames {
                    return Pulled::Done;
                }
                let frac = (*pos - index as f64) as f32;
                let at = |i: usize| -> [f32; 2] {
                    let i = i.min(frames - 1);
                    if sample.channels == 1 {
                        let v = f32::from(sample.data[i]) * I16_SCALE;
                        [v, v]
                    } else {
                        [
                            f32::from(sample.data[i * 2]) * I16_SCALE,
                            f32::from(sample.data[i * 2 + 1]) * I16_SCALE,
                        ]
                    }
                };
                let (x, y) = (at(index), at(index + 1));
                *pos += step;
                Pulled::Frame([x[0] + (y[0] - x[0]) * frac, x[1] + (y[1] - x[1]) * frac])
            }
            Source::Stream {
                buffer,
                a,
                b,
                have,
                frac,
            } => {
                while *have < 2 {
                    match buffer.queue.pop() {
                        Some(frame) => {
                            *a = *b;
                            *b = frame;
                            *have += 1;
                        }
                        None if buffer.finished.load(Ordering::Acquire)
                            && buffer.queue.is_empty() =>
                        {
                            return Pulled::Done;
                        }
                        None => return Pulled::Wait,
                    }
                }
                let f = *frac as f32;
                let out = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                *frac += step;
                while *frac >= 1.0 && *have > 0 {
                    *frac -= 1.0;
                    *have -= 1;
                }
                Pulled::Frame(out)
            }
        }
    }
}

pub struct Mixer {
    voices: Vec<Voice>,
    limit: usize,
    out_rate: u32,
    volumes: Arc<Volumes>,
    listener: Listener,
}

impl Mixer {
    pub fn new(out_rate: u32, volumes: Arc<Volumes>) -> Self {
        Self::with_limit(out_rate, volumes, MAX_VOICES)
    }

    /// A mixer that plays at most `limit` sounds at once.
    pub fn with_limit(out_rate: u32, volumes: Arc<Volumes>, limit: usize) -> Self {
        Self {
            voices: Vec::with_capacity(limit + LIVE_VOICES),
            limit,
            out_rate,
            volumes,
            listener: Listener::default(),
        }
    }

    pub fn out_rate(&self) -> u32 {
        self.out_rate
    }

    pub fn set_listener(&mut self, listener: Listener) {
        self.listener = listener;
    }

    pub fn active(&self) -> usize {
        self.voices.len()
    }

    pub fn add(&mut self, voice: Voice) -> bool {
        let room = if voice.live.is_some() {
            self.limit + LIVE_VOICES
        } else {
            self.limit
        };
        if self.voices.len() >= room {
            return false;
        }
        self.voices.push(voice);
        true
    }

    pub fn clear_streams(&mut self) {
        self.voices.retain(|v| !v.is_stream());
    }

    pub fn stop_matching(&mut self, category: Option<Category>, name: Option<&str>) {
        self.voices
            .retain(|voice| !voice.matches_stop(category, name));
    }

    fn target_gains(&self, voice: &Voice) -> [f32; 2] {
        let volumes = &self.volumes;
        let mut gain = voice.volume * volumes.get(Category::Master);
        if voice.category != Category::Master {
            gain *= volumes.get(voice.category);
        }
        if voice.category == Category::Music {
            gain *= volumes.music_gain();
        }
        gain *= voice.live_volume();
        let Some(spatial) = voice.spatial else {
            return [gain, gain];
        };
        let dx = spatial.pos[0] - self.listener.x;
        let dy = spatial.pos[1] - self.listener.y;
        let dz = spatial.pos[2] - self.listener.z;
        let distance = (dx * dx + dy * dy + dz * dz).sqrt() as f32;
        let attenuation = (1.0 - distance / spatial.range).max(0.0);
        gain *= attenuation;
        let mono = match &voice.source {
            Source::Sample { sample, .. } => sample.channels == 1,
            Source::Stream { .. } => false,
        };
        if !mono {
            return [gain, gain];
        }
        let pan = if distance > 1e-3 {
            let yaw = f64::from(self.listener.yaw).to_radians();
            let right = -dx * yaw.cos() - dz * yaw.sin();
            (right as f32 / distance).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let angle = (pan + 1.0) * FRAC_PI_4;
        [gain * angle.cos(), gain * angle.sin()]
    }

    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        out.fill(0.0);
        if channels == 0 {
            return;
        }
        let frames = out.len() / channels;
        let world_held = self.volumes.world_held();
        let mut index = 0;
        while index < self.voices.len() {
            if !self.voices[index].follow() {
                self.voices.swap_remove(index);
                continue;
            }
            // A held sound fades out over one piece, waits, and fades in where it was.
            let held = world_held && self.voices[index].category.of_world();
            let target = if held {
                [0.0; 2]
            } else {
                self.target_gains(&self.voices[index])
            };
            let voice = &mut self.voices[index];
            let from = voice.last_gains.unwrap_or(target);
            voice.last_gains = Some(target);
            if held && from == [0.0; 2] && !voice.stream_stopped() {
                index += 1;
                continue;
            }
            let inv = 1.0 / frames.max(1) as f32;
            let mut finished = false;
            // Out of earshot or muted: move on without reading the samples.
            let silent = from == [0.0; 2] && target == [0.0; 2];
            if silent
                && let Source::Sample {
                    frames: len,
                    pos,
                    looping,
                    ..
                } = &mut voice.source
            {
                if *looping && *len > 0 {
                    *pos = (*pos + voice.step * frames as f64) % *len as f64;
                    index += 1;
                    continue;
                }
                for _ in 0..frames {
                    if *pos as usize >= *len {
                        finished = true;
                        break;
                    }
                    *pos += voice.step;
                }
                if finished {
                    self.voices.swap_remove(index);
                } else {
                    index += 1;
                }
                continue;
            }
            for (n, frame) in out.chunks_exact_mut(channels).enumerate() {
                let t = (n + 1) as f32 * inv;
                let gl = from[0] + (target[0] - from[0]) * t;
                let gr = from[1] + (target[1] - from[1]) * t;
                match voice.source.pull(voice.step) {
                    Pulled::Frame([l, r]) => {
                        if channels == 1 {
                            frame[0] += (l * gl + r * gr) * 0.5;
                        } else {
                            frame[0] += l * gl;
                            frame[1] += r * gr;
                        }
                    }
                    Pulled::Wait => {}
                    Pulled::Done => {
                        finished = true;
                        break;
                    }
                }
            }
            if finished || voice.stream_stopped() {
                self.voices.swap_remove(index);
            } else {
                index += 1;
            }
        }
        for v in out.iter_mut() {
            *v = v.clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn constant(rate: u32, channels: u8, frames: usize, value: i16) -> Arc<Sample> {
        Arc::new(Sample {
            rate,
            channels,
            data: vec![value; frames * usize::from(channels)],
        })
    }

    fn mixer() -> Mixer {
        Mixer::new(48_000, Arc::new(Volumes::default()))
    }

    fn plain(sample: Arc<Sample>, pitch: f32, category: Category) -> Voice {
        Voice::sample(sample, 48_000, pitch, 1.0, category, None)
    }

    fn run(mixer: &mut Mixer, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        mixer.render(&mut out, 2);
        out
    }

    #[test]
    fn plays_then_removes_voice() {
        let mut m = mixer();
        assert!(m.add(plain(
            constant(48_000, 1, 100, 16_384),
            1.0,
            Category::Block
        )));
        let out = run(&mut m, 64);
        assert!((out[0] - 0.5).abs() < 1e-3 && (out[1] - 0.5).abs() < 1e-3);
        assert_eq!(m.active(), 1);
        run(&mut m, 64);
        assert_eq!(m.active(), 0);
    }

    #[test]
    fn pitch_changes_duration_and_is_clamped() {
        let mut fast = mixer();
        fast.add(plain(
            constant(48_000, 1, 1_000, 8_000),
            2.0,
            Category::Block,
        ));
        run(&mut fast, 480);
        assert_eq!(fast.active(), 1);
        run(&mut fast, 40);
        assert_eq!(fast.active(), 0);
        assert_eq!(clamp_pitch(9.0), 2.0);
        assert_eq!(clamp_pitch(0.0), 0.5);
        assert_eq!(clamp_pitch(f32::NAN), 1.0);
    }

    #[test]
    fn resamples_other_rates() {
        let mut m = mixer();
        m.add(plain(constant(24_000, 1, 240, 8_000), 1.0, Category::Block));
        run(&mut m, 480);
        assert_eq!(m.active(), 1);
        run(&mut m, 40);
        assert_eq!(m.active(), 0);
    }

    #[test]
    fn category_and_master_volumes_scale_output() {
        let volumes = Arc::new(Volumes::default());
        let mut m = Mixer::new(48_000, volumes.clone());
        volumes.set(Category::Block, 0.5);
        volumes.set(Category::Master, 0.5);
        m.add(plain(
            constant(48_000, 1, 1_000, 16_384),
            1.0,
            Category::Block,
        ));
        let out = run(&mut m, 8);
        assert!((out[0] - 0.125).abs() < 1e-3);
        volumes.set(Category::Master, 0.0);
        run(&mut m, 8);
        let out = run(&mut m, 8);
        assert!(out.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_held_world_is_silent_and_goes_on_where_it_was() {
        let volumes = Arc::new(Volumes::default());
        let mut m = Mixer::new(48_000, volumes.clone());
        let ramp = Arc::new(Sample {
            rate: 48_000,
            channels: 1,
            data: (0..100).map(|i| i * 100).collect(),
        });
        let buffer = StreamBuffer::new();
        let music = |category| plain(constant(48_000, 1, 1_000, 8_192), 1.0, category);
        m.add(plain(ramp, 1.0, Category::Block));
        m.add(Voice::stream(
            buffer.clone(),
            48_000,
            48_000,
            1.0,
            Category::Record,
        ));
        run(&mut m, 8);
        volumes.hold_world(true);
        run(&mut m, 8);
        m.add(music(Category::Music));
        m.add(plain(
            constant(48_000, 1, 20, 16_384),
            1.0,
            Category::Hostile,
        ));
        for _ in 0..50 {
            let out = run(&mut m, 8);
            assert!(out.iter().all(|v| (*v - 0.25).abs() < 1e-3), "only music");
        }
        assert_eq!(m.active(), 4, "nothing of the world ran out");
        buffer.stopped.store(true, Ordering::Release);
        run(&mut m, 8);
        assert_eq!(m.active(), 3, "a record that is taken out ends");

        volumes.hold_world(false);
        m.stop_matching(Some(Category::Music), None);
        m.stop_matching(Some(Category::Hostile), None);
        run(&mut m, 8);
        // 8 frames before, 8 while it faded out and 8 while it faded in.
        let out = run(&mut m, 1);
        assert!((out[0] - 2_400.0 * I16_SCALE).abs() < 1e-4, "{}", out[0]);
    }

    #[test]
    fn stereo_samples_keep_both_channels() {
        let sample = Arc::new(Sample {
            rate: 48_000,
            channels: 2,
            data: [16_384, -16_384].repeat(100),
        });
        let mut m = mixer();
        m.add(plain(sample, 1.0, Category::Music));
        let out = run(&mut m, 8);
        assert!((out[0] - 0.5).abs() < 1e-3 && (out[1] + 0.5).abs() < 1e-3);
    }

    fn positional(at: [f64; 3], listener_yaw: f32) -> [f32; 2] {
        let mut m = mixer();
        m.set_listener(Listener {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            yaw: listener_yaw,
        });
        m.add(Voice::sample(
            constant(48_000, 1, 2_000, 16_384),
            48_000,
            1.0,
            1.0,
            Category::Block,
            Some(Spatial::new(at, 1.0)),
        ));
        let out = run(&mut m, 64);
        [out[60], out[61]]
    }

    #[test]
    fn attenuates_linearly_to_silence_at_sixteen_blocks() {
        let near = positional([0.0, 0.0, 4.0], 0.0);
        let far = positional([0.0, 0.0, 12.0], 0.0);
        let gone = positional([0.0, 0.0, 16.0], 0.0);
        let beyond = positional([0.0, 0.0, 40.0], 0.0);
        let center = std::f32::consts::FRAC_1_SQRT_2 * 0.5;
        assert!((near[0] - center * 0.75).abs() < 1e-3);
        assert!((far[0] - center * 0.25).abs() < 1e-3);
        assert!(gone[0].abs() < 1e-4 && beyond[1].abs() < 1e-4);
    }

    #[test]
    fn pans_toward_the_side_of_the_source() {
        let ahead = positional([0.0, 0.0, 2.0], 0.0);
        assert!((ahead[0] - ahead[1]).abs() < 1e-3);
        let right = positional([-2.0, 0.0, 0.0], 0.0);
        assert!(right[1] > 0.4 && right[0] < 0.01);
        let left = positional([2.0, 0.0, 0.0], 0.0);
        assert!(left[0] > 0.4 && left[1] < 0.01);
        let turned = positional([2.0, 0.0, 0.0], -90.0);
        assert!((turned[0] - turned[1]).abs() < 1e-3);
        let beside_turned = positional([0.0, 0.0, 2.0], -90.0);
        assert!(beside_turned[1] > 0.4 && beside_turned[0] < 0.01);
    }

    #[test]
    fn loud_sounds_carry_further() {
        assert_eq!(Spatial::new([0.0; 3], 0.5).range, 16.0);
        assert_eq!(Spatial::new([0.0; 3], 4.0).range, 64.0);
        assert_eq!(Spatial::with_distance([0.0; 3], 0.5, 64.0).range, 64.0);
        assert_eq!(Spatial::with_distance([0.0; 3], 2.0, 64.0).range, 128.0);
    }

    #[test]
    fn limits_voice_count() {
        let mut m = mixer();
        let sample = constant(48_000, 1, 1_000, 1_000);
        for _ in 0..MAX_VOICES {
            assert!(m.add(plain(sample.clone(), 1.0, Category::Block)));
        }
        assert!(!m.add(plain(sample, 1.0, Category::Block)));
    }

    #[test]
    fn a_mixer_with_its_own_limit_sounds_the_same_up_to_the_usual_one() {
        let sample = constant(48_000, 1, 1_000, 300);
        let mut usual = mixer();
        let mut larger = Mixer::with_limit(48_000, Arc::new(Volumes::default()), 100);
        for n in 0..100 {
            let voice = plain(sample.clone(), 1.0, Category::Block);
            let same = plain(sample.clone(), 1.0, Category::Block);
            assert_eq!(usual.add(voice), n < MAX_VOICES);
            assert!(larger.add(same));
            if n + 1 == MAX_VOICES {
                assert_eq!(run(&mut usual, 64), run(&mut larger, 64));
            }
        }
        assert!(!larger.add(plain(sample, 1.0, Category::Block)));
    }

    #[test]
    fn clips_instead_of_wrapping() {
        let mut m = mixer();
        let sample = constant(48_000, 1, 1_000, 32_000);
        for _ in 0..4 {
            m.add(plain(sample.clone(), 1.0, Category::Block));
        }
        assert!(run(&mut m, 8).iter().all(|v| *v <= 1.0));
    }

    #[test]
    fn mono_device_gets_a_downmix() {
        let mut m = mixer();
        m.add(plain(
            constant(48_000, 1, 100, 16_384),
            1.0,
            Category::Block,
        ));
        let mut out = vec![0.0; 16];
        m.render(&mut out, 1);
        assert!((out[0] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn streams_play_frames_and_end_when_finished() {
        let buffer = StreamBuffer::new();
        let mut m = mixer();
        m.add(Voice::stream(
            buffer.clone(),
            48_000,
            48_000,
            1.0,
            Category::Music,
        ));
        let out = run(&mut m, 8);
        assert!(out.iter().all(|v| *v == 0.0));
        assert_eq!(m.active(), 1);
        for _ in 0..40 {
            buffer.queue.push([0.5, -0.5]).unwrap();
        }
        let out = run(&mut m, 16);
        assert!((out[10] - 0.5).abs() < 1e-3 && (out[11] + 0.5).abs() < 1e-3);
        buffer.finished.store(true, Ordering::Release);
        run(&mut m, 64);
        assert_eq!(m.active(), 0);
    }

    #[test]
    fn stop_matching_drops_only_matching_voices() {
        let mut m = mixer();
        let sample = constant(48_000, 1, 4_000, 8_000);
        m.add(plain(sample.clone(), 1.0, Category::Block).named("block.stone.break"));
        m.add(plain(sample.clone(), 1.0, Category::Hostile).named("entity.zombie.hurt"));
        m.add(plain(sample.clone(), 1.0, Category::Block).named("minecraft:block.gravel.break"));
        m.add(plain(sample.clone(), 1.0, Category::Block));
        assert_eq!(m.active(), 4);
        m.stop_matching(Some(Category::Hostile), Some("entity.zombie.hurt"));
        assert_eq!(m.active(), 3);
        m.stop_matching(None, Some("minecraft:block.stone.break"));
        assert_eq!(m.active(), 2);
        m.stop_matching(None, Some("block.gravel.break"));
        assert_eq!(m.active(), 1);
        m.stop_matching(Some(Category::Music), None);
        assert_eq!(m.active(), 1);
        m.stop_matching(Some(Category::Block), Some("missing.event"));
        assert_eq!(m.active(), 1);
        m.stop_matching(None, None);
        assert_eq!(m.active(), 0);
    }

    #[test]
    fn stopped_streams_are_dropped() {
        let buffer = StreamBuffer::new();
        let mut m = mixer();
        m.add(Voice::stream(
            buffer.clone(),
            48_000,
            48_000,
            1.0,
            Category::Music,
        ));
        buffer.stopped.store(true, Ordering::Release);
        run(&mut m, 8);
        assert_eq!(m.active(), 0);
    }
}
