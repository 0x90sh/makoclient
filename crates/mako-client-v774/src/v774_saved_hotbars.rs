//! The nine hotbars a player saves in creative mode (hold C and press a number; X brings one back).
//! They are kept in Mako's own folder. A stack is stored as the protocol writes it, with the names of
//! the registry entries it refers to, because every server numbers those itself.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use mako_protocol::v774::slot::{DataComponent, EitherHolder, RegistryHolder, Slot};
use mako_world_v774::{InventoryState, RegistryLookups};
use serde_json::{Value, json};

use crate::v774_creative::Writes;

pub const HOTBARS: usize = 9;
const SLOTS: usize = 9;
const MENU_SLOTS: std::ops::Range<usize> = 36..45;
const FILE: &str = "saved-hotbars-1.21.11.json";
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// A registry entry a stack refers to: the registry, the number in the stack and its name.
type Reference = (String, i32, String);

#[derive(Debug, Clone, Default, PartialEq)]
struct Stored {
    stack: Slot,
    names: Vec<Reference>,
}

#[derive(Debug, Default)]
pub struct SavedHotbars {
    path: Option<PathBuf>,
    rows: [[Stored; SLOTS]; HOTBARS],
}

impl SavedHotbars {
    pub fn load() -> Self {
        let path = mako_mods::config_dir().map(|dir| dir.join(FILE));
        let rows = path.as_deref().and_then(read).unwrap_or_default();
        Self { path, rows }
    }

    /// Hotbar `row` with this server's numbers. A stack with something it does not have is left out.
    pub fn row(&self, row: usize, lookups: &RegistryLookups) -> [Slot; SLOTS] {
        let stored = self.rows.get(row);
        std::array::from_fn(|at| {
            stored
                .and_then(|row| resolve(&row[at], lookups))
                .unwrap_or_default()
        })
    }

    /// Puts hotbar `row` into the player's. The real client then sends all nine slots, also the
    /// unchanged ones (`1.21.11-creative-hotbars`).
    pub fn restore(
        &self,
        row: usize,
        inventory: &mut InventoryState,
        lookups: &RegistryLookups,
    ) -> Writes {
        let writes = MENU_SLOTS.zip(self.row(row, lookups));
        let writes: Writes = writes.map(|(menu, item)| (menu as i16, item)).collect();
        for (menu, item) in &writes {
            inventory.player_slots[*menu as usize].clone_from(item);
        }
        inventory.hotbar_told();
        writes
    }

    pub fn save(&mut self, row: usize, inventory: &InventoryState, lookups: &RegistryLookups) {
        let slots = &inventory.player_slots[MENU_SLOTS];
        let Some(kept) = self.rows.get_mut(row) else {
            return;
        };
        for (at, kept) in kept.iter_mut().enumerate() {
            *kept = slots
                .get(at)
                .map(|stack| store(stack, lookups))
                .unwrap_or_default();
        }
        if let Some(path) = &self.path
            && let Err(error) = write(path, &self.rows)
        {
            log::warn!("cannot save the hotbars: {error}");
        }
    }
}

fn store(stack: &Slot, lookups: &RegistryLookups) -> Stored {
    let mut names = Vec::new();
    let mut stack = stack.clone();
    each_reference(&mut stack, &mut |registry, id| {
        if let Some(name) = lookups.name(registry, *id) {
            names.push((registry.to_owned(), *id, name.to_owned()));
        }
        true
    });
    Stored { stack, names }
}

fn resolve(stored: &Stored, lookups: &RegistryLookups) -> Option<Slot> {
    let mut stack = stored.stack.clone();
    each_reference(&mut stack, &mut |registry, id| {
        let known = |(of, number, _): &&Reference| of == registry && number == id;
        let name = stored.names.iter().find(known).map(|(_, _, name)| name);
        let here = name.and_then(|name| lookups.id(registry, name));
        match here.and_then(|here| i32::try_from(here).ok()) {
            Some(here) => {
                *id = here;
                true
            }
            None => false,
        }
    })
    .then_some(stack)
}

/// Calls `visit` with every number in the stack that a server's own registry gives a meaning to.
/// Stops when it returns false.
fn each_reference(stack: &mut Slot, visit: &mut dyn FnMut(&str, &mut i32) -> bool) -> bool {
    stack.added.iter_mut().all(|component| match component {
        DataComponent::Enchantments(list) | DataComponent::StoredEnchantments(list) => list
            .iter_mut()
            .all(|(id, _)| visit("minecraft:enchantment", id)),
        DataComponent::Trim(trim) => {
            holder(&mut trim.material, "minecraft:trim_material", visit)
                && holder(&mut trim.pattern, "minecraft:trim_pattern", visit)
        }
        DataComponent::ProvidesTrimMaterial(material) => either(material, |material| {
            holder(material, "minecraft:trim_material", visit)
        }),
        DataComponent::Instrument(instrument) => either(instrument, |instrument| {
            holder(instrument, "minecraft:instrument", visit)
        }),
        DataComponent::JukeboxPlayable(song) => {
            either(song, |song| holder(song, "minecraft:jukebox_song", visit))
        }
        DataComponent::BannerPatterns(layers) => layers
            .iter_mut()
            .all(|layer| holder(&mut layer.pattern, "minecraft:banner_pattern", visit)),
        DataComponent::PaintingVariant(painting) => {
            holder(painting, "minecraft:painting_variant", visit)
        }
        DataComponent::DamageType(id) => either(id, |id| visit("minecraft:damage_type", id)),
        DataComponent::ChickenVariant(id) => {
            either(id, |id| visit("minecraft:chicken_variant", id))
        }
        DataComponent::ZombieNautilusVariant(id) => {
            either(id, |id| visit("minecraft:zombie_nautilus_variant", id))
        }
        DataComponent::WolfVariant(id) => visit("minecraft:wolf_variant", id),
        DataComponent::WolfSoundVariant(id) => visit("minecraft:wolf_sound_variant", id),
        DataComponent::PigVariant(id) => visit("minecraft:pig_variant", id),
        DataComponent::CowVariant(id) => visit("minecraft:cow_variant", id),
        DataComponent::FrogVariant(id) => visit("minecraft:frog_variant", id),
        DataComponent::CatVariant(id) => visit("minecraft:cat_variant", id),
        DataComponent::UseRemainder(inner) => each_reference(inner, visit),
        DataComponent::ChargedProjectiles(stacks)
        | DataComponent::BundleContents(stacks)
        | DataComponent::Container(stacks) => {
            stacks.iter_mut().all(|inner| each_reference(inner, visit))
        }
        _ => true,
    })
}

fn holder<T>(
    holder: &mut RegistryHolder<T>,
    registry: &str,
    visit: &mut dyn FnMut(&str, &mut i32) -> bool,
) -> bool {
    match holder {
        RegistryHolder::Registry(id) => visit(registry, id),
        RegistryHolder::Direct(_) => true,
    }
}

fn either<T>(holder: &mut EitherHolder<T>, visit: impl FnOnce(&mut T) -> bool) -> bool {
    match holder {
        EitherHolder::Holder(value) => visit(value),
        EitherHolder::Key(_) => true,
    }
}

type Rows = [[Stored; SLOTS]; HOTBARS];

fn write(path: &Path, rows: &Rows) -> std::io::Result<()> {
    let rows: Vec<Vec<Value>> = rows
        .iter()
        .map(|row| row.iter().map(to_json).collect())
        .collect();
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    fs::write(&new, json!({ "hotbars": rows }).to_string())?;
    fs::rename(&new, path)
}

fn read(path: &Path) -> Option<Rows> {
    let mut bytes = Vec::new();
    let file = fs::File::open(path).ok()?;
    file.take(MAX_FILE_BYTES).read_to_end(&mut bytes).ok()?;
    let file: Value = serde_json::from_slice(&bytes)
        .inspect_err(|error| log::warn!("the saved hotbars cannot be read: {error}"))
        .ok()?;
    let stack = |row: usize, at: usize| from_json(&file["hotbars"][row][at]).unwrap_or_default();
    Some(std::array::from_fn(|row| {
        std::array::from_fn(|at| stack(row, at))
    }))
}

fn to_json(stored: &Stored) -> Value {
    let mut wire = Vec::new();
    if stored.stack.is_empty() || stored.stack.write(&mut wire).is_err() {
        return Value::Null;
    }
    let wire: String = wire.iter().map(|byte| format!("{byte:02x}")).collect();
    json!({ "stack": wire, "names": stored.names })
}

fn from_json(value: &Value) -> Option<Stored> {
    let wire = value["stack"].as_str()?.as_bytes();
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let bytes: Option<Vec<u8>> = wire
        .chunks(2)
        .map(|pair| match pair {
            [high, low] => u8::try_from(digit(*high)? * 16 + digit(*low)?).ok(),
            _ => None,
        })
        .collect();
    let bytes = bytes?;
    let mut rest = bytes.as_slice();
    let stack = Slot::read(&mut rest).ok().filter(|_| rest.is_empty())?;
    let names = serde_json::from_value(value["names"].clone()).ok()?;
    Some(Stored { stack, names })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookups(enchantments: &[&str]) -> RegistryLookups {
        let mut lookups = RegistryLookups::empty();
        let names: Vec<String> = enchantments.iter().map(|name| (*name).into()).collect();
        lookups.set_names("minecraft:enchantment", &names);
        lookups
    }

    fn sword(enchantment: i32) -> Slot {
        Slot {
            count: 1,
            item_id: 5,
            added: vec![
                DataComponent::Damage(3),
                DataComponent::Enchantments(vec![(enchantment, 4)]),
            ],
            removed: Vec::new(),
        }
    }

    #[test]
    fn a_saved_hotbar_follows_the_numbers_of_another_server() {
        let folder = std::env::temp_dir().join(format!("mako-hotbars-{}", std::process::id()));
        let path = folder.join(FILE);
        let here = lookups(&["minecraft:sharpness", "minecraft:smite"]);
        let mut saved = SavedHotbars {
            path: Some(path.clone()),
            ..SavedHotbars::default()
        };
        let mut inside = sword(0);
        inside.added = vec![DataComponent::BundleContents(vec![sword(1)])];
        let mut inventory = InventoryState::default();
        inventory.player_slots[36] = sword(1);
        inventory.player_slots[38] = inside;
        saved.save(2, &inventory, &here);
        let again = SavedHotbars {
            rows: read(&path).unwrap(),
            path: None,
        };
        assert_eq!(again.rows, saved.rows);
        assert_eq!(again.row(2, &here)[0], sword(1));
        let there = lookups(&["minecraft:smite"]);
        let row = again.row(2, &there);
        assert_eq!((&row[0], &row[1]), (&sword(0), &Slot::empty()));
        assert_eq!(
            row[2].added,
            vec![DataComponent::BundleContents(vec![sword(0)])]
        );
        assert!(again.row(2, &lookups(&[]))[0].is_empty());
        assert!(again.row(0, &here).iter().all(Slot::is_empty));
        fs::write(&path, "{\"hotbars\": [[{\"stack\": \"01ff\"}, 7]]}").unwrap();
        assert_eq!(read(&path), Some(Rows::default()));
        fs::remove_dir_all(folder).unwrap();
    }
}
