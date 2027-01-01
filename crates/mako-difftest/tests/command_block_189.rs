//! The 1.8.9 command block screen against recordings of the real client: when it opens, what it
//! shows after each key and click, and the bytes it sends.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Instant;

use mako_assets::Image;
use mako_client_base::chat::Translations;
use mako_client_base::command_block::{
    Button, CommandBlockEdit, Target, TextBox, in_block, in_minecart,
};
use mako_client_base::font::BitmapFont;
use mako_client_base::widgets::Rect;
use mako_inventory::text_edit::Clipboard;
use mako_protocol::Packet;
use mako_protocol::play::clientbound::SpawnObject;
use mako_protocol::play::players::{EntityMetadata, metadata_entries};
use mako_protocol::play::tiles::UpdateBlockEntity;
use mako_protocol::tile_data;
use mako_world::{BlockState, Column, ColumnPos, Entity, EntityKind, World};
use serde_json::Value;
use winit::keyboard::KeyCode;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const LANG: &str = "commands.seed.success=Seed: %s
commands.time.query=Time is %s
commands.generic.notFound=Unknown command. Try /help for a list of commands
commands.generic.usage=Usage: %s
commands.time.usage=/time <set|add|query> <value>";

struct NoClipboard;

impl Clipboard for NoClipboard {
    fn get(&mut self) -> Option<String> {
        None
    }

    fn set(&mut self, _: &str) {}
}

/// The widths of the letters that are clicked on in the recordings; all others are 6 wide.
fn font() -> BitmapFont {
    let mut rgba = vec![0; 128 * 128 * 4];
    for code in 0..=255_usize {
        let columns = match code as u8 {
            b'i' => 1,
            b't' => 3,
            _ => 5,
        };
        for x in 0..columns {
            let (px, py) = (code % 16 * 8 + x, code / 16 * 8);
            rgba[(py * 128 + px) * 4 + 3] = 255;
        }
    }
    BitmapFont::from_sheet(&Image {
        width: 128,
        height: 128,
        rgba,
    })
}

fn unhex(wire: &Value) -> Result<Vec<u8>> {
    let wire = wire.as_str().ok_or("wire")?;
    (0..wire.len())
        .step_by(2)
        .map(|at| Ok(u8::from_str_radix(wire.get(at..at + 2).ok_or("hex")?, 16)?))
        .collect()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn number(value: &Value) -> Result<f32> {
    Ok(value.as_f64().ok_or("number")? as f32)
}

fn rect_of(widget: &Value) -> Result<Rect> {
    Ok(Rect::new(
        number(&widget["x"])?,
        number(&widget["y"])?,
        number(&widget["width"])?,
        number(&widget["height"])?,
    ))
}

fn read(world: &mut World, cart: &mut Option<i32>, packet: &Value) -> Result {
    let wire = unhex(&packet["wire"])?;
    let mut body = wire.as_slice();
    match packet["type"].as_str() {
        Some("BlockEntityUpdateS2CPacket") => {
            let update = UpdateBlockEntity::decode_body(&mut body)?;
            let at = [update.position.x, update.position.y, update.position.z];
            let kind = world.tiles.get(at).ok_or("no block")?.kind;
            let data = tile_data::from_nbt(kind, &update.data.ok_or("no data")?);
            world.tiles.set_data(at, data);
        }
        Some("EntitySpawnS2CPacket") => {
            let spawn = SpawnObject::decode_body(&mut body)?;
            let kind = EntityKind::Object {
                kind: spawn.kind,
                data: spawn.data,
            };
            world.entities.spawn(
                spawn.entity_id,
                Entity::new(kind, spawn.pos, spawn.yaw, spawn.pitch),
            );
            *cart = Some(spawn.entity_id);
        }
        Some("EntityTrackerUpdateS2CPacket") => {
            let update = EntityMetadata::decode_body(&mut body)?;
            for (index, value) in metadata_entries(&update.metadata)? {
                world.entities.apply_meta(update.entity_id, index, value);
            }
        }
        _ => {}
    }
    Ok(())
}

fn key(code: i64) -> Result<KeyCode> {
    Ok(match code {
        1 => KeyCode::Escape,
        14 => KeyCode::Backspace,
        15 => KeyCode::Tab,
        28 => KeyCode::Enter,
        30 => KeyCode::KeyA,
        156 => KeyCode::NumpadEnter,
        199 => KeyCode::Home,
        203 => KeyCode::ArrowLeft,
        207 => KeyCode::End,
        _ => return Err(format!("unknown key {code}").into()),
    })
}

fn recorded_button(button: &Value) -> Result<Button> {
    Ok(match button["id"].as_i64() {
        Some(0) => Button::Done,
        Some(1) => Button::Cancel,
        Some(4) => Button::TrackOutput,
        id => return Err(format!("unknown button {id:?}").into()),
    })
}

/// One recorded key, text or click; returns the button it presses.
fn press(
    edit: &mut CommandBlockEdit,
    font: &BitmapFont,
    press: &Value,
    screen: &Value,
) -> Result<Option<Button>> {
    let size = (number(&screen["width"])?, number(&screen["height"])?);
    let click = if let Some(place) = press["button"].as_u64() {
        let button = recorded_button(&screen["buttons"][place as usize])?.rect(size);
        Some((button.x + 3.0, button.y + 3.0))
    } else if press["at"].is_array() {
        Some((number(&press["at"][0])?, number(&press["at"][1])?))
    } else {
        None
    };
    if let Some(cursor) = click {
        edit.press_mouse(font, size, cursor, Instant::now());
        return Ok(edit.button_at(size, cursor));
    }
    if let Some(text) = press["type"].as_str() {
        edit.type_text(font, text);
        return Ok(None);
    }
    let code = key(press["key"].as_i64().ok_or("key")?)?;
    Ok(match code {
        KeyCode::Escape => Some(Button::Cancel),
        KeyCode::Enter | KeyCode::NumpadEnter => Some(Button::Done),
        _ => {
            let ctrl = press["ctrl"] == true;
            if !edit.press_key(font, code, ctrl, false, &mut NoClipboard)
                && let Some(typed) = press["ch"].as_str()
            {
                edit.type_text(font, typed);
            }
            None
        }
    })
}

/// The recorded box shows formatting codes as formatting; ours leaves them out.
fn without_codes(text: &str) -> String {
    let mut chars = text.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c == '\u{a7}' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

fn compare(edit: &CommandBlockEdit, screen: &Value) -> Result<Vec<String>> {
    let size = (number(&screen["width"])?, number(&screen["height"])?);
    let mut diff = Vec::new();
    let mut same = |what: &str, ours: String, java: String| {
        if ours != java {
            diff.push(format!("{what}: {ours}, java {java}"));
        }
    };
    for button in list(&screen["buttons"]) {
        let known = recorded_button(button)?;
        let rect = known.rect(size);
        same(
            "button",
            format!("{rect:?}"),
            format!("{:?}", rect_of(button)?),
        );
        let works = edit.button_at(size, (rect.x, rect.y)).is_some();
        same("works", works.to_string(), button["active"].to_string());
        if known == Button::TrackOutput {
            let label = if edit.tracks_output() { "O" } else { "X" };
            same("track", format!("{label:?}"), button["message"].to_string());
        }
    }
    for (name, of) in [("input", TextBox::Command), ("output", TextBox::Output)] {
        let field = &screen["fields"][name];
        same(
            name,
            format!("{:?}", of.rect(size.0)),
            format!("{:?}", rect_of(field)?),
        );
        let focused = edit.focus() == Some(of);
        same(name, focused.to_string(), field["focused"].to_string());
        let text = field["text"].as_str().ok_or("text")?;
        let ours = match of {
            TextBox::Command => edit.command(),
            TextBox::Output => edit.shown_output(),
        };
        if of == TextBox::Output {
            // The real client goes on showing the output of the block that was there before when
            // the new one has none.
            if edit.tracks_output() && ours == "-" {
                continue;
            }
            same(name, ours, without_codes(text));
            if text.contains('\u{a7}') {
                continue;
            }
        } else {
            same(name, ours, text.to_owned());
        }
        let ends = ["selectionStart", "selectionEnd"].map(|end| field[end].as_u64().unwrap_or(0));
        let java = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        same(name, format!("{:?}", edit.cursor(of)), format!("{java:?}"));
    }
    Ok(diff)
}

fn replay(name: &str, scenario: &Value, trace: &Value) -> Result<Vec<String>> {
    let font = font();
    let lang = Translations::parse(LANG);
    let creative = scenario["creative"] == true;
    let mut world = World::new();
    world.insert_column(ColumnPos { x: 0, z: 0 }, Column::empty());
    if !name.contains("cart") {
        world.set_block(0, 4, 3, BlockState::new(137, 0));
    }
    let mut cart = None;
    let mut open: Option<(CommandBlockEdit, Value)> = None;
    let mut sneaking = false;
    let mut diff = Vec::new();
    for tick in list(&trace["ticks"]) {
        let at = tick["tick"].as_i64().ok_or("tick")?;
        for packet in list(&tick["read"]) {
            read(&mut world, &mut cart, packet)?;
        }
        let mut sent = Vec::new();
        for event in list(&scenario["events"]).filter(|event| event["tick"] == at) {
            let Some((edit, screen)) = open.as_mut().filter(|_| event["press"].is_object()) else {
                continue;
            };
            match press(edit, &font, &event["press"], screen)? {
                None => {}
                Some(Button::TrackOutput) => edit.toggle_output(),
                Some(Button::Cancel) => open = None,
                Some(Button::Done) => {
                    if let Some(packet) = edit.packet() {
                        edit.keep_output_choice(&mut world);
                        sent.push(packet.encode()?.split_off(1));
                        open = None;
                    }
                }
            }
        }
        let java: Vec<Vec<u8>> = list(&tick["packets"])
            .filter(|packet| packet["type"] == "CustomPayloadC2SPacket")
            .map(|packet| unhex(&packet["wire"]))
            .collect::<Result<_>>()?;
        if sent != java {
            diff.push(format!("{name} tick {at}: sent {sent:x?}, java {java:x?}"));
        }
        let bypass = sneaking && tick["held"]["item"].as_i64().is_some_and(|item| item > 0);
        for packet in list(&tick["packets"]).filter(|_| creative && !bypass) {
            let target = match (packet["type"].as_str(), packet["action"].as_str()) {
                (Some("use_item"), _) => {
                    let at = [0, 1, 2].map(|axis| packet["pos"][axis].as_i64().unwrap_or(-1));
                    in_block(&world, at.map(|v| v as i32))
                }
                (Some("use_entity"), Some("INTERACT")) => {
                    cart.and_then(|id| in_minecart(&world, id))
                }
                _ => None,
            };
            if let Some(target) = target {
                let edit = CommandBlockEdit::open(target, &world, &lang, Instant::now());
                open = edit.map(|edit| (edit, tick["screen"].clone()));
            }
        }
        sneaking = tick["sneaking"] == true;
        match (&open, tick["screen"].is_object()) {
            (Some((edit, _)), true) => diff.extend(
                compare(edit, &tick["screen"])?
                    .into_iter()
                    .map(|line| format!("{name} tick {at}: {line}")),
            ),
            (None, false) => {}
            (ours, java) => diff.push(format!(
                "{name} tick {at}: open {}, java {java}",
                ours.is_some()
            )),
        }
    }
    Ok(diff)
}

fn json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

#[test]
fn the_screen_does_what_the_real_client_does() -> Result {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut diff = Vec::new();
    let mut replayed = 0;
    for entry in fs::read_dir(root.join("traces/1.8.9-command-block"))? {
        let path = entry?.path();
        let file = path.file_name().ok_or("name")?;
        let scenario = ["1.8.9-command-block-more", "1.8.9-command-block"]
            .map(|folder| root.join("scenarios").join(folder).join(file))
            .into_iter()
            .find(|path| path.exists())
            .ok_or("scenario")?;
        let name = path.file_stem().ok_or("name")?.to_string_lossy();
        diff.extend(replay(&name, &json(&scenario)?, &json(&path)?)?);
        replayed += 1;
    }
    assert!(replayed >= 39, "only {replayed} recordings");
    assert!(diff.is_empty(), "{}", diff.join("\n"));
    Ok(())
}

#[test]
fn only_a_command_block_opens_the_screen() {
    let mut world = World::new();
    world.insert_column(ColumnPos { x: 0, z: 0 }, Column::empty());
    world.set_block(1, 4, 1, BlockState::new(1, 0));
    world.set_block(2, 4, 1, BlockState::new(137, 1));
    assert_eq!(in_block(&world, [1, 4, 1]), None);
    assert_eq!(in_block(&world, [9, 4, 1]), None);
    assert_eq!(in_block(&world, [2, 4, 1]), Some(Target::Block([2, 4, 1])));
    assert_eq!(in_minecart(&world, 5), None);
}
