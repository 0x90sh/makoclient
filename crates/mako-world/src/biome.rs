use crate::{ColumnPos, SECTION_SIZE, World};

pub const PLAINS: u8 = 1;
pub const SNOW_TEMPERATURE: f32 = 0.15;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Climate {
    pub temperature: f32,
    pub rainfall: f32,
}

const fn climate(temperature: f32, rainfall: f32) -> Climate {
    Climate {
        temperature,
        rainfall,
    }
}

const PLAINS_CLIMATE: Climate = climate(0.8, 0.4);

pub fn biome_climate(id: u8) -> Climate {
    match id {
        0 | 7 | 9 | 24 | 127 => climate(0.5, 0.5),
        1 | 16 | 129 => PLAINS_CLIMATE,
        2 | 8 | 17 | 37..=39 | 130 | 165..=167 => climate(2.0, 0.0),
        3 | 20 | 34 | 131 | 162 => climate(0.2, 0.3),
        4 | 18 | 29 | 132 | 157 => climate(0.7, 0.8),
        5 | 19 | 133 | 160 | 161 => climate(0.25, 0.8),
        6 | 134 => climate(0.8, 0.9),
        10..=13 | 140 => climate(0.0, 0.5),
        14 | 15 => climate(0.9, 1.0),
        21 | 22 | 149 => climate(0.95, 0.9),
        23 | 151 => climate(0.95, 0.8),
        25 => climate(0.2, 0.3),
        26 => climate(0.05, 0.3),
        27 | 28 | 155 | 156 => climate(0.6, 0.6),
        30 | 31 | 158 => climate(-0.5, 0.4),
        32 | 33 => climate(0.3, 0.8),
        35 | 163 => climate(1.2, 0.0),
        36 | 164 => climate(1.0, 0.0),
        _ => PLAINS_CLIMATE,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precipitation {
    None,
    Rain,
    Snow,
}

pub fn precipitation(id: u8, y: i32) -> Precipitation {
    let climate = biome_climate(id);
    if climate.rainfall <= 0.0 {
        return Precipitation::None;
    }
    if adjusted_temperature(climate.temperature, y) < SNOW_TEMPERATURE {
        Precipitation::Snow
    } else {
        Precipitation::Rain
    }
}

fn adjusted_temperature(temperature: f32, y: i32) -> f32 {
    if y > 64 {
        temperature - (y - 64) as f32 * 0.05 / 30.0
    } else {
        temperature
    }
}

impl World {
    pub fn precipitation_height(
        &self,
        x: i32,
        z: i32,
        blocks: impl Fn(u16) -> bool,
    ) -> Option<i32> {
        let column = self.column(ColumnPos {
            x: x >> 4,
            z: z >> 4,
        })?;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        for (index, section) in column.sections.iter().enumerate().rev() {
            let Some(section) = section else {
                continue;
            };
            if section.is_empty() {
                continue;
            }
            for ly in (0..SECTION_SIZE).rev() {
                if blocks(section.get(lx, ly, lz).id()) {
                    return Some((index * SECTION_SIZE + ly) as i32 + 1);
                }
            }
        }
        Some(0)
    }

    pub fn biome_at(&self, x: i32, z: i32) -> u8 {
        self.column(ColumnPos {
            x: x >> 4,
            z: z >> 4,
        })
        .and_then(|column| column.biomes.as_ref())
        .map_or(PLAINS, |biomes| biomes[((z & 15) * 16 + (x & 15)) as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Column;

    #[test]
    fn deserts_savannas_and_mesas_have_no_precipitation() {
        for id in [2, 8, 17, 35, 36, 37, 38, 39, 130, 163, 165] {
            assert_eq!(precipitation(id, 70), Precipitation::None, "biome {id}");
        }
    }

    #[test]
    fn cold_biomes_snow_and_warm_ones_rain() {
        for id in [10, 11, 12, 13, 26, 30, 31, 140, 158] {
            assert_eq!(precipitation(id, 70), Precipitation::Snow, "biome {id}");
        }
        for id in [0, 1, 4, 6, 7, 16, 21, 27] {
            assert_eq!(precipitation(id, 70), Precipitation::Rain, "biome {id}");
        }
    }

    #[test]
    fn the_snow_line_is_a_temperature_of_point_one_five() {
        assert_eq!(precipitation(3, 64), Precipitation::Rain);
        assert_eq!(precipitation(26, 64), Precipitation::Snow);
        assert_eq!(precipitation(5, 64), Precipitation::Rain);
    }

    #[test]
    fn height_cools_the_air_above_sea_level() {
        assert_eq!(precipitation(3, 64), Precipitation::Rain);
        assert_eq!(precipitation(3, 80), Precipitation::Rain);
        assert_eq!(precipitation(3, 100), Precipitation::Snow);
        assert_eq!(precipitation(5, 120), Precipitation::Rain);
        assert_eq!(precipitation(5, 255), Precipitation::Snow);
    }

    #[test]
    fn unknown_ids_behave_like_plains() {
        assert_eq!(biome_climate(200), PLAINS_CLIMATE);
        assert_eq!(precipitation(200, 70), Precipitation::Rain);
    }

    #[test]
    fn biome_lookup_uses_z_major_order_and_defaults_to_plains() {
        let mut world = World::new();
        assert_eq!(world.biome_at(3, 4), PLAINS);
        let mut biomes = Box::new([PLAINS; 256]);
        biomes[5 * 16 + 2] = 12;
        let mut column = Column::empty();
        column.biomes = Some(biomes);
        world.insert_column(ColumnPos { x: -1, z: 0 }, column);
        assert_eq!(world.biome_at(-14, 5), 12);
        assert_eq!(world.biome_at(-14, 4), PLAINS);
        assert_eq!(world.biome_at(2, 5), PLAINS);
    }

    #[test]
    fn precipitation_stops_at_the_highest_blocking_block() {
        let mut world = World::new();
        assert_eq!(world.precipitation_height(0, 0, |id| id != 0), None);
        world.insert_column(ColumnPos { x: 0, z: 0 }, Column::empty());
        assert_eq!(world.precipitation_height(3, 3, |id| id != 0), Some(0));
        world.set_block(3, 20, 3, crate::BlockState::new(1, 0));
        world.set_block(3, 70, 3, crate::BlockState::new(18, 0));
        world.set_block(3, 90, 3, crate::BlockState::new(31, 1));
        let solid = |id: u16| id == 1 || id == 18;
        assert_eq!(world.precipitation_height(3, 3, solid), Some(71));
        assert_eq!(world.precipitation_height(4, 3, solid), Some(0));
        assert_eq!(world.precipitation_height(3, 3, |id| id == 1), Some(21));
    }
}
