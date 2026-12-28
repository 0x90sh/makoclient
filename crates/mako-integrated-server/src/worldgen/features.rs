use super::blocks::{
    AIR, BROWN_MUSHROOM, Blocks, CACTUS, DANDELION, DEADBUSH, DIRT, DOUBLE_PLANT, GRASS, ICE, LAVA,
    LEAVES, LILY_PAD, MYCELIUM, POPPY, PUMPKIN, RED_MUSHROOM, REEDS, SAND, SNOW_LAYER, STONE,
    TALLGRASS, VINE, WATER, id_of, is_liquid, is_plant, state,
};
use super::climate::{
    BEACH, BIRCH_FOREST, BIRCH_FOREST_HILLS, COLD_BEACH, COLD_TAIGA, COLD_TAIGA_HILLS, DESERT,
    DESERT_HILLS, EXTREME_HILLS, EXTREME_HILLS_PLUS, FOREST, FOREST_HILLS, Gen, ICE_MOUNTAINS,
    ICE_PLAINS, JUNGLE, JUNGLE_EDGE, JUNGLE_HILLS, MUSHROOM_ISLAND, PLAINS, ROOFED_FOREST, SAVANNA,
    SAVANNA_PLATEAU, SEA, SWAMP, TAIGA, TAIGA_HILLS, cold_at, is_water_biome,
};
use super::noise::Rng;
use super::shape::Region;
use super::surface;
use super::trees::{self, TreePart, TreeShape};

const TREE_TRIES: u32 = 64;
const TREE_DENSITY: f32 = 2.3;
const LAKE_HALF: i32 = 7;
const WIDEST_REACH: i32 = 10;
const WIDEST_ROOM: i32 = 4;

pub struct Ctx<'a> {
    pub g: &'a Gen,
    pub region: &'a Region,
    pub biomes: &'a [u8; 256],
    pub tops: &'a [i16; 256],
}

fn gap(cx: i32, cz: i32, x: i32, z: i32) -> i32 {
    let dx = (cx * 16 - x).max(x - (cx * 16 + 15)).max(0);
    let dz = (cz * 16 - z).max(z - (cz * 16 + 15)).max(0);
    dx.max(dz)
}

struct Blob {
    centre: [f32; 3],
    radius: [f32; 3],
}

struct Lake {
    ax: i32,
    az: i32,
    lava: bool,
    floor: i32,
    blobs: Vec<Blob>,
}

impl Lake {
    fn roll(salt: u32, sx: i32, sz: i32, lava: bool) -> Option<Self> {
        let mut rng = Rng::at(salt, sx, sz, if lava { 71 } else { 70 });
        if !rng.one_in(if lava { 8 } else { 4 }) {
            return None;
        }
        let ax = sx * 16 + rng.below(16) as i32;
        let az = sz * 16 + rng.below(16) as i32;
        let floor = rng.range(8, 50);
        let count = 4 + rng.below(4);
        let width = (LAKE_HALF * 2) as f32;
        let blobs = (0..count)
            .map(|_| {
                let radius = [
                    1.5 + rng.unit() * 2.0,
                    1.0 + rng.unit() * 2.0,
                    1.5 + rng.unit() * 2.0,
                ];
                let spot = |r: f32, span: f32, rng: &mut Rng| r + rng.unit() * (span - 2.0 * r);
                Blob {
                    centre: [
                        spot(radius[0], width, &mut rng) - LAKE_HALF as f32,
                        spot(radius[1], 8.0, &mut rng),
                        spot(radius[2], width, &mut rng) - LAKE_HALF as f32,
                    ],
                    radius,
                }
            })
            .collect();
        Some(Self {
            ax,
            az,
            lava,
            floor,
            blobs,
        })
    }

    fn inside(&self, x: i32, layer: i32, z: i32) -> bool {
        let p = [
            (x - self.ax) as f32 + 0.5,
            layer as f32 + 0.5,
            (z - self.az) as f32 + 0.5,
        ];
        self.blobs.iter().any(|b| {
            (0..3)
                .map(|k| ((p[k] - b.centre[k]) / b.radius[k]).powi(2))
                .sum::<f32>()
                < 1.0
        })
    }

    fn covers_ground(&self, x: i32, z: i32) -> bool {
        let (dx, dz) = ((x - self.ax) as f32 + 0.5, (z - self.az) as f32 + 0.5);
        self.blobs.iter().any(|b| {
            ((dx - b.centre[0]) / b.radius[0]).powi(2) + ((dz - b.centre[2]) / b.radius[2]).powi(2)
                < 1.3
        })
    }
}

fn lakes(ctx: &Ctx, blocks: &mut Blocks) {
    let (cx, cz) = (blocks.cx, blocks.cz);
    for sz in cz - 1..=cz + 1 {
        for sx in cx - 1..=cx + 1 {
            for lava in [false, true] {
                let Some(lake) = Lake::roll(ctx.g.salt, sx, sz, lava) else {
                    continue;
                };
                if gap(cx, cz, lake.ax, lake.az) > LAKE_HALF {
                    continue;
                }
                let Some(top) = ctx.region.top_at(lake.ax, lake.az) else {
                    continue;
                };
                let origin = if lava {
                    if lake.floor + 14 > top {
                        continue;
                    }
                    lake.floor
                } else {
                    let flat = [(6, 0), (-6, 0), (0, 6), (0, -6)].iter().all(|&(dx, dz)| {
                        ctx.region
                            .top_at(lake.ax + dx, lake.az + dz)
                            .is_some_and(|t| (t - top).abs() <= 2)
                    });
                    let biome = ctx.g.biome(lake.ax as f32, lake.az as f32);
                    if top < SEA + 2
                        || !flat
                        || matches!(biome, DESERT | DESERT_HILLS | BEACH | COLD_BEACH)
                        || is_water_biome(biome)
                    {
                        continue;
                    }
                    top - 4
                };
                fill_lake(blocks, &lake, origin);
            }
        }
    }
}

fn fill_lake(blocks: &mut Blocks, lake: &Lake, origin: i32) {
    let liquid = if lake.lava { LAVA } else { WATER };
    let wall = if lake.lava { STONE } else { DIRT };
    let (cx, cz) = (blocks.cx, blocks.cz);
    for z in (cz * 16).max(lake.az - LAKE_HALF)..=(cz * 16 + 15).min(lake.az + LAKE_HALF) {
        for x in (cx * 16).max(lake.ax - LAKE_HALF)..=(cx * 16 + 15).min(lake.ax + LAKE_HALF) {
            for layer in -1..8 {
                let y = origin + layer;
                if layer >= 0 && lake.inside(x, layer, z) {
                    blocks.set(x, y, z, if layer < 4 { state(liquid, 0) } else { AIR });
                    continue;
                }
                if blocks.get(x, y, z) != AIR || layer >= 4 {
                    continue;
                }
                let below = layer == -1 && lake.inside(x, 0, z);
                let beside = layer >= 0
                    && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .iter()
                        .any(|&(dx, dz)| lake.inside(x + dx, layer, z + dz));
                if below || beside {
                    blocks.set(x, y, z, state(wall, 0));
                }
            }
        }
    }
}

fn tree_for(biome: u8, roll: f32) -> Option<(f32, TreeShape)> {
    Some(match biome {
        PLAINS => (0.2, TreeShape::SmallOak),
        FOREST | FOREST_HILLS => (
            10.0,
            if roll < 0.2 {
                TreeShape::Birch
            } else if roll < 0.28 {
                TreeShape::FancyOak
            } else {
                TreeShape::SmallOak
            },
        ),
        BIRCH_FOREST | BIRCH_FOREST_HILLS => (10.0, TreeShape::Birch),
        ROOFED_FOREST => (
            9.0,
            if roll < 0.66 {
                TreeShape::DarkOak
            } else if roll < 0.83 {
                TreeShape::Birch
            } else {
                TreeShape::SmallOak
            },
        ),
        TAIGA | TAIGA_HILLS | COLD_TAIGA | COLD_TAIGA_HILLS => (
            10.0,
            if roll < 0.35 {
                TreeShape::Pine
            } else {
                TreeShape::Spruce
            },
        ),
        EXTREME_HILLS => (0.8, TreeShape::Spruce),
        EXTREME_HILLS_PLUS => (
            3.5,
            if roll < 0.8 {
                TreeShape::Spruce
            } else {
                TreeShape::SmallOak
            },
        ),
        ICE_MOUNTAINS => (1.0, TreeShape::Spruce),
        ICE_PLAINS => (0.15, TreeShape::Spruce),
        SWAMP => (2.2, TreeShape::SwampOak),
        JUNGLE | JUNGLE_HILLS => (
            36.0,
            if roll < 0.1 {
                TreeShape::BigJungle
            } else {
                TreeShape::SmallJungle
            },
        ),
        JUNGLE_EDGE => (
            3.0,
            if roll < 0.25 {
                TreeShape::SmallJungle
            } else {
                TreeShape::SmallOak
            },
        ),
        SAVANNA | SAVANNA_PLATEAU => (
            1.2,
            if roll < 0.8 {
                TreeShape::Acacia
            } else {
                TreeShape::SmallOak
            },
        ),
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Forest {
    pub cover: f32,
    pub height: i32,
    pub state: u16,
}

pub fn forest(biome: u8) -> Option<Forest> {
    let (rate, shape) = tree_for(biome, 0.5)?;
    let (height, area) = match shape {
        TreeShape::SmallOak | TreeShape::Acacia => (6, 22.0),
        TreeShape::Birch | TreeShape::SwampOak => (7, 22.0),
        TreeShape::SmallJungle | TreeShape::DarkOak => (8, 26.0),
        TreeShape::Spruce => (9, 18.0),
        TreeShape::Pine => (10, 12.0),
        TreeShape::FancyOak => (11, 50.0),
        TreeShape::BigJungle => (25, 80.0),
    };
    let trees = (rate * TREE_DENSITY).min(0.95 * TREE_TRIES as f32);
    Some(Forest {
        cover: 1.0 - (-trees * area / 256.0).exp(),
        height,
        state: shape.state(TreePart::Leaves),
    })
}

fn replaceable(id: u16) -> bool {
    id == AIR || is_plant(id) || id == SNOW_LAYER || id == VINE
}

fn plant_tree(blocks: &mut Blocks, shape: TreeShape, seed: u64, at: [i32; 3]) {
    if shape.trunk_width() == 2 {
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if blocks.get(at[0] + dx, at[1], at[2] + dz) == state(GRASS, 0) {
                blocks.set(at[0] + dx, at[1], at[2] + dz, state(DIRT, 0));
            }
        }
    }
    trees::build(shape, seed, |off, part| {
        let (x, y, z) = (at[0] + off[0], at[1] + off[1], at[2] + off[2]);
        if !blocks.contains(x, z) {
            return;
        }
        let existing = id_of(blocks.get(x, y, z));
        let free = match part {
            TreePart::Log(_) => replaceable(existing) || existing == LEAVES || existing == 161,
            TreePart::Leaves => replaceable(existing),
            TreePart::Vine(_) | TreePart::Cocoa(_) => existing == AIR,
        };
        if free {
            blocks.set(x, y, z, shape.state(part));
        }
    });
}

struct Candidate {
    x: i32,
    z: i32,
    priority: u32,
    room: i32,
    shape: TreeShape,
    seed: u64,
    biome: u8,
}

fn lakes_around(salt: u32, cx: i32, cz: i32, span: i32) -> Vec<Lake> {
    let mut lakes = Vec::new();
    for sz in cz - span..=cz + span {
        for sx in cx - span..=cx + span {
            if let Some(lake) = Lake::roll(salt, sx, sz, false) {
                lakes.push(lake);
            }
        }
    }
    lakes
}

// Only trees within `near` blocks of the chunk can matter, so the biome noise of the others is
// never computed. Every random draw comes before that test, so the sequence does not change.
fn candidates_around(g: &Gen, cx: i32, cz: i32, span: i32, near: i32) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    for sz in cz - span..=cz + span {
        for sx in cx - span..=cx + span {
            let mut rng = Rng::at(g.salt, sx, sz, 50);
            for _ in 0..TREE_TRIES {
                let x = sx * 16 + rng.below(16) as i32;
                let z = sz * 16 + rng.below(16) as i32;
                let (accept, roll) = (rng.unit(), rng.unit());
                let seed = u64::from(rng.next_u32()) << 32 | u64::from(rng.next_u32());
                if gap(cx, cz, x, z) > near {
                    continue;
                }
                let biome = g.biome(x as f32, z as f32);
                let Some((rate, shape)) = tree_for(biome, roll) else {
                    continue;
                };
                if accept >= (rate * TREE_DENSITY / TREE_TRIES as f32).min(0.95) {
                    continue;
                }
                let room = if matches!(shape, TreeShape::SmallJungle | TreeShape::BigJungle) {
                    2
                } else {
                    4
                };
                let priority = super::noise::mix(
                    (x as u32).wrapping_mul(0x9E37_79B1)
                        ^ (z as u32).wrapping_mul(0x85EB_CA77)
                        ^ g.salt,
                );
                candidates.push(Candidate {
                    x,
                    z,
                    priority,
                    room,
                    shape,
                    seed,
                    biome,
                });
            }
        }
    }
    candidates
}

fn beaten(c: &Candidate, all: &[Candidate]) -> bool {
    all.iter().any(|o| {
        (o.x, o.z) != (c.x, c.z)
            && (o.x - c.x).abs() <= c.room
            && (o.z - c.z).abs() <= c.room
            && (o.priority, o.x, o.z) > (c.priority, c.x, c.z)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrownColumn {
    pub x: i32,
    pub z: i32,
    pub top: i32,
    pub state: u16,
    pub leaves_from: Option<i32>,
    pub log: Option<u16>,
}

pub fn crowns(g: &Gen, cx: i32, cz: i32, ground: impl Fn(i32, i32) -> i32) -> Vec<CrownColumn> {
    let lakes = lakes_around(g.salt, cx, cz, 1);
    let candidates = candidates_around(g, cx, cz, 1, WIDEST_ROOM);
    let mut out: Vec<CrownColumn> = Vec::new();
    for c in &candidates {
        if c.x.div_euclid(16) != cx
            || c.z.div_euclid(16) != cz
            || beaten(c, &candidates)
            || lakes.iter().any(|lake| lake.covers_ground(c.x, c.z))
        {
            continue;
        }
        let top = ground(c.x, c.z);
        if !(SEA - 1..=140).contains(&top) {
            continue;
        }
        if !matches!(surface::top_block(g, c.biome, top, c.x, c.z), GRASS | DIRT) {
            continue;
        }
        let first = out.len();
        trees::build(c.shape, c.seed, |off, part| {
            if !matches!(part, TreePart::Log(_) | TreePart::Leaves) {
                return;
            }
            let (x, y, z) = (c.x + off[0], top + off[1], c.z + off[2]);
            let state = c.shape.state(part);
            let is_log = matches!(part, TreePart::Log(_));
            let log = (is_log && off[1] <= 1).then_some(state);
            let leaves = (!is_log).then_some(y);
            let Some(column) = out[first..].iter_mut().find(|col| col.x == x && col.z == z) else {
                out.push(CrownColumn {
                    x,
                    z,
                    top: y,
                    state,
                    leaves_from: leaves,
                    log,
                });
                return;
            };
            if y > column.top {
                column.top = y;
                column.state = state;
            }
            column.log = column.log.or(log);
            column.leaves_from = match (column.leaves_from, leaves) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        });
    }
    out
}

fn place_trees(ctx: &Ctx, blocks: &mut Blocks) {
    let (cx, cz) = (blocks.cx, blocks.cz);
    let lakes = lakes_around(ctx.g.salt, cx, cz, 2);
    let candidates = candidates_around(ctx.g, cx, cz, 2, WIDEST_REACH + WIDEST_ROOM);
    for c in &candidates {
        if beaten(c, &candidates)
            || gap(cx, cz, c.x, c.z) > c.shape.reach()
            || lakes.iter().any(|lake| lake.covers_ground(c.x, c.z))
        {
            continue;
        }
        let Some(top) = ctx.region.top_at(c.x, c.z) else {
            continue;
        };
        if !(SEA - 1..=140).contains(&top) {
            continue;
        }
        let ground = surface::top_block(ctx.g, c.biome, top, c.x, c.z);
        if !matches!(ground, GRASS | DIRT) {
            continue;
        }
        plant_tree(blocks, c.shape, c.seed, [c.x, top, c.z]);
    }
}

struct Flora {
    grass: f32,
    fern: f32,
    flowers: f32,
    double: f32,
}

fn flora(biome: u8) -> Flora {
    let f = |grass, fern, flowers, double| Flora {
        grass,
        fern,
        flowers,
        double,
    };
    match biome {
        PLAINS => f(0.38, 0.0, 0.035, 0.02),
        FOREST | FOREST_HILLS => f(0.16, 0.08, 0.02, 0.012),
        BIRCH_FOREST | BIRCH_FOREST_HILLS => f(0.14, 0.05, 0.015, 0.008),
        ROOFED_FOREST => f(0.08, 0.1, 0.004, 0.006),
        TAIGA | TAIGA_HILLS => f(0.16, 0.45, 0.004, 0.01),
        COLD_TAIGA | COLD_TAIGA_HILLS => f(0.1, 0.5, 0.0, 0.0),
        SAVANNA | SAVANNA_PLATEAU => f(0.5, 0.0, 0.0, 0.07),
        SWAMP => f(0.22, 0.1, 0.012, 0.0),
        JUNGLE | JUNGLE_HILLS => f(0.4, 0.3, 0.004, 0.03),
        JUNGLE_EDGE => f(0.3, 0.15, 0.006, 0.015),
        EXTREME_HILLS | EXTREME_HILLS_PLUS => f(0.12, 0.02, 0.003, 0.0),
        ICE_PLAINS | ICE_MOUNTAINS => f(0.02, 0.0, 0.0, 0.0),
        _ => f(0.25, 0.0, 0.0, 0.0),
    }
}

fn flower(g: &Gen, biome: u8, x: i32, z: i32, rng: &mut Rng) -> (u16, u8) {
    let patch = g.detail.d2(x as f32 / 22.0 + 70.0, z as f32 / 22.0);
    match biome {
        SWAMP => (POPPY, 1),
        PLAINS if patch > 0.45 => (POPPY, 8),
        PLAINS if patch > 0.25 => (POPPY, 3),
        PLAINS if patch < -0.45 => (
            POPPY,
            4 + (g.detail.d2(x as f32 / 5.0, z as f32 / 5.0) * 4.0 + 4.0).clamp(0.0, 3.0) as u8,
        ),
        _ => {
            if rng.one_in(2) {
                (DANDELION, 0)
            } else {
                (POPPY, 0)
            }
        }
    }
}

fn clear_above(blocks: &Blocks, lx: usize, y: i32, lz: usize, cells: i32) -> bool {
    (1..=cells).all(|d| blocks.local(lx, y + d, lz) == AIR)
}

fn vegetation(ctx: &Ctx, blocks: &mut Blocks) {
    let (cx, cz) = (blocks.cx, blocks.cz);
    for lz in 0..16usize {
        for lx in 0..16usize {
            let x = cx * 16 + lx as i32;
            let z = cz * 16 + lz as i32;
            let biome = ctx.biomes[lz * 16 + lx];
            let top = i32::from(ctx.tops[lz * 16 + lx]);
            if top < 40 {
                continue;
            }
            let mut rng = Rng::at(ctx.g.salt, x, z, 60);
            let ground = id_of(blocks.local(lx, top, lz));
            let (a, b, c) = (rng.unit(), rng.unit(), rng.unit());
            let above_water = blocks.local(lx, SEA - 1, lz);
            if top < SEA - 1 {
                if biome == SWAMP
                    && id_of(above_water) == WATER
                    && blocks.local(lx, SEA, lz) == AIR
                    && a < 0.07
                {
                    blocks.set_local(lx, SEA, lz, state(LILY_PAD, 0));
                }
                continue;
            }
            if clear_above(blocks, lx, top, lz, 1) && top == SEA - 1 && !cold_at(biome, top) {
                let wet = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dz)| {
                    let (nx, nz) = (lx as i32 + dx, lz as i32 + dz);
                    (0..16).contains(&nx)
                        && (0..16).contains(&nz)
                        && id_of(blocks.local(nx as usize, top, nz as usize)) == WATER
                });
                if wet && matches!(ground, GRASS | DIRT | SAND) && a < 0.3 {
                    let height = 2 + (b * 3.0) as i32;
                    for dy in 1..=height {
                        blocks.set_local(lx, top + dy, lz, state(REEDS, 0));
                    }
                    continue;
                }
            }
            match (biome, ground) {
                (DESERT | DESERT_HILLS, SAND) => {
                    if a < 0.006 && clear_above(blocks, lx, top, lz, 1) {
                        blocks.set_local(lx, top + 1, lz, state(DEADBUSH, 0));
                    } else if a < 0.0105 && b < 0.9 && clear_above(blocks, lx, top, lz, 3) {
                        let free = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                            .iter()
                            .all(|&(dx, dz)| blocks.get(x + dx, top + 1, z + dz) == AIR);
                        if free {
                            for dy in 1..=(1 + (c * 3.0) as i32) {
                                blocks.set_local(lx, top + dy, lz, state(CACTUS, 0));
                            }
                        }
                    }
                    continue;
                }
                (MUSHROOM_ISLAND, MYCELIUM) => {
                    if a < 0.03 && clear_above(blocks, lx, top, lz, 1) {
                        let kind = if b < 0.5 {
                            BROWN_MUSHROOM
                        } else {
                            RED_MUSHROOM
                        };
                        blocks.set_local(lx, top + 1, lz, state(kind, 0));
                    }
                    continue;
                }
                (_, GRASS) => {}
                _ => continue,
            }
            if !clear_above(blocks, lx, top, lz, 1) {
                continue;
            }
            let table = flora(biome);
            let clump = ctx.g.detail.d2(x as f32 / 7.0, z as f32 / 7.0);
            let density = (0.55 + clump * 0.9).clamp(0.05, 1.5);
            if a < table.double * density && clear_above(blocks, lx, top, lz, 2) {
                let kind = match biome {
                    FOREST | FOREST_HILLS | BIRCH_FOREST | BIRCH_FOREST_HILLS | ROOFED_FOREST => {
                        if b < 0.34 {
                            1
                        } else if b < 0.67 {
                            4
                        } else {
                            5
                        }
                    }
                    TAIGA | TAIGA_HILLS | JUNGLE | JUNGLE_HILLS | JUNGLE_EDGE => 3,
                    _ => 2,
                };
                blocks.set_local(lx, top + 1, lz, state(DOUBLE_PLANT, kind));
                blocks.set_local(lx, top + 2, lz, state(DOUBLE_PLANT, 8));
            } else if b < table.flowers * (0.5 + clump.max(0.0) * 2.0) {
                let (id, meta) = flower(ctx.g, biome, x, z, &mut rng);
                blocks.set_local(lx, top + 1, lz, state(id, meta));
            } else if c < table.grass * density {
                let meta = if rng.unit() < table.fern { 2 } else { 1 };
                blocks.set_local(lx, top + 1, lz, state(TALLGRASS, meta));
            }
        }
    }
}

fn mushrooms_and_pumpkins(ctx: &Ctx, blocks: &mut Blocks) {
    let (cx, cz) = (blocks.cx, blocks.cz);
    let mut rng = Rng::at(ctx.g.salt, cx, cz, 61);
    if rng.one_in(32) {
        let (px, pz) = (rng.below(16) as i32, rng.below(16) as i32);
        for _ in 0..20 {
            let lx = px + rng.range(-4, 5);
            let lz = pz + rng.range(-4, 5);
            let facing = rng.below(4) as u8;
            if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
                continue;
            }
            let (lx, lz) = (lx as usize, lz as usize);
            let top = i32::from(ctx.tops[lz * 16 + lx]);
            if top >= SEA
                && id_of(blocks.local(lx, top, lz)) == GRASS
                && blocks.local(lx, top + 1, lz) == AIR
            {
                blocks.set_local(lx, top + 1, lz, state(PUMPKIN, facing));
            }
        }
    }
    for _ in 0..12 {
        let (lx, lz) = (rng.below(16) as usize, rng.below(16) as usize);
        let y = rng.range(6, 60);
        let brown = rng.one_in(2);
        let top = i32::from(ctx.tops[lz * 16 + lx]);
        let floor = id_of(blocks.local(lx, y - 1, lz));
        if y < top - 4 && blocks.local(lx, y, lz) == AIR && matches!(floor, STONE | DIRT | GRASS) {
            let kind = if brown { BROWN_MUSHROOM } else { RED_MUSHROOM };
            blocks.set_local(lx, y, lz, state(kind, 0));
        }
    }
    for lz in 0..16usize {
        for lx in 0..16usize {
            let biome = ctx.biomes[lz * 16 + lx];
            if !matches!(biome, ROOFED_FOREST | SWAMP) {
                continue;
            }
            let top = i32::from(ctx.tops[lz * 16 + lx]);
            let x = cx * 16 + lx as i32;
            let z = cz * 16 + lz as i32;
            let mut column = Rng::at(ctx.g.salt, x, z, 62);
            let (roll, pick) = (column.unit(), column.unit());
            if roll > 0.008 || id_of(blocks.local(lx, top, lz)) != GRASS {
                continue;
            }
            let shaded = (2..8).any(|d| id_of(blocks.local(lx, top + d, lz)) == LEAVES);
            if shaded && blocks.local(lx, top + 1, lz) == AIR {
                let kind = if pick < 0.5 {
                    BROWN_MUSHROOM
                } else {
                    RED_MUSHROOM
                };
                blocks.set_local(lx, top + 1, lz, state(kind, 0));
            }
        }
    }
}

fn freeze(ctx: &Ctx, blocks: &mut Blocks) {
    for lz in 0..16usize {
        for lx in 0..16usize {
            let biome = ctx.biomes[lz * 16 + lx];
            let mut y = 250;
            while y > 0 && blocks.local(lx, y, lz) == AIR {
                y -= 1;
            }
            let id = id_of(blocks.local(lx, y, lz));
            if id == WATER {
                if cold_at(biome, y) {
                    blocks.set_local(lx, y, lz, state(ICE, 0));
                }
                continue;
            }
            if is_liquid(id) || id == ICE || id == SNOW_LAYER || id == CACTUS || id == REEDS {
                continue;
            }
            let (cell, ground) = if is_plant(id) { (y, y - 1) } else { (y + 1, y) };
            if !cold_at(biome, cell) || ground < SEA - 1 {
                continue;
            }
            let below = id_of(blocks.local(lx, ground, lz));
            if matches!(below, 0 | 9 | 11 | ICE | CACTUS | REEDS) || is_plant(below) {
                continue;
            }
            blocks.set_local(lx, cell, lz, state(SNOW_LAYER, 0));
        }
    }
}

pub fn populate(ctx: &Ctx, blocks: &mut Blocks) {
    lakes(ctx, blocks);
    place_trees(ctx, blocks);
    vegetation(ctx, blocks);
    mushrooms_and_pumpkins(ctx, blocks);
    freeze(ctx, blocks);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearby_candidates_are_the_full_list_cut_to_the_area() {
        let g = Gen::new(8);
        let near = WIDEST_REACH + WIDEST_ROOM;
        let key = |c: &Candidate| (c.x, c.z, c.priority, c.seed);
        let full: Vec<_> = candidates_around(&g, 3, -2, 2, i32::MAX)
            .iter()
            .filter(|c| gap(3, -2, c.x, c.z) <= near)
            .map(key)
            .collect();
        let cut: Vec<_> = candidates_around(&g, 3, -2, 2, near)
            .iter()
            .map(key)
            .collect();
        assert_eq!(full, cut);
        let shapes = [
            TreeShape::SmallOak,
            TreeShape::FancyOak,
            TreeShape::SwampOak,
            TreeShape::Birch,
            TreeShape::Spruce,
            TreeShape::Pine,
            TreeShape::SmallJungle,
            TreeShape::BigJungle,
            TreeShape::Acacia,
            TreeShape::DarkOak,
        ];
        assert!(shapes.iter().all(|shape| shape.reach() <= WIDEST_REACH));
    }
}
