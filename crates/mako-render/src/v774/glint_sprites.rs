//! Where the real client puts each item and block texture in its atlases, which decides the part of
//! the enchantment glint an item shows.
//!
//! The rule is fitted to pictures (`1.21.11-shots-glint-atlas`): with the glint standing still, the
//! glint on an item's icon tells where in the atlas its texture lies. All of the 425 icons with an
//! item texture and the 9 with a block texture that were measured lie where [`GlintSprites::pack`]
//! puts them. The larger textures come first, then they go by name. An area that is wider than high
//! fills row by row, any other column by column. When nothing fits, the atlas doubles, to the right
//! while it is square and below otherwise.

use std::collections::HashMap;

use crate::ui::GLINT_STEPS;

/// Texels left free around a texture, measured with the default Mipmap Levels option.
pub const ITEM_BORDER: u32 = 1;
pub const BLOCK_BORDER: u32 = 16;
const MAX_SIDE: u32 = 1 << 15;
/// The item atlas of the unchanged game, for a texture that is in none.
const ITEM_ATLAS: [f32; 2] = [1024.0, 512.0];

/// A texture's place in its atlas: its first texel, its size and the atlas's size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpritePlace {
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub atlas: [f32; 2],
}

impl Default for SpritePlace {
    fn default() -> Self {
        Self {
            at: [0.0; 2],
            size: [16.0; 2],
            atlas: ITEM_ATLAS,
        }
    }
}

impl SpritePlace {
    /// Where the glint lies on a point of the texture (0 to 1 over the texture), as a texel of a
    /// glint map ([`IconGlint::Faces`]): both places in the glint picture, low byte first. It is never
    /// clear, because every texture has some room before it. `tiles` is how often the glint fits in
    /// the atlas.
    pub fn map_texel(&self, point: [f32; 2], tiles: f32) -> [u8; 4] {
        let [[a, b], [c, d]] = [0, 1].map(|i| {
            let texel = self.at[i] + point[i] * self.size[i];
            let steps = texel * tiles / self.atlas[i] * GLINT_STEPS;
            (steps as u16).to_le_bytes()
        });
        [a, b, c, d]
    }
}

/// What an icon shows of the enchantment glint.
#[derive(Debug, Clone, PartialEq)]
pub enum IconGlint {
    /// A flat icon: where the texture of each layer lies in the game's atlas.
    Flat(Vec<SpritePlace>),
    /// A block model or a shield: every pixel has a place of its own, in this many glint maps. They are
    /// only made for icons that show the glint, until then it is 0.
    Faces(u8),
    /// Chests, beds, heads and other items drawn like block entities show none.
    None,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlintSprites {
    places: HashMap<String, SpritePlace>,
}

#[derive(Clone, Copy)]
struct Area {
    at: [u32; 2],
    size: [u32; 2],
}

impl Area {
    /// What is left of the area once `size` is taken from its first corner, in the order the next
    /// textures try it.
    fn without(self, [w, h]: [u32; 2]) -> impl Iterator<Item = Self> {
        let ([x, y], [width, height]) = (self.at, self.size);
        let area = |x, y, w, h| Self {
            at: [x, y],
            size: [w, h],
        };
        let left = if width > height {
            [
                area(x + w, y, width - w, h),
                area(x, y + h, width, height - h),
            ]
        } else {
            [
                area(x, y + h, w, height - h),
                area(x + w, y, width - w, height),
            ]
        };
        left.into_iter().filter(|area| !area.size.contains(&0))
    }
}

/// Doubles the atlas and returns the new half; the first area is the atlas itself.
fn grow(size: &mut [u32; 2], framed: [u32; 2]) -> Option<Area> {
    let [w, h] = *size;
    let area = |at, size| Area { at, size };
    let new = if w == 0 {
        *size = framed.map(u32::next_power_of_two);
        area([0, 0], *size)
    } else if w <= h {
        size[0] = 2 * w;
        area([w, 0], [w, h])
    } else {
        size[1] = 2 * h;
        area([0, h], [w, h])
    };
    size.iter().all(|side| *side <= MAX_SIDE).then_some(new)
}

impl GlintSprites {
    /// Lays out one atlas of textures given by name (`minecraft:item/apple`) and size in texels.
    pub fn pack(&mut self, mut textures: Vec<(String, [u32; 2])>, border: u32) {
        textures.retain(|(_, size)| size.iter().all(|side| (1..=MAX_SIDE / 4).contains(side)));
        textures.sort_unstable_by(|(a, [aw, ah]), (b, [bw, bh])| {
            (bh, bw).cmp(&(ah, aw)).then_with(|| a.cmp(b))
        });
        let mut atlas = [0; 2];
        let mut free: Vec<Area> = Vec::new();
        let mut placed = Vec::with_capacity(textures.len());
        for (name, size) in textures {
            let framed = size.map(|side| side + 2 * border);
            let index = loop {
                let fits = |area: &Area| (0..2).all(|i| framed[i] <= area.size[i]);
                if let Some(index) = free.iter().position(fits) {
                    break index;
                }
                let Some(area) = grow(&mut atlas, framed) else {
                    log::warn!("the item textures fit in no atlas: the glint lies elsewhere");
                    return;
                };
                free.push(area);
            };
            let area = free[index];
            free.splice(index..=index, area.without(framed));
            placed.push((name, area.at.map(|c| c + border), size));
        }
        let float = |v: [u32; 2]| v.map(|c| c as f32);
        self.places
            .extend(placed.into_iter().map(|(name, at, size)| {
                let place = SpritePlace {
                    at: float(at),
                    size: float(size),
                    atlas: float(atlas),
                };
                (name, place)
            }));
    }

    pub fn place(&self, name: &str) -> Option<SpritePlace> {
        self.places.get(name).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(i: usize) -> String {
        format!("minecraft:item/{i:03}")
    }

    /// 7 textures of 32 texels and 849 of 16, as many as the unchanged game has: the places the
    /// frames of run 52105456683 show for the texture with that number.
    #[test]
    fn textures_lie_where_the_real_frames_show_them() {
        let large = (0..7).map(|i| (format!("minecraft:item/large{i}"), [32; 2]));
        let small = (0..849).map(|i| (named(i), [16; 2]));
        let mut sprites = GlintSprites::default();
        sprites.pack(small.chain(large).collect(), ITEM_BORDER);
        for (index, at) in [
            (0, [1.0, 35.0]),
            (1, [35.0, 1.0]),
            (4, [65.0, 35.0]),
            (5, [99.0, 1.0]),
            (8, [103.0, 65.0]),
            (9, [1.0, 99.0]),
            (16, [129.0, 69.0]),
            (19, [163.0, 1.0]),
            (26, [181.0, 1.0]),
            (54, [1.0, 129.0]),
            (68, [1.0, 147.0]),
            (93, [199.0, 165.0]),
            (267, [401.0, 55.0]),
            (276, [401.0, 217.0]),
            (314, [455.0, 145.0]),
            (346, [491.0, 217.0]),
            (398, [397.0, 275.0]),
            (665, [163.0, 455.0]),
            (724, [217.0, 491.0]),
            (742, [513.0, 37.0]),
            (770, [531.0, 37.0]),
        ] {
            let place = sprites.place(&named(index)).unwrap();
            assert_eq!(place.at, at, "texture {index}");
            assert_eq!(place.atlas, [1024.0, 512.0]);
        }
    }

    #[test]
    fn odd_sizes_never_overlap_and_never_fail() {
        let sizes = [[64, 64], [16, 16], [300, 20], [1, 1], [16, 128], [0, 5]];
        let mut sprites = GlintSprites::default();
        let textures = sizes.iter().enumerate().map(|(i, s)| (named(i), *s));
        sprites.pack(textures.collect(), ITEM_BORDER);
        assert_eq!(sprites.place(&named(5)), None);
        let places: Vec<_> = (0..5).map(|i| sprites.place(&named(i)).unwrap()).collect();
        for (i, a) in places.iter().enumerate() {
            assert!((0..2).all(|c| a.at[c] + a.size[c] < a.atlas[c]));
            for b in &places[..i] {
                let apart =
                    |c: usize| a.at[c] >= b.at[c] + b.size[c] || b.at[c] >= a.at[c] + a.size[c];
                assert!(apart(0) || apart(1));
            }
        }
        sprites.pack(Vec::new(), BLOCK_BORDER);
        assert_eq!(sprites.places.len(), 5);
    }
}
