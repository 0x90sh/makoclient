//! How many have to sleep for the night to end, and what everybody reads about it
//! (`1.21.11-game-rules`, run 53168376797).

use mako_protocol::Packet;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::SystemChat;

use super::State;
use crate::v774::commands::tr;
use crate::v774::rules::Rule;
use crate::v774::session::Phase;

/// What was last seen and said of the players in bed.
#[derive(Debug, Default)]
pub(super) struct Sleepers {
    count: i64,
    impossible: bool,
}

/// As many of the players as this share of a hundred, rounded up, and at least one.
fn needed(share: i32, players: i64) -> i64 {
    ((i64::from(share) * players + 99) / 100).max(1)
}

impl State {
    /// Whether the night ends: enough of those who play have slept long enough.
    pub(super) fn sleep_tick(&mut self) -> bool {
        let (mut present, mut players, mut sleeping, mut rested) = (0, 0, 0, 0);
        for peer in self.peers.values_mut() {
            if peer.session.phase() != Phase::Play {
                continue;
            }
            present += 1;
            if peer.session.is_spectator() {
                continue;
            }
            players += 1;
            rested += i64::from(peer.session.sleep_tick());
            sleeping += i64::from(peer.session.is_sleeping());
        }
        let share = self.config.rules.number(Rule::PlayersSleepingPercentage);
        let needed = needed(share, players);
        // Whoever is alone in an own world reads nothing (`1.21.11-survival-loop/21_bed_sleep`).
        if sleeping != self.sleepers.count && present > 1 {
            self.tell_sleepers(sleeping, needed, players);
        }
        self.sleepers.count = sleeping;
        if rested < needed {
            return false;
        }
        // They all get up now, and nobody is told of that.
        self.sleepers = Sleepers::default();
        true
    }

    fn tell_sleepers(&mut self, sleeping: i64, needed: i64, players: i64) {
        let impossible = needed > players;
        // Said once, however many lie down (recorded for three players and a share of 101).
        let said = std::mem::replace(&mut self.sleepers.impossible, impossible && sleeping > 0);
        if impossible && (said || sleeping == 0) {
            return;
        }
        let content = if impossible {
            tr("sleep.not_possible", Vec::new())
        } else if sleeping >= needed {
            tr("sleep.skipping_night", Vec::new())
        } else {
            let numbers = [sleeping, needed].map(|n| Nbt::Int(n.try_into().unwrap_or(i32::MAX)));
            tr("sleep.players_sleeping", numbers.to_vec())
        };
        let action_bar = true;
        if let Ok(payload) = (SystemChat {
            content,
            action_bar,
        })
        .encode()
        {
            self.broadcast(&[payload]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shares tried with three players.
    #[test]
    fn a_share_is_rounded_up_to_whole_players() {
        for (share, most) in [
            (101, 4),
            (100, 3),
            (67, 3),
            (66, 2),
            (50, 2),
            (34, 2),
            (33, 1),
            (1, 1),
            (0, 1),
        ] {
            assert_eq!(needed(share, 3), most, "{share}");
        }
        assert_eq!(needed(i32::MAX, 1_000), 21_474_836_470);
    }
}
