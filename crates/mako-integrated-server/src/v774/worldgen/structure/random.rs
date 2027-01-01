//! The numbers a structure draws while it is built into a chunk.
//!
//! Sources:
//! - the seed of a chunk and how ints, floats and longs are cut from Xoroshiro128++: cubiomes
//!   (MIT, commit e61f905) `finders.c` `getPopulationSeed`, `rng.h` `xNextLongJ`, `xNextIntJ`;
//! - the number added to it: measured on the loot seeds of chests in run 53170116238. For the
//!   igloo only 40003 of 671 candidates (0 to 60 in each of 11 steps of 10000) gives them. Ten
//!   more structures of the same generation step fit 40000 plus their place in the alphabetical
//!   list of that step. With it all 408 chests of igloos, ships and portals in run 53206625698
//!   have their real loot seed. Other steps were not measured, so they give nothing.

use serde_json::Value;

use super::super::rng::Xoroshiro;
use super::data::StructureData;

const SURFACE_STEP: &str = "surface_structures";
const SURFACE_SALT: i64 = 40_000;

#[derive(Debug, Clone)]
pub struct StructureRandom(Xoroshiro);

impl StructureRandom {
    pub fn new(data: &StructureData, id: &str, seed: i64, cx: i32, cz: i32) -> Option<Self> {
        let surface = |id: &str| {
            data.structures
                .get(id)
                .and_then(|s| s.json.get("step"))
                .and_then(Value::as_str)
                == Some(SURFACE_STEP)
        };
        if !surface(id) {
            return None;
        }
        let before = data
            .structures
            .keys()
            .filter(|other| other.as_str() < id && surface(other))
            .count();
        let salt = SURFACE_SALT + before as i64;
        let mut world = Self(Xoroshiro::from_seed(seed as u64));
        let a = world.long() | 1;
        let b = world.long() | 1;
        let chunk = i64::from(cx * 16)
            .wrapping_mul(a)
            .wrapping_add(i64::from(cz * 16).wrapping_mul(b))
            ^ seed;
        Some(Self(Xoroshiro::from_seed(chunk.wrapping_add(salt) as u64)))
    }

    pub fn int(&mut self, bound: u32) -> i32 {
        let bound = i64::from(bound.max(1));
        if bound & (bound - 1) == 0 {
            return ((bound * self.bits(31)) >> 31) as i32;
        }
        loop {
            let bits = self.bits(31);
            let value = bits % bound;
            if bits - value + (bound - 1) <= i64::from(i32::MAX) {
                return value as i32;
            }
        }
    }

    pub fn float(&mut self) -> f32 {
        self.bits(24) as f32 / (1u32 << 24) as f32
    }

    pub fn double(&mut self) -> f64 {
        let high = self.bits(26);
        let low = self.bits(27);
        ((high << 27) + low) as f64 / (1u64 << 53) as f64
    }

    fn bits(&mut self, count: u32) -> i64 {
        (self.0.next_long() >> (64 - count)) as i64
    }

    pub fn long(&mut self) -> i64 {
        let high = self.bits(32) as i32;
        let low = self.bits(32) as i32;
        (i64::from(high) << 32).wrapping_add(i64::from(low))
    }
}
