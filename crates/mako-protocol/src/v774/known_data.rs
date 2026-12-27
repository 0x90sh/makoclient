use std::sync::Arc;

use super::configuration::{KnownPack, Registry};
use super::nbt::Nbt;

/// The game's own data pack, as servers offer it in Known Packs.
const CORE: [&str; 3] = ["minecraft", "core", "1.21.11"];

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

    /// Adds the data of the entries the server sent as names only.
    pub(super) fn fill(&self, registries: &mut [Registry]) {
        let Some(data) = &self.0 else {
            return;
        };
        for registry in registries {
            for entry in &mut registry.entries {
                if entry.data.is_none() {
                    entry.data = data.entry(&registry.id, &entry.id);
                }
            }
        }
    }
}
