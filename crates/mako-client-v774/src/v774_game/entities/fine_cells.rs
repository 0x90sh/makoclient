//! Textures that have a cell of their own on the entity sheet and that a resource pack brings in a finer
//! size. The cell holds them in the size of the game's own; what is in view gets a finer copy beside the
//! textures of the passive mobs, see `mob_textures`.

use mako_assets::{Image, ResourcePack, VersionJar, decode_png};
use mako_render::v774::FineCopy;
use rustc_hash::FxHashMap;

use super::EntitiesV774Client;
use super::mob_textures::{crop, fitted};

/// The file with the finer texture of a cell, and the size the game's own has.
#[derive(Debug, Clone, PartialEq)]
pub struct FineCell {
    pub path: Box<str>,
    pub own: [u32; 2],
}

#[derive(Default)]
pub struct FineCells {
    cells: FxHashMap<u16, FineCell>,
    /// The cells the last frame showed, and how near.
    pub(super) used: Vec<(u16, u32)>,
}

impl EntitiesV774Client {
    /// What cell `slot` holds, if a pack has it finer; `None` if not. To be called whenever a texture goes
    /// into the cell.
    pub fn set_fine_cell(&mut self, slot: u16, fine: Option<FineCell>) {
        match fine {
            Some(fine) => {
                self.fine.cells.insert(slot, fine);
            }
            None => {
                self.fine.cells.remove(&slot);
            }
        }
    }

    pub fn forget_fine_cells(&mut self) {
        self.fine = FineCells::default();
    }

    /// Tells which of the cells with a finer texture the last frame showed, before the textures of this
    /// frame are loaded.
    pub fn note_fine_cells(&mut self, used: impl Iterator<Item = (u16, u32)>) {
        self.fine.used.clear();
        self.fine.used.extend(used);
    }

    /// As [`Self::note_fine_cells`], beside those it was told already.
    pub fn note_more_fine_cells(&mut self, used: impl Iterator<Item = (u16, u32)>) {
        self.fine.used.extend(used);
    }

    /// Asks for the copies of what the last frame showed.
    pub(super) fn want_fine_cells(&mut self) {
        for (slot, near) in &self.fine.used {
            if let Some(FineCell { path, own }) = self.fine.cells.get(slot) {
                self.passive.textures.want_copy(path, *own, *near);
            }
        }
    }

    /// The finer copy of what cell `slot` holds, if there is one now.
    pub fn fine_copy(&self, slot: u16) -> Option<FineCopy> {
        let fine = self.fine.cells.get(&slot)?;
        self.passive.textures.copy(&fine.path)
    }

    /// The cells with a finer texture, and its copy if there is one now.
    pub fn fine_cells(&self) -> impl Iterator<Item = (u16, Option<FineCopy>)> + '_ {
        let cells = self.fine.cells.iter();
        cells.map(|(&slot, fine)| (slot, self.passive.textures.copy(&fine.path)))
    }
}

/// What the packs of `jar` have at `path` for a cell that shows the first `size` texels of the game's own
/// texture there: that part in the size of the game's own, and the file if it is finer. `None` when the
/// packs leave the size as it is.
pub fn packed_texture(
    jar: &mut VersionJar,
    path: &str,
    size: [u32; 2],
) -> Option<(Image, Option<FineCell>)> {
    let bytes = jar.read(path).ok()?;
    let file = png_size(&bytes)?;
    let own = png_size(&plain(jar, path)?)?;
    if file == own || size[0] > own[0] || size[1] > own[1] {
        return None;
    }
    let image = crop(
        &fitted(decode_png(&bytes).ok()?, own),
        0,
        0,
        size[0],
        size[1],
    );
    let finer = file[0] > own[0] || file[1] > own[1];
    let path = path.into();
    Some((image, finer.then_some(FineCell { path, own })))
}

/// The game's own file.
fn plain(jar: &mut VersionJar, path: &str) -> Option<Vec<u8>> {
    let packs: Vec<ResourcePack> = jar.take_packs();
    let bytes = jar.read(path).ok();
    jar.put_packs(packs);
    bytes
}

fn png_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let (_, head) = bytes.split_at_checked(16)?;
    let (width, rest) = head.split_first_chunk::<4>()?;
    let height = rest.first_chunk::<4>()?;
    let size = [width, height].map(|side| u32::from_be_bytes(*side));
    size.iter().all(|side| *side > 0).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_of_a_picture_is_read_from_its_first_bytes() {
        let image = Image {
            width: 48,
            height: 20,
            rgba: vec![0; 48 * 20 * 4],
        };
        let png = mako_assets::encode_png(&image).unwrap();
        assert_eq!(png_size(&png), Some([48, 20]));
        assert_eq!(png_size(&png[..20]), None);
        assert_eq!(png_size(&[]), None);
    }
}
