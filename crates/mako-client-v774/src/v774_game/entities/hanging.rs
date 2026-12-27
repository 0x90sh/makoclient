//! Paintings, item frames (plain and glow) and experience orbs.
//!
//! All their textures come from the player's jar at runtime, the first time a
//! hanging entity is in range: the orb sheet, the frame wood and back (side by
//! side in one cell) and the painting back sit in fixed cells; painting
//! pictures go through a small ring of cells, one per variant in view.

use std::slice;

use glam::{Mat4, Vec3};
use mako_assets::{Image, decode_png};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::slot::Slot;
use mako_render::v774::hanging::{
    FRAME_TEX_SIZE, FrameModel, ORB_ALPHA, ORB_LIFT, ORB_SIZE, ORB_TEX_SIZE, PAINTING_BACK_SIZE,
    frame_item_matrix, frame_map_matrix, orb_quad, orb_tint, painting_quads,
};
use mako_render::v774::{CELL_SIZE, EntityMeshV774, MobQuad, SHEET_SLOTS};
use mako_world_v774::hanging::{facing, painting};
use mako_world_v774::{Entity, World};
use rustc_hash::FxHashMap;

use super::projectile_end;

pub const PAINTING: &str = "minecraft:painting";
pub const ITEM_FRAME: &str = "minecraft:item_frame";
pub const GLOW_ITEM_FRAME: &str = "minecraft:glow_item_frame";
pub const EXPERIENCE_ORB: &str = "minecraft:experience_orb";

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
/// The two colours of the picture for what is missing.
const MISSING_BRIGHT: [u8; 4] = [248, 0, 248, 255];
const MISSING_DARK: [u8; 4] = [0, 0, 0, 255];
/// Experience orbs hover a little above their position.
const ORB_CENTRE: f32 = ORB_LIFT + ORB_SIZE * 0.25;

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
    frame_map_matrix(
        position,
        facing(entity),
        frame_rotation(entity),
        !entity.is_invisible(),
    )
}

/// The file with the picture of a painting, `None` for a name that is no name of a file.
fn picture_path(asset: &str) -> Option<String> {
    let (space, name) = asset.split_once(':').unwrap_or(("minecraft", asset));
    let plain = |part: &str, extra: &[u8]| {
        !part.is_empty()
            && !part.contains("..")
            && part.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'_' | b'-' | b'.')
                    || extra.contains(&b)
            })
    };
    (plain(space, b"") && plain(name, b"/"))
        .then(|| format!("assets/{space}/textures/painting/{name}.png"))
}

/// The picture as large as a cell can hold.
fn fitting(image: Image) -> Option<Image> {
    let (width, height) = (image.width, image.height);
    if width == 0 || height == 0 || image.rgba.len() != width as usize * height as usize * 4 {
        return None;
    }
    let step = width.max(height).div_ceil(CELL_SIZE);
    if step == 1 {
        return Some(image);
    }
    let (w, h) = ((width / step).max(1), (height / step).max(1));
    let texels = (0..h).flat_map(|y| (0..w).map(move |x| (y * step * width + x * step) as usize));
    Some(Image {
        width: w,
        height: h,
        rgba: texels
            .flat_map(|at| image.rgba[at * 4..at * 4 + 4].to_vec())
            .collect(),
    })
}

/// What stands for a picture that is not there.
fn missing_picture() -> Image {
    const SIDE: u32 = 16;
    let texel = |at: u32| {
        let (x, y) = (at % SIDE < SIDE / 2, at / SIDE < SIDE / 2);
        if x == y { MISSING_DARK } else { MISSING_BRIGHT }
    };
    Image {
        width: SIDE,
        height: SIDE,
        rgba: (0..SIDE * SIDE).flat_map(texel).collect(),
    }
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
    /// A painting's picture to its cell and the image size in texels.
    resident: FxHashMap<String, (u16, [u32; 2])>,
    ring: [Option<(String, u64)>; PAINTING_RING_SLOTS],
    frame: u64,
    uploads: Vec<(u16, Image)>,
    front: Vec<MobQuad>,
    back: Vec<MobQuad>,
}

impl Hanging {
    pub fn clear(&mut self) {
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
                self.ensure_painting(painting(&world.registries, entity).1, read);
            }
        }
    }

    fn ensure_painting(&mut self, asset: &str, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) {
        if let Some(&(slot, _)) = self.resident.get(asset) {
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
        let image = picture_path(asset)
            .and_then(|path| read(&path))
            .and_then(|bytes| decode_png(&bytes).ok())
            .and_then(fitting)
            .unwrap_or_else(missing_picture);
        if let Some((old, _)) = self.ring[index].take() {
            self.resident.remove(&old);
        }
        let slot = cell_slot(RING_CELL) + index as u16;
        self.ring[index] = Some((asset.to_string(), frame));
        self.resident
            .insert(asset.to_string(), (slot, [image.width, image.height]));
        self.uploads.push((slot, image));
    }

    /// Draws a painting centred at `position` (relative to the render origin). `light` is the light
    /// at such a place: each block of the picture has its own (`1.21.11-shots-hanging-pack`).
    pub fn draw_painting(
        &mut self,
        world: &World,
        entity: &Entity,
        position: Vec3,
        light: impl Fn(Vec3) -> (f32, [f32; 3]),
        mesh: &mut EntityMeshV774,
    ) {
        let ((width, height), asset) = painting(&world.registries, entity);
        let Some(&(slot, size)) = self.resident.get(asset) else {
            return;
        };
        painting_quads(
            position,
            facing(entity),
            width as f32,
            height as f32,
            &mut self.front,
            &mut self.back,
        );
        let wood = (cell_slot(BACK_CELL), PAINTING_BACK_SIZE);
        for (quads, (slot, size)) in [(&self.front, (slot, size)), (&self.back, wood)] {
            for quad in quads {
                // Just inside the painting, so that no edge is lit by the block next to it.
                let middle = quad.corners.iter().sum::<Vec3>() / 4.0 - quad.normal * 0.01;
                let (brightness, tint) = light(middle);
                mesh.set_light_tint(Some(tint));
                mesh.push(slice::from_ref(quad), false, slot, size, brightness, false);
            }
        }
        mesh.set_light_tint(None);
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
        let direction = facing(entity);
        let framed = !entity.is_invisible();
        let model = if holds_map && !self.map_model.is_empty() {
            &self.map_model
        } else {
            &self.model
        };
        if framed {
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
        }
        frame_item_matrix(position, direction, frame_rotation(entity), 0.5, framed)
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
    fn a_picture_comes_from_its_namespace_and_never_from_outside() {
        assert_eq!(
            picture_path("minecraft:kebab").as_deref(),
            Some("assets/minecraft/textures/painting/kebab.png")
        );
        assert_eq!(
            picture_path("shop:signs/front").as_deref(),
            Some("assets/shop/textures/painting/signs/front.png")
        );
        for bad in ["a:../../x", "..:x", "a:b:c", "A:b", "a:", ":b", "a:b\\c"] {
            assert_eq!(picture_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_large_picture_shrinks_into_a_cell() {
        let image = |width: u32, height: u32| Image {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|i| [(i % width) as u8, 0, 0, 255])
                .collect(),
        };
        let small = fitting(image(256, 128)).unwrap();
        assert_eq!((small.width, small.height), (128, 64));
        assert_eq!(small.rgba.len(), 128 * 64 * 4);
        assert_eq!(small.rgba[4], 2);
        assert_eq!(fitting(image(64, 64)).unwrap().width, 64);
        assert_eq!(fitting(image(4000, 1)).unwrap().height, 1);
        assert!(fitting(image(0, 4)).is_none());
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
