//! Which chunks a structure set picks, before any biome check.
//!
//! Sources, all cubiomes (MIT, commit e61f905):
//! - region seed and linear or triangular offsets: `finders.h` `getFeatureChunkInRegion`,
//!   `getLargeStructureChunkInRegion`;
//! - the large feature seed: `finders.h` `chunkGenerateRnd`;
//! - `legacy_type_1`: `finders.c` `setAttemptSeed` and the outpost case of `getStructurePos`;
//! - `legacy_type_2`: the treasure case of `getStructurePos` (fixed salt 10387320, also in Minecraft
//!   Wiki "Structure set");
//! - `legacy_type_3`: `finders.c` `getMineshafts`;
//! - the ring walk: `finders.c` `initFirstStronghold` and `nextStronghold`.
//!
//! `java.util.Random` follows the Java SE API specification. The `default` reduction method is not
//! used by any vanilla set and has no measured source here, so such a set places nothing.

use std::f64::consts::PI;

use super::super::noise::{JavaRandom, PerlinRandom};
use super::data::{Placement, Reduction, StructureData};

const REGION_X: i64 = 341_873_128_712;
const REGION_Z: i64 = 132_897_987_541;
const LEGACY_TYPE_2_SALT: i64 = 10_387_320;

pub fn next_long(random: &mut JavaRandom) -> i64 {
    let hi = i64::from(random.next(32));
    let lo = i64::from(random.next(32));
    (hi << 32).wrapping_add(lo)
}

pub fn next_float(random: &mut JavaRandom) -> f32 {
    random.next(24) as f32 / (1u32 << 24) as f32
}

fn region_random(seed: i64, x: i32, z: i32, salt: i64) -> JavaRandom {
    JavaRandom::new(
        i64::from(x)
            .wrapping_mul(REGION_X)
            .wrapping_add(i64::from(z).wrapping_mul(REGION_Z))
            .wrapping_add(seed)
            .wrapping_add(salt),
    )
}

pub fn large_feature_random(seed: i64, cx: i32, cz: i32) -> JavaRandom {
    let mut random = JavaRandom::new(seed);
    let a = next_long(&mut random);
    let b = next_long(&mut random);
    JavaRandom::new(i64::from(cx).wrapping_mul(a) ^ i64::from(cz).wrapping_mul(b) ^ seed)
}

pub fn spread_chunk(
    seed: i64,
    region: (i32, i32),
    spacing: i32,
    separation: i32,
    triangular: bool,
    salt: i32,
) -> (i32, i32) {
    let mut random = region_random(seed, region.0, region.1, i64::from(salt));
    let range = (spacing - separation).max(1) as u32;
    let mut offset = || {
        if triangular {
            ((random.next_int(range) + random.next_int(range)) / 2) as i32
        } else {
            random.next_int(range) as i32
        }
    };
    let x = offset();
    let z = offset();
    (
        region.0.wrapping_mul(spacing).wrapping_add(x),
        region.1.wrapping_mul(spacing).wrapping_add(z),
    )
}

fn passes_frequency(seed: i64, cx: i32, cz: i32, frequency: f32, reduction: Reduction) -> bool {
    if frequency >= 1.0 {
        return true;
    }
    match reduction {
        Reduction::Default => false,
        Reduction::LegacyType1 => {
            let mixed = i64::from((cx >> 4) ^ ((cz >> 4) << 4)) ^ seed;
            let mut random = JavaRandom::new(mixed);
            random.next(31);
            let bound = (1.0 / frequency) as i32;
            bound > 0 && random.next_int(bound as u32) == 0
        }
        Reduction::LegacyType2 => {
            next_float(&mut region_random(seed, cx, cz, LEGACY_TYPE_2_SALT)) < frequency
        }
        Reduction::LegacyType3 => {
            large_feature_random(seed, cx, cz).next_double() < f64::from(frequency)
        }
    }
}

pub fn is_placement_chunk(
    data: &StructureData,
    placement: &Placement,
    seed: i64,
    cx: i32,
    cz: i32,
) -> bool {
    let Placement::RandomSpread {
        spacing,
        separation,
        triangular,
        salt,
        frequency,
        reduction,
        exclusion,
    } = placement
    else {
        return false;
    };
    let region = (cx.div_euclid(*spacing), cz.div_euclid(*spacing));
    if spread_chunk(seed, region, *spacing, *separation, *triangular, *salt) != (cx, cz)
        || !passes_frequency(seed, cx, cz, *frequency, *reduction)
    {
        return false;
    }
    let Some((other, radius)) = exclusion else {
        return true;
    };
    let Some(other) = data.set(other) else {
        return true;
    };
    let near = |dx: i32, dz: i32| match &other.placement {
        Placement::RandomSpread {
            exclusion: None, ..
        } => is_placement_chunk(data, &other.placement, seed, cx + dx, cz + dz),
        _ => false,
    };
    !(-radius..=*radius).any(|dx| (-radius..=*radius).any(|dz| near(dx, dz)))
}

fn java_round(value: f64) -> i32 {
    (value + 0.5).floor() as i32
}

pub fn ring_chunks(
    seed: i64,
    distance: i32,
    count: usize,
    spread: usize,
    mut prefer: impl FnMut(i32, i32, JavaRandom) -> (i32, i32),
) -> Vec<(i32, i32)> {
    let mut random = JavaRandom::new(seed);
    let distance = f64::from(distance);
    let mut angle = random.next_double() * PI * 2.0;
    let mut ring = 0usize;
    let mut in_ring = 0usize;
    let mut ring_size = spread;
    let mut out = Vec::with_capacity(count);
    for index in 0..count {
        let radius = 4.0 * distance
            + distance * ring as f64 * 6.0
            + (random.next_double() - 0.5) * (distance * 2.5);
        let cx = java_round(angle.cos() * radius);
        let cz = java_round(angle.sin() * radius);
        let fork = JavaRandom::new(next_long(&mut random));
        out.push(prefer(cx, cz, fork));
        angle += PI * 2.0 / ring_size as f64;
        in_ring += 1;
        if in_ring == ring_size {
            ring += 1;
            in_ring = 0;
            ring_size += 2 * ring_size / (ring + 1);
            ring_size = ring_size.min(count - index).max(1);
            angle += random.next_double() * PI * 2.0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_offsets_stay_inside_the_region() {
        for region in [(0, 0), (-1, 3), (100, -100)] {
            for triangular in [false, true] {
                let (cx, cz) = spread_chunk(1234, region, 34, 8, triangular, 10_387_312);
                assert!((0..26).contains(&(cx - region.0 * 34)));
                assert!((0..26).contains(&(cz - region.1 * 34)));
            }
        }
    }

    #[test]
    fn one_chunk_spacing_picks_every_chunk() {
        assert_eq!(spread_chunk(7, (-5, 9), 1, 0, false, 0), (-5, 9));
    }

    #[test]
    fn rings_hold_three_then_six() {
        let chunks = ring_chunks(0, 32, 9, 3, |x, z, _| (x, z));
        let radius = |(x, z): (i32, i32)| f64::from(x * x + z * z).sqrt();
        assert_eq!(chunks.len(), 9);
        assert!(chunks[..3].iter().all(|&c| radius(c) < 170.0));
        assert!(chunks[3..].iter().all(|&c| radius(c) > 270.0));
    }
}
