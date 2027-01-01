//! The items of the server against those of the real 1.21.11 server.
//!
//! `tools/server-probe/ground.py` summoned items into small scenes and wrote down where each was
//! after every tick and every packet about it (`traces/1.21.11-ground`, GitHub runs 53168765568 and
//! for `passing` 53170492533). Here
//! the same items lie in the same blocks, with the same entity ids, and our server has to do the same
//! in the same ticks.

use std::collections::BTreeMap;
use std::path::Path;

use mako_physics_v774::{
    Aabb, BlockPhysics, BlockPhysicsTable, CollisionWorld, Dropped, FluidState, LooseState,
    push_block_boxes,
};
use mako_protocol::packet::packet_id;
use mako_protocol::v774::entities::clientbound::{SetEntityMotion, SyncEntityPosition};
use mako_world_v774::{AIR, Dimension};
use rustc_hash::FxHashMap;
use serde_json::{Value, json};

use super::super::world::FlatBlocks;
use super::*;

#[path = "../../../../mako-difftest/tests/game_blocks/mod.rs"]
mod game_blocks;

/// The recorded numbers are complete, so only another formula differs by more.
const EXACT: f64 = 1.0e-8;
const SURFACE: i32 = -60;
/// The two zeros are written differently and mean the same.
const MINUS_ZERO: &str = "8000000000000000";
const PLUS_ZERO: &str = "0000000000000000";
const NAMES: [&str; 13] = [
    "air",
    "cobblestone",
    "stone",
    "dirt",
    "diamond",
    "netherite_ingot",
    "netherite_sword",
    "ancient_debris",
    "nether_star",
    "ender_pearl",
    "iron_sword",
    "sand",
    "apple",
];

fn bits(value: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(value.as_str().unwrap(), 16).unwrap())
}

fn place(values: &[Value]) -> [f64; 3] {
    [0, 1, 2].map(|i| bits(&values[i]))
}

fn recording(name: &str) -> Value {
    let traces = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mako-difftest/traces");
    let path = traces.join("1.21.11-ground").join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// One recorded item: where it was after each tick, and what the real server said about it.
pub(super) struct Real {
    pub(super) label: String,
    pub(super) id: i32,
    born: u64,
    stack: Slot,
    place: [f64; 3],
    motion: [f64; 3],
    /// After how many ticks it was there for the last time.
    pub(super) last: u64,
    /// What `summon` was told besides.
    pub(super) extra: String,
    path: BTreeMap<u64, [f64; 3]>,
    counts: Vec<(u64, i32)>,
    /// The number of the tick that said it, counted from 0, the packet and its body.
    said: Vec<(u64, String, String)>,
}

impl Real {
    /// What the real server said in the tick after it had lived so many.
    pub(super) fn said_at(&self, lived: u64) -> Vec<(String, String)> {
        let said = self.said.iter().filter(|(at, _, _)| *at == lived);
        said.map(|(_, kind, body)| (kind.clone(), body.replace(MINUS_ZERO, PLUS_ZERO)))
            .collect()
    }

    fn at(&self, tick: u64) -> [f64; 3] {
        let known = self.path.range(..=tick).next_back();
        known.map_or(self.place, |(_, place)| *place)
    }
}

pub(super) struct Ground {
    world: ServerWorld,
    blocks: BlockRegistry,
    physics: BlockPhysicsTable,
    items: ItemRegistry,
    states: FxHashMap<[i32; 3], u32>,
    real: Vec<Real>,
    pub(super) ticks: u64,
}

impl Ground {
    pub(super) fn load(name: &str) -> Self {
        let recorded = recording(name);
        let blocks = game_blocks::game().unwrap().registry;
        let flat = FlatBlocks::from_registry(&blocks);
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, flat);
        assert_eq!(world.surface_y(), SURFACE);
        let mut states = FxHashMap::default();
        for (state, rows) in recorded["blocks"].as_object().unwrap() {
            let id = blocks
                .state_by_name(state)
                .or_else(|| blocks.default_state(state))
                .unwrap_or_else(|| panic!("no block {state}"));
            for row in rows.as_array().unwrap() {
                let [x, y, z, to] = [0, 1, 2, 3].map(|i| row[i].as_i64().unwrap() as i32);
                for x in x..=to {
                    assert!(world.set_block(x, y, z, id));
                    states.insert([x, y, z], id);
                }
            }
        }
        let items = item_registry();
        let real = recorded["items"].as_array().unwrap().iter();
        let real = real.map(|item| read_item(item, &items)).collect();
        Self {
            world,
            physics: BlockPhysicsTable::new(&blocks),
            blocks,
            items,
            states,
            real,
            ticks: recorded["ticks"].as_u64().unwrap(),
        }
    }

    /// One tick of the server's items.
    fn tick(&mut self, entities: &mut ItemEntities) -> Vec<Vec<u8>> {
        entities.tick(&mut self.world, &self.blocks, &self.items, &|_| true)
    }

    /// Lets the chosen items live and hands `look` each of them after each tick, with what the tick
    /// said about all of them.
    pub(super) fn play(
        &mut self,
        chosen: impl Fn(&Real) -> bool,
        mut look: impl FnMut(&Real, u64, Option<&ItemEntity>, &[Vec<u8>]),
    ) {
        let real = std::mem::take(&mut self.real);
        let mut entities = ItemEntities::new();
        for tick in 0..self.ticks {
            for item in real.iter().filter(|item| item.born == tick && chosen(item)) {
                entities.next_id = item.id - 1;
                entities.spawn(ItemDrop {
                    stack: item.stack.clone(),
                    position: item.place,
                    velocity: item.motion,
                    pickup_delay: 30_000,
                });
            }
            let said = self.tick(&mut entities);
            for item in real.iter().filter(|item| item.born <= tick && chosen(item)) {
                let ours = entities.get(ID_BASE + item.id);
                look(item, tick - item.born + 1, ours, &said);
            }
        }
        self.real = real;
    }
}

fn item_registry() -> ItemRegistry {
    let report: serde_json::Map<String, Value> = NAMES
        .iter()
        .map(|name| {
            let mut components = json!({});
            match *name {
                "ender_pearl" => components["minecraft:max_stack_size"] = json!(16),
                "iron_sword" | "netherite_sword" => {
                    components["minecraft:max_stack_size"] = json!(1);
                }
                _ => {}
            }
            // What the items report of 1.21.11 says.
            if name.starts_with("netherite") || *name == "ancient_debris" {
                components["minecraft:damage_resistant"] = json!({"types": "#minecraft:is_fire"});
            }
            if *name == "nether_star" {
                components["minecraft:damage_resistant"] =
                    json!({"types": "#minecraft:is_explosion"});
            }
            (
                format!("minecraft:{name}"),
                json!({"components": components}),
            )
        })
        .collect();
    ItemRegistry::from_items_report(Value::Object(report).to_string().as_bytes()).unwrap()
}

fn read_item(item: &Value, items: &ItemRegistry) -> Real {
    let number = |key: &str| item[key].as_u64().unwrap();
    let rows = |key: &str| item[key].as_array().into_iter().flatten();
    let triple = |key: &str| place(item[key].as_array().unwrap());
    let name = format!("minecraft:{}", item["item"].as_str().unwrap());
    let index = items.index(&name);
    Real {
        label: item["label"].as_str().unwrap().to_owned(),
        id: number("id") as i32,
        born: number("born"),
        stack: Slot {
            count: number("count") as i32,
            item_id: i32::from(index.unwrap_or_else(|| panic!("no item {name}"))),
            ..Slot::default()
        },
        place: triple("place"),
        motion: triple("motion"),
        last: number("last"),
        extra: item["extra"].as_str().unwrap().to_owned(),
        path: rows("path")
            .map(|row| {
                let row = row.as_array().unwrap();
                (row[0].as_u64().unwrap(), place(&row[1..]))
            })
            .collect(),
        counts: rows("counts")
            .map(|row| (row[0].as_u64().unwrap(), row[1].as_i64().unwrap() as i32))
            .collect(),
        said: rows("said")
            .map(|row| {
                let word = |i: usize| row[i].as_str().unwrap().to_owned();
                (row[0].as_u64().unwrap(), word(1), word(2))
            })
            .collect(),
    }
}

fn off(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max)
}

/// Items that our scene cannot play: commands move them or change the blocks around them while they
/// lie there, one burns (a test of its own), a torch fell off, and a big dripleaf bent under its item.
fn is_left_alone(item: &Real) -> bool {
    let other = [
        "floor gone",
        "covered by",
        "rest 5",
        "lava healthy",
        "top torch",
        "top big_dripleaf",
    ];
    !other.iter().any(|label| item.label.starts_with(label)) && item.label != "no gravity"
}

/// Fails with the first few of what is wrong and how many there are.
pub(super) fn nothing_wrong(wrong: &[String], of: usize) {
    assert!(of > 0, "nothing was compared");
    let shown = wrong.iter().take(25).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} of {of} are wrong:\n{}",
        wrong.len(),
        shown.join("\n")
    );
}

/// The blocks of a scene as the shared movement code sees a world.
struct View<'a>(&'a Ground);

impl View<'_> {
    fn state(&self, x: i32, y: i32, z: i32) -> u32 {
        let usual = || if y < SURFACE { 1 } else { AIR };
        self.0.states.get(&[x, y, z]).copied().unwrap_or_else(usual)
    }
}

impl CollisionWorld for View<'_> {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.0.physics.get(&self.0.blocks, self.state(x, y, z))
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        push_block_boxes(self.block_physics(x, y, z), x, y, z, out);
    }

    fn is_loaded(&self, _x: i32, _z: i32) -> bool {
        true
    }

    fn fluid_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.0.physics.fluid(&self.0.blocks, self.state(x, y, z))
    }

    fn lava_state(&self, x: i32, y: i32, z: i32) -> FluidState {
        self.0.physics.lava(&self.0.blocks, self.state(x, y, z))
    }
}

/// The movement the client already has is that of the real server too, but for the landing: the
/// real client lets an item bounce off everything with half its fall until the server's word comes,
/// and on the real server it stops dead. Left to the tests of our server are slime, beds and the
/// column over magma, where the server has its own number, scaffolding, which the plain view of the
/// blocks leaves out, and two swimmers that turn round so slowly that the shared code leaves out a
/// move. The lift in water and lava is 2.4e-11 a tick too small there: that is the tolerance.
#[test]
fn the_movement_of_the_client_without_its_bounce_is_that_of_the_server() {
    const SWIMS: f64 = 1.0e-6;
    const FALL: f64 = 0.04;
    const LIFT: f64 = 5.0e-4;
    const KEPT: f64 = -0.5 * 0.98;
    let ground = Ground::load("move");
    let world = View(&ground);
    let mut scratch = Vec::new();
    let (mut wrong, mut of) = (Vec::new(), 0);
    let springs = [
        "slime_block",
        "light_gray_bed",
        "column magma_block",
        "scaffolding",
        "beside column soul_sand",
    ];
    let chosen = |item: &&Real| {
        is_left_alone(item)
            && item.label != "puddle"
            && !springs.iter().any(|block| item.label.contains(block))
    };
    for item in ground.real.iter().filter(chosen) {
        of += 1;
        let mut said = LooseState {
            position: item.place,
            velocity: item.motion,
            places: 0,
            motions: 0,
            on_ground: false,
            no_gravity: false,
        };
        let mut ours = Dropped::new(item.id, said);
        for tick in 1..=item.last {
            let before = ours.velocity()[1];
            ours.tick(&world, &mut scratch);
            let [x, after, z] = ours.velocity();
            let bounced = |fell: f64| fell < 0.0 && (after - fell * KEPT).abs() < 1.0e-12;
            if bounced(before - FALL) || bounced(before + LIFT) {
                said.velocity = [x, 0.0, z];
                said.motions += 1;
                ours.sync(said);
            }
            let (here, there) = (ours.position(), item.at(tick));
            if off(here, there) > SWIMS {
                wrong.push(format!(
                    "{}: after tick {tick} {here:?}, the real one {there:?}",
                    item.label
                ));
                break;
            }
        }
    }
    nothing_wrong(&wrong, of);
}

#[test]
fn items_come_to_rest_where_the_real_ones_do() {
    let mut ground = Ground::load("move");
    let end = ground.ticks;
    let (mut wrong, mut of) = (Vec::new(), 0);
    ground.play(is_left_alone, |item, tick, ours, _| {
        if tick != end {
            return;
        }
        of += 1;
        let there = item.at(tick);
        let here = ours.map(|ours| ours.position);
        // Coarser than the next test, to show what somebody sees.
        if here.is_none_or(|here| off(here, there) > 0.01) {
            wrong.push(format!(
                "{}: {here:.3?}, the real one {there:.3?}",
                item.label
            ));
        }
    });
    nothing_wrong(&wrong, of);
}

#[test]
fn items_move_tick_by_tick_like_the_real_ones() {
    let mut ground = Ground::load("move");
    let mut wrong: BTreeMap<String, String> = BTreeMap::new();
    let mut of = 0;
    ground.play(is_left_alone, |item, tick, ours, _| {
        of += usize::from(tick == 1);
        let there = item.at(tick);
        let here = ours.map(|ours| ours.position);
        if here.is_none_or(|here| off(here, there) > EXACT) {
            wrong.entry(item.label.clone()).or_insert_with(|| {
                format!(
                    "{}: after tick {tick} {here:?}, the real one {there:?}",
                    item.label
                )
            });
        }
    });
    nothing_wrong(&wrong.into_values().collect::<Vec<_>>(), of);
}

/// What a tick's packets say about the item `id`, as the recording writes it.
pub(super) fn said_about(id: i32, payloads: &[Vec<u8>]) -> Vec<(String, String)> {
    let mut said = Vec::new();
    for payload in payloads {
        let kind = match packet_id(payload).unwrap() {
            SyncEntityPosition::ID => "sync",
            MoveEntityPos::ID => "move",
            SetEntityMotion::ID => "motion",
            SetEntityData::ID => "data",
            TeleportEntity::ID => "teleport",
            RemoveEntities::ID => {
                let gone = RemoveEntities::decode(payload).unwrap().entity_ids;
                if gone.contains(&id) {
                    said.push(("gone".to_owned(), String::new()));
                }
                continue;
            }
            _ => continue,
        };
        let mut body = &payload[1..];
        if mako_protocol::codec::read_var_int(&mut body).unwrap() != id {
            continue;
        }
        let body: String = body.iter().map(|byte| format!("{byte:02x}")).collect();
        said.push((kind.to_owned(), body.replace(MINUS_ZERO, PLUS_ZERO)));
    }
    said
}

/// The first tick is left out: there the real server repeats the place and the stack it has just
/// sent, which no client can notice.
#[test]
fn the_server_says_about_an_item_what_the_real_one_says() {
    let mut ground = Ground::load("move");
    let (mut wrong, mut of) = (BTreeMap::new(), 0);
    let end = ground.ticks;
    ground.play(is_left_alone, |item, tick, _, said| {
        // The look of a tick comes before the item moves in it, so it has lived one tick less.
        let lived = tick - 1;
        if lived == 0 || tick >= end {
            return;
        }
        of += 1;
        let ours = said_about(ID_BASE + item.id, said);
        let there = item.said_at(lived);
        if ours != there {
            wrong.entry(item.label.clone()).or_insert_with(|| {
                format!(
                    "{}: after {lived} ticks {ours:?}, the real one {there:?}",
                    item.label
                )
            });
        }
    });
    nothing_wrong(&wrong.into_values().collect::<Vec<_>>(), of);
}

/// An item inside a block is pushed to the nearest open side, each tick by 0.1 to 0.3 (140 items in
/// a lone block went 0.1008 to 0.2974).
#[test]
fn items_leave_a_block_they_are_in_like_the_real_ones() {
    let mut ground = Ground::load("buried");
    let (mut wrong, mut of) = (Vec::new(), 0);
    ground.play(
        |item| item.born == 0,
        |item, tick, ours, _| {
            if tick != 1 {
                return;
            }
            of += 1;
            let went = |to: [f64; 3]| [0, 1, 2].map(|i| to[i] - item.place[i]);
            let real = went(item.at(1));
            let ours = ours.map_or([f64::NAN; 3], |ours| went(ours.position));
            let fits = (0..3).all(|axis| {
                if real[axis].abs() > 0.0999 {
                    ours[axis] * real[axis].signum() > 0.0999
                        && ours[axis] * real[axis].signum() < 0.3001
                } else {
                    (ours[axis] - real[axis]).abs() < EXACT
                }
            });
            if !fits {
                wrong.push(format!(
                    "{}: {ours:.4?}, the real one {real:.4?}",
                    item.label
                ));
            }
        },
    );
    nothing_wrong(&wrong, of);
}

/// Plays the equal items of a scene and compares after every tick how many lie in each stack.
fn join_like_the_real_ones(scene: &str) {
    let mut ground = Ground::load(scene);
    let (mut wrong, mut of) = (BTreeMap::new(), 0);
    // The others have an age, a delay, an owner or a name that a drop of ours cannot be given.
    let chosen = |item: &Real| item.extra.is_empty();
    ground.play(chosen, |item, tick, ours, _| {
        of += usize::from(tick == 1);
        let there = (tick <= item.last).then(|| {
            let known = item.counts.iter().rev().find(|(at, _)| *at <= tick);
            known.map_or(item.stack.count, |(_, count)| *count)
        });
        let here = ours.map(|ours| ours.stack.count);
        if here != there {
            let name = format!("{} {}", item.label, item.id);
            wrong.entry(name.clone()).or_insert_with(|| {
                format!("{name}: after tick {tick} {here:?}, the real one {there:?}")
            });
        }
    });
    nothing_wrong(&wrong.into_values().collect::<Vec<_>>(), of);
}

/// How near, how soon, and which of the two is left.
#[test]
fn lying_items_join_when_the_real_ones_do() {
    join_like_the_real_ones("merge");
}

/// One that gets into another block looks for others sooner.
#[test]
fn falling_items_join_when_the_real_ones_do() {
    join_like_the_real_ones("passing");
}

/// The item that stays keeps its place, the younger age and the longer wait.
#[test]
fn joined_items_keep_the_younger_age_and_the_longer_wait() {
    let mut ground = Ground::load("merge");
    let surface = f64::from(SURFACE);
    // `age (2, 5)`, `delay (2, 5)` and the same with the other number first.
    for (ages, delays) in [([100, 3000], [5, 200]), ([3000, 100], [200, 5])] {
        let mut entities = ItemEntities::new();
        for (i, x) in [0.5, 0.8].into_iter().enumerate() {
            entities.spawn(ItemDrop {
                stack: Slot {
                    count: [2, 5][i],
                    item_id: 1,
                    ..Slot::default()
                },
                position: [x, surface, 0.5],
                velocity: [0.0; 3],
                pickup_delay: delays[i],
            });
            entities.list[i].age = ages[i];
        }
        for tick in 1..=40 {
            assert_eq!(entities.len(), 2, "before tick {tick}");
            ground.tick(&mut entities);
        }
        assert_eq!(entities.len(), 1, "after 40 ticks");
        let left = entities.iter().next().unwrap();
        assert_eq!((left.stack.count, left.age), (7, 140));
        assert_eq!(left.pickup_delay, 160);
        assert!(off(left.position, [0.8, surface, 0.5]) < EXACT);
    }
}

/// How long a full world of items takes: `cargo test --release -p mako-integrated-server --lib
/// full_world -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn a_full_world_of_items() {
    use std::time::{Duration, Instant};
    let mut ground = Ground::load("move");
    for (what, apart, height) in [
        ("lying apart", 1.1, 0.0),
        ("lying close", 0.05, 0.0),
        ("falling", 1.1, 30.0),
    ] {
        let mut entities = ItemEntities::new();
        for n in 0..MAX_ITEMS {
            let at = |n: usize| (n as f64).mul_add(apart, -50.0);
            entities.spawn(ItemDrop {
                stack: Slot {
                    count: 64,
                    item_id: 1 + (n % 5) as i32,
                    ..Slot::default()
                },
                position: [at(n % 45), f64::from(SURFACE) + height, at(n / 45)],
                velocity: [0.0; 3],
                pickup_delay: 30_000,
            });
        }
        // The shared movement of the same items, without looks, joining and packets.
        let world = View(&ground);
        let mut scratch = Vec::new();
        let mut moving: Vec<Dropped> = entities
            .iter()
            .map(|item| {
                let start = LooseState {
                    position: item.position,
                    velocity: [0.0; 3],
                    places: 0,
                    motions: 0,
                    on_ground: false,
                    no_gravity: false,
                };
                Dropped::new(item.id, start)
            })
            .collect();
        let begin = Instant::now();
        for _ in 0..200 {
            for item in &mut moving {
                item.tick(&world, &mut scratch);
            }
        }
        println!(
            "the shared movement {what}: {:?} a tick",
            begin.elapsed() / 200
        );
        let mut times = Vec::new();
        for _ in 0..200 {
            let begin = Instant::now();
            ground.tick(&mut entities);
            times.push(begin.elapsed());
        }
        times.sort();
        let mean = times.iter().sum::<Duration>() / times.len() as u32;
        println!(
            "{} items {what}: {mean:?} a tick, the longest {:?}",
            entities.len(),
            times[times.len() - 1]
        );
    }
}
