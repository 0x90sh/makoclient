//! Arrows and bee stings that stick in a player's body. The real client gives each a random spot
//! that hangs only on the entity's number, so it is the same for everyone who looks. Read off the
//! matrices it drew 99 arrows and 38 stings with (`1.21.11-shots-stuck`, oracle run 52144153204):
//! each takes a part of the body, a spot in that part's box and points at the middle of the box,
//! a sting from one of its faces or middle planes. The numbers are those of `java.util.Random`
//! with the entity's number as the seed, in this order.

use std::f32::consts::FRAC_PI_2;

use glam::{Mat4, Vec3};
use mako_world_v774::position::JavaRandom;

use super::mob_models::{MobModel, MobQuad};
use super::projectiles::{arrow_quads, plane};

/// The side of `bee_stinger.png`.
pub const STING_TEX_SIZE: [u32; 2] = [16, 16];

/// More arrows or stings than this are not drawn: a server may claim any number.
const MOST: i32 = 256;

const PARTS: [&str; 6] = [
    "head",
    "body",
    "left_arm",
    "right_arm",
    "left_leg",
    "right_leg",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stuck {
    Arrow,
    Sting,
}

/// Where each of the `count` arrows or stings of entity `id` is: matrices whose x axis runs along
/// the shaft into the body. `mats` are the part matrices of the player `model`.
pub fn stuck_matrices(
    kind: Stuck,
    count: i32,
    id: i32,
    model: &MobModel,
    mats: &[Mat4],
) -> impl Iterator<Item = Mat4> {
    let mut random = JavaRandom::new(i64::from(id));
    (0..count.clamp(0, MOST)).filter_map(move |_| {
        let part = PARTS[random.next_int(PARTS.len() as i32) as usize];
        // Every part has one box to choose from.
        random.next_int(1);
        let mut at = Vec3::from_array(std::array::from_fn(|_| random.next_float()));
        if kind == Stuck::Sting {
            let side = &mut at[random.next_int(3) as usize];
            *side = if *side > 0.5 { 1.0 } else { 0.5 };
        }
        let part = model.part_index(part)?;
        let cube = model.parts.get(part)?.cubes.first()?;
        let place = Vec3::from(cube.origin) + at * Vec3::from(cube.size);
        let into = (Vec3::splat(0.5) - at).normalize_or_zero();
        Some(
            *mats.get(part)?
                * Mat4::from_translation(place / 16.0)
                * Mat4::from_rotation_y((-into.z).atan2(into.x))
                * Mat4::from_rotation_z(into.y.clamp(-1.0, 1.0).asin()),
        )
    })
}

/// Pushes an arrow, the one that flies, or a sting. Clears `out` first.
pub fn stuck_quads(kind: Stuck, matrix: Mat4, out: &mut Vec<MobQuad>) {
    if kind == Stuck::Arrow {
        // The flying arrow points along z.
        arrow_quads(Vec3::ZERO, matrix * Mat4::from_rotation_y(FRAC_PI_2), out);
        return;
    }
    out.clear();
    for turn in [FRAC_PI_2 * 0.5, FRAC_PI_2 * 1.5] {
        let corners = [(-1.0, 0.5), (1.0, 0.5), (1.0, -0.5), (-1.0, -0.5)];
        plane(
            out,
            matrix * Mat4::from_rotation_x(turn),
            corners.map(|(x, y)| Vec3::new(x, y, 0.0) / 16.0),
            [0.0, 0.0, 2.0, 1.0].map(|texel| texel * 2.0),
            [0.0, 0.0, 2.0, 1.0].map(|texel| texel * 2.0),
        );
    }
}

#[cfg(test)]
mod tests {
    use glam::{EulerRot, Quat};
    use serde_json::Value;

    use super::*;
    use crate::v774::mob_models::{MAX_PARTS, mob_model};

    fn numbers<const N: usize>(value: &Value) -> [f32; N] {
        let mut out = [0.0; N];
        for (cell, value) in out.iter_mut().zip(value.as_array().unwrap()) {
            *cell = value.as_f64().unwrap() as f32;
        }
        out
    }

    /// Every arrow and sting the real client drew in seven and six slim mannequins is where ours is.
    #[test]
    fn arrows_and_stings_stick_where_the_real_ones_do() {
        let trace: Value = serde_json::from_str(include_str!(
            "../../../mako-difftest/traces/1.21.11-shots-stuck/arrows.json"
        ))
        .unwrap();
        let model = mob_model("minecraft:player_slim").unwrap();
        let tick = &trace["ticks"].as_array().unwrap()[38];
        let submitted = tick["submitted"].as_array().unwrap();
        for (kind, name, counts) in [
            (
                Stuck::Arrow,
                "ArrowModel",
                [1, 2, 3, 5, 20, 1, 1].as_slice(),
            ),
            (
                Stuck::Sting,
                "BeeStingerModel",
                [1, 2, 3, 5, 1, 1].as_slice(),
            ),
        ] {
            let real: Vec<Mat4> = submitted
                .iter()
                .filter(|item| item["model"] == name)
                .map(|item| Mat4::from_cols_array(&numbers(&item["matrix"])))
                .collect();
            assert!(!real.is_empty());
            let first = if kind == Stuck::Arrow { 705 } else { 712 };
            for (id, &count) in (first..).zip(counts) {
                let frames = tick["models"].as_array().unwrap().iter();
                for frame in frames.filter(|frame| frame["id"] == id) {
                    let whole = Mat4::from_cols_array(&numbers(&frame["matrix"]));
                    let mut mats = [Mat4::IDENTITY; MAX_PARTS];
                    for name in PARTS {
                        let [x, y, z, rx, ry, rz] = numbers(&frame["parts"][name]);
                        mats[model.part_index(name).unwrap()] = whole
                            * Mat4::from_rotation_translation(
                                Quat::from_euler(EulerRot::ZYX, rz, ry, rx),
                                Vec3::new(x, y, z) / 16.0,
                            );
                    }
                    let ours: Vec<Mat4> = stuck_matrices(kind, count, id, model, &mats).collect();
                    assert_eq!(ours.len(), count as usize);
                    for ours in ours {
                        let near = |real: &Mat4| {
                            let cells = real.to_cols_array().into_iter().zip(ours.to_cols_array());
                            cells.fold(0.0, |most: f32, (a, b)| most.max((a - b).abs())) < 2e-3
                        };
                        assert!(real.iter().any(near), "{name} of {id}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_server_may_claim_any_number_of_arrows() {
        let model = mob_model("minecraft:player").unwrap();
        let mats = [Mat4::IDENTITY; MAX_PARTS];
        let stuck = |count| stuck_matrices(Stuck::Arrow, count, 1, model, &mats).count();
        assert_eq!((stuck(-5), stuck(i32::MAX)), (0, MOST as usize));
    }
}
