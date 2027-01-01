//! Where the textures of the items shown in the world lie on the entity sheet. An item's own atlas
//! has room for 36 textures of 16 x 16 and holds one or two, so the few cells of the sheet are
//! split into small tiles, and each item takes only the tiles its textures need. A resource pack may
//! have finer textures: they lie there as fine as they are while there is room, and coarser when many
//! are in view, but never coarser than the game's own.

use mako_assets::{HELD_ATLAS, HeldSprite, HeldTexture, ICON, Image, fitted};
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
    /// Single tiles come from the last cell on, larger blocks from the first one: small textures
    /// would leave no room for a large one, though there is enough in all.
    fn take(&mut self, size: [u32; 2]) -> Option<Block> {
        let columns = ACROSS.checked_sub(size[0])?;
        let rows = ACROSS.checked_sub(size[1])?;
        let corner = Block {
            cell: 0,
            at: [0; 2],
            size,
        };
        let corner = corner.mask();
        for cell in 0..ITEM_CELLS {
            let cell = if size == [1, 1] {
                ITEM_CELLS - 1 - cell
            } else {
                cell
            };
            let taken = &mut self.0[cell];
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
    /// Its first texel in the item's own atlas.
    from: [f32; 2],
    /// Its first texel now, from the first cell for items.
    at: [f32; 2],
    image: Image,
    block: Option<Block>,
}

/// An item with its model, whose texture coordinates count from the first cell for items, in
/// pixels of the sheet.
#[derive(Debug)]
pub struct Item {
    pub sprite: HeldSprite,
    parts: Vec<Part>,
    /// The part each quad shows, and its texture coordinates in the item's own atlas.
    home: Vec<(usize, [[f32; 2]; 4])>,
    /// Its textures may be shown coarser: they are pictures by themselves.
    shrinks: bool,
    /// Its textures are shown at one part in this many of their size.
    pub times: u32,
    pub shown: bool,
    /// The frame it was last wanted in.
    pub used: u64,
    /// How near the nearest one that wants it is, squared.
    pub near: f32,
}

impl Item {
    pub fn new(mut sprite: HeldSprite) -> Self {
        let parts = parts_of(&sprite);
        let shrinks = !sprite.textures.is_empty();
        sprite.atlas = Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        let home = sprite.model.quads.iter().map(|quad| {
            let middle = [0, 1].map(|i| quad.uv.iter().map(|uv| uv[i]).sum::<f32>() / 4.0);
            let holds = |part: &Part| {
                let size = [part.image.width as f32, part.image.height as f32];
                (0..2).all(|i| (0.0..=size[i]).contains(&(middle[i] - part.from[i])))
            };
            (parts.iter().position(holds).unwrap_or(0), quad.uv)
        });
        Self {
            home: home.collect(),
            sprite,
            parts,
            shrinks,
            times: 1,
            shown: false,
            used: 0,
            near: f32::MAX,
        }
    }

    /// Whether it is finer at `times` than the game's own textures are.
    pub fn is_finer(&self, times: u32) -> bool {
        let finer = |part: &Part| self.side(part, times) > ICON;
        self.shrinks && self.parts.iter().any(finer)
    }

    /// The side of a texture on the sheet. None gets coarser than the game's own.
    fn side(&self, part: &Part, times: u32) -> u32 {
        let side = part.image.width;
        if self.shrinks && side > ICON {
            (side / times).max(ICON)
        } else {
            side
        }
    }

    /// The sizes of its textures on the sheet.
    fn sizes(&self, times: u32) -> impl Iterator<Item = [u32; 2]> + '_ {
        self.parts
            .iter()
            .map(move |part| match self.side(part, times) {
                side if side == part.image.width => [part.image.width, part.image.height],
                side => [side; 2],
            })
    }

    /// How many tiles each of its textures needs across and down.
    fn sizes_in_tiles(&self, times: u32) -> impl Iterator<Item = [u32; 2]> + '_ {
        let frame = 2 * self.frame();
        let sizes = self.sizes(times);
        sizes.map(move |size| size.map(|side| (side + frame).div_ceil(TILE)))
    }

    /// The largest `times` that makes a difference.
    fn coarsest(&self) -> u32 {
        let mut times = 1;
        while self.is_finer(times) {
            times *= 2;
        }
        times
    }

    /// How many tiles it has.
    pub fn tiles(&self) -> u32 {
        let blocks = self.parts.iter().filter_map(|part| part.block);
        blocks.map(|block| block.size[0] * block.size[1]).sum()
    }

    /// Takes tiles for its textures at one part in `times` of their size, and hands them over with
    /// the place on the sheet they belong to; false when there is no room. Then it stays as it was.
    pub fn show(
        &mut self,
        times: u32,
        tiles: &mut Tiles,
        start: u16,
        uploads: &mut Vec<([u32; 2], Image)>,
    ) -> bool {
        let mut blocks = Vec::with_capacity(self.parts.len());
        for size in self.sizes_in_tiles(times) {
            let Some(block) = tiles.take(size) else {
                blocks.into_iter().for_each(|block| tiles.give(block));
                return false;
            };
            blocks.push(block);
        }
        self.hide(tiles);
        let origins: Vec<[u32; 2]> = blocks.iter().map(|block| block.origin(start)).collect();
        for (part, block) in self.parts.iter_mut().zip(blocks) {
            part.block = Some(block);
        }
        uploads.extend(origins.iter().copied().zip(self.pictures(times)));
        self.lay(times, start, &origins);
        true
    }

    /// The room each of its textures takes on the sheet at `times`, its frame included.
    pub fn rooms(&self, times: u32) -> impl Iterator<Item = [u32; 2]> + '_ {
        let frame = 2 * self.frame();
        self.sizes(times)
            .map(move |size| size.map(|side| side + frame))
    }

    /// What goes into those rooms.
    pub fn pictures(&self, times: u32) -> impl Iterator<Item = Image> + '_ {
        let sizes = self.parts.iter().zip(self.sizes(times));
        sizes.map(|(part, size)| {
            let image = fitted(&part.image, size);
            if self.frame() > 0 {
                framed(&image)
            } else {
                image
            }
        })
    }

    /// Points the model at its textures in the rooms that start at `origins`, as pixels from the
    /// cell `start`.
    pub fn lay(&mut self, times: u32, start: u16, origins: &[[u32; 2]]) {
        let frame = self.frame();
        let first = cell_origin(start).map(|c| c as f32);
        let place_of = |origin: [u32; 2]| [0, 1].map(|i| (origin[i] + frame) as f32 - first[i]);
        let mut parts = self.parts.iter().zip(origins);
        if self.shown && self.times == times && parts.all(|(part, &at)| part.at == place_of(at)) {
            return;
        }
        for (part, &origin) in self.parts.iter_mut().zip(origins) {
            part.at = place_of(origin);
        }
        let sizes: Vec<[u32; 2]> = self.sizes(times).collect();
        for (quad, (part, home)) in self.sprite.model.quads.iter_mut().zip(&self.home) {
            if let (Some(part), Some(size)) = (self.parts.get(*part), sizes.get(*part)) {
                let times = part.image.width as f32 / size[0] as f32;
                let place = |i: usize, c: f32| part.at[i] + (c - part.from[i]) / times;
                quad.uv = home.map(|uv| [place(0, uv[0]), place(1, uv[1])]);
            }
        }
        if self.shrinks {
            let textures = self.sprite.textures.iter().zip(&self.parts).zip(&sizes);
            self.sprite.textures = textures
                .map(|((texture, part), size)| HeldTexture {
                    name: texture.name.clone(),
                    at: part.at,
                    span: size[0] as f32,
                })
                .collect();
        }
        self.times = times;
        self.shown = true;
    }

    pub fn hide(&mut self, tiles: &mut Tiles) {
        for part in &mut self.parts {
            if let Some(block) = part.block.take() {
                tiles.give(block);
            }
        }
        self.shown = false;
    }

    /// The width of the frame its textures need around them. Those that are one picture have it.
    fn frame(&self) -> u32 {
        u32::from(self.shrinks)
    }

    /// The tiles [`Self::show`] would take of these for it at its coarsest.
    pub fn place(&self, mut tiles: Tiles) -> Option<Tiles> {
        let mut own = Tiles::default();
        for size in self.sizes_in_tiles(self.coarsest()) {
            let block = tiles.take(size)?;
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

    /// Whether there is no room for this one either when there is none for `other`, both at their
    /// coarsest.
    pub fn needs_as_much_as(&self, other: &Self) -> bool {
        let mut own = self.sizes_in_tiles(self.coarsest());
        let mut others = other.sizes_in_tiles(other.coarsest());
        if other.parts.len() == 1 {
            let one = others.next();
            return one.is_some_and(|[w, h]| own.any(|size| size[0] >= w && size[1] >= h));
        }
        own.eq(others)
    }

    /// Where its first texture starts, from the first cell for items.
    pub fn origin(&self) -> [f32; 2] {
        self.parts.first().map_or([0.0; 2], |part| part.at)
    }

    /// Its first texel of the first picture of 16 by 16 or more.
    pub fn icon(&self) -> [f32; 2] {
        self.origin().map(|c| c + (1 - self.frame()) as f32)
    }

    /// How many texels its first texture is wide on the sheet.
    pub fn span(&self) -> f32 {
        let first = self.sprite.textures.first();
        first.map_or(ICON as f32, |texture| texture.span)
    }
}

/// The parts of the item's atlas its model shows: each texture by itself, or, where the baker does
/// not name them, all that the quads reach.
fn parts_of(sprite: &HeldSprite) -> Vec<Part> {
    let cut = |from: [u32; 2], size: [u32; 2]| Part {
        from: from.map(|c| c as f32),
        at: from.map(|c| c as f32),
        image: crop(&sprite.atlas, from, size),
        block: None,
    };
    if !sprite.textures.is_empty() {
        return sprite
            .textures
            .iter()
            .map(|texture| cut(texture.at.map(|c| c as u32), [texture.span as u32; 2]))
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
    // One texel more: such a texture is padded by one on each side, if at all.
    let size = reach.map(|c| (c.ceil() as u32 + 1).min(HELD_ATLAS));
    vec![cut([0; 2], size)]
}

/// The picture with its outermost texels once more around it.
fn framed(image: &Image) -> Image {
    let [width, height] = [image.width, image.height].map(|side| side + 2);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let y = y.saturating_sub(1).min(image.height - 1);
        for x in 0..width {
            let x = x.saturating_sub(1).min(image.width - 1);
            let at = (y * image.width + x) as usize * 4;
            rgba.extend(image.rgba.get(at..at + 4).unwrap_or(&[0; 4]));
        }
    }
    Image {
        width,
        height,
        rgba,
    }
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

    fn item(sides: &[u32]) -> Item {
        let cell = 66;
        let width = cell * sides.len() as u32;
        let texel = |x: u32, y: u32| [(x % cell) as u8, y as u8, (x / cell) as u8, 255];
        let texels = (0..cell).flat_map(|y| (0..width).map(move |x| (x, y)));
        let quad = |(index, side): (usize, &u32)| {
            let [left, top] = [(index as u32 * cell + 1) as f32, 1.0];
            let far = *side as f32;
            mako_assets::HeldQuad {
                corners: [[0.0; 3]; 4],
                uv: [
                    [left, top],
                    [left + far, top],
                    [left + far, top + far],
                    [left, top + far],
                ],
                normal: [0.0, 0.0, 1.0],
                tint: 255,
            }
        };
        let display = mako_assets::ItemDisplay::default();
        Item::new(HeldSprite {
            model: mako_assets::HeldModel {
                quads: sides.iter().enumerate().map(quad).collect(),
                block: false,
                frame_turned: false,
                third_person: display,
                first_person: display,
                head: display,
            },
            special: None,
            atlas: Image {
                width,
                height: cell,
                rgba: texels.flat_map(|(x, y)| texel(x, y)).collect(),
            },
            textures: sides
                .iter()
                .enumerate()
                .map(|(index, side)| HeldTexture {
                    name: format!("t{index}"),
                    at: [(index as u32 * cell + 1) as f32, 1.0],
                    span: *side as f32,
                })
                .collect(),
            first_person_left: None,
            contexts: Box::default(),
            stack_colour: 0,
            more: Vec::new(),
        })
    }

    #[test]
    fn a_fine_texture_lies_on_the_sheet_as_fine_as_asked() {
        let mut tiles = Tiles::default();
        let mut item = item(&[64, 16, 24]);
        for (times, spans, taken) in [
            (1, [64, 16, 24], 16 + 1 + 4),
            (2, [32, 16, 16], 4 + 1 + 1),
            (4, [16; 3], 3),
        ] {
            assert_eq!(item.is_finer(times), times < 4);
            let mut uploads = Vec::new();
            assert!(item.show(times, &mut tiles, 0, &mut uploads));
            assert_eq!(item.tiles(), taken);
            assert_eq!(
                tiles.0.iter().map(|cell| cell.count_ones()).sum::<u32>(),
                taken
            );
            for (index, (at, image)) in uploads.iter().enumerate() {
                let texture = &item.sprite.textures[index];
                assert_eq!(texture.span, spans[index] as f32);
                assert_eq!([image.width, image.height], [spans[index] + 2; 2]);
                // The quad reaches from the first to the last texel of the picture in its frame.
                let [first, _, last, _] = item.sprite.model.quads[index].uv;
                assert_eq!(first, texture.at);
                assert_eq!(first, at.map(|c| c as f32 + 1.0));
                assert_eq!(last, first.map(|c| c + texture.span));
                let texel = |x: u32, y: u32| {
                    let at = ((y + 1) * image.width + x + 1) as usize * 4;
                    [image.rgba[at], image.rgba[at + 1], image.rgba[at + 2]].map(u32::from)
                };
                let from = |c: u32| c * [64, 16, 24][index] / spans[index] + 1;
                assert_eq!(texel(3, 5), [from(3), from(5), index as u32]);
            }
        }
        item.hide(&mut tiles);
        assert_eq!(tiles.0, [0; ITEM_CELLS]);
    }

    #[test]
    fn small_ones_do_not_take_the_room_of_a_large_one() {
        let mut tiles = Tiles::default();
        for _ in 0..(ITEM_CELLS - 1) * (ACROSS * ACROSS) as usize {
            assert!(tiles.take([1, 1]).is_some());
        }
        assert!(tiles.take([4, 4]).is_some());
        // Without room an item keeps the place it has.
        let mut item = item(&[16]);
        assert!(item.show(1, &mut tiles, 0, &mut Vec::new()));
        while tiles.take([1, 1]).is_some() {}
        let before = item.origin();
        assert!(!item.show(1, &mut tiles, 0, &mut Vec::new()));
        assert!(item.shown && item.origin() == before);
    }
}
