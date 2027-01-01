//! Dropped items (`minecraft:item` entities): the item's flat sprite or small
//! block, bobbing and spinning slowly. Each distinct item is baked once with
//! the held-item baker; its textures share a few cells of the sheet with the others (`item_cells`).

use std::borrow::Cow;
use std::sync::Arc;

use glam::{Mat3, Mat4, Vec3};
use mako_assets::{
    Displays, HELD_ATLAS, HeldModel, HeldQuad, HeldSprite, HeldTexture, Image, Place, TINT_STACK,
};
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::slot::Slot;
use mako_render::Frustum;
use mako_render::v774::hand::{COLOURED_PART, display_matrix, held_quads};
use mako_render::v774::{EntityMeshV774, MobQuad, cell_origin, held_trident_quads};
use mako_world_v774::display;
use mako_world_v774::{Entity, EntityStore, World};
use rustc_hash::{FxHashMap, FxHashSet};

use super::glint_slot;
use super::hanging;
use super::item_cells::{Item, Tiles};
use super::kinds::{ById, Kind, Role};
use super::projectiles::thrown_item;
use super::vehicles::{Content, STATE_PREFIX};
use super::worn_head::HeadKind;
use crate::v774_displays::box_in_view;
use crate::v774_game::sheet::Area;
use crate::v774_hand::{hand_model, push_item, split_colour};

pub const ITEM_ENTITY: &str = "minecraft:item";
/// The entity metadata index of an item entity's stack.
pub const ITEM_DATA_INDEX: u8 = 8;
/// Equipment slots of Set Equipment: the main hand and the off hand.
pub const MAIN_HAND: u8 = 0;
pub const OFF_HAND: u8 = 1;

/// Models kept, more than there is room to show at once.
const MAX_BAKED: usize = 1024;
const BOB_AMPLITUDE: f32 = 0.1;
const BOB_TICKS: f32 = 10.0;
const SPIN_TICKS: f32 = 20.0;
/// How much farther away, squared, an item must be to give its room to another: two at nearly one
/// distance would change places with every step.
const FARTHER: f32 = 1.3;
/// So many models that found no room are remembered in a frame.
const MOST_FAILED: usize = 32;

/// The first texture cell for items.
pub fn item_ring_start() -> u16 {
    Area::Items.start()
}

/// How high the item floats above the ground: a slow sine between 0 and 0.2.
pub fn bob(age: f32, phase: f32) -> f32 {
    (age / BOB_TICKS + phase).sin() * BOB_AMPLITUDE + BOB_AMPLITUDE
}

/// How high the lowest point of an item rests above the ground when it bobs lowest: with 0.05 all of
/// 17 items were 0.011 to 0.015 block lower than in the real client (oracle run 52201436892, shot
/// run 52204031113, 18 pictures each).
const REST_FIT: f32 = 0.0625;

/// The spin angle in radians: one turn every 40 pi ticks, about 6 seconds.
pub fn spin(age: f32, phase: f32) -> f32 {
    age / SPIN_TICKS + phase
}

/// A start angle per entity so a pile does not move in step.
pub fn phase_of(uuid: u128) -> f32 {
    // The oracle's items start at a random angle: the shot harness fits one with this.
    #[cfg(feature = "dev")]
    if let Some(phase) = std::env::var("MAKO_ITEM_PHASE")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
    {
        return phase;
    }
    #[cfg(feature = "dev")]
    if (uuid >> 96) & 0xFFFF == 0xFADE {
        return ((uuid >> 80) & 0xFFFF) as f32 / 65536.0 * std::f32::consts::TAU;
    }
    let mut x = (uuid as u64) ^ ((uuid >> 64) as u64);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x & 0xFFFF) as f32 / 65536.0 * std::f32::consts::TAU
}

/// The ground shadow under a dropped item, the same for a stick and a block and for every count, and
/// under an experience orb of any size. Its strength is read off 22 shadows up to a block high and 13
/// blocks away: 0.73 to 0.76, where every mob has 1 (`1.21.11-shots-item-shadow`, oracle runs
/// 52339557176 and, `orb_shadow`, 52348839713).
pub const SHADOW_RADIUS: f32 = 0.15;
pub const SHADOW_STRENGTH: f32 = 0.75;

/// Bigger stacks are drawn as several copies: 1, 2, 3, 4 or 5.
pub fn copies(count: i32) -> usize {
    match count {
        ..=1 => 1,
        2..=16 => 2,
        17..=32 => 3,
        33..=48 => 4,
        _ => 5,
    }
}

/// A model this thin or thinner is layered like an icon, and the layers are this many depths apart
/// (`1.21.11-draws-stacks`, oracle run 52325136901).
const FLAT_DEPTH: f32 = 1.0 / 16.0;
const LAYER_GAP: f32 = 1.5;

/// The offsets of the copies of a stack, in the frame that turns with the item.
fn copy_offsets(copies: usize, item_id: i32, depth: f32) -> [Vec3; 5] {
    let flat = (depth <= FLAT_DEPTH).then_some(depth * LAYER_GAP);
    mako_physics::stack_offsets(copies, item_id, flat).map(Vec3::from)
}

/// Places a model on `position` plus the bobbing height, turned about the vertical axis: its
/// `ground` display `display`, moved up or down until its lowest point `lowest` rests there. In the
/// real client heads, blocks, a slab, an anvil, a statue and a conduit all rest at one height
/// (oracle run 52201436892, 18 pictures of one bobbing). `shift` is the offset of a copy, which
/// turns with the item.
fn resting(look: &ItemLook, shift: Vec3, display: Mat4, lowest: f32) -> Mat4 {
    let phase = phase_of(look.uuid);
    let lift = Vec3::Y * (bob(look.age, phase) + REST_FIT - lowest);
    Mat4::from_translation(look.position + lift)
        * Mat4::from_rotation_y(spin(look.age, phase))
        * Mat4::from_translation(shift)
        * display
}

/// The lowest of `points` under `matrix`.
pub fn lowest_point(matrix: &Mat4, points: impl Iterator<Item = Vec3>) -> Option<f32> {
    points
        .map(|point| matrix.transform_point3(point).y)
        .reduce(f32::min)
}

/// The extent of a model along its own forward axis under its `ground` display; an entity model
/// has no quads and is deep.
fn ground_depth(sprite: &HeldSprite) -> f32 {
    let depths = sprite.parts().flat_map(|(displays, quads)| {
        let matrix = context_matrix(&displays, GROUND);
        let corners = quads.iter().flat_map(|quad| quad.corners);
        corners.map(move |corner| matrix.transform_point3(Vec3::from(corner)).z)
    });
    let ends = depths
        .map(|z| [z, z])
        .reduce(|[low, high], [z, _]| [low.min(z), high.max(z)]);
    ends.map_or(f32::INFINITY, |[low, high]| high - low)
}

/// The stack an item entity carries, once its metadata arrived.
pub fn stack_of(entity: &Entity) -> Option<&Slot> {
    match entity.metadata.get(&ITEM_DATA_INDEX)? {
        EntityDataValue::ItemStack(slot) if !slot.is_empty() => Some(slot),
        _ => None,
    }
}

/// What a frame needs to know about one dropped item besides its name.
#[derive(Debug, Clone, Copy)]
pub struct ItemLook {
    pub count: i32,
    /// The protocol id of the item, which decides where the copies of a stack sit.
    pub item_id: i32,
    pub uuid: u128,
    /// Camera-relative feet position.
    pub position: Vec3,
    pub age: f32,
    pub brightness: f32,
}

/// What becomes of an item's model.
pub enum Bake {
    Done(Option<Box<HeldSprite>>),
    /// It comes with [`DroppedItems::arrived`].
    Ordered,
    /// Nobody can take the order now: ask again.
    Later,
}

impl Bake {
    pub fn done(sprite: Option<HeldSprite>) -> Self {
        Self::Done(sprite.map(Box::new))
    }
}

pub type Baker<'a> = &'a mut dyn FnMut(&str) -> Bake;

/// The display contexts of an item display, 0 (none) to 9 (on a shelf).
const CONTEXTS: usize = 10;
const HEAD: u8 = 5;
/// The special kind of a model that no light changes.
pub(crate) const UNLIT: &str = "unlit";
const GROUND: u8 = 7;
const FIXED: u8 = 8;

/// Where a model is for each place it is shown in, one model of a composite each.
struct Shown {
    /// The end of its quads.
    end: usize,
    /// [`context_matrix`] of every display context.
    contexts: [Mat4; CONTEXTS],
    /// [`held_matrix`] against the right and the left arm.
    held: [Mat4; 2],
}

/// Which of the matrices of a [`Shown`] places its model.
#[derive(Clone, Copy)]
enum By {
    /// The model as it is, all of a composite in one.
    Itself,
    Context(u8),
    /// In the left hand, or in the right one.
    Hand(bool),
}

impl Shown {
    fn new(end: usize, displays: &Displays) -> Self {
        Self {
            end,
            contexts: std::array::from_fn(|context| context_matrix(displays, context as u8)),
            held: [false, true].map(|left| held_matrix(displays, Mat4::IDENTITY, left)),
        }
    }

    fn matrix(&self, by: By) -> Mat4 {
        match by {
            By::Itself => Mat4::IDENTITY,
            By::Context(context) => {
                let context = self.contexts.get(usize::from(context));
                *context.unwrap_or(&self.contexts[0])
            }
            By::Hand(left) => self.held[usize::from(left)],
        }
    }
}

/// An item or block model, taken from the jar once, with what drawing it needs every frame.
struct Baked {
    key: Box<str>,
    /// `None` when the jar has no such model.
    item: Option<Item>,
    skull: Option<HeadKind>,
    trident: bool,
    /// No light changes it and no side is darker.
    unlit: bool,
    /// The model, or the models of a composite.
    shown: Vec<Shown>,
    /// The middle and half the size of the box around the quads; an entity model and a composite
    /// have none.
    bounds: Option<(Vec3, Vec3)>,
    /// See [`closed`].
    closed: bool,
    /// The lowest point of the model in its `ground` display.
    lowest: f32,
    /// How deep the model is in its `ground` display.
    depth: f32,
}

impl Baked {
    fn new(key: &str, mut sprite: Option<HeldSprite>) -> Self {
        if let Some(sprite) = &mut sprite {
            turn_inner_sides(sprite);
        }
        let known = sprite.as_ref();
        let special = known.and_then(|sprite| sprite.special.as_ref());
        let lowest = known.and_then(|sprite| {
            let lowest = |(displays, quads): (Displays, &[HeldQuad])| {
                let corners = quads.iter().flat_map(|quad| quad.corners);
                lowest_point(&context_matrix(&displays, GROUND), corners.map(Vec3::from))
            };
            sprite.parts().filter_map(lowest).reduce(f32::min)
        });
        let mut end = 0;
        let shown = known.into_iter().flat_map(HeldSprite::parts);
        let shown = shown.map(|(displays, quads)| {
            end += quads.len();
            Shown::new(end, &displays)
        });
        Self {
            lowest: lowest.unwrap_or_default(),
            depth: known.map_or(f32::INFINITY, ground_depth),
            key: key.into(),
            skull: special.and_then(|special| HeadKind::of_special(&special.kind)),
            trident: special.is_some_and(|special| special.kind == "trident"),
            unlit: special.is_some_and(|special| special.kind == UNLIT),
            shown: shown.collect(),
            bounds: known.and_then(bounds),
            closed: known.is_some_and(closed),
            item: sprite.map(Item::new),
        }
    }

    /// Whether the model placed by `matrix` may be on the screen of `viewer`.
    fn in_view(&self, matrix: &Mat4, viewer: Option<Onlooker>) -> bool {
        match (self.bounds, viewer) {
            (Some((middle, half)), Some(viewer)) => box_in_view(matrix, middle, half, &viewer.view),
            _ => true,
        }
    }

    /// Whether the model placed by `matrix` has `eye` in it, who then sees its inside.
    fn surrounds(&self, matrix: &Mat4, eye: Vec3) -> bool {
        self.bounds.is_some_and(|(middle, half)| {
            let back = matrix.inverse();
            let sway = back.x_axis.truncate().abs()
                + back.y_axis.truncate().abs()
                + back.z_axis.truncate().abs();
            let from_middle = (back.transform_point3(eye) - middle).abs();
            from_middle.cmple(half + sway * SIDE_SWAY).all()
        })
    }

    /// Where its first model is, which for all but composites is the whole.
    fn matrix(&self, by: By) -> Mat4 {
        self.shown
            .first()
            .map_or(Mat4::IDENTITY, |shown| shown.matrix(by))
    }

    fn sprite(&self) -> Option<&HeldSprite> {
        Some(&self.item.as_ref()?.sprite)
    }

    /// The model, once its textures are on the sheet, and the cell their places count from.
    fn drawable(&self) -> Option<(&Item, u16)> {
        let item = self.item.as_ref().filter(|item| item.shown)?;
        Some((item, item_ring_start()))
    }

    /// The frame it was last wanted in.
    fn used(&self) -> u64 {
        self.item.as_ref().map_or(0, |item| item.used)
    }
}

fn bounds(sprite: &HeldSprite) -> Option<(Vec3, Vec3)> {
    if sprite.special.is_some() || !sprite.more.is_empty() {
        return None;
    }
    let corners = sprite.model.quads.iter().flat_map(|quad| quad.corners);
    let (low, high) = corners
        .map(Vec3::from)
        .map(|corner| (corner, corner))
        .reduce(|(low, high), (corner, _)| (low.min(corner), high.max(corner)))?;
    Some(((low + high) * 0.5, (high - low) * 0.5))
}

/// Whether a model hides its own inside, so nobody sees its sides from behind: an icon cut out
/// with its edges, or a box of six faces, in both cases without see-through texels.
fn closed(sprite: &HeldSprite) -> bool {
    let HeldModel { quads, block, .. } = &sprite.model;
    let Some((middle, half)) = bounds(sprite) else {
        return false;
    };
    let sides = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| [axis, -axis]);
    let has_side = |side: &Vec3| {
        quads
            .iter()
            .any(|quad| Vec3::from(quad.normal).dot(*side) > 0.999)
    };
    if !sides.as_flattened().iter().all(has_side) {
        return false;
    }
    let whole = |quad: &HeldQuad| covers_box_side(quad, middle, half);
    if *block && !(quads.len() == 6 && half.min_element() > 1e-3 && quads.iter().all(whole)) {
        return false;
    }
    let fine = |alpha: u8| alpha == 255 || (alpha == 0 && !block);
    quads
        .iter()
        .all(|quad| alphas(&sprite.atlas, quad.uv).all(|alpha| alpha.is_some_and(fine)))
}

/// A spawner or a vault has a second box written from its far corner to its near one, so that its sides
/// show from inside: their corners go round the other way than their normal says. They are seen and
/// lit as their corners go round (`do-item_spawner`, run 52206662997).
fn turn_inner_sides(sprite: &mut HeldSprite) {
    let turned = |quad: &HeldQuad| {
        let [a, b, c, _] = quad.corners.map(Vec3::from);
        (b - a).cross(c - a).dot(Vec3::from(quad.normal)) > 0.0
    };
    let quads = &mut sprite.model.quads;
    if sprite.model.block && !quads.iter().all(turned) {
        for quad in quads.iter_mut().filter(|quad| turned(quad)) {
            quad.normal = quad.normal.map(|v| -v);
        }
    }
}

/// Whether the quad is the whole side of the box around `middle` that its normal points out of.
fn covers_box_side(quad: &HeldQuad, middle: Vec3, half: Vec3) -> bool {
    let normal = Vec3::from(quad.normal);
    let [a, b, c, d] = quad.corners.map(|corner| Vec3::from(corner) - middle);
    let at_corner = |v: Vec3| v.abs().abs_diff_eq(half, 1e-3);
    let on_side = |v: Vec3| (v.dot(normal) - half.dot(normal.abs())).abs() < 1e-3;
    [a, b, c, d].into_iter().all(|v| at_corner(v) && on_side(v))
        && (a + c).abs_diff_eq(b + d, 1e-3)
        && !a.abs_diff_eq(b, 1e-3)
        && !b.abs_diff_eq(c, 1e-3)
}

/// The alphas of the texels a quad shows, `None` for one outside of the sheet.
fn alphas(atlas: &Image, uv: [[f32; 2]; 4]) -> impl Iterator<Item = Option<u8>> + '_ {
    let range = |axis: usize| {
        let low = uv.iter().map(|at| at[axis]).fold(f32::MAX, f32::min);
        let high = uv.iter().map(|at| at[axis]).fold(0.0, f32::max);
        let first = low.max(0.0) as usize;
        first..(high.ceil() as usize).max(first + 1)
    };
    let (columns, width) = (range(0), atlas.width as usize);
    range(1).flat_map(move |y| {
        columns.clone().map(move |x| {
            let at = (y * width + x) * 4 + 3;
            atlas.rgba.get(at).copied().filter(|_| x < width)
        })
    })
}

/// The models baked so far, by the key they are baked under and by block state.
#[derive(Default)]
struct Models {
    baked: Vec<Baked>,
    keys: FxHashMap<Box<str>, usize>,
    /// By block state and which of the models its position picks between.
    states: FxHashMap<(i32, usize), usize>,
}

impl Models {
    fn named(&self, key: &str) -> Option<&Baked> {
        self.keys.get(key).map(|&id| &self.baked[id])
    }

    fn of_state(&self, state: i32, choice: usize) -> Option<&Baked> {
        self.states.get(&(state, choice)).map(|&id| &self.baked[id])
    }
}

#[derive(Default)]
pub struct DroppedItems {
    kinds: ById<Kind>,
    models: Models,
    /// The keys of those whose model is on its way.
    ordered: FxHashSet<String>,
    tiles: Tiles,
    frame: u64,
    /// The models that found no room in frame `failed_in`, and how far away they are, squared.
    failed: Vec<(f32, usize)>,
    failed_in: u64,
    /// The last frame with too many models.
    crowded: Option<u64>,
    /// Something left the sheet since the last search for room for a finer model.
    room: bool,
    /// How far the entity is that asks for items now, squared; 0 for the player's own.
    asking: f32,
    uploads: Vec<([u32; 2], Image)>,
    /// Scratch for the key of a block state that is not there yet.
    key: String,
    quads: Vec<MobQuad>,
    /// Where the textures `quads` show lie in their atlas.
    textures: Arc<[HeldTexture]>,
    viewer: Option<Onlooker>,
    pub style: ItemStyle,
}

/// The Item Physics and 2D Items mods.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemStyle {
    pub physics: bool,
    pub flat: bool,
}

/// How a mod puts a thin item down, instead of the bobbing and spinning one.
fn modded(
    look: &ItemLook,
    shift: Vec3,
    lowest: f32,
    style: ItemStyle,
    viewer: Option<Onlooker>,
    thin: bool,
) -> Option<Mat4> {
    let phase = phase_of(look.uuid);
    let ground = Vec3::Y * REST_FIT;
    if style.physics {
        let turned = Mat4::from_translation(look.position + ground)
            * Mat4::from_rotation_y(phase)
            * Mat4::from_translation(shift);
        return Some(if thin {
            turned
                * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
                * Mat4::from_translation(Vec3::Y * -(lowest + LYING_CENTRE))
        } else {
            turned * Mat4::from_translation(Vec3::Y * -lowest)
        });
    }
    if !style.flat || !thin {
        return None;
    }
    let toward = viewer?.eye - look.position;
    let lift = Vec3::Y * (bob(look.age, phase) + REST_FIT - lowest);
    Some(
        Mat4::from_translation(look.position + lift)
            * Mat4::from_rotation_y(toward.x.atan2(toward.z))
            * Mat4::from_translation(shift),
    )
}

/// Half the height of a flat icon as it lies on the ground.
const LYING_CENTRE: f32 = 0.25;

/// Who the models are drawn for, to leave out what they cannot see.
#[derive(Clone, Copy)]
pub struct Onlooker {
    /// The camera, relative to the render origin.
    pub eye: Vec3,
    /// See [`crate::v774_displays::wide_view`].
    pub view: Frustum,
}

/// Which sides of a model are drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sides {
    /// All that may show, also the inside of a model around the camera.
    Both,
    /// Those of a display: only the ones whose front looks at the camera. The real client draws
    /// nothing of a display that the camera is in, be it stone or glass, an item or a block, and shows
    /// the inside of the far sides of a mirrored one (`1.21.11-shots-inside-displays`, runs
    /// 52205634942 and 52206662997).
    Front,
}

/// How far behind a side the camera must be before the side is left out: the drawn view bobs
/// around it by less.
const SIDE_SWAY: f32 = 0.25;
/// A model out of view for this many frames makes room for a finer one.
const IDLE: u64 = 200;
/// So often a finer model looks for room though nothing left the sheet.
const SEARCH: u64 = 64;

/// A block out of the chunk mesh.
pub struct LoneBlock<'a> {
    pub state: i32,
    /// Which of the state's models it shows.
    pub choice: usize,
    /// The corner of its cell.
    pub corner: Vec3,
    pub sides: &'a mako_render::v774::SideLights,
    /// It is blended over what is behind it, like slime in the chunk mesh.
    pub translucent: bool,
}

impl DroppedItems {
    /// Leaves out what `viewer` cannot see from now on, or nothing.
    pub fn look_from(&mut self, viewer: Option<Onlooker>) {
        self.viewer = viewer;
    }

    /// Makes sure every item lying within `range` of `center` has a texture
    /// cell. `bake` loads an item the first time it is seen.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        world: &World,
        caged: &EntityStore,
        center: [f64; 3],
        range: f64,
        variant: &dyn Fn(i32) -> usize,
        moving: &[super::pistons::MovingPiece],
        bake: Baker<'_>,
    ) {
        self.frame += 1;
        self.kinds.begin();
        for piece in moving {
            let distance: f64 = (0..3)
                .map(|axis| (piece.at[axis] - center[axis]).powi(2))
                .sum();
            if distance <= range * range {
                self.asking = distance as f32;
                self.ensure_state(piece.state as i32, piece.choice, bake);
            }
        }
        for entity in world.entities.iter().chain(caged.iter()) {
            let distance: f64 = entity
                .position
                .iter()
                .zip(center)
                .map(|(a, b)| (a - b) * (a - b))
                .sum();
            if distance > range * range {
                continue;
            }
            self.asking = distance as f32;
            // Held items first: a full sheet skips what comes last.
            for hand in [MAIN_HAND, OFF_HAND, super::worn_head::HEAD] {
                if let Some(name) = entity
                    .equipment
                    .get(&hand)
                    .filter(|stack| !stack.is_empty())
                    .and_then(|stack| {
                        if hand == super::worn_head::HEAD {
                            return super::head_look(world, stack);
                        }
                        super::item_look(world, stack, super::arm_place(world, entity, hand))
                    })
                {
                    self.ensure(hand_model(&name), bake);
                }
            }
            let name = || world.entity_kind_name(entity.kind);
            let Some(kind) = self.kinds.get(entity.kind, name, Kind::of) else {
                continue;
            };
            if kind.shows_ground_item
                && let Some(stack) = entity.equipment.get(&MAIN_HAND)
                && !stack.is_empty()
                && let Some(item) = super::item_look(world, stack, Place::Ground)
            {
                self.ensure(&item, bake);
            }
            if kind.cart
                && let Some(content) =
                    name().and_then(|name| super::vehicles::content(name, entity))
            {
                match content {
                    Content::State(state) => self.ensure_state(state, 0, bake),
                    Content::Model(model) => self.ensure(model, bake),
                }
            }
            let item: Option<Cow<'_, str>> = match kind.role {
                Role::Item => {
                    stack_of(entity).and_then(|stack| super::item_look(world, stack, Place::Ground))
                }
                Role::Projectile(kind) if kind.is_item() => {
                    name().and_then(|name| thrown_item(world, entity, name))
                }
                Role::Hanging(hanging::Kind::ItemFrame | hanging::Kind::GlowItemFrame) => {
                    hanging::frame_stack(entity)
                        .and_then(|stack| super::item_look(world, stack, Place::Fixed))
                }
                Role::Display(display::Kind::Item) => {
                    if let Some((stack, context)) = display::item(entity)
                        && let Some(name) =
                            super::item_look(world, stack, super::display_place(context))
                    {
                        self.ensure(super::displayed_model(&name, context), bake);
                    }
                    None
                }
                Role::Falling(kind) => {
                    match super::falling::block_of(kind, entity) {
                        Some(state) => self.ensure_state(state, variant(entity.id), bake),
                        None => self.ensure(super::vehicles::TNT, bake),
                    }
                    None
                }
                Role::Display(display::Kind::Block) => {
                    if let Some(state) = display::block_state(entity) {
                        self.ensure_state(state, 0, bake);
                    }
                    None
                }
                Role::Mob(_) => {
                    let block = name().and_then(|name| super::carried_block(name, entity));
                    if let Some(state) = block {
                        self.ensure_state(state, 0, bake);
                    }
                    None
                }
                Role::Other => match name() {
                    Some(super::fishing::BOBBER) => {
                        self.ensure(super::fishing::CAST_ROD, bake);
                        None
                    }
                    name => name.and_then(|name| super::shot_objects::item(world, entity, name)),
                },
                _ => None,
            };
            if let Some(name) = item {
                self.ensure(&name, bake);
            }
        }
        // What is asked for after this is the player's own.
        self.asking = 0.0;
    }

    /// [`Self::ensure`] for something `near` away, squared, that is no entity.
    pub fn ensure_from(&mut self, name: &str, near: f32, bake: Baker<'_>) {
        self.asking = near;
        self.ensure(name, bake);
        self.asking = 0.0;
    }

    /// [`Self::ensure`] for the `choice`th model of a block state.
    fn ensure_state(&mut self, state: i32, choice: usize, bake: Baker<'_>) {
        use std::fmt::Write;
        if let Some(&id) = self.models.states.get(&(state, choice)) {
            self.keep(id);
            return;
        }
        let mut key = std::mem::take(&mut self.key);
        key.clear();
        let _ = write!(key, "{STATE_PREFIX}{state}");
        if choice > 0 {
            let _ = write!(key, "@{choice}");
        }
        self.ensure(&key, bake);
        if let Some(&id) = self.models.keys.get(key.as_str()) {
            self.models.states.insert((state, choice), id);
        }
        self.key = key;
    }

    /// The head that `state` is; it has no model here, its faces are drawn like a head item's.
    pub fn skull_of_state(&self, state: i32) -> Option<HeadKind> {
        self.models.of_state(state, 0)?.skull
    }

    /// Draws a block's 1x1x1 model under `pose`.
    pub fn draw_state(
        &mut self,
        state: i32,
        pose: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        self.push_state(state, pose, brightness, Sides::Both, mesh);
    }

    /// The same for a block display.
    pub fn draw_displayed_state(
        &mut self,
        state: i32,
        pose: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        self.push_state(state, pose, brightness, Sides::Front, mesh);
    }

    fn push_state(
        &mut self,
        state: i32,
        pose: Mat4,
        brightness: f32,
        sides: Sides,
        mesh: &mut EntityMeshV774,
    ) {
        self.quads.clear();
        if let Some(baked) = self.models.of_state(state, 0)
            && let Some((item, slot)) = baked.drawable()
            && baked.in_view(&pose, self.viewer)
        {
            push_quads(
                baked,
                item,
                (pose, By::Itself),
                sides,
                self.viewer,
                &mut self.quads,
            );
            let brightness = if baked.unlit {
                mesh.set_light_tint(None);
                for quad in &mut self.quads {
                    quad.normal = Vec3::Y;
                }
                1.0
            } else {
                brightness
            };
            mesh.push(&self.quads, false, slot, [HELD_ATLAS; 2], brightness, false);
        }
    }

    /// Draws the block a minecart carries.
    pub fn draw_content(
        &mut self,
        content: Content,
        matrix: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        match content {
            Content::State(state) => self.draw_state(state, matrix, brightness, mesh),
            Content::Model(model) => self.draw_sprite(model, matrix, brightness, mesh),
        }
    }

    /// Draws the block of a primed TNT or a lit cart: the TNT model, or the one of `state`.
    pub fn draw_primed(
        &mut self,
        state: Option<i32>,
        matrix: Mat4,
        light: [f32; 3],
        white: bool,
        mesh: &mut EntityMeshV774,
    ) {
        self.quads.clear();
        let baked = match state {
            Some(state) => self.models.of_state(state, 0),
            None => self.models.named(super::vehicles::TNT),
        };
        if let Some(baked) = baked
            && let Some((item, slot)) = baked.drawable()
        {
            push_quads(
                baked,
                item,
                (matrix, By::Itself),
                Sides::Both,
                self.viewer,
                &mut self.quads,
            );
            mesh.push_primed(&self.quads, slot, [HELD_ATLAS; 2], light, white);
        }
    }

    /// Draws a falling block or one a piston moves, lit like the terrain. Sides turned away from
    /// `eye` are left out: a dripstone's two sides of one plane would flicker.
    pub fn draw_block(
        &mut self,
        block: LoneBlock<'_>,
        eye: Vec3,
        lighting: &mako_render::Lighting,
        mesh: &mut EntityMeshV774,
    ) {
        let LoneBlock {
            state,
            choice,
            corner,
            sides,
            translucent,
        } = block;
        self.quads.clear();
        if let Some(baked) = self.models.of_state(state, choice)
            && let Some((item, slot)) = baked.drawable()
        {
            push_quads(
                baked,
                item,
                (Mat4::IDENTITY, By::Itself),
                Sides::Both,
                None,
                &mut self.quads,
            );
            for quad in &mut self.quads {
                if quad.normal.dot(eye - corner - quad.corners[0]) <= 0.0 {
                    continue;
                }
                let colors = super::falling::corner_colors(
                    quad.corners.map(|c| c.to_array()),
                    quad.normal,
                    sides,
                    lighting,
                    mesh.nether(),
                );
                quad.corners = quad.corners.map(|c| c + corner);
                quad.translucent = translucent;
                mesh.push_block(quad, slot, [HELD_ATLAS; 2], colors);
            }
        }
    }

    /// Draws an item's model, centred on `pose`, with the item's transform for the display
    /// `context` (0 none, 1 and 2 third person left and right hand, 3 and 4 first person, 5 head,
    /// 6 gui, 7 ground, 8 fixed, 9 on a shelf).
    pub fn draw_display_item(
        &mut self,
        name: &str,
        context: u8,
        pose: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        self.push_in_context(name, context, pose, brightness, Sides::Both, mesh);
    }

    /// The same for an item display.
    pub fn draw_displayed_item(
        &mut self,
        name: &str,
        context: u8,
        pose: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        self.push_in_context(name, context, pose, brightness, Sides::Front, mesh);
    }

    fn push_in_context(
        &mut self,
        name: &str,
        context: u8,
        pose: Mat4,
        brightness: f32,
        sides: Sides,
        mesh: &mut EntityMeshV774,
    ) {
        // A glint drawn next must not cover the item before this one.
        self.quads.clear();
        let (name, colour) = split_colour(name);
        if let Some(baked) = self.models.named(name)
            && let Some((item, slot)) = baked.drawable()
        {
            let by = By::Context(context);
            if !baked.in_view(&(pose * baked.matrix(by)), self.viewer) {
                return;
            }
            push_quads(baked, item, (pose, by), sides, self.viewer, &mut self.quads);
            self.textures = Arc::clone(&item.sprite.textures);
            push_item(&self.quads, &item.sprite, colour, slot, brightness, mesh);
        }
    }

    /// Makes an item ready to be drawn in this frame. All colours of an item are one.
    pub fn ensure(&mut self, name: &str, bake: Baker<'_>) {
        let (name, _) = split_colour(name);
        if let Some(&id) = self.models.keys.get(name) {
            self.keep(id);
            return;
        }
        if self.ordered.contains(name) || !self.has_room() {
            return;
        }
        match bake(name) {
            Bake::Done(sprite) => self.arrived(name, sprite.map(|sprite| *sprite)),
            Bake::Ordered => {
                self.ordered.insert(name.to_string());
            }
            Bake::Later => {}
        }
    }

    /// The model of an item is there.
    pub fn arrived(&mut self, name: &str, sprite: Option<HeldSprite>) {
        self.ordered.remove(name);
        let baked = Baked::new(name, sprite);
        let id = match self.models.keys.get(name) {
            Some(&id) => {
                if let Some(old) = &mut self.models.baked[id].item {
                    old.hide(&mut self.tiles);
                }
                self.models.baked[id] = baked;
                self.failed.clear();
                id
            }
            None => {
                self.models
                    .keys
                    .insert(name.into(), self.models.baked.len());
                self.models.baked.push(baked);
                self.models.baked.len() - 1
            }
        };
        self.keep(id);
    }

    /// Whether one more model may be kept. If need be the longest unused half of those out of view
    /// goes; what is in view stays, so a server that shows too many kinds has no more of them baked.
    fn has_room(&mut self) -> bool {
        if self.models.baked.len() + self.ordered.len() < MAX_BAKED {
            return true;
        }
        if self.crowded == Some(self.frame) {
            return false;
        }
        let frame = self.frame;
        let gone = |baked: &Baked| {
            baked.item.as_ref().is_none_or(|item| !item.shown) && baked.used() + 1 < frame
        };
        let baked = self.models.baked.iter();
        let mut ages: Vec<u64> = baked.filter(|b| gone(b)).map(Baked::used).collect();
        ages.sort_unstable();
        let Some(&until) = ages.get(ages.len() / 2) else {
            self.crowded = Some(frame);
            return false;
        };
        // The others get new numbers.
        self.failed.clear();
        let old = std::mem::take(&mut self.models);
        let mut numbers = vec![None; old.baked.len()];
        for (baked, number) in old.baked.into_iter().zip(&mut numbers) {
            if !gone(&baked) || baked.used() > until {
                let id = self.models.baked.len();
                *number = Some(id);
                self.models.keys.insert(baked.key.clone(), id);
                self.models.baked.push(baked);
            }
        }
        let states = old.states.into_iter();
        self.models.states = states
            .filter_map(|(state, id)| Some((state, numbers[id]?)))
            .collect();
        true
    }

    /// Notes that model `id` is wanted this frame and puts its textures on the sheet.
    fn keep(&mut self, id: usize) {
        let asking = self.asking;
        if let Some(item) = &mut self.models.baked[id].item {
            let again = item.used == self.frame;
            item.near = if again { item.near.min(asking) } else { asking };
            item.used = self.frame;
            if !item.shown {
                self.show(id, asking);
            }
        }
    }

    /// Whether an item's textures are on the sheet.
    pub fn has(&self, name: &str) -> bool {
        let baked = self.models.named(name);
        baked.is_some_and(|baked| baked.drawable().is_some())
    }

    /// Puts the textures of a model on the sheet, as fine as there is room: first what no longer is
    /// in view makes room, then it gets coarser itself, then the largest one in view does, and in the
    /// end what is clearly farther away than `near` goes, if that is enough. What was drawn in the
    /// last frame counts as in view: it may be yet to come in this one.
    fn show(&mut self, id: usize, near: f32) {
        if self.failed_in != self.frame {
            self.failed_in = self.frame;
            self.failed.clear();
        }
        // Then only a gap is left for it.
        let hopeless = self.is_hopeless(id, near);
        if hopeless && self.tiles.are_full() {
            return;
        }
        let mut times = 1;
        while !self.place(id, times) {
            if !hopeless && self.hide_unused() {
                continue;
            }
            let finer = self.models.baked[id].item.as_ref();
            if finer.is_some_and(|item| item.is_finer(times)) {
                times *= 2;
            } else if hopeless {
                return;
            } else if !self.coarsen_largest() {
                self.take_place(id, near, times);
                return;
            }
        }
    }

    /// Puts a model in the place of farther ones, if that is room enough.
    fn take_place(&mut self, id: usize, near: f32, times: u32) {
        let Some(place) = self.make_place(id, near) else {
            if self.failed.len() < MOST_FAILED {
                self.failed.push((near, id));
            }
            return;
        };
        let baked = &mut self.models.baked;
        for item in baked.iter_mut().filter_map(|baked| baked.item.as_mut()) {
            if item.shown && item.lies_on(&place) {
                item.hide(&mut self.tiles);
            }
        }
        self.place(id, times);
        self.room = true;
    }

    /// Whether something nearer that needs no more room found none in this frame.
    fn is_hopeless(&self, id: usize, near: f32) -> bool {
        let item = |id: usize| self.models.baked[id].item.as_ref();
        self.failed.iter().any(|&(nearest, other)| {
            let pair = item(id).zip(item(other));
            near >= nearest && pair.is_some_and(|(item, other)| item.needs_as_much_as(other))
        })
    }

    /// The tiles for a model that finds no room, when as few as possible give way.
    fn make_place(&self, id: usize, near: f32) -> Option<Tiles> {
        let item = self.models.baked[id].item.as_ref()?;
        let shown = || {
            let items = self.models.baked.iter();
            let items = items.filter_map(|baked| baked.item.as_ref());
            items.filter(|item| item.shown)
        };
        let gives_way = |item: &&Item| item.near > near * FARTHER;
        // The farthest first.
        let order = |a: &&Item, b: &&Item| b.near.total_cmp(&a.near);
        let without = |gone: &mut dyn Iterator<Item = &Item>| {
            let mut tiles = self.tiles;
            gone.for_each(|item| item.leave(&mut tiles));
            item.place(tiles)
        };
        // One is enough in most cases, and all are not enough in most others.
        let first = shown().filter(gives_way).min_by(order)?;
        if let Some(place) = without(&mut std::iter::once(first)) {
            return Some(place);
        }
        without(&mut shown().filter(gives_way))?;
        let mut all: Vec<&Item> = shown().filter(gives_way).collect();
        all.sort_unstable_by(order);
        let (mut few, mut enough) = (1, all.len());
        while few + 1 < enough {
            let middle = few.midpoint(enough);
            match without(&mut all[..middle].iter().copied()) {
                Some(_) => enough = middle,
                None => few = middle,
            }
        }
        without(&mut all[..enough].iter().copied())
    }

    fn place(&mut self, id: usize, times: u32) -> bool {
        let item = self.models.baked[id].item.as_mut();
        item.is_none_or(|item| {
            item.show(times, &mut self.tiles, item_ring_start(), &mut self.uploads)
        })
    }

    /// Takes everything off the sheet that is out of view for long.
    fn hide_idle(&mut self) -> bool {
        let mut any = false;
        let items = self.models.baked.iter_mut();
        for item in items.filter_map(|baked| baked.item.as_mut()) {
            if item.shown && item.used + IDLE < self.frame {
                item.hide(&mut self.tiles);
                any = true;
            }
        }
        any
    }

    /// Takes the model off the sheet that is out of view the longest.
    fn hide_unused(&mut self) -> bool {
        let items = self.models.baked.iter_mut();
        let unused = items
            .filter_map(|baked| baked.item.as_mut())
            .filter(|item| item.shown && item.used + 1 < self.frame)
            .min_by_key(|item| item.used);
        let Some(unused) = unused else {
            return false;
        };
        unused.hide(&mut self.tiles);
        self.room = true;
        true
    }

    /// Shows the model with the most room in half its size, unless all are as coarse as may be.
    fn coarsen_largest(&mut self) -> bool {
        let models = self.models.baked.iter().enumerate();
        let largest = models
            .filter_map(|(id, baked)| Some((id, baked.item.as_ref()?)))
            .filter(|(_, item)| item.shown && item.is_finer(item.times))
            .max_by_key(|(_, item)| item.tiles())
            .map(|(id, item)| (id, item.times * 2));
        let Some((id, times)) = largest else {
            return false;
        };
        // A new place first, so that the old one is whole again. Else a part of the old one.
        if !self.place(id, times) {
            if let Some(item) = &mut self.models.baked[id].item {
                item.hide(&mut self.tiles);
            }
            self.place(id, times);
        }
        self.room = true;
        true
    }

    /// One model a frame that is coarser than its pack has it gets finer, if there is room beside
    /// all that is in view. No other gives way for it, so they do not take turns.
    pub fn refine(&mut self) {
        let search = self.room || self.frame.is_multiple_of(SEARCH);
        let full = self.failed_in == self.frame && !self.failed.is_empty();
        if full || !search {
            return;
        }
        let mut waits = false;
        for id in 0..self.models.baked.len() {
            let Some(item) = &self.models.baked[id].item else {
                continue;
            };
            if item.shown && item.times > 1 && item.used == self.frame {
                if self.place(id, item.times / 2) {
                    return;
                }
                waits = true;
            }
        }
        self.room = waits && self.hide_idle();
    }

    /// Forgets every model: the resource packs changed.
    pub fn forget(&mut self) {
        self.models = Models::default();
        self.ordered.clear();
        self.tiles = Tiles::default();
        self.uploads.clear();
        self.failed.clear();
        self.crowded = None;
    }

    /// The sheet pixel where the first 16 by 16 texture of an item starts, one pixel in from its
    /// tile's corner.
    pub fn icon_origin(&self, name: &str) -> Option<(u32, u32)> {
        let [x, y] = self.models.named(name)?.drawable()?.0.icon();
        let [left, top] = cell_origin(item_ring_start());
        // The first cell is not the leftmost of its row, so a later one can lie further left.
        let along = |start: u32, shift: f32| (start as f32 + shift) as u32;
        Some((along(left, x), along(top, y)))
    }

    /// How many texels of the sheet that texture is wide.
    pub fn icon_span(&self, name: &str) -> Option<f32> {
        Some(self.models.named(name)?.drawable()?.0.span())
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, ([u32; 2], Image)> {
        self.uploads.drain(..)
    }

    /// Draws an item held in a hand whose arm part has the model matrix
    /// `arm` (vanilla `ItemInHandLayer`: turn the item out of the fist, then
    /// the item's third-person display transform, mirrored for the left hand).
    pub fn draw_held(
        &mut self,
        name: &str,
        arm: Mat4,
        left: bool,
        brightness: f32,
        glint: bool,
        mesh: &mut EntityMeshV774,
    ) {
        let (name, colour) = split_colour(name);
        let Some(baked) = self.models.named(name) else {
            return;
        };
        let Some((item, slot)) = baked.drawable() else {
            return;
        };
        self.quads.clear();
        push_quads(
            baked,
            item,
            (arm, By::Hand(left)),
            Sides::Both,
            self.viewer,
            &mut self.quads,
        );
        self.textures = Arc::clone(&item.sprite.textures);
        push_item(&self.quads, &item.sprite, colour, slot, brightness, mesh);
        if glint {
            self.draw_glint(mesh);
        }
    }

    /// Draws an item as it lies on the ground, at `place` (a mob's mouth or crossed arms).
    pub fn draw_ground_item(
        &mut self,
        name: &str,
        place: Mat4,
        brightness: f32,
        glint: bool,
        mesh: &mut EntityMeshV774,
    ) {
        self.draw_display_item(name, GROUND, place, brightness, mesh);
        if glint {
            self.draw_glint(mesh);
        }
    }

    /// Draws an item in the item frame whose flat item matrix is `frame`, as large as its model's
    /// `fixed` display makes it: a flat item fills it, a block is half as big.
    pub fn draw_framed(
        &mut self,
        name: &str,
        frame: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let pose = frame
            * Mat4::from_translation(Vec3::splat(0.5))
            * Mat4::from_rotation_y(-std::f32::consts::PI);
        self.draw_display_item(name, FIXED, pose, brightness, mesh);
    }

    /// From where to where an item reaches on a shelf, in item models from the slot's middle. An icon
    /// counts as a whole square. A skull reaches over `skull` blocks of its model.
    pub fn shelf_reach(&self, name: &str, skull: [f32; 2]) -> [f32; 2] {
        let (name, _) = split_colour(name);
        let Some((baked, sprite)) = self
            .models
            .named(name)
            .and_then(|baked| Some((baked, baked.sprite()?)))
        else {
            return [0.0; 2];
        };
        if let Some(special) = sprite.special.as_ref().filter(|_| baked.skull.is_some()) {
            let placed = display_matrix(&special.on_shelf);
            return skull.map(|y| placed.transform_point3(Vec3::new(0.5, y, 0.5)).y);
        }
        let shelf = baked.matrix(By::Context(9));
        if !sprite.model.block {
            return [0.0, 1.0].map(|y| shelf.transform_point3(Vec3::new(0.5, y, 0.5)).y);
        }
        let corners = sprite.model.quads.iter().flat_map(|quad| quad.corners);
        corners
            .map(|corner| shelf.transform_point3(Vec3::from(corner)).y)
            .map(|y| [y, y])
            .reduce(|[low, high], [y, _]| [low.min(y), high.max(y)])
            .unwrap_or([0.0; 2])
    }

    /// The skull a baked item draws, if it is one.
    pub fn skull(&self, name: &str) -> Option<HeadKind> {
        self.models.named(name)?.skull
    }

    /// Where a skull lying on the ground is, copy `copy` of a stack: the item's `ground` display
    /// under the bobbing and the turn. `lowest` gives the lowest point of the skull so displayed.
    pub fn skull_ground(
        &self,
        name: &str,
        look: &ItemLook,
        copy: usize,
        lowest: impl Fn(&Mat4) -> f32,
    ) -> Option<Mat4> {
        let baked = self.models.named(name)?;
        let special = baked.sprite()?.special.as_ref()?;
        let n = copies(look.count);
        let shift = *copy_offsets(n, look.item_id, baked.depth)
            .get(copy)
            .filter(|_| copy < n)?;
        let display = display_matrix(&special.ground);
        Some(resting(look, shift, display, lowest(&display)))
    }

    /// Where a skull is in an item frame whose flat item matrix is `frame`: the `fixed` display
    /// in place of the flat default (a half turn about the vertical axis).
    pub fn skull_framed(&self, name: &str, frame: Mat4) -> Option<Mat4> {
        let special = self.models.named(name)?.sprite()?.special.as_ref()?;
        Some(
            frame
                * Mat4::from_translation(Vec3::splat(0.5))
                * Mat4::from_rotation_y(-std::f32::consts::PI)
                * display_matrix(&special.fixed),
        )
    }

    /// Where a skull is in a hand with arm matrix `arm`.
    pub fn skull_held(&self, name: &str, arm: Mat4, left: bool) -> Option<Mat4> {
        let baked = self.models.named(name)?;
        baked.sprite()?.special.as_ref()?;
        Some(arm * baked.matrix(By::Hand(left)))
    }

    /// An item in the head slot that only looks like a skull.
    pub fn skull_worn(&self, name: &str, head: Mat4) -> Option<Mat4> {
        let sprite = self.models.named(name)?.sprite()?;
        sprite.special.as_ref()?;
        Some(on_head(head, 0.0) * display_matrix(&sprite.model.head))
    }

    /// Where a skull is in an item display under `pose` for the display `context`.
    pub fn skull_displayed(&self, name: &str, context: u8, pose: Mat4) -> Option<Mat4> {
        let sprite = self.models.named(name)?.sprite()?;
        let special = sprite.special.as_ref()?;
        let display = match context {
            1 | 2 => &sprite.model.third_person,
            3 | 4 => &sprite.model.first_person,
            5 => &sprite.model.head,
            6 => &special.gui,
            7 => &special.ground,
            8 => &special.fixed,
            9 => &special.on_shelf,
            _ => return Some(pose * Mat4::from_translation(Vec3::splat(-0.5))),
        };
        Some(pose * display_matrix(display))
    }

    /// Draws an item worn in the head slot of a part with the model matrix `head`: down a
    /// quarter block, turned round, shrunk to 0.625 and flipped, then the item model's `head`
    /// display transform. Measured on the real client (run 50586022973, `worn_close-b`): a
    /// carved pumpkin on a husk's head is 86 px wide and high, ours 86 by 85, where the husk's
    /// 8-unit head is 66 px: 16 pixels times 0.625 is 10 units, good to about 1.2 % (1 px of 86).
    ///
    /// A spyglass in use is drawn the same way, `aside` blocks off the middle, at the eye
    /// (`1.21.11-shots-overlays` `spyglass_views-front`).
    pub fn draw_worn(
        &mut self,
        name: &str,
        head: Mat4,
        aside: f32,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        let (name, colour) = split_colour(name);
        let Some(baked) = self.models.named(name) else {
            return;
        };
        let Some((item, slot)) = baked.drawable() else {
            return;
        };
        let sprite = &item.sprite;
        let placed = (on_head(head, aside), By::Context(HEAD));
        self.quads.clear();
        push_quads(baked, item, placed, Sides::Both, None, &mut self.quads);
        push_item(&self.quads, sprite, colour, slot, brightness, mesh);
    }

    /// Draws an item's model with `matrix` (a thrown snowball, egg or ender
    /// pearl facing the camera). Items without a texture cell are skipped.
    pub fn draw_sprite(
        &mut self,
        name: &str,
        matrix: Mat4,
        brightness: f32,
        mesh: &mut EntityMeshV774,
    ) {
        self.quads.clear();
        let (name, colour) = split_colour(name);
        if let Some(baked) = self.models.named(name)
            && let Some((item, slot)) = baked.drawable()
        {
            push_quads(
                baked,
                item,
                (matrix, By::Itself),
                Sides::Both,
                self.viewer,
                &mut self.quads,
            );
            self.textures = Arc::clone(&item.sprite.textures);
            push_item(&self.quads, &item.sprite, colour, slot, brightness, mesh);
        }
    }

    /// The enchantment glint over what was drawn last.
    pub fn draw_glint(&self, mesh: &mut EntityMeshV774) {
        mesh.push_item_glint(&self.quads, &self.textures, glint_slot());
    }

    /// Draws one item entity at `position` (camera-relative feet). Items
    /// without a texture cell are skipped.
    pub fn draw(&mut self, name: &str, look: &ItemLook, mesh: &mut EntityMeshV774) {
        let ItemLook {
            count, brightness, ..
        } = *look;
        self.quads.clear();
        let (name, colour) = split_colour(name);
        let Some(baked) = self.models.named(name) else {
            return;
        };
        let Some((item, slot)) = baked.drawable() else {
            return;
        };
        let sprite = &item.sprite;
        let n = copies(count);
        let shifts = copy_offsets(n, look.item_id, baked.depth);
        self.textures = Arc::clone(&sprite.textures);
        let thin = baked.depth <= FLAT_DEPTH;
        for shift in shifts.iter().take(n) {
            let pose = modded(look, *shift, baked.lowest, self.style, self.viewer, thin)
                .unwrap_or_else(|| resting(look, *shift, Mat4::IDENTITY, baked.lowest));
            push_quads(
                baked,
                item,
                (pose, By::Context(GROUND)),
                Sides::Both,
                self.viewer,
                &mut self.quads,
            );
        }
        push_item(&self.quads, sprite, colour, slot, brightness, mesh);
    }
}

/// An item's quads under a pose, each of its models as `by` places it there: its baked ones, or the
/// trident's own model. The sides of a closed model that `viewer` is behind are left out, its other
/// sides cover them.
fn push_quads(
    baked: &Baked,
    item: &Item,
    (pose, by): (Mat4, By),
    sides: Sides,
    viewer: Option<Onlooker>,
    out: &mut Vec<MobQuad>,
) {
    let mut first = 0;
    for shown in &baked.shown {
        let quads = item.sprite.model.quads.get(first..shown.end);
        first = shown.end;
        let matrix = pose * shown.matrix(by);
        push_model(
            baked,
            item,
            quads.unwrap_or_default(),
            matrix,
            sides,
            viewer,
            out,
        );
    }
}

fn push_model(
    baked: &Baked,
    item: &Item,
    model: &[HeldQuad],
    matrix: Mat4,
    sides: Sides,
    viewer: Option<Onlooker>,
    out: &mut Vec<MobQuad>,
) {
    let size = HELD_ATLAS as f32;
    // Mirroring turns every side over (`1.21.11-item-mirrored`, run 52354411626).
    let facing = matrix.determinant().signum();
    if baked.trident {
        let first = out.len();
        held_trident_quads(matrix, Mat3::IDENTITY, size, out);
        let [x, y] = item.origin().map(|c| c / size);
        for quad in &mut out[first..] {
            quad.uvs = quad.uvs.map(|[u, v]| [u + x, v + y]);
        }
    } else if let Some(viewer) = viewer.filter(|_| sides == Sides::Front) {
        let seen = (viewer.eye, 0.0, facing);
        push_seen_quads(model, matrix, size, seen, out);
    } else if let Some(viewer) =
        viewer.filter(|viewer| baked.closed && !baked.surrounds(&matrix, viewer.eye))
    {
        let seen = (viewer.eye, SIDE_SWAY, facing);
        push_seen_quads(model, matrix, size, seen, out);
    } else {
        held_quads(matrix, model, size, Mat3::IDENTITY, out);
    }
}

/// Where the front of a side looks. The normal of a crossed plane is only the one it is lit by.
fn front_of(quad: &HeldQuad) -> Vec3 {
    let [a, b, c, _] = quad.corners.map(Vec3::from);
    let (across, lit) = ((c - a).cross(b - a), Vec3::from(quad.normal));
    if across.length_squared() < 1e-12 {
        return lit;
    }
    across * across.dot(lit).signum()
}

/// [`held_quads`] of the sides that `eye` is not further behind than `sway`, or in front of with a
/// `facing` of -1.
fn push_seen_quads(
    model: &[HeldQuad],
    matrix: Mat4,
    size: f32,
    (eye, sway, facing): (Vec3, f32, f32),
    out: &mut Vec<MobQuad>,
) {
    let normals = Mat3::from_mat4(matrix).inverse().transpose();
    for quad in model {
        let normal = (normals * Vec3::from(quad.normal)).normalize_or_zero();
        let corner = matrix.transform_point3(Vec3::from(quad.corners[0]));
        let front = (normals * front_of(quad)).normalize_or_zero();
        if front.dot(eye - corner) * facing < -sway {
            continue;
        }
        out.push(MobQuad {
            corners: quad
                .corners
                .map(|corner| matrix.transform_point3(Vec3::from(corner))),
            uvs: quad.uv.map(|[u, v]| [u / size, v / size]),
            normal,
            part: if quad.tint == TINT_STACK {
                COLOURED_PART
            } else {
                "held_item"
            },
            overlay: false,
            translucent: false,
        });
    }
}

/// Where a held item sits against the arm matrix `arm`: out in front of the hand with the
/// model's third person display. A left hand mirrors the model's left-hand entry, or the right
/// one's when it has none: the shield, the bow and every tool have their own.
fn held_matrix(displays: &Displays, arm: Mat4, left: bool) -> Mat4 {
    let side = if left { -1.0 } else { 1.0 };
    let mut display = displays.third_person;
    if left {
        display = displays.third_person_left.unwrap_or(display).mirrored();
    }
    arm * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
        * Mat4::from_rotation_y(std::f32::consts::PI)
        * Mat4::from_translation(Vec3::new(side / 16.0, 0.125, -0.625))
        * display_matrix(&display)
}

/// Where the head slot has the middle of an item, from the matrix of the head.
fn on_head(head: Mat4, aside: f32) -> Mat4 {
    head * Mat4::from_translation(Vec3::new(aside, -0.25, 0.0))
        * Mat4::from_rotation_y(std::f32::consts::PI)
        * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625))
}

/// The model's transform in a display `context`, from the Minecraft Wiki's model page: the hand
/// contexts use the model's own display entries; the others the defaults of the `generated` item
/// parent (flat items) or the `block` parent (cubes). The result takes the model's 0..1 space to
/// one centred on the origin.
fn context_matrix(displays: &Displays, context: u8) -> Mat4 {
    let display = match context {
        1 => displays
            .third_person_left
            .unwrap_or(displays.third_person)
            .mirrored(),
        2 => displays.third_person,
        3 => displays
            .first_person_left
            .unwrap_or(displays.first_person)
            .mirrored(),
        4 => displays.first_person,
        HEAD => displays.head,
        6 => displays.gui,
        GROUND => displays.ground,
        FIXED => displays.fixed,
        9 => displays.on_shelf,
        _ => return Mat4::from_translation(Vec3::splat(-0.5)),
    };
    display_matrix(&display)
}

#[cfg(test)]
mod tests {
    use mako_assets::ItemDisplay;

    use super::*;

    fn sprite(block: bool) -> HeldSprite {
        HeldSprite {
            textures: Default::default(),
            model: HeldModel {
                quads: vec![HeldQuad {
                    corners: [
                        [0.0, 1.0, 0.5],
                        [1.0, 1.0, 0.5],
                        [1.0, 0.0, 0.5],
                        [0.0, 0.0, 0.5],
                    ],
                    uv: [[1.0, 1.0], [17.0, 1.0], [17.0, 17.0], [1.0, 17.0]],
                    normal: [0.0, 0.0, 1.0],
                    tint: 255,
                }],
                block,
                frame_turned: false,
                third_person: ItemDisplay::default(),
                first_person: ItemDisplay::default(),
                head: ItemDisplay::default(),
            },
            special: None,
            first_person_left: None,
            contexts: Box::default(),
            stack_colour: 0xff_ffff,
            more: Vec::new(),
            atlas: Image {
                width: HELD_ATLAS,
                height: HELD_ATLAS,
                rgba: vec![255; (HELD_ATLAS * HELD_ATLAS * 4) as usize],
            },
        }
    }

    fn held_centre(left: bool, holding: [bool; 2]) -> Vec3 {
        use mako_render::v774::{MAX_PARTS, MobPose, mob_model};
        let player = mob_model("minecraft:player").unwrap();
        let pose = MobPose {
            holding,
            ..MobPose::default()
        };
        let mut quads = Vec::new();
        let mut mats = [Mat4::IDENTITY; MAX_PARTS];
        player.quads_and_parts(&pose, &mut quads, &mut mats);
        let arm = player
            .part_index(if left { "left_arm" } else { "right_arm" })
            .unwrap();
        let mut items = DroppedItems::default();
        items.ensure("minecraft:stick", &mut |_| Bake::done(Some(sprite(false))));
        let mut mesh = EntityMeshV774::default();
        items.draw_held("minecraft:stick", mats[arm], left, 1.0, false, &mut mesh);
        assert!(!items.quads.is_empty());
        let corners: Vec<Vec3> = items.quads.iter().flat_map(|q| q.corners).collect();
        corners.iter().sum::<Vec3>() / corners.len() as f32
    }

    #[test]
    fn twenty_colours_of_one_item_share_its_cell_and_are_all_drawn() {
        let mut items = DroppedItems::default();
        let mut mesh = EntityMeshV774::default();
        let looks: Vec<_> = (0..20)
            .map(|n| format!("minecraft:potion|tint:{n:06x}"))
            .collect();
        for look in &looks {
            items.ensure(look, &mut |_| Bake::done(Some(sprite(false))));
        }
        for look in &looks {
            items.draw_sprite(look, Mat4::IDENTITY, 1.0, &mut mesh);
        }
        assert_eq!(mesh.quad_count(), looks.len());
        assert_eq!(items.drain_uploads().count(), 1);
    }

    /// `1.21.11-item-models/place_display1` and `place_stand1`, oracle run 52188722072.
    #[test]
    fn each_model_of_a_composite_has_its_own_display() {
        let mut both = sprite(false);
        let quad = both.model.quads[0];
        both.model.quads.push(quad);
        let moved = |x: f32| ItemDisplay {
            translation: [x, 0.0, 0.0],
            ..ItemDisplay::default()
        };
        let displays = mako_assets::Displays {
            third_person: moved(0.25),
            head: moved(0.5),
            ground: moved(2.0),
            ..both.displays()
        };
        both.more = vec![mako_assets::MorePart { first: 1, displays }];
        let mut items = DroppedItems::default();
        items.ensure("shop:both", &mut |_| Bake::done(Some(both.clone())));
        let mut mesh = EntityMeshV774::default();
        let apart = |items: &DroppedItems| {
            assert_eq!(items.quads.len(), 2);
            items.quads[1].corners[0] - items.quads[0].corners[0]
        };
        items.draw_display_item("shop:both", GROUND, Mat4::IDENTITY, 1.0, &mut mesh);
        assert!(apart(&items).abs_diff_eq(Vec3::X * 2.0, 1e-5));
        items.draw_display_item("shop:both", FIXED, Mat4::IDENTITY, 1.0, &mut mesh);
        assert!(apart(&items).abs_diff_eq(Vec3::ZERO, 1e-5));
        items.draw_worn("shop:both", Mat4::IDENTITY, 0.0, 1.0, &mut mesh);
        assert!(apart(&items).abs_diff_eq(Vec3::X * -0.3125, 1e-5));
        items.draw_held("shop:both", Mat4::IDENTITY, false, 1.0, false, &mut mesh);
        assert!((apart(&items).length() - 0.25).abs() < 1e-5);
        // As it is, without a display, all of it is one model.
        items.draw_sprite("shop:both", Mat4::IDENTITY, 1.0, &mut mesh);
        assert!(apart(&items).abs_diff_eq(Vec3::ZERO, 1e-5));
    }

    #[test]
    fn a_held_item_sits_in_the_hand_in_front_of_the_body() {
        // Body yaw 0 faces +Z; the right hand is on -X, the left on +X.
        let right = held_centre(false, [true, false]);
        assert!(right.x < -0.15 && right.x > -0.7, "{right}");
        assert!(right.y > 0.3 && right.y < 1.1, "{right}");
        assert!(right.z > 0.0, "the item points forward: {right}");
        let left = held_centre(true, [false, true]);
        assert!(left.x > 0.15 && left.x < 0.7, "{left}");
        assert!((left.y - right.y).abs() < 1e-3);
    }

    #[test]
    fn a_shield_hangs_as_high_in_the_left_hand_as_in_the_right() {
        let display = |pixels: [f32; 3]| ItemDisplay {
            rotation: [0.0, 90.0, 0.0],
            translation: pixels.map(|v| v / 16.0),
            scale: [1.0; 3],
        };
        // The entries of the game's `item/shield` model.
        let mut shield = sprite(true);
        shield.model.third_person = display([10.0, 6.0, -4.0]);
        shield.contexts.third_person_left = Some(display([10.0, 6.0, 12.0]));
        let at = |left| {
            held_matrix(&shield.displays(), Mat4::IDENTITY, left).transform_point3(Vec3::ZERO)
        };
        let (left, right) = (at(true), at(false));
        assert!((left.y - right.y).abs() < 1e-5, "{left} {right}");
        assert!((left.z - right.z).abs() < 1e-5, "{left} {right}");
        assert!((left.x + right.x).abs() < 1e-5, "{left} {right}");
    }

    #[test]
    fn bobbing_stays_between_zero_and_two_tenths_and_repeats() {
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        for tick in 0..200 {
            let height = bob(tick as f32, 1.3);
            low = low.min(height);
            high = high.max(height);
        }
        assert!((-1e-6..0.01).contains(&low), "{low}");
        assert!(high <= 0.2 + 1e-6 && high > 0.19, "{high}");
        let period = std::f32::consts::TAU * BOB_TICKS;
        assert!((bob(7.0, 0.4) - bob(7.0 + period, 0.4)).abs() < 1e-4);
        assert!((bob(0.0, 0.0) - 0.1).abs() < 1e-6, "starts at mid height");
    }

    #[test]
    fn spinning_is_slow_and_starts_at_the_phase() {
        assert_eq!(spin(0.0, 0.7), 0.7);
        let quarter_turn_ticks = std::f32::consts::FRAC_PI_2 * SPIN_TICKS;
        assert!((spin(quarter_turn_ticks, 0.0) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!(spin(20.0, 0.0) < 1.1, "about one radian a second");
    }

    #[test]
    fn phases_differ_between_entities_and_stay_in_one_turn() {
        let phases: Vec<f32> = (0..16).map(|id| phase_of(0x6d61_0000 | id)).collect();
        assert!(
            phases
                .iter()
                .all(|p| (0.0..std::f32::consts::TAU).contains(p))
        );
        let mut distinct = phases.clone();
        distinct.sort_by(f32::total_cmp);
        distinct.dedup();
        assert!(distinct.len() > 12);
    }

    #[test]
    fn stacks_show_more_copies_as_they_grow() {
        let counts = [1, 2, 16, 17, 32, 33, 48, 49, 64];
        let shown: Vec<usize> = counts.iter().map(|&c| copies(c)).collect();
        assert_eq!(shown, [1, 2, 2, 3, 3, 4, 4, 5, 5]);
        assert_eq!(copies(0), 1);
    }

    /// A model of the unit cube cut off at `low` and `high`, displayed on the ground as `scale` and
    /// `translation` (in pixels) say.
    fn on_the_ground(age: f32, [low, high]: [f32; 2], scale: f32, translation: [f32; 3]) -> Mat4 {
        let display = display_matrix(&ItemDisplay {
            rotation: [0.0; 3],
            translation: translation.map(|pixels| pixels / 16.0),
            scale: [scale; 3],
        });
        let points = [low, high].map(|y| Vec3::new(0.5, y, 0.5));
        let lowest = lowest_point(&display, points.into_iter()).unwrap();
        let look = ItemLook {
            count: 1,
            item_id: 1,
            uuid: 0,
            position: Vec3::new(10.0, 64.0, -3.0),
            age,
            brightness: 1.0,
        };
        resting(&look, Vec3::ZERO, display, lowest)
    }

    #[test]
    fn every_model_rests_with_its_lowest_point_at_one_height() {
        let height = 64.0 + 0.1 + REST_FIT;
        for (range, scale, translation) in [
            ([0.0, 1.0], 0.5, [0.0, 2.0, 0.0]),
            ([0.0, 1.0], 0.25, [0.0, 3.0, 0.0]),
            ([0.0, 0.5], 0.25, [0.0, 3.0, 0.0]),
            ([0.3, 0.7], 0.5, [0.0, 3.0, 0.0]),
            ([-0.5, 1.5], 0.25, [2.0, 4.0, 2.0]),
        ] {
            let placed = on_the_ground(0.0, range, scale, translation);
            let [low, high] = range.map(|y| placed.transform_point3(Vec3::new(0.5, y, 0.5)));
            assert!((low.y - height).abs() < 1e-5, "{range:?}: {}", low.y);
            assert!((high.y - low.y - scale * (range[1] - range[0])).abs() < 1e-5);
            let aside = [translation[0], translation[2]].map(|pixels| pixels / 16.0);
            assert!(
                (low.x - 10.0 - aside[0]).abs() < 1e-5 && (low.z + 3.0 - aside[1]).abs() < 1e-5
            );
        }
    }

    #[test]
    fn the_model_turns_about_its_own_centre() {
        let [before, after] =
            [0.0, 40.0].map(|age| on_the_ground(age, [0.0, 1.0], 0.5, [0.0, 2.0, 0.0]));
        let centre = |m: Mat4| m.transform_point3(Vec3::splat(0.5));
        let (a, b) = (centre(before), centre(after));
        assert!((a.x - b.x).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5);
        let corner = |m: Mat4| m.transform_point3(Vec3::new(1.0, 0.5, 0.5));
        assert!((corner(before) - corner(after)).length() > 0.05, "it spins");
    }

    /// A wall of item frames over a storage room: every kind is there, each with its own texture.
    #[test]
    fn hundreds_of_kinds_are_shown_at_once_each_with_its_own_texels() {
        let mut items = DroppedItems::default();
        let mut bake = |_: &str| Bake::done(Some(sprite(false)));
        items.frame = 1;
        let names: Vec<_> = (0..500).map(|n| format!("minecraft:item_{n}")).collect();
        for name in &names {
            items.ensure(name, &mut bake);
        }
        let places: std::collections::HashSet<_> = names
            .iter()
            .filter_map(|name| items.icon_origin(name))
            .collect();
        assert_eq!(places.len(), names.len());
        assert_eq!(items.drain_uploads().count(), names.len());
        // The large atlas each came with is given back.
        assert!(!sprite(false).atlas.rgba.is_empty());
        let kept = items.models.baked.iter().filter_map(Baked::sprite);
        let empty = kept.filter(|sprite| sprite.atlas.rgba.capacity() == 0);
        assert_eq!(empty.count(), names.len());
        items.frame = 2;
        for name in &names {
            items.ensure(name, &mut bake);
        }
        assert_eq!(
            items.drain_uploads().count(),
            0,
            "nothing moves in the next frame"
        );
    }

    /// An item of a resource pack whose texture is `side` texels wide.
    fn fine(side: u32) -> HeldSprite {
        let mut out = sprite(false);
        let far = side as f32;
        out.textures = Arc::from([HeldTexture {
            name: "minecraft:item/x".into(),
            at: [1.0; 2],
            span: far,
        }]);
        out.model.quads[0].uv = [
            [1.0, 1.0],
            [far + 1.0, 1.0],
            [far + 1.0; 2],
            [1.0, far + 1.0],
        ];
        let size = side + 2;
        out.atlas = Image {
            width: size,
            height: size,
            rgba: vec![255; (size * size * 4) as usize],
        };
        out
    }

    #[test]
    fn a_fine_pack_gets_coarser_but_no_item_goes() {
        for side in [24, 32, 64] {
            let mut items = DroppedItems::default();
            let mut bake = |_: &str| Bake::done(Some(fine(side)));
            let names: Vec<_> = (0..600).map(|n| format!("minecraft:item_{n}")).collect();
            let frame = |items: &mut DroppedItems, bake: Baker<'_>, count: usize| {
                items.frame += 1;
                for name in &names[..count] {
                    items.ensure(name, bake);
                }
                items.refine();
            };
            let spans = |items: &DroppedItems, count: usize| -> Vec<f32> {
                let span = |name: &String| items.icon_span(name).expect("every item is there");
                names[..count].iter().map(span).collect()
            };
            // A few are as fine as the pack has them.
            frame(&mut items, &mut bake, 5);
            assert_eq!(spans(&items, 5), [side as f32; 5], "{side}");
            // Everything finds room, whatever it takes from the size.
            frame(&mut items, &mut bake, names.len());
            assert!(spans(&items, names.len()).iter().all(|span| *span >= 16.0));
            let places: std::collections::HashSet<_> = names
                .iter()
                .filter_map(|name| items.icon_origin(name))
                .collect();
            assert_eq!(places.len(), names.len());
            // Then nothing moves any more.
            for _ in 0..names.len() {
                frame(&mut items, &mut bake, names.len());
            }
            items.uploads.clear();
            for _ in 0..2 * SEARCH {
                frame(&mut items, &mut bake, names.len());
            }
            assert!(items.uploads.is_empty(), "{side}");
            // Once the others are gone for a while, those that stay are fine again.
            for _ in 0..2 * IDLE {
                frame(&mut items, &mut bake, 5);
            }
            assert_eq!(spans(&items, 5), [side as f32; 5], "{side}");
        }
    }

    /// A wall of a fine pack from near to far: what is near gets coarser before what is far goes,
    /// and only a box for which that is not enough takes the place of the farthest.
    #[test]
    fn the_near_ones_get_coarser_before_a_far_one_goes() {
        let mut items = DroppedItems::default();
        let names: Vec<_> = (0..600).map(|n| format!("minecraft:item_{n}")).collect();
        let mut large = sprite(true);
        for quad in &mut large.model.quads {
            quad.uv = [[0.0, 0.0], [71.0, 0.0], [71.0, 53.0], [0.0, 53.0]];
        }
        let look = |items: &mut DroppedItems, boxes: usize| {
            items.frame += 1;
            for (n, name) in names.iter().enumerate() {
                items.asking = (1.0 + n as f32 * 0.1).powi(2);
                items.ensure(name, &mut |_| Bake::done(Some(fine(64))));
            }
            items.asking = 1.0;
            for n in 0..boxes {
                items.ensure(&format!("state:{n}"), &mut |_| {
                    Bake::done(Some(large.clone()))
                });
            }
            items.refine();
            items.drain_uploads().count()
        };
        let gone = |items: &DroppedItems| -> Vec<usize> {
            let gone = |n: &usize| !items.has(&names[*n]);
            (0..names.len()).filter(gone).collect()
        };
        look(&mut items, 0);
        look(&mut items, 0);
        assert_eq!(gone(&items), [0; 0], "all of them have room at 16 texels");
        for _ in 0..20 {
            look(&mut items, 12);
        }
        assert!((0..12).all(|n| items.has(&format!("state:{n}"))));
        let first = gone(&items);
        assert!(
            !first.is_empty() && first.iter().all(|n| *n > 300),
            "{first:?}"
        );
        for _ in 0..2 * SEARCH {
            assert_eq!(look(&mut items, 12), 0, "nothing moves any more");
        }
        assert_eq!(gone(&items), first);
    }

    #[test]
    fn a_change_of_packs_forgets_every_model() {
        let mut items = DroppedItems {
            frame: 1,
            ..Default::default()
        };
        items.ensure("minecraft:apple", &mut |_| Bake::done(Some(fine(32))));
        items.ensure("minecraft:bread", &mut |_| Bake::Ordered);
        items.forget();
        assert_eq!(items.icon_origin("minecraft:apple"), None);
        assert_eq!(items.drain_uploads().count(), 0);
        // Both are asked for again, and the whole sheet is free.
        let mut asked = 0;
        for name in ["minecraft:apple", "minecraft:bread"] {
            items.ensure(name, &mut |_| {
                asked += 1;
                Bake::done(Some(fine(16)))
            });
        }
        assert_eq!(asked, 2);
        assert_eq!(items.icon_span("minecraft:apple"), Some(16.0));
    }

    /// What found no room is forgotten with the models: its number means another one now, or none.
    #[test]
    fn a_change_of_packs_on_a_full_sheet_forgets_what_found_no_room() {
        let mut items = DroppedItems {
            frame: 1,
            ..Default::default()
        };
        let small = &mut |_: &str| Bake::done(Some(sprite(false)));
        for n in 0..686 {
            items.ensure(&format!("minecraft:item_{n}"), small);
        }
        items.asking = 9.0;
        items.ensure("minecraft:apple", small);
        assert!(!items.has("minecraft:apple") && !items.failed.is_empty());
        items.forget();
        for name in ["minecraft:bread", "minecraft:apple"] {
            items.ensure(name, small);
            assert!(items.has(name), "{name}");
        }
    }

    /// A server that shows ever new things neither fills the memory nor makes anything flicker,
    /// also when they come before what was there.
    #[test]
    fn what_is_in_view_stays_and_the_longest_unused_makes_room() {
        let mut items = DroppedItems::default();
        let mut bake = |_: &str| Bake::done(Some(sprite(false)));
        items.frame = 1;
        let kept: Vec<_> = (0..600).map(|n| format!("minecraft:kept_{n}")).collect();
        for name in &kept {
            items.ensure(name, &mut bake);
        }
        let place = |items: &DroppedItems, name: &String| items.icon_origin(name);
        let places: Vec<_> = kept.iter().map(|name| place(&items, name)).collect();
        assert!(places.iter().all(Option::is_some));
        for frame in 2..60 {
            items.frame = frame;
            for n in 0..200 {
                items.ensure(&format!("minecraft:new_{}_{n}", frame.min(57)), &mut bake);
            }
            for name in &kept {
                items.ensure(name, &mut bake);
            }
            let now: Vec<_> = kept.iter().map(|name| place(&items, name)).collect();
            assert!(now == places, "frame {frame}");
            assert!(items.models.baked.len() <= MAX_BAKED);
        }
        let new = (0..200).filter(|n| place(&items, &format!("minecraft:new_57_{n}")).is_some());
        assert_eq!(
            new.count(),
            686 - 600,
            "the rest of the room goes to the new ones"
        );
    }

    /// A wall of more kinds than the sheet has room for: the nearest are there, also after a step.
    #[test]
    fn the_nearest_kinds_win_when_the_sheet_is_full() {
        let mut items = DroppedItems::default();
        let mut bake = |_: &str| Bake::done(Some(sprite(false)));
        let names: Vec<_> = (0..900).map(|n| format!("minecraft:item_{n}")).collect();
        let mut look = |items: &mut DroppedItems, frame, at: f32| {
            items.frame = frame;
            for (n, name) in names.iter().enumerate() {
                items.asking = (n as f32 + 1.0 - at).powi(2);
                items.ensure(name, &mut bake);
            }
            items.drain_uploads().count()
        };
        look(&mut items, 1, 900.0);
        look(&mut items, 2, 900.0);
        let shown = |items: &DroppedItems, n: usize| items.has(&names[n]);
        assert!((300..900).all(|n| shown(&items, n)));
        assert_eq!(
            look(&mut items, 3, 900.0),
            0,
            "nothing moves without a step"
        );
        assert_eq!(look(&mut items, 4, 899.5), 0, "nor with a small one");
        look(&mut items, 5, 0.0);
        look(&mut items, 6, 0.0);
        assert!((0..500).all(|n| shown(&items, n)));
    }

    /// Chests on block displays fill the sheet: there is still room for an apple between them.
    #[test]
    fn a_large_kind_without_room_does_not_keep_small_ones_out() {
        let mut items = DroppedItems::default();
        let mut large = sprite(true);
        for quad in &mut large.model.quads {
            quad.uv = [[0.0, 0.0], [64.0, 0.0], [64.0, 64.0], [0.0, 64.0]];
        }
        items.frame = 1;
        for n in 0..60 {
            let bake = &mut |_: &str| Bake::done(Some(large.clone()));
            items.ensure(&format!("state:{n}"), bake);
        }
        assert_eq!(items.icon_origin("state:59"), None);
        items.ensure("minecraft:apple", &mut |_| Bake::done(Some(sprite(false))));
        assert!(items.icon_origin("minecraft:apple").is_some());
    }

    /// A shop wall of shulker boxes, chests and beds near the camera, and behind it a player with a
    /// sword. The nearest boxes fill the sheet; one more finds no room, whatever goes.
    #[test]
    fn a_large_kind_without_room_takes_nothing_away() {
        let mut large = sprite(true);
        for quad in &mut large.model.quads {
            quad.uv = [[0.0, 0.0], [71.0, 0.0], [71.0, 53.0], [0.0, 53.0]];
        }
        let boxes: Vec<_> = (0..40).map(|n| format!("state:{n}")).collect();
        for sword_first in [true, false] {
            let mut items = DroppedItems::default();
            let look = |items: &mut DroppedItems, frame| {
                items.frame = frame;
                let sword = |items: &mut DroppedItems| {
                    items.asking = 12.0f32.powi(2);
                    let bake = &mut |_: &str| Bake::done(Some(sprite(false)));
                    items.ensure("minecraft:diamond_sword", bake);
                };
                if sword_first {
                    sword(items);
                }
                for (n, name) in boxes.iter().enumerate() {
                    // All within the same few blocks, so none of them gives way for another.
                    items.asking = (3.0 + n as f32 * 0.01).powi(2);
                    items.ensure(name, &mut |_| Bake::done(Some(large.clone())));
                }
                if !sword_first {
                    sword(items);
                }
                items.drain_uploads().count()
            };
            look(&mut items, 1);
            let shown = |items: &DroppedItems| boxes.iter().filter(|name| items.has(name)).count();
            assert_eq!(shown(&items), 28, "more boxes than there is room for");
            for frame in 2..10 {
                assert_eq!(look(&mut items, frame), 0, "{sword_first} {frame}");
                assert!(items.has("minecraft:diamond_sword"), "{sword_first}");
                assert_eq!(shown(&items), 28);
            }
        }
    }

    /// A farther small item still gets the place of one that is even farther, though a large one
    /// before it found none.
    #[test]
    fn what_found_no_room_does_not_stop_smaller_ones() {
        let mut items = DroppedItems::default();
        let small = &mut |_: &str| Bake::done(Some(sprite(false)));
        items.frame = 1;
        for n in 0..686 {
            items.asking = if n % 2 == 0 { 1.0 } else { 900.0 };
            items.ensure(&format!("minecraft:item_{n}"), small);
        }
        let mut large = sprite(true);
        for quad in &mut large.model.quads {
            quad.uv = [[0.0, 0.0], [71.0, 0.0], [71.0, 53.0], [0.0, 53.0]];
        }
        items.asking = 9.0;
        items.ensure("state:1", &mut |_| Bake::done(Some(large.clone())));
        assert!(!items.has("state:1"));
        let there = |items: &DroppedItems| {
            let names = (0..686).map(|n| format!("minecraft:item_{n}"));
            names.filter(|name| items.has(name)).count()
        };
        assert_eq!(there(&items), 686, "nothing went for it");
        items.asking = 144.0;
        items.ensure("minecraft:diamond_sword", small);
        assert!(items.has("minecraft:diamond_sword"));
        assert_eq!(there(&items), 685, "one went");
    }

    /// Food on a campfire and items on a shelf count with their distance, not as the player's own.
    #[test]
    fn what_lies_in_a_block_takes_nothing_from_what_is_nearer() {
        let mut items = DroppedItems::default();
        let small = &mut |_: &str| Bake::done(Some(sprite(false)));
        items.frame = 1;
        for n in 0..686 {
            items.asking = 100.0;
            items.ensure(&format!("minecraft:item_{n}"), small);
        }
        let there = |items: &DroppedItems| {
            let names = (0..686).map(|n| format!("minecraft:item_{n}"));
            names.filter(|name| items.has(name)).count()
        };
        items.ensure_from("minecraft:apple", 144.0, small);
        assert_eq!((items.has("minecraft:apple"), there(&items)), (false, 686));
        items.ensure_from("minecraft:apple", 9.0, small);
        assert_eq!((items.has("minecraft:apple"), there(&items)), (true, 685));
        assert_eq!(items.asking, 0.0, "the player's own come next");
    }

    /// Only what lies where the large one goes gives way, the farthest first.
    #[test]
    fn as_few_as_possible_make_room() {
        let mut items = DroppedItems::default();
        let small = &mut |_: &str| Bake::done(Some(sprite(false)));
        items.frame = 1;
        for n in 0..686 {
            items.asking = 100.0 + n as f32;
            items.ensure(&format!("minecraft:item_{n}"), small);
        }
        let mut large = sprite(true);
        for quad in &mut large.model.quads {
            quad.uv = [[0.0, 0.0], [71.0, 0.0], [71.0, 53.0], [0.0, 53.0]];
        }
        items.asking = 9.0;
        items.ensure("state:1", &mut |_| Bake::done(Some(large.clone())));
        assert!(items.has("state:1"));
        let gone = |n: &usize| !items.has(&format!("minecraft:item_{n}"));
        let gone: Vec<_> = (0..686).filter(gone).collect();
        assert_eq!(gone.len(), 12, "4 by 3 tiles");
        assert!(gone.iter().all(|n| *n >= 686 - 49), "{gone:?}");
    }

    #[test]
    fn more_kinds_in_view_than_are_kept_are_not_baked_again_and_again() {
        let mut items = DroppedItems::default();
        let mut baked = 0;
        for frame in 1..20 {
            items.frame = frame;
            for n in 0..3000 {
                items.ensure(&format!("minecraft:item_{n}"), &mut |_| {
                    baked += 1;
                    Bake::done(Some(sprite(false)))
                });
            }
        }
        assert_eq!(baked, MAX_BAKED);
        assert_eq!(items.models.baked.len(), MAX_BAKED);
    }

    #[test]
    fn an_ordered_model_is_asked_for_once_and_shown_when_it_comes() {
        let mut items = DroppedItems::default();
        let mut orders = 0;
        for _ in 0..3 {
            items.ensure("minecraft:apple", &mut |_| {
                orders += 1;
                Bake::Ordered
            });
        }
        assert_eq!(orders, 1);
        assert_eq!(items.icon_origin("minecraft:apple"), None);
        items.arrived("minecraft:apple", Some(sprite(false)));
        assert!(items.icon_origin("minecraft:apple").is_some());
        items.arrived("minecraft:nothing", None);
        items.ensure("minecraft:nothing", &mut |_| panic!("it has no model"));
    }

    #[test]
    fn drawing_needs_a_resident_item_and_repeats_the_model_per_copy() {
        let mut items = DroppedItems::default();
        let mut mesh = EntityMeshV774::default();
        let at = Vec3::new(0.0, 0.0, 5.0);
        let look = |count| ItemLook {
            count,
            item_id: 1,
            uuid: 1,
            position: at,
            age: 0.0,
            brightness: 1.0,
        };
        items.draw("minecraft:stone", &look(1), &mut mesh);
        assert!(mesh.is_empty(), "not baked yet");
        items.frame = 1;
        items.ensure("minecraft:stone", &mut |_| Bake::done(Some(sprite(true))));
        items.draw("minecraft:stone", &look(1), &mut mesh);
        assert_eq!(mesh.quad_count(), 1);
        items.draw("minecraft:stone", &look(40), &mut mesh);
        assert_eq!(mesh.quad_count(), 1 + 4);
    }

    #[test]
    fn the_glint_is_not_drawn_over_an_earlier_item_when_nothing_was_drawn() {
        let mut items = DroppedItems::default();
        let mut mesh = EntityMeshV774::default();
        items.frame = 1;
        items.ensure("minecraft:stone", &mut |_| Bake::done(Some(sprite(true))));
        items.draw_display_item("minecraft:stone", 7, Mat4::IDENTITY, 1.0, &mut mesh);
        items.draw_display_item("minecraft:apple", 7, Mat4::IDENTITY, 1.0, &mut mesh);
        let before = mesh.quad_count();
        items.draw_glint(&mut mesh);
        assert_eq!(mesh.quad_count(), before);
    }

    #[test]
    fn a_full_store_keeps_the_models_that_are_shown() {
        let mut items = DroppedItems::default();
        let mut bakes = 0;
        let mut large = sprite(true);
        for quad in &mut large.model.quads {
            quad.uv = [[0.0, 0.0], [64.0, 0.0], [64.0, 64.0], [0.0, 64.0]];
        }
        let mut bake = |name: &str| {
            bakes += 1;
            let small = name == "state:7" || name == "minecraft:apple";
            Bake::done(Some(if small { sprite(false) } else { large.clone() }))
        };
        items.frame = 1;
        items.ensure_state(7, 0, &mut bake);
        items.ensure("minecraft:apple", &mut bake);
        let place = items.icon_origin("minecraft:apple");
        assert!(place.is_some());
        for n in 0..MAX_BAKED - 2 {
            items.ensure(&format!("minecraft:item_{n}"), &mut bake);
        }
        assert_eq!(items.models.baked.len(), MAX_BAKED);
        items.frame = 3;
        items.ensure("minecraft:apple", &mut bake);
        items.ensure_state(7, 0, &mut bake);
        items.ensure("minecraft:more", &mut bake);
        assert!(items.models.baked.len() < MAX_BAKED);
        assert_eq!(items.icon_origin("minecraft:apple"), place);
        let last = format!("minecraft:item_{}", MAX_BAKED - 3);
        assert!(items.models.named(&last).is_none());
        // The block state is drawn in this very frame.
        assert!(items.models.of_state(7, 0).unwrap().drawable().is_some());
        assert_eq!(bakes, MAX_BAKED + 1);
    }

    /// A box with all its sides, `texel` all over its texture.
    fn boxed(high: [f32; 3], texel: u8) -> HeldSprite {
        let mut out = sprite(true);
        out.atlas.rgba.fill(texel);
        out.model.quads.clear();
        for axis in 0..3 {
            for side in [0.0, 1.0] {
                let mut normal = [0.0; 3];
                normal[axis] = side * 2.0 - 1.0;
                // Clockwise from outside, as models are read.
                let mut round = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
                if side == 1.0 {
                    round.reverse();
                }
                let corners = round.map(|[s, t]| {
                    let mut corner = [0.0; 3];
                    corner[axis] = side;
                    corner[(axis + 1) % 3] = s;
                    corner[(axis + 2) % 3] = t;
                    std::array::from_fn(|i| corner[i] * high[i])
                });
                out.model.quads.push(HeldQuad {
                    corners,
                    uv: [[1.0, 1.0], [17.0, 1.0], [17.0, 17.0], [1.0, 17.0]],
                    normal,
                    tint: 255,
                });
            }
        }
        out
    }

    #[test]
    fn only_solid_boxes_and_cut_out_icons_are_closed() {
        assert!(closed(&boxed([1.0; 3], 255)));
        assert!(closed(&boxed([1.0, 0.5, 1.0], 255)), "a slab");
        assert!(!closed(&boxed([1.0; 3], 200)), "stained glass");
        assert!(!closed(&boxed([1.0; 3], 0)), "a hole");
        assert!(!closed(&boxed([1.0, 0.0, 1.0], 255)), "flat");
        let mut open = boxed([1.0; 3], 255);
        open.model.quads.pop();
        assert!(!closed(&open));
        let mut narrow = boxed([1.0; 3], 255);
        narrow.model.quads[0].corners[2][1] = 0.5;
        assert!(!closed(&narrow));
        assert!(!closed(&sprite(false)), "an icon without its edges");
        let mut icon = boxed([1.0; 3], 0);
        icon.model.block = false;
        assert!(closed(&icon), "clear texels are cut out");
        icon.atlas.rgba[(HELD_ATLAS as usize + 1) * 4 + 3] = 90;
        assert!(!closed(&icon));
    }

    #[test]
    fn the_sides_turned_away_from_the_eye_are_left_out() {
        let baked = Baked::new("minecraft:stone", Some(boxed([1.0; 3], 255)));
        let item = baked.item.as_ref().unwrap();
        let camera = mako_render::Camera::new(glam::Vec3::ZERO, 0.0, 0.0);
        let view = crate::v774_displays::wide_view(&camera, 1.0);
        let normals = |matrix: Mat4, viewer: Option<Onlooker>| {
            let mut quads = Vec::new();
            let placed = (matrix, By::Itself);
            push_quads(&baked, item, placed, Sides::Both, viewer, &mut quads);
            quads.iter().map(|quad| quad.normal).collect::<Vec<_>>()
        };
        let at = |x: f32| Mat4::from_translation(Vec3::new(x, 0.0, 0.0));
        assert_eq!(normals(at(0.0), None).len(), 6);
        let Some(view) = view else {
            return;
        };
        let viewer = |eye: Vec3| Some(Onlooker { eye, view });
        let seen = normals(at(0.0), viewer(Vec3::new(5.0, 5.0, 5.0)));
        assert_eq!(seen, [Vec3::X, Vec3::Y, Vec3::Z]);
        // Mirrored, the inside of the far sides shows (`mirror_stand`, run 52354411626).
        let mirrored = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let seen = normals(mirrored, viewer(Vec3::new(5.0, 5.0, 5.0)));
        assert_eq!(seen, [Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z]);
        // The shader draws only quads whose corners go round clockwise as the eye sees them.
        for matrix in [Mat4::IDENTITY, mirrored] {
            let eye = Vec3::splat(5.0);
            let mut quads = Vec::new();
            let placed = (matrix, By::Itself);
            push_quads(&baked, item, placed, Sides::Both, viewer(eye), &mut quads);
            let drawn = quads.iter().filter(|quad| {
                let [corner, right, _, down] = quad.corners;
                (right - corner).cross(down - corner).dot(corner - eye) > 0.0
            });
            assert_eq!(drawn.count(), 3);
        }
        // Level with the block, a little above its top: the bobbing view may see the top.
        let seen = normals(at(0.0), viewer(Vec3::new(5.0, 0.9, 0.5)));
        assert_eq!(seen, [Vec3::X, Vec3::Y]);
        let inside = normals(at(0.0), viewer(Vec3::new(0.5, 0.5, 1.1)));
        assert_eq!(inside.len(), 6, "the inside of a block around the eye");
    }

    /// `do-item_spawner`, run 52206662997: the far sides of the cage show through the near ones.
    #[test]
    fn the_inside_of_a_cage_shows() {
        let side = |z: f32, corners: [[f32; 2]; 4]| HeldQuad {
            corners: corners.map(|[x, y]| [x, y, z]),
            uv: [[1.0, 1.0], [17.0, 1.0], [17.0, 17.0], [1.0, 17.0]],
            normal: [0.0, 0.0, 1.0],
            tint: 255,
        };
        // Clockwise from outside, as models are read, and the same side turned over.
        let round = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let mut back = round;
        back.reverse();
        let mut cage = sprite(true);
        cage.model.quads = vec![side(1.0, round), side(0.0, back)];
        turn_inner_sides(&mut cage);
        let normals = |cage: &HeldSprite| {
            cage.model
                .quads
                .iter()
                .map(|q| q.normal[2])
                .collect::<Vec<_>>()
        };
        assert_eq!(normals(&cage), [1.0, -1.0]);
        turn_inner_sides(&mut cage);
        assert_eq!(normals(&cage), [1.0, -1.0]);
    }

    #[test]
    fn a_display_shows_only_the_front_of_its_sides() {
        let camera = mako_render::Camera::new(glam::Vec3::ZERO, 0.0, 0.0);
        let Some(view) = crate::v774_displays::wide_view(&camera, 1.0) else {
            return;
        };
        for texel in [255, 0] {
            let baked = Baked::new("minecraft:stone", Some(boxed([1.0; 3], texel)));
            let normals = |matrix: Mat4, eye: Vec3| {
                let mut quads = Vec::new();
                let viewer = Some(Onlooker { eye, view });
                let item = baked.item.as_ref().unwrap();
                let placed = (matrix, By::Itself);
                push_quads(&baked, item, placed, Sides::Front, viewer, &mut quads);
                quads.iter().map(|quad| quad.normal).collect::<Vec<_>>()
            };
            let outside = Vec3::splat(5.0);
            let plain = Mat4::IDENTITY;
            assert_eq!(normals(plain, outside), [Vec3::X, Vec3::Y, Vec3::Z]);
            for eye in [Vec3::splat(0.5), Vec3::new(0.5, 0.5, 0.95)] {
                assert!(normals(plain, eye).is_empty(), "from inside");
            }
            assert!(normals(Mat4::from_scale(Vec3::splat(4.0)), Vec3::splat(2.0)).is_empty());
            // Mirrored, the inside of the far sides shows (`do-block_stone_flip`).
            let mirrored = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
            let seen = normals(mirrored, outside);
            assert_eq!(seen, [Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z]);
        }
    }

    /// A plane of a poppy looks between two sides of the block, but is lit from one along z.
    #[test]
    fn a_crossed_plane_shows_the_side_the_camera_is_on() {
        let camera = mako_render::Camera::new(glam::Vec3::ZERO, 0.0, 0.0);
        let view = crate::v774_displays::wide_view(&camera, 1.0).unwrap();
        let mut plant = boxed([1.0; 3], 0);
        let mut side = plant.model.quads[0];
        side.corners = [[0.0, 1.0, 0.0], [1.0, 1.0, 1.0], [1.0, 0.0, 1.0], [0.0; 3]];
        side.normal = [0.0, 0.0, -1.0];
        let mut back = side;
        back.corners.reverse();
        back.normal = [0.0, 0.0, 1.0];
        plant.model.quads = vec![side, back];
        let baked = Baked::new("minecraft:poppy", Some(plant));
        for (eye, lit) in [
            (Vec3::new(5.0, 0.5, 1.0), Vec3::NEG_Z),
            (Vec3::new(1.0, 0.5, 5.0), Vec3::Z),
            (Vec3::new(-1.0, 0.5, -5.0), Vec3::NEG_Z),
            (Vec3::new(-5.0, 0.5, -1.0), Vec3::Z),
        ] {
            let mut quads = Vec::new();
            let viewer = Some(Onlooker { eye, view });
            let item = baked.item.as_ref().unwrap();
            let sides = Sides::Front;
            let placed = (Mat4::IDENTITY, By::Itself);
            push_quads(&baked, item, placed, sides, viewer, &mut quads);
            let seen: Vec<_> = quads.iter().map(|quad| quad.normal).collect();
            assert_eq!(seen, [lit], "{eye}");
        }
    }

    #[test]
    fn the_seen_sides_keep_the_colour_of_their_stack() {
        let mut potion = boxed([1.0; 3], 255);
        for quad in &mut potion.model.quads[..4] {
            quad.tint = TINT_STACK;
        }
        let eye = Vec3::splat(5.0);
        let (mut all, mut seen) = (Vec::new(), Vec::new());
        let size = HELD_ATLAS as f32;
        held_quads(
            Mat4::IDENTITY,
            &potion.model.quads,
            size,
            Mat3::IDENTITY,
            &mut all,
        );
        let viewer = (eye, SIDE_SWAY, 1.0);
        push_seen_quads(&potion.model.quads, Mat4::IDENTITY, size, viewer, &mut seen);
        let parts = |quads: &[MobQuad]| quads.iter().map(|quad| quad.part).collect::<Vec<_>>();
        all.retain(|quad| quad.normal.min_element() >= 0.0);
        assert_eq!(parts(&seen), parts(&all));
        assert!(parts(&seen).contains(&COLOURED_PART));
        assert!(parts(&seen).contains(&"held_item"));
    }
}
