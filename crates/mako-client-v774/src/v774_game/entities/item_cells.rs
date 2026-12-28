//! Where the textures of the items shown in the world lie on the entity sheet. An item's own atlas
//! has room for 36 textures of 16 x 16 and holds one or two, so the few cells of the sheet are
//! split into small tiles, and each item takes only the tiles its textures need.

use mako_assets::{HELD_ATLAS, HeldSprite, Image};
use mako_render::v774::{CELL_SIZE, cell_origin};

/// Cells of the sheet for items.
pub const ITEM_CELLS: usize = 14;
/// Side of a tile: a texture of 16 x 16 and a texel around it.
const TILE: u32 = 18;
/// Tiles along a cell.
const ACROSS: u32 = CELL_SIZE / TILE;
/// The texture of a trident, which is drawn without quads of its own.
const TRIDENT_SIDE: f32 = 32.0;

/// A rectangle of tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    cell: usize,
    at: [u32; 2],
    size: [u32; 2],
}

impl Block {
    fn mask(&self) -> u64 {
        let row = ((1u64 << self.size[0]) - 1) << self.at[0];
        (0..self.size[1]).fold(0, |mask, y| mask | row << ((self.at[1] + y) * ACROSS))
    }

    /// Its first pixel on the sheet.
    fn origin(&self, start: u16) -> [u32; 2] {
        let [x, y] = cell_origin(start + self.cell as u16);
        [x + self.at[0] * TILE, y + self.at[1] * TILE]
    }
}

/// Which tiles are taken.
#[derive(Debug, Default, Clone, Copy)]
pub struct Tiles([u64; ITEM_CELLS]);

impl Tiles {
    fn take(&mut self, size: [u32; 2]) -> Option<Block> {
        let columns = ACROSS.checked_sub(size[0])?;
        let rows = ACROSS.checked_sub(size[1])?;
        let corner = Block {
            cell: 0,
            at: [0; 2],
            size,
        };
        let corner = corner.mask();
        for (cell, taken) in self.0.iter_mut().enumerate() {
            for y in 0..=rows {
                for x in 0..=columns {
                    let mask = corner << (y * ACROSS + x);
                    if *taken & mask == 0 {
                        *taken |= mask;
                        let at = [x, y];
                        return Some(Block { cell, at, size });
                    }
                }
            }
        }
        None
    }

    pub fn are_full(&self) -> bool {
        const FULL: u64 = (1 << (ACROSS * ACROSS)) - 1;
        self.0.iter().all(|taken| *taken == FULL)
    }

    fn give(&mut self, block: Block) {
        self.0[block.cell] &= !block.mask();
    }

    fn has(&self, block: &Block) -> bool {
        self.0[block.cell] & block.mask() != 0
    }
}

/// A part of an item's own atlas that is copied to the sheet.
#[derive(Debug)]
struct Part {
    /// Where the part starts in the coordinates the quads have now.
    from: [f32; 2],
    image: Image,
    block: Option<Block>,
}

impl Part {
    /// How many tiles it needs across and down.
    fn size(&self) -> [u32; 2] {
        [self.image.width, self.image.height].map(|side| side.div_ceil(TILE))
    }
}

/// An item with its model, whose texture coordinates count from the first cell for items, in
/// pixels of the sheet.
#[derive(Debug)]
pub struct Item {
    pub sprite: HeldSprite,
    parts: Vec<Part>,
    pub shown: bool,
    /// The frame it was last wanted in.
    pub used: u64,
    /// How near the nearest one that wants it is, squared.
    pub near: f32,
}

impl Item {
    pub fn new(mut sprite: HeldSprite) -> Self {
        let parts = parts_of(&sprite);
        sprite.atlas = Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        Self {
            sprite,
            parts,
            shown: false,
            used: 0,
            near: f32::MAX,
        }
    }

    /// Takes tiles for its textures and hands them over with the place on the sheet they belong
    /// to; false when there is no room.
    pub fn show(
        &mut self,
        tiles: &mut Tiles,
        start: u16,
        uploads: &mut Vec<([u32; 2], Image)>,
    ) -> bool {
        for part in &mut self.parts {
            part.block = tiles.take(part.size());
            if part.block.is_none() {
                self.hide(tiles);
                return false;
            }
        }
        let first = cell_origin(start).map(|c| c as f32);
        let moves: Vec<[f32; 6]> = self
            .parts
            .iter_mut()
            .filter_map(|part| {
                let origin = part.block?.origin(start);
                uploads.push((origin, part.image.clone()));
                let to = [0, 1].map(|i| origin[i] as f32 - first[i]);
                let [x, y] = part.from;
                let far = [x + part.image.width as f32, y + part.image.height as f32];
                part.from = to;
                Some([x, y, far[0], far[1], to[0] - x, to[1] - y])
            })
            .collect();
        let shift = |[x, y]: [f32; 2]| {
            moves
                .iter()
                .find(|part| x >= part[0] && y >= part[1] && x < part[2] && y < part[3])
                .map_or([0.0; 2], |part| [part[4], part[5]])
        };
        for quad in &mut self.sprite.model.quads {
            let [x, y] = shift([0, 1].map(|i| quad.uv.iter().map(|uv| uv[i]).sum::<f32>() / 4.0));
            for uv in &mut quad.uv {
                *uv = [uv[0] + x, uv[1] + y];
            }
        }
        if !self.sprite.textures.is_empty() {
            let mut textures = self.sprite.textures.to_vec();
            for texture in &mut textures {
                let [x, y] = shift(texture.at);
                texture.at = [texture.at[0] + x, texture.at[1] + y];
            }
            self.sprite.textures = textures.into();
        }
        self.shown = true;
        true
    }

    pub fn hide(&mut self, tiles: &mut Tiles) {
        for part in &mut self.parts {
            if let Some(block) = part.block.take() {
                tiles.give(block);
            }
        }
        self.shown = false;
    }

    /// The tiles [`Self::show`] would take of these.
    pub fn place(&self, mut tiles: Tiles) -> Option<Tiles> {
        let mut own = Tiles::default();
        for part in &self.parts {
            let block = tiles.take(part.size())?;
            own.0[block.cell] |= block.mask();
        }
        Some(own)
    }

    /// Gives its tiles back on a copy of the sheet's.
    pub fn leave(&self, tiles: &mut Tiles) {
        let blocks = self.parts.iter().filter_map(|part| part.block);
        blocks.for_each(|block| tiles.give(block));
    }

    pub fn lies_on(&self, tiles: &Tiles) -> bool {
        let mut blocks = self.parts.iter().filter_map(|part| part.block.as_ref());
        blocks.any(|block| tiles.has(block))
    }

    /// Whether there is no room for this one either when there is none for `other`.
    pub fn needs_as_much_as(&self, other: &Self) -> bool {
        match &other.parts[..] {
            [one] => {
                let [w, h] = one.size();
                let mut sizes = self.parts.iter().map(Part::size);
                sizes.any(|size| size[0] >= w && size[1] >= h)
            }
            parts => parts
                .iter()
                .map(Part::size)
                .eq(self.parts.iter().map(Part::size)),
        }
    }

    /// Where its first texture starts, from the first cell for items.
    pub fn origin(&self) -> [f32; 2] {
        self.parts.first().map_or([0.0; 2], |part| part.from)
    }
}

/// The parts of the item's atlas its model shows: each texture by itself, or, where the baker does
/// not name them, all that the quads reach.
fn parts_of(sprite: &HeldSprite) -> Vec<Part> {
    let cut = |from: [u32; 2], size: [u32; 2]| Part {
        from: from.map(|c| c as f32),
        image: crop(&sprite.atlas, from, size),
        block: None,
    };
    if !sprite.textures.is_empty() {
        return sprite
            .textures
            .iter()
            .map(|texture| {
                let side = texture.span as u32 + 2;
                cut(texture.at.map(|c| c as u32 - 1), [side; 2])
            })
            .collect();
    }
    let trident = sprite.special.as_ref().is_some_and(|s| s.kind == "trident");
    let least = if trident { TRIDENT_SIDE } else { 0.0 };
    let reach = [0, 1].map(|i| {
        let corners = sprite.model.quads.iter().flat_map(|quad| quad.uv);
        corners.map(|uv| uv[i]).fold(least, f32::max)
    });
    if reach.contains(&0.0) {
        return Vec::new();
    }
    // One texel more: a texture is padded by one on each side.
    vec![cut(
        [0; 2],
        reach.map(|c| (c.ceil() as u32 + 1).min(HELD_ATLAS)),
    )]
}

fn crop(image: &Image, from: [u32; 2], size: [u32; 2]) -> Image {
    let mut rgba = vec![0; (size[0] * size[1] * 4) as usize];
    let row = size[0] as usize * 4;
    for (y, to) in rgba.chunks_exact_mut(row).enumerate() {
        let at = ((from[1] as usize + y) * image.width as usize + from[0] as usize) * 4;
        if let Some(texels) = image.rgba.get(at..at + row) {
            to.copy_from_slice(texels);
        }
    }
    Image {
        width: size[0],
        height: size[1],
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_never_overlap_and_come_back() {
        let mut tiles = Tiles::default();
        let mut taken = Vec::new();
        for n in 0.. {
            let size = [[1, 1], [2, 2], [3, 1], [4, 4], [1, 1]][n % 5];
            match tiles.take(size) {
                Some(block) => taken.push(block),
                None => break,
            }
        }
        for (i, a) in taken.iter().enumerate() {
            assert!((0..2).all(|axis| a.at[axis] + a.size[axis] <= ACROSS));
            for b in &taken[..i] {
                assert!(a.cell != b.cell || a.mask() & b.mask() == 0);
            }
        }
        for block in taken {
            tiles.give(block);
        }
        assert_eq!(tiles.0, [0; ITEM_CELLS]);
        assert_eq!(tiles.take([ACROSS + 1, 1]), None);
        let singles = (0..).take_while(|_| tiles.take([1, 1]).is_some()).count();
        assert_eq!(singles, ITEM_CELLS * (ACROSS * ACROSS) as usize);
        assert!(tiles.are_full());
    }
}
