// SPDX-License-Identifier: MIT OR Apache-2.0

//! The values that cross between a mod and the launcher, as plain Rust types. They mirror `wit/*.wit`.

use std::fmt;

/// A colour as `0xRRGGBBAA`. Example: `0xffffffff` is opaque white.
pub type Color = u32;

/// A size in HUD pixels. Example: `Size { width: 80, height: 10 }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Size {
    /// Example: `80`.
    pub width: u32,
    /// Example: `10`.
    pub height: u32,
}

/// A keyboard key (USB HID usage id) or a mouse button. Example: `Button::Key(4)` is A, `Button::Mouse(0)` is left
/// click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    /// A USB HID keyboard usage id (usage page 0x07). Example: `Key(44)` is Space.
    Key(u16),
    /// 0 left, 1 right, 2 middle, 3 and up side buttons. Example: `Mouse(1)`.
    Mouse(u8),
}

impl fmt::Display for Button {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Button::Key(k) => write!(f, "key {k}"),
            Button::Mouse(m) => write!(f, "mouse {m}"),
        }
    }
}

/// Something the launcher tells a mod with [`Mod::on_event`](crate::Mod::on_event). Example: `Event::WorldJoined`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    /// One of the mod's key binds went down. The id is [`Bind::id`]. Needs `input`.
    BindPressed(u32),
    /// One of the mod's key binds went up. Needs `input`.
    BindReleased(u32),
    /// The player pressed a key or mouse button. Needs `input`.
    ButtonPressed(Button),
    /// The player released a key or mouse button. Needs `input`.
    ButtonReleased(Button),
    /// The player resized the mod's HUD area. Needs `hud`.
    AreaResized(Size),
    /// The player joined a world or a server. Every mod gets it.
    WorldJoined,
    /// The player left the world or the server. Every mod gets it.
    WorldLeft,
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Event::BindPressed(id) => write!(f, "bind-pressed {id}"),
            Event::BindReleased(id) => write!(f, "bind-released {id}"),
            Event::ButtonPressed(b) => write!(f, "button-pressed {b}"),
            Event::ButtonReleased(b) => write!(f, "button-released {b}"),
            Event::AreaResized(s) => write!(f, "area-resized {} {}", s.width, s.height),
            Event::WorldJoined => f.write_str("world-joined"),
            Event::WorldLeft => f.write_str("world-left"),
        }
    }
}

/// A key bind a mod added in `init`. The launcher shows it in its settings and sends
/// [`Event::BindPressed`]`(id)` when the player presses it. Example: `Bind { id: 0, name: "toggle", .. }`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Bind {
    /// The id the mod got back, counting from 0.
    pub id: u32,
    /// 1 to 32 characters of `a-z`, `0-9` and `-`. Example: `"toggle"`.
    pub name: String,
    /// 1 to 64 characters, for the settings screen. Example: `"Show or hide"`.
    pub label: String,
    /// The button the mod suggests, if any. Example: `Some(Button::Key(11))`.
    pub default_button: Option<Button>,
}

/// Why `input.register-bind` failed. Mirrors `bind-error` in `wit/input.wit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindError {
    /// The name is not 1 to 32 characters of `a-z`, `0-9` and `-`.
    InvalidName,
    /// The label is empty or longer than 64 characters.
    InvalidLabel,
    /// The mod already has a bind with this name.
    Duplicate,
    /// The mod already has 16 binds.
    TooMany,
    /// Binds can only be added during `init`.
    NotInInit,
}

/// Why `config.set` failed. Mirrors `config-error` in `wit/config.wit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConfigError {
    /// The key is not 1 to 64 characters of `a-z`, `0-9`, `-`, `_` and `.`.
    InvalidKey,
    /// The value is longer than 4096 bytes.
    TooLarge,
    /// The mod already keeps 256 keys or 64 KiB.
    Full,
}

/// Clicks in the last second. Example: `Clicks { left: 9, right: 2 }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Clicks {
    /// Example: `9`.
    pub left: u32,
    /// Example: `2`.
    pub right: u32,
}

/// An armour slot. Example: `ArmorSlot::Head`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArmorSlot {
    Head,
    Chest,
    Legs,
    Feet,
}

/// Durability of an item. Example: `Durability { left: 300, max: 363 }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Durability {
    /// Example: `300`.
    pub left: u32,
    /// Example: `363`.
    pub max: u32,
}

/// One worn armour piece. Example: a diamond helmet in [`ArmorSlot::Head`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ArmorPiece {
    /// Example: `ArmorSlot::Head`.
    pub slot: ArmorSlot,
    /// The namespaced item id. Example: `"minecraft:diamond_helmet"`.
    pub item: String,
    /// `None` for items without durability.
    pub durability: Option<Durability>,
}

/// One active potion effect. Example: Speed II with 600 ticks left.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Effect {
    /// The namespaced effect id. Example: `"minecraft:speed"`.
    pub id: String,
    /// The level as players count it, starting at 1. Example: `2` for Speed II.
    pub level: u8,
    /// Game ticks left; `None` for an effect without an end. Example: `Some(600)`.
    pub ticks_left: Option<u32>,
}

/// A position in blocks. Example: `Vec3 { x: 12.5, y: 64.0, z: -30.25 }`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Where the player looks, in degrees. Yaw from 0 up to 360 (0 south, 90 west); pitch from -90 (up) to 90 (down).
/// Example: `Rotation { yaw: 90.0, pitch: -10.0 }`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rotation {
    pub yaw: f32,
    pub pitch: f32,
}

/// Health in half hearts. Example: `HealthBar { current: 17.5, max: 20.0, absorption: 4.0 }`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HealthBar {
    /// From 0 to `max`. Example: `17.5`.
    pub current: f32,
    /// Example: `20.0`.
    pub max: f32,
    /// The extra (yellow) hearts, in half hearts. Example: `4.0`.
    pub absorption: f32,
}

/// The food bar. Example: `FoodBar { level: 18, saturation: 5.0 }`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FoodBar {
    /// From 0 to 20. Example: `18`.
    pub level: u32,
    /// From 0 to `level`. Example: `5.0`.
    pub saturation: f32,
}

/// Experience. Example: `ExperienceBar { level: 30, progress: 0.5 }`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ExperienceBar {
    /// Example: `30`.
    pub level: u32,
    /// From 0 up to, but not including, 1. Example: `0.5`.
    pub progress: f32,
}

/// A stack of items. Example: `ItemStack { item: "minecraft:bow".into(), count: 1, durability: None }`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ItemStack {
    /// The namespaced item id. Example: `"minecraft:bow"`.
    pub item: String,
    /// From 1. Example: `1`.
    pub count: u32,
    /// `None` for items without durability.
    pub durability: Option<Durability>,
}

/// A permission a mod declares in `manifest.json`. Each unlocks one interface.
/// Example: `Permission::parse("player_state")` is `Some(Permission::PlayerState)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Permission {
    /// `hud`: draw in the mod's own HUD area.
    Hud,
    /// `input`: the player's own keys and mouse, and the mod's own key binds.
    Input,
    /// `player_state`: the player's own FPS, clicks, armour, effects, position, facing, health, food, experience,
    /// held item and item counts.
    PlayerState,
    /// `config`: the mod's own settings.
    Config,
    /// `player_skin_mesh`: build 3D geometry from a player skin's pixels, once per skin.
    PlayerSkinMesh,
    /// `world_map`: read loaded terrain surface/cave columns, world info and waypoints.
    WorldMap,
    /// `world_entities`: read nearby entities for radar overlays.
    WorldEntities,
    /// `camera`: detach and drive the rendered camera without changing player state or packets.
    Camera,
}

impl Permission {
    /// Every permission of `peakstone:mods@1.0.0`, in manifest order.
    pub const ALL: [Permission; 8] = [
        Permission::Hud,
        Permission::Input,
        Permission::PlayerState,
        Permission::Config,
        Permission::PlayerSkinMesh,
        Permission::WorldMap,
        Permission::WorldEntities,
        Permission::Camera,
    ];

    /// The manifest id. Example: `Permission::PlayerState.id()` is `"player_state"`.
    pub fn id(self) -> &'static str {
        match self {
            Permission::Hud => "hud",
            Permission::Input => "input",
            Permission::PlayerState => "player_state",
            Permission::Config => "config",
            Permission::PlayerSkinMesh => "player_skin_mesh",
            Permission::WorldMap => "world_map",
            Permission::WorldEntities => "world_entities",
            Permission::Camera => "camera",
        }
    }

    /// The WIT interface it unlocks. Example: `Permission::PlayerState.interface()` is `"player-state"`.
    pub fn interface(self) -> &'static str {
        match self {
            Permission::Hud => "hud",
            Permission::Input => "input",
            Permission::PlayerState => "player-state",
            Permission::Config => "config",
            Permission::PlayerSkinMesh => "skin-mesh",
            Permission::WorldMap => "world-map",
            Permission::WorldEntities => "world-entities",
            Permission::Camera => "camera",
        }
    }

    /// Reads a manifest id. Example: `Permission::parse("hud")` is `Some(Permission::Hud)`.
    pub fn parse(id: &str) -> Option<Permission> {
        Permission::ALL.into_iter().find(|p| p.id() == id)
    }

    /// The permission behind a WIT interface. Example: `Permission::of_interface("player-state")`.
    pub fn of_interface(interface: &str) -> Option<Permission> {
        Permission::ALL
            .into_iter()
            .find(|p| p.interface() == interface)
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// A part of the player model. Example: `BodyPart::Head`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyPart {
    /// The head (8 x 8 x 8 skin pixels).
    Head,
    /// The body (8 x 12 x 4).
    Body,
    /// The right arm (4 or, slim, 3 x 12 x 4).
    RightArm,
    /// The left arm.
    LeftArm,
    /// The right leg (4 x 12 x 4).
    RightLeg,
    /// The left leg.
    LeftLeg,
}

impl BodyPart {
    /// Every part, in WIT enum order.
    pub const ALL: [BodyPart; 6] = [
        BodyPart::Head,
        BodyPart::Body,
        BodyPart::RightArm,
        BodyPart::LeftArm,
        BodyPart::RightLeg,
        BodyPart::LeftLeg,
    ];
}

/// One box a mod adds to a skin mesh, from `skin-mesh.add-box`.
///
/// Position and size are in sixteenths of a skin pixel, in the part's own model space (the same space as the
/// part's base box; y grows down). `u` and `v` name the skin pixel whose colour the box shows on every face.
/// Example: a 1 x 1 x 0.5 pixel box on the head's front face is
/// `SkinBox { part: BodyPart::Head, x: 0, y: -128, z: -72, width: 16, height: 16, depth: 8, u: 40, v: 8 }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkinBox {
    /// The part the box moves with.
    pub part: BodyPart,
    /// Minimum corner, sixteenths of a pixel.
    pub x: i32,
    /// Minimum corner, sixteenths of a pixel.
    pub y: i32,
    /// Minimum corner, sixteenths of a pixel.
    pub z: i32,
    /// Size, sixteenths of a pixel, at least 1.
    pub width: u32,
    /// Size, sixteenths of a pixel, at least 1.
    pub height: u32,
    /// Size, sixteenths of a pixel, at least 1.
    pub depth: u32,
    /// The skin pixel's column, 0 to 63.
    pub u: u32,
    /// The skin pixel's row, 0 to 63.
    pub v: u32,
}

/// A 64 x 64 player skin, as the host gives it to `build-skin-mesh`. Example: `Skin { slim: false, pixels }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skin {
    /// The slim (3 pixel arm) model.
    pub slim: bool,
    /// 64 x 64 RGBA pixels, row by row: 16 384 bytes.
    pub pixels: Vec<u8>,
}

impl Skin {
    /// Side of a skin in pixels.
    pub const SIZE: usize = 64;
    /// Bytes in [`Skin::pixels`].
    pub const BYTES: usize = Self::SIZE * Self::SIZE * 4;
}

/// An RGBA pixel buffer drawn inside a mod's HUD area via `hud.draw-rgba`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudImage {
    pub x: i32,
    pub y: i32,
    pub dst_width: u32,
    pub dst_height: u32,
    pub tex_width: u32,
    pub tex_height: u32,
    pub radius: u32,
    pub rgba: Vec<u8>,
}

/// Packed terrain column sample returned by `world-map.sample-columns`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ColumnSample {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    /// Bit 0 = loaded, bit 1 = water, bit 2 = lava, bit 3 = foliage, bits 4..7 = light level (0..15).
    pub flags: u8,
    pub height: i16,
    pub water_depth: u8,
    pub biome: u8,
}

impl ColumnSample {
    pub const BYTES: usize = 8;
    pub const FLAG_LOADED: u8 = 1 << 0;
    pub const FLAG_WATER: u8 = 1 << 1;
    pub const FLAG_LAVA: u8 = 1 << 2;
    pub const FLAG_FOLIAGE: u8 = 1 << 3;
    pub const LIGHT_SHIFT: u8 = 4;

    pub fn to_le_bytes(self) -> [u8; Self::BYTES] {
        let [h0, h1] = self.height.to_le_bytes();
        [
            self.r,
            self.g,
            self.b,
            self.flags,
            h0,
            h1,
            self.water_depth,
            self.biome,
        ]
    }
}

/// Basic world metadata returned by `world-map.world-info`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorldInfo {
    /// 0 = Overworld, -1 = Nether, 1 = End.
    pub dimension: i32,
    pub time_of_day: u32,
    pub under_roof: bool,
    pub biome: u8,
    pub biome_name: String,
}

/// A saved waypoint returned by `world-map.waypoints`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaypointInfo {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub color: u32,
    pub enabled: bool,
}

/// Coarse entity category for radar display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RadarEntityKind {
    Player = 0,
    Hostile = 1,
    Passive = 2,
    Neutral = 3,
    Item = 4,
    Other = 5,
}

/// One nearby entity returned by `world-entities.nearby`.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarEntity {
    pub id: i32,
    pub kind: RadarEntityKind,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub name: String,
    pub invisible: bool,
}

/// Movement input axes read by `camera.move-input`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CameraMoveInput {
    pub forward: f32,
    pub right: f32,
    pub up: f32,
    pub sprint: bool,
}

/// Detached camera state set by `camera.set-override`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraOverride {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub capture_input: bool,
}
