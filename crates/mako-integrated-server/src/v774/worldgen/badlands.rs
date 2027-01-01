//! The two built-in parts of badlands: the terracotta bands (rule `bandlands`) and the pillars of
//! eroded badlands.
//!
//! No page describes the numbers, so all of them were measured on the real server with the
//! packs of `tools/worldgen-oracle/surface_probes.py`; the tables and the searches are described in
//! `docs/plans/2026-12-30-worldgen-surface-sources.md`.

use super::noise::NormalNoise;
use super::rng::Xoroshiro;

/// The bands repeat after this many blocks, and entry 0 is at Y 0 (probe `SP_BANDS_PLAIN`).
pub const BANDS: usize = 192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Plain,
    Orange,
    Yellow,
    Brown,
    Red,
    White,
    LightGray,
}

impl Band {
    pub const ALL: [(Self, &'static str); 7] = [
        (Self::Plain, "minecraft:terracotta"),
        (Self::Orange, "minecraft:orange_terracotta"),
        (Self::Yellow, "minecraft:yellow_terracotta"),
        (Self::Brown, "minecraft:brown_terracotta"),
        (Self::Red, "minecraft:red_terracotta"),
        (Self::White, "minecraft:white_terracotta"),
        (Self::LightGray, "minecraft:light_gray_terracotta"),
    ];
}

/// The band table of one world. `random` is the world's random named `minecraft:clay_bands`.
/// Every draw was found by search over the tables of 32 seeds (probe `SP_BANDS_PLAIN`).
pub fn bands(random: &mut Xoroshiro) -> [Band; BANDS] {
    let mut table = [Band::Plain; BANDS];
    let mut next = 1 + random.next_int(5) as usize;
    loop {
        if let Some(band) = table.get_mut(next) {
            *band = Band::Orange;
        }
        if next >= BANDS - 1 {
            break;
        }
        next += 2 + random.next_int(5) as usize;
    }
    for (band, shortest) in [(Band::Yellow, 1), (Band::Brown, 2), (Band::Red, 1)] {
        for _ in 0..6 + random.next_int(10) {
            let length = shortest + random.next_int(3) as usize;
            let start = random.next_int(BANDS as u32) as usize;
            table[start..(start + length).min(BANDS)].fill(band);
        }
    }
    let mut at = 0;
    for _ in 0..9 + random.next_int(7) {
        if at >= BANDS {
            break;
        }
        table[at] = Band::White;
        if at > 0 && random.next_long() & 1 == 1 {
            table[at - 1] = Band::LightGray;
        }
        if at < BANDS - 1 && random.next_long() & 1 == 1 {
            table[at + 1] = Band::LightGray;
        }
        at += 4 + random.next_int(16) as usize;
    }
    table
}

/// How far the table is moved in a column, from the noise `clay_bands_offset` (probes `SP_BANDS`
/// and `SP_BANDS_SLOPE`: every shift from -34 to 34 starts where four times the noise is half way).
pub fn band_shift(offset: &NormalNoise, x: f64, z: f64) -> i32 {
    (offset.sample(x, 0.0, z) * 4.0 + 0.5).floor() as i32
}

pub fn band_index(y: i32, shift: i32) -> usize {
    (y + shift).rem_euclid(BANDS as i32) as usize
}

/// The noises `badlands_surface`, `badlands_pillar` and `badlands_pillar_roof`.
pub struct Pillars {
    pub surface: NormalNoise,
    pub pillar: NormalNoise,
    pub roof: NormalNoise,
}

impl Pillars {
    /// The highest block of the pillar in this column, wherever the ground is. Probes
    /// `SP_PILLARS_*`: no pillar without the surface or the pillar noise, a flat top at 88
    /// without the roof noise.
    pub fn top(&self, x: f64, z: f64) -> Option<i32> {
        let pillar = self.pillar.sample(x * 0.2, 0.0, z * 0.2);
        if pillar <= 0.0 {
            return None;
        }
        let side = (self.surface.sample(x, 0.0, z) * 8.25)
            .abs()
            .min(pillar * 15.0);
        let roof = (self.roof.sample(x * 0.75, 0.0, z * 0.75) * 75.0)
            .abs()
            .ceil()
            + 24.0;
        Some((64.0 + (side * side * 2.5).min(roof)).floor() as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::super::rng::Positional;
    use super::*;

    /// Tables of the real server (probe `SP_BANDS_PLAIN`), from Y 0 up.
    #[test]
    fn band_tables_match_the_server() {
        let letter = |band| match band {
            Band::Plain => '.',
            Band::Orange => 'o',
            Band::Yellow => 'y',
            Band::Brown => 'b',
            Band::Red => 'r',
            Band::White => 'w',
            Band::LightGray => 'g',
        };
        let mut rows = 0;
        for line in include_str!("testdata/band_tables.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
        {
            let (seed, want) = line.split_once(' ').expect("row");
            let seed = super::super::seed_from_text(seed).expect("seed");
            let mut random = Positional::from_world_seed(seed).from_hash_of("minecraft:clay_bands");
            let got: String = bands(&mut random).into_iter().map(letter).collect();
            assert_eq!(got, want, "seed {seed}");
            rows += 1;
        }
        assert!(rows >= 32);
    }
}
