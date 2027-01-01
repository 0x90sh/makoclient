use glam::{Mat4, Vec2, Vec3};

use super::mob_models::MobQuad;
use crate::player_model::{CAPE_BOX, CAPE_SEGMENTS, CapeSwing, PIXEL, wavy_cape};

const STRIP: f32 = CAPE_BOX.size.y * PIXEL / CAPE_SEGMENTS as f32;

fn rows(back: f32, age: f32, speed: f32) -> [Mat4; CAPE_SEGMENTS + 1] {
    let lift = CapeSwing::REST.lift + back.to_degrees();
    let hung = [CapeSwing { lift, side: 0.0 }; CAPE_SEGMENTS];
    let bends = wavy_cape(&hung, age, speed).map(|s| (lift - s.lift).to_radians());
    let step = Vec3::new(0.0, STRIP, 0.0);
    let mut at = Vec3::ZERO;
    std::array::from_fn(|row| {
        let above = bends[row.saturating_sub(1)];
        let below = bends[row.min(CAPE_SEGMENTS - 1)];
        let m = Mat4::from_translation(at) * Mat4::from_rotation_x((above + below) / 2.0);
        at += Mat4::from_rotation_x(below).transform_vector3(step);
        m
    })
}

/// Cuts the quads of a cape that hangs on `hang` into strips and ripples them; `back` is how far
/// the cape already swings beyond its rest, in radians.
pub fn wave_cape(quads: &mut Vec<MobQuad>, hang: Mat4, back: f32, age: f32, speed: f32) {
    if speed <= 0.0 {
        return;
    }
    let rows = rows(back, age, speed);
    let into = hang.inverse();
    let flat = quads.len();
    for index in 0..flat {
        let quad = quads[index];
        let local = quad.corners.map(|corner| into.transform_point3(corner));
        let normal = into.transform_vector3(quad.normal).normalize_or_zero();
        let upright = (local[3].y - local[0].y).abs() > STRIP / 2.0;
        let strips = if upright { CAPE_SEGMENTS } else { 1 };
        for strip in 0..strips {
            let end = ((local[0].y / STRIP).round().max(0.0) as usize).min(CAPE_SEGMENTS);
            let edge = |top: usize, hem: usize, row: usize| {
                let t = row as f32 / CAPE_SEGMENTS as f32;
                let uv = Vec2::from(quad.uvs[top]).lerp(Vec2::from(quad.uvs[hem]), t);
                (local[top].lerp(local[hem], t), uv.to_array(), row)
            };
            let points = if upright {
                [
                    edge(0, 3, strip),
                    edge(1, 2, strip),
                    edge(1, 2, strip + 1),
                    edge(0, 3, strip + 1),
                ]
            } else {
                std::array::from_fn(|i| (local[i], quad.uvs[i], end))
            };
            let bend = rows[points[0].2];
            quads.push(MobQuad {
                corners: points.map(|(at, _, row)| {
                    let bent = rows[row].transform_point3(Vec3::new(at.x, 0.0, at.z));
                    hang.transform_point3(bent)
                }),
                uvs: points.map(|(_, uv, _)| uv),
                normal: hang
                    .transform_vector3(bend.transform_vector3(normal))
                    .normalize_or_zero(),
                ..quad
            });
        }
    }
    quads.drain(..flat);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::v774::mob_models::{MAX_PARTS, MobPose, mob_model};

    fn cape(back: f32) -> (Vec<MobQuad>, Mat4) {
        let pose = MobPose {
            accessories: 1,
            cape: [back, 0.0],
            ..MobPose::default()
        };
        let model = mob_model("minecraft:player").unwrap();
        let mut quads = Vec::new();
        let mut mats = [Mat4::IDENTITY; MAX_PARTS];
        model.quads_and_parts(&pose, &mut quads, &mut mats);
        quads.retain(|quad| quad.part == "cloak");
        (quads, mats[model.part_index("cloak").unwrap()])
    }

    #[test]
    fn a_standing_wearers_cape_is_left_as_it_is() {
        let (plain, hang) = cape(0.0);
        let mut quads = plain.clone();
        wave_cape(&mut quads, hang, 0.0, 12.0, 0.0);
        assert_eq!(quads, plain);
    }

    #[test]
    fn a_waving_cape_is_cut_into_strips_that_stay_in_one_piece() {
        let (plain, hang) = cape(0.5);
        let mut quads = plain.clone();
        wave_cape(&mut quads, hang, 0.5, 3.0, 1.0);
        assert_eq!(quads.len(), 4 * CAPE_SEGMENTS + 2);
        for (face, flat) in quads.chunks(CAPE_SEGMENTS).zip(&plain).take(4) {
            assert_eq!(face[0].uvs[0], flat.uvs[0]);
            assert_eq!(face[CAPE_SEGMENTS - 1].uvs[3], flat.uvs[3]);
            for pair in face.windows(2) {
                assert!(pair[0].corners[3].abs_diff_eq(pair[1].corners[0], 1e-5));
                assert!(pair[0].corners[2].abs_diff_eq(pair[1].corners[1], 1e-5));
                assert_eq!(pair[0].uvs[3], pair[1].uvs[0]);
            }
        }
    }

    #[test]
    fn the_hem_waves_behind_and_back_by_the_same_angle() {
        let angle = |quad: &MobQuad| {
            let down = quad.corners[3] - quad.corners[0];
            (-down.z).atan2(-down.y).to_degrees()
        };
        let (plain, hang) = cape(0.5);
        for (age, turn) in [(15.451, 22.0), (20.687, -22.0)] {
            let mut quads = plain.clone();
            wave_cape(&mut quads, hang, 0.5, age, 1.0);
            let hem = &quads[2 * CAPE_SEGMENTS - 1];
            let moved = angle(hem) - angle(&plain[1]);
            assert!((moved - turn).abs() < 0.1, "{moved} {turn}");
        }
    }
}
