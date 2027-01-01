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

fn click_tab(screen: &mut WorldScreen, index: usize) {
    let rect = tab_rect(SIZE.0, index);
    screen.press((rect.x + 5.0, rect.y + 5.0), SIZE);
}
