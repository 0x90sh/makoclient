//! What the real 1.21.11 client does with a line that was not sent (`scenarios/1.21.11-chat-drafts`,
//! oracle run 52883773067), with Save Unsent Chats on and off: after the same keys our box holds the
//! same line in every tick.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mako_client_v774::v774_chat::{ChatLook, ChatOverlay};
use serde_json::Value;
use winit::keyboard::KeyCode;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-chat-drafts";
const KEY_T: i64 = 84;
const KEY_SLASH: i64 = 47;

fn folder(kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(SET)
}

fn read(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path).map_err(|e| format!("{} ({e})", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

/// The keys the recorder pressed, by their GLFW numbers.
fn key_of(number: i64) -> Result<KeyCode> {
    Ok(match number {
        256 => KeyCode::Escape,
        257 => KeyCode::Enter,
        259 => KeyCode::Backspace,
        261 => KeyCode::Delete,
        262 => KeyCode::ArrowRight,
        263 => KeyCode::ArrowLeft,
        264 => KeyCode::ArrowDown,
        265 => KeyCode::ArrowUp,
        268 => KeyCode::Home,
        other => return Err(format!("key {other}").into()),
    })
}

/// The box of the chat, driven as the game drives it. Returns whether something was sent.
fn press(chat: &mut ChatOverlay, number: i64) -> Result<bool> {
    if chat.is_open() {
        let outcome = chat.key(key_of(number)?, None, false, false, false);
        return Ok(outcome.send.is_some());
    }
    match number {
        KEY_T => chat.open("", Instant::now()),
        KEY_SLASH => chat.open("/", Instant::now()),
        // Escape closes the chest.
        _ => {}
    }
    Ok(false)
}

fn replay(name: &str, scenario: &Value, trace: &Value) -> Result<Vec<String>> {
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let mut chat = ChatOverlay::new(HashMap::new());
    chat.set_look(ChatLook {
        keep_drafts: scenario["options"]["saveChatDrafts"] == 1,
        ..ChatLook::default()
    });
    // The scene before it left a draft.
    let left = ticks.iter().find_map(|tick| tick["typed"].as_str());
    chat.open(left.unwrap_or(""), Instant::now());
    chat.close_over();
    let mut diffs = Vec::new();
    for tick in ticks {
        let now = tick["tick"].as_i64().ok_or("tick")?;
        let mut sent = false;
        for event in scenario["events"].as_array().ok_or("events")? {
            let at = event["tick"].as_i64().ok_or("tick")?;
            // The window of the chest arrives a tick after the server opened it.
            if event["open"].is_object() && at + 1 == now {
                chat.close_over();
            }
            if at != now {
                continue;
            }
            for key in event["ui"]["press"].as_array().into_iter().flatten() {
                sent |= press(&mut chat, key.as_i64().ok_or("key")?)?;
            }
            for c in event["ui"]["text"].as_str().unwrap_or("").chars() {
                chat.key(KeyCode::F24, Some(&c.to_string()), false, false, false);
            }
        }
        let packets = tick["packets"].as_array().map_or(&[][..], Vec::as_slice);
        let real = (
            tick["typed"].as_str().map(str::to_owned),
            packets
                .iter()
                .any(|packet| packet["class"] == "ServerboundChatPacket"),
        );
        let ours = (chat.typed(), sent);
        if ours != real {
            diffs.push(format!("{name} tick {now}: ours {ours:?}, real {real:?}"));
        }
    }
    Ok(diffs)
}

#[test]
fn a_line_that_was_not_sent_comes_back_like_in_the_real_client() -> Result {
    let (mut count, mut diffs) = (0, Vec::new());
    for entry in fs::read_dir(folder("scenarios"))? {
        let scenario = read(&entry?.path())?;
        let name = scenario["name"].as_str().ok_or("name")?;
        if name == "warmup" {
            continue;
        }
        let trace = read(&folder("traces").join(format!("{name}.json")))?;
        diffs.extend(replay(name, &scenario, &trace)?);
        count += 1;
    }
    assert_eq!(count, 25);
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
    Ok(())
}
