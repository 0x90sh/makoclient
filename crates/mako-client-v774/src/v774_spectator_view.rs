//! How high an entity's eyes are, for a spectator who looks through it and for the locator bar.
//!
//! Measured on the real client's camera (`1.21.11-spectator-eyes`, oracle runs 52128408925 and, for
//! babies and other sizes, 52336245214): each entity stood still and the camera had settled.

use mako_physics_v774::pose::{is_posed_player, remote_dimensions};
use mako_physics_v774::{attribute_value, baby_metadata};
use mako_world_v774::sizes::{baby_eye_fraction, eye_fraction};
use mako_world_v774::{Entity, Motions, World};

use crate::v774_server_hud::entity_height;

/// How far up its box the eyes of an entity are.
pub fn eye_share(kind: &str, entity: &Entity) -> f64 {
    if is_posed_player(kind) {
        let plain = remote_dimensions(entity, 1.0);
        return f64::from(plain.eye_height / plain.height);
    }
    f64::from(if baby_metadata(kind, entity) {
        baby_eye_fraction(kind)
    } else {
        eye_fraction(kind)
    })
}

/// How high over its feet the eyes of an entity are. `scale` is the number of the
/// `minecraft:scale` attribute.
pub fn eye_height(kind: &str, entity: &Entity, scale: Option<i32>) -> f64 {
    let scale = scale
        .and_then(|id| entity.attributes.get(&id))
        .map_or(1.0, |scale| attribute_value("scale", scale));
    // The recorded heights have five digits at most; a share of a height is brought back to them.
    let plain = entity_height(kind, entity) * eye_share(kind, entity);
    let plain = ((plain * 1e5).round() / 1e5) as f32;
    f64::from(plain) * scale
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
    pub fn after(
        now: Option<Self>,
        id: i32,
        own: i32,
        world: &World,
        scale: Option<i32>,
    ) -> Option<Self> {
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
                .map_or(0.0, |kind| eye_height(kind, entity, scale) as f32),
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
    pub fn follow(&mut self, world: &World, motions: &Motions, scale: Option<i32>) {
        let Some(id) = self.entity() else {
            return;
        };
        if let (Some(kind), Some(entity)) = (world.entity_name(id), world.entities.get(id)) {
            self.eye = eye_height(kind, entity, scale) as f32;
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
    use mako_protocol::v774::metadata::EntityDataValue;
    use mako_world_v774::entities::AttributeInstance;
    use mako_world_v774::sizes::baby_metadata_index;
    use mako_world_v774::{Dimension, EntityStore};

    use super::*;

    /// Oracle run 52128408925. The slime and the magma cube were of size 2.
    const GROWN: [(&str, f64); 89] = [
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
    /// Oracle run 52336245214, with `IsBaby` set.
    const BABIES: [(&str, f64); 42] = [
        ("armadillo", 0.156),
        ("axolotl", 0.13755),
        ("bee", 0.15),
        ("camel", 1.02375),
        ("cat", 0.175),
        ("chicken", 0.2975),
        ("cow", 0.665),
        ("dolphin", 0.195),
        ("donkey", 0.7125),
        ("fox", 0.2975),
        ("goat", 0.5525),
        ("happy_ghast", 0.6175),
        ("horse", 0.76),
        ("llama", 0.88825),
        ("mooshroom", 0.665),
        ("mule", 0.76),
        ("nautilus", 0.13755),
        ("ocelot", 0.2975),
        ("panda", 0.53125),
        ("pig", 0.3825),
        ("polar_bear", 0.595),
        ("rabbit", 0.2125),
        ("sheep", 0.6175),
        ("skeleton_horse", 0.76),
        ("sniffer", 0.525),
        ("squid", 0.2),
        ("glow_squid", 0.2),
        ("strider", 0.7225),
        ("trader_llama", 0.88825),
        ("turtle", 0.102),
        ("villager", 0.81),
        ("wolf", 0.34),
        ("zombie_horse", 0.76),
        ("camel_husk", 1.02375),
        ("hoglin", 0.595),
        ("zoglin", 0.595),
        ("zombie", 0.93),
        ("husk", 0.93),
        ("drowned", 0.93),
        ("zombie_villager", 0.93),
        ("zombified_piglin", 0.97),
        ("piglin", 0.97),
    ];

    fn spawn(entity_id: i32) -> SpawnEntity {
        SpawnEntity {
            entity_id,
            uuid: 1,
            kind: 0,
            position: [0.0, 4.0, 0.0],
            velocity: LpVec3::default(),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        }
    }

    fn entity(data: &[(u8, EntityDataValue)]) -> Entity {
        let mut store = EntityStore::new();
        store.spawn(&spawn(1));
        let mut entity = store.get(1).unwrap().clone();
        entity.metadata.extend(data.iter().cloned());
        entity
    }

    fn check(kind: &str, data: &[(u8, EntityDataValue)], recorded: f64) {
        let ours = eye_height(&format!("minecraft:{kind}"), &entity(data), None);
        assert!(
            (ours - recorded).abs() < 1e-4,
            "{kind} {data:?} {ours} {recorded}"
        );
    }

    #[test]
    fn eyes_are_as_high_as_recorded() {
        for (kind, recorded) in GROWN {
            let size =
                matches!(kind, "slime" | "magma_cube").then_some((16, EntityDataValue::Int(2)));
            check(kind, size.as_slice(), recorded);
        }
        check("oak_chest_boat", &[], 0.5625);
        for (kind, recorded) in BABIES {
            let index = baby_metadata_index(kind).unwrap();
            check(kind, &[(index, EntityDataValue::Boolean(true))], recorded);
        }
        for (flags, recorded) in [(0x01, 0.9875), (0x10, 0.0)] {
            check(
                "armor_stand",
                &[(15, EntityDataValue::Byte(flags))],
                recorded,
            );
        }
        // `Size` of a slime in a command is one less than what the server tells.
        for (kind, index, size, recorded) in [
            ("slime", 16, 1, 0.325),
            ("slime", 16, 8, 2.6),
            ("magma_cube", 16, 4, 1.3),
            ("phantom", 16, 2, 0.2275),
            ("phantom", 16, 5, 0.30625),
            ("pufferfish", 17, 1, 0.3185),
            ("pufferfish", 17, 2, 0.455),
            ("salmon", 17, 0, 0.13),
            ("salmon", 17, 2, 0.39),
        ] {
            check(kind, &[(index, EntityDataValue::Int(size))], recorded);
        }
    }

    /// A calf of twice the size (oracle run 52336245214, `eyes_small4`).
    #[test]
    fn the_scale_attribute_lifts_the_eyes() {
        const SCALE: i32 = 25;
        let index = baby_metadata_index("cow").unwrap();
        let mut calf = entity(&[(index, EntityDataValue::Boolean(true))]);
        let twice = AttributeInstance {
            base: 2.0,
            modifiers: Vec::new(),
        };
        calf.attributes.insert(SCALE, twice);
        let eyes = eye_height("minecraft:cow", &calf, Some(SCALE));
        assert!((eyes - 1.33).abs() < 1e-4, "{eyes}");
    }

    /// The aim stands where the last tick put the entity, the picture between two ticks.
    #[test]
    fn a_moving_entity_is_aimed_from_at_the_tick() {
        const STAND: i32 = 50;
        let mut world = World::new(Dimension::OVERWORLD);
        world.entities.spawn(&spawn(STAND));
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
        let mut watched = Watched::after(None, STAND, 1, &world, None).unwrap();
        watched.follow(&world, &motions, None);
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
