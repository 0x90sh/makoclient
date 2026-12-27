use crate::blocks::{AIR, encode_state, state_id, state_meta};
use crate::chunk::ChunkColumn;
use crate::overworld::Surface;

pub const CLASSIC_FLAT: &str = "3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1;village";

pub const FLAT_PRESETS: [(&str, &str); 8] = [
    ("Classic Flat", CLASSIC_FLAT),
    (
        "Tunnelers' Dream",
        "3;minecraft:bedrock,230*minecraft:stone,5*minecraft:dirt,minecraft:grass;3;stronghold,biome_1,decoration,dungeon,mineshaft",
    ),
    (
        "Water World",
        "3;minecraft:bedrock,5*minecraft:stone,5*minecraft:dirt,5*minecraft:sand,90*minecraft:water;24;biome_1,oceanmonument",
    ),
    (
        "Overworld",
        "3;minecraft:bedrock,59*minecraft:stone,3*minecraft:dirt,minecraft:grass;1;stronghold,biome_1,village,decoration,dungeon,lake,mineshaft,lava_lake",
    ),
    (
        "Snowy Kingdom",
        "3;minecraft:bedrock,59*minecraft:stone,3*minecraft:dirt,minecraft:grass,minecraft:snow_layer;12;biome_1,village",
    ),
    (
        "Bottomless Pit",
        "3;2*minecraft:cobblestone,3*minecraft:dirt,minecraft:grass;1;biome_1,village",
    ),
    (
        "Desert",
        "3;minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone,8*minecraft:sand;2;stronghold,biome_1,village,decoration,dungeon,mineshaft",
    ),
    (
        "Redstone Ready",
        "3;minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone;2;",
    ),
];

const HEIGHT: usize = 256;
const MAX_RUNS: usize = 32;
const PLAINS: u8 = 1;
const MAX_CODE_CHARS: usize = 4096;
const WATER: [u16; 2] = [8, 9];
const LAVA: [u16; 2] = [10, 11];

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FlatTerrain {
    runs: [(u16, u16); MAX_RUNS],
    len: u8,
    biome: u8,
}

impl std::fmt::Debug for FlatTerrain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlatTerrain")
            .field("layers", &self.layers())
            .field("biome", &self.biome)
            .finish()
    }
}

impl FlatTerrain {
    pub fn parse(code: &str) -> Option<Self> {
        if code.len() > MAX_CODE_CHARS {
            return None;
        }
        let mut parts = code.trim().split(';');
        let version: u32 = parts.next()?.trim().parse().ok()?;
        let times = match version {
            3 => '*',
            1 | 2 => 'x',
            _ => return None,
        };
        let mut flat = Self {
            runs: [(AIR, 0); MAX_RUNS],
            len: 0,
            biome: PLAINS,
        };
        let mut height = 0usize;
        for layer in parts.next()?.split(',') {
            let (count, block) = match layer.trim().split_once(times) {
                Some((count, block)) => (count.trim().parse::<usize>().ok()?, block.trim()),
                None => (1, layer.trim()),
            };
            let state = block_state(block, version)?;
            if count == 0 || count > HEIGHT - height {
                return None;
            }
            height += count;
            let len = usize::from(flat.len);
            match flat.runs[..len].last_mut() {
                Some(last) if last.0 == state => last.1 += count as u16,
                _ if len == MAX_RUNS => return None,
                _ => {
                    flat.runs[len] = (state, count as u16);
                    flat.len += 1;
                }
            }
        }
        flat.biome = match parts.next().map(str::trim) {
            None | Some("") => PLAINS,
            Some(text) => text.parse().ok()?,
        };
        Some(flat)
    }

    pub fn from_code(code: &str) -> Self {
        Self::parse(code)
            .or_else(|| Self::parse(CLASSIC_FLAT))
            .unwrap_or(Self {
                runs: [(AIR, 0); MAX_RUNS],
                len: 0,
                biome: PLAINS,
            })
    }

    pub fn normalized(code: &str) -> String {
        if Self::parse(code).is_some() {
            code.trim().to_string()
        } else {
            CLASSIC_FLAT.to_string()
        }
    }

    pub fn biome(&self) -> u8 {
        self.biome
    }

    fn runs(&self) -> impl Iterator<Item = (usize, u16, usize)> + '_ {
        self.runs[..usize::from(self.len)]
            .iter()
            .scan(0usize, |y, &(state, count)| {
                let start = *y;
                *y += usize::from(count);
                Some((start, state, usize::from(count)))
            })
    }

    pub fn layers(&self) -> Vec<(u16, u8, usize)> {
        let top = self.top().map_or(0, |y| y + 1);
        self.runs()
            .filter(|&(start, _, _)| start < top)
            .map(|(_, state, count)| (state_id(state), state_meta(state), count))
            .collect()
    }

    fn highest(&self, wanted: impl Fn(u16) -> bool) -> Option<(usize, u16)> {
        self.runs()
            .filter(|&(_, state, _)| wanted(state))
            .last()
            .map(|(start, state, count)| (start + count - 1, state))
    }

    fn top(&self) -> Option<usize> {
        self.highest(|state| state != AIR).map(|(y, _)| y)
    }

    pub fn spawn_pos(&self) -> [f64; 3] {
        let feet = self.top().map_or(64, |y| y + 1);
        [0.5, feet as f64, 0.5]
    }

    pub fn chunk(&self, cx: i32, cz: i32) -> ChunkColumn {
        let mut column = ChunkColumn::air(cx, cz);
        for (start, state, count) in self.runs() {
            if state == AIR {
                continue;
            }
            for y in start..start + count {
                for lz in 0..16 {
                    for lx in 0..16 {
                        column.set(cx * 16 + lx, y as i32, cz * 16 + lz, state);
                    }
                }
            }
        }
        column
    }

    pub fn surface(&self) -> Surface {
        let liquid =
            |state: u16| WATER.contains(&state_id(state)) || LAVA.contains(&state_id(state));
        let water = self
            .highest(|state| WATER.contains(&state_id(state)))
            .map(|(y, _)| y);
        let floor = self.highest(|state| state != AIR && !liquid(state));
        let state = floor.map_or(AIR, |(_, state)| state);
        Surface {
            height: floor.map_or(0, |(y, _)| y as i32),
            block: state_id(state),
            data: state_meta(state),
            biome: self.biome,
            water_level: water
                .filter(|&w| floor.is_none_or(|(f, _)| w > f))
                .map(|w| w as i32),
        }
    }
}

fn block_state(text: &str, version: u32) -> Option<u16> {
    let (name, meta) = match text.rsplit_once(':') {
        Some((name, meta)) if !meta.is_empty() && meta.bytes().all(|b| b.is_ascii_digit()) => {
            (name, meta.parse::<u8>().ok()?)
        }
        _ => (text, 0),
    };
    if meta > 15 {
        return None;
    }
    let id = if version < 3 {
        name.parse::<u16>().ok()?
    } else {
        mako_world::blocks::block_id(name)?
    };
    (id < 4096).then(|| encode_state(id, meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_flat_is_bedrock_two_dirt_and_grass_on_plains() {
        let flat = FlatTerrain::parse(CLASSIC_FLAT).expect("classic");
        assert_eq!(flat.layers(), vec![(7, 0, 1), (3, 0, 2), (2, 0, 1)]);
        assert_eq!(flat.biome(), 1);
        assert_eq!(flat.spawn_pos(), [0.5, 4.0, 0.5]);
        let column = flat.chunk(-2, 5);
        assert_eq!(column.get(-32, 0, 80) >> 4, 7);
        assert_eq!(column.get(-17, 2, 95) >> 4, 3);
        assert_eq!(column.get(-20, 3, 85) >> 4, 2);
        assert_eq!(column.get(-20, 4, 85), AIR);
        let surface = flat.surface();
        assert_eq!((surface.height, surface.block), (3, 2));
        assert_eq!(surface.water_level, None);
    }

    #[test]
    fn every_built_in_preset_parses() {
        for (name, code) in FLAT_PRESETS {
            let flat = FlatTerrain::parse(code).unwrap_or_else(|| panic!("{name}"));
            assert!(!flat.layers().is_empty(), "{name}");
            assert_eq!(FlatTerrain::normalized(code), code);
        }
        let water = FlatTerrain::parse(FLAT_PRESETS[2].1).expect("water world");
        assert_eq!(water.biome(), 24);
        let surface = water.surface();
        assert_eq!(surface.height, 15);
        assert_eq!(surface.water_level, Some(105));
        let snowy = FlatTerrain::parse(FLAT_PRESETS[4].1).expect("snowy");
        assert_eq!(snowy.layers().last(), Some(&(78, 0, 1)));
    }

    #[test]
    fn metadata_numeric_ids_and_older_versions_are_read() {
        let flat = FlatTerrain::parse("3;minecraft:bedrock,3*35:14,minecraft:stone:6;4").unwrap();
        assert_eq!(flat.layers(), vec![(7, 0, 1), (35, 14, 3), (1, 6, 1)]);
        assert_eq!(flat.biome(), 4);
        let old = FlatTerrain::parse("2;7,2x3,2;1;village").unwrap();
        assert_eq!(old.layers(), vec![(7, 0, 1), (3, 0, 2), (2, 0, 1)]);
    }

    #[test]
    fn a_broken_code_falls_back_to_classic_flat() {
        for code in [
            "",
            "flat",
            "4;minecraft:stone;1",
            "3;minecraft:nope;1",
            "3;0*minecraft:stone;1",
            "3;300*minecraft:stone;1",
            &format!("3;minecraft:bedrock,{}*minecraft:stone;1", usize::MAX),
            &format!("3;minecraft:bedrock,{}*minecraft:stone;1", usize::MAX - 9),
            "3;minecraft:stone:16;1",
            "3;minecraft:stone;plains",
            &format!(
                "3;{};1",
                ["minecraft:stone", "minecraft:dirt"].repeat(17).join(",")
            ),
        ] {
            assert!(FlatTerrain::parse(code).is_none(), "{code}");
            assert_eq!(FlatTerrain::normalized(code), CLASSIC_FLAT);
            assert_eq!(
                FlatTerrain::from_code(code),
                FlatTerrain::parse(CLASSIC_FLAT).unwrap()
            );
        }
    }

    #[test]
    fn an_empty_world_spawns_at_sea_height() {
        let flat = FlatTerrain::parse("3;minecraft:air;127").unwrap();
        assert_eq!(flat.spawn_pos()[1], 64.0);
        assert_eq!(flat.chunk(0, 0).filled_sections(), 0);
    }
}
