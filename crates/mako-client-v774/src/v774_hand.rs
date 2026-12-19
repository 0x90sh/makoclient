//! The first-person hand of the 1.21.11 client: the right arm of the player
//! skin, or the held item, at the vanilla hand position with the six-tick
//! swing.

use std::collections::HashMap;

use glam::Mat4;
use mako_assets::{HELD_ATLAS, HeldSprite};
use mako_render::first_person::{Bobbing, HandPose};
use mako_render::player_model::{ArmPose, PartKind};
use mako_render::v774::hand::{arm_part_quads, arm_quads, display_matrix, held_quads};
use mako_render::v774::{EntityMeshV774, MobQuad};
use mako_world::SkinModel;

const TICK_SECONDS: f32 = 0.05;
const SWING_SECONDS: f32 = 6.0 * TICK_SECONDS;
/// A swing may restart once it is half over.
const RESTART_SECONDS: f32 = SWING_SECONDS / 2.0;

/// The attack and use swing: progress 0 to 1 over six ticks.
#[derive(Debug, Default)]
pub struct Swing {
    elapsed: Option<f32>,
}

impl Swing {
    pub fn trigger(&mut self) {
        if self.elapsed.is_none_or(|t| t >= RESTART_SECONDS) {
            self.elapsed = Some(0.0);
        }
    }

    pub fn advance(&mut self, dt: f32) {
        if let Some(elapsed) = &mut self.elapsed {
            *elapsed += dt;
            if *elapsed >= SWING_SECONDS {
                self.elapsed = None;
            }
        }
    }

    pub fn progress(&self) -> f32 {
        self.elapsed
            .map_or(0.0, |t| (t / SWING_SECONDS).clamp(0.0, 1.0))
    }
}

/// What the hand needs to know each frame.
pub struct HandScene<'a> {
    pub item: Option<&'a str>,
    pub skin: (u16, SkinModel),
    pub brightness: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub bobbing: Bobbing,
    /// How far the hand is lowered by the equip dip, 0 to 1.
    pub lowered: f32,
    /// View angle minus lagging angle in degrees: pitch, yaw.
    pub sway: [f32; 2],
}

/// A texture the renderer has to write into the entity sheet.
pub struct HandUpload {
    pub slot: u16,
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct Hand {
    swing: Swing,
    baked: HashMap<String, Option<HeldSprite>>,
    uploaded: Option<String>,
    quads: Vec<MobQuad>,
}

impl Hand {
    pub fn swing(&mut self) {
        self.swing.trigger();
    }

    pub fn advance(&mut self, dt: f32) {
        self.swing.advance(dt);
    }

    /// Fills `mesh` with the arms that hold a map and returns the matrix of the map's own
    /// space (128 pixels, y up, z toward the viewer). `two_handed` is a map held with both
    /// hands (nothing in the off hand).
    pub fn fill_map(
        &mut self,
        scene: &HandScene<'_>,
        two_handed: bool,
        mesh: &mut EntityMeshV774,
    ) -> Mat4 {
        mesh.clear();
        self.quads.clear();
        let pose = HandPose {
            swing: self.swing.progress(),
            pitch: scene.pitch,
            bobbing: scene.bobbing,
            lowered: scene.lowered,
            sway: scene.sway,
            ..HandPose::default()
        };
        let light = pose.light(scene.yaw);
        let (slot, model) = scene.skin;
        if !two_handed {
            arm_quads(pose.arm(), model, true, light, &mut self.quads);
            mesh.push(&self.quads, false, slot, [64, 64], scene.brightness, false);
            return pose.map_one_handed();
        }
        let arms = pose.map_arms();
        arm_part_quads(
            arms.right,
            model,
            PartKind::RightArm,
            ArmPose::Holding,
            true,
            light,
            &mut self.quads,
        );
        arm_part_quads(
            arms.left,
            model,
            PartKind::LeftArm,
            ArmPose::Holding,
            true,
            light,
            &mut self.quads,
        );
        mesh.push(&self.quads, false, slot, [64, 64], scene.brightness, false);
        pose.map()
    }

    /// Fills `mesh` with the hand and returns the held item atlas when it
    /// has to be (re)written. `bake` loads an item the first time it is held.
    /// Forgets the baked held items, so a resource reload bakes them again.
    pub fn forget_items(&mut self) {
        self.baked.clear();
    }

    pub fn fill(
        &mut self,
        scene: &HandScene<'_>,
        held_slot: u16,
        bake: impl FnOnce(&str) -> Option<HeldSprite>,
        mesh: &mut EntityMeshV774,
    ) -> Option<HandUpload> {
        mesh.clear();
        self.quads.clear();
        let pose = HandPose {
            swing: self.swing.progress(),
            pitch: scene.pitch,
            bobbing: scene.bobbing,
            lowered: scene.lowered,
            sway: scene.sway,
            ..HandPose::default()
        };
        let light = pose.light(scene.yaw);
        let item = scene.item.filter(|name| !name.is_empty());
        if let Some(name) = item
            && !self.baked.contains_key(name)
        {
            self.baked.insert(name.to_string(), bake(name));
        }
        let sprite = item
            .and_then(|name| self.baked.get(name))
            .and_then(Option::as_ref);
        let Some(sprite) = sprite else {
            let (slot, model) = scene.skin;
            arm_quads(pose.arm(), model, true, light, &mut self.quads);
            mesh.push(&self.quads, false, slot, [64, 64], scene.brightness, false);
            return None;
        };
        let matrix: Mat4 = pose.item_modern() * display_matrix(&sprite.model.first_person);
        held_quads(
            matrix,
            &sprite.model,
            HELD_ATLAS as f32,
            light,
            &mut self.quads,
        );
        mesh.push(
            &self.quads,
            false,
            held_slot,
            [HELD_ATLAS; 2],
            scene.brightness,
            false,
        );
        let name = item?;
        if self.uploaded.as_deref() == Some(name) {
            return None;
        }
        self.uploaded = Some(name.to_string());
        Some(HandUpload {
            slot: held_slot,
            size: [sprite.atlas.width, sprite.atlas.height],
            rgba: sprite.atlas.rgba.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use mako_assets::{HeldModel, HeldQuad, Image, ItemDisplay};

    use super::*;

    fn sprite() -> HeldSprite {
        HeldSprite {
            model: HeldModel {
                quads: vec![HeldQuad {
                    corners: [
                        [0.0, 1.0, 0.5],
                        [1.0, 1.0, 0.5],
                        [1.0, 0.0, 0.5],
                        [0.0, 0.0, 0.5],
                    ],
                    uv: [[1.0, 1.0], [17.0, 1.0], [17.0, 17.0], [1.0, 17.0]],
                    normal: [0.0, 0.0, 1.0],
                    tint: 255,
                }],
                block: false,
                frame_turned: false,
                third_person: ItemDisplay::default(),
                first_person: ItemDisplay::default(),
            },
            atlas: Image {
                width: HELD_ATLAS,
                height: HELD_ATLAS,
                rgba: vec![255; (HELD_ATLAS * HELD_ATLAS * 4) as usize],
            },
        }
    }

    fn scene(item: Option<&str>) -> HandScene<'_> {
        HandScene {
            item,
            skin: (3, SkinModel::Classic),
            brightness: 1.0,
            yaw: 0.0,
            pitch: 0.0,
            bobbing: Bobbing::default(),
            lowered: 0.0,
            sway: [0.0; 2],
        }
    }

    #[test]
    fn a_swing_runs_six_ticks_and_ends() {
        let mut swing = Swing::default();
        assert_eq!(swing.progress(), 0.0);
        swing.trigger();
        swing.advance(0.15);
        assert!((swing.progress() - 0.5).abs() < 1e-5);
        swing.advance(0.14);
        assert!(swing.progress() < 1.0 && swing.progress() > 0.9);
        swing.advance(0.02);
        assert_eq!(swing.progress(), 0.0);
    }

    #[test]
    fn a_swing_restarts_only_after_its_half() {
        let mut swing = Swing::default();
        swing.trigger();
        swing.advance(0.1);
        swing.trigger();
        assert!((swing.progress() - 0.1 / SWING_SECONDS).abs() < 1e-5);
        swing.advance(0.06);
        swing.trigger();
        assert_eq!(swing.progress(), 0.0);
    }

    #[test]
    fn an_empty_hand_draws_the_arm_with_its_sleeve() {
        let mut hand = Hand::default();
        let mut mesh = EntityMeshV774::default();
        let upload = hand.fill(&scene(None), 60, |_| panic!("nothing to bake"), &mut mesh);
        assert!(upload.is_none());
        assert_eq!(mesh.quad_count(), 12);
    }

    #[test]
    fn a_held_item_replaces_the_arm_and_uploads_its_atlas_once() {
        let mut hand = Hand::default();
        let mut mesh = EntityMeshV774::default();
        let upload = hand
            .fill(
                &scene(Some("minecraft:stick")),
                60,
                |_| Some(sprite()),
                &mut mesh,
            )
            .expect("first upload");
        assert_eq!(upload.slot, 60);
        assert_eq!(upload.size, [HELD_ATLAS; 2]);
        assert_eq!(mesh.quad_count(), 1);
        let again = hand.fill(
            &scene(Some("minecraft:stick")),
            60,
            |_| panic!("cached"),
            &mut mesh,
        );
        assert!(again.is_none());
        assert_eq!(mesh.quad_count(), 1);
    }

    #[test]
    fn an_item_without_a_model_falls_back_to_the_arm() {
        let mut hand = Hand::default();
        let mut mesh = EntityMeshV774::default();
        hand.fill(&scene(Some("minecraft:chest")), 60, |_| None, &mut mesh);
        assert_eq!(mesh.quad_count(), 12);
    }

    #[test]
    fn a_new_held_item_bakes_once_and_reuploads_when_swapped_back() {
        let mut hand = Hand::default();
        let mut mesh = EntityMeshV774::default();
        let mut bakes = 0;
        for item in [
            "minecraft:stick",
            "minecraft:bow",
            "minecraft:stick",
            "minecraft:stick",
        ] {
            hand.fill(
                &scene(Some(item)),
                60,
                |_| {
                    bakes += 1;
                    Some(sprite())
                },
                &mut mesh,
            );
        }
        assert_eq!(bakes, 2);
    }

    #[test]
    fn a_skin_change_neither_bakes_nor_uploads_the_held_item() {
        let mut hand = Hand::default();
        let mut mesh = EntityMeshV774::default();
        hand.fill(
            &scene(Some("minecraft:stick")),
            60,
            |_| Some(sprite()),
            &mut mesh,
        );
        let mut other = scene(Some("minecraft:stick"));
        other.skin = (9, SkinModel::Slim);
        let again = hand.fill(&other, 60, |_| panic!("cached"), &mut mesh);
        assert!(again.is_none());
        // Without an item the new skin slot is used and nothing is baked.
        let mut bare = scene(None);
        bare.skin = (9, SkinModel::Slim);
        assert!(
            hand.fill(&bare, 60, |_| panic!("nothing"), &mut mesh)
                .is_none()
        );
        assert_eq!(mesh.quad_count(), 12);
    }
}
