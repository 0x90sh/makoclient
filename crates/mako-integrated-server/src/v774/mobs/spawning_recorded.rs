//! Where, when and how monsters appear and leave, against thousands of ticks of the real server
//! (`tools/server-probe/spawn.py`, `traces/1.21.11-spawning`).

use mako_protocol::packet::{Packet, packet_id};
use mako_protocol::v774::entities::clientbound::SpawnEntity;
use mako_world_v774::light::LightTable;
use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry};
use serde_json::Value;

use super::{EntityIds, MobKind, MobOutput, Mobs, PlayerRef, World};
use crate::v774::world::{FlatBlocks, ServerWorld};
use mako_physics_v774::BlockPhysicsTable;

#[path = "../../../../mako-difftest/tests/game_blocks/mod.rs"]
mod game_blocks;

const SPAWNING: &str =
    include_str!("../../../../mako-difftest/traces/1.21.11-spawning/spawning.json");
/// A state a line, and whether a zombie appeared with it below its feet, at its feet and at its head.
const BLOCKS: &str = include_str!("../../../../mako-difftest/traces/1.21.11-spawning/blocks.txt");

const MIDNIGHT: i64 = 18_000;
/// The cell a monster stands in on the floor of these worlds.
const FEET: i32 = -60;
/// Where the player stands: in the middle of a chunk, as in the recordings, and far from the world spawn.
const HOME: [f64; 3] = [328.5, FEET as f64, 8.5];

struct Field {
    world: ServerWorld,
    blocks: BlockRegistry,
    items: ItemRegistry,
    physics: BlockPhysicsTable,
}

impl Field {
    /// Four layers of stone at the bottom of the world.
    fn new() -> Self {
        let blocks = game_blocks::game().unwrap().registry;
        let stone = blocks.default_state("minecraft:stone").unwrap();
        let layers = FlatBlocks {
            bedrock: stone,
            dirt: stone,
            grass: stone,
            stone,
        };
        let mut world = ServerWorld::flat(Dimension::OVERWORLD, layers);
        world.set_light_opacity(crate::v774::light_opacity(&blocks));
        Self {
            world,
            physics: BlockPhysicsTable::new(&blocks),
            items: ItemRegistry::from_items_report(b"{}").unwrap(),
            blocks,
        }
    }

    fn state(&self, name: &str) -> u32 {
        let name = format!("minecraft:{name}");
        self.blocks
            .state_by_name(&name)
            .or_else(|| self.blocks.default_state(&name))
            .unwrap_or_else(|| panic!("{name}"))
    }

    fn fill(&mut self, from: [i32; 3], to: [i32; 3], name: &str) {
        let state = self.state(name);
        for x in from[0]..=to[0] {
            for z in from[2]..=to[2] {
                for y in from[1]..=to[1] {
                    self.world.set_block(x, y, z, state);
                }
            }
        }
    }

    fn every_column(&mut self, mut change: impl FnMut(&mut ServerWorld, i32, i32)) {
        for x in -48..480 {
            for z in -144..160 {
                change(&mut self.world, x, z);
            }
        }
    }

    fn roof(&mut self, y: i32) {
        let stone = self.state("stone");
        self.every_column(|world, x, z| {
            world.set_block(x, y, z, stone);
        });
    }

    fn tick(&mut self, mobs: &mut Mobs, players: &[PlayerRef], time: i64, out: &mut MobOutput) {
        let mut ctx = World {
            world: &mut self.world,
            blocks: &self.blocks,
            items: &self.items,
            physics: &self.physics,
        };
        mobs.tick(&mut ctx, players, time, out);
    }
}

fn player(position: [f64; 3], radius: i32) -> PlayerRef {
    PlayerRef {
        peer: 1,
        entity_id: 1,
        position,
        targetable: false,
        held: [0; 2],
        radius,
    }
}

/// The places of the monsters in `out`, in the order they appeared.
fn appeared(out: &mut MobOutput) -> Vec<(MobKind, [f64; 3])> {
    let ids = EntityIds::default();
    let places = out.broadcast.iter().filter_map(|payload| {
        if packet_id(payload).ok() != Some(SpawnEntity::ID) {
            return None;
        }
        let spawn = SpawnEntity::decode(payload).unwrap();
        let mut kinds = MobKind::ALL.into_iter();
        let kind = kinds.find(|kind| kind.hostile() && ids.mob(*kind) == spawn.kind)?;
        Some((kind, spawn.position))
    });
    let places = places.collect();
    out.broadcast.clear();
    places
}

/// Mobs with no animals of new chunks in the way.
fn mobs(seed: u64) -> Mobs {
    let mut mobs = Mobs::new(seed);
    mobs.mark_populated((-40..40).flat_map(|x| (-40..40).map(move |z| (x, z))));
    mobs
}

/// Takes every monster away again, as the probe does, so that the limit is never in the way.
fn clear(mobs: &mut Mobs) {
    mobs.list.retain(|mob| !mob.kind.hostile());
}

/// Whether a zombie ever finds a place at `at` in a hundred tries.
fn comes(field: &mut Field, mobs: &mut Mobs, at: [i32; 3]) -> bool {
    let [x, y, z] = at.map(f64::from);
    let mut ctx = World {
        world: &mut field.world,
        blocks: &field.blocks,
        items: &field.items,
        physics: &field.physics,
    };
    let at = [x + 0.5, y, z + 0.5];
    (0..100).any(|_| mobs.can_spawn(&mut ctx, MobKind::Zombie, at, Some(MIDNIGHT)))
}

/// A dark room as the probe built them, 4 blocks wide and 3 high, with `state` in one layer: the
/// floor (-1), where the feet are (0) or the head (1).
fn room(field: &mut Field, layer: i32, state: &str) {
    field.fill([-1, FEET - 1, -1], [4, FEET + 3, 4], "stone");
    field.fill([0, FEET, 0], [3, FEET + 2, 3], "air");
    field.fill([0, FEET + layer, 0], [3, FEET + layer, 3], state);
}

fn recorded() -> Value {
    serde_json::from_str(SPAWNING).unwrap()
}

fn numbers(value: &Value) -> Vec<f64> {
    let numbers = value.as_array().unwrap().iter();
    numbers.map(|n| n.as_f64().unwrap()).collect()
}

fn shares(counts: &[f64]) -> Vec<f64> {
    let all: f64 = counts.iter().sum();
    counts.iter().map(|n| n / all).collect()
}

fn sideways(at: [f64; 3], from: [f64; 3]) -> f64 {
    (at[0] - from[0]).hypot(at[2] - from[2])
}

fn straight(at: [f64; 3], from: [f64; 3]) -> f64 {
    sideways(at, from).hypot(at[1] - from[1])
}

/// Where monsters appear on the floor within `ticks` ticks at midnight, each into an empty world.
fn rounds(field: &mut Field, from: [f64; 3], ticks: usize) -> Vec<Vec<(MobKind, [f64; 3])>> {
    let players = [player(from, 10)];
    let mut mobs = mobs(3);
    let mut all = Vec::new();
    for _ in 0..ticks {
        let mut out = MobOutput::default();
        field.tick(&mut mobs, &players, MIDNIGHT, &mut out);
        let mut places = appeared(&mut out);
        places.retain(|(_, at)| at[1].floor() as i32 == FEET);
        all.push(places);
        clear(&mut mobs);
    }
    all
}

#[test]
fn monsters_appear_up_to_128_blocks_away_as_recorded() {
    let mut field = Field::new();
    let from = HOME;
    let mut rings = [0.0; 13];
    for (_, at) in rounds(&mut field, from, 100).into_iter().flatten() {
        let away = straight(at, from);
        assert!(away > 24.0 && away <= 128.0, "{at:?} is {away} away");
        rings[(((away - 24.0) / 8.0) as usize).min(12)] += 1.0;
    }
    let real = shares(&numbers(&recorded()["rings_of_8_from_24"]));
    for (ring, (ours, real)) in shares(&rings).into_iter().zip(real).enumerate() {
        let near = 24 + 8 * ring;
        assert!(
            (ours - real).abs() < 0.04,
            "from {near} blocks on: {ours:.3}, recorded {real:.3}"
        );
    }
    let all: f64 = rings.iter().sum();
    assert!(all > 1000.0, "only {all} monsters in 100 ticks");
}

#[test]
fn a_dark_world_is_full_after_one_tick() {
    let mut field = Field::new();
    field.roof(-57);
    let recorded = recorded();
    let real = &recorded["one_tick_from_empty"];
    let least = real["least"].as_u64().unwrap() as usize;
    let most = real["most"].as_u64().unwrap() as usize;
    let players = [player(HOME, 10)];
    let mut mobs = mobs(4);
    for _ in 0..30 {
        field.tick(&mut mobs, &players, MIDNIGHT, &mut MobOutput::default());
        let there = mobs.iter().filter(|mob| mob.kind.hostile()).count();
        // A few more or fewer than in 301 recorded ticks may happen.
        assert!(
            (least - 2..=most + 4).contains(&there),
            "{there} monsters, recorded {least} to {most}"
        );
        clear(&mut mobs);
    }
}

/// Two players who are far apart get a limit each.
#[test]
fn every_player_has_a_limit_of_their_own() {
    let mut field = Field::new();
    field.roof(-57);
    let recorded = recorded();
    let real = recorded["two_players_after_one_tick"]["272"]
        .as_u64()
        .unwrap() as usize;
    let other = PlayerRef {
        peer: 2,
        entity_id: 2,
        ..player([HOME[0] - 272.0, HOME[1], HOME[2]], 10)
    };
    let players = [player(HOME, 10), other];
    let mut mobs = mobs(5);
    for _ in 0..20 {
        field.tick(&mut mobs, &players, MIDNIGHT, &mut MobOutput::default());
        let there = mobs.iter().filter(|mob| mob.kind.hostile()).count();
        // Twice what one player has: 70 to 80 each.
        assert!(
            (138..=164).contains(&there),
            "{there} monsters for two, recorded {real}"
        );
        clear(&mut mobs);
    }
}

#[test]
fn a_small_view_has_the_same_limit_but_no_monsters_outside() {
    let mut field = Field::new();
    let recorded = recorded();
    let real = &recorded["view_of_5_chunks"];
    let players = [player(HOME, 5)];
    let mut mobs = mobs(6);
    let mut out = MobOutput::default();
    for _ in 0..10 {
        field.tick(&mut mobs, &players, MIDNIGHT, &mut out);
    }
    let there = mobs.iter().filter(|mob| mob.kind.hostile()).count();
    assert!(
        (68..=84).contains(&there),
        "{there} monsters, recorded {}",
        real["limit"]
    );
    let farthest = real["farthest_along_an_axis"].as_f64().unwrap();
    for (_, at) in appeared(&mut out) {
        let away = (at[0] - HOME[0]).abs().max((at[2] - HOME[2]).abs());
        assert!(
            away <= farthest,
            "{at:?} is {away} away, recorded {farthest}"
        );
    }
}

/// With the roof of the world high above, few tries hit the floor, so the groups lie apart.
#[test]
fn monsters_come_in_groups_and_as_rarely_as_recorded_under_a_high_roof() {
    let mut field = Field::new();
    field.roof(319);
    let from = HOME;
    let ticks = 3000;
    let (mut monsters, mut groups) = (0, Vec::new());
    for places in rounds(&mut field, from, ticks) {
        monsters += places.len();
        let mut last: Option<[f64; 3]> = None;
        for (kind, at) in places {
            let along =
                |last: [f64; 3]| (last[0] - at[0]).abs() <= 30.0 && (last[2] - at[2]).abs() <= 30.0;
            if !last.is_some_and(along) {
                groups.push(Vec::new());
            }
            groups.last_mut().unwrap().push((kind, at));
            last = Some(at);
        }
    }
    let recorded = recorded();
    let real = &recorded["high_roof"];
    let per_tick = |key: &str| real[key].as_f64().unwrap() / real["ticks"].as_f64().unwrap();
    for (what, ours, real) in [
        ("monsters", monsters, per_tick("monsters")),
        ("groups", groups.len(), per_tick("groups")),
    ] {
        let ours = ours as f64 / ticks as f64;
        assert!(
            (ours / real - 1.0).abs() < 0.15,
            "{what} in a tick: {ours:.3}, recorded {real:.3}"
        );
    }
    // Only groups that no edge cuts.
    groups.retain(|group| {
        let mut away = group.iter().map(|(_, at)| sideways(*at, from));
        away.all(|away| away > 40.0 && away < 100.0)
    });
    let sizes = numbers(&real["group_sizes"]);
    let fours = groups.iter().filter(|group| group.len() == 4).count() as f64;
    let (ours, real_fours) = (fours / groups.len() as f64, shares(&sizes)[3]);
    assert!(
        (ours - real_fours).abs() < 0.05,
        "groups of four: {ours:.3}, recorded {real_fours:.3}"
    );
    let mut steps = [0.0; 6];
    for pair in groups
        .iter()
        .filter(|group| group.len() == 4)
        .flat_map(|group| group.windows(2))
    {
        if pair[0].0 == pair[1].0 {
            for axis in [0, 2] {
                let step = (pair[0].1[axis] - pair[1].1[axis]).abs().round() as usize;
                if step < 6 {
                    steps[step] += 1.0;
                }
            }
        }
    }
    let real_steps = shares(&numbers(&real["steps"]));
    for (step, (ours, real)) in shares(&steps).into_iter().zip(real_steps).enumerate() {
        assert!(
            (ours - real).abs() < 0.05,
            "{step} blocks from one to the next: {ours:.3}, recorded {real:.3}"
        );
    }
}

#[test]
fn monsters_appear_straight_below_a_player_who_is_high_enough() {
    let mut field = Field::new();
    let recorded = recorded();
    let heights = &recorded["by_height_sideways_under_and_over_24"];
    for up in [20, 60] {
        let from = [HOME[0], f64::from(FEET + up), HOME[2]];
        let places: Vec<_> = rounds(&mut field, from, 100)
            .into_iter()
            .flatten()
            .collect();
        assert!(places.iter().all(|(_, at)| straight(*at, from) > 24.0));
        let under = places.iter().filter(|(_, at)| sideways(*at, from) < 24.0);
        let ours = under.count() as f64 / places.len() as f64;
        let real = shares(&numbers(&heights[(-up).to_string()]))[0];
        assert!(
            (ours - real).abs() < 0.03 && ours > 0.005,
            "{up} blocks above the floor: {ours:.3} straight below, recorded {real:.3}"
        );
        assert!(places.len() > 1000, "only {} monsters", places.len());
    }
    let from = [HOME[0], f64::from(FEET + 132), HOME[2]];
    assert_eq!(rounds(&mut field, from, 20).concat(), []);
}

#[test]
fn the_world_spawn_stays_free() {
    let mut field = Field::new();
    let [x, y, z] = field.world.spawn_point();
    let middle = [x, y + 0.5, z];
    let from = [88.5, f64::from(FEET), 8.5];
    let places = rounds(&mut field, from, 100).into_iter().flatten();
    let away: Vec<f64> = places.map(|(_, at)| straight(at, middle)).collect();
    let near = away.iter().filter(|away| **away < 32.0).count();
    let inside = away.iter().filter(|away| **away <= 24.0).count();
    assert_eq!(inside, 0, "monsters within 24 blocks of the world spawn");
    assert!(near > 0, "and some of {} just outside", away.len());
}

/// Twenty mobs in a cell without light, as far away as the recorded ones, five times.
#[test]
fn mobs_leave_by_their_straight_distance_as_recorded() {
    let recorded = recorded();
    let when = numbers(&recorded["left_after"]);
    let groups: Vec<&Value> = recorded["left"].as_array().unwrap().iter().collect();
    // A spider is wider than a cell.
    let groups = groups
        .into_iter()
        .filter(|group| group["mob"] != "spider" && group["light"] == 0);
    let groups: Vec<_> = groups
        .enumerate()
        .map(|(i, group)| {
            let (east, up) = (
                group["east"].as_i64().unwrap(),
                group["up"].as_i64().unwrap(),
            );
            // The cells for 127 and 129 blocks would touch.
            let east = if i % 2 == 0 { east } else { -east } as i32;
            let kind = MobKind::from_name(&format!("minecraft:{}", group["mob"].as_str().unwrap()))
                .unwrap();
            (
                kind,
                [east, up as i32, 0],
                numbers(&group["left"]),
                group["of"].as_f64().unwrap(),
            )
        })
        .collect();
    let mut field = Field::new();
    for (_, [x, y, z], ..) in &groups {
        field.fill([x - 1, y - 1, z - 1], [x + 1, y + 3, z + 1], "stone");
        field.fill([*x, *y, *z], [*x, y + 2, *z], "air");
    }
    let players = [player([0.5, 0.0, 0.5], 10)];
    let checks = when.iter().take_while(|at| **at <= 1600.0).count();
    let mut left = vec![[0.0; 8]; groups.len()];
    for seed in 0..5 {
        let mut mobs = mobs(seed + 20);
        mobs.set_spawning(false);
        let mut ids = Vec::new();
        for (kind, [x, y, z], ..) in &groups {
            let at = [f64::from(*x) + 0.5, f64::from(*y), f64::from(*z) + 0.5];
            ids.push([(); 20].map(|()| mobs.spawn(*kind, at, 0.0).0));
        }
        let mut now = 0.0;
        for (check, at) in when[..checks].iter().enumerate() {
            while now < *at {
                field.tick(&mut mobs, &players, MIDNIGHT, &mut MobOutput::default());
                now += 1.0;
            }
            for (left, ids) in left.iter_mut().zip(&ids) {
                left[check] += ids.iter().filter(|id| mobs.get(**id).is_some()).count() as f64;
            }
        }
    }
    let mut wrong = Vec::new();
    for ((kind, at, real, of), left) in groups.iter().zip(&left) {
        for check in 0..checks {
            let (ours, real) = (left[check] / 100.0, real[check] / of);
            if (ours - real).abs() > 0.25 {
                let when = when[check];
                wrong.push(format!(
                    "{kind:?} at {at:?} after {when} ticks: {ours}, recorded {real:.2}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn animals_fill_their_limit_in_one_tick_of_400() {
    let mut field = Field::new();
    let grass = field.state("grass_block");
    field.every_column(|world, x, z| {
        world.set_block(x, FEET - 1, z, grass);
    });
    let recorded = recorded();
    let real = &recorded["animals"];
    let least = real["least"].as_u64().unwrap() as usize;
    let most = real["most"].as_u64().unwrap() as usize;
    let players = [player(HOME, 10)];
    for seed in 0..12 {
        let mut mobs = mobs(seed + 40);
        let mut came = Vec::new();
        for _ in 0..real["every"].as_u64().unwrap() {
            let before = mobs.len();
            field.tick(&mut mobs, &players, 6000, &mut MobOutput::default());
            if mobs.len() != before {
                came.push(mobs.len() - before);
            }
        }
        assert!(
            matches!(came[..], [all] if (least..=most + 2).contains(&all)),
            "{came:?} animals in 400 ticks, recorded {least} to {most} at once"
        );
    }
}

/// Every block and the states that could matter, in the floor, at the feet and at the head. Lit ones are
/// too bright, whatever their shape.
fn blocks_as_recorded(layer: i32) {
    let mut field = Field::new();
    let mut mobs = mobs(1);
    let mut wrong = Vec::new();
    for line in BLOCKS.lines() {
        let (state, answers) = line.split_once('|').unwrap();
        let real = answers.as_bytes()[(layer + 1) as usize] == b'y';
        room(&mut field, layer, state);
        if comes(&mut field, &mut mobs, [1, FEET, 1]) != real {
            let real = if real { "" } else { "not " };
            wrong.push(format!("{real}{state}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} states are wrong; the real server says: {}",
        wrong.len(),
        wrong.join(" ")
    );
}

#[test]
fn monsters_stand_on_the_blocks_they_stand_on_in_the_real_game() {
    blocks_as_recorded(-1);
}

#[test]
fn monsters_appear_in_the_blocks_they_appear_in_in_the_real_game() {
    blocks_as_recorded(0);
}

#[test]
fn monsters_appear_with_the_head_in_the_blocks_of_the_real_game() {
    blocks_as_recorded(1);
}

/// The real server wants block light 0: nothing appeared at level 1, and the nearest monster to a torch was
/// 14 steps away. How bright each lamp is comes from the real client (`light.txt`).
#[test]
fn block_light_of_every_lamp_keeps_monsters_away_and_walls_stop_it() {
    let mut field = Field::new();
    field.roof(-57);
    let mut mobs = mobs(1);
    let mut wrong = Vec::new();
    for (lamp, light) in [
        ("torch", 14),
        ("end_rod[facing=up]", 14),
        ("copper_torch", 14),
        ("redstone_torch[lit=true]", 7),
        ("redstone_torch[lit=false]", 0),
        ("candle[candles=4,lit=true,waterlogged=false]", 12),
        ("candle[candles=4,lit=false,waterlogged=false]", 0),
        ("furnace[facing=north,lit=true]", 13),
        ("furnace[facing=north,lit=false]", 0),
        ("redstone_lamp[lit=true]", 15),
        ("redstone_lamp[lit=false]", 0),
        ("magma_block", 3),
        ("crying_obsidian", 10),
        (
            "soul_campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]",
            10,
        ),
        (
            "campfire[facing=north,lit=false,signal_fire=false,waterlogged=false]",
            0,
        ),
        ("sea_pickle[pickles=4,waterlogged=true]", 15),
        ("light[level=1,waterlogged=false]", 1),
    ] {
        let state = field.state(lamp);
        let emitted = i32::from(LightTable::get().profile(state).emission);
        assert_eq!(emitted, light, "{lamp}");
        field.fill([0, FEET, 0], [0, FEET, 0], lamp);
        for away in [light - 1, light] {
            if away > 0 && comes(&mut field, &mut mobs, [away, FEET, 0]) != (away >= light) {
                wrong.push(format!("{away} blocks from {lamp}"));
            }
        }
        field.fill([0, FEET, 0], [0, FEET, 0], "air");
    }
    field.fill([0, FEET, 0], [0, FEET, 0], "glowstone");
    field.fill([2, FEET, -20], [2, -58, 20], "stone");
    if !comes(&mut field, &mut mobs, [4, FEET, 0]) {
        wrong.push("behind a wall, 4 blocks from a lamp and 40 steps around it".into());
    }
    field.fill([2, FEET, 0], [2, -58, 0], "air");
    if comes(&mut field, &mut mobs, [4, FEET, 0]) {
        wrong.push("behind a wall with a gap".into());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
