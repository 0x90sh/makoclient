//! Mako's model cosmetics (hats and the like) on a player of 1.21.11. Their shape, movement and glow are
//! those of 1.8.9 (`EntityMesh::wear`); only the joints and the light are this version's.

use glam::{Mat4, Vec3};

use super::{
    CELL_SIZE, EntityMeshV774, EntityVertex, MobQuad, ONE_SIDED, SHEET_HEIGHT, SHEET_SIZE,
    cell_origin, quad_vertices,
};
use crate::cosmetic_model::CosmeticModel;
use crate::entities::{
    AURA, COSMETIC_TEXTURE_SIZE, COSMETIC_TEXTURES, SPARKLE_EDGE, SPARKLE_FAINTEST,
    SPARKLE_SHARPEN, WornModel,
};
use crate::player_model::FACE_POINTS;
use crate::v774::entity_boxes::{Cell, Shading};

const PIXEL: f32 = 1.0 / 16.0;
/// Textures side by side in a cell of the sheet.
const ACROSS: u16 = (CELL_SIZE / COSMETIC_TEXTURE_SIZE) as u16;
const TEXTURE_CELLS: u16 = COSMETIC_TEXTURES.div_ceil(ACROSS * ACROSS);
/// The cells the cosmetics need: those of the textures, and one whose first texel is white.
pub const COSMETIC_CELLS: u16 = TEXTURE_CELLS + 1;
/// Half of what a charge adds is its texture (`fs_charge`).
const CHARGE: f32 = 0.5;

/// The first texel of texture `index` when the cells of the cosmetics start at `first`.
pub fn cosmetic_texture_at(first: u16, index: u16) -> [u32; 2] {
    let index = index.min(COSMETIC_TEXTURES - 1);
    let within = [index % ACROSS, index / ACROSS % ACROSS];
    let corner = cell_origin(first + index / (ACROSS * ACROSS));
    [0, 1].map(|i| corner[i] + u32::from(within[i]) * COSMETIC_TEXTURE_SIZE)
}

/// The texel that has to be white: sparkles have no texture.
pub fn cosmetic_white_at(first: u16) -> [u32; 2] {
    cell_origin(first + TEXTURE_CELLS)
}

/// The player a cosmetic is drawn on.
#[derive(Debug, Clone, Copy)]
pub struct Wearer {
    /// Takes the body parts of a player at rest (in blocks, y down, the origin at the neck) to where they
    /// are now, in the order of `PartKind`.
    pub parts: [Mat4; 6],
    pub brightness: f32,
    /// Where the player is seen from, if not in a screen.
    pub eye: Vec3,
}

impl EntityMeshV774 {
    /// Draws `worn` with its texture from the cells that start at `first`. `quads` is only there to be
    /// used again.
    pub fn push_cosmetic(
        &mut self,
        worn: &WornModel,
        wearer: &Wearer,
        first: u16,
        quads: &mut Vec<MobQuad>,
    ) {
        let model = &*worn.model;
        let animation = model.animation();
        let glow = animation.and_then(|a| a.brightness(worn.phase));
        let pose = self.pose.unwrap_or(Mat4::IDENTITY);
        let resting = wearer
            .parts
            .map(|part| pose * part * Mat4::from_scale(Vec3::splat(PIXEL)));
        let motion = animation.map_or(Mat4::IDENTITY, |a| a.motion(worn.phase, model.pivot()));
        let parts = resting.map(|part| part * motion);

        let (width, height) = model.texture_size();
        let size = [width as f32, height as f32];
        let at = cosmetic_texture_at(first, worn.texture).map(|texel| texel as f32);
        quads.clear();
        quads.extend(model.quads().iter().map(|quad| {
            let part = &parts[quad.part as usize];
            MobQuad {
                corners: quad.corners.map(|corner| part.transform_point3(corner)),
                uvs: quad.uv.map(|[u, v]| [u / size[0], v / size[1]]),
                normal: part.transform_vector3(quad.normal).normalize_or_zero(),
                part: "",
                overlay: false,
                translucent: false,
            }
        }));

        let cell = Cell { origin: at, size };
        let light = self.light_tint.unwrap_or([1.0; 3]);
        let (shading, [r, g, b]) = match glow {
            Some(level) => (self.radiant(level), [1.0; 3]),
            None => (self.lit(wearer.brightness), light),
        };
        self.push_shaded(quads, false, cell, shading, [r, g, b, ONE_SIDED], [0; 4]);
        if let Some(glow) = glow {
            self.push_aura(model, &parts, quads, cell, glow, wearer.eye);
        }
        if let Some(first_quad) = model.quads().first() {
            let part = &resting[first_quad.part as usize];
            self.without_outline(|mesh| mesh.push_sparkles(worn, part, first, wearer.eye));
        }
    }

    fn faces_eye(&self, normal: Vec3, corner: Vec3, eye: Vec3) -> bool {
        if self.gui_lamps {
            normal.z > 0.0
        } else {
            normal.dot(eye - corner) > 0.0
        }
    }

    /// The soft light around a glowing model: each of its faces again, twice, wider and further out, in the
    /// one colour of its middle. `drawn` are those faces as they were pushed.
    fn push_aura(
        &mut self,
        model: &CosmeticModel,
        parts: &[Mat4; 6],
        drawn: &[MobQuad],
        cell: Cell,
        glow: f32,
        eye: Vec3,
    ) {
        let sheet = [SHEET_SIZE as f32, SHEET_HEIGHT as f32];
        let [x, y] = [0, 1].map(|i| cell.origin[i] / sheet[i]);
        let [width, height] = [0, 1].map(|i| cell.size[i] / sheet[i]);
        for (spread, strength) in AURA {
            let level = strength * glow * glow;
            for (quad, drawn) in model.quads().iter().zip(drawn) {
                let part = &parts[quad.part as usize];
                let middle = quad.corners.iter().copied().sum::<Vec3>() / 4.0;
                let corners = quad.corners.map(|corner| {
                    let out = (corner - middle).normalize_or_zero() + quad.normal;
                    part.transform_point3(corner + out * spread)
                });
                if !self.faces_eye(drawn.normal, corners[0], eye)
                    || !corners.iter().all(|corner| corner.is_finite())
                {
                    continue;
                }
                let texel = [0, 1].map(|i| {
                    let middle = quad.uv.iter().map(|uv| uv[i]).sum::<f32>() / 4.0;
                    (middle.floor() + 0.5) / cell.size[i]
                });
                self.charge_vertices
                    .extend(corners.map(|corner| EntityVertex {
                        pos: corner.to_array(),
                        uv: texel,
                        color: [x, y, width, height],
                        hurt: [0; 4],
                        behind: level / CHARGE,
                    }));
            }
        }
    }

    /// Small cubes of light that rise in the model. Of each only the sides that are seen are pushed, with the
    /// cover of the far ones added, because the pass leaves those out.
    fn push_sparkles(&mut self, worn: &WornModel, part: &Mat4, first: u16, eye: Vec3) {
        let model = &*worn.model;
        let Some(animation) = model.animation() else {
            return;
        };
        let white = Cell {
            origin: cosmetic_white_at(first).map(|texel| texel as f32 + 0.5),
            size: [0.0; 2],
        };
        let spark = model.spark();
        for index in 0..animation.sparkles {
            let (at, strength) = animation.sparkle(index, worn.phase, model.bounds());
            if strength < SPARKLE_FAINTEST {
                continue;
            }
            let half = SPARKLE_EDGE * 0.5 * animation.sparkle_size(index) * (0.4 + 0.6 * strength);
            let clear = 1.0 - (strength * SPARKLE_SHARPEN).min(1.0);
            let color = [spark.x, spark.y, spark.z, 1.0 - clear * clear];
            for (face, points) in FACE_POINTS.iter().enumerate() {
                let corners = points.map(|point| {
                    let side = |bit: usize| if point & bit == 0 { -half } else { half };
                    part.transform_point3(at + Vec3::new(side(1), side(2), side(4)))
                });
                let normal = part.transform_vector3(SIDES[face]);
                if !self.faces_eye(normal, corners[0], eye) {
                    continue;
                }
                let quad = MobQuad {
                    corners,
                    uvs: [[0.0; 2]; 4],
                    normal,
                    part: "",
                    overlay: false,
                    translucent: true,
                };
                let Some(vertices) = quad_vertices(&quad, white, [color; 4], [0; 4]) else {
                    continue;
                };
                // A screen draws no translucent faces, but blends the others in the order they come.
                if self.gui_lamps {
                    self.opaque.loose().extend(vertices);
                } else {
                    self.translucent_vertices.extend(vertices);
                }
            }
        }
    }
}

/// Where the faces of [`FACE_POINTS`] look.
const SIDES: [Vec3; 6] = [
    Vec3::NEG_Z,
    Vec3::Z,
    Vec3::NEG_X,
    Vec3::X,
    Vec3::NEG_Y,
    Vec3::Y,
];
