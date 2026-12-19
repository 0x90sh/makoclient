use mako_physics::{Aabb, blocks_movement, floor_double};
use mako_render::daylight::{brightness, celestial_angle};
use mako_world::{ColumnPos, World};

use super::species::Species;
use super::walk::{Shape, bounds, box_is_clear};
use crate::survival::Rng;

pub const HOSTILE_CAP: usize = 70;
pub const PASSIVE_CAP: usize = 10;
pub const WATER_CAP: usize = 5;
pub const CAP_CHUNKS: usize = 256;
pub const SPAWN_AREA_RADIUS: i32 = 8;
pub const MIN_PLAYER_DISTANCE: f64 = 24.0;
pub const FAR_DESPAWN: f64 = 128.0;
pub const NEAR_DESPAWN: f64 = 32.0;
pub const NEAR_DESPAWN_ODDS: u32 = 800;
pub const NEAR_DESPAWN_AGE: u32 = 600;
pub const PASSIVE_LIGHT: u8 = 9;
pub const PASSIVE_CYCLE: u64 = 400;
const MAX_PER_CHUNK: usize = 4;
const PACK_ATTEMPTS: u32 = 3;
const STEP_TRIES: u32 = 4;
const WALK: u32 = 6;
const WORLDGEN_WALK: u32 = 5;
const WORLDGEN_TRIES: u32 = 4;
const WORLDGEN_CHANCE: f64 = 0.1;
const WORLDGEN_MAX_PACKS: usize = 8;
const GRASS: u16 = 2;
const BEDROCK: u16 = 7;
const LEAVES: [u16; 2] = [18, 161];
const SEA_LEVEL: i32 = 63;
const SQUID_FLOOR: i32 = 45;
const OCELOT_ODDS: u32 = 3;
const SKY_ODDS: u32 = 32;
const BLOCK_ODDS: u32 = 8;

const MIN_DISTANCE_SQUARED: f64 = MIN_PLAYER_DISTANCE * MIN_PLAYER_DISTANCE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Monster,
    Creature,
    Water,
}

impl Category {
    pub fn base_cap(self) -> usize {
        match self {
            Self::Monster => HOSTILE_CAP,
            Self::Creature => PASSIVE_CAP,
            Self::Water => WATER_CAP,
        }
    }
}

pub fn category(species: Species) -> Category {
    if species.is_hostile() {
        Category::Monster
    } else if species.is_aquatic() {
        Category::Water
    } else {
        Category::Creature
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub species: Species,
    pub weight: u32,
    pub min: u32,
    pub max: u32,
}

const fn entry(species: Species, weight: u32, min: u32, max: u32) -> Entry {
    Entry {
        species,
        weight,
        min,
        max,
    }
}

const SHEEP: Entry = entry(Species::Sheep, 12, 4, 4);
const PIG: Entry = entry(Species::Pig, 10, 4, 4);
const CHICKEN: Entry = entry(Species::Chicken, 10, 4, 4);
const COW: Entry = entry(Species::Cow, 8, 4, 4);

static FARM: [Entry; 4] = [SHEEP, PIG, CHICKEN, COW];
static PLAINS: [Entry; 6] = [
    SHEEP,
    PIG,
    CHICKEN,
    COW,
    entry(Species::Horse, 5, 2, 6),
    entry(Species::Rabbit, 4, 2, 3),
];
static FOREST: [Entry; 5] = [SHEEP, PIG, CHICKEN, COW, entry(Species::Wolf, 5, 4, 4)];
static TAIGA: [Entry; 6] = [
    SHEEP,
    PIG,
    CHICKEN,
    COW,
    entry(Species::Wolf, 8, 4, 4),
    entry(Species::Rabbit, 4, 2, 3),
];
static DESERT: [Entry; 1] = [entry(Species::Rabbit, 4, 2, 3)];
static ICE: [Entry; 5] = [SHEEP, PIG, CHICKEN, COW, entry(Species::Rabbit, 10, 2, 3)];
static JUNGLE: [Entry; 6] = [
    SHEEP,
    PIG,
    CHICKEN,
    COW,
    CHICKEN,
    entry(Species::Ocelot, 2, 1, 1),
];
static SAVANNA: [Entry; 5] = [SHEEP, PIG, CHICKEN, COW, entry(Species::Horse, 1, 2, 6)];
static MUSHROOM: [Entry; 1] = [entry(Species::Mooshroom, 8, 4, 8)];
static MONSTERS: [Entry; 4] = [
    entry(Species::Spider, 100, 4, 4),
    entry(Species::Zombie, 100, 4, 4),
    entry(Species::Skeleton, 100, 4, 4),
    entry(Species::Creeper, 100, 4, 4),
];
static SQUIDS: [Entry; 1] = [entry(Species::Squid, 10, 4, 4)];
static NOTHING: [Entry; 0] = [];

pub fn creature_entries(biome: u8) -> &'static [Entry] {
    match biome {
        1 | 129 => &PLAINS,
        4 | 18 => &FOREST,
        5 | 19 | 30 | 31 | 32 | 33 => &TAIGA,
        2 | 17 => &DESERT,
        12 | 13 => &ICE,
        21..=23 => &JUNGLE,
        35 | 36 => &SAVANNA,
        14 | 15 => &MUSHROOM,
        _ => &FARM,
    }
}

pub fn monster_entries(biome: u8) -> &'static [Entry] {
    match biome {
        14 | 15 => &NOTHING,
        _ => &MONSTERS,
    }
}

pub fn entries(category: Category, biome: u8) -> &'static [Entry] {
    match category {
        Category::Monster => monster_entries(biome),
        Category::Creature => creature_entries(biome),
        Category::Water => &SQUIDS,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    pub species: Species,
    pub spots: Vec<[f64; 3]>,
}

pub fn cap(base: usize, chunks: usize) -> usize {
    base * chunks / CAP_CHUNKS
}

pub fn eligible_chunks(world: &World, at: [f64; 3], out: &mut Vec<(i32, i32)>) {
    out.clear();
    let (cx, cz) = (floor_double(at[0]) >> 4, floor_double(at[2]) >> 4);
    for z in cz - SPAWN_AREA_RADIUS..=cz + SPAWN_AREA_RADIUS {
        for x in cx - SPAWN_AREA_RADIUS..=cx + SPAWN_AREA_RADIUS {
            if world.column(ColumnPos { x, z }).is_some() {
                out.push((x, z));
            }
        }
    }
}

pub fn sky_darkness(time: u64) -> u8 {
    mako_physics::skylight_subtracted(time)
}

pub fn is_day(time: u64) -> bool {
    brightness(celestial_angle(time as f64)) > 0.5
}

pub fn light_at(world: &World, x: i32, y: i32, z: i32, darkness: u8) -> u8 {
    world
        .block_light_at(x, y, z)
        .max(world.sky_light_at(x, y, z).saturating_sub(darkness))
}

pub fn monster_light_ok(world: &World, rng: &mut Rng, cell: [i32; 3], darkness: u8) -> bool {
    let [x, y, z] = cell;
    if u32::from(world.sky_light_at(x, y, z)) > rng.below(SKY_ODDS) {
        return false;
    }
    u32::from(light_at(world, x, y, z, darkness)) <= rng.below(BLOCK_ODDS)
}

fn is_liquid(id: u16) -> bool {
    matches!(id, 8..=11)
}

fn is_water(id: u16) -> bool {
    matches!(id, 8 | 9)
}

fn floor_ok(world: &World, x: i32, y: i32, z: i32) -> bool {
    let id = world.block(x, y, z).id();
    blocks_movement(id) && !is_liquid(id) && id != BEDROCK && !LEAVES.contains(&id)
}

fn space_ok(world: &World, x: i32, y: i32, z: i32) -> bool {
    let id = world.block(x, y, z).id();
    !blocks_movement(id) && !is_liquid(id)
}

pub fn settle_y(world: &World, x: i32, z: i32, near: i32, up: i32, down: i32) -> Option<i32> {
    ((near - down).max(1)..=(near + up).min(250))
        .rev()
        .find(|&y| {
            floor_ok(world, x, y - 1, z) && space_ok(world, x, y, z) && space_ok(world, x, y + 1, z)
        })
}

pub fn ground_open(world: &World, x: i32, y: i32, z: i32) -> bool {
    floor_ok(world, x, y - 1, z) && space_ok(world, x, y, z) && space_ok(world, x, y + 1, z)
}

pub fn water_open(world: &World, x: i32, y: i32, z: i32) -> bool {
    is_water(world.block(x, y, z).id())
        && is_liquid(world.block(x, y - 1, z).id())
        && !blocks_movement(world.block(x, y + 1, z).id())
}

fn site_open(category: Category, world: &World, cell: [i32; 3]) -> bool {
    let [x, y, z] = cell;
    match category {
        Category::Water => water_open(world, x, y, z),
        _ => ground_open(world, x, y, z),
    }
}

fn room_for(world: &World, species: Species, spot: [f64; 3], scratch: &mut Vec<Aabb>) -> bool {
    let (width, height) = species.size();
    let shape = Shape {
        half: width / 2.0,
        height,
    };
    box_is_clear(world, &bounds(spot, shape), scratch)
}

pub fn can_spawn_here(
    world: &World,
    rng: &mut Rng,
    species: Species,
    cell: [i32; 3],
    darkness: u8,
    scratch: &mut Vec<Aabb>,
) -> bool {
    let [x, y, z] = cell;
    let spot = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
    let allowed = match category(species) {
        Category::Monster => monster_light_ok(world, rng, cell, darkness),
        Category::Water => y > SQUID_FLOOR && y < SEA_LEVEL,
        Category::Creature => {
            world.block(x, y - 1, z).id() == GRASS
                && light_at(world, x, y, z, darkness) >= PASSIVE_LIGHT
                && (species != Species::Ocelot || (y >= SEA_LEVEL && rng.below(OCELOT_ODDS) != 0))
        }
    };
    allowed && room_for(world, species, spot, scratch)
}

fn offset(rng: &mut Rng, spread: u32) -> i32 {
    rng.below(spread) as i32 - rng.below(spread) as i32
}

fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

pub fn pick(rng: &mut Rng, list: &'static [Entry]) -> Option<&'static Entry> {
    let total: u32 = list.iter().map(|entry| entry.weight).sum();
    if total == 0 {
        return None;
    }
    let mut roll = rng.below(total);
    for entry in list {
        if roll < entry.weight {
            return Some(entry);
        }
        roll -= entry.weight;
    }
    None
}

fn random_cell(world: &World, rng: &mut Rng, chunk: (i32, i32)) -> Option<[i32; 3]> {
    let column = world.column(ColumnPos {
        x: chunk.0,
        z: chunk.1,
    })?;
    let top = column
        .sections
        .iter()
        .rposition(|section| section.as_ref().is_some_and(|section| !section.is_empty()))
        .map_or(0, |index| index as u32 * 16);
    Some([
        chunk.0 * 16 + rng.below(16) as i32,
        rng.below(top + 17) as i32,
        chunk.1 * 16 + rng.below(16) as i32,
    ])
}

pub struct Round<'a> {
    pub category: Category,
    pub chunks: &'a [(i32, i32)],
    pub player: [f64; 3],
    pub spawn: [f64; 3],
    pub darkness: u8,
    pub room: usize,
}

pub fn cycle(
    world: &World,
    rng: &mut Rng,
    round: &Round,
    scratch: &mut Vec<Aabb>,
    out: &mut Vec<(Species, [f64; 3])>,
) {
    if round.chunks.is_empty() {
        return;
    }
    let first = rng.below(round.chunks.len() as u32) as usize;
    for step in 0..round.chunks.len() {
        if out.len() >= round.room {
            return;
        }
        let chunk = round.chunks[(first + step) % round.chunks.len()];
        let Some([origin_x, y, origin_z]) = random_cell(world, rng, chunk) else {
            continue;
        };
        if blocks_movement(world.block(origin_x, y, origin_z).id()) {
            continue;
        }
        let mut made = 0;
        'packs: for _ in 0..PACK_ATTEMPTS {
            let (mut x, mut z) = (origin_x, origin_z);
            let mut chosen: Option<&'static Entry> = None;
            for _ in 0..STEP_TRIES {
                x += offset(rng, WALK);
                z += offset(rng, WALK);
                if !site_open(round.category, world, [x, y, z]) {
                    continue;
                }
                let spot = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
                if distance_squared(spot, round.player) < MIN_DISTANCE_SQUARED
                    || distance_squared(spot, round.spawn) < MIN_DISTANCE_SQUARED
                {
                    continue;
                }
                let entry = match chosen {
                    Some(entry) => entry,
                    None => {
                        let list = entries(round.category, world.biome_at(x, z));
                        let Some(entry) = pick(rng, list) else {
                            break;
                        };
                        chosen = Some(entry);
                        entry
                    }
                };
                if !can_spawn_here(
                    world,
                    rng,
                    entry.species,
                    [x, y, z],
                    round.darkness,
                    scratch,
                ) {
                    continue;
                }
                out.push((entry.species, spot));
                made += 1;
                if made >= MAX_PER_CHUNK || out.len() >= round.room {
                    break 'packs;
                }
            }
        }
    }
}

fn top_open(world: &World, x: i32, z: i32) -> Option<i32> {
    (1..255)
        .rev()
        .find(|&y| {
            let id = world.block(x, y, z).id();
            blocks_movement(id) || is_liquid(id)
        })
        .map(|y| y + 1)
}

pub fn chunk_packs(
    world: &World,
    rng: &mut Rng,
    chunk: (i32, i32),
    scratch: &mut Vec<Aabb>,
) -> Vec<Pack> {
    let mut packs = Vec::new();
    let (min_x, min_z) = (chunk.0 * 16, chunk.1 * 16);
    let list = creature_entries(world.biome_at(min_x + 8, min_z + 8));
    while packs.len() < WORLDGEN_MAX_PACKS && rng.unit() < WORLDGEN_CHANCE {
        let Some(entry) = pick(rng, list) else {
            break;
        };
        let count = rng.between(entry.min, entry.max);
        let mut x = min_x + rng.below(16) as i32;
        let mut z = min_z + rng.below(16) as i32;
        let mut spots = Vec::new();
        for _ in 0..count {
            for _ in 0..WORLDGEN_TRIES {
                let open = top_open(world, x, z).filter(|&y| ground_open(world, x, y, z));
                let placed = open.and_then(|y| {
                    let spot = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
                    room_for(world, entry.species, spot, scratch).then_some(spot)
                });
                x = (x + offset(rng, WORLDGEN_WALK)).clamp(min_x, min_x + 15);
                z = (z + offset(rng, WORLDGEN_WALK)).clamp(min_z, min_z + 15);
                if let Some(spot) = placed {
                    spots.push(spot);
                    break;
                }
            }
        }
        if !spots.is_empty() {
            packs.push(Pack {
                species: entry.species,
                spots,
            });
        }
    }
    packs
}

#[cfg(test)]
mod tests {
    use mako_world::BlockState;

    use super::super::testing::flat;
    use super::*;

    fn lit_cave() -> World {
        let mut world = flat(2);
        for x in -32..48 {
            for z in -32..48 {
                world.set_block(x, 70, z, BlockState::new(1, 0));
            }
        }
        world.compute_light();
        world
    }

    fn pool() -> World {
        let mut world = flat(3);
        for x in -48..64 {
            for z in -48..64 {
                world.set_block(x, 63, z, BlockState::AIR);
                world.set_block(x, 44, z, BlockState::new(1, 0));
                for y in 45..=62 {
                    world.set_block(x, y, z, BlockState::new(9, 0));
                }
            }
        }
        world
    }

    fn round(category: Category, chunks: &[(i32, i32)], darkness: u8) -> Round<'_> {
        Round {
            category,
            chunks,
            player: [8.5, 64.0, 8.5],
            spawn: [8.5, 64.0, 8.5],
            darkness,
            room: 1000,
        }
    }

    #[test]
    fn night_is_dark_and_noon_is_bright() {
        assert_eq!(sky_darkness(6000), 0);
        assert_eq!(sky_darkness(18000), 11);
        assert!(is_day(6000));
        assert!(!is_day(18000));
    }

    #[test]
    fn caps_scale_with_the_loaded_area() {
        assert_eq!(cap(HOSTILE_CAP, 256), 70);
        assert_eq!(cap(PASSIVE_CAP, 256), 10);
        assert_eq!(cap(WATER_CAP, 256), 5);
        assert_eq!(cap(HOSTILE_CAP, 121), 33);
        assert_eq!(cap(PASSIVE_CAP, 121), 4);
        assert_eq!(cap(WATER_CAP, 121), 2);
        assert_eq!(cap(HOSTILE_CAP, 0), 0);
    }

    #[test]
    fn a_far_view_does_not_raise_the_caps() {
        let mut world = World::new();
        for x in -40..=40 {
            for z in -40..=40 {
                world.insert_column(mako_world::ColumnPos { x, z }, mako_world::Column::empty());
            }
        }
        let mut chunks = Vec::new();
        eligible_chunks(&world, [8.0, 64.0, 8.0], &mut chunks);
        assert_eq!(chunks.len(), 17 * 17);
        eligible_chunks(&world, [-40.0 * 16.0, 64.0, 8.0], &mut chunks);
        assert_eq!(chunks.len(), 9 * 17);
        assert!(
            chunks
                .iter()
                .all(|&(x, z)| (-40..=-32).contains(&x) && z.abs() <= 8)
        );
    }

    #[test]
    fn open_sky_blocks_monsters_by_day_and_mostly_by_night() {
        let world = flat(3);
        let mut rng = Rng::new(5);
        let cell = [5, 64, 5];
        let day = (0..2000)
            .filter(|_| monster_light_ok(&world, &mut rng, cell, 0))
            .count();
        assert_eq!(day, 0);
        let night = (0..2000)
            .filter(|_| monster_light_ok(&world, &mut rng, cell, 11))
            .count();
        assert!((300..800).contains(&night), "{night}");
    }

    #[test]
    fn a_dark_cave_always_allows_monsters() {
        let world = lit_cave();
        let mut rng = Rng::new(6);
        assert_eq!(world.sky_light_at(5, 64, 5), 0);
        assert_eq!(world.block_light_at(5, 64, 5), 0);
        assert!((0..500).all(|_| monster_light_ok(&world, &mut rng, [5, 64, 5], 0)));
    }

    #[test]
    fn a_torch_level_of_light_stops_monsters() {
        let mut world = lit_cave();
        world.set_block_lit(5, 64, 5, BlockState::new(50, 0), &mut Vec::new());
        let mut rng = Rng::new(7);
        assert!(world.block_light_at(6, 64, 5) >= 13);
        let spawned = (0..2000)
            .filter(|_| monster_light_ok(&world, &mut rng, [6, 64, 5], 0))
            .count();
        assert_eq!(spawned, 0);
    }

    #[test]
    fn animals_need_grass_and_daylight() {
        let mut world = flat(3);
        let mut rng = Rng::new(8);
        let mut scratch = Vec::new();
        let mut check = |world: &World, darkness| {
            can_spawn_here(
                world,
                &mut rng,
                Species::Pig,
                [5, 64, 5],
                darkness,
                &mut scratch,
            )
        };
        assert!(check(&world, 0));
        assert!(!check(&world, 11));
        world.set_block(5, 63, 5, BlockState::new(3, 0));
        assert!(!check(&world, 0));
    }

    #[test]
    fn grounds_need_a_solid_floor_free_space_and_no_liquid() {
        let mut world = flat(3);
        assert!(ground_open(&world, 5, 64, 5));
        assert!(!ground_open(&world, 5, 65, 5));
        world.set_block(5, 65, 5, BlockState::new(1, 0));
        assert!(!ground_open(&world, 5, 64, 5));
        world.set_block(5, 65, 5, BlockState::AIR);
        world.set_block(5, 63, 5, BlockState::new(9, 0));
        assert!(!ground_open(&world, 5, 64, 5));
        world.set_block(5, 63, 5, BlockState::new(7, 0));
        assert!(!ground_open(&world, 5, 64, 5));
        world.set_block(5, 63, 5, BlockState::new(18, 0));
        assert!(!ground_open(&world, 5, 64, 5));
    }

    #[test]
    fn spawn_cycles_keep_their_distance_from_the_player_and_the_world_spawn() {
        let world = lit_cave();
        let mut chunks = Vec::new();
        eligible_chunks(&world, [8.5, 64.0, 8.5], &mut chunks);
        let mut rng = Rng::new(9);
        let mut scratch = Vec::new();
        let mut found = 0;
        let player = [8.5, 64.0, 8.5];
        let spawn = [-20.5, 64.0, -20.5];
        for _ in 0..200 {
            let mut out = Vec::new();
            let mut round = round(Category::Monster, &chunks, 0);
            round.spawn = spawn;
            cycle(&world, &mut rng, &round, &mut scratch, &mut out);
            for (species, spot) in out {
                found += 1;
                assert!(species.is_hostile());
                assert!(distance_squared(spot, player) >= MIN_DISTANCE_SQUARED);
                assert!(distance_squared(spot, spawn) >= MIN_DISTANCE_SQUARED);
            }
        }
        assert!(found > 0);
    }

    #[test]
    fn nothing_hostile_spawns_under_an_open_sky_by_day() {
        let world = flat(3);
        let mut chunks = Vec::new();
        eligible_chunks(&world, [8.5, 64.0, 8.5], &mut chunks);
        let mut rng = Rng::new(10);
        let mut scratch = Vec::new();
        for _ in 0..300 {
            let mut out = Vec::new();
            let round = round(Category::Monster, &chunks, 0);
            cycle(&world, &mut rng, &round, &mut scratch, &mut out);
            assert!(out.is_empty());
        }
    }

    #[test]
    fn a_cycle_stops_at_its_room_and_a_chunk_gets_a_few_mobs_at_most() {
        let world = lit_cave();
        let mut chunks = Vec::new();
        eligible_chunks(&world, [8.5, 64.0, 8.5], &mut chunks);
        let mut rng = Rng::new(11);
        let mut scratch = Vec::new();
        let mut biggest = 0;
        for _ in 0..400 {
            let mut out = Vec::new();
            let mut round = round(Category::Monster, &chunks, 0);
            round.room = 3;
            cycle(&world, &mut rng, &round, &mut scratch, &mut out);
            assert!(out.len() <= 3);
            biggest = biggest.max(out.len());
        }
        assert_eq!(biggest, 3);
    }

    #[test]
    fn squid_spawn_only_in_deep_enough_water_below_sea_level() {
        let world = pool();
        let mut chunks = Vec::new();
        eligible_chunks(&world, [8.5, 64.0, 8.5], &mut chunks);
        let mut rng = Rng::new(12);
        let mut scratch = Vec::new();
        let mut found = 0;
        for _ in 0..100 {
            let mut out = Vec::new();
            let round = round(Category::Water, &chunks, 0);
            cycle(&world, &mut rng, &round, &mut scratch, &mut out);
            for (species, spot) in out {
                found += 1;
                assert_eq!(species, Species::Squid);
                assert!((46.0..63.0).contains(&spot[1]), "{spot:?}");
            }
        }
        assert!(found > 0);
        let dry = flat(3);
        let mut out = Vec::new();
        let round = round(Category::Water, &chunks, 0);
        for _ in 0..100 {
            cycle(&dry, &mut rng, &round, &mut scratch, &mut out);
        }
        assert!(out.is_empty());
    }

    #[test]
    fn biomes_pick_their_vanilla_animals() {
        let species = |biome: u8| -> Vec<Species> {
            creature_entries(biome)
                .iter()
                .map(|entry| entry.species)
                .collect()
        };
        assert_eq!(species(0).len(), 4);
        assert!(species(1).contains(&Species::Horse));
        assert!(species(1).contains(&Species::Rabbit));
        assert!(species(4).contains(&Species::Wolf));
        assert!(species(5).contains(&Species::Wolf));
        assert!(species(35).contains(&Species::Horse));
        assert!(species(21).contains(&Species::Ocelot));
        assert!(species(2).iter().all(|&s| s == Species::Rabbit));
        assert_eq!(species(14), vec![Species::Mooshroom]);
        assert!(!species(0).contains(&Species::Wolf));
        assert!(monster_entries(14).is_empty());
        assert_eq!(monster_entries(1).len(), 4);
        assert_eq!(entries(Category::Water, 0)[0].species, Species::Squid);
    }

    #[test]
    fn the_weighted_pick_follows_the_weights() {
        let mut rng = Rng::new(13);
        let mut sheep = 0;
        let mut cows = 0;
        for _ in 0..8000 {
            match pick(&mut rng, creature_entries(0)).map(|entry| entry.species) {
                Some(Species::Sheep) => sheep += 1,
                Some(Species::Cow) => cows += 1,
                _ => {}
            }
        }
        assert!((2200..2800).contains(&sheep), "{sheep}");
        assert!((1500..2100).contains(&cows), "{cows}");
        assert!(pick(&mut rng, monster_entries(14)).is_none());
    }

    #[test]
    fn world_generation_places_rare_animal_groups_on_open_ground_by_biome() {
        let world = flat(1);
        let mut rng = Rng::new(14);
        let mut scratch = Vec::new();
        let mut groups = 0;
        for _ in 0..600 {
            for pack in chunk_packs(&world, &mut rng, (0, 0), &mut scratch) {
                groups += 1;
                assert!(!pack.species.is_hostile());
                assert!(!pack.spots.is_empty());
                for spot in &pack.spots {
                    assert_eq!(spot[1], 64.0);
                    assert!((0.0..16.0).contains(&spot[0]));
                    assert!((0.0..16.0).contains(&spot[2]));
                }
            }
        }
        assert!((30..120).contains(&groups), "{groups}");
    }

    #[test]
    fn world_generation_ignores_the_time_of_day() {
        let world = flat(1);
        let mut rng = Rng::new(15);
        let mut scratch = Vec::new();
        let found = (0..300)
            .map(|_| chunk_packs(&world, &mut rng, (0, 0), &mut scratch).len())
            .sum::<usize>();
        assert!(found > 0);
    }

    fn biome_flat(radius: i32, biome: u8) -> World {
        let mut world = flat(radius);
        for cz in -radius..=radius {
            for cx in -radius..=radius {
                let pos = ColumnPos { x: cx, z: cz };
                if let Some(mut column) = world.take_column(pos) {
                    column.biomes = Some(Box::new([biome; 256]));
                    world.insert_column(pos, column);
                }
            }
        }
        world
    }

    fn generated(biome: u8) -> Vec<Species> {
        let world = biome_flat(1, biome);
        let mut rng = Rng::new(17);
        let mut scratch = Vec::new();
        let mut seen = Vec::new();
        for _ in 0..3000 {
            for pack in chunk_packs(&world, &mut rng, (0, 0), &mut scratch) {
                if !seen.contains(&pack.species) {
                    seen.push(pack.species);
                }
            }
        }
        seen
    }

    #[test]
    fn world_generation_follows_the_biome_lists() {
        let forest = generated(4);
        assert!(forest.contains(&Species::Wolf));
        assert!(!forest.contains(&Species::Horse));
        let plains = generated(1);
        assert!(plains.contains(&Species::Horse) && plains.contains(&Species::Rabbit));
        assert!(!plains.contains(&Species::Wolf));
        let jungle = generated(21);
        assert!(jungle.contains(&Species::Ocelot));
        let desert = generated(2);
        assert_eq!(desert, vec![Species::Rabbit]);
        let mushroom = generated(14);
        assert_eq!(mushroom, vec![Species::Mooshroom]);
        let ocean_plains = generated(0);
        assert!(
            ocean_plains
                .iter()
                .all(|s| !matches!(s, Species::Wolf | Species::Horse))
        );
    }

    #[test]
    fn biome_groups_use_their_vanilla_sizes() {
        let world = biome_flat(1, 14);
        let mut rng = Rng::new(18);
        let mut scratch = Vec::new();
        let mut sizes = Vec::new();
        for _ in 0..1500 {
            for pack in chunk_packs(&world, &mut rng, (0, 0), &mut scratch) {
                sizes.push(pack.spots.len());
            }
        }
        assert!(sizes.iter().all(|&n| (1..=8).contains(&n)));
        assert!(sizes.iter().any(|&n| n > 4));
    }

    #[test]
    fn mushroom_islands_have_no_monsters() {
        let world = biome_flat(3, 14);
        let mut chunks = Vec::new();
        eligible_chunks(&world, [8.5, 64.0, 8.5], &mut chunks);
        let mut rng = Rng::new(19);
        let mut scratch = Vec::new();
        for _ in 0..200 {
            let mut out = Vec::new();
            let round = round(Category::Monster, &chunks, 11);
            cycle(&world, &mut rng, &round, &mut scratch, &mut out);
            assert!(out.is_empty());
        }
    }

    #[test]
    fn world_generation_skips_water_and_hills_it_cannot_stand_on() {
        let world = pool();
        let mut rng = Rng::new(16);
        let mut scratch = Vec::new();
        for _ in 0..300 {
            assert!(chunk_packs(&world, &mut rng, (0, 0), &mut scratch).is_empty());
        }
    }
}
