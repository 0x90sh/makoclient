//! The textures of the passive mobs and the vehicles on the entity sheet, from the jar with the resource
//! packs on top. A pack may have them in any size, each in another. They lie on the sheet as fine as the
//! pack has them while there is room, and coarser when many are in view, but never coarser than the
//! game's own: in that size all of them have room at once, so a pack takes no mob its body.
//!
//! The mobs with cells of their own, the clothes of villagers, armour and arrows lie in these cells in the
//! size of the game's own. If a pack has them finer, a copy lies here beside the others while there is room.
//!
//! The pictures of paintings lie here too. A server can send any number of them: they never take a mob its
//! texture, but its fineness, and those that find no room are not drawn.

use mako_assets::{Image, decode_png};
use mako_render::v774::{
    DRAGON_DISSOLVE, DRAGON_EYES, DRAGON_EYES_AT, DRAGON_TEX_SIZE, DRAGON_TEXTURE, FineCopy,
    cell_origin,
};
use rustc_hash::{FxHashMap, FxHashSet};

use super::{dragon_slot, hanging};
use crate::v774_game::sheet::Area;
use crate::v774_game::sheet_pool::{DECORATION, POOL_CELLS, SheetPool, Upload};

type Read<'a> = dyn FnMut(&str) -> Option<Vec<u8>> + 'a;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub slot: u16,
    /// Where the texture starts inside its cell, in texels; before it for the dragon's eyes, of
    /// which only a part is loaded.
    pub shift: [i32; 2],
    pub size: [u32; 2],
}

/// The dragon's texture has cells of its own, which dragon heads use too.
pub fn fixed_placement(path: &str) -> Option<Placement> {
    (path == DRAGON_TEXTURE).then(|| Placement {
        slot: dragon_slot(),
        shift: [0, 0],
        size: DRAGON_TEX_SIZE,
    })
}

/// The dragon's texture and the one whose alpha says when each of its texels goes.
struct Dissolving {
    skin: Image,
    order: Image,
}

/// Stands for the dragon's texture with holes.
pub const DISSOLVED: &str = "dissolved dragon";
/// How long a dragon dies, in ticks: a texel is gone once its alpha in `dragon_exploding.png` is
/// under the share of this that has passed. Drawn over two real frames with every other limit, 62
/// and 126 of 255 fit best at 48.8 and 98.7 ticks (`1.21.11-shots-newmobs/dragon_die`).
const DYING_TICKS: f32 = 200.0;

/// How many textures are read in a frame, near mobs first, so that a zoo that comes into view does not
/// stop the game.
const LOADS: usize = 16;
/// No more are read in a frame once they have this many texels together.
const TEXELS: u64 = 1024 * 512;
/// A picture with more texels is read once, as coarse as the game's own, and not again for another size.
const ONCE: u64 = 1024 * 1024;
/// Textures with a longer side are drawn at a half, a third and so on of their size.
const LARGEST: u32 = 256;
/// A finer texture moves out for one that is at least this much nearer, as a square of the distance.
const NEARER: u32 = 4;
/// After this many copies without room no other is tried in a frame.
const TRIES: usize = 8;
/// A texture that was in view this many frames ago makes room for a finer one.
const IDLE: u64 = 200;
/// Textures that are remembered: a server can name any number of pictures. More than have room at once.
const MAX_KNOWN: usize = 2048;

/// What is known of a texture since it was first read.
#[derive(Debug, Clone, Copy)]
struct Known {
    file: [u32; 2],
    /// The size it has in the game's own files.
    own: [u32; 2],
    /// It lies on the sheet at one part in this many of the file's size.
    times: u32,
    /// The texture has a cell of its own, and this is a finer copy that may go.
    copy: bool,
}

impl Known {
    fn new(path: &str, file: [u32; 2], own: [u32; 2]) -> Self {
        let mut known = Self {
            file,
            own: if path == DRAGON_EYES { file } else { own },
            times: file[0].max(file[1]).div_ceil(LARGEST),
            copy: false,
        };
        if known.is_huge() {
            while known.is_finer() {
                known.times *= 2;
            }
        }
        known
    }

    fn at(&self, times: u32) -> [u32; 2] {
        self.file.map(|side| (side / times).max(1))
    }

    fn size(&self) -> [u32; 2] {
        self.at(self.times)
    }

    fn is_huge(&self) -> bool {
        texels(self.file) > ONCE
    }

    /// Finer than the game's own, so that it may be drawn coarser.
    fn is_finer(&self) -> bool {
        self.size()
            .iter()
            .zip(self.own)
            .any(|(&side, own)| side > own)
    }

    /// Coarser than the pack has it, and could be finer.
    fn is_coarse(&self) -> bool {
        !self.is_huge() && self.times / 2 >= self.file[0].max(self.file[1]).div_ceil(LARGEST)
    }
}

fn note(list: &mut FxHashMap<Box<str>, (u32, [u32; 2])>, path: &str, own: [u32; 2], rank: u32) {
    match list.get_mut(path) {
        Some((nearest, _)) => *nearest = rank.min(*nearest),
        None => {
            list.insert(path.into(), (rank, own));
        }
    }
}

/// Whether `far` is so much farther away than `rank` that it gives its room to it.
fn is_much_farther(far: u32, rank: u32) -> bool {
    match (far.checked_sub(DECORATION), rank.checked_sub(DECORATION)) {
        (Some(far), Some(rank)) => far / NEARER > rank,
        (None, Some(_)) => false,
        _ => far / NEARER > rank,
    }
}

fn texels([width, height]: [u32; 2]) -> u64 {
    u64::from(width) * u64::from(height)
}

pub struct Textures {
    pub(super) pool: SheetPool,
    known: FxHashMap<Box<str>, Known>,
    dissolving: Option<Dissolving>,
    /// How much of the dragon that lies on the sheet is gone, of 255.
    dissolved: u8,
    /// The nearest dying dragon of this frame: how near, and how much of it is gone.
    dying: Option<(u32, u8)>,
    failed: FxHashSet<Box<str>>,
    /// What this frame shows and is not on the sheet: how near it is and the size of the game's own.
    missing: FxHashMap<Box<str>, (u32, [u32; 2])>,
    /// Copies that this frame could show.
    copies: FxHashMap<Box<str>, (u32, [u32; 2])>,
    uploads: Vec<Upload>,
    /// Texels and pictures read in this frame.
    read: (u64, usize),
    /// Something of this frame found no room, though all others are as coarse as they may be.
    crowded: bool,
}

impl Default for Textures {
    fn default() -> Self {
        Self {
            pool: SheetPool::new(Area::Pool.start(), POOL_CELLS),
            known: FxHashMap::default(),
            dissolving: None,
            dissolved: 0,
            dying: None,
            failed: FxHashSet::default(),
            missing: FxHashMap::default(),
            copies: FxHashMap::default(),
            uploads: Vec::new(),
            read: (0, 0),
            crowded: false,
        }
    }
}

impl Textures {
    /// A new frame. All that it shows has to be asked for before [`Self::load`].
    pub fn begin(&mut self) {
        self.pool.begin();
        self.dying = None;
        self.read = (0, 0);
        self.crowded = false;
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, Upload> {
        self.uploads.drain(..)
    }

    pub fn get(&self, path: &str) -> Option<Placement> {
        fixed_placement(path).or_else(|| {
            let place = self.pool.get(path)?;
            let mut shift = place.shift.map(|v| v as i32);
            let mut size = place.size;
            if path == DRAGON_EYES {
                shift = [0, 1].map(|i| shift[i] - DRAGON_EYES_AT[i] as i32);
                size = DRAGON_TEX_SIZE;
            }
            let slot = place.slot;
            Some(Placement { slot, shift, size })
        })
    }

    /// Keeps `path` on the sheet, or remembers that it is missing there. `own` is the size of the game's
    /// own texture.
    pub fn want(&mut self, path: &str, own: [u32; 2], rank: u32) {
        let done = fixed_placement(path).is_some() || self.failed.contains(path);
        if !done && !self.pool.touch(path, rank) {
            note(&mut self.missing, path, own, rank);
        }
    }

    /// Keeps the finer copy of a texture that has a cell of its own, or remembers that it is missing.
    pub fn want_copy(&mut self, path: &str, own: [u32; 2], rank: u32) {
        if !self.failed.contains(path) && !self.pool.touch(path, rank) {
            note(&mut self.copies, path, own, rank);
        }
    }

    /// Where the finer copy of a texture lies.
    pub fn copy(&self, path: &str) -> Option<FineCopy> {
        let (known, place) = (self.known.get(path)?, self.pool.get(path)?);
        let [x, y] = cell_origin(place.slot);
        Some(FineCopy {
            at: [x + place.shift[0], y + place.shift[1]],
            scale: [0, 1].map(|i| place.size[i] as f32 / known.own[i] as f32),
        })
    }

    /// Asks for the dragon's texture as it is `age` ticks into its death. All dying dragons share the one
    /// of the nearest.
    pub fn want_dissolved(&mut self, age: f32, rank: u32) {
        let gone = ((age / DYING_TICKS).clamp(0.0, 1.0) * 255.0) as u8;
        if self.dying.is_none_or(|(nearest, _)| rank < nearest) {
            self.dying = Some((rank, gone));
        }
    }

    /// Loads what is missing and brings the sizes into line with the room there is. Call it once all that
    /// this frame shows was asked for.
    pub fn load(&mut self, read: &mut Read<'_>) {
        self.dissolve(read);
        if !self.missing.is_empty() {
            let mut missing: Vec<_> = self.missing.drain().collect();
            missing.sort_unstable_by(|(path, (rank, _)), (other, (far, _))| {
                (rank, path).cmp(&(far, other))
            });
            for (path, (rank, own)) in missing {
                if self.read.1 >= LOADS || self.read.0 >= TEXELS {
                    return;
                }
                self.load_one(&path, own, rank, read);
            }
        }
        if self.crowded {
            // What got finer now would have to get coarser again in the next frame.
            self.copies.clear();
            return;
        }
        self.load_copies(read);
        if self.read.1 == 0 {
            self.refine(read);
        }
    }

    /// The copies of this frame that are not there yet, while there is room beside everything else.
    fn load_copies(&mut self, read: &mut Read<'_>) {
        let mut copies: Vec<_> = self.copies.drain().collect();
        copies.sort_unstable_by(|(path, (rank, _)), (other, (far, _))| {
            (rank, path).cmp(&(far, other))
        });
        let mut waiting = self.nearest_coarse();
        let mut tries = 0;
        for (path, (rank, own)) in copies {
            if self.read.1 >= LOADS || self.read.0 >= TEXELS {
                return;
            }
            // This one would only have to give the room back to a nearer one.
            if is_much_farther(rank, waiting) || tries == TRIES {
                return;
            }
            let picture = if self.known.contains_key(&*path) {
                None
            } else {
                let Some(image) = self.open(&path, read) else {
                    continue;
                };
                self.learn(&path, &image, own);
                Some(image)
            };
            let Some(known) = self.known.get_mut(&*path) else {
                continue;
            };
            *known = Known::new(&path, known.file, known.own);
            known.copy = true;
            if !known.is_finer() {
                self.failed.insert(path);
                continue;
            }
            let at = loop {
                if let Some(at) = self.pool.insert_beside(&path, known.size(), rank, 0) {
                    break Some(at);
                }
                known.times *= 2;
                if !known.is_finer() {
                    break None;
                }
            };
            if let Some(at) = at {
                match picture.or_else(|| self.open(&path, read)) {
                    Some(image) => self.upload(&path, &image, at),
                    None => self.pool.remove(&path),
                }
            } else if self.gives_way(rank, read) {
                return;
            } else {
                waiting = waiting.min(rank);
                tries += 1;
            }
        }
    }

    /// How near the nearest texture is that the pack has finer than it lies here.
    fn nearest_coarse(&self) -> u32 {
        self.known
            .iter()
            .filter(|(_, known)| known.is_coarse())
            .filter_map(|(path, _)| self.pool.rank(path))
            .min()
            .unwrap_or(u32::MAX)
    }

    /// Makes the farthest finer texture coarser, if it is much farther away than `rank`.
    fn gives_way(&mut self, rank: u32, read: &mut Read<'_>) -> bool {
        match self.farthest_finer() {
            Some((finer, far)) if is_much_farther(far, rank) => {
                self.coarsen(&finer, read);
                true
            }
            _ => false,
        }
    }

    fn learn(&mut self, path: &str, image: &Image, own: [u32; 2]) {
        if self.known.len() >= MAX_KNOWN {
            self.known.retain(|path, _| self.pool.get(path).is_some());
        }
        let known = Known::new(path, [image.width, image.height], own);
        self.known.insert(path.into(), known);
    }

    fn load_one(&mut self, path: &str, own: [u32; 2], rank: u32, read: &mut Read<'_>) {
        let mut picture = None;
        if !self.known.contains_key(path) {
            let Some(image) = self.open(path, read) else {
                return;
            };
            self.learn(path, &image, own);
            picture = Some(image);
        }
        if let Some(known) = self.known.get_mut(path) {
            *known = Known::new(path, known.file, known.own);
        }
        // As fine as there is room without taking it from what is in view.
        let at = loop {
            let Some(known) = self.known.get_mut(path) else {
                return;
            };
            if let Some(at) = self.pool.insert_beside(path, known.size(), rank, 0) {
                break Some(at);
            }
            if !known.is_finer() {
                break None;
            }
            known.times *= 2;
        };
        let at = at.or_else(|| self.make_room(path, rank, read));
        // Without room the texture is not read again in every frame.
        let Some(at) = at else {
            self.crowded = true;
            return;
        };
        let Some(image) = picture.or_else(|| self.open(path, read)) else {
            self.pool.remove(path);
            return;
        };
        self.upload(path, &image, at);
    }

    /// Room for a texture that is as coarse as it may be: the farthest finer ones get coarser, and if that
    /// is not enough, what is farther away goes.
    fn make_room(&mut self, path: &str, rank: u32, read: &mut Read<'_>) -> Option<[u32; 2]> {
        let size = self.known.get(path)?.size();
        // One step is always allowed: the picture that needs the room may have used up the frame's texels.
        let mut first = true;
        while std::mem::take(&mut first) || self.read.0 < TEXELS {
            let Some((finer, _)) = self.farthest_finer() else {
                break;
            };
            if self.known.get(&finer).is_some_and(|known| known.copy) {
                self.pool.remove(&finer);
            } else {
                self.coarsen(&finer, read);
            }
            if let Some(at) = self.pool.insert_beside(path, size, rank, 0) {
                return Some(at);
            }
        }
        self.pool.insert(path, size, rank)
    }

    /// The texture in view that is finer than the game's own and whose user is the farthest away.
    fn farthest_finer(&self) -> Option<(Box<str>, u32)> {
        self.known
            .iter()
            .filter(|(_, known)| known.is_finer() && !known.is_huge())
            .filter_map(|(path, _)| Some((self.pool.rank(path)?, path)))
            .max()
            .map(|(rank, path)| (path.clone(), rank))
    }

    /// Half the size, and a place among the small ones: what it leaves is room for a large one.
    fn coarsen(&mut self, path: &str, read: &mut Read<'_>) {
        let (Some(known), Some(rank)) = (self.known.get_mut(path), self.pool.rank(path)) else {
            return;
        };
        known.times *= 2;
        if known.copy && !known.is_finer() {
            self.pool.remove(path);
            return;
        }
        let at = self.pool.insert_beside(path, known.size(), rank, 0);
        if let (Some(at), Some(image)) = (at, self.open(path, read)) {
            self.upload(path, &image, at);
        } else {
            self.pool.remove(path);
        }
    }

    /// Once nothing is missing: those that are coarser than the pack has them get finer, the nearest first,
    /// if there is room or one that is much farther away can give it. One change a frame.
    fn refine(&mut self, read: &mut Read<'_>) {
        let mut coarse: Vec<_> = self
            .known
            .iter()
            .filter(|(_, known)| known.is_coarse())
            .filter_map(|(path, known)| {
                Some((self.pool.rank(path)?, path.clone(), known.times / 2))
            })
            .collect();
        coarse.sort_unstable();
        let mut waiting = u32::MAX;
        for (rank, path, times) in coarse {
            // This one would only have to give the room back to a nearer one.
            if is_much_farther(rank, waiting) {
                return;
            }
            let Some(size) = self.known.get(&path).map(|known| known.at(times)) else {
                continue;
            };
            if let Some(at) = self.pool.insert_beside(&path, size, rank, IDLE) {
                if let Some(known) = self.known.get_mut(&path) {
                    known.times = times;
                }
                match self.open(&path, read) {
                    Some(image) => self.upload(&path, &image, at),
                    None => self.pool.remove(&path),
                }
                return;
            }
            if self.gives_way(rank, read) {
                return;
            }
            waiting = waiting.min(rank);
        }
    }

    fn open(&mut self, path: &str, read: &mut Read<'_>) -> Option<Image> {
        let image = open(path, read);
        self.read.1 += 1;
        match &image {
            Some(image) => self.read.0 += texels([image.width, image.height]),
            None => {
                self.failed.insert(path.into());
            }
        }
        image
    }

    fn upload(&mut self, path: &str, image: &Image, at: [u32; 2]) {
        let known = self.known.get(path);
        // The file of a pack in a folder was changed while the game runs: its place has the old size.
        if known.is_some_and(|known| known.file != [image.width, image.height]) {
            self.known.remove(path);
            self.pool.remove(path);
            return;
        }
        let times = known.map_or(1, |known| known.times);
        self.uploads.push((at, shrunk(image, times)));
    }

    /// Puts the dragon's texture without the texels that are gone on the sheet, once a frame.
    fn dissolve(&mut self, read: &mut Read<'_>) {
        let Some((rank, gone)) = self.dying else {
            return;
        };
        let held = self.pool.touch(DISSOLVED, rank);
        if held && self.dissolved == gone || self.failed.contains(DISSOLVED) {
            return;
        }
        if self.dissolving.is_none() {
            let mut load = |path| {
                decode_png(&read(path)?)
                    .ok()
                    .map(|image| fitted(image, DRAGON_TEX_SIZE))
            };
            let (Some(skin), Some(order)) = (load(DRAGON_TEXTURE), load(DRAGON_DISSOLVE)) else {
                self.failed.insert(DISSOLVED.into());
                return;
            };
            self.dissolving = Some(Dissolving { skin, order });
        }
        let Some(Dissolving { skin, order }) = &self.dissolving else {
            return;
        };
        let Some(at) = self.pool.insert(DISSOLVED, DRAGON_TEX_SIZE, rank) else {
            return;
        };
        let mut left = skin.clone();
        let (texels, _) = left.rgba.as_chunks_mut::<4>();
        let (orders, _) = order.rgba.as_chunks::<4>();
        for (texel, order) in texels.iter_mut().zip(orders) {
            if order[3] < gone {
                texel[3] = 0;
            }
        }
        self.uploads.push((at, left));
        self.dissolved = gone;
    }
}

/// The picture at `path` as it is in the file, or the part of it that is drawn.
fn open(path: &str, read: &mut Read<'_>) -> Option<Image> {
    if !path.starts_with("assets/") {
        return Some(hanging::picture(path, read));
    }
    let image = decode_png(&read(path)?).ok()?;
    if path == DRAGON_EYES {
        let [x, y] = DRAGON_EYES_AT;
        return Some(crop(&fitted(image, DRAGON_TEX_SIZE), x, y, 128, 128));
    }
    (image.width > 0 && image.height > 0).then_some(image)
}

/// `image` at another size, each texel from the one its middle lies on.
pub fn fitted(image: Image, [width, height]: [u32; 2]) -> Image {
    if [image.width, image.height] == [width, height] {
        return image;
    }
    sampled(&image, [width, height], |x, y| {
        [
            (2 * x + 1) * image.width / (2 * width),
            (2 * y + 1) * image.height / (2 * height),
        ]
    })
}

/// The middle one of every `times` texels of every `times`-th row.
fn shrunk(image: &Image, times: u32) -> Image {
    let size = [image.width, image.height].map(|side| (side / times).max(1));
    let middle = |at: u32, side: u32| (at * times + times / 2).min(side - 1);
    sampled(image, size, |x, y| {
        [middle(x, image.width), middle(y, image.height)]
    })
}

pub fn crop(image: &Image, x: u32, y: u32, w: u32, h: u32) -> Image {
    sampled(image, [w, h], |column, row| [x + column, y + row])
}

fn sampled(image: &Image, [width, height]: [u32; 2], from: impl Fn(u32, u32) -> [u32; 2]) -> Image {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let [x, y] = from(x, y);
            let at = ((y * image.width + x) * 4) as usize;
            rgba.extend_from_slice(&image.rgba[at..at + 4]);
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(side: u32) -> Vec<u8> {
        let rgba = (0..side * side)
            .flat_map(|i| [(i % side) as u8, 0, 0, 255])
            .collect();
        let image = Image {
            width: side,
            height: side,
            rgba,
        };
        mako_assets::encode_png(&image).unwrap()
    }

    #[test]
    fn a_texture_is_read_once_and_a_large_one_shrunk() {
        let mut reads = 0;
        let mut textures = Textures::default();
        for _ in 0..3 {
            textures.begin();
            for (rank, path) in ["assets/cow", "assets/large", "assets/none", "assets/cow"]
                .into_iter()
                .enumerate()
            {
                textures.want(path, [64, 64], rank as u32);
            }
            textures.load(&mut |path| {
                reads += 1;
                match path {
                    "assets/none" => None,
                    "assets/large" => Some(png(512)),
                    _ => Some(png(64)),
                }
            });
        }
        assert_eq!(reads, 3);
        assert_eq!(textures.get("assets/cow").unwrap().size, [64, 64]);
        assert_eq!(textures.get("assets/large").unwrap().size, [256, 256]);
        assert!(textures.get("assets/none").is_none());
        let (_, large) = &textures.uploads[1];
        assert_eq!([large.rgba[4], large.rgba[8]], [3, 5]);
    }

    /// A picture that takes long to read is read once, however much room there is.
    #[test]
    fn a_huge_picture_is_taken_as_coarse_as_the_games_own() {
        let mut reads = 0;
        let mut textures = Textures::default();
        for _ in 0..5 {
            textures.begin();
            textures.want("assets/huge", [64, 64], 0);
            textures.load(&mut |_| {
                reads += 1;
                Some(png(1100))
            });
        }
        assert_eq!(reads, 1);
        let [width, _] = textures.get("assets/huge").unwrap().size;
        assert!((32..=64).contains(&width), "{width}");
    }

    /// The area is full when a near kind comes whose picture is as large as all that may be read in a frame:
    /// something fine gets coarser, and nobody loses the body.
    #[test]
    fn a_new_kind_with_a_large_picture_takes_no_other_its_body() {
        // Three rows of eight large ones, and two rows of 32 small ones in what is left below them.
        let fine = (0..24).map(|n| (format!("assets/fine {n}"), 256));
        let plain = (0..64).map(|n| (format!("assets/plain {n}"), 64));
        let far: Vec<(String, u32)> = fine.chain(plain).collect();
        let mut textures = Textures::default();
        for frame in 0..100 {
            textures.begin();
            for (i, (path, _)) in far.iter().enumerate() {
                textures.want(path, [64, 64], 1000 + i as u32);
            }
            if frame == 99 {
                for (path, side) in &far {
                    let size = textures.get(path).map(|place| place.size);
                    assert_eq!(size, Some([*side; 2]), "{path}");
                }
                textures.want("assets/near", [64, 64], 1);
            }
            textures.load(&mut |path| {
                let kind = path.split(' ').next();
                let side = match kind {
                    Some("assets/near") => 1024,
                    Some("assets/fine") => 256,
                    _ => 64,
                };
                Some(png(side))
            });
        }
        assert!(textures.get("assets/near").is_some());
        for (path, _) in &far {
            assert!(textures.get(path).is_some(), "{path}");
        }
    }

    #[test]
    fn a_file_that_changed_its_size_is_measured_again() {
        let mut textures = Textures::default();
        let mut side = 64;
        for frame in 0..4 {
            if frame == 1 {
                // It has to be read again.
                textures.pool.remove("assets/cow");
                side = 512;
            }
            textures.begin();
            textures.want("assets/cow", [64, 64], 0);
            textures.load(&mut |_| Some(png(side)));
            for (_, image) in textures.drain_uploads() {
                assert_eq!(image.width, if frame == 0 { 64 } else { 256 });
            }
        }
        assert_eq!(textures.get("assets/cow").unwrap().size, [256, 256]);
    }

    /// One frame of `mobs` and of `pictures`, each with its size in the game and its rank.
    fn frame(
        textures: &mut Textures,
        mobs: &[(String, u32)],
        pictures: &[(String, u32)],
        read: &mut Read<'_>,
    ) {
        textures.begin();
        for (asset, rank) in pictures {
            textures.want(asset, [64, 64], DECORATION + rank);
        }
        for (path, rank) in mobs {
            textures.want(path, [64, 64], *rank);
        }
        textures.load(read);
    }

    fn names(count: u32, path: &str, end: &str) -> Vec<(String, u32)> {
        let name = |n| (format!("{path}{n}{end}"), 100 + n);
        (0..count).map(name).collect()
    }

    fn sides(textures: &Textures, names: &[(String, u32)]) -> Vec<u32> {
        let side = |(path, _): &(String, u32)| textures.get(path).map_or(0, |place| place.size[0]);
        names.iter().map(side).collect()
    }

    /// Mobs with fine textures fill the pool, and then a painting comes into view.
    #[test]
    fn fine_textures_give_way_to_a_painting() {
        let mut textures = Textures::default();
        let mobs = names(40, "assets/minecraft/textures/entity/mob_", ".png");
        let read = &mut |_: &str| Some(png(256));
        for _ in 0..60 {
            frame(&mut textures, &mobs, &[], read);
        }
        let before = sides(&textures, &mobs);
        assert!(before.iter().all(|&side| side >= 64));
        assert!(before.iter().filter(|&&side| side == 256).count() > 10);
        let painting = [("minecraft:kebab".to_string(), 5)];
        for _ in 0..3 {
            frame(&mut textures, &mobs, &painting, read);
        }
        assert!(sides(&textures, &painting)[0] >= 64);
        for _ in 0..60 {
            frame(&mut textures, &mobs, &painting, read);
            assert!(sides(&textures, &mobs).iter().all(|&side| side >= 64));
            assert!(sides(&textures, &painting)[0] >= 64);
        }
        // Then all stay as they are.
        textures.uploads.clear();
        frame(&mut textures, &mobs, &painting, read);
        assert!(textures.uploads.is_empty());
    }

    /// A gallery with all of the game's own paintings and as many of a server's, in the size of the
    /// game's own and in one of a pack that has not room for all.
    #[test]
    fn a_hundred_different_paintings_hang_at_once_and_stay() {
        let pictures = names(102, "shop:picture_", "");
        for side in [64, 128, 256] {
            let mut textures = Textures::default();
            let mut reads = 0;
            for _ in 0..300 {
                let before = reads;
                frame(&mut textures, &[], &pictures, &mut |_| {
                    reads += 1;
                    Some(png(side))
                });
                assert!(reads - before <= 2 * LOADS);
            }
            let places: FxHashSet<_> = pictures
                .iter()
                .map(|(asset, _)| textures.get(asset).unwrap())
                .map(|place| (place.slot, place.shift))
                .collect();
            assert_eq!(places.len(), pictures.len(), "{side}");
            if side == 64 {
                assert_eq!(reads, pictures.len(), "each picture is read once");
            }
            textures.uploads.clear();
            frame(&mut textures, &[], &pictures, &mut |_| Some(png(side)));
            assert!(textures.uploads.is_empty(), "{side}");
        }
    }

    /// A server's endless large pictures leave the mobs their textures, and once there is no room
    /// left nothing is read any more.
    #[test]
    fn paintings_never_take_the_place_of_a_mob() {
        let mut textures = Textures::default();
        let mobs = names(30, "assets/minecraft/textures/entity/mob_", ".png");
        let pictures = names(200, "shop:large_", "");
        let mut reads = 0;
        for n in 0..400 {
            if n == 390 {
                reads = 0;
            }
            textures.begin();
            for (asset, rank) in &pictures {
                textures.want(asset, [256, 256], DECORATION + rank);
            }
            for (path, rank) in &mobs {
                textures.want(path, [64, 64], 5000 + rank);
            }
            textures.load(&mut |_| {
                reads += 1;
                Some(png(256))
            });
            // Eight pictures of this size are read in a frame, those of the mobs first.
            assert!(n < 4 || !sides(&textures, &mobs).contains(&0), "{n}");
        }
        assert_eq!(reads, 0);
        let shown = sides(&textures, &pictures);
        assert!(shown.iter().filter(|&&side| side == 256).count() > 15);
    }

    #[test]
    fn a_server_cannot_fill_the_memory_with_names_of_pictures() {
        let mut textures = Textures::default();
        for n in 0..3 * MAX_KNOWN as u32 / 16 {
            let pictures: Vec<_> = (0..16).map(|i| (format!("shop:{n}_{i}"), i)).collect();
            frame(&mut textures, &[], &pictures, &mut |_| None);
        }
        assert!(textures.known.len() <= MAX_KNOWN);
        assert!(textures.failed.is_empty());
    }

    #[test]
    fn dying_dragons_share_the_picture_of_the_nearest() {
        let mut textures = Textures::default();
        for frame in 0..3 {
            textures.begin();
            for dragon in 0..100u16 {
                let near = u32::from(dragon.abs_diff(40));
                textures.want_dissolved(f32::from(dragon) + frame as f32, 500 + near);
            }
            textures.load(&mut |_| Some(png(256)));
            assert!(textures.drain_uploads().count() <= 1);
            assert_eq!(
                textures.dissolved,
                ((40.0 + frame as f32) / DYING_TICKS * 255.0) as u8
            );
        }
        assert!(textures.get(DISSOLVED).is_some());
    }
}
