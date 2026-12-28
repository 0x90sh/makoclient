//! Dropped items of the real 1.21.11 client, tick by tick.
//!
//! `tools/oracle-1211` lists every dropped item in the client world each tick (`items: true`) with
//! its place and motion as raw f64 bits, and every packet about it. Here the same packets go into our
//! entity store in the same ticks, and [`Dropped`] has to be where the real client's item was. The
//! scenes are in `scenarios/1.21.11-dropped-items`: items thrown with Q in every direction and onto
//! stairs, ice, slime, honey, soul sand, into water and against a wall; what a mob, a broken block
//! and a dispenser drop; two stacks that merge; items inside blocks; an item the server moves.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mako_physics_v774::{BlockPhysicsTable, Collector, Dropped, LooseState, Orb, WorldCollider};
use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::{
    MoveEntityPos, MoveEntityPosRot, SetEntityMotion, SpawnEntity, SyncEntityPosition,
};
use mako_world_v774::{
    AIR, BiomeSection, Column, Dimension, EntityStore, LightSection, Section, World,
};
use serde_json::Value;

mod game_blocks;
use game_blocks::{Game, game};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-dropped-items";
/// The recorded numbers are the client's own, so only another formula differs by more.
const EXACT: f64 = 1e-8;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn bits(v: &Value) -> Result<f64> {
    let hex = v.as_str().ok_or("expected hex")?;
    Ok(f64::from_bits(u64::from_str_radix(hex, 16)?))
}

fn bytes(hex: &str) -> Result<Vec<u8>> {
    (0..hex.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(hex.get(i..i + 2).ok_or("odd hex")?, 16)?))
        .collect()
}

/// The blocks of a scene in a world of the game.
struct Scene {
    world: World,
    game: Game,
    physics: BlockPhysicsTable,
}

type Corner = [i32; 3];

impl Scene {
    fn new() -> Result<Self> {
        let game = game()?;
        let physics = BlockPhysicsTable::new(&game.registry);
        let dimension = Dimension::OVERWORLD;
        let mut world = World::new(dimension);
        for x in -3..=3 {
            for z in -3..=3 {
                let column = Column {
                    sections: vec![Section::Uniform(AIR); dimension.sections()],
                    biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
                    sky_light: vec![LightSection::Uniform(0); dimension.light_sections()],
                    block_light: vec![LightSection::Uniform(0); dimension.light_sections()],
                    block_entities: Default::default(),
                };
                world.insert_column(x, z, column);
            }
        }
        Ok(Self {
            world,
            game,
            physics,
        })
    }

    fn collider(&self) -> WorldCollider<'_> {
        WorldCollider::new(&self.world, &self.game.registry).with_table(&self.physics)
    }

    /// Fills a box with a state like `minecraft:water[level=0]`; what it leaves out is as usual.
    fn fill(&mut self, from: Corner, to: Corner, state: &str) -> Result {
        let (name, properties) = state.split_once('[').unwrap_or((state, ""));
        let registry = &self.game.registry;
        let mut id = registry.default_state(name).ok_or("unknown block")?;
        for property in properties.trim_end_matches(']').split(',') {
            if let Some((key, value)) = property.split_once('=') {
                id = registry
                    .with_property(id, key, value)
                    .ok_or("unknown property")?;
            }
        }
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    if !self.world.set_block(x, y, z, id) {
                        return Err(format!("{x} {y} {z} is outside the world").into());
                    }
                }
            }
        }
        Ok(())
    }

    fn load(name: &str) -> Result<Self> {
        let mut scene = Self::new()?;
        for entry in fs::read_dir(root().join("scenarios").join(SET))? {
            let json: Value = serde_json::from_str(&fs::read_to_string(entry?.path())?)?;
            if json["name"] != name {
                continue;
            }
            let corner = |v: &Value| -> Option<Corner> {
                let at = |i: usize| Some(v.get(i)?.as_i64()? as i32);
                Some([at(0)?, at(1)?, at(2)?])
            };
            for block in json["blocks"].as_array().ok_or("blocks")? {
                let from = corner(&block["from"]).ok_or("from")?;
                let to = corner(&block["to"]).ok_or("to")?;
                scene.fill(from, to, block["state"].as_str().ok_or("state")?)?;
            }
            // What a command of the scene takes away is gone before its drop flies.
            for event in json["events"].as_array().into_iter().flatten() {
                for command in event["commands"].as_array().into_iter().flatten() {
                    let words: Vec<_> = command.as_str().unwrap_or("").split(' ').collect();
                    if let ["setblock", x, y, z, "air", "destroy"] = words[..] {
                        let at = [x.parse()?, y.parse()?, z.parse()?];
                        scene.fill(at, at, "minecraft:air")?;
                    }
                }
            }
            scene.let_water_run(name)?;
            return Ok(scene);
        }
        Err(format!("no scene {name}").into())
    }

    /// The water as the server had let it run by the time the item came. The recording does not
    /// hold it, so it follows the rule: a level less deep with each block.
    fn let_water_run(&mut self, name: &str) -> Result {
        let level = |level: i32| format!("minecraft:water[level={level}]");
        match name {
            "drop_stream" => {
                for i in 1..=7 {
                    self.fill([-2, 4, 2 + i], [2, 4, 2 + i], &level(i))?;
                    if i == 1 {
                        self.fill([-2, 4, 1], [2, 4, 1], &level(1))?;
                    }
                }
            }
            // A source at the end of a channel: it spreads by one block, falls, and runs along
            // the floor.
            "flowing_deep" | "orbs_flow" => {
                self.fill([0, 5, 7], [0, 5, 7], &level(1))?;
                self.fill([0, 4, 7], [0, 4, 8], &level(8))?;
                for z in 2..=6 {
                    self.fill([0, 4, z], [0, 4, z], &level(7 - z))?;
                }
            }
            "bubbles" => {
                self.fill([0, 4, 5], [0, 8, 5], "minecraft:bubble_column[drag=false]")?;
            }
            "column_down" => {
                self.fill([0, 4, 11], [0, 9, 11], "minecraft:bubble_column[drag=true]")?;
            }
            // Lava loses two levels with each block.
            "lava_running" => {
                self.fill([0, 5, 14], [0, 5, 14], "minecraft:lava[level=2]")?;
                self.fill([0, 4, 14], [0, 4, 15], "minecraft:lava[level=8]")?;
                for (z, level) in [(13, 2), (12, 4), (11, 6)] {
                    let state = format!("minecraft:lava[level={level}]");
                    self.fill([0, 4, z], [0, 4, z], &state)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

enum Loose {
    Item(Dropped),
    Orb(Orb),
}

/// How far our items were from the real client's: per item its id, its ticks, the worst tick and
/// how far off that was. Only the first `most` ticks of each count.
fn replay(name: &str, most: usize) -> Result<Vec<(i32, usize, usize, f64)>> {
    let path = root().join("traces").join(SET).join(format!("{name}.json"));
    let json: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    let scene = Scene::load(name)?;
    let world = scene.collider();
    let mut store = EntityStore::new();
    let mut loose: BTreeMap<i32, Loose> = BTreeMap::new();
    let mut results: BTreeMap<i32, (usize, usize, f64)> = BTreeMap::new();
    let mut scratch = Vec::new();
    for tick in json["ticks"].as_array().ok_or("ticks")? {
        for packet in tick["packets"].as_array().into_iter().flatten() {
            let (Some(kind), Some(wire)) = (packet["type"].as_str(), packet["wire"].as_str())
            else {
                continue;
            };
            let wire = bytes(wire)?;
            let mut wire = &wire[..];
            match (kind, packet["class"].as_str().unwrap_or("")) {
                ("recv_add_entity", _) => store.spawn(&SpawnEntity::decode_body(&mut wire)?),
                ("recv_move_entity", "Pos") => {
                    store.move_rel(&MoveEntityPos::decode_body(&mut wire)?);
                }
                ("recv_move_entity", "PosRot") => {
                    store.move_rel_rot(&MoveEntityPosRot::decode_body(&mut wire)?);
                }
                ("recv_set_entity_motion", _) => {
                    store.set_velocity(&SetEntityMotion::decode_body(&mut wire)?);
                }
                ("recv_entity_position_sync", _) => {
                    store.sync_position(&SyncEntityPosition::decode_body(&mut wire)?);
                }
                _ => {}
            }
        }
        let place = |of: &Value| -> Result<[f64; 3]> {
            Ok([bits(&of["x"])?, bits(&of["y"])?, bits(&of["z"])?])
        };
        let eye = tick["eye_height"].as_str().ok_or("eye height")?;
        let player = Collector {
            id: 0,
            feet: place(tick)?,
            eye_height: f32::from_bits(u32::from_str_radix(eye, 16)?),
        };
        // An orb does not fly to a spectator (`orbs_water`).
        let mut players = Vec::new();
        if tick["game_mode"] != "SPECTATOR" {
            players.push(player);
        }
        if name == "orbs_two_players" {
            players.push(Collector {
                id: 1,
                feet: [5.5, 4.0, 6.5],
                ..player
            });
        }
        for real in tick["projectiles"].as_array().into_iter().flatten() {
            let is_orb = real["type"] == "minecraft:experience_orb";
            if !is_orb && real["type"] != "minecraft:item" {
                continue;
            }
            let id = real["id"].as_i64().ok_or("id")? as i32;
            let entity = store.get(id).ok_or("an entity without a packet")?;
            let state = LooseState {
                position: entity.position,
                velocity: entity.velocity,
                places: entity.places,
                motions: entity.motions,
                on_ground: entity.on_ground,
                no_gravity: real["data"]["5"].as_str() == Some("true"),
            };
            let ours = loose.entry(id).or_insert_with(|| {
                if is_orb {
                    Loose::Orb(Orb::new(state))
                } else {
                    Loose::Item(Dropped::new(id, state))
                }
            });
            let (position, velocity) = match ours {
                Loose::Item(item) => {
                    item.sync(state);
                    item.tick(&world, &mut scratch);
                    (item.position(), item.velocity())
                }
                Loose::Orb(orb) => {
                    orb.sync(state);
                    orb.tick(&world, &players, &mut scratch);
                    (orb.position(), orb.velocity())
                }
            };
            let entry = results.entry(id).or_insert((0, 0, 0.0));
            if entry.0 >= most {
                continue;
            }
            let there = place(real)?;
            let off = (0..3)
                .map(|i| (position[i] - there[i]).abs())
                .fold(0.0, f64::max);
            if off > EXACT && std::env::var_os("DROPPED_SHOW").is_some_and(|show| show == name) {
                let motion = ["motion_x", "motion_y", "motion_z"].map(|key| bits(&real[key]).ok());
                println!(
                    "{id} tick {} ours {position:.6?} {velocity:.6?} real {there:.6?} {motion:.6?}",
                    entry.0
                );
            }
            if off > entry.2 {
                (entry.1, entry.2) = (entry.0, off);
            }
            entry.0 += 1;
        }
    }
    Ok(results
        .into_iter()
        .map(|(id, (ticks, worst, off))| (id, ticks, worst, off))
        .collect())
}

/// Every item and orb of these scenes stays where the real client had it.
fn stays(names: &[&str], most: usize) -> Result {
    for name in names {
        let things = replay(name, most)?;
        assert!(!things.is_empty(), "{name} has none");
        for (id, ticks, worst, off) in things {
            println!("{name:18} {id:4} ticks {ticks:4} worst {off:.2e} at {worst}");
            assert!(ticks > 0, "{name}: {id} was never there");
            assert!(
                off <= EXACT,
                "{name}: {id} is {off} blocks off in tick {worst}"
            );
        }
    }
    Ok(())
}

#[test]
fn thrown_items_fly_and_land() -> Result {
    stays(
        &[
            "drop_level",
            "drop_up",
            "drop_steep_up",
            "drop_down",
            "drop_two",
            "drop_wall",
            "drop_stairs",
            "stack_on_stairs",
            "slabs_down",
            "summoned",
        ],
        usize::MAX,
    )
}

#[test]
fn the_ground_decides_how_far_they_slide() -> Result {
    stays(
        &[
            "drop_ice",
            "drop_slime",
            "drop_soul_sand",
            "drop_honey",
            "cobweb",
        ],
        usize::MAX,
    )
}

#[test]
fn drops_of_mobs_blocks_and_dispensers() -> Result {
    stays(
        &["mob_loot", "block_loot", "dispenser", "merging", "buried"],
        usize::MAX,
    )
}

#[test]
fn the_server_moves_an_item_at_once() -> Result {
    stays(&["corrections"], usize::MAX)
}

/// The server says how fast an explosion throws things; ours fly on from there like the real ones
/// (oracle run 52209141794).
#[test]
fn explosions_throw_items_and_orbs() -> Result {
    stays(&["boom_tnt", "boom_tnt_two", "boom_orbs"], usize::MAX)
}

/// What is not exact yet, and by how much. An orb hops out of lava at random in the real client; the
/// recording has three such hops, too few to measure how far. Ours sinks until the server's next word.
#[test]
fn lava_and_a_column_down() -> Result {
    const ORB_IN_LAVA: i32 = 83;
    for (name, exact, off_at_most) in [
        ("lava_burning", 9, EXACT),
        ("lava_running", 7, 0.035),
        ("column_down", 26, 0.051),
    ] {
        stays(&[name], exact)?;
        for (id, ticks, worst, off) in replay(name, usize::MAX)? {
            println!("{name:18} {id:4} ticks {ticks:4} worst {off:.2e} at {worst}");
            if id != ORB_IN_LAVA {
                assert!(off <= off_at_most, "{name}: {id} is {off} blocks off");
            }
        }
    }
    Ok(())
}

#[test]
fn items_swim() -> Result {
    stays(
        &[
            "drop_stream",
            "flowing_deep",
            "bubbles",
            "lava_side",
            "zz_drop_lava",
        ],
        usize::MAX,
    )?;
    // Later the pool runs over, which the scene does not record.
    stays(&["drop_water"], 26)
}

#[test]
fn orbs_bounce_and_fly_to_players() -> Result {
    stays(
        &[
            "orbs_far",
            "orbs_near",
            "orbs_walk",
            "orbs_two_players",
            "orbs_death",
            "orbs_ice",
        ],
        usize::MAX,
    )
}

#[test]
fn orbs_swim() -> Result {
    stays(&["orbs_water", "orbs_water_side", "orbs_flow"], usize::MAX)
}

/// What a full farm costs, in the game's own world: 500 items and 500 orbs over streams, slabs,
/// stairs and hoppers. `cargo test --release -p mako-difftest --test dropped_items_1211 --
/// --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn a_full_farm() -> Result {
    let mut scene = Scene::new()?;
    scene.fill([-30, 3, -30], [30, 3, 30], "minecraft:stone")?;
    for x in (-28..28).step_by(4) {
        for z in 0..32 {
            let state = match z % 8 {
                7 => "minecraft:hopper".to_string(),
                level => format!("minecraft:water[level={level}]"),
            };
            scene.fill([x, 4, z - 16], [x, 4, z - 16], &state)?;
        }
        scene.fill(
            [x + 1, 4, -16],
            [x + 1, 4, 16],
            "minecraft:oak_slab[type=bottom]",
        )?;
        scene.fill([x + 2, 4, -16], [x + 2, 4, 16], "minecraft:oak_stairs")?;
        scene.fill([x + 3, 4, -16], [x + 3, 4, 16], "minecraft:oak_fence")?;
    }
    let world = scene.collider();
    let start = |i: i32| LooseState {
        position: [
            f64::from(i % 50) - 25.3,
            6.0 + f64::from(i % 5),
            f64::from(i / 50) * 3.1 - 14.0,
        ],
        velocity: [0.05, 0.1, 0.03],
        places: 0,
        motions: 0,
        on_ground: false,
        no_gravity: false,
    };
    let mut scratch = Vec::new();
    let mut items: Vec<_> = (0..500).map(|i| Dropped::new(i, start(i))).collect();
    let mut orbs: Vec<_> = (0..500).map(|i| Orb::new(start(i))).collect();
    for (what, ticks) in [
        ("falling", 20),
        ("landing", 60),
        ("lying and swimming", 1000),
    ] {
        let mut times = [Vec::new(), Vec::new()];
        for _ in 0..ticks {
            let begin = Instant::now();
            for item in &mut items {
                item.tick(&world, &mut scratch);
            }
            times[0].push(begin.elapsed());
            let begin = Instant::now();
            for orb in &mut orbs {
                orb.tick(&world, &[], &mut scratch);
            }
            times[1].push(begin.elapsed());
        }
        for (kind, times) in ["items", "orbs"].iter().zip(&mut times) {
            times.sort();
            let mean = times.iter().sum::<Duration>() / ticks;
            let longest = times.last().ok_or("no tick")?;
            println!("{what}: 500 {kind} {mean:?} a tick, the longest {longest:?}");
        }
    }
    Ok(())
}
