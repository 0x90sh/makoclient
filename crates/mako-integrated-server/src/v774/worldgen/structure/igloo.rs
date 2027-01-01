//! The igloo: one top template, and in half of the cases a ladder shaft and a basement.
//!
//! Sources:
//! - rotation, basement chance and shaft length draws from the large feature seed: cubiomes (MIT,
//!   commit e61f905) `finders.c` `getVariant`; 24 of 24 real igloos agree (run 52830105094);
//! - template offsets, pivots and the base height 90: the pieces the vanilla server saved (same
//!   run);
//! - the height: measured in the same run. Of 90 columns and 4 offsets only the column 3 blocks
//!   east of the top's corner, one block below its first free block, fits all 24 igloos;
//! - grass right below a placed snow block turns snowy: run 53170116238;
//! - a snow block takes the place of the trapdoor if there is neither a ladder nor air below it:
//!   32 of 32 igloos, run 53187994905;
//! - the chest's table and seed, the second long the igloo draws: 20 of 20 chests of run
//!   53187994905. The chest lies right below the template's data marker.
//!
//! The villagers of the basement are still missing.

use super::super::noise::PerlinRandom;
use super::data::StructureData;
use super::piece::Piece;
use super::placement::large_feature_random;
use super::random::StructureRandom;
use super::site::Site;
use super::template::Rotation;

pub const ID: &str = "minecraft:igloo";
const BASE_Y: i32 = 90;
const TOP: &str = "minecraft:igloo/top";
const MIDDLE: &str = "minecraft:igloo/middle";
const BOTTOM: &str = "minecraft:igloo/bottom";
const SHAFT_STEP: i32 = 3;
const HEIGHT_COLUMN: [i32; 3] = [3, 0, 0];
const CHEST: &str = "minecraft:chests/igloo_chest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Igloo {
    pub basement: bool,
    pub pieces: Vec<Piece>,
    seed: i64,
    chunk: (i32, i32),
}

/// The hatch stays over the ladder, and over a cave.
fn closed(site: &impl Site, [x, y, z]: [i32; 3]) -> bool {
    site.block([x, y - 1, z])
        .is_some_and(|b| b != "minecraft:air" && !b.starts_with("minecraft:ladder"))
}

impl Igloo {
    /// `surface` gives the first free block above the ground or water of a column.
    pub fn new(seed: i64, cx: i32, cz: i32, surface: impl FnOnce(i32, i32) -> i32) -> Self {
        let mut random = large_feature_random(seed, cx, cz);
        let rotation = Rotation::ALL[random.next_int(4) as usize];
        let basement = random.next_double() < 0.5;
        let (x, z) = (cx * 16, cz * 16);
        let piece = |template: &str, position, pivot| Piece {
            template: template.to_owned(),
            rotation,
            mirrored: false,
            position,
            pivot,
        };
        let mut pieces = Vec::new();
        if basement {
            let size = random.next_int(8) as i32 + 4;
            let bottom_y = BASE_Y - SHAFT_STEP - size * SHAFT_STEP;
            pieces.push(piece(BOTTOM, [x, bottom_y, z - 2], [3, 0, 7]));
            for i in 0..size - 1 {
                let y = BASE_Y - SHAFT_STEP - i * SHAFT_STEP;
                pieces.push(piece(MIDDLE, [x + 2, y, z + 4], [1, 0, 1]));
            }
        }
        let top = piece(TOP, [x, BASE_Y, z], [3, 0, 5]);
        let [hx, _, hz] = top.world(HEIGHT_COLUMN);
        pieces.push(top);
        let shift = surface(hx, hz) - 1 - BASE_Y;
        for piece in &mut pieces {
            piece.position[1] += shift;
        }
        Self {
            basement,
            pieces,
            seed,
            chunk: (cx, cz),
        }
    }

    pub fn build(&self, data: &StructureData, site: &mut impl Site) -> Result<(), String> {
        let (cx, cz) = self.chunk;
        let mut random = StructureRandom::new(data, ID, self.seed, cx, cz)
            .ok_or("the igloo is not a surface structure")?;
        for piece in &self.pieces {
            let template = data.template(&piece.template)?;
            for (local, state) in template.states() {
                let at = piece.world(local);
                match state.name.as_str() {
                    "minecraft:structure_void" => {}
                    "minecraft:structure_block" => site.set(at, "minecraft:air"),
                    "minecraft:oak_trapdoor" if closed(site, at) => {
                        site.set(at, "minecraft:snow_block");
                    }
                    "minecraft:snow_block" => {
                        let under = [at[0], at[1] - 1, at[2]];
                        if site.block(under) == Some("minecraft:grass_block[snowy=false]") {
                            site.set(under, "minecraft:grass_block[snowy=true]");
                        }
                        site.set(at, "minecraft:snow_block");
                    }
                    _ => site.set(at, &state.rotated(piece.rotation)),
                }
            }
            if piece.template == BOTTOM {
                random.long();
                for (local, _) in template.markers().filter(|(_, text)| *text == "chest") {
                    let [x, y, z] = piece.world(local);
                    site.loot([x, y - 1, z], CHEST, random.long());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaft_joins_the_basement_to_the_top() {
        let mut seen = 0;
        for cx in 0..64 {
            let built = Igloo::new(1, cx, -cx, |_, _| 64);
            let top = built.pieces.last().map(|p| p.position[1]);
            assert_eq!(top, Some(63));
            if !built.basement {
                assert_eq!(built.pieces.len(), 1);
                continue;
            }
            seen += 1;
            let size = built.pieces.len() as i32 - 1;
            assert!((4..12).contains(&size));
            assert_eq!(built.pieces[0].position[1], 63 - 3 - 3 * size);
        }
        assert!(seen > 10);
    }
}
