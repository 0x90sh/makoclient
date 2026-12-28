use std::collections::HashSet;
use std::sync::Arc;

use super::configuration::{KnownPack, Registry};
use super::nbt::Nbt;

/// The game's own data pack, as servers offer it in Known Packs.
const CORE: [&str; 3] = ["minecraft", "core", "1.21.11"];

/// The registries a 1.21.11 server syncs (recorded: `join.json` in `traces/1.21.11-network`). The
/// data pack has many more files, some of them large.
const SYNCED: [&str; 23] = [
    "minecraft:banner_pattern",
    "minecraft:cat_variant",
    "minecraft:chat_type",
    "minecraft:chicken_variant",
    "minecraft:cow_variant",
    "minecraft:damage_type",
    "minecraft:dialog",
    "minecraft:dimension_type",
    "minecraft:enchantment",
    "minecraft:frog_variant",
    "minecraft:instrument",
    "minecraft:jukebox_song",
    "minecraft:painting_variant",
    "minecraft:pig_variant",
    "minecraft:test_environment",
    "minecraft:test_instance",
    "minecraft:timeline",
    "minecraft:trim_material",
    "minecraft:trim_pattern",
    "minecraft:wolf_sound_variant",
    "minecraft:wolf_variant",
    "minecraft:worldgen/biome",
    "minecraft:zombie_nautilus_variant",
];
/// The most entries one configuration reads. The game has 371 in these registries.
const MAX_READS: usize = 4096;

/// The registry entries of the game's own data pack, read from the player's install. A server
/// whose Known Packs we confirm sends these entries as names only.
pub trait KnownData: Send + Sync {
    fn entry(&self, registry: &str, id: &str) -> Option<Nbt>;
}

/// The data pack a connection knows, if the caller has it.
#[derive(Clone, Default)]
pub struct KnownDataHook(pub Option<Arc<dyn KnownData>>);

impl std::fmt::Debug for KnownDataHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "KnownDataHook(set)"
        } else {
            "KnownDataHook(none)"
        })
    }
}

impl PartialEq for KnownDataHook {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Eq for KnownDataHook {}

impl KnownDataHook {
    /// The offered packs we have too, in the server's order.
    pub(super) fn answer(&self, offered: &[KnownPack]) -> Vec<KnownPack> {
        if self.0.is_none() {
            return Vec::new();
        }
        offered
            .iter()
            .filter(|pack| [&pack.namespace, &pack.id, &pack.version] == CORE)
            .cloned()
            .collect()
    }

    /// Adds the data of the entries the server sent as names only, and says whether every entry
    /// of a synced registry has data now. Without a confirmed pack no name gets any. A small
    /// packet can hold a name many thousand times, so each is read once and only its first entry
    /// gets the data.
    pub(super) fn fill(&self, registries: &mut [Registry], confirmed: bool) -> bool {
        let mut read = HashSet::new();
        let mut whole = true;
        for Registry { id, entries } in registries {
            let Some(registry) = SYNCED.iter().find(|synced| *synced == id) else {
                continue;
            };
            for entry in entries.iter_mut().filter(|entry| entry.data.is_none()) {
                if let Some(data) = &self.0
                    && confirmed
                    && read.len() < MAX_READS
                    && read.insert((*registry, entry.id.clone()))
                {
                    entry.data = data.entry(registry, &entry.id);
                }
                whole &= entry.data.is_some();
            }
        }
        whole
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::configuration::RegistryEntry;
    use super::*;

    #[derive(Default)]
    struct Counting(AtomicUsize);

    impl KnownData for Counting {
        fn entry(&self, _: &str, id: &str) -> Option<Nbt> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Some(Nbt::String(id.into()))
        }
    }

    fn names(registry: &str, ids: impl Iterator<Item = String>) -> Registry {
        Registry {
            id: registry.into(),
            entries: ids.map(|id| RegistryEntry { id, data: None }).collect(),
        }
    }

    fn reads(registries: &mut [Registry]) -> usize {
        let data = Arc::new(Counting::default());
        KnownDataHook(Some(data.clone())).fill(registries, true);
        data.0.load(Ordering::Relaxed)
    }

    #[test]
    fn a_name_sent_many_times_is_read_once() {
        let many = |registry| names(registry, (0..65_536).map(|_| "minecraft:plains".to_owned()));
        let mut registries = [
            many("minecraft:worldgen/biome"),
            many("minecraft:worldgen/biome"),
        ];
        assert_eq!(reads(&mut registries), 1);
        let filled = registries.iter().flat_map(|r| &r.entries);
        assert_eq!(filled.filter(|entry| entry.data.is_some()).count(), 1);
    }

    #[test]
    fn registries_a_server_never_syncs_are_not_read() {
        let mut registries = [names(
            "minecraft:worldgen/noise_settings",
            ["minecraft:overworld".to_owned()].into_iter(),
        )];
        assert_eq!(reads(&mut registries), 0);
    }

    #[test]
    fn the_number_of_entries_read_is_limited() {
        let mut registries = [names(
            "minecraft:enchantment",
            (0..65_536).map(|n| format!("minecraft:e{n}")),
        )];
        assert_eq!(reads(&mut registries), MAX_READS);
    }
}
