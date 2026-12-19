pub const EFFECT_RECORD: i32 = 1005;

const RECORD_FIRST: i32 = 2256;
const RECORDS: [&str; 12] = [
    "records.13",
    "records.cat",
    "records.blocks",
    "records.chirp",
    "records.far",
    "records.mall",
    "records.mellohi",
    "records.stal",
    "records.strad",
    "records.ward",
    "records.11",
    "records.wait",
];

pub const CHEST_VOLUME: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pitch {
    Fixed(f32),
    Spread { base: f32, scale: f32 },
    Door,
    Fizz,
}

impl Pitch {
    pub fn roll(self, rng: &mut dyn FnMut() -> f32) -> f32 {
        match self {
            Self::Fixed(value) => value,
            Self::Spread { base, scale } => base + (rng() - rng()) * scale,
            Self::Door => 0.9 + rng() * 0.1,
            Self::Fizz => 2.6 + (rng() - rng()) * 0.8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    pub event: &'static str,
    pub volume: f32,
    pub pitch: Pitch,
}

const fn effect(event: &'static str, volume: f32, pitch: Pitch) -> Option<Effect> {
    Some(Effect {
        event,
        volume,
        pitch,
    })
}

const GHAST: Pitch = Pitch::Spread {
    base: 1.0,
    scale: 0.2,
};

pub fn world_effect(id: i32) -> Option<Effect> {
    match id {
        1000 => effect("random.click", 1.0, Pitch::Fixed(1.0)),
        1001 => effect("random.click", 1.0, Pitch::Fixed(1.2)),
        1002 => effect("random.bow", 1.0, Pitch::Fixed(1.2)),
        1003 => effect("random.door_open", 1.0, Pitch::Door),
        1006 => effect("random.door_close", 1.0, Pitch::Door),
        1004 => effect("random.fizz", 0.5, Pitch::Fizz),
        1007 => effect("mob.ghast.charge", 10.0, GHAST),
        1008 => effect("mob.ghast.fireball", 10.0, GHAST),
        1009 => effect("mob.ghast.fireball", 2.0, GHAST),
        1010 => effect("mob.zombie.wood", 2.0, GHAST),
        1011 => effect("mob.zombie.metal", 2.0, GHAST),
        1012 => effect("mob.zombie.woodbreak", 2.0, GHAST),
        1014 => effect("mob.wither.shoot", 2.0, GHAST),
        1015 => effect("mob.bat.takeoff", 0.05, GHAST),
        1016 => effect("mob.zombie.infect", 2.0, GHAST),
        1017 => effect("mob.zombie.unfect", 2.0, GHAST),
        1020 => effect("random.anvil_break", 1.0, Pitch::Door),
        1021 => effect("random.anvil_use", 1.0, Pitch::Door),
        1022 => effect("random.anvil_land", 0.3, Pitch::Door),
        2002 => effect("game.potion.smash", 1.0, Pitch::Door),
        _ => None,
    }
}

pub fn global_effect(id: i32) -> Option<Effect> {
    match id {
        1013 => effect("mob.wither.spawn", 1.0, Pitch::Fixed(1.0)),
        1018 => effect("mob.enderdragon.end", 5.0, Pitch::Fixed(1.0)),
        _ => None,
    }
}

pub fn record_title_key(item: i32) -> Option<String> {
    let event = record_event(item)?;
    Some(format!("item.{event}.desc").replacen("records.", "record.", 1))
}

pub fn record_event(item: i32) -> Option<&'static str> {
    let index = usize::try_from(item.checked_sub(RECORD_FIRST)?).ok()?;
    RECORDS.get(index).copied()
}

pub fn chest_pitch(roll: f32) -> f32 {
    roll * 0.1 + 0.9
}

pub fn chest_event(opened: bool) -> &'static str {
    if opened {
        "random.chestopen"
    } else {
        "random.chestclosed"
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn dispenser_bow_and_door_effects_have_vanilla_values() {
        let click = world_effect(1000).unwrap();
        assert_eq!((click.event, click.volume), ("random.click", 1.0));
        assert_eq!(click.pitch.roll(&mut || 0.5), 1.0);
        assert_eq!(world_effect(1001).unwrap().pitch, Pitch::Fixed(1.2));
        assert_eq!(world_effect(1002).unwrap().event, "random.bow");
        assert_eq!(world_effect(1003).unwrap().event, "random.door_open");
        assert_eq!(world_effect(1006).unwrap().event, "random.door_close");
    }

    #[test]
    fn pitch_rolls_stay_inside_their_ranges() {
        let mut low = || 0.0;
        let mut high = || 1.0;
        assert_eq!(Pitch::Door.roll(&mut low), 0.9);
        assert!((Pitch::Door.roll(&mut high) - 1.0).abs() < 1e-6);
        assert!((Pitch::Fizz.roll(&mut || 0.5) - 2.6).abs() < 1e-6);
        assert_eq!(GHAST.roll(&mut || 0.3), 1.0);
        let mut calls = [0.0f32, 1.0].into_iter().cycle();
        let spread = GHAST.roll(&mut || calls.next().unwrap());
        assert!((spread - 0.8).abs() < 1e-6);
    }

    #[test]
    fn mob_and_anvil_effects_are_loud_or_quiet_as_in_vanilla() {
        assert_eq!(world_effect(1007).unwrap().volume, 10.0);
        assert_eq!(world_effect(1015).unwrap().volume, 0.05);
        assert_eq!(world_effect(1022).unwrap().pitch, Pitch::Door);
        assert_eq!(world_effect(1022).unwrap().volume, 0.3);
        assert_eq!(world_effect(2002).unwrap().event, "game.potion.smash");
    }

    #[test]
    fn unknown_and_particle_only_effects_make_no_sound() {
        for id in [
            999, 1013, 1018, 1019, 2000, 2001, 2003, 2004, 2005, 9999, -1,
        ] {
            assert!(world_effect(id).is_none(), "{id}");
        }
    }

    #[test]
    fn records_map_item_ids_to_events() {
        assert_eq!(record_event(2256), Some("records.13"));
        assert_eq!(record_event(2261), Some("records.mall"));
        assert_eq!(record_event(2267), Some("records.wait"));
        assert_eq!(record_event(2268), None);
        assert_eq!(record_event(0), None);
        assert_eq!(record_event(i32::MIN), None);
    }

    #[test]
    fn global_effects_cover_the_wither_and_the_dragon() {
        let wither = global_effect(1013).unwrap();
        assert_eq!((wither.event, wither.volume), ("mob.wither.spawn", 1.0));
        let dragon = global_effect(1018).unwrap();
        assert_eq!((dragon.event, dragon.volume), ("mob.enderdragon.end", 5.0));
        assert!(global_effect(1003).is_none());
    }

    #[test]
    fn chests_play_their_sounds() {
        assert!((chest_pitch(1.0) - 1.0).abs() < 1e-6);
        assert_eq!(chest_event(true), "random.chestopen");
        assert_eq!(chest_event(false), "random.chestclosed");
    }
}
