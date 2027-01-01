//! What a player can type after the slash in an own world. Which words there are, and what they
//! may be followed by, is the game's own command report; every answer is recorded
//! (`1.21.11-own-commands`, run 52155847355; `/fill` in `1.21.11-own-worlds`, run 52883437756).

use mako_protocol::v774::play::CommandProperties;

use super::super::State;
use super::node::{Node, message, players, word};
use super::who::Who;
use super::words::{Parsed, Words, wrong};

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Say(String),
    Me(String),
    /// `/msg`, `/tell` and `/w`.
    Whisper(Who, String),
    /// `/teammsg` and `/tm`.
    TellTeam,
}

impl Words<'_> {}

/// Understands a typed command, without its slash. `full_rights` is false where the world does
/// not allow commands: then only the ones for everybody exist.
pub fn parse(typed: &str, state: &State, full_rights: bool) -> Parsed<Command> {
    let mut words = Words::new(typed, full_rights);
    let (_, name) = words.take().unwrap_or((0, ""));
    let command = match name {
        "me" => return Ok(Command::Me(words.rest()?.into())),
        "msg" | "tell" | "w" => {
            let who = words.players()?;
            return Ok(Command::Whisper(who, words.rest()?.into()));
        }
        "teammsg" | "tm" => {
            words.rest()?;
            return Ok(Command::TellTeam);
        }
        _ if !full_rights => return Err(wrong("command.unknown.command", Vec::new(), 0)),
        "say" => return Ok(Command::Say(words.rest()?.into())),
        _ => return Err(wrong("command.unknown.command", Vec::new(), 0)),
    };
    words.finish()?;
    Ok(command)
}

pub(super) fn words(full_rights: bool) -> Vec<Node> {
    use CommandProperties as P;
    let mut list = vec![word("me", false, vec![message("action")])];
    for name in ["msg", "tell", "w"] {
        list.push(word(
            name,
            false,
            vec![players(false, vec![message("message")])],
        ));
    }
    for name in ["teammsg", "tm"] {
        list.push(word(name, false, vec![message("message")]));
    }
    if !full_rights {
        return list;
    }
    list.extend([word("say", false, vec![message("message")])]);
    list
}
