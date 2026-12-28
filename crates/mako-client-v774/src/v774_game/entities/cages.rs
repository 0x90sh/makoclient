//! The mob that turns in the cage of a spawner or a trial spawner.
//!
//! Its size, place and turning are the recorded model matrices of `1.21.11-shots-spawner-mob`
//! (oracle run 52200714720).

use glam::{DVec3, Mat4, Vec3};
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{RemoveEntities, SpawnEntity};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::clientbound::SetEquipment;
use mako_protocol::v774::slot::{ArmorTrim, DataComponent, RegistryHolder, Slot};
use mako_render::v774::EntityMeshV774;
use mako_world_v774::sizes::{baby_hitbox_scale, baby_metadata_index, entity_size};
use mako_world_v774::{BlockRegistry, Entity, EntityPose, EntityStore, RegistryLookups, World};
use rustc_hash::FxHashMap;

use super::kinds::{Kind, Role};
use super::{
    EntitiesV774Client, EntityScene, VILLAGER_PLAINS_INDEX, VILLAGER_PROFESSIONS, VILLAGER_TYPES,
};
use crate::v774_game::near::{self, NearBlocks};

/// Edge of the space a mob is shrunk into when it is larger than a block.
const ROOM: f32 = 0.53125;
/// How high over the bottom of the block its feet are, and how far it leans back.
const LIFT: f32 = 0.2;
const LEAN: f32 = -30.0;
/// Within this many blocks of a player a spawner turns, unless it says otherwise.
const PLAYER_RANGE: f64 = 16.0;
/// Degrees a trial spawner turns in a tick while it waits. One that spawns turns like a spawner
/// (`1.21.11-shots-spawner-trial`, oracle run 52207638701).
const TRIAL_WAITS: f32 = 10.0;
/// The states of a trial spawner in which it shows its mob.
const WAITS: &str = "waiting_for_players";
const SPAWNS: &str = "active";
/// The Block Event with which a spawner starts to count again.
const STARTS_AGAIN: u8 = 1;
/// The bits of a cage's mob in the numbers of entities, where no server's lie.
const FIRST_ID: i32 = i32::MIN;

/// Degrees a spawner turns in a tick with `delay` ticks to go: a turn in 720 ticks at 20000, in
/// seven just before it spawns.
fn turn_in_a_tick(delay: i32) -> f32 {
    10_000.0 / (delay.max(0) as f32 + 200.0)
}

struct Cage {
    /// The number of its mob in the store, `None` for an empty cage.
    mob: Option<i32>,
    name: String,
    kind: Kind,
    /// What the server said stands in it.
    shown: Option<Nbt>,
    /// The ticks to the next spawn as the server sent them, and as counted down since.
    sent: Option<i32>,
    delay: i32,
    shortest: i32,
    range: f64,
    /// The turn in degrees now and a tick ago.
    turn: [f32; 2],
    seen: u32,
}

/// What drawing the mob of a cage needs to know of the world around it.
pub(super) struct InCage {
    /// The sky and block light of the spawner's block.
    pub light: [u8; 2],
    /// The camera's eye, seen from the mob as it stands before it is put into the cage.
    pub eye: Vec3,
}

impl Cage {
    fn new() -> Self {
        Self {
            mob: None,
            name: String::new(),
            kind: Kind::of(""),
            shown: None,
            sent: None,
            delay: 0,
            shortest: 0,
            range: PLAYER_RANGE,
            turn: [0.0; 2],
            seen: 0,
        }
    }

    /// Puts what the server said into the cage at `at`, as entity `id` of `mobs`.
    fn show(
        &mut self,
        shown: Option<&Nbt>,
        at: [i32; 3],
        id: i32,
        mobs: &mut EntityStore,
        registries: &RegistryLookups,
    ) {
        self.shown = shown.cloned();
        if let Some(old) = self.mob.take() {
            forget(mobs, old);
        }
        let Some(name) = shown.and_then(|entity| entity.get("id")?.as_str()) else {
            return;
        };
        let (name, middle) = (full_name(name), at.map(|v| f64::from(v) + 0.5));
        if spawn(mobs, id, &name, middle, shown, registries) {
            self.mob = Some(id);
            self.kind = Kind::of(&name);
            self.name = name;
        }
    }

    /// One tick less to the next mob; how far the cage turns in it.
    fn count_down(&mut self) -> f32 {
        self.delay = self.delay.saturating_sub(1).max(0);
        turn_in_a_tick(self.delay)
    }

    fn turn_by(&mut self, step: f32) {
        self.turn = [self.turn[1], self.turn[1] + step];
        if self.turn[0] >= 360.0 {
            self.turn = self.turn.map(|turn| turn - 360.0);
        }
    }

    /// The turn in degrees `partial` of a tick after the last one.
    fn turn_at(&self, partial: f32) -> f32 {
        self.turn[0] + (self.turn[1] - self.turn[0]) * partial
    }
}

#[derive(Default)]
pub struct Cages {
    cages: FxHashMap<[i32; 3], Cage>,
    /// The mobs, for whoever loads what mobs need.
    pub mobs: EntityStore,
    next: i32,
    tick: u32,
}

impl Cages {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn on_event(&mut self, at: [i32; 3], event: u8) {
        if event == STARTS_AGAIN
            && let Some(cage) = self.cages.get_mut(&at)
        {
            cage.delay = cage.shortest;
        }
    }

    /// One client tick at the world age `now`, with the player at `player`.
    pub fn tick(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        player: [f64; 3],
        now: i64,
    ) {
        self.tick = self.tick.wrapping_add(1);
        for (at, state) in near.of(near::Kind::Cage) {
            let data = world
                .block_entity(at[0], at[1], at[2])
                .and_then(|entry| entry.data.as_ref());
            let trial = registry.property(state, "trial_spawner_state");
            // Nothing stands in a trial spawner that is done.
            let empty = trial.is_some_and(|state| !matches!(state, WAITS | SPAWNS));
            let shown = data
                .filter(|_| !empty)
                .and_then(|data| {
                    data.get(if trial.is_some() {
                        "spawn_data"
                    } else {
                        "SpawnData"
                    })
                })
                .and_then(|spawn| spawn.get("entity"));
            let cage = self.cages.entry(at).or_insert_with(Cage::new);
            cage.seen = self.tick;
            if cage.shown.as_ref() != shown {
                let id = FIRST_ID + self.next;
                self.next = (self.next + 1) % (1 << 20);
                cage.show(shown, at, id, &mut self.mobs, &world.registries);
            }
            let number = |key: &str| data.and_then(|data| whole(data.get(key)?));
            let sent = number("Delay");
            if cage.sent != sent {
                cage.sent = sent;
                cage.delay = sent.unwrap_or(0);
                cage.shortest = number("MinSpawnDelay").unwrap_or(200);
                cage.range = number("RequiredPlayerRange").map_or(PLAYER_RANGE, f64::from);
            }
            let step = match trial {
                Some(WAITS) => TRIAL_WAITS,
                Some(SPAWNS) => {
                    let next = match data.and_then(|data| data.get("next_mob_spawns_at")) {
                        Some(Nbt::Long(next)) => next.saturating_sub(now),
                        _ => 0,
                    };
                    turn_in_a_tick(next.clamp(0, i64::from(i32::MAX)) as i32)
                }
                Some(_) => 0.0,
                None if near::distance_squared(at, player) > cage.range * cage.range => 0.0,
                None => cage.count_down(),
            };
            cage.turn_by(step);
        }
        let (tick, mobs) = (self.tick, &mut self.mobs);
        self.cages.retain(|_, cage| {
            let stays = cage.seen == tick;
            if let (false, Some(mob)) = (stays, cage.mob) {
                forget(mobs, mob);
            }
            stays
        });
    }
}

fn forget(mobs: &mut EntityStore, id: i32) {
    mobs.remove(&RemoveEntities {
        entity_ids: vec![id],
    });
}

fn full_name(name: &str) -> String {
    if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    }
}

fn whole(value: &Nbt) -> Option<i32> {
    match value {
        Nbt::Byte(v) => Some(i32::from(*v)),
        Nbt::Short(v) => Some(i32::from(*v)),
        Nbt::Int(v) => Some(*v),
        _ => None,
    }
}

/// Puts the mob the data describe into `mobs`; false for a kind the registry does not know.
fn spawn(
    mobs: &mut EntityStore,
    id: i32,
    name: &str,
    position: [f64; 3],
    data: Option<&Nbt>,
    registries: &RegistryLookups,
) -> bool {
    let Some(kind) = registries.id("minecraft:entity_type", name) else {
        return false;
    };
    mobs.spawn(&SpawnEntity {
        entity_id: id,
        uuid: id as u32 as u128,
        kind: kind as i32,
        position,
        velocity: LpVec3([0.0; 3]),
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: 0,
    });
    // Without ground under it a chicken would flap its wings.
    if let Some(mob) = mobs.get_mut(id) {
        mob.on_ground = true;
    }
    let mut entries = data.map_or_else(Vec::new, |data| entity_data(name, data, registries));
    if let (true, Some(item)) = (
        name == "minecraft:item",
        data.and_then(|data| stack(data.get("Item")?, registries)),
    ) {
        let value = EntityDataValue::ItemStack(Box::new(item));
        entries.push(EntityDataEntry { index: 8, value });
    }
    mobs.apply_metadata(&SetEntityData {
        entity_id: id,
        entries,
    });
    let worn = data.and_then(|data| data.get("equipment"));
    let slots = [
        "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
    ]
    .into_iter()
    .zip(0..)
    .filter_map(|(place, slot)| Some((slot, stack(worn?.get(place)?, registries)?)))
    .collect();
    mobs.apply_equipment(&SetEquipment {
        entity_id: id,
        slots,
    });
    true
}

/// The entity data of how the mob looks that `data` describe: its age, its size, its kind and its colours.
fn entity_data(name: &str, data: &Nbt, registries: &RegistryLookups) -> Vec<EntityDataEntry> {
    use EntityDataValue as V;
    let number = |key: &str| whole(data.get(key)?);
    let is = |key: &str| number(key) == Some(1);
    let text = |key: &str| data.get(key)?.as_str();
    let known = |registry: &str, name: &str| {
        let id = registries.id(&format!("minecraft:{registry}"), &full_name(name))?;
        i32::try_from(id).ok()
    };
    let name = name.trim_start_matches("minecraft:");
    let kind = |registry: &str| known(registry, text("variant")?);
    let mut entries = Vec::new();
    let mut add = |index: u8, value: Option<V>| {
        entries.extend(value.map(|value| EntityDataEntry { index, value }));
    };
    let young = number("Age").is_some_and(|age| age < 0) || is("IsBaby");
    if let Some(index) = baby_metadata_index(name).filter(|_| young) {
        add(index, Some(V::Boolean(true)));
    }
    let tame = i8::from(data.get("Owner").is_some()) << 2;
    let collar = number("CollarColor").map(|colour| V::Int(colour & 15));
    match name {
        "slime" | "magma_cube" => {
            let size = number("Size").unwrap_or(0).clamp(0, 126) + 1;
            add(16, Some(V::Int(size)));
        }
        "phantom" => {
            let size = number("size").unwrap_or(0).clamp(0, 64);
            add(16, Some(V::Int(size)));
        }
        "sheep" => {
            let colour = (number("Color").unwrap_or(0) & 15) as i8;
            add(17, Some(V::Byte(colour | i8::from(is("Sheared")) << 4)));
        }
        "shulker" => {
            let colour = number("Color").map(|colour| colour.clamp(0, 16) as i8);
            add(18, colour.map(V::Byte));
        }
        "creeper" => add(17, is("powered").then_some(V::Boolean(true))),
        "pig" => add(18, kind("pig_variant").map(V::PigVariant)),
        "cow" => add(17, kind("cow_variant").map(V::CowVariant)),
        "chicken" => add(17, kind("chicken_variant").map(V::ChickenVariant)),
        "frog" => add(17, kind("frog_variant").map(V::FrogVariant)),
        "zombie_nautilus" => {
            let kind = kind("zombie_nautilus_variant");
            add(20, kind.map(V::ZombieNautilusVariant));
        }
        "cat" => {
            add(19, kind("cat_variant").map(V::CatVariant));
            add(17, Some(V::Byte(tame)));
            add(22, collar);
        }
        "wolf" => {
            add(22, kind("wolf_variant").map(V::WolfVariant));
            add(17, Some(V::Byte(tame)));
            add(20, collar);
        }
        "horse" => add(18, number("Variant").map(V::Int)),
        "llama" | "trader_llama" => add(20, number("Variant").map(V::Int)),
        "axolotl" | "tropical_fish" => add(17, number("Variant").map(V::Int)),
        "parrot" => add(19, number("Variant").map(V::Int)),
        "rabbit" => add(17, number("RabbitType").map(V::Int)),
        "fox" => add(17, (text("Type") == Some("snow")).then_some(V::Int(1))),
        "mooshroom" => add(17, (text("Type") == Some("brown")).then_some(V::Int(1))),
        "snow_golem" => add(16, (number("Pumpkin") == Some(0)).then_some(V::Byte(0))),
        // A zombie villager's is found by what it is, not by its number.
        "villager" | "zombie_villager" => {
            let of = |key: &str| data.get("VillagerData")?.get(key);
            let place = |pictures: &[&str], key: &str| {
                let name = of(key)?.as_str()?.trim_start_matches("minecraft:");
                let shows = |path: &&str| path.ends_with(&format!("/{name}.png"));
                i32::try_from(pictures.iter().position(shows)?).ok()
            };
            // No server names these two registries; the pictures are in their order, and 0 is no
            // profession.
            let kind = place(&VILLAGER_TYPES, "type").unwrap_or(VILLAGER_PLAINS_INDEX as i32);
            let profession = place(&VILLAGER_PROFESSIONS, "profession").map_or(0, |at| at + 1);
            let level = of("level").and_then(whole).unwrap_or(1);
            let data = V::VillagerData {
                kind,
                profession,
                level,
            };
            add(18, Some(data));
        }
        _ => {}
    }
    entries
}

fn stack(data: &Nbt, registries: &RegistryLookups) -> Option<Slot> {
    let name = full_name(data.get("id")?.as_str()?);
    Some(Slot {
        count: data.get("count").and_then(whole).unwrap_or(1),
        item_id: registries.id("minecraft:item", &name)? as i32,
        added: data
            .get("components")
            .map_or_else(Vec::new, |added| components(added, registries)),
        removed: Vec::new(),
    })
}

/// The components that change how worn and held items look on a mob: the glint, the dye and the trim.
fn components(data: &Nbt, registries: &RegistryLookups) -> Vec<DataComponent> {
    let of = |key: &str| {
        data.get(&format!("minecraft:{key}"))
            .or_else(|| data.get(key))
    };
    let known = |registry: &str, name: &str| {
        let id = registries.id(&format!("minecraft:{registry}"), &full_name(name))?;
        i32::try_from(id).ok()
    };
    let mut added = Vec::new();
    if let Some(Nbt::Compound(levels)) = of("enchantments") {
        let levels = levels
            .iter()
            .filter_map(|(name, level)| Some((known("enchantment", name)?, whole(level)?)));
        added.push(DataComponent::Enchantments(levels.collect()));
    }
    if let Some(on) = of("enchantment_glint_override").and_then(whole) {
        added.push(DataComponent::EnchantmentGlintOverride(on != 0));
    }
    added.extend(
        of("dyed_color")
            .and_then(whole)
            .map(DataComponent::DyedColor),
    );
    let trim = of("trim").and_then(|trim| {
        let id = |key: &str| known(&format!("trim_{key}"), trim.get(key)?.as_str()?);
        Some(DataComponent::Trim(Box::new(ArmorTrim {
            material: RegistryHolder::Registry(id("material")?),
            pattern: RegistryHolder::Registry(id("pattern")?),
        })))
    });
    added.extend(trim);
    added
}

/// How much smaller than elsewhere a mob is in its cage: what is larger than a block fits into it.
fn shrink(name: &str, kind: &Kind, mob: &Entity) -> f32 {
    let factor = match mob.metadata.get(&16) {
        Some(EntityDataValue::Int(size)) if name.ends_with("slime") || name.ends_with("cube") => {
            *size as f32
        }
        _ if kind.is_baby(mob) => baby_hitbox_scale(name),
        _ => 1.0,
    };
    let (width, height) = entity_size(name).map_or((0.0, 0.0), |size| (size.width, size.height));
    ROOM / (width.max(height) * factor).max(1.0)
}

impl EntitiesV774Client {
    /// The camera's eye in the space the quads are made in.
    pub(super) fn eye(&self, scene: &EntityScene<'_>) -> Vec3 {
        match &self.in_cage {
            Some(cage) => cage.eye,
            None => scene.camera.eye_offset(),
        }
    }

    /// Draws the mobs in the cages, `partial` of a tick after the last one.
    pub fn draw_cages(&mut self, scene: &EntityScene<'_>, partial: f32, mesh: &mut EntityMeshV774) {
        if self.cages.cages.is_empty() {
            return;
        }
        let cages = std::mem::take(&mut self.cages);
        let origin = scene.camera.render_origin().as_dvec3();
        let (frustum, max_distance) = scene.view();
        self.dropped.look_from(None);
        mesh.hide_shadows(true);
        for (at, cage) in &cages.cages {
            let Some(mob) = cage.mob.and_then(|id| cages.mobs.get(id)) else {
                continue;
            };
            let corner = (DVec3::from(at.map(f64::from)) - origin).as_vec3();
            let eye = scene.camera.eye_offset();
            if corner.distance_squared(eye) > max_distance * max_distance
                || !frustum.intersects_aabb(corner - Vec3::splat(0.5), corner + Vec3::splat(1.5))
                || matches!(cage.kind.role, Role::Other)
            {
                continue;
            }
            let turn = cage.turn_at(partial);
            let place = Mat4::from_translation(corner + Vec3::new(0.5, LIFT, 0.5))
                * Mat4::from_rotation_y(turn.to_radians())
                * Mat4::from_rotation_x(LEAN.to_radians())
                * Mat4::from_scale(Vec3::splat(shrink(&cage.name, &cage.kind, mob)));
            mesh.set_pose(Some(place));
            let [x, y, z] = *at;
            self.in_cage = Some(InCage {
                light: [
                    scene.world.sky_light(x, y, z).unwrap_or(15),
                    scene.world.block_light(x, y, z).unwrap_or(0),
                ],
                eye: place.inverse().transform_point3(eye),
            });
            let middle = DVec3::from(at.map(|v| f64::from(v) + 0.5));
            let pose = standing(mob.position, partial);
            self.draw_living(
                scene,
                mob,
                &cage.name,
                &cage.kind,
                &pose,
                middle,
                Vec3::ZERO,
                mesh,
            );
        }
        self.in_cage = None;
        mesh.set_pose(None);
        mesh.hide_shadows(self.shadows_off);
        mesh.set_light_tint(None);
        self.cages = cages;
    }
}

/// The pose of a mob that does nothing: the real one never gets older than the current tick.
fn standing(position: [f64; 3], partial: f32) -> EntityPose {
    EntityPose {
        position,
        body_yaw: 0.0,
        head_yaw: 0.0,
        pitch: 0.0,
        limb_swing: 0.0,
        limb_amount: 0.0,
        age: partial,
        swing: 0.0,
        swing_off_hand: false,
        hurt: false,
        swim: 0.0,
        gliding: None,
        using: None,
        velocity: [0.0; 3],
        wings: [0.0; 3],
        cape_lag: [0.0; 3],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spawner_turns_faster_the_nearer_the_next_mob_is() {
        // Degrees a tick between two recorded frames, at the delay the spawner had there.
        for (delay, recorded) in [
            (20_000, 0.5),
            (278, 20.91),
            (181, 26.2),
            (69, 37.17),
            (0, 50.0),
        ] {
            assert!((turn_in_a_tick(delay) - recorded).abs() < 0.3, "{delay}");
        }
        assert_eq!(turn_in_a_tick(-5), 50.0);
        let mut cage = Cage::new();
        cage.delay = i32::MIN;
        assert_eq!(cage.count_down(), 50.0);
    }

    /// The turn in frames of `1.21.11-shots-spawner-mob/01_turn`, ticks after the spawner appeared
    /// with 300 and with 60 ticks to go.
    #[test]
    fn a_cage_turns_as_far_as_the_real_one() {
        let frames = [
            (300, 4, 0.82, 76.773),
            (300, 19, 0.78, 23.229),
            (300, 52, 0.44, 6.81),
            (300, 119, 0.92, 199.113),
            (300, 228, 0.1, 303.362),
            (60, 4, 0.82, 148.311),
            (60, 52, 0.44, 49.327),
            (60, 174, 0.68, 33.42),
            (60, 228, 0.1, 184.42),
        ];
        for (delay, ticks, partial, recorded) in frames {
            let mut cage = Cage::new();
            cage.delay = delay;
            for _ in 0..ticks {
                let step = cage.count_down();
                cage.turn_by(step);
            }
            let off = (cage.turn_at(partial) - recorded + 540.0).rem_euclid(360.0) - 180.0;
            assert!(off.abs() < 0.3, "{delay} {ticks}: {off}");
        }
    }

    #[test]
    fn large_mobs_shrink_into_the_cage_and_small_ones_keep_their_size() {
        let mut mobs = EntityStore::new();
        let mut scale = |name: &str, entries: Vec<EntityDataEntry>| {
            mobs.spawn(&SpawnEntity {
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
            mobs.apply_metadata(&SetEntityData {
                entity_id: 1,
                entries,
            });
            shrink(name, &Kind::of(name), mobs.get(1).unwrap())
        };
        // Recorded: scale of the model matrix.
        for (name, recorded) in [
            ("minecraft:chicken", 0.53125),
            ("minecraft:zombie", 0.27244),
            ("minecraft:iron_golem", 0.19676),
            ("minecraft:enderman", 0.18319),
            ("minecraft:ghast", 0.13281),
        ] {
            assert!((scale(name, Vec::new()) - recorded).abs() < 1e-4, "{name}");
        }
        let size = |size| Nbt::Compound(vec![("Size".into(), Nbt::Int(size))]);
        let slime = entity_data("minecraft:slime", &size(3), &RegistryLookups::default());
        // The slime's own size of 4 is in the recorded 1.02061 as well.
        assert!((scale("minecraft:slime", slime) * 4.0 - 1.02061).abs() < 2e-3);
    }

    fn text(value: &str) -> Nbt {
        Nbt::String(value.into())
    }

    fn compound(entries: &[(&str, Nbt)]) -> Nbt {
        Nbt::Compound(
            entries
                .iter()
                .map(|(key, value)| ((*key).into(), value.clone()))
                .collect(),
        )
    }

    fn registries(names: &[(&str, &[&str])]) -> RegistryLookups {
        let mut registries = RegistryLookups::default();
        for (registry, names) in names {
            let names: Vec<String> = names.iter().map(|name| full_name(name)).collect();
            registries.set_names(&format!("minecraft:{registry}"), &names);
        }
        registries
    }

    /// `1.21.11-shots-round6/01_cage_looks`: kinds, a profession and what is worn come from the names
    /// the server's registries number.
    #[test]
    fn a_mob_in_a_cage_looks_as_its_data_say() {
        use EntityDataValue as V;
        let registries = registries(&[
            ("entity_type", &["zombie"]),
            ("item", &["air", "iron_chestplate"]),
            ("pig_variant", &["cold", "temperate", "warm"]),
            ("enchantment", &["mending", "protection"]),
            ("trim_material", &["amethyst", "gold"]),
            ("trim_pattern", &["bolt", "coast"]),
        ]);
        let one = |name: &str, data: &[(&str, Nbt)]| {
            let entries = entity_data(name, &compound(data), &registries);
            assert_eq!(entries.len(), 1, "{name}");
            (entries[0].index, entries[0].value.clone())
        };
        let cold = one("minecraft:pig", &[("variant", text("minecraft:cold"))]);
        assert_eq!(cold, (18, V::PigVariant(0)));
        let coat = one("minecraft:horse", &[("Variant", Nbt::Int(515))]);
        assert_eq!(coat, (18, V::Int(515)));
        // As `passive` reads them: the shorn bit above the colour of the wool.
        let shorn = [("Color", Nbt::Byte(14)), ("Sheared", Nbt::Byte(1))];
        assert_eq!(one("minecraft:sheep", &shorn), (17, V::Byte(0x1e)));
        let shell = one("minecraft:shulker", &[("Color", Nbt::Byte(5))]);
        assert_eq!(shell, (18, V::Byte(5)));
        let work = compound(&[
            ("profession", text("minecraft:librarian")),
            ("type", text("desert")),
            ("level", Nbt::Int(3)),
        ]);
        let (_, librarian) = one("minecraft:villager", &[("VillagerData", work)]);
        let villager = |kind, profession, level| V::VillagerData {
            kind,
            profession,
            level,
        };
        assert_eq!(librarian, villager(0, 9, 3));
        for data in [vec![], vec![("VillagerData", text("odd"))]] {
            assert_eq!(one("minecraft:zombie_villager", &data).1, villager(2, 0, 1));
        }

        let look = compound(&[
            (
                "minecraft:enchantments",
                compound(&[("minecraft:protection", Nbt::Int(1))]),
            ),
            ("minecraft:dyed_color", Nbt::Int(255)),
            (
                "minecraft:trim",
                compound(&[
                    ("material", text("minecraft:gold")),
                    ("pattern", text("coast")),
                ]),
            ),
        ]);
        let plate = compound(&[
            ("id", text("minecraft:iron_chestplate")),
            ("components", look),
        ]);
        let zombie = compound(&[("equipment", compound(&[("chest", plate)]))]);
        let mut mobs = EntityStore::new();
        let name = "minecraft:zombie";
        assert!(spawn(
            &mut mobs,
            1,
            name,
            [0.0; 3],
            Some(&zombie),
            &registries
        ));
        let worn = &mobs.get(1).unwrap().equipment[&4];
        assert_eq!((worn.item_id, worn.count), (1, 1));
        let trim = DataComponent::Trim(Box::new(ArmorTrim {
            material: RegistryHolder::Registry(1),
            pattern: RegistryHolder::Registry(1),
        }));
        let expected = [
            DataComponent::Enchantments(vec![(1, 1)]),
            DataComponent::DyedColor(255),
            trim,
        ];
        assert_eq!(worn.added, expected);
    }

    /// A server can name any kind of entity, also those that never stand in a real spawner.
    #[test]
    fn every_kind_of_entity_can_be_put_into_a_cage() {
        let names: Vec<&str> = mako_world_v774::sizes::names().collect();
        assert!(names.len() > 150 && names.contains(&"player") && names.contains(&"wither"));
        let mut world = World::new(mako_world_v774::Dimension::OVERWORLD);
        world.registries = registries(&[("entity_type", &names)]);
        let camera = mako_render::Camera::new(Vec3::new(0.5, 1.6, 4.0), 0.0, 0.0);
        let mut drawn = Vec::new();
        for name in names {
            for data in [
                compound(&[("id", text(name))]),
                compound(&[
                    ("id", text(name)),
                    ("Age", Nbt::Int(-1)),
                    ("IsBaby", Nbt::Byte(1)),
                    ("Size", Nbt::Int(i32::MAX)),
                    ("size", Nbt::Int(i32::MIN)),
                    ("Variant", Nbt::Int(i32::MIN)),
                    ("Color", Nbt::Byte(-128)),
                    ("CollarColor", Nbt::Int(i32::MIN)),
                    ("RabbitType", Nbt::Int(i32::MAX)),
                    ("Owner", Nbt::Int(0)),
                ]),
            ] {
                let mut client = EntitiesV774Client::default();
                let mut cage = Cage::new();
                let at = [0, 1, 0];
                let mobs = &mut client.cages.mobs;
                cage.show(Some(&data), at, FIRST_ID, mobs, &world.registries);
                assert!(cage.mob.is_some(), "{name}");
                client.cages.cages.insert(at, cage);
                let read = &mut |_: &str| None;
                client.prepare_passive(&world, [0.0; 3], 32.0, read);
                client.prepare_trims(&world, [0.0; 3], 32.0, read);
                let scene = EntityScene {
                    world: &world,
                    camera: &camera,
                    aspect: 1.0,
                    dt: 0.05,
                    local_id: 1,
                    viewer: super::super::Viewer::default(),
                    render_distance: 8,
                    water: None,
                };
                let mut mesh = EntityMeshV774::default();
                client.draw_cages(&scene, 0.5, &mut mesh);
                if !mesh.is_empty() {
                    drawn.push(name);
                }
            }
        }
        for name in [
            "zombie",
            "player",
            "iron_golem",
            "arrow",
            "tnt",
            "chest_minecart",
        ] {
            assert!(drawn.contains(&name), "{name}: {drawn:?}");
        }
    }

    #[test]
    fn odd_data_from_a_server_is_no_mob_or_a_plain_one() {
        let data = Nbt::Compound(vec![
            ("Size".into(), Nbt::Int(i32::MAX)),
            ("Age".into(), Nbt::String("old".into())),
        ]);
        let entries = entity_data("minecraft:slime", &data, &RegistryLookups::default());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].value, EntityDataValue::Int(127));
        assert!(entity_data("minecraft:pig", &data, &RegistryLookups::default()).is_empty());
    }
}
