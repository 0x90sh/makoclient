//! The two built-in parts of badlands: the terracotta bands (rule `bandlands`) and the pillars of
//! eroded badlands.
//!
//! No page describes the numbers. They were measured on the real server with the packs of
//! `tools/worldgen-oracle/surface_probes.py`; `docs/plans/2026-12-30-worldgen-surface-sources.md`
//! describes the searches, what they leave open and what was suspected before them.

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
/// The draws were found by search over the tables of 32 seeds (probe `SP_BANDS_PLAIN`). Whether a
/// white at the last entry draws for a light gray above it cannot be seen: nothing comes after it.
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
        let surface = self.surface.sample(x, 0.0, z);
        // The blocks leave 170.1561 to 170.1568 for the first factor and 562.494 to 562.502 for the
        // second.
        let side = (170.156_25 * surface * surface).min(562.5 * pillar * pillar);
        let roof = (self.roof.sample(x * 0.75, 0.0, z * 0.75) * 75.0)
            .abs()
            .ceil()
            + 24.0;
        Some((64.0 + side.min(roof)).floor() as i32)
    }
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha256};

    use super::super::rng::Positional;
    use super::super::seed_from_text;
    use super::*;

    /// Seed and hash (the first 8 bytes of the SHA-256) of the real server's table, probe
    /// `SP_BANDS_PLAIN`, written from Y 0 up with the letters of [`letter`]. The rule was found
    /// from the seeds 0 to 30 and mako alone; it predicted the other ten.
    const SERVER: [(&str, u64); 42] = [
        ("0", 0x5e0a_a837_c343_363f),
        ("1", 0x897a_5aeb_d7d1_7fcd),
        ("2", 0x4293_6bca_bca1_3f14),
        ("3", 0xcb80_f302_8f8b_deaa),
        ("4", 0x9409_76e1_15fb_4c7f),
        ("5", 0x50a0_e233_ba27_444a),
        ("6", 0x6b3e_a7b4_d716_2a7f),
        ("7", 0x51f0_7f60_56e0_96fe),
        ("8", 0x8f68_806c_54ff_da71),
        ("9", 0x9359_60a5_c027_6b53),
        ("10", 0xed36_cd1b_3733_9192),
        ("11", 0xcf18_74d8_44cb_6703),
        ("12", 0xf59d_0bc0_3010_163c),
        ("13", 0x842f_0bae_1a51_2a25),
        ("14", 0x819e_0ac8_718d_6460),
        ("15", 0xbbaf_2396_b820_6244),
        ("16", 0xa39b_7eb5_6abb_b9e0),
        ("17", 0xbb76_50a9_d756_d985),
        ("18", 0x24c9_c285_e1f4_132e),
        ("19", 0xb33f_492c_d353_522d),
        ("20", 0xaa51_4549_dcff_f265),
        ("21", 0xd236_7030_1352_e3bc),
        ("22", 0x6305_cd26_f8a4_a1d3),
        ("23", 0xd247_80ae_0d31_f132),
        ("24", 0x9276_a195_2ba9_cf5a),
        ("25", 0xf9c9_4c2b_43ab_7346),
        ("26", 0x538c_afcd_a18c_4d97),
        ("27", 0x8bab_e1d4_08ba_a3a0),
        ("28", 0x9780_8240_3645_48ab),
        ("29", 0xc44f_9aef_56b2_ab62),
        ("30", 0xf9dc_d7ce_ce1d_b5ca),
        ("932", 0x66c2_36e2_6724_0e2f),
        ("1001", 0xae86_0fff_41ec_4b55),
        ("1002", 0xbe54_bc45_d72e_3e31),
        ("1003", 0x14cc_30e2_15c7_41fd),
        ("1004", 0xec0d_ce71_8a1a_ebf9),
        ("1005", 0x1189_1782_5062_9c59),
        ("1395", 0x3965_15d8_fe3f_78ea),
        ("2222", 0x2339_4020_aaf8_03a6),
        ("3560", 0xf19e_5d01_b83d_4f88),
        ("3663", 0x3315_d44f_e96c_3944),
        ("mako", 0x7e9b_418f_5a1f_1a99),
    ];

    fn letter(band: Band) -> u8 {
        match band {
            Band::Plain => b'.',
            Band::Orange => b'o',
            Band::Yellow => b'y',
            Band::Brown => b'b',
            Band::Red => b'r',
            Band::White => b'w',
            Band::LightGray => b'g',
        }
    }

    fn table(seed: &str) -> [Band; BANDS] {
        let seed = seed_from_text(seed).expect("seed");
        bands(&mut Positional::from_world_seed(seed).from_hash_of("minecraft:clay_bands"))
    }

    #[test]
    fn band_tables_match_the_server() {
        for (seed, want) in SERVER {
            let digest = Sha256::digest(table(seed).map(letter));
            let got = digest[..8]
                .iter()
                .fold(0u64, |hash, byte| (hash << 8) | u64::from(*byte));
            assert_eq!(got, want, "seed {seed}");
        }
    }

    /// For a reader: what a wrong hash above would not tell.
    #[test]
    fn whites_have_room_and_light_gray_only_beside_them() {
        for seed in 0..500 {
            let table = table(&seed.to_string());
            assert_eq!(table[0], Band::White);
            let whites: Vec<usize> = (0..BANDS).filter(|&i| table[i] == Band::White).collect();
            assert!((9..=15).contains(&whites.len()), "seed {seed}");
            for pair in whites.windows(2) {
                assert!((4..=19).contains(&(pair[1] - pair[0])), "seed {seed}");
            }
            for i in (0..BANDS).filter(|&i| table[i] == Band::LightGray) {
                assert!(
                    whites.contains(&(i + 1)) || whites.contains(&(i.wrapping_sub(1))),
                    "seed {seed} entry {i}"
                );
            }
        }
    }

    #[test]
    fn entry_0_is_at_y_0_and_the_table_repeats() {
        assert_eq!(band_index(0, 0), 0);
        assert_eq!(band_index(191, 0), 191);
        assert_eq!(band_index(192, 0), 0);
        assert_eq!(band_index(-1, 0), 191);
        assert_eq!(band_index(-64, 34), 162);
        assert_eq!(band_index(10, -34), 168);
    }
}
