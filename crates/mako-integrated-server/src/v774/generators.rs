//! Which generator makes the land of a 1.21.11 world. Only changed blocks are in a saved world, so
//! its land has to come out the same for ever: blocks, biomes and the spawn point.
//!
//! **Before you change a row:** a row that is `out` never changes again, not even to fix a mistake.
//! New land goes into the row that is not `out`; everybody works in the same one, and there is at
//! most one. Its worlds open only with `MAKO_VANILLA_WORLDGEN=1`, and their land may still change.
//! It gets `out` in the pull request that gives it to players, together with its hash in
//! `tests/v774_old_worlds` and its copy in the test below. If a row that is `out` would have to
//! change, add the next number: one for a release at most, never one for each pull request.
//!
//! A stage that is corrected after its row is `out` gets a new version (2), and the code of
//! version 1 stays.

use crate::save::SaveError;

/// Review only: which wrong change this run tries.
pub fn mutant() -> u32 {
    static MUTANT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MUTANT.get_or_init(|| {
        let text = std::env::var("MAKO_MUTANT").unwrap_or_default();
        text.parse().unwrap_or(0)
    })
}

/// The steps after shape and biomes. 0 is off, 1 the first version of a step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stages {
    pub surface: u8,
    pub aquifers: u8,
    pub ores: u8,
    pub carvers: u8,
    pub features: u8,
    pub structures: u8,
}

impl Stages {
    const NONE: Self = Self {
        surface: 0,
        aquifers: 0,
        ores: 0,
        carvers: 0,
        features: 0,
        structures: 0,
    };

    /// The first step that is on but has no code yet. Who writes one takes its line away.
    pub(super) fn missing(&self) -> Option<&'static str> {
        [
            ("surface", self.surface),
            ("aquifers", self.aquifers),
            ("ores", self.ores),
            ("carvers", self.carvers),
            ("features", self.features),
            ("structures", self.structures),
        ]
        .into_iter()
        .find_map(|(name, version)| (version != 0).then_some(name))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Makes {
    /// `terrain.rs`
    First,
    /// `terrain_v2.rs`, shared with 1.8.9
    Second,
    /// `terrain_vanilla.rs`, with the player's own game files
    Vanilla(Stages),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generator {
    pub number: u32,
    pub makes: Makes,
    /// Players have worlds of it.
    pub out: bool,
}

pub const GENERATORS: [Generator; 4] = [
    Generator {
        number: 1,
        makes: Makes::First,
        out: true,
    },
    Generator {
        number: 2,
        makes: Makes::Second,
        out: true,
    },
    Generator {
        number: 3,
        makes: Makes::Vanilla(Stages::NONE),
        out: true,
    },
    Generator {
        number: 4,
        makes: Makes::Vanilla(Stages::NONE),
        out: false,
    },
];

/// What flat worlds say, whose layers are always the same. Those of Mako 0.1.28 say 1.
pub(super) const FLAT: u32 = 2;

/// What new generated worlds get. 1.8.9 counts its own generators (`overworld::GENERATOR_VERSION`).
pub(super) const NEW: u32 = 2;

/// The generator with this number, which has to be known exactly.
pub(super) fn find(number: u32) -> Result<Generator, SaveError> {
    GENERATORS
        .into_iter()
        .find(|generator| generator.number == number)
        .ok_or_else(|| unknown(number))
}

/// Why a world with this number does not open. Only a number after the last one is a newer one.
pub(super) fn unknown(found: u32) -> SaveError {
    if GENERATORS.iter().any(|known| found <= known.number) {
        SaveError::Unknown {
            what: "terrain",
            found,
        }
    } else {
        SaveError::NewerTerrain { found }
    }
}

/// The one that is still being built.
pub(super) fn unfinished() -> Option<Generator> {
    GENERATORS.into_iter().find(|generator| !generator.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy on purpose: a row that is out may only be added here, never changed.
    #[test]
    fn a_generator_that_is_out_never_changes() {
        let out: Vec<(u32, Makes)> = GENERATORS
            .iter()
            .filter(|generator| generator.out)
            .map(|generator| (generator.number, generator.makes))
            .collect();
        let vanilla = Makes::Vanilla(Stages {
            surface: 0,
            aquifers: 0,
            ores: 0,
            carvers: 0,
            features: 0,
            structures: 0,
        });
        assert_eq!(out, [(1, Makes::First), (2, Makes::Second), (3, vanilla)]);
    }

    #[test]
    fn only_the_last_generator_can_be_unfinished() {
        let (_, before) = GENERATORS.split_last().expect("generators");
        assert!(before.iter().all(|generator| generator.out));
        assert!(GENERATORS.is_sorted_by(|a, b| a.number < b.number));
        assert!(find(NEW).expect("new worlds").out);
    }
}
