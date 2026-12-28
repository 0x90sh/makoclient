//! Sounds the real client hangs onto something other than a Sound packet: an entity event, a drip
//! that lands, a bubble of the air bar that bursts, honey under the player.

use mako_audio::Category;

use crate::v774_block_noises::Noise;
use crate::v774_hud::air_bubbles;

const BUBBLES: u32 = 10;
/// The mobs whose own sounds came as hostile ones in our recordings.
const HOSTILE: [&str; 38] = [
    "blaze",
    "bogged",
    "breeze",
    "creaking",
    "creeper",
    "drowned",
    "elder_guardian",
    "enderman",
    "endermite",
    "evoker",
    "ghast",
    "guardian",
    "hoglin",
    "husk",
    "illusioner",
    "magma_cube",
    "parched",
    "phantom",
    "piglin",
    "piglin_brute",
    "pillager",
    "ravager",
    "shulker",
    "silverfish",
    "skeleton",
    "slime",
    "spider",
    "stray",
    "vex",
    "vindicator",
    "warden",
    "witch",
    "wither",
    "wither_skeleton",
    "zoglin",
    "zombie",
    "zombie_villager",
    "zombified_piglin",
];

/// Where the sounds of an entity belong. 28 helmets of zombies broke among the hostile mobs
/// (`1.21.11-mob-gear-3/b_hats`, Oracle run 52352841633).
pub fn category_of(entity: Option<&str>) -> Category {
    match entity {
        Some("player") => Category::Player,
        Some(name) if HOSTILE.contains(&name) => Category::Hostile,
        _ => Category::Neutral,
    }
}

fn plain(event: &'static str, category: Category, volume: f32, at: [f64; 3]) -> Noise {
    Noise {
        event,
        at,
        volume,
        pitch: 1.0,
        category,
    }
}

/// What an Entity Event sounds like. The fangs' pitch was between 0.851 and 1.019 in seven bites.
pub fn of_event(entity: Option<&str>, status: i8, at: [f64; 3], roll: f32) -> Option<Noise> {
    Some(match (status, entity) {
        (4, Some("evoker_fangs")) => Noise {
            pitch: 0.85 + roll * 0.2,
            ..plain("entity.evoker_fangs.attack", Category::Neutral, 1.0, at)
        },
        (32, Some("armor_stand")) => plain("entity.armor_stand.hit", Category::Neutral, 0.3, at),
        (35, _) => plain("item.totem.use", category_of(entity), 1.0, at),
        _ => return None,
    })
}

/// What a falling drip sounds like where it lands, by its index in `LANDS`: only the drips of
/// dripstone and beehives are heard. 92 of them were 0.307 to 0.998 loud, evenly spread.
pub fn of_drip(land: usize, at: [f64; 3], roll: f32) -> Option<Noise> {
    let event = match land {
        2 => "block.beehive.drip",
        4 => "block.pointed_dripstone.drip_water",
        5 => "block.pointed_dripstone.drip_lava",
        _ => return None,
    };
    Some(plain(event, Category::Block, 0.3 + roll * 0.7, at))
}

/// Remembers which bubble of the air bar burst last, so that each is heard once.
#[derive(Debug, Default)]
pub struct AirBar {
    burst: Option<u32>,
}

impl AirBar {
    /// The volume and pitch of the bubble that bursts in this tick. Louder and higher the fewer are
    /// left: 101 bubbles of the recordings, all ten places in the row among them.
    pub fn tick(&mut self, air: i32, under_water: bool) -> Option<(f32, f32)> {
        let (full, bursting) = air_bubbles(air);
        if !under_water || full >= BUBBLES {
            self.burst = None;
            return None;
        }
        if bursting == 0 || self.burst == Some(full) {
            return None;
        }
        self.burst = Some(full);
        let gone = BUBBLES - full;
        let above = |from: u32| gone.saturating_sub(from) as f32 * 0.1;
        Some((0.5 + above(3), 1.0 + above(5)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Air, volume and pitch out of the recordings.
    #[test]
    fn a_bubble_bursts_as_loud_and_high_as_in_the_recordings() {
        for (air, volume, pitch) in [
            (272, 0.5, 1.0),
            (242, 0.5, 1.0),
            (212, 0.5, 1.0),
            (182, 0.6, 1.0),
            (152, 0.7, 1.0),
            (122, 0.8, 1.1),
            (91, 0.9, 1.2),
            (61, 1.0, 1.3),
            (32, 1.1, 1.4),
            (2, 1.2, 1.5),
        ] {
            let (v, p) = AirBar::default().tick(air, true).unwrap_or_default();
            assert!(
                (v - volume).abs() < 1e-6 && (p - pitch).abs() < 1e-6,
                "{air}"
            );
        }
    }

    #[test]
    fn every_bubble_is_heard_once_and_only_under_water() {
        let mut bar = AirBar::default();
        let heard = (0..=300)
            .rev()
            .filter_map(|air| bar.tick(air, true))
            .count();
        assert_eq!(heard, 10);
        let mut bar = AirBar::default();
        assert!((0..=300).rev().all(|air| bar.tick(air, false).is_none()));
    }

    #[test]
    fn only_the_drips_and_events_that_were_heard_sound() {
        let at = [0.0; 3];
        assert_eq!((0..8).filter(|&n| of_drip(n, at, 0.5).is_some()).count(), 3);
        assert!(of_event(Some("evoker"), 4, at, 0.5).is_none());
        let bite = of_event(Some("evoker_fangs"), 4, at, 0.0).map(|noise| noise.pitch);
        assert_eq!(bite, Some(0.85));
        for (entity, category) in [
            ("player", Category::Player),
            ("zombie", Category::Hostile),
            ("villager", Category::Neutral),
        ] {
            let totem = of_event(Some(entity), 35, at, 0.0).map(|noise| noise.category);
            assert_eq!(totem, Some(category), "{entity}");
        }
    }
}
