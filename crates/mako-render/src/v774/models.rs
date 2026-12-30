use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;
use std::sync::atomic::{AtomicI32, Ordering};

use glam::Vec3;
use mako_assets::{
    BakedModel, BlockAtlas, Blockstate, Dir, ModelJsonCache, Variant, bake_variants_cached,
    blockstate_path,
};
use mako_physics_v774::classify_block;
use mako_world_v774::position::{JavaRandom, block_offset, position_seed};
use mako_world_v774::{AIR, BlockRegistry, BlockRenderClass, BlockState, BlockStateInfo, registry};
use rustc_hash::FxHashMap;

use super::block_entities;
use super::hidden_sides::Sides;
use super::mesher::{on_cell_side, side_position};
use super::prebake::{Pick, Prebaked, prebake};
use crate::mesher::{PASS_CUTOUT, PASS_OPAQUE, PASS_TRANSLUCENT};
use crate::player_model::entity_shade;
use crate::vertex::{
    ENTITY_SHADE_STEPS, FACE_CROSS, MODEL_BIAS, MODEL_ENTITY_SHADE, MODEL_FRACTION_BITS,
    MODEL_NO_SHADE, ModelVertexFields, POS_MASK, POS_SCALE, PackedVertex, TILE_BITS, TILE_MASK,
};

/// The last entry of the renderer's table is not a tile (see `terrain.wgsl`).
pub const MAX_V774_TILES: usize = 4095;
pub const NO_CULL: u8 = 6;
const NO_MODEL: u32 = u32::MAX;
const UNITS_PER_STEP: f32 = 8.0;
const UV_STEPS: f32 = 4.0;
const MAX_UV: f32 = 16.0;
const BLOCK_UNITS: f32 = 16.0;
/// The side of a block in the units of a model vertex.
const BLOCK_SIDE: u32 = POS_SCALE << MODEL_FRACTION_BITS;
const BLOCK_MODEL_UNITS: f32 = BLOCK_SIDE as f32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TintKind {
    None,
    Grass,
    Foliage,
    /// The dry foliage map (leaf litter).
    DryFoliage,
    Water,
    /// Fixed colours: birch and spruce leaves and the lily pad.
    Birch,
    Spruce,
    LilyPad,
    /// The colour of the block's state (`mako_assets::state_tint`): stems and redstone wire.
    State(u32),
}

/// Which sides of a see-through block are not drawn against a block of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joined {
    None,
    /// The top and the bottom.
    Stacked,
    All,
}

/// One face of a model. The set keeps it as a [`QuadRef`] and a [`QuadShape`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct V774Quad {
    pub corners: [[u16; 3]; 4],
    pub uvs: [[u8; 2]; 4],
    pub tile: u16,
    /// Whether the block's tint colours it.
    pub tinted: bool,
    pub cull: u8,
    pub shade: u8,
    pub normal: u8,
    /// The light on a block entity's quad (`MODEL_ENTITY_SHADE`), 0 on any other.
    pub entity_shade: u8,
}

/// A face without its texture. Every full block has the same six and every kind of stairs the
/// same few hundred, so the set keeps each once, with its vertex words ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct QuadShape {
    /// The words of the four vertices for a block in the first cell of a section, without
    /// texture, tint and light. A block entity's face has its own shade in place of the tint.
    pub words: [[u32; 3]; 4],
    /// Where each vertex takes its light from the side of the cell, in model units.
    pub at: [[u8; 2]; 4],
    /// Whether every vertex is on a corner of that side.
    pub whole: bool,
    /// The side the neighbour hides the face from, or `NO_CULL`.
    pub cull: u8,
    /// The side it is lit from: twice the direction, plus one when the face lies on the side of
    /// its cell and takes the light of the cell in front.
    pub side: u8,
    normal: u8,
}

impl QuadShape {
    fn of(quad: &V774Quad) -> Self {
        let culled = quad.cull < NO_CULL;
        let face = usize::from(if culled { quad.cull } else { quad.normal }).min(5);
        // A block entity takes the light of its own cell everywhere.
        let flush = quad.entity_shade == 0 && (culled || on_cell_side(&quad.corners, face));
        let at = quad.corners.map(|corner| side_position(face, corner));
        Self {
            words: std::array::from_fn(|i| {
                let [x, y, z] = quad.corners[i].map(u32::from);
                let [u, v] = quad.uvs[i].map(u32::from);
                let vertex = PackedVertex::pack_model(ModelVertexFields {
                    x,
                    y,
                    z,
                    u,
                    v,
                    tile: 0,
                    tint: u32::from(quad.entity_shade),
                    shade: u32::from(quad.shade),
                    sky: 0,
                    block: 0,
                    ao: 0,
                });
                [vertex.w0, vertex.w1, vertex.w2]
            }),
            whole: at
                .iter()
                .flatten()
                .all(|&v| v == 0 || u32::from(v) == BLOCK_SIDE),
            at,
            cull: quad.cull,
            side: (face * 2) as u8 + u8::from(flush),
            normal: quad.normal,
        }
    }

    /// The vertex list the face goes to: the one of its direction, or the one for faces that are
    /// seen from anywhere.
    pub fn list(&self) -> usize {
        if self.cull < NO_CULL && self.normal == self.cull {
            usize::from(self.cull)
        } else {
            FACE_CROSS as usize
        }
    }
}

/// A face of a model: its texture (the low bits, as in a vertex), whether it is tinted, and which
/// shape it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct QuadRef(u32);

const _: () = assert!(MAX_V774_TILES <= 1 << TILE_BITS);

impl QuadRef {
    const TINTED: u32 = 1 << TILE_BITS;
    const SHAPE_SHIFT: u32 = TILE_BITS + 1;
    const MAX_SHAPES: usize = 1 << (u32::BITS - Self::SHAPE_SHIFT);

    fn new(shape: u32, quad: &V774Quad) -> Self {
        let tinted = if quad.tinted { Self::TINTED } else { 0 };
        Self((u32::from(quad.tile) & TILE_MASK) | tinted | (shape << Self::SHAPE_SHIFT))
    }

    pub fn tile(self) -> u32 {
        self.0 & TILE_MASK
    }

    pub fn tinted(self) -> bool {
        self.0 & Self::TINTED != 0
    }

    fn shape(self) -> usize {
        (self.0 >> Self::SHAPE_SHIFT) as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct V774Model {
    start: u32,
    len: u32,
    box_start: u32,
    box_len: u32,
    pub ambient_occlusion: bool,
    pub pass: u8,
    pub occludes: bool,
    /// Every face of the model is hidden when all six neighbours occlude.
    pub enclosed: bool,
    /// The sides (one bit each, in face order) that solid faces cover completely.
    pub covered: u8,
    pub is_leaves: bool,
    /// Whether a cell of this block darkens the corners next to it.
    pub shades: bool,
    pub is_liquid: bool,
    pub is_translucent: bool,
    pub joined: Joined,
    /// Which of the set's [`Sides`] the block has.
    sides: u16,
    pub tint_kind: TintKind,
    /// Which of the set's position shifts the block takes, or `NO_SHIFT`.
    shift: u8,
    pub particle: u16,
}

impl V774Model {
    /// Whether nothing of the block is drawn (air, a barrier).
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether the faces are drawn after everything solid and blend with what is behind them.
    pub fn is_blended(&self) -> bool {
        usize::from(self.pass) == PASS_TRANSLUCENT
    }

    /// The bits of [`cell`] a state with this model has.
    fn cell_bits(&self) -> u8 {
        [
            (self.occludes, cell::OCCLUDES),
            (self.is_leaves, cell::LEAVES),
            (self.shades, cell::SHADES),
            (self.enclosed || self.is_liquid, cell::ENCLOSED),
        ]
        .into_iter()
        .filter(|(set, _)| *set)
        .fold(cell::DRAWN, |bits, (_, bit)| bits | bit)
    }
}

/// The fluid in a cell: its kind and its amount (1 to 8, a source and falling fluid are 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fluid {
    pub lava: bool,
    pub amount: u8,
}

impl Fluid {
    const FULL: u8 = 8;

    fn amount_of_level(level: u8) -> u8 {
        if level == 0 || level >= Self::FULL {
            Self::FULL
        } else {
            Self::FULL - level
        }
    }

    /// The fluid's own surface height in blocks, without the fluid above it.
    pub fn own_height(self) -> f32 {
        f32::from(self.amount) / 9.0
    }
}

/// What a block state is to the cells around it, in one byte: the mesher keeps it for every cell
/// of a section. Zero is air.
pub(super) mod cell {
    /// Hides the faces of the blocks next to it.
    pub const OCCLUDES: u8 = 1;
    pub const LEAVES: u8 = 1 << 1;
    /// Darkens the corners next to it.
    pub const SHADES: u8 = 1 << 2;
    /// Has a model, or water to draw.
    pub const DRAWN: u8 = 1 << 3;
    /// Draws nothing once its neighbours hide all six sides (cubes, leaves and plain fluids).
    pub const ENCLOSED: u8 = 1 << 4;
    /// Holds water: water itself, waterlogged blocks and water plants.
    pub const WATER: u8 = 1 << 5;
    pub const LAVA: u8 = 1 << 6;
    pub const NOT_AIR: u8 = 1 << 7;
}

/// Gives off light.
pub(super) const EMITS: u8 = 1;
/// Is drawn at full brightness.
pub(super) const EMISSIVE: u8 = 1 << 1;
/// Water is drawn in the cell as well as the block.
const WATERLOGGED: u8 = 1 << 2;
const HOLDS_FLUID_UP: u8 = 1 << 6;
const STILLS_WATER: u8 = 1 << 7;
/// The fluid's amount less one.
const AMOUNT_SHIFT: u32 = 3;
const AMOUNT_MASK: u8 = 7;

/// Everything the renderer asks about a block state, in eight bytes: a section has a few dozen
/// states, and their entries stay in the first cache level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StateLook {
    /// Index of the state's model, or `NO_MODEL`.
    model: u32,
    /// Index of the models its position picks between, or `NOT_PLACED`.
    placed: u16,
    /// The bits of [`cell`].
    pub cell: u8,
    /// `EMITS`, `EMISSIVE`, `WATERLOGGED`, `HOLDS_FLUID_UP`, `STILLS_WATER` and the amount of its
    /// fluid.
    pub more: u8,
}

impl StateLook {
    const AIR: Self = Self {
        model: NO_MODEL,
        placed: NOT_PLACED,
        cell: 0,
        more: 0,
    };
    /// A state the block report does not have.
    const UNKNOWN: Self = Self {
        cell: cell::NOT_AIR,
        ..Self::AIR
    };

    pub fn fluid(self) -> Option<Fluid> {
        (self.cell & (cell::WATER | cell::LAVA) != 0).then_some(Fluid {
            lava: self.cell & cell::LAVA != 0,
            amount: (self.more >> AMOUNT_SHIFT & AMOUNT_MASK) + 1,
        })
    }

    fn set_fluid(&mut self, lava: bool, amount: u8) {
        self.cell |= if lava { cell::LAVA } else { cell::WATER };
        self.more |= ((amount - 1) & AMOUNT_MASK) << AMOUNT_SHIFT;
    }
}

const NO_SHIFT: u8 = u8::MAX;

/// How far a kind of plant strays from the middle of its cell, in model units. The position
/// decides through three four-bit numbers of its hash, one per axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shift {
    x: [i16; 16],
    y: [i16; 16],
    z: [i16; 16],
}

impl Shift {
    /// Where the four bits of each axis are in the hash.
    const BITS: [u32; 3] = [0, 4, 8];
    /// Positions along one row of blocks give every number of every axis within the first 59.
    const PROBES: i32 = 256;

    /// `None` for a block that stays in the middle.
    fn of(short_name: &str) -> Option<Self> {
        if block_offset(short_name, 0, 0) == [0.0; 3] {
            return None;
        }
        let mut shift = Self {
            x: [0; 16],
            y: [0; 16],
            z: [0; 16],
        };
        for x in 0..Self::PROBES {
            let [ix, iy, iz] = Self::numbers(x, 0);
            let [dx, dy, dz] = block_offset(short_name, x, 0)
                .map(|blocks| (blocks as f32 * BLOCK_MODEL_UNITS).round() as i16);
            shift.x[ix] = dx;
            shift.y[iy] = dy;
            shift.z[iz] = dz;
        }
        Some(shift)
    }

    fn numbers(x: i32, z: i32) -> [usize; 3] {
        let seed = position_seed(x, 0, z);
        Self::BITS.map(|bits| (seed >> bits & 15) as usize)
    }

    fn at(&self, x: i32, z: i32) -> [i32; 3] {
        let [ix, iy, iz] = Self::numbers(x, z);
        [self.x[ix], self.y[iy], self.z[iz]].map(i32::from)
    }
}

/// One part of a model that differs with the block's position: the models it picks between,
/// each with the sum of the weights up to it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Choice {
    upto: Box<[(i32, u32)]>,
}

/// A state whose blocks don't all look alike.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Placed {
    /// Multipart states seed every part with one number drawn from the position's.
    reseed: bool,
    parts: Box<[Choice]>,
}

/// Added to a block's height before its model is picked. Zero in play; the screenshot harness
/// builds its world lower than the real client's and sets the difference.
pub static PICK_Y_OFFSET: AtomicI32 = AtomicI32::new(0);

const NOT_PLACED: u16 = u16::MAX;

#[derive(Debug)]
pub struct ModelSetV774 {
    states: Vec<StateLook>,
    placed: Vec<Placed>,
    shifts: Vec<Shift>,
    shapes: Vec<QuadShape>,
    quads: Vec<QuadRef>,
    boxes: Vec<[[f32; 3]; 2]>,
    models: Vec<V774Model>,
    /// What the models cover of the six sides of their cell; the first covers nothing.
    sides: Vec<Sides>,
    /// The water model drawn in the cell of a waterlogged block or a water plant, or `NO_MODEL`.
    water: u32,
    /// A chest state's model without the lid, drawn while the lid swings as its own entity.
    lidless: HashMap<u32, u32>,
    textures: Vec<String>,
    /// Still and flowing tiles of water and lava.
    fluid_tiles: [[u16; 2]; 2],
    /// The tile of water's side behind glass and leaves.
    water_overlay: u16,
    /// The states of the piston's head, which lie together.
    piston_heads: Range<BlockState>,
}

impl Default for ModelSetV774 {
    fn default() -> Self {
        Self::empty()
    }
}

impl ModelSetV774 {
    pub fn empty() -> Self {
        Self {
            states: Vec::new(),
            placed: Vec::new(),
            shifts: Vec::new(),
            shapes: Vec::new(),
            quads: Vec::new(),
            boxes: Vec::new(),
            models: Vec::new(),
            sides: vec![Sides::NONE],
            water: NO_MODEL,
            lidless: Default::default(),
            textures: vec!["stone".to_string()],
            fluid_tiles: [[0; 2]; 2],
            water_overlay: 0,
            piston_heads: 0..0,
        }
    }

    pub fn build(registry: &BlockRegistry, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Self {
        Self::assemble(registry, read, Prebaked::default())
    }

    /// Like `build`, but on all cores. `reader` makes a reader of the game's files for each.
    pub fn build_parallel<R>(registry: &BlockRegistry, reader: impl Fn() -> R + Sync) -> Self
    where
        R: FnMut(&str) -> Option<Vec<u8>>,
    {
        let prebaked = prebake(registry, &reader);
        Self::assemble(registry, &mut reader(), prebaked)
    }

    fn assemble(
        registry: &BlockRegistry,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
        prebaked: Prebaked,
    ) -> Self {
        let mut set = Self {
            states: vec![StateLook::UNKNOWN; registry.state_count()],
            ..Self::empty()
        };
        let mut builder = Builder {
            picks: prebaked.picks,
            models: prebaked.models,
            tile_map: HashMap::from([("stone".to_string(), 0u16)]),
            clear_pixels: prebaked.clear_pixels,
            ..Builder::default()
        };

        for state_id in 0..registry.state_count() as u32 {
            if registry.is_air(state_id) {
                set.states[state_id as usize] = StateLook::AIR;
                continue;
            }
            let Some(info) = registry.state(state_id) else {
                continue;
            };
            let Some(entry) = registry.block(state_id) else {
                continue;
            };
            if entry.short_name == "piston_head" {
                if set.piston_heads.end == 0 {
                    set.piston_heads.start = state_id;
                }
                set.piston_heads.end = state_id + 1;
            }
            let mut look = StateLook {
                more: light_flags(&entry.short_name, &info.properties),
                ..StateLook::UNKNOWN
            };
            if holds_fluid_up(registry, state_id, &entry.short_name) {
                look.more |= HOLDS_FLUID_UP;
            }
            if stills_water(&entry.short_name) {
                look.more |= STILLS_WATER;
            }
            let mut placed = None;
            let tint = mako_assets::state_tint(&entry.short_name, |key| {
                let (_, value) = info.properties.iter().find(|(k, _)| k.as_ref() == key)?;
                Some(value)
            });
            let model_idx = if entry.render_class == BlockRenderClass::Liquid {
                let level = info
                    .properties
                    .iter()
                    .find(|(k, _)| k.as_ref() == "level")
                    .map_or("0", |(_, v)| v.as_ref());
                let lava = entry.short_name == "lava";
                look.set_fluid(lava, Fluid::amount_of_level(level.parse().unwrap_or(0)));
                builder.liquid(&mut set, &entry.short_name, level)
            } else if let Some(shape) =
                block_entities::shape_of(&entry.short_name, &info.properties)
            {
                let drawn =
                    builder.entity_model(&mut set, &entry.short_name, &info.properties, shape);
                // Its block model has no faces but names what the block breaks into: planks for a
                // chest.
                let named = builder
                    .pick(read, state_id, &entry.short_name, info)
                    .and_then(|pick| {
                        builder.bake(
                            &mut set,
                            read,
                            &entry.short_name,
                            entry.render_class,
                            pick.models,
                        )
                    });
                if let (Some(drawn), Some(named)) = (drawn, named) {
                    let particle = set.models[named as usize].particle;
                    if particle != 0 {
                        set.models[drawn as usize].particle = particle;
                    }
                }
                drawn
            } else if let Some(pick) = builder.pick(read, state_id, &entry.short_name, info) {
                if let Some(parts) = pick.parts {
                    placed = Some((pick.multipart, parts));
                }
                builder
                    .bake(
                        &mut set,
                        read,
                        &entry.short_name,
                        entry.render_class,
                        pick.models,
                    )
                    .map(|model| builder.recolour(&mut set, model, tint))
            } else {
                None
            };
            if let Some(idx) = model_idx {
                look.model = idx;
                look.cell |= set.models[idx as usize].cell_bits();
            }
            if let Some((reseed, parts)) = placed {
                let placed = Placed {
                    reseed,
                    parts: builder.choices(
                        &mut set,
                        read,
                        &entry.short_name,
                        entry.render_class,
                        tint,
                        parts,
                    ),
                };
                look.placed = builder.placed_index(&mut set, placed);
            }
            let holds_water = entry.render_class != BlockRenderClass::Liquid
                && registry::holds_water(&entry.short_name, &info.properties);
            if holds_water && let Some(water) = builder.liquid(&mut set, "water", "0") {
                set.water = water;
                look.set_fluid(false, Fluid::FULL);
                look.more |= WATERLOGGED;
                look.cell = (look.cell | cell::DRAWN) & !cell::ENCLOSED;
            }
            set.states[state_id as usize] = look;
            if let Some(shape) =
                block_entities::lidless_shape_of(&entry.short_name, &info.properties)
            {
                let name = format!("{}-lidless", entry.short_name);
                if let Some(idx) = builder.entity_model(&mut set, &name, &info.properties, shape) {
                    set.lidless.insert(state_id, idx);
                }
            }
        }
        for (slot, name) in ["water_still", "water_flow", "lava_still", "lava_flow"]
            .into_iter()
            .enumerate()
        {
            set.fluid_tiles[slot / 2][slot % 2] = builder.tile(&mut set, name).unwrap_or(0);
        }
        set.water_overlay = builder.tile(&mut set, "water_overlay").unwrap_or(0);
        set.placed.shrink_to_fit();
        set.shapes.shrink_to_fit();
        set.quads.shrink_to_fit();
        set.boxes.shrink_to_fit();
        set.models.shrink_to_fit();
        set.textures.shrink_to_fit();
        set
    }

    /// Which entry of `shifts` a block of this name takes.
    fn shift_index(&mut self, short_name: &str) -> u8 {
        let Some(shift) = Shift::of(short_name) else {
            return NO_SHIFT;
        };
        let index = self
            .shifts
            .iter()
            .position(|known| *known == shift)
            .unwrap_or_else(|| {
                self.shifts.push(shift);
                self.shifts.len() - 1
            });
        u8::try_from(index).unwrap_or(NO_SHIFT)
    }

    pub(super) fn look(&self, state: BlockState) -> StateLook {
        match self.states.get(state as usize) {
            Some(&look) => look,
            None if state == AIR => StateLook::AIR,
            None => StateLook::UNKNOWN,
        }
    }

    pub(super) fn is_piston_head(&self, state: BlockState) -> bool {
        self.piston_heads.contains(&state)
    }

    /// The fluid in a cell of this state: water for waterlogged blocks and water plants.
    pub fn fluid(&self, state: BlockState) -> Option<Fluid> {
        self.look(state).fluid()
    }

    /// The still and the flowing tile of water or lava.
    pub fn fluid_tiles(&self, lava: bool) -> [u16; 2] {
        self.fluid_tiles[usize::from(lava)]
    }

    pub fn water_overlay(&self) -> u16 {
        self.water_overlay
    }

    /// The water model drawn inside a waterlogged block or a water plant, if the state holds water.
    pub fn water_model(&self, state: BlockState) -> Option<&V774Model> {
        if self.look(state).more & WATERLOGGED == 0 {
            return None;
        }
        self.models.get(self.water as usize)
    }

    /// Whether the block gives off light: such blocks are lit flat, without corner shading.
    pub fn emits(&self, state: BlockState) -> bool {
        self.look(state).more & EMITS != 0
    }

    /// Whether the block is drawn at full brightness whatever the light around it.
    pub fn emissive(&self, state: BlockState) -> bool {
        self.look(state).more & EMISSIVE != 0
    }

    /// Whether water and lava stay as high beside the block as they are, instead of sloping down.
    pub fn holds_fluid_up(&self, state: BlockState) -> bool {
        self.look(state).more & HOLDS_FLUID_UP != 0
    }

    /// Whether the side of water behind the block shows the still overlay, from outside only.
    pub fn stills_water(&self, state: BlockState) -> bool {
        self.look(state).more & STILLS_WATER != 0
    }

    pub fn model(&self, state: BlockState) -> Option<&V774Model> {
        self.models.get(self.look(state).model as usize)
    }

    /// Whether a block of state `beside`, which is no full block, hides `side` of the model's.
    pub(super) fn hides_side(&self, beside: BlockState, model: &V774Model, side: u8) -> bool {
        let sides = |model: &V774Model| self.sides.get(usize::from(model.sides));
        self.model(beside)
            .filter(|other| other.sides != 0)
            .and_then(|other| sides(model).zip(sides(other)))
            .is_some_and(|(own, other)| own.hidden(usize::from(side), other))
    }

    /// The models a block of this state at `at` is made of, when they depend on where it is;
    /// otherwise [`ModelSetV774::model`] is the whole block.
    pub fn placed_models(
        &self,
        state: BlockState,
        at: [i32; 3],
    ) -> Option<impl Iterator<Item = &V774Model>> {
        let placed = self.placed.get(usize::from(self.look(state).placed))?;
        let y = at[1].wrapping_add(PICK_Y_OFFSET.load(Ordering::Relaxed));
        let mut seed = position_seed(at[0], y, at[2]);
        if placed.reseed {
            seed = JavaRandom::new(seed).next_long();
        }
        Some(placed.parts.iter().filter_map(move |part| {
            let total = part.upto.last()?.0;
            let pick = JavaRandom::new(seed).next_int(total);
            let (_, model) = part.upto.iter().find(|(upto, _)| pick < *upto)?;
            self.models.get(*model as usize)
        }))
    }

    /// Which of its blockstate file's models a block of this state at `at` shows, counted from
    /// the first; 0 for a state that looks the same everywhere.
    pub fn choice_at(&self, state: BlockState, at: [i32; 3]) -> usize {
        let Some(placed) = self.placed.get(usize::from(self.look(state).placed)) else {
            return 0;
        };
        let Some(upto) = placed.parts.first().map(|part| &part.upto) else {
            return 0;
        };
        let Some(&(total, _)) = upto.last() else {
            return 0;
        };
        let y = at[1].wrapping_add(PICK_Y_OFFSET.load(Ordering::Relaxed));
        let mut seed = position_seed(at[0], y, at[2]);
        if placed.reseed {
            seed = JavaRandom::new(seed).next_long();
        }
        let pick = JavaRandom::new(seed).next_int(total);
        upto.iter().position(|(upto, _)| pick < *upto).unwrap_or(0)
    }

    /// How far a block with this model at `at` sits from the middle of its cell, in model units.
    pub(super) fn shift(&self, model: &V774Model, at: [i32; 3]) -> [i32; 3] {
        self.shifts
            .get(usize::from(model.shift))
            .map_or([0; 3], |shift| shift.at(at[0], at[2]))
    }

    /// How far a block of this state at `at` sits from the middle of its cell, in blocks.
    pub fn offset(&self, registry: &BlockRegistry, state: BlockState, at: [i32; 3]) -> [f32; 3] {
        if self
            .model(state)
            .is_none_or(|model| model.shift == NO_SHIFT)
        {
            return [0.0; 3];
        }
        registry.block(state).map_or([0.0; 3], |entry| {
            block_offset(&entry.short_name, at[0], at[2]).map(|v| v as f32)
        })
    }

    /// The model of a chest state with its lid left out, `None` for other states.
    pub fn lidless_model(&self, state: BlockState) -> Option<&V774Model> {
        let slot = *self.lidless.get(&state)?;
        self.models.get(slot as usize)
    }

    /// The faces of a model with their shapes, as the mesher draws them.
    pub(super) fn shaped_quads<'a>(
        &'a self,
        model: &V774Model,
    ) -> impl ExactSizeIterator<Item = (QuadRef, &'a QuadShape)> + use<'a> {
        self.quads[model.start as usize..(model.start + model.len) as usize]
            .iter()
            .map(move |&quad| (quad, &self.shapes[quad.shape()]))
    }

    /// The faces of a model.
    pub fn quads<'a>(
        &'a self,
        model: &V774Model,
    ) -> impl ExactSizeIterator<Item = V774Quad> + use<'a> {
        self.shaped_quads(model).map(|(quad, shape)| {
            let vertices = shape
                .words
                .map(|[w0, w1, w2]| PackedVertex { w0, w1, w2 }.unpack_model());
            V774Quad {
                corners: vertices.map(|v| [v.x, v.y, v.z].map(|units| units as u16)),
                uvs: vertices.map(|v| [v.u as u8, v.v as u8]),
                tile: quad.tile() as u16,
                tinted: quad.tinted(),
                cull: shape.cull,
                shade: vertices[0].shade as u8,
                normal: shape.normal,
                entity_shade: if vertices[0].shade == MODEL_ENTITY_SHADE {
                    vertices[0].tint as u8
                } else {
                    0
                },
            }
        })
    }

    /// The model's element boxes as `[min, max]` in block units, empty for
    /// liquids.
    pub fn boxes(&self, model: &V774Model) -> &[[[f32; 3]; 2]] {
        &self.boxes[model.box_start as usize..(model.box_start + model.box_len) as usize]
    }

    /// The model's faces as four corners in block units.
    pub fn faces(&self, model: &V774Model) -> impl Iterator<Item = [[f32; 3]; 4]> + '_ {
        self.quads(model).map(|quad| {
            quad.corners
                .map(|c| c.map(|v| (f32::from(v) - MODEL_BIAS as f32) / BLOCK_MODEL_UNITS))
        })
    }

    pub fn textures(&self) -> &[String] {
        &self.textures
    }

    pub fn model_count(&self) -> usize {
        self.models.len()
    }

    pub fn quad_count(&self) -> usize {
        self.quads.len()
    }

    pub fn tile_table(&self, atlas: &BlockAtlas, fancy: bool) -> Vec<[f32; 4]> {
        let rect = |name: &str| atlas.tiles.get(name).map(|r| [r.u0, r.v0, r.u1, r.v1]);
        let fallback = rect("stone")
            .or_else(|| {
                atlas
                    .tiles
                    .values()
                    .next()
                    .map(|r| [r.u0, r.v0, r.u1, r.v1])
            })
            .unwrap_or([0.0, 0.0, 1.0, 1.0]);
        self.textures
            .iter()
            .map(|name| {
                let chosen = if !fancy && (name.starts_with("leaves_") || name.ends_with("_leaves"))
                {
                    rect(&format!("{name}_opaque")).or_else(|| rect(name))
                } else {
                    rect(name)
                };
                chosen.unwrap_or(fallback)
            })
            .collect()
    }
}

/// The blocks that stop a player, except where the real client's water shows otherwise.
fn holds_fluid_up(registry: &BlockRegistry, state: BlockState, short_name: &str) -> bool {
    let ends = |suffixes: &[&str]| suffixes.iter().any(|end| short_name.ends_with(end));
    if matches!(short_name, "candle" | "sea_pickle" | "heavy_core")
        || ends(&["_candle", "copper_golem_statue"])
    {
        return false;
    }
    if matches!(short_name, "pointed_dripstone" | "amethyst_cluster")
        || ends(&["_amethyst_bud"])
        || short_name.starts_with("dead_") && ends(&["_coral", "_coral_fan", "_coral_wall_fan"])
    {
        return true;
    }
    classify_block(registry, state).is_solid_support()
}

fn stills_water(short_name: &str) -> bool {
    short_name.ends_with("glass")
        || short_name.ends_with("_leaves")
        || short_name.ends_with("copper_grate")
        || matches!(
            short_name,
            "ice" | "frosted_ice" | "slime_block" | "honey_block"
        )
}

/// How bright the two lamps of the entity pass light a quad with these corners.
fn quad_shade(corners: &[[f32; 3]; 4]) -> u8 {
    let [a, b, c, d] = corners.map(Vec3::from_array);
    let normal = (c - a).cross(d - b);
    (entity_shade(normal) * ENTITY_SHADE_STEPS).round() as u8
}

/// Which blocks give off light (the Minecraft Wiki's light table) and which render emissive.
fn light_flags(name: &str, properties: &[(Box<str>, Box<str>)]) -> u8 {
    let property = |key: &str| {
        properties
            .iter()
            .find(|(k, _)| k.as_ref() == key)
            .map(|(_, v)| v.as_ref())
    };
    if name == "magma_block" {
        return EMITS | EMISSIVE;
    }
    if name.ends_with("sculk_sensor") {
        let active = property("sculk_sensor_phase") == Some("active");
        return EMITS | if active { EMISSIVE } else { 0 };
    }
    let lit = property("lit");
    let emits = match name {
        "redstone_torch" | "redstone_wall_torch" => lit != Some("false"),
        "cave_vines" | "cave_vines_plant" => property("berries") == Some("true"),
        "respawn_anchor" => property("charges") != Some("0"),
        "sea_pickle" => property("waterlogged") == Some("true"),
        "light" => property("level") != Some("0"),
        "trial_spawner" => property("trial_spawner_state") != Some("inactive"),
        "furnace"
        | "blast_furnace"
        | "smoker"
        | "redstone_lamp"
        | "campfire"
        | "soul_campfire"
        | "redstone_ore"
        | "deepslate_redstone_ore" => lit == Some("true"),
        "torch"
        | "wall_torch"
        | "soul_torch"
        | "soul_wall_torch"
        | "copper_torch"
        | "copper_wall_torch"
        | "fire"
        | "soul_fire"
        | "lava"
        | "glowstone"
        | "shroomlight"
        | "end_rod"
        | "beacon"
        | "conduit"
        | "end_gateway"
        | "end_portal"
        | "nether_portal"
        | "crying_obsidian"
        | "glow_lichen"
        | "brewing_stand"
        | "brown_mushroom"
        | "dragon_egg"
        | "end_portal_frame"
        | "ender_chest"
        | "enchanting_table"
        | "amethyst_cluster"
        | "large_amethyst_bud"
        | "medium_amethyst_bud"
        | "small_amethyst_bud"
        | "sculk_catalyst"
        | "vault"
        | "firefly_bush" => true,
        _ if name.ends_with("candle") || name.ends_with("candle_cake") => lit == Some("true"),
        _ if name.ends_with("copper_bulb") => lit == Some("true"),
        _ => name.ends_with("lantern") || name.ends_with("froglight"),
    };
    if emits { EMITS } else { 0 }
}

/// Full collision cubes that are not opaque or whose sides have holes, but still darken corners,
/// glass excepted.
fn shades_though_clear(name: &str) -> bool {
    matches!(
        name,
        "ice"
            | "frosted_ice"
            | "slime_block"
            | "beacon"
            | "spawner"
            | "trial_spawner"
            | "vault"
            | "chiseled_bookshelf"
            | "mangrove_roots"
    )
}

#[derive(Hash, PartialEq, Eq)]
struct BakeKey {
    short_name: String,
    render_class: u8,
    variants: Vec<Variant>,
}

#[derive(Default)]
struct Builder {
    states: HashMap<String, Option<Blockstate>>,
    /// Picked and baked ahead.
    picks: FxHashMap<BlockState, Pick>,
    models: FxHashMap<Vec<Variant>, Option<BakedModel>>,
    baked: FxHashMap<BakeKey, Option<u32>>,
    tile_map: HashMap<String, u16>,
    entity_models: HashMap<String, u32>,
    /// Whether a block texture (animation strips included) has fully clear pixels.
    clear_pixels: HashMap<String, bool>,
    placed: HashMap<Placed, u16>,
    /// The copies of a model in the colours of its states.
    recoloured: FxHashMap<(u32, u32), u32>,
    shapes: HashMap<QuadShape, u32>,
    /// Where each list of faces and of boxes starts in the set. The states of a wall or a fence
    /// and the blocks of one family repeat them.
    quad_runs: HashMap<Vec<QuadRef>, u32>,
    box_runs: HashMap<Vec<[[u32; 3]; 2]>, u32>,
    sides: HashMap<Sides, u16>,
    /// The model files read so far. Most models share their parents, and every state of a block
    /// is baked from the same few files.
    json: ModelJsonCache,
}

/// Where `run` starts in `all`: the place it already has, or a new one at the end.
fn store_run<K: Hash + Eq, T: Copy>(
    all: &mut Vec<T>,
    known: &mut HashMap<K, u32>,
    key: K,
    run: &[T],
) -> u32 {
    *known.entry(key).or_insert_with(|| {
        let start = all.len() as u32;
        all.extend_from_slice(run);
        start
    })
}

impl Builder {
    /// Stores the faces of a model; returns where they start and how many they are.
    fn store_quads(&mut self, set: &mut ModelSetV774, quads: &[V774Quad]) -> (u32, u32) {
        let mut run = Vec::with_capacity(quads.len());
        for quad in quads {
            let shape = QuadShape::of(quad);
            let index = match self.shapes.get(&shape) {
                Some(&index) => index,
                None if set.shapes.len() >= QuadRef::MAX_SHAPES => {
                    log::warn!("v774 block model: too many different faces");
                    break;
                }
                None => {
                    let index = set.shapes.len() as u32;
                    set.shapes.push(shape);
                    self.shapes.insert(shape, index);
                    index
                }
            };
            run.push(QuadRef::new(index, quad));
        }
        let start = store_run(&mut set.quads, &mut self.quad_runs, run.clone(), &run);
        (start, run.len() as u32)
    }

    /// Stores what a model covers of its sides; most cover nothing or all.
    fn store_sides(&mut self, set: &mut ModelSetV774, sides: Sides) -> u16 {
        if sides == Sides::NONE {
            return 0;
        }
        *self.sides.entry(sides).or_insert_with(|| {
            let index = u16::try_from(set.sides.len()).unwrap_or(0);
            if index != 0 {
                set.sides.push(sides);
            }
            index
        })
    }

    /// Stores the element boxes of a model, given in sixteenths of a block; returns where they
    /// start and how many they are.
    fn store_boxes(&mut self, set: &mut ModelSetV774, boxes: &[[[f32; 3]; 2]]) -> (u32, u32) {
        let run: Vec<[[f32; 3]; 2]> = boxes
            .iter()
            .map(|corners| corners.map(|corner| corner.map(|v| v / BLOCK_UNITS)))
            .collect();
        let key = run
            .iter()
            .map(|corners| corners.map(|corner| corner.map(f32::to_bits)))
            .collect();
        let start = store_run(&mut set.boxes, &mut self.box_runs, key, &run);
        (start, run.len() as u32)
    }

    /// Whether the block texture `name` has a fully transparent pixel, so a solid class block
    /// that uses it (a campfire's flames, a sculk sensor's tendrils, a candle) needs alpha
    /// testing or the clear pixels draw black.
    fn has_clear_pixels(
        &mut self,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
        name: &str,
    ) -> bool {
        if let Some(&known) = self.clear_pixels.get(name) {
            return known;
        }
        let clear = has_clear_pixels(read, name);
        self.clear_pixels.insert(name.to_string(), clear);
        clear
    }

    /// A chest or bed, built in code because the game draws it as a block
    /// entity.
    fn entity_model(
        &mut self,
        set: &mut ModelSetV774,
        short_name: &str,
        properties: &[(Box<str>, Box<str>)],
        shape: block_entities::Shape,
    ) -> Option<u32> {
        let key = format!("{short_name}{properties:?}");
        if let Some(&found) = self.entity_models.get(&key) {
            return Some(found);
        }
        let tile = self.tile(set, &shape.texture)?;
        let texture_units = shape.size.map(|side| side / MAX_UV);
        let quads: Vec<V774Quad> = shape
            .quads
            .iter()
            .map(|quad| V774Quad {
                corners: quad.corners.map(|p| p.map(quantise_position)),
                uvs: quad.uvs.map(|uv| {
                    [
                        quantise_uv(uv[0] / texture_units[0]),
                        quantise_uv(uv[1] / texture_units[1]),
                    ]
                }),
                tile,
                tinted: false,
                cull: NO_CULL,
                shade: MODEL_ENTITY_SHADE as u8,
                normal: quad.direction,
                entity_shade: quad_shade(&quad.corners),
            })
            .collect();
        let (start, len) = self.store_quads(set, &quads);
        let (box_start, box_len) = self.store_boxes(set, &shape.boxes);
        // Clear texels of a bed show the colour beside them: the ends of its halves that meet are
        // clear in the game's pictures (`vfe-k4v0` and `vfe-k5v1` of run 52208216984).
        let pass = if short_name.ends_with("_bed") {
            PASS_OPAQUE
        } else {
            PASS_CUTOUT
        };
        let index = set.models.len() as u32;
        set.models.push(V774Model {
            start,
            len,
            box_start,
            box_len,
            ambient_occlusion: false,
            pass: pass as u8,
            occludes: false,
            enclosed: false,
            covered: 0,
            is_leaves: false,
            shades: block_entities::is_shulker(short_name),
            is_liquid: false,
            is_translucent: false,
            joined: Joined::None,
            sides: 0,
            tint_kind: TintKind::None,
            shift: NO_SHIFT,
            particle: tile,
        });
        self.entity_models.insert(key, index);
        Some(index)
    }

    fn tile(&mut self, set: &mut ModelSetV774, name: &str) -> Option<u16> {
        if let Some(&id) = self.tile_map.get(name) {
            return Some(id);
        }
        if set.textures.len() >= MAX_V774_TILES {
            log::warn!("v774 block model: no tile left for {name}");
            return None;
        }
        let id = set.textures.len() as u16;
        set.textures.push(name.to_string());
        self.tile_map.insert(name.to_string(), id);
        Some(id)
    }

    fn liquid(&mut self, set: &mut ModelSetV774, short_name: &str, level: &str) -> Option<u32> {
        let is_water = matches!(short_name, "water" | "bubble_column");
        let top = if level == "0" { 14.0 } else { 16.0 };
        let tex = if is_water {
            "water_still"
        } else {
            "lava_still"
        };
        let key = BakeKey {
            short_name: format!("__liquid:{short_name}:{top}"),
            render_class: 4,
            variants: Vec::new(),
        };
        if let Some(found) = self.baked.get(&key) {
            return *found;
        }
        let tile = self.tile(set, tex)?;
        let mut quads = Vec::with_capacity(7);
        const LIQUID_CORNERS: [[[f32; 3]; 4]; 6] = [
            [
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
            [
                [1.0, 1.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            [
                [0.0, 1.0, 1.0],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
            ],
            [
                [1.0, 1.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
            ],
            [
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.0, 1.0, 1.0],
            ],
        ];
        for (face_idx, dir) in Dir::ALL.iter().enumerate() {
            let corners = LIQUID_CORNERS[face_idx]
                .map(|p| [p[0] * 16.0, p[1] * top, p[2] * 16.0].map(quantise_position));
            let uvs = [[0, 0], [0, 64], [64, 64], [64, 0]];
            let shade = dir.index() as u8;
            quads.push(V774Quad {
                corners,
                uvs,
                tile,
                tinted: is_water,
                cull: shade,
                shade,
                normal: shade,
                entity_shade: 0,
            });
        }
        // The surface of water also shows from below (the real client draws its back face), seen
        // from under the water or from a third-person camera in the air next to it.
        if is_water {
            let up = Dir::Up.index();
            let mut corners = LIQUID_CORNERS[up]
                .map(|p| [p[0] * 16.0, p[1] * top, p[2] * 16.0].map(quantise_position));
            corners.reverse();
            let mut uvs = [[0, 0], [0, 64], [64, 64], [64, 0]];
            uvs.reverse();
            let shade = Dir::Up.index() as u8;
            quads.push(V774Quad {
                corners,
                uvs,
                tile,
                tinted: true,
                cull: shade,
                shade,
                normal: Dir::Down.index() as u8,
                entity_shade: 0,
            });
        }
        let (start, len) = self.store_quads(set, &quads);
        let index = set.models.len() as u32;
        set.models.push(V774Model {
            start,
            len,
            box_start: 0,
            box_len: 0,
            ambient_occlusion: false,
            pass: if is_water {
                PASS_TRANSLUCENT as u8
            } else {
                PASS_OPAQUE as u8
            },
            occludes: false,
            enclosed: false,
            covered: 0,
            is_leaves: false,
            shades: false,
            is_liquid: true,
            is_translucent: is_water,
            joined: Joined::None,
            sides: 0,
            tint_kind: if is_water {
                TintKind::Water
            } else {
                TintKind::None
            },
            shift: NO_SHIFT,
            particle: tile,
        });
        self.baked.insert(key, Some(index));
        Some(index)
    }

    /// Which models the state shows, picked ahead or from its blockstate file.
    fn pick(
        &mut self,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
        state: BlockState,
        short_name: &str,
        info: &BlockStateInfo,
    ) -> Option<Pick> {
        if let Some(pick) = self.picks.remove(&state) {
            return Some(pick);
        }
        Some(Pick::new(self.blockstate(read, short_name)?, info))
    }

    fn blockstate(
        &mut self,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
        short_name: &str,
    ) -> Option<&Blockstate> {
        self.states
            .entry(short_name.to_string())
            .or_insert_with(|| {
                let parsed = read(&blockstate_path(short_name)).and_then(|b| Blockstate::parse(&b));
                if parsed.is_none() {
                    log::warn!("v774 block model: cannot read blockstate {short_name}");
                }
                parsed
            })
            .as_ref()
    }

    /// Which entry of the set's `placed` this is. States that differ only in properties their
    /// model does not read (the age of fire) share one.
    fn placed_index(&mut self, set: &mut ModelSetV774, placed: Placed) -> u16 {
        if let Some(&known) = self.placed.get(&placed) {
            return known;
        }
        let Some(index) = u16::try_from(set.placed.len())
            .ok()
            .filter(|&index| index != NOT_PLACED)
        else {
            return NOT_PLACED;
        };
        set.placed.push(placed.clone());
        self.placed.insert(placed, index);
        index
    }

    /// The models a block's position picks between, for each part.
    fn choices(
        &mut self,
        set: &mut ModelSetV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
        short_name: &str,
        render_class: BlockRenderClass,
        tint: Option<u32>,
        parts: Vec<Vec<(u32, Variant)>>,
    ) -> Box<[Choice]> {
        parts
            .into_iter()
            .map(|part| {
                let mut total = 0i32;
                let upto = part
                    .into_iter()
                    .filter_map(|(weight, variant)| {
                        total = total.saturating_add(i32::try_from(weight).unwrap_or(1));
                        let model =
                            self.bake(set, read, short_name, render_class, vec![variant])?;
                        Some((total, self.recolour(set, model, tint)))
                    })
                    .collect();
                Choice { upto }
            })
            .collect()
    }

    /// The model with the colour of the state; its quads are the same for all colours.
    fn recolour(&mut self, set: &mut ModelSetV774, model: u32, tint: Option<u32>) -> u32 {
        let Some(tint) = tint else {
            return model;
        };
        *self.recoloured.entry((model, tint)).or_insert_with(|| {
            set.models.push(V774Model {
                tint_kind: TintKind::State(tint),
                ..set.models[model as usize]
            });
            set.models.len() as u32 - 1
        })
    }

    fn bake(
        &mut self,
        set: &mut ModelSetV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
        short_name: &str,
        render_class: BlockRenderClass,
        variants: Vec<Variant>,
    ) -> Option<u32> {
        if variants.is_empty() {
            return None;
        }
        let key = BakeKey {
            short_name: short_name.to_string(),
            render_class: render_class as u8,
            variants,
        };
        if let Some(found) = self.baked.get(&key) {
            return *found;
        }
        let ahead = self.models.get(&key.variants).cloned();
        let baked = ahead.unwrap_or_else(|| {
            let resolved: Vec<&Variant> = key.variants.iter().collect();
            bake_variants_cached(read, &resolved, &mut self.json)
        });
        let built = baked.map(|baked_model| {
            let mut quads = Vec::with_capacity(baked_model.quads.len());
            for quad in &baked_model.quads {
                let Some(tile) = self.tile(set, &quad.texture) else {
                    continue;
                };
                quads.push(V774Quad {
                    corners: quad.positions.map(|p| p.map(quantise_position)),
                    uvs: quad.uvs.map(|uv| uv.map(quantise_uv)),
                    tile,
                    tinted: (0..=i32::from(i8::MAX)).contains(&quad.tint_index),
                    cull: quad.cull.map_or(NO_CULL, |d| d.index() as u8),
                    shade: if quad.shade {
                        quad.normal.index() as u8
                    } else {
                        MODEL_NO_SHADE as u8
                    },
                    normal: quad.normal.index() as u8,
                    entity_shade: 0,
                });
            }
            let (start, len) = self.store_quads(set, &quads);
            let (box_start, box_len) = self.store_boxes(set, &baked_model.boxes);
            let particle = baked_model
                .particle
                .as_deref()
                .and_then(|name| self.tile(set, name))
                .unwrap_or(0);
            // A solid block with an overlay layer on its faces (the grass block
            // side) needs alpha testing, or the overlay's clear pixels draw black
            // over the face under it.
            let overlay = baked_model
                .quads
                .iter()
                .any(|quad| quad.texture.ends_with("_overlay"));
            let clear = matches!(render_class, BlockRenderClass::Opaque)
                && !overlay
                && baked_model
                    .quads
                    .iter()
                    .any(|quad| self.has_clear_pixels(read, &quad.texture));
            let pass = match render_class {
                BlockRenderClass::Opaque | BlockRenderClass::Air if overlay || clear => {
                    PASS_CUTOUT as u8
                }
                BlockRenderClass::Opaque | BlockRenderClass::Air => PASS_OPAQUE as u8,
                BlockRenderClass::Cutout if !is_blended(short_name) => PASS_CUTOUT as u8,
                BlockRenderClass::Cutout
                | BlockRenderClass::Translucent
                | BlockRenderClass::Liquid => PASS_TRANSLUCENT as u8,
            };
            let occludes =
                render_class == BlockRenderClass::Opaque && covers_all_faces(&baked_model.quads);
            let is_leaves = short_name.ends_with("_leaves");
            let enclosed =
                (occludes || is_leaves) && baked_model.quads.iter().all(|quad| quad.cull.is_some());
            let shift = set.shift_index(short_name);
            let sides = self.store_sides(set, Sides::of(short_name, occludes, &baked_model.quads));
            let index = set.models.len() as u32;
            set.models.push(V774Model {
                enclosed,
                covered: if render_class == BlockRenderClass::Opaque && !clear {
                    covered_sides(&baked_model.quads)
                } else {
                    0
                },
                start,
                len,
                box_start,
                box_len,
                ambient_occlusion: baked_model.ambient_occlusion,
                pass,
                occludes,
                is_leaves,
                shades: occludes || is_leaves || shades_though_clear(short_name),
                is_liquid: false,
                is_translucent: render_class == BlockRenderClass::Translucent,
                joined: joined(short_name),
                sides,
                tint_kind: classify_tint(short_name),
                shift,
                particle,
            });
            index
        });
        self.baked.insert(key, built);
        built
    }
}

/// Blocks with clear pixels whose edges blend with what is behind them, like stained glass. Those of
/// all others are cut out (`1.21.11-shots-blended`: 50 kinds of blocks in oracle run 52324661606).
fn is_blended(name: &str) -> bool {
    matches!(name, "glass" | "glass_pane" | "redstone_wire" | "tripwire")
}

/// Seen in clumps of every see-through block (`1.21.11-shots-inner-faces`, oracle run 52111006470),
/// in a wall of mangrove roots (oracle run 52105137377), and at the ends of panes and bars
/// (`1.21.11-shots-inner-sides`, oracle run 52833057218).
fn joined(name: &str) -> Joined {
    match name {
        "mangrove_roots" => Joined::Stacked,
        "glass" => Joined::All,
        _ if ["copper_grate", "glass_pane", "_bars"]
            .iter()
            .any(|kind| name.ends_with(kind)) =>
        {
            Joined::All
        }
        _ => Joined::None,
    }
}

/// Whether a block texture has a fully clear pixel.
pub(super) fn has_clear_pixels(read: &mut dyn FnMut(&str) -> Option<Vec<u8>>, name: &str) -> bool {
    read(&format!("assets/minecraft/textures/block/{name}.png"))
        .and_then(|bytes| mako_assets::decode_png(&bytes).ok())
        .is_some_and(|image| image.rgba.iter().skip(3).step_by(4).any(|a| *a == 0))
}

fn covers_all_faces(quads: &[mako_assets::BakedQuad]) -> bool {
    Dir::ALL.into_iter().all(|dir| {
        let (fixed, expected, t1, t2) = match dir {
            Dir::Up => (1, 16.0f32, 0, 2),
            Dir::Down => (1, 0.0, 0, 2),
            Dir::North => (2, 0.0, 0, 1),
            Dir::South => (2, 16.0, 0, 1),
            Dir::East => (0, 16.0, 1, 2),
            Dir::West => (0, 0.0, 1, 2),
        };
        quads.iter().any(|q| {
            if q.cull != Some(dir) {
                return false;
            }
            let on_plane = q
                .positions
                .iter()
                .all(|p| (p[fixed] - expected).abs() <= 1e-3);
            if !on_plane {
                return false;
            }
            let span = |axis: usize| {
                let mut lo = f32::MAX;
                let mut hi = f32::MIN;
                for p in q.positions {
                    lo = lo.min(p[axis]);
                    hi = hi.max(p[axis]);
                }
                lo <= 1e-3 && hi >= 16.0 - 1e-3
            };
            span(t1) && span(t2)
        })
    })
}

/// The sides that the culled faces cover, however many of them share a side (stairs have two).
fn covered_sides(quads: &[mako_assets::BakedQuad]) -> u8 {
    let mut area = [0.0f32; 6];
    for quad in quads {
        let Some(dir) = quad.cull else { continue };
        let span = |axis: usize| {
            let at = quad.positions.iter().map(|p| p[axis]);
            at.clone().fold(f32::MIN, f32::max) - at.fold(f32::MAX, f32::min)
        };
        let [x, y, z] = [span(0), span(1), span(2)];
        area[dir.index()] += match dir {
            Dir::Up | Dir::Down => x * z,
            Dir::North | Dir::South => x * y,
            Dir::East | Dir::West => y * z,
        };
    }
    (0..6)
        .filter(|&side| area[side] >= 255.9)
        .fold(0, |mask, side| mask | 1 << side)
}

fn classify_tint(short_name: &str) -> TintKind {
    if matches!(short_name, "water" | "water_cauldron") {
        return TintKind::Water;
    }
    if matches!(
        short_name,
        "grass_block"
            | "short_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "sugar_cane"
            | "potted_fern"
            | "pink_petals"
            | "bush"
            | "wildflowers"
    ) {
        return TintKind::Grass;
    }
    match short_name {
        "leaf_litter" => return TintKind::DryFoliage,
        "birch_leaves" => return TintKind::Birch,
        "spruce_leaves" => return TintKind::Spruce,
        "lily_pad" => return TintKind::LilyPad,
        _ => {}
    }
    if (short_name.ends_with("_leaves")
        && !matches!(
            short_name,
            "cherry_leaves" | "pale_oak_leaves" | "azalea_leaves" | "flowering_azalea_leaves"
        ))
        || short_name == "vine"
    {
        return TintKind::Foliage;
    }
    TintKind::None
}

/// The furthest a corner may be from its cell so that the position still fits a vertex word in
/// the last cell of a section (almost 16 blocks).
const MAX_CORNER: u32 =
    ((POS_MASK - 15 * POS_SCALE) << MODEL_FRACTION_BITS) + (1 << MODEL_FRACTION_BITS) - 1;

fn quantise_position(units: f32) -> u16 {
    let steps = (units * UNITS_PER_STEP).round() + MODEL_BIAS as f32;
    steps.clamp(0.0, MAX_CORNER as f32) as u16
}

fn quantise_uv(value: f32) -> u8 {
    (value.clamp(0.0, MAX_UV) * UV_STEPS).round() as u8
}

#[cfg(test)]
mod tests {
    use mako_assets::{Image, pack_atlas};

    use super::*;

    const SAMPLE_REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:stone": {"states": [{"id": 1, "default": true}]},
        "minecraft:oak_stairs": {
            "states": [
                {"id": 2, "default": true, "properties": {"facing": "north", "half": "bottom"}}
            ]
        },
        "minecraft:oak_fence": {
            "states": [
                {"id": 3, "default": true, "properties": {"north": "true", "east": "false"}}
            ]
        },
        "minecraft:oak_leaves": {"states": [{"id": 4, "default": true}]},
        "minecraft:water": {"states": [{"id": 5, "default": true, "properties": {"level": "0"}}]}
    }"#;

    const CUBE_ALL: &str = r##"{
        "textures": {"particle": "#all"},
        "elements": [{
            "from": [0, 0, 0], "to": [16, 16, 16],
            "faces": {
                "down": {"texture": "#all", "cullface": "down"},
                "up": {"texture": "#all", "cullface": "up"},
                "north": {"texture": "#all", "cullface": "north"},
                "south": {"texture": "#all", "cullface": "south"},
                "west": {"texture": "#all", "cullface": "west"},
                "east": {"texture": "#all", "cullface": "east"}
            }
        }]
    }"##;

    fn sample_assets() -> HashMap<String, Vec<u8>> {
        let mut files = HashMap::new();
        let mut put = |k: &str, v: &str| {
            files.insert(k.to_string(), v.as_bytes().to_vec());
        };
        put("assets/minecraft/models/block/cube_all.json", CUBE_ALL);
        put(
            "assets/minecraft/blockstates/stone.json",
            r#"{"variants": {"": {"model": "minecraft:block/stone"}}}"#,
        );
        put(
            "assets/minecraft/models/block/stone.json",
            r#"{"parent": "minecraft:block/cube_all", "textures": {"all": "minecraft:block/stone"}}"#,
        );
        put(
            "assets/minecraft/blockstates/oak_stairs.json",
            r#"{"variants": {"half=bottom,facing=north": {"model": "minecraft:block/oak_stairs", "y": 90}}}"#,
        );
        put(
            "assets/minecraft/models/block/oak_stairs.json",
            r##"{"textures": {"t": "minecraft:block/oak_planks"}, "elements": [{
                "from": [0, 0, 0], "to": [16, 8, 16],
                "faces": {"up": {"texture": "#t"}}
            }]}"##,
        );
        put(
            "assets/minecraft/blockstates/oak_fence.json",
            r#"{"multipart": [
                {"apply": {"model": "minecraft:block/fence_post"}},
                {"when": {"north": "true"}, "apply": {"model": "minecraft:block/fence_side"}}
            ]}"#,
        );
        put(
            "assets/minecraft/models/block/fence_post.json",
            r##"{"textures": {"t": "minecraft:block/oak_planks"}, "elements": [{
                "from": [6, 0, 6], "to": [10, 16, 10],
                "faces": {"up": {"texture": "#t"}}
            }]}"##,
        );
        put(
            "assets/minecraft/models/block/fence_side.json",
            r##"{"textures": {"t": "minecraft:block/oak_planks"}, "elements": [{
                "from": [7, 6, 0], "to": [9, 15, 6],
                "faces": {"up": {"texture": "#t"}}
            }]}"##,
        );
        put(
            "assets/minecraft/blockstates/oak_leaves.json",
            r#"{"variants": {"": {"model": "minecraft:block/oak_leaves"}}}"#,
        );
        put(
            "assets/minecraft/models/block/oak_leaves.json",
            r##"{"parent": "minecraft:block/cube_all", "textures": {"all": "minecraft:block/oak_leaves"}}"##,
        );
        files
    }

    /// Whether the floor beside a block is darker (`1.21.11-shots-fog-row/e_kinds`, oracle run
    /// 52337471120).
    #[test]
    fn mangrove_roots_darken_corners_and_glass_does_not() {
        assert!(shades_though_clear("mangrove_roots") && shades_though_clear("spawner"));
        assert!(!shades_though_clear("glass") && !shades_though_clear("tinted_glass"));
    }

    /// Real shulker boxes at noon: the sides toward north and south keep 0.73 of the top's
    /// colour, those toward east and west about half (`1.21.11-shots-be-close`).
    #[test]
    fn block_entities_are_shaded_by_the_two_lamps() {
        let shade = |corners| f32::from(quad_shade(&corners)) / ENTITY_SHADE_STEPS;
        let top = [
            [0.0, 1.0, 0.0],
            [0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 0.0],
        ];
        let south = [
            [0.0, 1.0, 1.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
        ];
        let east = [
            [1.0, 1.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
        ];
        assert_eq!(shade(top), 1.0);
        assert!((shade(south) - 0.74).abs() < 0.01);
        assert!((shade(east) - 0.5).abs() < 0.01);
        let mut bottom = top;
        bottom.reverse();
        assert!((shade(bottom) - 0.4).abs() < 0.01);
    }

    #[test]
    fn every_leaf_block_has_its_real_tint() {
        for biome in ["oak", "jungle", "acacia", "dark_oak", "mangrove"] {
            assert_eq!(
                classify_tint(&format!("{biome}_leaves")),
                TintKind::Foliage,
                "{biome}"
            );
        }
        assert_eq!(classify_tint("birch_leaves"), TintKind::Birch);
        assert_eq!(classify_tint("spruce_leaves"), TintKind::Spruce);
        for plain in [
            "cherry_leaves",
            "pale_oak_leaves",
            "azalea_leaves",
            "flowering_azalea_leaves",
        ] {
            assert_eq!(classify_tint(plain), TintKind::None, "{plain}");
        }
        assert_eq!(classify_tint("vine"), TintKind::Foliage);
        assert_eq!(classify_tint("leaf_litter"), TintKind::DryFoliage);
        assert_eq!(classify_tint("snow"), TintKind::None);
    }

    /// Every block of 1.21.11 with a tint index in its models. A new one belongs either into
    /// `classify_tint`, into `mako_assets::state_tint` or among the plain ones here.
    #[test]
    fn every_block_with_a_tint_index_has_a_colour_or_is_known_to_have_none() {
        // The real client's dust of these has the colour of blocks that have no tint
        // (`v774_dust_colours.txt`).
        let plain = [
            "bamboo",
            "bamboo_sapling",
            "cherry_leaves",
            "pale_oak_leaves",
            "lava_cauldron",
            "powder_snow_cauldron",
            "stonecutter",
        ];
        let coloured = "acacia_leaves attached_melon_stem attached_pumpkin_stem birch_leaves bush \
            dark_oak_leaves fern grass_block jungle_leaves large_fern leaf_litter lily_pad \
            mangrove_leaves melon_stem oak_leaves pink_petals potted_fern pumpkin_stem \
            redstone_wire short_grass spruce_leaves sugar_cane tall_grass vine water_cauldron \
            wildflowers";
        let has_colour = |name: &str| {
            classify_tint(name) != TintKind::None
                || mako_assets::state_tint(name, |_| None).is_some()
        };
        for name in plain {
            assert!(!has_colour(name), "{name}");
        }
        for name in coloured.split_whitespace() {
            assert!(has_colour(name), "{name}");
        }
    }

    #[test]
    fn the_states_of_a_wire_share_their_faces_and_have_their_own_colours() {
        let report = r##"{
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:redstone_wire": {"states": [
                {"id": 1, "default": true, "properties": {"power": "0"}},
                {"id": 2, "properties": {"power": "15"}},
                {"id": 3, "properties": {"power": "99"}}
            ]}
        }"##;
        let files = HashMap::from([
            (
                "assets/minecraft/blockstates/redstone_wire.json",
                r##"{"variants": {"": {"model": "minecraft:block/wire"}}}"##,
            ),
            (
                "assets/minecraft/models/block/wire.json",
                r##"{"textures": {"all": "minecraft:block/dot"}, "elements": [{
                    "from": [0, 0, 0], "to": [16, 1, 16],
                    "faces": {"up": {"texture": "#all", "tintindex": 0}}
                }]}"##,
            ),
        ]);
        let reg = BlockRegistry::from_blocks_report(report.as_bytes()).unwrap();
        let set = ModelSetV774::build(&reg, &mut |path| {
            files.get(path).map(|text| text.as_bytes().to_vec())
        });
        let [off, full, odd] = [1, 2, 3].map(|state| *set.model(state).unwrap());
        assert_eq!((off.start, off.len), (full.start, full.len));
        let colour = |model: V774Model| super::super::tinter::tint_rgb(model.tint_kind);
        assert_eq!(colour(off), 0x4c_00_00);
        assert_eq!(colour(full), 0xff_32_00);
        assert_eq!(colour(odd), 0xff_32_00);
    }

    #[test]
    fn the_tables_keep_their_size() {
        assert_eq!(std::mem::size_of::<StateLook>(), 8);
        assert_eq!(std::mem::size_of::<QuadShape>(), 60);
        assert_eq!(std::mem::size_of::<QuadRef>(), 4);
    }

    #[test]
    fn a_face_comes_back_from_its_shape_as_it_was_stored() {
        let mut set = ModelSetV774::empty();
        let mut builder = Builder::default();
        let quads = [0u8, 1, 2].map(|i| V774Quad {
            corners: [
                [0, 128, 2175],
                [256 + u16::from(i), 1, 9],
                [128, 131, 200],
                [255, 256, 257],
            ],
            uvs: [[0, 64], [1, 63], [i, 2], [33, 7]],
            tile: 4095 - u16::from(i),
            tinted: i == 1,
            cull: NO_CULL - i,
            shade: if i == 2 { MODEL_ENTITY_SHADE as u8 } else { 6 },
            normal: i,
            entity_shade: if i == 2 { 43 } else { 0 },
        });
        let (start, len) = builder.store_quads(&mut set, &quads);
        let again = builder.store_quads(&mut set, &quads);
        assert_eq!((start, len), again, "the same list is stored once");
        assert_eq!((set.quads.len(), set.shapes.len()), (3, 3));
        let model = V774Model {
            start,
            len,
            box_start: 0,
            box_len: 0,
            ambient_occlusion: false,
            pass: PASS_OPAQUE as u8,
            occludes: false,
            enclosed: false,
            is_leaves: false,
            shades: false,
            is_liquid: false,
            is_translucent: false,
            joined: Joined::None,
            sides: 0,
            tint_kind: TintKind::None,
            shift: NO_SHIFT,
            particle: 0,
            covered: 0,
        };
        assert!(set.quads(&model).eq(quads));
    }

    #[test]
    fn blocks_of_one_shape_share_it() {
        let reg = BlockRegistry::from_blocks_report(SAMPLE_REPORT).unwrap();
        let assets = sample_assets();
        let set = ModelSetV774::build(&reg, &mut |p| assets.get(p).cloned());
        let shapes = |state| -> Vec<*const QuadShape> {
            set.shaped_quads(set.model(state).unwrap())
                .map(|(_, shape)| std::ptr::from_ref(shape))
                .collect()
        };
        assert_eq!(shapes(1), shapes(4), "stone and leaves are both full cubes");
        let whole = |state| {
            set.shaped_quads(set.model(state).unwrap())
                .all(|(_, s)| s.whole)
        };
        assert!(whole(1) && !whole(3));
    }

    #[test]
    fn the_shift_of_a_model_is_the_offset_of_its_block() {
        for name in [
            "short_grass",
            "small_dripleaf",
            "pointed_dripstone",
            "poppy",
        ] {
            let shift = Shift::of(name).unwrap();
            for x in (-3000..3000).step_by(97) {
                for z in (-3000..3000).step_by(89) {
                    let expected = block_offset(name, x, z)
                        .map(|blocks| (blocks as f32 * BLOCK_MODEL_UNITS).round() as i32);
                    assert_eq!(shift.at(x, z), expected, "{name} at {x} {z}");
                }
            }
        }
        assert_eq!(Shift::of("stone"), None);
    }

    #[test]
    fn a_state_tells_what_it_is_to_its_neighbours() {
        let reg = BlockRegistry::from_blocks_report(
            br#"{
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:cave_air": {"states": [{"id": 1, "default": true}]},
            "minecraft:stone": {"states": [{"id": 2, "default": true}]},
            "minecraft:oak_leaves": {"states": [
                {"id": 3, "default": true, "properties": {"waterlogged": "false"}},
                {"id": 4, "properties": {"waterlogged": "true"}}]},
            "minecraft:lava": {"states": [
                {"id": 5, "default": true, "properties": {"level": "0"}},
                {"id": 6, "properties": {"level": "3"}},
                {"id": 7, "properties": {"level": "9"}}]},
            "minecraft:barrier": {"states": [{"id": 8, "default": true}]}
        }"#,
        )
        .unwrap();
        let assets = sample_assets();
        let set = ModelSetV774::build(&reg, &mut |p| assets.get(p).cloned());
        let bits = |state| set.look(state).cell;
        assert_eq!((bits(0), bits(1)), (0, 0));
        let cube = cell::OCCLUDES | cell::SHADES | cell::DRAWN | cell::ENCLOSED | cell::NOT_AIR;
        assert_eq!(bits(2), cube);
        let leaves = cell::LEAVES | cell::SHADES | cell::DRAWN | cell::NOT_AIR;
        assert_eq!(bits(3), leaves | cell::ENCLOSED);
        assert_eq!(bits(4), leaves | cell::WATER);
        assert_eq!(
            bits(5),
            cell::LAVA | cell::DRAWN | cell::ENCLOSED | cell::NOT_AIR
        );
        assert_eq!((bits(8), bits(9)), (cell::NOT_AIR, cell::NOT_AIR));
        let amount = |state| set.fluid(state).map(|fluid| (fluid.lava, fluid.amount));
        assert_eq!(amount(3), None);
        assert_eq!(amount(4), Some((false, 8)));
        assert_eq!(amount(5), Some((true, 8)));
        assert_eq!(amount(6), Some((true, 5)));
        assert_eq!(amount(7), Some((true, 8)));
        assert!(set.water_model(4).is_some_and(|water| water.is_liquid));
        assert!(set.water_model(3).is_none() && set.water_model(5).is_none());
        assert!(set.emits(5) && !set.emits(2));
    }

    #[test]
    fn the_two_halves_of_a_stair_back_cover_its_side() {
        let half = |cull, bottom: f32| mako_assets::BakedQuad {
            positions: [
                [16.0, bottom, 0.0],
                [16.0, bottom, 16.0],
                [16.0, bottom + 8.0, 16.0],
                [16.0, bottom + 8.0, 0.0],
            ],
            uvs: [[0.0; 2]; 4],
            texture: String::new(),
            tint_index: -1,
            cull: Some(cull),
            shade: true,
            normal: cull,
        };
        let back = [half(Dir::East, 0.0), half(Dir::East, 8.0)];
        assert_eq!(covered_sides(&back), 1 << Dir::East.index());
        assert_eq!(covered_sides(&back[..1]), 0);
        assert_eq!(covered_sides(&[]), 0);
    }

    #[test]
    fn glass_wire_and_string_blend_and_other_clear_pixels_are_cut_out() {
        let report = br#"{
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:glass": {"states": [{"id": 1, "default": true}]},
            "minecraft:glass_pane": {"states": [{"id": 2, "default": true}]},
            "minecraft:redstone_wire": {"states": [{"id": 3, "default": true}]},
            "minecraft:tripwire": {"states": [{"id": 4, "default": true}]},
            "minecraft:red_stained_glass": {"states": [{"id": 5, "default": true}]},
            "minecraft:iron_bars": {"states": [{"id": 6, "default": true}]},
            "minecraft:rail": {"states": [{"id": 7, "default": true}]},
            "minecraft:cobweb": {"states": [{"id": 8, "default": true}]}
        }"#;
        let reg = BlockRegistry::from_blocks_report(report).unwrap();
        let mut assets = sample_assets();
        for id in 1..=8 {
            let name = reg.short_name(id).unwrap();
            assets.insert(
                format!("assets/minecraft/blockstates/{name}.json"),
                br#"{"variants": {"": {"model": "minecraft:block/oak_leaves"}}}"#.to_vec(),
            );
        }
        let set = ModelSetV774::build(&reg, &mut |p| assets.get(p).cloned());
        for id in 1..=8 {
            let pass = if id < 6 {
                PASS_TRANSLUCENT
            } else {
                PASS_CUTOUT
            };
            assert_eq!(usize::from(set.model(id).unwrap().pass), pass, "{id}");
            assert_eq!(set.model(id).unwrap().is_blended(), id < 6, "{id}");
        }
    }

    #[test]
    fn bakes_cube_stairs_multipart_leaves_and_water() {
        let reg = BlockRegistry::from_blocks_report(SAMPLE_REPORT).unwrap();
        let assets = sample_assets();
        let set = ModelSetV774::build(&reg, &mut |p| assets.get(p).cloned());

        let parallel = ModelSetV774::build_parallel(&reg, || |p: &str| assets.get(p).cloned());
        assert_eq!(format!("{set:?}"), format!("{parallel:?}"));

        assert!(set.model(0).is_none());

        let stone = set.model(1).unwrap();
        assert!(stone.occludes);
        assert_eq!(stone.pass, PASS_OPAQUE as u8);
        assert_eq!(set.quads(stone).len(), 6);

        let stairs = set.model(2).unwrap();
        assert!(!stairs.occludes);
        assert_eq!(stairs.pass, PASS_OPAQUE as u8);
        assert_eq!(set.quads(stairs).len(), 1);

        let fence = set.model(3).unwrap();
        assert!(!fence.occludes);
        assert_eq!(set.quads(fence).len(), 2);

        let leaves = set.model(4).unwrap();
        assert!(!leaves.occludes);
        assert!(leaves.is_leaves);
        assert_eq!(leaves.pass, PASS_CUTOUT as u8);
        assert_eq!(leaves.tint_kind, TintKind::Foliage);

        let water = set.model(5).unwrap();
        assert!(!water.occludes);
        assert!(water.is_liquid);
        assert!(water.is_translucent);
        assert_eq!(water.pass, PASS_TRANSLUCENT as u8);
        assert_eq!(water.tint_kind, TintKind::Water);
        assert_eq!(set.quads(water).len(), 7);
    }

    #[test]
    fn boxes_and_faces_come_from_the_baked_elements() {
        let reg = BlockRegistry::from_blocks_report(
            br#"{
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:stone": {"states": [{"id": 1, "default": true}]},
            "minecraft:oak_stairs": {"states": [{"id": 2, "default": true}]},
            "minecraft:dandelion": {"states": [{"id": 3, "default": true}]},
            "minecraft:water": {"states": [{"id": 4, "default": true, "properties": {"level": "0"}}]}
        }"#,
        )
        .unwrap();
        let mut assets = sample_assets();
        let mut put = |k: &str, v: &str| {
            assets.insert(k.to_string(), v.as_bytes().to_vec());
        };
        put(
            "assets/minecraft/blockstates/oak_stairs.json",
            r#"{"variants": {"": {"model": "minecraft:block/two_boxes"}}}"#,
        );
        put(
            "assets/minecraft/models/block/two_boxes.json",
            r##"{"textures": {"t": "minecraft:block/oak_planks"}, "elements": [
                {"from": [0, 0, 0], "to": [16, 8, 16], "faces": {"up": {"texture": "#t"}}},
                {"from": [8, 8, 0], "to": [16, 16, 16], "faces": {"up": {"texture": "#t"}}}
            ]}"##,
        );
        put(
            "assets/minecraft/blockstates/dandelion.json",
            r#"{"variants": {"": {"model": "minecraft:block/cross"}}}"#,
        );
        put(
            "assets/minecraft/models/block/cross.json",
            r##"{"textures": {"t": "minecraft:block/dandelion"}, "elements": [
                {"from": [0.8, 0, 8], "to": [15.2, 16, 8],
                 "rotation": {"origin": [8, 8, 8], "axis": "y", "angle": 45},
                 "faces": {"north": {"texture": "#t"}, "south": {"texture": "#t"}}}
            ]}"##,
        );
        let set = ModelSetV774::build(&reg, &mut |p| assets.get(p).cloned());

        let stone = set.model(1).unwrap();
        assert_eq!(set.boxes(stone), [[[0.0; 3], [1.0; 3]]]);

        let stairs = set.model(2).unwrap();
        assert_eq!(
            set.boxes(stairs),
            [
                [[0.0, 0.0, 0.0], [1.0, 0.5, 1.0]],
                [[0.5, 0.5, 0.0], [1.0, 1.0, 1.0]]
            ]
        );
        let top = set.faces(stairs).next().unwrap();
        assert!(top.iter().all(|corner| corner[1] == 0.5));

        let flower = set.model(3).unwrap();
        let [[min_x, min_y, _], [max_x, max_y, _]] = set.boxes(flower)[0];
        assert!(min_x > 0.1 && max_x < 0.9 && min_x < 0.3);
        assert_eq!((min_y, max_y), (0.0, 1.0));

        assert!(set.boxes(set.model(4).unwrap()).is_empty());
    }

    #[test]
    fn a_solid_block_with_an_overlay_is_drawn_with_alpha_testing() {
        let reg = BlockRegistry::from_blocks_report(
            br#"{
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:grass_block": {"states": [{"id": 1, "default": true}]}
        }"#,
        )
        .unwrap();
        let mut assets = sample_assets();
        assets.insert(
            "assets/minecraft/blockstates/grass_block.json".into(),
            br#"{"variants": {"": {"model": "minecraft:block/grass_block"}}}"#.to_vec(),
        );
        assets.insert(
            "assets/minecraft/models/block/grass_block.json".into(),
            br##"{"textures": {"side": "minecraft:block/grass_block_side", "overlay": "minecraft:block/grass_block_side_overlay"},
                "elements": [
                    {"from": [0, 0, 0], "to": [16, 16, 16], "faces": {"north": {"texture": "#side", "cullface": "north"}}},
                    {"from": [0, 0, 0], "to": [16, 16, 16], "faces": {"north": {"texture": "#overlay", "tintindex": 0, "cullface": "north"}}}
                ]}"##
                .to_vec(),
        );
        let set = ModelSetV774::build(&reg, &mut |p| assets.get(p).cloned());
        let grass = set.model(1).unwrap();
        assert_eq!(grass.pass, PASS_CUTOUT as u8);
        assert_eq!(set.quads(grass).len(), 2);
    }

    #[test]
    fn chests_and_beds_are_built_in_code_without_any_model_file() {
        let reg = BlockRegistry::from_blocks_report(
            br#"{
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:chest": {"states": [
                {"id": 1, "default": true, "properties": {"facing": "north"}},
                {"id": 2, "properties": {"facing": "east"}}]},
            "minecraft:red_bed": {"states": [
                {"id": 3, "default": true, "properties": {"part": "foot"}},
                {"id": 4, "properties": {"part": "head"}}]}
        }"#,
        )
        .unwrap();
        let set = ModelSetV774::build(&reg, &mut |_| None);
        for state in 1..=4 {
            let model = set.model(state).unwrap_or_else(|| panic!("state {state}"));
            let pass = if state < 3 { PASS_CUTOUT } else { PASS_OPAQUE };
            assert_eq!(model.pass, pass as u8, "{state}");
            assert!(!model.occludes);
            assert!(!set.boxes(model).is_empty(), "{state} has an outline");
        }
        let chest = set.model(1).unwrap();
        assert_eq!(set.quads(chest).len(), 18);
        // A bed half has both ends, also the one toward the other half (run 52210774408).
        assert_eq!(set.quads(set.model(3).unwrap()).len(), 18);
        let first = |state| set.quads(set.model(state).unwrap()).next().unwrap();
        assert_ne!(
            first(1).corners,
            first(2).corners,
            "the facing turns the chest"
        );
        let names = set.textures();
        assert!(names.iter().any(|n| n == "entity/chest/normal"));
        assert!(names.iter().any(|n| n == "entity/bed/red"));
        assert_eq!(names[usize::from(first(1).tile)], "entity/chest/normal");
        let top = set.quads(chest).find(|q| q.normal == 0).unwrap();
        assert!(top.uvs.iter().all(|uv| uv[0] <= 64 && uv[1] <= 64));
    }

    #[test]
    fn tile_table_swaps_leaves_in_fast_mode() {
        let reg = BlockRegistry::from_blocks_report(SAMPLE_REPORT).unwrap();
        let assets = sample_assets();
        let set = ModelSetV774::build(&reg, &mut |p| assets.get(p).cloned());

        let img = |v: u8| Image {
            width: 2,
            height: 2,
            rgba: vec![v; 16],
        };
        let mut leaf = img(50);
        leaf.rgba[3] = 0;
        let atlas = pack_atlas(vec![
            ("stone".to_string(), img(10)),
            ("oak_planks".to_string(), img(20)),
            ("oak_leaves".to_string(), leaf),
        ])
        .unwrap();

        let leaf_tile = set
            .textures()
            .iter()
            .position(|t| t == "oak_leaves")
            .unwrap();
        let fancy = set.tile_table(&atlas, true);
        let fast = set.tile_table(&atlas, false);
        let r_cut = atlas.tiles["oak_leaves"];
        let r_opq = atlas.tiles["oak_leaves_opaque"];
        assert_eq!(fancy[leaf_tile], [r_cut.u0, r_cut.v0, r_cut.u1, r_cut.v1]);
        assert_eq!(fast[leaf_tile], [r_opq.u0, r_opq.v0, r_opq.u1, r_opq.v1]);
    }
}
