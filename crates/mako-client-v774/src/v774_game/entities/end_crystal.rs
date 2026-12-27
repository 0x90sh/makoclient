//! Drawing end crystals: what the entity's data says and where the textures lie.

use glam::{DVec3, Vec3};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::{
    BEAM_CELL_SIZE, BEAM_TEXTURE, BeamVertex, CRYSTAL_TEX_SIZE, CRYSTAL_TEXTURE, EntityMeshV774,
    MobQuad, beam_end, beam_triangles, centre_height, crystal_quads,
};
use mako_world_v774::entities::Entity;
use mako_world_v774::sizes::entity_size;

use super::{DRAGON, END_CRYSTAL, EntitiesV774Client, EntityScene};

/// Entity data index of the block the beam goes to.
const BEAM_TARGET: u8 = 8;
/// Entity data index of whether the base plate is drawn; it is when the server says nothing.
const SHOW_BOTTOM: u8 = 9;

/// The texture cell of the crystal, the first after the armour trims.
pub fn crystal_slot() -> u16 {
    super::trims::trim_start() + super::trims::TRIM_SLOTS as u16
}

/// The texture cell of the beam.
pub fn beam_slot() -> u16 {
    crystal_slot() + 1
}

/// The crystal's textures as the sheet takes them: (cell, jar path, size).
pub fn crystal_texture() -> (u16, &'static str, [u32; 2]) {
    (crystal_slot(), CRYSTAL_TEXTURE, CRYSTAL_TEX_SIZE)
}

/// The beam's jar path.
pub fn beam_texture() -> &'static str {
    BEAM_TEXTURE
}

/// How many ticks a crystal was turning before it appeared. The real client picks a random point for
/// each one, so two that appear together do not bob in step.
pub fn start(uuid: u128) -> f32 {
    (uuid % 3600) as f32
}

fn show_bottom(entity: &Entity) -> bool {
    !matches!(
        entity.metadata.get(&SHOW_BOTTOM),
        Some(EntityDataValue::Boolean(false))
    )
}

/// The far end of the crystal's beam, if it has a target.
pub fn beam_target(entity: &Entity) -> Option<DVec3> {
    let Some(EntityDataValue::OptionalBlockPos(Some(block))) = entity.metadata.get(&BEAM_TARGET)
    else {
        return None;
    };
    Some(DVec3::new(block.x.into(), block.y.into(), block.z.into()))
}

/// Scratch buffers of the crystals drawn in a frame.
#[derive(Default)]
pub struct Crystals {
    quads: Vec<MobQuad>,
    beam: Vec<[BeamVertex; 3]>,
}

impl Crystals {
    /// Draws the crystal standing at `position` and its beam, both relative to `origin`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        entity: &Entity,
        position: Vec3,
        origin: DVec3,
        eye: Vec3,
        age: f32,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        crystal_quads(position, eye, age, show_bottom(entity), &mut self.quads);
        mesh.push(
            &self.quads,
            false,
            crystal_slot(),
            CRYSTAL_TEX_SIZE,
            brightness,
            false,
        );
        if let Some(block) = beam_target(entity) {
            let from = position + Vec3::Y * centre_height(age);
            let to = beam_end((block - origin).as_vec3());
            beam_triangles(from, to, age, &mut self.beam);
            mesh.push_beam(&self.beam, beam_slot(), BEAM_CELL_SIZE, brightness);
        }
    }
}

/// How far above a dragon's feet the beam that heals it ends (blocks), fitted to its outline in
/// `1.21.11-shots-dragon/crystal_*`.
const HEALED_AT: f32 = 2.0;
/// How far a crystal's hitbox may be from the dragon's to heal it (blocks): one 40.5 blocks to the
/// side does, one 41.5 blocks does not (`1.21.11-shots-dragon2/range_*`); up and down is taken to be
/// the same.
const HEAL_REACH: f64 = 32.0;

impl EntitiesV774Client {
    /// The beam from the nearest crystal to the living dragon `id` with its feet at `dragon`. Its
    /// texture runs with the dragon's age, not the crystal's (`1.21.11-shots-dragon/crystal_two`).
    pub(super) fn draw_healing(
        &mut self,
        scene: &EntityScene<'_>,
        id: i32,
        dragon: DVec3,
        dragon_age: f32,
        mesh: &mut EntityMeshV774,
    ) {
        if self.motions.dying(id).is_some() {
            return;
        }
        let world = scene.world;
        let [dragon_size, crystal_size] = [DRAGON, END_CRYSTAL].map(|name| {
            entity_size(name).map_or(DVec3::ZERO, |size| {
                DVec3::new(size.width.into(), size.height.into(), size.width.into())
            })
        });
        let aside = HEAL_REACH + (dragon_size.x + crystal_size.x) / 2.0;
        let nearest = world
            .entities
            .iter()
            .filter(|entity| world.entity_name(entity.id) == Some(END_CRYSTAL))
            .filter_map(|entity| self.motions.sample(entity.id))
            .map(|crystal| (DVec3::from_array(crystal.position), crystal.age))
            .filter(|(at, _)| {
                let off = *at - dragon;
                off.x.abs() < aside
                    && off.z.abs() < aside
                    && off.y < HEAL_REACH + dragon_size.y
                    && off.y > -HEAL_REACH - crystal_size.y
            })
            .min_by(|(a, _), (b, _)| {
                a.distance_squared(dragon)
                    .total_cmp(&b.distance_squared(dragon))
            });
        let Some((at, age)) = nearest else {
            return;
        };
        let origin = scene.camera.render_origin().as_dvec3();
        let age = mako_render::v774::crystal_age(age);
        let from = (at - origin).as_vec3() + Vec3::Y * centre_height(age);
        let to = (dragon - origin).as_vec3() + Vec3::Y * HEALED_AT;
        beam_triangles(from, to, dragon_age, &mut self.crystals.beam);
        // The healing beam is lit where the dragon is, not the crystal
        // (`1.21.11-tnt-entities/22_night_dragon`).
        let (brightness, tint) = self.light_at(world, dragon.as_vec3(), 1.0);
        mesh.set_light_tint(Some(tint));
        mesh.push_beam(&self.crystals.beam, beam_slot(), BEAM_CELL_SIZE, brightness);
        mesh.set_light_tint(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crystal_cells_are_free() {
        use super::super::super::block_things;
        let block_things_end = block_things::start() + block_things::CELLS;
        assert!(block_things_end <= crystal_slot(), "{block_things_end}");
        assert!(beam_slot() < super::super::dragon_slot());
    }
}
