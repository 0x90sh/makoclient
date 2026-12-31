//! The fonts a text names with its `font` style: ranks, menus and pictures of server packs.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mako_assets::Image;

use super::{Entry, FilterOptions, FontFiles, MAX_FONT_BYTES, McFont, Provider, ReadFn, flatten};

const DEFAULT: &str = "minecraft:default";
/// The most fonts that are read.
const MAX_FONTS: usize = 4096;

/// What the names of objects begin with. No font has such a name.
pub const OBJECT: char = '\0';
/// The most objects at a time. When there are more, all are asked for again.
const MAX_OBJECTS: usize = 1024;

/// The sprites and heads in texts. A text names one like a font, whose only letter it is.
#[derive(Debug, Default)]
struct Objects {
    places: HashMap<String, usize>,
    fonts: Vec<Arc<McFont>>,
    wanted: Vec<String>,
    changes: u64,
}

impl Objects {
    fn place(&mut self, id: &str) -> usize {
        if let Some(&place) = self.places.get(id) {
            return place;
        }
        if self.fonts.len() == MAX_OBJECTS {
            *self = Self {
                changes: self.changes + 1,
                ..Self::default()
            };
        }
        self.places.insert(id.to_owned(), self.fonts.len());
        self.fonts.push(Arc::new(McFont::object(None)));
        self.wanted.push(id.to_owned());
        self.fonts.len() - 1
    }
}

/// The fonts of the game and its resource packs besides `minecraft:default`, and the objects in texts.
#[derive(Debug, Default)]
pub struct NamedFonts {
    numbers: HashMap<String, usize>,
    fonts: Vec<Arc<McFont>>,
    objects: Mutex<Objects>,
}

fn entries_of(id: &str, options: FilterOptions, read: &mut ReadFn<'_>) -> Vec<Entry> {
    let mut entries = Vec::new();
    flatten(id, read, options, 0, &mut entries);
    entries
}

impl NamedFonts {
    /// Loads `minecraft:default` and the fonts `ids`. They share the files they are made of.
    pub fn load(
        ids: &[String],
        options: FilterOptions,
        read: &mut ReadFn<'_>,
    ) -> (Option<Arc<McFont>>, Self) {
        let mut files = FontFiles::new(MAX_FONT_BYTES);
        let default = McFont::from_files(&entries_of(DEFAULT, options, read), read, &mut files);
        let default = default.map(Arc::new);
        let mut fonts = Self::default();
        for id in ids.iter().filter(|id| *id != DEFAULT).take(MAX_FONTS) {
            let entries = entries_of(id, options, read);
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

    /// The number of a font, 0 for one that does not exist. An object always has one.
    pub fn number(&self, id: &str) -> usize {
        if id.starts_with(OBJECT) {
            return self.fonts.len() + 1 + self.objects().place(id);
        }
        self.numbers.get(id).copied().unwrap_or(0)
    }

    /// `None` for number 0: every letter of a font that does not exist is the box of a missing one
    /// (`1.21.11-shots-fonts`, frame `chat_styles`).
    pub fn get(&self, number: usize) -> Option<Arc<McFont>> {
        let index = number.checked_sub(1)?;
        match index.checked_sub(self.fonts.len()) {
            Some(place) => self.objects().fonts.get(place).cloned(),
            None => self.fonts.get(index).cloned(),
        }
    }

    fn objects(&self) -> MutexGuard<'_, Objects> {
        self.objects.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The names of up to `most` objects that texts have shown for the first time. The rest waits here,
    /// where it is forgotten together with the objects.
    pub fn take_wanted(&self, most: usize) -> Vec<String> {
        let wanted = &mut self.objects().wanted;
        let count = most.min(wanted.len());
        wanted.drain(..count).collect()
    }

    /// Gives an object its picture, or another one.
    pub fn set_object(&self, id: &str, image: &Image) {
        let mut objects = self.objects();
        if let Some(&place) = objects.places.get(id) {
            objects.fonts[place] = Arc::new(McFont::object(Some(image)));
            objects.changes += 1;
        }
    }

    /// Another number whenever `get` gives something else for an object than before.
    pub fn changes(&self) -> u64 {
        self.objects().changes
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
        let (default, fonts) = NamedFonts::load(&ids, FilterOptions::default(), &mut read);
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
    fn an_object_is_asked_for_once_and_shown_when_it_has_a_picture() {
        let (_, fonts, _) = load(&[
            ("assets/minecraft/font/default.json", LETTERS),
            ("assets/hud/font/icons.json", LETTERS),
        ]);
        let number = fonts.number("\0stone");
        assert_eq!((fonts.number("\0stone"), number), (number, 2));
        assert_eq!(fonts.take_wanted(9), ["\0stone"]);
        assert!(fonts.take_wanted(9).is_empty());
        let glyph = || fonts.get(number).unwrap().glyph('\u{fffc}').unwrap();
        assert_eq!((glyph().advance, glyph().ink), (8.0, None));
        let picture = Image {
            width: 16,
            height: 32,
            rgba: vec![9; 16 * 32 * 4],
        };
        let before = fonts.changes();
        fonts.set_object("\0stone", &picture);
        assert_ne!(fonts.changes(), before);
        let ink = glyph().ink.unwrap();
        assert_eq!((ink.width, ink.height, ink.top), (8.0, 8.0, -1.0));
        assert_eq!((ink.bitmap.w, ink.bitmap.h), (16, 32));
        fonts.set_object("\0never shown", &picture);
        assert_eq!(fonts.number("hud:icons"), 1);
    }

    #[test]
    fn too_many_objects_are_asked_for_again() {
        let (_, fonts, _) = load(&[]);
        for n in 0..MAX_OBJECTS {
            fonts.number(&format!("\0{n}"));
        }
        assert_eq!(fonts.take_wanted(2), [0, 1].map(|n| format!("\0{n}")));
        assert_eq!(fonts.objects().wanted.len(), MAX_OBJECTS - 2);
        let before = fonts.changes();
        assert_eq!(fonts.number("\0one more"), 1);
        assert_ne!(fonts.changes(), before);
        fonts.number("\0one more");
        assert_eq!(
            fonts.take_wanted(9),
            ["\0one more"],
            "the others are forgotten"
        );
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
