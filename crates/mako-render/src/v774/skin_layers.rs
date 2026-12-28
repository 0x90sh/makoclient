//! The outer layers of a player's skin, which each player can switch off one by one. The bits are those of
//! "Displayed Skin Parts" in the protocol documentation (Minecraft Wiki, Entity metadata, Player).

use super::mob_models::MobPart;
use crate::mob_parts::Cube;

pub const CAPE: u8 = 0x01;
const JACKET: u8 = 0x02;
const LEFT_SLEEVE: u8 = 0x04;
const RIGHT_SLEEVE: u8 = 0x08;
const LEFT_TROUSERS: u8 = 0x10;
const RIGHT_TROUSERS: u8 = 0x20;
const HAT: u8 = 0x40;
pub const ALL: u8 = 0x7f;

/// Whether the right and the left sleeve are on.
pub fn sleeves(layers: u8) -> [bool; 2] {
    [RIGHT_SLEEVE, LEFT_SLEEVE].map(|sleeve| layers & sleeve != 0)
}

/// The boxes of `part` that are drawn: the second one of a player's part is its outer layer.
pub(super) fn shown_cubes(model: &str, part: &MobPart, layers: u8) -> &'static [Cube] {
    let worn = matches!(
        model,
        "minecraft:player" | "minecraft:player_slim" | "minecraft:mannequin"
    );
    let layer = match part.name {
        "head" => HAT,
        "body" => JACKET,
        "left_arm" => LEFT_SLEEVE,
        "right_arm" => RIGHT_SLEEVE,
        "left_leg" => LEFT_TROUSERS,
        "right_leg" => RIGHT_TROUSERS,
        _ => return part.cubes,
    };
    match part.cubes {
        [skin, _] if worn && layers & layer == 0 => std::slice::from_ref(skin),
        cubes => cubes,
    }
}

#[cfg(test)]
mod tests {
    use super::super::mob_models::{MobPose, mob_model};
    use super::*;

    /// How many sides are drawn of each part.
    fn sides(model: &str, layers: u8) -> Vec<(&'static str, usize)> {
        let pose = MobPose {
            layers,
            ..MobPose::default()
        };
        let quads = mob_model(model).unwrap().quads(&pose);
        let of = |part| (part, quads.iter().filter(|quad| quad.part == part).count());
        [
            "head",
            "body",
            "left_arm",
            "right_arm",
            "left_leg",
            "right_leg",
        ]
        .map(of)
        .to_vec()
    }

    #[test]
    fn every_bit_shows_its_own_layer() {
        for model in [
            "minecraft:player",
            "minecraft:player_slim",
            "minecraft:mannequin",
        ] {
            for (part, layer) in [
                ("head", 0x40),
                ("body", 0x02),
                ("left_arm", 0x04),
                ("right_arm", 0x08),
                ("left_leg", 0x10),
                ("right_leg", 0x20),
            ] {
                for (name, count) in sides(model, layer) {
                    assert_eq!(
                        count,
                        if name == part { 12 } else { 6 },
                        "{model} {part} {name}"
                    );
                }
            }
            assert!(sides(model, ALL).iter().all(|(_, count)| *count == 12));
            assert!(sides(model, CAPE).iter().all(|(_, count)| *count == 6));
        }
    }

    /// A zombie's hat is no layer of a skin.
    #[test]
    fn other_models_keep_all_their_boxes() {
        for model in ["minecraft:zombie", "minecraft:drowned", "minecraft:piglin"] {
            let model = mob_model(model).unwrap();
            for part in model.parts {
                assert_eq!(shown_cubes(model.name, part, 0).len(), part.cubes.len());
            }
        }
    }

    #[test]
    fn the_sleeves_are_those_of_the_right_and_the_left_arm() {
        assert_eq!(sleeves(0x08), [true, false]);
        assert_eq!(sleeves(0x04), [false, true]);
    }
}
