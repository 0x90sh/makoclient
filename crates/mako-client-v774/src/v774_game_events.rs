//! What a Game Event packet says and sounds like to the player, apart from the weather, the elder
//! guardian and the game mode, which have places of their own.

use mako_audio::{Category, PlayRequest};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::GameEvent;

/// Protocol wiki, Game Event: the bed or anchor the player came back to is gone or blocked.
const NO_RESPAWN_BLOCK: u8 = 0;
/// The player's arrow hit another player.
const ARROW_HIT_PLAYER: u8 = 6;
/// A pufferfish stung the player.
const PUFFERFISH_STING: u8 = 9;

/// The sound of an event for a player with these feet and eyes (oracle run 52212547715, scenes
/// `arrow_hits_player` and `pufferfish` in `1.21.11-game-events`).
pub fn sound(event: &GameEvent, feet: [f64; 3], eye: [f64; 3]) -> Option<PlayRequest> {
    let (name, at, volume, pitch, category) = match event.reason {
        ARROW_HIT_PLAYER => ("entity.arrow.hit_player", eye, 0.18, 0.45, Category::Player),
        PUFFERFISH_STING => (
            "entity.puffer_fish.sting",
            feet,
            1.0,
            1.0,
            Category::Neutral,
        ),
        _ => return None,
    };
    Some(PlayRequest {
        event: format!("minecraft:{name}"),
        at: Some(at),
        volume,
        pitch,
        category: Some(category),
        seed: None,
        range: None,
    })
}

/// The line an event writes into the chat.
pub fn message(event: &GameEvent) -> Option<Nbt> {
    (event.reason == NO_RESPAWN_BLOCK).then(|| {
        let key = Nbt::String("block.minecraft.spawn.not_valid".to_string());
        Nbt::Compound(vec![("translate".to_string(), key)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEET: [f64; 3] = [0.5, 4.0, 0.5];
    const EYE: [f64; 3] = [0.5, 5.62, 0.5];

    fn event(reason: u8) -> GameEvent {
        GameEvent { reason, value: 0.0 }
    }

    #[test]
    fn a_hit_and_a_sting_sound_as_recorded() {
        let hit = sound(&event(6), FEET, EYE).expect("a sound");
        assert_eq!(hit.event, "minecraft:entity.arrow.hit_player");
        assert_eq!((hit.at, hit.volume, hit.pitch), (Some(EYE), 0.18, 0.45));
        let sting = sound(&event(9), FEET, EYE).expect("a sound");
        assert_eq!(sting.event, "minecraft:entity.puffer_fish.sting");
        assert_eq!(
            (sting.at, sting.volume, sting.pitch),
            (Some(FEET), 1.0, 1.0)
        );
    }

    #[test]
    fn only_the_lost_bed_writes_a_line() {
        for reason in 0..=13 {
            assert_eq!(message(&event(reason)).is_some(), reason == 0, "{reason}");
            let sounds = sound(&event(reason), FEET, EYE).is_some();
            assert_eq!(sounds, matches!(reason, 6 | 9), "{reason}");
        }
    }
}
