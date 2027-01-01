//! A stone yard for tests: what the real server did with mobs in the same yard is in
//! `mako-difftest/traces/1.21.11-mobs-*`, recorded by `tools/server-probe/mobhurt.py`.

use mako_physics_v774::BlockPhysicsTable;
use mako_protocol::packet::Packet;
use mako_protocol::v774::hud::clientbound::DamageEvent;
use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry};
use serde_json::{Value, json};

use super::mobs::{Mob, MobKind, MobOutput, Mobs, PlayerRef, World};
use super::world::{FlatBlocks, ServerWorld};

const NIGHT: i64 = 18_000;
/// The yard's ground is this far over the flat world's, so that pits fit into it.
const RAISED: i32 = 12;
const AROUND: i32 = 14;

pub(super) struct Yard {
    world: ServerWorld,
    blocks: BlockRegistry,
    items: ItemRegistry,
    physics: BlockPhysicsTable,
    pub(super) mobs: Mobs,
    pub(super) players: Vec<PlayerRef>,
    /// Nobody walks, as in the recordings of mobs without speed.
    pub(super) rooted: bool,
    ground: i32,
}

/// A block named as in a command: `stone_slab[type=top]`.
fn states(names: &[&str]) -> Value {
    let mut report = serde_json::Map::new();
    report.insert(
        "minecraft:air".into(),
        json!({"states": [{"id": 0, "default": true}]}),
    );
    for (number, full) in names.iter().enumerate() {
        let (name, rest) = full.split_once('[').unwrap_or((full, ""));
        let properties: serde_json::Map<String, Value> = rest
            .trim_end_matches(']')
            .split(',')
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| (key.to_string(), value.into()))
            .collect();
        let block = report
            .entry(format!("minecraft:{name}"))
            .or_insert_with(|| json!({"properties": {}, "states": []}));
        for (key, value) in &properties {
            let values = block["properties"]
                .as_object_mut()
                .unwrap()
                .entry(key.clone())
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .unwrap();
            if !values.contains(value) {
                values.push(value.clone());
            }
        }
        let list = block["states"].as_array_mut().unwrap();
        let first = list.is_empty();
        list.push(json!({"id": number + 1, "default": first, "properties": properties}));
    }
    Value::Object(report)
}

impl Yard {
    /// Stone all around `middle`. `names`: every state the test puts into it.
    pub(super) fn new(middle: [f64; 3], names: &[&str]) -> Self {
        let mut all = vec!["stone", "bedrock", "dirt", "grass_block"];
        for name in names {
            if *name != "air" && !all.contains(name) {
                all.push(name);
            }
        }
        let report = serde_json::to_vec(&states(&all)).unwrap();
        let blocks = BlockRegistry::from_blocks_report(&report).unwrap();
        let world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::from_registry(&blocks));
        let items: serde_json::Map<String, Value> = [
            "porkchop",
            "cooked_porkchop",
            "beef",
            "cooked_beef",
            "leather",
            "mutton",
            "cooked_mutton",
            "white_wool",
            "chicken",
            "cooked_chicken",
            "feather",
            "rotten_flesh",
            "bone",
            "arrow",
            "gunpowder",
            "string",
            "bow",
        ]
        .into_iter()
        .map(|name| (format!("minecraft:{name}"), json!({})))
        .collect();
        let mut mobs = Mobs::new(7);
        mobs.set_spawning(false);
        let mut yard = Self {
            ground: world.surface_y() + RAISED,
            physics: BlockPhysicsTable::new(&blocks),
            items: ItemRegistry::from_items_report(&serde_json::to_vec(&items).unwrap()).unwrap(),
            world,
            blocks,
            mobs,
            players: Vec::new(),
            rooted: false,
        };
        let [x, _, z] = middle.map(|v| v.floor() as i32);
        yard.fill(
            [x - AROUND, 1 - RAISED, z - AROUND],
            [x + AROUND, -1, z + AROUND],
            "stone",
        );
        yard.player([middle[0] + 30.0, 0.0, middle[2]], false);
        yard
    }

    pub(super) fn player(&mut self, at: [f64; 3], targetable: bool) {
        let number = self.players.len() as i32 + 1;
        self.players.push(PlayerRef {
            peer: number as u64,
            entity_id: number,
            position: [at[0], at[1] + f64::from(self.ground), at[2]],
            targetable,
            pushes: true,
            held: [0; 2],
            radius: 8,
        });
    }

    fn state(&self, name: &str) -> u32 {
        if name == "air" {
            return mako_world_v774::AIR;
        }
        let (short, rest) = name.split_once('[').unwrap_or((name, ""));
        let wanted: Vec<_> = rest
            .trim_end_matches(']')
            .split(',')
            .filter_map(|pair| pair.split_once('='))
            .collect();
        (0..self.blocks.state_count() as u32)
            .find(|&state| {
                self.blocks.short_name(state) == Some(short)
                    && wanted
                        .iter()
                        .all(|(key, value)| self.blocks.property(state, key) == Some(*value))
            })
            .unwrap_or_else(|| panic!("the yard has no {name}"))
    }

    /// Both corners count; the height 0 is the block on the ground.
    pub(super) fn fill(&mut self, from: [i32; 3], to: [i32; 3], name: &str) {
        let state = self.state(name);
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    self.world.set_block(x, y + self.ground, z, state);
                }
            }
        }
    }

    pub(super) fn spawn(&mut self, kind: &str, at: [f64; 3]) -> i32 {
        let kind = MobKind::from_name(&format!("minecraft:{kind}")).unwrap();
        let at = [at[0], at[1] + f64::from(self.ground), at[2]];
        self.mobs.spawn(kind, at, 0.0).0
    }

    pub(super) fn mob(&self, id: i32) -> &Mob {
        self.mobs.get(id).unwrap()
    }

    /// Where the mob is, with the yard's ground as 0.
    pub(super) fn place(&self, id: i32) -> [f64; 3] {
        let [x, y, z] = self.mob(id).position;
        [x, y - f64::from(self.ground), z]
    }

    pub(super) fn put(&mut self, id: i32, at: [f64; 3]) {
        self.mobs
            .put(id, [at[0], at[1] + f64::from(self.ground), at[2]]);
    }

    pub(super) fn tick(&mut self) -> MobOutput {
        if self.rooted {
            self.mobs.rest();
        }
        let mut out = MobOutput::default();
        let mut ctx = World {
            world: &mut self.world,
            blocks: &self.blocks,
            items: &self.items,
            physics: &self.physics,
        };
        self.mobs.tick(&mut ctx, &self.players, NIGHT, &mut out);
        out
    }

    pub(super) fn item_name(&self, id: i32) -> &str {
        self.items.name(id as u16).unwrap()
    }
}

/// The damage types a tick told the players about, for one mob.
pub(super) fn damage_types(out: &MobOutput, id: i32) -> Vec<i32> {
    out.broadcast
        .iter()
        .filter_map(|payload| DamageEvent::decode(payload).ok())
        .filter(|event| event.entity_id == id)
        .map(|event| event.source_type_id)
        .collect()
}

pub(super) fn rows(path: &str) -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest/traces")
        .join(path);
    let trace: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    trace["rows"].as_array().unwrap().clone()
}

pub(super) fn place(value: &Value) -> [f64; 3] {
    std::array::from_fn(|axis| value[axis].as_f64().unwrap())
}
