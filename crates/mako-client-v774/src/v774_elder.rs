//! The elder guardian that swims past the camera (the mining fatigue curse): a see-through model
//! fixed to the view for 30 ticks. The server sends it as game event 10 or as the
//! `elder_guardian` particle.
//!
//! Where it is was fitted to real frames of it at 3, 8, 15, 22 and 27 ticks (Oracle run
//! 51070278880): the model (eye towards the player) 3.28 blocks ahead and 0.76 below the eye,
//! swung about the eye's side to side axis from 60 degrees up to 90 degrees down. It follows the
//! view and is drawn over the world. Its alpha is from the behaviour spec.

use glam::{Mat3, Vec3};
use mako_render::v774::EntityMeshV774;
use mako_render::v774::mob_models::{MOB_MODELS, MobPose, MobQuad, mob_model};

use crate::v774_game::entities::mob_base_slot;

/// How long one passes, in ticks.
pub const TICKS: u32 = 30;

const NAME: &str = "minecraft:elder_guardian";
const AHEAD: f32 = 3.28;
const BELOW: f32 = 0.76;
/// The model's middle above its feet, from which its spikes point out.
const MIDDLE: Vec3 = Vec3::new(0.0, 1.032, 0.0);
/// How much further out than on the swimming mob the spikes stand, in blocks: the ones on the
/// top and bottom edges to the sides, those to the front and back, and the middle ones (fitted to
/// the same frames).
const SPIKES: [f32; 3] = [-0.6, 0.244, 0.487];

#[derive(Default)]
pub struct Curse {
    /// The model in view space before its swing, built the first time one passes.
    model: Vec<MobQuad>,
    turned: Vec<MobQuad>,
}

/// The swing about the view's x axis, radians, `t` of the way through.
fn swing(t: f32) -> f32 {
    (60.0 - 150.0 * t).to_radians()
}

fn alpha(t: f32) -> f32 {
    0.05 + 0.5 * (std::f32::consts::PI * t).sin()
}

fn build() -> Vec<MobQuad> {
    let Some(model) = mob_model(NAME) else {
        return Vec::new();
    };
    let pose = MobPose {
        on_ground: true,
        ..MobPose::default()
    };
    let mut quads = model.quads(&pose);
    let middle = |quads: &[MobQuad], part: &str| {
        let corners = quads
            .iter()
            .filter(|q| q.part == part)
            .flat_map(|q| q.corners);
        let (sum, count) = corners.fold((Vec3::ZERO, 0.0), |(s, n), c| (s + c, n + 1.0));
        sum / f32::max(count, 1.0)
    };
    let pushes: Vec<Vec3> = quads
        .iter()
        .map(|quad| {
            let number = quad.part.strip_prefix("spike");
            let Some(number) = number.and_then(|n| n.parse::<usize>().ok()) else {
                return Vec3::ZERO;
            };
            let out = (middle(&quads, quad.part) - MIDDLE).normalize_or_zero();
            out * SPIKES[(number / 4).min(2)]
        })
        .collect();
    for (quad, push) in quads.iter_mut().zip(pushes) {
        for corner in &mut quad.corners {
            *corner += push + Vec3::new(0.0, -BELOW, -AHEAD);
        }
    }
    quads
}

impl Curse {
    /// Adds the passing guardian, `age` ticks old, to the hand's mesh (view space).
    pub fn draw(&mut self, age: f32, mesh: &mut EntityMeshV774) {
        let t = age / TICKS as f32;
        if !(0.0..1.0).contains(&t) {
            return;
        }
        let Some(index) = MOB_MODELS.iter().position(|m| m.name == NAME) else {
            return;
        };
        if self.model.is_empty() {
            self.model = build();
        }
        let turn = Mat3::from_rotation_x(swing(t));
        self.turned.clear();
        self.turned.extend(self.model.iter().map(|quad| MobQuad {
            corners: quad.corners.map(|c| turn * c),
            ..*quad
        }));
        mesh.set_light_tint(None);
        mesh.push_alpha(
            &self.turned,
            false,
            mob_base_slot(index),
            MOB_MODELS[index].tex_size,
            1.0,
            false,
            [1.0; 3],
            alpha(t),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_swings_from_above_to_below_while_it_shows_and_fades() {
        assert!((swing(0.0) - 60.0f32.to_radians()).abs() < 1e-6);
        assert!((swing(1.0) + 90.0f32.to_radians()).abs() < 1e-6);
        assert!((alpha(0.5) - 0.55).abs() < 1e-6);
        assert!((alpha(0.0) - 0.05).abs() < 1e-6);
    }

    #[test]
    fn it_is_drawn_only_for_its_thirty_ticks() {
        let mut curse = Curse::default();
        let mut mesh = EntityMeshV774::default();
        curse.draw(30.0, &mut mesh);
        assert!(mesh.is_empty());
        curse.draw(15.0, &mut mesh);
        assert!(!mesh.is_empty());
    }
}
