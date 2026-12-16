//! The Theme Studio (Settings -> Appearance -> Make a theme): the draft the player edits. It becomes a normal
//! `.makotheme` file (`mako_mods::Theme` with a launcher section and its pictures), the same format the launcher
//! imports and the game lists in its themes folder.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use mako_mods::{
    ArtSide, AssetKind, BackgroundFit, BackgroundKind, LauncherArt, LauncherBackground,
    LauncherPalette, LauncherTheme, Theme as ModTheme, ThemeBundle,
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

/// The pictures a theme can carry, one slot each in the studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The Play hero, and behind the other pages.
    Background,
    /// A figure standing at the bottom of the Play page (the theme's `art`).
    Figure,
    /// Drawn in place of the Mako mark in the top bar.
    Logo,
}

impl Slot {
    pub const ALL: [Self; 3] = [Self::Background, Self::Figure, Self::Logo];

    pub fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index)
            .ok()
            .and_then(|index| Self::ALL.get(index))
            .copied()
    }

    pub const fn kind(self) -> AssetKind {
        match self {
            Self::Background => AssetKind::Image,
            Self::Figure => AssetKind::Art,
            Self::Logo => AssetKind::Logo,
        }
    }

    /// The file name inside the theme, before the extension.
    const fn stem(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Figure => "figure",
            Self::Logo => "logo",
        }
    }

    /// What the slot takes, for its error message: "a PNG, JPEG or WebP picture".
    pub fn takes(self) -> &'static str {
        match self {
            Self::Background => "a PNG, JPEG or WebP picture",
            Self::Figure => "a PNG or WebP picture (with a see-through background)",
            Self::Logo => "a PNG picture",
        }
    }
}

/// Text over the picture: chosen by the launcher, or one of these.
pub const TEXT_LIGHT: u32 = 0xf5f8fc;
pub const TEXT_DARK: u32 = 0x0b0f14;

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
    /// The background picture.
    pub picture: Option<Picture>,
    pub figure: Option<Picture>,
    /// The figure stands on the left; otherwise on the right.
    pub figure_left: bool,
    pub logo: Option<Picture>,
    /// The colour of text over the picture; `None` lets the launcher pick light or dark.
    pub text: Option<u32>,
    /// The background shows whole (`fit: contain`) instead of filling the window.
    pub contain: bool,
    /// The background as it came in, before it was framed, so it can be framed again.
    pub background_source: Option<Picture>,
    /// The file name of the saved theme this draft was opened from. Saving replaces that file, even under a
    /// new name; `None` saves under a file named after the theme.
    pub file_id: Option<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            accent: SWATCHES[0],
            style: DEFAULT_STYLE,
            picture: None,
            figure: None,
            figure_left: false,
            logo: None,
            text: None,
            contain: false,
            background_source: None,
            file_id: None,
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

/// The largest picture file the Studio opens. It is shrunk to 2560x1440 and must then fit the theme's 8 MB.
const MAX_SOURCE_BYTES: u64 = 40 * 1024 * 1024;

/// Reads a picture for `slot` from a typed path. Reads and may re-encode the file: call off the main thread.
/// Metadata (EXIF with a GPS position, XMP, text) is removed, a turned photo is turned upright and a picture
/// larger than 2560x1440 is shrunk (`picture_clean`); the result must fit the format's 8 MB limit.
pub fn load_picture(input: &str, home: Option<&Path>, slot: Slot) -> Result<Picture, String> {
    let kind = slot.kind();
    if input.trim().is_empty() {
        return Err(format!("Type the path of {}.", slot.takes()));
    }
    let path = expand_path(input, home);
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|extension| kind.extensions().contains(&extension.as_str()))
        .ok_or_else(|| format!("Pick {}.", slot.takes()))?;
    let meta = fs::metadata(&path)
        .ok()
        .filter(fs::Metadata::is_file)
        .ok_or("There is no file at that path.")?;
    if meta.len() > MAX_SOURCE_BYTES {
        return Err("That picture is larger than 40 MB.".into());
    }
    let bytes = fs::read(&path).map_err(|_| "That file could not be read.".to_string())?;
    let format =
        image::guess_format(&bytes).map_err(|_| "That file is not a picture.".to_string())?;
    // The extension must match the content: a renamed JPEG is not a PNG logo.
    let matches = match extension.as_str() {
        "png" => format == image::ImageFormat::Png,
        "jpg" | "jpeg" => format == image::ImageFormat::Jpeg,
        "webp" => format == image::ImageFormat::WebP,
        _ => false,
    };
    if !matches {
        return Err(format!("That file is not {}.", slot.takes()));
    }
    let bytes = crate::picture_clean::clean(&bytes)?;
    if bytes.len() as u64 > kind.max_bytes() {
        return Err("That picture is larger than 8 MB, even shrunk to 2560x1440.".into());
    }
    let source = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("picture")
        .to_owned();
    Ok(Picture {
        asset: format!("{}.{extension}", slot.stem()),
        source,
        bytes,
    })
}

/// A picture pasted from the clipboard (RGBA rows) for `slot`: shrunk to fit, a JPEG background when it has no
/// see-through parts, otherwise a PNG. Call off the main thread.
pub fn pasted_picture(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    slot: Slot,
) -> Result<Picture, String> {
    let (bytes, extension) =
        crate::picture_clean::from_pixels(width, height, rgba, slot == Slot::Background)?;
    if bytes.len() as u64 > slot.kind().max_bytes() {
        return Err("That picture is larger than 8 MB, even shrunk to 2560x1440.".into());
    }
    Ok(Picture {
        asset: format!("{}.{extension}", slot.stem()),
        source: "Pasted picture".into(),
        bytes,
    })
}

/// The file a copied file stands for in clipboard text: a plain path, or the first `file://` line a file
/// manager puts there (with `%20` and the like decoded). `None` for other text.
pub fn copied_path(text: &str) -> Option<String> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let Some(uri) = line.strip_prefix("file://") else {
        let looks_like_path = line.starts_with('/')
            || line.starts_with('~')
            || line.get(1..3) == Some(":\\")
            || line.get(1..3) == Some(":/");
        return looks_like_path.then(|| line.to_owned());
    };
    // `file:///home/a.png` or `file://localhost/home/a.png`; on Windows `file:///C:/a.png`.
    let path = uri.strip_prefix("localhost").unwrap_or(uri);
    let path = if path.get(2..3) == Some(":") {
        &path[1..]
    } else {
        path
    };
    let mut bytes = Vec::with_capacity(path.len());
    let raw = path.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && let Some(byte) = raw
                .get(i + 1..i + 3)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            bytes.push(byte);
            i += 3;
        } else {
            bytes.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|path| path.starts_with('/') || path.get(1..2) == Some(":"))
}

/// The shape of the launcher window the background is framed for (its default size, as in the preview).
pub const FRAME_ASPECT: f32 = 1180.0 / 780.0;
/// The most a background can be zoomed in the framing step.
pub const MAX_ZOOM: f32 = 4.0;

/// Where the background is framed: the zoom (1 shows as much as fits the window's shape) and the centre, 0 to 1
/// across the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub zoom: f32,
    pub x: f32,
    pub y: f32,
}

/// The part of a `width`x`height` picture the frame shows: left, top, width and height in pixels, with the shape
/// `aspect` and always inside the picture.
pub fn crop_rect(width: u32, height: u32, aspect: f32, frame: Frame) -> (u32, u32, u32, u32) {
    let (w, h) = (f64::from(width), f64::from(height));
    let aspect = f64::from(aspect.max(0.01));
    let zoom = f64::from(frame.zoom.clamp(1.0, MAX_ZOOM));
    let view_width = (w.min(h * aspect) / zoom).max(1.0);
    let view_height = (view_width / aspect).clamp(1.0, h);
    let view_width = view_width.min(w);
    let left =
        (f64::from(frame.x.clamp(0.0, 1.0)) * w - view_width / 2.0).clamp(0.0, w - view_width);
    let top =
        (f64::from(frame.y.clamp(0.0, 1.0)) * h - view_height / 2.0).clamp(0.0, h - view_height);
    // In range: every value lies within the picture's size.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let px = |value: f64| value.round() as u32;
    let (left, top) = (px(left), px(top));
    (
        left,
        top,
        px(view_width).clamp(1, width - left),
        px(view_height).clamp(1, height - top),
    )
}

/// The background cropped to `frame`, in its own format. Reads and re-encodes: call off the main thread.
pub fn frame_picture(source: &Picture, frame: Frame) -> Result<Picture, String> {
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(&source.bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .ok_or("That picture could not be read.")?;
    let rect = crop_rect(width, height, FRAME_ASPECT, frame);
    let bytes = crate::picture_clean::crop(&source.bytes, rect)?;
    Ok(Picture {
        asset: source.asset.clone(),
        source: source.source.clone(),
        bytes,
    })
}

impl Draft {
    pub fn slot(&self, slot: Slot) -> Option<&Picture> {
        match slot {
            Slot::Background => self.picture.as_ref(),
            Slot::Figure => self.figure.as_ref(),
            Slot::Logo => self.logo.as_ref(),
        }
    }

    pub fn set_slot(&mut self, slot: Slot, picture: Option<Picture>) {
        match slot {
            Slot::Background => {
                self.background_source.clone_from(&picture);
                self.picture = picture;
            }
            Slot::Figure => self.figure = picture,
            Slot::Logo => self.logo = picture,
        }
    }

    /// Crops the background to `frame`, from the picture as it came in; `None` puts the whole picture back.
    pub fn frame_background(&mut self, frame: Option<Frame>) -> Result<(), String> {
        let source = self
            .background_source
            .as_ref()
            .ok_or("Pick a background picture first.")?;
        self.picture = Some(match frame {
            Some(frame) => frame_picture(source, frame)?,
            None => source.clone(),
        });
        Ok(())
    }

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
                    picture_text: self.text,
                    ..LauncherPalette::default()
                },
                corner_radius: Some(radius),
                background: self.picture.as_ref().map(|picture| LauncherBackground {
                    kind: BackgroundKind::Image,
                    file: Some(picture.asset.clone()),
                }),
                fit: self.picture.as_ref().map(|_| {
                    if self.contain {
                        BackgroundFit::Contain
                    } else {
                        BackgroundFit::Cover
                    }
                }),
                art: self.figure.as_ref().map(|figure| LauncherArt {
                    file: figure.asset.clone(),
                    side: if self.figure_left {
                        ArtSide::Left
                    } else {
                        ArtSide::Right
                    },
                    scale: 1.0,
                    opacity: 1.0,
                }),
                logo: self.logo.as_ref().map(|logo| logo.asset.clone()),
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

    /// A saved `.makotheme` as a draft, to edit it again: its name, accent, button style (the nearest of
    /// `STYLES`), text colour and pictures. Each picture goes through `picture_clean` again, as on import, so a
    /// file from elsewhere keeps no metadata. Reads the file: call off the main thread.
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let bundle = ThemeBundle::load_file(path)
            .map_err(|error| format!("That theme could not be opened: {error}."))?;
        let theme = bundle.theme();
        let launcher = theme
            .launcher()
            .ok_or("That theme has nothing for the launcher.")?;
        let picture = |slot: Slot, name: Option<&str>| -> Result<Option<Picture>, String> {
            let Some(name) = name else {
                return Ok(None);
            };
            let bytes = bundle
                .asset(name)
                .map_err(|error| format!("That theme could not be opened: {error}."))?;
            let bytes = crate::picture_clean::clean(&bytes)?;
            if bytes.len() as u64 > slot.kind().max_bytes() {
                return Err("A picture in that theme is larger than 8 MB.".into());
            }
            let extension = name
                .rsplit_once('.')
                .map_or("png", |(_, extension)| extension);
            Ok(Some(Picture {
                asset: format!("{}.{}", slot.stem(), extension.to_ascii_lowercase()),
                source: name.to_owned(),
                bytes,
            }))
        };
        let background = launcher
            .background
            .as_ref()
            .filter(|background| background.kind == BackgroundKind::Image)
            .and_then(|background| background.file.as_deref());
        let radius = launcher.corner_radius.unwrap_or(STYLES[DEFAULT_STYLE].1);
        let style = STYLES
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (a.1 - radius).abs().total_cmp(&(b.1 - radius).abs()))
            .map_or(DEFAULT_STYLE, |(index, _)| index);
        let background_picture = picture(Slot::Background, background)?;
        Ok(Self {
            name: theme.name.clone(),
            accent: launcher
                .palette
                .accent
                .or(theme.accent)
                .unwrap_or(SWATCHES[0]),
            style,
            background_source: background_picture.clone(),
            picture: background_picture,
            contain: launcher.fit == Some(BackgroundFit::Contain),
            file_id: path
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| mako_mods::active_theme::theme_id_valid(name))
                .map(str::to_owned),
            figure: picture(
                Slot::Figure,
                launcher.art.as_ref().map(|art| art.file.as_str()),
            )?,
            figure_left: launcher
                .art
                .as_ref()
                .is_some_and(|art| art.side == ArtSide::Left),
            logo: picture(Slot::Logo, launcher.logo.as_deref())?,
            text: launcher.palette.picture_text,
        })
    }

    /// The `.makotheme` file, checked by reading it back the way the launcher and the game do.
    pub fn file(&self) -> Result<(Vec<u8>, ThemeBundle), String> {
        let assets: BTreeMap<String, Vec<u8>> = Slot::ALL
            .into_iter()
            .filter_map(|slot| self.slot(slot))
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

    #[test]
    fn the_frame_stays_inside_the_picture_and_keeps_the_window_shape() {
        let centre = Frame {
            zoom: 1.0,
            x: 0.5,
            y: 0.5,
        };
        // A wide picture: full height, the window's shape, in the middle.
        let (left, top, width, height) = crop_rect(3000, 1000, 1.5, centre);
        assert_eq!((top, height), (0, 1000));
        assert_eq!(width, 1500);
        assert_eq!(left, 750);
        // Zoomed twice at the far right corner: half the size, against the edges.
        let corner = Frame {
            zoom: 2.0,
            x: 1.0,
            y: 1.0,
        };
        assert_eq!(crop_rect(3000, 1000, 1.5, corner), (2250, 500, 750, 500));
        // A tall picture at zoom 1: full width.
        let (left, _, width, height) = crop_rect(1000, 3000, 1.5, centre);
        assert_eq!((left, width, height), (0, 1000, 667));
        // Out-of-range input is clamped, never outside the picture.
        let wild = Frame {
            zoom: 99.0,
            x: -5.0,
            y: 7.0,
        };
        let (left, top, width, height) = crop_rect(10, 10, 1.5, wild);
        assert!(left + width <= 10 && top + height <= 10 && width >= 1 && height >= 1);
    }

    #[test]
    fn framing_crops_from_the_picture_as_it_came_in() {
        let mut draft = Draft::default();
        assert!(draft.frame_background(None).is_err());
        let bytes = {
            let mut out = Vec::new();
            image::RgbImage::new(300, 100)
                .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
                .unwrap();
            out
        };
        draft.set_slot(
            Slot::Background,
            Some(Picture {
                asset: "background.png".into(),
                source: "wide.png".into(),
                bytes,
            }),
        );
        let frame = Frame {
            zoom: 2.0,
            x: 0.5,
            y: 0.5,
        };
        draft.frame_background(Some(frame)).unwrap();
        let framed = image::load_from_memory(&draft.picture.as_ref().unwrap().bytes).unwrap();
        assert_eq!((framed.width(), framed.height()), (76, 50));
        // Framing again starts from the whole picture, not the cropped one.
        draft.frame_background(None).unwrap();
        let whole = image::load_from_memory(&draft.picture.as_ref().unwrap().bytes).unwrap();
        assert_eq!(whole.width(), 300);
        draft.contain = true;
        assert_eq!(
            draft.theme().launcher.unwrap().fit,
            Some(BackgroundFit::Contain)
        );
    }

    #[test]
    fn a_copied_file_is_found_in_clipboard_text() {
        assert_eq!(
            copied_path("file:///home/jan/My%20Pictures/a.png\n").as_deref(),
            Some("/home/jan/My Pictures/a.png")
        );
        assert_eq!(
            copied_path("# comment\nfile://localhost/tmp/b.jpg").as_deref(),
            Some("/tmp/b.jpg")
        );
        assert_eq!(
            copied_path("file:///C:/Users/a/c.webp").as_deref(),
            Some("C:/Users/a/c.webp")
        );
        assert_eq!(copied_path("  ~/x.png ").as_deref(), Some("~/x.png"));
        assert_eq!(copied_path("C:\\x.png").as_deref(), Some("C:\\x.png"));
        assert_eq!(copied_path("hello there"), None);
        assert_eq!(copied_path("https://example.com/a.png"), None);
        assert_eq!(copied_path(""), None);
    }

    #[test]
    fn a_pasted_logo_is_a_png_and_a_background_a_jpeg() {
        let pixels = vec![255u8; 16 * 16 * 4];
        let logo = pasted_picture(16, 16, pixels.clone(), Slot::Logo).unwrap();
        assert_eq!(logo.asset, "logo.png");
        let background = pasted_picture(16, 16, pixels, Slot::Background).unwrap();
        assert_eq!(background.asset, "background.jpg");
        assert_eq!(background.source, "Pasted picture");
    }

    fn png() -> Vec<u8> {
        let mut out = Vec::new();
        image::DynamicImage::new_rgba8(4, 2)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn a_saved_theme_opens_again_as_the_same_draft() {
        let draft = Draft {
            name: "Night".into(),
            accent: 0xe0508a,
            style: 2,
            picture: Some(Picture {
                asset: "background.png".into(),
                source: "sky.png".into(),
                bytes: png(),
            }),
            figure: Some(Picture {
                asset: "figure.png".into(),
                source: "me.png".into(),
                bytes: png(),
            }),
            figure_left: true,
            logo: None,
            text: Some(TEXT_DARK),
            contain: true,
            background_source: None,
            file_id: None,
        };
        let (bytes, _) = draft.file().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("night.makotheme");
        fs::write(&path, bytes).unwrap();
        let opened = Draft::from_file(&path).unwrap();
        assert_eq!(opened.name, "Night");
        assert_eq!(opened.accent, 0xe0508a);
        assert_eq!(opened.style, 2);
        assert!(opened.figure_left);
        assert_eq!(opened.text, Some(TEXT_DARK));
        assert!(opened.contain);
        assert_eq!(opened.file_id.as_deref(), Some("night.makotheme"));
        assert_eq!(opened.background_source, opened.picture);
        assert_eq!(opened.picture.unwrap().asset, "background.png");
        assert!(opened.figure.is_some() && opened.logo.is_none());
        assert!(Draft::from_file(&dir.path().join("missing.makotheme")).is_err());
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
            figure: Some(Picture {
                asset: "figure.png".into(),
                source: "diver.png".into(),
                bytes: png(),
            }),
            figure_left: true,
            logo: Some(Picture {
                asset: "logo.png".into(),
                source: "mark.png".into(),
                bytes: png(),
            }),
            text: Some(TEXT_DARK),
            contain: false,
            background_source: None,
            file_id: None,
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
        let art = launcher.art.as_ref().unwrap();
        assert_eq!((art.file.as_str(), art.side), ("figure.png", ArtSide::Left));
        assert_eq!(launcher.logo.as_deref(), Some("logo.png"));
        assert_eq!(launcher.palette.picture_text, Some(TEXT_DARK));
        assert_eq!(bundle.asset("figure.png").unwrap(), png());
        assert_eq!(bundle.asset("logo.png").unwrap(), png());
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
    fn a_phone_photo_reaches_the_theme_upright_and_without_its_gps() {
        use crate::picture_clean::tests::{GPS, contains, halves, jpeg_of, with_exif};
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("IMG_0001.jpg");
        fs::write(&photo, with_exif(&jpeg_of(&halves()), 6)).unwrap();
        let picture = load_picture(photo.to_str().unwrap(), None, Slot::Background).unwrap();
        assert!(!contains(&picture.bytes, GPS));
        let draft = Draft {
            picture: Some(picture),
            ..Draft::default()
        };
        let (bytes, bundle) = draft.file().unwrap();
        assert!(!contains(&bytes, GPS));
        let saved = bundle.asset("background.jpg").unwrap();
        let upright = image::load_from_memory(&saved).unwrap();
        assert_eq!((upright.width(), upright.height()), (20, 40));
    }

    #[test]
    fn pictures_are_checked_before_they_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("Sky Photo.PNG");
        fs::write(&good, png()).unwrap();
        let picture = load_picture(good.to_str().unwrap(), None, Slot::Background).unwrap();
        assert_eq!(picture.asset, "background.png");
        assert_eq!(picture.source, "Sky Photo.PNG");
        assert_eq!(
            load_picture(good.to_str().unwrap(), None, Slot::Logo)
                .unwrap()
                .asset,
            "logo.png"
        );
        assert_eq!(
            load_picture(good.to_str().unwrap(), None, Slot::Figure)
                .unwrap()
                .asset,
            "figure.png"
        );
        // A logo must be a PNG, and the content must match the name.
        let jpeg = dir.path().join("photo.jpg");
        fs::write(&jpeg, png()).unwrap();
        assert!(load_picture(jpeg.to_str().unwrap(), None, Slot::Background).is_err());
        assert!(load_picture(jpeg.to_str().unwrap(), None, Slot::Logo).is_err());

        let fake = dir.path().join("fake.jpg");
        fs::write(&fake, b"not a picture").unwrap();
        assert!(load_picture(fake.to_str().unwrap(), None, Slot::Background).is_err());
        let text = dir.path().join("notes.txt");
        fs::write(&text, b"hi").unwrap();
        assert!(load_picture(text.to_str().unwrap(), None, Slot::Background).is_err());
        assert!(load_picture("", None, Slot::Background).is_err());
        assert!(
            load_picture(
                dir.path().join("missing.png").to_str().unwrap(),
                None,
                Slot::Background
            )
            .is_err()
        );
    }
}
