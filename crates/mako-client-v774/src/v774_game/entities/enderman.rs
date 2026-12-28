//! An enderman that has been looked at: its head goes up while its jaw stays, and it trembles on the
//! spot (`1.21.11-shots-angry-enderman`, oracle runs 52324079553 and 52324085794).

use std::f32::consts::TAU;

use glam::Vec3;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::MobQuad;
use mako_world_v774::Entity;
use mako_world_v774::position::JavaRandom;

const META_ANGRY: u8 = 17;
/// How widely the places of an angry one spread along x and z, in blocks: 0.0199 and 0.0202 over 4,198
/// recorded frames, spread normally and new in every frame.
const SPREAD: f32 = 0.02;

pub fn is_angry(name: &str, entity: &Entity) -> bool {
    name == "minecraft:enderman"
        && entity.metadata.get(&META_ANGRY) == Some(&EntityDataValue::Boolean(true))
}

/// Whose glowing eyes are seen from outside only (`1.21.11-model-mobs/a7_eyes_from_behind`, oracle run
/// 52332494252: invisible ones from behind). Those of a breeze show from behind, too; a phantom was hidden by its
/// flames there, a creaking slept.
pub const HIDDEN_FROM_BEHIND: [&str; 3] = [
    "minecraft:spider",
    "minecraft:cave_spider",
    "minecraft:enderman",
];

/// The sides of the glowing layer that `eye` sees from outside. Under the raised head of an angry enderman the
/// inner side of its face shows, and there the eyes are plain white: only the body's own texture (`ea_near` and
/// `ea_look`).
pub fn outer_sides(quads: &[MobQuad], eye: Vec3, out: &mut Vec<MobQuad>) {
    out.clear();
    let outside = |quad: &&MobQuad| quad.normal.dot(eye - quad.corners[0]) > 0.0;
    out.extend(quads.iter().filter(outside));
}

pub struct Tremble(JavaRandom);

impl Default for Tremble {
    fn default() -> Self {
        Self(JavaRandom::new(0))
    }
}

impl Tremble {
    /// How far a body is off its place in one frame.
    pub fn next(&mut self) -> Vec3 {
        // Two normally spread numbers out of two even ones, after Box and Muller.
        let (even, turn) = (1.0 - self.0.next_float(), self.0.next_float());
        let far = SPREAD * (-2.0 * even.ln()).sqrt();
        let (sin, cos) = (turn * TAU).sin_cos();
        Vec3::new(far * cos, 0.0, far * sin)
    }
}

#[cfg(test)]
mod tests {
    use mako_render::v774::{MobPose, mob_model};

    use super::*;

    #[test]
    fn its_eyes_glow_only_on_the_outside_of_its_face() {
        let pose = MobPose {
            raises_head: true,
            ..MobPose::default()
        };
        let quads = mob_model("minecraft:enderman").unwrap().quads(&pose);
        let faces = |eye| {
            let mut out = Vec::new();
            outer_sides(&quads, eye, &mut out);
            let head = out.iter().filter(|quad| quad.part == "head");
            head.map(|quad| quad.normal.round()).collect::<Vec<_>>()
        };
        let (front, back) = (Vec3::new(0.0, 2.0, 5.0), Vec3::new(0.0, 2.0, -5.0));
        let face = faces(front);
        assert!(
            face.contains(&Vec3::Z) && !face.contains(&Vec3::NEG_Z),
            "{face:?}"
        );
        let nape = faces(back);
        assert!(
            nape.contains(&Vec3::NEG_Z) && !nape.contains(&Vec3::Z),
            "{nape:?}"
        );
    }

    #[test]
    fn the_places_spread_like_the_recorded_ones() {
        let mut tremble = Tremble::default();
        let places: Vec<Vec3> = (0..4_198).map(|_| tremble.next()).collect();
        assert!(places.iter().all(|place| place.y == 0.0));
        for axis in [0, 2] {
            let along = || places.iter().map(|place| place[axis]);
            let spread = (along().map(|a| a * a).sum::<f32>() / 4_198.0).sqrt();
            assert!((spread - 0.02).abs() < 0.001, "{spread}");
            // Within one, two and three spreads: 0.683, 0.951 and 0.997 in the recording.
            for (reach, share) in [(1.0, 0.683), (2.0, 0.951), (3.0, 0.997)] {
                let within = along().filter(|a| a.abs() < reach * SPREAD).count();
                let ours = within as f32 / 4_198.0;
                assert!((ours - share).abs() < 0.02, "{reach}: {ours}");
            }
            assert!(along().all(|a| a.abs() < 0.12));
        }
    }
}
