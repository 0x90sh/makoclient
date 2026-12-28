//! Lists the textures of the game's item, block and shield atlases from the player's own jar and packs, so
//! that [`GlintSprites`] can tell where the real client's glint lies on each item.

use mako_assets::VersionJar;
use mako_render::v774::GlintSprites;
use mako_render::v774::glint_sprites::{BLOCK_BORDER, ITEM_BORDER};
use serde_json::Value;

/// A PNG's signature, the head of its first chunk and the two sides.
const PNG_HEAD: usize = 24;

pub fn load(jar: &mut VersionJar) -> GlintSprites {
    let mut sprites = GlintSprites::default();
    // The shields' border is fitted to the glint on a shield's icon (oracle run 52348848430).
    for (atlas, border) in [
        ("items", ITEM_BORDER),
        ("blocks", BLOCK_BORDER),
        ("shield_patterns", ITEM_BORDER),
    ] {
        sprites.pack(textures(jar, atlas), border);
    }
    sprites
}

/// The name (`minecraft:item/apple`) and size of every texture in an atlas, as its
/// `atlases/<atlas>.json` lists them.
fn textures(jar: &mut VersionJar, atlas: &str) -> Vec<(String, [u32; 2])> {
    let layers = jar
        .read_layers(&format!("assets/minecraft/atlases/{atlas}.json"))
        .unwrap_or_default();
    let mut found = std::collections::BTreeMap::new();
    for layer in layers {
        let Ok(json) = serde_json::from_slice::<Value>(&layer) else {
            continue;
        };
        for source in json["sources"].as_array().into_iter().flatten() {
            add_source(jar, source, &mut found);
        }
    }
    found.into_iter().collect()
}

fn add_source(
    jar: &mut VersionJar,
    source: &Value,
    found: &mut std::collections::BTreeMap<String, [u32; 2]>,
) {
    let text = |key: &str| source[key].as_str();
    match text("type").map(|kind| kind.strip_prefix("minecraft:").unwrap_or(kind)) {
        Some("directory") => {
            let (Some(folder), Some(prefix)) = (text("source"), text("prefix")) else {
                return;
            };
            let inside = format!("/textures/{folder}/");
            for path in jar.names_with("assets/", ".png") {
                let Some((namespace, name)) = path["assets/".len()..].split_once(&inside) else {
                    continue;
                };
                if namespace.contains('/') {
                    continue;
                }
                if let Some(size) = size_of(jar, &path) {
                    let name = name.trim_end_matches(".png");
                    found.insert(format!("{namespace}:{prefix}{name}"), size);
                }
            }
        }
        Some("single") => {
            let Some(resource) = text("resource") else {
                return;
            };
            if let Some(size) = size_of(jar, &texture_path(resource)) {
                let name = with_namespace(text("sprite").unwrap_or(resource));
                found.insert(name, size);
            }
        }
        Some("paletted_permutations") => {
            for texture in source["textures"].as_array().into_iter().flatten() {
                let Some(texture) = texture.as_str() else {
                    continue;
                };
                let Some(size) = size_of(jar, &texture_path(texture)) else {
                    continue;
                };
                for suffix in source["permutations"].as_object().into_iter().flatten() {
                    found.insert(format!("{}_{}", with_namespace(texture), suffix.0), size);
                }
            }
        }
        _ => {}
    }
}

fn with_namespace(id: &str) -> String {
    if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    }
}

fn texture_path(id: &str) -> String {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("assets/{namespace}/textures/{path}.png")
}

/// The size of a texture, or of one frame of an animated one.
fn size_of(jar: &mut VersionJar, path: &str) -> Option<[u32; 2]> {
    let [width, height] = png_size(&jar.read(path).ok()?)?;
    let meta: Value = jar
        .read(&format!("{path}.mcmeta"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let Some(animation) = meta.get("animation") else {
        return Some([width, height]);
    };
    let side = |key: &str| {
        animation[key]
            .as_u64()
            .and_then(|side| u32::try_from(side).ok())
    };
    Some(match (side("width"), side("height")) {
        (None, None) => [width.min(height); 2],
        (w, h) => [w.unwrap_or(width), h.unwrap_or(height)],
    })
}

fn png_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let head = bytes.get(..PNG_HEAD)?;
    let side = |at: usize| Some(u32::from_be_bytes(head[at..at + 4].try_into().ok()?));
    (head.starts_with(b"\x89PNG") && &head[12..16] == b"IHDR")
        .then(|| Some([side(16)?, side(20)?]))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_tells_its_size_in_its_head() {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend([0, 0, 0, 16, 0, 0, 1, 0]);
        assert_eq!(png_size(&bytes), Some([16, 256]));
        assert_eq!(png_size(&bytes[..20]), None);
        bytes[0] = 0;
        assert_eq!(png_size(&bytes), None);
    }
}
