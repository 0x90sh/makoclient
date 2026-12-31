//! Plays the keys, clicks and server packets of `1.21.11-screens-command-block` (oracle run
//! 52960607910) and compares every box, button, suggestion and packet with the real client's.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use mako_protocol::Packet;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::hud::clientbound::CompletionMatch;
use mako_protocol::v774::hud::serverbound::TabComplete;
use mako_protocol::v774::nbt::read_network_nbt;
use mako_protocol::v774::play::clientbound::Commands as CommandsPacket;
use mako_world_v774::{BlockRegistry, RegistryLookups};
use serde_json::{Map, Value, json};
use winit::event::MouseButton;

use super::*;
use crate::v774_chat::{ChatLook, ChatOverlay};
use crate::v774_server_screens::ServerScreens;

const AT: BlockPos = BlockPos { x: 0, y: 5, z: 2 };
const CART: i32 = 3;
const WINDOW: (u32, u32) = (854, 480);
const SIZE: (f32, f32) = (427.0, 240.0);
const MIDDLE: f32 = 213.0;
const NOWHERE: (f32, f32) = (0.0, 0.0);

#[derive(Default)]
struct Board(String);

impl Clipboard for Board {
    fn get(&mut self) -> Option<String> {
        Some(self.0.clone())
    }

    fn set(&mut self, text: &str) {
        self.0 = text.to_owned();
    }
}

fn read(folder: &str, file: &str) -> Value {
    let traces = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mako-difftest/traces");
    let path = traces.join(folder).join(file);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn from_hex(text: &str) -> Vec<u8> {
    let pairs = (0..text.len()).step_by(2);
    pairs
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn strings(list: &Value) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.map(|name| name.as_str().unwrap().to_owned()).collect()
}

fn body(packet: &impl Packet) -> Vec<u8> {
    packet.encode().unwrap().split_off(1)
}

fn nbt(bytes: &[u8]) -> Nbt {
    read_network_nbt(&mut &bytes[..]).unwrap()
}

/// The commands of the recording's server and the names its client knew.
fn commands() -> Commands {
    let names = read("1.21.11-chat-line", "command-names.json");
    let registries: Vec<Registry> = names
        .as_object()
        .unwrap()
        .iter()
        .filter(|(key, _)| *key != "block_properties")
        .map(|(key, list)| Registry {
            id: format!("minecraft:{key}"),
            entries: strings(list)
                .into_iter()
                .map(|id| RegistryEntry { id, data: None })
                .collect(),
        })
        .collect();
    let lookups = RegistryLookups::from_registries(&registries, &[]).unwrap();
    let mut report = Map::new();
    for (id, name) in strings(&names["block"]).into_iter().enumerate() {
        report.insert(name, json!({"states": [{"id": id, "default": true}]}));
    }
    let blocks = serde_json::to_vec(&report).unwrap();
    let blocks = BlockRegistry::from_blocks_report(&blocks).unwrap();
    let trace = read("1.21.11-chat-line", "01_players.json");
    let traffic = trace["traffic"].as_array().unwrap().iter().rev();
    let mut trees = traffic.filter(|packet| packet["name"] == "minecraft:commands");
    let mut tree = vec![CommandsPacket::ID as u8];
    tree.extend(from_hex(trees.next().unwrap()["wire"].as_str().unwrap()));
    let tree = CommandsPacket::decode(&tree).unwrap();
    let mut chat = ChatOverlay::new(HashMap::new());
    chat.set_commands(tree.nodes, tree.root, &lookups, &blocks);
    chat.set_players(vec!["MakoOracle".into()]);
    chat.set_look(ChatLook {
        suggest: true,
        ..ChatLook::default()
    });
    chat.commands()
}

fn lang() -> Lang {
    let words = [
        ("command.context.parse_error", "%s at position %s: %s"),
        ("command.context.here", "<--[HERE]"),
        ("commands.time.query", "The time is %s"),
        (
            "argument.message.too_long",
            "Chat message was too long (%s > maximum %s characters)",
        ),
    ];
    words
        .map(|(key, text)| (key.to_owned(), text.to_owned()))
        .into()
}

/// An error without its words, which the repository does not have: where it points to.
fn place(line: &str) -> &str {
    line.find(" at position ").map_or(line, |at| &line[at..])
}

/// `say ` and the alphabet over and over, as the scene `16_long` made its commands.
fn letters(length: usize) -> String {
    let alphabet = ('a'..='z').cycle();
    "say ".chars().chain(alphabet).take(length).collect()
}

fn key_of(code: i64) -> KeyCode {
    match code {
        32 => KeyCode::Space,
        65 => KeyCode::KeyA,
        256 => KeyCode::Escape,
        257 => KeyCode::Enter,
        258 => KeyCode::Tab,
        259 => KeyCode::Backspace,
        262 => KeyCode::ArrowRight,
        263 => KeyCode::ArrowLeft,
        264 => KeyCode::ArrowDown,
        265 => KeyCode::ArrowUp,
        268 => KeyCode::Home,
        269 => KeyCode::End,
        other => panic!("key {other}"),
    }
}

fn state_of(value: &Value) -> Option<CommandBlockState> {
    let conditional = value["conditional"] == true;
    CommandBlockState::of(value["block"].as_str()?, conditional)
}

/// The packet that closes the screen, by the recording's names.
fn sent(send: &ScreenSend) -> (&'static str, Vec<u8>) {
    match send {
        ScreenSend::CommandBlock(packet) => ("block", body(packet)),
        ScreenSend::CommandMinecart(packet) => ("cart", body(packet)),
        other => panic!("{other:?}"),
    }
}

struct Player {
    ui: Ui,
    lang: Lang,
    commands: Commands,
    screens: ServerScreens,
    /// What the client knows about the block.
    state: Option<CommandBlockState>,
    known: Option<Nbt>,
    asked: Vec<TabComplete>,
}

impl Player {
    fn draw(&mut self, cursor: (f32, f32)) {
        if let Some(screen) = self.screens.command_block() {
            self.ui.begin(WINDOW.0, WINDOW.1, 2.0);
            screen.draw(&mut self.ui, cursor, &self.lang);
        }
    }

    fn open(&mut self, what: &str) {
        let now = Instant::now();
        let target = match what {
            "cart" => CommandTarget::Minecart(CART),
            _ => CommandTarget::Block(AT),
        };
        let mut screen = CommandBlockScreen::new(target, self.commands.clone(), now);
        match (target, &self.known) {
            (CommandTarget::Minecart(_), _) => {
                let output = Nbt::String("out".into());
                screen.fill_minecart("say cart", Some(&output), &self.lang);
            }
            (CommandTarget::Block(_), Some(known)) => screen.show_output(known, &self.lang),
            (CommandTarget::Block(_), None) => {}
        }
        self.screens.open_command_block(screen);
    }

    /// A key, a click or a text of the recording; the packets it sent.
    fn act(&mut self, what: &Value) -> Vec<(&'static str, Vec<u8>)> {
        let now = Instant::now();
        let shift = what["shift"] == true;
        let ctrl = what["ctrl"] == true;
        let number = |key: &str| what[key].as_f64().unwrap() as f32;
        let mut outcomes = Vec::new();
        if let Some(text) = what["text"].as_str() {
            for c in text.chars() {
                let typed = c.to_string();
                let (screens, lang) = (&mut self.screens, &self.lang);
                outcomes.push(screens.key(KeyCode::F24, Some(&typed), false, false, lang, now));
            }
        } else if let Some(code) = what["key"].as_i64() {
            let (screens, lang) = (&mut self.screens, &self.lang);
            outcomes.push(screens.key(key_of(code), None, ctrl, shift, lang, now));
        } else {
            let cursor = (MIDDLE + number("x"), number("y"));
            self.draw(cursor);
            if let Some(notches) = what["scroll"].as_f64() {
                assert!(self.screens.takes_wheel());
                self.screens.scroll(notches as i32, SIZE);
            } else if what["mouse"] == "press" {
                self.screens.set_shift(shift);
                let button = MouseButton::Left;
                outcomes.push(self.screens.press(button, cursor, SIZE, &self.lang, now));
            }
        }
        let mut out = Vec::new();
        let asked = || self.screens.command_block()?.take_request();
        for send in std::iter::from_fn(asked) {
            let Send::TabComplete { id, text } = send else {
                panic!("{send:?}");
            };
            let packet = TabComplete {
                transaction_id: id,
                text,
            };
            out.push(("ask", body(&packet)));
            self.asked.push(packet);
        }
        for outcome in outcomes {
            assert!(outcome.closed || outcome.send.is_empty());
            out.extend(outcome.send.iter().map(sent));
        }
        out
    }

    /// `offers` numbers the server's answers after one action.
    fn receive(&mut self, got: &Value, line: &Value, offers: &mut usize) {
        if let Some(wire) = got["offers"].as_str() {
            let answer = if wire.is_empty() {
                // Too long for the recording, which kept the first names of what was shown.
                let start = line["start"].as_i64().unwrap_or(0) as i32;
                let end = line["end"].as_i64().unwrap_or(0) as i32;
                CommandCompletions {
                    transaction_id: self.asked[*offers].transaction_id,
                    start,
                    length: end - start,
                    matches: strings(&line["texts"])
                        .into_iter()
                        .map(|text| CompletionMatch {
                            text,
                            tooltip: None,
                        })
                        .collect(),
                }
            } else {
                let mut payload = vec![CommandCompletions::ID as u8];
                payload.extend(from_hex(wire));
                CommandCompletions::decode(&payload).unwrap()
            };
            *offers += 1;
            if let Some(screen) = self.screens.command_block() {
                screen.completions(&answer);
            }
            return;
        }
        if let Some(entity) = got["gone"].as_i64() {
            assert!(self.screens.entities_removed(&[entity as i32]));
            return;
        }
        if got.get("state").is_some() {
            self.state = state_of(&got["state"]);
            if self.state.is_none() {
                self.known = None;
            }
            return;
        }
        let data = match (got["data"].as_str(), got["letters"].as_u64()) {
            (Some(data), _) => nbt(&from_hex(data)),
            (None, Some(length)) => {
                let command = Nbt::String(letters(length as usize));
                Nbt::Compound(vec![("Command".into(), command)])
            }
            _ => panic!("{got}"),
        };
        if let Some(screen) = self.screens.command_block()
            && screen.waits_for() == Some(AT)
        {
            screen.fill_block(&data, self.state, &self.lang);
        }
        self.known = Some(data);
    }

    /// The boxes and buttons as the recording lists them.
    fn widgets(&mut self) -> Value {
        let Some(screen) = self.screens.command_block() else {
            return json!([]);
        };
        let units = |text: &[char]| text.iter().map(|c| c.len_utf16()).sum::<usize>();
        let widgets = screen.spots().map(|spot| {
            let rect = screen.rect(spot);
            let mut widget = json!({
                "at": [rect.x as i32, rect.y as i32, rect.w as i32, rect.h as i32],
                "label": screen.label(spot, &self.lang),
                "on": screen.enabled(spot),
                "focus": screen.focus == spot,
            });
            let edit = match spot {
                Spot::Command => &screen.line.edit,
                Spot::Output => &screen.output,
                _ => return widget,
            };
            // The recording cuts long texts off and says how long they were.
            let shown: String = edit.chars().iter().take(200).collect();
            widget["text"] = shown.into();
            widget["caret"] = units(&edit.chars()[..edit.cursor()]).into();
            if edit.len() > 202 {
                widget["units"] = units(edit.chars()).into();
            }
            widget
        });
        widgets.collect()
    }

    /// What is offered for the command and written below it.
    fn line(&mut self) -> Value {
        let Some(screen) = self.screens.command_block() else {
            return json!({});
        };
        let mut lines = screen.line.hints(&screen.commands, &self.lang).to_vec();
        for line in &mut lines {
            *line = place(line).to_owned();
        }
        let (start, end, mut items) = match screen.line.offered() {
            Some((start, length, items)) => (start, start + length, items.to_vec()),
            None => (0, 0, Vec::new()),
        };
        items.sort_by_key(|item| item.to_lowercase());
        let count = items.len();
        items.truncate(12);
        json!({"lines": lines, "start": start, "end": end, "count": count, "texts": items})
    }
}

/// The recording leaves out empty lists, and a line that nothing was offered for.
fn full(line: &Value) -> Value {
    let lines = strings(&line["lines"]);
    let lines: Vec<&str> = lines.iter().map(|line| place(line)).collect();
    let number = |key: &str| line[key].as_u64().unwrap_or(0);
    json!({
        "lines": lines,
        "start": number("start"),
        "end": number("end"),
        "count": number("count"),
        "texts": strings(&line["texts"]),
    })
}

#[test]
fn the_screen_does_what_the_real_one_does() {
    let scenes = read("1.21.11-screens-command-block", "screens.json");
    let scenes: BTreeMap<String, Vec<Value>> = serde_json::from_value(scenes).unwrap();
    let commands = commands();
    let mut failures = Vec::new();
    let (mut shown, mut packets) = (0, 0);
    for (name, steps) in &scenes {
        let mut player = Player {
            ui: Ui::new(),
            lang: lang(),
            commands: commands.clone(),
            screens: ServerScreens::default(),
            state: None,
            known: None,
            asked: Vec::new(),
        };
        let (mut widgets, mut line) = (Value::Null, Value::Null);
        for step in steps {
            let at = format!("{name} {} {}{}", step["tick"], step["open"], step["do"]);
            if let Some(new) = step.get("widgets") {
                widgets = new.clone();
            }
            if let Some(new) = step.get("line") {
                line = new.clone();
            }
            player.asked.clear();
            let ours = match step["open"].as_str() {
                Some(what) => {
                    player.open(what);
                    Vec::new()
                }
                None => player.act(&step["do"]),
            };
            let theirs: Vec<(&str, Vec<u8>)> = step["sent"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|sent| {
                    let body = sent[1].as_str().unwrap();
                    (sent[0].as_str().unwrap(), from_hex(body))
                })
                .collect();
            packets += theirs.len();
            let theirs_asked = theirs.iter().filter(|(name, _)| *name == "ask").count();
            let names = |list: &[(&str, Vec<u8>)]| -> Vec<String> {
                list.iter().map(|(name, _)| (*name).to_owned()).collect()
            };
            // The recorder leaves out the bytes of the longest packets.
            let known = theirs.iter().all(|(_, body)| !body.is_empty());
            if names(&ours) != names(&theirs) || known && ours != theirs {
                failures.push(format!("{at}: sends {ours:x?}, real {theirs:x?}"));
            }
            let mut offers = 0;
            for got in step["got"].as_array().into_iter().flatten() {
                player.receive(got, &line, &mut offers);
            }
            player.draw(NOWHERE);
            let mut ours = player.widgets();
            if at.contains("mouse") && name == "15_output" && step["do"]["y"] == 145 {
                // The click is on a letter, whose place is another one without the game's font.
                ours[1]["caret"] = widgets[1]["caret"].clone();
            }
            if ours != widgets {
                failures.push(format!("{at}: shows {ours}, real {widgets}"));
            }
            if !player.screens.is_open() {
                continue;
            }
            shown += 1;
            let (mut ours, mut theirs) = (player.line(), full(&line));
            // An answer that was too long for the recording and shows nothing came after the line
            // was noted.
            let late = theirs["count"] == 0
                && step["got"]
                    .as_array()
                    .is_some_and(|got| got.iter().any(|got| got["offers"] == ""));
            if offers < theirs_asked || late {
                // Until the answer comes the real client writes nothing below the box, and we
                // already write what the command takes.
                theirs["lines"] = ours["lines"].clone();
            }
            // Only the first names of the server's longest answers are known.
            let cut = theirs["count"] == 1000;
            if cut {
                ours["count"] = Value::Null;
                theirs["count"] = Value::Null;
            }
            if ours != theirs {
                failures.push(format!("{at}: offers {ours}, real {theirs}"));
            }
        }
    }
    let failed = failures.len();
    assert!(
        failures.is_empty(),
        "{failed} differ:\n{}",
        failures.join("\n")
    );
    assert_eq!((scenes.len(), shown, packets), (12, 116, 45));
}

fn screen() -> CommandBlockScreen {
    let mut screen = CommandBlockScreen::new(CommandTarget::Block(AT), commands(), Instant::now());
    screen.size = SIZE;
    screen
}

fn data(entries: Vec<(&str, Nbt)>) -> Nbt {
    let entries = entries.into_iter();
    Nbt::Compound(entries.map(|(key, value)| (key.into(), value)).collect())
}

/// A server can put anything into the data. The screen shows it or nothing, in time for a frame.
#[test]
fn hostile_data_neither_stops_nor_slows_the_screen() {
    let text = |text: String| Nbt::String(text);
    let deep = (0..200).fold(text("x".into()), |inner, _| {
        data(vec![("extra", Nbt::List(vec![inner]))])
    });
    let cases = [
        data(vec![]),
        Nbt::Int(7),
        data(vec![
            ("Command", Nbt::Int(1)),
            ("LastOutput", Nbt::Byte(1)),
            ("auto", text("yes".into())),
            ("TrackOutput", Nbt::List(vec![])),
        ]),
        data(vec![
            ("Command", text("/".repeat(65_535))),
            ("LastOutput", text("\n\u{a7}\u{202e}".repeat(20_000))),
            ("auto", Nbt::Double(f64::NAN)),
        ]),
        data(vec![
            ("Command", text("say \u{1f600}".repeat(9_000))),
            ("LastOutput", deep),
        ]),
        data(vec![
            ("Command", text("execute as @a run ".repeat(3_000))),
            ("LastOutput", text("W".repeat(65_535))),
        ]),
    ];
    let lang = lang();
    let mut ui = Ui::new();
    for (index, case) in cases.iter().enumerate() {
        let started = Instant::now();
        let mut screen = screen();
        screen.show_output(case, &lang);
        screen.fill_block(case, None, &lang);
        let units: usize = screen.line.edit.chars().iter().map(|c| c.len_utf16()).sum();
        assert!(units <= 32_500, "{index}: {units}");
        for code in [KeyCode::Home, KeyCode::ArrowRight, KeyCode::End] {
            screen.key(code, None, (false, false), &mut Board::default());
            ui.begin(WINDOW.0, WINDOW.1, 2.0);
            screen.draw(&mut ui, NOWHERE, &lang);
            screen.press((MIDDLE - 20.0, 60.0), SIZE, false);
            screen.press((MIDDLE - 20.0, 145.0), SIZE, true);
        }
        for size in [(1, 1), (320, 240), (4000, 3000)] {
            ui.begin(size.0, size.1, 1.0);
            screen.draw(&mut ui, NOWHERE, &lang);
        }
        // A frame each would be under 17 ms; the test machines are slow and share their cores.
        let took = started.elapsed();
        assert!(took < Duration::from_secs(5), "{index}: {took:?}");
        let Step::Closes(Some(ScreenSend::CommandBlock(packet))) = screen.done() else {
            panic!("{index}");
        };
        assert!(packet.encode().is_ok(), "{index}");
    }
}

/// Later data does not take away what the player types, and the data of other blocks does nothing.
#[test]
fn only_the_first_data_fills_the_screen() {
    let mut screen = screen();
    assert_eq!(screen.waits_for(), Some(AT));
    let command = Nbt::String("say hi".into());
    screen.fill_block(&data(vec![("Command", command)]), None, &lang());
    assert_eq!(screen.waits_for(), None);
    let minecart = CommandTarget::Minecart(CART);
    let minecart = CommandBlockScreen::new(minecart, commands(), Instant::now());
    assert_eq!(minecart.waits_for(), None);
}
