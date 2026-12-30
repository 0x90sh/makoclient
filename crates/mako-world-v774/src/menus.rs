//! Menu types of the `minecraft:menu` registry and their slot layouts, as the
//! protocol documents them (minecraft-data `pc/1.21.11`, the Minecraft Wiki
//! inventory page): which menu slots belong to the block and where the
//! player's 36 storage slots start.

use std::ops::Range;

use crate::worn::WornOn;

/// Player storage slots in every menu that shows the inventory: 27 main, 9 hotbar.
pub const PLAYER_STORAGE_SLOTS: usize = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuKind {
    /// `generic_9x1` to `generic_9x6`: chests, barrels, ender chests, minecarts.
    Generic {
        rows: u8,
    },
    /// `generic_3x3`: dispenser and dropper.
    Generic3x3,
    Crafter,
    Anvil,
    Beacon,
    BlastFurnace,
    BrewingStand,
    Crafting,
    Enchantment,
    Furnace,
    Grindstone,
    Hopper,
    Lectern,
    Loom,
    Merchant,
    ShulkerBox,
    Smithing,
    Smoker,
    CartographyTable,
    Stonecutter,
    /// The window of a horse, a donkey, a llama and the like, which Open Horse Screen opens and which
    /// has no number in the registry: the saddle, what its body wears, `columns` columns of three
    /// slots in its chest. A mob without one of the first two keeps the slot, but does not show it.
    Mount {
        /// The mob's entity type.
        mob: &'static str,
        columns: u8,
        saddle: bool,
        body: Option<MountBody>,
    },
}

/// What a mount wears on its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MountBody {
    HorseArmor,
    Carpet,
    NautilusArmor,
}

/// The mobs with a window of their own (oracle run 52211941181): whether it shows the saddle slot, and
/// what the slot for the body shows.
const MOUNTS: [(&str, bool, Option<MountBody>); 11] = [
    ("minecraft:horse", true, Some(MountBody::HorseArmor)),
    ("minecraft:zombie_horse", true, Some(MountBody::HorseArmor)),
    ("minecraft:nautilus", true, Some(MountBody::NautilusArmor)),
    (
        "minecraft:zombie_nautilus",
        true,
        Some(MountBody::NautilusArmor),
    ),
    ("minecraft:donkey", true, None),
    ("minecraft:mule", true, None),
    ("minecraft:camel", true, None),
    ("minecraft:camel_husk", true, None),
    ("minecraft:skeleton_horse", true, None),
    ("minecraft:llama", false, Some(MountBody::Carpet)),
    ("minecraft:trader_llama", false, Some(MountBody::Carpet)),
];

/// The slots of a mount's window that are not its chest's.
pub const MOUNT_SLOTS: usize = 2;
pub(crate) const MOUNT_WEARS: [WornOn; MOUNT_SLOTS] = [WornOn::Saddle, WornOn::Body];
const MOUNT_ROWS: usize = 3;
/// More columns than the window has room for; the game's own mobs have at most 5.
const MAX_MOUNT_COLUMNS: i32 = 5;

/// Whether the inventory key asks the server for the inventory of the vehicle `name` instead of
/// opening the player's own (oracle run 52211941181).
pub fn vehicle_has_inventory(name: &str) -> bool {
    mount_menu(name, 0).is_some() || name.ends_with("_chest_boat") || name.ends_with("_chest_raft")
}

/// The window of the mob `name`, `None` for one that has none (oracle run 52211941181).
pub fn mount_menu(name: &str, columns: i32) -> Option<MenuKind> {
    let short = name.trim_start_matches("minecraft:");
    let (mob, saddle, body) = MOUNTS
        .into_iter()
        .find(|(mob, ..)| mob.trim_start_matches("minecraft:") == short)?;
    Some(MenuKind::Mount {
        mob,
        columns: columns.clamp(0, MAX_MOUNT_COLUMNS) as u8,
        saddle,
        body,
    })
}

impl MenuKind {
    pub fn from_id(id: i32) -> Option<Self> {
        Some(match id {
            0..=5 => Self::Generic { rows: id as u8 + 1 },
            6 => Self::Generic3x3,
            7 => Self::Crafter,
            8 => Self::Anvil,
            9 => Self::Beacon,
            10 => Self::BlastFurnace,
            11 => Self::BrewingStand,
            12 => Self::Crafting,
            13 => Self::Enchantment,
            14 => Self::Furnace,
            15 => Self::Grindstone,
            16 => Self::Hopper,
            17 => Self::Lectern,
            18 => Self::Loom,
            19 => Self::Merchant,
            20 => Self::ShulkerBox,
            21 => Self::Smithing,
            22 => Self::Smoker,
            23 => Self::CartographyTable,
            24 => Self::Stonecutter,
            _ => return None,
        })
    }

    pub fn id(self) -> i32 {
        match self {
            Self::Generic { rows } => i32::from(rows.clamp(1, 6)) - 1,
            Self::Generic3x3 => 6,
            Self::Crafter => 7,
            Self::Anvil => 8,
            Self::Beacon => 9,
            Self::BlastFurnace => 10,
            Self::BrewingStand => 11,
            Self::Crafting => 12,
            Self::Enchantment => 13,
            Self::Furnace => 14,
            Self::Grindstone => 15,
            Self::Hopper => 16,
            Self::Lectern => 17,
            Self::Loom => 18,
            Self::Merchant => 19,
            Self::ShulkerBox => 20,
            Self::Smithing => 21,
            Self::Smoker => 22,
            Self::CartographyTable => 23,
            Self::Stonecutter => 24,
            Self::Mount { .. } => -1,
        }
    }

    /// Menu slots that belong to the block, before the player's storage.
    pub fn container_slots(self) -> usize {
        match self {
            Self::Generic { rows } => usize::from(rows) * 9,
            Self::Generic3x3 | Self::Crafter => 9,
            Self::Anvil
            | Self::BlastFurnace
            | Self::Furnace
            | Self::Smoker
            | Self::Grindstone
            | Self::Merchant
            | Self::CartographyTable => 3,
            Self::Beacon | Self::Lectern => 1,
            Self::BrewingStand | Self::Hopper => 5,
            Self::Crafting => 10,
            Self::Enchantment | Self::Stonecutter => 2,
            Self::Loom | Self::Smithing => 4,
            Self::ShulkerBox => 27,
            Self::Mount { columns, .. } => MOUNT_SLOTS + usize::from(columns) * MOUNT_ROWS,
        }
    }

    /// The menu slots that mirror the player's main inventory and hotbar.
    pub fn player_storage(self) -> Option<Range<usize>> {
        if self == Self::Lectern {
            return None;
        }
        let start = self.container_slots();
        Some(start..start + PLAYER_STORAGE_SLOTS)
    }

    /// Every slot of the menu. The crafter puts its result after the player's storage.
    pub fn total_slots(self) -> usize {
        match self {
            Self::Lectern => 1,
            Self::Crafter => 9 + PLAYER_STORAGE_SLOTS + 1,
            _ => self.container_slots() + PLAYER_STORAGE_SLOTS,
        }
    }

    /// Whether a slot takes no more of a stack that arrives than the item allows. The grid of a
    /// crafting table, results that are only shown and the player's own slots take any count
    /// (`1.21.11-big-stacks`, oracle run 52201020815). The loom keeps its banner like an input
    /// (`1.21.11-menu-clicks`, `05_loom`), and what a mount wears any count
    /// (`1.21.11-mount-clicks`, `20_big_donkey` and `21_horse_curse`).
    pub fn cuts_stacks(self, slot: usize) -> bool {
        let shown = match self {
            Self::Crafting => return false,
            Self::Mount { .. } if slot < MOUNT_SLOTS => return false,
            Self::Furnace | Self::BlastFurnace | Self::Smoker | Self::Loom => None,
            _ => self.result_slot(),
        };
        slot < self.container_slots() && shown != Some(slot)
    }

    pub fn result_slot(self) -> Option<usize> {
        match self {
            Self::Crafter => Some(9 + PLAYER_STORAGE_SLOTS),
            Self::Crafting => Some(0),
            Self::Anvil
            | Self::BlastFurnace
            | Self::Furnace
            | Self::Smoker
            | Self::Grindstone
            | Self::Merchant
            | Self::CartographyTable => Some(2),
            Self::Loom | Self::Smithing => Some(3),
            Self::Stonecutter => Some(1),
            _ => None,
        }
    }

    /// Plain storage: every block slot takes any item (the shulker box only
    /// refuses shulker boxes), so clicks on them can be predicted.
    pub fn is_storage(self) -> bool {
        matches!(
            self,
            Self::Generic { .. } | Self::Generic3x3 | Self::Hopper | Self::ShulkerBox
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_round_trip() {
        for id in 0..=24 {
            let kind = MenuKind::from_id(id).unwrap();
            assert_eq!(kind.id(), id);
        }
        assert_eq!(MenuKind::from_id(25), None);
        assert_eq!(MenuKind::from_id(-1), None);
        assert_eq!(MenuKind::from_id(2), Some(MenuKind::Generic { rows: 3 }));
        assert_eq!(MenuKind::from_id(12), Some(MenuKind::Crafting));
    }

    #[test]
    fn slot_counts_match_the_documented_layouts() {
        let cases = [
            (5, 54, 90),
            (6, 9, 45),
            (7, 9, 46),
            (8, 3, 39),
            (9, 1, 37),
            (11, 5, 41),
            (12, 10, 46),
            (13, 2, 38),
            (16, 5, 41),
            (18, 4, 40),
            (20, 27, 63),
            (21, 4, 40),
            (24, 2, 38),
        ];
        for (id, container, total) in cases {
            let kind = MenuKind::from_id(id).unwrap();
            assert_eq!(kind.container_slots(), container, "{kind:?}");
            assert_eq!(kind.total_slots(), total, "{kind:?}");
        }
        assert_eq!(MenuKind::Crafter.player_storage(), Some(9..45));
        assert_eq!(MenuKind::Crafter.result_slot(), Some(45));
        assert_eq!(MenuKind::Lectern.player_storage(), None);
    }
}
