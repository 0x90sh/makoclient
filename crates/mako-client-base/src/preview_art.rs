use std::sync::{Arc, PoisonError, RwLock};

use mako_assets::{Image, decode_png};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tex {
    GrassTop,
    GrassSide,
    Dirt,
    Stone,
    DiamondOre,
    Planks,
    TntSide,
    TntTop,
    Fire,
    Sword,
    Bow,
    Diamond,
    Glint,
    Sun,
    Steve,
    Zombie,
    HeartBack,
    HeartFull,
    HeartHalf,
    Crit,
    MagicCrit,
}

impl Tex {
    pub const ALL: [Self; 21] = [
        Self::GrassTop,
        Self::GrassSide,
        Self::Dirt,
        Self::Stone,
        Self::DiamondOre,
        Self::Planks,
        Self::TntSide,
        Self::TntTop,
        Self::Fire,
        Self::Sword,
        Self::Bow,
        Self::Diamond,
        Self::Glint,
        Self::Sun,
        Self::Steve,
        Self::Zombie,
        Self::HeartBack,
        Self::HeartFull,
        Self::HeartHalf,
        Self::Crit,
        Self::MagicCrit,
    ];

    fn sources(self) -> &'static [Source] {
        const fn whole(path: &'static str) -> Source {
            Source { path, part: None }
        }
        const fn part(path: &'static str, sheet: u32, at: (u32, u32), side: u32) -> Source {
            Source {
                path,
                part: Some((sheet, at.0, at.1, side)),
            }
        }
        const ICONS: &str = "gui/icons.png";
        const PARTICLES: &str = "particle/particles.png";
        match self {
            Self::GrassTop => {
                const {
                    &[
                        whole("block/grass_block_top.png"),
                        whole("blocks/grass_top.png"),
                    ]
                }
            }
            Self::GrassSide => {
                const {
                    &[
                        whole("block/grass_block_side.png"),
                        whole("blocks/grass_side.png"),
                    ]
                }
            }
            Self::Dirt => const { &[whole("block/dirt.png"), whole("blocks/dirt.png")] },
            Self::Stone => const { &[whole("block/stone.png"), whole("blocks/stone.png")] },
            Self::DiamondOre => {
                const {
                    &[
                        whole("block/diamond_ore.png"),
                        whole("blocks/diamond_ore.png"),
                    ]
                }
            }
            Self::Planks => {
                const {
                    &[
                        whole("block/oak_planks.png"),
                        whole("blocks/planks_oak.png"),
                    ]
                }
            }
            Self::TntSide => const { &[whole("block/tnt_side.png"), whole("blocks/tnt_side.png")] },
            Self::TntTop => const { &[whole("block/tnt_top.png"), whole("blocks/tnt_top.png")] },
            Self::Fire => const { &[whole("block/fire_0.png"), whole("blocks/fire_layer_0.png")] },
            Self::Sword => {
                const {
                    &[
                        whole("item/diamond_sword.png"),
                        whole("items/diamond_sword.png"),
                    ]
                }
            }
            Self::Bow => const { &[whole("item/bow.png"), whole("items/bow_standby.png")] },
            Self::Diamond => const { &[whole("item/diamond.png"), whole("items/diamond.png")] },
            Self::Glint => {
                const {
                    &[
                        whole("misc/enchanted_glint_item.png"),
                        whole("misc/enchanted_item_glint.png"),
                    ]
                }
            }
            Self::Sun => {
                const {
                    &[
                        whole("environment/celestial/sun.png"),
                        whole("environment/sun.png"),
                    ]
                }
            }
            Self::Steve => {
                const {
                    &[
                        whole("entity/player/wide/steve.png"),
                        whole("entity/steve.png"),
                    ]
                }
            }
            Self::Zombie => const { &[whole("entity/zombie/zombie.png")] },
            Self::HeartBack => {
                const {
                    &[
                        whole("gui/sprites/hud/heart/container.png"),
                        part(ICONS, 256, (16, 0), 9),
                    ]
                }
            }
            Self::HeartFull => {
                const {
                    &[
                        whole("gui/sprites/hud/heart/full.png"),
                        part(ICONS, 256, (52, 0), 9),
                    ]
                }
            }
            Self::HeartHalf => {
                const {
                    &[
                        whole("gui/sprites/hud/heart/half.png"),
                        part(ICONS, 256, (61, 0), 9),
                    ]
                }
            }
            Self::Crit => {
                const {
                    &[
                        whole("particle/critical_hit.png"),
                        part(PARTICLES, 128, (8, 32), 8),
                    ]
                }
            }
            Self::MagicCrit => {
                const {
                    &[
                        whole("particle/enchanted_hit.png"),
                        part(PARTICLES, 128, (16, 32), 8),
                    ]
                }
            }
        }
    }

    fn tint(self) -> Option<[u8; 3]> {
        (self == Self::GrassTop).then_some([0x91, 0xbd, 0x59])
    }

    pub fn fallback(self) -> [u8; 4] {
        let [r, g, b] = match self {
            Self::GrassTop | Self::GrassSide => [0x5d, 0x9c, 0x3a],
            Self::Dirt => [0x86, 0x60, 0x43],
            Self::Stone => [0x7d, 0x7d, 0x7d],
            Self::DiamondOre | Self::Diamond | Self::Sword => [0x5d, 0xec, 0xf5],
            Self::Planks | Self::Bow => [0xa0, 0x7c, 0x47],
            Self::TntSide | Self::HeartFull | Self::HeartHalf => [0xd0, 0x30, 0x20],
            Self::TntTop => [0x90, 0x80, 0x70],
            Self::Fire => [0xe8, 0x76, 0x1a],
            Self::Glint => [0x80, 0x80, 0x80],
            Self::Sun => [0xff, 0xe6, 0x80],
            Self::Steve => [0xb4, 0x84, 0x5f],
            Self::Zombie => [0x4a, 0x7a, 0x3c],
            Self::HeartBack => [0x20, 0x10, 0x10],
            Self::Crit => [0xf0, 0xe6, 0xc8],
            Self::MagicCrit => [0x5a, 0xd2, 0xff],
        };
        [r, g, b, 255]
    }
}

struct Source {
    path: &'static str,
    part: Option<(u32, u32, u32, u32)>,
}

#[derive(Debug, Default)]
pub struct Art {
    images: [Option<Image>; Tex::ALL.len()],
}

impl Art {
    pub fn load(read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Self {
        let mut art = Self::default();
        for tex in Tex::ALL {
            art.images[tex as usize] = tex.sources().iter().find_map(|source| {
                let path = format!("assets/minecraft/textures/{}", source.path);
                let image = decode_png(&read(&path)?).ok()?;
                let mut image = match source.part {
                    Some(part) => cut(&image, part)?,
                    None => image,
                };
                if let Some(tint) = tex.tint() {
                    for pixel in image.rgba.as_chunks_mut::<4>().0 {
                        for (channel, by) in pixel.iter_mut().zip(tint) {
                            *channel = (u16::from(*channel) * u16::from(by) / 255) as u8;
                        }
                    }
                }
                Some(image)
            });
        }
        art
    }

    pub fn image(&self, tex: Tex) -> Option<&Image> {
        self.images[tex as usize].as_ref()
    }
}

fn cut(image: &Image, (sheet, x, y, side): (u32, u32, u32, u32)) -> Option<Image> {
    let scale = image.width / sheet;
    if scale == 0 {
        return None;
    }
    let (x, y, side) = (x * scale, y * scale, side * scale);
    if x + side > image.width || y + side > image.height {
        return None;
    }
    let rgba = (y..y + side)
        .flat_map(|row| {
            let start = ((row * image.width + x) * 4) as usize;
            image.rgba[start..start + side as usize * 4].iter().copied()
        })
        .collect();
    Some(Image {
        width: side,
        height: side,
        rgba,
    })
}

static ART: RwLock<Option<Arc<Art>>> = RwLock::new(None);

pub fn install(art: Art) {
    *ART.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(art));
}

pub fn current() -> Arc<Art> {
    if let Some(art) = ART.read().unwrap_or_else(PoisonError::into_inner).as_ref() {
        return Arc::clone(art);
    }
    static EMPTY: std::sync::OnceLock<Arc<Art>> = std::sync::OnceLock::new();
    Arc::clone(EMPTY.get_or_init(Arc::default))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_texture_is_listed_once_at_its_own_index() {
        for (index, tex) in Tex::ALL.into_iter().enumerate() {
            assert_eq!(tex as usize, index);
            assert!(!tex.sources().is_empty());
        }
    }

    #[test]
    fn missing_files_leave_the_texture_out() {
        let art = Art::load(&mut |_| None);
        assert!(Tex::ALL.into_iter().all(|tex| art.image(tex).is_none()));
    }

    #[test]
    fn a_part_of_a_sheet_scales_with_a_finer_pack() {
        let mut rgba = vec![0; 32 * 32 * 4];
        rgba[(2 * 32 + 4) * 4] = 9;
        let sheet = Image {
            width: 32,
            height: 32,
            rgba,
        };
        let part = cut(&sheet, (16, 2, 1, 4)).unwrap();
        assert_eq!((part.width, part.height), (8, 8));
        assert_eq!(part.rgba[0], 9);
        assert!(cut(&sheet, (16, 14, 0, 4)).is_none());
        assert!(cut(&sheet, (64, 0, 0, 4)).is_none());
    }
}
