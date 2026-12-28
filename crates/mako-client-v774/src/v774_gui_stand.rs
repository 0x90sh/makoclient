//! The armor stand the smithing table shows beside its slots: the stand model, turned and
//! tilted, wearing the armour the result slot holds.
//!
//! The GUI has no 3D pass for the 1.21.11 entity sheet, so the stand is drawn by a small
//! software rasteriser into one image that the screen shows through a dynamic atlas region. It
//! runs only when the picture changes (another result), never per frame. The model quads come
//! from `mako_render::v774::mob_models`; the textures are the player's own jar.

use glam::{Mat4, Vec3};
use mako_assets::Image;
use mako_render::v774::entities::gui_shade;
use mako_render::v774::mob_models::{ArmourPiece, MAX_PARTS, MobPose, MobQuad, mob_model};

/// The GUI pixels the picture covers, and the picture's pixels per GUI pixel.
pub const WIDTH: u32 = 56;
pub const HEIGHT: u32 = 80;
pub const DETAIL: u32 = 4;
/// The stand's feet in the picture (GUI pixels) and the size of a block (GUI pixels). With the
/// turn and tilt below and the stand's default pose, 4 of the 2096 pixels of the real stand's
/// outline are off (oracle run 52209611086, `smithing_template_ticks`).
const FEET: (f32, f32) = (29.0, 67.0);
const BLOCK: f32 = 25.0;
/// The stand turned by this much and seen from this far above (degrees).
const YAW: f32 = 30.0;
const PITCH: f32 = 25.0;

/// The armour of one piece: the 64 x 32 layer texture it uses.
pub struct Worn<'a> {
    pub piece: ArmourPiece,
    pub texture: &'a Image,
}

/// The colour of undyed leather armour (Minecraft Wiki, Leather armor: #A06540).
pub const LEATHER_DEFAULT: i32 = 0xa06540;

/// `texture` with every pixel multiplied by `rgb`.
pub fn tint(texture: &Image, rgb: i32) -> Image {
    let [r, g, b] = [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff];
    let mut out = texture.clone();
    for pixel in out.rgba.as_chunks_mut::<4>().0 {
        pixel[0] = (u32::from(pixel[0]) * r as u32 / 255) as u8;
        pixel[1] = (u32::from(pixel[1]) * g as u32 / 255) as u8;
        pixel[2] = (u32::from(pixel[2]) * b as u32 / 255) as u8;
    }
    out
}

/// A grey trim pattern recoloured: each pixel that equals entry `i` of the key palette takes
/// entry `i` of the material's palette (both are one row of 8 pixels).
pub fn recolour(grey: &Image, key: &Image, colours: &Image) -> Image {
    let width = key.width.min(colours.width) as usize;
    let mut out = grey.clone();
    for pixel in out.rgba.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            continue;
        }
        let from = (0..width).find(|&i| key.rgba[i * 4..i * 4 + 3] == pixel[..3]);
        if let Some(i) = from {
            pixel[..3].copy_from_slice(&colours.rgba[i * 4..i * 4 + 3]);
        }
    }
    out
}

/// The equipment texture name of an armour item (`netherite_chestplate` is the piece `Chest`
/// of material `netherite`; the leggings use a second texture) or `None` for any other item.
pub fn armour_of(item: &str) -> Option<(ArmourPiece, &'static str, String)> {
    let short = item.strip_prefix("minecraft:").unwrap_or(item);
    let (material, piece, kind) = [
        ("_helmet", ArmourPiece::Head, "humanoid"),
        ("_chestplate", ArmourPiece::Chest, "humanoid"),
        ("_leggings", ArmourPiece::Legs, "humanoid_leggings"),
        ("_boots", ArmourPiece::Feet, "humanoid"),
    ]
    .iter()
    .find_map(|(suffix, piece, kind)| Some((short.strip_suffix(suffix)?, *piece, *kind)))?;
    let material = match material {
        "golden" => "gold",
        "turtle" => "turtle_scute",
        "leather" | "chainmail" | "iron" | "diamond" | "netherite" | "copper" => material,
        _ => return None,
    };
    Some((
        piece,
        kind,
        format!("assets/minecraft/textures/entity/equipment/{kind}/{material}.png"),
    ))
}

/// Arm angles that replace the default pose (right x, y, z, then left), set by the shot harness
/// to fit the real client's pose; `None` in the game.
pub static ARMS: std::sync::Mutex<Option<[f32; 6]>> = std::sync::Mutex::new(None);

/// Draws the armor stand without its base plate, with arms, wearing `worn`.
pub fn render(stand: &Image, worn: &[Worn<'_>]) -> Image {
    render_with(stand, worn, YAW, PITCH, BLOCK, FEET)
}

/// [`render`] with the view given: turn and tilt in degrees, the size of a block and the
/// position of the stand's feet in GUI pixels.
pub fn render_with(
    stand: &Image,
    worn: &[Worn<'_>],
    yaw: f32,
    pitch: f32,
    block: f32,
    feet: (f32, f32),
) -> Image {
    let (width, height) = (WIDTH * DETAIL, HEIGHT * DETAIL);
    let mut canvas = Canvas {
        width: width as usize,
        height: height as usize,
        colour: vec![0; (width * height * 4) as usize],
        depth: vec![f32::MIN; (width * height) as usize],
    };
    let Some(model) = mob_model("minecraft:armor_stand") else {
        return canvas.into_image();
    };
    let mut poses = mako_render::v774::mob_models::DEFAULT_STAND_POSES;
    if let Some(a) = ARMS.lock().ok().and_then(|arms| *arms) {
        poses[3] = [a[0], a[1], a[2]];
        poses[2] = [a[3], a[4], a[5]];
    }
    let pose = MobPose {
        body_yaw: yaw,
        show_arms: true,
        show_base_plate: false,
        stand_poses: Some(poses),
        ..MobPose::default()
    };
    let mut quads = Vec::new();
    let mut mats = [Mat4::IDENTITY; MAX_PARTS];
    model.quads_and_parts(&pose, &mut quads, &mut mats);
    // Block units to picture pixels: tilted towards the viewer, y up on the screen.
    let tilt = Mat4::from_rotation_x(pitch.to_radians());
    let detail = DETAIL as f32;
    let place = Mat4::from_translation(Vec3::new(feet.0 * detail, feet.1 * detail, 0.0))
        * Mat4::from_scale(Vec3::new(block * detail, -block * detail, block * detail))
        * tilt;
    for quad in &quads {
        if quad.part == "base_plate" {
            continue;
        }
        canvas.draw(quad, stand, [64.0, 64.0], &place, &tilt, false);
    }
    let mut armour = Vec::new();
    for (layer, item) in worn.iter().enumerate() {
        // The stand's quads were laid out by `quads_and_parts`; armour wraps the same parts. Each
        // further layer (leather overlay, trim) sits a hair above the one below.
        if model.armour_quads(&mats, item.piece, layer as f32 * 0.002, &mut armour) {
            for quad in &armour {
                canvas.draw(quad, item.texture, [64.0, 32.0], &place, &tilt, true);
            }
        }
    }
    canvas.into_image()
}

struct Canvas {
    width: usize,
    height: usize,
    colour: Vec<u8>,
    depth: Vec<f32>,
}

impl Canvas {
    fn into_image(self) -> Image {
        Image {
            width: self.width as u32,
            height: self.height as u32,
            rgba: self.colour,
        }
    }

    fn draw(
        &mut self,
        quad: &MobQuad,
        texture: &Image,
        tex_size: [f32; 2],
        place: &Mat4,
        tilt: &Mat4,
        both_sides: bool,
    ) {
        let normal = tilt.transform_vector3(quad.normal);
        // Of a face turned away from the viewer (who looks along -z) only armour shows the inside:
        // behind the neck (oracle run 52309525330).
        if normal.z <= 0.0 && !both_sides {
            return;
        }
        // The screen's y runs down.
        let shade = gui_shade(Vec3::new(normal.x, -normal.y, normal.z));
        let p: [Vec3; 4] = std::array::from_fn(|i| place.transform_point3(quad.corners[i]));
        for tri in [[0, 1, 2], [0, 2, 3]] {
            self.triangle(
                [p[tri[0]], p[tri[1]], p[tri[2]]],
                [quad.uvs[tri[0]], quad.uvs[tri[1]], quad.uvs[tri[2]]],
                texture,
                tex_size,
                shade,
            );
        }
    }

    fn triangle(
        &mut self,
        p: [Vec3; 3],
        uv: [[f32; 2]; 3],
        texture: &Image,
        tex_size: [f32; 2],
        shade: f32,
    ) {
        let area = (p[1].x - p[0].x) * (p[2].y - p[0].y) - (p[2].x - p[0].x) * (p[1].y - p[0].y);
        if area.abs() < 1e-6 {
            return;
        }
        let min_x = p
            .iter()
            .map(|v| v.x)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let max_x = (p
            .iter()
            .map(|v| v.x)
            .fold(f32::MIN, f32::max)
            .ceil()
            .max(0.0) as usize)
            .min(self.width - 1);
        let min_y = p
            .iter()
            .map(|v| v.y)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let max_y = (p
            .iter()
            .map(|v| v.y)
            .fold(f32::MIN, f32::max)
            .ceil()
            .max(0.0) as usize)
            .min(self.height - 1);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((p[1].x - px) * (p[2].y - py) - (p[2].x - px) * (p[1].y - py)) / area;
                let w1 = ((p[2].x - px) * (p[0].y - py) - (p[0].x - px) * (p[2].y - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let z = w0 * p[0].z + w1 * p[1].z + w2 * p[2].z;
                let at = y * self.width + x;
                // The viewer is on the +z side: a larger z is nearer.
                if z <= self.depth[at] {
                    continue;
                }
                let u = (w0 * uv[0][0] + w1 * uv[1][0] + w2 * uv[2][0]) * tex_size[0];
                let v = (w0 * uv[0][1] + w1 * uv[1][1] + w2 * uv[2][1]) * tex_size[1];
                let tx = (u.floor().max(0.0) as u32).min(texture.width - 1);
                let ty = (v.floor().max(0.0) as u32).min(texture.height - 1);
                let src = ((ty * texture.width + tx) * 4) as usize;
                if texture.rgba[src + 3] < 26 {
                    continue;
                }
                self.depth[at] = z;
                let out = at * 4;
                for c in 0..3 {
                    self.colour[out + c] =
                        (f32::from(texture.rgba[src + c]) * shade).min(255.0) as u8;
                }
                self.colour[out + 3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn armour_items_name_their_equipment_textures() {
        let (piece, _, path) = armour_of("minecraft:golden_leggings").unwrap();
        assert_eq!(piece, ArmourPiece::Legs);
        assert!(path.ends_with("humanoid_leggings/gold.png"));
        assert!(armour_of("minecraft:netherite_chestplate").is_some());
        assert!(armour_of("minecraft:stick").is_none());
        assert!(armour_of("minecraft:elytra").is_none());
    }

    #[test]
    fn leather_is_multiplied_by_its_dye_and_trims_take_the_palette_in_order() {
        let grey = Image {
            width: 2,
            height: 1,
            rgba: vec![10, 10, 10, 255, 20, 20, 20, 255],
        };
        let tinted = tint(&grey, 0xff8000);
        assert_eq!(&tinted.rgba[..4], &[10, 5, 0, 255]);
        let key = Image {
            width: 2,
            height: 1,
            rgba: vec![10, 10, 10, 255, 20, 20, 20, 255],
        };
        let colours = Image {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
        };
        let made = recolour(&grey, &key, &colours);
        assert_eq!(made.rgba, vec![1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn a_bare_stand_fills_part_of_the_picture() {
        let wood = Image {
            width: 64,
            height: 64,
            rgba: [200, 160, 90, 255].repeat(64 * 64),
        };
        let picture = render(&wood, &[]);
        assert_eq!(picture.width, WIDTH * DETAIL);
        let opaque = picture.rgba.chunks(4).filter(|px| px[3] == 255).count();
        assert!(opaque > 500, "{opaque}");
        assert!(opaque < (WIDTH * HEIGHT * DETAIL * DETAIL) as usize / 2);
    }

    /// The edges of the real stand (oracle run 52209611086, `smithing_template_ticks`), in GUI
    /// pixels of the picture; a window pixel there is half of one.
    #[test]
    fn the_bare_stand_fills_the_recorded_place() {
        let wood = Image {
            width: 64,
            height: 64,
            rgba: [200, 160, 90, 255].repeat(64 * 64),
        };
        let picture = render(&wood, &[]);
        let texels = picture.rgba.chunks(4).enumerate();
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for (at, _) in texels.filter(|(_, texel)| texel[3] == 255) {
            let at = at as u32;
            for (axis, texel) in [at % picture.width, at / picture.width]
                .into_iter()
                .enumerate()
            {
                low[axis] = low[axis].min(texel as f32 / DETAIL as f32);
                high[axis] = high[axis].max((texel + 1) as f32 / DETAIL as f32);
            }
        }
        for (ours, real) in low.into_iter().chain(high).zip([14.5, 23.5, 40.0, 67.0]) {
            assert!((ours - real).abs() <= 0.5, "{low:?} {high:?}");
        }
    }

    /// Behind the neck the inside of a chestplate's back is seen (oracle run 52309525330).
    #[test]
    fn a_chestplate_shows_its_inside_behind_the_neck() {
        let plain = |rgba: [u8; 4], height: u32| Image {
            width: 64,
            height,
            rgba: rgba.repeat(64 * height as usize),
        };
        let metal = plain([0, 0, 255, 255], 32);
        let chest = Worn {
            piece: ArmourPiece::Chest,
            texture: &metal,
        };
        let picture = render(&plain([255, 0, 0, 255], 64), &[chest]);
        // Right of the post, above the front edge of the shoulders.
        let (x, y) = (34 * DETAIL, 30 * DETAIL + 2);
        let at = ((y * picture.width + x) * 4) as usize;
        assert_eq!(picture.rgba[at + 3], 255, "nothing there");
        assert!(picture.rgba[at + 2] > 0 && picture.rgba[at] == 0);
    }

    /// Prints bare stands for several turns (raw RGBA in base64) to fit the view offline.
    #[test]
    #[ignore]
    fn dump_fit_pictures() {
        let Ok(dir) = mako_assets::MinecraftDir::locate() else {
            return;
        };
        let Ok(mut jar) = dir.version("1.21.11") else {
            return;
        };
        let bytes = jar
            .read("assets/minecraft/textures/entity/armorstand/wood.png")
            .unwrap();
        let wood = mako_assets::decode_png(&bytes).unwrap();
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        for yaw in [-40.0, -30.0, -20.0, 20.0, 30.0, 40.0] {
            let picture = render_with(&wood, &[], yaw, PITCH, BLOCK, FEET);
            let mut text = String::new();
            for chunk in picture.rgba.chunks(3) {
                let b = [
                    chunk[0],
                    *chunk.get(1).unwrap_or(&0),
                    *chunk.get(2).unwrap_or(&0),
                ];
                let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
                for shift in [18, 12, 6, 0] {
                    text.push(TABLE[((n >> shift) & 63) as usize] as char);
                }
            }
            println!("PIC {yaw} {} {} {text}", picture.width, picture.height);
        }
    }
}
