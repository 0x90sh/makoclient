//! What was picked up flies to whoever took it ([`mako_physics_v774::pickup`]) and is drawn as it
//! was: with the turn, the light, the count and the shadow it had.

use mako_physics_v774::{Collector, Pickup, ProjectileKind, ProjectilePose};
use mako_world_v774::{Entity, Motions, World};

use super::loose::eye_height;

#[derive(Debug)]
pub struct Flight {
    pub entity: Entity,
    pub age: f32,
    pub brightness: f32,
    /// The pose of an arrow or a trident.
    pub shot: Option<(ProjectileKind, ProjectilePose)>,
    path: Pickup,
    collector: i32,
}

impl Flight {
    /// Where it was picked up.
    pub fn from(&self) -> [f64; 3] {
        self.path.from()
    }

    pub fn position(&self, partial: f32) -> [f64; 3] {
        self.path.position(partial)
    }
}

#[derive(Debug, Default)]
pub struct Pickups {
    flights: Vec<Flight>,
    ticks: u64,
}

/// Half way up to the eyes of the one who took it: 0.87 over the feet of a zombie, 0.81 over a
/// player's.
fn target(
    world: &World,
    motions: &Motions,
    own: Option<Collector>,
    collector: i32,
) -> Option<[f64; 3]> {
    let ([x, y, z], eye) = match own.filter(|own| own.id == collector) {
        Some(own) => (own.feet, own.eye_height),
        None => {
            let entity = world.entities.get(collector)?;
            let motion = motions.get(collector);
            let feet = motion.map_or(entity.position, |motion| motion.position());
            (feet, eye_height(world.entity_name(collector)?, entity))
        }
    };
    Some([x, y + f64::from(eye) / 2.0, z])
}

impl Pickups {
    pub fn clear(&mut self) {
        self.flights.clear();
    }

    pub fn flights(&self) -> &[Flight] {
        &self.flights
    }

    /// `collector` took the entity, which was at `from`.
    #[allow(clippy::too_many_arguments)]
    pub fn take(
        &mut self,
        world: &World,
        motions: &Motions,
        own: Option<Collector>,
        entity: &Entity,
        from: [f64; 3],
        collector: i32,
        brightness: f32,
        shot: Option<(ProjectileKind, ProjectilePose)>,
    ) {
        if let Some(to) = target(world, motions, own, collector) {
            self.flights.push(Flight {
                entity: entity.clone(),
                age: motions.get(entity.id).map_or(0.0, |m| m.sample(1.0).age),
                brightness,
                shot,
                path: Pickup::new(from, to),
                collector,
            });
        }
    }

    /// Takes the flights as far as the motions have come.
    pub fn advance(&mut self, world: &World, motions: &Motions, own: Option<Collector>) {
        let ticks = motions.ticks().saturating_sub(self.ticks);
        self.ticks = motions.ticks();
        for _ in 0..ticks.min(4) {
            self.flights.retain_mut(|flight| {
                // Who left the world takes nothing along any more.
                target(world, motions, own, flight.collector).is_some_and(|to| flight.path.tick(to))
            });
        }
    }
}
