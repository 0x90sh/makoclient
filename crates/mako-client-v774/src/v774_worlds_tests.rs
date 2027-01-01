//! Plays the keys and clicks of `1.21.11-worlds-keys` (oracle run 53165702962) on our world screens
//! and compares them with the real client's.

use std::path::Path;

use serde_json::Value;

use super::*;
use crate::v774_edit::{clipboard, set_clipboard};

const WINDOW: (u32, u32) = (854, 480);
const SIZE: (f32, f32) = (427.0, 240.0);

fn read(kind: &str, scene: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mako-difftest")
        .join(kind)
        .join("1.21.11-worlds-keys")
        .join(scene)
        .with_extension("json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn key_of(code: i64) -> KeyCode {
    match code {
        32 => KeyCode::Space,
        65 => KeyCode::KeyA,
        67 => KeyCode::KeyC,
        86 => KeyCode::KeyV,
        88 => KeyCode::KeyX,
        256 => KeyCode::Escape,
        257 => KeyCode::Enter,
        258 => KeyCode::Tab,
        259 => KeyCode::Backspace,
        261 => KeyCode::Delete,
        262 => KeyCode::ArrowRight,
        263 => KeyCode::ArrowLeft,
        264 => KeyCode::ArrowDown,
        265 => KeyCode::ArrowUp,
        268 => KeyCode::Home,
        269 => KeyCode::End,
        _ => panic!("key {code}"),
    }
}

/// The world list with the saved worlds of a scene.
fn open(dir: &Path, worlds: &Value) -> WorldScreen {
    let root = dir.join("saves-1.21.11");
    let saves = SavesV774::new(Some(root.clone()));
    for world in worlds.as_array().unwrap() {
        let mode = match world["mode"].as_i64() {
            Some(1) => GameMode::Creative,
            _ => GameMode::Survival,
        };
        let name = world["name"].as_str().unwrap();
        let played = world["played"].as_i64().unwrap();
        let (folder, _) = saves
            .create(name, 1, mode, WorldTypeV774::Flat, played)
            .unwrap();
        let wanted = world["folder"].as_str().unwrap();
        std::fs::rename(root.join(folder), root.join(wanted)).unwrap();
    }
    WorldScreen::new(saves)
}

/// Does what the scene does in one of its events.
fn act(screen: &mut WorldScreen, ui: &Value) {
    let held = |name: &str| ui[name].as_bool().unwrap_or(false);
    let mods = Mods {
        ctrl: held("ctrl"),
        shift: held("shift"),
    };
    if let Some(text) = ui["clipboard"].as_str() {
        set_clipboard(text);
    } else if let Some(text) = ui["text"].as_str() {
        for letter in text.chars() {
            let letter = letter.to_string();
            let code = match letter.as_str() {
                " " => KeyCode::Space,
                _ => KeyCode::KeyQ,
            };
            screen.key(code, Some(&letter), mods, SIZE);
        }
    } else if let Some(code) = ui["key"].as_i64().or(ui["press"][0].as_i64()) {
        screen.key(key_of(code), None, mods, SIZE);
    } else if ui["mouse"] == "press" {
        let x = SIZE.0 / 2.0 + ui["x"].as_f64().unwrap() as f32;
        screen.press((x, ui["y"].as_f64().unwrap() as f32), SIZE);
    }
}

/// Every difference in the text box of the page and on the clipboard until this tick.
fn typed_differently(scene: &str, until: i64) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let (scenario, trace) = (read("scenarios", scene), read("traces", scene));
    let events = scenario["events"].as_array().unwrap();
    let mut screen = open(dir.path(), &events[0]["ui"]["worlds"]);
    let mut differences = Vec::new();
    let mut events = events[1..].iter().peekable();
    let (mut shown, mut copied) = (None, None::<String>);
    let mut ticks = trace["ticks"].as_array().unwrap().iter().peekable();
    for tick in 0..until {
        let mut done = Value::Null;
        while let Some(event) = events.next_if(|event| event["tick"] == tick) {
            act(&mut screen, &event["ui"]);
            done = event["ui"].clone();
        }
        while let Some(real) = ticks.next_if(|real| real["tick"].as_i64() <= Some(tick)) {
            if let Some(widgets) = real["widgets"].as_array() {
                let field = widgets.iter().find(|widget| widget["value"].is_string());
                shown = field.map(|field| {
                    let caret = field["caret"].as_u64().unwrap() as usize;
                    (field["value"].as_str().unwrap().to_owned(), caret)
                });
            }
            if let Some(text) = real["clipboard"].as_str() {
                copied = Some(text.to_owned());
            }
        }
        if done.is_null() {
            continue;
        }
        let ours = screen.typed();
        if ours != shown {
            differences.push(format!("{tick} {done}: {ours:?}, real {shown:?}"));
        }
        if let Some(text) = done["clipboard"].as_str() {
            copied = Some(text.to_owned());
        }
        let ours = clipboard();
        if copied.as_ref().is_some_and(|copied| *copied != ours) {
            differences.push(format!("{tick} {done}: copied {ours:?}, real {copied:?}"));
        }
    }
    assert!(
        events
            .peek()
            .is_none_or(|event| event["tick"].as_i64() >= Some(until))
    );
    differences
}

fn types_like_the_real_client(scene: &str, until: i64) {
    let differences = typed_differently(scene, until);
    let count = differences.len();
    assert!(
        differences.is_empty(),
        "{count}:\n{}",
        differences.join("\n")
    );
}

#[test]
fn the_name_of_a_new_world_is_typed_like_in_the_real_client() {
    types_like_the_real_client("a1_name", 270);
}

/// Until the clicks into the text, which need its letters' widths.
#[test]
fn a_seed_is_typed_and_pasted_like_in_the_real_client() {
    types_like_the_real_client("a2_seed", 267);
}

#[test]
fn a_world_is_renamed_like_in_the_real_client() {
    types_like_the_real_client("a3_edit", 232);
}

#[test]
fn the_world_list_is_searched_like_in_the_real_client() {
    types_like_the_real_client("a4_search", 200);
}

/// `a2_seed`, its `40_click_in`: 16 pixels into "one two three" is past the middle of the third
/// letter, and the cursor goes before it.
#[test]
fn a_click_into_the_seed_puts_the_cursor_before_the_letter_under_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    let tab = tab_rect(SIZE.0, 1);
    screen.press((tab.x + 5.0, tab.y + 5.0), SIZE);
    let field = seed_field(SIZE);
    let y = field.y + 10.0;
    screen.press((field.x + field.w / 2.0, y), SIZE);
    screen.key(KeyCode::KeyQ, Some("one two three"), Mods::default(), SIZE);
    let mut ui = Ui::new();
    ui.begin(WINDOW.0, WINDOW.1, 2.0);
    let textures = ContainerTextures::empty();
    screen.draw(&mut ui, (0.0, 0.0), &Lang::new(), &textures, false);
    let mut width = |text: &str| ui.text_width(text, TEXT_SIZE, Weight::Regular);
    let x = field.x + 4.0 + width("on") + width("e") * 4.0 / 6.0;
    screen.press((x, y), SIZE);
    assert_eq!(screen.typed(), Some(("one two three".into(), 2)));
}

/// `a2_seed`, its `41_click_on` to `44_beside_typed`, with each spot as its letter and how far into it.
#[test]
fn shift_and_a_click_or_dragging_selects_like_in_the_real_client() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    click_tab(&mut screen, 1);
    let field = seed_field(SIZE);
    let y = field.y + 10.0;
    screen.press((field.x + field.w / 2.0, y), SIZE);
    screen.key(KeyCode::KeyQ, Some("one two three"), Mods::default(), SIZE);
    let mut ui = Ui::new();
    ui.begin(WINDOW.0, WINDOW.1, 2.0);
    let textures = ContainerTextures::empty();
    screen.draw(&mut ui, (0.0, 0.0), &Lang::new(), &textures, false);
    let mut spot = |letter: usize, into: f32| {
        let size = crate::v774_containers::TEXT_SIZE;
        let mut width = |text: &str| ui.text_width(text, size, Weight::Regular);
        let text = "one two three";
        let before: f32 = text[..letter]
            .chars()
            .map(|c| width(c.encode_utf8(&mut [0; 4])))
            .sum();
        (
            field.x + 4.0 + before + width(&text[letter..=letter]) * into,
            y,
        )
    };
    let typed = |screen: &WorldScreen, cursor| {
        assert_eq!(screen.typed(), Some(("one two three".into(), cursor)));
    };
    screen.press(spot(2, 4.0 / 6.0), SIZE);
    screen.release();
    assert!(screen.point_at(spot(6, 2.0 / 6.0), SIZE, true));
    typed(&screen, 6);
    screen.press(spot(1, 0.1), SIZE);
    typed(&screen, 1);
    screen.drag(spot(5, 3.0 / 6.0), SIZE);
    typed(&screen, 5);
    screen.release();
    screen.drag(spot(9, 0.5), SIZE);
    typed(&screen, 5);
    screen.press((SIZE.0 / 2.0 + 200.0, 140.0), SIZE);
    screen.key(KeyCode::KeyQ, Some("W"), Mods::default(), SIZE);
    assert_eq!(screen.typed(), Some(("oWwo three".into(), 2)));
}

const PLAIN: Mods = Mods {
    ctrl: false,
    shift: false,
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
};
const SHIFT: Mods = Mods {
    ctrl: false,
    shift: true,
};

/// Two worlds, the second one picked by the mouse.
fn two_worlds(dir: &Path) -> WorldScreen {
    let worlds = serde_json::json!([
        {"folder": "mako-alpha", "name": "Mako Alpha", "played": 1766000000000_i64, "mode": 0},
        {"folder": "mako-beta", "name": "Mako Beta", "played": 1765913600000_i64, "mode": 1},
    ]);
    let mut screen = open(dir, &worlds);
    let row = screen.entry_rect(SIZE.0, 1);
    screen.press((row.x + 100.0, row.y + 5.0), SIZE);
    screen
}

fn click(screen: &mut WorldScreen, button: Button) -> WorldAction {
    let places = screen.buttons(SIZE);
    let (_, rect) = places.iter().find(|(b, _)| *b == button).unwrap();
    screen.press((rect.x + 5.0, rect.y + 5.0), SIZE)
}

fn click_tab(screen: &mut WorldScreen, index: usize) {
    let rect = tab_rect(SIZE.0, index);
    screen.press((rect.x + 5.0, rect.y + 5.0), SIZE);
}

fn key(screen: &mut WorldScreen, code: KeyCode) -> WorldAction {
    screen.key(code, None, PLAIN, SIZE)
}

/// Presses every key and compares where the keyboard is after it.
fn walk(screen: &mut WorldScreen, mods: Mods, way: &[(KeyCode, &str)]) {
    let ours: Vec<String> = way
        .iter()
        .map(|(code, _)| {
            screen.key(*code, None, mods, SIZE);
            screen.focused()
        })
        .collect();
    let real: Vec<&str> = way.iter().map(|(_, real)| *real).collect();
    assert_eq!(ours, real);
}

fn tab_shown(screen: &WorldScreen) -> Tab {
    let Page::Create(draft) = &screen.page else {
        panic!("not the create screen: {:?}", screen.page);
    };
    draft.tab
}

/// `b1_game`, `b2_world` and `b3_more`. What we cannot do yet is grey here and left out.
#[test]
fn tab_walks_the_create_screen() {
    use KeyCode::Tab as T;
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    assert_eq!(screen.focused(), "box");
    let game = [
        "Mode",
        "Difficulty",
        "Commands",
        "Confirm",
        "Cancel",
        "tabs",
    ];
    walk(&mut screen, PLAIN, &game.map(|spot| (T, spot)));
    walk(
        &mut screen,
        PLAIN,
        &[(T, "box"), (T, "Mode"), (T, "Difficulty")],
    );
    walk(&mut screen, SHIFT, &[(T, "Mode"), (T, "box"), (T, "tabs")]);
    walk(&mut screen, PLAIN, &[(T, "box")]);
    click_tab(&mut screen, 1);
    assert_eq!(screen.focused(), "none");
    let world = ["tabs", "Type", "box", "Confirm", "Cancel", "tabs", "Type"];
    walk(&mut screen, PLAIN, &world.map(|spot| (T, spot)));
    click_tab(&mut screen, 2);
    assert_eq!(screen.focused(), "none");
    walk(
        &mut screen,
        PLAIN,
        &["tabs", "Confirm", "Cancel", "tabs"].map(|spot| (T, spot)),
    );
}

/// `b1_game` and `b2_world`.
#[test]
fn the_arrows_walk_the_create_screen_and_turn_its_tabs() {
    use KeyCode::{ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U};
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    let down = ["Mode", "Difficulty", "Commands", "Confirm", "Confirm"];
    walk(&mut screen, PLAIN, &down.map(|spot| (D, spot)));
    walk(&mut screen, PLAIN, &[(R, "Cancel"), (L, "Confirm")]);
    let up = ["Commands", "Difficulty", "Mode", "box", "tabs", "tabs"];
    walk(&mut screen, PLAIN, &up.map(|spot| (U, spot)));
    let turned = [R, R, R, L, L].map(|code| {
        key(&mut screen, code);
        (tab_shown(&screen), screen.focused())
    });
    let real = [Tab::World, Tab::More, Tab::More, Tab::World, Tab::Game];
    assert_eq!(turned, real.map(|tab| (tab, "tabs".to_owned())));
    click_tab(&mut screen, 1);
    let field = seed_field(SIZE);
    screen.press((field.x + 50.0, field.y + 5.0), SIZE);
    walk(&mut screen, PLAIN, &[(U, "Type"), (U, "tabs")]);
}

/// `b4_switch`.
#[test]
fn ctrl_with_tab_or_a_number_turns_the_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    let back = Mods {
        ctrl: true,
        shift: true,
    };
    let steps = [
        (KeyCode::Digit1, CTRL, Tab::Game, "box"),
        (KeyCode::Tab, CTRL, Tab::World, "none"),
        (KeyCode::Tab, CTRL, Tab::More, "none"),
        (KeyCode::Tab, CTRL, Tab::Game, "none"),
        (KeyCode::Tab, back, Tab::More, "none"),
        (KeyCode::Digit1, CTRL, Tab::Game, "none"),
        (KeyCode::Digit2, CTRL, Tab::World, "none"),
        (KeyCode::Digit3, CTRL, Tab::More, "none"),
        (KeyCode::Digit4, CTRL, Tab::More, "none"),
    ];
    for (code, mods, tab, focus) in steps {
        screen.key(code, None, mods, SIZE);
        let ours = (tab_shown(&screen), screen.focused());
        assert_eq!(ours, (tab, focus.to_owned()), "{code:?} {mods:?}");
    }
}

/// `b4_switch`, and `b6_delete` for the Enter on a button that is not Create New World.
#[test]
fn enter_and_space_press_the_button_the_keyboard_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    click(&mut screen, Button::Create);
    click(&mut screen, Button::Mode);
    let keys = [
        KeyCode::Enter,
        KeyCode::Space,
        KeyCode::Tab,
        KeyCode::Enter,
        KeyCode::Space,
        KeyCode::Tab,
        KeyCode::Enter,
    ];
    let ours = keys.map(|code| {
        assert_eq!(key(&mut screen, code), WorldAction::None, "{code:?}");
        let Page::Create(draft) = &screen.page else {
            panic!("{:?}", screen.page);
        };
        (draft.mode, draft.difficulty, draft.allows_commands())
    });
    let real = [
        (Mode::Creative, 2, true),
        (Mode::Survival, 2, false),
        (Mode::Survival, 2, false),
        (Mode::Survival, 3, false),
        (Mode::Survival, 0, false),
        (Mode::Survival, 0, false),
        (Mode::Survival, 0, true),
    ];
    assert_eq!(ours, real);
    walk(
        &mut screen,
        PLAIN,
        &[(KeyCode::Tab, "Confirm"), (KeyCode::Tab, "Cancel")],
    );
    assert_eq!(key(&mut screen, KeyCode::Enter), WorldAction::None);
    assert_eq!(screen.page, Page::List);
    assert_eq!(screen.saves.list().len(), 2, "no world was made");
}

/// `b5_edit`: Save and Cancel are 98 wide, which also decides where Down leads.
#[test]
fn the_keys_walk_the_edit_screen() {
    use KeyCode::{ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U, Tab as T};
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    click(&mut screen, Button::Edit);
    let places = screen.buttons(SIZE);
    let width = |button| places.iter().find(|(b, _)| *b == button).unwrap().1.w;
    assert_eq!([Button::Save, Button::Cancel].map(width), [98.0, 98.0]);
    let tab = ["Folder", "Backup", "BackupsFolder", "Save", "Cancel", "box"];
    walk(&mut screen, PLAIN, &tab.map(|spot| (T, spot)));
    walk(&mut screen, SHIFT, &[(T, "Cancel"), (T, "Save")]);
    walk(&mut screen, PLAIN, &[(T, "Cancel"), (T, "box")]);
    let down = ["Folder", "Backup", "BackupsFolder", "Save", "Save"];
    walk(&mut screen, PLAIN, &down.map(|spot| (D, spot)));
    walk(&mut screen, PLAIN, &[(R, "Cancel"), (L, "Save")]);
    let up = ["BackupsFolder", "Backup", "Folder", "box", "box"];
    walk(&mut screen, PLAIN, &up.map(|spot| (U, spot)));
}

/// `b6_delete`, and `a_return` of `1.21.11-worlds-enter` (run 53174713403): Enter does nothing
/// before a button is chosen.
#[test]
fn the_keys_walk_the_question_before_a_world_is_deleted() {
    use KeyCode::{ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U, Tab as T};
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    click(&mut screen, Button::Delete);
    assert_eq!(screen.focused(), "none");
    key(&mut screen, KeyCode::Enter);
    assert_eq!(
        (&screen.page, screen.focused().as_str()),
        (&Page::Delete, "none")
    );
    walk(
        &mut screen,
        PLAIN,
        &[
            (T, "Confirm"),
            (T, "Cancel"),
            (T, "Confirm"),
            (R, "Cancel"),
            (L, "Confirm"),
            (L, "Confirm"),
            (D, "Confirm"),
            (U, "Confirm"),
        ],
    );
    key(&mut screen, KeyCode::Escape);
    assert_eq!(screen.page, Page::List);
    assert_eq!(screen.saves.list().len(), 2);
    click(&mut screen, Button::Delete);
    walk(&mut screen, PLAIN, &[(T, "Confirm")]);
    key(&mut screen, KeyCode::Enter);
    assert_eq!(screen.page, Page::List);
    let left: Vec<String> = screen.saves.list().into_iter().map(|w| w.folder).collect();
    assert_eq!(left, ["mako-alpha"]);
    assert_eq!(screen.selected_folder(), None);
}

/// `b5_edit`, `b6_delete` and `b8_back`.
#[test]
fn escape_and_save_go_back_to_the_list_with_the_world_still_picked() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    for button in [Button::Edit, Button::Delete, Button::Create] {
        click(&mut screen, button);
        assert_eq!(key(&mut screen, KeyCode::Escape), WorldAction::None);
        assert_eq!(screen.page, Page::List, "{button:?}");
        let picked = screen.selected_folder();
        assert_eq!(picked.as_deref(), Some("mako-beta"), "{button:?}");
    }
    click(&mut screen, Button::Edit);
    screen.key(KeyCode::KeyQ, Some(" two"), PLAIN, SIZE);
    key(&mut screen, KeyCode::Enter);
    assert_eq!(screen.page, Page::List);
    assert_eq!(screen.selected_folder().as_deref(), Some("mako-beta"));
    assert_eq!(screen.selected_meta().unwrap().name, "Mako Beta two");
}

/// The World tab with nothing under the keyboard, as `e1_tabs` comes to it.
fn unfocused(screen: &mut WorldScreen) {
    screen.key(KeyCode::Digit1, None, CTRL, SIZE);
    let field = name_field(SIZE);
    screen.press((field.x + 50.0, field.y + 5.0), SIZE);
    screen.key(KeyCode::Digit2, None, CTRL, SIZE);
    assert_eq!(screen.focused(), "none");
}

/// `e1_tabs` of `1.21.11-worlds-keys2` (run 53170179322), and Space from its `z_create`.
#[test]
fn the_first_key_goes_to_the_tabs_or_the_buttons_below() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    let first = [
        (KeyCode::Tab, PLAIN, "tabs"),
        (KeyCode::Tab, SHIFT, "Cancel"),
        (KeyCode::ArrowDown, PLAIN, "tabs"),
        (KeyCode::ArrowUp, PLAIN, "Confirm"),
        (KeyCode::ArrowLeft, PLAIN, "tabs"),
        (KeyCode::ArrowRight, PLAIN, "tabs"),
        (KeyCode::Space, PLAIN, "none"),
    ];
    for (code, mods, real) in first {
        unfocused(&mut screen);
        screen.key(code, None, mods, SIZE);
        let ours = (tab_shown(&screen), screen.focused());
        assert_eq!(ours, (Tab::World, real.to_owned()), "{code:?} {mods:?}");
    }
}

/// `e1_tabs`, `a2_seed` for the two clicks on tabs and `z_create` for Space.
#[test]
fn the_bar_with_the_tabs_keeps_and_gives_up_the_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    walk(&mut screen, PLAIN, &[(KeyCode::ArrowUp, "tabs")]);
    screen.key(KeyCode::KeyX, Some("x"), PLAIN, SIZE);
    screen.key(KeyCode::Space, Some(" "), PLAIN, SIZE);
    let ours = (tab_shown(&screen), screen.focused(), screen.typed());
    let typed = Some(("New World".to_owned(), 9));
    assert_eq!(ours, (Tab::Game, "tabs".to_owned(), typed));
    walk(
        &mut screen,
        PLAIN,
        &[
            (KeyCode::ArrowDown, "box"),
            (KeyCode::ArrowUp, "tabs"),
            (KeyCode::ArrowRight, "tabs"),
            (KeyCode::ArrowDown, "Type"),
            (KeyCode::ArrowUp, "tabs"),
        ],
    );
    walk(&mut screen, CTRL, &[(KeyCode::Digit1, "tabs")]);
    walk(&mut screen, PLAIN, &[(KeyCode::Tab, "box")]);
    click_tab(&mut screen, 0);
    assert_eq!(screen.focused(), "none", "the tab that is shown already");
    click_tab(&mut screen, 1);
    assert_eq!(
        screen.focused(),
        "tabs",
        "a click while nothing has the keyboard"
    );
    let tab = ["Type", "box", "Confirm", "Cancel"];
    walk(&mut screen, PLAIN, &tab.map(|spot| (KeyCode::Tab, spot)));
    walk(&mut screen, CTRL, &[(KeyCode::Digit1, "Cancel")]);
    click_tab(&mut screen, 1);
    assert_eq!(screen.focused(), "none");
}

/// `e2_hardcore` and `e3_empty`.
#[test]
fn the_keyboard_leaves_out_what_is_grey() {
    use KeyCode::{ArrowDown as D, ArrowUp as U, Tab as T};
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    click(&mut screen, Button::Create);
    click(&mut screen, Button::Mode);
    let tab = ["Confirm", "Cancel", "tabs", "box", "Mode"];
    walk(&mut screen, PLAIN, &tab.map(|spot| (T, spot)));
    walk(
        &mut screen,
        PLAIN,
        &[(D, "Confirm"), (D, "Confirm"), (U, "Mode"), (U, "box")],
    );
    key(&mut screen, KeyCode::Escape);
    click(&mut screen, Button::Edit);
    for _ in 0.."Mako Beta".len() {
        key(&mut screen, KeyCode::Backspace);
    }
    let tab = ["Folder", "Backup", "BackupsFolder", "Cancel", "box"];
    walk(&mut screen, PLAIN, &tab.map(|spot| (T, spot)));
    let down = ["Folder", "Backup", "BackupsFolder", "Cancel", "Cancel"];
    walk(&mut screen, PLAIN, &down.map(|spot| (D, spot)));
    walk(&mut screen, PLAIN, &[(U, "BackupsFolder")]);
}

/// `a_return`.
#[test]
fn the_search_is_still_there_after_another_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    let field = search_rect(SIZE.0);
    screen.press((field.x + 50.0, field.y + 5.0), SIZE);
    screen.key(KeyCode::KeyB, Some("beta"), PLAIN, SIZE);
    for button in [Button::Edit, Button::Recreate] {
        click(&mut screen, button);
        key(&mut screen, KeyCode::Escape);
        assert_eq!(screen.typed().unwrap().0, "beta", "{button:?}");
        assert_eq!(screen.selected_folder().as_deref(), Some("mako-beta"));
    }
    click(&mut screen, Button::Edit);
    screen.key(KeyCode::KeyX, Some("x"), PLAIN, SIZE);
    key(&mut screen, KeyCode::Enter);
    assert_eq!(screen.typed().unwrap().0, "beta");
    assert_eq!(screen.selected_meta().unwrap().name, "Mako Betax");
}

/// `a3_edit`, its `41_space_enter`: the list shows the folder in the place of a blank name.
#[test]
fn enter_saves_a_blank_name_as_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    click(&mut screen, Button::Edit);
    for _ in 0.."Mako Beta".len() {
        key(&mut screen, KeyCode::Backspace);
    }
    screen.key(KeyCode::Space, Some(" "), PLAIN, SIZE);
    assert!(!screen.enabled(Button::Save));
    key(&mut screen, KeyCode::Enter);
    assert_eq!(screen.page, Page::List);
    assert_eq!(screen.selected_meta().unwrap().name, "mako-beta");
}

/// The sounds of `e1_tabs`: every other tab, by key or by mouse, and no sound for the shown one.
#[test]
fn keys_that_press_a_button_or_turn_a_tab_click() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    let mut clicks = |code, mods| {
        screen.key(code, None, mods, SIZE);
        screen.take_click()
    };
    assert!(!clicks(KeyCode::Digit1, CTRL));
    assert!(clicks(KeyCode::Digit2, CTRL));
    assert!(!clicks(KeyCode::ArrowDown, PLAIN));
    assert!(clicks(KeyCode::ArrowRight, PLAIN));
    assert!(!clicks(KeyCode::ArrowRight, PLAIN), "behind the last tab");
    assert!(!clicks(KeyCode::ArrowDown, PLAIN));
    assert!(!clicks(KeyCode::Tab, PLAIN));
    assert!(clicks(KeyCode::Enter, PLAIN), "Cancel");
    click(&mut screen, Button::Create);
    for (tab, sounds) in [(0, false), (1, true), (1, false)] {
        click_tab(&mut screen, tab);
        assert_eq!(screen.take_click(), sounds, "{tab}");
    }
}

/// `b1_game-01`: with the keyboard on it a button explains itself, until the mouse is used.
#[test]
fn a_button_explains_itself_when_a_key_went_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = open(dir.path(), &Value::Array(Vec::new()));
    let text = "Explore a mysterious world where you build, collect, craft, and fight monsters.";
    let lang = Lang::from([("selectWorld.gameMode.survival.info".into(), text.into())]);
    let drawn = |screen: &WorldScreen| {
        let mut ui = Ui::new();
        ui.begin(WINDOW.0, WINDOW.1, 2.0);
        let textures = ContainerTextures::empty();
        screen.draw(&mut ui, (0.0, 100.0), &lang, &textures, false);
        ui.vertex_count()
    };
    walk(&mut screen, PLAIN, &[(KeyCode::Tab, "Mode")]);
    let explained = drawn(&screen);
    screen.press((0.0, 100.0), SIZE);
    assert_eq!(screen.focused(), "Mode");
    assert!(drawn(&screen) < explained);
}

/// Ours, not the real client's: a key held down must not delete or create a world.
#[test]
fn a_held_key_presses_nothing_again_but_still_types_and_walks() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    click(&mut screen, Button::Edit);
    assert!(!screen.acts_once(KeyCode::Space), "it types");
    key(&mut screen, KeyCode::Escape);
    click(&mut screen, Button::Delete);
    for code in [KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space] {
        assert!(screen.acts_once(code), "{code:?}");
    }
    for code in [KeyCode::Tab, KeyCode::ArrowDown, KeyCode::Backspace] {
        assert!(!screen.acts_once(code), "{code:?}");
    }
}

fn picked(screen: &WorldScreen) -> String {
    screen.selected_folder().unwrap_or_default()
}

/// Presses every key and compares where the keyboard is and which world is picked after it.
fn walk_list(screen: &mut WorldScreen, way: &[(KeyCode, Mods, &str, &str)]) {
    for (at, (code, mods, focus, world)) in way.iter().enumerate() {
        screen.key(*code, None, *mods, SIZE);
        let ours = (screen.focused(), picked(screen));
        assert_eq!(ours, ((*focus).into(), (*world).into()), "key {at}");
    }
}

/// `b7_list` of `1.21.11-worlds-keys`.
#[test]
fn the_keys_walk_the_world_list_and_its_buttons() {
    use KeyCode::{ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U, Tab as T};
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    screen.refresh();
    let a = "mako-alpha";
    let way = [
        (T, PLAIN, "list", a),
        (T, PLAIN, "Play", a),
        (T, PLAIN, "Create", a),
        (T, PLAIN, "Edit", a),
        (T, PLAIN, "Delete", a),
        (T, PLAIN, "Recreate", a),
        (T, SHIFT, "Delete", a),
        (T, SHIFT, "Edit", a),
        (T, SHIFT, "Create", a),
        (D, PLAIN, "Recreate", a),
        (D, PLAIN, "Recreate", a),
        (T, PLAIN, "Quit", a),
        (T, PLAIN, "box", a),
        (T, PLAIN, "list", a),
        (T, PLAIN, "Play", a),
        (T, PLAIN, "Create", a),
        (T, PLAIN, "Edit", a),
        (T, PLAIN, "Delete", a),
        (T, PLAIN, "Recreate", a),
        (L, PLAIN, "Delete", a),
        (U, PLAIN, "Play", a),
        (U, PLAIN, "list", a),
        (R, PLAIN, "none", ""),
        (U, PLAIN, "list", "mako-beta"),
        (D, PLAIN, "Create", ""),
    ];
    walk_list(&mut screen, &way);
}

fn three_worlds(dir: &Path) -> WorldScreen {
    let worlds = serde_json::json!([
        {"folder": "mako-alpha", "name": "Mako Alpha", "played": 1766000000000_i64, "mode": 0},
        {"folder": "mako-beta", "name": "Mako Beta", "played": 1765913600000_i64, "mode": 1},
        {"folder": "mako-gamma", "name": "Mako Gamma", "played": 1765827200000_i64, "mode": 1},
    ]);
    open(dir, &worlds)
}

/// `l1_arrows` of `1.21.11-worlds-list` (run 53207029142).
#[test]
fn an_arrow_that_leaves_the_worlds_lets_go_of_the_picked_one() {
    use KeyCode::{ArrowDown as D, ArrowLeft as L, ArrowUp as U, Tab as T};
    let dir = tempfile::tempdir().unwrap();
    let mut screen = three_worlds(dir.path());
    let (a, b, c) = ("mako-alpha", "mako-beta", "mako-gamma");
    let way = [
        (D, PLAIN, "list", a),
        (U, PLAIN, "box", ""),
        (U, PLAIN, "box", ""),
        (D, PLAIN, "list", a),
        (D, PLAIN, "list", b),
        (T, PLAIN, "Play", b),
        (T, SHIFT, "list", b),
        (T, SHIFT, "box", b),
        (T, PLAIN, "list", b),
        (L, PLAIN, "none", ""),
        (D, PLAIN, "list", a),
        (D, PLAIN, "list", b),
        (D, PLAIN, "list", c),
        (D, PLAIN, "Create", ""),
        (D, PLAIN, "Quit", ""),
        (D, PLAIN, "Quit", ""),
        (U, PLAIN, "Create", ""),
        (U, PLAIN, "list", c),
        (U, PLAIN, "list", b),
    ];
    walk_list(&mut screen, &way);
    let row = screen.entry_rect(SIZE.0, 1);
    screen.press((row.x + 100.0, row.y + 5.0), SIZE);
    let way = [
        (T, PLAIN, "Play", b),
        (D, PLAIN, "Edit", b),
        (U, PLAIN, "Play", b),
        (U, PLAIN, "list", b),
        (U, PLAIN, "list", a),
        (U, PLAIN, "box", ""),
        (U, PLAIN, "box", ""),
    ];
    walk_list(&mut screen, &way);
}

/// `l2_search`.
#[test]
fn the_keyboard_leaves_out_a_list_without_worlds() {
    use KeyCode::{ArrowDown as D, ArrowUp as U, Tab as T};
    let dir = tempfile::tempdir().unwrap();
    let mut screen = three_worlds(dir.path());
    screen.key(KeyCode::KeyZ, Some("zzz"), PLAIN, SIZE);
    let way = [
        (T, PLAIN, "Create", ""),
        (T, PLAIN, "Quit", ""),
        (T, PLAIN, "box", ""),
        (D, PLAIN, "Create", ""),
        (U, PLAIN, "box", ""),
        (U, PLAIN, "box", ""),
    ];
    walk_list(&mut screen, &way);
    for _ in 0..3 {
        key(&mut screen, KeyCode::Backspace);
    }
    screen.key(KeyCode::KeyB, Some("beta"), PLAIN, SIZE);
    let way = [
        (D, PLAIN, "list", "mako-beta"),
        (D, PLAIN, "Create", ""),
        (U, PLAIN, "list", "mako-beta"),
    ];
    walk_list(&mut screen, &way);
    screen.key(KeyCode::KeyQ, Some("q"), PLAIN, SIZE);
    assert_eq!(screen.typed().unwrap().0, "beta");
}

/// `b5_edit`, `b6_delete`, `b8_back` and `a_return`.
#[test]
fn the_button_that_opened_a_screen_has_the_keyboard_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut screen = two_worlds(dir.path());
    for button in [
        Button::Edit,
        Button::Delete,
        Button::Create,
        Button::Recreate,
    ] {
        click(&mut screen, button);
        key(&mut screen, KeyCode::Escape);
        assert_eq!(screen.focused(), format!("{button:?}"));
    }
    click(&mut screen, Button::Edit);
    key(&mut screen, KeyCode::Enter);
    assert_eq!(screen.focused(), "Edit", "saved");
    walk(&mut screen, PLAIN, &[(KeyCode::Tab, "Delete")]);
}

/// `l3_delete`. The real client has the keyboard on Delete in a question that a key opened, so there
/// the same key twice deletes the world. In ours it takes one key more.
#[test]
fn a_world_is_not_deleted_by_the_key_that_asked() {
    use KeyCode::Tab as T;
    for asks in [KeyCode::Enter, KeyCode::Space] {
        let dir = tempfile::tempdir().unwrap();
        let mut screen = two_worlds(dir.path());
        let way = ["Play", "Create", "Edit", "Delete"];
        walk(&mut screen, PLAIN, &way.map(|spot| (T, spot)));
        key(&mut screen, asks);
        assert_eq!(screen.page, Page::Delete);
        key(&mut screen, asks);
        key(&mut screen, asks);
        assert_eq!(screen.page, Page::Delete);
        assert_eq!(screen.saves.list().len(), 2);
        walk(&mut screen, PLAIN, &[(T, "Confirm")]);
        key(&mut screen, asks);
        let left: Vec<String> = screen.saves.list().into_iter().map(|w| w.folder).collect();
        assert_eq!(left, ["mako-alpha"]);
        let on = (screen.focused(), picked(&screen));
        assert_eq!(on, ("Delete".to_owned(), String::new()));
        // Delete is grey now, and the keyboard goes on from there.
        walk(&mut screen, PLAIN, &[(T, "Quit"), (T, "box")]);
        walk(&mut screen, SHIFT, &[(T, "Quit")]);
    }
}
