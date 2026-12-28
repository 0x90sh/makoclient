//! The passive and neutral mobs (horses, cats, fish, golems, ...): models from
//! `mako_render::v774::passive_models`, drawn with layered, variant-dependent textures that are
//! loaded from the player's jar on demand into the shared rows of the entity sheet (`sheet_pool`).

use glam::{Mat4, Vec3};
use mako_assets::{Image, decode_png};
use mako_render::v774::farm_animals;
use mako_render::v774::passive_models::{BASE, CAT_NAMES, PModel, WOLF_NAMES};
use mako_render::v774::{
    DRAGON_DISSOLVE, DRAGON_EYES, DRAGON_EYES_AT, DRAGON_TEX_SIZE, DRAGON_TEXTURE, DragonPose,
    EntityMeshV774, Look, MAX_PARTS, MobPose, MobQuad, drop_lower_lip, is_dragon, keep_dragon_eyes,
    pose_dragon, state_model,
};
use mako_world_v774::Entity;
use mako_world_v774::World;
use mako_world_v774::flight::dragon_sits;
use rustc_hash::{FxHashMap, FxHashSet};

use super::kinds::ById;
use super::visibility::Body;
use super::{EntitiesV774Client, EntityScene, dragon_slot, entity_in_water, holders};
use crate::v774_game::sheet::Area;
use crate::v774_game::sheet_pool::{DECORATION, POOL_CELLS, SheetPool, Upload};

#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    slot: u16,
    /// Where the texture starts inside its cell, in texels; before it for the dragon's eyes, of
    /// which only a part is loaded.
    shift: [i32; 2],
    size: [u32; 2],
}

/// The dragon's texture has cells of its own, which dragon heads use too.
fn fixed_placement(path: &str) -> Option<Placement> {
    (path == DRAGON_TEXTURE).then(|| Placement {
        slot: dragon_slot(),
        shift: [0, 0],
        size: DRAGON_TEX_SIZE,
    })
}

/// The dragon's texture and the one whose alpha says when each of its texels goes.
struct Dissolving {
    skin: Image,
    order: Image,
}

/// Stands for the dragon's texture with holes.
const DISSOLVED: &str = "dissolved dragon";
/// How long a dragon dies, in ticks: a texel is gone once its alpha in `dragon_exploding.png` is
/// under the share of this that has passed. Drawn over two real frames with every other limit, 62
/// and 126 of 255 fit best at 48.8 and 98.7 ticks (`1.21.11-shots-newmobs/dragon_die`).
const DYING_TICKS: f32 = 200.0;

/// How many textures are loaded in a frame, near mobs first, so that a zoo that comes into view does not
/// stop the game.
const LOADS: usize = 16;
/// Textures with a longer side are drawn at a half, a third and so on of their size.
const LARGEST: u32 = 256;

struct Textures {
    pool: SheetPool,
    /// The size every texture met so far takes on the sheet.
    sizes: FxHashMap<&'static str, [u32; 2]>,
    dissolving: Option<Dissolving>,
    /// How much of the dragon that lies on the sheet is gone, of 255.
    dissolved: u8,
    failed: FxHashSet<&'static str>,
    /// What this frame shows and is not on the sheet, with how near it is.
    missing: FxHashMap<&'static str, u32>,
    uploads: Vec<Upload>,
}

impl Default for Textures {
    fn default() -> Self {
        Self {
            pool: SheetPool::new(Area::Pool.start(), POOL_CELLS),
            sizes: FxHashMap::default(),
            dissolving: None,
            dissolved: 0,
            failed: FxHashSet::default(),
            missing: FxHashMap::default(),
            uploads: Vec::new(),
        }
    }
}

impl Textures {
    /// Puts the dragon's texture without the texels that are gone on the sheet.
    fn dissolve(&mut self, share: f32, rank: u32, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) {
        let gone = (share.clamp(0.0, 1.0) * 255.0) as u8;
        let held = self.pool.touch(DISSOLVED, rank);
        if held && self.dissolved == gone || self.failed.contains(DISSOLVED) {
            return;
        }
        if self.dissolving.is_none() {
            let mut load = |path| {
                read(path)
                    .and_then(|bytes| decode_png(&bytes).ok())
                    .filter(|image| [image.width, image.height] == DRAGON_TEX_SIZE)
            };
            let (Some(skin), Some(order)) = (load(DRAGON_TEXTURE), load(DRAGON_DISSOLVE)) else {
                self.failed.insert(DISSOLVED);
                return;
            };
            self.dissolving = Some(Dissolving { skin, order });
        }
        let Some(Dissolving { skin, order }) = &self.dissolving else {
            return;
        };
        let Some(at) = self.pool.insert(DISSOLVED, DRAGON_TEX_SIZE, rank) else {
            return;
        };
        let mut left = skin.clone();
        let (texels, _) = left.rgba.as_chunks_mut::<4>();
        let (orders, _) = order.rgba.as_chunks::<4>();
        for (texel, order) in texels.iter_mut().zip(orders) {
            if order[3] < gone {
                texel[3] = 0;
            }
        }
        self.uploads.push((at, left));
        self.dissolved = gone;
    }

    fn get(&self, path: &'static str) -> Option<Placement> {
        fixed_placement(path).or_else(|| {
            let place = self.pool.get(path)?;
            let mut shift = place.shift.map(|v| v as i32);
            let mut size = place.size;
            if path == DRAGON_EYES {
                shift = [0, 1].map(|i| shift[i] - DRAGON_EYES_AT[i] as i32);
                size = DRAGON_TEX_SIZE;
            }
            let slot = place.slot;
            Some(Placement { slot, shift, size })
        })
    }

    /// Keeps `path` on the sheet, or remembers that it is missing there.
    fn want(&mut self, path: &'static str, rank: u32) {
        let known = fixed_placement(path).is_some() || self.failed.contains(path);
        if !known && !self.pool.touch(path, rank) {
            let nearest = self.missing.entry(path).or_insert(rank);
            *nearest = rank.min(*nearest);
        }
    }

    /// Loads what is missing, as far as there is room beside what this frame shows.
    fn load_missing(&mut self, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) {
        if self.missing.is_empty() {
            return;
        }
        let mut missing: Vec<_> = self.missing.drain().collect();
        missing.sort_unstable_by_key(|&(path, rank)| (rank, path));
        let mut loads = 0;
        for (path, rank) in missing {
            if loads == LOADS {
                break;
            }
            // Without room a texture is not read again in every frame.
            let mut at = None;
            if let Some(&size) = self.sizes.get(path) {
                at = self.pool.insert(path, size, rank);
                if at.is_none() {
                    continue;
                }
            }
            loads += 1;
            let Some(image) = load(path, read) else {
                self.pool.remove(path);
                self.failed.insert(path);
                continue;
            };
            let size = [image.width, image.height];
            if self.sizes.insert(path, size) != Some(size) {
                at = self.pool.insert(path, size, rank);
            }
            if let Some(at) = at {
                self.uploads.push((at, image));
            }
        }
    }
}

fn load(path: &str, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<Image> {
    let image = decode_png(&read(path)?).ok()?;
    if path == DRAGON_EYES {
        let [x, y] = DRAGON_EYES_AT;
        return ([image.width, image.height] == DRAGON_TEX_SIZE)
            .then(|| crop(&image, x, y, 128, 128));
    }
    let long = image.width.max(image.height);
    if image.width == 0 || image.height == 0 {
        return None;
    }
    Some(match long.div_ceil(LARGEST) {
        1 => image,
        times => shrunk(&image, times),
    })
}

/// Every `times`-th texel of every `times`-th row.
fn shrunk(image: &Image, times: u32) -> Image {
    let [width, height] = [image.width, image.height].map(|side| (side / times).max(1));
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let at = ((y * times * image.width + x * times) * 4) as usize;
            rgba.extend_from_slice(&image.rgba[at..at + 4]);
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

fn crop(image: &Image, x: u32, y: u32, w: u32, h: u32) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in 0..h {
        let at = (((y + row) * image.width + x) * 4) as usize;
        rgba.extend_from_slice(&image.rgba[at..at + (w * 4) as usize]);
    }
    Image {
        width: w,
        height: h,
        rgba,
    }
}

/// The name that lets the wool of a sheep go through all colours.
const RAINBOW: &str = "jeb_";

/// The passive or vehicle model of the entity type `name`.
pub fn model_of(name: &str) -> Option<&'static PModel> {
    mako_render::v774::passive_model(name)
        .or_else(|| mako_render::v774::vehicle_model(name).map(|(model, _)| model))
}

/// How far each paddle of a boat has rowed, in radians, and the age it was last advanced at.
#[derive(Debug, Clone, Copy, Default)]
struct Rowing {
    time: [f32; 2],
    age: f32,
}

/// The rowing time gained a tick while a paddle is in the water.
const ROW_STEP: f32 = std::f32::consts::PI / 8.0;

/// How far a minecart leans (degrees, nose up positive) on the rail under it: the real client
/// tilts a cart with the rail's slope (the entity's own pitch stays 0), 45 degrees on an
/// ascending rail, toward the way the cart faces.
fn rail_lean(view: Option<&mako_physics_v774::WorldCollider<'_>>, at: [f64; 3], yaw: f32) -> f32 {
    let Some(view) = view else {
        return 0.0;
    };
    let (x, z) = (at[0].floor() as i32, at[2].floor() as i32);
    let y = at[1].floor() as i32;
    for y in [y, y - 1] {
        let Some(state) = view.world.block(x, y, z) else {
            continue;
        };
        if !view
            .registry
            .short_name(state)
            .is_some_and(|name| name.ends_with("rail"))
        {
            continue;
        }
        let uphill = match view.registry.property(state, "shape") {
            Some("ascending_east") => [1.0, 0.0],
            Some("ascending_west") => [-1.0, 0.0],
            Some("ascending_north") => [0.0, -1.0],
            Some("ascending_south") => [0.0, 1.0],
            _ => return 0.0,
        };
        let (sin, cos) = yaw.to_radians().sin_cos();
        let facing = -sin * uphill[0] + cos * uphill[1];
        return if facing >= 0.0 { 45.0 } else { -45.0 };
    }
    0.0
}

#[derive(Default)]
pub struct Passive {
    rowing: FxHashMap<i32, Rowing>,
    textures: Textures,
    models: ById<Option<&'static PModel>>,
    /// The mount of each rider this frame.
    riders: FxHashMap<i32, i32>,
    quads: Vec<MobQuad>,
    mats: Option<Box<[Mat4; MAX_PARTS]>>,
}

impl Passive {
    /// Lists who rides what; call once per frame (the list is reused).
    pub fn collect_riders(&mut self, world: &World) {
        self.riders.clear();
        for entity in world.entities.iter() {
            for &rider in &entity.passengers {
                self.riders.entry(rider).or_insert(entity.id);
            }
        }
    }

    /// The mount of `rider`, when it has one this frame.
    pub fn mount_of(&self, rider: i32) -> Option<i32> {
        self.riders.get(&rider).copied()
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, Upload> {
        self.textures.uploads.drain(..)
    }
}

/// The equipment slot of body armour, carpets and harnesses.
const BODY_SLOT: u8 = 6;

/// The `body_item` of a body item worn by the mob `short`: horse armour 1 (leather) to 6 (copper),
/// nautilus armour 1 (iron) to 5 (copper), or a llama's carpet or happy ghast's harness 8 plus the
/// dye index.
fn body_item_of(short: &str, item: &str) -> u8 {
    const NAUTILUS_ARMOUR: [&str; 5] = [
        "iron_nautilus_armor",
        "golden_nautilus_armor",
        "diamond_nautilus_armor",
        "netherite_nautilus_armor",
        "copper_nautilus_armor",
    ];
    const ARMOUR: [&str; 6] = [
        "leather_horse_armor",
        "iron_horse_armor",
        "golden_horse_armor",
        "diamond_horse_armor",
        "netherite_horse_armor",
        "copper_horse_armor",
    ];
    const DYES: [&str; 16] = [
        "white",
        "orange",
        "magenta",
        "light_blue",
        "yellow",
        "lime",
        "pink",
        "gray",
        "light_gray",
        "cyan",
        "purple",
        "blue",
        "brown",
        "green",
        "red",
        "black",
    ];
    let armour: &[&str] = match short {
        "nautilus" | "zombie_nautilus" => &NAUTILUS_ARMOUR,
        _ => &ARMOUR,
    };
    if short == "wolf" {
        return u8::from(item == "wolf_armor");
    }
    if let Some(i) = armour.iter().position(|a| *a == item) {
        return i as u8 + 1;
    }
    let dyed = if short == "happy_ghast" {
        "_harness"
    } else {
        "_carpet"
    };
    item.strip_suffix(dyed)
        .and_then(|dye| DYES.iter().position(|d| *d == dye))
        .map_or(0, |i| i as u8 + 8)
}

/// The share of its health a living entity has lost, 0 while the server says nothing of it.
fn wounds(world: &World, entity: &Entity) -> f32 {
    use mako_protocol::v774::metadata::EntityDataValue;
    let most = world
        .registries
        .id("minecraft:attribute", "minecraft:max_health")
        .and_then(|id| entity.attributes.get(&(id as i32)))
        .map(|attribute| attribute.value() as f32);
    match (entity.metadata.get(&9), most) {
        (Some(EntityDataValue::Float(health)), Some(most)) if most > 0.0 && health.is_finite() => {
            (1.0 - health / most).clamp(0.0, 1.0)
        }
        _ => 0.0,
    }
}

/// What the entity data of `entity` says about its look. The indices are those of the 1.21.11
/// entity data of each type, read from the real client's synced data (checklist row).
pub fn look_of(name: &str, world: &World, entity: &Entity) -> Look {
    use mako_protocol::v774::metadata::EntityDataValue as V;
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let meta = |index: u8| entity.metadata.get(&index);
    let int = |index: u8| match meta(index) {
        Some(V::Int(v)) => Some(*v),
        _ => None,
    };
    let byte = |index: u8| match meta(index) {
        Some(V::Byte(v)) => *v,
        _ => 0,
    };
    let flag = |index: u8| matches!(meta(index), Some(V::Boolean(true)));
    let registry_name = |registry: &str, index: u8| -> Option<&str> {
        let id = match meta(index) {
            Some(
                V::CatVariant(id)
                | V::WolfVariant(id)
                | V::FrogVariant(id)
                | V::PigVariant(id)
                | V::CowVariant(id)
                | V::ChickenVariant(id)
                | V::ZombieNautilusVariant(id),
            ) => *id,
            _ => return None,
        };
        world.registries.name(registry, id)
    };
    let mut look = Look::default();
    if let Some((_, wood)) = mako_render::v774::vehicle_model(name) {
        look.variant = wood;
        return look;
    }
    // Equipment slots 6 (body armour or carpet) and 7 (saddle), as the real client sends them.
    let worn = |slot: u8| {
        entity
            .equipment
            .get(&slot)
            .filter(|stack| stack.count > 0 && stack.item_id != 0)
            .and_then(|stack| world.item_name(stack.item_id).map(|name| (name, stack)))
    };
    look.saddled = worn(7).is_some();
    look.ridden = !entity.passengers.is_empty();
    let mut dyed = false;
    if let Some((item, stack)) = worn(BODY_SLOT) {
        let item = item.strip_prefix("minecraft:").unwrap_or(item);
        look.body_item = body_item_of(short, item);
        if let Some(rgb) = stack.added.iter().find_map(|c| match c {
            mako_protocol::v774::slot::DataComponent::DyedColor(rgb) => {
                Some(*rgb as u32 & 0xff_ffff)
            }
            _ => None,
        }) {
            look.body_rgb = rgb;
            dyed = true;
        }
    }
    look.chested = matches!(short, "llama" | "trader_llama" | "donkey" | "mule") && flag(18);
    match short {
        "cat" => {
            // A cat whose variant was never sent has the default one: black (measured).
            look.variant = 1;
            if let Some(name) = registry_name("minecraft:cat_variant", 19) {
                let short = name.strip_prefix("minecraft:").unwrap_or(name);
                look.variant = CAT_NAMES.iter().position(|n| *n == short).unwrap_or(0) as u8;
            }
            let flags = byte(17);
            look.sitting = flags & 1 != 0;
            look.tame = flags & 4 != 0;
            if look.tame {
                look.collar = int(22).unwrap_or(14).clamp(0, 15) as i8;
            }
        }
        "rabbit" => {
            look.variant = match int(17) {
                Some(99) => 7,
                Some(v) => v.clamp(0, 6) as u8,
                None => 0,
            };
        }
        "fox" => {
            look.variant = u8::from(int(17) == Some(1));
            look.sleeping = byte(18) & 0x20 != 0;
            look.sitting = byte(18) & 0x01 != 0;
            look.creeps = byte(18) & 0x04 != 0;
            look.dives = byte(18) & 0x10 != 0;
            look.stuck = byte(18) & 0x40 != 0;
        }
        "bee" => {
            let flags = byte(17);
            look.angry = flags & 0x02 != 0;
            look.flag = flags & 0x08 != 0;
            look.stung = flags & 0x04 != 0;
        }
        "horse" => {
            let v = int(18).unwrap_or(0);
            look.variant = (v & 0xff).clamp(0, 6) as u8;
            look.marking = ((v >> 8) & 0xff).clamp(0, 4) as u8;
        }
        "llama" | "trader_llama" => {
            look.variant = int(20).unwrap_or(0).clamp(0, 3) as u8;
        }
        "camel" | "camel_husk" => {
            // Negative last pose change tick: the camel sits (measured with `LastPoseTick`).
            look.sitting = matches!(meta(19), Some(V::Long(t)) if *t < 0);
        }
        // The pumpkin bit is set by default (measured: the default byte is 0x10).
        "snow_golem" => {
            look.flag = meta(16).is_none_or(|v| matches!(v, V::Byte(b) if b & 0x10 != 0))
        }
        "bat" => look.hanging = byte(16) & 1 != 0,
        "goat" => {
            look.flag = flag(17);
            // Entity data 18 and 19 say which horns the goat still has (both set by default).
            look.horns = u8::from(!matches!(meta(18), Some(V::Boolean(false))))
                | u8::from(!matches!(meta(19), Some(V::Boolean(false)))) << 1;
        }
        "turtle" => look.flag = flag(17),
        "wolf" => {
            if let Some(name) = registry_name("minecraft:wolf_variant", 22) {
                let short = name.strip_prefix("minecraft:").unwrap_or(name);
                look.variant = WOLF_NAMES.iter().position(|n| *n == short).unwrap_or(3) as u8;
            } else {
                look.variant = 3;
            }
            look.tame = byte(17) & 4 != 0;
            look.sitting = byte(17) & 1 != 0;
            look.angry = matches!(meta(21), Some(V::Long(t)) if *t > 0);
            look.flag = dyed;
            look.wounds = wounds(world, entity);
            if look.tame {
                look.collar = int(20).unwrap_or(14).clamp(0, 15) as i8;
            }
        }
        "frog" => {
            // Measured: the variant ids are 0 cold, 1 temperate (default), 2 warm.
            look.variant = match registry_name("minecraft:frog_variant", 17) {
                Some(n) if n.ends_with("cold") => 0,
                Some(n) if n.ends_with("warm") => 2,
                Some(_) => 1,
                None => match meta(17) {
                    Some(V::FrogVariant(0)) => 0,
                    Some(V::FrogVariant(2)) => 2,
                    _ => 1,
                },
            };
        }
        "axolotl" => look.variant = int(17).unwrap_or(0).clamp(0, 4) as u8,
        "pufferfish" => look.puff = int(17).unwrap_or(0).clamp(0, 2) as u8,
        "tropical_fish" => {
            let v = int(17).unwrap_or(0);
            look.variant = u8::from(v & 0xff != 0);
            look.marking = ((v >> 8) & 0xff).clamp(0, 5) as u8;
            look.body_colour = ((v >> 16) & 0xff).clamp(0, 15) as u8;
            look.pattern_colour = ((v >> 24) & 0xff).clamp(0, 15) as u8;
        }
        // The kinds are entries of a registry; one this client does not know looks like the common one.
        "cow" | "chicken" => {
            let registry = if short == "cow" {
                "minecraft:cow_variant"
            } else {
                "minecraft:chicken_variant"
            };
            look.variant = match registry_name(registry, 17) {
                Some(kind) if kind.ends_with("cold") => 0,
                Some(kind) if kind.ends_with("warm") => 2,
                _ => 1,
            };
        }
        "sheep" => {
            let wool = byte(17);
            look.variant = wool as u8 & 0x0f;
            look.flag = wool & 0x10 != 0;
            // In motion its colours follow its age (`draw_passive`).
            look.wool = match super::plain_name(entity) {
                Some(RAINBOW) => farm_animals::rainbow_wool(1.0),
                _ => farm_animals::wool(look.variant),
            };
        }
        "shulker" => {
            look.variant = match meta(18) {
                Some(V::Byte(colour @ 0..=15)) => *colour as u8,
                _ => 16,
            };
            if let Some(V::Direction(side @ 0..=5)) = meta(16) {
                look.side = *side as u8;
            }
        }
        "mooshroom" => look.variant = u8::from(int(17).unwrap_or(0) != 0),
        "panda" => {
            let main = byte(20);
            let hidden = byte(21);
            let recessive = |g: i8| g == 4 || g == 5;
            look.variant = if recessive(main) && main != hidden {
                0
            } else {
                main.clamp(0, 6) as u8
            };
        }
        "pig" => {
            // Measured: 18 holds the pig variant id (0 cold, 1 temperate, 2 warm).
            look.variant = match registry_name("minecraft:pig_variant", 18) {
                Some(n) if n.ends_with("cold") => 0,
                Some(n) if n.ends_with("warm") => 2,
                Some(_) => 1,
                None => match meta(18) {
                    Some(V::PigVariant(0)) => 0,
                    Some(V::PigVariant(2)) => 2,
                    _ => 1,
                },
            };
        }
        "zombie_nautilus" => {
            // Measured: 1 is `warm`, the one with corals.
            look.variant = match registry_name("minecraft:zombie_nautilus_variant", 20) {
                Some(n) => u8::from(n.ends_with("warm")),
                None => u8::from(matches!(meta(20), Some(V::ZombieNautilusVariant(1)))),
            };
        }
        "copper_golem" => {
            look.variant = match meta(16) {
                Some(V::WeatheringCopperGolemState(v)) => (*v).clamp(0, 3) as u8,
                _ => 0,
            };
        }
        "strider" => look.flag = flag(18),
        "armadillo" => {
            look.flag = matches!(meta(17), Some(V::ArmadilloState(1 | 2)));
        }
        "parrot" => {
            look.variant = int(19).unwrap_or(0).clamp(0, 4) as u8;
            look.sitting = byte(17) & 1 != 0;
        }
        _ => {}
    }
    look
}

fn is_baby(name: &str, entity: &Entity) -> bool {
    mako_world_v774::sizes::baby_metadata_index(name).is_some_and(|index| {
        matches!(
            entity.metadata.get(&index),
            Some(mako_protocol::v774::metadata::EntityDataValue::Boolean(
                true
            ))
        )
    })
}

impl EntitiesV774Client {
    /// Loads the textures the passive mobs within `range` of `center` need.
    pub fn prepare_passive(
        &mut self,
        world: &World,
        center: [f64; 3],
        range: f64,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let textures = &mut self.passive.textures;
        textures.pool.begin();
        self.passive.models.begin();
        for entity in world.entities.iter() {
            let name = || world.entity_kind_name(entity.kind);
            let Some(Some(model)) = self.passive.models.get(entity.kind, name, model_of) else {
                continue;
            };
            let away = entity.position.iter().zip(center);
            let distance: f64 = away.map(|(a, b)| (a - b) * (a - b)).sum();
            if distance > range * range {
                continue;
            }
            // Near mobs keep their textures when there is no room for all.
            let rank = (distance as u32).min(DECORATION - 1);
            let Some(name) = name() else {
                continue;
            };
            let look = look_of(name, world, entity);
            let model = state_model(model, &look, is_baby(name, entity));
            for layer in model.layers_of(&look).as_slice() {
                textures.want(layer.path, rank);
            }
            if is_dragon(model)
                && let Some(age) = self.motions.dying(entity.id)
            {
                textures.dissolve(age / DYING_TICKS, rank, read);
            }
        }
        textures.load_missing(read);
    }

    pub fn drain_passive_uploads(&mut self) -> std::vec::Drain<'_, Upload> {
        self.passive.drain_uploads()
    }

    /// Draws one passive mob; false when its textures are not loaded yet.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_passive(
        &mut self,
        scene: &EntityScene<'_>,
        entity: &Entity,
        name: &str,
        model: &'static PModel,
        motion: &mako_world_v774::EntityPose,
        position: Vec3,
        brightness: f32,
        body: Body,
        mesh: &mut EntityMeshV774,
    ) {
        let world = scene.world;
        let mut look = look_of(name, world, entity);
        let swimming_water = scene
            .water
            .as_ref()
            .is_some_and(|blocks| entity_in_water(blocks, motion.position));
        let mood = self.motions.mood(entity.id);
        (look.creep, look.ask, look.ram, look.hop) = (mood.creep, mood.ask, mood.ram, mood.hop);
        look.flap = mood.flap;
        (look.rears, look.grazes, look.wags) = (mood.rears, mood.grazes, mood.wags);
        look.holds = mood.holds;
        if name == "minecraft:copper_golem" {
            let item = entity.equipment.get(&super::dropped::MAIN_HAND);
            look.holds = f32::from(u8::from(item.is_some_and(|stack| !stack.is_empty())));
        }
        look.lid = mood.lid;
        look.paddle = self.pictures as f32 * 0.937;
        (look.lie, look.lie_tail, look.relax) = (mood.lie, mood.lie_tail, mood.relax);
        if name == "minecraft:sheep" && super::plain_name(entity) == Some(RAINBOW) {
            look.wool = farm_animals::rainbow_wool(motion.age);
        }
        let baby = is_baby(name, entity);
        let model = state_model(model, &look, baby);
        let upside_down = super::upside_down(world, entity, name);
        let pose = MobPose {
            position,
            body_yaw: motion.body_yaw,
            // The head turns the other way on an upside-down body.
            head_yaw: if upside_down {
                -motion.head_yaw
            } else {
                motion.head_yaw
            },
            head_pitch: if upside_down {
                -motion.pitch
            } else {
                motion.pitch
            },
            upside_down: if upside_down {
                crate::v774_server_hud::entity_height(name, entity) as f32 + 0.1
            } else {
                0.0
            },
            limb_swing: motion.limb_swing,
            limb_amount: motion.limb_amount,
            age: motion.age,
            swing: motion.swing,
            swing_off_hand: motion.swing_off_hand,
            on_ground: entity.on_ground,
            swim_in_water: swimming_water,
            baby,
            scale: self.attribute_scale(entity),
            ..MobPose::default()
        };
        let vehicle = mako_render::v774::is_vehicle(model).then(|| {
            let flag = |index: u8| {
                matches!(
                    entity.metadata.get(&index),
                    Some(mako_protocol::v774::metadata::EntityDataValue::Boolean(
                        true
                    ))
                )
            };
            let rowing = self.passive.rowing.entry(entity.id).or_default();
            let ticks = (motion.age - rowing.age).clamp(0.0, 4.0);
            rowing.age = motion.age;
            for (time, paddled) in rowing.time.iter_mut().zip([flag(11), flag(12)]) {
                *time = if paddled {
                    *time + ticks * row_step()
                } else {
                    0.0
                };
            }
            mako_render::v774::VehiclePose {
                position,
                yaw: self
                    .motions
                    .sample_yaw(entity.id)
                    .unwrap_or(motion.body_yaw),
                pitch: if model.name.ends_with("minecart") {
                    rail_lean(scene.water.as_ref(), motion.position, motion.body_yaw)
                } else {
                    motion.pitch
                },
                rowing: rowing.time,
                offset: super::vehicles::display_offset(name, entity),
            }
        });
        if name.ends_with("mooshroom") {
            // A baby mooshroom grows no mushrooms.
            look.flag = baby;
        }
        let mats = self
            .passive
            .mats
            .get_or_insert_with(|| Box::new([Mat4::IDENTITY; MAX_PARTS]));
        let flight = self.motions.flight(entity.id).filter(|_| is_dragon(model));
        match (&vehicle, flight) {
            (Some(vehicle), _) => mako_render::v774::pose_vehicle(model, vehicle, mats),
            (None, Some(flight)) => {
                let flight = flight.sample(self.motions.partial());
                let pose = DragonPose {
                    position,
                    flap: flight.flap,
                    sitting: dragon_sits(entity),
                    trail: flight.trail,
                };
                pose_dragon(&pose, mats);
            }
            (None, None) => model.pose_parts(&pose, &look, mats),
        }
        if vehicle.is_some()
            && let Some(opening) = mako_render::v774::hull_opening(model, mats)
        {
            mesh.push_water_mask(opening);
        }
        // A dying dragon does not turn red (`1.21.11-shots-newmobs/dragon_die`).
        let hurt = if is_dragon(model) {
            self.motions
                .get(entity.id)
                .is_some_and(|m| m.hurt_time() > 0)
        } else {
            motion.hurt
        };
        let dying = is_dragon(model) && self.motions.dying(entity.id).is_some();
        let layers = model.layers_of(&look);
        // Only recorded on a wolf (`1.21.11-shots-wolf-armour`).
        let glints = name == "minecraft:wolf"
            && entity.equipment.get(&BODY_SLOT).is_some_and(|stack| {
                !stack.is_empty() && crate::v774_hud::glints(stack, &world.registries)
            });
        for (index, layer) in layers.as_slice().iter().enumerate() {
            // A dying dragon's eyes no longer glow (`1.21.11-shots-dragon2/die_front`).
            if dying && layer.emissive {
                continue;
            }
            let see_through = body == Body::SeeThrough && index == 0;
            // Not drawn, but part of the outline: a mooshroom's mushrooms, a snow golem's pumpkin.
            let bare = body != Body::Shown && !layer.is_worn();
            if bare && !see_through && !mesh.has_outline() {
                continue;
            }
            let textures = &self.passive.textures;
            let dissolved = if dying { textures.get(DISSOLVED) } else { None };
            let Some(placement) = dissolved.or_else(|| textures.get(layer.path)) else {
                continue;
            };
            model.emit(
                mats,
                layer.mask,
                layer.grow,
                layer.tex_size,
                &mut self.passive.quads,
            );
            let eye = scene.camera.eye_offset();
            if model.two_sided {
                drop_lower_lip(&mut self.passive.quads, eye);
            }
            // A thin part (a fin, a wing, a bristle) is lit as the side that is seen
            // (`1.21.11-model-moves/a_fish_*`, oracle run 52124889723).
            PModel::face_eye(&mut self.passive.quads, eye);
            if glints && layer.is_worn() {
                mesh.push_armour_glint(&self.passive.quads, super::glint_slot());
            }
            let shift = [
                placement.shift[0] as f32 / placement.size[0] as f32,
                placement.shift[1] as f32 / placement.size[1] as f32,
            ];
            if shift != [0.0, 0.0] {
                for quad in &mut self.passive.quads {
                    for uv in &mut quad.uvs {
                        uv[0] += shift[0];
                        uv[1] += shift[1];
                    }
                }
            }
            if see_through {
                let light = if layer.emissive { 1.0 } else { brightness };
                mesh.push_see_through(&self.passive.quads, placement.slot, placement.size, light);
            }
            if bare {
                mesh.push_outline_only(&self.passive.quads, false, placement.slot, placement.size);
            } else if layer.emissive {
                if is_dragon(model) {
                    keep_dragon_eyes(&mut self.passive.quads);
                }
                mesh.push_emissive(&self.passive.quads, placement.slot, placement.size);
            } else {
                if layer.is_hidden_by_see_through() {
                    mesh.toggle_worn();
                }
                mesh.push_tinted(
                    &self.passive.quads,
                    false,
                    placement.slot,
                    placement.size,
                    brightness,
                    hurt && !layer.is_worn(),
                    layer.tint,
                );
                if layer.is_hidden_by_see_through() {
                    mesh.toggle_worn();
                }
            }
        }
        let _ = BASE;
        if holders::has_items(entity) {
            let part = |part: &str| model.part_index(part).map(|i| mats[i]);
            let hold = holders::passive_hold(name, part, &pose, look.sleeping, look.holds);
            if let Some(hold) = hold {
                mesh.toggle_worn();
                self.draw_passive_hold(world, entity, name, hold, brightness, mesh);
                mesh.toggle_worn();
            }
        }
        if let Some(vehicle) = &vehicle
            && let Some(content) = super::vehicles::content(name, entity)
        {
            let matrix = mako_render::v774::vehicles::content_matrix(vehicle);
            if let Some(left) = self.falling.cart_fuse(entity.id) {
                // A lit cart's TNT grows from the block's corner, not around its middle
                // (`1.21.11-shots-tnt-falling/t04_cart_lit`).
                let grown =
                    matrix * Mat4::from_scale(Vec3::splat(mako_render::v774::primed::swell(left)));
                let white = mako_render::v774::primed::flashes(left);
                self.dropped
                    .draw_primed(None, grown, [brightness; 3], white, mesh);
            } else {
                self.dropped.draw_content(content, matrix, brightness, mesh);
            }
        }
        // A leaning cart would show its flat shadow in mid-air.
        if !entity.is_invisible() && vehicle.as_ref().is_none_or(|v| v.pitch == 0.0) {
            let short = name.strip_prefix("minecraft:").unwrap_or(name);
            let radius = match super::shadow_size::recorded(short, baby) {
                Some(radius) => radius,
                None if short == "pufferfish" => super::shadow_size::pufferfish(look.puff),
                None if baby => model.shadow * 0.5,
                None => model.shadow,
            };
            let shadow = super::Shadow {
                feet: position.as_dvec3() + scene.camera.render_origin().as_dvec3(),
                radius: radius * pose.scale,
                strength: 1.0,
            };
            super::push_shadow(
                shadow,
                scene.camera,
                scene.water.as_ref(),
                &mut self.shadow_boxes,
                mesh,
            );
        }
    }
}

/// The rowing time gained a tick; the dev builds read `MAKO_ROW_STEP` to fit it to real frames.
fn row_step() -> f32 {
    #[cfg(feature = "dev")]
    if let Some(step) = std::env::var("MAKO_ROW_STEP")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
    {
        return step;
    }
    ROW_STEP
}

#[cfg(test)]
mod tests {
    use super::*;

    const WOODS: [&str; 10] = [
        "oak", "spruce", "birch", "jungle", "acacia", "cherry", "dark_oak", "pale_oak", "mangrove",
        "bamboo",
    ];

    /// Every texture that a mob or vehicle can show, with its size.
    fn all_textures() -> Vec<(&'static str, [u32; 2])> {
        let mut looks = vec![Look::default()];
        let each = |set: &dyn Fn(&mut Look, u8), count: u8| {
            (0..count)
                .map(|n| {
                    let mut look = Look::default();
                    set(&mut look, n);
                    look
                })
                .collect::<Vec<_>>()
        };
        looks.extend(each(&|look, n| look.marking = n, 8));
        looks.extend(each(&|look, n| look.body_item = n, 32));
        looks.extend(each(&|look, n| look.puff = n, 3));
        looks.extend(each(&|look, n| look.wounds = f32::from(n) / 10.0, 11));
        for n in 0..16 * 32 {
            let bit = |bit: usize| n >> (bit + 4) & 1 != 0;
            looks.push(Look {
                variant: n as u8 & 15,
                tame: bit(0),
                angry: bit(1),
                flag: bit(2),
                sleeping: bit(3),
                stung: bit(4),
                saddled: bit(3),
                chested: bit(1),
                ridden: bit(2),
                collar: if bit(0) { 14 } else { -1 },
                ..Look::default()
            });
        }
        for marking in 0..8 {
            for variant in 0..16 {
                looks.push(Look {
                    variant,
                    marking,
                    ..Look::default()
                });
            }
        }
        let boats = WOODS.iter().flat_map(|wood| {
            ["boat", "chest_boat", "raft", "chest_raft"]
                .map(|kind| format!("minecraft:{wood}_{kind}"))
        });
        let carts = ["minecraft:minecart", "minecraft:chest_minecart"].map(String::from);
        let mut textures = Vec::new();
        let mut meet = |model: &'static PModel, look: &Look| {
            for baby in [false, true] {
                for layer in state_model(model, look, baby).layers_of(look).as_slice() {
                    textures.push((layer.path, layer.tex_size));
                }
            }
        };
        for name in boats.chain(carts) {
            if let Some((model, variant)) = mako_render::v774::vehicle_model(&name) {
                meet(
                    model,
                    &Look {
                        variant,
                        ..Look::default()
                    },
                );
            }
        }
        for model in mako_render::v774::passive_models::models() {
            for look in &looks {
                meet(model, look);
            }
        }
        textures.sort_unstable();
        textures.dedup_by_key(|(path, _)| *path);
        textures.retain(|(path, _)| fixed_placement(path).is_none());
        textures
    }

    /// All kinds and variants in view at once, in whatever order they come, and then again after others
    /// have been there.
    #[test]
    fn every_kind_and_variant_finds_room_at_once() {
        let textures = all_textures();
        assert!(textures.len() > 170, "{}", textures.len());
        let mut pool = SheetPool::new(Area::Pool.start(), POOL_CELLS);
        let mut state = 7u64;
        for _ in 0..200 {
            let mut order: Vec<usize> = (0..textures.len()).collect();
            for i in (1..order.len()).rev() {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                order.swap(i, (state >> 33) as usize % (i + 1));
            }
            // A few leave, others come, then all are there.
            for shown in [
                &order[..order.len() / 3],
                &order[order.len() / 2..],
                &order[..],
            ] {
                pool.begin();
                for &i in shown {
                    pool.touch(textures[i].0, 0);
                }
                for &i in shown {
                    let (path, size) = textures[i];
                    let there = pool.touch(path, 0) || pool.insert(path, size, 0).is_some();
                    assert!(there, "{path} of {} textures", shown.len());
                }
            }
        }
    }

    #[test]
    fn a_texture_is_read_once_and_a_large_one_shrunk() {
        let png = |side: u32| {
            let rgba = (0..side * side)
                .flat_map(|i| [(i % side) as u8, 0, 0, 255])
                .collect();
            let image = Image {
                width: side,
                height: side,
                rgba,
            };
            mako_assets::encode_png(&image).unwrap()
        };
        let mut reads = 0;
        let mut textures = Textures::default();
        let mut read = |path: &str| {
            reads += 1;
            match path {
                "none" => None,
                "large" => Some(png(512)),
                _ => Some(png(64)),
            }
        };
        for _ in 0..3 {
            textures.pool.begin();
            for (rank, path) in ["cow", "large", "none", "cow"].into_iter().enumerate() {
                textures.want(path, rank as u32);
            }
            textures.load_missing(&mut read);
        }
        assert_eq!(reads, 3);
        assert_eq!(textures.get("cow").unwrap().size, [64, 64]);
        assert_eq!(textures.get("large").unwrap().size, [256, 256]);
        assert!(textures.get("none").is_none());
        let (_, large) = &textures.uploads[1];
        assert_eq!([large.rgba[4], large.rgba[8]], [2, 4]);
    }
}
