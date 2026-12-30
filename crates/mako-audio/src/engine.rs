use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use crossbeam_queue::ArrayQueue;

use crate::catalog::{Caption, Catalog, bare};
use crate::category::{Category, Volumes};
use crate::core::{Command, Core, LiveRequest, PlayRequest, SoundFiles};
use crate::live::{Live, LiveSound, LiveState};
use crate::mixer::{Listener, MAX_VOICES, Mixer};
use crate::music::MusicContext;

/// Waits of the worker: while it decodes a stream, whose queue holds over half a second,
/// and while it only watches the clock.
const STREAM_TICK: Duration = Duration::from_millis(40);
const IDLE_TICK: Duration = Duration::from_millis(100);
const SCRATCH_VALUES: usize = 16_384;

enum Request {
    Play(PlayRequest),
    PlayLive(LiveRequest, Arc<Live>),
    Music(Option<MusicContext>),
    PlayTrack(String),
    StopTrack,
    Device(Option<String>),
    Record {
        event: String,
        at: [i32; 3],
    },
    StopRecord([i32; 3]),
    StopAllRecords,
    StopSound {
        category: Option<Category>,
        name: Option<String>,
    },
}

#[derive(Default)]
pub(crate) struct SharedListener {
    values: [AtomicU64; 4],
}

impl SharedListener {
    fn store(&self, listener: Listener) {
        let values = [listener.x, listener.y, listener.z, f64::from(listener.yaw)];
        for (slot, value) in self.values.iter().zip(values) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    fn load(&self) -> Listener {
        let get = |i: usize| f64::from_bits(self.values[i].load(Ordering::Relaxed));
        Listener {
            x: get(0),
            y: get(1),
            z: get(2),
            yaw: get(3) as f32,
        }
    }
}

/// The background track the audio thread plays, for the caller's timers.
#[derive(Default)]
pub struct TrackState {
    playing: AtomicBool,
    file: std::sync::Mutex<Option<String>>,
}

pub struct Audio {
    captions: Arc<OnceLock<HashMap<String, Caption>>>,
    track: Arc<TrackState>,
    requests: Option<Sender<Request>>,
    listener: Arc<SharedListener>,
    volumes: Arc<Volumes>,
    active: Arc<AtomicBool>,
}

impl Audio {
    pub fn silent(volumes: Arc<Volumes>) -> Self {
        Self {
            captions: Arc::default(),
            track: Arc::default(),
            requests: None,
            listener: Arc::default(),
            volumes,
            active: Arc::default(),
        }
    }

    pub fn start<F: SoundFiles>(files: F, volumes: Arc<Volumes>) -> Self {
        Self::start_with_voices(files, volumes, MAX_VOICES)
    }

    /// Like [`Audio::start`], for `voices` sounds at once instead of [`MAX_VOICES`].
    pub fn start_with_voices<F: SoundFiles>(
        files: F,
        volumes: Arc<Volumes>,
        voices: usize,
    ) -> Self {
        let captions: Arc<OnceLock<HashMap<String, Caption>>> = Arc::default();
        let worker_captions = captions.clone();
        let listener = Arc::new(SharedListener::default());
        let active = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let track = Arc::new(TrackState::default());
        let ends = WorkerEnds {
            volumes: volumes.clone(),
            listener: listener.clone(),
            active: active.clone(),
            track: track.clone(),
            requests: rx,
        };
        let spawned = std::thread::Builder::new()
            .name("mako-audio".into())
            .spawn(move || {
                // Read here: parsing the list and looking for its files would hold up the start.
                let Some(catalog) = Catalog::load(&files) else {
                    log::warn!("audio disabled: no sound list in the Minecraft assets");
                    return;
                };
                let _ = worker_captions.set(catalog.captions());
                worker(files, catalog, ends, voices);
            });
        if let Err(error) = spawned {
            log::warn!("audio disabled: {error}");
            return Self::silent(volumes);
        }
        Self {
            captions,
            track,
            requests: Some(tx),
            listener,
            volumes,
            active,
        }
    }

    /// The words of the sound event `event`, if it has any.
    pub fn caption(&self, event: &str) -> Option<&Caption> {
        self.captions.get()?.get(bare(event))
    }

    pub fn volumes(&self) -> &Arc<Volumes> {
        &self.volumes
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    /// Plays on the output device of this name from now on; `None` is the system's default,
    /// which is also used while the named one is not there.
    pub fn set_device(&self, name: Option<&str>) {
        self.send(Request::Device(name.map(str::to_string)));
    }

    pub fn set_listener(&self, listener: Listener) {
        self.listener.store(listener);
    }

    pub fn play(&self, event: &str, at: Option<[f64; 3]>, volume: f32, pitch: f32) {
        self.send(Request::Play(PlayRequest {
            event: event.to_string(),
            at,
            volume,
            pitch,
            category: None,
            seed: None,
            range: None,
        }));
    }

    pub fn play_request(&self, request: PlayRequest) {
        self.send(Request::Play(request));
    }

    /// Plays a sound that can still change; it stops when the returned handle is dropped.
    pub fn play_live(&self, request: LiveRequest, state: LiveState) -> LiveSound {
        let (sound, live) = LiveSound::new(state);
        match &self.requests {
            Some(tx) => {
                if let Err(error) = tx.send(Request::PlayLive(request, live))
                    && let Request::PlayLive(_, live) = error.0
                {
                    live.end();
                }
            }
            None => live.end(),
        }
        sound
    }

    pub fn stop_sound(&self, category: Option<Category>, name: Option<&str>) {
        self.send(Request::StopSound {
            category,
            name: name.map(|name| name.to_string()),
        });
    }

    pub fn play_record(&self, event: &str, at: [i32; 3]) {
        self.send(Request::Record {
            event: event.to_string(),
            at,
        });
    }

    pub fn stop_record(&self, at: [i32; 3]) {
        self.send(Request::StopRecord(at));
    }

    pub fn stop_all_records(&self) {
        self.send(Request::StopAllRecords);
    }

    /// Starts the background track of a sound event.
    pub fn play_track(&self, event: &str) {
        self.send(Request::PlayTrack(event.to_string()));
    }

    pub fn stop_track(&self) {
        self.send(Request::StopTrack);
    }

    /// Whether the background track started by `play_track` still plays.
    pub fn track_playing(&self) -> bool {
        self.track.playing.load(Ordering::Relaxed)
    }

    /// The sound file of the track playing, without folder or extension
    /// prefix of the sound tree, e.g. `music/game/calm1`.
    pub fn track_file(&self) -> Option<String> {
        self.track.file.lock().ok()?.clone()
    }

    pub fn set_music(&self, context: Option<MusicContext>) {
        self.send(Request::Music(context));
    }

    fn send(&self, request: Request) {
        if let Some(tx) = &self.requests {
            let _ = tx.send(request);
        }
    }
}

pub(crate) struct Output {
    stream: Stream,
    pub(crate) rate: u32,
    /// Set by the stream when its device went away.
    lost: Arc<AtomicBool>,
    /// Voices left in the mixer after the last callback.
    voices: Arc<AtomicUsize>,
}

/// Silence after which the device is stopped, so that it and the machine can sleep.
const IDLE_PAUSE: Duration = Duration::from_secs(30);

/// Stops a stream nobody listens to and starts it again for the next sound.
/// Only on WASAPI and CoreAudio; `MAKO_AUDIO_IDLE=0` turns it off.
pub(crate) struct Idle {
    enabled: bool,
    since: Option<Instant>,
    paused: bool,
}

impl Idle {
    pub(crate) fn new() -> Self {
        let off = std::env::var_os("MAKO_AUDIO_IDLE").is_some_and(|value| value == "0");
        Self {
            enabled: cfg!(any(windows, target_os = "macos")) && !off,
            since: None,
            paused: false,
        }
    }

    pub(crate) fn paused(&self) -> bool {
        self.paused
    }

    /// `busy`: a sound was asked for, waits in the queue or is streamed.
    pub(crate) fn update(&mut self, output: &Output, busy: bool) {
        if busy || output.voices.load(Ordering::Relaxed) > 0 {
            self.since = None;
            if self.paused {
                match output.stream.play() {
                    Ok(()) => self.paused = false,
                    Err(error) => {
                        log::debug!("audio stream does not start again: {error}");
                        output.lost.store(true, Ordering::Relaxed);
                    }
                }
            }
        } else if self.enabled
            && !self.paused
            && self.since.get_or_insert_with(Instant::now).elapsed() >= IDLE_PAUSE
        {
            match output.stream.pause() {
                Ok(()) => self.paused = true,
                Err(error) => {
                    log::debug!("audio stream cannot pause: {error}");
                    self.enabled = false;
                }
            }
        }
    }
}

/// The names of the output devices, for the Device button.
pub fn output_devices() -> Vec<String> {
    let outputs = named_outputs(&cpal::default_host()).into_iter();
    outputs.map(|(name, _)| name).collect()
}

/// The output devices, each under a name of its own. On Windows the default one comes first, as in
/// the list of the real client's sound library there. Elsewhere a system lists one device several
/// times, so there the first of a name stands for all.
fn named_outputs(host: &cpal::Host) -> Vec<(String, cpal::Device)> {
    let mut devices: Vec<cpal::Device> = host.output_devices().into_iter().flatten().collect();
    if cfg!(windows)
        && let Some(default) = host.default_output_device().and_then(|it| it.id().ok())
        && let Some(at) = devices
            .iter()
            .position(|device| device.id().is_ok_and(|id| id == default))
    {
        devices[..=at].rotate_right(1);
    }
    let mut outputs: Vec<(String, cpal::Device)> = Vec::new();
    for device in devices {
        let Ok(description) = device.description() else {
            continue;
        };
        let name = numbered(description.name(), |name| {
            outputs.iter().any(|(taken, _)| taken == name)
        });
        if cfg!(windows) || name == description.name() {
            outputs.push((name, device));
        }
    }
    outputs
}

/// The name of one more device: a second one of the same name is "Speakers #2", as in the real
/// client (`1.21.11-audio-device-lost/05_names`, Oracle run 52346923815).
fn numbered(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut free = name.to_string();
    let mut number = 2;
    while taken(&free) {
        free = format!("{name} #{number}");
        number += 1;
    }
    free
}

fn named_device(host: &cpal::Host, name: &str) -> Option<cpal::Device> {
    let mut outputs = named_outputs(host).into_iter();
    outputs
        .find(|(own, _)| own == name)
        .map(|(_, device)| device)
}

pub(crate) fn open_output(
    commands: Arc<ArrayQueue<Command>>,
    volumes: Arc<Volumes>,
    listener: Arc<SharedListener>,
    name: Option<&str>,
    limit: usize,
) -> Result<Output, String> {
    let host = cpal::default_host();
    let named = name.and_then(|name| named_device(&host, name));
    if let (Some(name), None) = (name, &named) {
        log::warn!("audio device {name} is not there, using the default one");
    }
    let device = named
        .or_else(|| host.default_output_device())
        .ok_or_else(|| "no output device".to_string())?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let format = config.sample_format();
    let config: StreamConfig = config.into();
    let rate = config.sample_rate;
    let lost = Arc::new(AtomicBool::new(false));
    let on_error = lost.clone();
    let voices = Arc::new(AtomicUsize::new(0));
    let shared = Shared {
        commands,
        volumes,
        listener,
        lost: on_error,
        voices: voices.clone(),
        limit,
    };
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, config, shared),
        SampleFormat::I16 => build::<i16>(&device, config, shared),
        SampleFormat::U16 => build::<u16>(&device, config, shared),
        SampleFormat::I32 => build::<i32>(&device, config, shared),
        other => Err(format!("unsupported sample format {other}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Output {
        stream,
        rate,
        lost,
        voices,
    })
}

/// What a stream shares with the thread that opened it.
struct Shared {
    commands: Arc<ArrayQueue<Command>>,
    volumes: Arc<Volumes>,
    listener: Arc<SharedListener>,
    lost: Arc<AtomicBool>,
    voices: Arc<AtomicUsize>,
    limit: usize,
}

fn build<T>(device: &cpal::Device, config: StreamConfig, shared: Shared) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let Shared {
        commands,
        volumes,
        listener,
        lost,
        voices,
        limit,
    } = shared;
    let channels = usize::from(config.channels);
    let mut mixer = Mixer::with_limit(config.sample_rate, volumes, limit);
    // Whole frames only, or a device with 6 channels would be cut inside one.
    let mut scratch = vec![0.0f32; SCRATCH_VALUES - SCRATCH_VALUES % channels.max(1)];
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                while let Some(command) = commands.pop() {
                    match command {
                        Command::Play(voice) => {
                            mixer.add(voice);
                        }
                        Command::Stop(category, name) => {
                            mixer.stop_matching(category, name.as_deref());
                        }
                    }
                }
                mixer.set_listener(listener.load());
                for chunk in data.chunks_mut(scratch.len()) {
                    let part = &mut scratch[..chunk.len()];
                    mixer.render(part, channels);
                    for (out, value) in chunk.iter_mut().zip(part.iter()) {
                        *out = T::from_sample(*value);
                    }
                }
                voices.store(mixer.active(), Ordering::Relaxed);
            },
            move |error| {
                if matches!(
                    error.kind(),
                    cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated
                ) {
                    // The worker opens another and logs it once.
                    lost.store(true, Ordering::Relaxed);
                } else {
                    log::warn!("audio stream: {error}");
                }
            },
            None,
        )
        .map_err(|e| e.to_string())
}

/// The shortest time between two tries to open the output again.
const REOPEN_PAUSE: Duration = Duration::from_secs(2);

/// Whether to try opening the output now: at once the first time, then every [`REOPEN_PAUSE`].
fn try_now(needed: bool, since_last_try: Option<Duration>) -> bool {
    needed && since_last_try.is_none_or(|since| since >= REOPEN_PAUSE)
}

/// The worker's side of what it shares with [`Audio`].
struct WorkerEnds {
    volumes: Arc<Volumes>,
    listener: Arc<SharedListener>,
    active: Arc<AtomicBool>,
    track: Arc<TrackState>,
    requests: Receiver<Request>,
}

fn worker<F: SoundFiles>(files: F, catalog: Catalog, ends: WorkerEnds, voices: usize) {
    let WorkerEnds {
        volumes,
        listener,
        active,
        track,
        requests,
    } = ends;
    let commands = Arc::new(ArrayQueue::new(voices * 2));
    let mut output = match open_output(
        commands.clone(),
        volumes.clone(),
        listener.clone(),
        None,
        voices,
    ) {
        Ok(output) => output,
        Err(error) => {
            log::warn!("audio disabled: {error}");
            return;
        }
    };
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0x9E37_79B9, |d| d.as_nanos() as u64);
    let mut core = Core::new(
        files,
        catalog,
        volumes.clone(),
        commands.clone(),
        output.rate,
        seed,
    );
    let mut device: Option<String> = None;
    let mut needs_reopening = false;
    let mut last_try: Option<Instant> = None;
    let mut failure_logged = false;
    let started = Instant::now();
    let mut idle = Idle::new();
    active.store(true, Ordering::Relaxed);
    log::info!("audio output at {} Hz", output.rate);
    loop {
        if output.lost.swap(false, Ordering::Relaxed) {
            needs_reopening = true;
            if !failure_logged {
                log::warn!("the audio device went away, opening one again");
                failure_logged = true;
            }
        }
        let wait = if core.streaming() {
            STREAM_TICK
        } else {
            IDLE_TICK
        };
        let mut asked = false;
        let request = requests.recv_timeout(wait).inspect(|_| asked = true);
        match request {
            Ok(Request::Device(name)) => {
                if name != device {
                    device = name;
                    needs_reopening = true;
                    last_try = None;
                    failure_logged = false;
                }
            }
            Ok(Request::Play(request)) => core.play(&request),
            Ok(Request::PlayLive(request, live)) => core.play_live(&request, live),
            Ok(Request::Music(context)) => {
                core.set_music(context, started.elapsed().as_secs_f64());
            }
            Ok(Request::PlayTrack(event)) => {
                let file = core.play_track(&event);
                if let Ok(mut slot) = track.file.lock() {
                    *slot = file;
                }
            }
            Ok(Request::StopTrack) => core.stop_track(),
            Ok(Request::Record { event, at }) => core.play_record(&event, at),
            Ok(Request::StopRecord(at)) => core.stop_record(at),
            Ok(Request::StopAllRecords) => core.stop_all_records(),
            Ok(Request::StopSound { category, name }) => {
                core.stop_sound(category, name.as_deref());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if try_now(needs_reopening, last_try.map(|at| at.elapsed())) {
            last_try = Some(Instant::now());
            // The old stream's voices go with it.
            match open_output(
                commands.clone(),
                volumes.clone(),
                listener.clone(),
                device.as_deref(),
                voices,
            ) {
                Ok(opened) => {
                    core.stop_sound(None, None);
                    core.set_output_rate(opened.rate);
                    drop(std::mem::replace(&mut output, opened).stream);
                    idle = Idle::new();
                    needs_reopening = false;
                }
                Err(error) => {
                    if !failure_logged {
                        log::warn!("cannot open the audio device: {error}");
                        failure_logged = true;
                    }
                }
            }
        } else if !needs_reopening && last_try.is_some_and(|at| at.elapsed() >= REOPEN_PAUSE) {
            // It has held for a while: a later failure is a new one.
            failure_logged = false;
        }
        core.tick(started.elapsed().as_secs_f64());
        let heard = asked && volumes.get(Category::Master) > 0.0;
        let busy = heard || core.streaming() || !commands.is_empty();
        idle.update(&output, busy);
        track.playing.store(core.track_playing(), Ordering::Relaxed);
    }
    active.store(false, Ordering::Relaxed);
    drop(output.stream);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_output_is_tried_at_once_and_then_every_two_seconds() {
        assert!(!try_now(false, None));
        assert!(try_now(true, None));
        assert!(!try_now(true, Some(Duration::from_millis(1999))));
        assert!(try_now(true, Some(REOPEN_PAUSE)));
        assert!(!try_now(false, Some(REOPEN_PAUSE)));
    }

    #[test]
    fn devices_of_one_name_are_numbered() {
        let mut names: Vec<String> = Vec::new();
        for name in ["First", "Speakers", "First", "Second", "First"] {
            let free = numbered(name, |name| names.iter().any(|taken| taken == name));
            names.push(free);
        }
        assert_eq!(
            names,
            ["First", "Speakers", "First #2", "Second", "First #3"]
        );
    }
}
