//! Leaving the End through its portal. The server takes the player out of the world, says so with a
//! Game Event and waits until the client asks to be put back.

use mako_protocol::v774::play::clientbound::GameEvent;
use mako_protocol::v774::play::serverbound::{CLIENT_COMMAND_RESPAWN, ClientCommand};

/// Protocol wiki, Game Event 4 "Win game". A 1.21.11 server sends it with the value 0 and the real
/// client rolls the credits all the same (server stream run 52212023875).
const WIN_GAME: u8 = 4;

/// Whether the client has asked to be put back and is not back yet.
#[derive(Debug, Default)]
pub struct WayBack {
    asked: bool,
}

impl WayBack {
    /// The answer the server waits for. There is no credits screen yet, so it goes out at once. A
    /// second event before the player is back gets none: the real client answers once when its
    /// credits close, however often it was told (`two_first`, server stream run 52301185765).
    pub fn answer(&mut self, event: &GameEvent) -> Option<ClientCommand> {
        if event.reason != WIN_GAME || std::mem::replace(&mut self.asked, true) {
            return None;
        }
        Some(ClientCommand {
            action: CLIENT_COMMAND_RESPAWN,
        })
    }

    /// The server has put the player into a world.
    pub fn arrived(&mut self) {
        self.asked = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answered(way_back: &mut WayBack, reason: u8, value: f32) -> bool {
        let answer = way_back.answer(&GameEvent { reason, value });
        answer.is_some_and(|command| {
            assert_eq!(command.action, CLIENT_COMMAND_RESPAWN);
            true
        })
    }

    #[test]
    fn the_server_hears_from_whoever_leaves_the_end() {
        for value in [0.0, 1.0, 7.0] {
            assert!(answered(&mut WayBack::default(), 4, value));
        }
        let mut way_back = WayBack::default();
        for reason in (0..=13).filter(|reason| *reason != 4) {
            assert!(!answered(&mut way_back, reason, 1.0), "{reason}");
        }
        assert!(answered(&mut way_back, 4, 0.0));
    }

    #[test]
    fn two_events_in_a_row_get_one_answer() {
        let mut way_back = WayBack::default();
        assert!(answered(&mut way_back, 4, 0.0));
        assert!(!answered(&mut way_back, 4, 0.0));
    }

    #[test]
    fn a_second_trip_through_the_end_is_answered_again() {
        let mut way_back = WayBack::default();
        assert!(answered(&mut way_back, 4, 1.0));
        way_back.arrived();
        assert!(answered(&mut way_back, 4, 0.0));
        assert!(!answered(&mut way_back, 4, 0.0));
    }
}
