//! What somebody beside a player hears and sees of its steps, blocks and windows, against bots that
//! played the same on the real 1.21.11 server (`tools/server-probe/lanpvp.py`, parts `chest`,
//! `cracks` and `noises`).

use mako_protocol::v774::entities::clientbound::OpenScreen;
use mako_protocol::v774::entities::serverbound::{ContainerClick, PlayerAction};
use mako_protocol::v774::hud::SoundHolder;
use mako_protocol::v774::hud::clientbound::{BlockDestruction, LevelEvent, Sound};
use mako_protocol::v774::slot::clientbound::{ContainerSetContent, ContainerSetSlot};

use super::*;
use crate::v774::server::hostile_tests::{command, use_on};

const CHESTS: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-lan-others/chests.json");
const WATCHER: u64 = 5;
/// The third place of the hotbar, in the player's own window.
const IRON_AT: i16 = 39;
/// Where the test world has its blocks (`hostile_tests`): x and z.
const CHEST: (i32, i32) = (2, 2);
const DOUBLE_RIGHT: (i32, i32) = (4, 2);
const BARREL: (i32, i32) = (5, 2);

/// What a client knows of its open window.
#[derive(Default)]
struct Window {
    id: i32,
    state: i32,
    /// The slots it was told one by one since the last look: slot, item, count and number.
    told: Vec<(i16, i32, i32, i32)>,
}

impl Window {
    fn read(&mut self, guest: &Guest) {
        for payload in guest.rx.try_iter() {
            if let Ok(open) = OpenScreen::decode(&payload) {
                self.id = open.container_id;
            } else if let Ok(content) = ContainerSetContent::decode(&payload) {
                if content.container_id == self.id {
                    self.state = content.state_id;
                }
            } else if let Ok(slot) = ContainerSetSlot::decode(&payload)
                && slot.container_id == self.id
            {
                let item = if slot.item.is_empty() {
                    0
                } else {
                    slot.item.item_id
                };
                let count = slot.item.count.max(0);
                self.state = slot.state_id;
                self.told.push((slot.slot, item, count, slot.state_id));
            }
        }
    }
}

fn number(server: &Server, name: &Value) -> i32 {
    let name = name.as_str().map(|name| format!("minecraft:{name}"));
    name.map_or(0, |name| {
        server.state.config.items.index(&name).unwrap().into()
    })
}

#[test]
fn who_looks_into_the_same_chest_sees_what_the_other_takes_and_puts() {
    let trace: Value = serde_json::from_str(CHESTS).unwrap();
    for case in trace["cases"].as_array().unwrap() {
        let block = case["block"].as_str().unwrap();
        let (x, z) = match block {
            "chest" => CHEST,
            "barrel" => BARREL,
            _ => DOUBLE_RIGHT,
        };
        let mut config = config();
        let names = ["air", "stone", "coal", "iron_ingot", "gold_ingot"];
        let listing = names.map(|name| (format!("minecraft:{name}"), 64, serde_json::Map::new()));
        config.items = Arc::new(ItemRegistry::from_listing(listing));
        let mut server = Server::new(config);
        let peaceful = super::super::super::mobs::Difficulty::Peaceful;
        server.state.set_difficulty(peaceful);
        let key = (x, server.y, z);
        let stack = |server: &Server, name: &str, count| {
            let mut stack = Slot::empty();
            (stack.item_id, stack.count) = (number(server, &name.into()), count);
            stack
        };
        let mut slots = vec![stack(&server, "stone", 32), stack(&server, "coal", 10)];
        slots.resize(27, Slot::empty());
        let chests = server.state.config.chests.clone();
        chests.lock().unwrap().set(key, &slots);

        let known = |name: &str| Known::new(name.into(), None);
        let alice = server.guest_known(known("Alice"), ALICE, PlayerMode::Creative, true);
        let bob = server.guest_known(known("Bob"), WATCHER, PlayerMode::Survival, true);
        let item = stack(&server, "iron_ingot", 7);
        server.send(
            ALICE,
            &SetCreativeModeSlot {
                slot: IRON_AT,
                item,
            },
        );
        server.send(ALICE, &command("gamemode survival"));
        let mut windows = [Window::default(), Window::default()];
        for (id, window, guest) in [(ALICE, 0, &alice), (WATCHER, 1, &bob)] {
            let place = format!("tp @s {x}.5 {} 0.5", server.y);
            server.send(id, &command(&place));
            server.send(id, &use_on(x, server.y, z));
            server.state.tick();
            windows[window].read(guest);
            assert_ne!(windows[window].id, 0, "{block}: no window");
            windows[window].told.clear();
        }

        for step in case["steps"].as_array().unwrap() {
            let name = format!("{block}, {}", step["name"]);
            if let Some(put) = step["put"].as_array() {
                let mut slots = chests.lock().unwrap().slots(key);
                let count = put[2].as_i64().unwrap() as i32;
                slots[put[0].as_u64().unwrap() as usize] =
                    stack(&server, put[1].as_str().unwrap(), count);
                chests.lock().unwrap().set(key, &slots);
            }
            for click in step["clicks"].as_array().unwrap() {
                let (id, window) = match click[0].as_str().unwrap() {
                    "Alice" => (ALICE, &windows[0]),
                    _ => (WATCHER, &windows[1]),
                };
                let [slot, button, mode] = [1, 2, 3].map(|part| click[part].as_i64().unwrap());
                let click = ContainerClick {
                    container_id: window.id,
                    state_id: window.state,
                    slot: slot as i16,
                    button: button as i8,
                    mode: mode as i32,
                    changed_slots: Vec::new(),
                    cursor: None,
                };
                server.send(id, &click);
            }
            let state = windows[1].state;
            // The real one tells the others in the next tick, each slot with a number of its own.
            server.state.tick();
            windows[0].read(&alice);
            windows[1].read(&bob);
            let told = std::mem::take(&mut windows[1].told);
            let Some(real) = step["bob"].as_array() else {
                continue;
            };
            let real: Vec<_> = (1..)
                .zip(real)
                .map(|(nth, slot)| {
                    let at = slot[0].as_i64().unwrap() as i16;
                    let count = slot[2].as_i64().unwrap() as i32;
                    (at, number(&server, &slot[1]), count, state + nth)
                })
                .collect();
            assert_eq!(told, real, "{name}");
        }
    }
}

const NOISES: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-lan-others/noises.json");
const FAR_WATCHER: u64 = 4;
const START_DIG: i32 = 0;
const ABORT_DIG: i32 = 1;
const STOP_DIG: i32 = 2;
/// A place with nothing around it, where Alice stands.
const FIELD_X: i32 = 20;
const FIELD_Z: i32 = 20;
const BLOCK_BROKEN: i32 = 2001;
/// Nobody hears a step from further away.
const EARSHOT: f64 = 16.0;

/// The numbers of the sounds here in the game's registries report.
const SOUNDS: [(i32, &str); 6] = [
    (723, "block.grass.fall"),
    (726, "block.grass.step"),
    (1247, "entity.player.big_fall"),
    (1251, "entity.player.hurt"),
    (1257, "entity.player.small_fall"),
    (1540, "block.stone.place"),
];

struct Field {
    server: Server,
    alice: Guest,
    bob: Guest,
    carol: Guest,
}

impl Field {
    /// Alice stands in the middle of a field, Bob three blocks beside her, and Carol `far` blocks
    /// behind the block in front of Alice.
    fn new(mode: PlayerMode, far: f64) -> Self {
        let mut server = Server::new(config());
        let peaceful = super::super::super::mobs::Difficulty::Peaceful;
        server.state.set_difficulty(peaceful);
        server.send(1, &command("gamemode spectator"));
        let y = server.y;
        let mut join = |id, name: &str, mode, x: f64, z: f64| {
            let known = Known::new(name.into(), None);
            let guest = server.guest_known(known, id, mode, true);
            server.send(id, &command(&format!("tp @s {x} {y} {z}")));
            server.send(id, &ConfirmTeleport { teleport_id: 1 });
            let (y, flags) = (f64::from(y), 1);
            server.send(id, &MovePlayerPos { x, y, z, flags });
            guest
        };
        let (x, z) = (f64::from(FIELD_X) + 0.5, f64::from(FIELD_Z) + 0.5);
        let watches = PlayerMode::Creative;
        let alice = join(ALICE, "Alice", mode, x, z);
        let bob = join(WATCHER, "Bob", watches, x + 3.0, z);
        let carol = join(FAR_WATCHER, "Carol", watches, x, z + 2.0 + far);
        for _ in 0..70 {
            server.state.tick();
        }
        let field = Self {
            server,
            alice,
            bob,
            carol,
        };
        field.quiet();
        field
    }

    fn quiet(&self) {
        for guest in [&self.alice, &self.bob, &self.carol] {
            guest.rx.try_iter().for_each(drop);
        }
    }

    fn target(&self) -> BlockPos {
        BlockPos {
            x: FIELD_X,
            y: self.server.y,
            z: FIELD_Z + 2,
        }
    }

    fn dig(&mut self, status: i32) {
        let location = self.target();
        let action = PlayerAction {
            status,
            location,
            face: 1,
            sequence: 1,
        };
        self.server.send(ALICE, &action);
    }

    /// Alice goes to a place beside the one where she stood at the beginning.
    fn go(&mut self, dy: f64, dz: f64, on_ground: bool) {
        let (x, z) = (f64::from(FIELD_X) + 0.5, f64::from(FIELD_Z) + 0.5 + dz);
        let (y, flags) = (f64::from(self.server.y) + dy, u8::from(on_ground));
        self.server.send(ALICE, &MovePlayerPos { x, y, z, flags });
    }
}

#[derive(Debug, Default, PartialEq)]
struct Noticed {
    /// The stages of the cracks.
    cracks: Vec<i8>,
    broken: usize,
    /// Name, place, loudness and pitch.
    sounds: Vec<(String, [f64; 3], f32, f32)>,
}

fn noticed(guest: &Guest, at: BlockPos, digger: i32) -> Noticed {
    let mut all = Noticed::default();
    for payload in guest.rx.try_iter() {
        if let Ok(crack) = BlockDestruction::decode(&payload) {
            assert_eq!((crack.entity_id, crack.location), (digger, at));
            all.cracks.push(crack.stage);
        } else if let Ok(event) = LevelEvent::decode(&payload) {
            all.broken += usize::from(event.event == BLOCK_BROKEN && event.location == at);
        } else if let Ok(sound) = Sound::decode(&payload) {
            let name = match sound.sound {
                SoundHolder::Registry(id) => {
                    // An animal can have something to say as well.
                    let Some((_, name)) = SOUNDS.iter().find(|(known, _)| *known == id) else {
                        continue;
                    };
                    (*name).to_owned()
                }
                SoundHolder::Direct(direct) => {
                    direct.name.trim_start_matches("minecraft:").to_owned()
                }
            };
            let place = [sound.x, sound.y, sound.z].map(|eighths| f64::from(eighths) / 8.0);
            all.sounds.push((name, place, sound.volume, sound.pitch));
        }
    }
    all
}

#[test]
fn cracks_grow_for_everybody_near_but_who_digs() {
    let trace: Value = serde_json::from_str(NOISES).unwrap();
    for case in trace["digs"].as_array().unwrap() {
        let name = format!("{} of {}", case["name"], case["block"]);
        let far = case["far"].as_f64().unwrap_or(5.0);
        let mut field = Field::new(PlayerMode::Survival, far);
        let digger = field.server.session(ALICE).entity_id();
        let state = match case["block"].as_str().unwrap() {
            "stone" => 1,
            "dirt" => 10,
            _ => 85,
        };
        let at = field.target();
        field.server.state.set_block(at, state);
        field.quiet();
        let ticks = case["ticks"].as_u64().unwrap();
        let stop = if case["stop"] == true {
            STOP_DIG
        } else {
            ABORT_DIG
        };
        let mut seen: [Vec<(u64, i64)>; 2] = Default::default();
        let mut broken = [0; 3];
        for tick in 1..=ticks + 20 {
            if tick == 1 {
                field.dig(START_DIG);
            } else if tick == ticks + 1 {
                field.dig(stop);
            }
            field.server.state.tick();
            let own = noticed(&field.alice, at, digger);
            assert_eq!(
                own.cracks, [0i8; 0],
                "{name}: who digs draws its own cracks"
            );
            broken[0] += own.broken;
            for (who, guest) in [&field.bob, &field.carol].into_iter().enumerate() {
                let now = noticed(guest, at, digger);
                broken[who + 1] += now.broken;
                seen[who].extend(now.cracks.iter().map(|stage| (tick, i64::from(*stage))));
            }
        }
        for (who, ours) in ["bob", "carol"].into_iter().zip(&seen) {
            let Some(real) = case[who].as_array() else {
                continue;
            };
            let number = |said: &Value, part: usize| said[part].as_i64().unwrap();
            let real: Vec<(u64, i64)> = real
                .iter()
                .map(|said| (number(said, 0) as u64, number(said, 1)))
                .collect();
            // A packet of the bots can have come a tick later than it was sent for.
            let same = ours.len() == real.len()
                && ours
                    .iter()
                    .zip(&real)
                    .all(|(ours, real)| ours.1 == real.1 && ours.0.abs_diff(real.0) <= 1);
            assert!(
                same,
                "{name}, {far} away, {who}: {ours:?} and really {real:?}"
            );
        }
        let gone = usize::from(case["stop"] == true);
        assert_eq!(
            broken[..2],
            [0, gone],
            "{name}: the digger breaks it itself"
        );
    }
}

#[test]
fn a_placed_block_is_heard_by_the_others_alone() {
    let mut field = Field::new(PlayerMode::Creative, 5.0);
    let digger = field.server.session(ALICE).entity_id();
    let mut item = Slot::empty();
    (item.item_id, item.count) = (number(&field.server, &"stone".into()), 1);
    field
        .server
        .send(ALICE, &SetCreativeModeSlot { slot: 36, item });
    field.quiet();
    let at = field.target();
    field.server.send(ALICE, &use_on(at.x, at.y - 1, at.z));
    field.server.state.tick();
    assert_eq!(field.server.state.world.block(at.x, at.y, at.z), Some(1));
    let centre = [at.x, at.y, at.z].map(|cell| f64::from(cell) + 0.5);
    let place = ("block.stone.place".to_owned(), centre, 1.0, 0.8);
    assert_eq!(noticed(&field.bob, at, digger).sounds, [place]);
    assert!(noticed(&field.alice, at, digger).sounds.is_empty());

    field.dig(START_DIG);
    field.server.state.tick();
    assert_eq!(field.server.state.world.block(at.x, at.y, at.z), Some(0));
    assert_eq!(noticed(&field.bob, at, digger).broken, 1);
    assert_eq!(noticed(&field.alice, at, digger).broken, 0);
}

/// The real player made a step every 7 or 8 ticks at 0.2158 blocks a tick, every 5.9 at 0.2806, and
/// none while it sneaked.
#[test]
fn steps_are_heard_by_the_others_near() {
    for (step, sneaks, gaps) in [
        (0.2158, false, 7..=8),
        (0.2806, false, 5..=6),
        (0.0647, true, 0..=0),
    ] {
        let mut field = Field::new(PlayerMode::Survival, 40.0);
        let at = field.target();
        let digger = field.server.session(ALICE).entity_id();
        if sneaks {
            field.server.send(ALICE, &PlayerInput { inputs: 0x20 });
        }
        let mut steps: Vec<u64> = Vec::new();
        for tick in 1..=50u64 {
            let along = tick as f64 * step;
            field.go(0.0, along, true);
            field.server.state.tick();
            for (name, place, volume, pitch) in noticed(&field.bob, at, digger).sounds {
                assert_eq!(name, "block.grass.step");
                assert_eq!((volume, pitch), (0.15, 1.0));
                let z = f64::from(FIELD_Z) + 0.5 + along;
                assert!((place[2] - z).abs() <= 0.126, "{place:?} and {z}");
                steps.push(tick);
            }
            assert!(noticed(&field.alice, at, digger).sounds.is_empty());
            let away = f64::from(FIELD_Z) + 2.5 + 40.0 - f64::from(FIELD_Z) - 0.5 - along;
            assert!(away > EARSHOT);
            assert!(
                noticed(&field.carol, at, digger).sounds.is_empty(),
                "{away} away"
            );
        }
        if sneaks {
            assert!(steps.is_empty(), "{steps:?}");
            continue;
        }
        assert!(steps.len() >= 50 / *gaps.end() as usize - 1, "{steps:?}");
        for two in steps.windows(2) {
            assert!(gaps.contains(&(two[1] - two[0])), "{steps:?}");
        }
    }
}

#[test]
fn the_others_hear_a_hard_landing() {
    let trace: Value = serde_json::from_str(NOISES).unwrap();
    for case in trace["falls"].as_array().unwrap() {
        let height = case["height"].as_f64().unwrap();
        let mut field = Field::new(PlayerMode::Survival, 5.0);
        let (at, digger) = (field.target(), field.server.session(ALICE).entity_id());
        // The confirmed teleport sets the fall back, as at the beginning of the recording.
        field.server.send(
            ALICE,
            &command(&format!(
                "tp @s {}.5 {} {}.5",
                FIELD_X,
                f64::from(field.server.y) + height,
                FIELD_Z
            )),
        );
        field
            .server
            .send(ALICE, &ConfirmTeleport { teleport_id: 2 });
        field.go(height, 0.0, false);
        field.server.state.tick();
        field.quiet();
        let mut heard = Vec::new();
        let steps = (height / 0.5) as i32;
        for left in (0..steps).rev() {
            field.go(f64::from(left) * 0.5, 0.0, left == 0);
            field.server.state.tick();
            heard.extend(noticed(&field.bob, at, digger).sounds);
            assert!(
                noticed(&field.alice, at, digger).sounds.is_empty(),
                "{height}"
            );
        }
        let heard: Vec<(String, f32, f32)> = heard
            .into_iter()
            .map(|(name, _, volume, pitch)| (name, volume, pitch))
            .collect();
        // The recording was made on stone, this world is grass.
        let real: Vec<(String, f32, f32)> = case["bob"]
            .as_array()
            .unwrap()
            .iter()
            .map(|said| {
                let number = |part: usize| said[part].as_f64().unwrap() as f32;
                let name = said[0].as_str().unwrap().replace(".stone.", ".grass.");
                (name, number(1), number(2))
            })
            .collect();
        assert_eq!(heard, real, "a fall of {height}");
    }
}
