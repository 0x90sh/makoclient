//! The F3 debug screen of the 1.21.11 client: a gray translucent line
//! background behind each line, the player state on the left and the block
//! under the crosshair on the right.

use mako_render::{Ui, Weight, rgb, rgba};
use winit::keyboard::KeyCode;

use crate::keybinds::Bind;
use crate::v774_settings::{BindCategory, ModernBind, ModernOptions};

const TEXT_SIZE: f32 = 8.0;
const MARGIN: f32 = 2.0;
const TEXT_COLOR: u32 = 0xe0e0e0;
const BACKGROUND: u32 = 0x505050;
const BACKGROUND_ALPHA: f32 = 0.56;
const TRUE_COLOR: u32 = 0x55ff55;
const FALSE_COLOR: u32 = 0xff5555;
pub const VERSION: &str = "Minecraft 1.21.11 (Mako Client)";
pub const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";

/// The block under the crosshair as the debug screen lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub block: [i32; 3],
    pub state_name: String,
}

pub struct Snapshot {
    pub fps: u32,
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub light: Option<(u8, u8)>,
    pub biome: Option<String>,
    pub chunks: usize,
    pub target: Option<Target>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Lines {
    pub left: Vec<String>,
    pub right: Vec<(String, u32)>,
}

/// Name of the horizontal direction a yaw faces, with the axis it points
/// along (yaw 0 faces south, positive Z).
pub fn facing(yaw: f32) -> &'static str {
    match ((yaw.rem_euclid(360.0) + 45.0) / 90.0) as i32 % 4 {
        0 => "south (Towards positive Z)",
        1 => "west (Towards negative X)",
        2 => "north (Towards negative Z)",
        _ => "east (Towards positive X)",
    }
}

fn wrapped(degrees: f32) -> f32 {
    let wrapped = degrees.rem_euclid(360.0);
    if wrapped >= 180.0 {
        wrapped - 360.0
    } else {
        wrapped
    }
}

pub fn chunk_line(block: [i32; 3]) -> String {
    let [x, y, z] = block;
    format!(
        "Chunk: {} {} {} in {} {} {}",
        x.rem_euclid(16),
        y.rem_euclid(16),
        z.rem_euclid(16),
        x.div_euclid(16),
        y.div_euclid(16),
        z.div_euclid(16)
    )
}

pub fn light_line(sky: u8, block: u8) -> String {
    format!(
        "Client Light: {} ({sky} sky, {block} block)",
        sky.max(block)
    )
}

/// Splits `minecraft:oak_stairs[facing=east,half=bottom]` into the block name
/// and its property pairs.
pub fn split_state(name: &str) -> (&str, Vec<(&str, &str)>) {
    let Some((block, rest)) = name.split_once('[') else {
        return (name, Vec::new());
    };
    let pairs = rest
        .trim_end_matches(']')
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .collect();
    (block, pairs)
}

pub fn build(snapshot: &Snapshot) -> Lines {
    let [x, y, z] = snapshot.position;
    let block = [x, y, z].map(|v| v.floor() as i32);
    let mut left = vec![
        VERSION.to_string(),
        format!("{} fps", snapshot.fps),
        String::new(),
        format!("XYZ: {x:.3} / {y:.3} / {z:.3}"),
        format!("Block: {} {} {}", block[0], block[1], block[2]),
        chunk_line(block),
        format!(
            "Facing: {} ({:.1} / {:.1})",
            facing(snapshot.yaw),
            wrapped(snapshot.yaw),
            snapshot.pitch
        ),
    ];
    if let Some((sky, light)) = snapshot.light {
        left.push(light_line(sky, light));
    }
    if let Some(biome) = &snapshot.biome {
        left.push(format!("Biome: {biome}"));
    }
    left.push(format!("Chunks: {} loaded", snapshot.chunks));
    let mut right = Vec::new();
    if let Some(target) = &snapshot.target {
        let [tx, ty, tz] = target.block;
        let (name, properties) = split_state(&target.state_name);
        right.push((format!("Targeted Block: {tx}, {ty}, {tz}"), TEXT_COLOR));
        right.push((name.to_string(), TEXT_COLOR));
        for (key, value) in properties {
            let color = match value {
                "true" => TRUE_COLOR,
                "false" => FALSE_COLOR,
                _ => TEXT_COLOR,
            };
            right.push((format!("{key}: {value}"), color));
        }
    }
    Lines { left, right }
}

/// Frames per second over the last full second.
#[derive(Debug, Default)]
pub struct FpsCounter {
    frames: u32,
    elapsed: f32,
    shown: u32,
}

impl FpsCounter {
    pub fn advance(&mut self, dt: f32) {
        self.frames += 1;
        self.elapsed += dt;
        if self.elapsed >= 1.0 {
            self.shown = (self.frames as f32 / self.elapsed).round() as u32;
            self.frames = 0;
            self.elapsed = 0.0;
        }
    }

    pub fn fps(&self) -> u32 {
        self.shown
    }
}

/// F3 state: a tap of the Toggle Overlay key shows the screen, a combo with another debug key
/// does not. Both keys are binds (`key.debug.overlay`, `key.debug.modifier`, F3 by default), and
/// every bound debug key is a combo key while the modifier is held.
#[derive(Debug, Default)]
pub struct DebugScreen {
    shown: bool,
    /// The modifier key is held.
    modifier_down: bool,
    /// The overlay key is held.
    overlay_down: bool,
    combo: bool,
    pub frames: FpsCounter,
}

/// Keys that count as combo keys whatever the debug binds say: the vanilla F3 combo keys that
/// have no bind of their own.
fn fixed_combo_key(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::F1
            | KeyCode::F2
            | KeyCode::F5
            | KeyCode::F7
            | KeyCode::F8
            | KeyCode::F9
            | KeyCode::F10
            | KeyCode::F11
            | KeyCode::F12
            | KeyCode::KeyQ
    )
}

fn is_combo_key(code: KeyCode, binds: &ModernOptions) -> bool {
    let key = Bind::Key(code);
    fixed_combo_key(code)
        || ModernBind::ALL.iter().any(|&bind| {
            bind.category() == BindCategory::Debug
                && !matches!(bind, ModernBind::DebugOverlay | ModernBind::DebugModifier)
                && binds.bind(bind) == key
        })
}

impl DebugScreen {
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Feeds a key event. Returns true when the debug screen used the key, so
    /// the game must not act on it (the overlay and modifier keys and the keys of a combo).
    pub fn key(
        &mut self,
        code: KeyCode,
        pressed: bool,
        repeat: bool,
        binds: &ModernOptions,
    ) -> bool {
        let key = Bind::Key(code);
        let is_overlay = binds.bind(ModernBind::DebugOverlay) == key;
        let is_modifier = binds.bind(ModernBind::DebugModifier) == key;
        if is_overlay || is_modifier {
            if repeat {
                return true;
            }
            if pressed {
                self.combo = false;
                self.modifier_down |= is_modifier;
                self.overlay_down |= is_overlay;
            } else {
                if is_overlay && self.overlay_down && !self.combo {
                    self.shown = !self.shown;
                }
                if is_overlay {
                    self.overlay_down = false;
                }
                if is_modifier {
                    self.modifier_down = false;
                }
            }
            return true;
        }
        if self.modifier_down && pressed && is_combo_key(code, binds) {
            self.combo = true;
            return true;
        }
        false
    }

    pub fn release_keys(&mut self) {
        self.modifier_down = false;
        self.overlay_down = false;
        self.combo = false;
    }

    pub fn draw(&self, ui: &mut Ui, snapshot: &Snapshot) {
        let line_step = ui.line_height(TEXT_SIZE) + 1.0;
        let lines = build(snapshot);
        let (width, _) = ui.size();
        for (row, line) in lines.left.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let y = MARGIN + row as f32 * line_step;
            let text_width = ui.text_width(line, TEXT_SIZE, Weight::Regular);
            ui.rect(
                1.0,
                y - 1.0,
                text_width + 2.0,
                line_step,
                rgba(BACKGROUND, BACKGROUND_ALPHA),
                0.0,
            );
            ui.text(MARGIN, y, line, TEXT_SIZE, Weight::Regular, rgb(TEXT_COLOR));
        }
        for (row, (line, color)) in lines.right.iter().enumerate() {
            let y = MARGIN + row as f32 * line_step;
            let text_width = ui.text_width(line, TEXT_SIZE, Weight::Regular);
            let x = width - text_width - MARGIN;
            ui.rect(
                x - 1.0,
                y - 1.0,
                text_width + 2.0,
                line_step,
                rgba(BACKGROUND, BACKGROUND_ALPHA),
                0.0,
            );
            ui.text(x, y, line, TEXT_SIZE, Weight::Regular, rgb(*color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(target: Option<Target>) -> Snapshot {
        Snapshot {
            fps: 144,
            position: [10.5, 64.0, -3.25],
            yaw: 180.0,
            pitch: 12.34,
            light: Some((15, 3)),
            biome: Some("minecraft:plains".into()),
            chunks: 81,
            target,
        }
    }

    #[test]
    fn left_column_lists_the_player_state() {
        let lines = build(&snapshot(None));
        assert_eq!(lines.left[0], "Minecraft 1.21.11 (Mako Client)");
        assert_eq!(lines.left[1], "144 fps");
        assert!(
            lines
                .left
                .contains(&"XYZ: 10.500 / 64.000 / -3.250".to_string())
        );
        assert!(lines.left.contains(&"Block: 10 64 -4".to_string()));
        assert!(lines.left.contains(&"Chunk: 10 0 12 in 0 4 -1".to_string()));
        assert!(
            lines
                .left
                .contains(&"Facing: north (Towards negative Z) (-180.0 / 12.3)".to_string())
        );
        assert!(
            lines
                .left
                .contains(&"Client Light: 15 (15 sky, 3 block)".to_string())
        );
        assert!(lines.left.contains(&"Biome: minecraft:plains".to_string()));
        assert_eq!(lines.left.last().unwrap(), "Chunks: 81 loaded");
        assert!(lines.right.is_empty());
    }

    #[test]
    fn missing_light_and_biome_leave_their_lines_out() {
        let mut snap = snapshot(None);
        snap.light = None;
        snap.biome = None;
        let lines = build(&snap);
        assert!(!lines.left.iter().any(|l| l.starts_with("Client Light")));
        assert!(!lines.left.iter().any(|l| l.starts_with("Biome")));
    }

    #[test]
    fn facing_follows_the_yaw_quadrants() {
        assert!(facing(0.0).starts_with("south"));
        assert!(facing(90.0).starts_with("west"));
        assert!(facing(-180.0).starts_with("north"));
        assert!(facing(-90.0).starts_with("east"));
        assert!(facing(44.0).starts_with("south"));
        assert!(facing(46.0).starts_with("west"));
    }

    #[test]
    fn chunk_line_uses_section_relative_coordinates_below_zero() {
        assert_eq!(chunk_line([-1, -64, -17]), "Chunk: 15 0 15 in -1 -4 -2");
    }

    #[test]
    fn target_lines_show_the_name_and_colored_properties() {
        let target = Target {
            block: [1, 70, -2],
            state_name: "minecraft:oak_stairs[facing=east,waterlogged=false,lit=true]".into(),
        };
        let lines = build(&snapshot(Some(target)));
        let text: Vec<&str> = lines.right.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(
            text,
            [
                "Targeted Block: 1, 70, -2",
                "minecraft:oak_stairs",
                "facing: east",
                "waterlogged: false",
                "lit: true"
            ]
        );
        assert_eq!(lines.right[2].1, TEXT_COLOR);
        assert_eq!(lines.right[3].1, FALSE_COLOR);
        assert_eq!(lines.right[4].1, TRUE_COLOR);
    }

    #[test]
    fn state_names_without_properties_split_cleanly() {
        assert_eq!(split_state("minecraft:stone"), ("minecraft:stone", vec![]));
        assert_eq!(
            split_state("minecraft:lever[face=wall]"),
            ("minecraft:lever", vec![("face", "wall")])
        );
    }

    #[test]
    fn fps_is_averaged_over_a_second() {
        let mut counter = FpsCounter::default();
        for _ in 0..3 {
            counter.advance(0.25);
        }
        assert_eq!(counter.fps(), 0);
        counter.advance(0.25);
        assert_eq!(counter.fps(), 4);
    }

    #[test]
    fn tapping_f3_toggles_the_screen() {
        let mut screen = DebugScreen::default();
        let binds = ModernOptions::default();
        assert!(screen.key(KeyCode::F3, true, false, &binds));
        assert!(!screen.shown());
        assert!(screen.key(KeyCode::F3, false, false, &binds));
        assert!(screen.shown());
        screen.key(KeyCode::F3, true, false, &binds);
        screen.key(KeyCode::F3, false, false, &binds);
        assert!(!screen.shown());
    }

    #[test]
    fn a_combo_swallows_the_key_and_does_not_toggle() {
        let mut screen = DebugScreen::default();
        let binds = ModernOptions::default();
        screen.key(KeyCode::F3, true, false, &binds);
        assert!(screen.key(KeyCode::F2, true, false, &binds));
        assert!(screen.key(KeyCode::F1, true, false, &binds));
        assert!(screen.key(KeyCode::KeyB, true, false, &binds));
        assert!(!screen.key(KeyCode::KeyW, true, false, &binds));
        screen.key(KeyCode::F3, false, false, &binds);
        assert!(!screen.shown());
        assert!(!screen.key(KeyCode::F2, true, false, &binds));
    }

    #[test]
    fn repeats_of_f3_do_not_start_a_new_press() {
        let mut screen = DebugScreen::default();
        let binds = ModernOptions::default();
        screen.key(KeyCode::F3, true, false, &binds);
        screen.key(KeyCode::KeyG, true, false, &binds);
        screen.key(KeyCode::F3, true, true, &binds);
        screen.key(KeyCode::F3, false, false, &binds);
        assert!(!screen.shown());
    }

    #[test]
    fn rebinding_the_overlay_and_modifier_keys_moves_f3() {
        let mut binds = ModernOptions::default();
        binds.set_bind(ModernBind::DebugOverlay, Bind::Key(KeyCode::F9));
        binds.set_bind(ModernBind::DebugModifier, Bind::Key(KeyCode::F8));
        let mut screen = DebugScreen::default();
        // F3 is an ordinary key now.
        assert!(!screen.key(KeyCode::F3, true, false, &binds));
        assert!(!screen.key(KeyCode::F3, false, false, &binds));
        assert!(!screen.shown());
        // F9 taps the screen on and off.
        assert!(screen.key(KeyCode::F9, true, false, &binds));
        assert!(screen.key(KeyCode::F9, false, false, &binds));
        assert!(screen.shown());
        screen.key(KeyCode::F9, true, false, &binds);
        screen.key(KeyCode::F9, false, false, &binds);
        assert!(!screen.shown());
        // F8 is the modifier: a bound debug key is swallowed while it is held, not before.
        assert!(!screen.key(KeyCode::KeyB, true, false, &binds));
        screen.key(KeyCode::F8, true, false, &binds);
        assert!(screen.key(KeyCode::KeyB, true, false, &binds));
        assert!(!screen.key(KeyCode::KeyW, true, false, &binds));
        screen.key(KeyCode::F8, false, false, &binds);
        assert!(!screen.key(KeyCode::KeyB, true, false, &binds));
    }

    #[test]
    fn a_rebound_combo_key_is_the_one_swallowed() {
        let mut binds = ModernOptions::default();
        binds.set_bind(ModernBind::DebugShowHitboxes, Bind::Key(KeyCode::KeyX));
        let mut screen = DebugScreen::default();
        screen.key(KeyCode::F3, true, false, &binds);
        assert!(screen.key(KeyCode::KeyX, true, false, &binds));
        // Hitboxes used to be B; with nothing else on B it is a plain key now.
        assert!(!screen.key(KeyCode::KeyB, true, false, &binds));
        screen.key(KeyCode::F3, false, false, &binds);
        assert!(!screen.shown(), "the combo key cancelled the tap");
    }
}
