//! Where structures start: placement chunk, weighted choice inside the set, biome check.
//!
//! Sources, all cubiomes (MIT, commit e61f905) unless said otherwise:
//! - weighted choice with the large feature seed: the bastion case of `getStructurePos` (weights 2
//!   and 3 in the set file give its `nextInt(5) >= 2`); trying the rest of the list after a failed
//!   biome check: Minecraft Wiki "Structure set" (oldid 3850209);
//! - the biome sample point of each kind: `isViableStructurePos` and `getVariant`;
//! - temples need dry corners: `isViableStructureTerrain` has the sizes; the height was measured in
//!   run 53170116238: 8 temples the real game leaves out have a corner whose top block is below sea
//!   level, 8 it places have none;
//! - the biome of a ruined portal counts at its template position: 361 of 361 portals of the same
//!   run, 346 at the chunk's middle, 351 at the box's middle;
//! - the biome of an ocean ruin counts at the water surface: 519 of 519, one less on the floor;
//! - the biome column of a mineshaft is the middle of the chunk's north edge: 1912 of 1912, one
//!   less in the chunk's middle. The game checks it at the final height of the first room, which
//!   only the finished shaft gives; here it is the surface, so some shafts above a deep dark are
//!   too many (43 of 2540 on four seeds, run 53185488642);
//! - the first jigsaw piece lies one block below the drawn or projected height, and its start
//!   jigsaw goes on that height: 789 of 791 starts of that run;
//! - the biome preference of rings: `locateBiome` (quart cells, radius 112 blocks, reservoir
//!   choice).
//!
//! cubiomes samples surface structures at Y 319. Here the Y is the surface of our own terrain
//! shape, without surface rules.

use std::sync::OnceLock;

use serde_json::Value;

use super::super::ShapeGenerator;
use super::super::biome::BiomeTable;
use super::super::climate::{BiomeEval, BiomeSource};
use super::super::data::{WorldgenData, full_id};
use super::super::density::{Eval, Options};
use super::super::noise::PerlinRandom;
use super::data::{Placement, Structure, StructureData, StructureSet};
use super::placement::{is_placement_chunk, large_feature_random, ring_chunks};
use super::portal::{Ground, PortalStart, portal_start};
use super::template::Rotation;

const RING_SEARCH_QUARTS: i32 = 112 >> 2;
const MONUMENT_RADIUS: i32 = 29;
const MONUMENT_FLOOR_Y: i32 = 36;
const MANSION_LOWEST: i32 = 60;
const DESERT_PYRAMID: (i32, i32) = (21, 21);
const JUNGLE_TEMPLE: (i32, i32) = (12, 15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub set: String,
    pub structure: String,
    pub cx: i32,
    pub cz: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JigsawStart {
    pub template: String,
    pub rotation: Rotation,
    pub position: [i32; 3],
    center: (i32, i32, i32),
}

pub struct StartFinder {
    seed: i64,
    data: StructureData,
    shape: ShapeGenerator,
    biomes: BiomeSource,
    active: Vec<usize>,
    rings: Vec<OnceLock<Vec<(i32, i32)>>>,
}

pub struct StartWorker {
    biome: BiomeEval,
    eval: Eval,
    column: Vec<f64>,
    chunk: Option<(i32, i32)>,
    at: Option<(i32, i32)>,
}

struct Terrain<'a> {
    finder: &'a StartFinder,
    worker: &'a mut StartWorker,
}

impl Ground for Terrain<'_> {
    fn free(&mut self, x: i32, z: i32, water_counts: bool) -> i32 {
        let surface = if water_counts {
            Surface::World
        } else {
            Surface::OceanFloor
        };
        self.finder.height(x, z, surface, self.worker)
    }

    /// Without aquifers we can't know which caves are flooded; most are dry, so only water that
    /// is open to the sky counts.
    fn filled(&mut self, [x, y, z]: [i32; 3], water_counts: bool) -> bool {
        let floor = self.finder.height(x, z, Surface::OceanFloor, self.worker);
        let solid = usize::try_from(y - self.finder.shape.min_y)
            .ok()
            .and_then(|i| self.worker.column.get(i))
            .is_some_and(|d| *d > 0.0);
        solid || (water_counts && y >= floor && y < self.finder.shape.sea_level)
    }
}

#[derive(Clone, Copy)]
enum Surface {
    World,
    OceanFloor,
}

impl StartFinder {
    pub fn new(
        worldgen: &WorldgenData,
        data: StructureData,
        settings: &str,
        seed: i64,
        table: BiomeTable,
    ) -> Result<Self, String> {
        let shape = ShapeGenerator::new(worldgen, settings, seed, Options::default())?;
        let biomes = BiomeSource::new(worldgen, settings, seed, table)?;
        let active = data
            .sets
            .iter()
            .enumerate()
            .filter(|(_, set)| {
                set.structures.iter().any(|(id, _)| {
                    data.structures
                        .get(id)
                        .is_some_and(|s| biomes.names().iter().any(|n| s.biomes.contains(n)))
                })
            })
            .map(|(i, _)| i)
            .collect();
        let rings = data.sets.iter().map(|_| OnceLock::new()).collect();
        Ok(Self {
            seed,
            data,
            shape,
            biomes,
            active,
            rings,
        })
    }

    pub fn data(&self) -> &StructureData {
        &self.data
    }

    pub fn new_worker(&self) -> StartWorker {
        StartWorker {
            biome: self.biomes.new_eval(),
            eval: self.shape.new_eval(),
            column: vec![0.0; self.shape.height as usize],
            chunk: None,
            at: None,
        }
    }

    pub fn rings(&self, index: usize) -> &[(i32, i32)] {
        let (Some(set), Some(cell)) = (self.data.sets.get(index), self.rings.get(index)) else {
            return &[];
        };
        let Placement::ConcentricRings {
            distance,
            count,
            spread,
            preferred,
        } = &set.placement
        else {
            return &[];
        };
        cell.get_or_init(|| {
            let wanted: Vec<bool> = self
                .biomes
                .names()
                .iter()
                .map(|n| preferred.binary_search(n).is_ok())
                .collect();
            ring_chunks(
                self.seed,
                *distance,
                *count,
                *spread,
                |cx, cz, mut random| {
                    let mut biome = self.biomes.new_eval();
                    let (qx, qz) = (cx * 4 + 2, cz * 4 + 2);
                    let mut chosen = (cx, cz);
                    let mut found = 0u32;
                    for dz in -RING_SEARCH_QUARTS..=RING_SEARCH_QUARTS {
                        for dx in -RING_SEARCH_QUARTS..=RING_SEARCH_QUARTS {
                            let id = self.biomes.biome(&mut biome, qx + dx, 0, qz + dz);
                            if !wanted[usize::from(id)] {
                                continue;
                            }
                            if found == 0 || random.next_int(found + 1) == 0 {
                                chosen = ((qx + dx) >> 2, (qz + dz) >> 2);
                            }
                            found += 1;
                        }
                    }
                    chosen
                },
            )
        })
    }

    pub fn start_in_set(
        &self,
        index: usize,
        cx: i32,
        cz: i32,
        worker: &mut StartWorker,
    ) -> Option<Start> {
        let set: &StructureSet = self.data.sets.get(index)?;
        let placed = match &set.placement {
            Placement::RandomSpread { .. } => {
                is_placement_chunk(&self.data, &set.placement, self.seed, cx, cz)
            }
            Placement::ConcentricRings { .. } => self.rings(index).contains(&(cx, cz)),
        };
        if !placed {
            return None;
        }
        let mut left: Vec<&(String, u32)> = set.structures.iter().collect();
        let mut random = large_feature_random(self.seed, cx, cz);
        while !left.is_empty() {
            let chosen = if set.structures.len() == 1 {
                0
            } else {
                let total: u32 = left.iter().map(|(_, w)| *w).sum();
                if total == 0 {
                    return None;
                }
                let mut pick = random.next_int(total);
                left.iter().position(|(_, w)| match pick.checked_sub(*w) {
                    Some(rest) => {
                        pick = rest;
                        false
                    }
                    None => true,
                })?
            };
            let (id, _) = left.remove(chosen);
            let generates = self
                .data
                .structures
                .get(id)
                .is_some_and(|s| self.biome_allows(s, cx, cz, worker));
            if generates {
                return Some(Start {
                    set: set.id.clone(),
                    structure: id.clone(),
                    cx,
                    cz,
                });
            }
        }
        None
    }

    pub fn starts_at(&self, cx: i32, cz: i32, worker: &mut StartWorker) -> Vec<Start> {
        self.active
            .iter()
            .filter_map(|&i| self.start_in_set(i, cx, cz, worker))
            .collect()
    }

    fn load_column(&self, x: i32, z: i32, worker: &mut StartWorker) {
        if worker.at == Some((x, z)) {
            return;
        }
        let (cx, cz) = (x >> 4, z >> 4);
        if worker.chunk != Some((cx, cz)) {
            self.shape.prepare_chunk(cx, cz, &mut worker.eval);
            worker.chunk = Some((cx, cz));
        }
        self.shape
            .column_density(cx, cz, x & 15, z & 15, &mut worker.eval, &mut worker.column);
        worker.at = Some((x, z));
    }

    fn height(&self, x: i32, z: i32, surface: Surface, worker: &mut StartWorker) -> i32 {
        self.load_column(x, z, worker);
        let solid = worker
            .column
            .iter()
            .rposition(|d| *d > 0.0)
            .map_or(self.shape.min_y, |i| self.shape.min_y + i as i32 + 1);
        match surface {
            Surface::World => solid.max(self.shape.sea_level),
            Surface::OceanFloor => solid,
        }
    }

    fn biome_at(&self, x: i32, y: i32, z: i32, worker: &mut StartWorker) -> &str {
        worker.biome = self.biomes.new_eval();
        let id = self.biomes.biome(&mut worker.biome, x >> 2, y >> 2, z >> 2);
        &self.biomes.names()[usize::from(id)]
    }

    fn biome_allows(
        &self,
        structure: &Structure,
        cx: i32,
        cz: i32,
        worker: &mut StartWorker,
    ) -> bool {
        let (x, z) = (cx * 16 + 8, cz * 16 + 8);
        let (x, y, z) = match structure.kind.as_str() {
            "minecraft:jigsaw" => match self.jigsaw_start(structure, cx, cz, worker) {
                Some(start) => start.center,
                None => return false,
            },
            "minecraft:ruined_portal" => match self.portal_start(structure, cx, cz, worker) {
                Some(start) => start.piece.position.into(),
                None => return false,
            },
            "minecraft:desert_pyramid" => {
                if !self.dry_corners(cx, cz, DESERT_PYRAMID, worker) {
                    return false;
                }
                (x, self.height(x, z, Surface::World, worker), z)
            }
            "minecraft:jungle_temple" => {
                if !self.dry_corners(cx, cz, JUNGLE_TEMPLE, worker) {
                    return false;
                }
                (x, self.height(x, z, Surface::World, worker), z)
            }
            "minecraft:mineshaft" => {
                let (x, z) = (x, cz * 16);
                (x, self.height(x, z, Surface::World, worker), z)
            }
            "minecraft:woodland_mansion" => match self.mansion_center(cx, cz, worker) {
                Some(point) => point,
                None => return false,
            },
            "minecraft:ocean_monument" => return self.monument_allows(structure, x, z, worker),
            "minecraft:buried_treasure" => (x, self.height(x, z, Surface::OceanFloor, worker), z),
            "minecraft:shipwreck" => {
                let beached = structure.json.get("is_beached") == Some(&Value::Bool(true));
                let surface = if beached {
                    Surface::World
                } else {
                    Surface::OceanFloor
                };
                (x, self.height(x, z, surface, worker), z)
            }
            _ => (x, self.height(x, z, Surface::World, worker), z),
        };
        let biome = self.biome_at(x, y, z, worker);
        structure.biomes.contains(biome)
    }

    /// The top block of each corner column must lie at sea level or above.
    fn dry_corners(&self, cx: i32, cz: i32, size: (i32, i32), worker: &mut StartWorker) -> bool {
        let (x, z) = (cx * 16, cz * 16);
        [(0, 0), (size.0, 0), (0, size.1), size]
            .iter()
            .all(|&(dx, dz)| {
                let free = self.height(x + dx, z + dz, Surface::World, worker);
                free > self.shape.sea_level
            })
    }

    fn mansion_center(
        &self,
        cx: i32,
        cz: i32,
        worker: &mut StartWorker,
    ) -> Option<(i32, i32, i32)> {
        let (x, z) = (cx * 16 + 7, cz * 16 + 7);
        let (dx, dz) = match large_feature_random(self.seed, cx, cz).next_int(4) {
            0 => (-5, 5),
            1 => (-5, -5),
            2 => (5, -5),
            _ => (5, 5),
        };
        let y = [(0, 0), (dx, 0), (0, dz), (dx, dz)]
            .iter()
            .map(|&(dx, dz)| self.height(x + dx, z + dz, Surface::World, worker))
            .min()?;
        (y >= MANSION_LOWEST).then_some((x, y, z))
    }

    pub fn portal_start(
        &self,
        structure: &Structure,
        cx: i32,
        cz: i32,
        worker: &mut StartWorker,
    ) -> Option<PortalStart> {
        let mut ground = Terrain {
            finder: self,
            worker,
        };
        portal_start(&self.data, structure, self.seed, (cx, cz), &mut ground)
    }

    fn monument_allows(
        &self,
        structure: &Structure,
        x: i32,
        z: i32,
        worker: &mut StartWorker,
    ) -> bool {
        let center = self.biome_at(x, MONUMENT_FLOOR_Y, z, worker);
        if !structure.biomes.contains(center) {
            return false;
        }
        let Some(around) = self
            .data
            .biome_tags
            .get("minecraft:required_ocean_monument_surrounding")
        else {
            return false;
        };
        let y = (self.shape.sea_level - MONUMENT_RADIUS) >> 2;
        worker.biome = self.biomes.new_eval();
        for qx in (x - MONUMENT_RADIUS) >> 2..=(x + MONUMENT_RADIUS) >> 2 {
            for qz in (z - MONUMENT_RADIUS) >> 2..=(z + MONUMENT_RADIUS) >> 2 {
                let id = self.biomes.biome(&mut worker.biome, qx, y, qz);
                if !around.contains(&self.biomes.names()[usize::from(id)]) {
                    return false;
                }
            }
        }
        true
    }

    pub fn jigsaw_start(
        &self,
        structure: &Structure,
        cx: i32,
        cz: i32,
        worker: &mut StartWorker,
    ) -> Option<JigsawStart> {
        let json = &structure.json;
        let mut random = large_feature_random(self.seed, cx, cz);
        let start = json.get("start_height")?;
        let absolute = |v: &Value| v.get("absolute").and_then(Value::as_i64).map(|v| v as i32);
        let mut y = match absolute(start) {
            Some(y) => y,
            None => {
                let low = absolute(start.get("min_inclusive")?)?;
                let high = absolute(start.get("max_inclusive")?)?;
                low + random.next_int(u32::try_from(high - low + 1).ok()?) as i32
            }
        };
        let rotation = Rotation::ALL[random.next_int(4) as usize];
        let pool = self.data.pool(json.get("start_pool")?.as_str()?)?;
        let elements = pool.get("elements")?.as_array()?;
        let weight = |e: &Value| {
            e.get("weight")
                .and_then(Value::as_u64)
                .map_or(0, |w| w.min(1 << 16) as u32)
        };
        let total: u32 = elements.iter().map(weight).sum();
        if total == 0 {
            return None;
        }
        let mut pick = random.next_int(total);
        let element = elements
            .iter()
            .find(|e| match pick.checked_sub(weight(e)) {
                Some(rest) => {
                    pick = rest;
                    false
                }
                None => true,
            })?;
        let location = element.get("element")?.get("location")?.as_str()?;
        let template = self.data.template(location).ok()?;
        let anchor = match json.get("start_jigsaw_name").and_then(Value::as_str) {
            Some(name) => {
                let name = full_id(name);
                template
                    .blocks
                    .iter()
                    .find(|b| b.jigsaw_name.as_deref() == Some(name.as_str()))?
                    .pos
            }
            None => [0; 3],
        };
        let moved = rotation.apply(anchor, [0; 3]);
        let far = rotation.apply([template.size[0] - 1, 0, template.size[2] - 1], [0; 3]);
        let min_x = cx * 16 - moved[0] + far[0].min(0);
        let min_z = cz * 16 - moved[2] + far[2].min(0);
        let x = (2 * min_x + far[0].abs()) / 2;
        let z = (2 * min_z + far[2].abs()) / 2;
        if json.get("project_start_to_heightmap").is_some() {
            y += self.height(x, z, Surface::World, worker);
        }
        Some(JigsawStart {
            template: full_id(location),
            rotation,
            position: [cx * 16 - moved[0], y - 1 - moved[1], cz * 16 - moved[2]],
            center: (x, y, z),
        })
    }
}
