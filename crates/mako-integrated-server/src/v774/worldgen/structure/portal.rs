//! Where and how a ruined portal stands.
//!
//! Sources:
//! - the order of the draws: cubiomes (MIT, commit e61f905) `finders.c` `getVariant`. The setups
//!   come from the structure's JSON, which replaces the biome cases there. All 413 portals the
//!   vanilla server saved in run 53170116238 have the setup, template, rotation, mirror and air
//!   pocket this gives;
//! - the height: measured in the same run on 361 portals with our terrain. The numbers below are
//!   the best of a free scan: 70 of 40 to 99, -49 of -64 to -21, 2 and 7 of 45 pairs; the next
//!   best fits 7, 65 and 12 portals less.

use serde_json::Value;

use super::super::noise::{JavaRandom, PerlinRandom};
use super::data::{Structure, StructureData};
use super::piece::Piece;
use super::placement::{large_feature_random, next_float};
use super::template::Rotation;

const GIANT_CHANCE: f32 = 0.05;
const MOUNTAIN_LOWEST: i32 = 70;
const UNDERGROUND_LOWEST: i32 = -49;
const BURIED_LEAST: i32 = 2;
const BURIED_CHOICES: u32 = 7;
const CORNERS_NEEDED: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PortalPlace {
    OnLandSurface,
    PartlyBuried,
    OnOceanFloor,
    InMountain,
    Underground,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PortalStart {
    /// Which of the structure's setups was drawn.
    pub setup: usize,
    pub place: PortalPlace,
    pub air_pocket: bool,
    pub piece: Piece,
}

/// What a column of the terrain holds before anything is built.
pub trait Ground {
    /// First free block above the ground, or above the water too.
    fn free(&mut self, x: i32, z: i32, water_counts: bool) -> i32;
    fn filled(&mut self, at: [i32; 3], water_counts: bool) -> bool;
}

fn pick_setup<'a>(setups: &'a [Value], random: &mut JavaRandom) -> Option<(usize, &'a Value)> {
    if setups.len() < 2 {
        return setups.iter().enumerate().next();
    }
    let weight = |s: &Value| s.get("weight").and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let total: f32 = setups.iter().map(weight).sum();
    let mut left = next_float(random);
    setups.iter().enumerate().find(|(_, s)| {
        left -= weight(s) / total;
        left < 0.0
    })
}

fn between(random: &mut JavaRandom, low: i32, high: i32) -> i32 {
    match u32::try_from(high - low) {
        Ok(span) if span > 0 => low + random.next_int(span + 1) as i32,
        _ => high,
    }
}

pub fn portal_start(
    data: &StructureData,
    structure: &Structure,
    seed: i64,
    (cx, cz): (i32, i32),
    ground: &mut impl Ground,
) -> Option<PortalStart> {
    let mut random = large_feature_random(seed, cx, cz);
    let (index, setup) = pick_setup(structure.json.get("setups")?.as_array()?, &mut random)?;
    let place = match setup.get("placement")?.as_str()? {
        "on_land_surface" => PortalPlace::OnLandSurface,
        "partly_buried" => PortalPlace::PartlyBuried,
        "on_ocean_floor" => PortalPlace::OnOceanFloor,
        "in_mountain" => PortalPlace::InMountain,
        "underground" => PortalPlace::Underground,
        _ => return None,
    };
    let chance = setup.get("air_pocket_probability")?.as_f64()? as f32;
    let air_pocket = chance >= 1.0 || (chance > 0.0 && next_float(&mut random) < chance);
    let template = if next_float(&mut random) < GIANT_CHANCE {
        format!(
            "minecraft:ruined_portal/giant_portal_{}",
            1 + random.next_int(3)
        )
    } else {
        format!("minecraft:ruined_portal/portal_{}", 1 + random.next_int(10))
    };
    let rotation = Rotation::ALL[random.next_int(4) as usize];
    let mirrored = next_float(&mut random) >= 0.5;
    let size = data.template(&template).ok()?.size;
    let mut piece = Piece {
        template,
        rotation,
        mirrored,
        position: [cx * 16, 0, cz * 16],
        pivot: [size[0] / 2, 0, size[2] / 2],
    };

    let (low, high) = piece.bounds(size);
    let middle = [0, 2].map(|i| low[i] + (high[i] - low[i] + 1) / 2);
    let water_counts = place != PortalPlace::OnOceanFloor;
    let top = ground.free(middle[0], middle[1], water_counts) - 1;
    let covered = top - size[1];
    let mut y = match place {
        PortalPlace::OnLandSurface | PortalPlace::OnOceanFloor => top,
        PortalPlace::PartlyBuried => {
            covered + BURIED_LEAST + random.next_int(BURIED_CHOICES) as i32
        }
        PortalPlace::InMountain => between(&mut random, MOUNTAIN_LOWEST, covered),
        PortalPlace::Underground => between(&mut random, UNDERGROUND_LOWEST, covered),
    };
    let corners = [
        [low[0], low[2]],
        [high[0], low[2]],
        [low[0], high[2]],
        [high[0], high[2]],
    ];
    while y > UNDERGROUND_LOWEST
        && corners
            .iter()
            .filter(|[x, z]| ground.filled([*x, y, *z], water_counts))
            .count()
            < CORNERS_NEEDED
    {
        y -= 1;
    }
    piece.position[1] = y;
    Some(PortalStart {
        setup: index,
        place,
        air_pocket,
        piece,
    })
}
