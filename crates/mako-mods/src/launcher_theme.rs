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
    /// A light and a dark variant that override colours, the background and the text ink. `None`: one look.
    /// Older launchers and games ignore the block and show the base theme.
    pub variants: Option<LauncherVariants>,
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

const PALETTE_KEYS: [&str; 10] = [
    "bg",
    "surface",
    "surface_hover",
    "text",
    "text_dim",
    "accent",
    "accent_hover",
    "accent_bright",
    "danger",
    "picture_text",
];

fn palette_slots(palette: &LauncherPalette) -> [Option<u32>; 10] {
    [
        palette.bg,
        palette.surface,
        palette.surface_hover,
        palette.text,
        palette.text_dim,
        palette.accent,
        palette.accent_hover,
        palette.accent_bright,
        palette.danger,
        palette.picture_text,
    ]
}

fn palette_from(value: &Value) -> Result<LauncherPalette, ThemeError> {
    const WHAT: &str = "launcher palette";
    let palette = object(value, WHAT)?;
    let mut slots = [None; 10];
    for (slot, key) in slots.iter_mut().zip(PALETTE_KEYS) {
        *slot = opt_rgb(palette, key, WHAT)?;
    }
    let [
        bg,
        surface,
        surface_hover,
        text,
        text_dim,
        accent,
        accent_hover,
        accent_bright,
        danger,
        picture_text,
    ] = slots;
    Ok(LauncherPalette {
        bg,
        surface,
        surface_hover,
        text,
        text_dim,
        accent,
        accent_hover,
        accent_bright,
        danger,
        picture_text,
    })
}

fn palette_value(palette: &LauncherPalette) -> Option<Value> {
    let map: Map<String, Value> = PALETTE_KEYS
        .into_iter()
        .zip(palette_slots(palette))
        .filter_map(|(key, color)| color.map(|color| (key.to_string(), hex(color))))
        .collect();
    (!map.is_empty()).then_some(Value::Object(map))
}

fn gradient_from(value: &Value) -> Result<LauncherGradient, ThemeError> {
    let gradient = object(value, "launcher gradient")?;
    let from = field(gradient, "from").ok_or(ThemeError::Invalid("launcher gradient"))?;
    let to = field(gradient, "to").ok_or(ThemeError::Invalid("launcher gradient"))?;
    Ok(LauncherGradient {
        from: rgb(from, "launcher gradient")?,
        to: rgb(to, "launcher gradient")?,
        angle_deg: opt_ranged(gradient, "angle_deg", 0.0, 360.0, "launcher gradient")?
            .unwrap_or(0.0),
    })
}

fn gradient_value(gradient: LauncherGradient) -> Value {
    let mut map = Map::new();
    map.insert("from".into(), hex(gradient.from));
    map.insert("to".into(), hex(gradient.to));
    map.insert("angle_deg".into(), number(gradient.angle_deg));
    Value::Object(map)
}

fn background_from(value: &Value) -> Result<LauncherBackground, ThemeError> {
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
    Ok(LauncherBackground { kind, file })
}

fn background_value(background: &LauncherBackground) -> Value {
    let mut map = Map::new();
    map.insert("kind".into(), Value::from(background.kind.key()));
    if let Some(file) = &background.file {
        map.insert("file".into(), Value::from(file.as_str()));
    }
    Value::Object(map)
}

fn fit_from(root: &Map<String, Value>) -> Result<Option<BackgroundFit>, ThemeError> {
    field(root, "fit")
        .map(|value| match value.as_str() {
            Some("cover") => Ok(BackgroundFit::Cover),
            Some("contain") => Ok(BackgroundFit::Contain),
            _ => Err(ThemeError::Invalid("launcher fit")),
        })
        .transpose()
}

fn parts_from(value: &Value) -> Result<LauncherParts, ThemeError> {
    const WHAT: &str = "launcher components";
    let parts = object(value, WHAT)?;
    let part = |key: &str| {
        field(parts, key)
            .map(|value| part_from(value, WHAT))
            .transpose()
            .map(Option::unwrap_or_default)
    };
    Ok(LauncherParts {
        sidebar: part("sidebar")?,
        top_bar: part("top_bar")?,
        card: part("card")?,
        input: part("input")?,
        play_button: part("play_button")?,
        button: field(parts, "button")
            .map(|value| button_from(value, WHAT))
            .transpose()?
            .unwrap_or_default(),
    })
}

fn parts_value(parts: &LauncherParts) -> Option<Value> {
    let mut components = Map::new();
    for (key, part) in [
        ("sidebar", &parts.sidebar),
        ("top_bar", &parts.top_bar),
        ("card", &parts.card),
        ("input", &parts.input),
        ("play_button", &parts.play_button),
    ] {
        if let Some(value) = part_value(part) {
            components.insert(key.into(), value);
        }
    }
    if let Some(value) = button_value(&parts.button) {
        components.insert("button".into(), value);
    }
    (!components.is_empty()).then_some(Value::Object(components))
}

/// Which look a theme with variants shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SchemeMode {
    /// The operating system's light or dark setting.
    #[default]
    System,
    Light,
    Dark,
}

impl SchemeMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub const fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Whether the dark variant is shown, given the system's setting.
    pub const fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

/// What one variant changes over the base theme. Only colours, the background and the text ink: everything
/// else is shared. Pictures inside parts, radii and sizes are never part of a variant.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherVariant {
    pub palette: LauncherPalette,
    pub gradient: Option<LauncherGradient>,
    pub background: Option<LauncherBackground>,
    pub fit: Option<BackgroundFit>,
    pub dim: Option<f32>,
    /// Only the colours of the parts count (`bg`, `opacity`, `border`, `text`, button states).
    pub parts: LauncherParts,
}

impl LauncherVariant {
    /// What `other` changes over `base`, among the fields a variant can hold: laying the result over `base`
    /// (`LauncherTheme::resolved`) gives `other` again for those fields.
    pub fn diff(base: &LauncherTheme, other: &LauncherTheme) -> Self {
        fn changed<T: PartialEq + Clone>(base: &Option<T>, other: &Option<T>) -> Option<T> {
            if base == other { None } else { other.clone() }
        }
        let (a, b) = (&base.palette, &other.palette);
        let palette = LauncherPalette {
            bg: changed(&a.bg, &b.bg),
            surface: changed(&a.surface, &b.surface),
            surface_hover: changed(&a.surface_hover, &b.surface_hover),
            text: changed(&a.text, &b.text),
            text_dim: changed(&a.text_dim, &b.text_dim),
            accent: changed(&a.accent, &b.accent),
            accent_hover: changed(&a.accent_hover, &b.accent_hover),
            accent_bright: changed(&a.accent_bright, &b.accent_bright),
            danger: changed(&a.danger, &b.danger),
            picture_text: changed(&a.picture_text, &b.picture_text),
        };
        let part = |a: &LauncherPart, b: &LauncherPart| LauncherPart {
            bg: changed(&a.bg, &b.bg),
            opacity: changed(&a.opacity, &b.opacity),
            border: changed(&a.border, &b.border),
            text: changed(&a.text, &b.text),
            ..LauncherPart::default()
        };
        let (pa, pb) = (&base.parts, &other.parts);
        let parts = LauncherParts {
            sidebar: part(&pa.sidebar, &pb.sidebar),
            top_bar: part(&pa.top_bar, &pb.top_bar),
            card: part(&pa.card, &pb.card),
            input: part(&pa.input, &pb.input),
            play_button: part(&pa.play_button, &pb.play_button),
            button: LauncherButton {
                bg: changed(&pa.button.bg, &pb.button.bg),
                hover: changed(&pa.button.hover, &pb.button.hover),
                pressed: changed(&pa.button.pressed, &pb.button.pressed),
                text: changed(&pa.button.text, &pb.button.text),
                border: changed(&pa.button.border, &pb.button.border),
                radius: None,
            },
        };
        Self {
            palette,
            gradient: changed(&base.gradient, &other.gradient),
            background: changed(&base.background, &other.background),
            fit: changed(&base.fit, &other.fit),
            dim: changed(&base.dim, &other.dim),
            parts,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherVariants {
    pub mode: SchemeMode,
    pub light: LauncherVariant,
    pub dark: LauncherVariant,
}

impl LauncherVariants {
    pub const fn variant(&self, dark: bool) -> &LauncherVariant {
        if dark { &self.dark } else { &self.light }
    }
}

fn colours_only(parts: &mut LauncherParts) {
    for part in [
        &mut parts.sidebar,
        &mut parts.top_bar,
        &mut parts.card,
        &mut parts.input,
        &mut parts.play_button,
    ] {
        part.image = None;
        part.radius = None;
    }
    parts.button.radius = None;
}

fn variant_from(value: &Value) -> Result<LauncherVariant, ThemeError> {
    const WHAT: &str = "launcher variant";
    let root = object(value, WHAT)?;
    let mut variant = LauncherVariant::default();
    if let Some(value) = field(root, "palette") {
        variant.palette = palette_from(value)?;
    }
    if let Some(value) = field(root, "gradient") {
        variant.gradient = Some(gradient_from(value)?);
    }
    if let Some(value) = field(root, "background") {
        variant.background = Some(background_from(value)?);
    }
    variant.fit = fit_from(root)?;
    variant.dim = opt_ranged(root, "dim", 0.0, 1.0, WHAT)?;
    if let Some(value) = field(root, "components") {
        variant.parts = parts_from(value)?;
        colours_only(&mut variant.parts);
    }
    Ok(variant)
}

fn variant_value(variant: &LauncherVariant) -> Option<Value> {
    let mut map = Map::new();
    if let Some(palette) = palette_value(&variant.palette) {
        map.insert("palette".into(), palette);
    }
    if let Some(gradient) = variant.gradient {
        map.insert("gradient".into(), gradient_value(gradient));
    }
    if let Some(background) = &variant.background {
        map.insert("background".into(), background_value(background));
    }
    if let Some(fit) = variant.fit {
        map.insert("fit".into(), Value::from(fit.key()));
    }
    if let Some(dim) = variant.dim {
        map.insert("dim".into(), number(dim));
    }
    let mut parts = variant.parts.clone();
    colours_only(&mut parts);
    if let Some(components) = parts_value(&parts) {
        map.insert("components".into(), components);
    }
    (!map.is_empty()).then_some(Value::Object(map))
}

fn variants_from(value: &Value) -> Result<LauncherVariants, ThemeError> {
    const WHAT: &str = "launcher variants";
    let root = object(value, WHAT)?;
    let mode = match field(root, "mode").map(Value::as_str) {
        None => SchemeMode::System,
        Some(Some(key)) => SchemeMode::ALL
            .into_iter()
            .find(|mode| mode.key() == key)
            .ok_or(ThemeError::Invalid(WHAT))?,
        Some(None) => return Err(ThemeError::Invalid(WHAT)),
    };
    let side = |key: &str| {
        field(root, key)
            .map(variant_from)
            .transpose()
            .map(Option::unwrap_or_default)
    };
    Ok(LauncherVariants {
        mode,
        light: side("light")?,
        dark: side("dark")?,
    })
}

fn variants_value(variants: &LauncherVariants) -> Value {
    let mut map = Map::new();
    map.insert("mode".into(), Value::from(variants.mode.key()));
    for (key, variant) in [("light", &variants.light), ("dark", &variants.dark)] {
        if let Some(value) = variant_value(variant) {
            map.insert(key.into(), value);
        }
    }
    Value::Object(map)
}

fn merge_part(base: &mut LauncherPart, over: &LauncherPart) {
    base.bg = over.bg.or(base.bg);
    base.opacity = over.opacity.or(base.opacity);
    base.border = over.border.or(base.border);
    base.text = over.text.or(base.text);
}

impl LauncherTheme {
    /// The theme as shown in the light or the dark variant: the base with the variant's fields laid over it, and
    /// no `variants` left. A theme without variants comes back unchanged.
    #[must_use]
    pub fn resolved(&self, dark: bool) -> Self {
        let mut theme = self.clone();
        let Some(variants) = theme.variants.take() else {
            return theme;
        };
        let over = variants.variant(dark);
        let (base, add) = (&mut theme.palette, &over.palette);
        base.bg = add.bg.or(base.bg);
        base.surface = add.surface.or(base.surface);
        base.surface_hover = add.surface_hover.or(base.surface_hover);
        base.text = add.text.or(base.text);
        base.text_dim = add.text_dim.or(base.text_dim);
        base.accent = add.accent.or(base.accent);
        base.accent_hover = add.accent_hover.or(base.accent_hover);
        base.accent_bright = add.accent_bright.or(base.accent_bright);
        base.danger = add.danger.or(base.danger);
        base.picture_text = add.picture_text.or(base.picture_text);
        theme.gradient = over.gradient.or(theme.gradient);
        if over.background.is_some() {
            theme.background.clone_from(&over.background);
        }
        theme.fit = over.fit.or(theme.fit);
        theme.dim = over.dim.or(theme.dim);
        let parts = &mut theme.parts;
        merge_part(&mut parts.sidebar, &over.parts.sidebar);
        merge_part(&mut parts.top_bar, &over.parts.top_bar);
        merge_part(&mut parts.card, &over.parts.card);
        merge_part(&mut parts.input, &over.parts.input);
        merge_part(&mut parts.play_button, &over.parts.play_button);
        let (base, add) = (&mut parts.button, &over.parts.button);
        base.bg = add.bg.or(base.bg);
        base.hover = add.hover.or(base.hover);
        base.pressed = add.pressed.or(base.pressed);
        base.text = add.text.or(base.text);
        base.border = add.border.or(base.border);
        theme
    }

    /// Whether this theme shows its dark variant when the system is (or is not) dark. A theme without variants
    /// has one look; `false` then.
    pub fn is_dark(&self, system_dark: bool) -> bool {
        self.variants
            .as_ref()
            .is_some_and(|variants| variants.mode.is_dark(system_dark))
    }

    /// The look to show now: `resolved` for the variant the theme's mode picks.
    #[must_use]
    pub fn for_scheme(&self, system_dark: bool) -> Self {
        self.resolved(self.is_dark(system_dark))
    }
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
        if let Some(variants) = &self.variants {
            for variant in [&variants.light, &variants.dark] {
                if let Some(background) = &variant.background
                    && let Some(file) = &background.file
                    && !refs.iter().any(|(_, name)| *name == file.as_str())
                {
                    let kind = match background.kind {
                        BackgroundKind::Video => AssetKind::Video,
                        _ => AssetKind::Image,
                    };
                    refs.push((kind, file.as_str()));
                }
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
            theme.palette = palette_from(value)?;
        }
        if let Some(value) = field(root, "gradient") {
            theme.gradient = Some(gradient_from(value)?);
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
            theme.background = Some(background_from(value)?);
        }
        theme.fit = fit_from(root)?;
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
            theme.parts = parts_from(value)?;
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
        if let Some(value) = field(root, "variants") {
            theme.variants = Some(variants_from(value)?);
        }
        if theme.asset_refs().len() > MAX_ASSETS {
            return Err(ThemeError::Invalid("launcher"));
        }
        Ok(theme)
    }

    pub(crate) fn to_value(&self) -> Value {
        let mut root = Map::new();
        if let Some(palette) = palette_value(&self.palette) {
            root.insert("palette".into(), palette);
        }
        if let Some(gradient) = self.gradient {
            root.insert("gradient".into(), gradient_value(gradient));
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
            root.insert("background".into(), background_value(background));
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
        if let Some(components) = parts_value(&self.parts) {
            root.insert("components".into(), components);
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
        if let Some(variants) = &self.variants {
            root.insert("variants".into(), variants_value(variants));
        }
        Value::Object(root)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn theme(launcher: &Value) -> LauncherTheme {
        LauncherTheme::from_value(launcher).unwrap()
    }

    fn variants_theme() -> LauncherTheme {
        theme(&json!({
            "palette": { "bg": "#101010", "text": "#ffffff", "accent": "#0000ff" },
            "dim": 0.2,
            "corner_radius": 6,
            "variants": {
                "mode": "light",
                "light": {
                    "palette": { "bg": "#f0f0f0", "text": "#111111", "picture_text": "#000000" },
                    "background": { "kind": "image", "file": "day.png" },
                    "fit": "contain",
                    "dim": 0.0,
                    "components": { "button": { "text": "#ffffff", "radius": 3 }, "card": { "image": "x.png", "bg": "#ffffff" } }
                },
                "dark": { "palette": { "accent": "#8080ff" } }
            }
        }))
    }

    #[test]
    fn a_light_and_a_dark_variant_override_only_what_they_name() {
        let base = variants_theme();
        let light = base.resolved(false);
        assert!(light.variants.is_none());
        assert_eq!(light.palette.bg, Some(0xf0f0f0));
        assert_eq!(light.palette.text, Some(0x111111));
        assert_eq!(light.palette.picture_text, Some(0));
        // Not overridden: shared with the base.
        assert_eq!(light.palette.accent, Some(0x0000ff));
        assert_eq!(light.corner_radius, Some(6.0));
        assert_eq!(light.fit, Some(BackgroundFit::Contain));
        assert_eq!(light.dim, Some(0.0));
        assert_eq!(
            light.background.as_ref().unwrap().file.as_deref(),
            Some("day.png")
        );
        assert_eq!(light.parts.button.text, Some(0xffffff));
        assert_eq!(light.parts.card.bg, Some(0xffffff));
        // Radii and part pictures cannot be varied.
        assert_eq!(light.parts.button.radius, None);
        assert_eq!(light.parts.card.image, None);
        let dark = base.resolved(true);
        assert_eq!(dark.palette.bg, Some(0x101010));
        assert_eq!(dark.palette.accent, Some(0x8080ff));
        assert_eq!(dark.dim, Some(0.2));
        assert!(dark.background.is_none());
    }

    #[test]
    fn a_diff_laid_over_the_base_gives_the_other_look_again() {
        let full = variants_theme();
        let dark = full.resolved(true);
        let light = full.resolved(false);
        let diff = LauncherVariant::diff(&dark, &light);
        assert_eq!(diff.palette.bg, Some(0xf0f0f0));
        // The dark look has its own accent, so the light diff names its own; what both lack is not written.
        assert_eq!(diff.palette.accent, Some(0x0000ff));
        assert_eq!(diff.palette.surface, None);
        assert_eq!(
            LauncherVariant::diff(&dark, &dark),
            LauncherVariant::default()
        );
        let rebuilt = LauncherTheme {
            variants: Some(LauncherVariants {
                mode: SchemeMode::System,
                light: diff,
                dark: LauncherVariant::default(),
            }),
            ..dark.clone()
        };
        assert_eq!(rebuilt.resolved(false), light);
        assert_eq!(rebuilt.resolved(true), dark);
    }

    #[test]
    fn the_mode_picks_the_variant() {
        let mut base = variants_theme();
        assert!(!base.is_dark(true), "always light");
        base.variants.as_mut().unwrap().mode = SchemeMode::Dark;
        assert!(base.is_dark(false));
        base.variants.as_mut().unwrap().mode = SchemeMode::System;
        assert!(base.is_dark(true) && !base.is_dark(false));
        assert_eq!(base.for_scheme(true), base.resolved(true));
        // A theme without variants has one look.
        let plain = LauncherTheme::default();
        assert!(!plain.is_dark(true));
        assert_eq!(plain.for_scheme(true), plain);
    }

    #[test]
    fn variants_round_trip_and_old_files_and_clients_are_unaffected() {
        let base = variants_theme();
        assert_eq!(LauncherTheme::from_value(&base.to_value()).unwrap(), base);
        // The variant's picture is an asset of the theme.
        assert!(base.asset_refs().iter().any(|(_, name)| *name == "day.png"));
        // No `variants` key is written for a theme without variants.
        let plain = theme(&json!({ "dim": 0.1 }));
        assert!(plain.to_value().get("variants").is_none());
        assert_eq!(plain.variants, None);
        // Bad values are refused.
        for bad in [
            json!({ "variants": { "mode": "auto" } }),
            json!({ "variants": { "light": { "palette": { "bg": "red" } } } }),
            json!({ "variants": { "dark": { "dim": 3 } } }),
            json!({ "variants": 5 }),
        ] {
            assert!(LauncherTheme::from_value(&bad).is_err());
        }
    }
}
