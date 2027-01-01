//! A guest dresses, waves, sneaks, swims, glides, sleeps, dies and comes back as another did in the
//! real client's open world, and everybody has to see the same at the same tick
//! (`tools/lan-looks.py`; Oracle traces run 52835020315 from `scenarios/1.21.11-lan-guests-looks`).

mod fights;
mod messages;
mod others;
mod waypoints;

use mako_protocol::v774::entities::clientbound::{
    EntityEvent, PlayerInfoUpdate, RemoveEntities, SpawnEntity,
};
use mako_protocol::v774::entities::serverbound::PlayerCommand;
use mako_protocol::v774::hud::clientbound::Animate;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::serverbound::{
    ChatCommand, ClientCommand, ConfirmTeleport, MovePlayerPos, PlayerInput, SwingArm,
};
use mako_protocol::v774::slot::DataComponent;
use mako_protocol::v774::slot::clientbound::SetEquipment;
use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
use mako_world_v774::ItemRegistry;
use serde_json::Value;

use super::super::guests::{Account, Guest as Known};
use super::hostile_tests::{Guest, Server, config};
use super::*;

const TRACE: &str = include_str!("../../../../mako-difftest/traces/1.21.11-lan-looks/looks.json");
const BOB: u64 = 2;
const ALICE: u64 = 3;
const LATE: u64 = 4;

/// Our host has no command or no meal for these, the last of which heals. It shows everybody to everybody however far away
/// they are, where the real one stops. Two packets of the keys in one tick, which no client sends,
/// show up in two ticks there.
const LEFT_OUT: [&str; 10] = [
    "/effect",
    "/damage",
    "/tp Alice 6.5",
    "eat",
    "stop eating",
    "hold up the shield",
    "take down the shield",
    "/gamemode adventure",
    "/tp Alice 40.5",
    "sneak and stand up at once",
];

/// What somebody hears about the body of a player.
#[derive(Debug, Clone, PartialEq)]
enum Heard {
    Spawn,
    Gone,
    Swing(u8),
    Event(i8),
    Hat(bool),
    Mode(i32),
    Data(Vec<(u8, EntityDataValue)>),
    /// Slot, item and count.
    Wears(Vec<(u8, i32, i32)>),
}

fn heard(payload: &[u8], who: i32, uuid: u128) -> Option<Heard> {
    match packet_id(payload).unwrap() {
        SpawnEntity::ID => {
            let spawn = SpawnEntity::decode(payload).unwrap();
            (spawn.entity_id == who).then_some(Heard::Spawn)
        }
        RemoveEntities::ID => {
            let removed = RemoveEntities::decode(payload).unwrap();
            removed.entity_ids.contains(&who).then_some(Heard::Gone)
        }
        Animate::ID => {
            let swing = Animate::decode(payload).unwrap();
            (swing.entity_id == who).then_some(Heard::Swing(swing.animation))
        }
        EntityEvent::ID => {
            let event = EntityEvent::decode(payload).unwrap();
            let shown = event.entity_id == who && matches!(event.status, 3 | 55 | 60);
            shown.then_some(Heard::Event(event.status))
        }
        PlayerInfoUpdate::ID => {
            let info = PlayerInfoUpdate::decode(payload).unwrap();
            let entry = info.entries.iter().find(|entry| entry.uuid == uuid)?;
            match info.actions {
                0x80 => entry.show_hat.map(Heard::Hat),
                0x04 => entry.game_mode.map(Heard::Mode),
                _ => None,
            }
        }
        SetEntityData::ID => {
            let data = SetEntityData::decode(payload).unwrap();
            let told = data.entries.into_iter();
            // Without meals and effects, and without the health in between that comes of them.
            let told = told.filter(|entry| match entry.value {
                EntityDataValue::Float(health) => health == 0.0 || health == 20.0,
                _ => matches!(entry.index, 0 | 6 | 14 | 15 | 16),
            });
            let told: Vec<_> = told.map(|entry| (entry.index, entry.value)).collect();
            (data.entity_id == who && !told.is_empty()).then_some(Heard::Data(told))
        }
        SetEquipment::ID => {
            let worn = SetEquipment::decode(payload).unwrap();
            let slots = worn.slots.into_iter();
            let slots = slots.map(|(slot, stack)| (slot, stack.item_id, stack.count));
            (worn.entity_id == who).then(|| Heard::Wears(slots.collect()))
        }
        _ => None,
    }
}

fn bytes(hex: &Value) -> Vec<u8> {
    let byte = |two: &[u8]| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap();
    hex.as_str()
        .unwrap()
        .as_bytes()
        .chunks(2)
        .map(byte)
        .collect()
}

fn recorded(trace: &Value, name: &str) -> Vec<(u64, Heard)> {
    let who = i32::try_from(trace["alice"].as_i64().unwrap()).unwrap();
    let uuid = uuid(trace, "Alice");
    let line = |line: &Value| {
        let id = match line[1].as_str().unwrap() {
            "spawn" => SpawnEntity::ID,
            "remove" => RemoveEntities::ID,
            "animate" => Animate::ID,
            "event" => EntityEvent::ID,
            "info" => PlayerInfoUpdate::ID,
            "data" => SetEntityData::ID,
            _ => SetEquipment::ID,
        };
        let mut payload = vec![u8::try_from(id).unwrap()];
        payload.extend(bytes(&line[2]));
        Some((line[0].as_u64().unwrap(), heard(&payload, who, uuid)?))
    };
    let lines = trace["heard"][name].as_array().unwrap().iter();
    lines.filter_map(line).collect()
}

fn uuid(trace: &Value, name: &str) -> u128 {
    u128::from_str_radix(trace["players"][name].as_str().unwrap(), 16).unwrap()
}

/// The blocks of the scene, and the items by the numbers of the recording.
fn open(trace: &Value) -> Server {
    let mut config = config();
    let names = (0..1400).map(|id| match id {
        862 => "minecraft:elytra".to_owned(),
        _ => format!("minecraft:item_{id}"),
    });
    let listing = names.map(|name| (name, 64, serde_json::Map::new()));
    config.items = Arc::new(ItemRegistry::from_listing(listing));
    let mut server = Server::owned_by("MakoOracle", uuid(trace, "MakoOracle"), config);
    let peaceful = super::super::mobs::Difficulty::Peaceful;
    server.state.set_difficulty(peaceful);
    let mut fill = |from: [i32; 3], to: [i32; 3], state: u32| {
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    server.state.set_block(BlockPos { x, y, z }, state);
                }
            }
        }
    };
    let (stone, water, slab, foot, head) = (1, 86, 96, 100, 101);
    fill([-8, 3, -8], [24, 3, 24], stone);
    fill([11, 0, -3], [15, 3, 3], stone);
    fill([12, 1, -2], [14, 3, 2], water);
    fill([-6, 5, 0], [-6, 5, 0], stone);
    fill([-3, 5, 0], [-3, 5, 0], slab);
    fill([3, 4, 4], [3, 4, 4], foot);
    fill([3, 4, 5], [3, 4, 5], head);
    server
}

fn join(server: &mut Server, trace: &Value, id: u64, name: &str) -> Guest {
    let account = Account {
        uuid: uuid(trace, name),
        properties: Vec::new(),
    };
    let known = Known::new(name.into(), Some(account));
    server.guest_known(known, id, PlayerMode::Survival, true)
}

/// Alice goes where she was put, as every client does.
fn arrive(server: &mut Server, alice: &Guest) -> Vec<Vec<u8>> {
    let got: Vec<Vec<u8>> = alice.rx.try_iter().collect();
    for payload in &got {
        if packet_id(payload).unwrap() == play_cb::SyncPosition::ID {
            let teleport_id = play_cb::SyncPosition::decode(payload).unwrap().teleport_id;
            server.send(ALICE, &ConfirmTeleport { teleport_id });
        }
    }
    got
}

#[test]
fn everybody_sees_what_they_saw_in_the_real_hosts_world() {
    let trace: Value = serde_json::from_str(TRACE).unwrap();
    let mut server = open(&trace);
    let bob = join(&mut server, &trace, BOB, "Bob");
    let alice = join(&mut server, &trace, ALICE, "Alice");
    for (id, place) in [(BOB, "Bob 2.5 4 9.5"), (ALICE, "Alice 8.5 4 9.5")] {
        let command = format!("tp {place}");
        server.send(id, &ChatCommand { command });
    }
    arrive(&mut server, &alice);
    let [x, y, z] = [8.5, 4.0, 9.5];
    server.send(ALICE, &MovePlayerPos { x, y, z, flags: 1 });
    for _ in 0..3 {
        server.state.tick();
    }
    let ears = [&bob, &alice];
    for ear in ears {
        ear.rx.try_iter().for_each(drop);
    }

    let me = server.state.peers[&ALICE].session.entity_id();
    let uuid = uuid(&trace, "Alice");
    let steps = trace["steps"].as_array().unwrap();
    let left_out = |name: &str| LEFT_OUT.iter().any(|step| name.starts_with(step));
    let last = steps.last().unwrap()[0].as_u64().unwrap() + 40;
    let late_comes = trace["late"].as_u64().unwrap();
    let mut late = None;
    let mut far_away = false;
    let mut ours: [Vec<(u64, Heard)>; 3] = Default::default();
    let mut waiting = steps.iter().peekable();
    // The ticks in which something of what was left out can be heard, and those in which it is up to
    // chance what she picks up again after her death.
    let (mut quiet, mut picks_up) = (Vec::new(), Vec::new());
    let (mut leaving_out, mut picking_up) = (false, false);
    for tick in 1..=last {
        while let Some(step) = waiting.next_if(|step| step[0].as_u64().unwrap() == tick) {
            let name = step[1].as_str().unwrap();
            far_away = name.starts_with("/tp Alice 40.5") || far_away && name.starts_with("/tp");
            leaving_out = far_away || left_out(name);
            picking_up = name == "come back" || picking_up && !name.starts_with("/gamemode");
            if leaving_out {
                continue;
            }
            for packet in step[2].as_array().unwrap() {
                let mut payload = vec![u8::try_from(packet[0].as_u64().unwrap()).unwrap()];
                payload.extend(bytes(&packet[1]));
                server.give(ALICE, payload);
            }
        }
        if leaving_out {
            quiet.push(tick);
        }
        if picking_up {
            picks_up.push(tick);
        }
        if tick == late_comes {
            late = Some(join(&mut server, &trace, LATE, "Late"));
        }
        server.state.tick();
        let mut news: Vec<Vec<u8>> = late.iter().flat_map(|late| late.rx.try_iter()).collect();
        // The numbers of the packets mean something else before the game.
        let login = |payload: &Vec<u8>| packet_id(payload).unwrap() == play_cb::Login::ID;
        if let Some(at) = news.iter().position(login) {
            news.drain(..at);
        }
        let got = [
            bob.rx.try_iter().collect(),
            arrive(&mut server, &alice),
            news,
        ];
        for (ours, got) in ours.iter_mut().zip(got) {
            let new = got.iter().filter_map(|p| heard(p, me, uuid));
            ours.extend(new.map(|heard| (tick, heard)));
        }
    }
    let compared = |heard: &(u64, Heard)| {
        let by_chance = matches!(heard.1, Heard::Wears(_)) && picks_up.contains(&heard.0);
        !by_chance && !quiet.contains(&heard.0)
    };
    let [bob, alice, late] = ours;
    for (name, mut ours) in [("Bob", bob), ("Alice", alice)] {
        let mut real = recorded(&trace, name);
        ours.retain(compared);
        real.retain(compared);
        // The real host tells the others twice in a row about the body of a new life.
        real.dedup_by(|next, heard| next == heard && matches!(next.1, Heard::Data(_)));
        for (ours, real) in ours.iter().zip(&real) {
            assert_eq!(ours, real, "{name}");
        }
        assert_eq!(ours.len(), real.len(), "{name}");
        assert!(ours.len() > 50, "{name}");
    }
    let dressed_and_sneaking = [
        Heard::Spawn,
        Heard::Data(vec![
            (0, EntityDataValue::Byte(10)),
            (6, EntityDataValue::Pose(5)),
            (9, EntityDataValue::Float(20.0)),
            (16, EntityDataValue::Byte(127)),
        ]),
        Heard::Wears(vec![(0, 931, 1), (4, 971, 1), (5, 357, 1)]),
    ];
    let late: Vec<Heard> = late.into_iter().map(|(_, heard)| heard).collect();
    assert_eq!(late[..3], dressed_and_sneaking);
}

/// The owner's world with one guest in it, on whom the tests below look from the owner's side.
struct Pair {
    server: Server,
    guest: Guest,
    who: i32,
}

impl Pair {
    fn new(mode: PlayerMode) -> Self {
        let mut server = Server::owned_by("Owner", 7, config());
        let peaceful = super::super::mobs::Difficulty::Peaceful;
        server.state.set_difficulty(peaceful);
        let guest = server.guest_known(Known::new("Guest".into(), None), BOB, mode, true);
        server.state.tick();
        server.owner.try_iter().for_each(drop);
        let who = server.state.peers[&BOB].session.entity_id();
        Self { server, guest, who }
    }

    fn send(&mut self, packet: &impl Packet) {
        self.server.send(BOB, packet);
    }

    fn tick(&mut self) -> Vec<Heard> {
        self.server.state.tick();
        self.heard()
    }

    fn heard(&self) -> Vec<Heard> {
        let said: Vec<Vec<u8>> = self.server.owner.try_iter().collect();
        said.iter()
            .filter_map(|payload| heard(payload, self.who, 0))
            .collect()
    }
}

#[test]
fn fire_does_not_end_a_sprint_for_the_others() {
    let mut pair = Pair::new(PlayerMode::Survival);
    pair.send(&PlayerCommand {
        entity_id: 0,
        action: 1,
        jump_boost: 0,
    });
    pair.send(&PlayerInput { inputs: 0x20 });
    let flags = |flags| vec![Heard::Data(vec![(0, EntityDataValue::Byte(flags))])];
    assert_eq!(pair.tick(), flags(2 | 8));
    let [x, y, z] = pair.server.state.peers[&BOB].session.position();
    let [x, y, z] = [x, y, z].map(|v| v.floor() as i32);
    pair.server.state.set_block(BlockPos { x, y, z }, 97);
    let burning = (0..40).flat_map(|_| pair.tick()).collect::<Vec<_>>();
    assert!(burning.contains(&flags(1 | 2 | 8)[0]), "{burning:?}");
}

/// A guest asks for a thousand swings a tick, and for a stack that is larger than most chunks.
#[test]
fn a_guest_cannot_flood_the_others_with_its_looks() {
    let mut pair = Pair::new(PlayerMode::Creative);
    for _ in 0..10 {
        for _ in 0..1000 {
            pair.send(&SwingArm { hand: 0 });
        }
        pair.send(&SwingArm { hand: 7 });
        pair.tick();
    }
    for hand in 0..1000 {
        pair.send(&SwingArm { hand: hand % 3 });
    }
    assert!(pair.heard().len() <= 5);

    let name = |size: usize| Nbt::String("x".repeat(size));
    let mut stack = Slot::empty();
    (stack.item_id, stack.count) = (1, 3);
    for (size, told) in [(100, true), (32_000, true), (40_000, false)] {
        stack.added = vec![
            DataComponent::CustomName(name(size)),
            DataComponent::ItemName(name(size)),
        ];
        let item = stack.clone();
        pair.send(&SetCreativeModeSlot { slot: 36, item });
        pair.server.state.tick();
        let said: Vec<Vec<u8>> = pair.server.owner.try_iter().collect();
        let mut worn = said.iter().filter_map(|p| SetEquipment::decode(p).ok());
        let (slot, shown) = worn.next().unwrap().slots.remove(0);
        assert_eq!((slot, shown.item_id, shown.count), (0, 1, 3));
        assert_eq!(shown.added.is_empty(), !told, "{size}");
    }
}

/// Who comes while others walk sees them where they are, also after their next steps.
#[test]
fn a_newcomer_is_told_where_the_moves_of_the_others_start() {
    let mut pair = Pair::new(PlayerMode::Survival);
    let [x, y, z] = pair.server.state.peers[&BOB].session.position();
    let step = |pair: &mut Pair, x: f64| pair.send(&MovePlayerPos { x, y, z, flags: 1 });
    step(&mut pair, x + 0.25);
    let known = Known::new("Late".into(), None);
    let late = pair
        .server
        .guest_known(known, LATE, PlayerMode::Survival, false);
    let spawn = late
        .rx
        .try_iter()
        .filter_map(|p| SpawnEntity::decode(&p).ok());
    let mut seen = spawn.into_iter().find(|spawn| spawn.entity_id == pair.who);
    let seen = &mut seen.as_mut().unwrap().position[0];
    for steps in 2..=4 {
        pair.server.state.tick();
        step(&mut pair, x + 0.25 * f64::from(steps));
    }
    pair.server.state.tick();
    for payload in late.rx.try_iter() {
        if let Ok(moved) = ent_cb::MoveEntityPos::decode(&payload)
            && moved.entity_id == pair.who
        {
            *seen += f64::from(moved.dx) / POSITION_QUANTUM;
        }
    }
    assert_eq!(*seen, x + 1.0);
}

#[test]
fn a_dead_player_is_gone_for_newcomers_too_until_it_comes_back() {
    let mut pair = Pair::new(PlayerMode::Survival);
    let command = "kill @s".into();
    pair.send(&ChatCommand { command });
    let heard: Vec<Heard> = (0..25).flat_map(|_| pair.tick()).collect();
    assert_eq!(heard.last(), Some(&Heard::Gone), "{heard:?}");
    let known = Known::new("Late".into(), None);
    let late = pair
        .server
        .guest_known(known, LATE, PlayerMode::Survival, false);
    let sees = |pair: &Pair| {
        let mut said = late.rx.try_iter();
        said.any(|p| SpawnEntity::decode(&p).is_ok_and(|spawn| spawn.entity_id == pair.who))
    };
    assert!(!sees(&pair));
    pair.send(&ClientCommand { action: 0 });
    assert_eq!(pair.tick()[0], Heard::Spawn);
    assert!(sees(&pair));
}

#[test]
fn everybody_hears_the_pings_of_all_every_thirty_seconds() {
    let mut pair = Pair::new(PlayerMode::Survival);
    let mut told = Vec::new();
    for tick in 2..=1300 {
        pair.server.state.tick();
        for ear in [&pair.server.owner, &pair.guest.rx] {
            let infos = ear
                .try_iter()
                .filter_map(|p| PlayerInfoUpdate::decode(&p).ok());
            told.extend(
                infos
                    .filter(|info| info.actions == 0x10)
                    .map(|info| (tick, info.entries.len())),
            );
        }
    }
    assert_eq!(told, [(601, 2), (601, 2), (1202, 2), (1202, 2)]);
}
