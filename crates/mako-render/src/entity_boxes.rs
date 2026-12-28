//! Whole entity boxes sent to the GPU as one record each; `entity_records.wgsl` turns a record
//! into the box's faces.

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3};
use mako_assets::{ARMOUR_HEIGHT, ARMOUR_WIDTH};

use crate::entities::{EntityVertex, sheet_uv};
use crate::player_model::{
    FACE_POINTS, PIXEL, PartKind, SkinBox, box_points, box_uvs, entity_lights, lit,
};
use crate::ui::Color;

/// A box the vertex shader `vs_box` turns into the 24 vertices of its faces.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct BoxInstance {
    /// The columns of the matrix that takes the box, in blocks, to where it stands.
    matrix: [[f32; 3]; 4],
    /// The near corner and the size in pixels, and how far the box grows on every side.
    origin: [f32; 3],
    grow: f32,
    size: [f32; 3],
    hurt: f32,
    color: Color,
    /// The light of the place; for a glow the scroll of its texture in texels.
    lamp: [f32; 3],
    /// Where its texture starts on the sheet, then where the box starts in the texture, moved by
    /// `PLACE_BIAS`. The flags are above the third.
    place: [u16; 4],
}

pub(crate) const BOX_SIZE: usize = std::mem::size_of::<BoxInstance>();
const BOX_ATTRIBUTES: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3,
    4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x3, 8 => Uint16x4
];
pub(crate) const QUADS_PER_BOX: u32 = 6;

/// One record per instance, read by `vs_box`.
pub(crate) const BOX_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: BOX_SIZE as u64,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &BOX_ATTRIBUTES,
};

/// Some textures of 1.8.9 start left of or above their picture.
const PLACE_BIAS: f32 = 2048.0;
const PLACE_MASK: u16 = 0x0fff;
const GLINT: u16 = 1 << 12;
const GLOW: u16 = 2 << 12;
const MIRRORED: u16 = 4 << 12;
const TEXTURED: u16 = 8 << 12;
/// Marks worn armour for `fs_glint`, which draws it at other angles and a third of the scale.
pub(crate) const WORN_GLINT: f32 = 0.5;

/// The light on the six faces of a box, in the order of `FACE_POINTS`.
pub(crate) fn box_lights(m: &Mat4, light: Mat3) -> [f32; 6] {
    // Opposite faces share their normal up to the sign, so each axis is worked out once.
    let [(x, neg_x), (y, neg_y), (z, neg_z)] = [Vec3::X, Vec3::Y, Vec3::Z]
        .map(|axis| entity_lights(light * m.transform_vector3(axis).normalize_or_zero()));
    [neg_z, z, neg_x, x, neg_y, y]
}

impl BoxInstance {
    /// `None` for a box a record cannot hold.
    fn new(b: &SkinBox, m: &Mat4, origin: (u32, u32), flags: u16) -> Option<Self> {
        let place = |c: f32| {
            let moved = c + PLACE_BIAS;
            let fits = moved.fract() == 0.0 && (0.0..=f32::from(PLACE_MASK)).contains(&moved);
            fits.then_some(moved as u16)
        };
        if !m.is_finite() {
            return None;
        }
        let mirrored = if b.mirror { MIRRORED } else { 0 };
        Some(Self {
            matrix: [m.x_axis, m.y_axis, m.z_axis, m.w_axis].map(|c| c.truncate().to_array()),
            origin: b.origin.to_array(),
            grow: b.inflate,
            size: b.size.to_array(),
            hurt: 0.0,
            color: [1.0; 4],
            lamp: [0.0; 3],
            place: [
                u16::try_from(origin.0).ok()?,
                u16::try_from(origin.1).ok()?,
                place(b.uv[0])? | flags | mirrored,
                place(b.uv[1])?,
            ],
        })
    }

    /// A box drawn by `fs_main`. `extra` is what its vertices would carry.
    pub(crate) fn lit(
        b: &SkinBox,
        m: &Mat4,
        origin: (u32, u32),
        color: Color,
        lamp: [f32; 3],
        [textured, hurt]: [f32; 2],
    ) -> Option<Self> {
        let flags = if textured == 1.0 {
            TEXTURED
        } else if textured == 0.0 {
            0
        } else {
            return None;
        };
        if !color.iter().chain(&lamp).all(|c| c.is_finite()) {
            return None;
        }
        Some(Self {
            hurt,
            color,
            lamp,
            ..Self::new(b, m, origin, flags)?
        })
    }

    /// The enchantment glint over this box, a piece of armour.
    pub(crate) fn glint(&self, [r, g, b]: [f32; 3]) -> Self {
        let [x, y, u, v] = self.place;
        Self {
            hurt: 0.0,
            color: [r, g, b, WORN_GLINT],
            lamp: [0.0; 3],
            place: [x, y, (u & (PLACE_MASK | MIRRORED)) | GLINT, v],
            ..*self
        }
    }

    /// A box drawn by `fs_emissive`.
    pub(crate) fn glow(
        b: &SkinBox,
        m: &Mat4,
        origin: (u32, u32),
        color: Color,
        [across, down]: [f32; 2],
    ) -> Option<Self> {
        Some(Self {
            color,
            lamp: [across, down, 0.0],
            ..Self::new(b, m, origin, GLOW)?
        })
    }

    /// What `vs_box` in entity_records.wgsl makes of this box, step for step.
    pub(crate) fn vertices(&self) -> [EntityVertex; 24] {
        let [x, y, u, v] = self.place;
        let origin = (u32::from(x), u32::from(y));
        let b = SkinBox {
            part: PartKind::Head,
            uv: [u & PLACE_MASK, v].map(|c| f32::from(c) - PLACE_BIAS),
            origin: self.origin.into(),
            size: self.size.into(),
            inflate: self.grow,
            outer: false,
            mirror: u & MIRRORED != 0,
        };
        let [x_axis, y_axis, z_axis, at] = self.matrix.map(Vec3::from);
        let m = Mat4::from_cols(
            x_axis.extend(0.0),
            y_axis.extend(0.0),
            z_axis.extend(0.0),
            at.extend(1.0),
        );
        let corners = box_points(&b).map(|c| m.transform_point3(c * PIXEL));
        let lights = box_lights(&m, Mat3::IDENTITY);
        let uvs = box_uvs(&b);
        std::array::from_fn(|index| {
            let (face, corner) = (index / 4, index % 4);
            let [u0, v0, u1, v1] = uvs[face];
            let [u, v] = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]][corner];
            let on_sheet = sheet_uv(origin, u, v);
            let (uv, color, extra) = if self.place[2] & GLINT != 0 {
                let across = [u / ARMOUR_WIDTH as f32, v / ARMOUR_HEIGHT as f32];
                (across, self.color, on_sheet)
            } else if self.place[2] & GLOW != 0 {
                let texel = [u + self.lamp[0], v + self.lamp[1]];
                (texel, self.color, [origin.0 as f32, origin.1 as f32])
            } else {
                let textured = f32::from(u8::from(self.place[2] & TEXTURED != 0));
                let color = lit(self.color, lights[face], self.lamp);
                (on_sheet, color, [textured, self.hurt])
            };
            EntityVertex {
                pos: corners[FACE_POINTS[face][corner]].to_array(),
                uv,
                color,
                extra,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player_model::{LIGHT_AMBIENT, LIGHT_DIFFUSE, entity_lamps};

    const SHADER: &str = include_str!("entity_records.wgsl");

    fn shape(uv: [f32; 2], size: Vec3) -> SkinBox {
        SkinBox {
            part: PartKind::Head,
            uv,
            origin: Vec3::new(-4.0, -8.0, -4.0),
            size,
            inflate: 0.5,
            outer: false,
            mirror: true,
        }
    }

    fn number(name: &str) -> f32 {
        let start = SHADER.split(&format!("const {name}: f32 = ")).nth(1);
        start.unwrap().split(';').next().unwrap().parse().unwrap()
    }

    #[test]
    fn a_record_is_a_ninth_of_the_vertices_it_stands_for() {
        assert_eq!(BOX_SIZE, 116);
        let end = BOX_ATTRIBUTES.last().unwrap();
        assert_eq!(end.offset + end.format.size(), BOX_SIZE as u64);
        assert!(BOX_SIZE * 9 <= 24 * std::mem::size_of::<EntityVertex>());
    }

    #[test]
    fn the_shader_and_the_records_agree_on_the_faces_and_the_light() {
        for face in FACE_POINTS {
            let row = face.map(|point| format!("{point}u")).join(", ");
            assert!(SHADER.contains(&format!("    {row},\n")), "{row}");
        }
        // With a depth of 100 and a width of 1 every place across names both.
        let flat = SkinBox {
            mirror: false,
            ..shape([0.0; 2], Vec3::new(1.0, 1.0, 100.0))
        };
        for (face, [left, _, right, _]) in box_uvs(&flat).into_iter().enumerate() {
            let parts = [left, right].map(|u| ((u / 100.0).floor(), u % 100.0));
            let [(d0, w0), (d1, w1)] = parts;
            let row = format!("    vec4<f32>({d0:.1}, {w0:.1}, {d1:.1}, {w1:.1}),\n");
            assert!(SHADER.contains(&row), "face {face}: {row}");
        }
        let [first, second] = entity_lamps();
        let lamp = Vec3::new(number("LAMP_X"), number("LAMP_Y"), number("LAMP_Z"));
        assert!((lamp * Vec3::new(1.0, 1.0, -1.0) - first).length() < 1e-6);
        assert!((lamp * Vec3::new(-1.0, 1.0, 1.0) - second).length() < 1e-6);
        assert_eq!(number("LIGHT_AMBIENT"), LIGHT_AMBIENT);
        assert_eq!(number("LIGHT_DIFFUSE"), LIGHT_DIFFUSE);
        assert_eq!(number("PLACE_BIAS"), PLACE_BIAS);
        assert!(SHADER.contains(&format!("vec2<f32>({ARMOUR_WIDTH}.0, {ARMOUR_HEIGHT}.0)")));
    }

    #[test]
    fn a_box_that_no_record_holds_is_refused() {
        let color = [1.0; 4];
        let lamp = [1.0; 3];
        let build = |uv, m: Mat4, color, extra| {
            BoxInstance::lit(&shape(uv, Vec3::ONE), &m, (64, 8000), color, lamp, extra)
        };
        let m = Mat4::IDENTITY;
        assert!(build([-56.0, 0.0], m, color, [1.0, 0.3]).is_some());
        assert!(build([0.5, 0.0], m, color, [1.0, 0.0]).is_none());
        assert!(build([4096.0, 0.0], m, color, [1.0, 0.0]).is_none());
        assert!(build([0.0, 0.0], m, color, [2.0, 0.0]).is_none());
        assert!(build([0.0, 0.0], m, [f32::NAN; 4], [1.0, 0.0]).is_none());
        let lost = Mat4::from_translation(Vec3::new(f32::NAN, 0.0, 0.0));
        assert!(build([0.0, 0.0], lost, color, [1.0, 0.0]).is_none());
    }

    #[test]
    fn a_glint_lies_on_its_box() {
        let m = Mat4::from_rotation_y(0.7);
        let b = shape([16.0, 16.0], Vec3::new(8.0, 12.0, 4.0));
        let armour = BoxInstance::lit(&b, &m, (128, 768), [1.0; 4], [0.5; 3], [1.0, 0.3]).unwrap();
        let glint = armour.glint([0.1, 0.2, 0.3]);
        for (a, g) in armour.vertices().iter().zip(glint.vertices()) {
            assert_eq!(a.pos, g.pos);
            assert_eq!(a.uv, g.extra);
            assert_eq!(g.color, [0.1, 0.2, 0.3, WORN_GLINT]);
        }
    }
}
