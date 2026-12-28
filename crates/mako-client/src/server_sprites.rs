use mako_assets::{Image, MinecraftDir};
use serde_json::{Map, Value};

use crate::favicon;
use crate::font::{SPRITE_FIRST, sprite_index};

const VERSION: &str = "1.21.11";
const MAX_SPRITES: usize = 32;
const MAX_DEPTH: usize = 32;
const MAX_NAME: usize = 128;
const MAX_WIDTH: u32 = 512;
const MAX_HEIGHT: u32 = 8192;

/// One atlas picture a server draws in its description: the texture path and, if the game files have it, the picture.
#[derive(Debug, Clone)]
pub struct Sprite {
    pub path: String,
    pub image: Option<Image>,
}

/// Puts one placeholder character where the description draws a sprite and returns the texture paths, so that
/// `sprite_index` of a placeholder is its place in the list.
pub fn take(description: &mut Value) -> Vec<String> {
    let mut paths = Vec::new();
    replace(description, &mut paths, 0);
    paths
}

pub fn load(paths: Vec<String>) -> Vec<Sprite> {
    if paths.is_empty() {
        return Vec::new();
    }
    let mut jar = MinecraftDir::locate()
        .and_then(|dir| dir.version(VERSION))
        .ok();
    paths
        .into_iter()
        .map(|path| {
            let image = jar
                .as_mut()
                .and_then(|jar| jar.read(&path).ok())
                .and_then(|bytes| picture(&bytes));
            Sprite { path, image }
        })
        .collect()
}

fn replace(value: &mut Value, paths: &mut Vec<String>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match value {
        Value::Array(items) => {
            for item in items {
                replace(item, paths, depth + 1);
            }
        }
        Value::Object(map) => {
            if !map.contains_key("text")
                && !map.contains_key("translate")
                && let Some(path) = texture_path(map)
                && let Some(placeholder) = placeholder(paths, path)
            {
                map.insert("text".into(), Value::String(placeholder.into()));
            }
            if let Some(extra) = map.get_mut("extra") {
                replace(extra, paths, depth + 1);
            }
        }
        _ => {}
    }
}

fn placeholder(paths: &mut Vec<String>, path: String) -> Option<char> {
    let index = match paths.iter().position(|known| *known == path) {
        Some(index) => index,
        None if paths.len() < MAX_SPRITES => {
            paths.push(path);
            paths.len() - 1
        }
        None => return None,
    };
    char::from_u32(SPRITE_FIRST + index as u32).filter(|c| sprite_index(*c).is_some())
}

fn texture_path(component: &Map<String, Value>) -> Option<String> {
    let short = |name: &'_ str| name.strip_prefix("minecraft:").unwrap_or(name).to_owned();
    let sprite = short(component.get("sprite")?.as_str()?);
    let atlas = component.get("atlas").and_then(Value::as_str);
    let folder = match short(atlas.unwrap_or("blocks")).as_str() {
        "blocks" | "items" => "textures",
        "gui" => "textures/gui/sprites",
        _ => return None,
    };
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .chars()
                .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.'))
    };
    (sprite.len() <= MAX_NAME && sprite.split('/').all(plain))
        .then(|| format!("assets/minecraft/{folder}/{sprite}.png"))
}

/// The first frame of the texture at the size of a server icon.
fn picture(bytes: &[u8]) -> Option<Image> {
    let (width, height) = mako_assets::png_size(bytes)?;
    if width == 0 || width > MAX_WIDTH || height == 0 || height > MAX_HEIGHT {
        return None;
    }
    let mut image = mako_assets::decode_png(bytes).ok()?;
    if image.height > image.width {
        image.height = image.width;
        image
            .rgba
            .truncate((image.width * image.width * 4) as usize);
    }
    Some(favicon::resize(&image))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use mako_assets::encode_png;

    #[test]
    fn a_sprite_component_becomes_one_character() {
        let mut description = serde_json::json!({"text": "", "extra": [
            {"color": "white", "atlas": "minecraft:items", "sprite": "minecraft:item/fishing_rod"},
            " M ",
            {"color": "white", "extra": [{"sprite": "minecraft:block/soul_campfire_fire"}], "text": ""},
            {"sprite": "minecraft:block/soul_campfire_fire"},
            {"atlas": "minecraft:items", "sprite": "../secret"},
        ]});
        let paths = take(&mut description);
        assert_eq!(
            paths,
            [
                "assets/minecraft/textures/item/fishing_rod.png",
                "assets/minecraft/textures/block/soul_campfire_fire.png",
            ]
        );
        let spans = crate::chat::parse_with_base(
            &description.to_string(),
            &crate::chat::Translations::default(),
            mako_render::rgb(0x808080),
        );
        let found: Vec<Option<usize>> = spans
            .iter()
            .flat_map(|span| span.text.chars())
            .map(sprite_index)
            .filter(Option::is_some)
            .collect();
        assert_eq!(found, [Some(0), Some(1), Some(1)]);
    }

    #[test]
    fn an_animated_sprite_shows_its_first_frame() {
        let mut rgba = vec![255; 2 * 4 * 4];
        rgba[2 * 2 * 4..].fill(0);
        let png = encode_png(&Image {
            width: 2,
            height: 4,
            rgba,
        })
        .unwrap();
        let image = picture(&png).unwrap();
        assert_eq!((image.width, image.height), (favicon::SIZE, favicon::SIZE));
        assert!(image.rgba.iter().all(|&byte| byte == 255));
    }
}
