//! Paintings, item frames (plain and glow) and experience orbs.
//!
//! All their textures come from the player's jar at runtime, the first time a
//! hanging entity is in range: the orb sheet, the frame wood and back (side by
//! side in one cell) and the painting back sit in fixed cells; painting
//! pictures share the pool of the sheet with the mobs.

use glam::{Mat4, Vec3};
use mako_assets::{Image, decode_png};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::slot::Slot;
use mako_render::v774::hanging::{
    FrameModel, ORB_ALPHA, ORB_LIFT, ORB_SIZE, frame_item_matrix, frame_map_matrix, orb_quad,
    orb_tint, painting_quads,
};
use mako_render::v774::{CELL_SIZE, EntityMeshV774, MobQuad, SHEET_SLOTS, cell_origin};
use mako_world_v774::hanging::{facing, painting};
use mako_world_v774::{Entity, World};
use rustc_hash::FxHashMap;

use super::kinds::ById;
use crate::v774_game::sheet::Area;
use crate::v774_game::sheet_pool::{DECORATION, Place, SheetPool, Upload};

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
/// How many pictures of paintings are read in a frame, near ones first, so that a gallery that comes
/// into view does not stop the game.
const LOADS: usize = 16;
/// Paintings with a longer side are drawn at a half, a third and so on of their size.
const LARGEST_PAINTING: u32 = 256;
/// Sizes of pictures that are remembered: a server can name any number of them.
const MAX_KNOWN: usize = 1024;
/// The two colours of the picture for what is missing.
const MISSING_BRIGHT: [u8; 4] = [248, 0, 248, 255];
const MISSING_DARK: [u8; 4] = [0, 0, 0, 255];
/// Experience orbs hover a little above their position.
const ORB_CENTRE: f32 = ORB_LIFT + ORB_SIZE * 0.25;

const ORB_CELL: u16 = 0;
const FRAME_CELL: u16 = 1;
const GLOW_CELL: u16 = 2;
const BACK_CELL: u16 = 3;

/// The first texture cell of the hanging entities.
pub fn hanging_start() -> u16 {
    Area::Hanging.start()
}

/// How many cells the hanging entities use.
pub const CELLS: u16 = 4;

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

/// The upper left `part` of a picture in another size, each texel the nearest one.
fn resized(image: &Image, part: [u32; 2], [width, height]: [u32; 2]) -> Image {
    let texel = |x: u32, y: u32| {
        let (from_x, from_y) = (x * part[0] / width, y * part[1] / height);
        let at = (from_y as usize * image.width as usize + from_x as usize) * 4;
        let texel = image.rgba.get(at..at + 4);
        texel.and_then(|t| t.try_into().ok()).unwrap_or([0; 4])
    };
    Image {
        width,
        height,
        rgba: (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| texel(x, y)))
            .collect(),
    }
}

/// The picture with no side longer than `largest`: resource packs have larger ones than the game.
fn fitting(image: Image, largest: u32) -> Option<Image> {
    let size = [image.width, image.height];
    if size.contains(&0) || image.rgba.len() != size[0] as usize * size[1] as usize * 4 {
        return None;
    }
    let step = size[0].max(size[1]).div_ceil(largest);
    if step == 1 {
        return Some(image);
    }
    let part = size.map(|side| (side / step).max(1) * step.min(side));
    Some(resized(&image, part, size.map(|side| (side / step).max(1))))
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

/// Two square pictures beside each other, in the size of the larger one. Of an animated one the first
/// frame counts.
fn side_by_side(left: &Image, right: &Image) -> Image {
    let side = left.width.max(right.width).clamp(1, CELL_SIZE / 2);
    let halves = [left, right].map(|image| resized(image, [image.width; 2], [side; 2]));
    let row = side as usize * 4;
    let rows = halves[0]
        .rgba
        .chunks_exact(row)
        .zip(halves[1].rgba.chunks_exact(row));
    Image {
        width: 2 * side,
        height: side,
        rgba: rows.flat_map(|(l, r)| [l, r]).flatten().copied().collect(),
    }
}

#[derive(Default)]
pub struct Hanging {
    kinds: ById<Option<Kind>>,
    /// The fixed assets were tried once (found or not).
    loaded: bool,
    /// The sizes of the pictures in the fixed cells.
    fixed: [[u32; 2]; CELLS as usize],
    model: FrameModel,
    map_model: FrameModel,
    /// The size every picture of a painting met so far takes on the sheet.
    sizes: FxHashMap<String, [u32; 2]>,
    /// The pictures this frame shows and that are not on the sheet, with how near they are.
    missing: FxHashMap<String, u32>,
    uploads: Vec<Upload>,
    front: Vec<MobQuad>,
    back: Vec<MobQuad>,
}

impl Hanging {
    /// Forgets all pictures, which are then read again.
    pub fn clear(&mut self, pool: &mut SheetPool) {
        for (asset, _) in self.sizes.drain() {
            pool.remove(&asset);
        }
        self.missing.clear();
        self.uploads.clear();
        self.loaded = false;
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, Upload> {
        self.uploads.drain(..)
    }

    fn load_fixed(&mut self, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) {
        self.loaded = true;
        let mut image = |path: &str| {
            let image = read(path).and_then(|bytes| decode_png(&bytes).ok());
            image.and_then(|image| fitting(image, CELL_SIZE))
        };
        let wood = image(WOOD_PATH);
        let mut framed = |path: &str| Some(side_by_side(wood.as_ref()?, &image(path)?));
        let pictures = [
            (FRAME_CELL, framed(FRAME_BACK_PATH)),
            (GLOW_CELL, framed(GLOW_BACK_PATH)),
            (ORB_CELL, image(ORB_PATH)),
            (BACK_CELL, image(PAINTING_BACK_PATH)),
        ];
        for (cell, picture) in pictures {
            if let Some(picture) = picture {
                self.fixed[usize::from(cell)] = [picture.width, picture.height];
                self.uploads.push((cell_origin(cell_slot(cell)), picture));
            }
        }
        if let Some(model) = read(FRAME_MODEL_PATH).and_then(|b| FrameModel::from_json(&b)) {
            self.model = model;
        }
        if let Some(model) = read(FRAME_MAP_MODEL_PATH).and_then(|b| FrameModel::from_json(&b)) {
            self.map_model = model;
        }
    }

    /// Loads what the hanging entities within `range` of `center` need, and keeps the paintings that
    /// are on the sheet there. [`Self::load_missing`] reads the others.
    pub fn prepare(
        &mut self,
        world: &World,
        center: [f64; 3],
        range: f64,
        pool: &mut SheetPool,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        debug_assert!(usize::from(hanging_start() + CELLS) <= usize::from(SHEET_SLOTS));
        self.missing.clear();
        self.kinds.begin();
        for entity in world.entities.iter() {
            let name = || world.entity_kind_name(entity.kind);
            let Some(Some(kind)) = self.kinds.get(entity.kind, name, kind_of) else {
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
                let (_, asset) = painting(&world.registries, entity);
                let rank = DECORATION.saturating_add(distance as u32);
                if pool.touch(asset, rank) {
                    continue;
                }
                match self.missing.get_mut(asset) {
                    Some(nearest) => *nearest = rank.min(*nearest),
                    None => {
                        self.missing.insert(asset.to_string(), rank);
                    }
                }
            }
        }
    }

    /// Reads the pictures that are missing, as far as there is room beside what this frame shows.
    /// Everything it shows must have been touched before.
    pub fn load_missing(
        &mut self,
        pool: &mut SheetPool,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        if self.missing.is_empty() {
            return;
        }
        let mut missing: Vec<_> = self.missing.drain().collect();
        missing.sort_unstable_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
        let mut loads = 0;
        for (asset, rank) in missing {
            if loads == LOADS {
                break;
            }
            // Without room a picture is not read again in every frame.
            let known = self.sizes.get(&asset).copied();
            let mut at = known.and_then(|size| pool.insert(&asset, size, rank));
            if known.is_some() && at.is_none() {
                continue;
            }
            loads += 1;
            let image = picture_path(&asset)
                .and_then(|path| read(&path))
                .and_then(|bytes| decode_png(&bytes).ok())
                .and_then(|image| fitting(image, LARGEST_PAINTING))
                .unwrap_or_else(missing_picture);
            let size = [image.width, image.height];
            if known != Some(size) {
                at = pool.insert(&asset, size, rank);
            }
            if let Some(at) = at {
                self.uploads.push((at, image));
            }
            if self.sizes.len() >= MAX_KNOWN {
                self.sizes.retain(|asset, _| pool.get(asset).is_some());
            }
            self.sizes.insert(asset, size);
        }
    }

    /// Draws a painting centred at `position` (relative to the render origin). `light` is the light
    /// at such a place: each block of the picture has its own (`1.21.11-shots-hanging-pack`).
    pub fn draw_painting(
        &mut self,
        world: &World,
        entity: &Entity,
        position: Vec3,
        pool: &SheetPool,
        light: impl Fn(Vec3) -> (f32, [f32; 3]),
        mesh: &mut EntityMeshV774,
    ) {
        let ((width, height), asset) = painting(&world.registries, entity);
        let Some(Place { slot, shift, size }) = pool.get(asset) else {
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
        let cell = CELL_SIZE as f32;
        for uv in self.front.iter_mut().flat_map(|quad| &mut quad.uvs) {
            *uv = [0, 1].map(|i| (shift[i] as f32 + uv[i] * size[i] as f32) / cell);
        }
        let wood = (cell_slot(BACK_CELL), self.fixed[usize::from(BACK_CELL)]);
        for (quads, (slot, size)) in [(&self.front, (slot, [CELL_SIZE; 2])), (&self.back, wood)] {
            // Just inside the painting, so that no edge is lit by the block next to it.
            let lit = |quad: &MobQuad| {
                light(quad.corners.iter().sum::<Vec3>() / 4.0 - quad.normal * 0.01)
            };
            for run in quads.chunk_by(|a, b| lit(a) == lit(b)) {
                let (brightness, tint) = lit(&run[0]);
                mesh.set_light_tint(Some(tint));
                mesh.push(run, false, slot, size, brightness, false);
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
                self.fixed[usize::from(cell)],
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
        (brightness, tint): (f32, [f32; 3]),
        mesh: &mut EntityMeshV774,
    ) {
        orb_quad(
            position + Vec3::Y * ORB_CENTRE,
            axes.0,
            axes.1,
            orb_value(entity),
            &mut self.front,
        );
        mesh.set_light_tint(Some(tint));
        mesh.push_alpha(
            &self.front,
            false,
            cell_slot(ORB_CELL),
            self.fixed[usize::from(ORB_CELL)],
            brightness,
            false,
            orb_tint(age),
            ORB_ALPHA,
        );
        mesh.set_light_tint(None);
    }
}

/// The block light an orb is lit with where the world has `block`: seven levels more. The real one
/// at light 0 to 8 is as bright as things are at 7 to 15 (`1.21.11-shots-orb-light`, run 52193386819).
pub fn orb_light(block: u8) -> u8 {
    (block + 7).min(15)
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
    use crate::v774_game::sheet_pool::POOL_CELLS;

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
    fn an_orb_brings_seven_levels_of_light() {
        assert_eq!([0, 4, 8, 15].map(orb_light), [7, 11, 15, 15]);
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
        let small = fitting(image(256, 128), 128).unwrap();
        assert_eq!((small.width, small.height), (128, 64));
        assert_eq!(small.rgba.len(), 128 * 64 * 4);
        assert_eq!(small.rgba[4], 2);
        assert_eq!(fitting(image(64, 64), 128).unwrap().width, 64);
        assert_eq!(fitting(image(4000, 1), 128).unwrap().height, 1);
        assert!(fitting(image(0, 4), 128).is_none());
    }

    #[test]
    fn wood_and_back_share_one_cell_in_the_size_of_the_larger() {
        let flat = |side: u32, v: u8| Image {
            width: side,
            height: side,
            rgba: vec![v; (side * side * 4) as usize],
        };
        let cell = side_by_side(&flat(16, 10), &flat(16, 200));
        assert_eq!((cell.width, cell.height), (32, 16));
        assert_eq!((cell.rgba[0], cell.rgba[16 * 4]), (10, 200));
        let cell = side_by_side(&flat(16, 10), &flat(32, 200));
        assert_eq!((cell.width, cell.height), (64, 32));
        assert_eq!((cell.rgba[31 * 4], cell.rgba[32 * 4]), (10, 200));
        let cell = side_by_side(&flat(256, 1), &flat(2, 9));
        assert_eq!((cell.width, cell.height), (128, 64));
        assert_eq!(cell.rgba.len(), 128 * 64 * 4);
    }

    /// A pack of doubled resolution once left the cells of the orbs and the backs empty.
    #[test]
    fn a_pack_with_larger_pictures_fills_the_same_cells() {
        for scale in [1, 2, 4] {
            let mut hanging = Hanging::default();
            hanging.load_fixed(&mut |path| {
                let side = match path {
                    ORB_PATH => 64 * scale,
                    WOOD_PATH | FRAME_BACK_PATH | GLOW_BACK_PATH | PAINTING_BACK_PATH => 16 * scale,
                    _ => return None,
                };
                mako_assets::encode_png(&Image {
                    width: side,
                    height: side,
                    rgba: vec![255; (side * side * 4) as usize],
                })
                .ok()
            });
            let mut cells: Vec<u16> = hanging
                .drain_uploads()
                .map(|(at, image)| {
                    assert!(image.width <= CELL_SIZE && image.height <= CELL_SIZE);
                    let cell = (0..CELLS).find(|&cell| cell_origin(cell_slot(cell)) == at);
                    cell.expect("one of its cells")
                })
                .collect();
            cells.sort_unstable();
            assert_eq!(cells, [ORB_CELL, FRAME_CELL, GLOW_CELL, BACK_CELL]);
            assert_eq!(
                hanging.fixed[usize::from(ORB_CELL)],
                [(64 * scale).min(128); 2]
            );
            assert_eq!(hanging.fixed[usize::from(BACK_CELL)], [16 * scale; 2]);
        }
    }

    fn image(side: u32) -> Vec<u8> {
        let rgba = vec![255; (side * side * 4) as usize];
        let (width, height) = (side, side);
        mako_assets::encode_png(&Image {
            width,
            height,
            rgba,
        })
        .unwrap()
    }

    /// A gallery with all of the game's own paintings and as many of a server's.
    #[test]
    fn a_hundred_different_paintings_hang_at_once_and_stay() {
        let mut pool = SheetPool::new(Area::Pool.start(), POOL_CELLS);
        let mut hanging = Hanging::default();
        let assets: Vec<String> = (0..102).map(|n| format!("shop:picture_{n}")).collect();
        let mut reads = 0;
        for frame in 0..20 {
            pool.begin();
            for (n, asset) in assets.iter().enumerate() {
                if !pool.touch(asset, DECORATION + n as u32) {
                    hanging.missing.insert(asset.clone(), DECORATION + n as u32);
                }
            }
            let before = reads;
            hanging.load_missing(&mut pool, &mut |_| {
                reads += 1;
                Some(image(64))
            });
            assert!(reads - before <= LOADS, "frame {frame}");
        }
        assert_eq!(reads, assets.len(), "each picture is read once");
        let places: std::collections::HashSet<_> = assets
            .iter()
            .map(|asset| pool.get(asset).unwrap())
            .map(|place| (place.slot, place.shift))
            .collect();
        assert_eq!(places.len(), assets.len());
        hanging.clear(&mut pool);
        assert!(assets.iter().all(|asset| pool.get(asset).is_none()));
    }

    /// A server's endless large pictures leave the mobs alone, and what has no room is not read again.
    #[test]
    fn paintings_never_take_the_place_of_a_mob() {
        let mut pool = SheetPool::new(Area::Pool.start(), POOL_CELLS);
        let mut hanging = Hanging::default();
        let mut reads = 0;
        for frame in 0..60 {
            pool.begin();
            if !pool.touch("a pig", 5000) {
                assert_eq!(frame, 0);
                pool.insert("a pig", [64, 32], 5000).unwrap();
            }
            for n in 0..200 {
                let (asset, rank) = (format!("shop:large_{n}"), DECORATION + n);
                if !pool.touch(&asset, rank) {
                    hanging.missing.insert(asset, rank);
                }
            }
            hanging.load_missing(&mut pool, &mut |_| {
                reads += 1;
                Some(image(256))
            });
            assert!(pool.get("a pig").is_some());
        }
        assert_eq!(reads, 200);
    }

    #[test]
    fn the_cells_fit_in_the_sheet() {
        assert!(
            usize::from(hanging_start() + CELLS) <= usize::from(mako_render::v774::SHEET_SLOTS)
        );
    }
}
