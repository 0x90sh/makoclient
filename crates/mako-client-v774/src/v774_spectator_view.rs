//! How high an entity's eyes are, for a spectator who looks through it and for the locator bar.
//!
//! Measured on the real client's camera (`1.21.11-spectator-eyes`, oracle run 52128408925): each
//! entity stood still and the camera had settled. Babies and slimes of other sizes were not
//! recorded.

use mako_physics_v774::pose::remote_dimensions;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_world_v774::sizes::baby_metadata_index;
use mako_world_v774::{Entity, Motions, World};

use crate::v774_server_hud::entity_height;

const EYES: [(&str, f32); 89] = [
    ("allay", 0.36),
    ("armadillo", 0.26),
    ("armor_stand", 1.7775),
    ("axolotl", 0.2751),
    ("bat", 0.45),
    ("bee", 0.3),
    ("blaze", 1.53),
    ("bogged", 1.74),
    ("breeze", 1.3452),
    ("camel", 2.275),
    ("camel_husk", 2.275),
    ("cat", 0.35),
    ("cave_spider", 0.45),
    ("chicken", 0.644),
    ("cod", 0.195),
    ("copper_golem", 0.8125),
    ("cow", 1.3),
    ("creaking", 2.3),
    ("creeper", 1.445),
    ("dolphin", 0.3),
    ("donkey", 1.425),
    ("drowned", 1.74),
    ("elder_guardian", 0.9988),
    ("enderman", 2.55),
    ("endermite", 0.13),
    ("evoker", 1.6575),
    ("fox", 0.4),
    ("frog", 0.425),
    ("ghast", 2.6),
    ("giant", 10.44),
    ("glow_squid", 0.4),
    ("goat", 1.105),
    ("guardian", 0.425),
    ("happy_ghast", 2.6),
    ("hoglin", 1.19),
    ("horse", 1.52),
    ("husk", 1.74),
    ("illusioner", 1.6575),
    ("iron_golem", 2.295),
    ("llama", 1.7765),
    ("magma_cube", 0.65),
    ("mooshroom", 1.3),
    ("mule", 1.52),
    ("nautilus", 0.2751),
    ("ocelot", 0.595),
    ("panda", 1.0625),
    ("parched", 1.74),
    ("parrot", 0.54),
    ("phantom", 0.175),
    ("pig", 0.765),
    ("piglin", 1.79),
    ("piglin_brute", 1.79),
    ("pillager", 1.6575),
    ("polar_bear", 1.19),
    ("pufferfish", 0.2275),
    ("rabbit", 0.425),
    ("ravager", 1.87),
    ("salmon", 0.26),
    ("sheep", 1.235),
    ("shulker", 0.5),
    ("silverfish", 0.13),
    ("skeleton", 1.74),
    ("skeleton_horse", 1.52),
    ("slime", 0.65),
    ("sniffer", 1.05),
    ("snow_golem", 1.7),
    ("spider", 0.65),
    ("squid", 0.4),
    ("stray", 1.74),
    ("strider", 1.445),
    ("tadpole", 0.195),
    ("trader_llama", 1.7765),
    ("tropical_fish", 0.26),
    ("turtle", 0.34),
    ("vex", 0.5188),
    ("villager", 1.62),
    ("vindicator", 1.6575),
    ("wandering_trader", 1.62),
    ("warden", 2.465),
    ("witch", 1.62),
    ("wither", 2.975),
    ("wither_skeleton", 2.1),
    ("wolf", 0.68),
    ("zoglin", 1.19),
    ("zombie", 1.74),
    ("zombie_horse", 1.52),
    ("zombie_nautilus", 0.2751),
    ("zombie_villager", 1.74),
    ("zombified_piglin", 1.79),
];
const BOAT_EYE: f32 = 0.5625;
/// What was not recorded takes this part of its height.
const EYE_SHARE: f64 = 0.85;

/// The recorded eye height of a grown entity.
pub fn measured_eye(kind: &str) -> Option<f32> {
    let name = kind.strip_prefix("minecraft:").unwrap_or(kind);
    if name.ends_with("_boat") || name.ends_with("_raft") {
        return Some(BOAT_EYE);
    }
    let at = EYES.binary_search_by_key(&name, |&(known, _)| known).ok()?;
    Some(EYES[at].1)
}

pub fn eye_height(kind: &str, entity: &Entity) -> f64 {
    if matches!(kind, "minecraft:player" | "minecraft:mannequin") {
        return f64::from(remote_dimensions(entity, 1.0).eye_height);
    }
    let baby = baby_metadata_index(kind).is_some_and(|index| {
        matches!(
            entity.metadata.get(&index),
            Some(EntityDataValue::Boolean(true))
        )
    });
    measured_eye(kind)
        .filter(|_| !baby)
        .map_or_else(|| entity_height(kind, entity) * EYE_SHARE, f64::from)
}

/// The entity the server put the camera into (Set Camera), in any game mode.
#[derive(Debug, Clone, PartialEq)]
pub struct Watched {
    pub id: i32,
    /// The entity left. The real client's camera stays where it was, also when another entity
    /// comes with the same number (`gone_*`).
    gone: bool,
    pub eye: f32,
    pub feet: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl Watched {
    /// What the camera sits in after a Set Camera with `id`. An entity that is not there changes
    /// nothing, also not when it comes later (`late_*`).
    pub fn after(now: Option<Self>, id: i32, own: i32, world: &World) -> Option<Self> {
        if id == own {
            return None;
        }
        let Some(entity) = world.entities.get(id) else {
            return now;
        };
        Some(Self {
            id,
            gone: false,
            eye: world
                .entity_name(id)
                .map_or(0.0, |kind| eye_height(kind, entity) as f32),
            feet: entity.position,
            yaw: entity.head_yaw,
            pitch: entity.pitch,
        })
    }

    pub fn removed(&mut self, ids: &[i32]) {
        self.gone |= ids.contains(&self.id);
    }

    /// The entity the camera follows, which is not drawn.
    pub fn entity(&self) -> Option<i32> {
        (!self.gone).then_some(self.id)
    }

    /// Goes along with the entity to where its last tick put it. Clicks aim from there, not from
    /// between two ticks (`moving_*` in `scenarios/1.21.11-network/camera_moving.json`).
    pub fn follow(&mut self, world: &World, motions: &Motions) {
        let Some(id) = self.entity() else {
            return;
        };
        if let (Some(kind), Some(entity)) = (world.entity_name(id), world.entities.get(id)) {
            self.eye = eye_height(kind, entity) as f32;
        }
        if let Some(pose) = motions.get(id).map(|motion| motion.sample(1.0)) {
            self.feet = pose.position;
            self.yaw = pose.body_yaw + pose.head_yaw;
            self.pitch = pose.pitch;
        }
    }

    /// Where the picture is taken from between two ticks: the feet, the yaw and the pitch.
    pub fn view(&self, motions: &Motions) -> ([f64; 3], f32, f32) {
        match self.entity().and_then(|id| motions.sample(id)) {
            Some(pose) => (pose.position, pose.body_yaw + pose.head_yaw, pose.pitch),
            None => (self.feet, self.yaw, self.pitch),
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::{MoveEntityPos, SpawnEntity};
    use mako_world_v774::Dimension;

    use super::*;

    #[test]
    fn the_table_is_sorted_and_found() {
        assert!(EYES.is_sorted_by_key(|&(name, _)| name));
        assert_eq!(measured_eye("minecraft:cow"), Some(1.3));
        assert_eq!(measured_eye("minecraft:oak_chest_boat"), Some(BOAT_EYE));
        assert_eq!(measured_eye("minecraft:marker"), None);
    }

    /// The aim stands where the last tick put the entity, the picture between two ticks.
    #[test]
    fn a_moving_entity_is_aimed_from_at_the_tick() {
        const STAND: i32 = 50;
        let mut world = World::new(Dimension::OVERWORLD);
        world.entities.spawn(&SpawnEntity {
            entity_id: STAND,
            uuid: 1,
            kind: 0,
            position: [0.0, 4.0, 0.0],
            velocity: LpVec3::default(),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
        let mut motions = Motions::default();
        motions.track(&world.entities);
        world.entities.move_rel(&MoveEntityPos {
            entity_id: STAND,
            dx: 4096,
            dy: 0,
            dz: 0,
            on_ground: true,
        });
        motions.advance(0.075, &world.entities);
        let mut watched = Watched::after(None, STAND, 1, &world).unwrap();
        watched.follow(&world, &motions);
        let at_tick = motions.get(STAND).unwrap().sample(1.0).position;
        assert!(at_tick[0] > 0.0);
        assert_eq!(watched.feet, at_tick);
        let (drawn, ..) = watched.view(&motions);
        assert!(
            drawn[0] > 0.0 && drawn[0] < at_tick[0],
            "{drawn:?} {at_tick:?}"
        );
        watched.removed(&[STAND]);
        assert_eq!(watched.view(&motions).0, at_tick);
    }
}
