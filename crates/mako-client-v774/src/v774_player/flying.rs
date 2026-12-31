//! Where fireballs, wind charges, shulker bullets, TNT and falling blocks are between two updates of
//! the server: a click and a placed block meet them there (`1.21.11-flying-targets`).

use mako_physics_v774::{Aabb, CollisionWorld, Falling, FallingState, Shot, ShotKind};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::{Entity, EntityStore};
use rustc_hash::FxHashMap;

use super::NO_GRAVITY;

enum Motion {
    Shot(Shot),
    Falling(Falling),
}

struct Body {
    uuid: u128,
    motion: Motion,
}

#[derive(Default)]
pub(super) struct Flying {
    bodies: FxHashMap<i32, Body>,
    scratch: Vec<Aabb>,
}

fn falling_state(entity: &Entity) -> FallingState {
    FallingState {
        position: entity.position,
        velocity: entity.velocity,
        no_gravity: matches!(
            entity.metadata.get(&NO_GRAVITY),
            Some(EntityDataValue::Boolean(true))
        ),
    }
}

impl Motion {
    fn of(name: &str, entity: &Entity) -> Option<Self> {
        let falling = || Falling::new(falling_state(entity));
        Some(match name {
            "minecraft:tnt" => Self::Falling(falling().carried_by_water()),
            "minecraft:falling_block" => Self::Falling(falling()),
            _ => Self::Shot(Shot::new(ShotKind::of_entity(name)?, entity)),
        })
    }
}

impl Flying {
    /// One tick for each of them that `runs`.
    pub(super) fn tick<'a>(
        &mut self,
        entities: &EntityStore,
        name_of: impl Fn(i32) -> Option<&'a str>,
        runs: impl Fn(&Entity) -> bool,
        world: &impl CollisionWorld,
    ) {
        self.bodies.retain(|id, body| {
            entities
                .get(*id)
                .is_some_and(|entity| entity.uuid == body.uuid)
        });
        for entity in entities.iter() {
            if self.bodies.contains_key(&entity.id) {
                continue;
            }
            if let Some(motion) = name_of(entity.kind).and_then(|name| Motion::of(name, entity)) {
                let uuid = entity.uuid;
                self.bodies.insert(entity.id, Body { uuid, motion });
            }
        }
        for (id, body) in &mut self.bodies {
            let Some(entity) = entities.get(*id).filter(|entity| runs(entity)) else {
                continue;
            };
            match &mut body.motion {
                Motion::Shot(shot) => shot.tick(entity, world, &mut self.scratch),
                Motion::Falling(falling) => {
                    falling.sync(falling_state(entity));
                    falling.tick(world, &mut self.scratch);
                }
            }
        }
    }

    /// Where a click meets it: what the server said since the last tick counts already.
    pub(super) fn place(&self, entity: &Entity) -> Option<[f64; 3]> {
        let body = self.bodies.get(&entity.id)?;
        (body.uuid == entity.uuid).then(|| match body.motion {
            Motion::Shot(mut shot) => {
                shot.sync(entity);
                shot.position()
            }
            Motion::Falling(mut falling) => {
                falling.sync(falling_state(entity));
                falling.position()
            }
        })
    }
}
