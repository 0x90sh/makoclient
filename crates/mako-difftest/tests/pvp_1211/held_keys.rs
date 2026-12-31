//! Keys and mouse buttons that stay down while a window opens and closes. The recorder presses the
//! display's own keyboard and mouse here, so the real client gets them as from a player. The replay
//! hands the same presses to the client's own key handling, in the order in which they met the
//! packets.

use mako_client_v774::keybinds::{Action, Bind};
use mako_client_v774::v774_controls::{Toolbar, repeats};
use mako_client_v774::v774_death::Death;
use mako_client_v774::v774_player::WindowKey;
use mako_client_v774::v774_settings::ModernBind;
use mako_client_v774::v774_view::Perspective;
use winit::keyboard::KeyCode;

use super::*;

const SETS: [&str; 3] = ["1.21.11-held-keys", "1.21.11-held-keys-tick", DIMENSION_SET];
const DIMENSION_SET: &str = "1.21.11-held-keys-dimension";
/// Where a player stands in a flat world.
const FLAT_GROUND: i32 = -60;
const ABILITY_MAY_FLY: i8 = 1 << 2;

const ESCAPE: Bind = Bind::Key(KeyCode::Escape);
const ADVANCEMENTS: Bind = Bind::Key(KeyCode::KeyL);

/// The keys of the scenes, by the numbers GLFW gives them.
const KEYS: [(i64, KeyCode); 21] = [
    (32, KeyCode::Space),
    (51, KeyCode::Digit3),
    (52, KeyCode::Digit4),
    (65, KeyCode::KeyA),
    (67, KeyCode::KeyC),
    (68, KeyCode::KeyD),
    (69, KeyCode::KeyE),
    (70, KeyCode::KeyF),
    (71, KeyCode::KeyG),
    (72, KeyCode::KeyH),
    (76, KeyCode::KeyL),
    (81, KeyCode::KeyQ),
    (83, KeyCode::KeyS),
    (84, KeyCode::KeyT),
    (87, KeyCode::KeyW),
    (256, KeyCode::Escape),
    (257, KeyCode::Enter),
    (258, KeyCode::Tab),
    (294, KeyCode::F5),
    (340, KeyCode::ShiftLeft),
    (341, KeyCode::ControlLeft),
];

/// A press, release or repeat that the window reported to the real client.
struct Change {
    bind: Bind,
    pressed: bool,
    repeat: bool,
}

fn change(event: &Value) -> Result<Change> {
    let bind = match event["key"].as_i64() {
        Some(code) => KEYS
            .iter()
            .find(|(glfw, _)| *glfw == code)
            .map(|(_, key)| Bind::Key(*key))
            .ok_or_else(|| format!("no key {code}"))?,
        None => Bind::Mouse(u8::try_from(int(&event["button"])?)?),
    };
    let action = int(&event["action"])?;
    Ok(Change {
        bind,
        pressed: action != 0,
        repeat: action == 2,
    })
}

/// The screen over the game, by the real client's class names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Over {
    Nothing,
    Container,
    Inventory,
    Chat,
    Menu,
    Advancements,
    Death,
    Loading,
}

impl Over {
    fn name(self) -> &'static str {
        match self {
            Self::Nothing => "",
            Self::Container => "ContainerScreen",
            Self::Inventory => "InventoryScreen",
            Self::Chat => "ChatScreen",
            Self::Menu => "PauseScreen",
            Self::Advancements => "AdvancementsScreen",
            Self::Death => "DeathScreen",
            Self::Loading => "LevelLoadingScreen",
        }
    }
}

/// The hotbar key held over a slot of the chest swaps its stack with the hand's. The replay has no
/// slots under a pointer, so a scene ends for it where that happens (`13_drop_and_slot_through_chest`).
fn moves_stacks(want: &Value) -> bool {
    /// Window, state, slot, button and mode, then no changed slot and nothing on the pointer.
    const NOTHING_MOVED: usize = 16;
    let packets = want["packets"].as_array().into_iter().flatten();
    packets
        .filter(|packet| packet["type"] == "click_window")
        .any(|packet| {
            packet["wire"]
                .as_str()
                .is_some_and(|wire| wire.len() > NOTHING_MOVED)
        })
}

/// What `v774_game.rs` does around the player: its screens and the keys that are down.
struct Client {
    game: Game,
    controls: Controls,
    options: GameOptions,
    held_keys: Vec<Bind>,
    death: Death,
    dimension: String,
    over: Over,
    list: bool,
    perspective: Perspective,
}

impl Client {
    fn set_grab(&mut self, grab: bool) {
        if grab {
            let again = self.controls.resume(&self.held_keys);
            self.list |= again.contains(&Action::PlayerList);
            let [attack, use_item] = [Action::Attack, Action::Use].map(|a| again.contains(&a));
            self.game.local.hold_again(attack, use_item);
        } else {
            self.game.local.release_use();
            self.list = false;
            self.controls.clear();
            self.game.local.release_attack();
        }
    }

    fn open(&mut self, over: Over) {
        self.over = over;
        self.set_grab(false);
    }

    fn close(&mut self) {
        self.over = Over::Nothing;
        self.set_grab(true);
    }

    fn change(&mut self, change: Change) {
        let Change {
            bind,
            pressed,
            repeat,
        } = change;
        let mut clicks = pressed && !repeat;
        if let Bind::Key(code) = bind {
            clicks = pressed && (!repeat || repeats(code));
            self.held_keys.retain(|held| *held != bind);
            if pressed {
                self.held_keys.push(bind);
            }
        }
        let inventory = bind == self.options.keys.get(Action::Inventory);
        if self.over != Over::Nothing {
            let closes = match self.over {
                Over::Container | Over::Inventory => bind == ESCAPE || inventory && clicks,
                Over::Advancements => bind == ESCAPE || bind == ADVANCEMENTS,
                Over::Death | Over::Loading => false,
                _ => bind == ESCAPE,
            };
            if pressed && closes {
                self.close();
            }
            return;
        }
        if pressed && bind == ESCAPE {
            self.open(Over::Menu);
        } else if clicks && bind == ADVANCEMENTS {
            self.game.local.press(Key::Window(WindowKey::Advancements));
        } else {
            if clicks && self.options.modern.bind(ModernBind::SwapOffhand) == bind {
                self.game.local.press(Key::SwapHands);
            }
            for action in self
                .controls
                .bind_changed(bind, pressed, pressed && !clicks)
            {
                if !pressed || clicks {
                    self.action(action, pressed);
                }
            }
        }
    }

    fn action(&mut self, action: Action, pressed: bool) {
        let ctrl = Bind::Key(KeyCode::ControlLeft);
        let stack = self.held_keys.contains(&ctrl);
        let local = &mut self.game.local;
        match (action, pressed) {
            (Action::PlayerList, _) => self.list = pressed,
            (Action::Attack, true) => local.press(Key::Attack),
            (Action::Attack, false) => local.release_attack(),
            (Action::Use, true) => local.press(Key::Use),
            (Action::Use, false) => local.release_use(),
            (Action::TogglePerspective, true) => self.perspective = self.perspective.next(),
            (Action::PickBlock, true) => local.press(Key::Pick { data: stack }),
            (Action::Drop, true) => local.press(Key::Drop { stack }),
            (Action::Inventory, true) => local.press(Key::Window(WindowKey::Inventory)),
            (Action::Chat, true) => local.press(Key::Window(WindowKey::Chat)),
            (Action::Hotbar(slot), true) => match self.controls.toolbar() {
                Some(Toolbar::Save | Toolbar::Load) => {}
                None => local.press(Key::Hotbar(i16::from(slot))),
            },
            _ => {}
        }
    }

    fn turn_wheel(&mut self, notches: i16) {
        let slot = self.game.local.selected_slot() - notches;
        self.game.local.select_slot(slot.rem_euclid(9));
    }

    fn receive(&mut self, packet: &Value) -> Result {
        if packet["class"] == "ServerboundPlayerLoadedPacket" {
            self.game.local.finish_loading(&mut self.game.out);
            self.close();
        }
        if let Some(event) = Game::event(packet)? {
            let died = self.death.apply_event(&event);
            let at_once = self.death.take_immediate().is_some();
            if died && at_once {
                self.controls.die();
                if self.over == Over::Container {
                    self.close();
                }
            } else if died {
                self.open(Over::Death);
            }
            let to = match &event {
                PlayEvent::Respawn(p) => Some(p.spawn.dimension.clone()),
                _ => None,
            };
            let placed = matches!(event, PlayEvent::Position(_));
            self.game.apply(event);
            if placed {
                self.lay_ground();
            }
            if let Some(to) = to {
                if to != self.dimension {
                    self.game.local.enter_dimension();
                    self.dimension = to;
                    self.shorten_floor();
                }
                self.open(Over::Loading);
            }
        }
        if packet["type"] == "client_status" && self.over == Over::Death {
            // The button wakes up after a second, which the replay's clock does not count.
            self.death.advance(1.0);
            self.death.perform_respawn().ok_or("no respawn button")?;
            if !self.death.screen_open() {
                self.close();
            }
        }
        match packet["type"].as_str() {
            Some("recv_open_screen") => self.open(Over::Container),
            Some("recv_container_close") if self.over == Over::Container => {
                self.game.world.inventory.open_container = None;
                self.close();
            }
            _ => {}
        }
        Ok(())
    }

    /// The floor that the scenes lay in the End is shorter than the one they start on.
    fn shorten_floor(&mut self) {
        for z in 21..=90 {
            for (x, y) in (-12..=12).flat_map(|x| [(x, 2), (x, 3)]) {
                self.game.world.set_block(x, y, z, mako_world_v774::AIR);
            }
        }
    }

    /// Some respawns lead past the scene's own floor, down to the ground of the recorder's flat
    /// world, which the replay does not have.
    fn lay_ground(&mut self) {
        let [x, y, z] = self.game.local.position().map(|at| at.floor() as i32);
        let world = &mut self.game.world;
        if let Some(floor) = world.block(0, 3, 0).filter(|_| y == FLAT_GROUND) {
            for (dx, dz) in (-2..=2).flat_map(|dx| (-2..=2).map(move |dz| (dx, dz))) {
                world.set_block(x + dx, y - 1, z + dz, floor);
            }
        }
    }

    /// The player leaves the world by the menu and opens it again; `want` is the real client then.
    fn join_again(&mut self, want: &Value) -> Result<Option<String>> {
        self.open(Over::Menu);
        self.close();
        let input = self.controls.input();
        let keys = [
            input.forward,
            input.backward,
            input.left,
            input.right,
            input.jump,
            input.shift,
            input.sprint,
        ];
        let bits = (0..).zip(keys).map(|(bit, down)| i64::from(down) << bit);
        let ours = (bits.sum::<i64>(), self.list);
        let held = want["display"]["held"].as_array().ok_or("held")?;
        let theirs = (
            want["input"].as_i64().ok_or("input")?,
            held.iter().any(|bind| bind == "key.playerlist"),
        );
        Ok((ours != theirs).then(|| format!("joined again: ours {ours:?} vs vanilla {theirs:?}")))
    }

    fn tick(&mut self) {
        let key = self.game.local.window_key(TICK);
        if let Some(key) = key.filter(|_| self.over == Over::Nothing) {
            self.open(match key {
                WindowKey::Inventory => Over::Inventory,
                WindowKey::Advancements => Over::Advancements,
                WindowKey::Chat | WindowKey::Command => Over::Chat,
            });
            if self.over != Over::Chat {
                self.game.local.skip_drops();
            }
        }
        let by_key = matches!(self.over, Over::Inventory | Over::Chat | Over::Advancements);
        let open = self.over != Over::Nothing;
        self.game.local.set_screen(open, by_key);
        let input = if open {
            Input::default()
        } else {
            self.controls.input()
        };
        self.game.tick(input);
    }
}

fn replay_keys(set: &str, scenario: &Value, trace: &Value) -> Result<Option<String>> {
    let ticks = trace["ticks"].as_array().ok_or("ticks")?;
    let mut options = GameOptions::default();
    for (does, input) in scenario["binds"].as_object().into_iter().flatten() {
        options.apply_lines(&format!("key_{does}:{}", string(input)));
    }
    let mut client = Client {
        game: Game::new(scenario, ticks)?,
        controls: Controls::new(&options),
        options,
        held_keys: Vec::new(),
        death: Death::default(),
        dimension: "minecraft:overworld".into(),
        over: Over::Nothing,
        list: false,
        perspective: Perspective::default(),
    };
    if set == DIMENSION_SET {
        // The recorder kept the highest number of the session, but the way back into the first
        // dimension before each scene started the numbers over.
        client.game.local.enter_dimension();
    }
    if scenario["creative"] == true {
        let flags = ABILITY_INSTABUILD | ABILITY_MAY_FLY;
        client.game.local.apply_abilities(flags, 0.05, 0.1);
    }
    let start = &scenario["start"];
    let look = [num(&start["yaw"])? as f32, num(&start["pitch"])? as f32].map(f32::to_bits);
    for (tick, want) in ticks[1..].iter().enumerate() {
        if moves_stacks(want) {
            return Ok(None);
        }
        client.game.out.clear();
        let packets = want["packets"].as_array().ok_or("packets")?;
        let mut come = 0;
        for event in want["display"]["events"].as_array().ok_or("events")? {
            let count = usize::try_from(int(&event["packets"])?)?;
            for packet in &packets[come..count] {
                client.receive(packet)?;
            }
            come = count;
            client.change(change(event)?);
        }
        for packet in &packets[come..] {
            client.receive(packet)?;
        }
        for event in scenario["events"].as_array().into_iter().flatten() {
            if event["tick"].as_u64() == Some(tick as u64) {
                for line in event["load_options"].as_array().into_iter().flatten() {
                    client.options.apply_lines(&string(line));
                    client.controls.apply_options(&client.options);
                }
            }
            // The display's buttons 4 and 5 are the wheel, up and down. Like the keys they count in
            // the tick after they were pressed.
            if event["tick"].as_u64() == (tick as u64).checked_sub(1) {
                for button in event["ui"]["hold_buttons"].as_array().into_iter().flatten() {
                    client.turn_wheel(match button.as_str() {
                        Some("4") => 1,
                        Some("5") => -1,
                        _ => 0,
                    });
                }
            }
        }
        // The menu and the advancements stop the singleplayer game, and with it the player.
        let ends = |packet: &Value| packet["class"] == "ServerboundClientTickEndPacket";
        let mut diffs = Vec::new();
        if packets.iter().any(ends) {
            set_look(&mut client.game.local, look);
            client.tick();
            let mut want = want.clone();
            let packets = want["packets"].as_array_mut().ok_or("packets")?;
            // The advancements tell the server which tab they show. That depends on its
            // advancements, which the replay does not have.
            packets.retain(|packet| packet["class"] != "ServerboundSeenAdvancementsPacket");
            diffs = client.game.compare(&want, false)?;
        }
        if want["screen"] != client.over.name() {
            let ours = client.over.name();
            diffs.push(format!(
                "screen: ours {ours:?} vs vanilla {}",
                want["screen"]
            ));
        }
        let held = want["display"]["held"].as_array().ok_or("held")?;
        let list = held.iter().any(|bind| bind == "key.playerlist");
        if client.list != list {
            diffs.push(format!(
                "player list: ours {} vs vanilla {list}",
                client.list
            ));
        }
        let camera = match client.perspective {
            Perspective::First => "FIRST_PERSON",
            Perspective::Back => "THIRD_PERSON_BACK",
            Perspective::Front => "THIRD_PERSON_FRONT",
        };
        // The recorder wrote the camera down only from the second set on.
        let real = want["display"]["camera"].as_str();
        if real.is_some_and(|real| real != camera) {
            diffs.push(format!("camera: ours {camera} vs vanilla {real:?}"));
        }
        if !diffs.is_empty() {
            return Ok(Some(format!("tick {tick}: {}", diffs.join("\n    "))));
        }
    }
    let rejoined = trace["rejoin"].as_array().and_then(|states| states.last());
    rejoined.map_or(Ok(None), |want| client.join_again(want))
}

#[test]
fn keys_held_through_a_window_do_what_they_do_in_the_real_client() -> Result {
    let only = std::env::var("KEYS_ONLY").ok();
    let mut failures = Vec::new();
    let mut count = 0;
    let mut paths = Vec::new();
    for set in SETS {
        for entry in fs::read_dir(dir("scenarios", set))? {
            paths.push((set, entry?.path()));
        }
    }
    paths.sort();
    for (set, path) in paths {
        let scenario: Value = serde_json::from_slice(&fs::read(&path)?)?;
        let name = scenario["name"].as_str().ok_or("name")?;
        let name = format!("{set}/{name}");
        if name.ends_with("/warmup") || only.as_deref().is_some_and(|only| !name.contains(only)) {
            continue;
        }
        count += 1;
        let trace = fs::read(dir("traces", &name).with_extension("json"))?;
        match replay_keys(set, &scenario, &serde_json::from_slice(&trace)?) {
            Ok(None) => {}
            Ok(Some(failure)) => failures.push(format!("{name} {failure}")),
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }
    assert!(count > 0);
    assert!(
        failures.is_empty(),
        "{} of {count}, first mismatch each:\n{}",
        failures.len(),
        failures.join("\n")
    );
    Ok(())
}
