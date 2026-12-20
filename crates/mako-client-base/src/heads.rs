use mako_assets::{GUI_ATLAS_HEIGHT, GUI_ATLAS_SIZE, Image};
use mako_render::{SKIN_SLOTS, Ui, rgb};
use mako_world::SkinModel;

pub const HEAD_SIZE: u32 = 8;
const FACE_U: u32 = 8;
const FACE_V: u32 = 8;
const HAT_U: u32 = 40;
const FACES_AT: (u32, u32) = (384, 1024);
const FACES_PER_ROW: u32 = 32;
const STEVE_CELL: u32 = 0;
const ALEX_CELL: u32 = 1;
const FIRST_SLOT_CELL: u32 = 2;
/// The first cell of the eighteen default skins' faces and hat layers (two cells each).
const DEFAULT_SKINS_CELL: u32 = 288;
/// The atlas rectangle (x, y, width, height) the player faces and default skin faces are pasted into; other
/// atlas users keep out of it.
pub const FACES_AREA: (u32, u32, u32, u32) = (
    FACES_AT.0,
    FACES_AT.1,
    FACES_PER_ROW * HEAD_SIZE,
    (DEFAULT_SKINS_CELL / FACES_PER_ROW + 2) * HEAD_SIZE,
);
pub const FACE_BYTES: usize = (HEAD_SIZE * HEAD_SIZE * 4) as usize;

const fn cell_origin(cell: u32) -> (u32, u32) {
    (
        FACES_AT.0 + cell % FACES_PER_ROW * HEAD_SIZE,
        FACES_AT.1 + cell / FACES_PER_ROW * HEAD_SIZE,
    )
}

pub fn slot_origin(slot: u16) -> Option<(u32, u32)> {
    (slot < SKIN_SLOTS).then(|| cell_origin(FIRST_SLOT_CELL + u32::from(slot)))
}

pub fn face(skin: &Image) -> Option<[u8; FACE_BYTES]> {
    let scale = (skin.width / 64).max(1);
    if skin.width < (HAT_U + HEAD_SIZE) * scale
        || skin.height < (FACE_V + HEAD_SIZE) * scale
        || skin.rgba.len() != (skin.width * skin.height * 4) as usize
    {
        return None;
    }
    let mut out = [0u8; FACE_BYTES];
    for y in 0..HEAD_SIZE {
        for x in 0..HEAD_SIZE {
            let at = |u: u32| (((FACE_V + y) * scale * skin.width + (u + x) * scale) * 4) as usize;
            let (base, hat) = (at(FACE_U), at(HAT_U));
            let alpha = u32::from(skin.rgba[hat + 3]);
            let dst = ((y * HEAD_SIZE + x) * 4) as usize;
            for c in 0..3 {
                let under = u32::from(skin.rgba[base + c]);
                let over = u32::from(skin.rgba[hat + c]);
                out[dst + c] = ((over * alpha + under * (255 - alpha) + 127) / 255) as u8;
            }
            out[dst + 3] = 255;
        }
    }
    Some(out)
}

/// The face and the hat layer of a skin as two 8x8 images: the face opaque,
/// the hat with its own alpha, for lists that draw the hat on its own.
pub fn face_layers(skin: &Image) -> Option<(Image, Image)> {
    if skin.width < HAT_U + HEAD_SIZE
        || skin.height < FACE_V + HEAD_SIZE
        || skin.rgba.len() != (skin.width * skin.height * 4) as usize
    {
        return None;
    }
    let mut face = vec![0u8; FACE_BYTES];
    let mut hat = vec![0u8; FACE_BYTES];
    for y in 0..HEAD_SIZE {
        let row = (HEAD_SIZE * 4) as usize;
        let dst = (y * HEAD_SIZE * 4) as usize;
        let at = |u: u32| (((FACE_V + y) * skin.width + u) * 4) as usize;
        face[dst..dst + row].copy_from_slice(&skin.rgba[at(FACE_U)..at(FACE_U) + row]);
        hat[dst..dst + row].copy_from_slice(&skin.rgba[at(HAT_U)..at(HAT_U) + row]);
    }
    for alpha in face.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    let image = |rgba| Image {
        width: HEAD_SIZE,
        height: HEAD_SIZE,
        rgba,
    };
    Some((image(face), image(hat)))
}

/// Where the default Steve or Alex face sits in the atlas.
pub const fn default_origin(model: SkinModel) -> (u32, u32) {
    cell_origin(match model {
        SkinModel::Classic => STEVE_CELL,
        SkinModel::Slim => ALEX_CELL,
    })
}

/// Where the face (`hat` false) or hat layer of default skin `index` (0 to 17) sits in the atlas.
pub const fn default_skin_origin(index: usize, hat: bool) -> (u32, u32) {
    cell_origin(DEFAULT_SKINS_CELL + index as u32 * 2 + hat as u32)
}

pub fn paste(gui: &mut [u8], steve: &Image, alex: &Image) -> bool {
    let size = GUI_ATLAS_SIZE as usize;
    if gui.len() != size * GUI_ATLAS_HEIGHT as usize * 4 {
        return false;
    }
    for (skin, cell) in [(steve, STEVE_CELL), (alex, ALEX_CELL)] {
        let Some(pixels) = face(skin) else {
            return false;
        };
        let (ox, oy) = cell_origin(cell);
        for y in 0..HEAD_SIZE {
            let src = (y * HEAD_SIZE * 4) as usize;
            let dst = (((oy + y) * GUI_ATLAS_SIZE + ox) * 4) as usize;
            let row = (HEAD_SIZE * 4) as usize;
            gui[dst..dst + row].copy_from_slice(&pixels[src..src + row]);
        }
    }
    true
}

pub fn draw(ui: &mut Ui, x: f32, y: f32, model: SkinModel, slot: Option<u16>) {
    draw_sized(ui, x, y, HEAD_SIZE as f32, model, slot);
}

pub fn draw_sized(ui: &mut Ui, x: f32, y: f32, size: f32, model: SkinModel, slot: Option<u16>) {
    draw_sized_rounded(ui, x, y, size, model, slot, 0.0);
}

pub fn draw_sized_rounded(
    ui: &mut Ui,
    x: f32,
    y: f32,
    size: f32,
    model: SkinModel,
    slot: Option<u16>,
    radius: f32,
) {
    let (u, v) = slot
        .and_then(slot_origin)
        .unwrap_or(cell_origin(match model {
            SkinModel::Classic => STEVE_CELL,
            SkinModel::Slim => ALEX_CELL,
        }));
    ui.rounded_sprite(
        x,
        y,
        size,
        size,
        [u as f32, v as f32, HEAD_SIZE as f32, HEAD_SIZE as f32],
        rgb(0xffffff),
        radius,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(fill: u8) -> Image {
        Image {
            width: 64,
            height: 64,
            rgba: vec![fill; 64 * 64 * 4],
        }
    }

    fn set(image: &mut Image, x: u32, y: u32, rgba: [u8; 4]) {
        let at = ((y * image.width + x) * 4) as usize;
        image.rgba[at..at + 4].copy_from_slice(&rgba);
    }

    #[test]
    fn default_faces_go_into_the_free_strip_of_the_atlas() {
        let mut gui = vec![0u8; (GUI_ATLAS_SIZE * GUI_ATLAS_HEIGHT * 4) as usize];
        assert!(paste(&mut gui, &skin(10), &skin(20)));
        let pixel = |x: u32, y: u32| gui[((y * GUI_ATLAS_SIZE + x) * 4) as usize..][..4].to_vec();
        assert_eq!(pixel(384, 1024), [10, 10, 10, 255]);
        assert_eq!(pixel(399, 1031), [20, 20, 20, 255]);
        assert_eq!(pixel(400, 1024), [0, 0, 0, 0]);
        assert_eq!(pixel(384, 1023), [0, 0, 0, 0]);
    }

    #[test]
    fn hat_layer_is_blended_over_the_face() {
        let mut image = skin(0);
        set(&mut image, 8, 8, [100, 100, 100, 255]);
        set(&mut image, 40, 8, [200, 0, 0, 255]);
        set(&mut image, 9, 8, [100, 100, 100, 255]);
        set(&mut image, 41, 8, [200, 0, 0, 0]);
        let face = face(&image).unwrap();
        assert_eq!(&face[0..4], &[200, 0, 0, 255]);
        assert_eq!(&face[4..8], &[100, 100, 100, 255]);
    }

    #[test]
    fn high_resolution_skins_give_the_same_face() {
        let mut image = Image {
            width: 128,
            height: 128,
            rgba: vec![0; 128 * 128 * 4],
        };
        set(&mut image, 18, 18, [9, 8, 7, 255]);
        set(&mut image, 80, 16, [0, 0, 0, 0]);
        assert_eq!(&face(&image).unwrap()[0..4], &[0, 0, 0, 255]);
        set(&mut image, 16, 16, [9, 8, 7, 255]);
        assert_eq!(&face(&image).unwrap()[0..4], &[9, 8, 7, 255]);
    }

    #[test]
    fn face_layers_keep_the_hat_apart() {
        let mut image = skin(0);
        set(&mut image, 8, 8, [100, 100, 100, 7]);
        set(&mut image, 40, 8, [200, 0, 0, 128]);
        let (face, hat) = face_layers(&image).unwrap();
        assert_eq!((face.width, face.height), (8, 8));
        assert_eq!(&face.rgba[0..4], &[100, 100, 100, 255]);
        assert_eq!(&hat.rgba[0..4], &[200, 0, 0, 128]);
        assert!(
            face_layers(&Image {
                width: 16,
                height: 16,
                rgba: vec![0; 16 * 16 * 4],
            })
            .is_none()
        );
        assert_eq!(default_origin(SkinModel::Classic), (384, 1024));
        assert_eq!(default_origin(SkinModel::Slim), (392, 1024));
    }

    #[test]
    fn skin_slots_map_to_cells_inside_the_strip() {
        assert_eq!(slot_origin(0), Some((400, 1024)));
        assert_eq!(slot_origin(30), Some((384, 1032)));
        let last = slot_origin(SKIN_SLOTS - 1).unwrap();
        assert!(last.0 + HEAD_SIZE <= 640 && last.1 + HEAD_SIZE <= GUI_ATLAS_HEIGHT);
        assert_eq!(slot_origin(SKIN_SLOTS), None);
    }

    #[test]
    fn bad_inputs_are_refused() {
        let mut gui = vec![0u8; 16];
        assert!(!paste(&mut gui, &skin(1), &skin(1)));
        let mut gui = vec![0u8; (GUI_ATLAS_SIZE * GUI_ATLAS_HEIGHT * 4) as usize];
        let broken = Image {
            width: 64,
            height: 64,
            rgba: vec![0; 4],
        };
        assert!(!paste(&mut gui, &broken, &skin(1)));
        assert!(face(&broken).is_none());
    }
}
