// SPDX-License-Identifier: MIT OR Apache-2.0

//! The trait a launcher implements to give mods real drawing, input, player state and settings.

use crate::types::{
    ArmorPiece, Bind, Button, CameraMoveInput, CameraOverride, Clicks, Color, ColumnSample, Effect,
    ExperienceBar, FoodBar, HealthBar, HudImage, ItemStack, RadarEntity, Rotation, Size, Vec3,
    WaypointInfo, WorldInfo,
};

/// What a launcher provides to one mod. Make one value per loaded mod, so each mod has its own HUD area and its own
/// settings.
///
/// The library calls these methods only for permissions the mod declared, and only with values the standard allows:
/// draw calls only during `render`, at most 1000 per frame, text cut to 256 characters, rectangles already clipped
/// to the area, config keys already checked. The launcher does the game side: drawing, reading state, saving.
///
/// ```
/// use peakstone_host::{
///     ArmorPiece, Bind, Button, Clicks, Color, Effect, ExperienceBar, FoodBar, HealthBar, Host, ItemStack,
///     Rotation, Size, Vec3,
/// };
///
/// /// A host that draws nothing and reports an empty world. Useful as a start for tests.
/// #[derive(Default)]
/// struct Headless {
///     settings: std::collections::BTreeMap<String, String>,
/// }
///
/// impl Host for Headless {
///     fn area(&mut self) -> Size { Size { width: 80, height: 10 } }
///     fn request_size(&mut self, _size: Size) {}
///     fn fill_rect(&mut self, _x: i32, _y: i32, _w: u32, _h: u32, _color: Color) {}
///     fn draw_text(&mut self, _text: &str, _x: i32, _y: i32, _color: Color, _shadow: bool) {}
///     fn text_width(&mut self, text: &str) -> u32 { 6 * text.chars().count() as u32 }
///     fn line_height(&mut self) -> u32 { 9 }
///     fn draw_item(&mut self, _item: &str, _x: i32, _y: i32) {}
///     fn is_down(&mut self, _button: Button) -> bool { false }
///     fn text_field_focused(&mut self) -> bool { false }
///     fn bind_registered(&mut self, _bind: &Bind) {}
///     fn fps(&mut self) -> u32 { 60 }
///     fn cps(&mut self) -> Clicks { Clicks::default() }
///     fn armor(&mut self) -> Vec<ArmorPiece> { Vec::new() }
///     fn effects(&mut self) -> Vec<Effect> { Vec::new() }
///     fn position(&mut self) -> Option<Vec3> { None }
///     fn facing(&mut self) -> Option<Rotation> { None }
///     fn health(&mut self) -> Option<HealthBar> { None }
///     fn food(&mut self) -> Option<FoodBar> { None }
///     fn experience(&mut self) -> Option<ExperienceBar> { None }
///     fn held_item(&mut self) -> Option<ItemStack> { None }
///     fn item_count(&mut self, _item: &str) -> u32 { 0 }
///     fn config_get(&mut self, key: &str) -> Option<String> { self.settings.get(key).cloned() }
///     fn config_set(&mut self, key: &str, value: &str) { self.settings.insert(key.into(), value.into()); }
///     fn config_remove(&mut self, key: &str) { self.settings.remove(key); }
///     fn config_keys(&mut self) -> Vec<String> { self.settings.keys().cloned().collect() }
/// }
/// ```
pub trait Host {
    // hud

    /// The current size of the mod's HUD area. Example: `Size { width: 80, height: 10 }`.
    fn area(&mut self) -> Size;

    /// The mod asks for a new area size. Clamp it as you like; `area` then returns the size you chose.
    fn request_size(&mut self, size: Size);

    /// Fill a rectangle, in area pixels. The library has already clipped it to the area and dropped empty ones.
    fn fill_rect(&mut self, x: i32, y: i32, width: u32, height: u32, color: Color);

    /// Draw one line of text at most 256 characters long. It may reach past the area's edge: clip it (a scissor).
    fn draw_text(&mut self, text: &str, x: i32, y: i32, color: Color, shadow: bool);

    /// The width of one line of text in HUD pixels, the same width `draw_text` uses.
    fn text_width(&mut self, text: &str) -> u32;

    /// The height of one line of text in HUD pixels. Example: `9`.
    fn line_height(&mut self) -> u32;

    /// Draw a 16 x 16 item icon by its namespaced id. Ignore ids you do not know. Clip it to the area.
    fn draw_item(&mut self, item: &str, x: i32, y: i32);

    // input

    /// Is this button held right now? Not called while [`Host::text_field_focused`] is true.
    fn is_down(&mut self, button: Button) -> bool;

    /// Is a text field focused (chat, a sign, a book, a server's login prompt)? While it is, the library reports
    /// every button as up and drops button and bind events, so a mod cannot read what the player types.
    fn text_field_focused(&mut self) -> bool;

    /// The mod added a key bind during `init`. Show it in your settings; send [`crate::Event::BindPressed`] with
    /// its id when the player presses it.
    fn bind_registered(&mut self, bind: &Bind);

    // player_state: the player's own state only.

    /// Frames per second. Example: `144`.
    fn fps(&mut self) -> u32;

    /// Clicks in the last second.
    fn cps(&mut self) -> Clicks;

    /// Worn armour, head first. Empty outside a world.
    fn armor(&mut self) -> Vec<ArmorPiece>;

    /// Active potion effects. Empty outside a world.
    fn effects(&mut self) -> Vec<Effect>;

    /// The player's feet. Return `None` outside a world and when the game hides coordinates (reduced debug info).
    fn position(&mut self) -> Option<Vec3>;

    /// Where the player looks. `None` outside a world.
    fn facing(&mut self) -> Option<Rotation>;

    /// Health and extra hearts, in half hearts. `None` outside a world.
    fn health(&mut self) -> Option<HealthBar>;

    /// The food bar. `None` outside a world.
    fn food(&mut self) -> Option<FoodBar>;

    /// Experience level and bar. `None` outside a world.
    fn experience(&mut self) -> Option<ExperienceBar>;

    /// The item in the main hand. `None` for an empty hand and outside a world.
    fn held_item(&mut self) -> Option<ItemStack>;

    /// How many of `item` (a namespaced id, at most 256 characters) the player carries: hotbar, main inventory and
    /// off hand, not armour; every variant counts. 0 for ids you do not know and outside a world.
    fn item_count(&mut self, item: &str) -> u32;

    // config: this mod's own settings, kept between game sessions.

    /// Read a value.
    fn config_get(&mut self, key: &str) -> Option<String>;

    /// Store a value and save it soon; there is no unload call. The library has checked the key, the value size
    /// and the mod's totals.
    fn config_set(&mut self, key: &str, value: &str);

    /// Delete a value. A missing key does nothing.
    fn config_remove(&mut self, key: &str);

    /// Every stored key, in any order (the library sorts them).
    fn config_keys(&mut self) -> Vec<String>;

    // Optional extensions for hud.draw-rgba, world_map, world_entities and camera.

    /// Draw a mod-provided RGBA texture inside the HUD area, clipped to the area.
    fn draw_rgba(&mut self, _image: HudImage) {}

    /// Monotonically changing non-zero revision for a loaded chunk column, or 0 if unloaded.
    fn chunk_revision(&mut self, _cx: i32, _cz: i32) -> u32 {
        0
    }

    /// Sample a grid of `width * height` columns starting at `(origin_x, origin_z)` into `out`.
    fn sample_columns(
        &mut self,
        _origin_x: i32,
        _origin_z: i32,
        _width: u32,
        _height: u32,
        _cave_y: Option<i32>,
        _out: &mut [ColumnSample],
    ) -> bool {
        false
    }

    /// Current dimension, time of day, roof check and biome under the player.
    fn world_info(&mut self) -> WorldInfo {
        WorldInfo::default()
    }

    /// Player-configured waypoints for the current server and world.
    fn waypoints(&mut self) -> Vec<WaypointInfo> {
        Vec::new()
    }

    /// Nearby entities within `max_distance` blocks, excluding the local player.
    fn nearby_entities(&mut self, _max_distance: f32) -> Vec<RadarEntity> {
        Vec::new()
    }

    /// Accumulated look delta in degrees `(dyaw, dpitch)` since the previous read.
    fn camera_mouse_delta(&mut self) -> (f32, f32) {
        (0.0, 0.0)
    }

    /// Accumulated scroll notches since the previous read.
    fn camera_scroll_delta(&mut self) -> f32 {
        0.0
    }

    /// Current movement input axes for camera flight.
    fn camera_move_input(&mut self) -> CameraMoveInput {
        CameraMoveInput::default()
    }

    /// Detach or update the rendered camera.
    fn camera_set_override(&mut self, _override_cam: CameraOverride) {}

    /// Return the camera to the player.
    fn camera_clear_override(&mut self) {}
}
