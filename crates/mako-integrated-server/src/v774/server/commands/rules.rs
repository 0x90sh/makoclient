//! `/gamerule` (`1.21.11-game-rules`, run 53168376797).

use mako_protocol::Packet;
use mako_protocol::v774::entities::clientbound::EntityEvent;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::CommandProperties;
use mako_protocol::v774::play::clientbound::GameEvent;

use super::super::State;
use super::node::{Node, argument, parser, word};
use super::words::{Parsed, Words, unknown_word};
use super::{Entry, Ready, change, one};
use crate::v774::commands::{string, tr};
use crate::v774::rules::{Kind, Rule};
use crate::v774::session::Phase;

const EVENT_IMMEDIATE_RESPAWN: u8 = 11;
const EVENT_LIMITED_CRAFTING: u8 = 12;
const EVENT_REDUCED_DEBUG_INFO: i8 = 22;
const EVENT_FULL_DEBUG_INFO: i8 = 23;

pub(super) const ENTRIES: &[Entry] = &[Entry {
    names: &["gamerule"],
    everybody: false,
    tree,
    read,
}];

fn tree(name: &'static str) -> Node {
    let names = Rule::all().flat_map(|rule| {
        [rule.name(), rule.full_name()]
            .map(|name| word(name, crate::fault() != 5, vec![value(rule)]))
    });
    word(name, false, names.collect())
}

fn value(rule: Rule) -> Node {
    let (parser, properties) = match rule.kind() {
        Kind::Truth(_) if crate::fault() == 4 => {
            let (min, max) = (Some(0), Some(1));
            (parser::INTEGER, CommandProperties::Int { min, max })
        }
        Kind::Truth(_) => (parser::BOOL, CommandProperties::None),
        Kind::Number { min, max, .. } => {
            let max = (max < i32::MAX && crate::fault() != 3).then_some(max);
            let min = Some(min).filter(|_| crate::fault() != 3);
            (parser::INTEGER, CommandProperties::Int { min, max })
        }
    };
    argument("value", parser, properties, true, Vec::new())
}

fn read(words: &mut Words<'_>, _: &State) -> Parsed<Ready> {
    let (at, word) = words.need()?;
    let Some(rule) = Rule::named(word) else {
        return unknown_word(at);
    };
    if words.peek().is_none() {
        return Ok(Box::new(move |state, _, _| {
            let value = state.config.rules.number(rule);
            one(line("query", rule, value))
        }));
    }
    let value = match rule.kind() {
        Kind::Truth(_) => i32::from(words.truth()?),
        Kind::Number { min, max, .. } => words.whole_within(min, max)?,
    };
    Ok(Box::new(move |state, _, _| {
        state.set_rule(rule, value);
        change(line("set", rule, value))
    }))
}

fn line(what: &str, rule: Rule, value: i32) -> Nbt {
    let with = vec![string(rule.name()), Nbt::String(rule.shown(value))];
    tr(&format!("commands.gamerule.{what}"), with)
}

impl State {
    fn set_rule(&mut self, rule: Rule, value: i32) {
        if !self.config.rules.set(rule, value) {
            return;
        }
        let rules = self.config.rules;
        for peer in self.peers.values_mut() {
            if crate::fault() != 11 {
                peer.session.set_rules(rules);
            }
        }
        if crate::fault() != 10
            && let Some(target) = &mut self.save
        {
            target.meta.rules.rules = rules;
        }
        self.tell_rule(rule, value);
    }

    /// Clients hear of the rules they act by, also when one is set to what it was. Who comes later
    /// gets them with the Login packet.
    fn tell_rule(&mut self, rule: Rule, value: i32) {
        let reason = match rule {
            Rule::ImmediateRespawn => EVENT_IMMEDIATE_RESPAWN,
            Rule::LimitedCrafting => EVENT_LIMITED_CRAFTING,
            Rule::ReducedDebugInfo => return self.tell_debug_info(value != 0),
            _ => return,
        };
        let value = value as f32;
        if let Ok(payload) = (GameEvent { reason, value }).encode() {
            self.broadcast(&[payload]);
        }
    }

    fn tell_debug_info(&self, reduced: bool) {
        let status = if reduced {
            EVENT_REDUCED_DEBUG_INFO
        } else {
            EVENT_FULL_DEBUG_INFO
        };
        let players = self.peers.values();
        for peer in players.filter(|peer| peer.session.phase() == Phase::Play) {
            let entity_id = peer.session.entity_id() + i32::from(crate::fault() == 42);
            if let Ok(payload) = (EntityEvent { entity_id, status }).encode() {
                let _ = peer.tx.send(payload);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::packet_id;
    use mako_protocol::v774::entities::serverbound::ContainerClick;
    use mako_protocol::v774::play::clientbound::Login;

    use super::super::super::hostile_tests::{OWNER, Server, command, config};
    use super::*;
    use crate::v774::guests::Guest;
    use crate::v774::session::PlayerMode;

    const GUEST: u64 = 2;

    #[test]
    fn only_a_guest_with_commands_changes_a_rule() {
        for commands in [false, true] {
            let mut server = Server::new(config());
            let known = Guest::new("Guest".into(), None);
            let _guest = server.guest_known(known, GUEST, PlayerMode::Survival, commands);
            server.send(GUEST, &command("gamerule pvp false"));
            assert_eq!(server.state.config.rules.truth(Rule::Pvp), !commands);
            server.send(OWNER, &command("gamerule raids false"));
            assert!(!server.state.config.rules.truth(Rule::Raids));
        }
    }

    fn all<P: Packet>(came: impl Iterator<Item = Vec<u8>>) -> Vec<P> {
        came.filter(|payload| packet_id(payload).is_ok_and(|id| id == P::ID))
            .map(|payload| P::decode(&payload).unwrap())
            .collect()
    }

    /// As the real server tells its players (run 53168376797).
    #[test]
    fn a_guest_of_an_open_world_gets_the_rules_with_the_login() {
        let mut server = Server::new(config());
        for rule in [
            "immediate_respawn",
            "reduced_debug_info",
            "limited_crafting",
        ] {
            server.send(OWNER, &command(&format!("gamerule {rule} true")));
        }
        let known = Guest::new("Guest".into(), None);
        let guest = server.guest_known(known, GUEST, PlayerMode::Survival, false);
        let login = all::<Login>(guest.rx.try_iter()).remove(0);
        assert!(!login.respawn_screen && login.reduced_debug_info && login.limited_crafting);
    }

    /// Recorded: the air goes down to -20, starts again at 0, and everybody hears the gasp.
    #[test]
    fn the_air_runs_out_without_drowning_damage() {
        const GASP: i8 = 67;
        let mut server = Server::new(config());
        let y = server.y;
        server.send(OWNER, &command("gamerule drowning_damage false"));
        let water = format!("fill 0 {y} 0 0 {} 0 water", y + 2);
        server.send(OWNER, &command(&water));
        server.send(OWNER, &command(&format!("tp 0.5 {y} 0.5")));
        server.owner.try_iter().for_each(drop);
        for _ in 0..330 {
            server.state.tick();
        }
        let events = all::<EntityEvent>(server.owner.try_iter());
        let own = server.session(OWNER).entity_id();
        let gasps = events
            .iter()
            .filter(|event| (event.entity_id, event.status) == (own, GASP));
        assert_eq!(gasps.count(), 1);
        let vitals = server.session(OWNER).vitals();
        assert_eq!((vitals.health, vitals.air), (20.0, -10));
    }

    #[test]
    fn a_stack_on_the_cursor_is_kept_through_a_death() {
        let mut server = Server::new(config());
        server.send(OWNER, &command("gamerule keep_inventory true"));
        server.send(OWNER, &command("give @s stone 5"));
        let pick_up = ContainerClick {
            container_id: 0,
            state_id: server.session(OWNER).inventory().player_state_id,
            slot: 36,
            button: 0,
            mode: 0,
            changed_slots: Vec::new(),
            cursor: None,
        };
        server.send(OWNER, &pick_up);
        assert_eq!(server.session(OWNER).inventory().cursor.count, 5);
        server.send(OWNER, &command("kill @s"));
        let inventory = server.session(OWNER).inventory();
        let held: i32 = inventory.player_slots.iter().map(|slot| slot.count).sum();
        assert_eq!((held, inventory.cursor.count), (5, 0));
        assert_eq!(server.state.items.len(), 0);
    }
}
