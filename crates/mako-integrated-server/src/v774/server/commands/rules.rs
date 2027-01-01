//! `/gamerule` (`1.21.11-game-rules`, run 53168376797).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::CommandProperties;

use super::super::State;
use super::node::{Node, argument, parser, word};
use super::words::{Parsed, Words, unknown_word};
use super::{Entry, Ready, change, one};
use crate::v774::commands::{string, tr};
use crate::v774::rules::{Kind, Rule};

pub(super) const ENTRIES: &[Entry] = &[Entry {
    names: &["gamerule"],
    everybody: false,
    tree,
    read,
}];

fn tree(name: &'static str) -> Node {
    let names = Rule::all().flat_map(|rule| {
        [rule.name(), rule.full_name()].map(|name| word(name, true, vec![value(rule)]))
    });
    word(name, false, names.collect())
}

fn value(rule: Rule) -> Node {
    let (parser, properties) = match rule.kind() {
        Kind::Truth(_) => (parser::BOOL, CommandProperties::None),
        Kind::Number { min, max, .. } => {
            let max = (max < i32::MAX).then_some(max);
            let min = Some(min);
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
        self.mobs.set_rules(rules);
        for peer in self.peers.values_mut() {
            peer.session.set_rules(rules);
        }
        if let Some(target) = &mut self.save {
            target.meta.rules.rules = rules;
        }
    }
}

#[cfg(test)]
mod tests {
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
}
