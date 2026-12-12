use mako_physics::blocks_movement;
use mako_world::biome::{Precipitation, precipitation};
use mako_world::{Column, ColumnPos, WORLD_HEIGHT, World};

const RAIN_SAMPLES: f32 = 100.0;
const RAIN_SPREAD: i32 = 10;
const RAIN_BAND: i32 = 10;
const RAIN_SOUND_UNDER: (f32, f32) = (0.2, 1.0);
const RAIN_SOUND_ABOVE: (f32, f32) = (0.1, 0.5);
const PORTAL_SAMPLES: usize = 1000;
const PORTAL_SPREAD: i32 = 16;
const PORTAL_BLOCK: u16 = 90;
const PORTAL_VOLUME: f32 = 0.5;

#[derive(Debug, Clone, PartialEq)]
pub struct AmbientSound {
    pub event: &'static str,
    pub at: [f64; 3],
    pub volume: f32,
    pub pitch: f32,
}

#[derive(Debug, Default)]
pub struct Ambient {
    rain_counter: i32,
}

fn below(rng: &mut dyn FnMut() -> f32, bound: i32) -> i32 {
    ((rng() * bound as f32) as i32).min(bound - 1)
}

fn stops_rain(id: u16) -> bool {
    blocks_movement(id) || matches!(id, 8..=11)
}

impl Ambient {
    pub fn clear(&mut self) {
        self.rain_counter = 0;
    }

    pub fn tick(
        &mut self,
        world: &World,
        player: [f64; 3],
        rain: f32,
        rng: &mut dyn FnMut() -> f32,
        out: &mut Vec<AmbientSound>,
    ) {
        let cell = player.map(|v| v.floor() as i32);
        if rain > 0.0 {
            self.rain(world, player, cell, rain, rng, out);
        }
        portal(world, cell, rng, out);
    }

    fn rain(
        &mut self,
        world: &World,
        player: [f64; 3],
        cell: [i32; 3],
        rain: f32,
        rng: &mut dyn FnMut() -> f32,
        out: &mut Vec<AmbientSound>,
    ) {
        let attempts = (RAIN_SAMPLES * rain * rain) as i32;
        let mut hits = 0;
        let mut spot = None;
        for _ in 0..attempts {
            let x = cell[0] + below(rng, RAIN_SPREAD) - below(rng, RAIN_SPREAD);
            let z = cell[2] + below(rng, RAIN_SPREAD) - below(rng, RAIN_SPREAD);
            let Some(top) = world.precipitation_height(x, z, stops_rain) else {
                continue;
            };
            if top > cell[1] + RAIN_BAND
                || top < cell[1] - RAIN_BAND
                || precipitation(world.biome_at(x, z), top) != Precipitation::Rain
            {
                continue;
            }
            hits += 1;
            if below(rng, hits) == 0 {
                spot = Some([
                    f64::from(x) + f64::from(rng()),
                    f64::from(top) + 0.1,
                    f64::from(z) + f64::from(rng()),
                ]);
            }
        }
        let Some(at) = spot else {
            return;
        };
        let roll = below(rng, 3);
        let counter = self.rain_counter;
        self.rain_counter += 1;
        if roll >= counter {
            return;
        }
        self.rain_counter = 0;
        let sheltered = world
            .precipitation_height(cell[0], cell[2], stops_rain)
            .is_some_and(|top| top > cell[1]);
        let (volume, pitch) = if at[1] > player[1] + 1.0 && sheltered {
            RAIN_SOUND_ABOVE
        } else {
            RAIN_SOUND_UNDER
        };
        out.push(AmbientSound {
            event: "ambient.weather.rain",
            at,
            volume,
            pitch,
        });
    }
}

fn portal(
    world: &World,
    cell: [i32; 3],
    rng: &mut dyn FnMut() -> f32,
    out: &mut Vec<AmbientSound>,
) {
    let min_cx = (cell[0] - (PORTAL_SPREAD - 1)) >> 4;
    let min_cz = (cell[2] - (PORTAL_SPREAD - 1)) >> 4;
    let mut cols: [[Option<&Column>; 3]; 3] = [[None; 3]; 3];
    for (ix, row) in cols.iter_mut().enumerate() {
        for (iz, slot) in row.iter_mut().enumerate() {
            *slot = world.column(ColumnPos {
                x: min_cx + ix as i32,
                z: min_cz + iz as i32,
            });
        }
    }
    for _ in 0..PORTAL_SAMPLES {
        let x = cell[0] + below(rng, PORTAL_SPREAD) - below(rng, PORTAL_SPREAD);
        let y = cell[1] + below(rng, PORTAL_SPREAD) - below(rng, PORTAL_SPREAD);
        let z = cell[2] + below(rng, PORTAL_SPREAD) - below(rng, PORTAL_SPREAD);
        let hit = (0..WORLD_HEIGHT).contains(&y)
            && cols
                .get(((x >> 4) - min_cx) as usize)
                .and_then(|row| row.get(((z >> 4) - min_cz) as usize))
                .and_then(|c| *c)
                .and_then(|col| col.sections.get((y >> 4) as usize).and_then(|s| s.as_ref()))
                .filter(|section| !section.is_empty())
                .is_some_and(|section| {
                    section
                        .get((x & 15) as usize, (y & 15) as usize, (z & 15) as usize)
                        .id()
                        == PORTAL_BLOCK
                });
        if !hit || below(rng, 100) != 0 {
            continue;
        }
        out.push(AmbientSound {
            event: "portal.portal",
            at: [f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5],
            volume: PORTAL_VOLUME,
            pitch: rng() * 0.4 + 0.8,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_world::{BlockState, Column, ColumnPos, Section};

    fn rng_from(seed: u32) -> impl FnMut() -> f32 {
        let mut state = seed | 1;
        move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 8) as f32 / (1u32 << 24) as f32
        }
    }

    fn floor_world(biome: u8) -> World {
        let mut world = World::new();
        for cx in -2..2 {
            for cz in -2..2 {
                let mut column = Column::empty();
                let mut section = Section::empty();
                for x in 0..16 {
                    for z in 0..16 {
                        section.set(x, 0, z, BlockState::new(1, 0));
                    }
                }
                column.sections[3] = Some(section);
                column.biomes = Some(Box::new([biome; 256]));
                world.insert_column(ColumnPos { x: cx, z: cz }, column);
            }
        }
        world
    }

    fn rain_sounds(world: &World, rain: f32, ticks: usize) -> Vec<AmbientSound> {
        let mut ambient = Ambient::default();
        let mut rng = rng_from(7);
        let mut out = Vec::new();
        for _ in 0..ticks {
            ambient.tick(world, [0.5, 49.0, 0.5], rain, &mut rng, &mut out);
        }
        out
    }

    #[test]
    fn rain_plays_the_loud_variant_in_the_open() {
        let world = floor_world(1);
        let out = rain_sounds(&world, 1.0, 200);
        assert!(out.len() > 20, "{}", out.len());
        assert!(
            out.iter()
                .all(|s| s.event == "ambient.weather.rain" && s.volume == 0.2 && s.pitch == 1.0)
        );
    }

    #[test]
    fn rain_sounds_are_spaced_by_the_counter() {
        let world = floor_world(1);
        let heavy = rain_sounds(&world, 1.0, 400).len();
        let light = rain_sounds(&world, 0.3, 400).len();
        assert!((80..=250).contains(&heavy), "{heavy}");
        assert!(light > 0 && light < 400, "{light}");
    }

    #[test]
    fn no_rain_sound_without_rain_or_in_snowy_biomes() {
        assert!(rain_sounds(&floor_world(1), 0.0, 100).is_empty());
        assert!(rain_sounds(&floor_world(12), 1.0, 100).is_empty());
    }

    #[test]
    fn rain_under_a_roof_is_quieter() {
        let mut world = floor_world(1);
        for x in -3..=3 {
            for z in -3..=3 {
                world.set_block(x, 52, z, BlockState::new(1, 0));
            }
        }
        let out = rain_sounds(&world, 1.0, 300);
        assert!(out.iter().any(|s| s.volume == 0.1 && s.pitch == 0.5));
    }

    #[test]
    fn nearby_portals_hum_sometimes() {
        let mut world = floor_world(1);
        world.set_block(2, 49, 2, BlockState::new(90, 0));
        let mut ambient = Ambient::default();
        let mut rng = rng_from(11);
        let mut out = Vec::new();
        for _ in 0..4000 {
            ambient.tick(&world, [0.5, 49.0, 0.5], 0.0, &mut rng, &mut out);
        }
        assert!(!out.is_empty());
        for sound in &out {
            assert_eq!(sound.event, "portal.portal");
            assert_eq!(sound.at, [2.5, 49.5, 2.5]);
            assert_eq!(sound.volume, 0.5);
            assert!((0.8..=1.2).contains(&sound.pitch));
        }
    }

    #[test]
    fn a_world_without_portals_stays_silent() {
        let world = floor_world(1);
        let mut ambient = Ambient::default();
        let mut rng = rng_from(3);
        let mut out = Vec::new();
        for _ in 0..50 {
            ambient.tick(&world, [0.5, 49.0, 0.5], 0.0, &mut rng, &mut out);
        }
        assert!(out.is_empty());
    }
}
