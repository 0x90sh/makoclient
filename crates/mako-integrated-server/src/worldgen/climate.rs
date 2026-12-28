use std::cell::OnceCell;

use super::noise::Noise;

pub const SEA: i32 = 63;

pub const OCEAN: u8 = 0;
pub const PLAINS: u8 = 1;
pub const DESERT: u8 = 2;
pub const EXTREME_HILLS: u8 = 3;
pub const FOREST: u8 = 4;
pub const TAIGA: u8 = 5;
pub const SWAMP: u8 = 6;
pub const RIVER: u8 = 7;
pub const FROZEN_OCEAN: u8 = 10;
pub const FROZEN_RIVER: u8 = 11;
pub const ICE_PLAINS: u8 = 12;
pub const ICE_MOUNTAINS: u8 = 13;
pub const MUSHROOM_ISLAND: u8 = 14;
pub const BEACH: u8 = 16;
pub const DESERT_HILLS: u8 = 17;
pub const FOREST_HILLS: u8 = 18;
pub const TAIGA_HILLS: u8 = 19;
pub const JUNGLE: u8 = 21;
pub const JUNGLE_HILLS: u8 = 22;
pub const JUNGLE_EDGE: u8 = 23;
pub const DEEP_OCEAN: u8 = 24;
pub const STONE_BEACH: u8 = 25;
pub const COLD_BEACH: u8 = 26;
pub const BIRCH_FOREST: u8 = 27;
pub const BIRCH_FOREST_HILLS: u8 = 28;
pub const ROOFED_FOREST: u8 = 29;
pub const COLD_TAIGA: u8 = 30;
pub const COLD_TAIGA_HILLS: u8 = 31;
pub const EXTREME_HILLS_PLUS: u8 = 34;
pub const SAVANNA: u8 = 35;
pub const SAVANNA_PLATEAU: u8 = 36;

#[cfg(test)]
pub const ALL_BIOMES: [u8; 31] = [
    OCEAN,
    PLAINS,
    DESERT,
    EXTREME_HILLS,
    FOREST,
    TAIGA,
    SWAMP,
    RIVER,
    FROZEN_OCEAN,
    FROZEN_RIVER,
    ICE_PLAINS,
    ICE_MOUNTAINS,
    MUSHROOM_ISLAND,
    BEACH,
    DESERT_HILLS,
    FOREST_HILLS,
    TAIGA_HILLS,
    JUNGLE,
    JUNGLE_HILLS,
    JUNGLE_EDGE,
    DEEP_OCEAN,
    STONE_BEACH,
    COLD_BEACH,
    BIRCH_FOREST,
    BIRCH_FOREST_HILLS,
    ROOFED_FOREST,
    COLD_TAIGA,
    COLD_TAIGA_HILLS,
    EXTREME_HILLS_PLUS,
    SAVANNA,
    SAVANNA_PLATEAU,
];

const OCEAN_LEVEL: f32 = 0.40;
const DEEP_LEVEL: f32 = 0.30;
const BEACH_WIDTH: f32 = 0.022;
const RIVER_WIDTH: f32 = 0.02;
const HILLS_LEVEL: f32 = 0.62;
const PEAKS_LEVEL: f32 = 0.74;

// The climate of one column. Each value is computed the first time it is asked for, because
// most biomes are decided by a few of them and every value costs several noise octaves.
pub struct Climate<'a> {
    g: &'a Gen,
    wx: f32,
    wz: f32,
    land: OnceCell<f32>,
    temp: OnceCell<f32>,
    humid: OnceCell<f32>,
    mount: OnceCell<f32>,
    variety: OnceCell<f32>,
}

impl Climate<'_> {
    pub fn land(&self) -> f32 {
        *self.land.get_or_init(|| {
            stretch(
                self.g.land.fbm2(self.wx / 1100.0, self.wz / 1100.0, 4),
                0.85,
            )
        })
    }

    fn temp(&self) -> f32 {
        *self
            .temp
            .get_or_init(|| stretch(self.g.temp.fbm2(self.wx / 900.0, self.wz / 900.0, 3), 1.5))
    }

    fn humid(&self) -> f32 {
        *self
            .humid
            .get_or_init(|| stretch(self.g.humid.fbm2(self.wx / 700.0, self.wz / 700.0, 3), 1.5))
    }

    fn mount(&self) -> f32 {
        *self
            .mount
            .get_or_init(|| stretch(self.g.mount.fbm2(self.wx / 520.0, self.wz / 520.0, 3), 1.2))
    }

    fn variety(&self) -> f32 {
        *self.variety.get_or_init(|| {
            stretch(
                self.g.variety.fbm2(self.wx / 260.0, self.wz / 260.0, 2),
                1.2,
            )
        })
    }

    fn river(&self) -> f32 {
        self.g.river.fbm2(self.wx / 460.0, self.wz / 460.0, 2).abs()
    }

    fn mushroom(&self) -> f32 {
        self.g.mushroom.fbm2(self.wx / 280.0, self.wz / 280.0, 2)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Shape {
    pub base: f32,
    pub spread: f32,
    pub overhang: f32,
}

const fn shape(base: f32, spread: f32, overhang: f32) -> Shape {
    Shape {
        base,
        spread,
        overhang,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Gen {
    pub salt: u32,
    warp_x: Noise,
    warp_z: Noise,
    land: Noise,
    temp: Noise,
    humid: Noise,
    mount: Noise,
    variety: Noise,
    river: Noise,
    mushroom: Noise,
    pub height: Noise,
    pub overhang: Noise,
    pub surface: Noise,
    pub detail: Noise,
}

fn stretch(v: f32, gain: f32) -> f32 {
    (0.5 + v * gain).clamp(0.0, 1.0)
}

impl Gen {
    pub fn new(salt: u32) -> Self {
        let n = |layer: u32| Noise::new(salt, 100u32 + layer);
        Self {
            salt,
            warp_x: n(0),
            warp_z: n(1),
            land: n(2),
            temp: n(3),
            humid: n(4),
            mount: n(5),
            variety: n(6),
            river: n(7),
            mushroom: n(8),
            height: n(9),
            overhang: n(10),
            surface: n(11),
            detail: n(12),
        }
    }

    pub fn climate(&self, x: f32, z: f32) -> Climate<'_> {
        let wx = x + self.warp_x.fbm2(x / 130.0, z / 130.0, 2) * 55.0;
        let wz = z + self.warp_z.fbm2(x / 130.0, z / 130.0, 2) * 55.0;
        Climate {
            g: self,
            wx,
            wz,
            land: OnceCell::new(),
            temp: OnceCell::new(),
            humid: OnceCell::new(),
            mount: OnceCell::new(),
            variety: OnceCell::new(),
        }
    }

    pub fn biome(&self, x: f32, z: f32) -> u8 {
        pick(&self.climate(x, z))
    }
}

fn hills_of(id: u8) -> u8 {
    match id {
        FOREST => FOREST_HILLS,
        BIRCH_FOREST => BIRCH_FOREST_HILLS,
        TAIGA => TAIGA_HILLS,
        COLD_TAIGA => COLD_TAIGA_HILLS,
        ICE_PLAINS => ICE_MOUNTAINS,
        DESERT => DESERT_HILLS,
        JUNGLE => JUNGLE_HILLS,
        SAVANNA => SAVANNA_PLATEAU,
        other => other,
    }
}

pub fn pick(c: &Climate) -> u8 {
    if c.land() < OCEAN_LEVEL {
        if c.mushroom() > 0.5 && c.land() < OCEAN_LEVEL - 0.05 {
            return MUSHROOM_ISLAND;
        }
        return if c.temp() < 0.17 {
            FROZEN_OCEAN
        } else if c.land() < DEEP_LEVEL {
            DEEP_OCEAN
        } else {
            OCEAN
        };
    }
    if c.river() < RIVER_WIDTH && c.land() > OCEAN_LEVEL + 0.015 {
        return if c.temp() < 0.17 { FROZEN_RIVER } else { RIVER };
    }
    if c.land() < OCEAN_LEVEL + BEACH_WIDTH {
        return if c.mount() > HILLS_LEVEL {
            STONE_BEACH
        } else if c.temp() < 0.22 {
            COLD_BEACH
        } else {
            BEACH
        };
    }
    let base = climate_biome(c);
    if c.mount() > PEAKS_LEVEL && (0.2..0.72).contains(&c.temp()) {
        return if c.mount() > PEAKS_LEVEL + 0.1 {
            EXTREME_HILLS_PLUS
        } else {
            EXTREME_HILLS
        };
    }
    if c.mount() > HILLS_LEVEL {
        return hills_of(base);
    }
    base
}

fn climate_biome(c: &Climate) -> u8 {
    let t = c.temp();
    if t < 0.22 {
        return if c.humid() < 0.45 {
            ICE_PLAINS
        } else {
            COLD_TAIGA
        };
    }
    let h = c.humid();
    if t < 0.42 {
        return if h < 0.28 {
            PLAINS
        } else if h < 0.7 || c.variety() < 0.5 {
            TAIGA
        } else {
            FOREST
        };
    }
    if t < 0.68 {
        let coastal = c.land() < OCEAN_LEVEL + 0.1;
        return if h > 0.66 && coastal && c.mount() < 0.5 {
            SWAMP
        } else if h < 0.3 {
            PLAINS
        } else if h < 0.52 {
            if c.variety() < 0.5 {
                FOREST
            } else {
                BIRCH_FOREST
            }
        } else if h < 0.74 {
            if c.variety() < 0.45 {
                FOREST
            } else {
                ROOFED_FOREST
            }
        } else if c.variety() < 0.5 {
            ROOFED_FOREST
        } else {
            BIRCH_FOREST
        };
    }
    if h < 0.3 {
        DESERT
    } else if h < 0.5 {
        SAVANNA
    } else if h < 0.6 {
        if c.variety() < 0.5 { SAVANNA } else { PLAINS }
    } else if h < 0.7 {
        JUNGLE_EDGE
    } else {
        JUNGLE
    }
}

fn smoothstep(lo: f32, hi: f32, v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn shape_of(id: u8, c: &Climate) -> Shape {
    match id {
        OCEAN | DEEP_OCEAN | FROZEN_OCEAN => {
            let depth = ((OCEAN_LEVEL - c.land()) / 0.22).clamp(0.0, 1.0);
            shape(
                61.0 - 12.0 * smoothstep(0.0, 0.35, depth) - 14.0 * smoothstep(0.35, 1.0, depth),
                2.5,
                1.5,
            )
        }
        RIVER | FROZEN_RIVER => shape(58.5, 0.3, 0.5),
        BEACH | COLD_BEACH => shape(63.8, 0.8, 0.8),
        STONE_BEACH => shape(64.5, 3.0, 4.0),
        PLAINS | ICE_PLAINS => shape(66.5, 2.2, 1.0),
        DESERT => shape(67.5, 3.5, 1.5),
        DESERT_HILLS => shape(76.0, 10.0, 4.0),
        FOREST | BIRCH_FOREST => shape(68.5, 4.5, 2.0),
        ROOFED_FOREST => shape(68.5, 4.0, 2.0),
        FOREST_HILLS | BIRCH_FOREST_HILLS => shape(78.0, 13.0, 5.0),
        TAIGA | COLD_TAIGA => shape(69.0, 5.0, 2.5),
        TAIGA_HILLS | COLD_TAIGA_HILLS => shape(79.0, 13.0, 5.0),
        ICE_MOUNTAINS => shape(82.0, 20.0, 9.0),
        EXTREME_HILLS => shape(86.0, 30.0, 14.0),
        EXTREME_HILLS_PLUS => shape(92.0, 34.0, 16.0),
        SAVANNA => shape(67.5, 2.2, 1.0),
        SAVANNA_PLATEAU => shape(78.0, 5.0, 2.0),
        SWAMP => shape(62.4, 1.4, 0.5),
        JUNGLE => shape(70.0, 7.0, 3.5),
        JUNGLE_HILLS => shape(80.0, 14.0, 6.0),
        JUNGLE_EDGE => shape(68.5, 5.0, 2.5),
        MUSHROOM_ISLAND => shape(65.0, 6.0, 3.0),
        _ => shape(66.5, 2.2, 1.0),
    }
}

pub fn temperature(id: u8) -> f32 {
    match id {
        DESERT | DESERT_HILLS => 2.0,
        SAVANNA | SAVANNA_PLATEAU => 1.2,
        JUNGLE | JUNGLE_HILLS | JUNGLE_EDGE => 0.95,
        PLAINS => 0.8,
        SWAMP => 0.8,
        FOREST | FOREST_HILLS => 0.7,
        BIRCH_FOREST | BIRCH_FOREST_HILLS => 0.6,
        ROOFED_FOREST => 0.7,
        TAIGA | TAIGA_HILLS => 0.25,
        EXTREME_HILLS | EXTREME_HILLS_PLUS => 0.2,
        STONE_BEACH => 0.2,
        COLD_BEACH => 0.05,
        ICE_PLAINS | ICE_MOUNTAINS | FROZEN_OCEAN | FROZEN_RIVER => 0.0,
        COLD_TAIGA | COLD_TAIGA_HILLS => -0.5,
        _ => 0.5,
    }
}

pub fn cold_at(id: u8, y: i32) -> bool {
    let altitude = (y - 64).max(0) as f32 * 0.05 / 30.0;
    temperature(id) - altitude < 0.15
}

pub fn is_water_biome(id: u8) -> bool {
    matches!(id, OCEAN | DEEP_OCEAN | FROZEN_OCEAN | RIVER | FROZEN_RIVER)
}
