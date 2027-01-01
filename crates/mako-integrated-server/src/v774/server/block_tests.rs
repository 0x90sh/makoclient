//! Recorded scenes of the real server (`1.21.11-block-changes`, `1.21.11-block-base`), played by ours and
//! compared line by line: every change, update, waiting tick and event in its order.

use std::fmt::Write as _;
use std::path::PathBuf;

use mako_protocol::v774::entities::serverbound::UseItemOn;
use mako_protocol::v774::play::serverbound as play_sb;
use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry};
use serde_json::{Map, Value, json};

use super::super::save::SavesV774;
use super::hostile_tests::{OWNER, command, joining};
use super::tests::state_with;
use super::*;
use crate::save::GameMode;

#[allow(dead_code)]
#[path = "../../../../mako-difftest/tests/block_log/mod.rs"]
mod block_log;
#[allow(dead_code)]
#[path = "../../../../mako-difftest/tests/game_blocks/mod.rs"]
mod game_blocks;

use block_log::BlockLog;

const ITEMS: [&str; 6] = ["stone", "dirt", "sand", "gravel", "torch", "oak_door"];
/// The ticks that pass before the log begins, so that nothing waits any more.
const SETTLE: u32 = 20;

/// What the player does by hand right after a tick, with the packet the recorded client sent for it.
#[derive(Clone, Copy)]
pub(super) enum Hand {
    /// Clicks the top of a block.
    Use([i32; 3]),
}

pub(super) struct Stage {
    pub(super) state: State,
    _owner: Receiver<Vec<u8>>,
    scene: Value,
    recorded: BlockLog,
    lines: Vec<String>,
}

fn difftest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mako-difftest")
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The scene file is named with a number in front.
fn scene_file(folder: &str, scene: &str) -> Value {
    let files = std::fs::read_dir(difftest().join("scenarios").join(folder)).unwrap();
    let end = format!("_{scene}.json");
    let mut paths = files.map(|file| file.unwrap().path());
    let path = paths.find(|path| path.to_str().unwrap().ends_with(&end));
    serde_json::from_str(&read(path.unwrap())).unwrap()
}

/// A state as a scene names it: properties that are missing have their default, and what the block holds
/// (`barrel{Items:[...]}`) is left out.
pub(super) fn state_of(blocks: &BlockRegistry, text: &str) -> u32 {
    let text = text.split('{').next().unwrap_or(text);
    let (name, properties) = text.split_once('[').unwrap_or((text, ""));
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let mut state = blocks.default_state(&format!("minecraft:{name}")).unwrap();
    for pair in properties.trim_end_matches(']').split(',') {
        if let Some((key, value)) = pair.split_once('=') {
            state = blocks.with_property(state, key, value).unwrap();
        }
    }
    state
}

fn corner(at: &Value) -> [i32; 3] {
    serde_json::from_value(at.clone()).unwrap()
}

pub(super) fn config() -> ServerConfig {
    let items: Map<String, Value> = ITEMS
        .map(|name| (format!("minecraft:{name}"), json!({})))
        .into_iter()
        .collect();
    let items = ItemRegistry::from_items_report(json!(items).to_string().as_bytes()).unwrap();
    let blocks = game_blocks::game().unwrap().registry;
    ServerConfig {
        game_mode: GameMode::Creative,
        commands: true,
        one_player: true,
        item_blocks: item_blocks(&items, &blocks),
        items: Arc::new(items),
        blocks: Arc::new(blocks),
        ..Default::default()
    }
}

impl Stage {
    /// The blocks of a scene as they were when its log began, and the player where it stood.
    pub(super) fn set(folder: &str, scene: &str) -> Self {
        let trace = difftest().join("traces").join(folder);
        let text = read(trace.join(format!("{scene}.block-log.json")));
        let recorded = BlockLog::parse(&text).unwrap();
        recorded.check().unwrap();
        let lines = serde_json::from_str::<Value>(&text).unwrap()["log"].clone();
        let scene = scene_file(folder, scene);
        let config = config();
        let blocks = config.blocks.clone();
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
        world.set_registry(blocks.clone());
        for filled in scene["blocks"].as_array().unwrap() {
            let ([x0, y0, z0], [x1, y1, z1]) = (corner(&filled["from"]), corner(&filled["to"]));
            let state = state_of(&blocks, filled["state"].as_str().unwrap());
            for (y, z) in (y0..=y1).flat_map(|y| (z0..=z1).map(move |z| (y, z))) {
                for x in x0..=x1 {
                    assert!(world.set_block(x, y, z, state));
                }
            }
        }
        let [low, high] = recorded.area;
        for y in low[1]..=high[1] {
            for z in low[2]..=high[2] {
                for x in low[0]..=high[0] {
                    let name = block_log::state_at(&recorded.start, [x, y, z]);
                    assert!(world.set_block(x, y, z, state_of(&blocks, name)));
                }
            }
        }
        let mut state = state_with(config, world);
        state.time_of_day = 6000;
        let (tx, owner) = crossbeam_channel::unbounded();
        state.handle(Inbound::Open(OWNER, Outlet::new(tx, None), None));
        for payload in joining("Owner", 7) {
            state.handle(Inbound::Packet(OWNER, payload));
        }
        let mut stage = Self {
            state,
            _owner: owner,
            scene,
            recorded,
            lines: serde_json::from_value(lines).unwrap(),
        };
        stage.run("difficulty peaceful");
        stage.run("tp 0.5 4 0.5");
        for _ in 0..SETTLE {
            stage.state.tick();
        }
        stage
    }

    pub(super) fn run(&mut self, typed: &str) {
        let payload = command(typed).encode().unwrap();
        self.state.handle(Inbound::Packet(OWNER, payload));
    }

    /// The button of the recording is pressed after the tick that the log names.
    fn hand(&mut self, hand: Hand) {
        let payload = match hand {
            Hand::Use([x, y, z]) => UseItemOn {
                hand: 0,
                location: BlockPos { x, y, z },
                direction: 1,
                cursor: [0.5, 0.125, 0.5],
                inside_block: false,
                world_border_hit: false,
                sequence: 1,
            }
            .encode(),
        };
        self.state.handle(Inbound::Packet(OWNER, payload.unwrap()));
    }

    /// Only the first ticks of the scene.
    pub(super) fn until(mut self, ticks: u32) -> Self {
        let later = |line: &String| {
            let tick = line.strip_prefix('@').and_then(|tick| tick.parse().ok());
            tick.is_some_and(|tick: u32| tick > ticks)
        };
        let end = self.lines.iter().position(later);
        self.lines.truncate(end.unwrap_or(self.lines.len()));
        self.recorded.ticks = ticks;
        self
    }

    /// Plays the scene as it was recorded and returns our log.
    fn play(&mut self, hands: &[(u32, Hand)]) -> Vec<String> {
        let at = self.scene["block_log"]["at"].take();
        let (area, updates) = (self.recorded.area, self.recorded.updates);
        self.state.world.log.start(area, updates);
        for tick in 1..=self.recorded.ticks {
            self.state.world.log.tick_starts();
            self.state.tick();
            self.state.world.log.close();
            let now = at.as_array().into_iter().flatten();
            for action in now.filter(|action| action["tick"] == tick) {
                for typed in action["commands"].as_array().into_iter().flatten() {
                    let typed = typed.as_str().unwrap();
                    self.state.world.log.command(typed);
                    self.run(typed);
                    self.state.world.log.close();
                }
            }
            for (_, hand) in hands.iter().filter(|(at, _)| *at == tick) {
                self.hand(*hand);
            }
        }
        self.state.world.log.take()
    }

    /// Where our log leaves the recorded one, with the lines before it.
    pub(super) fn check(self, hands: &[(u32, Hand)]) {
        self.check_lines(hands, |_| true);
    }

    /// The same, but only with the lines that `counts` takes.
    pub(super) fn check_lines(self, hands: &[(u32, Hand)], counts: fn(&str) -> bool) {
        self.check_as(hands, |line| counts(line).then(|| line.into()));
    }

    /// The same for the lines that `line` picks, in its words: what chance decides is left out.
    pub(super) fn check_as(mut self, hands: &[(u32, Hand)], line: impl Fn(&str) -> Option<String>) {
        let ours = self.play(hands);
        let ours: Vec<String> = ours.iter().filter_map(|text| line(text)).collect();
        self.lines = self.lines.iter().filter_map(|text| line(text)).collect();
        if ours == self.lines {
            return;
        }
        let same = ours.iter().zip(&self.lines).take_while(|(a, b)| a == b);
        let same = same.count();
        let mut text = format!(
            "{}: {same} of {} lines are the same, then",
            self.scene["name"],
            self.lines.len()
        );
        for (who, lines) in [("real", &self.lines), ("ours", &ours)] {
            let _ = write!(text, "\n  {who}:");
            let shown = lines.iter().take(same + 6).skip(same.saturating_sub(3));
            for (index, line) in (same.saturating_sub(3)..).zip(shown) {
                let mark = if index == same { ">" } else { " " };
                let _ = write!(text, "\n  {mark} {line}");
            }
        }
        panic!("{text}");
    }
}

const CHANGES: &str = "1.21.11-block-changes";
const BASE: &str = "1.21.11-block-base";
const ORDER: &str = "1.21.11-block-order";

#[test]
fn a_torch_breaks_in_the_moment_its_block_goes() {
    Stage::set(CHANGES, "torch_support").check(&[]);
}

/// Where a step of a chain causes more steps, those come before all that waits (`branches`), change by change
/// (`two_changes`).
#[test]
fn what_a_step_causes_comes_before_what_waits() {
    Stage::set(BASE, "branches").check(&[]);
    Stage::set(ORDER, "two_changes").check(&[]);
}

/// 513 in a row vanish: the first change and 512 shape updates, one behind the other. A change that an update
/// causes begins the count again, and updates have no such end.
#[test]
fn a_row_of_shape_updates_ends_and_a_row_of_updates_does_not() {
    Stage::set(BASE, "chain").check(&[]);
    for scene in ["snake", "one_rail", "snake_rails", "rails"] {
        Stage::set(ORDER, scene).check(&[]);
    }
}

/// So many blocks go that no new steps are taken into the line any more. What waits in it still runs, and the
/// next chain begins anew.
#[test]
fn the_longest_chain_stops_asking_where_the_real_one_does() {
    Stage::set(ORDER, "million").check(&[]);
}

#[test]
fn sand_falls_two_ticks_after_its_support_is_gone() {
    Stage::set(CHANGES, "sand_support").check(&[]);
}

#[test]
fn a_button_comes_out_by_itself_and_not_when_it_is_gone() {
    let hands = [(11, Hand::Use([0, 4, 2])), (26, Hand::Use([-2, 4, 2]))];
    Stage::set(BASE, "button_alone").check(&hands);
}

/// A tick waits for a block at a place. Who asks twice gets one, and another block there gets its own.
#[test]
fn a_tick_waits_for_one_block_at_one_place() {
    Stage::set(BASE, "asked_twice").check(&[]);
}

#[test]
fn commands_tell_the_neighbours_as_in_the_real_game() {
    // Then comes a `/clone`.
    Stage::set(BASE, "commands").until(44).check(&[]);
}

/// Nobody gets round the limit, and what is left runs in the next tick.
#[test]
fn no_more_ticks_run_at_once_than_in_the_real_game() {
    Stage::set(BASE, "flood").check(&[]);
}

const BUTTON_AT: (i32, i32, i32) = (1, -60, 3);

struct Saved {
    _temp: tempfile::TempDir,
    saves: SavesV774,
    folder: String,
    config: ServerConfig,
}

impl Saved {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(temp.path().join("saves")));
        let made = saves.create("Test", 0, GameMode::Creative, WorldTypeV774::Flat, 0);
        let (folder, _) = made.unwrap();
        Self {
            _temp: temp,
            saves,
            folder,
            config: config(),
        }
    }

    fn target(&self) -> SaveTarget {
        let (blocks, items) = (self.config.blocks.clone(), self.config.items.clone());
        self.saves.open_locked(&self.folder, blocks, items).unwrap()
    }

    /// Opens the world as the game does, with a player in it.
    fn open(&self) -> (LocalServer, LocalConnection) {
        let flat = FlatBlocks::from_registry(&self.config.blocks);
        let server = LocalServer::spawn_saved(self.config.clone(), flat, self.target()).unwrap();
        let player = server.connect().unwrap();
        for payload in joining("Owner", 7) {
            player.send(payload).unwrap();
        }
        (server, player)
    }

    fn name(&self, server: &LocalServer, (x, y, z): (i32, i32, i32)) -> String {
        let state = server.block(x, y, z).unwrap().unwrap();
        self.config.blocks.state_name(state).unwrap()
    }
}

/// The real server keeps what waits in the chunk: a repeater that was on its way goes on when the world is
/// opened again.
#[test]
fn what_waits_goes_on_when_the_world_is_opened_again() {
    let saved = Saved::new();
    let (x, y, z) = BUTTON_AT;
    let button = "minecraft:oak_button[face=floor,facing=north,powered=false]";
    let typed = play_sb::ChatCommand {
        command: format!("setblock {x} {y} {z} {button}"),
    };
    {
        let (server, player) = saved.open();
        player.send(typed.encode().unwrap()).unwrap();
        let click = super::hostile_tests::use_on(x, y, z);
        player.send(click.encode().unwrap()).unwrap();
        let pressed = saved.name(&server, BUTTON_AT);
        assert!(pressed.contains("powered=true"), "{pressed}");
        drop(player);
        server.shutdown().unwrap();
    }
    let (server, _player) = saved.open();
    let opened = saved.name(&server, BUTTON_AT);
    assert!(
        opened.contains("powered=true"),
        "it came out while the world was closed: {opened}"
    );
    std::thread::sleep(Duration::from_secs(4));
    let later = saved.name(&server, BUTTON_AT);
    assert!(later.contains("powered=false"), "it hangs: {later}");
}

/// Blocks of a world from before anything could wait. None has a tick, so none moves by itself.
#[test]
fn an_old_world_does_not_begin_to_move_when_it_is_opened() {
    const ODD: [(i32, i32, i32, &str); 8] = [
        (2, -50, 2, "sand"),
        (4, -50, 2, "torch"),
        (8, -60, 8, "water"),
        (2, -60, 12, "lava"),
        (12, -60, 6, "stone_button[face=floor,powered=true]"),
        (6, -50, 6, "redstone_lamp[lit=true]"),
        (4, -60, 14, "repeater[powered=true]"),
        (14, -50, 14, "oak_leaves[distance=3,persistent=false]"),
    ];
    let saved = Saved::new();
    let blocks = saved.config.blocks.clone();
    let flat = FlatBlocks::from_registry(&blocks);
    let mut world = ServerWorld::flat(Dimension::OVERWORLD, flat);
    for (x, y, z, name) in ODD {
        assert!(world.set_block(x, y, z, state_of(&blocks, name)));
    }
    let mut target = saved.target();
    let sections = world.chunk_diff(0, 0).unwrap();
    target.chunks.insert(0, 0, SavedChunkV774 { sections });
    target.save_chunks(true).unwrap();
    drop(target);
    for _ in 0..2 {
        let (server, player) = saved.open();
        std::thread::sleep(Duration::from_secs(2));
        for (x, y, z, name) in ODD {
            let wanted = blocks.state_name(state_of(&blocks, name));
            assert_eq!(Some(saved.name(&server, (x, y, z))), wanted);
        }
        drop(player);
        server.shutdown().unwrap();
    }
}

/// A change at the edge of what is there asks beside it, and no chunk may be made for that. Water, dust and
/// waiting ticks at the edge made none in the real game.
#[test]
fn a_change_at_the_edge_makes_no_chunk() {
    let config = config();
    let blocks = config.blocks.clone();
    let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
    world.set_registry(blocks.clone());
    let (sand, torch) = (state_of(&blocks, "sand"), state_of(&blocks, "torch"));
    for (at, state) in [(0, sand), (15, sand), (7, torch)] {
        assert!(world.set_block(at, -40, at, state));
    }
    let mut state = state_with(config, world);
    assert_eq!(state.world.loaded_chunks(), 1);
    for at in [0, 15] {
        let stone = state_of(&blocks, "stone");
        drop(state.set_block(
            BlockPos {
                x: at,
                y: -40,
                z: 15 - at,
            },
            stone,
        ));
    }
    for _ in 0..60 {
        state.tick();
    }
    assert_eq!(state.world.loaded_chunks(), 1);
}

/// Not for the repository: times.
pub(super) fn timed(what: &str, run: impl FnOnce()) {
    let begun = Instant::now();
    run();
    println!("MEASURE {what}: {:.3} ms", begun.elapsed().as_secs_f64() * 1000.0);
}

#[test]
fn measure_common() {
    let mut stage = Stage::set("1.21.11-block-order", "million");
    for round in 0..3 {
        for block in ["stone", "air", "torch", "chest", "air"] {
            timed(&format!("fill 32768 {block} {round}"), || stage.run(&format!("fill 0 5 0 31 36 31 {block}")));
        }
        timed(&format!("fill 32768 stone destroy {round}"), || stage.run("fill 0 5 0 31 36 31 stone destroy"));
        timed(&format!("fill 32768 air {round}"), || stage.run("fill 0 5 0 31 36 31 air"));
    }
    timed("1000 setblocks", || for i in 0..1000 { stage.run(if i % 2 == 0 { "setblock 3 9 3 stone" } else { "setblock 3 9 3 air" }) });
    for _ in 0..7000 { stage.state.tick(); }
    timed("10000 ticks flat world", || (0..10000).for_each(|_| stage.state.tick()));
    let mut config = config();
    config.view_distance = 16;
    let mut world = ServerWorld::generated_current(Dimension::OVERWORLD, &config.blocks, 7);
    world.set_registry(config.blocks.clone());
    timed("33 x 33 chunks made", || for x in -16..=16 { for z in -16..=16 { world.block(x * 16, 0, z * 16); } });
    let mut state = state_with(config, world);
    let (tx, _owner) = crossbeam_channel::unbounded();
    state.handle(Inbound::Open(OWNER, Outlet::new(tx, None), None));
    for payload in joining("Owner", 7) { state.handle(Inbound::Packet(OWNER, payload)); }
    state.handle(Inbound::Packet(OWNER, command("difficulty peaceful").encode().unwrap()));
    for _ in 0..2000 { state.tick(); }
    println!("MEASURE chunks {}", state.world.loaded_chunks());
    for _ in 0..3 { timed("2000 ticks normal world view 16", || (0..2000).for_each(|_| state.tick())); }
}
