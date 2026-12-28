//! Which outer layers of its skin a player or a mannequin shows, as the server says.

use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::skin_layers;
use mako_world_v774::Entity;

/// The displayed skin parts of a player or a mannequin.
pub const META_SKIN_PARTS: u8 = 16;

/// A server leaves out a value that is at its default. A player's is none (`1.21.11-shots-skin-layers/sl_bits`),
/// a mannequin has them all.
pub fn shown_layers(name: &str, entity: &Entity) -> u8 {
    match entity.metadata.get(&META_SKIN_PARTS) {
        Some(EntityDataValue::Byte(layers)) => layers.cast_unsigned(),
        _ if name == "minecraft:player" => 0,
        _ => skin_layers::ALL,
    }
}

pub fn shows_cape(name: &str, entity: &Entity) -> bool {
    shown_layers(name, entity) & skin_layers::CAPE != 0
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::{LpVec3, clientbound::SpawnEntity};

    use super::*;

    #[test]
    fn a_missing_value_shows_nothing_on_a_player_and_all_on_a_mannequin() {
        let mut store = mako_world_v774::EntityStore::new();
        store.spawn(&SpawnEntity {
            entity_id: 1,
            uuid: 1,
            kind: 0,
            position: [0.0; 3],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        let mut entity = store.get(1).unwrap().clone();
        assert_eq!(shown_layers("minecraft:player", &entity), 0);
        assert!(!shows_cape("minecraft:player", &entity));
        assert_eq!(shown_layers("minecraft:mannequin", &entity), 0x7f);
        let some = EntityDataValue::Byte(0x41);
        entity.metadata.insert(META_SKIN_PARTS, some);
        for name in ["minecraft:player", "minecraft:mannequin"] {
            assert_eq!(shown_layers(name, &entity), 0x41);
            assert!(shows_cape(name, &entity));
        }
    }
}
