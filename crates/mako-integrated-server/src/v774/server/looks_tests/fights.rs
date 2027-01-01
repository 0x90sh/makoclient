//! Players who hit each other, against bots that did the same on the real 1.21.11 server
//! (`tools/server-probe/lanpvp.py`, parts `charge`, `blows`, `sweep` and `reach`): what a blow costs,
//! where it pushes and what everybody hears of it, in order.

use mako_protocol::v774::entities::clientbound::{HurtAnimation, SetEntityMotion};
use mako_protocol::v774::hud::SoundHolder;
use mako_protocol::v774::hud::clientbound::{DamageEvent, Sound};
use mako_protocol::v774::play::clientbound::LevelParticles;
use mako_protocol::v774::play::serverbound::MovePlayerPosRot;

use super::*;
use crate::v774::server::hostile_tests::command;
use crate::v774::session::Distances;

const TRACE: &str =
    include_str!("../../../../../mako-difftest/traces/1.21.11-lan-fights/blows.json");
/// In the order they came, so that they have the numbers they had on the real server.
const NAMES: [&str; 5] = ["Alice", "Bob", "Carol", "Dan", "Eve"];
const DAMAGE_PLAYER_ATTACK: i32 = 34;
/// The ground the recording was made on is at the same height as the one of our flat world.
const FLOOR: i32 = -60;
/// The slots of the player's own window: main hand, head, chest, legs and feet.
const HAND: i16 = 36;
/// Everybody is rested and nobody new in the world any more.
const REST: usize = 70;
/// Positions travel in eighths of a block, motions in steps of about 0.00006.
const NEAR: f64 = 2.0e-4;

/// The numbers of the sounds and particles of a fight in the game's registries report.
const SOUNDS: [(i32, &str); 8] = [
    (1241, "entity.player.attack.crit"),
    (1242, "entity.player.attack.knockback"),
    (1243, "entity.player.attack.nodamage"),
    (1244, "entity.player.attack.strong"),
    (1245, "entity.player.attack.sweep"),
    (1246, "entity.player.attack.weak"),
    (1250, "entity.player.death"),
    (1251, "entity.player.hurt"),
];
const PARTICLES: [(i32, &str); 2] = [(7, "damage_indicator"), (65, "sweep_attack")];

/// One thing somebody hears: what it is, and its numbers.
#[derive(Debug, Clone)]
struct Said(String, Vec<f64>);

impl PartialEq for Said {
    fn eq(&self, other: &Self) -> bool {
        let near = |(one, two): (&f64, &f64)| (one - two).abs() <= NEAR;
        self.0 == other.0 && self.1.len() == other.1.len() && self.1.iter().zip(&other.1).all(near)
    }
}

fn name_of(id: i32) -> String {
    let name = usize::try_from(id - 1).ok().and_then(|at| NAMES.get(at));
    name.map_or_else(|| id.to_string(), |name| (*name).to_owned())
}

/// An angle as the real server tells it or a whole turn away, from 0 to 360.
fn turned(angle: f64) -> f64 {
    (angle * 100.0).round().rem_euclid(36_000.0) / 100.0
}

/// What a payload says about a fight to player `own`, if anything.
fn said(payload: &[u8], own: &str) -> Option<Said> {
    match packet_id(payload).unwrap() {
        DamageEvent::ID => {
            let hurt = DamageEvent::decode(payload).unwrap();
            assert_eq!(hurt.source_cause_id, hurt.source_direct_id);
            assert_eq!(hurt.source_type_id, DAMAGE_PLAYER_ATTACK);
            let by = name_of(hurt.source_cause_id.unwrap());
            Some(Said(
                format!("hurt {} {by}", name_of(hurt.entity_id)),
                vec![],
            ))
        }
        HurtAnimation::ID => {
            let tilt = HurtAnimation::decode(payload).unwrap();
            assert_eq!(name_of(tilt.entity_id), own);
            Some(Said("tilt".into(), vec![turned(f64::from(tilt.yaw))]))
        }
        SetEntityMotion::ID => {
            let push = SetEntityMotion::decode(payload).unwrap();
            (name_of(push.entity_id) == own).then(|| Said("push".into(), push.velocity.0.to_vec()))
        }
        Sound::ID => {
            let sound = Sound::decode(payload).unwrap();
            let name = match &sound.sound {
                SoundHolder::Registry(id) => {
                    let known = SOUNDS.iter().find(|(known, _)| known == id)?;
                    known.1.to_owned()
                }
                SoundHolder::Direct(direct) => {
                    direct.name.trim_start_matches("minecraft:").to_owned()
                }
            };
            name.starts_with("entity.player.").then(|| {
                assert_eq!((sound.volume, sound.pitch), (1.0, 1.0), "{name}");
                let at = [sound.x, sound.y, sound.z].map(|eighths| f64::from(eighths) / 8.0);
                Said(format!("sound {name}"), at.to_vec())
            })
        }
        LevelParticles::ID => {
            let cloud = LevelParticles::decode(payload).unwrap();
            let (_, name) = PARTICLES
                .iter()
                .find(|(known, _)| *known == cloud.particle.id)?;
            assert!(!cloud.long_distance && !cloud.always_show);
            let mut numbers = cloud.position.to_vec();
            numbers.extend(cloud.offset.map(f64::from));
            numbers.extend([f64::from(cloud.speed), f64::from(cloud.count)]);
            Some(Said(format!("particles {name}"), numbers))
        }
        Animate::ID => {
            let stars = Animate::decode(payload).unwrap();
            matches!(stars.animation, 4 | 5)
                .then(|| Said(format!("stars {}", name_of(stars.entity_id)), vec![]))
        }
        _ => None,
    }
}

fn numbers(from: &Value) -> Vec<f64> {
    let numbers = from.as_array().unwrap().iter();
    numbers.filter_map(Value::as_f64).collect()
}

/// What the recording has about a blow for everybody who is not hit.
fn recorded(line: &Value) -> Said {
    let words = line.as_array().unwrap().iter().filter_map(Value::as_str);
    Said(words.collect::<Vec<_>>().join(" "), numbers(line))
}

struct Ring {
    server: Server,
    guests: Vec<Guest>,
}

impl Ring {
    fn new(case: &Value) -> Self {
        let mut listed = vec!["air".to_owned()];
        let worn = |who: &str| case["worn"][who].as_array().cloned().unwrap_or_default();
        for name in NAMES {
            let worn = worn(name).into_iter().chain([case["hand"][name].clone()]);
            listed.extend(worn.filter_map(|item| item.as_str().map(str::to_owned)));
        }
        listed.retain(|item| !item.is_empty());
        let number = |item: &str| listed.iter().position(|listed| listed == item).unwrap() as i32;
        let mut config = config();
        config.distances = Some(Arc::new(Distances::new(2, 2)));
        let listing = listed
            .iter()
            .map(|name| (format!("minecraft:{name}"), 1, serde_json::Map::new()));
        config.items = Arc::new(ItemRegistry::from_listing(listing));
        let mut ring = Self {
            server: Server::owned_by(NAMES[0], 7, config),
            guests: Vec::new(),
        };
        assert_eq!(ring.server.y, FLOOR);
        let peaceful = super::super::super::mobs::Difficulty::Peaceful;
        ring.server.state.set_difficulty(peaceful);
        for (id, name) in (1u64..).zip(NAMES) {
            if case["at"][name].is_null() {
                continue;
            }
            if id > 1 {
                let known = Known::new(name.into(), None);
                let mode = PlayerMode::Survival;
                ring.guests
                    .push(ring.server.guest_known(known, id, mode, true));
            }
            assert_eq!(ring.server.session(id).entity_id(), id as i32);
            ring.server.send(id, &command("gamemode creative"));
            let hand = case["hand"][name].as_str().filter(|item| !item.is_empty());
            let worn = worn(name);
            let worn = (HAND - 31..).zip(worn.iter().filter_map(Value::as_str));
            for (slot, item) in worn.chain(hand.map(|item| (HAND, item))) {
                let mut stack = Slot::empty();
                (stack.item_id, stack.count) = (number(item), 1);
                let set = SetCreativeModeSlot { slot, item: stack };
                ring.server.send(id, &set);
            }
            let mode = case["mode"][name].as_str().unwrap_or("survival");
            ring.server.send(id, &command(&format!("gamemode {mode}")));
            let at = numbers(&case["at"][name]);
            let (x, y, z, yaw) = (at[0], at[1], at[2], at[3]);
            ring.server
                .send(id, &command(&format!("tp @s {x} {y} {z} {yaw} 0")));
            ring.server.send(id, &ConfirmTeleport { teleport_id: 1 });
            let stands = MovePlayerPosRot {
                x,
                y,
                z,
                yaw: yaw as f32,
                pitch: 0.0,
                flags: 1,
            };
            ring.server.send(id, &stands);
        }
        for _ in 0..REST {
            ring.server.state.tick();
        }
        ring.heard();
        ring
    }

    /// What everybody heard since the last time, by number.
    fn heard(&self) -> Vec<Vec<Said>> {
        let ears = std::iter::once(&self.server.owner).chain(self.guests.iter().map(|g| &g.rx));
        ears.zip(NAMES)
            .map(|(ear, own)| {
                ear.try_iter()
                    .filter_map(|payload| said(&payload, own))
                    .collect()
            })
            .collect()
    }

    fn health(&self) -> Vec<f32> {
        let players = 1..=self.guests.len() as u64 + 1;
        players
            .map(|id| self.server.session(id).vitals().health)
            .collect()
    }
}

fn check(case: &Value) {
    let name = &case["name"];
    let mut ring = Ring::new(case);
    let steps = case["steps"].as_array().unwrap();
    let mut blows = case["blows"].as_array().unwrap().iter().peekable();
    let last = steps.last().unwrap()[0].as_u64().unwrap();
    for tick in 0..=last {
        // Two blows of one tick are told one after the other.
        let mut later: Vec<(usize, Said)> = Vec::new();
        for step in steps.iter().filter(|step| step[0] == tick) {
            let who = NAMES.iter().position(|name| step[1] == *name).unwrap();
            let before = ring.health();
            ring.heard();
            for packet in step[2].as_array().unwrap() {
                let mut payload = vec![packet[0].as_u64().unwrap() as u8];
                payload.extend(bytes(&packet[1]));
                ring.server.give(who as u64 + 1, payload);
            }
            let is_blow = step[2][0][0] == 0x19;
            let Some(real) = blows.next_if(|_| is_blow) else {
                continue;
            };
            let after = ring.health();
            let mut ours = ring.heard();
            // Players who touch push each other all the time, and our host knows nothing of it.
            if case["touching"] == true {
                let told = ours.iter_mut();
                told.for_each(|said| said.retain(|said| said.0 != "push"));
            }
            for (at, player) in NAMES.iter().enumerate().take(before.len()) {
                let lost = real["lost"][*player].as_f64().unwrap_or(0.0) as f32;
                let ours = before[at] - after[at];
                assert!(
                    (ours - lost).abs() < 2.0e-4,
                    "{name}, tick {tick}: {player} loses {ours} and really {lost}"
                );
            }
            let heard: Vec<Said> = real["heard"]
                .as_array()
                .unwrap()
                .iter()
                .map(recorded)
                .collect();
            for (at, player) in NAMES.iter().enumerate().take(before.len()) {
                let mut real_heard = heard.clone();
                let victim = &real["victims"][*player];
                let hurt = format!("hurt {player} ");
                let own = real_heard.iter().position(|said| said.0.starts_with(&hurt));
                if let Some(own) = own {
                    // Who is hit hears no sound of its own pain, and is told of the push instead.
                    let sounds = real_heard.get(own + 1).is_some_and(|said| {
                        matches!(
                            said.0.as_str(),
                            "sound entity.player.hurt" | "sound entity.player.death"
                        )
                    });
                    if sounds {
                        real_heard.remove(own + 1);
                    }
                    let tilt = numbers(&victim["tilt"]);
                    let tilt = tilt
                        .iter()
                        .map(|yaw| Said("tilt".into(), vec![turned(*yaw)]));
                    let push = victim["push"].as_array().unwrap().iter();
                    let push = push.map(|push| Said("push".into(), numbers(push)));
                    let told: Vec<Said> = tilt.chain(push).collect();
                    real_heard.splice(own + 1..own + 1, told);
                }
                assert_eq!(
                    ours[at], real_heard,
                    "{name}, tick {tick}: what {player} hears"
                );
                if victim["later"].is_array() {
                    later.push((at, Said("push".into(), numbers(&victim["later"]))));
                }
            }
        }
        ring.server.state.tick();
        let ours = ring.heard();
        for (at, push) in later {
            assert!(
                ours[at].contains(&push),
                "{name}, tick {tick}: {} is pushed by {push:?} a tick later and not {:?}",
                NAMES[at],
                ours[at]
            );
        }
    }
    assert!(blows.next().is_none(), "{name}: a blow was not played");
}

/// Every case of the recording whose name begins with one of these.
fn check_all(beginnings: &[&str]) {
    let trace: Value = serde_json::from_str(TRACE).unwrap();
    let cases = trace["cases"].as_array().unwrap().iter();
    let mut checked = 0;
    for case in cases {
        let name = case["name"].as_str().unwrap();
        if beginnings.iter().any(|begins| name.starts_with(begins)) {
            check(case);
            checked += 1;
        }
    }
    assert!(checked > 0, "no case is named {beginnings:?}");
}

#[test]
fn a_sweep_takes_who_stands_beside_as_on_the_real_server() {
    check_all(&["sweep: "]);
}
