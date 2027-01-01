//! Advancements of an own world: the definitions of the player's own jar
//! (`data/minecraft/advancement`), what a player has reached, and what the client is told of it.
//! Recipe unlocks are in `recipes.rs`.

use std::collections::BTreeMap;
use std::sync::Arc;

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::screens::clientbound::UpdateAdvancements;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::ItemRegistry;

/// When each criterion was met, in milliseconds since 1970, by advancement and criterion. Only what
/// was met is in here.
pub type SavedAdvancements = BTreeMap<String, BTreeMap<String, i64>>;

/// All advancements of a world.
#[derive(Debug, Default)]
pub struct Advancements {}

impl Advancements {
    /// Reads `(name, file)` pairs, such as `minecraft:story/root`. The client sees children of the
    /// same parent from top to bottom in the order of `files`.
    pub fn read(
        _files: &[(String, Vec<u8>)],
        _items: &ItemRegistry,
        _read_tag: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    ) -> Self {
        Self::default()
    }

    /// Where the client draws an advancement; `None` without a display.
    pub fn place(&self, _id: &str) -> Option<[f32; 2]> {
        None
    }

    /// The chat line when `player` finishes `id`; `None` when it has none.
    pub fn announcement(&self, _id: &str, _player: Nbt) -> Option<Nbt> {
        None
    }
}

/// An advancement that was finished just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earned {
    pub id: String,
    pub experience: i32,
}

/// What one player has reached.
#[derive(Debug)]
pub struct Progress {}

impl Progress {
    pub fn new(_all: Arc<Advancements>, _saved: SavedAdvancements) -> Self {
        Self {}
    }

    /// Slot `changed` of the player's own menu (46 slots) is different now.
    pub fn inventory_changed(&mut self, _menu: &[Slot], _changed: usize, _now: i64) -> Vec<Earned> {
        Vec::new()
    }

    /// Meets one criterion, or all of them without a name.
    pub fn grant(&mut self, _id: &str, _criterion: Option<&str>, _now: i64) -> Option<Earned> {
        None
    }

    /// Takes one criterion away, or all of them without a name.
    pub fn revoke(&mut self, _id: &str, _criterion: Option<&str>) {}

    /// What the client has to hear since the last call; the first one starts it anew.
    pub fn update(&mut self) -> Option<UpdateAdvancements> {
        None
    }

    pub fn saved(&self) -> SavedAdvancements {
        SavedAdvancements::new()
    }
}
