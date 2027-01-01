use rustc_hash::FxHashMap;

use crate::{BlockState, ColumnPos, SECTION_SIZE, Section, SectionPos, SkullOwner};

pub const CHEST: u16 = 54;
pub const TRAPPED_CHEST: u16 = 146;
pub const ENDER_CHEST: u16 = 130;
pub const STANDING_SIGN: u16 = 63;
pub const WALL_SIGN: u16 = 68;
pub const SKULL: u16 = 144;
pub const STANDING_BANNER: u16 = 176;
pub const WALL_BANNER: u16 = 177;
pub const BEACON: u16 = 138;
pub const MOB_SPAWNER: u16 = 52;
pub const ENCHANTING_TABLE: u16 = 116;
pub const END_PORTAL: u16 = 119;
pub const FLOWER_POT: u16 = 140;
pub const COMMAND_BLOCK: u16 = 137;

pub const LID_STEP: f32 = 0.1;
pub const MAX_PATTERNS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TileKind {
    Chest,
    TrappedChest,
    EnderChest,
    Sign,
    Skull,
    Banner,
    Beacon,
    Spawner,
    EnchantingTable,
    EndPortal,
    FlowerPot,
    CommandBlock,
}

pub const fn kind_of(id: u16) -> Option<TileKind> {
    Some(match id {
        CHEST => TileKind::Chest,
        TRAPPED_CHEST => TileKind::TrappedChest,
        ENDER_CHEST => TileKind::EnderChest,
        STANDING_SIGN | WALL_SIGN => TileKind::Sign,
        SKULL => TileKind::Skull,
        STANDING_BANNER | WALL_BANNER => TileKind::Banner,
        BEACON => TileKind::Beacon,
        MOB_SPAWNER => TileKind::Spawner,
        ENCHANTING_TABLE => TileKind::EnchantingTable,
        END_PORTAL => TileKind::EndPortal,
        FLOWER_POT => TileKind::FlowerPot,
        COMMAND_BLOCK => TileKind::CommandBlock,
        _ => return None,
    })
}

pub const fn has_lid(kind: TileKind) -> bool {
    matches!(
        kind,
        TileKind::Chest | TileKind::TrappedChest | TileKind::EnderChest
    )
}

/// Nothing of a command block's data is drawn. A clock of command blocks changes it every tick,
/// which must not make the renderer collect all tiles again.
const fn drawn(kind: TileKind) -> bool {
    !matches!(kind, TileKind::CommandBlock)
}

/// The command in a block or a minecart as the server describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCommand {
    pub command: String,
    /// The JSON text of what it answered last; empty when there is none.
    pub output: String,
    pub track_output: bool,
}

impl Default for StoredCommand {
    fn default() -> Self {
        Self {
            command: String::new(),
            output: String::new(),
            track_output: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum TileData {
    #[default]
    None,
    Sign {
        lines: [String; 4],
    },
    Skull {
        kind: u8,
        rotation: u8,
        owner: Option<SkullOwner>,
    },
    Banner {
        base: u8,
        patterns: Vec<(String, u8)>,
    },
    Beacon {
        levels: i32,
    },
    Spawner {
        mob: String,
    },
    FlowerPot {
        contents: u8,
    },
    Command(StoredCommand),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub kind: TileKind,
    pub block: BlockState,
    pub data: TileData,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Lid {
    pub users: u8,
    pub angle: f32,
    pub previous: f32,
}

impl Lid {
    pub fn step(&mut self) {
        self.previous = self.angle;
        let opening = self.users > 0;
        if (opening && self.angle < 1.0) || (!opening && self.angle > 0.0) {
            let delta = if opening { LID_STEP } else { -LID_STEP };
            self.angle = (self.angle + delta).clamp(0.0, 1.0);
        }
    }

    pub fn at_rest(&self) -> bool {
        self.users == 0 && self.angle == 0.0 && self.previous == 0.0
    }

    pub fn smoothed(&self, partial: f32) -> f32 {
        self.previous + (self.angle - self.previous) * partial
    }
}

pub fn lid_rotation(smoothed: f32) -> f32 {
    let open = 1.0 - smoothed;
    (1.0 - open * open * open) * std::f32::consts::FRAC_PI_2
}

pub const MAX_PENDING_SOUNDS: usize = 64;
const CLOSE_POINT: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChestSound {
    pub at: [f64; 3],
    pub opened: bool,
}

fn sound_origin(tiles: &FxHashMap<[i32; 3], Tile>, at: [i32; 3]) -> Option<[f64; 3]> {
    let block = tiles.get(&at)?.block.id();
    let mut centre = [
        f64::from(at[0]) + 0.5,
        f64::from(at[1]) + 0.5,
        f64::from(at[2]) + 0.5,
    ];
    if block == ENDER_CHEST {
        return Some(centre);
    }
    let same = |dx: i32, dz: i32| {
        tiles
            .get(&[at[0] + dx, at[1], at[2] + dz])
            .is_some_and(|tile| tile.block.id() == block)
    };
    if same(-1, 0) || same(0, -1) {
        return None;
    }
    if same(1, 0) {
        centre[0] += 0.5;
    }
    if same(0, 1) {
        centre[2] += 0.5;
    }
    Some(centre)
}

#[derive(Debug, Default)]
pub struct Tiles {
    tiles: FxHashMap<[i32; 3], Tile>,
    lids: FxHashMap<[i32; 3], Lid>,
    by_column: FxHashMap<ColumnPos, Vec<[i32; 3]>>,
    sounds: Vec<ChestSound>,
    version: u64,
}

const fn tile_column(at: [i32; 3]) -> ColumnPos {
    ColumnPos {
        x: at[0] >> 4,
        z: at[2] >> 4,
    }
}

impl Tiles {
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Light changed in this section. The mesh of the tiles holds the light they stand in, so
    /// those there have to be built again.
    pub(crate) fn light_changed(&mut self, column: ColumnPos, section_y: i32) {
        let here = |at: &[i32; 3]| at[1] >> 4 == section_y;
        if self
            .by_column
            .get(&column)
            .is_some_and(|places| places.iter().any(here))
        {
            self.version += 1;
        }
    }

    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    pub fn get(&self, at: [i32; 3]) -> Option<&Tile> {
        self.tiles.get(&at)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&[i32; 3], &Tile)> {
        self.tiles.iter()
    }

    pub fn flower_pots(&self) -> impl Iterator<Item = ([i32; 3], u8)> + '_ {
        self.tiles.iter().filter_map(|(at, tile)| match tile.data {
            TileData::FlowerPot { contents } if tile.kind == TileKind::FlowerPot => {
                Some((*at, contents))
            }
            _ => None,
        })
    }

    /// The flower pots of one section. Looks only at the tiles of that column, where
    /// `flower_pots` walks every tile of the world.
    pub fn flower_pots_in(&self, section: SectionPos) -> impl Iterator<Item = ([i32; 3], u8)> + '_ {
        self.by_column
            .get(&ColumnPos {
                x: section.x,
                z: section.z,
            })
            .into_iter()
            .flatten()
            .filter(move |at| at[1] >> 4 == section.y)
            .filter_map(move |at| {
                let tile = self.tiles.get(at)?;
                match tile.data {
                    TileData::FlowerPot { contents } if tile.kind == TileKind::FlowerPot => {
                        Some((*at, contents))
                    }
                    _ => None,
                }
            })
    }

    pub fn lid(&self, at: [i32; 3]) -> Option<&Lid> {
        self.lids.get(&at)
    }

    pub fn animating(&self) -> impl Iterator<Item = (&[i32; 3], &Lid)> {
        self.lids.iter().filter(|(_, lid)| !lid.at_rest())
    }

    pub fn animating_count(&self) -> usize {
        self.lids.values().filter(|lid| !lid.at_rest()).count()
    }

    pub fn set_block(&mut self, at: [i32; 3], state: BlockState) -> bool {
        match kind_of(state.id()) {
            Some(kind) => {
                let keep = self
                    .tiles
                    .get(&at)
                    .filter(|tile| tile.kind == kind && tile.block.id() == state.id());
                let data = keep.map(|tile| tile.data.clone()).unwrap_or_default();
                let tile = Tile {
                    kind,
                    block: state,
                    data,
                };
                if self.tiles.get(&at) == Some(&tile) {
                    return false;
                }
                let before = self.tiles.insert(at, tile).map(|tile| tile.kind);
                if before.is_none() {
                    self.by_column.entry(tile_column(at)).or_default().push(at);
                }
                if !has_lid(kind) {
                    self.lids.remove(&at);
                }
                self.changed(kind);
                if let Some(before) = before.filter(|before| *before != kind) {
                    self.changed(before);
                }
                true
            }
            None => self.remove(at),
        }
    }

    pub fn remove(&mut self, at: [i32; 3]) -> bool {
        self.lids.remove(&at);
        let removed = self.tiles.remove(&at);
        if let Some(tile) = &removed {
            let col = tile_column(at);
            if let Some(positions) = self.by_column.get_mut(&col) {
                if let Some(idx) = positions.iter().position(|&p| p == at) {
                    positions.swap_remove(idx);
                }
                if positions.is_empty() {
                    self.by_column.remove(&col);
                }
            }
            self.changed(tile.kind);
        }
        removed.is_some()
    }

    fn changed(&mut self, kind: TileKind) {
        if drawn(kind) {
            self.version += 1;
        }
    }

    pub fn set_data(&mut self, at: [i32; 3], data: TileData) -> bool {
        match self.tiles.get_mut(&at) {
            Some(tile) if tile.data != data => {
                tile.data = data;
                let kind = tile.kind;
                self.changed(kind);
                true
            }
            _ => false,
        }
    }

    pub fn open_lid(&mut self, at: [i32; 3], users: u8) -> bool {
        match self.tiles.get(&at) {
            Some(tile) if has_lid(tile.kind) => {
                if users == 0 && !self.lids.contains_key(&at) {
                    return true;
                }
                let lid = self.lids.entry(at).or_default();
                let was_resting = lid.at_rest();
                lid.users = users;
                if was_resting != lid.at_rest() {
                    self.version += 1;
                }
                true
            }
            _ => false,
        }
    }

    pub fn drain_sounds(&mut self) -> std::vec::Drain<'_, ChestSound> {
        self.sounds.drain(..)
    }

    pub fn tick(&mut self) {
        let before = self.lids.len();
        let tiles = &self.tiles;
        let sounds = &mut self.sounds;
        self.lids.retain(|&at, lid| {
            let starting = lid.users > 0 && lid.angle == 0.0;
            let was = lid.angle;
            lid.step();
            let closing = lid.angle < CLOSE_POINT && was >= CLOSE_POINT;
            if (starting || closing)
                && sounds.len() < MAX_PENDING_SOUNDS
                && let Some(origin) = sound_origin(tiles, at)
            {
                sounds.push(ChestSound {
                    at: origin,
                    opened: starting,
                });
            }
            !lid.at_rest()
        });
        if self.lids.len() != before {
            self.version += 1;
        }
    }

    pub fn add_section(
        &mut self,
        section_x: i32,
        section_y: i32,
        section_z: i32,
        section: &Section,
    ) {
        if section.is_empty() || !section.may_contain(|state| kind_of(state.id()).is_some()) {
            return;
        }
        let base = [
            section_x * SECTION_SIZE as i32,
            section_y * SECTION_SIZE as i32,
            section_z * SECTION_SIZE as i32,
        ];
        for (index, state) in section.states().enumerate() {
            if kind_of(state.id()).is_none() {
                continue;
            }
            let at = [
                base[0] + (index & 15) as i32,
                base[1] + (index >> 8) as i32,
                base[2] + ((index >> 4) & 15) as i32,
            ];
            self.set_block(at, state);
        }
    }

    pub fn remove_column(&mut self, pos: ColumnPos) {
        let Some(positions) = self.by_column.remove(&pos) else {
            return;
        };
        let mut any = false;
        for at in positions {
            any |= self.tiles.remove(&at).is_some_and(|tile| drawn(tile.kind));
            self.lids.remove(&at);
        }
        if any {
            self.version += 1;
        }
    }

    pub fn column_data(&self, pos: ColumnPos) -> Vec<([i32; 3], u16, TileData)> {
        let Some(positions) = self.by_column.get(&pos) else {
            return Vec::new();
        };
        positions
            .iter()
            .filter_map(|at| {
                let tile = self.tiles.get(at)?;
                (tile.data != TileData::None).then(|| (*at, tile.block.id(), tile.data.clone()))
            })
            .collect()
    }

    pub fn restore_data(&mut self, kept: Vec<([i32; 3], u16, TileData)>) {
        for (at, id, data) in kept {
            if self
                .tiles
                .get(&at)
                .is_some_and(|tile| tile.block.id() == id)
            {
                self.set_data(at, data);
            }
        }
    }

    pub fn clear(&mut self) {
        if !self.tiles.is_empty() {
            self.version += 1;
        }
        self.tiles.clear();
        self.lids.clear();
        self.by_column.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: [i32; 3] = [4, 65, -9];

    #[test]
    fn tile_blocks_are_indexed_and_removed() {
        let mut tiles = Tiles::default();
        assert!(tiles.set_block(AT, BlockState::new(CHEST, 2)));
        assert_eq!(tiles.get(AT).map(|t| t.kind), Some(TileKind::Chest));
        assert!(!tiles.set_block(AT, BlockState::new(CHEST, 2)));
        assert!(tiles.set_block(AT, BlockState::new(CHEST, 3)));
        assert!(tiles.set_block(AT, BlockState::new(1, 0)));
        assert!(tiles.get(AT).is_none());
        assert!(!tiles.set_block(AT, BlockState::AIR));
    }

    #[test]
    fn data_survives_orientation_changes_but_not_other_blocks() {
        let mut tiles = Tiles::default();
        tiles.set_block(AT, BlockState::new(STANDING_SIGN, 4));
        let lines = ["a".to_string(), String::new(), String::new(), String::new()];
        assert!(tiles.set_data(
            AT,
            TileData::Sign {
                lines: lines.clone()
            }
        ));
        assert!(!tiles.set_data(
            AT,
            TileData::Sign {
                lines: lines.clone()
            }
        ));
        tiles.set_block(AT, BlockState::new(STANDING_SIGN, 5));
        assert_eq!(
            tiles.get(AT).map(|t| &t.data),
            Some(&TileData::Sign { lines })
        );
        tiles.set_block(AT, BlockState::new(WALL_SIGN, 2));
        assert_eq!(tiles.get(AT).map(|t| &t.data), Some(&TileData::None));
    }

    #[test]
    fn a_command_block_keeps_its_command_without_a_new_version() {
        let mut tiles = Tiles::default();
        let start = tiles.version();
        let data = TileData::Command(StoredCommand {
            command: "say hi".into(),
            ..StoredCommand::default()
        });
        assert!(tiles.set_block(AT, BlockState::new(COMMAND_BLOCK, 0)));
        assert!(tiles.set_data(AT, data.clone()));
        assert!(tiles.set_block(AT, BlockState::new(COMMAND_BLOCK, 1)));
        assert_eq!(tiles.get(AT).map(|t| &t.data), Some(&data));
        assert_eq!(tiles.version(), start);
        tiles.set_block(AT, BlockState::new(ENDER_CHEST, 2));
        let chest = tiles.version();
        assert_ne!(chest, start);
        tiles.set_block(AT, BlockState::new(COMMAND_BLOCK, 0));
        assert_ne!(tiles.version(), chest);
        assert_eq!(tiles.get(AT).map(|t| &t.data), Some(&TileData::None));
        assert!(tiles.remove(AT));
    }

    #[test]
    fn version_changes_only_with_content() {
        let mut tiles = Tiles::default();
        let start = tiles.version();
        tiles.set_block(AT, BlockState::new(ENDER_CHEST, 2));
        let built = tiles.version();
        assert_ne!(start, built);
        tiles.set_block(AT, BlockState::new(ENDER_CHEST, 2));
        assert_eq!(tiles.version(), built);
        tiles.open_lid(AT, 1);
        let opened = tiles.version();
        assert_ne!(opened, built);
        tiles.tick();
        tiles.tick();
        assert_eq!(tiles.version(), opened);
        tiles.open_lid(AT, 0);
        for _ in 0..12 {
            tiles.tick();
        }
        assert_ne!(tiles.version(), opened);
    }

    #[test]
    fn lid_opens_in_ten_ticks_and_closes_again() {
        let mut tiles = Tiles::default();
        tiles.set_block(AT, BlockState::new(CHEST, 2));
        assert!(tiles.open_lid(AT, 1));
        for _ in 0..4 {
            tiles.tick();
        }
        let lid = *tiles.lid(AT).unwrap();
        assert!((lid.angle - 0.4).abs() < 1e-6);
        assert!((lid.previous - 0.3).abs() < 1e-6);
        for _ in 0..20 {
            tiles.tick();
        }
        assert_eq!(tiles.lid(AT).unwrap().angle, 1.0);
        tiles.open_lid(AT, 0);
        for _ in 0..12 {
            tiles.tick();
        }
        assert!(tiles.lid(AT).is_none());
        assert_eq!(tiles.animating_count(), 0);
    }

    #[test]
    fn the_lid_sounds_play_at_the_start_and_at_the_halfway_point() {
        let mut tiles = Tiles::default();
        tiles.set_block(AT, BlockState::new(CHEST, 2));
        tiles.open_lid(AT, 1);
        tiles.tick();
        let opened: Vec<_> = tiles.drain_sounds().collect();
        assert_eq!(opened.len(), 1);
        assert!(opened[0].opened);
        assert_eq!(opened[0].at, [4.5, 65.5, -8.5]);
        for _ in 0..15 {
            tiles.tick();
        }
        assert_eq!(tiles.drain_sounds().count(), 0);
        tiles.open_lid(AT, 0);
        let mut closes = Vec::new();
        while tiles.animating_count() > 0 {
            tiles.tick();
            closes.extend(tiles.drain_sounds());
        }
        assert_eq!(closes.len(), 1);
        assert!(!closes[0].opened);
    }

    #[test]
    fn closing_sound_follows_the_lid_angle_not_the_packet() {
        let mut tiles = Tiles::default();
        tiles.set_block(AT, BlockState::new(CHEST, 2));
        tiles.open_lid(AT, 1);
        for _ in 0..4 {
            tiles.tick();
        }
        tiles.drain_sounds().for_each(drop);
        tiles.open_lid(AT, 0);
        tiles.tick();
        assert_eq!(tiles.drain_sounds().count(), 0);
        tiles.open_lid(AT, 1);
        for _ in 0..6 {
            tiles.tick();
        }
        assert_eq!(tiles.drain_sounds().count(), 0);
    }

    #[test]
    fn a_double_chest_makes_one_sound_between_its_halves() {
        let mut tiles = Tiles::default();
        let other = [AT[0] + 1, AT[1], AT[2]];
        tiles.set_block(AT, BlockState::new(CHEST, 2));
        tiles.set_block(other, BlockState::new(CHEST, 2));
        tiles.open_lid(AT, 1);
        tiles.open_lid(other, 1);
        tiles.tick();
        let sounds: Vec<_> = tiles.drain_sounds().collect();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].at, [5.0, 65.5, -8.5]);
    }

    #[test]
    fn ender_chests_always_sound_at_their_own_centre() {
        let mut tiles = Tiles::default();
        let other = [AT[0] + 1, AT[1], AT[2]];
        tiles.set_block(AT, BlockState::new(ENDER_CHEST, 2));
        tiles.set_block(other, BlockState::new(ENDER_CHEST, 2));
        tiles.open_lid(AT, 1);
        tiles.open_lid(other, 1);
        tiles.tick();
        assert_eq!(tiles.drain_sounds().count(), 2);
    }

    #[test]
    fn only_containers_get_lids() {
        let mut tiles = Tiles::default();
        tiles.set_block(AT, BlockState::new(STANDING_SIGN, 0));
        assert!(!tiles.open_lid(AT, 1));
        assert!(!tiles.open_lid([0, 0, 0], 1));
    }

    #[test]
    fn lid_rotation_is_smoothed_like_the_chest_model() {
        assert_eq!(lid_rotation(0.0), 0.0);
        assert!((lid_rotation(1.0) - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!(lid_rotation(0.5) > 0.5 * std::f32::consts::FRAC_PI_2);
        let lid = Lid {
            users: 1,
            angle: 0.5,
            previous: 0.3,
        };
        assert!((lid.smoothed(0.5) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn sections_and_columns_are_scanned() {
        let mut section = Section::empty();
        section.set(1, 2, 3, BlockState::new(CHEST, 2));
        section.set(0, 0, 0, BlockState::new(1, 0));
        let mut tiles = Tiles::default();
        tiles.add_section(-1, 4, 2, &section);
        assert_eq!(tiles.len(), 1);
        assert!(tiles.get([-16 + 1, 64 + 2, 32 + 3]).is_some());
        tiles.add_section(5, 0, 5, &Section::empty());
        assert_eq!(tiles.len(), 1);
        tiles.remove_column(ColumnPos { x: 0, z: 0 });
        assert_eq!(tiles.len(), 1);
        tiles.remove_column(ColumnPos { x: -1, z: 2 });
        assert!(tiles.is_empty());
    }

    #[test]
    fn flower_pots_of_a_section_are_the_ones_inside_it() {
        let mut tiles = Tiles::default();
        let pots = [
            [17, 64, -3],
            [18, 79, -16],
            [17, 80, -3],
            [16, 63, -3],
            [15, 64, -3],
        ];
        for (contents, at) in pots.into_iter().enumerate() {
            tiles.set_block(at, BlockState::new(FLOWER_POT, 0));
            tiles.set_data(
                at,
                TileData::FlowerPot {
                    contents: contents as u8,
                },
            );
        }
        tiles.set_block([19, 65, -3], BlockState::new(CHEST, 2));
        let section = SectionPos { x: 1, y: 4, z: -1 };
        let mut found: Vec<_> = tiles.flower_pots_in(section).collect();
        found.sort_unstable();
        assert_eq!(found, [(pots[0], 0), (pots[1], 1)]);
        assert_eq!(tiles.flower_pots().count(), pots.len());
    }

    #[test]
    fn column_index_stays_consistent_across_updates_and_clear() {
        let mut tiles = Tiles::default();
        let a = [17, 64, -3];
        let b = [18, 64, -3];
        let c = [-1, 64, 0];
        tiles.set_block(a, BlockState::new(STANDING_SIGN, 0));
        tiles.set_block(b, BlockState::new(CHEST, 2));
        tiles.set_block(c, BlockState::new(STANDING_SIGN, 1));
        let lines = [
            "hi".to_string(),
            String::new(),
            String::new(),
            String::new(),
        ];
        assert!(tiles.set_data(
            a,
            TileData::Sign {
                lines: lines.clone()
            }
        ));
        let col = ColumnPos { x: 1, z: -1 };
        let data = tiles.column_data(col);
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].0, a);

        tiles.set_block(b, BlockState::AIR);
        assert_eq!(tiles.len(), 2);
        assert!(tiles.set_block(a, BlockState::new(STANDING_SIGN, 2)));
        assert_eq!(tiles.column_data(col).len(), 1);

        tiles.remove_column(col);
        assert_eq!(tiles.len(), 1);
        assert!(tiles.column_data(col).is_empty());
        assert!(tiles.get(c).is_some());

        tiles.clear();
        assert!(tiles.is_empty());
        assert!(tiles.column_data(ColumnPos { x: -1, z: 0 }).is_empty());
    }
}
