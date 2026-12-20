//! The player model the inventory shows in its preview box: the player in the default stance,
//! turned and nodded towards the mouse, wearing the skin and the worn armour.
//!
//! The GUI has no 3D pass for the 1.21.11 sheet, so like the smithing table's stand
//! (`v774_gui_stand`) the picture is drawn by a small software rasteriser into one image that
//! the screen shows through a dynamic atlas region, redrawn only when the skin, the armour or
//! the look changes. The model boxes, the skeleton and the inventory look are the ones the
//! 1.8.9 client shares (`mako_render::player_model`).

use glam::{Mat4, Vec3};
use mako_assets::Image;
use mako_render::player_model::{
    INVENTORY_MODEL_SCALE, InventoryLook, PARTS, PIXEL, PlayerPose, armour_boxes, box_faces,
    entity_shade, root_matrix, skin_boxes,
};
use mako_world::SkinModel;

use crate::v774_gui_stand::Canvas;

/// The GUI pixels the picture covers (the preview box) and its pixels per GUI pixel.
pub const WIDTH: u32 = 49;
pub const HEIGHT: u32 = 70;
pub const DETAIL: u32 = 4;
/// The player's feet in the box (GUI pixels), measured on the real frame.
const FEET: (f32, f32) = (24.5, 61.0);
const SCALE: f32 = INVENTORY_MODEL_SCALE;

/// One worn armour piece: its slot (0 boots, 1 leggings, 2 chestplate, 3 helmet, as
/// `player_model::armour_boxes` numbers them) and the 64 x 32 layer texture.
pub struct Worn<'a> {
    pub slot: usize,
    pub texture: &'a Image,
}

/// Draws the player with the mouse `(dx, dy)` GUI pixels from the player's look point.
pub fn render(skin: &Image, model: SkinModel, worn: &[Worn<'_>], mouse: (f32, f32)) -> Image {
    render_with(skin, model, worn, mouse, SCALE, FEET)
}

pub fn render_with(
    skin: &Image,
    model: SkinModel,
    worn: &[Worn<'_>],
    mouse: (f32, f32),
    scale: f32,
    feet: (f32, f32),
) -> Image {
    let (width, height) = ((WIDTH * DETAIL) as usize, (HEIGHT * DETAIL) as usize);
    let mut canvas = Canvas::new(width, height);
    let look = InventoryLook::new(mouse.0, mouse.1);
    let pose = PlayerPose {
        head_yaw: look.head_yaw,
        head_pitch: look.head_pitch,
        ..PlayerPose::default()
    };
    let skeleton = pose.skeleton(model);
    let detail = DETAIL as f32;
    // Model units to picture pixels: y down on the screen, the feet at `feet`.
    let screen = Mat4::from_translation(Vec3::new(feet.0 * detail, feet.1 * detail, 0.0))
        * Mat4::from_scale(Vec3::new(-scale * detail, scale * detail, scale * detail))
        * Mat4::from_rotation_z(std::f32::consts::PI)
        * Mat4::from_rotation_x(look.tilt.to_radians());
    let root = screen * root_matrix(Vec3::ZERO, look.body_yaw, false);
    let tex = [skin.width as f32, skin.height as f32];
    // The base boxes first, then the outer layer, so the overlay sits on top.
    let boxes = skin_boxes(model);
    for outer in [false, true] {
        for part in PARTS {
            let joint = root * skeleton.joint(part).matrix();
            for skin_box in boxes.iter().filter(|b| b.part == part && b.outer == outer) {
                for face in box_faces(skin_box) {
                    let corners: [Vec3; 4] =
                        std::array::from_fn(|i| joint.transform_point3(face.corners[i] * PIXEL));
                    let normal = joint.transform_vector3(face.normal);
                    // Faces turned away from the viewer are not drawn.
                    if normal.z <= 0.0 {
                        continue;
                    }
                    let [u0, v0, u1, v1] = face.uv;
                    let uvs =
                        [[u0, v0], [u1, v0], [u1, v1], [u0, v1]].map(|[u, v]| [u / 64.0, v / 64.0]);
                    canvas.quad(corners, uvs, skin, tex, entity_shade(normal));
                }
            }
        }
    }
    for piece in worn {
        let armour_tex = [piece.texture.width as f32, piece.texture.height as f32];
        for armour_box in armour_boxes(piece.slot) {
            let joint = root * skeleton.joint(armour_box.part).matrix();
            for face in box_faces(armour_box) {
                let corners: [Vec3; 4] =
                    std::array::from_fn(|i| joint.transform_point3(face.corners[i] * PIXEL));
                let normal = joint.transform_vector3(face.normal);
                if normal.z <= 0.0 {
                    continue;
                }
                let [u0, v0, u1, v1] = face.uv;
                let uvs = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]
                    .map(|[u, v]| [u / armour_tex[0], v / armour_tex[1]]);
                canvas.quad(
                    corners,
                    uvs,
                    piece.texture,
                    armour_tex,
                    entity_shade(normal),
                );
            }
        }
    }
    canvas.into_image()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin() -> Image {
        Image {
            width: 64,
            height: 64,
            rgba: [180, 120, 90, 255].repeat(64 * 64),
        }
    }

    #[test]
    fn the_player_fills_part_of_the_box_and_keeps_its_feet_inside() {
        let picture = render(&skin(), SkinModel::Slim, &[], (0.0, 0.0));
        assert_eq!(
            (picture.width, picture.height),
            (WIDTH * DETAIL, HEIGHT * DETAIL)
        );
        let width = picture.width as usize;
        let opaque = |x: usize, y: usize| picture.rgba[(y * width + x) * 4 + 3] == 255;
        let count = picture.rgba.chunks(4).filter(|px| px[3] == 255).count();
        assert!(count > 1500, "{count}");
        assert!(count < picture.rgba.len() / 8, "{count}");
        // The middle column holds the body from the head down to the feet.
        let column = (WIDTH * DETAIL / 2) as usize;
        let rows: Vec<usize> = (0..picture.height as usize)
            .filter(|&y| opaque(column, y))
            .collect();
        assert!(rows.len() > 150);
        assert!(*rows.first().unwrap() > 0 && *rows.last().unwrap() < picture.height as usize - 1);
    }

    #[test]
    fn armour_covers_more_of_the_player() {
        let bare = render(&skin(), SkinModel::Classic, &[], (0.0, 0.0));
        let plate = Image {
            width: 64,
            height: 32,
            rgba: [90, 90, 200, 255].repeat(64 * 32),
        };
        let worn: Vec<Worn> = (0..4)
            .map(|slot| Worn {
                slot,
                texture: &plate,
            })
            .collect();
        let armoured = render(&skin(), SkinModel::Classic, &worn, (0.0, 0.0));
        let blue = |image: &Image| {
            image
                .rgba
                .chunks(4)
                .filter(|px| px[3] == 255 && px[2] > px[0] + 40)
                .count()
        };
        assert_eq!(blue(&bare), 0);
        assert!(blue(&armoured) > 500, "{}", blue(&armoured));
    }

    #[test]
    fn the_mouse_turns_the_player() {
        let straight = render(&skin(), SkinModel::Classic, &[], (0.0, 0.0));
        let turned = render(&skin(), SkinModel::Classic, &[], (60.0, 0.0));
        assert_ne!(straight.rgba, turned.rgba);
    }

    /// Prints the picture (raw RGBA base64) for fitting offline against a real frame.
    #[test]
    #[ignore]
    fn dump_picture() {
        let Ok(dir) = mako_assets::MinecraftDir::locate() else {
            return;
        };
        let Ok(mut jar) = dir.version("1.21.11") else {
            return;
        };
        let bytes = jar
            .read("assets/minecraft/textures/entity/player/slim/ari.png")
            .or_else(|_| jar.read("assets/minecraft/textures/entity/player/slim/alex.png"))
            .unwrap();
        let skin = mako_assets::decode_png(&bytes).unwrap();
        let picture = render(&skin, SkinModel::Slim, &[], (-40.0, -10.0));
        let path =
            std::env::var("MAKO_DUMP_PREVIEW").unwrap_or_else(|_| "/tmp/preview.rgba".into());
        std::fs::write(path, &picture.rgba).unwrap();
        println!("{} {}", picture.width, picture.height);
    }
}
