//! The fonts a text names with its `font` style: ranks, menus and pictures of server packs.

use std::collections::HashMap;
use std::sync::Arc;

use super::{Entry, FilterOptions, FontFiles, MAX_FONT_BYTES, McFont, Provider, ReadFn, flatten};

const DEFAULT: &str = "minecraft:default";
/// The most fonts that are read.
const MAX_FONTS: usize = 4096;

/// The fonts of the game and its resource packs besides `minecraft:default`.
#[derive(Debug, Default)]
pub struct NamedFonts {
    numbers: HashMap<String, usize>,
    fonts: Vec<Arc<McFont>>,
}

fn entries_of(id: &str, read: &mut ReadFn<'_>) -> Vec<Entry> {
    let mut entries = Vec::new();
    flatten(id, read, FilterOptions::default(), 0, &mut entries);
    entries
}

impl NamedFonts {
    /// Loads `minecraft:default` and the fonts `ids`. They share the files they are made of.
    pub fn load(ids: &[String], read: &mut ReadFn<'_>) -> (Option<Arc<McFont>>, Self) {
        let mut files = FontFiles::new(MAX_FONT_BYTES);
        let default = McFont::from_files(&entries_of(DEFAULT, read), read, &mut files);
        let default = default.map(Arc::new);
        let mut fonts = Self::default();
        for id in ids.iter().filter(|id| *id != DEFAULT).take(MAX_FONTS) {
            let entries = entries_of(id, read);
            let mut font = McFont::from_files(&entries, read, &mut files).unwrap_or_default();
            let unread = |entry: &Entry| matches!(entry.provider, Provider::Unsupported(_));
            if entries.iter().any(unread) {
                font.rest.clone_from(&default);
            }
            fonts.fonts.push(Arc::new(font));
            fonts.numbers.insert(id.clone(), fonts.fonts.len());
        }
        (default, fonts)
    }

    /// The font that `assets/<namespace>/font/<path>.json` is.
    pub fn id_of(path: &str) -> Option<String> {
        let (namespace, file) = path.strip_prefix("assets/")?.split_once('/')?;
        let name = file.strip_prefix("font/")?.strip_suffix(".json")?;
        Some(format!("{namespace}:{name}"))
    }

    pub fn len(&self) -> usize {
        self.fonts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    /// The number of a font, 0 for one that does not exist.
    pub fn number(&self, id: &str) -> usize {
        self.numbers.get(id).copied().unwrap_or(0)
    }

    /// `None` for number 0: every letter of a font that does not exist is the box of a missing one
    /// (`1.21.11-shots-fonts`, frame `chat_styles`).
    pub fn get(&self, number: usize) -> Option<&Arc<McFont>> {
        self.fonts.get(number.checked_sub(1)?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use mako_assets::{Image, encode_png};

    fn load(files: &[(&str, &str)]) -> (Option<Arc<McFont>>, NamedFonts, usize) {
        let picture = encode_png(&Image {
            width: 8,
            height: 8,
            rgba: vec![255; 256],
        })
        .unwrap();
        let ids: Vec<String> = files
            .iter()
            .filter_map(|(path, _)| NamedFonts::id_of(path))
            .collect();
        let mut pictures = 0;
        let mut read = |path: &str| {
            if path.ends_with(".png") {
                pictures += 1;
                return Some(picture.clone());
            }
            let (_, json) = files.iter().find(|(name, _)| *name == path)?;
            Some(format!(r#"{{"providers":[{json}]}}"#).into_bytes())
        };
        let (default, fonts) = NamedFonts::load(&ids, &mut read);
        (default, fonts, pictures)
    }

    const LETTERS: &str = r#"{"type":"bitmap","file":"p.png","ascent":7,"chars":["ab"]}"#;

    #[test]
    fn fonts_are_found_by_name_and_share_their_pictures() {
        let (default, fonts, pictures) = load(&[
            ("assets/minecraft/font/default.json", LETTERS),
            ("assets/hud/font/menu/icons.json", LETTERS),
            (
                "assets/minecraft/font/uniform.json",
                r#"{"type":"space","advances":{"a":2}}"#,
            ),
        ]);
        assert_eq!(default.unwrap().glyph('a').unwrap().advance, 5.0);
        let advance = |id: &str, c: char| {
            let font = fonts.get(fonts.number(id))?;
            font.glyph(c).map(|glyph| glyph.advance)
        };
        assert_eq!(advance("hud:menu/icons", 'a'), Some(5.0));
        assert_eq!(advance("minecraft:uniform", 'a'), Some(2.0));
        assert_eq!(advance("minecraft:uniform", 'b'), None);
        assert_eq!(fonts.number("minecraft:default"), 0, "it has no number");
        assert_eq!(fonts.number("hud:none"), 0);
        assert!(fonts.get(0).is_none());
        assert_eq!(pictures, 1);
    }

    #[test]
    fn letters_of_a_vector_font_come_from_the_games_own() {
        let vector = r#"{"type":"ttf","file":"p:x.ttf"},{"type":"space","advances":{"a":9}}"#;
        let (_, fonts, _) = load(&[
            ("assets/minecraft/font/default.json", LETTERS),
            ("assets/p/font/pretty.json", vector),
        ]);
        let pretty = fonts.get(fonts.number("p:pretty")).unwrap();
        assert_eq!(pretty.glyph('a').unwrap().advance, 9.0);
        assert_eq!(pretty.glyph('b').unwrap().advance, 5.0);
        assert_eq!(pretty.measure('b'), Some((5.0, 1.0)));
        assert!(pretty.glyph('c').is_none());
    }

    #[test]
    fn only_font_files_name_a_font() {
        let id = |path| NamedFonts::id_of(path);
        assert_eq!(id("assets/a/font/b/c.json").as_deref(), Some("a:b/c"));
        assert_eq!(id("assets/a/models/font/b.json"), None);
        assert_eq!(id("assets/a/font/b.ttf"), None);
        assert_eq!(id("font/b.json"), None);
    }
}
