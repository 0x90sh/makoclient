//! What plants, sand, dried ghasts and creaking hearts sound like by themselves. Unlike the noises
//! of `v774_block_noises` they ask what is around them.
//!
//! How often, where and beside what was counted in recordings of the real client (Oracle runs
//! 52302009700, 52314875852, 52315083880, 52321871563 and 52323012591); the grounds are the game's
//! own block tags `triggers_ambient_*`.

use mako_audio::Category;
use mako_world_v774::BlockRegistry;

use crate::v774_block_noises::{Kind, Noise, Place, WET_GHAST};
use crate::v774_effects::Effects;

/// The block a plant asks for.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Ground {
    #[default]
    Other,
    Air,
    Sand,
    RedSand,
    Terracotta,
    Soul,
    PaleMoss,
    PaleLog,
    PaleLeaves,
}

impl Ground {
    pub fn of_state(registry: &BlockRegistry, id: u32) -> Self {
        match registry.short_name(id).unwrap_or_default() {
            _ if registry.is_air(id) => Self::Air,
            "sand" => Self::Sand,
            "red_sand" => Self::RedSand,
            "terracotta" => Self::Terracotta,
            name if name.ends_with("_terracotta") && !name.ends_with("_glazed_terracotta") => {
                Self::Terracotta
            }
            "soul_sand" | "soul_soil" => Self::Soul,
            "pale_moss_block" => Self::PaleMoss,
            "pale_oak_log"
            | "pale_oak_wood"
            | "stripped_pale_oak_log"
            | "stripped_pale_oak_wood" => Self::PaleLog,
            "pale_oak_leaves" => Self::PaleLeaves,
            _ => Self::Other,
        }
    }

    fn is_dry(self) -> bool {
        matches!(self, Self::Sand | Self::RedSand | Self::Terracotta)
    }

    fn is_sand(self) -> bool {
        matches!(self, Self::Sand | Self::RedSand)
    }
}

/// What is around the block that was picked.
pub struct Site<'a> {
    /// The block this far from it.
    pub near: &'a dyn Fn([i32; 3]) -> Ground,
    /// Whether nothing but leaves is above it, up to the sky.
    pub open: &'a dyn Fn() -> bool,
    /// See [`fireflies_chirp`].
    pub chirps: bool,
}

#[derive(Debug)]
pub struct Plant {
    kind: Kind,
    grows: fn(&Site<'_>, &mut Effects) -> bool,
}

/// It goes along with the player, wherever the grass is.
pub const DRY_GRASS_EVENT: &str = "block.dry_grass.ambient";
/// How far away the sand has to go on to each side, and how much higher or lower it may lie there.
const SAND_AWAY: i32 = 8;
const SAND_STEP: i32 = 5;

const IDLE: Kind = Kind {
    event: "block.sand.idle",
    chance: 1.0 / 2100.0,
    volume: [1.0, 0.0],
    pitch: [1.0, 0.0],
    place: Place::Corner,
    category: Category::Ambient,
};
const SAND: Plant = Plant {
    kind: IDLE,
    grows: |site, _| {
        let bare =
            |x, y, z| (site.near)([x, y, z]).is_sand() && (site.near)([x, y + 1, z]) == Ground::Air;
        bare(0, 0, 0)
            && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|(x, z)| {
                (-SAND_STEP..=SAND_STEP).any(|y| bare(x * SAND_AWAY, y, z * SAND_AWAY))
            })
    },
};
const DEAD_BUSH: Plant = Plant {
    kind: Kind {
        event: "block.deadbush.idle",
        chance: 1.0 / 130.0,
        ..IDLE
    },
    grows: |site, effects| {
        let below = (site.near)([0, -1, 0]);
        below.is_dry()
            && (site.near)([0, -2, 0]).is_dry()
            && (below == Ground::Sand || effects.roll(1.0 / 3.0))
    },
};
const DRY_GRASS: Plant = Plant {
    kind: Kind {
        event: DRY_GRASS_EVENT,
        chance: 1.0 / 200.0,
        ..IDLE
    },
    grows: |site, _| (site.near)([0, -1, 0]).is_dry() && (site.near)([0, -2, 0]).is_dry(),
};
const EYEBLOSSOM: Plant = Plant {
    kind: Kind {
        event: "block.eyeblossom.idle",
        chance: 1.0 / 700.0,
        ..IDLE
    },
    grows: |site, _| (site.near)([0, -1, 0]) == Ground::PaleMoss,
};
const HANGING_MOSS: Plant = Plant {
    kind: Kind {
        event: "block.pale_hanging_moss.idle",
        chance: 1.0 / 500.0,
        ..IDLE
    },
    grows: |site, _| matches!((site.near)([0, 1, 0]), Ground::PaleLog | Ground::PaleLeaves),
};
const FIREFLY_BUSH: Plant = Plant {
    kind: Kind {
        event: "block.firefly_bush.idle",
        chance: 1.0 / 30.0,
        place: Place::Middle,
        ..IDLE
    },
    grows: |site, _| site.chirps && (site.open)(),
};
const DRY_GHAST: Plant = Plant {
    kind: Kind {
        event: "block.dried_ghast.ambient",
        ..WET_GHAST
    },
    grows: |site, _| (site.near)([0, -1, 0]) == Ground::Soul,
};
const CREAKING_HEART: Plant = Plant {
    kind: Kind {
        event: "block.creaking_heart.idle",
        chance: 1.0 / 16.0,
        category: Category::Block,
        ..IDLE
    },
    grows: |site, _| {
        [
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [-1, 0, 0],
            [1, 0, 0],
        ]
        .into_iter()
        .all(|side| (site.near)(side) == Ground::PaleLog)
    },
};

pub fn of_state(registry: &BlockRegistry, id: u32) -> Option<&'static Plant> {
    let property = |key| registry.property(id, key);
    Some(match registry.short_name(id)? {
        "sand" | "red_sand" => &SAND,
        "dead_bush" => &DEAD_BUSH,
        "short_dry_grass" | "tall_dry_grass" => &DRY_GRASS,
        "open_eyeblossom" => &EYEBLOSSOM,
        "pale_hanging_moss" => &HANGING_MOSS,
        "firefly_bush" => &FIREFLY_BUSH,
        "dried_ghast" if property("waterlogged") == Some("false") => &DRY_GHAST,
        "creaking_heart" if property("creaking_heart_state") == Some("awake") => &CREAKING_HEART,
        _ => return None,
    })
}

impl Plant {
    /// One pick of the plant at `at`.
    pub fn pick(
        &self,
        site: &Site<'_>,
        effects: &mut Effects,
        at: [i32; 3],
        noises: &mut Vec<Noise>,
    ) {
        if effects.roll(self.kind.chance) && (self.grows)(site, effects) {
            self.kind.sound(effects, self.kind.place_in(at), noises);
        }
    }
}

/// The hours of the firefly bush's sound (`minecraft:audio/firefly_bush_sounds` in the game's
/// `timeline/day.json`).
pub fn fireflies_chirp(time: f64) -> bool {
    (12_600.0..23_401.0).contains(&time.rem_euclid(24_000.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICKS: u32 = 400_000;

    /// How many picks of `plant` one sound needs, by the blocks around it.
    fn picks_each(plant: &Plant, near: &dyn Fn([i32; 3]) -> Ground) -> f64 {
        picks_at(plant, near, true, true)
    }

    fn picks_at(plant: &Plant, near: &dyn Fn([i32; 3]) -> Ground, open: bool, chirps: bool) -> f64 {
        let mut effects = Effects::new(5);
        let mut noises = Vec::new();
        let site = Site {
            near,
            open: &|| open,
            chirps,
        };
        for _ in 0..PICKS {
            plant.pick(&site, &mut effects, [3, 64, -5], &mut noises);
        }
        f64::from(PICKS) / noises.len() as f64
    }

    /// Layers of one block from `top` down, air above.
    fn layers(top: i32, blocks: &[Ground]) -> impl Fn([i32; 3]) -> Ground + '_ {
        move |[_, y, _]| {
            let depth = usize::try_from(top - y).ok();
            depth.map_or(Ground::Air, |depth| {
                blocks.get(depth).copied().unwrap_or_default()
            })
        }
    }

    /// The picks one sound took in the recordings, with twice its standard error.
    #[test]
    fn plants_sound_as_often_as_in_the_recordings() {
        use Ground::{PaleLeaves, PaleLog, PaleMoss, RedSand, Sand, Soul, Terracotta};
        let under = |block| move |[_, y, _]: [i32; 3]| if y == 1 { block } else { Ground::Air };
        for (plant, got, real, room) in [
            (&SAND, picks_each(&SAND, &layers(0, &[Sand])), 1936.0, 264.0),
            (
                &DEAD_BUSH,
                picks_each(&DEAD_BUSH, &layers(-1, &[Sand, Sand])),
                127.5,
                14.0,
            ),
            (
                &DEAD_BUSH,
                picks_each(&DEAD_BUSH, &layers(-1, &[RedSand, Terracotta])),
                422.0,
                60.0,
            ),
            (
                &DRY_GRASS,
                picks_each(&DRY_GRASS, &layers(-1, &[Terracotta, Sand])),
                194.5,
                11.0,
            ),
            (
                &EYEBLOSSOM,
                picks_each(&EYEBLOSSOM, &layers(-1, &[PaleMoss])),
                675.0,
                76.0,
            ),
            (
                &HANGING_MOSS,
                picks_each(&HANGING_MOSS, &under(PaleLog)),
                506.0,
                50.0,
            ),
            (
                &HANGING_MOSS,
                picks_each(&HANGING_MOSS, &under(PaleLeaves)),
                508.0,
                125.0,
            ),
            (
                &FIREFLY_BUSH,
                picks_each(&FIREFLY_BUSH, &under(Ground::Air)),
                30.4,
                2.8,
            ),
            (
                &DRY_GHAST,
                picks_each(&DRY_GHAST, &layers(-1, &[Soul])),
                41.6,
                2.6,
            ),
            (
                &CREAKING_HEART,
                picks_each(&CREAKING_HEART, &|_| PaleLog),
                15.3,
                1.2,
            ),
        ] {
            let event = plant.kind.event;
            assert!((got - real).abs() < room, "{event}: {got} against {real}");
        }
    }

    /// Where the recordings had none in thousands of picks.
    #[test]
    fn plants_are_silent_where_the_real_ones_were() {
        use Ground::{Air, Other, PaleLog, PaleMoss, Sand};
        let silent = |plant, near: &dyn Fn([i32; 3]) -> Ground| {
            assert_eq!(picks_each(plant, near), f64::INFINITY);
        };
        silent(&SAND, &|_| Sand);
        silent(&SAND, &|[x, y, _]| match (x, y) {
            (8, _) => Other,
            (_, ..=0) => Sand,
            _ => Air,
        });
        silent(&SAND, &|[x, y, _]| {
            if y <= if x == 8 { 6 } else { 0 } {
                Sand
            } else {
                Air
            }
        });
        silent(&DEAD_BUSH, &layers(-1, &[Sand, Other]));
        silent(&DRY_GRASS, &layers(-1, &[Other, Other]));
        silent(&EYEBLOSSOM, &layers(-1, &[Other]));
        silent(&HANGING_MOSS, &|_| PaleMoss);
        silent(&DRY_GHAST, &layers(-1, &[Sand]));
        silent(&CREAKING_HEART, &|[x, ..]| {
            if x == 1 { Air } else { PaleLog }
        });
        let clear = |_| Air;
        assert_eq!(picks_at(&FIREFLY_BUSH, &clear, false, true), f64::INFINITY);
        assert_eq!(picks_at(&FIREFLY_BUSH, &clear, true, false), f64::INFINITY);
    }

    #[test]
    fn sand_goes_on_up_to_five_blocks_higher_or_lower() {
        for step in [-5, 5] {
            let ground = |[x, y, _]: [i32; 3]| {
                if y <= if x == 0 { 0 } else { step } {
                    Ground::Sand
                } else {
                    Ground::Air
                }
            };
            assert!(picks_each(&SAND, &ground).is_finite());
        }
    }

    #[test]
    fn fireflies_chirp_in_the_hours_of_the_games_data() {
        assert!(!fireflies_chirp(12_599.0));
        assert!(fireflies_chirp(12_600.0));
        assert!(fireflies_chirp(24_000.0 * 3.0 + 23_400.0));
        assert!(!fireflies_chirp(23_401.0));
    }
}
