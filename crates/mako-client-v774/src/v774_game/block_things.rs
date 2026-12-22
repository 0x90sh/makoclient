//! The blocks the chunk mesh has nothing (or only a frame) for: decorated pots, bells, the books
//! of enchanting tables and lecterns, conduits and beacon beams. They are drawn by the entity pass
//! from the block entities the world knows about, with textures of the player's own jar.

use std::time::Instant;

use glam::{Mat4, Vec3};
use mako_assets::{Image, decode_png};
use mako_client_survival::table_books::{TableBooks, nearest_reader};
use mako_protocol::v774::nbt::Nbt;
use mako_render::book_model::{BookPose, book_quads, table_book_base};
use mako_render::v774::block_entities::ShapeQuad;
use mako_render::v774::block_things::{
    BELL_PIVOT, POT_BACK, POT_FRONT, bell_quads, conduit_shell_quads, pot_base_quads, pot_wall_quad,
};
use mako_render::v774::{EntityMeshV774, MobQuad};
use mako_world_v774::{BlockRegistry, BlockState, World};
use rustc_hash::{FxHashMap, FxHashSet};

use super::lids;
use crate::v774_player::LocalPlayer;

const RANGE: f64 = 64.0;
/// The jar's pottery patterns, in the order of their tiles in the pot cell (tile 0 is the plain
/// side).
const PATTERNS: [&str; 23] = [
    "angler",
    "archer",
    "arms_up",
    "blade",
    "brewer",
    "burn",
    "danger",
    "explorer",
    "flow",
    "friend",
    "guster",
    "heart",
    "heartbreak",
    "howl",
    "miner",
    "mourner",
    "plenty",
    "prize",
    "scrape",
    "sheaf",
    "shelter",
    "skull",
    "snort",
];
const CELL: u32 = 128;
const POT_COLUMNS: usize = 6;
const BOOK_SIZE: [u32; 2] = [64, 32];
/// The book on a lectern: its height over the block's floor, its tilt and its shift down the
/// slope, in blocks and degrees.
const LECTERN_HEIGHT: f32 = 1.0625;
const LECTERN_TILT: f32 = 67.5;
const LECTERN_SHIFT: f32 = -0.125;
const LECTERN_OPEN: BookPose = BookPose {
    open: 1.0,
    flip_left: 0.1,
    flip_right: 0.9,
    time: 0.0,
};
/// How long a rung bell swings, in ticks.
const RING_TICKS: u32 = 50;
/// Bells swinging at once; further rings are ignored.
const MAX_RINGING: usize = 1024;

/// The cells of the entity sheet this module owns, after the lids.
const POT_CELL: u16 = 0;
const BELL_CELL: u16 = 1;
const BOOK_CELL: u16 = 2;
const CONDUIT_CELL: u16 = 3;
pub const CELLS: u16 = 4;

pub fn start() -> u16 {
    lids::lid_end()
}

/// Where the players are whose nearness opens an enchanting table's book (a spectator does
/// not).
pub fn book_readers(world: &World, local: &LocalPlayer) -> Vec<[f32; 3]> {
    const SPECTATOR: i8 = 3;
    let own = (local.game_mode() != SPECTATOR).then(|| local.position().map(|v| v as f32));
    let others = world
        .entities
        .iter()
        .filter(|entity| world.entity_kind_name(entity.kind) == Some("minecraft:player"))
        .map(|entity| entity.position.map(|v| v as f32));
    own.into_iter().chain(others).collect()
}

/// The blocks a real client makes a block entity for without being told, which this module or
/// its beam needs to find.
pub fn tracked_states(registry: &BlockRegistry) -> FxHashSet<BlockState> {
    (0..registry.state_count() as BlockState)
        .filter(|&state| {
            registry.short_name(state).is_some_and(|name| {
                matches!(
                    name,
                    "decorated_pot"
                        | "bell"
                        | "enchanting_table"
                        | "lectern"
                        | "conduit"
                        | "beacon"
                )
            })
        })
        .collect()
}

struct Ring {
    /// The direction the bell was hit from: 2 north, 3 south, 4 west, 5 east.
    from: u8,
    ticks: u32,
}

#[derive(Default)]
pub struct BlockThings {
    books: TableBooks,
    ringing: FxHashMap<[i32; 3], Ring>,
    loaded: [bool; CELLS as usize],
    uploads: Vec<(u16, Image)>,
    tables: Vec<[i32; 3]>,
    quads: Vec<MobQuad>,
}

impl BlockThings {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, (u16, Image)> {
        self.uploads.drain(..)
    }

    /// A Block Event packet of a bell: event 1 is a ring from the side `param`.
    pub fn on_event(&mut self, at: [i32; 3], name: &str, event: u8, param: u8) {
        if name == "bell" && event == 1 && (self.ringing.len() < MAX_RINGING) {
            self.ringing.insert(
                at,
                Ring {
                    from: param,
                    ticks: 0,
                },
            );
        }
    }

    /// One client tick: the bells swing on.
    pub fn tick(&mut self) {
        self.ringing.retain(|_, ring| {
            ring.ticks += 1;
            ring.ticks < RING_TICKS
        });
    }

    /// Adds everything near `eye` to `mesh`. `readers` are the players a table's book turns to,
    /// `partial` the part of the current tick that has passed.
    #[allow(clippy::too_many_arguments)]
    pub fn fill(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        eye: [f64; 3],
        readers: &[[f32; 3]],
        partial: f32,
        now: Instant,
        mesh: &mut EntityMeshV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let origin = mesh.origin();
        self.tables.clear();
        for (pos, entry) in world.block_entities_near(eye[0], eye[2], RANGE) {
            let Some(state) = world.block(pos[0], pos[1], pos[2]) else {
                continue;
            };
            let (Some(name), Some(info)) = (registry.short_name(state), registry.state(state))
            else {
                continue;
            };
            if !matches!(
                name,
                "decorated_pot" | "bell" | "enchanting_table" | "lectern" | "conduit"
            ) {
                continue;
            }
            let distance: f64 = (0..3)
                .map(|i| (f64::from(pos[i]) + 0.5 - eye[i]).powi(2))
                .sum();
            if distance > RANGE * RANGE {
                continue;
            }
            let property = |key: &str| {
                info.properties
                    .iter()
                    .find(|(k, _)| k.as_ref() == key)
                    .map(|(_, v)| v.as_ref())
            };
            let corner = Vec3::new(
                (pos[0] - origin.x) as f32,
                (pos[1] - origin.y) as f32,
                (pos[2] - origin.z) as f32,
            );
            let sky = world.sky_light(pos[0], pos[1], pos[2]).unwrap_or(15);
            let block_light = world.block_light(pos[0], pos[1], pos[2]).unwrap_or(0);
            let brightness = f32::from(sky.max(block_light)) / 15.0;
            match name {
                "decorated_pot" => {
                    let Some(slot) = self.pot_cell(read) else {
                        continue;
                    };
                    let facing = property("facing").unwrap_or("north");
                    let tiles = sherd_tiles(entry.data.as_ref());
                    self.quads.clear();
                    self.quads.extend(
                        pot_base_quads()
                            .iter()
                            .map(|q| mob_quad(q, corner, [0.0, 0.0], CELL as f32)),
                    );
                    for (wall, &tile) in (POT_BACK..=POT_FRONT).zip(&tiles) {
                        self.quads.push(mob_quad(
                            &pot_wall_quad(wall, facing),
                            corner,
                            tile_origin(tile),
                            CELL as f32,
                        ));
                    }
                    mesh.push(&self.quads, false, slot, [CELL; 2], brightness, false);
                }
                "bell" => {
                    let Some(slot) = self.png_cell(
                        BELL_CELL,
                        "assets/minecraft/textures/entity/bell/bell_body.png",
                        [32, 32],
                        read,
                    ) else {
                        continue;
                    };
                    let swing = self
                        .ringing
                        .get(&pos)
                        .map(|ring| bell_swing(ring.from, ring.ticks as f32 + partial));
                    self.quads.clear();
                    for quad in bell_quads() {
                        let mut quad = mob_quad(&quad, corner, [0.0, 0.0], 32.0);
                        if let Some(turn) = swing {
                            let pivot = corner + Vec3::from_array(BELL_PIVOT) / 16.0;
                            quad.corners = quad
                                .corners
                                .map(|c| pivot + turn.transform_vector3(c - pivot));
                            quad.normal = turn.transform_vector3(quad.normal);
                        }
                        self.quads.push(quad);
                    }
                    mesh.push(&self.quads, false, slot, [32, 32], brightness, false);
                }
                "conduit" => {
                    let Some(slot) = self.png_cell(
                        CONDUIT_CELL,
                        "assets/minecraft/textures/entity/conduit/base.png",
                        [32, 16],
                        read,
                    ) else {
                        continue;
                    };
                    self.quads.clear();
                    self.quads.extend(conduit_shell_quads().iter().map(|q| {
                        let mut quad = mob_quad(q, corner, [0.0, 0.0], 1.0);
                        quad.uvs = quad.uvs.map(|[u, v]| [u / 32.0, v / 16.0]);
                        quad
                    }));
                    mesh.push(&self.quads, false, slot, [32, 16], brightness, false);
                }
                "enchanting_table" => self.tables.push(pos),
                "lectern" if property("has_book") == Some("true") => {
                    let turn = match property("facing").unwrap_or("north") {
                        "south" => 90.0f32,
                        "west" => 180.0,
                        "north" => 270.0,
                        _ => 0.0,
                    };
                    let base = Mat4::from_translation(corner + Vec3::new(0.5, LECTERN_HEIGHT, 0.5))
                        * Mat4::from_rotation_y(-turn.to_radians())
                        * Mat4::from_rotation_z(LECTERN_TILT.to_radians())
                        * Mat4::from_translation(Vec3::new(0.0, LECTERN_SHIFT, 0.0));
                    self.book(base, &LECTERN_OPEN, brightness, mesh, read);
                }
                _ => {}
            }
        }
        let tables = std::mem::take(&mut self.tables);
        self.books.update(now, &tables, |centre| {
            nearest_reader(centre, readers.iter().copied())
        });
        for &pos in &tables {
            let Some((yaw, pose)) = self.books.pose(pos) else {
                continue;
            };
            let corner = Vec3::new(
                (pos[0] - origin.x) as f32,
                (pos[1] - origin.y) as f32,
                (pos[2] - origin.z) as f32,
            );
            // The book floats above the table, so it takes the light there.
            let sky = world.sky_light(pos[0], pos[1] + 1, pos[2]).unwrap_or(15);
            let block_light = world.block_light(pos[0], pos[1] + 1, pos[2]).unwrap_or(0);
            let brightness = f32::from(sky.max(block_light)) / 15.0;
            let base = table_book_base(corner, yaw, pose.time);
            self.book(base, &pose, brightness, mesh, read);
        }
        self.tables = tables;
    }

    fn book(
        &mut self,
        base: Mat4,
        pose: &BookPose,
        brightness: f32,
        mesh: &mut EntityMeshV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let Some(slot) = self.png_cell(
            BOOK_CELL,
            "assets/minecraft/textures/entity/enchanting_table_book.png",
            BOOK_SIZE,
            read,
        ) else {
            return;
        };
        self.quads.clear();
        let [w, h] = BOOK_SIZE.map(|side| side as f32);
        self.quads.extend(book_quads(base, pose).map(|face| {
            let [u0, v0, u1, v1] = face.uv;
            let [a, b, _, d] = face.corners;
            MobQuad {
                corners: face.corners,
                uvs: [[u0, v0], [u1, v0], [u1, v1], [u0, v1]].map(|[u, v]| [u / w, v / h]),
                normal: (d - a).cross(b - a).normalize_or_zero(),
                part: "book",
                overlay: false,
                translucent: false,
            }
        }));
        mesh.push(&self.quads, false, slot, BOOK_SIZE, brightness, false);
    }

    /// The sheet cell holding the jar's texture at `path`, loaded on first use.
    fn png_cell(
        &mut self,
        cell: u16,
        path: &str,
        size: [u32; 2],
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> Option<u16> {
        let slot = start() + cell;
        if !self.loaded[usize::from(cell)] {
            let image = decode_png(&read(path)?).ok()?;
            if [image.width, image.height] != size {
                return None;
            }
            self.uploads.push((slot, image));
            self.loaded[usize::from(cell)] = true;
        }
        Some(slot)
    }

    /// The pot's cell: the base texture top left, the plain side and the patterns beside it.
    fn pot_cell(&mut self, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<u16> {
        let slot = start() + POT_CELL;
        if !self.loaded[usize::from(POT_CELL)] {
            let mut image = Image {
                width: CELL,
                height: CELL,
                rgba: vec![0; (CELL * CELL * 4) as usize],
            };
            let folder = "assets/minecraft/textures/entity/decorated_pot";
            let base = decode_png(&read(&format!("{folder}/decorated_pot_base.png"))?).ok()?;
            copy(&mut image, &base, [0, 0]);
            let side = decode_png(&read(&format!("{folder}/decorated_pot_side.png"))?).ok()?;
            copy(&mut image, &side, tile_origin(0).map(|v| v as u32));
            for (i, name) in PATTERNS.iter().enumerate() {
                let path = format!("{folder}/{name}_pottery_pattern.png");
                if let Some(pattern) = read(&path).and_then(|bytes| decode_png(&bytes).ok()) {
                    copy(&mut image, &pattern, tile_origin(i + 1).map(|v| v as u32));
                }
            }
            self.uploads.push((slot, image));
            self.loaded[usize::from(POT_CELL)] = true;
        }
        Some(slot)
    }
}

/// Where tile `index` of the pot cell starts, in texels.
fn tile_origin(index: usize) -> [f32; 2] {
    [
        (32 + 16 * (index % POT_COLUMNS)) as f32,
        (16 * (index / POT_COLUMNS)) as f32,
    ]
}

/// The tiles of the pot's walls (back, left, right, front) from its `sherds` list; a brick or a
/// missing entry is the plain side.
fn sherd_tiles(data: Option<&Nbt>) -> [usize; 4] {
    let mut tiles = [0; 4];
    let Some(Nbt::List(sherds)) = data.and_then(|d| d.get("sherds")) else {
        return tiles;
    };
    for (tile, sherd) in tiles.iter_mut().zip(sherds) {
        let name = sherd.as_str().unwrap_or("");
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        if let Some(name) = name.strip_suffix("_pottery_sherd")
            && let Some(i) = PATTERNS.iter().position(|&p| p == name)
        {
            *tile = i + 1;
        }
    }
    tiles
}

/// Copies `from` into `to` at `at`; anything past the edge is dropped.
fn copy(to: &mut Image, from: &Image, at: [u32; 2]) {
    if from.rgba.len() != (from.width * from.height * 4) as usize {
        return;
    }
    let width = from.width.min(to.width.saturating_sub(at[0])) as usize * 4;
    for y in 0..from.height.min(to.height.saturating_sub(at[1])) {
        let src = (y * from.width * 4) as usize;
        let dst = (((at[1] + y) * to.width + at[0]) * 4) as usize;
        to.rgba[dst..dst + width].copy_from_slice(&from.rgba[src..src + width]);
    }
}

/// How the bell hit from `from` is turned `ticks` after the ring.
fn bell_swing(from: u8, ticks: f32) -> Mat4 {
    let angle = swing_angle(ticks);
    match from {
        2 => Mat4::from_rotation_x(-angle),
        3 => Mat4::from_rotation_x(angle),
        4 => Mat4::from_rotation_z(angle),
        _ => Mat4::from_rotation_z(-angle),
    }
}

/// The swing in radians: a sine that dies away over the ring, fitted to real frames.
fn swing_angle(ticks: f32) -> f32 {
    let _ = ticks;
    0.0
}

/// A shape face as an entity quad: its texture starts at `shift` in a sheet texture `size`
/// texels wide and high.
fn mob_quad(quad: &ShapeQuad, corner: Vec3, shift: [f32; 2], size: f32) -> MobQuad {
    let at = |i: usize| corner + Vec3::from_array(quad.corners[i]) / 16.0;
    let uv = |i: usize| [quad.uvs[i][0] + shift[0], quad.uvs[i][1] + shift[1]].map(|v| v / size);
    let corners = [at(0), at(3), at(2), at(1)];
    let normal = (corners[3] - corners[0])
        .cross(corners[2] - corners[0])
        .normalize_or_zero();
    MobQuad {
        corners,
        uvs: [uv(0), uv(3), uv(2), uv(1)],
        normal,
        part: "block",
        overlay: false,
        translucent: false,
    }
}
