//! What the client does to a menu when the player clicks: pick up, place,
//! shift-click, number keys, drop, drag and double click.
//!
//! The client plays every click out on its own copy of the menu before it
//! sends the click packet, and the packet lists the slots that changed and the
//! carried item. This module is that copy of the rules, written from the
//! behaviour of recorded 1.21.11 client traces (`mako-difftest`,
//! `1.21.11-inventory`, `-menu-clicks` and `-menu-results`) and the public
//! protocol documentation. What the anvil, grindstone and loom give is in
//! [`crate::menu_results`]. The lectern has no slots to click.

use mako_protocol::v774::slot::{DataComponent, Slot};

use crate::bundle::{self, BundleSound};
use crate::inventory::{InventoryState, same_kind, stack_limit};
use crate::machine_rules::{Machine, MachineRules};
use crate::menu_results::{AnvilName, Repair, Rules};
use crate::menus::{MOUNT_SLOTS, MenuKind, MountBody};
use crate::registry::{ItemRegistry, RegistryLookups};

pub const MODE_PICKUP: i32 = 0;
pub const MODE_QUICK_MOVE: i32 = 1;
pub const MODE_SWAP: i32 = 2;
pub const MODE_CLONE: i32 = 3;
pub const MODE_THROW: i32 = 4;
pub const MODE_QUICK_CRAFT: i32 = 5;
pub const MODE_PICKUP_ALL: i32 = 6;

/// Slot id of a click outside the window.
pub const OUTSIDE: i16 = -999;
/// Button of a swap click with the off hand.
pub const OFFHAND_BUTTON: i8 = 40;

const PLAYER_RESULT: usize = 0;
const PLAYER_GRID: std::ops::Range<usize> = 1..5;
const PLAYER_ARMOR: std::ops::Range<usize> = 5..9;
const PLAYER_MAIN: std::ops::Range<usize> = 9..36;
const PLAYER_HOTBAR: std::ops::Range<usize> = 36..45;
const PLAYER_OFFHAND: usize = 45;
const PLAYER_SLOTS: usize = 46;
const TABLE_GRID_END: usize = 10;
const ANVIL_RESULT: usize = 2;
const CRAFTER_GRID: usize = 9;
const STORAGE: usize = 36;
const CRAFTER_RESULT: usize = CRAFTER_GRID + STORAGE;

/// The menus whose click rules are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The player's own inventory screen (container 0).
    Player,
    /// The crafting table: result, 3x3 grid, then the player's storage.
    Table,
    /// Chests, barrels, hoppers, dispensers and shulker boxes: `container`
    /// block slots, then the player's storage.
    Storage { container: usize, shulker: bool },
    /// The anvil: two inputs, the result, then the player's storage.
    Anvil,
    /// The menus whose slots take certain items only ([`Machine`]): the
    /// machine's own slots, then the player's storage.
    Machine(Machine),
    /// The villager and wandering trader screen: two payment slots, the
    /// result, then the player's storage.
    Merchant,
    /// The window of a mount: its saddle, what its body wears, `container` slots in all with those of
    /// its chest, then the player's storage.
    Mount {
        container: usize,
        saddle: bool,
        body: Option<MountBody>,
    },
    /// The crafter: 3x3 grid, the player's storage, then a result that only shows.
    Crafter,
}

impl Layout {
    /// The layout of the menu the player has open, if its rules are known.
    pub fn of(inventory: &InventoryState) -> Option<Self> {
        let Some(open) = &inventory.open_container else {
            return Some(Self::Player);
        };
        Some(match open.menu_kind()? {
            MenuKind::Crafting => Self::Table,
            MenuKind::Anvil => Self::Anvil,
            kind @ (MenuKind::Generic { .. } | MenuKind::Generic3x3 | MenuKind::Hopper) => {
                Self::Storage {
                    container: kind.container_slots(),
                    shulker: false,
                }
            }
            MenuKind::ShulkerBox => Self::Storage {
                container: 27,
                shulker: true,
            },
            MenuKind::Furnace | MenuKind::BlastFurnace | MenuKind::Smoker => {
                Self::Machine(Machine::Furnace)
            }
            MenuKind::Enchantment => Self::Machine(Machine::Enchanting),
            MenuKind::BrewingStand => Self::Machine(Machine::Brewing),
            MenuKind::Smithing => Self::Machine(Machine::Smithing),
            MenuKind::Loom => Self::Machine(Machine::Loom),
            MenuKind::CartographyTable => Self::Machine(Machine::Cartography),
            MenuKind::Grindstone => Self::Machine(Machine::Grindstone),
            MenuKind::Stonecutter => Self::Machine(Machine::Stonecutter),
            MenuKind::Beacon => Self::Machine(Machine::Beacon),
            MenuKind::Merchant => Self::Merchant,
            MenuKind::Crafter => Self::Crafter,
            kind @ MenuKind::Mount { saddle, body, .. } => Self::Mount {
                container: kind.container_slots(),
                saddle,
                body,
            },
            MenuKind::Lectern => return None,
        })
    }

    pub fn slot_count(self) -> usize {
        match self {
            Self::Player => PLAYER_SLOTS,
            Self::Table => 10 + STORAGE,
            Self::Storage { container, .. } | Self::Mount { container, .. } => container + STORAGE,
            Self::Anvil => 3 + STORAGE,
            Self::Machine(machine) => machine.slots() + STORAGE,
            Self::Merchant => 3 + STORAGE,
            Self::Crafter => CRAFTER_RESULT + 1,
        }
    }

    /// Where the player's 36 storage slots start in this menu.
    fn storage_start(self) -> usize {
        match self {
            Self::Player => 9,
            Self::Table => 10,
            Self::Storage { container, .. } | Self::Mount { container, .. } => container,
            Self::Anvil => 3,
            Self::Machine(machine) => machine.slots(),
            Self::Merchant => 3,
            Self::Crafter => CRAFTER_GRID,
        }
    }

    fn result(self) -> Option<usize> {
        match self {
            Self::Player => Some(PLAYER_RESULT),
            Self::Table => Some(0),
            Self::Anvil => Some(2),
            Self::Machine(Machine::Furnace | Machine::Cartography | Machine::Grindstone)
            | Self::Merchant => Some(2),
            Self::Machine(Machine::Stonecutter) => Some(1),
            Self::Crafter => Some(CRAFTER_RESULT),
            Self::Machine(Machine::Smithing | Machine::Loom) => Some(3),
            Self::Machine(_) | Self::Storage { .. } | Self::Mount { .. } => None,
        }
    }

    /// The stack in `menu`, read straight from the inventory state.
    pub fn slot(self, inventory: &InventoryState, menu: usize) -> Option<&Slot> {
        match self {
            Self::Player => inventory.player_slots.get(menu),
            _ => inventory.menu_slot(menu),
        }
    }

    /// The most a slot takes of `stack`.
    pub fn slot_limit(self, items: &ItemRegistry, menu: usize, stack: &Slot) -> i32 {
        let max = stack_limit(items, stack);
        if let Self::Machine(machine) = self
            && let Some(rule) = MachineRules::vanilla().rule(machine, menu)
        {
            // The slot for fuel takes one bucket at a time.
            let bucket = || is_named(items, stack, "minecraft:bucket");
            if machine == Machine::Furnace && menu == 1 && bucket() {
                return 1;
            }
            return max.min(rule.limit);
        }
        let worn = match self {
            Self::Player => PLAYER_ARMOR.contains(&menu),
            Self::Mount { .. } => menu < MOUNT_SLOTS,
            _ => false,
        };
        if worn {
            return max.min(1);
        }
        max
    }

    /// Whether the window shows `menu`. A mount without a saddle or armour of its own leaves that slot
    /// out, and the pointer cannot reach it (oracle run 52212888706).
    pub fn shows(self, menu: usize) -> bool {
        match self {
            Self::Mount { saddle, body, .. } => match menu {
                0 => saddle,
                1 => body.is_some(),
                _ => true,
            },
            _ => true,
        }
    }

    pub fn may_place(self, items: &ItemRegistry, menu: usize, stack: &Slot) -> bool {
        if self.result() == Some(menu) {
            return false;
        }
        match self {
            Self::Player if PLAYER_ARMOR.contains(&menu) => {
                armor_slot(items, stack.item_id) == Some(menu)
            }
            Self::Storage {
                container,
                shulker: true,
            } if menu < container => !is_shulker_box(items, stack),
            Self::Mount { saddle, body, .. } if menu < MOUNT_SLOTS => {
                if menu == 0 {
                    saddle && is_named(items, stack, "minecraft:saddle")
                } else {
                    let name = u16::try_from(stack.item_id).ok();
                    let name = name.and_then(|id| items.name(id));
                    body.zip(name).is_some_and(|(body, name)| body.takes(name))
                }
            }
            Self::Machine(machine) if menu < machine.slots() => {
                let name = u16::try_from(stack.item_id)
                    .ok()
                    .and_then(|id| items.name(id));
                let listed = match (MachineRules::vanilla().rule(machine, menu), name) {
                    (Some(rule), Some(name)) => rule.accepts(name),
                    _ => false,
                };
                match machine {
                    Machine::Cartography if menu == 0 => listed && has_map_number(stack),
                    Machine::Grindstone => listed && !is_unbreakable(stack) || is_enchanted(stack),
                    _ => listed,
                }
            }
            _ => true,
        }
    }

    /// Whether a drag with `cursor` may add `menu`, with `already` slots in it.
    pub fn can_drag_to(
        self,
        inventory: &InventoryState,
        items: &ItemRegistry,
        menu: usize,
        already: usize,
    ) -> bool {
        let cursor = &inventory.cursor;
        let Some(held) = self.slot(inventory, menu) else {
            return false;
        };
        !cursor.is_empty()
            && cursor.count > already as i32
            && (held.is_empty()
                || same_kind(held, cursor) && held.count <= stack_limit(items, cursor))
            && self.may_place(items, menu, cursor)
            && !is_disabled(disabled_slots(inventory, self), menu)
    }

    /// A double click does not collect from the crafting result.
    pub fn can_pick_up_all_from(self, menu: usize) -> bool {
        self.result() != Some(menu)
    }

    /// Which container a slot belongs to: slots of one container share a
    /// number. The player's storage, armor and off hand are one container.
    fn container_of(self, menu: usize) -> u8 {
        match self {
            Self::Player => match menu {
                PLAYER_RESULT => 0,
                1..=4 => 1,
                _ => 2,
            },
            Self::Table => match menu {
                0 => 0,
                1..=9 => 1,
                _ => 2,
            },
            Self::Storage { container, .. } | Self::Mount { container, .. } => {
                u8::from(menu >= container) * 2
            }
            Self::Anvil => match menu {
                0 | 1 => 1,
                2 => 0,
                _ => 2,
            },
            Self::Merchant => match menu {
                0 | 1 => 1,
                2 => 0,
                _ => 2,
            },
            // Results lie in a container of their own, but for the furnaces'.
            Self::Machine(machine) => {
                if machine != Machine::Furnace && self.result() == Some(menu) {
                    0
                } else if menu < machine.slots() {
                    1
                } else {
                    2
                }
            }
            Self::Crafter => match menu {
                CRAFTER_RESULT => 0,
                0..CRAFTER_GRID => 1,
                _ => 2,
            },
        }
    }

    pub fn same_inventory(self, a: usize, b: usize) -> bool {
        self.container_of(a) == self.container_of(b)
    }

    /// The slots a taken result uses up one of each.
    fn grid(self) -> std::ops::Range<usize> {
        match self {
            Self::Player => PLAYER_GRID,
            Self::Table => 1..TABLE_GRID_END,
            Self::Machine(Machine::Smithing) => 0..3,
            Self::Machine(Machine::Cartography | Machine::Loom) => 0..2,
            Self::Machine(Machine::Stonecutter) => 0..1,
            _ => 0..0,
        }
    }

    /// The slots the client works a result out from.
    fn inputs(self) -> std::ops::Range<usize> {
        match self {
            Self::Anvil | Self::Machine(Machine::Cartography | Machine::Grindstone) => 0..2,
            Self::Machine(Machine::Smithing | Machine::Loom) => 0..3,
            Self::Machine(Machine::Stonecutter) => 0..1,
            _ => 0..0,
        }
    }
}

/// The slots of a crafter's grid that are turned off, as bits.
fn disabled_slots(inventory: &InventoryState, layout: Layout) -> u16 {
    let Some(open) = inventory
        .open_container
        .as_ref()
        .filter(|_| layout == Layout::Crafter)
    else {
        return 0;
    };
    (0..CRAFTER_GRID as i16)
        .filter(|slot| open.properties.get(slot) == Some(&1))
        .fold(0, |bits, slot| bits | 1 << slot)
}

fn is_disabled(slots: u16, menu: usize) -> bool {
    menu < CRAFTER_GRID && slots & 1 << menu != 0
}

/// Which armor slot an item goes in, from its `equippable` component.
fn armor_slot(items: &ItemRegistry, item_id: i32) -> Option<usize> {
    let entry = u16::try_from(item_id).ok().and_then(|id| items.item(id))?;
    let slot = entry
        .components
        .get("minecraft:equippable")
        .and_then(|value| value.get("slot"))
        .and_then(serde_json::Value::as_str);
    match slot {
        Some("head") => Some(5),
        Some("chest") => Some(6),
        Some("legs") => Some(7),
        Some("feet") => Some(8),
        _ => None,
    }
}

fn goes_in_offhand(items: &ItemRegistry, item_id: i32) -> bool {
    let Some(entry) = u16::try_from(item_id).ok().and_then(|id| items.item(id)) else {
        return false;
    };
    entry.name == "minecraft:shield"
        || entry
            .components
            .get("minecraft:equippable")
            .and_then(|value| value.get("slot"))
            .and_then(serde_json::Value::as_str)
            == Some("offhand")
}

fn is_shulker_box(items: &ItemRegistry, stack: &Slot) -> bool {
    !stack.is_empty()
        && u16::try_from(stack.item_id)
            .ok()
            .and_then(|id| items.name(id))
            .is_some_and(|name| name.ends_with("shulker_box"))
}

fn has_map_number(stack: &Slot) -> bool {
    let number = |component: &DataComponent| matches!(component, DataComponent::MapId(_));
    stack.added.iter().any(number)
}

fn is_unbreakable(stack: &Slot) -> bool {
    stack.added.contains(&DataComponent::Unbreakable)
}

fn is_enchanted(stack: &Slot) -> bool {
    stack.added.iter().any(|component| match component {
        DataComponent::Enchantments(all) | DataComponent::StoredEnchantments(all) => {
            !all.is_empty()
        }
        _ => false,
    })
}

/// Why a stack of `count` was split into `moved` and the rest.
fn with_count(stack: &Slot, count: i32) -> Slot {
    if count <= 0 {
        return Slot::empty();
    }
    Slot {
        count,
        ..stack.clone()
    }
}

fn empty_when_zero(slot: &mut Slot) {
    if slot.count <= 0 {
        *slot = Slot::empty();
    }
}

fn is_named(items: &ItemRegistry, stack: &Slot, name: &str) -> bool {
    let id = u16::try_from(stack.item_id).ok();
    id.and_then(|id| items.name(id)) == Some(name)
}

/// What the trade asks for after demand and special price: (item id, count) per payment slot.
fn trade_costs(
    offer: &mako_protocol::v774::slot::clientbound::TradeOffer,
) -> [Option<(i32, i32)>; 2] {
    let count = offer.cost_a.count;
    let demand =
        ((count as f32 * offer.demand as f32 * offer.price_multiplier).floor() as i32).max(0);
    // Capped at the stack limit of the item, which no trade in practice exceeds.
    let cost_a = count
        .saturating_add(offer.special_price)
        .saturating_add(demand)
        .clamp(1, 64);
    [
        Some((offer.cost_a.item_id, cost_a)),
        offer.cost_b.as_ref().map(|cost| (cost.item_id, cost.count)),
    ]
}

/// A trade as the payment and result slots see it.
struct Trade {
    costs: [Option<(i32, i32)>; 2],
    result: Slot,
    out_of_stock: bool,
}

fn offer_result(offer: &mako_protocol::v774::slot::clientbound::TradeOffer) -> Slot {
    offer.result.clone()
}

/// What the open furnace, blast furnace or smoker smelts.
fn cooked_in(inventory: &InventoryState) -> Vec<i32> {
    let open = inventory.open_container.as_ref();
    let index = match open.and_then(|open| MenuKind::from_id(open.kind)) {
        Some(MenuKind::Furnace) => 0,
        Some(MenuKind::BlastFurnace) => 1,
        Some(MenuKind::Smoker) => 2,
        _ => return Vec::new(),
    };
    inventory.cooking_inputs[index].clone()
}

fn insert_sound(moved: bool) -> BundleSound {
    if moved {
        BundleSound::Insert
    } else {
        BundleSound::InsertFail
    }
}

/// A copy of the open menu that a click is played out on.
pub struct MenuCopy<'a> {
    pub layout: Layout,
    pub slots: Vec<Slot>,
    pub cursor: Slot,
    /// The off hand, which only the player's own menu shows among its slots.
    offhand: Slot,
    /// The selected hotbar slot, 0 to 8.
    held: usize,
    binding_curse: Option<i32>,
    items: &'a ItemRegistry,
    smeltable: Vec<i32>,
    /// What the stonecutter cuts.
    cut: Vec<i32>,
    /// What the selected trade costs: (item id, count) for each payment slot.
    trades: Vec<Trade>,
    hint: Option<usize>,
    bundle_selected: Option<(i16, usize)>,
    rules: Rules<'a>,
    /// What the result slot was worked out from.
    seen: Vec<Slot>,
    /// A stack was put on an input, also if nothing of it fitted or the slot refuses it.
    touched: bool,
    /// The slots of a crafter that are turned off, as bits.
    disabled: u16,
    creative: bool,
    xp_level: i32,
    anvil_name: AnvilName,
    /// How much of the second stack the anvil takes.
    units: Option<i32>,
    /// The menu's first number: the levels an anvil asks for, the pattern chosen in a loom.
    number: i16,
    bundle_sound: Option<BundleSound>,
}

impl<'a> MenuCopy<'a> {
    /// Copies the open menu out of the inventory state.
    pub fn of(
        inventory: &InventoryState,
        layout: Layout,
        items: &'a ItemRegistry,
        lookups: &'a RegistryLookups,
    ) -> Self {
        let slots: Vec<Slot> = (0..layout.slot_count())
            .map(|menu| match layout {
                Layout::Player => inventory.player_slots[menu].clone(),
                _ => inventory.menu_slot(menu).cloned().unwrap_or_default(),
            })
            .collect();
        let number = inventory
            .open_container
            .as_ref()
            .and_then(|open| open.properties.get(&0).copied());
        let mut menu = Self {
            layout,
            seen: slots[layout.inputs()].to_vec(),
            touched: false,
            disabled: disabled_slots(inventory, layout),
            slots,
            cursor: inventory.cursor.clone(),
            offhand: inventory.player_slots[PLAYER_OFFHAND].clone(),
            held: usize::from(inventory.held_slot),
            binding_curse: inventory.binding_curse,
            items,
            smeltable: cooked_in(inventory),
            cut: match layout {
                Layout::Machine(Machine::Stonecutter) => inventory.stonecutter_inputs.clone(),
                _ => Vec::new(),
            },
            trades: if layout == Layout::Merchant {
                inventory
                    .trades
                    .iter()
                    .map(|offer| Trade {
                        costs: trade_costs(offer),
                        result: offer_result(offer),
                        out_of_stock: offer.out_of_stock || offer.uses >= offer.max_uses,
                    })
                    .collect()
            } else {
                Vec::new()
            },
            hint: inventory.selected_trade,
            bundle_selected: inventory.bundle_selected,
            rules: Rules { items, lookups },
            creative: inventory.creative,
            xp_level: inventory.xp_level,
            anvil_name: inventory.anvil_name.clone(),
            units: None,
            number: number.unwrap_or(if layout == Layout::Machine(Machine::Loom) {
                -1
            } else {
                0
            }),
            bundle_sound: None,
        };
        // The real client works out itself what a trade gives.
        menu.update_sell_item();
        if layout == Layout::Anvil {
            menu.units = menu.repair().units;
        }
        if inventory.result_open {
            menu.work_out(false);
        }
        menu
    }

    /// Writes the slots that differ from `before`, and the cursor, back into
    /// the inventory state. Returns the changed slot indices in ascending order.
    pub fn commit(&mut self, inventory: &mut InventoryState, before: &[Slot]) -> Vec<i16> {
        if self.layout == Layout::Merchant
            && (self.slots[0] != before[0] || self.slots[1] != before[1])
        {
            self.update_sell_item();
        }
        let mut changed = Vec::new();
        for (menu, slot) in self.slots.iter().enumerate() {
            // A result worked out before the click is not among its changes, but is shown too.
            let shown = match self.layout {
                Layout::Player => inventory.player_slots.get(menu),
                _ => inventory.menu_slot(menu),
            };
            if shown.map_or(!slot.is_empty(), |shown| shown != slot) {
                match self.layout {
                    Layout::Player => inventory.player_slots[menu] = slot.clone(),
                    _ => inventory.set_menu_slot(menu, slot.clone()),
                }
            }
            if *slot != before[menu] {
                changed.push(menu as i16);
            }
        }
        if self.layout != Layout::Player {
            inventory.player_slots[PLAYER_OFFHAND] = self.offhand.clone();
        }
        inventory.cursor = self.cursor.clone();
        inventory.xp_level = self.xp_level;
        inventory.anvil_name.clone_from(&self.anvil_name);
        inventory.result_open = false;
        if matches!(
            self.layout,
            Layout::Anvil | Layout::Machine(Machine::Loom | Machine::Stonecutter)
        ) && let Some(open) = &mut inventory.open_container
        {
            open.properties.insert(0, self.number);
        }
        inventory.bundle_sound = self.bundle_sound.take();
        changed
    }

    fn max_stack(&self, stack: &Slot) -> i32 {
        stack_limit(self.items, stack)
    }

    fn slot_limit(&self, menu: usize, stack: &Slot) -> i32 {
        self.layout.slot_limit(self.items, menu, stack)
    }

    /// Armour with the Curse of Binding stays on (`1.21.11-offhand-key`, `17_own_curse`), and so do
    /// a mount's armour and saddle (`1.21.11-mount-clicks`, `21_horse_curse`).
    fn may_take(&self, menu: usize) -> bool {
        if self.layout == Layout::Crafter && menu == CRAFTER_RESULT {
            return false;
        }
        if self.layout == Layout::Anvil && menu == ANVIL_RESULT {
            let cost = i32::from(self.number);
            return cost > 0 && (self.creative || self.xp_level >= cost);
        }
        let cursed = |component: &DataComponent| match component {
            DataComponent::Enchantments(all) => {
                all.iter().any(|(id, _)| Some(*id) == self.binding_curse)
            }
            _ => false,
        };
        let worn = match self.layout {
            Layout::Player => PLAYER_ARMOR.contains(&menu),
            Layout::Mount { .. } => menu < MOUNT_SLOTS,
            _ => false,
        };
        !worn || !self.slots[menu].added.iter().any(cursed)
    }

    fn may_place(&self, menu: usize, stack: &Slot) -> bool {
        self.layout.may_place(self.items, menu, stack) && !is_disabled(self.disabled, menu)
    }

    fn can_pickup_all_from(&self, menu: usize) -> bool {
        self.layout.result() != Some(menu)
    }

    /// Taking the result uses up what it was made of.
    fn took_result(&mut self) {
        match self.layout {
            Layout::Merchant => self.took_trade(),
            Layout::Anvil => {
                if !self.creative {
                    self.xp_level -= i32::from(self.number);
                }
                self.slots[0] = Slot::empty();
                let units = self.units.unwrap_or(i32::MAX);
                self.slots[1].count = self.slots[1].count.saturating_sub(units);
                empty_when_zero(&mut self.slots[1]);
            }
            Layout::Machine(Machine::Grindstone) => self.slots[..2].fill(Slot::empty()),
            _ => {
                for menu in self.layout.grid() {
                    if !self.slots[menu].is_empty() {
                        self.slots[menu].count -= 1;
                        empty_when_zero(&mut self.slots[menu]);
                    }
                }
            }
        }
        self.work_out(true);
    }

    fn repair(&self) -> Repair {
        let (first, second) = (&self.slots[0], &self.slots[1]);
        self.rules
            .anvil(first, second, &self.anvil_name, self.creative)
    }

    /// Follows a change of the slots the result is made of. The smithing table, the stonecutter and
    /// the cartography table only lose theirs; the server sends the new one.
    fn follow_inputs(&mut self) {
        let inputs = self.layout.inputs();
        if std::mem::take(&mut self.touched) || self.seen != self.slots[inputs] {
            self.work_out(false);
        }
    }

    fn work_out(&mut self, taken: bool) {
        let before = std::mem::replace(&mut self.seen, self.slots[self.layout.inputs()].to_vec());
        match self.layout {
            Layout::Anvil => {
                if before[0] != self.slots[0] {
                    self.anvil_name = AnvilName::Keep;
                }
                let repair = self.repair();
                self.slots[ANVIL_RESULT] = repair.result;
                self.units = repair.units;
                self.number = i16::try_from(repair.cost).unwrap_or(i16::MAX);
            }
            Layout::Machine(Machine::Grindstone) => {
                self.slots[2] = self.rules.grindstone(&self.slots[0], &self.slots[1]);
            }
            Layout::Machine(Machine::Loom) => self.weave(&before),
            Layout::Machine(Machine::Smithing) => self.slots[3] = Slot::empty(),
            Layout::Machine(Machine::Stonecutter)
                if taken || before[0].item_id != self.slots[0].item_id =>
            {
                self.slots[1] = Slot::empty();
            }
            Layout::Machine(Machine::Cartography)
                if taken || self.slots[0].is_empty() || self.slots[1].is_empty() =>
            {
                self.slots[2] = Slot::empty();
            }
            _ => {}
        }
    }

    fn weave(&mut self, before: &[Slot]) {
        let rules = self.rules;
        let chosen = |slots: &[Slot], number: i16| {
            let list = rules.loom_patterns(&slots[0], &slots[1], &slots[2]);
            list.get(usize::try_from(number).ok()?).copied()
        };
        let pattern = chosen(before, self.number);
        let list = rules.loom_patterns(&self.slots[0], &self.slots[1], &self.slots[2]);
        let at = match list {
            [_] => Some(0),
            _ => pattern.and_then(|pattern| list.iter().position(|&other| other == pattern)),
        };
        self.number = at.and_then(|at| i16::try_from(at).ok()).unwrap_or(-1);
        self.slots[3] = match at {
            Some(at) => rules.loom(&self.slots[0], &self.slots[1], list[at]),
            None => Slot::empty(),
        };
    }

    /// Chooses the pattern at `index` of the loom's list.
    pub fn choose_pattern(&mut self, index: usize) {
        let rules = self.rules;
        let list = rules.loom_patterns(&self.slots[0], &self.slots[1], &self.slots[2]);
        if let (Some(&pattern), Ok(number)) = (list.get(index), i16::try_from(index)) {
            self.number = number;
            self.slots[3] = rules.loom(&self.slots[0], &self.slots[1], pattern);
        }
    }

    /// Chooses the recipe at `index` of the stonecutter's list. The server sends what it gives.
    pub fn choose_cut(&mut self, index: usize) {
        if let Ok(number) = i16::try_from(index) {
            self.number = number;
            self.slots[1] = Slot::empty();
        }
    }

    /// Takes over what stands in the name field of the anvil.
    pub fn rename(&mut self, name: AnvilName) {
        self.anvil_name = name;
        self.work_out(false);
    }

    /// The trade the payment slots pay for, trying the selected one first.
    fn active_trade(&self) -> Option<(usize, bool)> {
        let (mut a, mut b) = (&self.slots[0], &self.slots[1]);
        if a.is_empty() {
            (a, b) = (b, a);
        }
        if a.is_empty() {
            return None;
        }
        let pays = |slot: &Slot, cost: Option<(i32, i32)>| match cost {
            None => true,
            Some((item, count)) => !slot.is_empty() && slot.item_id == item && slot.count >= count,
        };
        for swapped in [false, true] {
            let (first, second) = if swapped { (b, a) } else { (a, b) };
            let hinted = self.hint.filter(|&index| index < self.trades.len());
            let order = hinted.into_iter().chain(0..self.trades.len());
            for index in order {
                let trade = &self.trades[index];
                if pays(first, trade.costs[0]) && pays(second, trade.costs[1]) {
                    if trade.out_of_stock {
                        // The first match that is sold out ends this pass.
                        break;
                    }
                    return Some((index, swapped));
                }
            }
        }
        None
    }

    /// The result slot follows the payment slots, as the game's own trading
    /// container does after every change.
    fn update_sell_item(&mut self) {
        if self.layout != Layout::Merchant {
            return;
        }
        self.slots[2] = match self.active_trade() {
            Some((index, _)) => self.trades[index].result.clone(),
            None => Slot::empty(),
        };
    }

    /// Taking a trade's result takes its price out of the payment slots.
    fn took_trade(&mut self) {
        let Some((index, swapped)) = self.active_trade() else {
            return;
        };
        let [a, b] = self.trades[index].costs;
        let (first, second) = if swapped { (1, 0) } else { (0, 1) };
        for (menu, cost) in [(first, a), (second, b)] {
            if let Some((_, count)) = cost {
                self.slots[menu].count -= count;
                empty_when_zero(&mut self.slots[menu]);
            }
        }
        self.update_sell_item();
    }

    /// Adds `amount` of `stack` to `menu`, as far as the slot takes it; returns what is left.
    fn insert(&mut self, menu: usize, stack: Slot, amount: i32) -> Slot {
        if stack.is_empty() || !self.may_place(menu, &stack) {
            return stack;
        }
        self.touched |= self.layout.inputs().contains(&menu);
        let limit = self.slot_limit(menu, &stack);
        let held = self.slots[menu].clone();
        let room = if held.is_empty() {
            limit
        } else if same_kind(&held, &stack) {
            limit - held.count
        } else {
            0
        };
        let moved = amount.min(stack.count).min(room.max(0));
        if moved <= 0 {
            return stack;
        }
        if held.is_empty() {
            self.slots[menu] = with_count(&stack, moved);
        } else {
            self.slots[menu].count += moved;
        }
        with_count(&stack, stack.count - moved)
    }

    /// One click. `slot` is a menu index or [`OUTSIDE`].
    pub fn click(&mut self, slot: i16, button: i8, mode: i32) {
        match mode {
            MODE_PICKUP if button == 0 || button == 1 => self.pickup(slot, button == 0),
            MODE_QUICK_MOVE if button == 0 || button == 1 => {
                if let Ok(menu) = usize::try_from(slot) {
                    self.quick_move_repeated(menu);
                }
            }
            MODE_SWAP => {
                if let Ok(menu) = usize::try_from(slot) {
                    self.swap(menu, button);
                }
            }
            MODE_THROW if self.cursor.is_empty() => {
                if let Ok(menu) = usize::try_from(slot) {
                    self.throw(menu, button == 1);
                }
            }
            MODE_PICKUP_ALL => {
                if let Ok(menu) = usize::try_from(slot) {
                    self.pickup_all(menu, button == 0);
                }
            }
            _ => {}
        }
        self.follow_inputs();
    }

    fn pickup(&mut self, slot: i16, primary: bool) {
        if slot == OUTSIDE {
            if self.cursor.is_empty() {
                return;
            }
            if primary {
                self.cursor = Slot::empty();
            } else {
                self.cursor.count -= 1;
                empty_when_zero(&mut self.cursor);
            }
            return;
        }
        let Ok(menu) = usize::try_from(slot) else {
            return;
        };
        if menu >= self.slots.len() {
            return;
        }
        if !self.may_take(menu) {
            return;
        }
        // Also a stack that the slot refuses has the result worked out again.
        self.touched |= !self.cursor.is_empty() && self.layout.inputs().contains(&menu);
        let is_result = self.layout.result() == Some(menu);
        if !is_result && self.bundle_click(menu, primary) {
            return;
        }
        let held = self.slots[menu].clone();
        if held.is_empty() {
            if !self.cursor.is_empty() {
                let amount = if primary { self.cursor.count } else { 1 };
                let cursor = self.cursor.clone();
                self.cursor = self.insert(menu, cursor, amount);
            }
            return;
        }
        if self.cursor.is_empty() {
            // The furnaces give half of what is ready, like any other slot.
            let whole = is_result && self.layout != Layout::Machine(Machine::Furnace);
            let amount = if primary || whole {
                held.count
            } else {
                held.count - held.count / 2
            };
            self.cursor = with_count(&held, amount);
            self.slots[menu] = with_count(&held, held.count - amount);
            if is_result {
                self.took_result();
            }
            return;
        }
        let cursor = self.cursor.clone();
        if self.may_place(menu, &cursor) {
            if same_kind(&held, &cursor) {
                let amount = if primary { cursor.count } else { 1 };
                self.cursor = self.insert(menu, cursor, amount);
            } else if cursor.count <= self.slot_limit(menu, &cursor) {
                self.cursor = held;
                self.slots[menu] = cursor;
            }
        } else if same_kind(&held, &cursor) {
            let room = self.max_stack(&cursor) - cursor.count;
            if held.count <= room {
                self.cursor.count += held.count;
                self.slots[menu] = Slot::empty();
                if is_result {
                    self.took_result();
                }
            }
        }
    }

    /// A click that moves items into or out of a bundle, in the slot or on
    /// the cursor. False when the click is an ordinary one.
    fn bundle_click(&mut self, menu: usize, primary: bool) -> bool {
        let items = self.items;
        let held_empty = self.slots[menu].is_empty();
        if bundle::is_bundle(items, &self.cursor) {
            if primary && !held_empty {
                let moved = bundle::insert(items, &mut self.cursor, &mut self.slots[menu]);
                self.bundle_sound = Some(insert_sound(moved));
                return true;
            }
            if !primary && held_empty {
                let mut cursor = self.cursor.clone();
                if let Some(mut taken) = bundle::remove(&mut cursor, None) {
                    let count = taken.count;
                    taken = self.insert(menu, taken, count);
                    bundle::insert(items, &mut cursor, &mut taken);
                    self.bundle_sound = Some(BundleSound::Remove);
                }
                self.cursor = cursor;
                return true;
            }
        }
        if bundle::is_bundle(items, &self.slots[menu]) {
            if primary && !self.cursor.is_empty() {
                let moved = bundle::insert(items, &mut self.slots[menu], &mut self.cursor);
                self.bundle_sound = Some(insert_sound(moved));
                return true;
            }
            if !primary && self.cursor.is_empty() {
                let selected = self
                    .bundle_selected
                    .filter(|&(slot, _)| usize::try_from(slot) == Ok(menu))
                    .map(|(_, index)| index);
                if let Some(taken) = bundle::remove(&mut self.slots[menu], selected) {
                    self.cursor = taken;
                    self.bundle_sound = Some(BundleSound::Remove);
                }
                return true;
            }
        }
        false
    }

    fn quick_move_repeated(&mut self, menu: usize) {
        if menu >= self.slots.len() {
            return;
        }
        let mut moved = self.quick_move(menu);
        while !moved.is_empty()
            && same_kind(&self.slots[menu], &moved)
            && !self.slots[menu].is_empty()
        {
            moved = self.quick_move(menu);
        }
    }

    /// Moves a stack into `range` of slots: onto matching stacks first, then
    /// into the first empty slot. Returns whether anything moved.
    fn move_to(&mut self, stack: &mut Slot, range: std::ops::Range<usize>, reverse: bool) -> bool {
        let order: Vec<usize> = if reverse {
            range.rev().collect()
        } else {
            range.collect()
        };
        let mut moved = false;
        if self.max_stack(stack) > 1 {
            for &menu in &order {
                if stack.is_empty() {
                    break;
                }
                let held = self.slots[menu].clone();
                if held.is_empty() || !same_kind(&held, stack) {
                    continue;
                }
                let limit = self.slot_limit(menu, stack);
                if held.count < limit {
                    let amount = (limit - held.count).min(stack.count);
                    self.slots[menu].count += amount;
                    stack.count -= amount;
                    moved = true;
                }
            }
        }
        if !stack.is_empty() {
            for &menu in &order {
                if self.slots[menu].is_empty() && self.may_place(menu, stack) {
                    let amount = stack.count.min(self.slot_limit(menu, stack));
                    self.slots[menu] = with_count(stack, amount);
                    stack.count -= amount;
                    moved = true;
                    break;
                }
            }
        }
        empty_when_zero(stack);
        moved
    }

    /// Whether `machine`'s slot `slot` takes `stack`.
    fn takes(&self, machine: Machine, slot: usize, stack: &Slot) -> bool {
        self.layout.may_place(self.items, slot, stack)
            && matches!(self.layout, Layout::Machine(m) if m == machine)
    }

    /// Shift-click in the furnace, enchanting table, brewing stand, smithing
    /// table or loom. `Some(moved)` is the normal outcome; `None` means the
    /// game stops after moving the stack.
    fn quick_move_machine(
        &mut self,
        machine: Machine,
        menu: usize,
        stack: &mut Slot,
    ) -> Option<bool> {
        let own = machine.slots();
        let end = own + STORAGE;
        let hotbar = own + 27;
        if menu < own {
            let reverse = matches!(
                machine,
                Machine::Enchanting | Machine::Brewing | Machine::Beacon
            ) || self.layout.result() == Some(menu);
            return Some(self.move_to(stack, own..end, reverse));
        }
        Some(match machine {
            Machine::Furnace => {
                if self.smeltable.binary_search(&stack.item_id).is_ok() {
                    self.move_to(stack, 0..1, false)
                } else if self.takes(machine, 1, stack)
                    && !is_named(self.items, stack, "minecraft:bucket")
                {
                    self.move_to(stack, 1..2, false)
                } else if menu < hotbar {
                    self.move_to(stack, hotbar..end, false)
                } else {
                    self.move_to(stack, own..hotbar, false)
                }
            }
            Machine::Enchanting => {
                if self.takes(machine, 1, stack) {
                    self.move_to(stack, 1..2, false)
                } else {
                    if !self.slots[0].is_empty() || !self.takes(machine, 0, stack) {
                        return Some(false);
                    }
                    self.slots[0] = with_count(stack, 1);
                    stack.count -= 1;
                    empty_when_zero(stack);
                    true
                }
            }
            Machine::Brewing => {
                if self.takes(machine, 4, stack) {
                    let moved = self.move_to(stack, 4..5, false);
                    if moved || (self.takes(machine, 3, stack) && !self.move_to(stack, 3..4, false))
                    {
                        return None;
                    }
                    true
                } else if self.takes(machine, 3, stack) {
                    self.move_to(stack, 3..4, false)
                } else if self.takes(machine, 0, stack) {
                    self.move_to(stack, 0..3, false)
                } else if menu < hotbar {
                    self.move_to(stack, hotbar..end, false)
                } else {
                    self.move_to(stack, own..hotbar, false)
                }
            }
            Machine::Smithing => {
                // Only a free slot that takes it opens the inputs, but then equal stacks come first.
                let open = (0..3)
                    .any(|slot| self.slots[slot].is_empty() && self.takes(machine, slot, stack));
                if open {
                    self.move_to(stack, 0..3, false)
                } else {
                    self.move_between_rows(menu, stack)
                }
            }
            Machine::Loom => {
                if self.takes(machine, 0, stack) {
                    self.move_to(stack, 0..1, false)
                } else if self.takes(machine, 1, stack) {
                    self.move_to(stack, 1..2, false)
                } else if self.takes(machine, 2, stack) {
                    self.move_to(stack, 2..3, false)
                } else {
                    self.move_between_rows(menu, stack)
                }
            }
            Machine::Cartography => {
                if has_map_number(stack) {
                    self.move_to(stack, 0..1, false)
                } else if self.takes(machine, 1, stack) {
                    self.move_to(stack, 1..2, false)
                } else {
                    self.move_between_rows(menu, stack)
                }
            }
            // Whatever it is, a free input gets it or it stays.
            Machine::Grindstone if self.slots[0].is_empty() || self.slots[1].is_empty() => {
                self.move_to(stack, 0..2, false)
            }
            Machine::Stonecutter if self.cut.binary_search(&stack.item_id).is_ok() => {
                self.move_to(stack, 0..1, false)
            }
            // A shift click pays with a single ingot or gem only.
            Machine::Beacon
                if self.slots[0].is_empty()
                    && stack.count == 1
                    && self.takes(machine, 0, stack) =>
            {
                self.move_to(stack, 0..1, false)
            }
            Machine::Grindstone | Machine::Stonecutter | Machine::Beacon => {
                self.move_between_rows(menu, stack)
            }
        })
    }

    /// A shift click between the player's rows and the hotbar.
    fn move_between_rows(&mut self, menu: usize, stack: &mut Slot) -> bool {
        let start = self.layout.storage_start();
        let hotbar = start + 27;
        if menu < hotbar {
            self.move_to(stack, hotbar..start + STORAGE, false)
        } else {
            self.move_to(stack, start..hotbar, false)
        }
    }

    /// One shift-click move of `menu`; returns the stack that moved (empty if nothing did).
    fn quick_move(&mut self, menu: usize) -> Slot {
        let original = self.slots[menu].clone();
        if original.is_empty() || !self.may_take(menu) {
            return Slot::empty();
        }
        let mut stack = original.clone();
        let start = self.layout.storage_start();
        let end = start + STORAGE;
        let items = self.items;
        let ok = match self.layout {
            Layout::Player => {
                if menu == PLAYER_RESULT {
                    self.move_to(&mut stack, 9..45, true)
                } else if PLAYER_GRID.contains(&menu) || PLAYER_ARMOR.contains(&menu) {
                    self.move_to(&mut stack, 9..45, false)
                } else if let Some(armor) =
                    armor_slot(items, stack.item_id).filter(|&armor| self.slots[armor].is_empty())
                {
                    self.move_to(&mut stack, armor..armor + 1, false)
                } else if goes_in_offhand(items, stack.item_id)
                    && self.slots[PLAYER_OFFHAND].is_empty()
                {
                    self.move_to(&mut stack, PLAYER_OFFHAND..PLAYER_OFFHAND + 1, false)
                } else if PLAYER_MAIN.contains(&menu) {
                    self.move_to(&mut stack, PLAYER_HOTBAR, false)
                } else if PLAYER_HOTBAR.contains(&menu) {
                    self.move_to(&mut stack, PLAYER_MAIN, false)
                } else {
                    self.move_to(&mut stack, 9..45, false)
                }
            }
            // Oracle run 52212888706.
            Layout::Mount { container, .. } => {
                let free = |slot: usize| {
                    self.slots[slot].is_empty() && self.layout.may_place(items, slot, &stack)
                };
                if menu < container {
                    self.move_to(&mut stack, container..end, true)
                } else if let Some(slot) = [1, 0].into_iter().find(|&slot| free(slot)) {
                    self.move_to(&mut stack, slot..slot + 1, false)
                } else if self.move_to(&mut stack, MOUNT_SLOTS..container, false) {
                    true
                } else {
                    // Of a stack that is too big for one slot the rest stays: this move is not
                    // repeated (`20_big_donkey` and `21_horse_curse`, oracle run 52358811106).
                    if self.move_between_rows(menu, &mut stack) {
                        self.slots[menu] = stack;
                    }
                    return Slot::empty();
                }
            }
            Layout::Table => {
                if menu == 0 {
                    self.move_to(&mut stack, 10..46, true)
                } else if menu < 10 {
                    self.move_to(&mut stack, 10..46, false)
                } else if menu < 37 {
                    self.move_to(&mut stack, 37..46, false)
                } else {
                    self.move_to(&mut stack, 10..37, false)
                }
            }
            Layout::Storage { container, .. } => {
                if menu < container {
                    self.move_to(&mut stack, container..end, true)
                } else {
                    self.move_to(&mut stack, 0..container, false)
                }
            }
            Layout::Anvil => {
                if menu == 2 {
                    self.move_to(&mut stack, 3..39, true)
                } else if menu < 2 {
                    self.move_to(&mut stack, 3..39, false)
                } else {
                    // Anything may go in an anvil input, so the player's own slots are never tried.
                    self.move_to(&mut stack, 0..2, false)
                }
            }
            Layout::Crafter => {
                if menu < CRAFTER_GRID {
                    self.move_to(&mut stack, start..end, true)
                } else {
                    self.move_to(&mut stack, 0..CRAFTER_GRID, false)
                }
            }
            Layout::Merchant => {
                if menu == 2 {
                    self.move_to(&mut stack, 3..39, true)
                } else if menu < 2 {
                    self.move_to(&mut stack, 3..39, false)
                } else if menu < 30 {
                    self.move_to(&mut stack, 30..39, false)
                } else {
                    self.move_to(&mut stack, 3..30, false)
                }
            }
            Layout::Machine(machine) => match self.quick_move_machine(machine, menu, &mut stack) {
                Some(moved) => moved,
                None => {
                    // The game applied the move but stops repeating it.
                    self.slots[menu] = stack;
                    return Slot::empty();
                }
            },
        };
        if !ok {
            return Slot::empty();
        }
        self.slots[menu] = stack.clone();
        if self.layout.result() == Some(menu) {
            self.took_result();
        }
        self.follow_inputs();
        if stack.count == original.count {
            return Slot::empty();
        }
        original
    }

    fn swap(&mut self, menu: usize, button: i8) {
        if menu >= self.slots.len() {
            return;
        }
        let target = match button {
            0..=8 => self.hotbar_menu(button as usize),
            OFFHAND_BUTTON => self.offhand_menu(),
            _ => return,
        };
        let source = self.slots[menu].clone();
        let other = match target {
            Some(target) => self.slots[target].clone(),
            None => self.offhand.clone(),
        };
        if source.is_empty() && other.is_empty() || !self.may_take(menu) {
            return;
        }
        let result = self.layout.result() == Some(menu);
        if other.is_empty() {
            self.put_aside(target, source);
            self.slots[menu] = Slot::empty();
            if result {
                self.took_result();
            }
        } else if source.is_empty() {
            if self.may_place(menu, &other) {
                let limit = self.slot_limit(menu, &other);
                if other.count > limit {
                    self.slots[menu] = with_count(&other, limit);
                    self.put_aside(target, with_count(&other, other.count - limit));
                } else {
                    self.slots[menu] = other;
                    self.put_aside(target, Slot::empty());
                }
            }
        } else if self.may_place(menu, &other) {
            let limit = self.slot_limit(menu, &other);
            if other.count > limit {
                self.slots[menu] = with_count(&other, limit);
                self.put_aside(target, with_count(&other, other.count - limit));
                // The displaced stack goes to the first free inventory slot.
                let mut rest = source;
                if !self.add_to_inventory(&mut rest) {
                    // Dropped into the world.
                }
            } else {
                self.slots[menu] = other;
                self.put_aside(target, source);
            }
        }
    }

    /// Puts what a swap takes out of a slot into the slot `target`, or into the off hand of a menu
    /// that does not show it.
    fn put_aside(&mut self, target: Option<usize>, stack: Slot) {
        match target {
            Some(target) => self.slots[target] = stack,
            None => self.offhand = stack,
        }
    }

    /// Menu slot that holds hotbar slot `index`, if this menu shows the hotbar.
    fn hotbar_menu(&self, index: usize) -> Option<usize> {
        Some(self.layout.storage_start() + 27 + index)
    }

    fn offhand_menu(&self) -> Option<usize> {
        (self.layout == Layout::Player).then_some(PLAYER_OFFHAND)
    }

    /// Onto matching stacks, first the selected slot's, then the off hand's, then into the first
    /// empty slots, hotbar first.
    fn add_to_inventory(&mut self, stack: &mut Slot) -> bool {
        let start = self.layout.storage_start();
        let order: Vec<usize> = (start + 27..start + 36).chain(start..start + 27).collect();
        let max = self.max_stack(stack);
        self.join(self.hotbar_menu(self.held), stack);
        self.join(self.offhand_menu(), stack);
        for &menu in &order {
            self.join(Some(menu), stack);
        }
        for &menu in &order {
            if stack.is_empty() {
                break;
            }
            if self.slots[menu].is_empty() {
                let amount = stack.count.min(max);
                self.slots[menu] = with_count(stack, amount);
                stack.count -= amount;
            }
        }
        empty_when_zero(stack);
        stack.is_empty()
    }

    /// Puts what fits of `stack` onto the same item in the slot `to`, or in the off hand of a menu
    /// that does not show it.
    fn join(&mut self, to: Option<usize>, stack: &mut Slot) {
        let max = self.max_stack(stack);
        let there = match to {
            Some(menu) => &mut self.slots[menu],
            None => &mut self.offhand,
        };
        if there.is_empty() || there.count >= max || !same_kind(there, stack) {
            return;
        }
        let amount = (max - there.count).min(stack.count);
        there.count += amount;
        stack.count -= amount;
    }

    fn throw(&mut self, menu: usize, whole_stack: bool) {
        if menu >= self.slots.len() {
            return;
        }
        let held = self.slots[menu].clone();
        if held.is_empty() || !self.may_take(menu) {
            return;
        }
        let result = self.layout.result() == Some(menu);
        let amount = if whole_stack { held.count } else { 1 };
        self.slots[menu] = with_count(&held, held.count - amount);
        if result {
            self.took_result();
        }
        if whole_stack {
            // Control-drop keeps taking while the slot still holds the same item.
            let mut dropped = held;
            while !dropped.is_empty()
                && !self.slots[menu].is_empty()
                && same_kind(&self.slots[menu], &dropped)
            {
                let next = std::mem::take(&mut self.slots[menu]);
                if result {
                    self.took_result();
                }
                dropped = next;
            }
        }
    }

    /// Whether `stack` may go on `menu` for a drag or double click: the slot
    /// is empty or holds the same item with room.
    fn can_quick_replace(&self, menu: usize, stack: &Slot) -> bool {
        let held = &self.slots[menu];
        if held.is_empty() {
            return true;
        }
        same_kind(held, stack) && held.count <= self.max_stack(stack)
    }

    fn pickup_all(&mut self, menu: usize, forward: bool) {
        if menu >= self.slots.len() || self.cursor.is_empty() {
            return;
        }
        if !self.slots[menu].is_empty() {
            return;
        }
        let max = self.max_stack(&self.cursor);
        let count = self.slots.len();
        for pass in 0..2 {
            let order: Vec<usize> = if forward {
                (0..count).collect()
            } else {
                (0..count).rev().collect()
            };
            for index in order {
                if self.cursor.count >= max {
                    break;
                }
                let held = self.slots[index].clone();
                if held.is_empty()
                    || !same_kind(&held, &self.cursor)
                    || !self.can_pickup_all_from(index)
                    || !self.can_quick_replace(index, &self.cursor)
                {
                    continue;
                }
                if pass == 0 && held.count == self.max_stack(&held) {
                    continue;
                }
                let taken = held.count.min(max - self.cursor.count);
                self.cursor.count += taken;
                self.slots[index] = with_count(&held, held.count - taken);
            }
        }
    }

    /// The end of a creative mode middle button drag: every slot gets a full
    /// stack of the cursor's item, and the cursor loses what they took.
    pub fn finish_creative_drag(&mut self, slots: &[usize]) {
        if slots.len() < 2 || self.cursor.is_empty() {
            return;
        }
        let cursor = self.cursor.clone();
        let mut remaining = cursor.count;
        for &menu in slots {
            if !(self.can_quick_replace(menu, &cursor) && self.may_place(menu, &cursor)) {
                continue;
            }
            let held = self.slots[menu].count.max(0);
            let placed = self.max_stack(&cursor).min(self.slot_limit(menu, &cursor));
            remaining -= placed - held;
            self.slots[menu] = with_count(&cursor, placed);
        }
        self.cursor = with_count(&cursor, remaining);
        self.follow_inputs();
    }

    /// The end of a drag over `slots`: left button (`one_each` false) shares
    /// the cursor evenly, right button puts one on each. One slot is a plain click.
    pub fn finish_drag(&mut self, slots: &[usize], one_each: bool) {
        if slots.is_empty() {
            return;
        }
        if slots.len() == 1 {
            self.pickup(slots[0] as i16, !one_each);
            self.follow_inputs();
            return;
        }
        let cursor = self.cursor.clone();
        if cursor.is_empty() {
            return;
        }
        let mut remaining = cursor.count;
        let each = if one_each {
            1
        } else {
            cursor.count / slots.len() as i32
        };
        for &menu in slots {
            let now = self.cursor.clone();
            let enough = one_each || now.count >= slots.len() as i32;
            if !(self.can_quick_replace(menu, &now) && self.may_place(menu, &now) && enough) {
                continue;
            }
            let held = self.slots[menu].count.max(0);
            let limit = self.max_stack(&cursor).min(self.slot_limit(menu, &cursor));
            let placed = each.saturating_add(held).min(limit);
            remaining -= placed - held;
            self.slots[menu] = with_count(&cursor, placed);
        }
        self.cursor = with_count(&cursor, remaining);
        self.follow_inputs();
    }
}

/// Where fastutil's `Int2ObjectOpenHashMap` iterates the keys the client
/// collects changed slots in: key 0 first, then table positions from the
/// highest down. The packet lists the changed slots in this order.
pub fn changed_slot_order(changed: &[i16]) -> Vec<i16> {
    const GOLDEN: u32 = 0x9E37_79B9;
    let mix = |key: i32| {
        let h = (key as u32).wrapping_mul(GOLDEN);
        h ^ (h >> 16)
    };
    // The map starts with 16 expected entries (32 buckets, load factor 0.75).
    let mut size = 32usize;
    let mut table: Vec<Option<i16>> = vec![None; size];
    let mut zero = false;
    let mut count = 0usize;
    let insert = |table: &mut Vec<Option<i16>>, key: i16| {
        let mask = table.len() - 1;
        let mut pos = mix(i32::from(key)) as usize & mask;
        while table[pos].is_some() {
            pos = (pos + 1) & mask;
        }
        table[pos] = Some(key);
    };
    for &key in changed {
        if key == 0 {
            zero = true;
            count += 1;
            continue;
        }
        // The table grows when an insert finds it already at three quarters full.
        let max_fill = (size * 3).div_ceil(4).min(size - 1);
        let grow = count >= max_fill;
        insert(&mut table, key);
        count += 1;
        if grow {
            let old = std::mem::replace(&mut table, vec![None; size * 2]);
            size *= 2;
            for key in old.into_iter().rev().flatten() {
                insert(&mut table, key);
            }
        }
    }
    let mut out = Vec::with_capacity(changed.len());
    if zero {
        out.push(0);
    }
    out.extend(table.into_iter().rev().flatten());
    out
}
