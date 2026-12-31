//! Mako's model cosmetics (hats and the like) on a player of 1.21.11. Their shape, movement and glow are
//! those of 1.8.9 (`EntityMesh::wear`); only the joints and the light are this version's.

use glam::{Mat4, Vec3};

use super::{
    CELL_SIZE, EntityMeshV774, EntityVertex, MobQuad, ONE_SIDED, SHEET_HEIGHT, SHEET_SIZE,
    cell_origin, quad_vertices,
};
use crate::cosmetic_model::CosmeticModel;
use crate::entities::{
    AURA, COSMETIC_TEXTURE_SIZE, SPARKLE_EDGE, SPARKLE_FAINTEST, SPARKLE_SHARPEN, WornModel,
};
use crate::player_model::FACE_POINTS;
use crate::v774::entity_boxes::Cell;
use crate::v774::mob_models::{MAX_PARTS, MobModel};

const PIXEL: f32 = 1.0 / 16.0;
/// Textures side by side in a cell of the sheet.
const ACROSS: u16 = (CELL_SIZE / COSMETIC_TEXTURE_SIZE) as u16;
/// The cells the cosmetics have: those of the textures, and a last one whose first texel is white. That is
/// what is left on the sheet.
pub const COSMETIC_CELLS: u16 = 12;
/// How many textures there is room for; 1.8.9 has 64.
pub const COSMETIC_PLACES: u16 = (COSMETIC_CELLS - 1) * ACROSS * ACROSS;
/// Half of what a charge adds is its texture (`fs_charge`).
const CHARGE: f32 = 0.5;

/// The first texel of texture `index` when the cells of the cosmetics start at `first`.
pub fn cosmetic_texture_at(first: u16, index: u16) -> [u32; 2] {
    let index = index.min(COSMETIC_PLACES - 1);
    let within = [index % ACROSS, index / ACROSS % ACROSS];
    let corner = cell_origin(first + index / (ACROSS * ACROSS));
    [0, 1].map(|i| corner[i] + u32::from(within[i]) * COSMETIC_TEXTURE_SIZE)
}

/// The texel that has to be white: sparkles have no texture.
pub fn cosmetic_white_at(first: u16) -> [u32; 2] {
    cell_origin(first + COSMETIC_CELLS - 1)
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

/// What [`Wearer::parts`] is for a player of `model`: `mats` are the matrices its quads were made with, and
/// `scene` takes those to where the player is drawn.
pub fn body_parts(model: &MobModel, mats: &[Mat4; MAX_PARTS], scene: Mat4) -> [Mat4; 6] {
    [
        "head",
        "body",
        "right_arm",
        "left_arm",
        "right_leg",
        "left_leg",
    ]
    .map(|name| {
        model.part_index(name).map_or(Mat4::IDENTITY, |part| {
            let joint = Vec3::from(model.parts[part].pivot) * PIXEL;
            scene * mats[part] * Mat4::from_translation(-joint)
        })
    })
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::cosmetic_animation::Animation;
    use crate::cosmetic_model::Attach;
    use crate::entities::{EntityMesh, PlayerInstance};
    use crate::player_model::PlayerPose;
    use crate::v774::mob_models::{MobPose, mob_model};
    use mako_world::SkinModel;

    const BOX: &str = r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.t","texture_width":32,"texture_height":32},"bones":[{"name":"hat","cubes":[{"origin":[-4,32,-4],"size":[8,2,8],"uv":[0,0]}]}]}]}"#;
    const FIRST: u16 = 100;

    fn worn(attach: Attach) -> WornModel {
        let model = CosmeticModel::parse(BOX.as_bytes(), attach, (32, 32)).unwrap();
        WornModel {
            model: Arc::new(model),
            texture: 5,
            over_armour: false,
            replaces_helmet: true,
            phase: 0.0,
        }
    }

    fn halo(phase: f32) -> WornModel {
        let mut model = CosmeticModel::parse(BOX.as_bytes(), Attach::Head, (32, 32)).unwrap();
        model.animate_by_default(Animation::HALO);
        WornModel {
            model: Arc::new(model),
            phase,
            ..worn(Attach::Head)
        }
    }

    /// The parts of a standing player who looks aside, and the first corner of its head.
    fn standing(name: &str) -> ([Mat4; 6], Vec3) {
        let model = mob_model(name).unwrap();
        let pose = MobPose {
            body_yaw: 40.0,
            head_yaw: 25.0,
            head_pitch: 15.0,
            ..MobPose::default()
        };
        let mut mats = [Mat4::IDENTITY; MAX_PARTS];
        let mut quads = Vec::new();
        model.quads_and_parts(&pose, &mut quads, &mut mats);
        let parts = body_parts(model, &mats, Mat4::IDENTITY);
        (parts, quads[0].corners[0])
    }

    fn wearer(parts: [Mat4; 6], brightness: f32) -> Wearer {
        Wearer {
            parts,
            brightness,
            eye: Vec3::new(0.0, 1.6, 9.0),
        }
    }

    fn drawn(worn: &WornModel, wearer: &Wearer) -> EntityMeshV774 {
        let mut mesh = EntityMeshV774::default();
        mesh.push_cosmetic(worn, wearer, FIRST, &mut Vec::new());
        mesh
    }

    /// The corners of `worn` on the same player in 1.8.9, and the first corner of its head.
    fn in_1_8_9(worn: WornModel, model: SkinModel) -> (Vec<Vec3>, Vec3) {
        let player = PlayerInstance {
            position: Vec3::ZERO,
            body_yaw: 40.0,
            pose: PlayerPose {
                head_yaw: 25.0,
                head_pitch: 15.0,
                ..PlayerPose::default()
            },
            model,
            textured: true,
            hurt: false,
            death: 0.0,
            skin: None,
            cape: None,
            layers: 0,
            local: false,
            armour: [None; 4],
        };
        let mut bare = EntityMesh::default();
        bare.player(&player);
        let mut mesh = EntityMesh::default();
        mesh.wear(worn);
        mesh.player(&player);
        let bare: Vec<Vec3> = bare.positions().collect();
        let all: Vec<Vec3> = mesh.positions().collect();
        let same = all.iter().zip(&bare).take_while(|(a, b)| a == b).count();
        (all[same..same + all.len() - bare.len()].to_vec(), bare[0])
    }

    #[test]
    fn a_cosmetic_sits_on_a_standing_player_where_1_8_9_has_it() {
        for (name, skin) in [
            ("minecraft:player", SkinModel::Classic),
            ("minecraft:player_slim", SkinModel::Slim),
        ] {
            let (parts, head) = standing(name);
            for attach in Attach::ALL {
                let new = drawn(&worn(attach), &wearer(parts, 1.0)).vertices();
                let (old, old_head) = in_1_8_9(worn(attach), skin);
                assert_eq!((new.len(), old.len()), (24, 24));
                // All of the body stands a tenth of a pixel higher in 1.21.11.
                let higher = head - old_head;
                assert!(higher.length() < 0.007, "{higher}");
                // In 1.21.11 slim arms hang from another height, arms sway a little, and legs stand a
                // touch apart.
                let near = match attach {
                    Attach::LeftShoulder | Attach::RightShoulder => 0.05,
                    Attach::Feet => 0.01,
                    _ => 1e-4,
                };
                for (new, old) in new.iter().zip(old) {
                    let apart = Vec3::from(new.pos).distance(old + higher);
                    assert!(apart < near, "{name} {attach:?}: {apart}");
                }
            }
        }
    }

    /// The underside of the box has the size of the head and lies on its top.
    #[test]
    fn a_hat_stays_on_the_head_in_every_pose() {
        let still = MobPose {
            body_yaw: 40.0,
            head_yaw: 25.0,
            head_pitch: 15.0,
            ..MobPose::default()
        };
        let poses = [
            (
                "sneaking",
                MobPose {
                    sneaking: true,
                    ..still
                },
            ),
            (
                "riding",
                MobPose {
                    riding: true,
                    ..still
                },
            ),
            (
                "swimming",
                MobPose {
                    swim: 1.0,
                    swimming: true,
                    swim_in_water: true,
                    ..still
                },
            ),
            (
                "crawling",
                MobPose {
                    swim: 1.0,
                    swimming: true,
                    ..still
                },
            ),
            (
                "gliding",
                MobPose {
                    gliding: true,
                    glide_lean: 1.0,
                    glide_roll: 0.4,
                    ..still
                },
            ),
            (
                "sleeping",
                MobPose {
                    lying: Some(90.0),
                    ..still
                },
            ),
            (
                "spinning",
                MobPose {
                    spinning: true,
                    ..still
                },
            ),
            (
                "grown",
                MobPose {
                    scale: 2.5,
                    ..still
                },
            ),
            (
                "upside down",
                MobPose {
                    upside_down: 1.9,
                    ..still
                },
            ),
        ];
        for (name, pose) in poses {
            let model = mob_model("minecraft:player").unwrap();
            let mut mats = [Mat4::IDENTITY; MAX_PARTS];
            let mut quads = Vec::new();
            model.quads_and_parts(&pose, &mut quads, &mut mats);
            let head: Vec<Vec3> = quads[..6].iter().flat_map(|quad| quad.corners).collect();
            let parts = body_parts(model, &mats, Mat4::IDENTITY);
            let hat = drawn(&worn(Attach::Head), &wearer(parts, 1.0)).vertices();
            let on_head = |corner: Vec3| head.iter().any(|at| at.distance(corner) < 1e-4);
            let touching = hat.iter().filter(|v| on_head(Vec3::from(v.pos))).count();
            // Four corners of the underside, each in three faces.
            assert_eq!(touching, 12, "{name}");
        }
    }

    #[test]
    fn a_crowd_with_hats_is_drawn_at_once() {
        let (parts, _) = standing("minecraft:player");
        let mut mesh = EntityMeshV774::default();
        let bytes = |mesh: &EntityMeshV774| {
            size_of_val(mesh.opaque.boxes())
                + size_of_val(mesh.opaque.vertices())
                + size_of_val(&mesh.charge_vertices[..])
        };
        for worn in [worn(Attach::Head), worn(Attach::Feet)]
            .iter()
            .cycle()
            .take(100)
        {
            mesh.push_cosmetic(worn, &wearer(parts, 1.0), FIRST, &mut Vec::new());
        }
        assert_eq!(mesh.opaque.runs().count(), 1);
        assert_eq!(bytes(&mesh), 100 * 188);

        // One that shines: its box, at most three sides of it twice for the light around it, which are one
        // draw for all, and the sparkles.
        mesh.clear();
        for n in 0..100 {
            let halo = halo(n as f32 / 100.0);
            mesh.push_cosmetic(&halo, &wearer(parts, 1.0), FIRST, &mut Vec::new());
        }
        assert!(mesh.opaque.runs().count() == 1 && mesh.opaque.boxes().len() == 100);
        assert!(mesh.charge_vertices.len() <= 100 * 4 * 3 * 2);
    }

    #[test]
    fn a_plain_hat_is_one_record_with_its_texture_and_the_light_of_the_body() {
        let (parts, _) = standing("minecraft:player");
        let mut mesh = EntityMeshV774::default();
        mesh.set_light_tint(Some([1.0, 0.5, 0.25]));
        mesh.push_cosmetic(
            &worn(Attach::Head),
            &wearer(parts, 0.5),
            FIRST,
            &mut Vec::new(),
        );
        assert_eq!(mesh.opaque.boxes().len(), 1);
        assert!(mesh.charge_vertices.is_empty() && mesh.translucent_vertices.is_empty());
        let [left, top] = cosmetic_texture_at(FIRST, 5).map(|texel| texel as f32);
        for vertex in mesh.vertices() {
            let texel = [
                vertex.uv[0] * SHEET_SIZE as f32 - left,
                vertex.uv[1] * SHEET_HEIGHT as f32 - top,
            ];
            assert!(texel.iter().all(|t| (-0.01..=32.01).contains(t)));
            let [r, g, b, alpha] = vertex.color;
            assert!(r <= 0.5 && (g * 2.0 - r).abs() < 1e-6 && (b * 4.0 - r).abs() < 1e-6);
            assert_eq!(alpha, ONE_SIDED);
            assert_eq!(vertex.hurt, [0; 4]);
        }
    }

    #[test]
    fn a_glowing_hat_ignores_the_light_and_adds_only_the_sides_that_are_seen() {
        let (parts, _) = standing("minecraft:player");
        let bright = drawn(&halo(0.1), &wearer(parts, 1.0));
        let dark = drawn(&halo(0.1), &wearer(parts, 0.1));
        assert_eq!(bright.opaque.boxes().len(), 1);
        let light = |mesh: &EntityMeshV774| mesh.vertices().iter().map(|v| v.color[0]).collect();
        let (bright_light, dark_light): (Vec<f32>, Vec<f32>) = (light(&bright), light(&dark));
        assert_eq!(bright_light, dark_light);
        assert!(dark_light.iter().all(|&level| level > 0.5));

        // Two or three sides of a box are seen from anywhere, and the glow has two shells.
        let sides = bright.charge_vertices.len() / 4;
        assert!((2..=6).contains(&sides), "{sides}");
        let glow = Animation::HALO.brightness(0.1).unwrap();
        for vertex in &bright.charge_vertices {
            let added = vertex.behind * CHARGE;
            assert!(
                AURA.iter()
                    .any(|(_, strength)| (strength * glow * glow - added).abs() < 1e-6)
            );
            assert!(vertex.uv.iter().all(|c| (0.0..1.0).contains(c)));
        }
        let sparks = &bright.translucent_vertices;
        assert!(!sparks.is_empty());
        assert!(sparks.len() <= usize::from(Animation::HALO.sparkles) * 3 * 4);
        let white = cosmetic_white_at(FIRST).map(|texel| texel as f32 + 0.5);
        for vertex in sparks {
            assert_eq!(vertex.uv[0] * SHEET_SIZE as f32, white[0]);
            assert!((vertex.uv[1] * SHEET_HEIGHT as f32 - white[1]).abs() < 1e-3);
            assert!(vertex.color[3] > 0.1 && vertex.color[3] <= 1.0);
        }
    }

    #[test]
    fn a_glowing_entity_has_the_hat_in_its_outline_but_not_the_light_around_it() {
        let (parts, _) = standing("minecraft:player");
        let mut mesh = EntityMeshV774::default();
        mesh.set_outline(Some(0xffffff));
        mesh.push_cosmetic(&halo(0.1), &wearer(parts, 1.0), FIRST, &mut Vec::new());
        mesh.set_outline(None);
        assert_eq!(mesh.glow.vertices.len(), 24);
    }

    /// A screen draws the opaque list and the charges, so there is nothing in the others.
    #[test]
    fn a_screen_gets_all_of_a_moving_hat() {
        let scale = Mat4::from_scale(Vec3::splat(30.0));
        let parts = standing("minecraft:player").0.map(|part| scale * part);
        let mut mesh = EntityMeshV774::default();
        mesh.set_gui_lamps(true);
        mesh.push_cosmetic(&halo(0.1), &wearer(parts, 1.0), FIRST, &mut Vec::new());
        assert!(mesh.translucent_vertices.is_empty());
        assert!(!mesh.charge_vertices.is_empty());
        assert!(mesh.vertices().len() > 24);
    }

    #[test]
    fn the_textures_and_the_white_texel_have_places_of_their_own() {
        let mut taken = std::collections::HashSet::new();
        for index in 0..COSMETIC_PLACES {
            let [x, y] = cosmetic_texture_at(FIRST, index);
            assert!(taken.insert([x, y]));
            let cell = |x: u32, y: u32| y / CELL_SIZE * (SHEET_SIZE / CELL_SIZE) + x / CELL_SIZE;
            let last = cell(x + COSMETIC_TEXTURE_SIZE - 1, y + COSMETIC_TEXTURE_SIZE - 1);
            assert_eq!(cell(x, y), last);
            assert!((u32::from(FIRST)..u32::from(FIRST + COSMETIC_CELLS - 1)).contains(&last));
        }
        assert!(!taken.contains(&cosmetic_white_at(FIRST)));
    }
}
