//! Block entities that look the same from frame to frame, as players' heads do: their quads are
//! made once, and stay on the GPU until one of them changes or the camera is in another block.

use std::sync::atomic::{AtomicU64, Ordering};

use glam::IVec3;
use wgpu::util::DeviceExt;

use super::entities::{EntityVertex, lamps, quad_vertices, vertex_color};
use super::entity_boxes::Cell;
use super::mob_models::MobQuad;

/// What a block entity looks like: with the same values it has the same quads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StillBlock {
    pub at: IVec3,
    /// Its shape and how it is turned: the id of the block's state.
    pub shape: u32,
    pub slot: u16,
    pub tex_size: [u32; 2],
    pub brightness: f32,
}

#[derive(Debug)]
struct Entry {
    block: StillBlock,
    cell: Cell,
    tint: [f32; 3],
    nether: bool,
    /// Where its vertices end.
    end: usize,
}

/// The still block entities in the order they are pushed, which is the same in most frames.
#[derive(Debug, Default)]
pub(super) struct StillBlocks {
    entries: Vec<Entry>,
    /// Relative to the corner of their block.
    vertices: Vec<EntityVertex>,
    quads: Vec<MobQuad>,
    /// How many of the entries this frame has pushed so far.
    shown: usize,
    version: u64,
}

/// No two lists share a version, so a buffer is never taken for that of another list.
static VERSIONS: AtomicU64 = AtomicU64::new(1);

impl StillBlocks {
    /// Starts a frame.
    pub(super) fn begin(&mut self) {
        self.shown = 0;
    }

    /// `nether`: lit by the lamps of the Nether.
    pub(super) fn push(
        &mut self,
        block: StillBlock,
        cell: Cell,
        tint: [f32; 3],
        nether: bool,
        make: impl FnOnce(&mut Vec<MobQuad>),
    ) {
        let kept = self.entries.get(self.shown).is_some_and(|entry| {
            entry.block == block
                && entry.cell == cell
                && entry.tint == tint
                && entry.nether == nether
        });
        if !kept {
            let end = self.vertices_shown();
            self.vertices.truncate(end);
            self.entries.truncate(self.shown);
            self.quads.clear();
            make(&mut self.quads);
            self.vertices.extend(
                self.quads
                    .iter()
                    .filter_map(|quad| {
                        let shade = lamps(quad.normal, nether);
                        let color = vertex_color(shade, block.brightness, tint, 1.0);
                        quad_vertices(quad, cell, [color; 4], [0; 4])
                    })
                    .flatten(),
            );
            self.entries.push(Entry {
                block,
                cell,
                tint,
                nether,
                end: self.vertices.len(),
            });
            self.version = VERSIONS.fetch_add(1, Ordering::Relaxed);
        }
        self.shown += 1;
    }

    fn vertices_shown(&self) -> usize {
        match self.entries[..self.shown].last() {
            Some(entry) => entry.end,
            None => 0,
        }
    }

    pub(super) fn quad_count(&self) -> usize {
        self.vertices_shown() / 4
    }

    /// All vertices as the entity pass wants them, relative to `origin`.
    fn placed(&self, origin: IVec3) -> Vec<EntityVertex> {
        let mut placed = self.vertices.clone();
        let mut start = 0;
        for entry in &self.entries {
            let corner = (entry.block.at - origin).as_vec3();
            for vertex in &mut placed[start..entry.end] {
                *vertex = vertex.moved(corner);
            }
            start = entry.end;
        }
        placed
    }
}

/// The still block entities of the last frame on the GPU.
#[derive(Default)]
pub(super) struct StillBatch {
    vertices: Option<wgpu::Buffer>,
    /// The version of the list in the buffer and the origin its vertices are relative to.
    holds: Option<(u64, IVec3)>,
    quads: u32,
}

impl StillBatch {
    /// Returns the number of quads to draw.
    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        blocks: &StillBlocks,
        origin: IVec3,
    ) -> u32 {
        self.quads = blocks.quad_count() as u32;
        if self.quads == 0 {
            self.vertices = None;
            self.holds = None;
            return 0;
        }
        let wanted = Some((blocks.version, origin));
        if self.holds != wanted {
            self.vertices = Some(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("v774 still block entities"),
                    contents: bytemuck::cast_slice(&blocks.placed(origin)),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            );
            self.holds = wanted;
        }
        self.quads
    }

    pub(super) fn hide(&mut self) {
        self.quads = 0;
    }

    pub(super) fn is_empty(&self) -> bool {
        self.quads == 0
    }

    /// The pipeline and the index buffer of the pass must be set.
    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(vertices) = &self.vertices
            && self.quads > 0
        {
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw_indexed(0..self.quads * 6, 0, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::v774::entities::sheet_cell;

    fn block(x: i32) -> StillBlock {
        StillBlock {
            at: IVec3::new(x, 64, -3),
            shape: 7,
            slot: 2,
            tex_size: [64, 64],
            brightness: 0.5,
        }
    }

    fn face(quads: &mut Vec<MobQuad>) {
        quads.push(MobQuad {
            corners: [Vec3::ZERO, Vec3::X, Vec3::ONE, Vec3::Y],
            uvs: [[0.0; 2]; 4],
            normal: Vec3::Y,
            part: "head",
            overlay: false,
            translucent: false,
        });
    }

    fn frame(blocks: &mut StillBlocks, shown: &[StillBlock]) -> usize {
        let mut made = 0;
        blocks.begin();
        for &block in shown {
            let cell = sheet_cell(block.slot, block.tex_size);
            blocks.push(block, cell, [1.0; 3], false, |quads| {
                made += 1;
                face(quads);
            });
        }
        made
    }

    #[test]
    fn quads_are_made_only_from_the_first_change_on() {
        let mut blocks = StillBlocks::default();
        let all = [block(0), block(1), block(2)];
        assert_eq!(frame(&mut blocks, &all), 3);
        let version = blocks.version;
        assert_eq!(frame(&mut blocks, &all), 0);
        assert_eq!(blocks.version, version);
        assert_eq!(blocks.quad_count(), 3);
        // One less at the end needs nothing new.
        assert_eq!(frame(&mut blocks, &all[..2]), 0);
        assert_eq!((blocks.version, blocks.quad_count()), (version, 2));
        let mut darker = all;
        darker[1].brightness = 0.25;
        assert_eq!(frame(&mut blocks, &darker), 2);
        assert_ne!(blocks.version, version);
        assert_eq!(blocks.vertices.len(), 3 * 4);
        assert_eq!(frame(&mut blocks, &[]), 0);
        assert_eq!(blocks.quad_count(), 0);
    }

    #[test]
    fn vertices_are_placed_relative_to_the_origin() {
        let mut blocks = StillBlocks::default();
        frame(&mut blocks, &[block(0), block(5)]);
        let placed = blocks.placed(IVec3::new(1, 60, -4));
        assert_eq!(placed[0].pos, [-1.0, 4.0, 1.0]);
        assert_eq!(placed[4].pos, [4.0, 4.0, 1.0]);
        assert_eq!(placed[6].pos, [5.0, 5.0, 2.0]);
    }
}
