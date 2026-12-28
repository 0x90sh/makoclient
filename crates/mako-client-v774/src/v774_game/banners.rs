//! Banners, standing and on a wall: the base colour from the block, the pattern layers from
//! Block Entity Data.
//!
//! A banner's texture is built per banner: the jar's `entity/banner_base.png` with the wood,
//! `entity/banner/base.png` tinted by the base dye on the cloth, then each pattern's texture tinted by its dye and blended on top,
//! like the real client does with its layers. The result is uploaded to one cell of the 1.21.11
//! entity sheet; cells are reused least recently used first. Nothing from the jar is kept
//! beyond the decoded patterns in memory. The shape comes from
//! `mako_render::v774::block_entities::banner_quads`. The flag waves with the game time (`banner_wave`).

use std::hash::{Hash, Hasher};

use glam::Vec3;
use mako_assets::Image;
use mako_protocol::v774::nbt::Nbt;
use mako_render::v774::block_entities::{
    DYE_CLOTH, DYE_NAMES, ShapeQuad, banner_of, banner_quads_waving, banner_wave,
};
use mako_render::v774::{EntityMeshV774, MobQuad, SHEET_SLOTS};
use mako_world_v774::{BlockRegistry, World};
use rustc_hash::{FxHashMap, FxHasher};

use super::near::{Kind, NearBlocks};
use super::picture;
use super::sheet::Area;

const BASE_PATH: &str = "assets/minecraft/textures/entity/banner/base.png";
/// The pole and the bar: the cloth's own picture has none.
const WOOD_PATH: &str = "assets/minecraft/textures/entity/banner_base.png";
const PATTERN_DIR: &str = "assets/minecraft/textures/entity/banner/";
const TEXTURE: u32 = 64;
/// A pack's finer cloth is laid together twice as fine, as large as a cell of the sheet.
const FINE_TEXTURE: u32 = 2 * TEXTURE;
/// The cloth part of the texture: the flag's faces lie inside it.
const CLOTH: (u32, u32) = (42, 41);
/// The front of the flag in the texture: 20 x 40 pixels from (1, 1).
pub const FLAG_WIDTH: u32 = 20;
pub const FLAG_HEIGHT: u32 = 40;
/// Banner textures in memory at once: base colour and patterns make a texture.
pub const RING_SLOTS: usize = 24;
const MAX_LAYERS: usize = 16;
const MAX_PATTERNS_CACHED: usize = 64;

pub fn banner_start() -> u16 {
    Area::Banners.start()
}

#[derive(Debug, Default)]
pub struct Banners {
    /// The pole's wood and the undyed cloth, equally large. Read on first use. What can't be read
    /// stays `Some(None)` until the packs change.
    base: Option<Option<[Image; 2]>>,
    patterns: FxHashMap<String, Option<Image>>,
    /// The texture key of each cell and the frame it was last drawn.
    ring: [Option<(u64, u64)>; RING_SLOTS],
    resident: FxHashMap<u64, u16>,
    frame: u64,
    uploads: Vec<(u16, Image)>,
    quads: Vec<MobQuad>,
}

struct Layer<'a> {
    pattern: &'a str,
    dye: usize,
}

impl Banners {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, (u16, Image)> {
        self.uploads.drain(..)
    }

    /// Adds the banners of `near` to `mesh`.
    pub fn fill(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        near: &NearBlocks,
        game_ticks: f64,
        mesh: &mut EntityMeshV774,
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) {
        debug_assert!(usize::from(banner_start()) + RING_SLOTS <= usize::from(SHEET_SLOTS));
        self.frame += 1;
        let origin = mesh.origin();
        for (pos, state) in near.of(Kind::Banner) {
            let (Some(block), Some(info)) = (registry.block(state), registry.state(state)) else {
                continue;
            };
            let Some((base_dye, wall)) = banner_of(&block.short_name) else {
                continue;
            };
            let entry = world.block_entity(pos[0], pos[1], pos[2]);
            let layers = layers_of(entry.and_then(|entry| entry.data.as_ref()));
            let key = texture_key(base_dye, &layers);
            let Some(slot) = self.cell(key, base_dye, &layers, read) else {
                continue;
            };
            let wave = banner_wave(pos, game_ticks);
            let quads = banner_quads_waving(wall, &info.properties, wave);
            let corner = Vec3::new(
                (pos[0] - origin.x) as f32,
                (pos[1] - origin.y) as f32,
                (pos[2] - origin.z) as f32,
            );
            self.quads.clear();
            self.quads.extend(quads.iter().map(|q| mob_quad(q, corner)));
            let sky = world.sky_light(pos[0], pos[1], pos[2]).unwrap_or(15);
            let block_light = world.block_light(pos[0], pos[1], pos[2]).unwrap_or(0);
            let base = self.base.as_ref().and_then(Option::as_ref);
            let side = base.map_or(TEXTURE, |[wood, _]| wood.width);
            mesh.push_in_cell(&self.quads, slot, [side; 2], [sky, block_light]);
        }
    }

    fn cell(
        &mut self,
        key: u64,
        base: usize,
        layers: &[Layer<'_>],
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> Option<u16> {
        if let Some(&slot) = self.resident.get(&key) {
            let index = usize::from(slot - banner_start());
            if let Some((_, used)) = &mut self.ring[index] {
                *used = self.frame;
            }
            return Some(slot);
        }
        let frame = self.frame;
        let index = (0..RING_SLOTS)
            .filter(|&i| self.ring[i].is_none_or(|(_, used)| used < frame))
            .min_by_key(|&i| self.ring[i].map_or(0, |(_, used)| used))?;
        let image = self.compose(base, layers, read)?;
        if let Some((old, _)) = self.ring[index] {
            self.resident.remove(&old);
        }
        let slot = banner_start() + index as u16;
        self.ring[index] = Some((key, frame));
        self.resident.insert(key, slot);
        self.uploads.push((slot, image));
        Some(slot)
    }

    /// The 20 x 40 front of a banner flag with `base` dye and `layers` (pattern name, dye) on
    /// top, as the loom screen draws it. A pattern name with anything but lower case letters,
    /// digits and underscores is skipped, so it cannot name another file.
    pub fn flag_image(
        &mut self,
        base: usize,
        layers: &[(&str, usize)],
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> Option<Image> {
        let layers: Vec<Layer<'_>> = layers
            .iter()
            .take(MAX_LAYERS)
            .filter(|(name, dye)| {
                *dye < DYE_CLOTH.len()
                    && !name.is_empty()
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            })
            .map(|&(pattern, dye)| Layer { pattern, dye })
            .collect();
        let full = self.compose(base.min(DYE_CLOTH.len() - 1), &layers, read)?;
        let full = picture::fitted(full, [TEXTURE; 2]);
        let mut rgba = Vec::with_capacity(FLAG_WIDTH as usize * FLAG_HEIGHT as usize * 4);
        for y in 0..FLAG_HEIGHT {
            let at = (((y + 1) * TEXTURE + 1) * 4) as usize;
            rgba.extend_from_slice(&full.rgba[at..at + (FLAG_WIDTH * 4) as usize]);
        }
        Some(Image {
            width: FLAG_WIDTH,
            height: FLAG_HEIGHT,
            rgba,
        })
    }

    fn compose(
        &mut self,
        base: usize,
        layers: &[Layer<'_>],
        read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> Option<Image> {
        let [wood, cloth] = self.base.get_or_insert_with(|| load_base(read)).as_ref()?;
        let mut image = wood.clone();
        let side = image.width;
        blend(&mut image, cloth, DYE_CLOTH[base]);
        for layer in layers {
            if self.patterns.len() >= MAX_PATTERNS_CACHED
                && !self.patterns.contains_key(layer.pattern)
            {
                self.patterns.clear();
            }
            let pattern = self
                .patterns
                .entry(layer.pattern.to_string())
                .or_insert_with(|| {
                    let path = format!("{PATTERN_DIR}{}.png", layer.pattern);
                    picture::load(&path, [side; 2], read)
                });
            if let Some(pattern) = pattern {
                blend(&mut image, pattern, DYE_CLOTH[layer.dye]);
            }
        }
        Some(image)
    }
}

/// The wood of the pole and the cloth, twice as fine if a pack's cloth is finer. Without a picture
/// of the wood the pole looks as beside the cloth in the cloth's own file.
fn load_base(read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<[Image; 2]> {
    let (coarse, fine) = picture::load_fine(BASE_PATH, [TEXTURE; 2], read)?;
    let cloth = match fine {
        Some(_) => picture::load(BASE_PATH, [FINE_TEXTURE; 2], read)?,
        None => coarse,
    };
    let wood = picture::load(WOOD_PATH, [cloth.width; 2], read);
    Some([wood.unwrap_or_else(|| cloth.clone()), cloth])
}

/// How many colours a dye index can mean.
pub(crate) const DYES: usize = DYE_CLOTH.len();

/// The index of a dye by its name.
pub(crate) fn dye_of(name: &str) -> Option<usize> {
    DYE_NAMES.iter().position(|dye| *dye == name)
}

/// The texture of a banner of the dye `base` with `layers` (pattern, dye) on it.
pub(crate) fn texture(
    base: usize,
    layers: &[(&str, usize)],
    read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Option<Image> {
    let layers: Vec<Layer<'_>> = layers
        .iter()
        .map(|&(pattern, dye)| Layer { pattern, dye })
        .collect();
    Banners::default()
        .compose(base, &layers, read)
        .map(|image| picture::fitted(image, [TEXTURE; 2]))
}

/// Lays `pattern` in the colour `dye` over the whole of `image`, as shields do.
pub(crate) fn lay_over(image: &mut Image, pattern: &Image, dye: usize) {
    if (pattern.width, pattern.height) == (image.width, image.height) {
        blend_where(image, pattern, DYE_CLOTH[dye], |_, _, _| true);
    }
}

/// The pattern layers of a banner's data: the pattern's short name (letters, digits and
/// underscores only, so it cannot name another file) and the dye.
fn layers_of(data: Option<&Nbt>) -> Vec<Layer<'_>> {
    let Some(Nbt::List(list)) = data.and_then(|d| d.get("patterns")) else {
        return Vec::new();
    };
    list.iter()
        .take(MAX_LAYERS)
        .filter_map(|entry| {
            let pattern = entry.get("pattern")?.as_str()?;
            let pattern = pattern.strip_prefix("minecraft:").unwrap_or(pattern);
            if pattern.is_empty()
                || !pattern
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            {
                return None;
            }
            let color = entry.get("color")?.as_str()?;
            let dye = DYE_NAMES.iter().position(|d| *d == color)?;
            Some(Layer { pattern, dye })
        })
        .collect()
}

fn texture_key(base: usize, layers: &[Layer<'_>]) -> u64 {
    let mut hasher = FxHasher::default();
    base.hash(&mut hasher);
    for layer in layers {
        layer.pattern.hash(&mut hasher);
        layer.dye.hash(&mut hasher);
    }
    hasher.finish()
}

/// Whether a texel of a texture `side` wide is on the cloth.
fn in_cloth(side: u32, x: u32, y: u32) -> bool {
    x * TEXTURE < CLOTH.0 * side && y * TEXTURE < CLOTH.1 * side
}

fn channels(color: u32) -> [u32; 3] {
    [(color >> 16) & 0xff, (color >> 8) & 0xff, color & 0xff]
}

/// Lays `pattern`, multiplied by `color`, over the cloth part of `image` by its alpha.
fn blend(image: &mut Image, pattern: &Image, color: u32) {
    blend_where(image, pattern, color, in_cloth);
}

fn blend_where(image: &mut Image, pattern: &Image, color: u32, inside: fn(u32, u32, u32) -> bool) {
    let tint = channels(color);
    let side = image.width;
    for y in 0..image.height {
        for x in 0..image.width {
            if !inside(side, x, y) {
                continue;
            }
            let at = ((y * side + x) * 4) as usize;
            let alpha = u32::from(pattern.rgba[at + 3]);
            if alpha == 0 {
                continue;
            }
            for (c, factor) in tint.iter().enumerate() {
                let top = u32::from(pattern.rgba[at + c]) * factor / 255;
                let below = u32::from(image.rgba[at + c]);
                image.rgba[at + c] = ((top * alpha + below * (255 - alpha)) / 255) as u8;
            }
            let below_alpha = u32::from(image.rgba[at + 3]);
            image.rgba[at + 3] = (alpha + below_alpha * (255 - alpha) / 255).min(255) as u8;
        }
    }
}

/// A shape quad (block pixels, counter-clockwise from outside) as an entity quad (blocks,
/// clockwise from outside) with `corner` the block's position in the mesh's space.
fn mob_quad(quad: &ShapeQuad, corner: Vec3) -> MobQuad {
    let at = |i: usize| corner + Vec3::from_array(quad.corners[i]) / 16.0;
    let uv = |i: usize| quad.uvs[i].map(|v| v / TEXTURE as f32);
    let corners = [at(0), at(3), at(2), at(1)];
    let normal = (corners[3] - corners[0])
        .cross(corners[2] - corners[0])
        .normalize_or_zero();
    MobQuad {
        corners,
        uvs: [uv(0), uv(3), uv(2), uv(1)],
        normal,
        part: "banner",
        overlay: false,
        translucent: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(fill: [u8; 4]) -> Image {
        Image {
            width: TEXTURE,
            height: TEXTURE,
            rgba: fill.repeat((TEXTURE * TEXTURE) as usize),
        }
    }

    #[test]
    fn the_base_dye_tints_the_cloth_and_leaves_the_pole() {
        let mut cloth = image([9, 9, 9, 255]);
        blend(&mut cloth, &image([255, 255, 255, 255]), 0xb02e26);
        assert_eq!(&cloth.rgba[0..3], &[0xb0, 0x2e, 0x26]);
        let pole = ((TEXTURE * 10 + 50) * 4) as usize;
        assert_eq!(&cloth.rgba[pole..pole + 3], &[9, 9, 9]);
    }

    /// Real frame `changes-q2`, oracle run 52170127559: a wooden pole and bar behind a red cloth.
    #[test]
    fn the_pole_comes_from_a_picture_of_its_own() {
        let png = |rgba: [u8; 4]| {
            mako_assets::encode_png(&Image {
                width: TEXTURE,
                height: TEXTURE,
                rgba: rgba.repeat((TEXTURE * TEXTURE) as usize),
            })
            .unwrap()
        };
        let mut read = |path: &str| match path {
            BASE_PATH => Some(png([200, 200, 200, 255])),
            WOOD_PATH => Some(png([98, 78, 48, 255])),
            _ => None,
        };
        let image = Banners::default().compose(0, &[], &mut read).unwrap();
        let at = |x: u32, y: u32| &image.rgba[((y * TEXTURE + x) * 4) as usize..][..4];
        assert_eq!(at(46, 20), [98, 78, 48, 255]);
        assert_eq!(at(10, 45), [98, 78, 48, 255]);
        assert_ne!(at(10, 20), [98, 78, 48, 255]);
    }

    /// A pack often has a finer cloth, but leaves the wood to the game.
    #[test]
    fn a_finer_cloth_takes_the_wood_and_the_patterns_along() {
        let png = |side: u32, rgba: [u8; 4]| {
            mako_assets::encode_png(&Image {
                width: side,
                height: side,
                rgba: rgba.repeat((side * side) as usize),
            })
            .unwrap()
        };
        let mut read = |path: &str| match path {
            BASE_PATH => Some(png(FINE_TEXTURE, [200, 200, 200, 255])),
            WOOD_PATH => Some(png(TEXTURE, [98, 78, 48, 255])),
            _ => Some(png(TEXTURE, [255; 4])),
        };
        let image = texture(0, &[("cross", 15)], &mut read).unwrap();
        assert_eq!([image.width, image.height], [FINE_TEXTURE; 2]);
        let at = |x: u32, y: u32| &image.rgba[((y * FINE_TEXTURE + x) * 4) as usize..][..4];
        let [red, green, blue] = channels(DYE_CLOTH[15]).map(|c| c as u8);
        assert_eq!(at(83, 81), [red, green, blue, 255]);
        assert_eq!(at(84, 81), [98, 78, 48, 255]);
        assert_eq!(at(83, 82), [98, 78, 48, 255]);
    }

    #[test]
    fn a_broken_picture_is_read_once_until_the_packs_change() {
        let mut banners = Banners::default();
        let mut reads = 0;
        for changes in 1..=2 {
            for frame in 1..=3 {
                banners.frame = frame;
                for base in 0..2 {
                    let mut read = |_: &str| {
                        reads += 1;
                        Some(vec![1, 2, 3])
                    };
                    assert!(banners.cell(base as u64, base, &[], &mut read).is_none());
                }
            }
            assert_eq!(reads, changes);
            // What a change of the packs does with the banners.
            banners.clear();
        }
    }

    #[test]
    fn a_pattern_covers_by_its_alpha() {
        let mut cloth = image([200, 200, 200, 255]);
        let mut pattern = image([255, 255, 255, 0]);
        pattern.rgba[0..4].copy_from_slice(&[255, 255, 255, 255]);
        pattern.rgba[4..8].copy_from_slice(&[255, 255, 255, 128]);
        blend(&mut cloth, &pattern, 0x3c44aa);
        assert_eq!(&cloth.rgba[0..3], &[0x3c, 0x44, 0xaa]);
        let half = &cloth.rgba[4..7];
        assert!(half[0] > 0x3c && half[0] < 200, "{half:?}");
        assert_eq!(&cloth.rgba[8..11], &[200, 200, 200]);
    }

    #[test]
    fn layers_come_from_the_data_and_bad_names_are_dropped() {
        let layer = |pattern: &str, color: &str| {
            Nbt::Compound(vec![
                ("pattern".into(), Nbt::String(pattern.into())),
                ("color".into(), Nbt::String(color.into())),
            ])
        };
        let data = Nbt::Compound(vec![(
            "patterns".into(),
            Nbt::List(vec![
                layer("minecraft:cross", "blue"),
                layer("minecraft:../../x", "red"),
                layer("minecraft:border", "nonsense"),
                layer("stripe_downright", "red"),
            ]),
        )]);
        let layers = layers_of(Some(&data));
        assert_eq!(layers.len(), 2);
        assert_eq!((layers[0].pattern, layers[0].dye), ("cross", 11));
        assert_eq!((layers[1].pattern, layers[1].dye), ("stripe_downright", 14));
        assert!(layers_of(None).is_empty());
    }

    #[test]
    fn the_flag_front_faces_the_way_the_banner_does() {
        let quads = mako_render::v774::block_entities::banner_quads(
            false,
            &[("rotation".into(), "0".into())],
        );
        let flag = quads
            .iter()
            .filter(|q| q.uvs.iter().all(|uv| uv[0] <= 42.0 && uv[1] <= 41.0))
            .map(|q| mob_quad(q, Vec3::ZERO))
            .find(|q| q.normal.z > 0.99)
            .expect("a south face on the cloth");
        assert!(flag.corners.iter().all(|c| c.z > 0.5));
    }

    #[test]
    fn banner_cells_fit_in_the_sheet() {
        assert!(usize::from(banner_start()) + RING_SLOTS <= usize::from(SHEET_SLOTS));
    }
}
