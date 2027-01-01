//! The Game Rules screen of Create New World, by the places and presses of the real one
//! (`1.21.11-game-rules`, runs 53168833465 and 53169709778; 427 x 240 as there).
#![allow(clippy::unwrap_used)]

use std::path::Path;

use mako_client_v774::v774_worlds::{WorldAction, WorldScreen};
use mako_integrated_server::GameMode;
use mako_integrated_server::v774::{SavesV774, WorldTypeV774};
use serde_json::{Value, json};
use winit::keyboard::KeyCode;

const SIZE: (f32, f32) = (427.0, 240.0);
const MORE_TAB: (f32, f32) = (337.0, 14.0);
const GAME_TAB: (f32, f32) = (89.0, 14.0);
const MODE: (f32, f32) = (213.0, 86.0);
const GAME_RULES: (f32, f32) = (213.0, 51.0);
/// Done and, on the screen before, Create New World.
const DONE: (f32, f32) = (134.0, 224.0);
const CANCEL: (f32, f32) = (292.0, 224.0);

/// The rows of the list with the headings among them.
const BLOCK_LIMIT: f32 = 18.0;
const KEEP_INVENTORY: f32 = 38.0;
const TICK_SPEED: f32 = 62.0;
/// The last row can be scrolled this far up and not further.
const MOST: f32 = 1390.0;

/// What a row starts with.
const OFF: u8 = 0;
const ON: u8 = 1;
const NUMBER: u8 = 2;

/// The list from top to bottom; headings have no name. Read off the tooltips of the real screen
/// (scene `08_names`).
const ROWS: [(&str, u8); 65] = [
    ("", 0),
    ("command_block_output", ON),
    ("log_admin_commands", ON),
    ("send_command_feedback", ON),
    ("show_advancement_messages", ON),
    ("show_death_messages", ON),
    ("", 0),
    ("block_drops", ON),
    ("block_explosion_drop_decay", ON),
    ("entity_drops", ON),
    ("mob_drops", ON),
    ("mob_explosion_drop_decay", ON),
    ("projectiles_can_break_blocks", ON),
    ("tnt_explosion_drop_decay", OFF),
    ("", 0),
    ("allow_entering_nether_using_portals", ON),
    ("command_blocks_work", ON),
    ("global_sound_events", ON),
    ("max_block_modifications", NUMBER),
    ("max_command_forks", NUMBER),
    ("max_command_sequence_length", NUMBER),
    ("reduced_debug_info", OFF),
    ("spawner_blocks_work", ON),
    ("tnt_explodes", ON),
    ("", 0),
    ("forgive_dead_players", ON),
    ("max_entity_cramming", NUMBER),
    ("mob_griefing", ON),
    ("raids", ON),
    ("universal_anger", OFF),
    ("", 0),
    ("drowning_damage", ON),
    ("elytra_movement_check", ON),
    ("ender_pearls_vanish_on_death", ON),
    ("fall_damage", ON),
    ("fire_damage", ON),
    ("freeze_damage", ON),
    ("immediate_respawn", OFF),
    ("keep_inventory", OFF),
    ("limited_crafting", OFF),
    ("locator_bar", ON),
    ("natural_health_regeneration", ON),
    ("player_movement_check", ON),
    ("players_nether_portal_creative_delay", NUMBER),
    ("players_nether_portal_default_delay", NUMBER),
    ("players_sleeping_percentage", NUMBER),
    ("pvp", ON),
    ("respawn_radius", NUMBER),
    ("spectators_generate_chunks", ON),
    ("", 0),
    ("spawn_mobs", ON),
    ("spawn_monsters", ON),
    ("spawn_patrols", ON),
    ("spawn_phantoms", ON),
    ("spawn_wandering_traders", ON),
    ("spawn_wardens", ON),
    ("", 0),
    ("advance_time", ON),
    ("advance_weather", ON),
    ("fire_spread_radius_around_player", NUMBER),
    ("lava_source_conversion", OFF),
    ("max_snow_accumulation_height", NUMBER),
    ("random_tick_speed", NUMBER),
    ("spread_vines", ON),
    ("water_source_conversion", ON),
];

struct Screen {
    dir: tempfile::TempDir,
    screen: WorldScreen,
}

fn saves(dir: &Path) -> SavesV774 {
    SavesV774::new(Some(dir.join("saves")))
}

impl Screen {
    /// Without a world the screen begins with Create New World.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let screen = WorldScreen::new(saves(dir.path()));
        Self { dir, screen }
    }

    fn press(&mut self, at: (f32, f32)) -> WorldAction {
        let action = self.screen.press(at, SIZE);
        self.screen.release();
        action
    }

    fn open_rules(&mut self) {
        self.press(MORE_TAB);
        self.press(GAME_RULES);
    }

    /// Clicks the button or the box of a row, after the list was scrolled there: 12 a notch.
    fn press_row(&mut self, row: f32) {
        self.screen.scroll(1000.0, SIZE.1);
        let notches = (row * 2.0 - 4.0).max(0.0);
        self.screen.scroll(-notches, SIZE.1);
        let scrolled = (notches * 12.0).min(MOST);
        self.press((298.0, 37.0 + 24.0 * row - scrolled + 10.0));
    }

    /// Clears the box that has the keyboard and types into it.
    fn write(&mut self, text: &str) {
        self.screen.key(KeyCode::End, None, SIZE.1);
        for _ in 0..12 {
            self.screen.key(KeyCode::Backspace, None, SIZE.1);
        }
        for letter in text.chars() {
            let typed = letter.to_string();
            self.screen.key(KeyCode::Digit0, Some(&typed), SIZE.1);
        }
    }

    /// Creates the world; the rules in its file that are not as in a new world.
    fn create(&mut self) -> Value {
        let action = self.press(DONE);
        let WorldAction::Play(folder) = action else {
            panic!("no world was made: {action:?}");
        };
        let dir = saves(self.dir.path()).dir(&folder).unwrap();
        let meta = std::fs::read(dir.join("world.json")).unwrap();
        let mut meta: Value = serde_json::from_slice(&meta).unwrap();
        meta["rules"].take()
    }
}

#[test]
fn chosen_rules_go_into_the_new_world() {
    let mut screen = Screen::new();
    screen.open_rules();
    screen.press_row(KEEP_INVENTORY);
    screen.press_row(TICK_SPEED);
    screen.write("7");
    screen.press(DONE);
    // The game mode changed afterwards leaves them alone.
    screen.press(GAME_TAB);
    screen.press(MODE);
    let rules = json!({"keep_inventory": true, "random_tick_speed": 7});
    assert_eq!(screen.create(), rules);
}

#[test]
fn done_keeps_what_was_edited_and_cancel_and_escape_do_not() {
    let mut screen = Screen::new();
    screen.open_rules();
    screen.press_row(BLOCK_LIMIT);
    screen.write("40");
    screen.press(DONE);

    screen.press(GAME_RULES);
    screen.press_row(KEEP_INVENTORY);
    screen.press(CANCEL);

    screen.press(GAME_RULES);
    screen.press_row(BLOCK_LIMIT);
    screen.write("60");
    screen.screen.key(KeyCode::Escape, None, SIZE.1);
    assert_eq!(screen.create(), json!({"max_block_modifications": 40}));
}

#[test]
fn every_row_is_the_rule_of_the_real_screen() {
    for (row, (name, start)) in ROWS.into_iter().enumerate() {
        let mut screen = Screen::new();
        screen.open_rules();
        screen.press_row(row as f32);
        if start == NUMBER {
            screen.write("7");
        }
        screen.press(DONE);
        let chosen = match start {
            _ if name.is_empty() => Value::Null,
            NUMBER => json!({name: 7}),
            _ => json!({name: start == OFF}),
        };
        assert_eq!(screen.create(), chosen, "row {row}, {name:?}");
    }
}

/// Recorded: these make Done grey, "007" and 2147483647 do not.
#[test]
fn a_number_that_is_none_keeps_the_screen_open() {
    for wrong in ["0", "", "x", "-5", "1.5", "+5", "2147483648"] {
        let mut screen = Screen::new();
        screen.open_rules();
        screen.press_row(BLOCK_LIMIT);
        screen.write(wrong);
        assert_eq!(screen.press(DONE), WorldAction::None, "{wrong:?}");
        // Still there, so another number can be written and Done pressed.
        screen.write("007");
        screen.press(DONE);
        let rules = json!({"max_block_modifications": 7});
        assert_eq!(screen.create(), rules, "{wrong:?}");
    }
}

#[test]
fn enter_changes_no_world_while_the_rules_are_open() {
    let mut screen = Screen::new();
    screen.open_rules();
    screen.press_row(KEEP_INVENTORY);
    let action = screen.screen.key(KeyCode::Enter, None, SIZE.1);
    assert_eq!(action, WorldAction::None);
    assert!(saves(screen.dir.path()).list().is_empty());
}

#[test]
fn re_create_takes_the_rules_over() {
    let mut screen = Screen::new();
    let (folder, _) = saves(screen.dir.path())
        .create("Old", 7, GameMode::Survival, WorldTypeV774::Flat, 1)
        .unwrap();
    let path = saves(screen.dir.path())
        .dir(&folder)
        .unwrap()
        .join("world.json");
    let mut meta: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    meta["rules"] = json!({"random_tick_speed": 7, "send_command_feedback": false});
    std::fs::write(&path, serde_json::to_vec(&meta).unwrap()).unwrap();

    screen.screen = WorldScreen::new(saves(screen.dir.path()));
    screen.screen.key(KeyCode::ArrowDown, None, SIZE.1);
    screen.press((252.0, 222.0));
    assert_eq!(screen.create(), meta["rules"]);
}
