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

use mako_physics_v774::collision::push_block_boxes;
use mako_physics_v774::{
    Aabb, BlockKind, BlockPhysics, Collector, CollisionWorld, Dropped, FluidState, LooseState, Orb,
};
use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::{
    MoveEntityPos, MoveEntityPosRot, SetEntityMotion, SpawnEntity, SyncEntityPosition,
};
use mako_world_v774::EntityStore;
use serde_json::Value;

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

/// The blocks of a scene.
struct Arena {
    boxes: Vec<([i32; 3], [i32; 3], String)>,
}

impl Arena {
    fn load(name: &str) -> Result<Self> {
        for entry in fs::read_dir(root().join("scenarios").join(SET))? {
            let json: Value = serde_json::from_str(&fs::read_to_string(entry?.path())?)?;
            if json["name"] != name {
                continue;
            }
            let corner = |v: &Value| -> Option<[i32; 3]> {
                let at = |i: usize| Some(v.get(i)?.as_i64()? as i32);
                Some([at(0)?, at(1)?, at(2)?])
            };
            let mut boxes = Vec::new();
            for block in json["blocks"].as_array().ok_or("blocks")? {
                let state = block["state"].as_str().ok_or("state")?;
                boxes.push((
                    corner(&block["from"]).ok_or("from")?,
                    corner(&block["to"]).ok_or("to")?,
                    state.trim_start_matches("minecraft:").to_string(),
                ));
            }
            // What a command of the scene takes away is gone before its drop flies.
            for event in json["events"].as_array().into_iter().flatten() {
                for command in event["commands"].as_array().into_iter().flatten() {
                    let words: Vec<_> = command.as_str().unwrap_or("").split(' ').collect();
                    if let ["setblock", x, y, z, "air", "destroy"] = words[..] {
                        let at = [x.parse()?, y.parse()?, z.parse()?];
                        boxes.push((at, at, "air".to_string()));
                    }
                }
            }
            return Ok(Self { boxes });
        }
        Err(format!("no scene {name}").into())
    }

    fn at(&self, x: i32, y: i32, z: i32) -> &str {
        let inside = |(from, to, _): &&([i32; 3], [i32; 3], String)| {
            [x, y, z]
                .iter()
                .enumerate()
                .all(|(i, v)| (from[i]..=to[i]).contains(v))
        };
        self.boxes
            .iter()
            .rev()
            .find(inside)
            .map_or("air", |(_, _, state)| state)
    }

    fn is_air(&self, x: i32, y: i32, z: i32) -> bool {
        matches!(self.at(x, y, z), "air")
    }
}

impl CollisionWorld for Arena {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        let state = self.at(x, y, z);
        let name = state.split('[').next().unwrap_or(state);
        let solid = |kind: BlockKind, friction: f32, speed_factor: f32| BlockPhysics {
            kind,
            friction,
            speed_factor,
            ..BlockPhysics::SOLID
        };
        match name {
            "air" => BlockPhysics::AIR,
            "water"
                if (0..y)
                    .rev()
                    .find(|y| !self.at(x, *y, z).starts_with("water"))
                    .is_some_and(|y| self.at(x, y, z) == "soul_sand") =>
            {
                BlockPhysics {
                    kind: BlockKind::BubbleColumnUp,
                    ..BlockPhysics::AIR
                }
            }
            "water" | "lava" => BlockPhysics {
                kind: if name == "water" {
                    BlockKind::Water
                } else {
                    BlockKind::Lava
                },
                ..BlockPhysics::AIR
            },
            "ice" => solid(BlockKind::Ice, 0.98, 1.0),
            "slime_block" => solid(BlockKind::Slime, 0.8, 1.0),
            "cobweb" => BlockPhysics {
                kind: BlockKind::Cobweb,
                ..BlockPhysics::AIR
            },
            "powder_snow" => BlockPhysics {
                kind: BlockKind::PowderSnow,
                ..BlockPhysics::AIR
            },
            "sweet_berry_bush" => BlockPhysics::AIR,
            "soul_sand" => solid(BlockKind::SoulSand, 0.6, 0.4),
            "honey_block" => solid(BlockKind::Honey, 0.6, 0.4),
            "oak_slab" => solid(BlockKind::SlabBottom, 0.6, 1.0),
            _ => BlockPhysics::SOLID,
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if self.at(x, y, z).starts_with("oak_stairs") {
            let [fx, fy, fz] = [x, y, z].map(f64::from);
            out.push(Aabb::new(fx, fy, fz, fx + 1.0, fy + 0.5, fz + 1.0));
            out.push(Aabb::new(
                fx,
                fy + 0.5,
                fz + 0.5,
                fx + 1.0,
                fy + 1.0,
                fz + 1.0,
            ));
            return;
        }
        push_block_boxes(self.block_physics(x, y, z), x, y, z, out);
    }

    fn is_loaded(&self, _: i32, _: i32) -> bool {
        true
    }

    /// Water spreads over a floor, a level less deep with each block.
    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        if self.at(x, y, z).starts_with("water") {
            return FluidState::SOURCE;
        }
        if !self.is_air(x, y, z) {
            return FluidState::NONE;
        }
        // A source at the end of a channel two blocks high, over its floor (`flowing_deep`,
        // `orbs_flow`): it spreads by one block, falls, and runs along the floor.
        let source = [0, 5, 8];
        if self
            .boxes
            .iter()
            .any(|(from, to, state)| state.starts_with("water") && *from == source && *to == source)
        {
            return match (x, y, z) {
                (0, 5, 7) => FluidState::from_level(1),
                (0, 4, 7 | 8) => FluidState::from_level(8),
                (0, 4, 0..=6) => FluidState::from_level(7 - z as u8),
                _ => FluidState::NONE,
            };
        }
        if self.is_air(x, y - 1, z) {
            return FluidState::NONE;
        }
        let far = |v: i32, from: i32, to: i32| (from - v).max(v - to).max(0);
        self.boxes
            .iter()
            .filter(|(from, to, state)| {
                state.starts_with("water") && (from[1]..=to[1]).contains(&y)
            })
            .map(|(from, to, _)| far(x, from[0], to[0]) + far(z, from[2], to[2]))
            .min()
            .filter(|level| (1..=7).contains(level))
            .map_or(FluidState::NONE, |level| {
                FluidState::from_level(level as u8)
            })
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
    let world = Arena::load(name)?;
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
