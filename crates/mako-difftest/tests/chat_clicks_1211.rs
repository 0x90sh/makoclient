//! Clicks on the chat against the real 1.21.11 client (`scenarios/1.21.11-chat-clicks`, oracle runs
//! 52118228429, 52119018879 and 52121131846): the recorded chat messages go into our chat, the
//! recorded clicks hit it at the same places, and each must send the same packet, ask the same
//! question or open a dialog like the real one.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use mako_client_v774::v774_chat::{ChatOverlay, ClickOutcome, Doubt, Send};
use mako_protocol::Packet;
use mako_protocol::v774::play::clientbound::{Commands, SystemChat};
use mako_render::Ui;
use mako_world_v774::{BlockRegistry, RegistryLookups};
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-chat-clicks";
const WINDOW: (u32, u32) = (854, 480);
const GUI_SCALE: f32 = 2.0;
/// The middle of the row of buttons under a question, from the middle of the screen.
const BUTTONS_Y: f64 = 157.5;

fn folder(kind: &str, set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(kind).join(set)
}

fn read(path: &Path) -> Result<Value> {
    let text = fs::read_to_string(path).map_err(|e| format!("{} ({e})", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

fn from_hex(wire: &str) -> Result<Vec<u8>> {
    let pairs = (0..wire.len()).step_by(2);
    let bytes = pairs.map(|at| u8::from_str_radix(&wire[at..at + 2], 16));
    Ok(bytes.collect::<std::result::Result<_, _>>()?)
}

fn body<P: Packet>(packet: &Value) -> Result<P> {
    let raw = from_hex(packet["wire"].as_str().ok_or("wire")?)?;
    Ok(P::decode_body(&mut raw.as_slice())?)
}

/// The command tree of the recorded world. The click scenes only kept its size, which is this
/// one's in every scene that joined; `deop` does not take a singleplayer owner's commands away.
fn tree() -> Result<(Commands, usize)> {
    let trace = read(&folder("traces", "1.21.11-chat-line").join("01_players.json"))?;
    let packets = trace["traffic"].as_array().ok_or("traffic")?;
    let commands = packets
        .iter()
        .find(|packet| packet["name"] == "minecraft:commands")
        .ok_or("no commands")?;
    let size = commands["wire"].as_str().ok_or("wire")?.len() / 2;
    Ok((body(commands)?, size))
}

/// Draws the chat and clicks it at GUI coordinates.
fn click(chat: &mut ChatOverlay, now: Instant, cursor: (f32, f32)) -> ClickOutcome {
    let mut drawn = Ui::new();
    drawn.begin(WINDOW.0, WINDOW.1, GUI_SCALE);
    chat.draw(&mut drawn, now, cursor);
    chat.press(cursor, false)
}

/// A chat command's packet body: the recorded ones are short, so their length is one byte.
fn command_wire(command: &str) -> Vec<u8> {
    let mut out = vec![command.len() as u8];
    out.extend(command.as_bytes());
    out
}

#[test]
fn clicks_on_the_chat_do_what_the_real_client_does() -> Result {
    let (tree, size) = tree()?;
    let (mut clicks, mut asked, mut dialogs) = (0, 0, 0);
    let mut files: Vec<PathBuf> = fs::read_dir(folder("scenarios", SET))?
        .map(|entry| Ok(entry?.path()))
        .collect::<Result<_>>()?;
    files.sort();
    for path in files {
        let name = path.file_stem().and_then(|n| n.to_str()).ok_or("name")?;
        let scenario = read(&path)?;
        let trace = read(&folder("traces", SET).join(format!("{name}.json")))?;
        let traffic = trace["traffic"].as_array().ok_or("traffic")?;
        for packet in traffic {
            if packet["name"] == "minecraft:commands" {
                assert_eq!(packet["size"].as_u64(), Some(size as u64), "{name}");
            }
        }
        let screens: HashMap<i64, &str> = trace["ticks"]
            .as_array()
            .ok_or("ticks")?
            .iter()
            .filter_map(|tick| Some((tick["tick"].as_i64()?, tick["screen"].as_str()?)))
            .collect();
        let now = Instant::now();
        let mut chat = ChatOverlay::new(HashMap::new());
        chat.set_chat_session(0, true);
        let lookups = RegistryLookups::empty();
        let blocks = BlockRegistry::empty();
        chat.set_commands(tree.nodes.clone(), tree.root, &lookups, &blocks);
        chat.open("", now);
        let mut messages = traffic
            .iter()
            .filter(|packet| packet["name"] == "minecraft:system_chat")
            .peekable();
        let mut question: Option<(Doubt, String)> = None;
        for event in scenario["events"].as_array().ok_or("events")? {
            let ui = &event["ui"];
            if ui["mouse"] != "press" {
                continue;
            }
            let tick = event["tick"].as_i64().ok_or("tick")?;
            while let Some(message) =
                messages.next_if(|message| message["tick"].as_i64() < Some(tick))
            {
                let message: SystemChat = body(message)?;
                chat.system(&message.content, message.action_bar, now);
            }
            let real: Vec<(&str, Vec<u8>)> = traffic
                .iter()
                .filter(|packet| packet["dir"] == "serverbound" && packet["tick"] == tick)
                .filter_map(|packet| Some((packet["name"].as_str()?, packet)))
                .filter(|(name, _)| {
                    ["minecraft:chat_command", "minecraft:custom_click_action"].contains(name)
                        || name.starts_with("minecraft:chat")
                })
                .map(|(name, packet)| Ok((name, from_hex(packet["wire"].as_str().ok_or("wire")?)?)))
                .collect::<Result<_>>()?;
            let (x, y) = (ui["x"].as_f64().ok_or("x")?, ui["y"].as_f64().ok_or("y")?);
            let at = format!("{name} {tick}");
            if let Some((doubt, command)) = question.take()
                && y == BUTTONS_Y
            {
                // The left button runs the command, or copies one that would speak for the player.
                let runs = x < 0.0 && doubt != Doubt::Signed;
                let ours = runs.then(|| ("minecraft:chat_command", command_wire(&command)));
                assert_eq!(ours.into_iter().collect::<Vec<_>>(), real, "{at}");
                continue;
            }
            if screens.get(&(tick - 1)) != Some(&"ChatScreen") {
                continue;
            }
            let half = f64::from(WINDOW.0) / f64::from(GUI_SCALE) / 2.0;
            let cursor = ((half + x) as f32, y as f32);
            let outcome = click(&mut chat, now, cursor);
            clicks += 1;
            let mut ours = Vec::new();
            match &outcome.send {
                Some(Send::Command(command)) => {
                    ours.push(("minecraft:chat_command", command_wire(command)));
                }
                Some(other) => return Err(format!("{at}: sends {other:?}").into()),
                None => {}
            }
            if let Some(custom) = &outcome.custom {
                let mut wire = Vec::new();
                custom.encode_body(&mut wire)?;
                ours.push(("minecraft:custom_click_action", wire));
            }
            assert_eq!(ours, real, "{at}");
            // The screen stands two ticks later at the latest.
            let screen = (0..3)
                .filter_map(|later| screens.get(&(tick + later)))
                .find(|screen| **screen != "ChatScreen")
                .copied()
                .unwrap_or("ChatScreen");
            let asks = outcome.ask_command.is_some() || outcome.ask_url.is_some();
            assert_eq!(asks, screen.starts_with("Confirm"), "{at}: {screen}");
            assert_eq!(
                outcome.dialog.is_some(),
                screen.contains("Dialog"),
                "{at}: {screen}"
            );
            asked += usize::from(asks);
            dialogs += usize::from(outcome.dialog.is_some());
            question = outcome.ask_command;
        }
    }
    println!("{clicks} clicks, {asked} questions, {dialogs} dialogs");
    assert!(
        clicks > 60 && asked > 30 && dialogs > 3,
        "{clicks} {asked} {dialogs}"
    );
    Ok(())
}

/// On a server that sends no command tree the real client asks before every command, and the
/// fields of a clicked payload go out in its own order (`tools/net-fixture-server.py`, scenes with
/// "steps" in `camera_more.json`, oracle run 52141803730).
#[test]
fn clicks_without_a_command_tree_and_with_a_payload() -> Result {
    const NETWORK: &str = "1.21.11-network";
    const CUSTOM_CLICK: i64 = 0x41;
    let scenes = read(&folder("scenarios", NETWORK).join("camera_more.json"))?;
    let trace = read(&folder("traces", NETWORK).join("camera_more.json"))?;
    let tracks = read(&folder("traces", NETWORK).join("camera_more-tracks.json"))?;
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let (mut asked, mut payloads) = (0, 0);
    for scene in list(&scenes) {
        let steps = list(&scene["steps"]);
        let Some(at) = steps.iter().find(|step| step["do"] == "click") else {
            continue;
        };
        let name = scene["name"].as_str().ok_or("name")?;
        let now = Instant::now();
        let mut chat = ChatOverlay::new(HashMap::new());
        chat.set_chat_session(0, true);
        for event in list(&scene["script"]) {
            if event["kind"] == "raw" {
                let raw = from_hex(event["hex"].as_str().ok_or("hex")?)?;
                let message = SystemChat::decode_body(&mut raw.as_slice())?;
                chat.system(&message.content, message.action_bar, now);
            }
        }
        chat.open("", now);
        let place = |key: &str| at[key].as_f64().unwrap_or(0.0) as f32;
        let outcome = click(&mut chat, now, (place("x"), place("y")));
        let track = list(&tracks);
        let track = track
            .iter()
            .find(|entry| entry["scenario"] == name && entry["label"] == "track")
            .ok_or("no track")?;
        let asks = list(&track["ticks"])
            .iter()
            .any(|tick| tick["screen"] == "ConfirmScreen");
        assert_eq!(outcome.ask_command.is_some(), asks, "{name}");
        assert_eq!(outcome.send, None, "{name}");
        if let Some((doubt, _)) = outcome.ask_command {
            assert_eq!(doubt, Doubt::Unknown, "{name}");
            asked += 1;
        }
        let recorded = list(&trace["scenarios"]);
        let recorded = recorded.iter().find(|entry| entry["name"] == name);
        let events = list(&recorded.ok_or("no recording")?["connections"][0]["events"]);
        let real = events
            .iter()
            .filter(|event| event["dir"] == "in" && event["id"] == CUSTOM_CLICK)
            .map(|event| from_hex(event["hex"].as_str().ok_or("hex")?))
            .collect::<Result<Vec<_>>>()?;
        let mut ours = Vec::new();
        if let Some(custom) = &outcome.custom {
            let mut wire = Vec::new();
            custom.encode_body(&mut wire)?;
            ours.push(wire);
            payloads += 1;
        }
        assert_eq!(ours, real, "{name}");
    }
    assert_eq!((asked, payloads), (3, 2));
    Ok(())
}
