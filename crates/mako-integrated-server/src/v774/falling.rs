//! Sand, gravel and the like that lose the block below them: they fall, and land as a block or,
//! where none fits, as an item (`1.21.11-own-worlds`, `06_falling`).
//!
//! Only a changed block and its neighbours above and below are looked at, so blocks nobody touches
//! cost nothing. An anvil hurts who stands where it lands, and so does the tip of a stalactite, which
//! falls when the block above it goes (`1.21.11-hazards/falling.json`). An anvil takes no damage.

use mako_physics_v774::collision::push_block_boxes;
use mako_physics_v774::{Aabb, BlockPhysicsTable, is_wet};
use mako_protocol::packet::Packet;
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{RemoveEntities, SpawnEntity};
use mako_protocol::v774::hud::clientbound::LevelEvent;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::BlockUpdate;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::{AIR, BlockRegistry, BlockState, ItemRegistry};

use super::doubled;
use super::items::{BLOCK_PICKUP_DELAY, ItemDrop};
use super::mobs::{DAMAGE_FALLING_ANVIL, DAMAGE_FALLING_STALACTITE};
use super::world::ServerWorld;

/// The motion of a falling block (minecraft.wiki/w/Entity, "Motion").
const GRAVITY: f64 = 0.04;
const DRAG: f64 = 0.98;
/// Half of its box, which is a little narrower than a block.
const HALF_WIDTH: f64 = 0.49;
const BODY_HALF_WIDTH: f64 = 0.3;
const EPSILON: f64 = 1.0e-7;
const VOID_DEPTH: i32 = 64;
/// More blocks wait until some of these have landed.
pub(super) const MAX_FALLING: usize = 1024;
const START_DATA_INDEX: u8 = 8;
const ID_BASE: i32 = 0x3000_0000;
const UUID_PREFIX: u128 = 0x6d61_6b6f_6661_6c6c << 64;

/// What a falling thing takes for every block after the first one, and at most.
const ANVIL_DAMAGE: f64 = 2.0;
const STALACTITE_DAMAGE: f64 = 6.0;
const MOST_DAMAGE: f64 = 40.0;
/// The level events of a landed anvil and a broken stalactite.
const ANVIL_LANDS: i32 = 1031;
const STALACTITE_BREAKS: i32 = 1045;

type Cell = (i32, i32, i32);

struct FallingBlock {
    id: i32,
    state: BlockState,
    column: (i32, i32),
    y: f64,
    speed: f64,
    /// How far it has come down, each step rounded to single precision. Only so the 21 whole
    /// distances that were recorded for anvils give the real damage.
    fallen: f64,
}

/// Something heavy that landed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crush {
    pub entity_id: i32,
    /// The middle of its lower side.
    pub at: [f64; 3],
    pub damage: f32,
    pub damage_type: i32,
}

impl Crush {
    /// Whether the thing touches a body of this height.
    pub fn touches(&self, [x, y, z]: [f64; 3], height: f64) -> bool {
        let reach = HALF_WIDTH + BODY_HALF_WIDTH;
        (x - self.at[0]).abs() < reach
            && (z - self.at[2]).abs() < reach
            && y < self.at[1] + 2.0 * HALF_WIDTH
            && y + height > self.at[1]
    }
}

/// What a tick did, for the players.
#[derive(Default)]
pub struct Fallen {
    pub payloads: Vec<Vec<u8>>,
    pub drops: Vec<ItemDrop>,
    pub crushes: Vec<Crush>,
}

/// The parts of the server a falling block has to do with.
pub struct Around<'a> {
    pub world: &'a mut ServerWorld,
    pub blocks: &'a BlockRegistry,
    pub items: &'a ItemRegistry,
    pub physics: &'a BlockPhysicsTable,
    /// The number of its entity type.
    pub kind: i32,
}

#[derive(Default)]
pub struct FallingBlocks {
    /// Lost their hold in the last tick and fall in the next one.
    loose: Vec<Cell>,
    falling: Vec<FallingBlock>,
    next_id: i32,
}

fn falls(name: &str) -> bool {
    matches!(name, "sand" | "red_sand" | "gravel" | "dragon_egg")
        || is_anvil(name)
        || name.ends_with("_concrete_powder")
}

fn is_anvil(name: &str) -> bool {
    matches!(name, "anvil" | "chipped_anvil" | "damaged_anvil")
}

impl Around<'_> {
    fn is_stalactite(&self, state: BlockState) -> bool {
        self.blocks.short_name(state) == Some("pointed_dripstone")
            && self.blocks.property(state, "vertical_direction") == Some("down")
    }

    /// A piece of a stalactite with nothing left to hang on.
    fn hangs_loose(&mut self, (x, y, z): Cell) -> Option<BlockState> {
        let state = self.world.block(x, y, z)?;
        if !self.is_stalactite(state) {
            return None;
        }
        self.is_free((x, y + 1, z)).then_some(state)
    }

    fn falls_at(&mut self, (x, y, z): Cell) -> Option<BlockState> {
        let state = self.world.block(x, y, z).filter(|state| *state != AIR)?;
        let below = self.world.block(x, y - 1, z);
        let falls = self.blocks.short_name(state).is_some_and(falls);
        (falls && below.is_none_or(|below| self.blocks.is_replaceable(below))).then_some(state)
    }

    fn put(&mut self, (x, y, z): Cell, state: BlockState, out: &mut Fallen) {
        if self.world.set_block(x, y, z, state) {
            let update = BlockUpdate {
                location: BlockPos { x, y, z },
                block_state: state as i32,
            };
            out.payloads.extend(update.encode().ok());
        }
    }

    fn is_free(&mut self, (x, y, z): Cell) -> bool {
        let there = self.world.block(x, y, z);
        there.is_some_and(|there| self.blocks.is_replaceable(there))
    }

    /// Puts a landed block down. A tall plant that was there loses its other half as well.
    fn land(&mut self, cell: Cell, state: BlockState, out: &mut Fallen) {
        let (x, y, z) = cell;
        let half = self.world.block(x, y, z).unwrap_or(AIR);
        let other = doubled::other_half(self.blocks, self.world, BlockPos { x, y, z }, half);
        self.put(cell, state, out);
        if let Some(BlockPos { x, y, z }) = other {
            // Seagrass stands in water.
            let water = is_wet(self.blocks, half)
                .then(|| self.blocks.default_state("minecraft:water"))
                .flatten();
            self.put((x, y, z), water.unwrap_or(AIR), out);
        }
    }

    /// How far down a block at height `from` gets on its way to `to`.
    fn floor(&mut self, (x, z): (i32, i32), from: f64, to: f64) -> Option<f64> {
        let (west, north) = (f64::from(x) + 0.5, f64::from(z) + 0.5);
        let mut boxes: Vec<Aabb> = Vec::new();
        // A fence reaches into the cell above it.
        for y in to.floor() as i32 - 1..=from.floor() as i32 {
            if let Some(state) = self.world.block(x, y, z).filter(|state| *state != AIR) {
                let physics = self.physics.get(self.blocks, state);
                push_block_boxes(physics, x, y, z, &mut boxes);
            }
        }
        let under = |one: &&Aabb| {
            one.min_x < west + HALF_WIDTH
                && one.max_x > west - HALF_WIDTH
                && one.min_z < north + HALF_WIDTH
                && one.max_z > north - HALF_WIDTH
                && one.max_y <= from + EPSILON
        };
        let tops = boxes.iter().filter(under).map(|one| one.max_y);
        tops.max_by(f64::total_cmp).filter(|top| *top >= to)
    }

    /// What concrete powder becomes in the water at `cell` or beside it.
    fn set_concrete(
        &mut self,
        state: BlockState,
        (x, y, z): Cell,
        beside: bool,
    ) -> Option<BlockState> {
        let name = self.blocks.short_name(state)?.strip_suffix("_powder")?;
        let concrete = self.blocks.default_state(&format!("minecraft:{name}"))?;
        let cells = [
            (x, y, z),
            (x, y + 1, z),
            (x + 1, y, z),
            (x - 1, y, z),
            (x, y, z + 1),
            (x, y, z - 1),
        ];
        let looked_at = if beside { &cells[..] } else { &cells[..1] };
        looked_at
            .iter()
            .any(|&(x, y, z)| {
                let state = self.world.block(x, y, z);
                state.is_some_and(|state| is_wet(self.blocks, state))
            })
            .then_some(concrete)
    }
}

impl FallingBlocks {
    /// Whether nothing falls and nothing is about to.
    pub fn at_rest(&self) -> bool {
        self.loose.is_empty() && self.falling.is_empty()
    }

    /// Whether something is on its way down. The world does not hold it, and no file does.
    pub fn in_the_air(&self) -> bool {
        !self.falling.is_empty()
    }

    /// No more than `most` are in the air at once; the others stay in the world and wait.
    pub fn tick(&mut self, around: &mut Around<'_>, most: usize) -> Fallen {
        let mut out = Fallen::default();
        let loose = std::mem::take(&mut self.loose);
        for (x, y, z) in around.world.take_changed() {
            let cells = [(x, y, z), (x, y + 1, z)];
            let new = cells.map(|cell| around.falls_at(cell).map(|_| cell));
            self.loose.extend(new.into_iter().flatten());
            // All of a stalactite comes down at once, each piece on its own.
            let mut piece = (x, y - 1, z);
            if around.hangs_loose(piece).is_some() {
                while let Some(state) = around.world.block(x, piece.1, z)
                    && around.is_stalactite(state)
                {
                    self.loose.push(piece);
                    piece.1 -= 1;
                }
            }
        }
        for cell in loose {
            if self.falling.len() >= most {
                self.loose.push(cell);
            } else if let Some(state) = around.falls_at(cell).or_else(|| around.hangs_loose(cell)) {
                self.start(cell, state, around, &mut out);
            }
        }
        let mut landed = Vec::new();
        self.falling.retain_mut(|block| {
            let falls_on = block.step(around, &mut out);
            if !falls_on {
                landed.push(block.id);
            }
            falls_on
        });
        if !landed.is_empty() {
            let gone = RemoveEntities { entity_ids: landed };
            out.payloads.extend(gone.encode().ok());
        }
        out
    }

    fn start(&mut self, cell: Cell, state: BlockState, around: &mut Around<'_>, out: &mut Fallen) {
        let (x, y, z) = cell;
        let water = (around.is_stalactite(state) && is_wet(around.blocks, state))
            .then(|| around.blocks.default_state("minecraft:water"))
            .flatten();
        around.put(cell, water.unwrap_or(AIR), out);
        self.next_id += 1;
        let id = ID_BASE + self.next_id;
        let spawn = SpawnEntity {
            entity_id: id,
            uuid: UUID_PREFIX | id as u128,
            kind: around.kind,
            position: [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: state as i32,
        };
        let data = SetEntityData {
            entity_id: id,
            entries: vec![EntityDataEntry {
                index: START_DATA_INDEX,
                value: EntityDataValue::BlockPos(BlockPos { x, y, z }),
            }],
        };
        // From here on the client lets it fall the same way on its own.
        let shown = [spawn.encode(), data.encode()];
        out.payloads.extend(shown.into_iter().flatten());
        self.falling.push(FallingBlock {
            id,
            state,
            column: (x, z),
            y: f64::from(y),
            speed: 0.0,
            fallen: 0.0,
        });
    }
}

impl FallingBlock {
    /// One tick; false when it is over.
    fn step(&mut self, around: &mut Around<'_>, out: &mut Fallen) -> bool {
        let (x, z) = self.column;
        self.speed += GRAVITY;
        let from = self.y;
        let floor = around.floor(self.column, from, from - self.speed);
        self.y = floor.unwrap_or(from - self.speed);
        let way = floor.map_or(self.speed, |floor| from - floor);
        self.fallen += f64::from(way as f32);
        self.speed *= DRAG;
        for y in (self.y.floor() as i32..=from.floor() as i32).rev() {
            let cell = (x, y, z);
            if let Some(concrete) = around.set_concrete(self.state, cell, false) {
                // A chest or a slab can stand in the water, and what stands there stays.
                if around.is_free(cell) {
                    around.land(cell, concrete, out);
                } else {
                    self.break_up(around, out);
                }
                return false;
            }
        }
        if floor.is_none() {
            return self.y > f64::from(around.world.dimension().min_y - VOID_DEPTH);
        }
        let cell = (x, self.y.floor() as i32, z);
        self.hits(cell, around, out);
        if !around.is_stalactite(self.state) && around.is_free(cell) {
            let concrete = around.set_concrete(self.state, cell, true);
            around.land(cell, concrete.unwrap_or(self.state), out);
        } else {
            self.break_up(around, out);
        }
        false
    }

    /// Lands heavily, if it is something heavy.
    fn hits(&self, (x, y, z): Cell, around: &Around<'_>, out: &mut Fallen) {
        let tip = || around.blocks.property(self.state, "thickness") == Some("tip");
        let (event, per_block, damage_type) = match around.blocks.short_name(self.state) {
            Some(name) if is_anvil(name) => (ANVIL_LANDS, ANVIL_DAMAGE, DAMAGE_FALLING_ANVIL),
            Some("pointed_dripstone") => {
                let damage = if tip() { STALACTITE_DAMAGE } else { 0.0 };
                (STALACTITE_BREAKS, damage, DAMAGE_FALLING_STALACTITE)
            }
            _ => return,
        };
        let event = LevelEvent {
            event,
            location: BlockPos { x, y, z },
            data: 0,
            global: false,
        };
        out.payloads.extend(event.encode().ok());
        let damage = (per_block * (self.fallen - 1.0).ceil()).min(MOST_DAMAGE) as f32;
        if damage > 0.0 {
            out.crushes.push(Crush {
                entity_id: self.id,
                at: [f64::from(x) + 0.5, self.y, f64::from(z) + 0.5],
                damage,
                damage_type,
            });
        }
    }

    /// Becomes an item where it is.
    fn break_up(&self, around: &Around<'_>, out: &mut Fallen) {
        let (x, z) = self.column;
        let name = around.blocks.block_name(self.state);
        if let Some(item) = name.and_then(|name| around.items.index(name)) {
            out.drops.push(ItemDrop {
                stack: Slot {
                    count: 1,
                    item_id: i32::from(item),
                    ..Slot::empty()
                },
                position: [f64::from(x) + 0.5, self.y, f64::from(z) + 0.5],
                velocity: [0.0, 0.2, 0.0],
                pickup_delay: BLOCK_PICKUP_DELAY,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::packet_id;
    use mako_world_v774::Dimension;
    use serde_json::Value;

    use super::*;
    use crate::v774::world::FlatBlocks;

    const RECORDED: [&str; 2] = [
        include_str!("../../../mako-difftest/traces/1.21.11-own-worlds/falling.json"),
        include_str!("../../../mako-difftest/traces/1.21.11-own-landing/landing.json"),
    ];
    const FALLING_BLOCK: i32 = 51;
    const BLOCKS: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:stone": {"states": [{"id": 1, "default": true}]},
        "minecraft:grass_block": {"states": [{"id": 9, "default": true}]},
        "minecraft:dirt": {"states": [{"id": 10, "default": true}]},
        "minecraft:sand": {"states": [{"id": 118, "default": true}]},
        "minecraft:gravel": {"states": [{"id": 124, "default": true}]},
        "minecraft:bedrock": {"states": [{"id": 85, "default": true}]},
        "minecraft:anvil": {"states": [{"id": 90, "default": true}]},
        "minecraft:water": {"states": [{"id": 86, "default": true, "properties": {"level": "0"}}]},
        "minecraft:torch": {"states": [{"id": 2, "default": true}]},
        "minecraft:short_grass": {"states": [{"id": 3, "default": true}]},
        "minecraft:stone_slab": {"states": [
            {"id": 4, "default": true, "properties": {"type": "bottom", "waterlogged": "false"}},
            {"id": 11, "properties": {"type": "bottom", "waterlogged": "true"}},
            {"id": 12, "properties": {"type": "top", "waterlogged": "true"}}
        ]},
        "minecraft:oak_fence": {"states": [
            {"id": 5, "default": true, "properties": {"east": "false", "north": "false", "south": "false", "waterlogged": "false", "west": "false"}},
            {"id": 13, "properties": {"east": "false", "north": "false", "south": "false", "waterlogged": "true", "west": "false"}}
        ]},
        "minecraft:chest": {"states": [{"id": 14, "default": true, "properties": {"facing": "north", "type": "single", "waterlogged": "true"}}]},
        "minecraft:oak_sign": {"states": [{"id": 15, "default": true, "properties": {"rotation": "0", "waterlogged": "true"}}]},
        "minecraft:rail": {"states": [
            {"id": 16, "default": true, "properties": {"shape": "north_south", "waterlogged": "true"}},
            {"id": 17, "properties": {"shape": "north_south", "waterlogged": "false"}}
        ]},
        "minecraft:oak_stairs": {"states": [{"id": 18, "default": true, "properties": {"facing": "north", "half": "bottom", "shape": "straight", "waterlogged": "true"}}]},
        "minecraft:ladder": {"states": [{"id": 19, "default": true, "properties": {"facing": "north", "waterlogged": "true"}}]},
        "minecraft:kelp_plant": {"states": [{"id": 20, "default": true}]},
        "minecraft:kelp": {"states": [{"id": 21, "default": true, "properties": {"age": "0"}}]},
        "minecraft:tall_seagrass": {"states": [
            {"id": 22, "default": true, "properties": {"half": "lower"}},
            {"id": 23, "properties": {"half": "upper"}}
        ]},
        "minecraft:tall_grass": {"states": [
            {"id": 24, "default": true, "properties": {"half": "lower"}},
            {"id": 25, "properties": {"half": "upper"}}
        ]},
        "minecraft:large_fern": {"states": [
            {"id": 26, "default": true, "properties": {"half": "lower"}},
            {"id": 27, "properties": {"half": "upper"}}
        ]},
        "minecraft:sunflower": {"states": [
            {"id": 28, "default": true, "properties": {"half": "lower"}},
            {"id": 29, "properties": {"half": "upper"}}
        ]},
        "minecraft:snow": {"states": [
            {"id": 30, "default": true, "properties": {"layers": "1"}},
            {"id": 31, "properties": {"layers": "3"}}
        ]},
        "minecraft:anvil": {"states": [{"id": 6, "default": true, "properties": {"facing": "north"}}]},
        "minecraft:red_concrete_powder": {"states": [{"id": 7, "default": true}]},
        "minecraft:red_concrete": {"states": [{"id": 8, "default": true}]}
    }"#;
    const ITEMS: &[u8] = br#"{"minecraft:air": {}, "minecraft:sand": {}, "minecraft:gravel": {},
        "minecraft:red_concrete_powder": {}}"#;

    struct Fixture {
        world: ServerWorld,
        blocks: BlockRegistry,
        items: ItemRegistry,
        physics: BlockPhysicsTable,
        falling: FallingBlocks,
        /// The first free height; it is 4 in the recording.
        surface: i32,
    }

    impl Fixture {
        fn new() -> Self {
            let blocks = BlockRegistry::from_blocks_report(BLOCKS).unwrap();
            let world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
            Self {
                surface: world.surface_y(),
                world,
                items: ItemRegistry::from_items_report(ITEMS).unwrap(),
                physics: BlockPhysicsTable::new(&blocks),
                blocks,
                falling: FallingBlocks::default(),
            }
        }

        /// A block as the recording names it, with all its properties or as it is without any.
        fn state(&self, name: &str) -> BlockState {
            let named = self.blocks.state_by_name(name);
            named.or_else(|| self.blocks.default_state(name)).unwrap()
        }

        fn set(&mut self, [x, y, z]: [i32; 3], name: &str) {
            let state = self.state(name);
            let y = y - 4 + self.surface;
            assert!(self.world.set_block(x, y, z, state));
        }

        fn tick(&mut self) -> Fallen {
            let mut around = Around {
                world: &mut self.world,
                blocks: &self.blocks,
                items: &self.items,
                physics: &self.physics,
                kind: FALLING_BLOCK,
            };
            self.falling.tick(&mut around, MAX_FALLING)
        }

        /// What a tick showed: blocks that begin to fall, land, or become an item.
        fn seen(&self, tick: i64, fallen: &Fallen) -> Vec<Value> {
            let up = f64::from(4 - self.surface);
            let mut seen = Vec::new();
            for payload in &fallen.payloads {
                let id = packet_id(payload).unwrap();
                if id == SpawnEntity::ID {
                    let spawn = SpawnEntity::decode(payload).unwrap();
                    assert_eq!(spawn.kind, FALLING_BLOCK);
                    let [x, y, z] = spawn.position;
                    let name = self.blocks.block_name(spawn.data as u32).unwrap();
                    seen.push(serde_json::json!([tick, "falls", [x, y + up, z], name]));
                } else if id == BlockUpdate::ID {
                    let update = BlockUpdate::decode(payload).unwrap();
                    let BlockPos { x, y, z } = update.location;
                    // Air and water are what is left when something goes.
                    if ![0, 86].contains(&update.block_state) {
                        let name = self.blocks.block_name(update.block_state as u32).unwrap();
                        let y = y + 4 - self.surface;
                        // The real server shows the powder for a tick before it sets.
                        let tick = tick + i64::from(name == "minecraft:red_concrete");
                        seen.push(serde_json::json!([tick, "lands", [x, y, z], name]));
                    }
                }
            }
            for drop in &fallen.drops {
                let [x, y, z] = drop.position;
                let y = ((y + up) * 1000.0).round() / 1000.0;
                let name = self.items.name(drop.stack.item_id as u16).unwrap();
                seen.push(serde_json::json!([tick, "item", [x, y, z], name]));
            }
            seen
        }
    }

    fn cell(at: &Value) -> [i32; 3] {
        std::array::from_fn(|axis| at[axis].as_i64().unwrap() as i32)
    }

    #[test]
    fn blocks_fall_and_land_like_in_the_real_world() {
        let recorded = RECORDED.map(|file| serde_json::from_str::<Value>(file).unwrap());
        let scenes = recorded.iter().flat_map(|file| file["scenes"].as_array());
        let sorted = |mut list: Vec<Value>| {
            list.sort_by_key(|one| (one[0].as_i64(), one.to_string()));
            list
        };
        for scene in scenes.flatten() {
            let mut fixture = Fixture::new();
            for block in scene["blocks"].as_array().unwrap() {
                fixture.set(cell(&block[0]), block[1].as_str().unwrap());
            }
            if let Some(dug) = scene.get("dug") {
                for _ in 0..5 {
                    assert!(fixture.tick().payloads.is_empty(), "it stands on something");
                }
                fixture.set(cell(dug), "minecraft:air");
            }
            assert!(fixture.tick().payloads.is_empty());
            let mut seen = Vec::new();
            for tick in 0..40 {
                let fallen = fixture.tick();
                seen.extend(fixture.seen(tick, &fallen));
            }
            let all = scene["seen"].as_array().unwrap();
            let sets = |at: &Value| {
                all.iter()
                    .any(|one| one[2] == *at && one[3] == "minecraft:red_concrete")
            };
            let mut expected = all.clone();
            expected.retain(|one| {
                one[1] != "lands" || one[3] != "minecraft:red_concrete_powder" || !sets(&one[2])
            });
            assert_eq!(sorted(seen), sorted(expected));
            assert!(fixture.falling.at_rest());
            for block in scene["after"].as_array().into_iter().flatten() {
                let [x, y, z] = cell(&block[0]);
                let left = fixture.world.block(x, y - 4 + fixture.surface, z);
                let wanted = fixture.state(block[1].as_str().unwrap());
                assert_eq!(left, Some(wanted), "{block}");
            }
        }
    }

    /// What an anvil took after 1 to 21 blocks in the real game (Oracle traces runs 53171237045,
    /// 53178633340 and 53182082653).
    #[test]
    fn an_anvil_takes_what_the_real_one_took_after_every_distance() {
        const REAL: [f32; 21] = [
            0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 16.0, 16.0, 18.0, 22.0, 24.0, 26.0, 28.0, 30.0,
            30.0, 34.0, 36.0, 38.0, 40.0, 40.0,
        ];
        let taken: Vec<f32> = (1..=21)
            .map(|height| {
                let mut fixture = Fixture::new();
                fixture.set([0, 4 + height, 0], "minecraft:anvil");
                let mut crushes = (0..80).flat_map(|_| fixture.tick().crushes);
                let damage = crushes.next().map_or(0.0, |crush| crush.damage);
                assert_eq!(crushes.next(), None);
                damage
            })
            .collect();
        assert_eq!(taken, REAL);
    }

    #[test]
    fn a_block_that_falls_out_of_the_world_is_gone() {
        let mut fixture = Fixture::new();
        for y in 0..4 {
            fixture.set([0, y, 0], "minecraft:air");
        }
        fixture.set([0, 4, 0], "minecraft:sand");
        let mut fallen = Vec::new();
        for _ in 0..200 {
            fallen.push(fixture.tick());
        }
        assert!(fixture.falling.at_rest());
        assert!(fallen.iter().all(|tick| tick.drops.is_empty()));
        let sent: Vec<i32> = fallen
            .iter()
            .flat_map(|tick| &tick.payloads)
            .map(|payload| packet_id(payload).unwrap())
            .collect();
        assert_eq!(sent.last(), Some(&RemoveEntities::ID));
        assert_eq!(sent.len(), 4, "{sent:?}");
    }

    #[test]
    fn no_more_than_the_limit_falls_at_once_and_none_is_forgotten() {
        let mut fixture = Fixture::new();
        for x in 0..40 {
            for z in 0..40 {
                fixture.set([x, 6, z], "minecraft:sand");
            }
        }
        let mut lands = 0;
        for _ in 0..60 {
            let fallen = fixture.tick();
            assert!(fixture.falling.falling.len() <= MAX_FALLING);
            let seen = fixture.seen(0, &fallen);
            lands += seen.iter().filter(|one| one[1] == "lands").count();
        }
        assert_eq!(lands, 1600);
    }
}
