//! What each entity type is to the passes over the entity store. A type's name is taken apart the
//! first time an entity of it shows up; after that its network id finds the answer. A server can
//! have thousands of entities, and each is asked about several times a frame.

use mako_physics_v774::ProjectileKind;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_render::v774::passive_models::PModel;
use mako_render::v774::{fire_immune, mob_model};
use mako_world_v774::sizes::{baby_hitbox_scale, baby_metadata_index, entity_size};
use mako_world_v774::{Entity, display};

use super::{END_CRYSTAL, EntitiesV774Client, falling, hanging, holders, passive};
use crate::v774_server_hud::entity_height;

/// Values by the network id of what they describe, each made from the registry name of the id.
#[derive(Debug)]
pub struct ById<T> {
    rows: Vec<Option<Row<T>>>,
    pass: u32,
}

#[derive(Debug)]
struct Row<T> {
    name: Box<str>,
    value: T,
    /// The pass this row's name was last compared with the registry in.
    pass: u32,
}

impl<T> Default for ById<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            pass: 0,
        }
    }
}

impl<T: Copy> ById<T> {
    /// Starts a pass over the entities. In it each id's name is looked up once: another server may
    /// number its registry differently.
    pub fn begin(&mut self) {
        self.pass = self.pass.wrapping_add(1);
    }

    /// The value of `id`, `None` when the registry (`name`) has no such id.
    pub fn get<'a>(
        &mut self,
        id: i32,
        name: impl FnOnce() -> Option<&'a str>,
        make: impl FnOnce(&str) -> T,
    ) -> Option<T> {
        let index = usize::try_from(id).ok()?;
        match self.rows.get(index) {
            Some(Some(row)) if row.pass == self.pass => Some(row.value),
            _ => Some(self.look_up(index, name()?, make)),
        }
    }

    fn look_up(&mut self, index: usize, name: &str, make: impl FnOnce(&str) -> T) -> T {
        if self.rows.len() <= index {
            self.rows.resize_with(index + 1, || None);
        }
        let pass = self.pass;
        let row = &mut self.rows[index];
        if let Some(known) = row.as_mut().filter(|known| *known.name == *name) {
            known.pass = pass;
            return known.value;
        }
        let value = make(name);
        *row = Some(Row {
            name: name.into(),
            value,
            pass,
        });
        value
    }
}

/// How an entity is drawn.
#[derive(Debug, Clone, Copy)]
pub enum Role {
    Projectile(ProjectileKind),
    Falling(falling::Kind),
    Display(display::Kind),
    Crystal,
    Hanging(hanging::Kind),
    Item,
    /// A passive mob or a vehicle.
    Passive(&'static PModel),
    /// Every other mob, by its index in the model table.
    Mob(usize),
    /// Not drawn.
    Other,
}

#[derive(Debug, Clone, Copy)]
pub struct Kind {
    pub role: Role,
    /// A minecart: it can carry a block.
    pub cart: bool,
    /// It carries an item as one lies on the ground.
    pub shows_ground_item: bool,
    pub fire_immune: bool,
    baby_index: Option<u8>,
    /// The box height of a grown one and of a baby, unless its pose decides it.
    heights: Option<[f64; 2]>,
}

impl Kind {
    pub fn of(name: &str) -> Self {
        let role = if let Some(kind) = ProjectileKind::of_entity(name) {
            Role::Projectile(kind)
        } else if let Some(kind) = falling::kind_of(name) {
            Role::Falling(kind)
        } else if let Some(kind) = display::kind_of(name) {
            Role::Display(kind)
        } else if name == END_CRYSTAL {
            Role::Crystal
        } else if let Some(kind) = hanging::kind_of(name) {
            Role::Hanging(kind)
        } else if name == super::dropped::ITEM_ENTITY {
            Role::Item
        } else if let Some(model) = passive::model_of(name) {
            Role::Passive(model)
        } else if let Some(model) = mob_model(name) {
            Role::Mob(EntitiesV774Client::model_index(model))
        } else {
            Role::Other
        };
        let varies = matches!(
            name,
            "minecraft:player"
                | "minecraft:mannequin"
                | "minecraft:armor_stand"
                | "minecraft:slime"
                | "minecraft:magma_cube"
                | "minecraft:phantom"
                | "minecraft:pufferfish"
                | "minecraft:salmon"
        );
        let heights = (!varies).then(|| {
            let height = entity_size(name).map_or(1.8, |size| {
                (f64::from(size.height) * 1000.0).round() / 1000.0
            });
            [height, height * f64::from(baby_hitbox_scale(name))]
        });
        Self {
            role,
            cart: name.ends_with("minecart"),
            shows_ground_item: holders::shows_ground_item(name),
            fire_immune: fire_immune(name),
            baby_index: baby_metadata_index(name),
            heights,
        }
    }

    pub fn is_baby(&self, entity: &Entity) -> bool {
        self.baby_index.is_some_and(|index| {
            matches!(
                entity.metadata.get(&index),
                Some(EntityDataValue::Boolean(true))
            )
        })
    }

    /// [`entity_height`] of an `entity` of this type, which is called `name`.
    pub fn height(&self, name: &str, entity: &Entity) -> f64 {
        match self.heights {
            Some([grown, baby]) => {
                if self.is_baby(entity) {
                    baby
                } else {
                    grown
                }
            }
            None => entity_height(name, entity),
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::{LpVec3, clientbound::SpawnEntity};
    use mako_render::v774::{MOB_MODELS, PASSIVE_MODELS};

    use super::*;

    #[test]
    fn a_name_is_taken_apart_once_until_the_registry_changes() {
        let mut lengths = ById::<usize>::default();
        lengths.begin();
        assert_eq!(lengths.get(3, || Some("abc"), str::len), Some(3));
        // Known in this pass: neither the registry nor the name is looked at.
        assert_eq!(lengths.get(3, || None, |_| 0), Some(3));
        lengths.begin();
        assert_eq!(lengths.get(3, || Some("abc"), |_| 0), Some(3));
        lengths.begin();
        assert_eq!(lengths.get(3, || Some("abcde"), str::len), Some(5));
        assert_eq!(lengths.get(3, || None, |_| 0), Some(5));
        assert_eq!(lengths.get(2, || None, str::len), None);
        assert_eq!(lengths.get(-1, || Some("a"), str::len), None);
    }

    #[test]
    fn every_type_with_a_model_is_drawn_with_it() {
        for model in PASSIVE_MODELS.iter() {
            assert!(
                matches!(Kind::of(model.name).role, Role::Passive(found) if found.name == model.name),
                "{}",
                model.name
            );
        }
        for model in &MOB_MODELS {
            let role = Kind::of(model.name).role;
            assert!(
                matches!(role, Role::Mob(index) if MOB_MODELS[index].name == model.name)
                    || matches!(role, Role::Passive(_)),
                "{}: {role:?}",
                model.name
            );
        }
        for (name, cart) in [
            ("minecraft:oak_boat", false),
            ("minecraft:tnt_minecart", true),
            ("minecraft:minecart", true),
        ] {
            let kind = Kind::of(name);
            assert!(matches!(kind.role, Role::Passive(_)), "{name}");
            assert_eq!(kind.cart, cart, "{name}");
        }
        assert!(matches!(
            Kind::of("minecraft:arrow").role,
            Role::Projectile(ProjectileKind::Arrow)
        ));
        assert!(matches!(Kind::of("minecraft:marker").role, Role::Other));
    }

    #[test]
    fn the_height_is_the_one_of_the_name_tag() {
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
        let entity = store.get_mut(1).unwrap();
        for (baby, pose) in [(false, 0), (true, 0), (false, 5)] {
            entity.metadata.insert(6, EntityDataValue::Pose(pose));
            for index in [16, 17] {
                entity
                    .metadata
                    .insert(index, EntityDataValue::Boolean(baby));
            }
            for name in [
                "minecraft:zombie",
                "minecraft:piglin",
                "minecraft:chicken",
                "minecraft:phantom",
                "minecraft:slime",
                "minecraft:turtle",
                "minecraft:frog",
                "minecraft:skeleton",
                "minecraft:mannequin",
                "minecraft:player",
                "minecraft:armor_stand",
                "minecraft:no_such_type",
            ] {
                assert_eq!(
                    Kind::of(name).height(name, entity),
                    entity_height(name, entity),
                    "{name}, baby {baby}, pose {pose}"
                );
            }
        }
    }
}
