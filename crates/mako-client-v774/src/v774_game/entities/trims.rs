//! Armour trims: a pattern texture of the player's jar recoloured with a material's palette, as
//! the jar's `atlases/armor_trims.json` describes (paletted permutations). A combination is baked
//! into a texture cell the first time somebody near wears it.

use crate::v774_game::sheet::Area;
use mako_assets::{Image, decode_png, paint_trim};
use mako_protocol::v774::slot::{DataComponent, RegistryHolder, Slot};
use mako_world_v774::RegistryLookups;

pub const TRIM_SLOTS: usize = 32;

/// The first cell of the trim ring.
pub fn trim_start() -> u16 {
    Area::Trims.start()
}

/// Materials that have a darker palette for armour of their own material.
const DARKER: [&str; 5] = ["copper", "diamond", "gold", "iron", "netherite"];

/// Before the path of a texture that is taken as it is, in place of a pattern: armour, a cape or
/// wings, whose models are all made for a texture of the same size.
pub const TEXTURE: &str = "texture:";

/// The same before the path of a skin.
pub const SKIN: &str = "skin:";

/// The size a skin is drawn at.
const SKIN_SIZE: [u32; 2] = [64, 64];

/// The size of an armour texture; bigger ones of a pack are drawn at this size.
const ARMOUR: [u32; 2] = mako_render::v774::ARMOUR_TEX_SIZE;

/// One baked combination, borrowed from the stack and the registries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrimLook<'a> {
    /// The pattern's asset id, `namespace:name` or `name`.
    pub pattern: &'a str,
    pub palette: &'a str,
    pub darker: bool,
    pub leggings: bool,
}

/// The trim of an armour stack made of `armour` (its texture's name), if it has one.
pub fn trim_of<'a>(
    stack: &'a Slot,
    registries: &'a RegistryLookups,
    armour: &str,
    leggings: bool,
) -> Option<TrimLook<'a>> {
    let trim = stack.added.iter().find_map(|component| match component {
        DataComponent::Trim(trim) => Some(trim),
        _ => None,
    })?;
    let pattern = match &trim.pattern {
        RegistryHolder::Registry(id) => registries.name("minecraft:trim_pattern", *id)?,
        RegistryHolder::Direct(data) => &data.asset_id,
    };
    let (mut palette, mut darker) = match &trim.material {
        RegistryHolder::Registry(id) => {
            let name = registries.name("minecraft:trim_material", *id)?;
            (name.strip_prefix("minecraft:").unwrap_or(name), false)
        }
        RegistryHolder::Direct(data) => (data.asset_base.as_str(), false),
    };
    let own = match &trim.material {
        RegistryHolder::Direct(data) => data
            .override_armor_assets
            .iter()
            .find(|(asset, _)| asset.strip_prefix("minecraft:").unwrap_or(asset) == armour),
        RegistryHolder::Registry(_) => None,
    };
    if let Some((_, other)) = own {
        palette = other;
    } else if palette == armour && DARKER.contains(&palette) {
        darker = true;
    }
    Some(TrimLook {
        pattern,
        palette,
        darker,
        leggings,
    })
}

#[derive(Debug)]
struct Entry {
    pattern: String,
    palette: String,
    darker: bool,
    leggings: bool,
    /// Whether the jar had both textures; a miss is kept so it is not read again every frame.
    drawn: bool,
    used: u64,
}

impl Entry {
    fn is(&self, look: TrimLook<'_>) -> bool {
        self.leggings == look.leggings
            && self.darker == look.darker
            && self.pattern == look.pattern
            && self.palette == look.palette
    }
}

#[derive(Debug, Default)]
pub struct Trims {
    ring: Vec<Entry>,
    frame: u64,
    uploads: Vec<(u16, Image)>,
}

impl Trims {
    pub fn next_frame(&mut self) {
        self.frame += 1;
    }

    /// Bakes `look` if it has no cell yet. `read` returns a file of the player's jar.
    pub fn ensure(&mut self, look: TrimLook<'_>, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) {
        if let Some(entry) = self.ring.iter_mut().find(|entry| entry.is(look)) {
            entry.used = self.frame;
            return;
        }
        let index = if self.ring.len() < TRIM_SLOTS {
            self.ring.len()
        } else {
            let oldest = self.ring.iter().enumerate().min_by_key(|(_, e)| e.used);
            match oldest {
                // Every cell is on screen this frame: leave the newcomer without a trim.
                Some((index, entry)) if entry.used < self.frame => index,
                _ => return,
            }
        };
        let image = bake(look, read);
        let entry = Entry {
            pattern: look.pattern.to_string(),
            palette: look.palette.to_string(),
            darker: look.darker,
            leggings: look.leggings,
            drawn: image.is_some(),
            used: self.frame,
        };
        if index == self.ring.len() {
            self.ring.push(entry);
        } else {
            self.ring[index] = entry;
        }
        if let Some(image) = image {
            self.uploads.push((trim_start() + index as u16, image));
        }
    }

    pub fn cell(&self, look: TrimLook<'_>) -> Option<u16> {
        let index = self.ring.iter().position(|entry| entry.is(look))?;
        self.ring[index].drawn.then(|| trim_start() + index as u16)
    }

    pub fn drain_uploads(&mut self) -> std::vec::Drain<'_, (u16, Image)> {
        self.uploads.drain(..)
    }
}

fn bake(look: TrimLook<'_>, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<Image> {
    for (prefix, size) in [(TEXTURE, ARMOUR), (SKIN, SKIN_SIZE)] {
        if let Some(path) = look.pattern.strip_prefix(prefix) {
            let image = decode_png(&read(path)?).ok()?;
            return fitted(&image, size);
        }
    }
    let (namespace, name) = look
        .pattern
        .split_once(':')
        .unwrap_or(("minecraft", look.pattern));
    let layer = if look.leggings {
        "humanoid_leggings"
    } else {
        "humanoid"
    };
    let pattern = read(&format!(
        "assets/{namespace}/textures/trims/entity/{layer}/{name}.png"
    ))?;
    let mut image = decode_png(&pattern).ok()?;
    let suffix = if look.darker { "_darker" } else { "" };
    let material = format!("{}{suffix}", look.palette);
    paint_trim(&mut image, read, "armor_trims", &material)?;
    fitted(&image, ARMOUR)
}

/// Every texel of a texture of `size` from the same place of `image`.
fn fitted(image: &Image, size: [u32; 2]) -> Option<Image> {
    let [width, height] = size;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let from = [x * image.width / width, y * image.height / height];
            let at = ((from[1] * image.width + from[0]) * 4) as usize;
            rgba.extend_from_slice(image.rgba.get(at..at + 4)?);
        }
    }
    Some(Image {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::nbt::Nbt;
    use mako_protocol::v774::slot::{ArmorTrim, TrimMaterialData, TrimPatternData};

    use super::*;

    fn stack(material: &str, overrides: &[(&str, &str)]) -> Slot {
        Slot {
            count: 1,
            item_id: 1,
            added: vec![DataComponent::Trim(Box::new(ArmorTrim {
                material: RegistryHolder::Direct(Box::new(TrimMaterialData {
                    asset_base: material.to_string(),
                    override_armor_assets: overrides
                        .iter()
                        .map(|(a, b)| (a.to_string(), b.to_string()))
                        .collect(),
                    description: Nbt::String(String::new()),
                })),
                pattern: RegistryHolder::Direct(Box::new(TrimPatternData {
                    asset_id: "minecraft:wild".to_string(),
                    description: Nbt::String(String::new()),
                    decal: false,
                })),
            }))],
            removed: Vec::new(),
        }
    }

    #[test]
    fn armour_of_the_trim_material_takes_the_darker_palette() {
        let registries = RegistryLookups::default();
        let gold = stack("gold", &[]);
        let on_gold = trim_of(&gold, &registries, "gold", false).unwrap();
        assert_eq!((on_gold.palette, on_gold.darker), ("gold", true));
        assert!(!trim_of(&gold, &registries, "iron", false).unwrap().darker);
        let resin = stack("resin", &[]);
        assert!(!trim_of(&resin, &registries, "resin", false).unwrap().darker);
        let named = stack("gold", &[("minecraft:iron", "gold_darker")]);
        let look = trim_of(&named, &registries, "iron", false).unwrap();
        assert_eq!((look.palette, look.darker), ("gold_darker", false));
    }

    fn image(texels: &[[u8; 4]]) -> Image {
        Image {
            width: texels.len() as u32,
            height: 1,
            rgba: texels.concat(),
        }
    }

    #[test]
    fn a_trim_takes_the_materials_colours_and_keeps_its_holes() {
        let mut trim = image(&[[10, 10, 10, 255], [20, 20, 20, 255], [20, 20, 20, 0]]);
        let key = image(&[[10, 10, 10, 255], [20, 20, 20, 255]]);
        let palette = image(&[[200, 0, 0, 255], [0, 200, 0, 255]]);
        let mut read = |path: &str| {
            let palettes = "assets/minecraft/textures/trims/color_palettes/";
            let picture = match path.strip_prefix(palettes)? {
                "trim_palette.png" => &key,
                "resin.png" => &palette,
                _ => return None,
            };
            mako_assets::encode_png(picture).ok()
        };
        paint_trim(&mut trim, &mut read, "armor_trims", "resin").unwrap();
        assert_eq!(trim.rgba, [200, 0, 0, 255, 0, 200, 0, 255, 20, 20, 20, 0]);
    }

    /// A pack may draw its textures in any shape. The model decides how big they have to be, or half
    /// of the texture would be missing.
    #[test]
    fn the_use_of_a_texture_decides_its_size_and_not_its_shape() {
        use super::super::custom_armour::CustomArmour;
        use super::super::{pack_look, pack_texture};
        // The lower half of every picture is green.
        let picture = |width: u32, height: u32| {
            let green = |i: u32| if i / width < height / 2 { 0 } else { 200 };
            let image = Image {
                width,
                height,
                rgba: (0..width * height)
                    .flat_map(|i| [0, green(i), 0, 255])
                    .collect(),
            };
            mako_assets::encode_png(&image).ok()
        };
        let mut read = |path: &str| match path {
            "assets/pack/equipment/suit.json" => {
                Some(br#"{"layers":{"humanoid":[{"texture":"pack:suit"}]}}"#.to_vec())
            }
            "assets/pack/textures/skin.png" => picture(64, 32),
            _ => picture(64, 64),
        };
        let mut armour = CustomArmour::default();
        armour.ensure("pack:suit", &mut read);
        let suit = armour.layers("pack:suit", mako_render::v774::ArmourPiece::Chest);
        let cape = pack_texture("pack:cape", TEXTURE).unwrap();
        let skin = pack_texture("pack:skin", SKIN).unwrap();
        for (look, size) in [
            (suit[0].look(), [64, 32]),
            (pack_look(&cape), [64, 32]),
            (pack_look(&skin), [64, 64]),
        ] {
            let baked = bake(look, &mut read).unwrap();
            assert_eq!([baked.width, baked.height], size, "{look:?}");
            let row = |y: u32| baked.rgba[(y * 64 * 4) as usize + 1];
            let middle = size[1] / 2;
            let rows = [0, middle - 1, middle, size[1] - 1].map(row);
            assert_eq!(rows, [0, 0, 200, 200], "{look:?}");
        }
    }

    /// A pack may draw its trims finer; they are drawn at the size the armour's texture places are for.
    #[test]
    fn a_trim_of_a_finer_pack_is_brought_to_the_size_of_armour() {
        let picture = |width: u32, height: u32, colour: fn(u32, u32) -> [u8; 4]| {
            let texels = (0..height).flat_map(|y| (0..width).flat_map(move |x| colour(x, y)));
            let rgba = texels.collect();
            let image = Image {
                width,
                height,
                rgba,
            };
            mako_assets::encode_png(&image).unwrap()
        };
        // The right half of the pattern has the second key colour.
        let pattern = |x: u32, _: u32| [if x < 64 { 10 } else { 20 }, 0, 0, 255];
        let mut read = |path: &str| {
            Some(if path.ends_with("/wild.png") {
                picture(128, 64, pattern)
            } else if path.ends_with("/trim_palette.png") {
                picture(2, 1, |x, _| [10 + 10 * x as u8, 0, 0, 255])
            } else {
                picture(2, 1, |x, _| [0, 100 + 100 * x as u8, 0, 255])
            })
        };
        let look = TrimLook {
            pattern: "minecraft:wild",
            palette: "quartz",
            darker: false,
            leggings: false,
        };
        let baked = bake(look, &mut read).unwrap();
        assert_eq!([baked.width, baked.height], [64, 32]);
        let green = |x: usize| baked.rgba[x * 4 + 1];
        assert_eq!(
            [green(0), green(31), green(32), green(63)],
            [100, 100, 200, 200]
        );
    }
}
