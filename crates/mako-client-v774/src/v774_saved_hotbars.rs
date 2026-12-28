//! The nine hotbars a player saves in creative mode (hold C and press a number; X brings one back).
//! They are kept in Mako's own folder. A stack is stored as the protocol writes it, with the names of
//! the registry entries it refers to, because every server numbers those itself. Where none was saved
//! here, the one saved in Minecraft itself shows; its file is only read.

use std::fs;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mako_assets::MinecraftDir;
use mako_protocol::v774::nbt::{Nbt, read_network_nbt};
use mako_protocol::v774::slot::{DataComponent, EitherHolder, RegistryHolder, Slot};
use mako_world_v774::{InventoryState, RegistryLookups, component_read};
use serde_json::{Value, json};

use crate::v774_creative::Writes;

pub const HOTBARS: usize = 9;
const SLOTS: usize = 9;
const MENU_SLOTS: std::ops::Range<usize> = 36..45;
const FILE: &str = "saved-hotbars-1.21.11.json";
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
const GAME_FILE: &str = "hotbar.nbt";
/// Before 1.21.5 a name was written as JSON in a string (Minecraft Wiki, "Data component format" and
/// "Data version").
const OLDEST_GAME_FILE: i32 = 4325;
/// How often a save looks whether another client is done with the file, and how long in between.
const LOCK_TRIES: usize = 25;
const LOCK_WAIT: Duration = Duration::from_millis(10);
/// How many damaged files are kept.
const MAX_DAMAGED: usize = 100;

/// A registry entry a stack refers to: the registry, the number in the stack and its name.
type Reference = (String, i32, String);

#[derive(Debug, Clone, Default, PartialEq)]
struct Stored {
    stack: Slot,
    names: Vec<Reference>,
    /// What the file held here when that is no stack we can read. It is written back as it was.
    unread: Option<Value>,
}

type Row = [Stored; SLOTS];
/// `None` where no hotbar was ever saved here.
type Rows = [Option<Row>; HOTBARS];
/// The hotbars of Minecraft's own file: its item names only get numbers on a server.
type GameRows = [Vec<Nbt>; HOTBARS];

#[derive(Debug, Default, PartialEq)]
enum Place {
    /// For replays: saving needs no file.
    #[default]
    Memory,
    File(PathBuf),
    Nowhere,
}

#[derive(Debug, Default)]
pub struct SavedHotbars {
    place: Place,
    rows: Rows,
    game: GameRows,
}

impl SavedHotbars {
    pub fn load() -> Self {
        let own = match mako_mods::config_dir() {
            Some(dir) => Self::open(dir.join(FILE)),
            None => Self {
                place: Place::Nowhere,
                ..Self::default()
            },
        };
        let file = MinecraftDir::locate().map(|dir| dir.root().join(GAME_FILE));
        let game = file.ok().and_then(|file| read_file(&file).ok());
        Self {
            game: game.and_then(|bytes| game_rows(&bytes)).unwrap_or_default(),
            ..own
        }
    }

    /// The hotbars of a `hotbar.nbt` alone, for replays.
    pub fn of_the_game(bytes: &[u8]) -> Option<Self> {
        Some(Self {
            game: game_rows(bytes)?,
            ..Self::default()
        })
    }

    fn open(path: PathBuf) -> Self {
        let rows = read(&path).unwrap_or_else(|error| {
            if error.kind() != ErrorKind::NotFound {
                log::warn!("cannot read the saved hotbars: {error}");
            }
            Rows::default()
        });
        Self {
            place: Place::File(path),
            rows,
            game: GameRows::default(),
        }
    }

    /// Hotbar `row` with this server's numbers. A stack with something it does not have is left out.
    pub fn row(&self, row: usize, lookups: &RegistryLookups) -> [Slot; SLOTS] {
        let stored = self.rows.get(row).and_then(Option::as_ref);
        let game = self.game.get(row);
        std::array::from_fn(|at| {
            match stored {
                Some(row) => resolve(&row[at], lookups),
                None => game
                    .and_then(|row| component_read::stack(row.get(at)?, lookups))
                    .filter(|stack| !stack.is_empty()),
            }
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

    /// Keeps the player's hotbar under `row`. After an error everything is as it was before.
    pub fn save(
        &mut self,
        row: usize,
        inventory: &InventoryState,
        lookups: &RegistryLookups,
    ) -> Result<()> {
        let slots = &inventory.player_slots[MENU_SLOTS];
        let new: Row = std::array::from_fn(|at| {
            let stack = slots.get(at);
            stack.map(|stack| store(stack, lookups)).unwrap_or_default()
        });
        let Some(kept) = self.rows.get_mut(row) else {
            return Err(ErrorKind::InvalidInput.into());
        };
        match &self.place {
            Place::Memory => *kept = Some(new),
            Place::File(path) => self.rows = replace(path, &self.rows, row, new)?,
            Place::Nowhere => return Err(Error::other("there is no folder for settings")),
        }
        Ok(())
    }
}

/// Writes one row into the file and returns what it then holds. Another client may have saved
/// hotbars since we read it, so the other rows come from the file; `ours` stand in for one that is
/// damaged or gone.
fn replace(path: &Path, ours: &Rows, row: usize, new: Row) -> Result<Rows> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let _lock = lock(&path.with_extension("lock"))?;
    let mut rows = match read(path) {
        Ok(rows) => rows,
        Err(error) if error.kind() == ErrorKind::NotFound => ours.clone(),
        Err(error) if error.kind() == ErrorKind::InvalidData => {
            put_aside(path)?;
            ours.clone()
        }
        Err(error) => return Err(error),
    };
    rows[row] = Some(new);
    write(path, &rows)?;
    Ok(rows)
}

/// Keeps other clients away from the file until the result is dropped.
fn lock(path: &Path) -> Result<fs::File> {
    let file = fs::File::create(path)?;
    for _ in 0..LOCK_TRIES {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) => std::thread::sleep(LOCK_WAIT),
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(Error::other("another client holds the file"))
}

/// Renames a file nobody can read, so that a person still can, and never over an earlier one.
fn put_aside(path: &Path) -> Result<()> {
    let names = (0..MAX_DAMAGED).map(|number| path.with_extension(format!("{number}.damaged")));
    let free = names.into_iter().find(|name| !name.exists());
    let free = free.ok_or_else(|| Error::other("too many damaged files"))?;
    log::warn!("the damaged hotbars are kept as {}", free.display());
    fs::rename(path, free)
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
    Stored {
        stack,
        names,
        unread: None,
    }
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

/// Only called with the lock held, so the temporary file is ours. It is on the disk before it takes
/// the name: after a power cut there is the old file or the new one, never an empty one.
fn write(path: &Path, rows: &Rows) -> Result<()> {
    let rows: Vec<Vec<Value>> = rows.iter().map(row_to_json).collect::<Result<_>>()?;
    let text = json!({ "hotbars": rows }).to_string();
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let new = path.with_extension("new");
    let written = fs::File::create(&new).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    written
        .and_then(|()| fs::rename(&new, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&new);
        })
}

fn damaged(reason: &str) -> Error {
    Error::new(ErrorKind::InvalidData, reason.to_owned())
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(damaged("it is too long"));
    }
    Ok(bytes)
}

/// The lists `0` to `8` of a `hotbar.nbt` (Minecraft Wiki, "hotbar.nbt format").
fn game_rows(bytes: &[u8]) -> Option<GameRows> {
    // A file gives its first tag a name, which a packet leaves out.
    let (&kind, rest) = bytes.split_first()?;
    let (length, rest) = rest.split_first_chunk()?;
    let rest = rest.get(usize::from(u16::from_be_bytes(*length))..)?;
    let file = read_network_nbt(&mut [&[kind], rest].concat().as_slice()).ok()?;
    if !matches!(file.get("DataVersion")?, Nbt::Int(OLDEST_GAME_FILE..)) {
        return None;
    }
    Some(std::array::from_fn(|row| {
        match file.get(&row.to_string()) {
            Some(Nbt::List(stacks)) => stacks.iter().take(SLOTS).cloned().collect(),
            _ => Vec::new(),
        }
    }))
}

/// A file that is none of ours is `InvalidData`.
fn read(path: &Path) -> Result<Rows> {
    let bytes = read_file(path)?;
    let file: Value =
        serde_json::from_slice(&bytes).map_err(|error| damaged(&error.to_string()))?;
    let hotbars = file["hotbars"].as_array();
    let hotbars = hotbars.filter(|rows| rows.iter().all(Value::is_array));
    let hotbars = hotbars.ok_or_else(|| damaged("it holds no hotbars"))?;
    Ok(std::array::from_fn(|row| {
        row_from_json(hotbars.get(row)?.as_array()?)
    }))
}

/// Files from before could not say whether an empty hotbar was saved: they hold nine empty places for
/// it, and for one that never was. Now a saved one has no places at all, which they read as empty too.
fn row_to_json(row: &Option<Row>) -> Result<Vec<Value>> {
    match row {
        None => Ok(vec![Value::Null; SLOTS]),
        Some(row) if *row == Row::default() => Ok(Vec::new()),
        Some(row) => row.iter().map(to_json).collect(),
    }
}

fn row_from_json(places: &[Value]) -> Option<Row> {
    let row: Row = std::array::from_fn(|at| places.get(at).map(from_json).unwrap_or_default());
    (places.is_empty() || row != Row::default()).then_some(row)
}

fn to_json(stored: &Stored) -> Result<Value> {
    if let Some(unread) = &stored.unread {
        return Ok(unread.clone());
    }
    if stored.stack.is_empty() {
        return Ok(Value::Null);
    }
    let mut wire = Vec::new();
    stored.stack.write(&mut wire).map_err(Error::other)?;
    let wire: String = wire.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(json!({ "stack": wire, "names": stored.names }))
}

fn from_json(value: &Value) -> Stored {
    stack_of(value).unwrap_or_else(|| Stored {
        unread: Some(value.clone()).filter(|value| !value.is_null()),
        ..Stored::default()
    })
}

fn stack_of(value: &Value) -> Option<Stored> {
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
    Some(Stored {
        stack,
        names,
        unread: None,
    })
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

    fn open(path: &Path) -> SavedHotbars {
        SavedHotbars::open(path.to_path_buf())
    }

    fn holding(stack: Slot) -> InventoryState {
        let mut inventory = InventoryState::default();
        inventory.player_slots[36] = stack;
        inventory
    }

    #[test]
    fn a_damaged_file_is_put_aside_before_the_first_save() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let here = lookups(&["minecraft:sharpness"]);
        for damaged in ["{\"hotbars\": [[", "", "7", "{\"hotbars\": 3}"] {
            fs::write(&path, damaged).unwrap();
            let mut saved = open(&path);
            saved.save(2, &holding(sword(0)), &here).unwrap();
            let kept = fs::read_dir(folder.path()).unwrap().any(|file| {
                let file = file.unwrap().path();
                file != path && fs::read_to_string(file).unwrap() == damaged
            });
            assert!(kept, "{damaged:?} is lost");
            assert_eq!(open(&path).row(2, &here)[0], sword(0));
        }
    }

    #[test]
    fn a_stack_that_cannot_be_read_stays_in_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let here = lookups(&["minecraft:sharpness"]);
        let strange = r#"{"names":[["a",1,"b"]],"stack":"01ff"}"#;
        fs::write(&path, format!("{{\"hotbars\": [[null, {strange}]]}}")).unwrap();
        let mut saved = open(&path);
        assert!(saved.row(0, &here)[1].is_empty());
        saved.save(2, &holding(sword(0)), &here).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains(strange));
    }

    #[test]
    fn two_clients_keep_what_the_other_saved() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let here = lookups(&["minecraft:sharpness"]);
        let (mut one, mut two) = (open(&path), open(&path));
        one.save(1, &holding(sword(0)), &here).unwrap();
        two.save(2, &holding(sword(0)), &here).unwrap();
        let after = open(&path);
        assert_eq!(after.row(1, &here)[0], sword(0));
        assert_eq!(after.row(2, &here)[0], sword(0));
    }

    /// The file goes away while the client runs: the other rows are still known here.
    #[test]
    fn a_file_that_disappears_takes_no_hotbar_along() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let here = lookups(&["minecraft:sharpness"]);
        let mut saved = open(&path);
        saved.save(1, &holding(sword(0)), &here).unwrap();
        fs::remove_file(&path).unwrap();
        saved.save(2, &holding(sword(0)), &here).unwrap();
        for client in [&saved, &open(&path)] {
            assert_eq!(client.row(1, &here)[0], sword(0));
            assert_eq!(client.row(2, &here)[0], sword(0));
        }
    }

    /// The place of the file is taken by a folder, or another client never lets go: nothing is
    /// written and the player keeps what was there.
    #[test]
    fn a_save_that_fails_says_so_and_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let here = lookups(&["minecraft:sharpness"]);
        let mut saved = open(&path);
        saved.save(1, &holding(sword(0)), &here).unwrap();
        let before = fs::read(&path).unwrap();
        let held = lock(&path.with_extension("lock")).unwrap();
        assert!(saved.save(1, &holding(Slot::empty()), &here).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(saved.row(1, &here)[0], sword(0));
        drop(held);
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(saved.save(2, &holding(sword(0)), &here).is_err());
        assert!(path.is_dir() && saved.row(2, &here)[0].is_empty());
        let mut nowhere = SavedHotbars {
            place: Place::Nowhere,
            ..SavedHotbars::default()
        };
        assert!(nowhere.save(0, &holding(sword(0)), &here).is_err());
    }

    #[test]
    fn clients_that_save_at_once_lose_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        std::thread::scope(|threads| {
            for row in 0..HOTBARS {
                let path = &path;
                threads.spawn(move || {
                    let here = lookups(&["minecraft:sharpness"]);
                    let mut client = open(path);
                    let hotbar = holding(sword(0));
                    while client.save(row, &hotbar, &here).is_err() {}
                });
            }
        });
        let here = lookups(&["minecraft:sharpness"]);
        let after = open(&path);
        assert!((0..HOTBARS).all(|row| after.row(row, &here)[0] == sword(0)));
    }

    #[test]
    fn a_saved_hotbar_follows_the_numbers_of_another_server() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let here = lookups(&["minecraft:sharpness", "minecraft:smite"]);
        let mut saved = open(&path);
        let mut inside = sword(0);
        inside.added = vec![DataComponent::BundleContents(vec![sword(1)])];
        let mut inventory = InventoryState::default();
        inventory.player_slots[36] = sword(1);
        inventory.player_slots[38] = inside;
        saved.save(2, &inventory, &here).unwrap();
        let again = open(&path);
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
    }

    fn compound(entries: &[(&str, Nbt)]) -> Nbt {
        let entries = entries
            .iter()
            .map(|(key, value)| ((*key).into(), value.clone()));
        Nbt::Compound(entries.collect())
    }

    fn game_file(version: i32, rows: &[(&str, Vec<Nbt>)]) -> Vec<u8> {
        let mut file = vec![("DataVersion", Nbt::Int(version))];
        file.extend(rows.iter().map(|(row, all)| (*row, Nbt::List(all.clone()))));
        let mut bytes = Vec::new();
        mako_protocol::v774::nbt::write_network_nbt(&mut bytes, &compound(&file)).unwrap();
        bytes.splice(1..1, [0, 0]);
        bytes
    }

    fn sharp(count: i32, damage: Nbt) -> Nbt {
        let level = compound(&[("minecraft:smite", Nbt::Int(4))]);
        let parts = [
            ("minecraft:damage", damage),
            ("minecraft:enchantments", level),
        ];
        compound(&[
            ("id", Nbt::String("minecraft:sword".into())),
            ("count", Nbt::Int(count)),
            ("components", compound(&parts)),
        ])
    }

    fn with_items() -> RegistryLookups {
        let mut here = lookups(&["minecraft:sharpness", "minecraft:smite"]);
        let numbered = |at: i32, name: &str| -> Vec<String> {
            let names = (0..at).map(|other| format!("minecraft:other_{other}"));
            names.chain([name.to_owned()]).collect()
        };
        here.set_names("minecraft:item", &numbered(5, "minecraft:sword"));
        let mut parts = numbered(73, "minecraft:container");
        for (at, name) in [
            (1, "max_stack_size"),
            (3, "damage"),
            (13, "enchantments"),
            (48, "bundle_contents"),
        ] {
            parts[at] = format!("minecraft:{name}");
        }
        here.set_names("minecraft:data_component_type", &parts);
        here
    }

    #[test]
    fn a_hotbar_of_the_game_shows_until_one_is_saved_here() {
        let here = with_items();
        let row = vec![sharp(1, Nbt::Int(3)), sharp(1, Nbt::String("3".into()))];
        let file = game_file(4671, &[("0", row.clone()), ("2", row)]);
        let mut saved = SavedHotbars::of_the_game(&file).unwrap();
        let expected = [sword(1), Slot::empty()];
        assert_eq!(saved.row(0, &here)[..2], expected);
        assert!(saved.row(1, &here).iter().all(Slot::is_empty));
        saved.save(2, &holding(sword(0)), &here).unwrap();
        assert_eq!(saved.row(2, &here)[0], sword(0));
        assert_eq!(saved.row(0, &here)[..2], expected);
        assert!(saved.row(0, &lookups(&[]))[0].is_empty());
    }

    #[test]
    fn an_empty_hotbar_saved_here_hides_the_one_of_the_game() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let here = with_items();
        let row = vec![sharp(1, Nbt::Int(3))];
        let bytes = game_file(4671, &[("0", row.clone()), ("1", row)]);
        let start = || SavedHotbars {
            game: game_rows(&bytes).unwrap(),
            ..open(&path)
        };
        let nothing = vec![vec![Value::Null; SLOTS]; HOTBARS];
        fs::write(&path, json!({ "hotbars": nothing }).to_string()).unwrap();
        let mut saved = start();
        assert_eq!(saved.row(0, &here)[0], sword(1), "a file from before");
        saved.save(0, &holding(Slot::empty()), &here).unwrap();
        saved.save(5, &holding(sword(0)), &here).unwrap();
        for client in [saved, start()] {
            assert!(client.row(0, &here).iter().all(Slot::is_empty));
            assert_eq!(client.row(1, &here)[0], sword(1));
            assert_eq!(client.row(5, &here)[0], sword(0));
        }
    }

    /// The Minecraft Wiki allows 1 to 99 ("Item format"), also in a bundle or a container.
    #[test]
    fn stacks_of_the_game_with_a_count_it_does_not_allow_are_left_out() {
        let here = with_items();
        let part = |name: &str, value: Nbt| {
            compound(&[
                ("id", Nbt::String("minecraft:sword".into())),
                ("count", Nbt::Int(1)),
                ("components", compound(&[(name, value)])),
            ])
        };
        let shown = |stack: Nbt| {
            let file = game_file(4671, &[("0", vec![stack])]);
            !SavedHotbars::of_the_game(&file).unwrap().row(0, &here)[0].is_empty()
        };
        for (count, allowed) in [
            (i32::MIN, false),
            (-5, false),
            (0, false),
            (1, true),
            (99, true),
            (100, false),
            (1000, false),
        ] {
            let stack = sharp(count, Nbt::Int(3));
            let slot = compound(&[("slot", Nbt::Int(2)), ("item", stack.clone())]);
            let bundle = part("minecraft:bundle_contents", Nbt::List(vec![stack.clone()]));
            let container = part("minecraft:container", Nbt::List(vec![slot]));
            let limit = part("minecraft:max_stack_size", Nbt::Int(count));
            assert_eq!(shown(stack), allowed, "{count}");
            assert_eq!(shown(bundle), allowed, "{count} in a bundle");
            assert_eq!(shown(container), allowed, "{count} in a container");
            assert_eq!(shown(limit), allowed, "a limit of {count}");
        }
    }

    #[test]
    fn a_file_of_the_game_that_cannot_be_read_shows_nothing() {
        let row = vec![sharp(1, Nbt::Int(3))];
        assert!(SavedHotbars::of_the_game(&game_file(4189, &[("0", row.clone())])).is_none());
        let whole = game_file(4671, &[("0", row)]);
        for length in 0..whole.len() {
            assert!(
                SavedHotbars::of_the_game(&whole[..length]).is_none(),
                "{length}"
            );
        }
        let odd = compound(&[("DataVersion", Nbt::Int(4671)), ("0", Nbt::Int(1))]);
        let mut bytes = Vec::new();
        mako_protocol::v774::nbt::write_network_nbt(&mut bytes, &odd).unwrap();
        bytes.splice(1..1, [0, 0]);
        let saved = SavedHotbars::of_the_game(&bytes).unwrap();
        assert!(saved.row(0, &with_items()).iter().all(Slot::is_empty));
    }
}
