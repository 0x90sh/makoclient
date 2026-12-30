//! The igloo: one top template, and in half of the cases a ladder shaft and a basement.
//!
//! Sources:
//! - rotation, basement chance and shaft length draws from the large feature seed: cubiomes (MIT,
//!   commit e61f905) `finders.c` `getVariant`;
//! - template offsets, pivots and the base height 90: the piece data the vanilla server saved in
//!   `structures.starts` (`tools/worldgen-oracle/structures.py`, run 52794342557);
//! - the snow block in place of the trapdoor without a basement: Minecraft Wiki "Igloo".

use super::super::noise::PerlinRandom;
use super::placement::large_feature_random;
use super::template::{Rotation, Template};

pub const BASE_Y: i32 = 90;
pub const TOP: &str = "minecraft:igloo/top";
pub const MIDDLE: &str = "minecraft:igloo/middle";
pub const BOTTOM: &str = "minecraft:igloo/bottom";
const SHAFT_STEP: i32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub template: &'static str,
    pub rotation: Rotation,
    pub position: [i32; 3],
    pub pivot: [i32; 3],
}

impl Piece {
    pub fn world(&self, local: [i32; 3]) -> [i32; 3] {
        let turned = self.rotation.apply(local, self.pivot);
        [
            self.position[0] + turned[0],
            self.position[1] + turned[1],
            self.position[2] + turned[2],
        ]
    }

    pub fn bounds(&self, template: &Template) -> [i32; 6] {
        let [sx, sy, sz] = template.size;
        let a = self.world([0, 0, 0]);
        let b = self.world([sx - 1, sy - 1, sz - 1]);
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].min(b[2]),
            a[0].max(b[0]),
            a[1].max(b[1]),
            a[2].max(b[2]),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Igloo {
    pub basement: bool,
    pub pieces: Vec<Piece>,
}

pub fn igloo(seed: i64, cx: i32, cz: i32) -> Igloo {
    let mut random = large_feature_random(seed, cx, cz);
    let rotation = Rotation::ALL[random.next_int(4) as usize];
    let basement = random.next_double() < 0.5;
    let (x, z) = (cx * 16, cz * 16);
    let piece = |template, position, pivot| Piece {
        template,
        rotation,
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
    pieces.push(piece(TOP, [x, BASE_Y, z], [3, 0, 5]));
    Igloo { basement, pieces }
}

pub fn blocks(
    piece: &Piece,
    template: &Template,
    basement: bool,
    mut sink: impl FnMut([i32; 3], String),
) {
    let Some(palette) = template.palettes.first() else {
        return;
    };
    for block in &template.blocks {
        let Some(state) = palette.get(block.state) else {
            continue;
        };
        let text = match state.name.as_str() {
            "minecraft:structure_void" => continue,
            "minecraft:structure_block" | "minecraft:jigsaw" => "minecraft:air".to_owned(),
            "minecraft:oak_trapdoor" if !basement => "minecraft:snow_block".to_owned(),
            _ => state.rotated(piece.rotation),
        };
        sink(piece.world(block.pos), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaft_joins_the_basement_to_the_top() {
        let mut seen = 0;
        for cx in 0..64 {
            let built = igloo(1, cx, -cx);
            if !built.basement {
                assert_eq!(built.pieces.len(), 1);
                continue;
            }
            seen += 1;
            let size = built.pieces.len() as i32 - 1;
            assert!((4..12).contains(&size));
            assert_eq!(built.pieces[0].position[1], BASE_Y - 3 - 3 * size);
        }
        assert!(seen > 10);
    }
}
