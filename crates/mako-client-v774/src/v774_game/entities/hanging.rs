//! Paintings, item frames (plain and glow) and experience orbs.
//!
//! All their textures come from the player's jar at runtime, the first time a
//! hanging entity is in range: the orb sheet, the frame wood and back (side by
//! side in one cell) and the painting back sit in fixed cells; painting
//! pictures go through a small ring of cells, one per variant in view.

use glam::{Mat4, Vec3};
use mako_assets::{Image, decode_png};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::slot::{RegistryHolder, Slot};
use mako_render::v774::hanging::{
    FRAME_TEX_SIZE, FrameModel, ORB_ALPHA, ORB_LIFT, ORB_SIZE, ORB_TEX_SIZE, PAINTING_BACK_SIZE,
    frame_item_matrix, frame_map_matrix, orb_quad, orb_tint, painting_quads,
};
use mako_render::v774::{CELL_SIZE, EntityMeshV774, MobQuad, SHEET_SLOTS};
use mako_world_v774::{Entity, World, is_resource_id};
use rustc_hash::{FxHashMap, FxHashSet};

use super::projectile_end;

pub const PAINTING: &str = "minecraft:painting";
pub const ITEM_FRAME: &str = "minecraft:item_frame";
pub const GLOW_ITEM_FRAME: &str = "minecraft:glow_item_frame";
pub const EXPERIENCE_ORB: &str = "minecraft:experience_orb";

const PAINTING_VARIANTS: &str = "minecraft:painting_variant";
const ORB_PATH: &str = "assets/minecraft/textures/entity/experience_orb.png";
const WOOD_PATH: &str = "assets/minecraft/textures/block/birch_planks.png";
const FRAME_BACK_PATH: &str = "assets/minecraft/textures/block/item_frame.png";
const GLOW_BACK_PATH: &str = "assets/minecraft/textures/block/glow_item_frame.png";
const FRAME_MODEL_PATH: &str = "assets/minecraft/models/block/template_item_frame.json";
/// The frame with a map in it: one flat plate and a border all around.
const FRAME_MAP_MODEL_PATH: &str = "assets/minecraft/models/block/template_item_frame_map.json";
const PAINTING_BACK_PATH: &str = "assets/minecraft/textures/painting/back.png";
/// Metadata indices below this belong to the base entity (air supply, name, ...).
const FIRST_OWN_INDEX: u8 = 8;
/// Painting variants in view at once.
pub const PAINTING_RING_SLOTS: usize = 16;
const MAX_VARIANTS: usize = 256;
/// The longest side of a painting (Minecraft Wiki, Painting variant definition).
const MAX_PAINTING_BLOCKS: i32 = 16;
/// Experience orbs hover a little above their position.
const ORB_CENTRE: f32 = ORB_LIFT + ORB_SIZE * 0.25;
/// What a painting without a variant shows (the protocol's default).
const DEFAULT_VARIANT: &str = "kebab";

const ORB_CELL: u16 = 0;
const FRAME_CELL: u16 = 1;
const GLOW_CELL: u16 = 2;
const BACK_CELL: u16 = 3;
const RING_CELL: u16 = 4;

/// The first texture cell of the hanging entities, after the armour, projectile and fire cells.
pub fn hanging_start() -> u16 {
    projectile_end()
}

/// How many cells the hanging entities use.
pub const CELLS: u16 = RING_CELL + PAINTING_RING_SLOTS as u16;

/// The kind of hanging or orb entity a registry name is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Painting,
    ItemFrame,
    GlowItemFrame,
    Orb,
}

pub fn kind_of(name: &str) -> Option<Kind> {
    match name {
        PAINTING => Some(Kind::Painting),
        ITEM_FRAME => Some(Kind::ItemFrame),
        GLOW_ITEM_FRAME => Some(Kind::GlowItemFrame),
        EXPERIENCE_ORB => Some(Kind::Orb),
        _ => None,
    }
}

/// The facing of a frame or painting: the Direction metadata when the server
/// sends one, else the spawn packet's data.
pub fn direction_of(entity: &Entity) -> i32 {
    entity
        .metadata
        .values()
        .find_map(|v| match v {
            EntityDataValue::Direction(d) => Some(*d),
            _ => None,
        })
        .unwrap_or(entity.data)
}

/// The first VarInt of the entity's own metadata (a frame's rotation, an
/// orb's value), by index so it does not matter which one the version uses.
fn own_int(entity: &Entity) -> Option<i32> {
    entity
        .metadata
        .iter()
        .filter(|(index, _)| **index >= FIRST_OWN_INDEX)
        .filter_map(|(index, v)| match v {
            EntityDataValue::Int(n) => Some((*index, *n)),
            _ => None,
        })
        .min_by_key(|(index, _)| *index)
        .map(|(_, n)| n)
}

/// The stack inside an item frame.
pub fn frame_stack(entity: &Entity) -> Option<&Slot> {
    entity.metadata.values().find_map(|v| match v {
        EntityDataValue::ItemStack(slot) if !slot.is_empty() => Some(&**slot),
        _ => None,
    })
}

pub fn orb_value(entity: &Entity) -> i32 {
    own_int(entity).unwrap_or(0)
}

/// The rotation of an item frame's stack in eighths of a turn: entity data 10, after the facing
/// (8) and the item (9) (measured with the real client, `1.21.11-entity-state` `frames_items`).
const FRAME_ROTATION_INDEX: u8 = 10;

pub fn frame_rotation(entity: &Entity) -> i32 {
    match entity.metadata.get(&FRAME_ROTATION_INDEX) {
        Some(EntityDataValue::Int(n)) => *n,
        _ => 0,
    }
}

/// The map id of a filled map stack.
pub fn map_id_of(stack: &Slot) -> Option<i32> {
    stack.added.iter().find_map(|component| match component {
        mako_protocol::v774::slot::DataComponent::MapId(id) => Some(*id),
        _ => None,
    })
}

/// The matrix of a map in this frame, from the map's pixel space.
pub fn map_matrix(entity: &Entity, position: Vec3) -> Mat4 {
    frame_map_matrix(position, direction_of(entity), frame_rotation(entity))
}

/// A painting's picture and size in blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub name: String,
    pub width: i32,
    pub height: i32,
}

impl Variant {
    /// A variant as a server describes it, nothing for one that no painting can have.
    fn sent(picture: &str, width: i32, height: i32) -> Option<Self> {
        let fits = |side: i32| (1..=MAX_PAINTING_BLOCKS).contains(&side);
        (is_resource_id(picture) && fits(width) && fits(height)).then(|| Self {
            name: short(picture).to_string(),
            width,
            height,
        })
    }
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// Reads a painting's variant from its metadata. A registry reference needs
/// the registry's name for the id; the size then comes from [`Hanging`].
enum Looked {
    Direct(Variant),
    Named(String),
}

fn look_up(world: &World, entity: &Entity) -> Option<Looked> {
    let holder = entity.metadata.values().find_map(|v| match v {
        EntityDataValue::PaintingVariant(holder) => Some(&**holder),
        _ => None,
    });
    match holder {
        Some(RegistryHolder::Direct(data)) => {
            Variant::sent(&data.asset_id, data.width, data.height).map(Looked::Direct)
        }
        Some(RegistryHolder::Registry(id)) => {
            let registries = &world.registries;
            let picture = registries.picture(PAINTING_VARIANTS, *id)?;
            let blocks = |key: &str| {
                let entry = registries.entry(PAINTING_VARIANTS, *id)?;
                Some(entry.get(key)?.as_f64()? as i32)
            };
            match (blocks("width"), blocks("height")) {
                (Some(width), Some(height)) => {
                    Variant::sent(picture, width, height).map(Looked::Direct)
                }
                _ => Some(Looked::Named(short(picture).to_string())),
            }
        }
        None => Some(Looked::Named(DEFAULT_VARIANT.to_string())),
    }
}

fn variant_of_file(name: &str, json: &[u8]) -> Option<Variant> {
    let value: serde_json::Value = serde_json::from_slice(json).ok()?;
    let number = |key: &str| value.get(key)?.as_i64().and_then(|n| i32::try_from(n).ok());
    Some(Variant {
        name: name.to_string(),
        width: number("width")?,
        height: number("height")?,
    })
}

fn cell_slot(cell: u16) -> u16 {
    hanging_start() + cell
}

fn side_by_side(left: &Image, right: &Image) -> Image {
    let (w, h) = (16u32, 16u32);
    let mut rgba = vec![0u8; (w * 2 * h * 4) as usize];
    for (half, image) in [left, right].into_iter().enumerate() {
        for y in 0..h.min(image.height) {
            for x in 0..w.min(image.width) {
                let from = ((y * image.width + x) * 4) as usize;
                let to = ((y * w * 2 + half as u32 * w + x) * 4) as usize;
                if let (Some(src), Some(dst)) =
                    (image.rgba.get(from..from + 4), rgba.get_mut(to..to + 4))
                {
                    dst.copy_from_slice(src);
                }
            }
        }
    }
    Image {
        width: w * 2,
        height: h,
        rgba,
    }
}

#[derive(Default)]
pub struct Hanging {
    /// The fixed assets were tried once (found or not).
    loaded: bool,
    model: FrameModel,
    map_model: FrameModel,
    /// The variants of the game itself for servers that say nothing about theirs, by name.
    known: FxHashMap<String, Option<Variant>>,
    /// Pictures that cannot be read, so they are not tried every frame.
    unreadable: FxHashSet<String>,
    /// Painting picture name to its cell and the image size in texels.
    resident: FxHashMap<String, (u16, [u32; 2])>,
    ring: [Option<(String, u64)>; PAINTING_RING_SLOTS],
    frame: u64,
    uploads: Vec<(u16, Image)>,
    front: Vec<MobQuad>,
    back: Vec<MobQuad>,
}

impl Hanging {
    pub fn clear(&mut self) {
        self.known.clear();
        self.unreadable.clear();
        self.resident.clear();
        self.ring = Default::default();
        self.uploads.clear();
        self.loaded = false;
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, (u16, Image)> {
        self.uploads.drain(..)
    }

    fn load_fixed(&mut self, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) {
        self.loaded = true;
        let mut image = |path: &str| read(path).and_then(|b| decode_png(&b).ok());
        if let Some(orb) = image(ORB_PATH)
            && orb.width == ORB_TEX_SIZE[0]
            && orb.height == ORB_TEX_SIZE[1]
        {
            self.uploads.push((cell_slot(ORB_CELL), orb));
        }
        let wood = image(WOOD_PATH);
        for (cell, path) in [(FRAME_CELL, FRAME_BACK_PATH), (GLOW_CELL, GLOW_BACK_PATH)] {
            if let (Some(wood), Some(back)) = (&wood, image(path)) {
                self.uploads
                    .push((cell_slot(cell), side_by_side(wood, &back)));
            }
        }
        if let Some(back) = image(PAINTING_BACK_PATH)
            && back.width == PAINTING_BACK_SIZE[0]
            && back.height == PAINTING_BACK_SIZE[1]
        {
            self.uploads.push((cell_slot(BACK_CELL), back));
        }
        if let Some(model) = read(FRAME_MODEL_PATH).and_then(|b| FrameModel::from_json(&b)) {
            self.model = model;
        }
        if let Some(model) = read(FRAME_MAP_MODEL_PATH).and_then(|b| FrameModel::from_json(&b)) {
            self.map_model = model;
        }
    }

    /// Loads what the hanging entities within `range` of `center` need.
    pub fn prepare(
        &mut self,
        world: &World,
        center: [f64; 3],
        range: f64,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        debug_assert!(usize::from(hanging_start() + CELLS) <= usize::from(SHEET_SLOTS));
        self.frame += 1;
        for entity in world.entities.iter() {
            let Some(kind) = world.entity_name(entity.id).and_then(kind_of) else {
                continue;
            };
            let distance: f64 = entity
                .position
                .iter()
                .zip(center)
                .map(|(a, b)| (a - b) * (a - b))
                .sum();
            if distance > range * range {
                continue;
            }
            if !self.loaded {
                self.load_fixed(read);
            }
            if kind == Kind::Painting {
                self.ensure_painting(world, entity, read);
            }
        }
    }

    fn ensure_painting(
        &mut self,
        world: &World,
        entity: &Entity,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let Some(looked) = look_up(world, entity) else {
            return;
        };
        if let Looked::Named(name) = &looked
            && !self.known.contains_key(name)
        {
            if self.known.len() >= MAX_VARIANTS {
                return;
            }
            let variant = read(&format!("data/minecraft/painting_variant/{name}.json"))
                .and_then(|json| variant_of_file(name, &json));
            self.known.insert(name.clone(), variant);
        }
        let Some(name) = self.variant(looked).map(|variant| variant.name) else {
            return;
        };
        if self.unreadable.contains(&name) {
            return;
        }
        if let Some(&(slot, _)) = self.resident.get(&name) {
            if let Some((_, used)) = &mut self.ring[usize::from(slot - cell_slot(RING_CELL))] {
                *used = self.frame;
            }
            return;
        }
        let frame = self.frame;
        let Some(index) = (0..PAINTING_RING_SLOTS)
            .filter(|&i| self.ring[i].as_ref().is_none_or(|(_, used)| *used < frame))
            .min_by_key(|&i| self.ring[i].as_ref().map_or(0, |(_, used)| *used))
        else {
            return;
        };
        let (namespace, picture) = name.split_once(':').unwrap_or(("minecraft", &name));
        let path = format!("assets/{namespace}/textures/painting/{picture}.png");
        let fits = |side: u32| (1..=CELL_SIZE).contains(&side);
        let Some(image) = read(&path)
            .and_then(|bytes| decode_png(&bytes).ok())
            .filter(|image| fits(image.width) && fits(image.height))
        else {
            if self.unreadable.len() < MAX_VARIANTS {
                self.unreadable.insert(name);
            }
            return;
        };
        if let Some((old, _)) = self.ring[index].take() {
            self.resident.remove(&old);
        }
        let slot = cell_slot(RING_CELL) + index as u16;
        self.ring[index] = Some((name.clone(), frame));
        self.resident
            .insert(name, (slot, [image.width, image.height]));
        self.uploads.push((slot, image));
    }

    fn variant(&self, looked: Looked) -> Option<Variant> {
        match looked {
            Looked::Direct(variant) => Some(variant),
            Looked::Named(name) => self.known.get(&name)?.clone(),
        }
    }

    /// The width and height of a painting in blocks, 1 by 1 until its size is known.
    pub fn painting_size(&self, world: &World, entity: &Entity) -> (i32, i32) {
        look_up(world, entity)
            .and_then(|looked| self.variant(looked))
            .map_or((1, 1), |variant| (variant.width, variant.height))
    }

    /// Draws a painting centred at `position` (relative to the render origin).
    pub fn draw_painting(
        &mut self,
        world: &World,
        entity: &Entity,
        position: Vec3,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let Some(variant) = look_up(world, entity).and_then(|looked| self.variant(looked)) else {
            return;
        };
        let Some(&(slot, size)) = self.resident.get(&variant.name) else {
            return;
        };
        painting_quads(
            position,
            direction_of(entity),
            variant.width as f32,
            variant.height as f32,
            &mut self.front,
            &mut self.back,
        );
        mesh.push(&self.front, false, slot, size, brightness, false);
        mesh.push(
            &self.back,
            false,
            cell_slot(BACK_CELL),
            PAINTING_BACK_SIZE,
            brightness,
            false,
        );
    }

    /// Draws the frame itself; returns the matrix of its item, if there is one.
    pub fn draw_frame(
        &mut self,
        entity: &Entity,
        glow: bool,
        position: Vec3,
        brightness: f32,
        holds_map: bool,
        mesh: &mut EntityMeshV774,
    ) -> Mat4 {
        let direction = direction_of(entity);
        let model = if holds_map && !self.map_model.is_empty() {
            &self.map_model
        } else {
            &self.model
        };
        model.quads(position, direction, &mut self.front);
        let cell = if glow { GLOW_CELL } else { FRAME_CELL };
        mesh.push(
            &self.front,
            false,
            cell_slot(cell),
            FRAME_TEX_SIZE,
            brightness,
            false,
        );
        frame_item_matrix(position, direction, frame_rotation(entity), 0.5)
    }

    /// Draws an orb as a sprite facing the camera.
    pub fn draw_orb(
        &mut self,
        entity: &Entity,
        position: Vec3,
        age: f32,
        axes: (Vec3, Vec3),
        mesh: &mut EntityMeshV774,
    ) {
        orb_quad(
            position + Vec3::Y * ORB_CENTRE,
            axes.0,
            axes.1,
            orb_value(entity),
            &mut self.front,
        );
        mesh.push_alpha(
            &self.front,
            false,
            cell_slot(ORB_CELL),
            ORB_TEX_SIZE,
            1.0,
            false,
            orb_tint(age),
            ORB_ALPHA,
        );
    }
}

/// The right and up axes of a camera looking along `forward`.
pub fn camera_axes(forward: Vec3) -> (Vec3, Vec3) {
    let seed = if forward.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let right = forward.cross(seed).normalize_or(Vec3::X);
    (right, right.cross(forward).normalize_or(Vec3::Y))
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::configuration::{Registry, RegistryEntry};
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::SpawnEntity;
    use mako_protocol::v774::metadata::EntityDataEntry;
    use mako_protocol::v774::metadata::clientbound::SetEntityData;
    use mako_protocol::v774::nbt::Nbt;
    use mako_world_v774::{Dimension, RegistryLookups};

    use super::*;

    #[test]
    fn names_map_to_kinds() {
        assert_eq!(kind_of("minecraft:painting"), Some(Kind::Painting));
        assert_eq!(
            kind_of("minecraft:glow_item_frame"),
            Some(Kind::GlowItemFrame)
        );
        assert_eq!(kind_of("minecraft:experience_orb"), Some(Kind::Orb));
        assert_eq!(kind_of("minecraft:item"), None);
    }

    #[test]
    fn camera_axes_are_perpendicular_and_right_handed() {
        let (right, up) = camera_axes(Vec3::Z);
        assert!((right - Vec3::NEG_X).length() < 1e-5, "{right}");
        assert!((up - Vec3::Y).length() < 1e-5);
        let (r, u) = camera_axes(Vec3::NEG_Y);
        assert!(r.is_finite() && u.is_finite() && r.dot(u).abs() < 1e-5);
    }

    #[test]
    fn a_variant_file_gives_the_size() {
        let json = br#"{"asset_id":"minecraft:pigscene","height":4,"width":3,"title":{}}"#;
        let variant = variant_of_file("pigscene", json).unwrap();
        assert_eq!((variant.width, variant.height), (3, 4));
        assert_eq!(variant_of_file("pigscene", b"{}"), None);
        assert_eq!(variant_of_file("pigscene", b"x"), None);
    }

    /// A server's own variants: the picture and the size are what the server said, not what the
    /// name says, also when two variants share a picture.
    #[test]
    fn paintings_of_a_data_pack_have_the_sent_picture_and_size() {
        let entry = |id: &str, picture: &str, width: i32, height: i32| RegistryEntry {
            id: id.into(),
            data: Some(Nbt::Compound(vec![
                ("asset_id".into(), Nbt::String(picture.into())),
                ("width".into(), Nbt::Int(width)),
                ("height".into(), Nbt::Int(height)),
            ])),
        };
        let variants = Registry {
            id: PAINTING_VARIANTS.into(),
            entries: vec![
                entry("minecraft:wither", "minecraft:wither", 2, 2),
                entry("mako:stretched", "minecraft:wither", 5, 3),
                entry("mako:own", "mako:hall/own", 1, 2),
                entry("mako:wrong", "minecraft:wither", 0, 900),
            ],
        };
        let mut world = World::new(Dimension::OVERWORLD);
        world.registries = RegistryLookups::from_registries(&[variants], &[]).unwrap();
        let mut hanging = Hanging::default();
        let mut asked = Vec::new();
        let mut look = |hanging: &mut Hanging, id: i32| {
            let mut world = world.clone();
            world.entities.spawn(&SpawnEntity {
                entity_id: 1,
                uuid: 1,
                kind: 0,
                position: [0.0; 3],
                velocity: LpVec3::default(),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 2,
            });
            let variant = EntityDataValue::PaintingVariant(Box::new(RegistryHolder::Registry(id)));
            world.entities.apply_metadata(&SetEntityData {
                entity_id: 1,
                entries: vec![EntityDataEntry {
                    index: 9,
                    value: variant,
                }],
            });
            let entity = world.entities.get(1).unwrap();
            hanging.ensure_painting(&world, entity, &mut |path| {
                asked.push(path.to_string());
                None
            });
            hanging.painting_size(&world, entity)
        };
        assert_eq!(look(&mut hanging, 0), (2, 2));
        assert_eq!(look(&mut hanging, 1), (5, 3));
        assert_eq!(look(&mut hanging, 2), (1, 2));
        // Too large for any painting: nothing is read for it.
        assert_eq!(look(&mut hanging, 3), (1, 1));
        assert_eq!(
            asked,
            [
                "assets/minecraft/textures/painting/wither.png",
                "assets/mako/textures/painting/hall/own.png",
            ]
        );
    }

    #[test]
    fn wood_and_back_share_one_cell() {
        let flat = |v: u8| Image {
            width: 16,
            height: 16,
            rgba: vec![v; 16 * 16 * 4],
        };
        let cell = side_by_side(&flat(10), &flat(200));
        assert_eq!((cell.width, cell.height), (32, 16));
        assert_eq!(cell.rgba[0], 10);
        assert_eq!(cell.rgba[(16 * 4) as usize], 200);
        let small = Image {
            width: 2,
            height: 2,
            rgba: vec![9; 16],
        };
        assert_eq!(side_by_side(&small, &small).rgba.len(), 32 * 16 * 4);
    }

    #[test]
    fn the_cells_fit_in_the_sheet() {
        assert!(
            usize::from(hanging_start() + CELLS) <= usize::from(mako_render::v774::SHEET_SLOTS)
        );
    }
}
