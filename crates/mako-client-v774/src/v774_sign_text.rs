//! The text on placed signs, from Block Entity Data: four lines per side,
//! the side's dye colour, glowing text with its outline.
//!
//! The board shapes are static block models (`mako_render::v774::block_entities`);
//! the text goes through the label pass of the entity mesh, lying on the
//! board. Sizes follow the sign board: a font pixel is 1/96 block on a
//! standing or wall sign (the board is one block wide and takes 90 pixels of
//! text, lines 10 pixels apart); hanging signs use their own numbers, see the
//! constants. Text shows within 64 blocks, like the real client (real frames show it on signs 15
//! to 63.6 blocks away; at 76 the whole sign is gone: scenarios `40_sign_range` to `45_sign_range_76`).

use std::collections::HashMap;

use glam::{DVec3, Vec3};
use mako_protocol::v774::nbt::Nbt;
use mako_render::v774::block_entities::{SignKind, rotation_degrees, sign_of};
use mako_render::v774::letters::WorldLetter;
use mako_render::{Camera, EntityMesh, LabelLine, WorldTextPlane, rgb};
use mako_world_v774::{BlockRegistry, World};
use rustc_hash::FxHashMap;

use crate::font::BitmapFont;
use crate::v774_chat::flatten_in;
use crate::v774_game::near::{Kind, NearBlocks};
use crate::v774_world_letters::{Fonts, Row, WorldLetters};

type Lang = HashMap<String, String>;

const SIGN_LINES: usize = 4;
/// Sign text shows within this many blocks.
const TEXT_RANGE: f64 = 64.0;
/// Standing and wall signs: font pixel in blocks (1/64 of the model, which is drawn 2/3 size).
const PX: f32 = 0.015_625 * 2.0 / 3.0;
const LINE_HEIGHT: f32 = 10.0;
const MAX_WIDTH: f32 = 90.0;
/// Hanging signs: a smaller board, lines 9 pixels apart and 60 wide.
const HANGING_PX: f32 = 0.015_625 * 0.9;
const HANGING_LINE_HEIGHT: f32 = 9.0;
const HANGING_MAX_WIDTH: f32 = 60.0;
/// Text centre above the block floor and in front of the board's middle plane, in blocks.
const STANDING_CENTER_Y: f32 = 0.833_333_3;
const WALL_CENTER_Y: f32 = 0.520_833_3;
const HANGING_CENTER_Y: f32 = 0.3125;
const STANDING_FRONT: f32 = 0.046_666_667;
/// A wall sign's board sits against the wall: its middle plane is this far from the block centre.
const WALL_BACK: f32 = 0.4375;
const HANGING_FRONT: f32 = 0.0625 + 0.005;
const LIFT: f32 = 0.005;
/// The colours dyes give to the text of a sign, which are not those of dyed wool. They are named
/// colours, told by what the real client draws (`1.21.11-shots-fonts`, frame `sign_dyes`, run
/// 52960044444).
const DYE_TEXT: [(&str, u32); 16] = [
    ("white", 0xffffff),
    ("orange", 0xff681f),
    ("magenta", 0xff00ff),
    ("light_blue", 0x9ac0cd),
    ("yellow", 0xffff00),
    ("lime", 0xbfff00),
    ("pink", 0xff69b4),
    ("gray", 0x808080),
    ("light_gray", 0xd3d3d3),
    ("cyan", 0x00ffff),
    ("purple", 0xa020f0),
    ("blue", 0x0000ff),
    ("brown", 0x8b4513),
    ("green", 0x00ff00),
    ("red", 0xff0000),
    ("black", 0x000000),
];
/// The outline of glowing black text.
const BLACK_OUTLINE: u32 = 0xf0ebcc;
const DARKEN: f32 = 0.4;
const MAX_CACHED: usize = 512;

fn dye_rgb(name: &str) -> u32 {
    DYE_TEXT
        .iter()
        .find(|(dye, _)| *dye == name.strip_prefix("minecraft:").unwrap_or(name))
        .map_or(0, |(_, color)| *color)
}

fn darken(color: u32) -> u32 {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xff) as f32 * DARKEN;
        (value as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

#[derive(Debug)]
struct Side {
    lines: [Row; SIGN_LINES],
    glow: bool,
    /// The outline of glowing text.
    outline: u32,
}

#[derive(Debug)]
struct Cached {
    data: Nbt,
    sides: [Side; 2],
    seen: u64,
}

/// What the sign text reads each frame.
pub struct SignScene<'a> {
    pub world: &'a World,
    pub registry: &'a BlockRegistry,
    /// Found with the eye of `camera` as the view.
    pub near: &'a NearBlocks,
    pub camera: &'a Camera,
    pub lang: &'a Lang,
}

#[derive(Debug)]
pub struct SignTexts {
    font: BitmapFont,
    /// The round of the letters the texts belong to.
    round: u64,
    cache: FxHashMap<[i32; 3], Cached>,
    frame: u64,
}

impl Default for SignTexts {
    fn default() -> Self {
        Self {
            font: BitmapFont::from_atlas(&[]),
            round: 0,
            cache: FxHashMap::default(),
            frame: 0,
        }
    }
}

impl SignTexts {
    pub fn set_font(&mut self, sheet: &mako_assets::Image) {
        self.font = BitmapFont::from_sheet(sheet);
        self.cache.clear();
    }

    /// Adds this frame's sign text to `mesh` (which the name tags cleared).
    pub fn fill(
        &mut self,
        scene: &SignScene<'_>,
        letters: &mut WorldLetters,
        mesh: &mut EntityMesh,
    ) {
        self.frame = self.frame.wrapping_add(1);
        if self.round != letters.round() {
            self.round = letters.round();
            self.cache.clear();
        }
        let eye = scene.camera.eye();
        let origin = scene.camera.render_origin().as_dvec3();
        mesh.set_origin(scene.camera.render_origin());
        for (pos, state) in scene.near.of(Kind::Sign) {
            let entry = scene.world.block_entity(pos[0], pos[1], pos[2]);
            let Some(data) = entry.and_then(|entry| entry.data.as_ref()) else {
                continue;
            };
            if data.get("front_text").is_none() {
                continue;
            }
            let center = DVec3::new(
                f64::from(pos[0]) + 0.5,
                f64::from(pos[1]) + 0.5,
                f64::from(pos[2]) + 0.5,
            );
            if center.distance_squared(eye) >= TEXT_RANGE * TEXT_RANGE {
                continue;
            }
            let (Some(block), Some(info)) =
                (scene.registry.block(state), scene.registry.state(state))
            else {
                continue;
            };
            let Some((_, kind)) = sign_of(&block.short_name) else {
                continue;
            };
            if !self.refresh(pos, data, scene.lang, letters) {
                continue;
            }
            let Some(cached) = self.cache.get_mut(&pos) else {
                continue;
            };
            cached.seen = self.frame;
            let base = (DVec3::new(f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2]))
                - origin)
                .as_vec3();
            let (front, back) = faces(kind, &info.properties);
            for (side, normal) in cached.sides.iter().zip([front, back]) {
                draw_side(side, kind, base, normal, mesh);
            }
        }
        if self.cache.len() > MAX_CACHED {
            let frame = self.frame;
            self.cache.retain(|_, c| c.seen == frame);
        }
    }

    fn refresh(
        &mut self,
        pos: [i32; 3],
        data: &Nbt,
        lang: &Lang,
        letters: &mut WorldLetters,
    ) -> bool {
        if self.cache.get(&pos).is_some_and(|c| &c.data == data) {
            return true;
        }
        let sides = [
            self.side(data.get("front_text"), lang, letters),
            self.side(data.get("back_text"), lang, letters),
        ];
        self.cache.insert(
            pos,
            Cached {
                data: data.clone(),
                sides,
                seen: self.frame,
            },
        );
        true
    }

    fn side(&self, text: Option<&Nbt>, lang: &Lang, letters: &mut WorldLetters) -> Side {
        let color_name = text
            .and_then(|t| t.get("color"))
            .and_then(Nbt::as_str)
            .unwrap_or("black");
        let glow = matches!(
            text.and_then(|t| t.get("has_glowing_text")),
            Some(Nbt::Byte(1))
        );
        let dye = dye_rgb(color_name);
        let (base, outline) = if glow {
            let outline = if dye == 0 { BLACK_OUTLINE } else { darken(dye) };
            (dye, outline)
        } else {
            (darken(dye), 0)
        };
        let messages: &[Nbt] = match text.and_then(|t| t.get("messages")) {
            Some(Nbt::List(list)) => list,
            _ => &[],
        };
        let mut fonts = Fonts {
            sheet: &self.font,
            letters,
        };
        let lines = std::array::from_fn(|i| {
            messages
                .get(i)
                .map(|message| fonts.row(&flatten_in(message, lang, base), false))
                .unwrap_or_default()
        });
        Side {
            lines,
            glow,
            outline,
        }
    }
}

/// Where one side of a sign's text sits: the point on the board it is centred
/// on (relative to the block corner) and the direction it faces.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Face {
    center: Vec3,
    normal: Vec3,
}

/// The front and back text faces of a sign block.
fn faces(kind: SignKind, properties: &[(Box<str>, Box<str>)]) -> (Face, Face) {
    let property = |key: &str| {
        properties
            .iter()
            .find(|(name, _)| name.as_ref() == key)
            .map(|(_, value)| value.as_ref())
    };
    let (normal, plane, y, front) = match kind {
        SignKind::Standing | SignKind::Hanging => {
            let angle = rotation_degrees(properties).to_radians();
            let normal = Vec3::new(angle.sin(), 0.0, angle.cos());
            if kind == SignKind::Standing {
                (normal, 0.0, STANDING_CENTER_Y, STANDING_FRONT)
            } else {
                (normal, 0.0, HANGING_CENTER_Y, HANGING_FRONT)
            }
        }
        SignKind::Wall | SignKind::WallHanging => {
            let normal = match property("facing") {
                Some("north") => Vec3::NEG_Z,
                Some("east") => Vec3::X,
                Some("west") => Vec3::NEG_X,
                _ => Vec3::Z,
            };
            if kind == SignKind::Wall {
                (normal, -WALL_BACK, WALL_CENTER_Y, STANDING_FRONT)
            } else {
                (normal, 0.0, HANGING_CENTER_Y, HANGING_FRONT)
            }
        }
    };
    let middle = Vec3::new(0.5, y, 0.5) + normal * plane;
    (
        Face {
            center: middle + normal * front,
            normal,
        },
        Face {
            center: middle - normal * front,
            normal: -normal,
        },
    )
}

fn draw_side(side: &Side, kind: SignKind, base: Vec3, face: Face, mesh: &mut EntityMesh) {
    let hanging = matches!(kind, SignKind::Hanging | SignKind::WallHanging);
    let (px, line_height, max_width) = if hanging {
        (HANGING_PX, HANGING_LINE_HEIGHT, HANGING_MAX_WIDTH)
    } else {
        (PX, LINE_HEIGHT, MAX_WIDTH)
    };
    let right = Vec3::Y.cross(face.normal);
    let outline = side.glow.then(|| rgb(side.outline));
    for (index, line) in side.lines.iter().enumerate() {
        if line.width <= 0.0 {
            continue;
        }
        let top = (index as f32 - SIGN_LINES as f32 / 2.0) * line_height;
        let left = -line.width.min(max_width) / 2.0;
        let plane = WorldTextPlane {
            anchor: base + face.center - Vec3::Y * (top * px),
            right,
            up: Vec3::Y,
            px,
            lift: face.normal * LIFT,
        };
        let mut draw = |part: &Row, outline| {
            let (letters, strokes) = part.content();
            mesh.world_text(
                plane,
                letters
                    .filter(move |letter| letter.x + left + max_width / 2.0 <= max_width)
                    .map(move |letter| WorldLetter {
                        x: letter.x + left,
                        ..letter
                    }),
                strokes.map(move |l| LabelLine {
                    from: l.from + left,
                    to: l.to + left,
                    ..l
                }),
                outline,
            );
        };
        if let Some(shadow) = &line.shadow {
            // It lies on the outline of the letters (`1.21.11-shots-fonts`, frame `world_shadow`).
            if outline.is_some() {
                draw(line, outline);
            }
            draw(shadow, None);
            draw(line, None);
        } else {
            draw(line, outline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Vec<(Box<str>, Box<str>)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    }

    #[test]
    fn a_sign_draws_letters_beyond_the_sheet() {
        use crate::v774_world_letters::{sheet_codes, test_letters};
        let messages = ["ěé»", "Hi", "", ""].map(|line| Nbt::String(line.into()));
        let text = Nbt::Compound(vec![("messages".into(), Nbt::List(messages.into()))]);
        let mut letters = test_letters("ěé»");
        let signs = SignTexts::default();
        let side = signs.side(Some(&text), &Lang::new(), &mut letters);
        assert_eq!(sheet_codes(&side.lines[0]), [None; 3]);
        assert_eq!(side.lines[0].width, 9.0);
        assert_eq!(sheet_codes(&side.lines[1]), [Some('H'), Some('i')]);
        let mut mesh = EntityMesh::default();
        let (front, _) = faces(SignKind::Standing, &props(&[("rotation", "0")]));
        draw_side(&side, SignKind::Standing, Vec3::ZERO, front, &mut mesh);
        assert!(!mesh.is_empty());
    }

    /// `1.21.11-shots-fonts`, frame `world_shadow`.
    #[test]
    fn the_shadow_of_a_glowing_sign_lies_on_the_outline() {
        use crate::v774_world_letters::test_letters;
        let quads = |shadow: Option<i32>| {
            let mut line = vec![("text".into(), Nbt::String("é".into()))];
            line.extend(shadow.map(|color| ("shadow_color".into(), Nbt::Int(color))));
            let text = Nbt::Compound(vec![
                ("messages".into(), Nbt::List(vec![Nbt::Compound(line)])),
                ("has_glowing_text".into(), Nbt::Byte(1)),
            ]);
            let mut letters = test_letters("é");
            let side = SignTexts::default().side(Some(&text), &Lang::new(), &mut letters);
            let mut mesh = EntityMesh::default();
            let (front, _) = faces(SignKind::Standing, &props(&[("rotation", "0")]));
            draw_side(&side, SignKind::Standing, Vec3::ZERO, front, &mut mesh);
            mesh.quad_count()
        };
        assert_eq!(quads(None), 9, "eight around the letter and the letter");
        // The letter once more, over its shadow.
        assert_eq!(quads(Some(-65536)), 11);
        assert_eq!(quads(Some(0)), 9);
    }

    #[test]
    fn dye_colours_darken_to_four_tenths() {
        assert_eq!(dye_rgb("minecraft:orange"), 0xff681f);
        assert_eq!(darken(0xff681f), 0x66_290c);
        assert_eq!(dye_rgb("black"), 0);
        assert_eq!(dye_rgb("nonsense"), 0);
    }

    #[test]
    fn a_south_facing_standing_sign_reads_left_to_right_along_x() {
        let (front, back) = faces(SignKind::Standing, &props(&[("rotation", "0")]));
        assert!((front.normal - Vec3::Z).length() < 1e-5);
        assert!(back.normal.z < 0.0);
        assert!(front.center.z > 0.5 && back.center.z < 0.5);
        assert!((Vec3::Y.cross(front.normal) - Vec3::X).length() < 1e-5);
    }

    #[test]
    fn rotation_eight_faces_north_and_four_faces_west() {
        let (north, _) = faces(SignKind::Standing, &props(&[("rotation", "8")]));
        assert!(north.normal.z < -0.99);
        let (west, _) = faces(SignKind::Standing, &props(&[("rotation", "4")]));
        assert!(west.normal.x < -0.99);
    }

    #[test]
    fn a_wall_sign_sits_against_the_wall_behind_it() {
        let (front, _) = faces(SignKind::Wall, &props(&[("facing", "north")]));
        assert!(front.normal.z < 0.0);
        // The wall is on the south side, so the board is near z = 1.
        assert!(front.center.z > 0.85);
    }
}
