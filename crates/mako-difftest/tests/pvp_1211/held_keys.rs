//! Keys and mouse buttons that stay down while a window opens and closes. The recorder presses the
//! display's own keyboard and mouse here, so the real client gets them as from a player. The replay
//! hands the same presses to the client's own key handling, in the order in which they met the
//! packets.

use mako_client_v774::keybinds::{Action, Bind};
use mako_client_v774::v774_controls::{Toolbar, repeats};
use mako_client_v774::v774_settings::ModernBind;
use winit::keyboard::KeyCode;

use super::*;

const SET: &str = "1.21.11-held-keys";
const ABILITY_MAY_FLY: i8 = 1 << 2;

const ESCAPE: Bind = Bind::Key(KeyCode::Escape);
const ADVANCEMENTS: Bind = Bind::Key(KeyCode::KeyL);

/// The keys of the scenes, by the numbers GLFW gives them.
const KEYS: [(i64, KeyCode); 19] = [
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
    (258, KeyCode::Tab),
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
        }
    }
}

/// What `v774_game.rs` does around the player: its screens and the keys that are down.
struct Client {
    game: Game,
    controls: Controls,
    options: GameOptions,
    held_keys: Vec<Bind>,
    over: Over,
    list: bool,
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
            self.open(Over::Advancements);
        } else {
            if clicks && self.options.modern.bind(ModernBind::SwapOffhand) == bind {
                self.game.local.press(Key::SwapHands);
            }
            for action in self.controls.bind_changed(bind, pressed, pressed && !clicks) {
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
            (Action::Drop, true) => local.press(Key::Drop { stack }),
            (Action::Inventory, true) => self.open(Over::Inventory),
            (Action::Chat, true) => self.open(Over::Chat),
            (Action::Hotbar(slot), true) => match self.controls.toolbar() {
                Some(Toolbar::Save | Toolbar::Load) => {}
                None => local.press(Key::Hotbar(i16::from(slot))),
            },
            _ => {}
        }
    }

    fn receive(&mut self, packet: &Value) -> Result {
        self.game.receive(packet)?;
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

    fn tick(&mut self) {
        let by_key = matches!(self.over, Over::Inventory | Over::Chat | Over::Advancements);
        let open = self.over != Over::Nothing;
        self.game.local.set_screen(open, by_key);
        let input = if open { Input::default() } else { self.controls.input() };
        self.game.tick(input);
    }
}

fn replay_keys(scenario: &Value, trace: &Value) -> Result<Option<String>> {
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
        over: Over::Nothing,
        list: false,
    };
    if scenario["creative"] == true {
        let flags = ABILITY_INSTABUILD | ABILITY_MAY_FLY;
        client.game.local.apply_abilities(flags, 0.05, 0.1);
    }
    let start = &scenario["start"];
    let look = [num(&start["yaw"])? as f32, num(&start["pitch"])? as f32].map(f32::to_bits);
    for (tick, want) in ticks[1..].iter().enumerate() {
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
        }
        set_look(&mut client.game.local, look);
        client.tick();
        let mut diffs = client.game.compare(want, false)?;
        if want["screen"] != client.over.name() {
            let ours = client.over.name();
            diffs.push(format!("screen: ours {ours:?} vs vanilla {}", want["screen"]));
        }
        let held = want["display"]["held"].as_array().ok_or("held")?;
        let list = held.iter().any(|bind| bind == "key.playerlist");
        if client.list != list {
            diffs.push(format!("player list: ours {} vs vanilla {list}", client.list));
        }
        if !diffs.is_empty() {
            return Ok(Some(format!("tick {tick}: {}", diffs.join("\n    "))));
        }
    }
    Ok(None)
}

#[test]
fn keys_held_through_a_window_do_what_they_do_in_the_real_client() -> Result {
    let only = std::env::var("KEYS_ONLY").ok();
    let mut failures = Vec::new();
    let mut count = 0;
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir("scenarios", SET))? {
        paths.push(entry?.path());
    }
    paths.sort();
    for path in paths {
        let scenario: Value = serde_json::from_slice(&fs::read(&path)?)?;
        let name = scenario["name"].as_str().ok_or("name")?;
        if name == "warmup" || only.as_deref().is_some_and(|only| !name.starts_with(only)) {
            continue;
        }
        count += 1;
        let trace = fs::read(dir("traces", SET).join(format!("{name}.json")))?;
        match replay_keys(&scenario, &serde_json::from_slice(&trace)?) {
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
