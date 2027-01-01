//! Shipwrecks, in the sea and on the beach.
//!
//! Sources, all from real ships the vanilla server saved:
//! - rotation and template are the first two draws of the large feature seed: 132 of 132 ships
//!   (run 52830105094), each number gives one template;
//! - the pivot: of 448 tried only (4, 15) gives all 132 boxes;
//! - the wood is one of the template's palettes, picked with the position number of the piece's
//!   corner: 60 of 60 ships at sea (run 53170116238);
//! - the height counts the ground under the footprint before it is turned (same run). At sea it is
//!   the whole part of the mean ocean floor. On the beach it is the lowest surface minus half the
//!   template's height minus 0 to 2, drawn by every chunk for itself: real beached ships are cut at
//!   chunk borders where the draws differ;
//! - chests: each chest of the template in a chunk takes one long, then each data marker in it
//!   takes the long its loot seed is made of (same run).

use mako_world_v774::BlockRegistry;
use mako_world_v774::position::position_seed;

use super::super::noise::{JavaRandom, PerlinRandom};
use super::data::StructureData;
use super::piece::Piece;
use super::placement::large_feature_random;
use super::random::StructureRandom;
use super::shape::{across, join, soak, soaked};
use super::site::Site;
use super::template::{Rotation, Template};

const PIVOT: [i32; 3] = [4, 0, 15];
const BEACHED_CHOICES: u32 = 3;
const SEA: [&str; 20] = [
    "with_mast",
    "upsidedown_full",
    "upsidedown_fronthalf",
    "upsidedown_backhalf",
    "sideways_full",
    "sideways_fronthalf",
    "sideways_backhalf",
    "rightsideup_full",
    "rightsideup_fronthalf",
    "rightsideup_backhalf",
    "with_mast_degraded",
    "upsidedown_full_degraded",
    "upsidedown_fronthalf_degraded",
    "upsidedown_backhalf_degraded",
    "sideways_full_degraded",
    "sideways_fronthalf_degraded",
    "sideways_backhalf_degraded",
    "rightsideup_full_degraded",
    "rightsideup_fronthalf_degraded",
    "rightsideup_backhalf_degraded",
];
const BEACH: [&str; 11] = [
    "with_mast",
    "sideways_full",
    "sideways_fronthalf",
    "sideways_backhalf",
    "rightsideup_full",
    "rightsideup_fronthalf",
    "rightsideup_backhalf",
    "with_mast_degraded",
    "rightsideup_full_degraded",
    "rightsideup_fronthalf_degraded",
    "rightsideup_backhalf_degraded",
];

#[derive(Debug, Clone)]
pub struct Shipwreck {
    pub piece: Piece,
    pub beached: bool,
    template: Template,
    /// Mean ocean floor at sea, lowest surface on the beach.
    ground: i32,
    seed: i64,
}

impl Shipwreck {
    /// `free` gives the first free block of a column: above the ground, or above the water too if
    /// its last argument is set.
    pub fn new(
        data: &StructureData,
        seed: i64,
        (cx, cz): (i32, i32),
        beached: bool,
        mut free: impl FnMut(i32, i32, bool) -> i32,
    ) -> Result<Self, String> {
        let names: &[&str] = if beached { &BEACH } else { &SEA };
        let mut random = large_feature_random(seed, cx, cz);
        let rotation = Rotation::ALL[random.next_int(4) as usize];
        let name = names[random.next_int(names.len() as u32) as usize];
        let id = format!("minecraft:shipwreck/{name}");
        let template = data.template(&id)?;
        let (x0, z0) = (cx * 16, cz * 16);
        let columns = (x0..x0 + template.size[0])
            .flat_map(|x| (z0..z0 + template.size[2]).map(move |z| (x, z)));
        let (mut sum, mut count, mut lowest) = (0, 0, i32::MAX);
        for (x, z) in columns {
            let height = free(x, z, beached);
            sum += height;
            count += 1;
            lowest = lowest.min(height);
        }
        let ground = if beached { lowest } else { sum / count.max(1) };
        Ok(Self {
            piece: Piece {
                template: id,
                rotation,
                mirrored: false,
                position: [x0, ground, z0],
                pivot: PIVOT,
            },
            beached,
            template,
            ground,
            seed,
        })
    }

    pub fn build(
        &self,
        data: &StructureData,
        registry: &BlockRegistry,
        site: &mut impl Site,
    ) -> Result<(), String> {
        let (low, high) = self.piece.bounds(self.template.size);
        for cx in low[0] >> 4..=high[0] >> 4 {
            for cz in low[2] >> 4..=high[2] >> 4 {
                self.build_chunk(data, registry, (cx, cz), site)?;
            }
        }
        Ok(())
    }

    /// The part of the ship inside one chunk.
    pub fn build_chunk(
        &self,
        data: &StructureData,
        registry: &BlockRegistry,
        (cx, cz): (i32, i32),
        site: &mut impl Site,
    ) -> Result<(), String> {
        let id = if self.beached {
            "minecraft:shipwreck_beached"
        } else {
            "minecraft:shipwreck"
        };
        let mut random = StructureRandom::new(data, id, self.seed, cx, cz)
            .ok_or("the shipwreck is not a surface structure")?;
        let mut piece = self.piece.clone();
        if self.beached {
            let drawn = random.int(BEACHED_CHOICES);
            piece.position[1] = self.ground - self.template.size[1] / 2 - drawn;
        }
        let [x, y, z] = piece.position;
        let wood = JavaRandom::new(position_seed(x, y, z))
            .next_int(self.template.palettes.len().max(1) as u32);
        let inside = |[x, _, z]: [i32; 3]| (x >> 4, z >> 4) == (cx, cz);
        let mut chests = 0;
        let mut placed = Vec::with_capacity(self.template.blocks.len());
        for (local, state) in self.template.states_of(wood as usize) {
            let at = piece.world(local);
            if !inside(at) {
                continue;
            }
            match state.name.as_str() {
                "minecraft:air" | "minecraft:structure_void" | "minecraft:structure_block" => {
                    continue;
                }
                "minecraft:chest" => chests += 1,
                _ => {}
            }
            let text = soaked(state.rotated(piece.rotation), site.block(at));
            site.set(at, &text);
            placed.push(at);
        }
        soak(site, &placed);
        // Fences of a part that stands already reach over to this one.
        placed.extend(across(&placed));
        join(registry, site, &placed);
        for _ in 0..chests {
            random.long();
        }
        for (local, marker) in self.template.markers() {
            let at = piece.world(local);
            if !inside(at) {
                continue;
            }
            let table = match marker {
                "map_chest" => "minecraft:chests/shipwreck_map",
                "treasure_chest" => "minecraft:chests/shipwreck_treasure",
                "supply_chest" => "minecraft:chests/shipwreck_supply",
                _ => continue,
            };
            site.loot([at[0], at[1] - 1, at[2]], table, random.long());
        }
        Ok(())
    }
}
