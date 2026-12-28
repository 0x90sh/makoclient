use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::unicode_font::trim_page;

use crate::{
    GLYPH_CELL_BYTES, GLYPH_SIZES_PATH, GlyphSizes, Image, MinecraftDir, ResourcePack, VersionJar,
    decode_png, glyph_cell, glyph_location, glyph_page_path, page_alpha,
};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

type Loader = Box<dyn FnMut(u8) -> Option<Image> + Send>;

enum Page {
    Unread,
    Missing,
    Ready { size: u32, alpha: Vec<u8> },
}

struct Pages {
    loader: Loader,
    pages: Vec<Page>,
}

pub struct UnicodeFont {
    id: u32,
    sizes: GlyphSizes,
    pages: Mutex<Pages>,
    forced: AtomicBool,
}

fn open_jar(packs: &[ResourcePack]) -> crate::Result<VersionJar> {
    Ok(MinecraftDir::locate()?
        .version("1.8.9")?
        .with_packs(packs.to_vec()))
}

impl fmt::Debug for UnicodeFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnicodeFont")
            .field("id", &self.id)
            .field("forced", &self.forced)
            .finish_non_exhaustive()
    }
}

impl UnicodeFont {
    pub fn new(
        sizes: GlyphSizes,
        loader: impl FnMut(u8) -> Option<Image> + Send + 'static,
    ) -> Self {
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            sizes,
            pages: Mutex::new(Pages {
                loader: Box::new(loader),
                pages: (0..256).map(|_| Page::Unread).collect(),
            }),
            forced: AtomicBool::new(false),
        }
    }

    /// The jar is closed again once the glyph sizes are read; it is opened and kept only when
    /// a glyph page is first wanted, which most players never do.
    pub fn open(packs: Vec<ResourcePack>) -> Option<Self> {
        let mut jar = open_jar(&packs)
            .map_err(|error| log::warn!("cannot open the 1.8.9 jar for the unicode font: {error}"))
            .ok()?;
        let sizes = match jar
            .read(GLYPH_SIZES_PATH)
            .and_then(|bytes| GlyphSizes::parse(&bytes))
        {
            Ok(sizes) => sizes,
            Err(error) => {
                log::warn!("cannot read the glyph sizes, unicode text is drawn as ?: {error}");
                return None;
            }
        };
        drop(jar);
        let mut jar = None;
        Some(Self::new(sizes, move |page| {
            if jar.is_none() {
                jar = open_jar(&packs)
                    .map_err(|error| log::warn!("cannot open the 1.8.9 jar again: {error}"))
                    .ok();
            }
            let path = glyph_page_path(page);
            match jar
                .as_mut()?
                .read(&path)
                .and_then(|bytes| decode_png(&bytes))
            {
                Ok(image) => Some(image),
                Err(error) => {
                    log::warn!("cannot read {path}: {error}");
                    None
                }
            }
        }))
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn sizes(&self) -> &GlyphSizes {
        &self.sizes
    }

    pub fn forced(&self) -> bool {
        self.forced.load(Ordering::Relaxed)
    }

    pub fn set_forced(&self, forced: bool) {
        self.forced.store(forced, Ordering::Relaxed);
    }

    pub fn cell(&self, point: u16) -> Option<[u8; GLYPH_CELL_BYTES]> {
        let (page, ..) = glyph_location(point);
        let mut guard = self.pages.lock().ok()?;
        let Pages { loader, pages } = &mut *guard;
        let slot = &mut pages[usize::from(page)];
        if matches!(slot, Page::Unread) {
            *slot = match loader(page).and_then(|image| {
                let (size, alpha) = trim_page(page_alpha(&image)?, image.width);
                Some(Page::Ready { size, alpha })
            }) {
                Some(ready) => ready,
                None => Page::Missing,
            };
        }
        match slot {
            Page::Ready { size, alpha } => glyph_cell(alpha, *size, point),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    fn page(size: u32, lit: (u32, u32)) -> Image {
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        rgba[((lit.1 * size + lit.0) * 4 + 3) as usize] = 255;
        Image {
            width: size,
            height: size,
            rgba,
        }
    }

    fn sizes() -> GlyphSizes {
        GlyphSizes::parse(&vec![0x0f; crate::GLYPH_COUNT]).unwrap()
    }

    #[test]
    fn pages_load_lazily_once() {
        let loads = Arc::new(AtomicUsize::new(0));
        let counter = loads.clone();
        let font = UnicodeFont::new(sizes(), move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
            Some(page(256, (0, 0)))
        });
        assert_eq!(loads.load(Ordering::Relaxed), 0);
        assert!(font.cell(0x0410).is_some());
        assert!(font.cell(0x0411).is_some());
        assert_eq!(loads.load(Ordering::Relaxed), 1);
        assert!(font.cell(0x0510).is_some());
        assert_eq!(loads.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn missing_pages_are_not_retried() {
        let loads = Arc::new(AtomicUsize::new(0));
        let counter = loads.clone();
        let font = UnicodeFont::new(sizes(), move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
            None
        });
        assert!(font.cell(0x4e2d).is_none());
        assert!(font.cell(0x4e2e).is_none());
        assert_eq!(loads.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn bad_page_images_count_as_missing() {
        let font = UnicodeFont::new(sizes(), |_| {
            Some(Image {
                width: 100,
                height: 100,
                rgba: vec![0; 100 * 100 * 4],
            })
        });
        assert!(font.cell(0x0041).is_none());
    }

    #[test]
    fn cell_holds_the_pixels_of_the_requested_glyph() {
        let font = UnicodeFont::new(sizes(), |_| Some(page(256, (16 + 2, 3))));
        let cell = font.cell(0x0001).unwrap();
        let at = ((3 * 16 + 2) * 4 + 3) as usize;
        assert_eq!(cell[at], 255);
        assert!(
            font.cell(0x0000)
                .unwrap()
                .iter()
                .skip(3)
                .step_by(4)
                .all(|a| *a == 0)
        );
    }

    #[test]
    fn forced_flag_is_shared_and_ids_differ() {
        let a = UnicodeFont::new(sizes(), |_| None);
        let b = UnicodeFont::new(sizes(), |_| None);
        assert!(!a.forced());
        a.set_forced(true);
        assert!(a.forced() && !b.forced());
        assert_ne!(a.id(), b.id());
    }
}
