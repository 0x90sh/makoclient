//! Dropped items and experience orbs: they move on the client between server updates
//! ([`mako_physics_v774::dropped`]).

use mako_physics_v774::{Aabb, Collector, CollisionWorld, Dropped, LooseState, Orb};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::motion::is_dead;
use mako_world_v774::sizes::eye_fraction;
use mako_world_v774::{Entity, Motions, World};
use rustc_hash::FxHashMap;

use super::hanging::EXPERIENCE_ORB;
use crate::v774_server_hud::entity_height;

const PLAYER: &str = "minecraft:player";
const SPECTATOR: i32 = 3;
/// The entity data entry that says an entity has no gravity.
const NO_GRAVITY_INDEX: u8 = 5;
#[derive(Debug)]
enum Thing {
    Item(Dropped),
    Orb(Orb),
}

#[derive(Debug, Default)]
pub struct Loose {
    things: FxHashMap<i32, (u128, Thing)>,
    /// The players orbs fly to.
    players: Vec<Collector>,
    scratch: Vec<Aabb>,
}

fn state_of(entity: &Entity) -> LooseState {
    LooseState {
        position: entity.position,
        velocity: entity.velocity,
        places: entity.places,
        motions: entity.motions,
        on_ground: entity.on_ground,
        no_gravity: matches!(
            entity.metadata.get(&NO_GRAVITY_INDEX),
            Some(EntityDataValue::Boolean(true))
        ),
    }
}

pub fn eye_height(name: &str, entity: &Entity) -> f32 {
    eye_fraction(name) * entity_height(name, entity) as f32
}

impl Loose {
    pub fn clear(&mut self) {
        self.things.clear();
        self.players.clear();
    }

    /// Finds the players of this frame. `own` is the own one, `attracts` whether orbs fly to it.
    pub fn look_around(
        &mut self,
        world: &World,
        motions: &Motions,
        own: Collector,
        attracts: bool,
    ) {
        self.things.retain(|id, (uuid, _)| {
            world
                .entities
                .get(*id)
                .is_some_and(|entity| entity.uuid == *uuid)
        });
        self.players.clear();
        // Nobody has to be looked for when no orb is there.
        if !self
            .things
            .values()
            .any(|(_, thing)| matches!(thing, Thing::Orb(_)))
        {
            return;
        }
        if attracts {
            self.players.push(own);
        }
        for entity in world.entities.iter() {
            if own.id == entity.id
                || world.entity_name(entity.id) != Some(PLAYER)
                || is_dead(entity)
                || world
                    .players
                    .get(entity.uuid)
                    .is_some_and(|player| player.game_mode == SPECTATOR)
            {
                continue;
            }
            let motion = motions.get(entity.id);
            self.players.push(Collector {
                id: entity.id,
                feet: motion.map_or(entity.position, |motion| motion.position()),
                eye_height: eye_height(PLAYER, entity),
            });
        }
    }

    /// Where the server has just put an item, when it did so since the last tick.
    pub fn place_now(&self, entity: &Entity) -> Option<[f64; 3]> {
        match self.things.get(&entity.id)? {
            (uuid, Thing::Item(item)) if *uuid == entity.uuid => {
                Some(item.place_after(state_of(entity)))
            }
            _ => None,
        }
    }

    /// Moves an item or an orb by a tick.
    pub fn place(
        &mut self,
        entity: &Entity,
        name: Option<&str>,
        blocks: &impl CollisionWorld,
    ) -> [f64; 3] {
        let state = state_of(entity);
        let (_, thing) = self.things.entry(entity.id).or_insert_with(|| {
            let thing = if name == Some(EXPERIENCE_ORB) {
                Thing::Orb(Orb::new(state))
            } else {
                Thing::Item(Dropped::new(entity.id, state))
            };
            (entity.uuid, thing)
        });
        match thing {
            Thing::Item(item) => {
                item.sync(state);
                item.tick(blocks, &mut self.scratch);
                item.position()
            }
            Thing::Orb(orb) => {
                orb.sync(state);
                orb.tick(blocks, &self.players, &mut self.scratch);
                orb.position()
            }
        }
    }
}
