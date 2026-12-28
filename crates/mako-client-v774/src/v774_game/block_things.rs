//! The blocks the chunk mesh has nothing (or only a frame) for: decorated pots, bells, the books
//! of enchanting tables and lecterns, conduits and beacon beams. They are drawn by the entity pass
//! from the block entities the world knows about, with textures of the player's own jar.

use std::time::Instant;

use glam::{Mat4, Vec3};
use mako_assets::Image;
use mako_client_survival::table_books::{TableBooks, nearest_reader};
use mako_protocol::v774::nbt::Nbt;
use mako_render::book_model::{BookPose, book_quads, table_book_base};
use mako_render::v774::block_entities::{DYE_CLOTH, DYE_NAMES, ShapeQuad, banner_of};
use mako_render::v774::block_things::{
    BELL_PIVOT, POT_FACING, POT_OPPOSITE, bell_quads, conduit_shell_quads, pot_base_quads,
    pot_wall_quad,
};
use mako_render::v774::{EntityMeshV774, MobQuad, golem_statue};
use mako_world_v774::{BlockRegistry, BlockRenderClass, BlockState, World};
use rustc_hash::{FxHashMap, FxHashSet};

use super::conduits::{Conduits, View};
use super::entities::fine_cells::FineCell;
use super::near::{Kind, NearBlocks};
use super::picture;
use super::sheet::Area;
use crate::v774_player::LocalPlayer;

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
const POT_BASE: [u32; 2] = [32, 32];
const POT_SIDE: [u32; 2] = [16, 16];
const BOOK_SIZE: [u32; 2] = [64, 32];
/// The book on a lectern: its height over the block's floor, its tilt and its shift down the
/// slope, in blocks and degrees.
const LECTERN_HEIGHT: f32 = 1.0625;
const LECTERN_TILT: f32 = 67.5;
const LECTERN_SHIFT: f32 = -0.125;
const LECTERN_OPEN: BookPose = BookPose {
    open: 1.2,
    flip_left: 0.1,
    flip_right: 0.9,
    time: 0.0,
};
/// How long a rung bell swings, in ticks.
const RING_TICKS: u32 = 50;
const SWING_PERIOD: f32 = 19.5;
const SWING_DAMPING: f32 = 5.3;
const SWING_GROWTH: f32 = 0.336;
/// Bells swinging at once; further rings are ignored.
const MAX_RINGING: usize = 1024;

/// The cells of the entity sheet this module owns, after the lids.
const POT_CELL: u16 = 0;
const BELL_CELL: u16 = 1;
const BOOK_CELL: u16 = 2;
const CONDUIT_CELL: u16 = 3;
const BEAM_CELL: u16 = 4;
const GATEWAY_BEAM_CELL: u16 = 5;
const STATUE_CELL: u16 = 6;
pub const CELLS: u16 = 7;
/// The beam texture is 16 by 16 and stacked this many times down two sheet cells.
const BEAM_STACK: u32 = 16;
/// The corners of the turning core from its middle, and half the side of the still shell
/// around it.
const BEAM_CORE: f32 = 0.2;
const BEAM_SHELL: f32 = 0.25;
const BEAM_SHELL_ALPHA: f32 = 0.125;
/// Degrees the core of a beam turns in a tick, its turn at world age zero, and the repeats its texture
/// moves down in a tick. One repeat of a full beam's texture is two corner radii of the core high. All
/// fitted to one frame per tick, of gateways and of beacons (`1.21.11-shots-beacon-beam`, runs
/// 52112249100 and 52113128613).
const BEAM_SPIN: f64 = -2.25;
const BEAM_PHASE: f64 = 45.0;
const BEAM_SCROLL: f64 = 0.2;
/// The beam of a gateway, fitted to one frame per tick (`1.21.11-shots-gateway-beam`, run 52106562422,
/// and `1.21.11-dimension-endsky`, run 52107836200): ticks it lasts after the gateway appeared and after
/// something went through it.
const GATEWAY_SPAWN: i64 = 200;
const GATEWAY_COOLDOWN: i64 = 40;
/// How far it reaches up and down in the middle of the cooldown, in blocks. A new gateway's reaches as
/// far as the world is high: 256 in the End, 320 in the overworld.
const GATEWAY_COOLDOWN_REACH: f64 = 50.0;
const GATEWAY_CORE: f32 = 0.15;
const GATEWAY_SHELL: f32 = 0.175;
/// Gateways whose age is counted, and beams of theirs drawn at once; further ones have none.
const MAX_GATEWAYS: usize = 1024;
const MAX_GATEWAY_BEAMS: usize = 64;
/// The blocks of a beacon's pyramid.
const PYRAMID: [&str; 5] = [
    "iron_block",
    "gold_block",
    "diamond_block",
    "emerald_block",
    "netherite_block",
];

pub fn start() -> u16 {
    Area::BlockThings.start()
}

/// Where the players are whose nearness opens an enchanting table's book (a spectator does
/// not).
fn book_readers(world: &World, local: &LocalPlayer) -> Vec<[f32; 3]> {
    const SPECTATOR: i8 = 3;
    let own = (local.game_mode() != SPECTATOR).then(|| local.position().map(|v| v as f32));
    let others = world
        .entities
        .iter()
        .filter(|entity| world.entity_kind_name(entity.kind) == Some("minecraft:player"))
        .map(|entity| entity.position.map(|v| v as f32));
    own.into_iter().chain(others).collect()
}

/// Whether this module draws the block from up close (beacons and gateways show from afar).
pub fn is_drawn(short_name: &str) -> bool {
    statue_age(short_name).is_some()
        || matches!(
            short_name,
            "decorated_pot" | "bell" | "enchanting_table" | "lectern" | "conduit" | "end_portal"
        )
}

/// The blocks a real client makes a block entity for without being told, which this module, its
/// beam, the heads or the banners need to find.
pub fn tracked_states(registry: &BlockRegistry) -> FxHashSet<BlockState> {
    (0..registry.state_count() as BlockState)
        .filter(|&state| {
            registry.short_name(state).is_some_and(|name| {
                is_drawn(name)
                    || banner_of(name).is_some()
                    || matches!(
                        name,
                        "beacon"
                            | "end_gateway"
                            | "player_head"
                            | "player_wall_head"
                            | "dragon_head"
                            | "dragon_wall_head"
                    )
            })
        })
        .collect()
}

/// The ages of copper by the prefix of their names.
const STATUE_AGES: [&str; 4] = ["", "exposed_", "weathered_", "oxidized_"];

/// Which age a copper golem statue has; `None` for other blocks. Waxed ones look the same.
fn statue_age(name: &str) -> Option<usize> {
    let age = name
        .strip_suffix("copper_golem_statue")?
        .trim_start_matches("waxed_");
    STATUE_AGES.iter().position(|prefix| *prefix == age)
}

struct Ring {
    /// The direction the bell was hit from: 2 north, 3 south, 4 west, 5 east.
    from: u8,
    ticks: u32,
}

/// What the client counts for a gateway: the ticks since it appeared and what is left of its cooldown.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Gateway {
    age: i64,
    cooldown: i64,
    /// The age the server last sent.
    sent: Option<i64>,
}

impl Gateway {
    fn tick(&mut self) {
        self.age = self.age.saturating_add(1);
        self.cooldown = (self.cooldown - 1).max(0);
    }

    /// The beam `partial` of a tick later, in a world whose highest block lies under `top`: its reach up
    /// and down in blocks, how much of its length that is, and its dye.
    fn beam(self, partial: f32, top: i32) -> Option<(i32, f64, &'static str)> {
        let (ticks, lasts, reach, dye) = if (0..GATEWAY_SPAWN).contains(&self.age) {
            (self.age, GATEWAY_SPAWN, f64::from(top), "magenta")
        } else if self.cooldown > 0 {
            let ticks = GATEWAY_COOLDOWN - self.cooldown;
            (ticks, GATEWAY_COOLDOWN, GATEWAY_COOLDOWN_REACH, "purple")
        } else {
            return None;
        };
        let part = (ticks as f64 + f64::from(partial)) / lasts as f64;
        let swell = (part.clamp(0.0, 1.0) * std::f64::consts::PI).sin();
        let blocks = (reach * swell).floor() as i32;
        (blocks > 0).then_some((blocks, swell, dye))
    }
}

/// The faces of what is drawn at a block, from the block's corner.
type BlockFaces = ([i32; 3], Vec<[[f32; 3]; 4]>);

/// What became of the picture of a cell since the packs last changed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Filled {
    #[default]
    NotTried,
    Yes,
    /// A server's pack may bring what is no picture. Asking again in every frame would read it
    /// from the pack every time.
    Unreadable,
}

#[derive(Default)]
pub struct BlockThings {
    books: TableBooks,
    ringing: FxHashMap<[i32; 3], Ring>,
    gateways: FxHashMap<[i32; 3], Gateway>,
    cells: [Filled; CELLS as usize],
    uploads: Vec<picture::Upload>,
    tables: Vec<[i32; 3]>,
    quads: Vec<MobQuad>,
    conduits: Conduits,
    book_faces: Vec<BlockFaces>,
}

impl BlockThings {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The resource packs have changed: all pictures are read again.
    pub fn forget_pictures(&mut self) {
        self.cells = Default::default();
        self.uploads.clear();
        self.conduits.forget_pictures();
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, picture::Upload> {
        self.uploads.drain(..)
    }

    /// A Block Event packet: event 1 of a bell is a ring from the side `param`, and of a gateway its
    /// cooldown after something went through.
    pub fn on_event(&mut self, at: [i32; 3], name: &str, event: u8, param: u8) {
        if name == "end_gateway"
            && event == 1
            && let Some(gateway) = self.gateways.get_mut(&at)
        {
            gateway.cooldown = GATEWAY_COOLDOWN;
        }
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

    /// One client tick: the bells swing on, the gateways grow older and the conduits look around.
    pub fn tick(&mut self, world: &World, registry: &BlockRegistry) {
        self.gateways.values_mut().for_each(Gateway::tick);
        self.conduits.tick(world, registry);
        self.ringing.retain(|_, ring| {
            ring.ticks += 1;
            ring.ticks < RING_TICKS
        });
    }

    /// Adds everything of `near` to `mesh`; `partial` is the part of the current tick that has
    /// passed.
    #[allow(clippy::too_many_arguments)]
    pub fn fill(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        local: &LocalPlayer,
        view: &View,
        now: Instant,
        mesh: &mut EntityMeshV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let origin = mesh.origin();
        let partial = view.partial;
        self.tables.clear();
        for (pos, state) in near.of(Kind::Thing) {
            let (Some(name), Some(info)) = (registry.short_name(state), registry.state(state))
            else {
                continue;
            };
            let statue = statue_age(name);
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
            let light = [sky, block_light];
            // A copy of a finer picture goes to what is near first.
            mesh.set_near(corner.length_squared() as u32);
            if let Some(age) = statue {
                if let Some(slot) = self.statue_cell(read) {
                    let pose = property("copper_golem_pose").unwrap_or("standing");
                    let facing = property("facing").unwrap_or("north");
                    self.quads.clear();
                    golem_statue::quads(pose, facing, age, corner, &mut self.quads);
                    mesh.push_in_cell(&self.quads, slot, [CELL; 2], light);
                }
                continue;
            }
            match name {
                "decorated_pot" => {
                    let Some(slot) = self.pot_cell(read) else {
                        continue;
                    };
                    let facing = property("facing").unwrap_or("north");
                    let entry = world.block_entity(pos[0], pos[1], pos[2]);
                    let tiles = sherd_tiles(entry.and_then(|entry| entry.data.as_ref()));
                    self.quads.clear();
                    self.quads.extend(
                        pot_base_quads(facing)
                            .iter()
                            .map(|q| mob_quad(q, corner, [0.0, 0.0], CELL as f32)),
                    );
                    for (wall, &tile) in (POT_FACING..=POT_OPPOSITE).zip(&tiles) {
                        self.quads.push(mob_quad(
                            &pot_wall_quad(wall, facing),
                            corner,
                            tile_origin(tile),
                            CELL as f32,
                        ));
                    }
                    mesh.push_in_cell(&self.quads, slot, [CELL; 2], light);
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
                    mesh.push_in_cell(&self.quads, slot, [32, 32], light);
                }
                "conduit" => {
                    let (cell, uploads) = (start() + CONDUIT_CELL, &mut self.uploads);
                    let quads = &mut self.quads;
                    if self
                        .conduits
                        .draw(pos, corner, view, cell, light, quads, mesh, uploads, read)
                    {
                        self.cells[usize::from(CONDUIT_CELL)] = Filled::Yes;
                        continue;
                    }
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
                    mesh.push_in_cell(&self.quads, slot, [32, 16], light);
                }
                "enchanting_table" => self.tables.push(pos),
                "end_portal" => {
                    let eye = (view.eye - origin.as_dvec3()).as_vec3();
                    for corners in portal_faces(false, corner).filter(|face| faces(face, eye)) {
                        mesh.push_starfield(corners, false);
                    }
                }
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
                    self.book(base, &LECTERN_OPEN, light, mesh, read);
                }
                _ => {}
            }
        }
        self.beams(world, registry, near, view.game_ticks, mesh, read);
        self.gateways(world, registry, near, view.game_ticks, partial, mesh, read);
        let tables = std::mem::take(&mut self.tables);
        self.book_faces.clear();
        let readers = if tables.is_empty() {
            Vec::new()
        } else {
            book_readers(world, local)
        };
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
            let light = [sky, block_light];
            let base = table_book_base(corner, yaw, pose.time);
            self.book(base, &pose, light, mesh, read);
            // A crack lies on the floating book too (`1.21.11-shots-crack-others`); its faces
            // are wound for the outside, from the block's corner.
            let faces = book_quads(base, &pose).map(|face| {
                let [a, b, c, d] = face.corners;
                [a, d, c, b].map(|point| (point - corner).to_array())
            });
            self.book_faces.push((pos, faces.collect()));
        }
        self.tables = tables;
    }

    /// The faces of the book over the table at `pos` as last drawn, none for any other block.
    pub fn book_faces(&self, pos: [i32; 3]) -> &[[[f32; 3]; 4]] {
        self.book_faces
            .iter()
            .find(|(table, _)| *table == pos)
            .map_or(&[], |(_, faces)| faces)
    }

    /// The beams of the beacons of `near` that stand on a pyramid and see the sky.
    fn beams(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        game_ticks: f64,
        mesh: &mut EntityMeshV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let origin = mesh.origin();
        for (pos, _) in near.of(Kind::Beacon) {
            if !on_pyramid(world, registry, pos) {
                continue;
            }
            let segments = beam_segments(world, registry, pos);
            if segments.is_empty() {
                continue;
            }
            let Some(slot) = self.beam_cell(read) else {
                return;
            };
            for segment in segments {
                let column = Column {
                    middle: Vec3::new(
                        (pos[0] - origin.x) as f32 + 0.5,
                        (segment.from - origin.y) as f32,
                        (pos[2] - origin.z) as f32 + 0.5,
                    ),
                    height: f64::from(segment.to - segment.from),
                    core: BEAM_CORE,
                    shell: BEAM_SHELL,
                    stretch: 1.0,
                };
                column.draw(game_ticks, segment.color, slot, &mut self.quads, mesh);
            }
        }
    }

    /// The gateways of `near`, with a beam when they have just appeared or let something through.
    #[allow(clippy::too_many_arguments)]
    fn gateways(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        game_ticks: f64,
        partial: f32,
        mesh: &mut EntityMeshV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let is_gateway = |pos: [i32; 3]| {
            world
                .block(pos[0], pos[1], pos[2])
                .and_then(|state| registry.short_name(state))
                == Some("end_gateway")
        };
        let origin = mesh.origin();
        for (pos, _) in near.of(Kind::Gateway) {
            let corner = Vec3::new(
                (pos[0] - origin.x) as f32,
                (pos[1] - origin.y) as f32,
                (pos[2] - origin.z) as f32,
            );
            for corners in portal_faces(true, corner) {
                mesh.push_starfield(corners, true);
            }
            if self.gateways.len() >= MAX_GATEWAYS && !self.gateways.contains_key(&pos) {
                continue;
            }
            let gateway = self.gateways.entry(pos).or_default();
            let entry = world.block_entity(pos[0], pos[1], pos[2]);
            let data = entry.and_then(|entry| entry.data.as_ref());
            let sent = data.and_then(|data| data.get("Age"));
            let sent = sent.and_then(|age| match age {
                Nbt::Long(age) => Some(*age),
                _ => None,
            });
            if sent != gateway.sent {
                gateway.sent = sent;
                gateway.age = sent.unwrap_or(gateway.age);
            }
        }
        self.gateways.retain(|&pos, _| is_gateway(pos));
        let top = world.dimension.min_y + 16 * world.dimension.sections() as i32;
        let mut gateways = self.gateways.values();
        if gateways.all(|gateway| gateway.beam(partial, top).is_none()) {
            return;
        }
        let Some(slot) = self.beam_texture(GATEWAY_BEAM_CELL, "end_gateway_beam", read) else {
            return;
        };
        let gateways = self.gateways.iter();
        let beams = gateways.filter_map(|(&pos, gateway)| Some((pos, gateway.beam(partial, top)?)));
        for (pos, (reach, swell, dye)) in beams.take(MAX_GATEWAY_BEAMS) {
            let Some(color) = dye_color(dye) else {
                continue;
            };
            let column = Column {
                middle: Vec3::new(
                    (pos[0] - origin.x) as f32 + 0.5,
                    (pos[1] - reach - origin.y) as f32,
                    (pos[2] - origin.z) as f32 + 0.5,
                ),
                height: f64::from(2 * reach),
                core: GATEWAY_CORE,
                shell: GATEWAY_SHELL,
                stretch: swell,
            };
            column.draw(game_ticks, color, slot, &mut self.quads, mesh);
        }
    }

    /// The cell `cell`, filled with what `make` returns on first use. A cell that could not be
    /// filled is not tried again before the packs change.
    fn filled(
        &mut self,
        cell: u16,
        make: impl FnOnce() -> Option<(Image, Option<FineCell>)>,
    ) -> Option<u16> {
        let slot = start() + cell;
        let filled = &mut self.cells[usize::from(cell)];
        if *filled == Filled::NotTried {
            *filled = match make() {
                Some((image, fine)) => {
                    self.uploads.push((slot, image, fine));
                    Filled::Yes
                }
                None => Filled::Unreadable,
            };
        }
        (*filled == Filled::Yes).then_some(slot)
    }

    /// The golem's textures by age, each in a quarter of the cell.
    fn statue_cell(&mut self, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<u16> {
        self.filled(STATUE_CELL, || {
            let side = golem_statue::TEXTURE as usize * 4;
            let mut sheet = Image {
                width: CELL,
                height: CELL,
                rgba: vec![0; (CELL * CELL * 4) as usize],
            };
            for (age, name) in STATUE_AGES.iter().enumerate() {
                let path =
                    format!("assets/minecraft/textures/entity/copper_golem/{name}copper_golem.png");
                let image = picture::load(&path, [golem_statue::TEXTURE; 2], read)?;
                let [x, y] = golem_statue::texture_at(age);
                for (row, line) in image.rgba.chunks_exact(side).enumerate() {
                    let to = (((y as usize + row) * CELL as usize) + x as usize) * 4;
                    sheet.rgba[to..to + side].copy_from_slice(line);
                }
            }
            Some((sheet, None))
        })
    }

    fn beam_cell(&mut self, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<u16> {
        self.beam_texture(BEAM_CELL, "beacon_beam", read)
    }

    fn beam_texture(
        &mut self,
        cell: u16,
        name: &str,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> Option<u16> {
        self.filled(cell, || {
            let path = format!("assets/minecraft/textures/entity/{name}.png");
            let tile = picture::load(&path, [16; 2], read)?;
            let image = Image {
                width: 16,
                height: 16 * BEAM_STACK,
                rgba: tile.rgba.repeat(BEAM_STACK as usize),
            };
            Some((image, None))
        })
    }

    fn book(
        &mut self,
        base: Mat4,
        pose: &BookPose,
        light: [u8; 2],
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
        mesh.push_in_cell(&self.quads, slot, BOOK_SIZE, light);
    }

    /// The sheet cell holding the jar's texture at `path`, loaded on first use.
    fn png_cell(
        &mut self,
        cell: u16,
        path: &str,
        size: [u32; 2],
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> Option<u16> {
        self.filled(cell, || picture::load_fine(path, size, read))
    }

    /// The pot's cell: the base texture top left, the plain side and the patterns beside it.
    fn pot_cell(&mut self, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<u16> {
        self.filled(POT_CELL, || {
            let mut image = Image {
                width: CELL,
                height: CELL,
                rgba: vec![0; (CELL * CELL * 4) as usize],
            };
            let folder = "assets/minecraft/textures/entity/decorated_pot";
            let base = format!("{folder}/decorated_pot_base.png");
            copy(&mut image, &picture::load(&base, POT_BASE, read)?, [0, 0]);
            let side = format!("{folder}/decorated_pot_side.png");
            let side = picture::load(&side, POT_SIDE, read)?;
            copy(&mut image, &side, tile_origin(0).map(|v| v as u32));
            for (i, name) in PATTERNS.iter().enumerate() {
                let path = format!("{folder}/{name}_pottery_pattern.png");
                let pattern = picture::load(&path, POT_SIDE, read);
                let pattern = pattern.as_ref().unwrap_or(&side);
                copy(&mut image, pattern, tile_origin(i + 1).map(|v| v as u32));
            }
            // The real client draws a pot without holes, also where a pack's pattern is clear.
            for texel in image.rgba.as_chunks_mut::<4>().0 {
                texel[3] = 255;
            }
            Some((image, None))
        })
    }
}

/// One stretch of a beam in one colour, from height `from` up to `to`.
struct Segment {
    from: i32,
    to: i32,
    color: [f32; 3],
}

/// Whether a full 3 by 3 layer of a pyramid's blocks lies right under the beacon.
fn on_pyramid(world: &World, registry: &BlockRegistry, at: [i32; 3]) -> bool {
    (-1..=1).all(|x| {
        (-1..=1).all(|z| {
            world
                .block(at[0] + x, at[1] - 1, at[2] + z)
                .and_then(|state| registry.short_name(state))
                .is_some_and(|name| PYRAMID.contains(&name))
        })
    })
}

/// The beam above a beacon: stained glass colours it (the first glass sets the colour, each
/// later one is mixed half and half), an opaque block other than bedrock stops it altogether.
fn beam_segments(world: &World, registry: &BlockRegistry, at: [i32; 3]) -> Vec<Segment> {
    let top = world.dimension.min_y + 16 * world.dimension.sections() as i32;
    let mut segments = vec![Segment {
        from: at[1],
        to: top,
        // White as the dye is (run 52337471120), not full white.
        color: dye_color("white").unwrap_or([1.0; 3]),
    }];
    let mut tinted = false;
    for y in at[1] + 1..top {
        let Some(state) = world.block(at[0], y, at[2]) else {
            continue;
        };
        if registry.is_air(state) {
            continue;
        }
        let Some(name) = registry.short_name(state) else {
            continue;
        };
        if let Some(dye) = glass_dye(name) {
            let last = segments.len() - 1;
            let before = segments[last].color;
            let color = if tinted {
                std::array::from_fn(|i| (before[i] + dye[i]) / 2.0)
            } else {
                dye
            };
            tinted = true;
            if before != color {
                segments[last].to = y;
                segments.push(Segment {
                    from: y,
                    to: top,
                    color,
                });
            }
        } else if name != "bedrock"
            && (name == "tinted_glass" || registry.render_class(state) == BlockRenderClass::Opaque)
        {
            return Vec::new();
        }
    }
    segments.retain(|segment| segment.to > segment.from);
    segments
}

fn glass_dye(name: &str) -> Option<[f32; 3]> {
    let color = name
        .strip_suffix("_stained_glass")
        .or_else(|| name.strip_suffix("_stained_glass_pane"))?;
    dye_color(color)
}

fn dye_color(name: &str) -> Option<[f32; 3]> {
    let index = DYE_NAMES.iter().position(|dye| *dye == name)?;
    let [_, r, g, b] = DYE_CLOTH[index].to_be_bytes();
    Some([r, g, b].map(|c| f32::from(c) / 255.0))
}

/// A stretch of a beam: a turning square core and a still, see-through shell around it.
struct Column {
    /// The middle of its lower end.
    middle: Vec3,
    height: f64,
    /// The corners of the core from the middle, and half the side of the shell.
    core: f32,
    shell: f32,
    /// How many of a full beam's repeats the texture has.
    stretch: f64,
}

impl Column {
    fn draw(
        &self,
        game_ticks: f64,
        [r, g, b]: [f32; 3],
        slot: u16,
        quads: &mut Vec<MobQuad>,
        mesh: &mut EntityMeshV774,
    ) {
        let turn = (BEAM_PHASE + game_ticks * BEAM_SPIN).rem_euclid(360.0) as f32;
        let start = (-game_ticks * BEAM_SCROLL).rem_euclid(1.0);
        let shell = self.shell * std::f32::consts::SQRT_2;
        for (radius, angle, alpha) in [(self.core, turn, 1.0), (shell, 45.0, BEAM_SHELL_ALPHA)] {
            quads.clear();
            self.walls(radius, angle, start, quads);
            mesh.push_light_column(quads, slot, [16, 16 * BEAM_STACK], [r, g, b, alpha]);
        }
    }

    /// The four walls, whose corners lie `radius` from the middle, the first at `angle` degrees. Their
    /// texture runs up from its place `start`.
    fn walls(&self, radius: f32, angle: f32, start: f64, out: &mut Vec<MobQuad>) {
        let per_block = self.stretch * 0.5 / f64::from(self.core);
        let corner = |i: u8, y: f64| {
            let a = (angle + 90.0 * f32::from(i)).to_radians();
            self.middle + Vec3::new(a.cos() * radius, y as f32, a.sin() * radius)
        };
        let stack = f64::from(BEAM_STACK);
        let mut y = 0.0;
        while y < self.height {
            let phase = (start + y * per_block).rem_euclid(1.0);
            let repeats = ((self.height - y) * per_block).min(stack - phase);
            // Never less than a sliver, so the walk ends.
            let top = y + (repeats / per_block).max(0.01);
            let (low, high) = ((phase / stack) as f32, ((phase + repeats) / stack) as f32);
            for i in 0..4 {
                out.push(MobQuad {
                    corners: [
                        corner(i + 1, top),
                        corner(i, top),
                        corner(i, y),
                        corner(i + 1, y),
                    ],
                    uvs: [[1.0, high], [0.0, high], [0.0, low], [1.0, low]],
                    normal: Vec3::Y,
                    part: "beam",
                    overlay: false,
                    translucent: false,
                });
            }
            y = top;
        }
    }
}

/// The faces of a portal block: the two sides of an end portal's sheet, or the whole cube of a gateway.
fn portal_faces(gateway: bool, corner: Vec3) -> impl Iterator<Item = [Vec3; 4]> {
    let (low, high) = if gateway { (0.0, 1.0) } else { (0.375, 0.75) };
    let faces = [
        [
            [0., high, 0.],
            [1., high, 0.],
            [1., high, 1.],
            [0., high, 1.],
        ],
        [[0., low, 1.], [1., low, 1.], [1., low, 0.], [0., low, 0.]],
        [[0., 1., 1.], [1., 1., 1.], [1., 0., 1.], [0., 0., 1.]],
        [[1., 1., 0.], [0., 1., 0.], [0., 0., 0.], [1., 0., 0.]],
        [[1., 1., 1.], [1., 1., 0.], [1., 0., 0.], [1., 0., 1.]],
        [[0., 1., 0.], [0., 1., 1.], [0., 0., 1.], [0., 0., 0.]],
    ];
    let count = if gateway { 6 } else { 2 };
    faces
        .into_iter()
        .take(count)
        .map(move |face| face.map(|at| corner + Vec3::from_array(at)))
}

/// Whether `eye` sees the outer side of a face from `portal_faces`. The real client shows nothing of the
/// others: the lower side of an end portal's sheet is not there from above (run 52210774408, `kpr-portal`).
fn faces([a, b, _, d]: &[Vec3; 4], eye: Vec3) -> bool {
    (*d - *a).cross(*b - *a).dot(eye - *a) > 0.0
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

/// The swing in radians: a sine that dies away over the ring. The period and the decay are a
/// least squares fit to the tilt of a rung bell in 56 real frames, one per tick.
fn swing_angle(ticks: f32) -> f32 {
    (ticks * std::f32::consts::TAU / SWING_PERIOD).sin() / (SWING_DAMPING + SWING_GROWTH * ticks)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Our own server lists no block entities, and a real one tells them a packet later.
    #[test]
    fn heads_and_banners_are_known_when_they_are_placed() {
        let names = [
            "air",
            "player_head",
            "player_wall_head",
            "dragon_head",
            "dragon_wall_head",
            "red_banner",
            "white_wall_banner",
            "zombie_head",
        ];
        let blocks: Vec<String> = names
            .iter()
            .enumerate()
            .map(|(id, name)| {
                format!(r#""minecraft:{name}":{{"states":[{{"id":{id},"default":true}}]}}"#)
            })
            .collect();
        let report = format!("{{{}}}", blocks.join(","));
        let registry = BlockRegistry::from_blocks_report(report.as_bytes()).unwrap();
        let mut tracked: Vec<_> = tracked_states(&registry).into_iter().collect();
        tracked.sort_unstable();
        assert_eq!(tracked, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn waxed_statues_look_like_the_others() {
        assert_eq!(statue_age("copper_golem_statue"), Some(0));
        assert_eq!(statue_age("weathered_copper_golem_statue"), Some(2));
        assert_eq!(statue_age("waxed_oxidized_copper_golem_statue"), Some(3));
        assert_eq!(statue_age("copper_block"), None);
        assert_eq!(statue_age("old_copper_golem_statue"), None);
    }

    #[test]
    fn a_portal_shows_the_sides_that_look_at_the_eye() {
        let at = Vec3::new(4.0, 64.0, -7.0);
        let seen = |gateway: bool, eye: [f32; 3]| {
            portal_faces(gateway, at)
                .map(|face| faces(&face, at + Vec3::from(eye)))
                .collect::<Vec<_>>()
        };
        assert_eq!(seen(false, [3.0, 2.0, 0.5]), [true, false]);
        assert_eq!(seen(false, [0.5, 0.2, 0.5]), [false, true]);
        assert_eq!(seen(false, [3.0, 0.5, 0.5]), [false, false]);
        let corner = seen(true, [2.0, 2.0, 2.0]);
        assert_eq!(corner, [true, false, true, false, true, false]);
        assert_eq!(seen(true, [0.5; 3]), [false; 6]);
    }

    #[test]
    fn sherds_name_the_pots_walls_in_order() {
        let sherd = |name: &str| Nbt::String(name.into());
        let data = Nbt::Compound(vec![(
            "sherds".into(),
            Nbt::List(vec![
                sherd("minecraft:angler_pottery_sherd"),
                sherd("minecraft:brick"),
                sherd("minecraft:snort_pottery_sherd"),
            ]),
        )]);
        assert_eq!(sherd_tiles(Some(&data)), [1, 0, 23, 0]);
        assert_eq!(sherd_tiles(None), [0; 4]);
    }

    #[test]
    fn a_bell_swings_away_from_the_hit_and_comes_to_rest() {
        assert_eq!(swing_angle(0.0), 0.0);
        assert!(swing_angle(5.0) > swing_angle(25.0));
        assert!(swing_angle(15.0) < 0.0);
        // Hit from the north, the bottom goes south first.
        let bottom = bell_swing(2, 5.0).transform_vector3(-Vec3::Y);
        assert!(bottom.z > 0.0);
        let bottom = bell_swing(4, 5.0).transform_vector3(-Vec3::Y);
        assert!(bottom.x > 0.0);
    }

    /// Reaches of the beam by the ticks since the gateway appeared, in the overworld (run 52106562422,
    /// `g0_length`) and the End (run 52107836200, `gateway`), and at 10 and 20 ticks of the cooldown
    /// (`g2_tall`).
    #[test]
    fn a_gateways_beam_swells_and_shrinks_as_recorded() {
        let spawned = |age| Gateway {
            age,
            ..Default::default()
        };
        let overworld = [(199, 5), (198, 10), (195, 25), (190, 50), (185, 74)];
        let end = [(199, 4), (197, 12), (194, 24), (191, 36), (190, 39)];
        for (top, reaches) in [(320, overworld), (256, end)] {
            for (age, reach) in reaches {
                let (blocks, _, dye) = spawned(age).beam(0.0, top).unwrap();
                assert!(
                    (blocks - reach).abs() <= 1,
                    "{age}: {blocks} against {reach}"
                );
                assert_eq!(dye, "magenta");
            }
        }
        assert_eq!(spawned(200).beam(0.0, 256), None);
        assert_eq!(spawned(0).beam(0.0, 256), None);
        let mut used = Gateway {
            age: 1_000,
            cooldown: GATEWAY_COOLDOWN,
            sent: None,
        };
        for (ticks, reach) in [(10, 36), (10, 49)] {
            (0..ticks).for_each(|_| used.tick());
            let (blocks, _, dye) = used.beam(0.0, 256).unwrap();
            assert!((blocks - reach).abs() <= 1, "{blocks} against {reach}");
            assert_eq!(dye, "purple");
        }
        (0..20).for_each(|_| used.tick());
        assert_eq!(used.beam(0.5, 256), None);
    }

    /// One of every cell, as if each block were in view.
    fn all_cells(
        things: &mut BlockThings,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> [Option<u16>; 6] {
        [
            things.pot_cell(read),
            things.png_cell(BELL_CELL, "bell", [32, 32], read),
            things.png_cell(BOOK_CELL, "book", BOOK_SIZE, read),
            things.beam_cell(read),
            things.beam_texture(GATEWAY_BEAM_CELL, "end_gateway_beam", read),
            things.statue_cell(read),
        ]
    }

    #[test]
    fn a_broken_picture_is_read_once_until_the_packs_change() {
        let mut things = BlockThings::default();
        let mut reads = 0;
        for changes in 1..=2 {
            for _frame in 0..3 {
                let cells = all_cells(&mut things, &mut |_| {
                    reads += 1;
                    Some(vec![1, 2, 3])
                });
                assert_eq!(cells, [None; 6]);
            }
            // The pot and the statue stop at their first broken picture.
            assert_eq!(reads, 6 * changes);
            assert_eq!(things.drain_uploads().count(), 0);
            things.forget_pictures();
        }
        let png = mako_assets::encode_png(&Image {
            width: 1,
            height: 1,
            rgba: vec![9; 4],
        })
        .unwrap();
        let mut good = 0;
        for _frame in 0..3 {
            let cells = all_cells(&mut things, &mut |_| {
                good += 1;
                Some(png.clone())
            });
            assert!(cells.iter().all(Option::is_some));
        }
        assert_eq!(good, 2 + PATTERNS.len() + 4 + STATUE_AGES.len());
        assert_eq!(things.drain_uploads().count(), 6);
    }

    #[test]
    fn a_pot_with_a_broken_pattern_shows_its_plain_side() {
        let png = |value: u8| {
            mako_assets::encode_png(&Image {
                width: 1,
                height: 1,
                rgba: vec![value, value, value, 255],
            })
            .unwrap()
        };
        let mut things = BlockThings::default();
        things.pot_cell(&mut |path| match path {
            path if path.ends_with("_side.png") => Some(png(70)),
            path if path.ends_with("angler_pottery_pattern.png") => Some(vec![1]),
            _ => Some(png(20)),
        });
        let (_, image, _) = things.drain_uploads().next().unwrap();
        let at = |tile: usize| {
            let [x, y] = tile_origin(tile).map(|v| v as u32);
            image.rgba[((y * CELL + x) * 4) as usize]
        };
        assert_eq!([at(0), at(1), at(2)], [70, 70, 20]);
    }

    #[test]
    fn a_beams_texture_never_runs_past_its_stack_and_it_reaches_the_top() {
        for (core, stretch) in [(GATEWAY_CORE, 0.01), (GATEWAY_CORE, 1.0), (BEAM_CORE, 1.0)] {
            let column = Column {
                middle: Vec3::ZERO,
                height: 640.0,
                core,
                shell: BEAM_SHELL,
                stretch,
            };
            let mut quads = Vec::new();
            column.walls(core, 0.0, 0.7, &mut quads);
            for quad in &quads {
                assert!(quad.uvs.iter().all(|[_, v]| (-1e-4..=1.0001).contains(v)));
            }
            let top = quads.iter().flat_map(|q| q.corners).map(|c| c.y);
            assert!((top.fold(0.0, f32::max) - 640.0).abs() < 0.02);
        }
    }
}
