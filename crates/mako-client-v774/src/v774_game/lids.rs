//! Chest lids that swing open: chests, trapped, copper and ender chests (single and double).
//!
//! A Block Event packet (event 1, the number of players holding the chest open) starts a
//! `LidAnimation`. While one runs, the chunk mesh draws the chest without its lid (the world
//! marks it lidless) and this pass draws the lid and latch swung by the eased angle, with the
//! chest's own jar texture in a fixed cell of the entity sheet. When the lid is shut again the
//! chunk mesh gets the whole chest back. Chests nobody opened are never touched.

use super::picture;
use super::sheet::Area;
use glam::Vec3;
use mako_render::v774::block_entities::{
    ChestLid, ShapeQuad, ShulkerLid, chest_lid_of, is_chest, is_shulker, lid_quads_into,
    shulker_lid_of, shulker_lid_quads_into,
};
use mako_render::v774::{EntityMeshV774, MobQuad, SHEET_SLOTS};
use mako_world_v774::lid::{LidAnimation, lid_angle};
use mako_world_v774::{BlockRegistry, World};
use rustc_hash::FxHashMap;

const TEXTURE: f32 = 64.0;
/// Lids within this many blocks are drawn.
const RANGE: f64 = 64.0;
/// Cells for the textures of the lids. There are more textures than cells, so a cell goes to the
/// next one when nothing wears it any more.
pub const CELLS: usize = 24;
/// The block event that sets the number of players holding a chest open.
const EVENT_VIEWERS: u8 = 1;
/// Chests animating at once; further events are ignored.
const MAX_ACTIVE: usize = 1024;

/// The first texture cell of the lids.
pub fn lid_start() -> u16 {
    Area::Lids.start()
}

enum Lid {
    Chest(ChestLid),
    Shulker(ShulkerLid),
}

struct Active {
    anim: LidAnimation,
    lid: Lid,
}

#[derive(Default)]
struct Cells {
    /// Each cell's texture and the frame it was last drawn in.
    worn: Vec<(String, u64)>,
    frame: u64,
    uploads: Vec<picture::Upload>,
}

impl Cells {
    /// The resource packs have changed: the textures are read again.
    fn forget(&mut self) {
        self.worn.clear();
        self.uploads.clear();
    }

    /// The cell with `texture`, loaded if it is new. `None` when every cell is in use this frame.
    fn cell(
        &mut self,
        texture: &str,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> Option<u16> {
        let frame = self.frame;
        let known = self.worn.iter().position(|(worn, _)| worn == texture);
        let index = match known {
            Some(index) => index,
            None => {
                let index = if self.worn.len() < CELLS {
                    self.worn.push((String::new(), 0));
                    self.worn.len() - 1
                } else {
                    let oldest = (0..CELLS).min_by_key(|&index| self.worn[index].1)?;
                    if self.worn[oldest].1 == frame {
                        return None;
                    }
                    oldest
                };
                self.worn[index].0 = texture.to_string();
                let path = format!("assets/minecraft/textures/{texture}.png");
                match picture::load_fine(&path, [TEXTURE as u32; 2], read) {
                    Some((image, fine)) => {
                        self.uploads.push((lid_start() + index as u16, image, fine));
                    }
                    None => log::warn!("lid texture {path} not readable"),
                }
                index
            }
        };
        self.worn[index].1 = frame;
        Some(lid_start() + index as u16)
    }
}

#[derive(Default)]
pub struct Lids {
    active: FxHashMap<[i32; 3], Active>,
    cells: Cells,
    /// The shot harness draws every lid at this openness.
    forced: Option<f32>,
    shape: Vec<ShapeQuad>,
    quads: Vec<MobQuad>,
}

impl Lids {
    pub fn clear(&mut self) {
        self.active.clear();
        self.cells = Cells::default();
    }

    /// The resource packs have changed: the textures are read again.
    pub fn forget_pictures(&mut self) {
        self.cells.forget();
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, picture::Upload> {
        self.cells.uploads.drain(..)
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    /// The chests and shulker boxes the chunk mesh draws without their lid.
    pub fn positions(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.active.keys().copied()
    }

    /// A Block Event packet. Returns true when the block at `at` needs meshing again.
    pub fn on_event(
        &mut self,
        world: &mut World,
        registry: &BlockRegistry,
        at: [i32; 3],
        event: u8,
        param: u8,
        block_id: i32,
    ) -> bool {
        if event != EVENT_VIEWERS {
            return false;
        }
        let Some(state) = world.block(at[0], at[1], at[2]) else {
            return false;
        };
        if registry.block_protocol_id(state) != Some(block_id) {
            return false;
        }
        if let Some(active) = self.active.get_mut(&at) {
            active.anim.set_users(param);
            return false;
        }
        let (Some(block), Some(info)) = (registry.block(state), registry.state(state)) else {
            return false;
        };
        if param == 0 || self.active.len() >= MAX_ACTIVE {
            return false;
        }
        let lid = if is_shulker(&block.short_name) {
            shulker_lid_of(&block.short_name, &info.properties).map(Lid::Shulker)
        } else if is_chest(&block.short_name) {
            chest_lid_of(&block.short_name, &info.properties).map(Lid::Chest)
        } else {
            None
        };
        let Some(lid) = lid else {
            return false;
        };
        let mut anim = LidAnimation::new();
        anim.set_users(param);
        self.active.insert(at, Active { anim, lid });
        world.set_lidless(at, true)
    }

    /// One client tick: moves every lid and hands the chests whose lid shut (or that were
    /// replaced) back to the chunk mesh; their positions go to `dirty`.
    pub fn tick(&mut self, world: &mut World, registry: &BlockRegistry, dirty: &mut Vec<[i32; 3]>) {
        self.active.retain(|&at, active| {
            let still_chest = world
                .block(at[0], at[1], at[2])
                .and_then(|state| registry.short_name(state))
                .is_some_and(|name| is_chest(name) || is_shulker(name));
            if still_chest {
                active.anim.tick();
            }
            if still_chest && !active.anim.at_rest() {
                return true;
            }
            if world.set_lidless(at, false) {
                dirty.push(at);
            }
            false
        });
    }

    /// Adds the swinging lids near `eye` to `mesh`; `partial` is how far the client is into
    /// the current tick.
    /// The shot harness: draw every lid at `openness` (dev comparisons with real frames).
    #[cfg(feature = "dev")]
    pub fn force_openness(&mut self, openness: Option<f32>) {
        self.forced = openness;
    }

    pub fn fill(
        &mut self,
        world: &World,
        eye: [f64; 3],
        partial: f32,
        mesh: &mut EntityMeshV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        debug_assert!(usize::from(lid_start()) + CELLS <= usize::from(SHEET_SLOTS));
        let origin = mesh.origin();
        self.cells.frame += 1;
        for (&at, active) in &self.active {
            let (dx, dy, dz) = (
                f64::from(at[0]) + 0.5 - eye[0],
                f64::from(at[1]) + 0.5 - eye[1],
                f64::from(at[2]) + 0.5 - eye[2],
            );
            if dx * dx + dy * dy + dz * dz > RANGE * RANGE {
                continue;
            }
            let openness = self.forced.unwrap_or_else(|| active.anim.openness(partial));
            let texture = match &active.lid {
                Lid::Chest(lid) => {
                    lid_quads_into(&mut self.shape, lid, lid_angle(openness));
                    lid.texture
                }
                Lid::Shulker(lid) => {
                    shulker_lid_quads_into(&mut self.shape, lid, openness);
                    lid.texture.as_str()
                }
            };
            let Some(slot) = self.cells.cell(texture, read) else {
                continue;
            };
            let corner = Vec3::new(
                (at[0] - origin.x) as f32,
                (at[1] - origin.y) as f32,
                (at[2] - origin.z) as f32,
            );
            self.quads.clear();
            self.quads
                .extend(self.shape.iter().map(|q| mob_quad(q, corner)));
            mesh.set_near(corner.length_squared() as u32);
            let sky = world.sky_light(at[0], at[1], at[2]).unwrap_or(15);
            let block = world.block_light(at[0], at[1], at[2]).unwrap_or(0);
            mesh.push_in_cell(&self.quads, slot, [TEXTURE as u32; 2], [sky, block]);
        }
    }
}

/// A shape quad (block pixels, counter-clockwise from outside) as an entity quad (blocks,
/// clockwise from outside) with `corner` the block's position in the mesh's space.
fn mob_quad(quad: &ShapeQuad, corner: Vec3) -> MobQuad {
    let at = |i: usize| corner + Vec3::from_array(quad.corners[i]) / 16.0;
    let uv = |i: usize| quad.uvs[i].map(|v| v / TEXTURE);
    let corners = [at(0), at(3), at(2), at(1)];
    let normal = (corners[3] - corners[0])
        .cross(corners[2] - corners[0])
        .normalize_or_zero();
    MobQuad {
        corners,
        uvs: [uv(0), uv(3), uv(2), uv(1)],
        normal,
        part: "lid",
        overlay: false,
        translucent: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cells_fit_in_the_sheet() {
        assert!(usize::from(lid_start()) + CELLS <= usize::from(SHEET_SLOTS));
    }

    #[test]
    fn a_cell_is_handed_on_when_nothing_wears_it() {
        let mut cells = Cells::default();
        let mut read = |_: &str| None;
        for index in 0..CELLS {
            let cell = cells.cell(&format!("lid{index}"), &mut read);
            assert_eq!(cell, Some(lid_start() + index as u16));
        }
        assert_eq!(cells.cell("one more", &mut read), None, "all in use");
        assert_eq!(cells.cell("lid3", &mut read), Some(lid_start() + 3));
        cells.frame += 1;
        for index in (0..CELLS).filter(|index| *index != 7) {
            cells.cell(&format!("lid{index}"), &mut read);
        }
        assert_eq!(cells.cell("one more", &mut read), Some(lid_start() + 7));
        assert_eq!(cells.cell("lid7", &mut read), None);
    }
}
