use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mako_world::{BlockState, Section};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::flat::FlatTerrain;
use crate::older_copy::{self, Damage, Loss, Without};
use crate::overworld::{GENERATOR_VERSION, Terrain};

pub const FORMAT_VERSION: u32 = 1;
pub const MAX_NAME_CHARS: usize = 32;
pub const SECTION_BLOCKS: usize = 4096;
pub const SECTIONS_PER_CHUNK: usize = 16;

const META: &str = "world file";
const CHUNKS: &str = "chunk file";
const TILES: &str = "tile file";
const PLAYER: &str = "player file";
const META_FILE: &str = "world.json";
const CHUNK_FILE: &str = "chunks.bin";
const MAGIC: &[u8; 4] = b"MSVC";
const PLAYER_FILE: &str = "player.json";
const TILES_FILE: &str = "tiles.json";
pub(crate) const LOCK_FILE: &str = "session.lock";
const MAX_META_BYTES: u64 = 64 * 1024;
const MAX_PLAYER_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TILES_BYTES: u64 = 128 * 1024 * 1024;
const CHUNK_HEAD_BYTES: usize = 9;
const SECTION_BYTES: usize = 1 + 2 * SECTION_BLOCKS;
/// So many chunks may be stored without a section. Every other one pays with its own data.
const MAX_EMPTY_CHUNKS: u64 = 70_000;
const MAX_WORLDS: usize = 256;
const MAX_COORD: f64 = 3.0e7;
const MAX_FOLDER_CHARS: usize = 32;
const FOLDER_ATTEMPTS: u32 = 1000;
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

#[derive(Debug, Error)]
pub enum SaveError {
    #[error("cannot access {what}: {source}")]
    Io {
        what: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("the {what} is damaged: {reason}")]
    Damaged {
        what: &'static str,
        reason: &'static str,
    },
    #[error("the {what} was written by a newer version of the game (format {found})")]
    Newer { what: &'static str, found: u32 },
    #[error("the {what} has an unknown format ({found})")]
    Unknown { what: &'static str, found: u32 },
    #[error("the world name is not valid")]
    InvalidName,
    #[error("the world folder is not valid")]
    InvalidFolder,
    #[error("there is no folder for new worlds")]
    NoRoot,
    #[error("the world is already open")]
    Locked,
}

impl SaveError {
    pub(crate) fn io(what: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io { what, source }
    }

    pub(crate) fn damaged(what: &'static str, reason: &'static str) -> Self {
        Self::Damaged { what, reason }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameMode {
    Survival,
    Creative,
}

impl GameMode {
    pub fn id(self) -> u8 {
        match self {
            Self::Survival => 0,
            Self::Creative => 1,
        }
    }

    pub fn from_id(id: u8) -> Self {
        if id == 1 {
            Self::Creative
        } else {
            Self::Survival
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Survival => Self::Creative,
            Self::Creative => Self::Survival,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    Peaceful,
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub const ALL: [Self; 4] = [Self::Peaceful, Self::Easy, Self::Normal, Self::Hard];

    pub fn id(self) -> u8 {
        match self {
            Self::Peaceful => 0,
            Self::Easy => 1,
            Self::Normal => 2,
            Self::Hard => 3,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        Self::ALL.get(usize::from(id)).copied()
    }

    pub fn next(self) -> Self {
        Self::ALL[(usize::from(self.id()) + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorldType {
    #[default]
    Default,
    Flat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldSettings {
    pub game_mode: GameMode,
    pub cheats: bool,
    pub difficulty: Difficulty,
    pub world_type: WorldType,
    pub structures: bool,
    pub bonus_chest: bool,
    pub generator_options: String,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self::from(GameMode::Survival)
    }
}

impl From<GameMode> for WorldSettings {
    fn from(game_mode: GameMode) -> Self {
        Self {
            game_mode,
            cheats: false,
            difficulty: Difficulty::Normal,
            world_type: WorldType::Default,
            structures: true,
            bonus_chest: false,
            generator_options: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameRules {
    #[serde(default)]
    pub keep_inventory: bool,
    #[serde(default = "yes")]
    pub daylight_cycle: bool,
    #[serde(default = "yes")]
    pub mob_spawning: bool,
}

impl Default for GameRules {
    fn default() -> Self {
        Self {
            keep_inventory: false,
            daylight_cycle: true,
            mob_spawning: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
}

impl PlayerState {
    pub(crate) fn is_valid(&self) -> bool {
        [self.x, self.y, self.z]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= MAX_COORD)
            && self.yaw.is_finite()
            && self.pitch.is_finite()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedEnchantment {
    pub id: i64,
    pub level: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedStack {
    pub item: i64,
    pub count: i64,
    pub damage: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enchantments: Vec<SavedEnchantment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dye: Option<i64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tag_hash: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

fn is_zero<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSlot {
    pub slot: i64,
    #[serde(flatten)]
    pub stack: SavedStack,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedDrop {
    pub position: [f64; 3],
    pub motion: [f64; 3],
    pub age: i64,
    pub delay: i64,
    #[serde(flatten)]
    pub stack: SavedStack,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedVitals {
    pub health: f64,
    pub food: i64,
    pub saturation: f64,
    pub exhaustion: f64,
    pub food_timer: i64,
    pub air: i64,
    pub burning: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedMob {
    pub kind: i64,
    pub position: [f64; 3],
    pub yaw: f64,
    pub health: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub colour: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub burning: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub age: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub growing: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedMobs {
    #[serde(default)]
    pub mobs: Vec<SavedMob>,
    #[serde(default)]
    pub populated: Vec<[i32; 2]>,
    /// The chunks that do not fit in `populated`. Versions up to 0.1.35 do not know this field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub populated_far: Vec<SavedRegion>,
}

/// One bit for each of 32 x 32 chunks, as base64.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRegion {
    pub x: i32,
    pub z: i32,
    pub chunks: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedContainer {
    pub position: [i32; 3],
    #[serde(default)]
    pub slots: Vec<SavedSlot>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedFurnace {
    pub position: [i32; 3],
    #[serde(default)]
    pub slots: Vec<SavedSlot>,
    #[serde(default)]
    pub burn_left: i64,
    #[serde(default)]
    pub burn_total: i64,
    #[serde(default)]
    pub cook: i64,
    #[serde(default)]
    pub experience: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSign {
    pub position: [i32; 3],
    #[serde(default)]
    pub lines: Vec<String>,
}

/// A command block; `output` is the JSON text of what it answered last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCommand {
    pub position: [i32; 3],
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub output: String,
    #[serde(default = "output_is_tracked")]
    pub track_output: bool,
}

const fn output_is_tracked() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedTiles {
    #[serde(default)]
    pub chests: Vec<SavedContainer>,
    #[serde(default)]
    pub furnaces: Vec<SavedFurnace>,
    #[serde(default)]
    pub signs: Vec<SavedSign>,
    #[serde(default)]
    pub commands: Vec<SavedCommand>,
    #[serde(default)]
    pub ender: Vec<SavedSlot>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerData {
    #[serde(default)]
    pub dead: bool,
    #[serde(default)]
    pub vitals: Option<SavedVitals>,
    #[serde(default)]
    pub selected: i64,
    #[serde(default)]
    pub inventory: Vec<SavedSlot>,
    #[serde(default)]
    pub spawn: Option<[f64; 3]>,
    #[serde(default)]
    pub drops: Vec<SavedDrop>,
    #[serde(default)]
    pub mobs: Option<SavedMobs>,
    #[serde(default)]
    pub experience: Option<SavedExperience>,
    #[serde(default)]
    pub bed: Option<[i32; 3]>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedExperience {
    pub level: i64,
    pub bar: f64,
    pub total: i64,
    #[serde(default)]
    pub seed: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldMeta {
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub id: String,
    pub seed: i64,
    #[serde(default = "first_generator")]
    pub generator: u32,
    pub created: i64,
    pub last_played: i64,
    pub game_mode: GameMode,
    #[serde(default)]
    pub player: Option<PlayerState>,
    #[serde(default)]
    pub time_of_day: i64,
    #[serde(default)]
    pub cheats: bool,
    #[serde(default)]
    pub difficulty: Difficulty,
    #[serde(default)]
    pub world_type: WorldType,
    #[serde(default = "yes")]
    pub structures: bool,
    #[serde(default)]
    pub bonus_chest: bool,
    #[serde(default)]
    pub generator_options: String,
    #[serde(default)]
    pub rules: GameRules,
}

impl WorldMeta {
    pub fn new(
        name: &str,
        seed: i64,
        settings: impl Into<WorldSettings>,
        now_ms: i64,
    ) -> Result<Self, SaveError> {
        let settings = settings.into();
        Ok(Self {
            format: FORMAT_VERSION,
            name: clean_name(name)?,
            id: new_world_id(),
            seed,
            generator: GENERATOR_VERSION,
            created: now_ms,
            last_played: now_ms,
            game_mode: settings.game_mode,
            player: None,
            time_of_day: 0,
            cheats: settings.cheats,
            difficulty: settings.difficulty,
            world_type: settings.world_type,
            structures: settings.structures,
            bonus_chest: settings.bonus_chest,
            generator_options: match settings.world_type {
                WorldType::Flat => FlatTerrain::normalized(&settings.generator_options),
                WorldType::Default => String::new(),
            },
            rules: GameRules::default(),
        })
    }

    pub fn settings(&self) -> WorldSettings {
        WorldSettings {
            game_mode: self.game_mode,
            cheats: self.cheats,
            difficulty: self.difficulty,
            world_type: self.world_type,
            structures: self.structures,
            bonus_chest: self.bonus_chest,
            generator_options: self.generator_options.clone(),
        }
    }

    pub fn terrain(&self) -> Terrain {
        match self.world_type {
            WorldType::Flat => Terrain::flat(&self.generator_options),
            WorldType::Default => Terrain::with_generator(self.seed, self.generator),
        }
    }

    fn validate(&self) -> Result<(), SaveError> {
        if clean_name(&self.name).is_err() {
            return Err(SaveError::damaged(META, "the name is not valid"));
        }
        if self.player.is_some_and(|player| !player.is_valid()) {
            return Err(SaveError::damaged(META, "the player position is not valid"));
        }
        Ok(())
    }
}

const WORLD_ID_CHARS: usize = 32;

fn new_world_id() -> String {
    use std::hash::{BuildHasher, RandomState};
    let a = RandomState::new().hash_one(std::time::SystemTime::now());
    let b = RandomState::new().hash_one(std::process::id());
    format!("{a:016x}{b:016x}")
}

fn valid_world_id(id: &str) -> bool {
    id.len() == WORLD_ID_CHARS
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn first_generator() -> u32 {
    1
}

fn yes() -> bool {
    true
}

pub(crate) fn clean_name(name: &str) -> Result<String, SaveError> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(SaveError::InvalidName);
    }
    Ok(name.to_string())
}

#[derive(Debug, Clone)]
pub struct SavedChunk {
    pub sections: Vec<(u8, Section)>,
}

impl PartialEq for SavedChunk {
    fn eq(&self, other: &Self) -> bool {
        self.sections.len() == other.sections.len()
            && self
                .sections
                .iter()
                .zip(&other.sections)
                .all(|((y, a), (other_y, b))| y == other_y && a.same_blocks(b))
    }
}

impl Eq for SavedChunk {}

/// Copies of a store share the chunks that neither of them changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChunkStore {
    chunks: BTreeMap<(i32, i32), Arc<SavedChunk>>,
}

impl ChunkStore {
    pub fn get(&self, cx: i32, cz: i32) -> Option<&SavedChunk> {
        self.chunks.get(&(cx, cz)).map(Arc::as_ref)
    }

    pub fn insert(&mut self, cx: i32, cz: i32, chunk: SavedChunk) -> bool {
        let changed = self.get(cx, cz) != Some(&chunk);
        if changed {
            self.chunks.insert((cx, cz), Arc::new(chunk));
        }
        changed
    }

    pub fn remove(&mut self, cx: i32, cz: i32) -> bool {
        self.chunks.remove(&(cx, cz)).is_some()
    }

    pub fn positions(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.chunks.keys().copied()
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    fn unpacked_size(&self) -> u64 {
        let sections: u64 = self.chunks.values().map(|c| c.sections.len() as u64).sum();
        4 + self.chunks.len() as u64 * CHUNK_HEAD_BYTES as u64 + sections * SECTION_BYTES as u64
    }

    /// The size in the file has 32 bits. Above that it would be wrong and the world lost.
    fn fits_the_file(&self) -> bool {
        let size = self.unpacked_size();
        u32::try_from(size).is_ok() && self.chunks.len() as u64 <= most_chunks(size)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity(self.unpacked_size() as usize);
        raw.extend_from_slice(&(self.chunks.len() as u32).to_le_bytes());
        let mut states = [BlockState::AIR; SECTION_BLOCKS];
        for ((cx, cz), chunk) in &self.chunks {
            raw.extend_from_slice(&cx.to_le_bytes());
            raw.extend_from_slice(&cz.to_le_bytes());
            raw.push(chunk.sections.len() as u8);
            for (y, section) in &chunk.sections {
                raw.push(*y);
                section.copy_states(&mut states);
                let at = raw.len();
                raw.resize(at + 2 * SECTION_BLOCKS, 0);
                let pairs = raw[at..].as_chunks_mut::<2>().0;
                for (pair, state) in pairs.iter_mut().zip(&states) {
                    *pair = state.0.to_le_bytes();
                }
            }
        }
        let packed = lz4_flex::block::compress_prepend_size(&raw);
        drop(raw);
        let mut out = Vec::with_capacity(packed.len() + 6);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(FORMAT_VERSION as u16).to_le_bytes());
        out.extend_from_slice(&packed);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, SaveError> {
        const WHAT: &str = CHUNKS;
        if bytes.len() < 10 || &bytes[..4] != MAGIC {
            return Err(SaveError::damaged(WHAT, "it is not a world chunk file"));
        }
        let version = u32::from(u16::from_le_bytes([bytes[4], bytes[5]]));
        if version > FORMAT_VERSION {
            return Err(SaveError::Newer {
                what: WHAT,
                found: version,
            });
        }
        if version != FORMAT_VERSION {
            return Err(SaveError::Unknown {
                what: WHAT,
                found: version,
            });
        }
        let packed = &bytes[6..];
        let claimed = u32::from_le_bytes([packed[0], packed[1], packed[2], packed[3]]) as u64;
        let limit = (packed.len() as u64).saturating_mul(255).saturating_add(64);
        if claimed > limit {
            return Err(SaveError::damaged(WHAT, "the size is not possible"));
        }
        let raw = lz4_flex::block::decompress_size_prepended(packed)
            .map_err(|_| SaveError::damaged(WHAT, "it cannot be unpacked"))?;
        Self::parse(&raw)
    }

    fn parse(raw: &[u8]) -> Result<Self, SaveError> {
        const WHAT: &str = CHUNKS;
        let mut cursor = Cursor { bytes: raw, at: 0 };
        let count = cursor.u32()?;
        if u64::from(count) > most_chunks(raw.len() as u64) {
            return Err(SaveError::damaged(WHAT, "too many chunks"));
        }
        let mut store = Self::default();
        for _ in 0..count {
            let cx = cursor.u32()? as i32;
            let cz = cursor.u32()? as i32;
            let section_count = usize::from(cursor.u8()?);
            if section_count > SECTIONS_PER_CHUNK {
                return Err(SaveError::damaged(WHAT, "too many sections"));
            }
            let mut sections = Vec::with_capacity(section_count);
            let mut previous = None;
            for _ in 0..section_count {
                let y = cursor.u8()?;
                if usize::from(y) >= SECTIONS_PER_CHUNK || previous.is_some_and(|p| p >= y) {
                    return Err(SaveError::damaged(WHAT, "the sections are out of order"));
                }
                previous = Some(y);
                let data = cursor
                    .take(SECTION_BLOCKS * 2)?
                    .try_into()
                    .map_err(|_| SaveError::damaged(WHAT, "it is cut short"))?;
                sections.push((y, Section::from_wire(data)));
            }
            if store
                .chunks
                .insert((cx, cz), Arc::new(SavedChunk { sections }))
                .is_some()
            {
                return Err(SaveError::damaged(WHAT, "a chunk is listed twice"));
            }
        }
        if cursor.at != raw.len() {
            return Err(SaveError::damaged(WHAT, "there is extra data at the end"));
        }
        Ok(store)
    }
}

/// How many chunks a file of this size, unpacked, may have.
fn most_chunks(unpacked: u64) -> u64 {
    MAX_EMPTY_CHUNKS + unpacked / (CHUNK_HEAD_BYTES + SECTION_BYTES) as u64
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], SaveError> {
        let end = self
            .at
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(SaveError::damaged(CHUNKS, "it is cut short"))?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, SaveError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, SaveError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

#[derive(Debug)]
pub struct SaveLock {
    _file: fs::File,
}

/// Holds an operating-system lock on `session.lock` while a world is open.
/// The lock goes away with the process, so a crash or a killed game never
/// leaves the world locked; the file itself stays, like vanilla's.
impl SaveLock {
    pub fn acquire(dir: &Path) -> Result<Self, SaveError> {
        let path = dir.join(LOCK_FILE);
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(SaveError::io("lock file"))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Err(SaveError::Locked),
            Err(fs::TryLockError::Error(error)) => return Err(SaveError::io("lock file")(error)),
        }
        file.set_len(0).map_err(SaveError::io("lock file"))?;
        write!(file, "{}", now_ms()).map_err(SaveError::io("lock file"))?;
        Ok(Self { _file: file })
    }
}

/// The files of a world that have an older copy.
#[derive(Debug, Clone, Copy)]
enum WorldFile {
    Meta,
    Chunks,
    Tiles,
    Player,
}

impl WorldFile {
    const ALL: [Self; 4] = [Self::Meta, Self::Chunks, Self::Tiles, Self::Player];

    fn called(what: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|file| file.what() == what)
    }

    fn what(self) -> &'static str {
        match self {
            Self::Meta => META,
            Self::Chunks => CHUNKS,
            Self::Tiles => TILES,
            Self::Player => PLAYER,
        }
    }

    fn path(self, dir: &Path) -> PathBuf {
        dir.join(match self {
            Self::Meta => META_FILE,
            Self::Chunks => CHUNK_FILE,
            Self::Tiles => TILES_FILE,
            Self::Player => PLAYER_FILE,
        })
    }

    fn loss(self) -> Loss {
        match self {
            Self::Meta => Loss {
                back: "Your position, the time of day and the world's settings go back to that time.",
                without: Without::Never,
            },
            Self::Chunks => Loss {
                back: "All changes to the land go back to that time.",
                without: Without::IfMissing("All changes to the land would be gone."),
            },
            Self::Tiles => Loss {
                back: "All chests, furnaces, signs, the ender chest and command blocks go back to that \
                       time.",
                without: Without::Always(
                    "All chests, furnaces, signs, the ender chest and command blocks would be empty.",
                ),
            },
            Self::Player => Loss {
                back: "Your items, experience, bed and animals go back to that time.",
                without: Without::Always(
                    "Your items, experience, bed and all animals would be gone.",
                ),
            },
        }
    }

    /// What the file says when there is nothing to keep.
    fn empty(self) -> Vec<u8> {
        match self {
            Self::Chunks => ChunkStore::default().encode(),
            _ => b"{}".to_vec(),
        }
    }

    fn write(self, dir: &Path, bytes: &[u8]) -> Result<(), SaveError> {
        let path = self.path(dir);
        older_copy::write_in_its_room(
            &path,
            |path| self.check(path),
            || write_atomic(&path, bytes, self.what()),
        )
    }

    fn remove(self, dir: &Path) -> Result<(), SaveError> {
        older_copy::remove(&self.path(dir), self.what(), &self.empty())
    }

    /// Reads the file the way a world that opens does.
    fn read(self, dir: &Path) -> Result<(), SaveError> {
        match self {
            Self::Meta => read_meta(dir).map(drop),
            Self::Chunks => read_chunks(dir).map(drop),
            Self::Tiles => read_tiles(dir).map(drop),
            Self::Player => read_player(dir).map(drop),
        }
    }

    /// The same for a copy of it, which has to be there.
    fn check(self, path: &Path) -> Result<(), SaveError> {
        let there = match self {
            Self::Meta => meta_at(path)?.is_some(),
            Self::Chunks => chunks_at(path)?.is_some(),
            Self::Tiles => tiles_at(path)?.is_some(),
            Self::Player => player_at(path)?.is_some(),
        };
        if there {
            Ok(())
        } else {
            Err(SaveError::io(self.what())(io::ErrorKind::NotFound.into()))
        }
    }

    fn damage(self, dir: &Path, reason: &'static str) -> Damage {
        let names = (self.what(), reason);
        Damage::new(&self.path(dir), names, self.loss(), |copy| self.check(copy))
    }
}

/// For a world that was just read and is not written yet: makes the copies it does not have.
pub fn copy_at_opening(dir: &Path) {
    copy_changed_files(dir, |_, _| Ok(()));
}

/// After the last write, for the files that have changed. Each has to open again before it replaces
/// the copy from before.
pub fn copy_at_closing(dir: &Path) {
    copy_changed_files(dir, WorldFile::check);
}

fn copy_changed_files(dir: &Path, check: impl Fn(WorldFile, &Path) -> Result<(), SaveError>) {
    let size = |file: WorldFile| fs::metadata(file.path(dir)).map_or(0, |data| data.len());
    let world = WorldFile::ALL.into_iter().map(size).sum();
    for file in WorldFile::ALL {
        let path = file.path(dir);
        if older_copy::is_up_to_date(&path) {
            continue;
        }
        if !older_copy::leaves_room(mako_sysmem::disk::free_room(dir), size(file), world) {
            log::warn!("no room for an older copy of the {}", file.what());
            continue;
        }
        if let Err(error) = older_copy::keep(&path, file.what(), |copy| check(file, copy)) {
            log::warn!("no new older copy of the {}: {error}", file.what());
        }
    }
}

#[derive(Debug)]
pub struct WorldEntry {
    pub folder: String,
    pub meta: Result<WorldMeta, String>,
    /// The world file is damaged, and there is an older copy of it.
    pub damage: Option<Damage>,
}

#[derive(Debug, Clone)]
pub struct Saves {
    root: Option<PathBuf>,
}

impl Saves {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self { root }
    }

    pub fn dir(&self, folder: &str) -> Result<PathBuf, SaveError> {
        let root = self.root.as_ref().ok_or(SaveError::NoRoot)?;
        if !valid_folder(folder) {
            return Err(SaveError::InvalidFolder);
        }
        Ok(root.join(folder))
    }

    pub fn list(&self) -> Vec<WorldEntry> {
        let Some(root) = &self.root else {
            return Vec::new();
        };
        let Ok(read) = fs::read_dir(root) else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        for item in read.flatten() {
            let Ok(kind) = item.file_type() else {
                continue;
            };
            let Some(folder) = item.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if !kind.is_dir() || !valid_folder(&folder) {
                continue;
            }
            let meta = read_meta(&item.path());
            let damage = meta
                .as_ref()
                .err()
                .and_then(|error| self.damage(&folder, error))
                .filter(Damage::has_older_copy);
            entries.push(WorldEntry {
                folder,
                meta: meta.map_err(|error| error.to_string()),
                damage,
            });
            if entries.len() >= MAX_WORLDS {
                break;
            }
        }
        entries.sort_by(|a, b| match (&a.meta, &b.meta) {
            (Ok(x), Ok(y)) => y
                .last_played
                .cmp(&x.last_played)
                .then_with(|| a.folder.cmp(&b.folder)),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            (Err(_), Err(_)) => a.folder.cmp(&b.folder),
        });
        entries
    }

    pub fn create(
        &self,
        name: &str,
        seed: i64,
        settings: impl Into<WorldSettings>,
        now_ms: i64,
    ) -> Result<(String, WorldMeta), SaveError> {
        let root = self.root.as_ref().ok_or(SaveError::NoRoot)?;
        let meta = WorldMeta::new(name, seed, settings, now_ms)?;
        fs::create_dir_all(root).map_err(SaveError::io("worlds folder"))?;
        let base = folder_name(&meta.name);
        for attempt in 0..FOLDER_ATTEMPTS {
            let folder = if attempt == 0 {
                base.clone()
            } else {
                format!("{base}-{attempt}")
            };
            match fs::create_dir(root.join(&folder)) {
                Ok(()) => {
                    if let Err(error) = write_meta(&root.join(&folder), &meta) {
                        let _ = fs::remove_dir_all(root.join(&folder));
                        return Err(error);
                    }
                    return Ok((folder, meta));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(SaveError::io("world folder")(error)),
            }
        }
        Err(SaveError::InvalidFolder)
    }

    pub fn folder_for(&self, name: &str) -> String {
        let base = folder_name(name.trim());
        let Some(root) = &self.root else {
            return base;
        };
        (0..FOLDER_ATTEMPTS)
            .map(|attempt| {
                if attempt == 0 {
                    base.clone()
                } else {
                    format!("{base}-{attempt}")
                }
            })
            .find(|folder| !root.join(folder).exists())
            .unwrap_or(base)
    }

    /// For as long as somebody may write to the world. A second game that has the same world open
    /// would replace all that this one built, so only one gets it. Where the lock file cannot be
    /// made, for example on a disk without locks, the world opens without one, as it did before.
    pub fn lock(&self, folder: &str) -> Result<Option<SaveLock>, SaveError> {
        match SaveLock::acquire(&self.dir(folder)?) {
            Ok(lock) => Ok(Some(lock)),
            Err(SaveError::Locked) => Err(SaveError::Locked),
            Err(error) => {
                log::warn!("the world {folder} is not locked: {error}");
                Ok(None)
            }
        }
    }

    pub fn edit(&self, folder: &str, name: &str, settings: WorldSettings) -> Result<(), SaveError> {
        let _lock = self.lock(folder)?;
        let dir = self.dir(folder)?;
        let mut meta = read_meta(&dir)?;
        meta.name = clean_name(name)?;
        meta.game_mode = settings.game_mode;
        meta.cheats = settings.cheats;
        meta.difficulty = settings.difficulty;
        write_meta(&dir, &meta)
    }

    pub fn delete(&self, folder: &str) -> Result<(), SaveError> {
        // Windows does not remove a folder with an open file in it, so the lock is only tried.
        drop(self.lock(folder)?);
        let dir = self.dir(folder)?;
        fs::remove_dir_all(dir).map_err(SaveError::io("world folder"))
    }

    /// What to ask the player when a world does not open. `None` if the error is not damage.
    pub fn damage(&self, folder: &str, error: &SaveError) -> Option<Damage> {
        let (what, reason) = older_copy::damage_in(error)?;
        let dir = self.dir(folder).ok()?;
        let damage = WorldFile::called(what)?.damage(&dir, reason);
        // Without a copy the message of the system says more.
        let asks = damage.has_older_copy() || matches!(error, SaveError::Damaged { .. });
        asks.then_some(damage)
    }

    /// Goes back to the older copy of the damaged file. The damaged one stays in the folder.
    pub fn use_older_copy(&self, folder: &str, damage: &Damage) -> Result<(), SaveError> {
        self.repair(folder, damage, |file, damage| {
            if !damage.has_older_copy() {
                return Err(SaveError::damaged(file.what(), "its older copy is gone"));
            }
            older_copy::restore(damage.path(), file.what())
        })
    }

    /// Lets the world open without the damaged file. It stays in the folder, and so does its copy.
    pub fn open_without(&self, folder: &str, damage: &Damage) -> Result<(), SaveError> {
        self.repair(folder, damage, |file, damage| {
            if damage.without().is_none() {
                return Err(SaveError::damaged(
                    file.what(),
                    "an older copy can replace it",
                ));
            }
            older_copy::leave_out(damage.path(), file.what())
        })
    }

    fn repair(
        &self,
        folder: &str,
        damage: &Damage,
        work: impl FnOnce(WorldFile, &Damage) -> Result<(), SaveError>,
    ) -> Result<(), SaveError> {
        let _lock = self.lock(folder)?;
        let dir = self.dir(folder)?;
        let file = WorldFile::ALL
            .into_iter()
            .find(|file| file.path(&dir) == damage.path())
            .ok_or(SaveError::InvalidFolder)?;
        // Looks again: a file that can be read after all must not be replaced.
        let Err(error) = file.read(&dir) else {
            return Ok(());
        };
        match older_copy::damage_in(&error) {
            Some(_) if damage.is_as_asked() => work(file, damage),
            Some((_, reason)) => work(file, &file.damage(&dir, reason)),
            None => Err(error),
        }
    }

    pub fn open(&self, folder: &str) -> Result<(WorldMeta, ChunkStore), SaveError> {
        self.open_assigning_id(folder)
            .map(|(meta, chunks, _)| (meta, chunks))
    }

    pub fn open_assigning_id(
        &self,
        folder: &str,
    ) -> Result<(WorldMeta, ChunkStore, bool), SaveError> {
        let dir = self.dir(folder)?;
        let mut meta = read_meta(&dir)?;
        let chunks = read_chunks(&dir)?;
        let mut assigned = false;
        if meta.id.is_empty() {
            meta.id = new_world_id();
            assigned = write_meta(&dir, &meta).is_ok();
            if !assigned {
                meta.id.clear();
            }
        }
        Ok((meta, chunks, assigned))
    }
}

pub(crate) fn valid_folder(folder: &str) -> bool {
    !folder.is_empty()
        && folder.chars().count() <= 64
        && folder != "."
        && folder != ".."
        && !folder.starts_with('.')
        && !folder.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

pub(crate) fn folder_name(name: &str) -> String {
    let mut folder: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .take(MAX_FOLDER_CHARS)
        .collect();
    folder = folder
        .trim_matches(|c: char| c == '.' || c == ' ')
        .to_string();
    if folder.is_empty() {
        folder = "New World".into();
    }
    if RESERVED.contains(&folder.to_lowercase().as_str()) {
        folder.insert(0, '_');
    }
    folder
}

fn open_file(path: &Path, what: &'static str) -> Result<Option<fs::File>, SaveError> {
    match fs::File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(SaveError::io(what)(error)),
    }
}

pub fn read_meta(dir: &Path) -> Result<WorldMeta, SaveError> {
    let path = dir.join(META_FILE);
    match meta_at(&path)? {
        Some(meta) => Ok(meta),
        None => {
            older_copy::never_written(&path, META)?;
            Err(SaveError::io(META)(io::ErrorKind::NotFound.into()))
        }
    }
}

fn meta_at(path: &Path) -> Result<Option<WorldMeta>, SaveError> {
    const WHAT: &str = META;
    let Some(file) = open_file(path, WHAT)? else {
        return Ok(None);
    };
    let mut text = String::new();
    file.take(MAX_META_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|error| match error.kind() {
            io::ErrorKind::InvalidData => SaveError::damaged(WHAT, "it is not text"),
            _ => SaveError::Io {
                what: WHAT,
                source: error,
            },
        })?;
    if text.len() as u64 > MAX_META_BYTES {
        return Err(SaveError::damaged(WHAT, "it is too large"));
    }
    #[derive(Deserialize)]
    struct Header {
        format: u32,
    }
    let header: Header =
        serde_json::from_str(&text).map_err(|_| SaveError::damaged(WHAT, "it cannot be read"))?;
    if header.format > FORMAT_VERSION {
        return Err(SaveError::Newer {
            what: WHAT,
            found: header.format,
        });
    }
    if header.format != FORMAT_VERSION {
        return Err(SaveError::Unknown {
            what: WHAT,
            found: header.format,
        });
    }
    let mut meta: WorldMeta =
        serde_json::from_str(&text).map_err(|_| SaveError::damaged(WHAT, "it cannot be read"))?;
    if !valid_world_id(&meta.id) {
        meta.id.clear();
    }
    if meta.generator > GENERATOR_VERSION {
        return Err(SaveError::Newer {
            what: "terrain",
            found: meta.generator,
        });
    }
    meta.validate()?;
    Ok(Some(meta))
}

pub fn write_meta(dir: &Path, meta: &WorldMeta) -> Result<(), SaveError> {
    meta.validate()?;
    let text = serde_json::to_vec_pretty(meta)
        .map_err(|_| SaveError::damaged(META, "it cannot be written"))?;
    WorldFile::Meta.write(dir, &text)
}

pub fn read_player(dir: &Path) -> Result<PlayerData, SaveError> {
    let path = dir.join(PLAYER_FILE);
    match player_at(&path)? {
        Some(player) => Ok(player),
        None => older_copy::never_written(&path, PLAYER).map(|()| PlayerData::default()),
    }
}

fn player_at(path: &Path) -> Result<Option<PlayerData>, SaveError> {
    json_at(path, MAX_PLAYER_BYTES, PLAYER)
}

fn json_at<T: DeserializeOwned>(
    path: &Path,
    most: u64,
    what: &'static str,
) -> Result<Option<T>, SaveError> {
    let Some(file) = open_file(path, what)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    file.take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(SaveError::io(what))?;
    if bytes.len() as u64 > most {
        return Err(SaveError::damaged(what, "it is too large"));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| SaveError::damaged(what, "it cannot be read"))
}

pub fn write_player(dir: &Path, player: &PlayerData) -> Result<(), SaveError> {
    PlayerBytes::new(player)?.write(dir)
}

/// A player file that can be read again, ready to be written.
pub struct PlayerBytes(Vec<u8>);

impl PlayerBytes {
    pub fn new(player: &PlayerData) -> Result<Self, SaveError> {
        json_bytes(readable_player(player).as_ref(), MAX_PLAYER_BYTES, PLAYER).map(Self)
    }

    pub fn write(&self, dir: &Path) -> Result<(), SaveError> {
        WorldFile::Player.write(dir, &self.0)
    }
}

/// JSON has no infinite numbers: they are written as `null`, and then the whole file cannot be read.
fn finite(numbers: &[f64]) -> bool {
    numbers.iter().all(|number| number.is_finite())
}

/// The player without what has such a number. Of the experience only the bar is lost.
fn readable_player(player: &PlayerData) -> Cow<'_, PlayerData> {
    let vitals = |v: &SavedVitals| finite(&[v.health, v.saturation, v.exhaustion]);
    let spawn = |spawn: &[f64; 3]| finite(spawn);
    let drop = |drop: &SavedDrop| finite(&drop.position) && finite(&drop.motion);
    let mob = |mob: &SavedMob| finite(&mob.position) && finite(&[mob.yaw, mob.health]);
    let bar = |experience: &SavedExperience| experience.bar.is_finite();
    let mobs = player.mobs.as_ref().map_or(&[][..], |saved| &saved.mobs);
    if player.vitals.as_ref().is_none_or(vitals)
        && player.spawn.as_ref().is_none_or(spawn)
        && player.drops.iter().all(drop)
        && mobs.iter().all(mob)
        && player.experience.as_ref().is_none_or(bar)
    {
        return Cow::Borrowed(player);
    }
    log::warn!("the player file is saved without things that have impossible numbers");
    let mut kept = player.clone();
    kept.vitals = kept.vitals.filter(vitals);
    kept.spawn = kept.spawn.filter(spawn);
    kept.drops.retain(drop);
    if let Some(saved) = &mut kept.mobs {
        saved.mobs.retain(mob);
    }
    if let Some(experience) = kept.experience.as_mut().filter(|e| !e.bar.is_finite()) {
        experience.bar = 0.0;
    }
    Cow::Owned(kept)
}

/// The same for the furnaces, which keep what is in them.
fn readable_tiles(tiles: &SavedTiles) -> Cow<'_, SavedTiles> {
    if tiles.furnaces.iter().all(|f| f.experience.is_finite()) {
        return Cow::Borrowed(tiles);
    }
    log::warn!("a furnace is saved without its experience, which is an impossible number");
    let mut kept = tiles.clone();
    for furnace in &mut kept.furnaces {
        if !furnace.experience.is_finite() {
            furnace.experience = 0.0;
        }
    }
    Cow::Owned(kept)
}

fn json_bytes(value: &impl Serialize, most: u64, what: &'static str) -> Result<Vec<u8>, SaveError> {
    let bytes =
        serde_json::to_vec(value).map_err(|_| SaveError::damaged(what, "it cannot be written"))?;
    if bytes.len() as u64 > most {
        return Err(SaveError::damaged(what, "it would be too large"));
    }
    Ok(bytes)
}

pub fn read_tiles(dir: &Path) -> Result<SavedTiles, SaveError> {
    let path = dir.join(TILES_FILE);
    match tiles_at(&path)? {
        Some(tiles) => Ok(tiles),
        None => older_copy::never_written(&path, TILES).map(|()| SavedTiles::default()),
    }
}

fn tiles_at(path: &Path) -> Result<Option<SavedTiles>, SaveError> {
    json_at(path, MAX_TILES_BYTES, TILES)
}

pub fn write_tiles(dir: &Path, tiles: &SavedTiles) -> Result<(), SaveError> {
    TileBytes::new(tiles)?.write(dir)
}

/// A tile file that can be read again, ready to be written. `None` when there is nothing to keep.
pub struct TileBytes(Option<Vec<u8>>);

impl TileBytes {
    pub fn new(tiles: &SavedTiles) -> Result<Self, SaveError> {
        if *tiles == SavedTiles::default() {
            return Ok(Self(None));
        }
        json_bytes(readable_tiles(tiles).as_ref(), MAX_TILES_BYTES, TILES)
            .map(|bytes| Self(Some(bytes)))
    }

    pub fn write(&self, dir: &Path) -> Result<(), SaveError> {
        match &self.0 {
            Some(bytes) => WorldFile::Tiles.write(dir, bytes),
            None => WorldFile::Tiles.remove(dir),
        }
    }
}

pub fn read_chunks(dir: &Path) -> Result<ChunkStore, SaveError> {
    let path = dir.join(CHUNK_FILE);
    match chunks_at(&path)? {
        Some(chunks) => Ok(chunks),
        None => older_copy::never_written(&path, CHUNKS).map(|()| ChunkStore::default()),
    }
}

fn chunks_at(path: &Path) -> Result<Option<ChunkStore>, SaveError> {
    match fs::read(path) {
        Ok(bytes) => ChunkStore::decode(&bytes).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(SaveError::io(CHUNKS)(error)),
    }
}

pub fn write_chunks(dir: &Path, store: &ChunkStore) -> Result<(), SaveError> {
    if store.is_empty() {
        return WorldFile::Chunks.remove(dir);
    }
    if !store.fits_the_file() {
        return Err(SaveError::damaged(CHUNKS, "it would be too large"));
    }
    WorldFile::Chunks.write(dir, &store.encode())
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8], what: &'static str) -> Result<(), SaveError> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let result = (|| {
        let mut file = fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if let Err(source) = result {
        let _ = fs::remove_file(&temp);
        return Err(SaveError::Io { what, source });
    }
    Ok(())
}

pub fn seed_from_text(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(text.parse::<i64>().unwrap_or_else(|_| {
        let mut hash: i32 = 0;
        for unit in text.encode_utf16() {
            hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
        }
        i64::from(hash)
    }))
}

pub fn random_seed() -> i64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let mut z = nanos ^ (u64::from(std::process::id()) << 32);
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) as i64
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(fill: u16) -> SavedChunk {
        let mut blocks = [BlockState::AIR; SECTION_BLOCKS];
        blocks[7] = BlockState(fill);
        blocks[4095] = BlockState(fill + 1);
        let section = Section::pack(&blocks);
        SavedChunk {
            sections: vec![(0, section.clone()), (5, section)],
        }
    }

    fn store() -> ChunkStore {
        let mut store = ChunkStore::default();
        store.insert(0, 0, chunk(16));
        store.insert(-3, 9, chunk(32));
        store
    }

    fn saves() -> (tempfile::TempDir, Saves) {
        let dir = tempfile::tempdir().expect("temp dir");
        let saves = Saves::new(Some(dir.path().join("singleplayer")));
        (dir, saves)
    }

    #[test]
    fn chunks_round_trip() {
        let store = store();
        let bytes = store.encode();
        assert_eq!(ChunkStore::decode(&bytes).expect("decode"), store);
        assert_eq!(store.encode(), bytes);
    }

    #[test]
    fn sections_of_any_variety_keep_their_blocks_through_the_file() {
        for kinds in [1, 2, 16, 17, 256, 257, 4096] {
            let blocks: [BlockState; SECTION_BLOCKS] =
                std::array::from_fn(|i| BlockState((i % kinds) as u16 + 16));
            let mut store = ChunkStore::default();
            let sections = vec![(2, Section::pack(&blocks))];
            store.insert(1, -1, SavedChunk { sections });
            let loaded = ChunkStore::decode(&store.encode()).expect("decode");
            assert_eq!(loaded, store, "{kinds}");
            let mut read = [BlockState::AIR; SECTION_BLOCKS];
            loaded.get(1, -1).expect("the chunk").sections[0]
                .1
                .copy_states(&mut read);
            assert_eq!(read, blocks, "{kinds}");
        }
    }

    #[test]
    fn chunks_are_equal_by_their_blocks_however_they_are_packed() {
        let mut edited = chunk(16);
        let section = &mut edited.sections[0].1;
        section.set(1, 2, 3, BlockState(99));
        assert_ne!(edited, chunk(16));
        edited.sections[0].1.set(1, 2, 3, BlockState::AIR);
        assert_eq!(edited, chunk(16));
    }

    #[test]
    fn a_copy_of_a_store_shares_its_chunks_and_keeps_them_when_the_store_changes() {
        let mut store = store();
        let copy = store.clone();
        let (cx, cz) = store.positions().next().expect("a chunk");
        let before = copy.get(cx, cz).expect("the chunk").clone();
        assert!(std::ptr::eq(
            store.get(cx, cz).expect("the chunk"),
            copy.get(cx, cz).expect("the chunk")
        ));
        assert!(!store.insert(cx, cz, before.clone()));
        let sections = Vec::new();
        assert!(store.insert(cx, cz, SavedChunk { sections }));
        assert_eq!(copy.get(cx, cz), Some(&before));
        assert_ne!(store, copy);
    }

    #[test]
    fn chunks_at_far_and_negative_coordinates_round_trip() {
        let spots = [
            (1000, 1000),
            (-1000, 50),
            (-1_000_000, -1_000_000),
            (i32::MAX / 16, i32::MIN / 16),
            (i32::MIN, i32::MAX),
        ];
        let mut store = ChunkStore::default();
        for (index, (cx, cz)) in spots.into_iter().enumerate() {
            store.insert(cx, cz, chunk(16 + index as u16));
        }
        let loaded = ChunkStore::decode(&store.encode()).expect("decode");
        assert_eq!(loaded, store);
        for (index, (cx, cz)) in spots.into_iter().enumerate() {
            assert_eq!(loaded.get(cx, cz), Some(&chunk(16 + index as u16)));
        }
        assert!(loaded.get(1000, -1000).is_none());
    }

    #[test]
    fn truncated_and_flipped_chunk_files_are_errors() {
        let bytes = store().encode();
        for cut in [0, 3, 9, 12, bytes.len() / 2, bytes.len() - 1] {
            assert!(ChunkStore::decode(&bytes[..cut]).is_err(), "cut {cut}");
        }
        let mut bad_magic = bytes.clone();
        bad_magic[0] ^= 0xff;
        assert!(ChunkStore::decode(&bad_magic).is_err());
        let mut lying = bytes.clone();
        lying[6..10].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(ChunkStore::decode(&lying).is_err());
        for position in (6..bytes.len()).step_by(7) {
            let mut flipped = bytes.clone();
            flipped[position] ^= 0x5a;
            let _ = ChunkStore::decode(&flipped);
        }
    }

    #[test]
    fn newer_chunk_format_is_named() {
        let mut bytes = store().encode();
        bytes[4..6].copy_from_slice(&9u16.to_le_bytes());
        assert!(matches!(
            ChunkStore::decode(&bytes),
            Err(SaveError::Newer { found: 9, .. })
        ));
    }

    #[test]
    fn duplicate_and_unordered_sections_are_rejected() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&0i32.to_le_bytes());
        raw.extend_from_slice(&0i32.to_le_bytes());
        raw.push(2);
        for y in [3u8, 3] {
            raw.push(y);
            raw.extend_from_slice(&[0u8; SECTION_BLOCKS * 2]);
        }
        assert!(ChunkStore::parse(&raw).is_err());
    }

    #[test]
    fn create_list_edit_delete() {
        let (_guard, saves) = saves();
        let (folder, meta) = saves
            .create("My World", 42, GameMode::Creative, 1000)
            .expect("create");
        assert_eq!(folder, "My World");
        assert_eq!(meta.seed, 42);
        let (second, _) = saves
            .create("My World", 1, GameMode::Survival, 2000)
            .expect("second");
        assert_eq!(second, "My World-1");
        let listed = saves.list();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].folder, "My World-1");
        let edited = WorldSettings {
            game_mode: GameMode::Survival,
            cheats: true,
            difficulty: Difficulty::Peaceful,
            world_type: WorldType::Flat,
            structures: false,
            bonus_chest: true,
            generator_options: crate::CLASSIC_FLAT.into(),
        };
        saves
            .edit(&folder, "Renamed", edited.clone())
            .expect("edit");
        let (opened, chunks) = saves.open(&folder).expect("open");
        assert_eq!(opened.name, "Renamed");
        assert_eq!(opened.seed, 42);
        assert_eq!(
            opened.settings(),
            WorldSettings {
                world_type: WorldType::Default,
                structures: true,
                bonus_chest: false,
                generator_options: String::new(),
                ..edited.clone()
            },
            "only name, game mode, cheats and difficulty change after creation"
        );
        assert!(chunks.is_empty());
        assert!(matches!(
            saves.edit(&folder, "  ", edited),
            Err(SaveError::InvalidName)
        ));
        saves.delete(&folder).expect("delete");
        assert_eq!(saves.list().len(), 1);
    }

    #[test]
    fn meta_and_chunks_survive_a_write() {
        let (_guard, saves) = saves();
        let (folder, mut meta) = saves
            .create("Round", -7, GameMode::Survival, 5)
            .expect("create");
        meta.player = Some(PlayerState {
            x: 1.5,
            y: 70.0,
            z: -3.25,
            yaw: 90.0,
            pitch: -10.0,
        });
        meta.time_of_day = 6000;
        let dir = saves.dir(&folder).expect("dir");
        write_meta(&dir, &meta).expect("meta");
        write_chunks(&dir, &store()).expect("chunks");
        let (read, chunks) = saves.open(&folder).expect("open");
        assert_eq!(read, meta);
        assert_eq!(chunks, store());
        assert!(!dir.join("world.json.tmp").exists());
        assert!(!dir.join("chunks.bin.tmp").exists());
    }

    #[test]
    fn damaged_world_files_show_an_error_in_the_list() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Bad", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        for text in [
            "",
            "{",
            "not json",
            "{\"format\":1}",
            "{\"format\":1,\"name\":\"\",\"seed\":1,\"created\":0,\"last_played\":0,\"game_mode\":\"survival\"}",
            "{\"format\":1,\"name\":\"x\",\"seed\":1,\"created\":0,\"last_played\":0,\"game_mode\":\"survival\",\"player\":{\"x\":1e300,\"y\":0,\"z\":0,\"yaw\":0,\"pitch\":0}}",
        ] {
            fs::write(dir.join("world.json"), text).expect("write");
            let listed = saves.list();
            assert!(listed[0].meta.is_err(), "{text}");
            assert!(saves.open(&folder).is_err());
        }
        fs::write(dir.join("world.json"), vec![b' '; 70_000]).expect("write");
        assert!(saves.list()[0].meta.is_err());
        fs::write(dir.join("world.json"), [0xff, 0xfe, 0x00]).expect("write");
        assert!(saves.list()[0].meta.is_err());
    }

    #[test]
    fn worlds_get_a_stable_id_and_old_worlds_get_one_on_open() {
        let (_guard, saves) = saves();
        let (first, a) = saves.create("Same", 1, GameMode::Survival, 5).expect("a");
        let (second, b) = saves.create("same", 1, GameMode::Survival, 5).expect("b");
        assert!(valid_world_id(&a.id) && valid_world_id(&b.id));
        assert_ne!(a.id, b.id);
        let (opened, _, assigned) = saves.open_assigning_id(&first).expect("open");
        assert_eq!(opened.id, a.id);
        assert!(!assigned);

        let dir = saves.dir(&second).expect("dir");
        let mut old: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("world.json")).expect("read")).expect("json");
        old.as_object_mut().expect("object").remove("id");
        fs::write(dir.join("world.json"), old.to_string()).expect("write");
        let (migrated, _, assigned) = saves.open_assigning_id(&second).expect("open");
        assert!(assigned);
        assert!(valid_world_id(&migrated.id));
        assert_ne!(migrated.id, b.id);
        let (reopened, _, assigned) = saves.open_assigning_id(&second).expect("open");
        assert_eq!(reopened.id, migrated.id);
        assert!(!assigned);

        old["id"] = serde_json::Value::from("../not-an-id");
        fs::write(dir.join("world.json"), old.to_string()).expect("write");
        let (fixed, _, assigned) = saves.open_assigning_id(&second).expect("open");
        assert!(assigned);
        assert!(valid_world_id(&fixed.id));
    }

    #[test]
    fn a_newer_world_file_is_named_and_not_opened() {
        let (_guard, saves) = saves();
        let (folder, meta) = saves
            .create("Future", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        let text = serde_json::to_string(&WorldMeta {
            format: 2,
            ..meta.clone()
        })
        .expect("json");
        fs::write(dir.join("world.json"), text).expect("write");
        let error = saves.open(&folder).expect_err("newer");
        assert!(matches!(error, SaveError::Newer { found: 2, .. }));
        assert!(error.to_string().contains("newer version"));
        let text = serde_json::to_string(&WorldMeta {
            generator: GENERATOR_VERSION + 1,
            ..meta.clone()
        })
        .expect("json");
        fs::write(dir.join("world.json"), text).expect("write");
        assert!(matches!(
            saves.open(&folder),
            Err(SaveError::Newer {
                what: "terrain",
                ..
            })
        ));
        let text = r#"{"format":0,"name":"x","seed":1,"created":0,"last_played":0,"game_mode":"survival"}"#;
        fs::write(dir.join("world.json"), text).expect("write");
        assert!(matches!(
            saves.open(&folder),
            Err(SaveError::Unknown { .. })
        ));
    }

    #[test]
    fn a_damaged_chunk_file_blocks_only_that_world() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Cut", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        write_chunks(&dir, &store()).expect("chunks");
        let bytes = fs::read(dir.join("chunks.bin")).expect("read");
        fs::write(dir.join("chunks.bin"), &bytes[..bytes.len() / 2]).expect("cut");
        assert!(saves.list()[0].meta.is_ok());
        assert!(saves.open(&folder).is_err());
    }

    #[test]
    fn names_and_folders_are_cleaned() {
        assert!(WorldMeta::new("   ", 1, GameMode::Survival, 0).is_err());
        assert!(WorldMeta::new(&"x".repeat(33), 1, GameMode::Survival, 0).is_err());
        assert_eq!(folder_name("a/b:c"), "a_b_c");
        assert_eq!(folder_name("..."), "New World");
        assert_eq!(folder_name("CON"), "_CON");
        let (_guard, saves) = saves();
        for bad in ["", ".", "..", "../x", "a/b", ".hidden"] {
            assert!(saves.dir(bad).is_err(), "{bad}");
        }
        assert!(
            Saves::new(None)
                .create("x", 1, GameMode::Survival, 0)
                .is_err()
        );
        assert!(Saves::new(None).list().is_empty());
    }

    #[test]
    fn seed_text_matches_java_string_hash() {
        assert_eq!(seed_from_text(""), None);
        assert_eq!(seed_from_text("  "), None);
        assert_eq!(seed_from_text("12345"), Some(12345));
        assert_eq!(seed_from_text("-42"), Some(-42));
        assert_eq!(seed_from_text("hello"), Some(99_162_322));
        assert_eq!(seed_from_text("Mako Client"), Some(1_897_513_715));
        assert_eq!(seed_from_text("a"), Some(97));
    }

    #[test]
    fn the_tile_file_round_trips_may_be_missing_and_may_be_broken() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Hero", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        assert_eq!(read_tiles(&dir).expect("missing"), SavedTiles::default());
        let tiles = SavedTiles {
            chests: vec![SavedContainer {
                position: [1, 2, 3],
                slots: vec![SavedSlot {
                    slot: 4,
                    stack: SavedStack {
                        item: 1,
                        count: 3,
                        ..SavedStack::default()
                    },
                }],
            }],
            signs: vec![SavedSign {
                position: [9, 9, 9],
                lines: vec!["hi".into()],
            }],
            commands: vec![SavedCommand {
                position: [7, 8, 9],
                command: "say \"hi\"".into(),
                output: "\"done\"".into(),
                track_output: false,
            }],
            ..SavedTiles::default()
        };
        write_tiles(&dir, &tiles).expect("write");
        assert_eq!(read_tiles(&dir).expect("read"), tiles);
        write_tiles(&dir, &SavedTiles::default()).expect("clear");
        assert!(!dir.join("tiles.json").exists());
        fs::write(dir.join("tiles.json"), b"{\"chests\": [").expect("write");
        assert!(read_tiles(&dir).is_err());
        fs::write(dir.join("tiles.json"), b"{\"furnaces\": []}").expect("write");
        assert_eq!(read_tiles(&dir).expect("sparse"), SavedTiles::default());
        let sparse = br#"{"commands": [{"position": [1, 2, 3]}]}"#;
        fs::write(dir.join("tiles.json"), sparse).expect("write");
        let read = read_tiles(&dir).expect("sparse command");
        assert_eq!(read.commands[0].command, "");
        assert!(read.commands[0].track_output);
    }

    #[test]
    fn the_player_file_round_trips_and_may_be_missing() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Hero", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        assert_eq!(read_player(&dir).expect("missing"), PlayerData::default());
        let data = PlayerData {
            dead: false,
            vitals: Some(SavedVitals {
                health: 13.5,
                food: 11,
                saturation: 2.5,
                exhaustion: 1.25,
                food_timer: 4,
                air: 280,
                burning: 0,
            }),
            selected: 4,
            inventory: vec![SavedSlot {
                slot: 36,
                stack: SavedStack {
                    item: 276,
                    count: 1,
                    damage: 3,
                    enchantments: vec![SavedEnchantment { id: 16, level: 2 }],
                    ..SavedStack::default()
                },
            }],
            spawn: Some([1.5, 70.0, -2.5]),
            drops: vec![SavedDrop {
                position: [0.5, 64.0, 0.5],
                motion: [0.0, 0.25, 0.0],
                age: 12,
                delay: 3,
                stack: SavedStack {
                    item: 4,
                    count: 9,
                    ..SavedStack::default()
                },
            }],
            mobs: Some(SavedMobs {
                mobs: vec![SavedMob {
                    kind: 90,
                    position: [4.5, 64.0, -2.5],
                    yaw: 90.0,
                    health: 7.0,
                    colour: 0,
                    burning: 0,
                    age: 33,
                    growing: -120,
                }],
                populated: vec![[0, 0], [-1, 2]],
                populated_far: vec![SavedRegion {
                    x: -40,
                    z: 7,
                    chunks: "AQ==".into(),
                }],
            }),
            experience: Some(SavedExperience {
                level: 12,
                bar: 0.25,
                total: 300,
                seed: Some(-7),
            }),
            bed: Some([3, 65, -7]),
        };
        write_player(&dir, &data).expect("write");
        assert_eq!(read_player(&dir).expect("read"), data);
        assert!(saves.open(&folder).is_ok());
    }

    #[test]
    fn a_world_saved_before_player_data_still_opens() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Old", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        let text = r#"{"format":1,"name":"Old","seed":1,"created":0,"last_played":0,"game_mode":"survival","time_of_day":42}"#;
        fs::write(dir.join("world.json"), text).expect("write");
        let (meta, _) = saves.open(&folder).expect("open");
        assert_eq!(meta.time_of_day, 42);
        assert_eq!(read_player(&dir).expect("player"), PlayerData::default());
    }

    #[test]
    fn a_world_saved_before_world_settings_gets_the_defaults() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Old", 1, GameMode::Creative, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        let text = r#"{"format":1,"name":"Old","seed":1,"generator":2,"created":0,"last_played":0,"game_mode":"creative","time_of_day":7}"#;
        fs::write(dir.join("world.json"), text).expect("write");
        let (meta, _) = saves.open(&folder).expect("open");
        assert_eq!(
            meta.settings(),
            WorldSettings {
                game_mode: GameMode::Creative,
                ..WorldSettings::default()
            }
        );
        assert!(!meta.cheats);
        assert_eq!(meta.difficulty, Difficulty::Normal);
        assert_eq!(meta.world_type, WorldType::Default);
        assert!(meta.structures);
        assert!(!meta.bonus_chest);
        assert_eq!(meta.rules, GameRules::default());
    }

    #[test]
    fn game_rules_round_trip_and_missing_ones_get_vanilla_defaults() {
        let (_guard, saves) = saves();
        let (folder, mut meta) = saves
            .create("Rules", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        meta.rules = GameRules {
            keep_inventory: true,
            daylight_cycle: false,
            mob_spawning: false,
        };
        write_meta(&dir, &meta).expect("write");
        assert_eq!(read_meta(&dir).expect("read").rules, meta.rules);
        let text = r#"{"format":1,"name":"Rules","seed":1,"created":0,"last_played":0,"game_mode":"survival","rules":{"keep_inventory":true}}"#;
        fs::write(dir.join("world.json"), text).expect("write");
        assert_eq!(
            read_meta(&dir).expect("read").rules,
            GameRules {
                keep_inventory: true,
                ..GameRules::default()
            }
        );
    }

    #[test]
    fn world_settings_round_trip_through_the_world_file() {
        let (_guard, saves) = saves();
        let settings = WorldSettings {
            game_mode: GameMode::Creative,
            cheats: true,
            difficulty: Difficulty::Hard,
            world_type: WorldType::Flat,
            structures: false,
            bonus_chest: true,
            generator_options: crate::FLAT_PRESETS[2].1.into(),
        };
        let (folder, created) = saves.create("New", 9, settings.clone(), 5).expect("create");
        assert_eq!(created.settings(), settings);
        let dir = saves.dir(&folder).expect("dir");
        let text = fs::read_to_string(dir.join("world.json")).expect("read");
        for field in [
            r#""cheats": true"#,
            r#""difficulty": "hard""#,
            r#""world_type": "flat""#,
            r#""structures": false"#,
            r#""bonus_chest": true"#,
            r#""generator_options": "3;minecraft:bedrock,5*minecraft:stone"#,
        ] {
            assert!(text.contains(field), "{field} missing in {text}");
        }
        let (meta, _) = saves.open(&folder).expect("open");
        assert_eq!(meta, created);
        let bad = text.replace(r#""difficulty": "hard""#, r#""difficulty": "extreme""#);
        fs::write(dir.join("world.json"), bad).expect("write");
        assert!(matches!(
            saves.open(&folder),
            Err(SaveError::Damaged { .. })
        ));
    }

    #[test]
    fn difficulties_cycle_and_map_to_vanilla_ids() {
        assert_eq!(Difficulty::from_id(0), Some(Difficulty::Peaceful));
        assert_eq!(Difficulty::from_id(3), Some(Difficulty::Hard));
        assert_eq!(Difficulty::from_id(4), None);
        let mut difficulty = Difficulty::Normal;
        let mut seen = Vec::new();
        for _ in 0..4 {
            difficulty = difficulty.next();
            seen.push(difficulty.id());
        }
        assert_eq!(seen, [3, 0, 1, 2]);
    }

    #[test]
    fn a_player_file_from_before_mobs_loads_without_them() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Quiet", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        let old = r#"{"dead":false,"selected":2,"inventory":[],"drops":[]}"#;
        fs::write(dir.join("player.json"), old).expect("write");
        let data = read_player(&dir).expect("read");
        assert_eq!(data.selected, 2);
        assert_eq!(data.mobs, None);
        let sparse =
            r#"{"mobs":{"mobs":[{"kind":92,"position":[1.0,64.0,2.0],"yaw":0.0,"health":10.0}]}}"#;
        fs::write(dir.join("player.json"), sparse).expect("write");
        let mobs = read_player(&dir).expect("read").mobs.expect("mobs");
        assert_eq!(mobs.mobs.len(), 1);
        assert_eq!(mobs.mobs[0].colour, 0);
        assert!(mobs.populated.is_empty());
        assert!(mobs.populated_far.is_empty());
    }

    #[test]
    fn a_player_file_with_thousands_of_animals_opens_again() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Zoo", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        let cow = |i: i32| SavedMob {
            kind: 92,
            position: [f64::from(i) + 0.5, 64.0, f64::from(-i) + 0.5],
            yaw: 0.5,
            health: 10.0,
            age: 100_000,
            ..SavedMob::default()
        };
        let data = PlayerData {
            mobs: Some(SavedMobs {
                mobs: (0..20_000).map(cow).collect(),
                ..SavedMobs::default()
            }),
            ..PlayerData::default()
        };
        write_player(&dir, &data).expect("write");
        let size = fs::metadata(dir.join("player.json")).expect("file").len();
        assert!(size > 1024 * 1024, "{size}");
        assert_eq!(read_player(&dir).expect("read"), data);
    }

    #[test]
    fn a_broken_player_file_is_an_error_that_does_not_block_the_world() {
        let (_guard, saves) = saves();
        let (folder, _) = saves
            .create("Bad", 1, GameMode::Survival, 5)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        fs::write(dir.join("player.json"), b"{\"inventory\": [{\"slot\": ").expect("write");
        assert!(read_player(&dir).is_err());
        assert!(saves.open(&folder).is_ok());
        fs::write(dir.join("player.json"), vec![b' '; 2 * 1024 * 1024]).expect("write");
        assert!(read_player(&dir).is_err());
    }

    #[test]
    fn a_flat_world_keeps_a_valid_preset_and_builds_flat_terrain() {
        let (_guard, saves) = saves();
        let flat = |code: &str| WorldSettings {
            world_type: WorldType::Flat,
            generator_options: code.into(),
            ..WorldSettings::default()
        };
        let (_, broken) = saves
            .create("Broken", 3, flat("3;nope"), 1)
            .expect("create");
        assert_eq!(broken.generator_options, crate::CLASSIC_FLAT);
        let (_, desert) = saves
            .create("Desert", 3, flat(crate::FLAT_PRESETS[6].1), 1)
            .expect("create");
        assert_eq!(desert.generator_options, crate::FLAT_PRESETS[6].1);
        let terrain = desert.terrain();
        assert_eq!(terrain.spawn_pos(), [0.5, 64.0, 0.5]);
        assert_eq!(terrain.chunk(4, -4).get(70, 63, -60) >> 4, 12);
        assert_eq!(terrain.biome_at(1000, 1000), Some(2));
        let (_, normal) = saves
            .create(
                "Normal",
                3,
                WorldSettings {
                    generator_options: "3;minecraft:stone".into(),
                    ..WorldSettings::default()
                },
                1,
            )
            .expect("create");
        assert!(normal.generator_options.is_empty());
        assert_eq!(
            normal.terrain(),
            Terrain::with_generator(3, GENERATOR_VERSION)
        );
    }

    fn flat_chunk(sections: u8) -> SavedChunk {
        let stone = Section::pack(&[BlockState(16); SECTION_BLOCKS]);
        SavedChunk {
            sections: (0..sections).map(|y| (y, stone.clone())).collect(),
        }
    }

    fn world_of(chunks: i32, sections: u8) -> ChunkStore {
        let mut store = ChunkStore::default();
        for at in 0..chunks {
            store.insert(at % 300, at / 300, flat_chunk(sections));
        }
        store
    }

    fn chest_of_books(x: i32) -> SavedContainer {
        let tag = "A".repeat(40_000);
        let book = |slot| SavedSlot {
            slot,
            stack: SavedStack {
                item: 387,
                count: 1,
                tag: Some(tag.clone()),
                ..SavedStack::default()
            },
        };
        SavedContainer {
            position: [x, 64, 0],
            slots: (0..27).map(book).collect(),
        }
    }

    fn tiles_with(chests: i32) -> SavedTiles {
        SavedTiles {
            chests: (0..chests).map(chest_of_books).collect(),
            ..SavedTiles::default()
        }
    }

    fn player_with(chests: i32) -> PlayerData {
        PlayerData {
            inventory: (0..chests).flat_map(|x| chest_of_books(x).slots).collect(),
            ..PlayerData::default()
        }
    }

    /// Whatever was written must open again. What cannot be opened must be refused, and then the
    /// file from before stays.
    fn opens_or_keeps_the_old<T: PartialEq>(
        old: &T,
        new: &T,
        write: impl Fn(&T) -> Result<(), SaveError>,
        read: impl Fn() -> Result<T, SaveError>,
    ) {
        write(old).expect("a small file");
        let expected = if write(new).is_ok() { new } else { old };
        let found = read().unwrap_or_else(|error| panic!("the file is lost: {error}"));
        assert!(found == *expected, "something else was read");
    }

    #[test]
    fn a_world_with_more_than_seventy_thousand_changed_chunks_opens_again() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = world_of(70_001, 1);
        write_chunks(dir.path(), &store).expect("write");
        let loaded = read_chunks(dir.path())
            .unwrap_or_else(|error| panic!("the world does not open: {error}"));
        assert!(loaded == store, "other chunks were read");
    }

    #[test]
    fn a_chunk_file_cannot_claim_more_chunks_than_it_has_data_for() {
        let mut claims = u32::MAX.to_le_bytes().to_vec();
        claims.extend_from_slice(&[0; 100]);
        assert!(ChunkStore::parse(&claims).is_err());
        let count = 1_000_000u32;
        let mut empty = count.to_le_bytes().to_vec();
        for cx in 0..count {
            empty.extend_from_slice(&cx.to_le_bytes());
            empty.extend_from_slice(&[0; 5]);
        }
        assert!(
            ChunkStore::parse(&empty).is_err(),
            "nine bytes in the file must not become a stored chunk a million times"
        );
    }

    #[test]
    fn more_sections_than_the_chunk_file_can_hold_never_replace_the_good_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        // The size in the file has 32 bits, and this is 800 KB more than they can say.
        let store = world_of(32_768, 16);
        opens_or_keeps_the_old(
            &world_of(1, 1),
            &store,
            |store| write_chunks(dir.path(), store),
            || read_chunks(dir.path()),
        );
    }

    #[test]
    fn a_tile_file_with_many_written_books_opens_again() {
        let dir = tempfile::tempdir().expect("temp dir");
        let tiles = tiles_with(16);
        write_tiles(dir.path(), &tiles).expect("write");
        let loaded =
            read_tiles(dir.path()).unwrap_or_else(|error| panic!("the chests are lost: {error}"));
        assert!(loaded == tiles, "other chests were read");
    }

    #[test]
    fn a_player_file_with_many_written_books_opens_again() {
        let dir = tempfile::tempdir().expect("temp dir");
        let player = player_with(16);
        write_player(dir.path(), &player).expect("write");
        let loaded =
            read_player(dir.path()).unwrap_or_else(|error| panic!("the player is lost: {error}"));
        assert!(loaded == player, "another player was read");
    }

    #[test]
    fn a_tile_or_player_file_too_large_to_read_never_replaces_the_good_one() {
        let dir = tempfile::tempdir().expect("temp dir");
        opens_or_keeps_the_old(
            &tiles_with(1),
            &tiles_with(130),
            |tiles| write_tiles(dir.path(), tiles),
            || read_tiles(dir.path()),
        );
        opens_or_keeps_the_old(
            &player_with(1),
            &player_with(130),
            |player| write_player(dir.path(), player),
            || read_player(dir.path()),
        );
    }

    #[test]
    fn a_world_file_that_could_not_be_opened_never_replaces_the_good_one() {
        let dir = tempfile::tempdir().expect("temp dir");
        let good = WorldMeta::new("Far", 1, GameMode::Survival, 5).expect("meta");
        for x in [f64::NAN, f64::INFINITY, 2.0 * MAX_COORD] {
            let player = Some(PlayerState {
                x,
                y: 64.0,
                z: 0.0,
                yaw: 0.0,
                pitch: 0.0,
            });
            let far = WorldMeta {
                player,
                ..good.clone()
            };
            opens_or_keeps_the_old(
                &good,
                &far,
                |meta| write_meta(dir.path(), meta),
                || read_meta(dir.path()),
            );
        }
    }

    #[test]
    fn a_missing_file_with_an_older_copy_is_damage_and_not_an_empty_world() {
        let dir = tempfile::tempdir().expect("temp dir");
        let keep = |file: &str| {
            let old = dir.path().join(format!("{file}.old"));
            fs::rename(dir.path().join(file), old).expect("rename");
        };
        write_player(dir.path(), &player_with(1)).expect("write");
        write_tiles(dir.path(), &tiles_with(1)).expect("write");
        write_chunks(dir.path(), &store()).expect("write");
        for file in [PLAYER_FILE, TILES_FILE, CHUNK_FILE] {
            keep(file);
        }
        let damaged = |error| matches!(error, Some(SaveError::Damaged { .. }));
        assert!(damaged(read_player(dir.path()).err()), "an empty inventory");
        assert!(damaged(read_tiles(dir.path()).err()), "empty chests");
        assert!(damaged(read_chunks(dir.path()).err()), "no buildings");
    }

    #[test]
    fn a_world_emptied_by_the_player_has_no_older_copy_that_could_come_back() {
        let dir = tempfile::tempdir().expect("temp dir");
        for file in [TILES_FILE, CHUNK_FILE] {
            fs::write(dir.path().join(format!("{file}.old")), b"older").expect("write");
        }
        write_tiles(dir.path(), &SavedTiles::default()).expect("clear");
        write_chunks(dir.path(), &ChunkStore::default()).expect("clear");
        assert!(read_tiles(dir.path()).expect("empty") == SavedTiles::default());
        assert!(read_chunks(dir.path()).expect("empty").is_empty());
    }

    const FILES: [&str; 4] = [META_FILE, CHUNK_FILE, TILES_FILE, PLAYER_FILE];

    /// A world with all four files and their copies. The copies are from an earlier moment.
    fn world_with_copies() -> (tempfile::TempDir, Saves, String, PathBuf) {
        let (guard, saves) = saves();
        let (folder, mut meta) = saves
            .create("Kept", 1, GameMode::Survival, 1_000)
            .expect("create");
        let dir = saves.dir(&folder).expect("dir");
        write_chunks(&dir, &world_of(1, 1)).expect("chunks");
        write_tiles(&dir, &tiles_with(1)).expect("tiles");
        write_player(&dir, &player_with(1)).expect("player");
        copy_at_closing(&dir);
        meta.last_played = 2_000;
        write_meta(&dir, &meta).expect("meta");
        write_chunks(&dir, &world_of(2, 1)).expect("chunks");
        write_tiles(&dir, &tiles_with(2)).expect("tiles");
        write_player(&dir, &player_with(2)).expect("player");
        (guard, saves, folder, dir)
    }

    fn bytes(dir: &Path, name: &str) -> Vec<u8> {
        fs::read(dir.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    fn old(name: &str) -> String {
        format!("{name}.old")
    }

    fn damage(saves: &Saves, folder: &str, file: WorldFile) -> Damage {
        let dir = saves.dir(folder).expect("dir");
        let error = file.read(&dir).expect_err("the file is damaged");
        saves.damage(folder, &error).expect("a question")
    }

    /// All files of the folder, without the lock.
    fn everything(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(dir)
            .expect("read")
            .map(|item| item.expect("item").file_name().into_string().expect("name"))
            .filter(|name| name != LOCK_FILE)
            .map(|name| (name.clone(), bytes(dir, &name)))
            .collect()
    }

    /// Runs `work` again and again in new worlds, and stops it before its first step on the disk,
    /// before its second and so on, as if the power went off. Returns how many steps there are.
    fn stop_at_every_step(
        prepare: impl Fn() -> (tempfile::TempDir, Saves, String, PathBuf),
        work: impl Fn(&Saves, &str, &Path),
        check: impl Fn(&Saves, &str, &Path, u32),
    ) -> u32 {
        for steps in 0..100 {
            let (_guard, saves, folder, dir) = prepare();
            older_copy::stop_after(Some(steps));
            let run = std::panic::AssertUnwindSafe(|| work(&saves, &folder, &dir));
            let done = std::panic::catch_unwind(run).is_ok();
            older_copy::stop_after(None);
            check(&saves, &folder, &dir, steps);
            if done {
                return steps;
            }
        }
        panic!("it never ends");
    }

    #[test]
    fn a_stop_while_the_copies_are_made_leaves_every_file_and_a_copy_of_it() {
        let steps = stop_at_every_step(
            world_with_copies,
            |_, _, dir| copy_at_closing(dir),
            |_, _, dir, steps| {
                for file in WorldFile::ALL {
                    file.check(&file.path(dir)).expect("the file");
                    file.check(&dir.join(old(FILES[file as usize])))
                        .unwrap_or_else(|error| panic!("{file:?} after {steps} steps: {error}"));
                }
            },
        );
        assert!(steps >= 12, "{steps}");
    }

    #[test]
    fn a_stop_while_the_older_copy_goes_back_never_loses_it() {
        for file in WorldFile::ALL {
            let name = FILES[file as usize];
            let steps = stop_at_every_step(
                || {
                    let world = world_with_copies();
                    fs::write(world.3.join(name), b"rubbish").expect("damage");
                    world
                },
                |saves, folder, _| {
                    let damage = damage(saves, folder, file);
                    saves.use_older_copy(folder, &damage).expect("restore");
                },
                |saves, folder, dir, steps| {
                    let good = bytes(dir, &old(name));
                    let rubbish = everything(dir).into_values().any(|b| b == b"rubbish");
                    assert!(
                        rubbish,
                        "{name} after {steps} steps: the damaged file is gone"
                    );
                    if file.read(dir).is_err() {
                        let damage = damage(saves, folder, file);
                        assert!(damage.has_older_copy(), "{name} after {steps} steps");
                        saves.use_older_copy(folder, &damage).expect("again");
                    }
                    assert!(bytes(dir, name) == good, "{name} after {steps} steps");
                },
            );
            assert!(steps >= 4, "{steps}");
        }
    }

    #[test]
    fn a_stop_while_a_file_is_left_out_loses_neither_it_nor_its_copy() {
        for (file, missing) in [
            (WorldFile::Chunks, true),
            (WorldFile::Tiles, true),
            (WorldFile::Tiles, false),
            (WorldFile::Player, false),
        ] {
            let name = FILES[file as usize];
            stop_at_every_step(
                || {
                    let world = world_with_copies();
                    if missing {
                        fs::remove_file(world.3.join(name)).expect("remove");
                    } else {
                        fs::write(world.3.join(name), b"rubbish").expect("damage");
                        fs::write(world.3.join(old(name)), b"old rubbish").expect("damage");
                    }
                    world
                },
                |saves, folder, _| {
                    let damage = damage(saves, folder, file);
                    saves.open_without(folder, &damage).expect("leave out");
                },
                |saves, folder, dir, steps| {
                    let old_first = dir.join(name).exists() && !dir.join(old(name)).exists();
                    assert!(!old_first, "the copy went before the damaged file");
                    if file.read(dir).is_err() {
                        let damage = damage(saves, folder, file);
                        assert!(damage.without().is_some(), "{name} after {steps} steps");
                        saves.open_without(folder, &damage).expect("again");
                    }
                    file.read(dir).expect("the world opens");
                    assert!(!dir.join(name).exists() && !dir.join(old(name)).exists());
                    let all: Vec<_> = everything(dir)
                        .into_iter()
                        .filter(|(kept, _)| kept.starts_with(name))
                        .collect();
                    assert_eq!(all.len(), if missing { 1 } else { 2 }, "{name}: {steps}");
                    assert!(all.iter().all(|(kept, _)| kept.contains(".damaged")));
                },
            );
        }
    }

    #[test]
    fn a_stop_while_a_world_is_emptied_never_looks_like_a_lost_file() {
        let steps = stop_at_every_step(
            world_with_copies,
            |_, _, dir| {
                write_chunks(dir, &ChunkStore::default()).expect("chunks");
                write_tiles(dir, &SavedTiles::default()).expect("tiles");
            },
            |_, _, dir, steps| {
                for name in [CHUNK_FILE, TILES_FILE] {
                    let lost = !dir.join(name).exists() && dir.join(old(name)).exists();
                    assert!(!lost, "{name} after {steps} steps");
                }
                read_chunks(dir).expect("the land");
                read_tiles(dir).expect("the chests");
            },
        );
        assert_eq!(steps, 4);
    }

    #[test]
    fn the_damaged_files_of_two_accidents_are_both_kept() {
        let (_guard, saves, folder, dir) = world_with_copies();
        for rubbish in ["first", "second", "third"] {
            fs::write(dir.join(PLAYER_FILE), rubbish).expect("damage");
            let damage = damage(&saves, &folder, WorldFile::Player);
            saves.use_older_copy(&folder, &damage).expect("restore");
            assert!(read_player(&dir).expect("player") == player_with(1));
        }
        assert_eq!(bytes(&dir, "player.json.damaged"), b"first");
        assert_eq!(bytes(&dir, "player.json.damaged-1"), b"second");
        assert_eq!(bytes(&dir, "player.json.damaged-2"), b"third");
    }

    #[test]
    fn a_copy_that_cannot_be_written_leaves_the_one_from_before() {
        let (_guard, _, _, dir) = world_with_copies();
        let before = bytes(&dir, "chunks.bin.old");
        fs::create_dir(dir.join("chunks.bin.old.tmp")).expect("block");
        copy_at_closing(&dir);
        assert!(bytes(&dir, "chunks.bin.old") == before);
        for name in [META_FILE, TILES_FILE, PLAYER_FILE] {
            assert!(bytes(&dir, &old(name)) == bytes(&dir, name), "{name}");
        }
        fs::remove_dir(dir.join("chunks.bin.old.tmp")).expect("unblock");
        copy_at_closing(&dir);
        assert!(bytes(&dir, "chunks.bin.old") == bytes(&dir, CHUNK_FILE));
    }

    #[test]
    fn a_damaged_file_never_becomes_the_copy_and_leaves_no_rubbish_behind() {
        let (_guard, _, _, dir) = world_with_copies();
        for name in FILES {
            let before = bytes(&dir, &old(name));
            fs::write(dir.join(name), b"rubbish").expect("damage");
            copy_at_closing(&dir);
            assert!(bytes(&dir, &old(name)) == before, "{name}");
            assert!(!dir.join(format!("{name}.old.tmp")).exists(), "{name}");
        }
    }

    #[test]
    fn a_world_that_opens_makes_only_the_copies_that_are_not_up_to_date() {
        let (_guard, _, _, dir) = world_with_copies();
        copy_at_closing(&dir);
        // Same length and same time, so it would stay if nothing is done.
        let path = dir.join(old(TILES_FILE));
        let time = fs::metadata(&path)
            .and_then(|data| data.modified())
            .expect("time");
        let marked = vec![b' '; bytes(&dir, TILES_FILE).len()];
        fs::write(&path, &marked).expect("mark");
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open");
        file.set_modified(time).expect("time");
        drop(file);
        fs::remove_file(dir.join(old(CHUNK_FILE))).expect("remove");
        write_player(&dir, &player_with(1)).expect("player");
        copy_at_opening(&dir);
        assert!(bytes(&dir, &old(TILES_FILE)) == marked);
        for name in [META_FILE, CHUNK_FILE, PLAYER_FILE] {
            assert!(bytes(&dir, &old(name)) == bytes(&dir, name), "{name}");
        }
    }

    #[test]
    fn only_damage_is_asked_about_and_only_a_copy_that_opens_is_offered() {
        let (_guard, saves, folder, dir) = world_with_copies();
        let newer = bytes(&dir, META_FILE);
        let newer =
            String::from_utf8(newer)
                .expect("text")
                .replacen("\"format\": 1", "\"format\": 2", 1);
        fs::write(dir.join(META_FILE), &newer).expect("write");
        let error = read_meta(&dir).expect_err("newer");
        assert!(matches!(error, SaveError::Newer { .. }));
        assert_eq!(saves.damage(&folder, &error), None);
        assert_eq!(saves.list()[0].damage, None);
        for error in [
            SaveError::Locked,
            SaveError::Unknown {
                what: CHUNKS,
                found: 0,
            },
            SaveError::io(PLAYER)(io::ErrorKind::PermissionDenied.into()),
        ] {
            assert_eq!(saves.damage(&folder, &error), None, "{error}");
        }

        fs::write(dir.join(META_FILE), b"rubbish").expect("write");
        assert!(saves.list()[0].damage.is_some());
        fs::write(dir.join(old(META_FILE)), newer).expect("write");
        let closed = damage(&saves, &folder, WorldFile::Meta);
        assert!(!closed.has_a_way_out());
        assert_eq!(
            closed.no_way_out(),
            "The world file is damaged: it cannot be read. Its older copy is from a newer Mako."
        );
        assert_eq!(saves.list()[0].damage, None);
    }

    #[test]
    fn a_missing_world_file_with_an_older_copy_can_come_back() {
        let (_guard, saves, folder, dir) = world_with_copies();
        fs::remove_file(dir.join(META_FILE)).expect("remove");
        let damage = saves.list().remove(0).damage.expect("a question");
        assert!(damage.without().is_none());
        saves.use_older_copy(&folder, &damage).expect("restore");
        assert_eq!(saves.open(&folder).expect("open").0.last_played, 1_000);
        assert!(!dir.join("world.json.damaged").exists());
    }

    #[test]
    fn only_a_missing_chunk_file_can_be_left_out() {
        let (_guard, saves, folder, dir) = world_with_copies();
        fs::write(dir.join(CHUNK_FILE), b"rubbish").expect("damage");
        let before = everything(&dir);
        let broken = damage(&saves, &folder, WorldFile::Chunks);
        assert!(broken.has_older_copy() && broken.without().is_none());
        assert!(saves.open_without(&folder, &broken).is_err());
        assert!(everything(&dir) == before);

        fs::remove_file(dir.join(CHUNK_FILE)).expect("remove");
        let missing = damage(&saves, &folder, WorldFile::Chunks);
        assert!(missing.has_older_copy() && missing.without().is_some());
        // Without this the world would be locked although it was only emptied.
        fs::write(dir.join(old(CHUNK_FILE)), b"rubbish").expect("damage");
        let missing = damage(&saves, &folder, WorldFile::Chunks);
        assert!(!missing.has_older_copy() && missing.without().is_some());
        saves.open_without(&folder, &missing).expect("leave out");
        assert!(saves.open(&folder).expect("open").1.is_empty());
    }

    #[test]
    fn a_file_that_opens_after_all_and_a_world_open_elsewhere_are_left_alone() {
        let (_guard, saves, folder, dir) = world_with_copies();
        let good = bytes(&dir, PLAYER_FILE);
        fs::write(dir.join(PLAYER_FILE), b"rubbish").expect("damage");
        let damage = damage(&saves, &folder, WorldFile::Player);
        let before = everything(&dir);
        let lock = saves.lock(&folder).expect("lock");
        let locked = saves.use_older_copy(&folder, &damage);
        assert!(matches!(locked, Err(SaveError::Locked)));
        let locked = saves.open_without(&folder, &damage);
        assert!(matches!(locked, Err(SaveError::Locked)));
        assert!(everything(&dir) == before);
        drop(lock);

        fs::write(dir.join(PLAYER_FILE), &good).expect("repair");
        let before = everything(&dir);
        saves.use_older_copy(&folder, &damage).expect("play");
        saves.open_without(&folder, &damage).expect("play");
        assert!(everything(&dir) == before);
    }

    #[test]
    fn a_copy_is_up_to_date_only_with_the_length_and_the_time_of_the_file() {
        let (_guard, _, _, dir) = world_with_copies();
        copy_at_closing(&dir);
        let (path, copy) = (dir.join(TILES_FILE), dir.join(old(TILES_FILE)));
        let time = fs::metadata(&path)
            .and_then(|data| data.modified())
            .expect("time");
        let set_time = |time| {
            let file = fs::OpenOptions::new()
                .write(true)
                .open(&copy)
                .expect("open");
            file.set_modified(time).expect("time");
        };
        assert!(older_copy::is_up_to_date(&path));
        set_time(time - std::time::Duration::from_secs(10));
        assert!(!older_copy::is_up_to_date(&path), "another time");
        fs::write(&copy, b"short").expect("write");
        set_time(time);
        assert!(!older_copy::is_up_to_date(&path), "another length");
    }

    #[test]
    fn a_visit_without_changes_to_the_land_does_not_touch_its_copy() {
        let (_guard, _, _, dir) = world_with_copies();
        copy_at_closing(&dir);
        fs::create_dir(dir.join("chunks.bin.old.tmp")).expect("a new copy would take this name");
        let copy = bytes(&dir, &old(CHUNK_FILE));
        write_player(&dir, &player_with(1)).expect("player");
        copy_at_closing(&dir);
        assert!(bytes(&dir, &old(CHUNK_FILE)) == copy);
        assert!(bytes(&dir, &old(PLAYER_FILE)) == bytes(&dir, PLAYER_FILE));
        assert!(dir.join("chunks.bin.old.tmp").exists());
    }

    #[test]
    fn a_damaged_player_or_tile_file_with_a_good_copy_cannot_be_left_out() {
        for (file, name) in [
            (WorldFile::Player, PLAYER_FILE),
            (WorldFile::Tiles, TILES_FILE),
        ] {
            let (_guard, saves, folder, dir) = world_with_copies();
            fs::write(dir.join(name), b"rubbish").expect("damage");
            let damage = damage(&saves, &folder, file);
            assert_eq!(damage.without(), None, "{name}");
            let before = everything(&dir);
            assert!(saves.open_without(&folder, &damage).is_err(), "{name}");
            assert!(everything(&dir) == before, "{name}");
        }
    }

    #[test]
    fn a_step_that_fails_on_the_way_back_leaves_everything_as_it_was() {
        let (_guard, saves, folder, dir) = world_with_copies();
        fs::write(dir.join(PLAYER_FILE), b"rubbish").expect("damage");
        let asked = damage(&saves, &folder, WorldFile::Player);
        let before = everything(&dir);
        let blocked = dir.join("player.json.tmp");
        fs::create_dir(&blocked).expect("block");
        assert!(saves.use_older_copy(&folder, &asked).is_err());
        fs::remove_dir(&blocked).expect("unblock");
        assert!(everything(&dir) == before, "the copy was not written");

        for renames in 0..2 {
            older_copy::fail_rename_after(renames);
            assert!(saves.use_older_copy(&folder, &asked).is_err());
            assert!(everything(&dir) == before, "rename {renames}");
        }

        let good = bytes(&dir, &old(PLAYER_FILE));
        fs::write(dir.join(old(PLAYER_FILE)), b"old rubbish").expect("damage");
        let before = everything(&dir);
        assert!(saves.use_older_copy(&folder, &asked).is_err());
        assert!(
            everything(&dir) == before,
            "the copy was damaged since the question"
        );
        let without = damage(&saves, &folder, WorldFile::Player);
        for renames in 0..2 {
            older_copy::fail_rename_after(renames);
            assert!(saves.open_without(&folder, &without).is_err());
            assert!(everything(&dir) == before, "left out, rename {renames}");
        }

        fs::write(dir.join(old(PLAYER_FILE)), good).expect("repair");
        saves.use_older_copy(&folder, &asked).expect("restore");
        assert!(read_player(&dir).expect("player") == player_with(1));
    }

    #[test]
    fn a_copy_that_may_be_good_is_never_put_aside() {
        for file in [WorldFile::Chunks, WorldFile::Tiles, WorldFile::Player] {
            let (_guard, saves, folder, dir) = world_with_copies();
            let (path, copy) = (file.path(&dir), dir.join(old(FILES[file as usize])));
            fs::remove_file(&path).expect("remove");
            let asked = damage(&saves, &folder, file);
            assert!(asked.without().is_some(), "{file:?}");
            // A folder cannot be read like a file, as if somebody held the copy.
            fs::remove_file(&copy).expect("remove");
            fs::create_dir(&copy).expect("hold");
            let closed = damage(&saves, &folder, file);
            assert!(!closed.has_a_way_out(), "{file:?}");
            assert!(saves.open_without(&folder, &asked).is_err(), "{file:?}");
            assert!(saves.use_older_copy(&folder, &asked).is_err(), "{file:?}");
            assert!(copy.is_dir() && !path.exists(), "{file:?}");
        }
    }

    #[test]
    fn what_the_player_emptied_stays_empty_when_its_copy_cannot_go() {
        let (_guard, saves, folder, dir) = world_with_copies();
        for name in [CHUNK_FILE, TILES_FILE] {
            // A folder cannot be removed like a file.
            fs::remove_file(dir.join(old(name))).expect("remove");
            fs::create_dir(dir.join(old(name))).expect("block");
        }
        write_chunks(&dir, &ChunkStore::default()).expect("chunks");
        write_tiles(&dir, &SavedTiles::default()).expect("tiles");
        assert!(saves.open(&folder).expect("open").1.is_empty());
        assert!(read_tiles(&dir).expect("tiles") == SavedTiles::default());
        for name in [CHUNK_FILE, TILES_FILE] {
            fs::remove_dir(dir.join(old(name))).expect("unblock");
        }
        write_chunks(&dir, &ChunkStore::default()).expect("chunks");
        write_tiles(&dir, &SavedTiles::default()).expect("tiles");
        assert!(!dir.join(CHUNK_FILE).exists() && !dir.join(TILES_FILE).exists());
    }

    #[test]
    fn impossible_numbers_are_left_out_and_the_rest_opens_again() {
        let dir = tempfile::tempdir().expect("temp dir");
        let at = |x| SavedDrop {
            position: [x, 64.0, 0.0],
            ..SavedDrop::default()
        };
        let cow = |health| SavedMob {
            kind: 92,
            health,
            ..SavedMob::default()
        };
        let player = PlayerData {
            selected: 4,
            spawn: Some([0.0, f64::NEG_INFINITY, 0.0]),
            drops: vec![at(1.0), at(f64::NAN), at(2.0)],
            mobs: Some(SavedMobs {
                mobs: vec![cow(f64::NAN), cow(10.0)],
                ..SavedMobs::default()
            }),
            experience: Some(SavedExperience {
                level: 30,
                bar: f64::INFINITY,
                ..SavedExperience::default()
            }),
            ..player_with(1)
        };
        write_player(dir.path(), &player).expect("write");
        let read = read_player(dir.path()).expect("the player opens");
        assert_eq!(read.inventory, player.inventory);
        assert_eq!((read.selected, read.spawn), (4, None));
        assert_eq!(read.drops, [at(1.0), at(2.0)]);
        assert_eq!(read.mobs.expect("mobs").mobs, [cow(10.0)]);
        let experience = read.experience.expect("experience");
        assert_eq!((experience.level, experience.bar), (30, 0.0));

        let furnace = |experience| SavedFurnace {
            burn_left: 7,
            experience,
            ..SavedFurnace::default()
        };
        let tiles = SavedTiles {
            furnaces: vec![furnace(f64::INFINITY), furnace(0.5)],
            ..tiles_with(1)
        };
        write_tiles(dir.path(), &tiles).expect("write");
        let read = read_tiles(dir.path()).expect("the chests open");
        assert_eq!(read.furnaces, [furnace(0.0), furnace(0.5)]);
        assert_eq!(read.chests, tiles.chests);
    }

    #[test]
    fn seventy_thousand_chunks_without_a_section_are_the_most() {
        let dir = tempfile::tempdir().expect("temp dir");
        let most = world_of(70_000, 0);
        write_chunks(dir.path(), &most).expect("write");
        assert!(read_chunks(dir.path()).expect("read") == most);
        let more = world_of(70_100, 0);
        assert!(write_chunks(dir.path(), &more).is_err());
        assert!(read_chunks(dir.path()).expect("read") == most);
        assert!(ChunkStore::decode(&more.encode()).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_another_program_holds_changes_nothing() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let hold = |path: PathBuf| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(path)
                .expect("hold")
        };
        let (_guard, saves, folder, dir) = world_with_copies();
        fs::write(dir.join(PLAYER_FILE), b"rubbish").expect("damage");
        let asked = damage(&saves, &folder, WorldFile::Player);
        let before = everything(&dir);
        let held = hold(dir.join(PLAYER_FILE));
        assert!(saves.use_older_copy(&folder, &asked).is_err());
        assert!(everything(&dir) == before);
        drop(held);

        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join(old(PLAYER_FILE)))
            .expect("hold");
        let closed = damage(&saves, &folder, WorldFile::Player);
        assert!(!closed.has_a_way_out(), "the copy may be good");
        assert_eq!(
            closed.no_way_out(),
            "The player file is damaged: it cannot be read. Another program uses its older copy."
        );
        drop(held);

        fs::remove_file(dir.join(CHUNK_FILE)).expect("remove");
        let missing = damage(&saves, &folder, WorldFile::Chunks);
        fs::write(dir.join(TILES_FILE), b"rubbish").expect("damage");
        fs::write(dir.join(old(TILES_FILE)), b"rubbish").expect("damage");
        let tiles = damage(&saves, &folder, WorldFile::Tiles);
        let before = everything(&dir);
        for (name, asked) in [(CHUNK_FILE, &missing), (TILES_FILE, &tiles)] {
            let held = hold(dir.join(old(name)));
            assert!(saves.open_without(&folder, asked).is_err(), "{name}");
            assert!(everything(&dir) == before, "{name}");
            drop(held);
            saves.open_without(&folder, asked).expect("leave out");
            fs::remove_file(dir.join(format!("{name}.damaged"))).expect("remove");
            let _ = fs::remove_file(dir.join(format!("{name}.damaged-1")));
            for (file, bytes) in &before {
                fs::write(dir.join(file), bytes).expect("as before");
            }
        }

        copy_at_closing(&dir);
        saves.use_older_copy(&folder, &asked).expect("restore");
        write_player(&dir, &player_with(2)).expect("player");
        let held = hold(dir.join(old(PLAYER_FILE)));
        copy_at_closing(&dir);
        assert!(bytes(&dir, &old(PLAYER_FILE)) != bytes(&dir, PLAYER_FILE));
        drop(held);
        assert!(read_player(&dir).expect("player") == player_with(2));
        assert!(!dir.join("player.json.old.tmp").exists());
        copy_at_closing(&dir);
        assert!(bytes(&dir, &old(PLAYER_FILE)) == bytes(&dir, PLAYER_FILE));
    }

    #[test]
    fn the_question_says_what_is_damaged_and_what_gets_lost() {
        let (_guard, saves, folder, dir) = world_with_copies();
        let date = |_| "2027-01-01 14:03".to_string();
        fs::write(dir.join(PLAYER_FILE), b"rubbish").expect("damage");
        assert_eq!(
            damage(&saves, &folder, WorldFile::Player).lines(date),
            [
                "The player file is damaged: it cannot be read.",
                "Mako kept an older copy of it from 2027-01-01 14:03.",
                "Your items, experience, bed and animals go back to that time.",
                "The damaged file stays in the world's folder.",
            ]
        );
        fs::remove_file(dir.join(CHUNK_FILE)).expect("remove");
        let missing = damage(&saves, &folder, WorldFile::Chunks);
        assert_eq!(
            missing.lines(date),
            [
                "The chunk file is damaged: it is missing.",
                "Mako kept an older copy of it from 2027-01-01 14:03.",
                "All changes to the land go back to that time.",
            ]
        );
        assert_eq!(
            missing.without(),
            Some("All changes to the land would be gone.")
        );
        fs::write(dir.join(TILES_FILE), b"rubbish").expect("damage");
        for name in FILES {
            let _ = fs::remove_file(dir.join(old(name)));
        }
        assert_eq!(
            damage(&saves, &folder, WorldFile::Player).lines(date),
            [
                "The player file is damaged: it cannot be read.",
                "There is no older copy.",
                "Your items, experience, bed and all animals would be gone.",
                "The damaged file stays in the world's folder.",
            ]
        );
        assert_eq!(
            damage(&saves, &folder, WorldFile::Tiles).lines(date)[2],
            "All chests, furnaces, signs, the ender chest and command blocks would be empty."
        );
        fs::write(dir.join(CHUNK_FILE), b"rubbish").expect("damage");
        assert_eq!(
            damage(&saves, &folder, WorldFile::Chunks).no_way_out(),
            "The chunk file is damaged: it is not a world chunk file. There is no older copy."
        );
    }
}
