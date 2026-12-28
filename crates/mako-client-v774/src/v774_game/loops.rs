//! Tells the loops of `v774_loop_sounds` what goes on around the player.

use super::*;
use crate::v774_event_sounds::of_event;
use crate::v774_loop_sounds::{Around, column_at};
use crate::v774_mob_sounds::{GUARDIAN_ATTACK, Scene, Seat};

impl Game {
    /// The biome the eyes are in.
    pub(super) fn eye_biome(&self) -> Option<i32> {
        let [x, y, z] = self.local.eye().to_array().map(|v| v.floor() as i32);
        let dimension = self.world.dimension;
        let top = dimension.min_y + dimension.height as i32 - 1;
        let y = y.clamp(dimension.min_y, top);
        self.world.biome(x, y, z).map(|id| id as i32)
    }

    pub(super) fn tick_loops(&mut self) {
        let portal = self.local.take_portal_began();
        if !self.local.is_positioned() || self.worlds.is_some() {
            self.loops.clear();
            self.mob_sounds.clear();
            return;
        }
        let registries = &self.world.registries;
        let biome = self.eye_biome().and_then(|id| registries.biome_info(id));
        let dimension = registries.dimension_attributes(self.dimension_type);
        let ambience = biome
            .and_then(|biome| biome.attributes.ambience.as_ref())
            .or_else(|| dimension.and_then(|attributes| attributes.ambience.as_ref()));
        let player = self.local.physics();
        let feet = player.position;
        let bounds = player.aabb();
        let collider =
            WorldCollider::new(&self.world, &self.assets.registry).with_table(&self.assets.physics);
        let around = Around {
            world: &self.world,
            feet,
            eye: [feet[0], feet[1] + f64::from(player.eye_height()), feet[2]],
            under_water: self.local.eyes_in_water(),
            gliding: player
                .fall_flying
                .then(|| DVec3::from_array(player.velocity).length()),
            column: column_at(&collider, feet, bounds.max_y - bounds.min_y),
            portal,
            vehicle: self.local.vehicle_id(),
            ambience,
        };
        let eye = around.eye;
        self.loops.tick(&around, &mut self.sounds);
        let scene = Scene {
            world: &self.world,
            motions: &self.entities.motions,
            registry: &self.assets.registry,
            world_age: self.game_ticks as i64,
            ear: eye,
            seat: self.local.vehicle_id().map(|vehicle| Seat {
                vehicle,
                steered: self.local.steered_motion(),
            }),
        };
        self.mob_sounds.tick(&scene, &mut self.sounds);
        let burst = self
            .air_bar
            .tick(self.local.air_supply(), self.local.eyes_in_water());
        if let Some((volume, pitch)) = burst {
            self.sounds
                .play_player("ui.hud.bubble_pop", feet, volume, pitch);
        }
    }

    pub(super) fn sound_of_event(&mut self, entity: i32, status: i8) {
        let Some(at) = self.sound_position(entity) else {
            return;
        };
        let kind = self.world.entities.get(entity).map(|entity| entity.kind);
        let name = kind
            .and_then(|kind| self.world.registries.entity_type_name(kind))
            .map(|name| name.trim_start_matches("minecraft:"));
        if status == GUARDIAN_ATTACK && name.is_some_and(|name| name.ends_with("guardian")) {
            self.mob_sounds.attack(entity, at, &self.sounds);
        }
        let roll = self.sounds.roll();
        if let Some(noise) = of_event(name, status, at, roll) {
            self.sounds.play_noise(&noise);
        }
    }
}
