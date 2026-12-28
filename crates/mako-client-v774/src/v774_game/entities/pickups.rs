//! What was picked up flies to whoever took it ([`mako_physics_v774::pickup`]) and is drawn as it
//! was: with the turn, the light, the count and the shadow it had.

use mako_physics_v774::{Collector, Pickup, ProjectileKind, ProjectilePose};
use mako_world_v774::{Entity, Motions, World};

use super::Light;
use super::loose::eye_height;

#[derive(Debug)]
pub struct Flight {
    pub entity: Entity,
    pub age: f32,
    pub light: Light,
    /// The pose of an arrow or a trident.
    pub shot: Option<(ProjectileKind, ProjectilePose)>,
    path: Pickup,
    collector: i32,
    /// Where it flies to: the last place of whoever took it.
    to: [f64; 3],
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

/// More than anybody can see fly at a time.
const MOST_FLIGHTS: usize = 256;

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
        light: Light,
        shot: Option<(ProjectileKind, ProjectilePose)>,
    ) {
        // A server can name the same thing over and over, and it stays in the world as long as the
        // server likes.
        let full = self.flights.len() >= MOST_FLIGHTS;
        if full || self.flights.iter().any(|f| f.entity.id == entity.id) {
            return;
        }
        if let Some(to) = target(world, motions, own, collector) {
            self.flights.push(Flight {
                entity: entity.clone(),
                age: motions.get(entity.id).map_or(0.0, |m| m.sample(1.0).age),
                light,
                shot,
                path: Pickup::new(from, to),
                collector,
                to,
            });
        }
    }

    /// Takes the flights as far as the motions have come.
    pub fn advance(&mut self, world: &World, motions: &Motions, own: Option<Collector>) {
        let ticks = motions.ticks().saturating_sub(self.ticks);
        self.ticks = motions.ticks();
        for _ in 0..ticks.min(4) {
            self.flights.retain_mut(|flight| {
                // It flies on when they are gone (oracle run 52215041569, scene `pickup_leaves`).
                if let Some(to) = target(world, motions, own, flight.collector) {
                    flight.to = to;
                }
                flight.path.tick(flight.to)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::{RemoveEntities, SpawnEntity};
    use mako_world_v774::Dimension;

    use super::*;

    const OWN: Collector = Collector {
        id: 1,
        feet: [0.0, 64.0, 0.0],
        eye_height: 1.62,
    };

    const LIGHT: Light = (1.0, [1.0; 3]);

    fn world(items: i32) -> World {
        let mut world = World::new(Dimension::OVERWORLD);
        for id in 10..10 + items {
            world.entities.spawn(&SpawnEntity {
                entity_id: id,
                uuid: id as u128,
                kind: 0,
                position: [2.0, 64.0, 0.0],
                velocity: LpVec3([0.0; 3]),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
            });
        }
        world
    }

    fn take(pickups: &mut Pickups, world: &World, motions: &Motions, id: i32) {
        let entity = world.entities.get(id).expect("spawned");
        let from = entity.position;
        pickups.take(world, motions, Some(OWN), entity, from, OWN.id, LIGHT, None);
    }

    #[test]
    fn a_server_cannot_pile_up_flights() {
        let (world, motions) = (world(1000), Motions::default());
        let mut pickups = Pickups::default();
        for _ in 0..50 {
            take(&mut pickups, &world, &motions, 10);
        }
        assert_eq!(pickups.flights().len(), 1, "one for each thing");
        for id in 10..1010 {
            take(&mut pickups, &world, &motions, id);
        }
        assert_eq!(pickups.flights().len(), MOST_FLIGHTS);
    }

    #[test]
    fn it_flies_on_when_the_taker_is_gone() {
        let (world, mut motions) = (world(1), Motions::default());
        let mut pickups = Pickups::default();
        take(&mut pickups, &world, &motions, 10);
        for _ in 0..2 {
            motions.advance(0.05, &world.entities);
            pickups.advance(&world, &motions, None);
        }
        let flight = pickups.flights().first().expect("still in the air");
        // Two of three ticks are four ninths of the way from x = 2 to x = 0.
        assert!((flight.position(1.0)[0] - 10.0 / 9.0).abs() < 1e-9);
    }

    #[test]
    fn a_flight_ends_after_three_ticks_and_what_flew_can_fly_again() {
        let (mut world, mut motions) = (world(1), Motions::default());
        let mut pickups = Pickups::default();
        take(&mut pickups, &world, &motions, 10);
        for ticks in 1..=4 {
            motions.advance(0.05, &world.entities);
            pickups.advance(&world, &motions, Some(OWN));
            assert_eq!(pickups.flights().len(), usize::from(ticks < 4), "{ticks}");
        }
        take(&mut pickups, &world, &motions, 10);
        world.entities.remove(&RemoveEntities {
            entity_ids: vec![10],
        });
        assert_eq!(pickups.flights().len(), 1, "it flies on without the entity");
    }
}
