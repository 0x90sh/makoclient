//! The smaller copies (mipmaps) of the 1.21.11 block textures.
//!
//! A texture's `.mcmeta` file names how its copies are made (`mipmap_strategy` and
//! `alpha_cutoff_bias`, described on the Minecraft Wiki's 1.21.11 page). The formulas are measured
//! on the real client with a striped test pack of our own (oracle run 52103816001).

use std::collections::HashMap;

use rayon::prelude::*;
use serde_json::Value;

use crate::{BlockAtlas, Image};

/// The most smaller copies the game makes.
pub const MIP_LEVELS: u32 = 4;
/// Colours are averaged as light: the value to this power.
const GAMMA: f32 = 2.2;
/// How much of the darkest colour of a leaf texture its clear pixels show.
const DARK_FILL: f32 = 0.75;
/// The alpha a pixel needs to count as covered. Pixels are drawn from one half on, so the strict
/// textures lose cover in every smaller copy.
const CUTOFF: f32 = 0.5;
const STRICT_CUTOFF: f32 = 0.3;
/// Coverage is counted on this many points along each side of a pixel.
const COVERAGE_POINTS: usize = 4;
const LARGEST_SCALE: f32 = 4.0;
const SCALE_STEPS: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MipStrategy {
    /// Cutout for a texture with clear pixels, else the mean.
    #[default]
    Auto,
    Mean,
    Cutout,
    StrictCutout,
    /// Leaves: clear pixels count as black.
    DarkCutout,
}

/// The `texture` section of a texture's `.mcmeta` file.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MipRule {
    pub strategy: MipStrategy,
    pub cutoff_bias: f32,
}

impl MipRule {
    pub fn from_mcmeta(json: &[u8]) -> Self {
        let value: Value = serde_json::from_slice(json).unwrap_or_default();
        let texture = &value["texture"];
        Self {
            strategy: match texture["mipmap_strategy"].as_str() {
                Some("mean") => MipStrategy::Mean,
                Some("cutout") => MipStrategy::Cutout,
                Some("strict_cutout") => MipStrategy::StrictCutout,
                Some("dark_cutout") => MipStrategy::DarkCutout,
                _ => MipStrategy::Auto,
            },
            cutoff_bias: texture["alpha_cutoff_bias"]
                .as_f64()
                .unwrap_or(0.0)
                .clamp(-1.0, 1.0) as f32,
        }
    }

    fn strategy_for(self, rgba: &[u8]) -> MipStrategy {
        match self.strategy {
            MipStrategy::Auto if rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 0) => {
                MipStrategy::Cutout
            }
            MipStrategy::Auto => MipStrategy::Mean,
            named => named,
        }
    }
}

/// Gives the clear pixels of a square texture the colour they show where they are drawn (fast
/// leaves) or blend into a pixel beside them, and returns the smaller copies, largest first.
pub fn finish_texture(rgba: &mut [u8], side: u32, rule: MipRule) -> Vec<Vec<u8>> {
    let side = side as usize;
    if side == 0 || rgba.len() != side * side * 4 {
        return Vec::new();
    }
    let strategy = rule.strategy_for(rgba);
    let mut light: Vec<[f32; 3]> = Vec::new();
    match strategy {
        MipStrategy::Cutout | MipStrategy::StrictCutout => fill_from_neighbours(rgba, side),
        MipStrategy::DarkCutout => {
            light = rgba.as_chunks::<4>().0.iter().map(to_light).collect();
            for (light, pixel) in light.iter_mut().zip(rgba.as_chunks::<4>().0) {
                if pixel[3] == 0 {
                    *light = [0.0; 3];
                }
            }
            fill_dark(rgba);
        }
        MipStrategy::Mean | MipStrategy::Auto => {}
    }
    if light.is_empty() {
        light = rgba.as_chunks::<4>().0.iter().map(to_light).collect();
    }
    let mut alpha: Vec<f32> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| f32::from(p[3]) / 255.0)
        .collect();
    let cutoff = match strategy {
        MipStrategy::Cutout | MipStrategy::DarkCutout => Some(CUTOFF),
        MipStrategy::StrictCutout => Some(STRICT_CUTOFF),
        MipStrategy::Mean | MipStrategy::Auto => None,
    };
    let wanted = cutoff.map(|cutoff| (cutoff, coverage(&alpha, side, 1.0, cutoff)));

    let mut levels = Vec::new();
    let mut side = side;
    while side > 1 && side.is_multiple_of(2) && levels.len() < MIP_LEVELS as usize {
        light = halve(&light, side, |group| {
            std::array::from_fn(|c| group.iter().map(|p| p[c]).sum::<f32>() / 4.0)
        });
        alpha = halve(&alpha, side, |group| group.iter().sum::<f32>() / 4.0);
        side /= 2;
        let scale = wanted.map_or(1.0, |(cutoff, wanted)| {
            scale_to_cover(&alpha, side, cutoff, wanted)
        });
        let bias = if wanted.is_some() {
            rule.cutoff_bias
        } else {
            0.0
        };
        let mut out = Vec::with_capacity(side * side * 4);
        for (light, alpha) in light.iter().zip(&alpha) {
            out.extend(light.map(|l| to_byte(l.powf(1.0 / GAMMA))));
            out.push(to_byte(alpha * scale + bias));
        }
        levels.push(out);
    }
    levels
}

fn to_light(pixel: &[u8; 4]) -> [f32; 3] {
    [pixel[0], pixel[1], pixel[2]].map(|v| (f32::from(v) / 255.0).powf(GAMMA))
}

fn to_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn halve<T: Copy>(src: &[T], side: usize, mean: impl Fn([T; 4]) -> T) -> Vec<T> {
    let half = side / 2;
    (0..half * half)
        .map(|i| {
            let at = (i / half * 2) * side + i % half * 2;
            mean([src[at], src[at + 1], src[at + side], src[at + side + 1]])
        })
        .collect()
}

/// Spreads the colours into the clear pixels, nearest first and the pixel to the left before the
/// one to the right.
fn fill_from_neighbours(rgba: &mut [u8], side: usize) {
    let mut known: Vec<bool> = rgba.as_chunks::<4>().0.iter().map(|p| p[3] > 0).collect();
    let mut queue: Vec<usize> = (0..known.len()).filter(|&i| known[i]).collect();
    let mut next = 0;
    while let Some(&at) = queue.get(next) {
        next += 1;
        let (x, y) = (at % side, at / side);
        let beside = [
            (x + 1 < side).then(|| at + 1),
            x.checked_sub(1).map(|_| at - 1),
            (y + 1 < side).then(|| at + side),
            y.checked_sub(1).map(|_| at - side),
        ];
        for to in beside.into_iter().flatten() {
            if !known[to] {
                known[to] = true;
                rgba.copy_within(at * 4..at * 4 + 3, to * 4);
                queue.push(to);
            }
        }
    }
}

fn fill_dark(rgba: &mut [u8]) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    let Some(darkest) = pixels
        .iter()
        .filter(|p| p[3] > 0)
        .min_by_key(|p| p[..3].iter().map(|&c| u32::from(c)).sum::<u32>())
        .copied()
    else {
        return;
    };
    let fill = [darkest[0], darkest[1], darkest[2]].map(|c| (f32::from(c) * DARK_FILL) as u8);
    for pixel in pixels.iter_mut().filter(|p| p[3] == 0) {
        pixel[..3].copy_from_slice(&fill);
    }
}

/// The share of the texture that is drawn when its alpha is scaled, blended between pixels.
fn coverage(alpha: &[f32], side: usize, scale: f32, cutoff: f32) -> f32 {
    let at = |x: usize, y: usize| (alpha[y * side + x] * scale).min(1.0);
    if side < 2 {
        return f32::from(u8::from(at(0, 0) >= cutoff));
    }
    let mut covered = 0u32;
    for y in 0..side - 1 {
        for x in 0..side - 1 {
            let [a, b, c, d] = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
            for j in 0..COVERAGE_POINTS {
                let v = j as f32 / COVERAGE_POINTS as f32;
                let (left, right) = (a + (c - a) * v, b + (d - b) * v);
                for i in 0..COVERAGE_POINTS {
                    let u = i as f32 / COVERAGE_POINTS as f32;
                    covered += u32::from(left + (right - left) * u >= cutoff);
                }
            }
        }
    }
    covered as f32 / ((side - 1) * (side - 1) * COVERAGE_POINTS * COVERAGE_POINTS) as f32
}

/// How much the alpha of a smaller copy has to grow or shrink to cover as much as the texture.
fn scale_to_cover(alpha: &[f32], side: usize, cutoff: f32, wanted: f32) -> f32 {
    let (mut low, mut high, mut scale) = (0.0, LARGEST_SCALE, 1.0);
    for _ in 0..SCALE_STEPS {
        if coverage(alpha, side, scale, cutoff) < wanted {
            low = scale;
        } else {
            high = scale;
        }
        scale = (low + high) / 2.0;
    }
    scale
}

/// Makes the smaller copies of every tile of a packed atlas and gives clear pixels their colour.
/// The opaque twin of a leaf texture (fast graphics) is the leaf texture without its alpha.
pub(crate) fn finish_atlas(atlas: &mut BlockAtlas, rules: &HashMap<String, MipRule>) {
    let width = atlas.image.width as usize;
    let mut tiles: Vec<(&str, [usize; 3])> = atlas
        .tiles
        .keys()
        .filter_map(|name| {
            let (x, y, side) = crate::animation::tile_origin(atlas, name)?;
            Some((name.as_str(), [x as usize, y as usize, side as usize]))
        })
        .collect();
    tiles.sort_unstable();
    let largest = tiles.iter().map(|(_, [.., side])| *side).max().unwrap_or(1);
    let levels = largest.trailing_zeros().min(MIP_LEVELS);
    let finished: Vec<(Vec<u8>, Vec<Vec<u8>>)> = tiles
        .par_iter()
        .map(|&(name, at)| {
            let twin = name
                .strip_suffix("_opaque")
                .filter(|name| name.ends_with("_leaves"))
                .and_then(|name| tiles.binary_search_by(|(n, _)| (*n).cmp(name)).ok());
            let [x, y, side] = twin.map_or(at, |i| tiles[i].1);
            let mut rgba = Vec::with_capacity(side * side * 4);
            for row in 0..side {
                let from = ((y + row) * width + x) * 4;
                rgba.extend_from_slice(&atlas.image.rgba[from..from + side * 4]);
            }
            let source = twin.map_or(name, |i| tiles[i].0);
            let rule = rules.get(source).copied().unwrap_or_default();
            let mut copies = finish_texture(&mut rgba, side as u32, rule);
            if twin.is_some() {
                for image in copies.iter_mut().chain([&mut rgba]) {
                    for pixel in image.as_chunks_mut::<4>().0 {
                        pixel[3] = 255;
                    }
                }
            }
            (rgba, copies)
        })
        .collect();
    let places: Vec<[usize; 3]> = tiles.iter().map(|(_, at)| *at).collect();
    let blank = |level: u32| {
        let side = |v: u32| (v >> level).max(1);
        let (width, height) = (side(atlas.image.width), side(atlas.image.height));
        Image {
            width,
            height,
            rgba: vec![0; width as usize * height as usize * 4],
        }
    };
    let mut mips: Vec<Image> = (1..=levels).map(blank).collect();
    for (&[x, y, side], (rgba, copies)) in places.iter().zip(&finished) {
        put(&mut atlas.image, [x, y, side], rgba);
        for ((level, mip), copy) in (1..).zip(&mut mips).zip(copies) {
            put(mip, [x >> level, y >> level, side >> level], copy);
        }
    }
    atlas.mips = Some(mips);
}

fn put(image: &mut Image, [x, y, side]: [usize; 3], rgba: &[u8]) {
    let width = image.width as usize;
    for (row, line) in rgba.chunks_exact(side.max(1) * 4).enumerate() {
        let to = ((y + row) * width + x) * 4;
        image.rgba[to..to + line.len()].copy_from_slice(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 40, 128, 255];
    const GREEN: [u8; 4] = [0, 200, 128, 255];
    const CLEAR: [u8; 4] = [255, 255, 0, 0];

    fn rule(strategy: MipStrategy) -> MipRule {
        MipRule {
            strategy,
            cutoff_bias: 0.0,
        }
    }

    /// A square texture whose rows are all alike.
    fn columns(row: &[[u8; 4]]) -> Vec<u8> {
        row.concat().repeat(row.len())
    }

    fn noise(side: usize, share: u64) -> Vec<u8> {
        let mut seed = 7u64;
        (0..side * side)
            .flat_map(|_| {
                seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
                [90, 160, 60, if (seed >> 33) % 100 < share { 255 } else { 0 }]
            })
            .collect()
    }

    fn covered(alpha: &[u8]) -> f32 {
        let alpha: Vec<f32> = alpha.iter().map(|&a| f32::from(a) / 255.0).collect();
        coverage(&alpha, alpha.len().isqrt(), 1.0, CUTOFF)
    }

    fn alpha(rgba: &[u8]) -> Vec<u8> {
        rgba.iter().skip(3).step_by(4).copied().collect()
    }

    #[test]
    fn the_strategy_is_read_from_the_mcmeta() {
        let read = |json: &str| MipRule::from_mcmeta(json.as_bytes());
        assert_eq!(
            read(r#"{"texture":{"mipmap_strategy":"dark_cutout"}}"#),
            rule(MipStrategy::DarkCutout)
        );
        assert_eq!(
            read(r#"{"texture":{"alpha_cutoff_bias":0.1}}"#),
            MipRule {
                strategy: MipStrategy::Auto,
                cutoff_bias: 0.1
            }
        );
        for json in [r#"{"animation":{}}"#, "", "[1]", "not json"] {
            assert_eq!(read(json), MipRule::default());
        }
    }

    #[test]
    fn colours_are_averaged_as_light() {
        let mut texture = columns(&[RED, GREEN]);
        let copies = finish_texture(&mut texture, 2, rule(MipStrategy::Auto));
        // The real client shows 186 for one part 255 and one part 0.
        assert_eq!(copies, vec![vec![186, 148, 128, 255]]);
    }

    #[test]
    fn clear_pixels_of_leaves_are_dark_and_count_as_black() {
        let mut texture = columns(&[RED, CLEAR, GREEN, GREEN]);
        let copies = finish_texture(&mut texture, 4, rule(MipStrategy::DarkCutout));
        // Three quarters of the darkest colour, whatever the file says under the clear pixels.
        assert_eq!(texture[4..8], [0, 150, 96, 0]);
        assert_eq!(copies[0][..3], [186, 29, 93]);
        assert_eq!(copies[0][4..7], [0, 200, 128]);
    }

    #[test]
    fn clear_pixels_of_other_cutouts_take_the_colour_beside_them() {
        let mut texture = columns(&[RED, CLEAR, GREEN, CLEAR]);
        let copies = finish_texture(&mut texture, 4, rule(MipStrategy::Auto));
        assert_eq!(texture[4..8], [255, 40, 128, 0]);
        assert_eq!(texture[12..16], [0, 200, 128, 0]);
        assert_eq!(copies[0][..3], [255, 40, 128]);
        assert_eq!(copies[0][4..7], [0, 200, 128]);
    }

    #[test]
    fn the_mean_keeps_hidden_colours_and_the_plain_alpha() {
        let mut texture = columns(&[RED, CLEAR]);
        let before = texture.clone();
        let copies = finish_texture(&mut texture, 2, rule(MipStrategy::Mean));
        assert_eq!(texture, before);
        assert_eq!(copies, vec![vec![255, 188, 93, 128]]);
    }

    #[test]
    fn smaller_copies_of_leaves_cover_as_much_as_the_texture() {
        for share in [40, 60, 80] {
            for strategy in [MipStrategy::Cutout, MipStrategy::DarkCutout] {
                let mut texture = noise(16, share);
                let wanted = covered(&alpha(&texture));
                let copies = finish_texture(&mut texture, 16, rule(strategy));
                assert_eq!(copies.len(), 4);
                for copy in &copies[..2] {
                    let got = covered(&alpha(copy));
                    assert!((got - wanted).abs() < 0.12, "{share}: {got} for {wanted}");
                }
            }
        }
    }

    #[test]
    fn strict_textures_vanish_with_distance() {
        let mut strict = noise(16, 50);
        let mut plain = strict.clone();
        let strict = finish_texture(&mut strict, 16, rule(MipStrategy::StrictCutout));
        let plain = finish_texture(&mut plain, 16, rule(MipStrategy::Cutout));
        assert!(covered(&alpha(&strict[1])) < covered(&alpha(&plain[1])) - 0.2);
    }

    #[test]
    fn an_atlas_gets_copies_and_opaque_leaves_without_holes() {
        let image = |rgba: Vec<u8>| Image {
            width: 4,
            height: 4,
            rgba,
        };
        let leaf = columns(&[RED, CLEAR, GREEN, GREEN]);
        let mut atlas = crate::pack_atlas(vec![
            ("oak_leaves".to_string(), image(leaf)),
            ("stone".to_string(), image([9, 9, 9, 255].repeat(16))),
        ])
        .unwrap();
        let rules = HashMap::from([("oak_leaves".to_string(), rule(MipStrategy::DarkCutout))]);
        finish_atlas(&mut atlas, &rules);
        let mips = atlas.mips.as_ref().unwrap();
        assert_eq!(mips.len(), 2);
        let texel = |image: &Image, name: &str, level: u32| -> [u8; 4] {
            let (x, y, _) = crate::animation::tile_origin(&atlas, name).unwrap();
            let (x, y) = ((x + 1) >> level, y >> level);
            let at = ((y * image.width + x) * 4) as usize;
            image.rgba[at..at + 4].try_into().unwrap()
        };
        assert_eq!(texel(&atlas.image, "oak_leaves", 0), [0, 150, 96, 0]);
        assert_eq!(
            texel(&atlas.image, "oak_leaves_opaque", 0),
            [0, 150, 96, 255]
        );
        assert_eq!(texel(&mips[0], "oak_leaves_opaque", 1), [186, 29, 93, 255]);
        assert_eq!(texel(&mips[1], "stone", 2), [9, 9, 9, 255]);
    }

    #[test]
    fn a_broken_size_gives_no_copies() {
        assert!(finish_texture(&mut [0; 12], 2, MipRule::default()).is_empty());
        assert!(finish_texture(&mut [], 0, MipRule::default()).is_empty());
    }
}
