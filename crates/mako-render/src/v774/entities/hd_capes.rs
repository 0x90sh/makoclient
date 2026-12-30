//! Mako's HD capes. The side of a cape that is seen behind its wearer shows the current picture of the HD
//! cape. The other sides have nothing finer to show and keep the cape's small picture.

use super::{EntitiesV774, EntityMeshV774, sheet_cell};
use crate::entities::{HD_CAPE_FRONT, HD_CAPE_SCALE, HD_CAPES};
use crate::queue_gate::GatedQueue;
use crate::v774::mob_models::MobQuad;

/// The size of a cape's cell in texels of its small picture.
const CELL: [u32; 2] = [64, 64];
/// Where the side seen from behind lies in the small picture: its first texel and the one after its last.
const FRONT: [[f32; 2]; 2] = [
    [1.0, 1.0],
    [
        (1 + HD_CAPE_FRONT.0 / HD_CAPE_SCALE) as f32,
        (1 + HD_CAPE_FRONT.1 / HD_CAPE_SCALE) as f32,
    ],
];

/// The place of an HD cape's current picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HdFront {
    /// Which of the renderer's HD capes it is.
    pub index: u16,
    /// Its first texel on the sheet, where [`HD_CAPE_FRONT`] texels are kept free for it.
    pub at: [u32; 2],
}

/// Where the HD capes a mesh shows have their pictures.
pub(super) type ShownFronts = [Option<[u32; 2]>; HD_CAPES as usize];

fn is_front(quad: &MobQuad) -> bool {
    quad.uvs.iter().all(|uv| {
        (0..2).all(|i| {
            let texel = uv[i] * CELL[i] as f32;
            (FRONT[0][i]..=FRONT[1][i]).contains(&texel)
        })
    })
}

impl EntityMeshV774 {
    /// Makes `quads`, a cape with its small picture in the cell `slot`, show `front`. They are pushed from
    /// that cell all the same.
    pub fn show_hd_front(&mut self, quads: &mut [MobQuad], slot: u16, front: HdFront) {
        let Some(shown) = self.hd_fronts.get_mut(usize::from(front.index)) else {
            return;
        };
        *shown = Some(front.at);
        let cell = sheet_cell(slot, CELL);
        for quad in quads.iter_mut().filter(|quad| is_front(quad)) {
            for uv in &mut quad.uvs {
                *uv = [0, 1].map(|i| {
                    let from_corner = uv[i] * cell.size[i] - FRONT[0][i];
                    let texel = front.at[i] as f32 + from_corner * HD_CAPE_SCALE as f32;
                    (texel - cell.origin[i]) / cell.size[i]
                });
            }
        }
    }

    /// Where the picture of an HD cape belongs, if this mesh shows it.
    pub(crate) fn hd_front(&self, index: u16) -> Option<[u32; 2]> {
        *self.hd_fronts.get(usize::from(index))?
    }
}

impl EntitiesV774 {
    pub(crate) fn write_hd_front(&self, queue: &GatedQueue, at: [u32; 2], face: &[u8]) -> bool {
        self.write_rect(queue, at, HD_CAPE_FRONT.into(), face)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::v774::cell_origin;
    use crate::v774::mob_models::{MobPose, mob_model};

    /// The corners of a player's cape on the sheet in texels, drawn with `front` or without.
    fn cape(front: Option<HdFront>) -> Vec<[f32; 2]> {
        let pose = MobPose {
            accessories: 1,
            ..MobPose::default()
        };
        let mut quads = mob_model("minecraft:player").unwrap().quads(&pose);
        quads.retain(|quad| quad.part == "cloak");
        let mut mesh = EntityMeshV774::default();
        if let Some(front) = front {
            mesh.show_hd_front(&mut quads, 200, front);
        }
        mesh.push(&quads, false, 200, CELL, 1.0, false);
        assert_eq!(mesh.opaque.boxes().len(), 1, "still one box");
        let size = [super::super::SHEET_SIZE, super::super::SHEET_HEIGHT];
        let texels = |uv: [f32; 2]| [0, 1].map(|i| (uv[i] * size[i] as f32 * 16.0).round() / 16.0);
        mesh.vertices().iter().map(|v| texels(v.uv)).collect()
    }

    #[test]
    fn only_the_side_seen_from_behind_shows_the_hd_picture_and_the_same_way_round() {
        let at = [1536, 3456];
        let small = cape(None);
        let hd = cape(Some(HdFront { index: 1, at }));
        let origin = cell_origin(200).map(|texel| texel as f32);
        let moved: Vec<_> = small.iter().zip(&hd).filter(|(a, b)| a != b).collect();
        assert_eq!(moved.len(), 4);
        for (small, hd) in moved {
            for i in 0..2 {
                let far = small[i] - origin[i] - 1.0;
                assert!(far == 0.0 || far == [10.0, 16.0][i]);
                assert_eq!(hd[i], at[i] as f32 + far * 15.0);
            }
        }
    }

    #[test]
    fn a_mesh_knows_which_hd_capes_it_shows_until_it_is_cleared() {
        let mut mesh = EntityMeshV774::default();
        let front = |index| HdFront {
            index,
            at: [150 * u32::from(index), 0],
        };
        mesh.show_hd_front(&mut [], 0, front(2));
        mesh.show_hd_front(&mut [], 0, front(HD_CAPES));
        let shown = |mesh: &EntityMeshV774| [0, 1, 2, 3].map(|index| mesh.hd_front(index));
        assert_eq!(shown(&mesh), [None, None, Some([300, 0]), None]);
        mesh.clear();
        assert_eq!(shown(&mesh), [None; 4]);
    }
}
