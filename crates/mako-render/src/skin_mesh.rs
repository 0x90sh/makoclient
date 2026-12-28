//! 3D skin layers built by a Peakstone mod (`player_skin_mesh` permission).
//!
//! The mod turns a skin's pixels into small boxes, once per skin. Here they become faces in each part's model space,
//! with the faces nobody can see removed: a face pressed against another box's opposite face, and a face pointing
//! into the part's base box. Each face shows one skin pixel, so the mesh uses the skin's own texture slot and the
//! normal entity pipeline. A part with at least one box draws the mesh instead of its flat outer layer.

use std::collections::HashMap;

use glam::Vec3;

use mako_assets::HeldQuad;
use mako_world::SkinModel;

use crate::held_models::{PartFaces, part_faces};
use crate::player_model::{PIXEL, PartKind, skin_boxes};

/// Sixteenths of a skin pixel per pixel, the unit of the mod's boxes.
pub const SUBPIXELS: i32 = 16;
/// Players farther than this from the camera, in blocks, show the flat outer layer instead.
pub const MESH_DISTANCE: f32 = 24.0;
/// Most boxes one skin may have.
pub const MAX_BOXES: usize = 4096;

/// One box from the mod: part, minimum corner and size in sixteenths of a pixel, and the skin pixel it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshBox {
    pub part: PartKind,
    pub min: [i32; 3],
    pub size: [u32; 3],
    pub texel: [u8; 2],
}

/// One visible face, in the part's model space (pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshFace {
    pub part: PartKind,
    pub corners: [Vec3; 4],
    pub normal: Vec3,
    pub texel: [u8; 2],
}

/// The faces of one skin for one model (classic or slim).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkinMesh {
    faces: Vec<MeshFace>,
    parts: u8,
    /// The same faces in blocks, for the GPU. Their one tint is the colour of the skin.
    models: PartFaces,
}

impl MeshFace {
    /// Where on the skin its corners are: around the middle of the pixel, so that filtering
    /// never reaches a neighbour.
    pub(crate) fn uv(&self) -> [[f32; 2]; 4] {
        let [u, v] = self.texel.map(f32::from);
        [
            [u + 0.25, v + 0.25],
            [u + 0.75, v + 0.25],
            [u + 0.75, v + 0.75],
            [u + 0.25, v + 0.75],
        ]
    }
}

fn part_bit(part: PartKind) -> u8 {
    1 << match part {
        PartKind::Head => 0,
        PartKind::Body => 1,
        PartKind::RightArm => 2,
        PartKind::LeftArm => 3,
        PartKind::RightLeg => 4,
        PartKind::LeftLeg => 5,
    }
}

/// A face as integers, to find pairs that cover each other: part, axis, plane, the two ranges on the other axes.
type FaceKey = (u8, u8, i32, [i32; 4]);

impl SkinMesh {
    /// Builds the visible faces of `boxes` (at most [`MAX_BOXES`]) for `model`.
    pub fn new(model: SkinModel, boxes: &[MeshBox]) -> SkinMesh {
        let boxes = &boxes[..boxes.len().min(MAX_BOXES)];
        let bases: Vec<_> = skin_boxes(model).into_iter().filter(|b| !b.outer).collect();
        let base_of = |part: PartKind| {
            bases
                .iter()
                .find(|b| b.part == part)
                .map(|b| (b.origin, b.origin + b.size))
        };
        // Count each face's key per direction: a key seen in both directions is shared by two boxes and hidden.
        let mut seen: HashMap<FaceKey, [bool; 2]> = HashMap::new();
        for b in boxes {
            for (_, positive, key) in keys(b) {
                seen.entry(key).or_default()[usize::from(positive)] = true;
            }
        }
        let mut faces = Vec::new();
        let mut parts = 0;
        for b in boxes {
            parts |= part_bit(b.part);
            let lo =
                Vec3::new(b.min[0] as f32, b.min[1] as f32, b.min[2] as f32) / SUBPIXELS as f32;
            let size =
                Vec3::new(b.size[0] as f32, b.size[1] as f32, b.size[2] as f32) / SUBPIXELS as f32;
            let hi = lo + size;
            for ((axis, positive, key), corners) in keys(b).into_iter().zip(box_corners(lo, hi)) {
                if seen.get(&key).is_some_and(|d| d[0] && d[1]) {
                    continue;
                }
                let mut normal = Vec3::ZERO;
                normal[usize::from(axis)] = if positive { 1.0 } else { -1.0 };
                let center = (corners[0] + corners[2]) * 0.5;
                if let Some((base_lo, base_hi)) = base_of(b.part) {
                    let probe = center + normal * 0.01;
                    if probe.cmpgt(base_lo).all() && probe.cmplt(base_hi).all() {
                        continue;
                    }
                }
                faces.push(MeshFace {
                    part: b.part,
                    corners,
                    normal,
                    texel: b.texel,
                });
            }
        }
        let models = part_faces(faces.iter().map(|face| {
            let quad = HeldQuad {
                corners: face.corners.map(|c| (c * PIXEL).to_array()),
                uv: face.uv(),
                normal: face.normal.to_array(),
                tint: 0,
            };
            (face.part, quad)
        }));
        SkinMesh {
            faces,
            parts,
            models,
        }
    }

    pub fn faces(&self) -> &[MeshFace] {
        &self.faces
    }

    pub(crate) fn models(&self) -> &PartFaces {
        &self.models
    }

    /// Whether the mesh replaces `part`'s flat outer layer.
    pub fn covers(&self, part: PartKind) -> bool {
        self.parts & part_bit(part) != 0
    }

    pub fn is_empty(&self) -> bool {
        self.parts == 0
    }
}

/// The six faces of a box as keys, in the order of [`box_corners`]: -z, +z, -x, +x, -y, +y.
fn keys(b: &MeshBox) -> [(u8, bool, FaceKey); 6] {
    let part = match b.part {
        PartKind::Head => 0,
        PartKind::Body => 1,
        PartKind::RightArm => 2,
        PartKind::LeftArm => 3,
        PartKind::RightLeg => 4,
        PartKind::LeftLeg => 5,
    };
    let lo = b.min;
    let hi = [
        lo[0] + b.size[0] as i32,
        lo[1] + b.size[1] as i32,
        lo[2] + b.size[2] as i32,
    ];
    let key = |axis: usize, plane: i32| -> FaceKey {
        let (a, c) = match axis {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        (part, axis as u8, plane, [lo[a], hi[a], lo[c], hi[c]])
    };
    [
        (2, false, key(2, lo[2])),
        (2, true, key(2, hi[2])),
        (0, false, key(0, lo[0])),
        (0, true, key(0, hi[0])),
        (1, false, key(1, lo[1])),
        (1, true, key(1, hi[1])),
    ]
}

/// Corners of the six faces, counter-clockwise from outside, in the order of [`keys`].
fn box_corners(lo: Vec3, hi: Vec3) -> [[Vec3; 4]; 6] {
    let (x0, y0, z0) = (lo.x, lo.y, lo.z);
    let (x1, y1, z1) = (hi.x, hi.y, hi.z);
    let p = Vec3::new;
    [
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y1, z0), p(x0, y1, z0)],
        [p(x1, y0, z1), p(x0, y0, z1), p(x0, y1, z1), p(x1, y1, z1)],
        [p(x0, y0, z1), p(x0, y0, z0), p(x0, y1, z0), p(x0, y1, z1)],
        [p(x1, y0, z0), p(x1, y0, z1), p(x1, y1, z1), p(x1, y1, z0)],
        [p(x0, y0, z1), p(x1, y0, z1), p(x1, y0, z0), p(x0, y0, z0)],
        [p(x0, y1, z0), p(x1, y1, z0), p(x1, y1, z1), p(x0, y1, z1)],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voxel(part: PartKind, x: i32, y: i32, z: i32) -> MeshBox {
        MeshBox {
            part,
            min: [x * 16, y * 16, z * 16],
            size: [16, 16, 8],
            texel: [40, 8],
        }
    }

    #[test]
    fn a_lone_box_on_the_head_hides_only_its_inner_face() {
        // The head's base box is x -4..4, y -8..0, z -4..4; this box sits in front of it (z -4.5..-4).
        let b = MeshBox {
            part: PartKind::Head,
            min: [0, -128, -72],
            size: [16, 16, 8],
            texel: [40, 8],
        };
        let mesh = SkinMesh::new(SkinModel::Classic, &[b]);
        assert_eq!(mesh.faces().len(), 5);
        assert!(mesh.faces().iter().all(|f| f.normal != Vec3::Z));
        assert!(mesh.covers(PartKind::Head) && !mesh.covers(PartKind::Body));
    }

    #[test]
    fn neighbours_hide_the_faces_between_them() {
        let a = voxel(PartKind::Body, 0, 0, -10);
        let b = voxel(PartKind::Body, 1, 0, -10);
        let mesh = SkinMesh::new(SkinModel::Classic, &[a, b]);
        // Each box has 6 faces; the two between them go.
        assert_eq!(mesh.faces().len(), 10);
        // The same boxes on different parts do not hide each other.
        let c = voxel(PartKind::Head, 1, 0, -10);
        assert_eq!(SkinMesh::new(SkinModel::Classic, &[a, c]).faces().len(), 12);
    }

    #[test]
    fn faces_show_their_box_texel_and_the_box_count_is_capped() {
        let b = voxel(PartKind::LeftLeg, 5, 5, 5);
        let mesh = SkinMesh::new(SkinModel::Slim, &[b]);
        assert!(mesh.faces().iter().all(|f| f.texel == [40, 8]));
        let many = vec![b; MAX_BOXES + 10];
        // Identical boxes cover each other's faces in pairs; only the cap matters here.
        assert!(SkinMesh::new(SkinModel::Slim, &many).faces().len() <= MAX_BOXES * 6);
        assert!(SkinMesh::new(SkinModel::Classic, &[]).is_empty());
    }
}
