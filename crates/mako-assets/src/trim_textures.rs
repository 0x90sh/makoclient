//! Pictures of armour trims that no file holds: a pattern whose key colours are replaced by those of
//! a material's palette, as the game's atlas files describe (`paletted_permutations`). A resource
//! pack may name palettes of its own there.

use std::collections::HashMap;

use serde_json::Value;

use crate::{Image, decode_png, encode_png};

type Read<'a> = &'a mut dyn FnMut(&str) -> Option<Vec<u8>>;

/// The game's key palette has 8 colours. More than this many texels of a pack's are not looked at.
const MAX_COLOURS: usize = 256;
const PALETTES: &str = "trims/color_palettes";
const KEY: &str = "trims/color_palettes/trim_palette";

fn texture_path(id: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("assets/{namespace}/textures/{path}.png")
}

/// The palettes of the material `name` (`quartz`, `iron_darker`) in the atlas `atlas`: the colours to
/// look for and those to put in their place.
fn palettes(read: Read<'_>, atlas: &str, name: &str) -> Option<[Image; 2]> {
    let read = &mut *read;
    let listed = read(&format!("assets/minecraft/atlases/{atlas}.json"))
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|json| {
            let sources = json.get("sources")?.as_array()?;
            sources.iter().find_map(|source| {
                let palette = source.get("permutations")?.get(name)?.as_str()?;
                let key = source.get("palette_key")?.as_str()?;
                Some([key.to_string(), palette.to_string()])
            })
        });
    let ids = listed.unwrap_or_else(|| [KEY.to_string(), format!("{PALETTES}/{name}")]);
    let [key, palette] = ids.map(|id| decode_png(&read(&texture_path(&id))?).ok());
    Some([key?, palette?])
}

/// Gives a pattern the colours of a material: every texel whose colour is one of the key palette's
/// takes the colour at the same place of the material's.
pub fn paint_trim(pattern: &mut Image, read: Read<'_>, atlas: &str, material: &str) -> Option<()> {
    let [key, palette] = palettes(read, atlas, material)?;
    let mut colours = HashMap::new();
    let pairs = key.rgba.as_chunks::<4>().0.iter();
    for ([r, g, b, _], to) in pairs.zip(palette.rgba.as_chunks::<4>().0).take(MAX_COLOURS) {
        colours.entry([*r, *g, *b]).or_insert(*to);
    }
    for texel in pattern.rgba.as_chunks_mut::<4>().0 {
        if texel[3] == 0 {
            continue;
        }
        if let Some(to) = colours.get(&texel[..3]) {
            texel[..3].copy_from_slice(&to[..3]);
            texel[3] = ((u16::from(texel[3]) * u16::from(to[3])) / 255) as u8;
        }
    }
    Some(())
}

/// Reads a file, or makes the picture of a trim on an item
/// (`trims/items/chestplate_trim_quartz`) that only the atlas knows.
pub fn read_with_trims(read: Read<'_>, path: &str) -> Option<Vec<u8>> {
    if let Some(bytes) = read(path) {
        return Some(bytes);
    }
    let (pattern, material) = path.strip_suffix(".png")?.rsplit_once("_trim_")?;
    if !pattern.contains("/textures/trims/items/") {
        return None;
    }
    let mut image = decode_png(&read(&format!("{pattern}_trim.png"))?).ok()?;
    paint_trim(&mut image, &mut *read, "items", material)?;
    encode_png(&image).ok()
}

/// The part of an item definition for a dyed stack, if it asks for the dye.
pub fn dyed_case(definition: &Value) -> Option<&Value> {
    let node = definition.get("model")?;
    let is = |key: &str, name: &str| {
        let value = node.get(key).and_then(Value::as_str);
        value.is_some_and(|value| value.strip_prefix("minecraft:").unwrap_or(value) == name)
    };
    let asks = is("property", "has_component") && is("component", "dyed_color");
    node.get("on_true").filter(|_| asks)
}

/// The part of an item definition for a stack trimmed with `material` (its registry name).
pub fn trimmed_case<'a>(definition: &'a Value, material: &str) -> Option<&'a Value> {
    let node = definition.get("model")?;
    let property = node.get("property")?.as_str()?;
    if property.rsplit(':').next() != Some("trim_material") {
        return None;
    }
    let same = |when: &Value| {
        let when = when.as_str().unwrap_or_default();
        when.strip_prefix("minecraft:").unwrap_or(when)
            == material.strip_prefix("minecraft:").unwrap_or(material)
    };
    node.get("cases")?
        .as_array()?
        .iter()
        .find(|case| match case.get("when") {
            Some(Value::Array(all)) => all.iter().any(same),
            Some(when) => same(when),
            None => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dots(colours: &[[u8; 4]]) -> Vec<u8> {
        encode_png(&Image {
            width: colours.len() as u32,
            height: 1,
            rgba: colours.concat(),
        })
        .unwrap()
    }

    #[test]
    fn a_trim_takes_the_palette_the_atlas_names() {
        let (dark, light) = ([10, 10, 10, 255], [90, 90, 90, 255]);
        let atlas = br#"{"sources": [{"type": "minecraft:paletted_permutations",
            "palette_key": "minecraft:trims/color_palettes/trim_palette",
            "permutations": {"ruby": "gems:palettes/ruby"}}]}"#;
        let files: HashMap<&str, Vec<u8>> = [
            ("assets/minecraft/atlases/items.json", atlas.to_vec()),
            (
                "assets/minecraft/textures/trims/items/boots_trim.png",
                dots(&[light, [0; 4], dark, [1, 2, 3, 255]]),
            ),
            (
                "assets/minecraft/textures/trims/color_palettes/trim_palette.png",
                dots(&[dark, light]),
            ),
            (
                "assets/gems/textures/palettes/ruby.png",
                dots(&[[80, 0, 0, 255], [255, 0, 0, 255]]),
            ),
            (
                "assets/minecraft/textures/trims/color_palettes/quartz.png",
                dots(&[[200, 200, 200, 255], [240, 240, 240, 255]]),
            ),
        ]
        .into();
        let picture = |material: &str| {
            let path = format!("assets/minecraft/textures/trims/items/boots_trim_{material}.png");
            let bytes = read_with_trims(&mut |path| files.get(path).cloned(), &path)?;
            Some(decode_png(&bytes).unwrap().rgba)
        };
        let ruby = [[255, 0, 0, 255], [0; 4], [80, 0, 0, 255], [1, 2, 3, 255]];
        assert_eq!(picture("ruby"), Some(ruby.concat()));
        // An atlas file of a pack that does not list the game's own materials leaves them as they are.
        assert_eq!(picture("quartz").unwrap()[..4], [240, 240, 240, 255]);
        assert_eq!(picture("nothing"), None);
    }

    /// Comparing every texel of a pattern with a key palette of millions froze the game.
    #[test]
    fn only_the_start_of_a_huge_key_palette_counts() {
        let colour = |i: u32| [i as u8, (i >> 8) as u8, 7, 255];
        let key: Vec<[u8; 4]> = (0..2048).map(colour).collect();
        let red = vec![[255, 0, 0, 255]; 2048];
        let mut read = |path: &str| {
            if path.ends_with("trim_palette.png") {
                Some(dots(&key))
            } else {
                path.ends_with("huge.png").then(|| dots(&red))
            }
        };
        let mut pattern = Image {
            width: 2,
            height: 1,
            rgba: [colour(3), colour(2047)].concat(),
        };
        paint_trim(&mut pattern, &mut read, "items", "huge").unwrap();
        assert_eq!(pattern.rgba, [[255, 0, 0, 255], colour(2047)].concat());
    }

    #[test]
    fn only_a_definition_that_asks_for_the_dye_has_a_dyed_case() {
        let asking = |property: &str, component: &str| {
            let definition = serde_json::json!({"model": {
                "type": "minecraft:condition",
                "property": property,
                "component": component,
                "on_true": "dyed",
                "on_false": "plain"
            }});
            dyed_case(&definition).is_some()
        };
        assert!(asking("minecraft:has_component", "minecraft:dyed_color"));
        assert!(!asking("minecraft:has_component", "minecraft:trim"));
        assert!(!asking("minecraft:broken", "minecraft:dyed_color"));
    }

    #[test]
    fn a_definition_picks_its_model_by_the_trim() {
        let definition = serde_json::json!({"model": {
            "type": "minecraft:select",
            "property": "minecraft:trim_material",
            "cases": [{"when": "minecraft:quartz", "model": "a"}, {"when": ["gems:ruby"], "model": "b"}],
            "fallback": "c"
        }});
        let model = |material| Some(trimmed_case(&definition, material)?["model"].clone());
        assert_eq!(model("minecraft:quartz").unwrap(), "a");
        assert_eq!(model("gems:ruby").unwrap(), "b");
        assert_eq!(model("minecraft:resin"), None);
    }
}
