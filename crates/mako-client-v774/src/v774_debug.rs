//! The F3 debug screen of the 1.21.11 client: a gray translucent line
//! background behind each line, the player state on the left and the block
//! under the crosshair on the right.

use mako_render::{Ui, Weight, rgb, rgba};
use winit::keyboard::KeyCode;

use crate::keybinds::Bind;
use crate::v774_debug_charts::{Chart, Samples};
use crate::v774_debug_counts::{
    ChunkCounts, EntityCounts, Heights, SpawnCounts, difficulty_line, sound_line,
};
use crate::v774_debug_fluid::LookedFluid;
use crate::v774_debug_options::{Entries, Entry};
use crate::v774_settings::{BindCategory, ModernBind, ModernOptions};

const TEXT_SIZE: f32 = 8.0;
const MARGIN: f32 = 2.0;
const TEXT_COLOR: u32 = 0xdddddd;
/// `true` and `false` of a property (`l01_fluid`, oracle run 52340086864).
const TRUE_COLOR: u32 = 0x54fc54;
const FALSE_COLOR: u32 = 0xfc5454;
const BACKGROUND: u32 = 0x505050;
const BACKGROUND_ALPHA: f32 = 0.56;
pub const VERSION: &str = "Minecraft 1.21.11 (Mako Client)";
pub const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";

/// The block under the crosshair as the debug screen lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub block: [i32; 3],
    pub state_name: String,
}

pub struct Snapshot {
    pub fps: u32,
    /// The frame limit; `None` for unlimited.
    pub fps_limit: Option<u32>,
    pub vsync: bool,
    /// `off`, `fast` or `fancy`.
    pub clouds: &'static str,
    pub biome_blend: u8,
    /// Resident memory and total memory of the machine, in MB, when known.
    pub memory: Option<(u64, u64)>,
    pub dimension: String,
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub target: Option<Target>,
    /// Reduced Debug Info hides where the player is and the crosshair's axes.
    pub reduced: bool,
    /// The graphics adapter and the window, for the right column.
    pub gpu: Option<GpuInfo>,
    pub server: Server,
    /// Packets sent and received per second.
    pub packets: (u32, u32),
    /// Window pixels per GUI pixel.
    pub gui_scale: f32,
    /// `<cores>x <model>` of the processor, when known.
    pub cpu: Option<String>,
    /// The entries that are off by default; each has text only when it is asked for.
    pub more: More,
}

/// Whose server the game is on.
#[derive(Debug, Clone, PartialEq)]
pub enum Server {
    /// The integrated one and its average tick time in ms.
    Own(f32),
    /// Another one and the name of its software.
    Remote(String),
}

/// What the entries that are off by default say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct More {
    pub biome: Option<String>,
    pub entities: Option<EntityCounts>,
    /// Mobs by spawn category, in the own world only.
    pub spawns: Option<SpawnCounts>,
    pub chunks: Option<ChunkCounts>,
    /// Regional and clamped regional difficulty and the day time, in the own world only.
    pub difficulty: Option<((f32, f32), i64)>,
    pub heights: Option<Heights>,
    pub particles: Option<usize>,
    /// Samples and streams that play.
    pub sounds: Option<[u32; 2]>,
    /// Sky and block light at the feet.
    pub light: Option<(u8, u8)>,
    /// The block under the crosshair up to 20 blocks away, and the entity.
    pub looked_block: Option<Looked>,
    pub looked_entity: Option<String>,
    pub looked_fluid: Option<LookedFluid>,
}

/// The block under the crosshair with its state and tags.
#[derive(Debug, Clone, PartialEq)]
pub struct Looked {
    pub at: [i32; 3],
    pub state: String,
    pub tags: Vec<String>,
}

/// What the right column says about the graphics adapter.
pub struct GpuInfo {
    pub display: (u32, u32),
    /// The adapter's vendor, as the Display line names it.
    pub vendor: String,
    /// The adapter's name, with its driver in parentheses when it has one.
    pub name: String,
    /// The graphics API and its driver, as the OpenGL line gives them.
    pub api: String,
}

/// The processor line of this machine, read once (`<cores>x <model name>`).
pub fn read_cpu() -> Option<String> {
    let cpu = mako_sysmem::cpu()?;
    Some(format!("{}x {}", cpu.threads, cpu.name))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub text: String,
    /// The headline of a block, fluid or entity under the crosshair.
    pub underlined: bool,
    /// Where a `true` or `false` starts that has a colour, and which.
    flag: Option<(usize, bool)>,
}

impl Line {
    pub fn headline(text: String) -> Self {
        Self {
            text,
            underlined: true,
            flag: None,
        }
    }

    /// `key: value` of a block or fluid.
    pub fn property(key: &str, value: &str) -> Self {
        let flag = value.parse().ok().map(|on| (key.len() + 2, on));
        Self {
            text: format!("{key}: {value}"),
            underlined: false,
            flag,
        }
    }
}

impl From<String> for Line {
    fn from(text: String) -> Self {
        Self {
            text,
            underlined: false,
            flag: None,
        }
    }
}

impl From<&str> for Line {
    fn from(text: &str) -> Self {
        text.to_string().into()
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Lines {
    pub left: Vec<Line>,
    pub right: Vec<Line>,
}

/// Name of the horizontal direction a yaw faces, with the axis it points
/// along (yaw 0 faces south, positive Z).
pub fn facing(yaw: f32) -> &'static str {
    match ((yaw.rem_euclid(360.0) + 45.0) / 90.0) as i32 % 4 {
        0 => "south (Towards positive Z)",
        1 => "west (Towards negative X)",
        2 => "north (Towards negative Z)",
        _ => "east (Towards positive X)",
    }
}

fn wrapped(degrees: f32) -> f32 {
    let wrapped = degrees.rem_euclid(360.0);
    if wrapped >= 180.0 {
        wrapped - 360.0
    } else {
        wrapped
    }
}

/// `Chunk: <chunk x> <section> <chunk z> [<x> <z> in r.<rx>.<rz>.mca]`, the position's chunk and the
/// region file that holds it (real 1.21.11 frame, oracle run 50525203301).
pub fn chunk_line(block: [i32; 3]) -> String {
    let [x, y, z] = block;
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    format!(
        "Chunk: {} {} {} [{} {} in r.{}.{}.mca]",
        cx,
        y.div_euclid(16),
        cz,
        cx.rem_euclid(32),
        cz.rem_euclid(32),
        cx.div_euclid(32),
        cz.div_euclid(32)
    )
}

/// `Section-relative: 00 04 00`, the position inside its 16 block section, two digits each.
pub fn section_line(block: [i32; 3]) -> String {
    let [x, y, z] = block.map(|v| v.rem_euclid(16));
    format!("Section-relative: {x:02} {y:02} {z:02}")
}

/// Splits `minecraft:oak_stairs[facing=east,half=bottom]` into the block name
/// and its property pairs.
pub fn split_state(name: &str) -> (&str, Vec<(&str, &str)>) {
    let Some((block, rest)) = name.split_once('[') else {
        return (name, Vec::new());
    };
    let pairs = rest
        .trim_end_matches(']')
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    (block, pairs)
}

fn looked_lines(looked: &Looked) -> Vec<Line> {
    let [x, y, z] = looked.at;
    let (name, properties) = split_state(&looked.state);
    let mut lines = vec![
        Line::headline(format!("Targeted Block: {x}, {y}, {z}")),
        name.into(),
    ];
    lines.extend(
        properties
            .iter()
            .map(|(key, value)| Line::property(key, value)),
    );
    lines.extend(looked.tags.iter().map(|tag| Line::from(format!("#{tag}"))));
    lines
}

/// The position group: the place without its section, then the section line.
fn position_lines(snapshot: &Snapshot, place: bool, section: bool) -> Vec<Line> {
    let [x, y, z] = snapshot.position;
    let block = [x, y, z].map(|v| v.floor() as i32);
    let mut lines = Vec::new();
    if place {
        lines.extend([
            format!("XYZ: {x:.3} / {y:.5} / {z:.3}").into(),
            format!("Block: {} {} {}", block[0], block[1], block[2]).into(),
            chunk_line(block).into(),
            format!(
                "Facing: {} ({:.1} / {:.1})",
                facing(snapshot.yaw),
                wrapped(snapshot.yaw),
                snapshot.pitch
            )
            .into(),
            Line::from(format!("{} FC: 0", snapshot.dimension)),
        ]);
    }
    if section {
        lines.push(section_line(block).into());
    }
    lines
}

/// The text of the debug screen for the entries that are `on`. `charts` is the line about the
/// charts while the screen is open.
///
/// Read from 14 real frames with different entries on (oracle runs 52136582654 and 52139258582):
/// the frame rate leads the left column and the version the right one. The single lines come in
/// the order of their ids, the first half of them (rounded up) on the left. The groups come in the
/// order of theirs, again the first half on the left, and a group without text counts too.
pub fn build(snapshot: &Snapshot, on: &dyn Fn(Entry) -> bool, charts: Option<String>) -> Lines {
    let more = &snapshot.more;
    let mut lines: Vec<Line> = Vec::new();
    let mut single = |entry, text: Option<Line>| {
        if on(entry) {
            lines.extend(text);
        }
    };
    let biome = more.biome.as_ref();
    single(
        Entry::Biome,
        biome.map(|name| format!("Biome: {name}").into()),
    );
    single(
        Entry::ChunkRenderStats,
        more.chunks.map(|count| count.line().into()),
    );
    single(
        Entry::EntityRenderStats,
        more.entities.map(|count| count.line().into()),
    );
    single(
        Entry::EntitySpawnCounts,
        more.spawns.map(|count| count.line().into()),
    );
    single(
        Entry::LocalDifficulty,
        more.difficulty
            .map(|(hard, day)| difficulty_line(hard, day).into()),
    );
    single(
        Entry::ParticleRenderStats,
        more.particles.map(|count| format!("P: {count}").into()),
    );
    single(
        Entry::SimplePerformanceImpactors,
        Some(format!(" {}-clouds B: {}", snapshot.clouds, snapshot.biome_blend).into()),
    );
    // The real client's `Filtering:` line; there is no such filtering mode here.
    single(Entry::SimplePerformanceImpactors, Some("".into()));
    let (tx, rx) = snapshot.packets;
    let server = match &snapshot.server {
        Server::Own(ms) => format!("Integrated server @ {ms:.1}/50.0 ms, {tx} tx, {rx} rx"),
        Server::Remote(brand) => format!("\"{brand}\" server, {tx} tx, {rx} rx"),
    };
    single(
        Entry::SoundMood,
        more.sounds.map(|playing| sound_line(playing).into()),
    );
    single(Entry::Tps, Some(server.into()));

    let mut groups: Vec<Vec<Line>> = Vec::new();
    let mut group = |shown: bool, text: Vec<Line>| {
        if shown {
            groups.push(text);
        }
    };
    group(on(Entry::ChunkGenerationStats), Vec::new());
    let own_server = matches!(snapshot.server, Server::Own(_));
    group(
        on(Entry::Heightmap),
        more.heights.map_or_else(Vec::new, |heights| {
            heights.lines(own_server).map(Line::from).into()
        }),
    );
    group(
        on(Entry::LightLevels),
        more.light
            .map(|(sky, block)| {
                let light = sky.max(block);
                format!("Client Light: {light} ({sky} sky, {block} block)").into()
            })
            .into_iter()
            .collect(),
    );
    let block = more.looked_block.as_ref();
    group(
        on(Entry::LookingAtBlock),
        block.map_or_else(Vec::new, looked_lines),
    );
    group(
        on(Entry::LookingAtEntity),
        more.looked_entity.as_ref().map_or_else(Vec::new, |name| {
            vec![
                Line::headline("Targeted Entity".into()),
                name.as_str().into(),
            ]
        }),
    );
    group(
        on(Entry::LookingAtFluid),
        more.looked_fluid.map_or_else(Vec::new, LookedFluid::lines),
    );
    // The JVM's allocation rate and allocated lines have no equivalent in a Rust process; they stay
    // empty and keep the rows below where the real client has them.
    let memory = snapshot.memory.map_or_else(Line::default, |(used, total)| {
        format!("Mem: {}% {used}/{total}MB", used * 100 / total.max(1)).into()
    });
    group(
        on(Entry::Memory),
        vec![memory, Line::default(), Line::default()],
    );
    let (place, section) = (on(Entry::PlayerPosition), on(Entry::PlayerSectionPosition));
    group(place || section, position_lines(snapshot, place, section));
    let mut specs = Vec::new();
    if snapshot.cpu.is_some() || snapshot.gpu.is_some() {
        // The runtime line the real client fills with its Java version: there is no Java.
        specs.push(Line::default());
        let cpu = snapshot.cpu.as_ref();
        specs.push(cpu.map_or_else(Line::default, |cpu| format!("CPU: {cpu}").into()));
    }
    if let Some(gpu) = &snapshot.gpu {
        let (width, height) = gpu.display;
        specs.extend([
            Line::from(format!("Display: {width}x{height} ({})", gpu.vendor)),
            gpu.name.as_str().into(),
            gpu.api.as_str().into(),
        ]);
    }
    group(on(Entry::SystemSpecs), specs);

    let limit = snapshot
        .fps_limit
        .map_or_else(|| "inf".to_string(), |limit| limit.to_string());
    let vsync = if snapshot.vsync { " vsync" } else { "" };
    let mut left: Vec<Line> = Vec::new();
    let mut right: Vec<Line> = Vec::new();
    if on(Entry::Fps) {
        left.push(format!("{} fps T: {limit}{vsync}", snapshot.fps).into());
    }
    if on(Entry::GameVersion) {
        right.push(VERSION.into());
    }
    let half = lines.len().div_ceil(2);
    let tail = lines.split_off(half);
    let half = groups.len().div_ceil(2);
    let last = groups.split_off(half);
    for (column, lines, groups) in [(&mut left, lines, groups), (&mut right, tail, last)] {
        for block in std::iter::once(lines).chain(groups) {
            if block.is_empty() {
                continue;
            }
            if !column.is_empty() {
                column.push(Line::default());
            }
            column.extend(block);
        }
    }
    if let Some(charts) = charts {
        if !left.is_empty() {
            left.extend([Line::default(), Line::default()]);
        }
        left.extend([Line::from(charts), "To edit: press [F3+F6]".into()]);
    }
    Lines { left, right }
}

/// How far away the debug screen's block is looked for.
pub const LOOK_DISTANCE: f64 = 20.0;

/// Frames per second over the last full second.
#[derive(Debug, Default)]
pub struct FpsCounter {
    frames: u32,
    elapsed: f32,
    shown: u32,
    /// Resident and total memory in MB, read once a second.
    memory: Option<(u64, u64)>,
    /// Packets sent and received since the second began, and over the last full second.
    tx: std::cell::Cell<u32>,
    rx: std::cell::Cell<u32>,
    tx_shown: u32,
    rx_shown: u32,
    /// How long the last frames took, in ms.
    pub times: Samples,
}

/// This process's resident memory and the machine's total, in MB.
fn read_memory() -> Option<(u64, u64)> {
    const MB: u64 = 1024 * 1024;
    Some((
        mako_sysmem::process_memory()? / MB,
        mako_sysmem::total_memory()? / MB,
    ))
}

impl FpsCounter {
    pub fn advance(&mut self, dt: f32) {
        self.frames += 1;
        self.elapsed += dt;
        if self.elapsed >= 1.0 {
            self.shown = (self.frames as f32 / self.elapsed).round() as u32;
            self.frames = 0;
            self.elapsed = 0.0;
            self.memory = read_memory();
            self.tx_shown = self.tx.take();
            self.rx_shown = self.rx.take();
        }
    }

    pub fn fps(&self) -> u32 {
        self.shown
    }

    pub fn memory(&self) -> Option<(u64, u64)> {
        self.memory
    }

    pub fn count_tx(&self) {
        self.tx.set(self.tx.get() + 1);
    }

    pub fn count_rx(&self) {
        self.rx.set(self.rx.get() + 1);
    }

    /// Packets sent and received per second.
    pub fn packets(&self) -> (u32, u32) {
        (self.tx_shown, self.rx_shown)
    }
}

/// F3 state: a tap of the Toggle Overlay key shows the screen, a combo with another debug key
/// does not. Both keys are binds (`key.debug.overlay`, `key.debug.modifier`, F3 by default), and
/// every bound debug key is a combo key while the modifier is held.
#[derive(Debug, Default)]
pub struct DebugScreen {
    shown: bool,
    /// The modifier key is held.
    modifier_down: bool,
    /// The overlay key is held.
    overlay_down: bool,
    combo: bool,
    action: Option<DebugAction>,
    /// F3+B and F3+G, which stay on with the screen closed.
    pub hitboxes: bool,
    pub chunk_borders: bool,
    pub frames: FpsCounter,
    /// The frame and server tick charts of F3+2.
    charts: bool,
    /// The ping chart of F3+3, which takes the place of the other two.
    ping_chart: bool,
    pub pings: Samples,
    /// Bytes per second, a sample for every tick.
    pub bandwidth: Samples,
    pub entries: Entries,
}

/// What a key pressed with the debug modifier asks the game to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugAction {
    ReloadChunks,
    Hitboxes,
    ClearChat,
    CopyLocation,
    ChunkBorders,
    AdvancedTooltips,
    CopyData,
    Spectate,
    FocusPause,
    VersionInfo,
    ReloadPacks,
    Switcher,
    Options,
    FpsCharts,
    PingChart,
}

/// Each action with the bind that starts it.
const ACTIONS: [(ModernBind, DebugAction); 15] = [
    (ModernBind::DebugNetworkCharts, DebugAction::PingChart),
    (ModernBind::DebugOptions, DebugAction::Options),
    (ModernBind::DebugFpsCharts, DebugAction::FpsCharts),
    (ModernBind::DebugGameMode, DebugAction::Switcher),
    (ModernBind::DebugReloadChunk, DebugAction::ReloadChunks),
    (ModernBind::DebugShowHitboxes, DebugAction::Hitboxes),
    (ModernBind::DebugClearChat, DebugAction::ClearChat),
    (ModernBind::DebugCopyLocation, DebugAction::CopyLocation),
    (ModernBind::DebugShowChunkBorders, DebugAction::ChunkBorders),
    (
        ModernBind::DebugAdvancedTooltips,
        DebugAction::AdvancedTooltips,
    ),
    (ModernBind::DebugCopyData, DebugAction::CopyData),
    (ModernBind::DebugSpectate, DebugAction::Spectate),
    (ModernBind::DebugFocusPause, DebugAction::FocusPause),
    (ModernBind::DebugDumpVersion, DebugAction::VersionInfo),
    (ModernBind::DebugReloadPacks, DebugAction::ReloadPacks),
];

fn action_for(code: KeyCode, binds: &ModernOptions) -> Option<DebugAction> {
    let key = Bind::Key(code);
    ACTIONS
        .iter()
        .find(|(bind, _)| binds.bind(*bind) == key)
        .map(|&(_, action)| action)
}

/// Keys that count as combo keys whatever the debug binds say: the vanilla F3 combo keys that
/// have no bind of their own.
fn fixed_combo_key(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::F1
            | KeyCode::F2
            | KeyCode::F5
            | KeyCode::F7
            | KeyCode::F8
            | KeyCode::F9
            | KeyCode::F10
            | KeyCode::F11
            | KeyCode::F12
    )
}

fn is_combo_key(code: KeyCode, binds: &ModernOptions) -> bool {
    let key = Bind::Key(code);
    fixed_combo_key(code)
        || ModernBind::ALL.iter().any(|&bind| {
            bind.category() == BindCategory::Debug
                && !matches!(bind, ModernBind::DebugOverlay | ModernBind::DebugModifier)
                && binds.bind(bind) == key
        })
}

impl DebugScreen {
    /// Flips the screen as a tap of the overlay key does.
    pub fn toggle(&mut self) {
        self.shown = !self.shown;
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// F3+2: the charts come with the screen, which it opens when it was closed.
    pub fn toggle_charts(&mut self) {
        self.charts = !(self.charts && self.shown);
        self.ping_chart &= !self.charts;
        self.shown = true;
    }

    /// F3+3, the same way.
    pub fn toggle_ping_chart(&mut self) {
        self.ping_chart = !(self.ping_chart && self.shown);
        self.charts &= !self.ping_chart;
        self.shown = true;
    }

    /// Whether the tick chart and the ping chart are on screen.
    pub fn charts_shown(&self) -> (bool, bool) {
        (self.shown && self.charts, self.shown && self.ping_chart)
    }

    pub fn on(&self, entry: Entry, reduced: bool) -> bool {
        self.entries.on(entry, self.shown, reduced)
    }

    /// Whether the screen or one of its lines shows.
    pub fn drawn(&self) -> bool {
        self.shown || self.entries.any_always()
    }

    /// Feeds a key event. Returns true when the debug screen used the key, so
    /// the game must not act on it (the overlay and modifier keys and the keys of a combo).
    pub fn key(
        &mut self,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
        binds: &ModernOptions,
        reduced: bool,
    ) -> bool {
        let key = Bind::Key(code);
        let is_overlay = binds.bind(ModernBind::DebugOverlay) == key;
        let is_modifier = binds.bind(ModernBind::DebugModifier) == key;
        if is_overlay || is_modifier {
            if repeat {
                return true;
            }
            if pressed {
                self.combo = false;
                self.modifier_down |= is_modifier;
                self.overlay_down |= is_overlay;
            } else {
                if is_overlay && self.overlay_down && !self.combo {
                    self.shown = !self.shown;
                }
                if is_overlay {
                    self.overlay_down = false;
                }
                if is_modifier {
                    self.modifier_down = false;
                }
            }
            return true;
        }
        if self.modifier_down && pressed && is_combo_key(code, binds) {
            // With Reduced Debug Info these two do nothing, and letting go of F3 toggles the
            // screen (`reduced`, oracle run 52123398076).
            let action = action_for(code, binds);
            if reduced
                && matches!(
                    action,
                    Some(DebugAction::Hitboxes | DebugAction::ChunkBorders)
                )
            {
                return true;
            }
            self.combo = true;
            if !repeat {
                self.action = action;
            }
            return true;
        }
        false
    }

    /// The debug modifier is held.
    #[cfg(feature = "dev")]
    pub fn combining(&self) -> bool {
        self.modifier_down
    }

    /// Escape with the debug modifier held counts as a combination.
    pub fn use_escape(&mut self) -> bool {
        self.combo |= self.modifier_down;
        self.modifier_down
    }

    pub fn take_action(&mut self) -> Option<DebugAction> {
        self.action.take()
    }

    pub fn release_keys(&mut self) {
        self.modifier_down = false;
        self.overlay_down = false;
        self.combo = false;
    }

    pub fn draw(&self, ui: &mut Ui, snapshot: &Snapshot, ticks: &Samples) {
        let on = |entry| self.on(entry, snapshot.reduced);
        if on(Entry::Crosshair) {
            draw_axes(ui, snapshot);
        }
        // Only the own server tells its tick times, only another one costs bandwidth (oracle runs
        // 52139258582 and 52145570307).
        let own = matches!(snapshot.server, Server::Own(_));
        let charts = self.shown.then(|| {
            let state = |on| if on { "visible" } else { "hidden" };
            let (frames, network) = if own {
                ("FPS + TPS", "Ping")
            } else {
                ("FPS", "Bandwidth + Ping")
            };
            format!(
                "Debug charts: [F3+1] Profiler hidden; [F3+2] {frames} {}; [F3+3] {network} {}",
                state(self.charts),
                state(self.ping_chart)
            )
        });
        let lines = build(snapshot, &on, charts);
        let (width, _) = ui.size();
        for (row, line) in lines.left.iter().enumerate() {
            draw_line(ui, row, line, |_| MARGIN);
        }
        for (row, line) in lines.right.iter().enumerate() {
            draw_line(ui, row, line, |text| width - text - MARGIN);
        }
        if self.shown && self.charts {
            let limit = snapshot.fps_limit;
            Chart::Frames { limit }.draw(ui, &self.frames.times);
            if own {
                Chart::Ticks.draw(ui, ticks);
            }
        }
        if self.shown && self.ping_chart {
            if !own {
                Chart::Bandwidth.draw(ui, &self.bandwidth);
            }
            Chart::Pings.draw(ui, &self.pings);
        }
    }
}

fn draw_line(ui: &mut Ui, row: usize, line: &Line, x: impl Fn(f32) -> f32) {
    if line.text.is_empty() {
        return;
    }
    let step = ui.line_height(TEXT_SIZE) + 1.0;
    let y = MARGIN + row as f32 * step;
    let width = ui.text_width(&line.text, TEXT_SIZE, Weight::Regular);
    let x = x(width);
    let background = rgba(BACKGROUND, BACKGROUND_ALPHA);
    ui.rect(x - 1.0, y - 1.0, width + 2.0, step, background, 0.0);
    let (plain, flag) = line
        .text
        .split_at(line.flag.map_or(line.text.len(), |(from, _)| from));
    ui.text(x, y, plain, TEXT_SIZE, Weight::Regular, rgb(TEXT_COLOR));
    if let Some((_, on)) = line.flag {
        let x = x + ui.text_width(plain, TEXT_SIZE, Weight::Regular);
        let color = if on { TRUE_COLOR } else { FALSE_COLOR };
        ui.text(x, y, flag, TEXT_SIZE, Weight::Regular, rgb(color));
    }
    if line.underlined {
        ui.rect(x - 1.0, y + 8.0, width + 1.0, 1.0, rgb(TEXT_COLOR), 0.0);
    }
}

/// The length of an axis of the crosshair gizmo across the view, in window pixels, measured on the
/// real client's frames (oracle run 50532798736, scenarios `10_gz_a` to `14_gz_e`).
const AXIS_REACH: f32 = 7.0;
/// Pixels from the centre that the gizmo can touch.
const GIZMO_HALF: usize = 10;
const GIZMO_SIDE: usize = GIZMO_HALF * 2;

/// The colour of each pixel around the window's centre, row by row from the top.
type Gizmo = [[Option<u32>; GIZMO_SIDE]; GIZMO_SIDE];

/// The three world axes as the camera sees them: X red, Y green, Z blue, each a 2 pixel line in a
/// 4 pixel black one. A line covers the pixels whose centre lies in the rectangle from the centre
/// to its tip, and is depth tested: its depth runs from 0 at the centre to how far the tip points
/// away, and at equal depth the colours win over the black.
fn gizmo(yaw: f32, pitch: f32) -> Gizmo {
    let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
    let forward = [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    // right = forward x up, camera up = right x forward.
    let right = [-forward[2], 0.0, forward[0]];
    let norm = (right[0] * right[0] + right[2] * right[2]).sqrt().max(1e-6);
    let right = [right[0] / norm, 0.0, right[2] / norm];
    let up = [
        right[1] * forward[2] - right[2] * forward[1],
        right[2] * forward[0] - right[0] * forward[2],
        right[0] * forward[1] - right[1] * forward[0],
    ];
    let axes = [
        ([1.0f32, 0.0, 0.0], 0xff0000),
        ([0.0, 1.0, 0.0], 0x00ff00),
        ([0.0, 0.0, 1.0], 0x7f7fff),
    ];
    let mut pixels: Gizmo = [[None; GIZMO_SIDE]; GIZMO_SIDE];
    let mut depths = [[f32::INFINITY; GIZMO_SIDE]; GIZMO_SIDE];
    for (width, outline) in [(4.0f32, true), (2.0, false)] {
        for (axis, color) in axes {
            let dot = |v: [f32; 3]| axis[0] * v[0] + axis[1] * v[1] + axis[2] * v[2];
            let (dx, dy) = (dot(right) * AXIS_REACH, -dot(up) * AXIS_REACH);
            let length = (dx * dx + dy * dy).sqrt();
            if length < 0.5 {
                continue;
            }
            let (ux, uy) = (dx / length, dy / length);
            let depth = dot(forward);
            for (row, (pixels, depths)) in pixels.iter_mut().zip(&mut depths).enumerate() {
                for (column, (pixel, nearest)) in pixels.iter_mut().zip(depths).enumerate() {
                    let x = column as f32 + 0.5 - GIZMO_HALF as f32;
                    let y = row as f32 + 0.5 - GIZMO_HALF as f32;
                    let along = x * ux + y * uy;
                    let across = y * ux - x * uy;
                    if along < -1e-3
                        || along > length + 1e-3
                        || across <= -width / 2.0
                        || across > width / 2.0
                    {
                        continue;
                    }
                    let z = depth * (along / length).clamp(0.0, 1.0);
                    if z <= *nearest + 5e-4 {
                        *nearest = z;
                        *pixel = Some(if outline { 0x000000 } else { color });
                    }
                }
            }
        }
    }
    pixels
}

fn draw_axes(ui: &mut Ui, snapshot: &Snapshot) {
    let (width, height) = ui.size();
    let px = 1.0 / snapshot.gui_scale.max(1.0);
    let left = width / 2.0 - GIZMO_HALF as f32 * px;
    let top = height / 2.0 - GIZMO_HALF as f32 * px;
    for (row, pixels) in gizmo(snapshot.yaw, snapshot.pitch).iter().enumerate() {
        let mut start = 0;
        for run in pixels.chunk_by(|a, b| a == b) {
            if let Some(color) = run[0] {
                ui.rect(
                    left + start as f32 * px,
                    top + row as f32 * px,
                    run.len() as f32 * px,
                    px,
                    rgb(color),
                    0.0,
                );
            }
            start += run.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_combination_asks_for_its_action_and_does_not_close_the_screen() {
        let binds = ModernOptions::default();
        let mut screen = DebugScreen::default();
        assert!(!screen.key(KeyCode::KeyB, true, false, &binds, false));
        screen.key(KeyCode::F3, true, false, &binds, false);
        for (code, action) in [
            (KeyCode::KeyB, DebugAction::Hitboxes),
            (KeyCode::KeyG, DebugAction::ChunkBorders),
            (KeyCode::KeyH, DebugAction::AdvancedTooltips),
        ] {
            assert!(screen.key(code, true, false, &binds, false));
            assert_eq!(screen.take_action(), Some(action));
            assert!(screen.key(code, true, true, &binds, false));
            assert_eq!(screen.take_action(), None);
        }
        screen.key(KeyCode::F3, false, false, &binds, false);
        assert!(!screen.shown());
    }

    fn snapshot(target: Option<Target>) -> Snapshot {
        Snapshot {
            fps: 144,
            fps_limit: Some(120),
            vsync: true,
            clouds: "fancy",
            biome_blend: 2,
            memory: Some((478, 3996)),
            gpu: None,
            server: Server::Own(1.0),
            packets: (22, 30),
            gui_scale: 2.0,
            cpu: None,
            dimension: "minecraft:overworld".into(),
            position: [10.5, 64.0, -3.25],
            yaw: 180.0,
            pitch: 12.34,
            target,
            reduced: false,
            more: More::default(),
        }
    }

    const CHARTS: &str = "Debug charts: [F3+1] Profiler hidden";

    /// The open screen with the default entries.
    fn built(snapshot: &Snapshot) -> Lines {
        let entries = Entries::default();
        let on = |entry| entries.on(entry, true, snapshot.reduced);
        build(snapshot, &on, Some(CHARTS.into()))
    }

    /// Rows with text as `#`, up to the charts' line, as the real frames were read.
    fn rows(lines: &[Line]) -> String {
        lines
            .iter()
            .take_while(|line| line.text != CHARTS)
            .map(|line| if line.text.is_empty() { '.' } else { '#' })
            .collect()
    }

    /// The columns of the real client with these entries on (oracle runs 52136582654
    /// `debug_six-f3`, `debug_performance-f3` and 52139258582 `entries_place-f3`,
    /// `entries_less-f3`, `entries_entity-f3`). The lines a Rust process does not have (Filtering,
    /// the JVM's memory and version, and entries without text yet) are empty here.
    #[test]
    fn entries_stand_in_the_columns_of_the_real_client() {
        let looked = Looked {
            at: [0, 3, 2],
            state: "minecraft:oak_log[axis=y]".into(),
            tags: vec!["minecraft:logs".into()],
        };
        let snapshot = Snapshot {
            cpu: Some("4x CPU".into()),
            gpu: Some(GpuInfo {
                display: (854, 480),
                vendor: "Mesa".into(),
                name: "llvmpipe".into(),
                api: "Vulkan".into(),
            }),
            more: More {
                biome: Some("minecraft:the_void".into()),
                entities: Some(EntityCounts::default()),
                light: Some((15, 1)),
                looked_block: Some(looked),
                looked_entity: Some("minecraft:cow".into()),
                ..More::default()
            },
            ..snapshot(None)
        };
        use Entry::*;
        let defaults = Entries::default();
        let with = |extra: &[Entry], without: &[Entry]| {
            let on = |entry| {
                !without.contains(&entry)
                    && (defaults.on(entry, true, false) || extra.contains(&entry))
            };
            let lines = build(&snapshot, &on, Some(CHARTS.into()));
            (rows(&lines.left), rows(&lines.right))
        };
        let columns = |left: &str, right: &str| (left.to_string(), right.to_string());
        assert_eq!(with(&[], &[]), columns("#.#..#...######..", "#.#..####"));
        // The empty group of chunk_generation_stats counts: only memory is left of the middle.
        assert_eq!(
            with(&[Biome, ChunkGenerationStats, EntityRenderStats], &[]),
            columns("#.###.#....", "#..#.######..####")
        );
        assert_eq!(
            with(&[Heightmap, LightLevels], &[]),
            columns("#.#..#.#....", "#.#.######..####")
        );
        assert_eq!(
            with(&[Biome], &[Memory]),
            columns("#.##.######..", "#..#..####")
        );
        assert_eq!(
            with(&[LookingAtBlock, LookingAtEntity], &[]),
            columns("#.#..####.##.#....", "#.#.######..####")
        );
        let (left, right) = with(&[], &[GameVersion, PlayerPosition, PlayerSectionPosition]);
        assert!(
            right.starts_with("#.") && left.starts_with("#.#."),
            "{left} {right}"
        );
    }

    #[test]
    fn a_looked_at_block_has_an_underlined_headline() {
        let looked = Looked {
            at: [0, 3, -2],
            state: "minecraft:oak_log[axis=y]".into(),
            tags: vec!["minecraft:logs".into()],
        };
        let lines = looked_lines(&looked);
        let text: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(
            text,
            [
                "Targeted Block: 0, 3, -2",
                "minecraft:oak_log",
                "axis: y",
                "#minecraft:logs"
            ]
        );
        assert!(lines[0].underlined && !lines[1].underlined);
    }

    #[test]
    fn the_charts_open_and_leave_with_the_screen() {
        let mut screen = DebugScreen::default();
        screen.toggle_charts();
        assert!(screen.shown() && screen.charts);
        screen.toggle_charts();
        assert!(screen.shown() && !screen.charts);
        screen.toggle_charts();
        screen.toggle();
        assert_eq!(screen.charts_shown(), (false, false));
        screen.toggle_charts();
        assert_eq!(screen.charts_shown(), (true, false));
        screen.toggle_ping_chart();
        assert_eq!(screen.charts_shown(), (false, true));
        screen.toggle_charts();
        assert_eq!(screen.charts_shown(), (true, false));
    }

    #[test]
    fn left_column_lists_the_player_state() {
        let lines = built(&snapshot(None));
        assert_eq!(lines.left[0].text, "144 fps T: 120 vsync");
        assert_eq!(lines.left[2].text, " fancy-clouds B: 2");
        assert!(lines.left.contains(&"Mem: 11% 478/3996MB".into()));
        assert!(
            lines
                .left
                .contains(&"XYZ: 10.500 / 64.00000 / -3.250".into())
        );
        assert!(lines.left.contains(&"Block: 10 64 -4".into()));
        assert!(
            lines
                .left
                .contains(&"Chunk: 0 4 -1 [0 31 in r.0.-1.mca]".into())
        );
        assert!(
            lines
                .left
                .contains(&"Facing: north (Towards negative Z) (-180.0 / 12.3)".into())
        );
        assert!(lines.left.contains(&"minecraft:overworld FC: 0".into()));
        assert!(lines.left.contains(&"Section-relative: 10 00 12".into()));
        assert_eq!(lines.left.last().unwrap().text, "To edit: press [F3+F6]");
        assert_eq!(rows(&lines.right), "#.#");
        assert_eq!(
            lines.right[2].text,
            "Integrated server @ 1.0/50.0 ms, 22 tx, 30 rx"
        );
        let remote = Snapshot {
            server: Server::Remote("Paper".into()),
            ..snapshot(None)
        };
        assert_eq!(
            built(&remote).right[2].text,
            "\"Paper\" server, 22 tx, 30 rx"
        );
        assert_eq!(lines.right[0].text, VERSION);
    }

    /// The pixels around the crosshair as letters, rows -7 to 6 and columns -8 to 7 from the
    /// window's centre.
    fn gizmo_rows(yaw: f32, pitch: f32) -> Vec<String> {
        gizmo(yaw, pitch)[GIZMO_HALF - 7..GIZMO_HALF + 7]
            .iter()
            .map(|row| {
                row[GIZMO_HALF - 8..GIZMO_HALF + 8]
                    .iter()
                    .map(|pixel| match pixel {
                        Some(0x000000) => '#',
                        Some(0xff0000) => 'R',
                        Some(0x00ff00) => 'G',
                        Some(_) => 'B',
                        None => '.',
                    })
                    .collect()
            })
            .collect()
    }

    /// The real client's pixels for the same two views (oracle run 50532798736, `10_gz_a` and
    /// `12_gz_c`).
    #[test]
    fn the_crosshair_axes_cover_the_real_pixels() {
        assert_eq!(
            gizmo_rows(0.0, 0.0),
            [
                "......#GG#......",
                "......#GG#......",
                "......#GG#......",
                "......#GG#......",
                "......#GG#......",
                ".######GG#......",
                ".RRRRRRGG#......",
                ".RRRRRRR........",
                ".#######........",
                "................",
                "................",
                "................",
                "................",
                "................",
            ]
        );
        assert_eq!(
            gizmo_rows(0.0, -45.0),
            [
                "................",
                "................",
                "......#GG#......",
                "......#GG#......",
                "......#GG#......",
                ".#######G#......",
                ".RRRRRRRG#......",
                ".RRRRRRRB#......",
                ".#######B#......",
                "......#BB#......",
                "......#BB#......",
                "......#BB#......",
                "................",
                "................",
            ]
        );
    }

    /// Real frames `reduced-f3` and `reduced-hitboxes`, oracle run 52123398076.
    #[test]
    fn reduced_debug_info_hides_the_place_and_two_combinations() {
        let whole = built(&snapshot(None)).left;
        let less = built(&Snapshot {
            reduced: true,
            ..snapshot(None)
        })
        .left;
        assert_eq!(whole.len(), less.len() + 5);
        for row in ["XYZ:", "Block:", "Chunk:", "Facing:", "FC:"] {
            assert!(whole.iter().any(|line| line.text.contains(row)), "{row}");
            assert!(!less.iter().any(|line| line.text.contains(row)), "{row}");
        }
        assert!(
            less.iter()
                .any(|line| line.text.starts_with("Section-relative:"))
        );
        let binds = ModernOptions::default();
        let mut screen = DebugScreen::default();
        screen.key(KeyCode::F3, true, false, &binds, true);
        assert!(screen.key(KeyCode::KeyG, true, false, &binds, true));
        assert_eq!(screen.take_action(), None);
        screen.key(KeyCode::F3, false, false, &binds, true);
        assert!(screen.shown());
    }

    #[test]
    fn facing_follows_the_yaw_quadrants() {
        assert!(facing(0.0).starts_with("south"));
        assert!(facing(90.0).starts_with("west"));
        assert!(facing(-180.0).starts_with("north"));
        assert!(facing(-90.0).starts_with("east"));
        assert!(facing(44.0).starts_with("south"));
        assert!(facing(46.0).starts_with("west"));
    }

    #[test]
    fn chunk_line_names_the_region_file_below_zero() {
        assert_eq!(
            chunk_line([-1, -64, -17]),
            "Chunk: -1 -4 -2 [31 30 in r.-1.-1.mca]"
        );
        assert_eq!(section_line([-1, -64, -17]), "Section-relative: 15 00 15");
    }

    #[test]
    fn a_targeted_block_adds_no_line_to_the_default_screen() {
        let target = Target {
            block: [1, 70, -2],
            state_name: "minecraft:lever[face=wall]".into(),
        };
        assert_eq!(built(&snapshot(Some(target))), built(&snapshot(None)));
    }

    #[test]
    fn state_names_without_properties_split_cleanly() {
        assert_eq!(split_state("minecraft:stone"), ("minecraft:stone", vec![]));
        assert_eq!(
            split_state("minecraft:lever[face=wall]"),
            ("minecraft:lever", vec![("face", "wall")])
        );
    }

    #[test]
    fn fps_is_averaged_over_a_second() {
        let mut counter = FpsCounter::default();
        for _ in 0..3 {
            counter.advance(0.25);
        }
        assert_eq!(counter.fps(), 0);
        counter.advance(0.25);
        assert_eq!(counter.fps(), 4);
    }

    #[test]
    fn tapping_f3_toggles_the_screen() {
        let mut screen = DebugScreen::default();
        let binds = ModernOptions::default();
        assert!(screen.key(KeyCode::F3, true, false, &binds, false));
        assert!(!screen.shown());
        assert!(screen.key(KeyCode::F3, false, false, &binds, false));
        assert!(screen.shown());
        screen.key(KeyCode::F3, true, false, &binds, false);
        screen.key(KeyCode::F3, false, false, &binds, false);
        assert!(!screen.shown());
    }

    #[test]
    fn a_combo_swallows_the_key_and_does_not_toggle() {
        let mut screen = DebugScreen::default();
        let binds = ModernOptions::default();
        screen.key(KeyCode::F3, true, false, &binds, false);
        assert!(screen.key(KeyCode::F2, true, false, &binds, false));
        assert!(screen.key(KeyCode::F1, true, false, &binds, false));
        assert!(screen.key(KeyCode::KeyB, true, false, &binds, false));
        assert!(!screen.key(KeyCode::KeyW, true, false, &binds, false));
        screen.key(KeyCode::F3, false, false, &binds, false);
        assert!(!screen.shown());
        assert!(!screen.key(KeyCode::F2, true, false, &binds, false));
    }

    #[test]
    fn repeats_of_f3_do_not_start_a_new_press() {
        let mut screen = DebugScreen::default();
        let binds = ModernOptions::default();
        screen.key(KeyCode::F3, true, false, &binds, false);
        screen.key(KeyCode::KeyG, true, false, &binds, false);
        screen.key(KeyCode::F3, true, true, &binds, false);
        screen.key(KeyCode::F3, false, false, &binds, false);
        assert!(!screen.shown());
    }

    #[test]
    fn rebinding_the_overlay_and_modifier_keys_moves_f3() {
        let mut binds = ModernOptions::default();
        binds.set_bind(ModernBind::DebugOverlay, Bind::Key(KeyCode::F9));
        binds.set_bind(ModernBind::DebugModifier, Bind::Key(KeyCode::F8));
        let mut screen = DebugScreen::default();
        // F3 is an ordinary key now.
        assert!(!screen.key(KeyCode::F3, true, false, &binds, false));
        assert!(!screen.key(KeyCode::F3, false, false, &binds, false));
        assert!(!screen.shown());
        // F9 taps the screen on and off.
        assert!(screen.key(KeyCode::F9, true, false, &binds, false));
        assert!(screen.key(KeyCode::F9, false, false, &binds, false));
        assert!(screen.shown());
        screen.key(KeyCode::F9, true, false, &binds, false);
        screen.key(KeyCode::F9, false, false, &binds, false);
        assert!(!screen.shown());
        // F8 is the modifier: a bound debug key is swallowed while it is held, not before.
        assert!(!screen.key(KeyCode::KeyB, true, false, &binds, false));
        screen.key(KeyCode::F8, true, false, &binds, false);
        assert!(screen.key(KeyCode::KeyB, true, false, &binds, false));
        assert!(!screen.key(KeyCode::KeyW, true, false, &binds, false));
        screen.key(KeyCode::F8, false, false, &binds, false);
        assert!(!screen.key(KeyCode::KeyB, true, false, &binds, false));
    }

    #[test]
    fn a_rebound_combo_key_is_the_one_swallowed() {
        let mut binds = ModernOptions::default();
        binds.set_bind(ModernBind::DebugShowHitboxes, Bind::Key(KeyCode::KeyX));
        let mut screen = DebugScreen::default();
        screen.key(KeyCode::F3, true, false, &binds, false);
        assert!(screen.key(KeyCode::KeyX, true, false, &binds, false));
        // Hitboxes used to be B; with nothing else on B it is a plain key now.
        assert!(!screen.key(KeyCode::KeyB, true, false, &binds, false));
        screen.key(KeyCode::F3, false, false, &binds, false);
        assert!(!screen.shown(), "the combo key cancelled the tap");
    }
}
