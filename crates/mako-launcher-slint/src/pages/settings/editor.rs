//! Settings -> Appearance -> Make a theme: the draft the player edits. It becomes a normal `.makotheme` file
//! (`mako_mods::Theme` with a launcher section and its background picture), the same format the launcher
//! imports and the game lists in its themes folder.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mako_mods::{
    AssetKind, BackgroundFit, BackgroundKind, LauncherBackground, LauncherPalette, LauncherTheme,
    Theme as ModTheme, ThemeBundle,
};

use crate::appearance::expand_path;

/// The accent colours offered as swatches. The first is the default look's accent.
pub const SWATCHES: [u32; 8] = [
    0x0772fe, 0x7c4dff, 0xe0508a, 0xe5484d, 0xf27b1f, 0xe8b100, 0x2fbf71, 0x14a7b8,
];
/// Button styles: their label and the theme's corner radius (buttons are drawn at 0.8 of it).
pub const STYLES: [(&str, f32); 3] = [("Square", 2.0), ("Rounded", 10.0), ("Round", 22.0)];
const DEFAULT_STYLE: usize = 1;
const MAX_NAME_CHARS: usize = 32;

/// The folder the game lists themes from (`mods/themes` in its config folder, see `mod_menu/theme_share.rs`).
pub fn game_themes_dir(game_config: &Path) -> PathBuf {
    game_config.join("mods").join("themes")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// The file name inside the theme (`background.png`).
    pub asset: String,
    /// The name of the file the player picked, shown next to the field.
    pub source: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub name: String,
    pub accent: u32,
    pub style: usize,
    pub picture: Option<Picture>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            accent: SWATCHES[0],
            style: DEFAULT_STYLE,
            picture: None,
        }
    }
}

/// `#rrggbb` or `rrggbb`.
pub fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

pub fn hex(rgb: u32) -> String {
    format!("#{rgb:06x}")
}

/// Reads a picture for the background from a typed path. Reads the file: call off the main thread.
pub fn load_picture(input: &str, home: Option<&Path>) -> Result<Picture, String> {
    if input.trim().is_empty() {
        return Err("Type the path of a PNG, JPEG or WebP picture.".into());
    }
    let path = expand_path(input, home);
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|extension| AssetKind::Image.extensions().contains(&extension.as_str()))
        .ok_or("Pick a PNG, JPEG or WebP picture.")?;
    let meta = fs::metadata(&path)
        .ok()
        .filter(fs::Metadata::is_file)
        .ok_or("There is no file at that path.")?;
    if meta.len() > AssetKind::Image.max_bytes() {
        return Err("That picture is larger than 8 MB.".into());
    }
    let bytes = fs::read(&path).map_err(|_| "That file could not be read.".to_string())?;
    image::guess_format(&bytes).map_err(|_| "That file is not a picture.".to_string())?;
    let source = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("picture")
        .to_owned();
    Ok(Picture {
        asset: format!("background.{extension}"),
        source,
        bytes,
    })
}

impl Draft {
    /// The name the theme is saved under: the typed one, or "My theme".
    pub fn title(&self) -> String {
        let name: String = self.name.trim().chars().take(MAX_NAME_CHARS).collect();
        if name.is_empty() || name.chars().any(char::is_control) {
            ModTheme::DEFAULT_NAME.to_owned()
        } else {
            name
        }
    }

    pub fn theme(&self) -> ModTheme {
        let radius = STYLES
            .get(self.style)
            .map_or(STYLES[DEFAULT_STYLE].1, |(_, radius)| *radius);
        ModTheme {
            name: self.title(),
            author: None,
            description: None,
            tags: Vec::new(),
            launcher: Some(LauncherTheme {
                palette: LauncherPalette {
                    accent: Some(self.accent),
                    ..LauncherPalette::default()
                },
                corner_radius: Some(radius),
                background: self.picture.as_ref().map(|picture| LauncherBackground {
                    kind: BackgroundKind::Image,
                    file: Some(picture.asset.clone()),
                }),
                fit: self.picture.as_ref().map(|_| BackgroundFit::Cover),
                ..LauncherTheme::default()
            }),
            menu_theme: None,
            wallpaper: None,
            // The game uses the same accent for its menus.
            accent: Some(self.accent),
            panel_opacity: None,
            crosshair: None,
            hud: None,
        }
    }

    /// The `.makotheme` file, checked by reading it back the way the launcher and the game do.
    pub fn file(&self) -> Result<(Vec<u8>, ThemeBundle), String> {
        let assets: BTreeMap<String, Vec<u8>> = self
            .picture
            .iter()
            .map(|picture| (picture.asset.clone(), picture.bytes.clone()))
            .collect();
        let bytes = self
            .theme()
            .to_file_bytes_with_assets(&assets)
            .map_err(|error| format!("Could not make the theme: {error}."))?;
        let bundle = ThemeBundle::from_bytes(bytes.clone())
            .map_err(|error| format!("Could not make the theme: {error}."))?;
        Ok((bytes, bundle))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn png() -> Vec<u8> {
        let mut out = Vec::new();
        image::DynamicImage::new_rgba8(4, 2)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn hex_colours_with_and_without_hash() {
        assert_eq!(parse_hex("#E0508a"), Some(0xe0508a));
        assert_eq!(parse_hex(" 0772fe "), Some(0x0772fe));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#zz0000"), None);
        assert_eq!(hex(0x0772fe), "#0772fe");
    }

    #[test]
    fn the_file_reads_back_with_the_choices() {
        let draft = Draft {
            name: "  Sunset  ".into(),
            accent: 0xe0508a,
            style: 2,
            picture: Some(Picture {
                asset: "background.png".into(),
                source: "sunset.png".into(),
                bytes: png(),
            }),
        };
        let (bytes, bundle) = draft.file().unwrap();
        let theme = ModTheme::from_file_bytes(&bytes).unwrap();
        assert_eq!(theme.name, "Sunset");
        assert_eq!(theme.accent, Some(0xe0508a));
        let launcher = theme.launcher().unwrap();
        assert_eq!(launcher.palette.accent, Some(0xe0508a));
        assert_eq!(launcher.corner_radius, Some(22.0));
        assert_eq!(
            launcher.background,
            Some(LauncherBackground {
                kind: BackgroundKind::Image,
                file: Some("background.png".into()),
            })
        );
        assert_eq!(bundle.asset("background.png").unwrap(), png());
    }

    #[test]
    fn an_empty_draft_is_a_valid_theme_named_my_theme() {
        let (bytes, _) = Draft::default().file().unwrap();
        let theme = ModTheme::from_file_bytes(&bytes).unwrap();
        assert_eq!(theme.name, ModTheme::DEFAULT_NAME);
        assert_eq!(theme.launcher().unwrap().background, None);
        assert_eq!(theme.launcher().unwrap().corner_radius, Some(10.0));
    }

    #[test]
    fn pictures_are_checked_before_they_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("Sky Photo.PNG");
        fs::write(&good, png()).unwrap();
        let picture = load_picture(good.to_str().unwrap(), None).unwrap();
        assert_eq!(picture.asset, "background.png");
        assert_eq!(picture.source, "Sky Photo.PNG");

        let fake = dir.path().join("fake.jpg");
        fs::write(&fake, b"not a picture").unwrap();
        assert!(load_picture(fake.to_str().unwrap(), None).is_err());
        let text = dir.path().join("notes.txt");
        fs::write(&text, b"hi").unwrap();
        assert!(load_picture(text.to_str().unwrap(), None).is_err());
        assert!(load_picture("", None).is_err());
        assert!(load_picture(dir.path().join("missing.png").to_str().unwrap(), None).is_err());
    }
}
