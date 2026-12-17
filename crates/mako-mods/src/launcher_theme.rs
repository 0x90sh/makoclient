use serde_json::{Map, Number, Value};

use crate::config::parse_color;
use crate::theme::ThemeError;

pub const MAX_RADIUS: f32 = 24.0;
pub const MAX_BLUR: f32 = 32.0;
pub const MAX_PARTICLE_DENSITY: u16 = 200;
pub const MIN_PARTICLE_SPEED: f32 = 0.1;
pub const MAX_PARTICLE_SPEED: f32 = 3.0;
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_VIDEO_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_FONT_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_SOUND_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_ASSET_NAME_CHARS: usize = 64;
pub const MAX_ASSETS: usize = 20;
/// The strongest vignette (a fraction of the picture's edge darkened) and the widest slow pan (a fraction of the
/// window the picture drifts over).
pub const MAX_VIGNETTE: f32 = 1.0;
pub const MAX_PAN: f32 = 1.0;
/// The fonts a theme can pick by name: both ship with the launcher.
pub const FONT_FAMILIES: [&str; 2] = ["Poppins", "Tektur"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssetKind {
    Image,
    Logo,
    Art,
    Video,
    Font,
    Sound,
}

impl AssetKind {
    /// Images, logos and art: pictures whose metadata is removed when a theme file is written.
    pub const fn is_picture(self) -> bool {
        matches!(self, Self::Image | Self::Logo | Self::Art)
    }

    pub const fn max_bytes(self) -> u64 {
        match self {
            Self::Image | Self::Logo | Self::Art => MAX_IMAGE_BYTES,
            Self::Video => MAX_VIDEO_BYTES,
            Self::Font => MAX_FONT_BYTES,
            Self::Sound => MAX_SOUND_BYTES,
        }
    }

    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Image => &["png", "jpg", "jpeg", "webp"],
            Self::Logo => &["png"],
            Self::Art => &["png", "webp"],
            Self::Video => &["mp4", "webm"],
            Self::Font => &["ttf", "otf"],
            Self::Sound => &["ogg", "wav"],
        }
    }
}

pub fn asset_name_valid(name: &str, kind: AssetKind) -> bool {
    let name_ok = !name.is_empty()
        && name.len() <= MAX_ASSET_NAME_CHARS
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    name_ok
        && name.rsplit_once('.').is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && kind
                    .extensions()
                    .iter()
                    .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LauncherPalette {
    pub bg: Option<u32>,
    pub surface: Option<u32>,
    pub surface_hover: Option<u32>,
    pub text: Option<u32>,
    pub text_dim: Option<u32>,
    pub accent: Option<u32>,
    pub accent_hover: Option<u32>,
    pub accent_bright: Option<u32>,
    pub danger: Option<u32>,
    /// The colour of text drawn straight over the background picture (menus, titles, footer). `None`: the
    /// launcher picks light or dark text from the picture. Older launchers ignore it.
    pub picture_text: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LauncherGradient {
    pub from: u32,
    pub to: u32,
    pub angle_deg: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundKind {
    Scene,
    Image,
    Video,
    Color,
}

impl BackgroundKind {
    const fn key(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Image => "image",
            Self::Video => "video",
            Self::Color => "color",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        [Self::Scene, Self::Image, Self::Video, Self::Color]
            .into_iter()
            .find(|kind| kind.key() == key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherBackground {
    pub kind: BackgroundKind,
    pub file: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundFit {
    Cover,
    Contain,
}

impl BackgroundFit {
    const fn key(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Contain => "contain",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtSide {
    Left,
    Right,
}

/// A foreground picture (for example a character) drawn over the background.
#[derive(Debug, Clone, PartialEq)]
pub struct LauncherArt {
    pub file: String,
    pub side: ArtSide,
    pub scale: f32,
    pub opacity: f32,
}

pub const MIN_ART_SCALE: f32 = 0.2;
pub const MAX_ART_SCALE: f32 = 1.5;

/// One of several foreground pictures placed freely (`launcher.figures`). Positions are fractions of the area
/// the figures stand in (the Play page under the top bar in the launcher, the window on the game's title
/// screen), so they scale with any window. Older launchers read only `art`.
#[derive(Debug, Clone, PartialEq)]
pub struct LauncherFigure {
    pub file: String,
    /// The centre of the figure, 0 (left) to 1 (right).
    pub x: f32,
    /// The centre of the figure, 0 (top) to 1 (bottom).
    pub y: f32,
    /// The figure's height as a fraction of the area's height.
    pub height: f32,
    pub opacity: f32,
    /// Drawn mirrored left to right.
    pub flip: bool,
}

pub const MAX_FIGURES: usize = 8;
pub const MIN_FIGURE_HEIGHT: f32 = 0.05;
pub const MAX_FIGURE_HEIGHT: f32 = 1.5;
/// How far outside the area a figure's centre may sit (it can be partly off screen).
pub const FIGURE_OVERHANG: f32 = 0.5;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LauncherSounds {
    pub click: Option<String>,
    pub hover: Option<String>,
    pub launch: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleKind {
    None,
    Petals,
    Snow,
    Stars,
    Lilies,
    Bubbles,
}

impl ParticleKind {
    const ALL: [Self; 6] = [
        Self::None,
        Self::Petals,
        Self::Snow,
        Self::Stars,
        Self::Lilies,
        Self::Bubbles,
    ];

    const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Petals => "petals",
            Self::Snow => "snow",
            Self::Stars => "stars",
            Self::Lilies => "lilies",
            Self::Bubbles => "bubbles",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LauncherParticles {
    pub kind: ParticleKind,
    pub density: Option<u16>,
    pub color: Option<u32>,
    pub speed: Option<f32>,
}

/// The look of one part of the launcher window (the sidebar, the top bar, cards, input fields, the Play
/// button). Every field is optional; a part uses only the ones that fit it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherPart {
    pub bg: Option<u32>,
    /// How solid `bg` is, 0 to 1.
    pub opacity: Option<f32>,
    pub border: Option<u32>,
    pub text: Option<u32>,
    pub radius: Option<f32>,
    /// A picture drawn over `bg` (the top bar, the sidebar, the Play button).
    pub image: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherButton {
    pub bg: Option<u32>,
    pub hover: Option<u32>,
    pub pressed: Option<u32>,
    /// The label colour on the button (text on the accent colour).
    pub text: Option<u32>,
    pub border: Option<u32>,
    pub radius: Option<f32>,
}

/// Per-part colours and styles (`launcher.components`). Older launchers ignore all of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherParts {
    pub sidebar: LauncherPart,
    pub top_bar: LauncherPart,
    pub card: LauncherPart,
    pub input: LauncherPart,
    pub play_button: LauncherPart,
    pub button: LauncherButton,
}

impl LauncherParts {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Effects over the background picture (`launcher.effects`). Both are off when unset.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LauncherEffects {
    /// How much the edges are darkened, 0 to 1.
    pub vignette: Option<f32>,
    /// How far the picture drifts slowly over the window, a fraction of its size; 0 or unset is still.
    pub pan: Option<f32>,
}

/// The in-game HUD colours of a theme (`launcher.hud`), as plain `0xRRGGBB` values. `None` leaves that part as
/// it is. The vanilla health, food and XP bars are never recoloured. Older games ignore the block.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HudColors {
    /// The vanilla crosshair tint (the Custom Crosshair mod keeps its own colour when the player set one).
    pub crosshair: Option<u32>,
    pub crosshair_outline: Option<u32>,
    /// The frame round the selected hotbar slot.
    pub hotbar_selection: Option<u32>,
    /// A tint over the hotbar background.
    pub hotbar_tint: Option<u32>,
    /// The text of the mod HUD widgets (FPS, CPS, armour, potions and so on).
    pub widget_text: Option<u32>,
    /// The panel behind a mod HUD widget; its opacity stays the player's.
    pub widget_background: Option<u32>,
}

impl HudColors {
    const KEYS: [&'static str; 6] = [
        "crosshair",
        "crosshair_outline",
        "hotbar_selection",
        "hotbar_tint",
        "widget_text",
        "widget_background",
    ];

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn slots(&self) -> [Option<u32>; 6] {
        [
            self.crosshair,
            self.crosshair_outline,
            self.hotbar_selection,
            self.hotbar_tint,
            self.widget_text,
            self.widget_background,
        ]
    }

    fn from_value(value: &Value) -> Result<Self, ThemeError> {
        const WHAT: &str = "launcher hud";
        let hud = object(value, WHAT)?;
        Ok(Self {
            crosshair: opt_rgb(hud, "crosshair", WHAT)?,
            crosshair_outline: opt_rgb(hud, "crosshair_outline", WHAT)?,
            hotbar_selection: opt_rgb(hud, "hotbar_selection", WHAT)?,
            hotbar_tint: opt_rgb(hud, "hotbar_tint", WHAT)?,
            widget_text: opt_rgb(hud, "widget_text", WHAT)?,
            widget_background: opt_rgb(hud, "widget_background", WHAT)?,
        })
    }

    fn to_value(self) -> Option<Value> {
        let map: Map<String, Value> = Self::KEYS
            .into_iter()
            .zip(self.slots())
            .filter_map(|(key, color)| color.map(|color| (key.to_string(), hex(color))))
            .collect();
        (!map.is_empty()).then_some(Value::Object(map))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherTheme {
    pub palette: LauncherPalette,
    pub gradient: Option<LauncherGradient>,
    pub corner_radius: Option<f32>,
    pub panel_opacity: Option<f32>,
    pub blur: Option<f32>,
    pub background: Option<LauncherBackground>,
    pub fit: Option<BackgroundFit>,
    pub dim: Option<f32>,
    pub logo: Option<String>,
    pub art: Option<LauncherArt>,
    /// Freely placed figures, back to front. When there are any, they replace `art`, which is kept only for
    /// older launchers and games.
    pub figures: Vec<LauncherFigure>,
    pub font: Option<String>,
    /// One of `FONT_FAMILIES`, for the launcher's text (no font file needed).
    pub font_family: Option<String>,
    pub parts: LauncherParts,
    pub effects: LauncherEffects,
    pub sounds: LauncherSounds,
    pub particles: Option<LauncherParticles>,
    pub hud: HudColors,
}

fn field<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

fn object<'a>(value: &'a Value, what: &'static str) -> Result<&'a Map<String, Value>, ThemeError> {
    value.as_object().ok_or(ThemeError::Invalid(what))
}

fn rgb(value: &Value, what: &'static str) -> Result<u32, ThemeError> {
    value
        .as_str()
        .filter(|text| text.len() == 7)
        .and_then(parse_color)
        .map(|rgba| rgba >> 8)
        .ok_or(ThemeError::Invalid(what))
}

fn opt_rgb(
    object: &Map<String, Value>,
    key: &str,
    what: &'static str,
) -> Result<Option<u32>, ThemeError> {
    field(object, key).map(|value| rgb(value, what)).transpose()
}

fn ranged(value: &Value, min: f32, max: f32, what: &'static str) -> Result<f32, ThemeError> {
    value
        .as_f64()
        .map(|number| number as f32)
        .filter(|number| (min..=max).contains(number))
        .ok_or(ThemeError::Invalid(what))
}

fn opt_ranged(
    object: &Map<String, Value>,
    key: &str,
    min: f32,
    max: f32,
    what: &'static str,
) -> Result<Option<f32>, ThemeError> {
    field(object, key)
        .map(|value| ranged(value, min, max, what))
        .transpose()
}

fn opt_asset(
    object: &Map<String, Value>,
    key: &str,
    kind: AssetKind,
    what: &'static str,
) -> Result<Option<String>, ThemeError> {
    field(object, key)
        .map(|value| {
            value
                .as_str()
                .filter(|name| asset_name_valid(name, kind))
                .map(str::to_string)
                .ok_or(ThemeError::Invalid(what))
        })
        .transpose()
}

fn number(value: f32) -> Value {
    Number::from_f64(f64::from(value)).map_or(Value::Null, Value::Number)
}

fn hex(rgb: u32) -> Value {
    Value::from(format!("#{:06x}", rgb & 0xff_ffff))
}

fn part_from(value: &Value, what: &'static str) -> Result<LauncherPart, ThemeError> {
    let part = object(value, what)?;
    Ok(LauncherPart {
        bg: opt_rgb(part, "bg", what)?,
        opacity: opt_ranged(part, "opacity", 0.0, 1.0, what)?,
        border: opt_rgb(part, "border", what)?,
        text: opt_rgb(part, "text", what)?,
        radius: opt_ranged(part, "radius", 0.0, MAX_RADIUS, what)?,
        image: opt_asset(part, "image", AssetKind::Image, what)?,
    })
}

fn button_from(value: &Value, what: &'static str) -> Result<LauncherButton, ThemeError> {
    let button = object(value, what)?;
    Ok(LauncherButton {
        bg: opt_rgb(button, "bg", what)?,
        hover: opt_rgb(button, "hover", what)?,
        pressed: opt_rgb(button, "pressed", what)?,
        text: opt_rgb(button, "text", what)?,
        border: opt_rgb(button, "border", what)?,
        radius: opt_ranged(button, "radius", 0.0, MAX_RADIUS, what)?,
    })
}

fn part_value(part: &LauncherPart) -> Option<Value> {
    let mut map = Map::new();
    for (key, color) in [
        ("bg", part.bg),
        ("border", part.border),
        ("text", part.text),
    ] {
        if let Some(color) = color {
            map.insert(key.into(), hex(color));
        }
    }
    for (key, value) in [("opacity", part.opacity), ("radius", part.radius)] {
        if let Some(value) = value {
            map.insert(key.into(), number(value));
        }
    }
    if let Some(image) = &part.image {
        map.insert("image".into(), Value::from(image.as_str()));
    }
    (!map.is_empty()).then_some(Value::Object(map))
}

fn button_value(button: &LauncherButton) -> Option<Value> {
    let mut map = Map::new();
    for (key, color) in [
        ("bg", button.bg),
        ("hover", button.hover),
        ("pressed", button.pressed),
        ("text", button.text),
        ("border", button.border),
    ] {
        if let Some(color) = color {
            map.insert(key.into(), hex(color));
        }
    }
    if let Some(radius) = button.radius {
        map.insert("radius".into(), number(radius));
    }
    (!map.is_empty()).then_some(Value::Object(map))
}

impl LauncherTheme {
    pub fn asset_refs(&self) -> Vec<(AssetKind, &str)> {
        let mut refs = Vec::new();
        if let Some(background) = &self.background
            && let Some(file) = &background.file
        {
            let kind = match background.kind {
                BackgroundKind::Video => AssetKind::Video,
                _ => AssetKind::Image,
            };
            refs.push((kind, file.as_str()));
        }
        let singles = [
            (AssetKind::Logo, &self.logo),
            (AssetKind::Font, &self.font),
            (AssetKind::Sound, &self.sounds.click),
            (AssetKind::Sound, &self.sounds.hover),
            (AssetKind::Sound, &self.sounds.launch),
        ];
        if let Some(art) = &self.art {
            refs.push((AssetKind::Art, art.file.as_str()));
        }
        for part in [
            &self.parts.sidebar,
            &self.parts.top_bar,
            &self.parts.play_button,
        ] {
            if let Some(file) = &part.image
                && !refs.iter().any(|(_, name)| *name == file.as_str())
            {
                refs.push((AssetKind::Image, file.as_str()));
            }
        }
        for figure in &self.figures {
            if !refs.iter().any(|(_, name)| *name == figure.file) {
                refs.push((AssetKind::Art, figure.file.as_str()));
            }
        }
        refs.extend(
            singles
                .into_iter()
                .filter_map(|(kind, name)| name.as_deref().map(|name| (kind, name))),
        );
        refs
    }

    pub fn has_assets(&self) -> bool {
        !self.asset_refs().is_empty()
    }

    pub(crate) fn from_value(value: &Value) -> Result<Self, ThemeError> {
        let root = object(value, "launcher")?;
        let mut theme = Self::default();
        if let Some(value) = field(root, "palette") {
            let palette = object(value, "launcher palette")?;
            theme.palette = LauncherPalette {
                bg: opt_rgb(palette, "bg", "launcher palette bg")?,
                surface: opt_rgb(palette, "surface", "launcher palette surface")?,
                surface_hover: opt_rgb(palette, "surface_hover", "launcher palette surface_hover")?,
                text: opt_rgb(palette, "text", "launcher palette text")?,
                text_dim: opt_rgb(palette, "text_dim", "launcher palette text_dim")?,
                accent: opt_rgb(palette, "accent", "launcher palette accent")?,
                accent_hover: opt_rgb(palette, "accent_hover", "launcher palette accent_hover")?,
                accent_bright: opt_rgb(palette, "accent_bright", "launcher palette accent_bright")?,
                danger: opt_rgb(palette, "danger", "launcher palette danger")?,
                picture_text: opt_rgb(palette, "picture_text", "launcher palette picture_text")?,
            };
        }
        if let Some(value) = field(root, "gradient") {
            let gradient = object(value, "launcher gradient")?;
            let from = field(gradient, "from").ok_or(ThemeError::Invalid("launcher gradient"))?;
            let to = field(gradient, "to").ok_or(ThemeError::Invalid("launcher gradient"))?;
            theme.gradient = Some(LauncherGradient {
                from: rgb(from, "launcher gradient")?,
                to: rgb(to, "launcher gradient")?,
                angle_deg: opt_ranged(gradient, "angle_deg", 0.0, 360.0, "launcher gradient")?
                    .unwrap_or(0.0),
            });
        }
        theme.corner_radius = opt_ranged(
            root,
            "corner_radius",
            0.0,
            MAX_RADIUS,
            "launcher corner_radius",
        )?;
        theme.panel_opacity =
            opt_ranged(root, "panel_opacity", 0.0, 1.0, "launcher panel_opacity")?;
        theme.blur = opt_ranged(root, "blur", 0.0, MAX_BLUR, "launcher blur")?;
        if let Some(value) = field(root, "background") {
            let background = object(value, "launcher background")?;
            let kind = background
                .get("kind")
                .and_then(Value::as_str)
                .and_then(BackgroundKind::from_key)
                .ok_or(ThemeError::Invalid("launcher background"))?;
            let asset_kind = match kind {
                BackgroundKind::Image => Some(AssetKind::Image),
                BackgroundKind::Video => Some(AssetKind::Video),
                BackgroundKind::Scene | BackgroundKind::Color => None,
            };
            let file = match asset_kind {
                Some(asset_kind) => Some(
                    opt_asset(background, "file", asset_kind, "launcher background")?
                        .ok_or(ThemeError::Invalid("launcher background"))?,
                ),
                None if field(background, "file").is_some() => {
                    return Err(ThemeError::Invalid("launcher background"));
                }
                None => None,
            };
            theme.background = Some(LauncherBackground { kind, file });
        }
        theme.fit = field(root, "fit")
            .map(|value| match value.as_str() {
                Some("cover") => Ok(BackgroundFit::Cover),
                Some("contain") => Ok(BackgroundFit::Contain),
                _ => Err(ThemeError::Invalid("launcher fit")),
            })
            .transpose()?;
        theme.dim = opt_ranged(root, "dim", 0.0, 1.0, "launcher dim")?;
        theme.logo = opt_asset(root, "logo", AssetKind::Logo, "launcher logo")?;
        if let Some(value) = field(root, "art") {
            let art = object(value, "launcher art")?;
            let file = opt_asset(art, "file", AssetKind::Art, "launcher art")?
                .ok_or(ThemeError::Invalid("launcher art"))?;
            let side = match field(art, "side").map(Value::as_str) {
                None | Some(Some("right")) => ArtSide::Right,
                Some(Some("left")) => ArtSide::Left,
                _ => return Err(ThemeError::Invalid("launcher art")),
            };
            theme.art = Some(LauncherArt {
                file,
                side,
                scale: opt_ranged(art, "scale", MIN_ART_SCALE, MAX_ART_SCALE, "launcher art")?
                    .unwrap_or(1.0),
                opacity: opt_ranged(art, "opacity", 0.0, 1.0, "launcher art")?.unwrap_or(1.0),
            });
        }
        if let Some(value) = field(root, "figures") {
            const WHAT: &str = "launcher figures";
            let list = value.as_array().ok_or(ThemeError::Invalid(WHAT))?;
            if list.len() > MAX_FIGURES {
                return Err(ThemeError::Invalid(WHAT));
            }
            let reach = (-FIGURE_OVERHANG, 1.0 + FIGURE_OVERHANG);
            for value in list {
                let figure = object(value, WHAT)?;
                let file = opt_asset(figure, "file", AssetKind::Art, WHAT)?
                    .ok_or(ThemeError::Invalid(WHAT))?;
                let required = |key: &str, min: f32, max: f32| {
                    opt_ranged(figure, key, min, max, WHAT)?.ok_or(ThemeError::Invalid(WHAT))
                };
                theme.figures.push(LauncherFigure {
                    file,
                    x: required("x", reach.0, reach.1)?,
                    y: required("y", reach.0, reach.1)?,
                    height: required("height", MIN_FIGURE_HEIGHT, MAX_FIGURE_HEIGHT)?,
                    opacity: opt_ranged(figure, "opacity", 0.0, 1.0, WHAT)?.unwrap_or(1.0),
                    flip: match field(figure, "flip") {
                        None => false,
                        Some(value) => value.as_bool().ok_or(ThemeError::Invalid(WHAT))?,
                    },
                });
            }
        }
        theme.font = opt_asset(root, "font", AssetKind::Font, "launcher font")?;
        if let Some(value) = field(root, "font_family") {
            theme.font_family = Some(
                value
                    .as_str()
                    .and_then(|name| {
                        FONT_FAMILIES
                            .iter()
                            .find(|known| known.eq_ignore_ascii_case(name))
                    })
                    .map(|known| (*known).to_string())
                    .ok_or(ThemeError::Invalid("launcher font_family"))?,
            );
        }
        if let Some(value) = field(root, "components") {
            const WHAT: &str = "launcher components";
            let parts = object(value, WHAT)?;
            let part = |key: &str| {
                field(parts, key)
                    .map(|value| part_from(value, WHAT))
                    .transpose()
                    .map(Option::unwrap_or_default)
            };
            theme.parts = LauncherParts {
                sidebar: part("sidebar")?,
                top_bar: part("top_bar")?,
                card: part("card")?,
                input: part("input")?,
                play_button: part("play_button")?,
                button: field(parts, "button")
                    .map(|value| button_from(value, WHAT))
                    .transpose()?
                    .unwrap_or_default(),
            };
        }
        if let Some(value) = field(root, "effects") {
            const WHAT: &str = "launcher effects";
            let effects = object(value, WHAT)?;
            theme.effects = LauncherEffects {
                vignette: opt_ranged(effects, "vignette", 0.0, MAX_VIGNETTE, WHAT)?,
                pan: opt_ranged(effects, "pan", 0.0, MAX_PAN, WHAT)?,
            };
        }
        if let Some(value) = field(root, "sounds") {
            let sounds = object(value, "launcher sounds")?;
            theme.sounds = LauncherSounds {
                click: opt_asset(sounds, "click", AssetKind::Sound, "launcher sounds")?,
                hover: opt_asset(sounds, "hover", AssetKind::Sound, "launcher sounds")?,
                launch: opt_asset(sounds, "launch", AssetKind::Sound, "launcher sounds")?,
            };
        }
        if let Some(value) = field(root, "particles") {
            let particles = object(value, "launcher particles")?;
            let kind = particles
                .get("kind")
                .and_then(Value::as_str)
                .and_then(|key| ParticleKind::ALL.into_iter().find(|kind| kind.key() == key))
                .ok_or(ThemeError::Invalid("launcher particles"))?;
            let density = field(particles, "density")
                .map(|value| {
                    value
                        .as_u64()
                        .filter(|density| *density <= u64::from(MAX_PARTICLE_DENSITY))
                        .map(|density| density as u16)
                        .ok_or(ThemeError::Invalid("launcher particles"))
                })
                .transpose()?;
            theme.particles = Some(LauncherParticles {
                kind,
                density,
                color: opt_rgb(particles, "color", "launcher particles")?,
                speed: opt_ranged(
                    particles,
                    "speed",
                    MIN_PARTICLE_SPEED,
                    MAX_PARTICLE_SPEED,
                    "launcher particles",
                )?,
            });
        }
        if let Some(value) = field(root, "hud") {
            theme.hud = HudColors::from_value(value)?;
        }
        if theme.asset_refs().len() > MAX_ASSETS {
            return Err(ThemeError::Invalid("launcher"));
        }
        Ok(theme)
    }

    pub(crate) fn to_value(&self) -> Value {
        let mut root = Map::new();
        let colors = [
            ("bg", self.palette.bg),
            ("surface", self.palette.surface),
            ("surface_hover", self.palette.surface_hover),
            ("text", self.palette.text),
            ("text_dim", self.palette.text_dim),
            ("accent", self.palette.accent),
            ("accent_hover", self.palette.accent_hover),
            ("accent_bright", self.palette.accent_bright),
            ("danger", self.palette.danger),
            ("picture_text", self.palette.picture_text),
        ];
        let palette: Map<String, Value> = colors
            .into_iter()
            .filter_map(|(key, color)| color.map(|color| (key.to_string(), hex(color))))
            .collect();
        if !palette.is_empty() {
            root.insert("palette".into(), Value::Object(palette));
        }
        if let Some(gradient) = self.gradient {
            let mut map = Map::new();
            map.insert("from".into(), hex(gradient.from));
            map.insert("to".into(), hex(gradient.to));
            map.insert("angle_deg".into(), number(gradient.angle_deg));
            root.insert("gradient".into(), Value::Object(map));
        }
        let numbers = [
            ("corner_radius", self.corner_radius),
            ("panel_opacity", self.panel_opacity),
            ("blur", self.blur),
            ("dim", self.dim),
        ];
        for (key, value) in numbers {
            if let Some(value) = value {
                root.insert(key.into(), number(value));
            }
        }
        if let Some(background) = &self.background {
            let mut map = Map::new();
            map.insert("kind".into(), Value::from(background.kind.key()));
            if let Some(file) = &background.file {
                map.insert("file".into(), Value::from(file.as_str()));
            }
            root.insert("background".into(), Value::Object(map));
        }
        if let Some(fit) = self.fit {
            root.insert("fit".into(), Value::from(fit.key()));
        }
        if let Some(logo) = &self.logo {
            root.insert("logo".into(), Value::from(logo.as_str()));
        }
        if let Some(art) = &self.art {
            let mut map = Map::new();
            map.insert("file".into(), Value::from(art.file.as_str()));
            let side = if art.side == ArtSide::Left {
                "left"
            } else {
                "right"
            };
            map.insert("side".into(), Value::from(side));
            map.insert("scale".into(), number(art.scale));
            map.insert("opacity".into(), number(art.opacity));
            root.insert("art".into(), Value::Object(map));
        }
        if !self.figures.is_empty() {
            let list = self
                .figures
                .iter()
                .map(|figure| {
                    let mut map = Map::new();
                    map.insert("file".into(), Value::from(figure.file.as_str()));
                    map.insert("x".into(), number(figure.x));
                    map.insert("y".into(), number(figure.y));
                    map.insert("height".into(), number(figure.height));
                    map.insert("opacity".into(), number(figure.opacity));
                    if figure.flip {
                        map.insert("flip".into(), Value::from(true));
                    }
                    Value::Object(map)
                })
                .collect();
            root.insert("figures".into(), Value::Array(list));
        }
        if let Some(font) = &self.font {
            root.insert("font".into(), Value::from(font.as_str()));
        }
        if let Some(family) = &self.font_family {
            root.insert("font_family".into(), Value::from(family.as_str()));
        }
        let mut components = Map::new();
        for (key, part) in [
            ("sidebar", &self.parts.sidebar),
            ("top_bar", &self.parts.top_bar),
            ("card", &self.parts.card),
            ("input", &self.parts.input),
            ("play_button", &self.parts.play_button),
        ] {
            if let Some(value) = part_value(part) {
                components.insert(key.into(), value);
            }
        }
        if let Some(value) = button_value(&self.parts.button) {
            components.insert("button".into(), value);
        }
        if !components.is_empty() {
            root.insert("components".into(), Value::Object(components));
        }
        let mut effects = Map::new();
        for (key, value) in [
            ("vignette", self.effects.vignette),
            ("pan", self.effects.pan),
        ] {
            if let Some(value) = value {
                effects.insert(key.into(), number(value));
            }
        }
        if !effects.is_empty() {
            root.insert("effects".into(), Value::Object(effects));
        }
        let sounds: Map<String, Value> = [
            ("click", &self.sounds.click),
            ("hover", &self.sounds.hover),
            ("launch", &self.sounds.launch),
        ]
        .into_iter()
        .filter_map(|(key, name)| {
            name.as_deref()
                .map(|name| (key.to_string(), Value::from(name)))
        })
        .collect();
        if !sounds.is_empty() {
            root.insert("sounds".into(), Value::Object(sounds));
        }
        if let Some(particles) = self.particles {
            let mut map = Map::new();
            map.insert("kind".into(), Value::from(particles.kind.key()));
            if let Some(density) = particles.density {
                map.insert("density".into(), Value::from(density));
            }
            if let Some(color) = particles.color {
                map.insert("color".into(), hex(color));
            }
            if let Some(speed) = particles.speed {
                map.insert("speed".into(), number(speed));
            }
            root.insert("particles".into(), Value::Object(map));
        }
        if let Some(hud) = self.hud.to_value() {
            root.insert("hud".into(), hud);
        }
        Value::Object(root)
    }
}
