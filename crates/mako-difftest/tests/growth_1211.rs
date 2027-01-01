//! Plants, farmland, grass and leaves that the real 1.21.11 server left to random ticks for a while
//! (`tools/server-probe/growth.py` and `growth_more.py`, their runs are named in the trace), built
//! again in an own world that gets as many of them.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mako_integrated_server::v774::{
    FlatBlocks, LocalConnection, LocalServer, SavesV774, ServerConfig,
};
use mako_protocol::packet::{Handshake, NextState, Packet, packet_id};
use mako_protocol::v774::PROTOCOL;
use mako_protocol::v774::configuration::{clientbound as cfg_cb, serverbound as cfg_sb};
use mako_protocol::v774::entities::serverbound::UseItemOn;
use mako_protocol::v774::hud::clientbound::LevelEvent;
use mako_protocol::v774::login::{LoginAcknowledged, LoginStart, LoginSuccess};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::{clientbound as play_cb, serverbound as play_sb};
use mako_world_v774::{BlockRegistry, BlockState, ItemRegistry};
use serde_json::Value;

#[allow(dead_code)]
mod game_blocks;

const WAIT: Duration = Duration::from_secs(20);
const PLOTS: &str = "plots.json";
const BONE_MEAL: &str = "bone_meal.json";
/// Level Event of the sparkle that bone meal makes.
const SPARKLE: i32 = 1505;
const ITEMS: &[u8] = br#"{"minecraft:bone_meal": {"components": {"minecraft:item_name":
    {"translate": "item.minecraft.bone_meal"}, "minecraft:max_stack_size": 64}}}"#;
/// The ticks one test lets pass: many, so that one more or less is not seen.
const TICKS: i64 = 160;
const SECTION_BLOCKS: f64 = 4096.0;
/// The plots stand well above the ground of a flat world.
const BOTTOM: i32 = -48;
const TOP: i32 = 304;
const ENOUGH: usize = 900;

fn state(blocks: &BlockRegistry, text: &str) -> BlockState {
    let (name, properties) = text.split_once('[').unwrap_or((text, ""));
    let mut state = blocks.default_state(name).unwrap();
    for pair in properties.trim_end_matches(']').split(',') {
        if let Some((key, value)) = pair.split_once('=') {
            state = blocks.with_property(state, key, value).unwrap();
        }
    }
    state
}

struct World {
    server: LocalServer,
    player: LocalConnection,
}

impl World {
    fn new(blocks: &BlockRegistry) -> Self {
        let config = ServerConfig {
            blocks: Arc::new(blocks.clone()),
            items: Arc::new(ItemRegistry::from_items_report(ITEMS).unwrap()),
            commands: true,
            one_player: true,
            view_distance: 10,
            ..ServerConfig::default()
        };
        Self::join(LocalServer::spawn(config, FlatBlocks::from_registry(blocks)).unwrap())
    }

    fn join(server: LocalServer) -> Self {
        let player = server.connect().unwrap();
        let world = Self { server, player };
        world.send(&Handshake {
            protocol_version: PROTOCOL,
            server_address: "localhost".into(),
            server_port: 25565,
            next_state: NextState::Login,
        });
        world.send(&LoginStart {
            name: "Farmer".into(),
            uuid: 7,
        });
        LoginSuccess::decode(&world.player.recv_timeout(WAIT).unwrap()).unwrap();
        world.send(&LoginAcknowledged);
        loop {
            let payload = world.player.recv_timeout(WAIT).unwrap();
            match packet_id(&payload).unwrap() {
                cfg_cb::KnownPacks::ID => {
                    world.send(&cfg_sb::ClientInformation::default());
                    world.send(&cfg_sb::KnownPacks { packs: Vec::new() });
                }
                cfg_cb::FinishConfiguration::ID => break,
                _ => {}
            }
        }
        world.send(&cfg_sb::AcknowledgeFinishConfiguration);
        world.run("difficulty peaceful");
        world.run("time set noon");
        world
    }

    fn send(&self, packet: &impl Packet) {
        self.player.send(packet.encode().unwrap()).unwrap();
    }

    /// The answers of the server to a command: what each is, and its first number.
    fn run(&self, typed: &str) -> Vec<(String, Option<i64>)> {
        self.run_and_look(typed).0
    }

    /// The same, and where it sparkled since the last command.
    fn run_and_look(&self, typed: &str) -> (Vec<(String, Option<i64>)>, Vec<BlockPos>) {
        for command in [typed, "list"] {
            self.send(&play_sb::ChatCommand {
                command: command.into(),
            });
        }
        let (mut answers, mut sparkles) = (Vec::new(), Vec::new());
        loop {
            let payload = self.player.recv_timeout(WAIT).unwrap();
            if packet_id(&payload).unwrap() == LevelEvent::ID {
                let event = LevelEvent::decode(&payload).unwrap();
                if (event.event, event.data, event.global) == (SPARKLE, 15, false) {
                    sparkles.push(event.location);
                }
            }
            if packet_id(&payload).unwrap() != play_cb::SystemChat::ID {
                continue;
            }
            let line = play_cb::SystemChat::decode(&payload).unwrap().content;
            let Some(kind) = line.get("translate").and_then(Nbt::as_str) else {
                continue;
            };
            if kind == "commands.list.players" {
                return (answers, sparkles);
            }
            let number = match line.get("with") {
                Some(Nbt::List(with)) => with.iter().find_map(number),
                Some(Nbt::IntArray(with)) => with.first().map(|&n| n.into()),
                _ => None,
            };
            answers.push((kind.to_string(), number));
        }
    }

    fn age(&self) -> i64 {
        let answers = self.run("time query gametime");
        answers.iter().find_map(|(_, number)| *number).unwrap()
    }

    fn random_ticks(&self, speed: i64) -> Result<(), String> {
        let answers = self.run(&format!("gamerule random_tick_speed {speed}"));
        if answers
            .iter()
            .any(|(kind, _)| kind == "commands.gamerule.set")
        {
            return Ok(());
        }
        Err(format!(
            "the game rule random_tick_speed cannot be set: {answers:?}"
        ))
    }

    fn put(&self, [x, y, z]: [i32; 3], state: BlockState) {
        self.server.set_block(BlockPos { x, y, z }, state).unwrap();
    }

    /// Uses the held item on the top of a block.
    fn use_on(&self, [x, y, z]: [i32; 3]) {
        self.send(&UseItemOn {
            hand: 0,
            location: BlockPos { x, y, z },
            direction: 1,
            cursor: [0.5, 1.0, 0.5],
            inside_block: false,
            world_border_hit: false,
            sequence: 1,
        });
    }

    /// Lets the world go on with about `picks` random ticks for each block; how many it were.
    fn grow(&self, picks: f64) -> Result<f64, String> {
        let speed = (picks * SECTION_BLOCKS / TICKS as f64).round() as i64;
        let begin = self.age();
        self.random_ticks(speed)?;
        let deadline = Instant::now() + WAIT * 6;
        while self.age() < begin + TICKS {
            if Instant::now() > deadline {
                return Err("the world stands still".into());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let ticks = self.age() - begin;
        self.random_ticks(0)?;
        Ok(speed as f64 * ticks as f64 / SECTION_BLOCKS)
    }
}

fn number(nbt: &Nbt) -> Option<i64> {
    match nbt {
        Nbt::Int(n) => Some((*n).into()),
        Nbt::Compound(entries) => entries.iter().find_map(|(_, inner)| number(inner)),
        Nbt::String(text) => text.parse().ok(),
        _ => None,
    }
}

struct Plot {
    name: String,
    picks: f64,
    height: i32,
    fill: Vec<([i32; 6], BlockState)>,
    cells: Vec<[i32; 3]>,
    seen: BTreeMap<BlockState, f64>,
}

fn numbers<const N: usize>(value: &Value) -> [i32; N] {
    std::array::from_fn(|i| value[i].as_i64().unwrap() as i32)
}

fn trace(file: &str) -> Value {
    let traces = Path::new(env!("CARGO_MANIFEST_DIR")).join("traces/1.21.11-growth");
    serde_json::from_slice(&std::fs::read(traces.join(file)).unwrap()).unwrap()
}

fn plots(blocks: &BlockRegistry, group: &str) -> Vec<Plot> {
    let all = trace(PLOTS);
    let plots = all["groups"][group].as_array().unwrap();
    let plots = plots.iter().map(|plot| {
        let fill = plot["fill"].as_array().unwrap().iter();
        let cells = plot["cells"].as_array().unwrap().iter();
        let mut seen = BTreeMap::new();
        for (text, count) in plot["seen"].as_object().unwrap() {
            *seen.entry(state(blocks, text)).or_default() += count.as_f64().unwrap();
        }
        Plot {
            name: plot["name"].as_str().unwrap().into(),
            picks: plot["picks"].as_f64().unwrap(),
            height: plot["height"].as_i64().unwrap() as i32,
            fill: fill
                .map(|row| (numbers(row), state(blocks, row[6].as_str().unwrap())))
                .collect(),
            cells: cells.map(numbers).collect(),
            seen,
        }
    });
    plots.collect()
}

/// Builds the plots of a group that get the same number of random ticks side by side, lets them
/// grow and compares how many of the cells hold which block.
fn compare(group: &str) {
    let blocks = game_blocks::game().unwrap().registry;
    let mut by_picks: BTreeMap<u64, Vec<Plot>> = BTreeMap::new();
    for plot in plots(&blocks, group) {
        by_picks.entry(plot.picks.to_bits()).or_default().push(plot);
    }
    let mut wrong = Vec::new();
    for plots in by_picks.into_values() {
        let world = World::new(&blocks);
        if let Err(reason) = world.random_ticks(0) {
            panic!("{group}: {reason}");
        }
        for (index, plot) in plots.iter().enumerate() {
            let tiles = tiles(plot);
            for tile in 0..tiles {
                let corner = corner(index, tile, plot.height);
                for &([x0, y0, z0, x1, y1, z1], state) in &plot.fill {
                    for (y, z) in (y0..=y1).flat_map(|y| (z0..=z1).map(move |z| (y, z))) {
                        for x in x0..=x1 {
                            world
                                .server
                                .set_block(at(corner, [x, y, z]), state)
                                .unwrap();
                        }
                    }
                }
            }
            // No light from above, as under the next tile.
            let lid = corner(index, tiles, plot.height);
            let stone = blocks.default_state("stone").unwrap();
            for cell in (0..256).map(|i| [i % 16, 0, i / 16]) {
                world.server.set_block(at(lid, cell), stone).unwrap();
            }
        }
        let picks = world.grow(plots[0].picks).unwrap();
        for (index, plot) in plots.iter().enumerate() {
            let mut ours: BTreeMap<BlockState, f64> = BTreeMap::new();
            for tile in 0..tiles(plot) {
                let corner = corner(index, tile, plot.height);
                for &cell in &plot.cells {
                    let BlockPos { x, y, z } = at(corner, cell);
                    let state = world.server.block(x, y, z).unwrap().unwrap();
                    *ours.entry(state).or_default() += 1.0;
                }
            }
            wrong.extend(differences(&blocks, plot, &ours, picks));
        }
        world.server.shutdown().unwrap();
    }
    assert!(wrong.is_empty(), "{group}:\n{}", wrong.join("\n"));
}

fn tiles(plot: &Plot) -> i32 {
    let room = (TOP - BOTTOM) / plot.height;
    let wanted = ENOUGH.div_ceil(plot.cells.len()) as i32;
    wanted.min(room)
}

/// Every plot has a chunk of its own with a free one beside it, as in the recording.
fn corner(index: usize, tile: i32, height: i32) -> [i32; 3] {
    let index = index as i32;
    let (x, z) = (index % 7 * 2 - 6, index / 7 * 2 - 6);
    [x * 16, BOTTOM + tile * height, z * 16]
}

fn at(corner: [i32; 3], cell: [i32; 3]) -> BlockPos {
    BlockPos {
        x: corner[0] + cell[0],
        y: corner[1] + cell[1],
        z: corner[2] + cell[2],
    }
}

/// The blocks whose share is further from the recorded one than chance lets two samples be (five
/// standard deviations), and than a few random ticks more or less.
fn differences(
    blocks: &BlockRegistry,
    plot: &Plot,
    ours: &BTreeMap<BlockState, f64>,
    picks: f64,
) -> Vec<String> {
    let all = |counts: &BTreeMap<BlockState, f64>| counts.values().sum::<f64>();
    let (our_cells, real_cells) = (all(ours), all(&plot.seen));
    let missed = (picks / plot.picks - 1.0).abs();
    let mut wrong = Vec::new();
    let states: std::collections::BTreeSet<_> = ours.keys().chain(plot.seen.keys()).collect();
    for state in states {
        let our = ours.get(state).copied().unwrap_or_default();
        let real = plot.seen.get(state).copied().unwrap_or_default();
        let share = (our + real) / (our_cells + real_cells);
        let chance = (share * (1.0 - share) * (1.0 / our_cells + 1.0 / real_cells)).sqrt();
        let (our, real) = (our / our_cells, real / real_cells);
        if (our - real).abs() > 5.0 * chance + 0.01 + missed {
            wrong.push(format!(
                "  {} after {picks:.1} random ticks: {} in {:.1} % of the cells, real {:.1} %",
                plot.name,
                blocks.state_name(*state).unwrap_or_default(),
                our * 100.0,
                real * 100.0
            ));
        }
    }
    wrong
}

fn leaves(
    world: &World,
    blocks: &BlockRegistry,
    [x, y, z]: [RangeInclusive<i32>; 3],
) -> Vec<[i32; 3]> {
    let cells = x.flat_map(|x| y.clone().map(move |y| (x, y)));
    let cells = cells.flat_map(|(x, y)| z.clone().map(move |z| [x, y, z]));
    let is_leaf = |&[x, y, z]: &[i32; 3]| {
        let state = world.server.block(x, y, z).unwrap().unwrap();
        blocks
            .short_name(state)
            .is_some_and(|name| name.ends_with("_leaves"))
    };
    cells.filter(is_leaf).collect()
}

/// B2. Nothing but the number of random ticks decides how old sugar cane is.
#[test]
fn blocks_get_as_many_random_ticks_as_the_rule_says() {
    compare("B2");
}

/// P2.
#[test]
fn crops_stems_and_bushes_grow_as_fast_as_in_the_real_game() {
    compare("P2");
}

/// P4.
#[test]
fn leaves_without_a_log_vanish_and_others_stay() {
    compare("P4");
}

/// P6.
#[test]
fn farmland_gets_wet_and_dry_as_in_the_real_game() {
    compare("P6");
}

/// P7, the first half.
#[test]
fn grass_and_mycelium_spread_and_die_as_in_the_real_game() {
    compare("P7 grass");
}

/// P7, the second half.
#[test]
fn cane_cactus_bamboo_kelp_and_vines_grow_as_in_the_real_game() {
    compare("P7 climbers");
}

/// P4. `fixtures/1.21.11-old-leaves` was saved right after version 0.2.0, whose leaves all say that no log is
/// near and that no player put them there. Seed 33; the trunk of the birch at -17, 20 is dug out,
/// and 21 oak leaves were put into the air by hand, as the versions up to 0.1.35 did it.
#[test]
fn an_old_world_keeps_its_trees_and_what_was_built_of_leaves() {
    let blocks = Arc::new(game_blocks::game().unwrap().registry);
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("old");
    std::fs::create_dir(&folder).unwrap();
    let old = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/1.21.11-old-leaves");
    for file in ["world.json", "chunks.bin"] {
        std::fs::copy(old.join(file), folder.join(file)).unwrap();
    }
    let open = || {
        let saves = SavesV774::new(Some(temp.path().into()));
        let items = Arc::new(ItemRegistry::empty());
        let target = saves.open_locked("old", blocks.clone(), items).unwrap();
        let config = ServerConfig {
            one_player: true,
            ..ServerConfig::default()
        };
        let server = LocalServer::spawn_saved(config, FlatBlocks::from_registry(&blocks), target);
        World::join(server.unwrap())
    };
    let tree = [9..=15, 64..=79, 21..=27];
    let stump = [-20..=-14, 64..=79, 17..=23];
    let built = [20..=39, 90..=95, 20..=20];
    let world = open();
    let before = [&tree, &stump, &built].map(|place| leaves(&world, &blocks, place.clone()));
    assert_eq!(before.each_ref().map(Vec::len), [53, 56, 21]);
    world.random_ticks(0).unwrap();
    // The correction has to be in the file as well.
    world.server.shutdown().unwrap();
    let world = open();
    world.grow(24.0).unwrap();
    assert_eq!(
        leaves(&world, &blocks, tree),
        before[0],
        "a tree lost leaves"
    );
    assert_eq!(leaves(&world, &blocks, built), before[2], "a building did");
    assert_eq!(
        leaves(&world, &blocks, stump),
        [[0; 3]; 0],
        "no log is left"
    );
    world.server.shutdown().unwrap();
}

/// P5a. What a dispenser did with one bone meal on 200 plants each; the real client got the same
/// from its hand (`scenarios/1.21.11-bone-meal`, run 53171062776), with the sparkle at the plant
/// whenever a bone meal was taken.
#[test]
fn bone_meal_does_to_plants_what_it_does_in_the_real_game() {
    let blocks = game_blocks::game().unwrap().registry;
    let world = World::new(&blocks);
    // Nothing may grow by itself meanwhile; a world without random ticks is as good.
    let _ = world.random_ticks(0);
    world.run("gamemode survival");
    world.run("tp 0.5 -60 0.5");
    let places = [-2, 0, 2].map(|x| [-2, 0, 2].map(|z| [x, -60, z]));
    let places: Vec<[i32; 3]> = places.into_iter().flatten().collect();
    let places: Vec<[i32; 3]> = places
        .into_iter()
        .filter(|p| p[0] != 0 || p[2] != 0)
        .collect();
    let mut wrong = Vec::new();
    for plant in trace(BONE_MEAL)["plants"].as_array().unwrap() {
        let name = plant["plant"].as_str().unwrap();
        let ground = state(&blocks, plant["ground"].as_str().unwrap());
        let young = state(&blocks, name);
        let takes = plant["takes"].as_bool().unwrap();
        let pair = |text: &str| {
            let (low, high) = text.split_once('|').unwrap();
            // The recorded lamp is not part of it.
            (state(&blocks, low), state(&blocks, high))
        };
        let (mut seen, mut ours) = (BTreeMap::new(), BTreeMap::new());
        for (text, count) in plant["seen"].as_object().unwrap() {
            *seen.entry(pair(text)).or_insert(0.0) += count.as_f64().unwrap();
        }
        let (mut left, mut sparkled) = (0, 0);
        for _ in 0..15 {
            for &[x, y, z] in &places {
                for dy in 1..=3 {
                    world.put([x, y + dy, z], 0);
                }
                world.put([x, y - 1, z], ground);
                world.put([x, y, z], young);
            }
            world.run("give @s bone_meal 8");
            places.iter().for_each(|&place| world.use_on(place));
            let (answers, sparkles) = world.run_and_look("clear @s bone_meal");
            left += answers.iter().find_map(|(_, n)| *n).unwrap_or(0);
            sparkled += sparkles.len();
            for &[x, y, z] in &places {
                let at = |y| world.server.block(x, y, z).unwrap().unwrap();
                *ours.entry((at(y), at(y + 1))).or_insert(0.0) += 1.0;
            }
        }
        let (expected_left, expected_sparkles) = if takes { (0, 120) } else { (120, 0) };
        if (left, sparkled) != (expected_left, expected_sparkles) {
            wrong.push(format!(
                "  {name}: {left} of 120 bone meal left, {sparkled} sparkles; real {expected_left} and {expected_sparkles}"
            ));
        }
        let all: std::collections::BTreeSet<_> = seen.keys().chain(ours.keys()).collect();
        for &(low, high) in all {
            let key = (low, high);
            let our = ours.get(&key).copied().unwrap_or_default() / 120.0;
            let real = seen.get(&key).copied().unwrap_or_default() / 200.0;
            let share = (our * 120.0 + real * 200.0) / 320.0;
            let chance = (share * (1.0 - share) * (1.0 / 120.0 + 1.0 / 200.0)).sqrt();
            if (our - real).abs() > 5.0 * chance + 0.01 {
                wrong.push(format!(
                    "  {name}: becomes {} under {} in {:.0} %, real {:.0} %",
                    blocks.state_name(low).unwrap_or_default(),
                    blocks.state_name(high).unwrap_or_default(),
                    our * 100.0,
                    real * 100.0
                ));
            }
        }
    }
    world.server.shutdown().unwrap();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// P5b. One bone meal on the grass of a plain, with a stone beside the block as in the recording.
#[test]
fn bone_meal_covers_grass_with_as_many_plants_as_in_the_real_game() {
    const USES: i32 = 40;
    let blocks = game_blocks::game().unwrap().registry;
    let world = World::new(&blocks);
    world.run("tp 0.5 -60 2.5");
    let stone = state(&blocks, "stone");
    world.put([-1, -61, 0], stone);
    let real = &trace(BONE_MEAL)["grass_field"];
    let uses = real["uses"].as_f64().unwrap();
    let far = real["farthest"].as_i64().unwrap() as i32;
    let (mut short, mut tall, mut flowers) = (0, 0, 0);
    for _ in 0..USES {
        world.run("give @s bone_meal 1");
        world.use_on([0, -61, 0]);
        world.run("clear @s bone_meal");
        for (x, z) in (-9..=9).flat_map(|x| (-9..=9).map(move |z| (x, z))) {
            let found = world.server.block(x, -60, z).unwrap().unwrap();
            let name = blocks.short_name(found).unwrap();
            match name {
                "air" => continue,
                "short_grass" => short += 1,
                "tall_grass" => tall += 1,
                _ => flowers += 1,
            }
            assert!(x.abs().max(z.abs()) <= far, "{name} at {x}, {z}");
            world.put([x, -59, z], 0);
            world.put([x, -60, z], 0);
        }
    }
    world.server.shutdown().unwrap();
    for (name, ours, slack) in [
        ("short_grass", short, 2.0),
        ("tall_grass", tall, 1.0),
        ("flowers", flowers, 1.2),
    ] {
        let real = real[name].as_f64().unwrap() / uses;
        let ours = f64::from(ours) / f64::from(USES);
        assert!(
            (ours - real).abs() < slack,
            "{name}: {ours:.1} for each bone meal, real {real:.1}"
        );
    }
}
