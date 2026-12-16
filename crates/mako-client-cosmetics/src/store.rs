use std::sync::Arc;

use crate::cosmetics::CapeChoice;

pub const CAPE_W: usize = 30;
pub const CAPE_H: usize = 48;
const BACK_W: usize = 10;
const BACK_H: usize = 16;
const PIXEL_SPAN: u8 = (CAPE_W / BACK_W) as u8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    Code,
    Coins(u32),
    Free,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: Arc<str>,
    /// The longer text in the store's side panel.
    pub about: Arc<str>,
    pub offer: Offer,
    pub cape: Option<CapeChoice>,
    pub grant: Arc<str>,
}

impl Item {
    pub fn owned(&self) -> bool {
        crate::cosmetics::owned().is_some_and(|owned| owned.has(&self.grant))
    }

    pub fn note(&self) -> &'static str {
        match self.offer {
            Offer::Code => "With a code",
            Offer::Coins(_) => "With Mako Coins",
            Offer::Free => "Free",
        }
    }
}

pub fn items() -> Arc<[Item]> {
    crate::cosmetics::store_items()
}

pub type Pixel = (u8, u8, u8, u32);

pub fn cape_back(png: &[u8]) -> Vec<Pixel> {
    back_pixels(png).unwrap_or_default()
}

fn back_pixels(png: &[u8]) -> Option<Vec<Pixel>> {
    let image = mako_assets::player_cape(png).ok()?;
    let mut pixels = Vec::with_capacity(BACK_W * BACK_H);
    for y in 0..BACK_H {
        for x in 0..BACK_W {
            let at = ((y + 1) * image.width as usize + x + 1) * 4;
            let texel = image.rgba.get(at..at + 4)?;
            if texel[3] >= 128 {
                let span = usize::from(PIXEL_SPAN);
                pixels.push((
                    (x * span) as u8,
                    (y * span) as u8,
                    PIXEL_SPAN,
                    rgb_of(texel),
                ));
            }
        }
    }
    Some(pixels)
}

fn rgb_of(texel: &[u8]) -> u32 {
    u32::from(texel[0]) << 16 | u32::from(texel[1]) << 8 | u32::from(texel[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cape_preview_has_pixels() {
        for choice in CapeChoice::listed().iter().skip(1) {
            assert!(choice.thumbnail().len() > BACK_W * BACK_H / 2, "{choice:?}");
        }
        assert!(CapeChoice::NONE.thumbnail().is_empty());
        assert!(cape_back(b"not a png").is_empty());
    }

    #[test]
    fn every_item_grants_something_the_owned_list_knows() {
        let items = items();
        let all = crate::cosmetics::Owned::from_items(items.iter().map(|item| &*item.grant));
        assert!(items.iter().all(|item| all.has(&item.grant)));
    }

    #[test]
    fn every_listed_cape_is_one_store_item() {
        let items = items();
        for item in items.iter() {
            assert!(!item.note().is_empty());
            if let Some(cape) = item.cape {
                assert_eq!(cape.item().as_deref(), Some(&*item.grant));
            }
        }
        for &choice in CapeChoice::listed().iter().skip(1) {
            if choice
                .meta()
                .is_some_and(|m| m.source == crate::cosmetics::Source::Private)
            {
                continue;
            }
            assert_eq!(
                items
                    .iter()
                    .filter(|item| item.cape == Some(choice))
                    .count(),
                1
            );
        }
    }
}
