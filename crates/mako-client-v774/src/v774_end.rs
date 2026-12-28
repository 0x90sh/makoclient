//! Leaving the End through its portal. The server takes the player out of the world, says so with a
//! Game Event and waits until the client asks to be put back.

use mako_protocol::v774::play::clientbound::GameEvent;
use mako_protocol::v774::play::serverbound::{CLIENT_COMMAND_RESPAWN, ClientCommand};

/// Protocol wiki, Game Event 4 "Win game". A 1.21.11 server sends it with the value 0 and the real
/// client rolls the credits all the same (server stream run 52212023875).
const WIN_GAME: u8 = 4;

/// The answer the server waits for. There is no credits screen yet, so it goes out at once.
pub fn way_back(event: &GameEvent) -> Option<ClientCommand> {
    (event.reason == WIN_GAME).then_some(ClientCommand {
        action: CLIENT_COMMAND_RESPAWN,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_hears_from_whoever_leaves_the_end() {
        for value in [0.0, 1.0] {
            let answer = way_back(&GameEvent { reason: 4, value });
            assert_eq!(
                answer.map(|command| command.action),
                Some(CLIENT_COMMAND_RESPAWN)
            );
        }
        for reason in (0..=13).filter(|reason| *reason != 4) {
            assert!(way_back(&GameEvent { reason, value: 1.0 }).is_none());
        }
    }
}
