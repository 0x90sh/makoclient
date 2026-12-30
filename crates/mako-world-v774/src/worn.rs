//! Where a stack can be worn: its own `equippable` component decides, and that of its item where the
//! stack has none. A server can make any item wearable, move it to another slot or take that away, so
//! everything that asks for it goes through [`Worn`] (`1.21.11-wear-clicks`, `-wear-creative`,
//! `-wear-use`).

use mako_protocol::v774::slot::{DataComponent, Equippable, HolderSet, Slot};
use serde_json::Value;

use crate::component_form::WORN_ON;
use crate::entities::Entity;
use crate::inventory::{BODY_SLOT, SADDLE_SLOT, same_kind};
use crate::registry::{ItemEntry, ItemRegistry, RegistryLookups};
use crate::sizes::is_living;

/// The number of the `equippable` component, as in [`DataComponent`].
const EQUIPPABLE_ID: i32 = 32;

const CONSUMABLE_ID: i32 = 24;

const PLAYER: &str = "minecraft:player";

/// Whether an item's own use goes before putting it on (`1.21.11-wear-use`: `u14_other_use`,
/// `u28_more_uses`, `u36_yet_more_uses`).
fn has_own_use(item: &str) -> bool {
    // Boats, spawn eggs, buckets, bundles and books were recorded with one of each kind.
    const KINDS: &[&str] = &["_boat", "_raft", "_spawn_egg", "bucket", "bundle", "_book"];
    matches!(
        item,
        "blue_egg"
            | "bow"
            | "brown_egg"
            | "carrot_on_a_stick"
            | "crossbow"
            | "egg"
            | "ender_eye"
            | "ender_pearl"
            | "experience_bottle"
            | "firework_rocket"
            | "fishing_rod"
            | "frogspawn"
            | "glass_bottle"
            | "goat_horn"
            | "lily_pad"
            | "lingering_potion"
            | "map"
            | "snowball"
            | "splash_potion"
            | "spyglass"
            | "trident"
            | "warped_fungus_on_a_stick"
            | "wind_charge"
    ) || item != "enchanted_book" && KINDS.iter().any(|kind| item.ends_with(kind))
}

/// The equipment slots, in the order of their numbers in the component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WornOn {
    MainHand,
    Feet,
    Legs,
    Chest,
    Head,
    OffHand,
    Body,
    Saddle,
}

impl WornOn {
    pub const ALL: [Self; 8] = [
        Self::MainHand,
        Self::Feet,
        Self::Legs,
        Self::Chest,
        Self::Head,
        Self::OffHand,
        Self::Body,
        Self::Saddle,
    ];

    /// Where a use from the hand puts `stack` on. `None` for one that nobody wears, that the hand does
    /// not swap, that is not for players, or that is eaten or does something else when it is used.
    pub fn by_use(
        item: Option<&ItemEntry>,
        stack: &Slot,
        lookups: &RegistryLookups,
    ) -> Option<Self> {
        let worn = Worn::of(item, stack)?;
        let consumed = || {
            let own = |component: &DataComponent| matches!(component, DataComponent::Consumable(_));
            let usual = |item: &ItemEntry| item.components.contains_key("minecraft:consumable");
            stack.added.iter().any(own)
                || !stack.removed.contains(&CONSUMABLE_ID) && item.is_some_and(usual)
        };
        let used = item.is_some_and(|item| has_own_use(&item.short_name));
        let takes = worn.is_swappable() && worn.is_for_players(lookups) && !used && !consumed();
        worn.on().filter(|_| takes)
    }

    fn of_name(name: &str) -> Option<Self> {
        let at = WORN_ON.iter().position(|known| *known == name)?;
        Self::ALL.get(at).copied()
    }

    /// Its number in Set Equipment.
    pub(crate) const fn equipment_slot(self) -> u8 {
        match self {
            Self::MainHand => 0,
            Self::OffHand => 1,
            Self::Feet => 2,
            Self::Legs => 3,
            Self::Chest => 4,
            Self::Head => 5,
            Self::Body => 6,
            Self::Saddle => 7,
        }
    }

    /// Its slot in the menu of the player's own inventory. The main hand has none of its own there,
    /// body and saddle are not shown.
    pub const fn menu_slot(self) -> Option<usize> {
        match self {
            Self::MainHand | Self::Body | Self::Saddle => None,
            _ => Some(self.own_slot(0)),
        }
    }

    /// Its slot for [`crate::InventoryState::own_slot`], with the main hand on the menu slot `selected`.
    pub const fn own_slot(self, selected: usize) -> usize {
        match self {
            Self::MainHand => selected,
            Self::Body => BODY_SLOT,
            Self::Saddle => SADDLE_SLOT,
            Self::Head => 5,
            Self::Chest => 6,
            Self::Legs => 7,
            Self::Feet => 8,
            Self::OffHand => 45,
        }
    }
}

/// The stack's own `equippable` component, `Some(None)` if that of its item was taken away.
pub fn own_equippable(stack: &Slot) -> Option<Option<&Equippable>> {
    let own = stack.added.iter().find_map(|component| match component {
        DataComponent::Equippable(own) => Some(Some(&**own)),
        _ => None,
    });
    own.or_else(|| stack.removed.contains(&EQUIPPABLE_ID).then_some(None))
}

/// How a stack is worn, from the component that counts for it.
#[derive(Debug, Clone, Copy)]
pub enum Worn<'a> {
    /// The stack's own component.
    Own(&'a Equippable),
    /// That of the item, from the game's items report.
    Usual(&'a Value),
}

impl<'a> Worn<'a> {
    /// `None` for a stack that nobody wears.
    pub fn of(item: Option<&'a ItemEntry>, stack: &'a Slot) -> Option<Self> {
        if stack.is_empty() {
            return None;
        }
        if let Some(own) = own_equippable(stack) {
            return own.map(Self::Own);
        }
        let usual = item?.components.get("minecraft:equippable")?;
        Some(Self::Usual(usual))
    }

    /// The same for `items` in the order of their network ids.
    pub fn by_id(items: &'a ItemRegistry, stack: &'a Slot) -> Option<Self> {
        let item = u16::try_from(stack.item_id).ok();
        Self::of(item.and_then(|id| items.item(id)), stack)
    }

    pub fn on(self) -> Option<WornOn> {
        match self {
            Self::Own(own) => WornOn::ALL.get(usize::try_from(own.slot).ok()?).copied(),
            Self::Usual(usual) => WornOn::of_name(usual.get("slot")?.as_str()?),
        }
    }

    /// Whether a use from the hand puts it on.
    pub fn is_swappable(self) -> bool {
        match self {
            Self::Own(own) => own.swappable,
            Self::Usual(usual) => usual.get("swappable") != Some(&Value::Bool(false)),
        }
    }

    /// Whether a click dresses `wearer`, an entity of type `name`, with a stack that has a component
    /// of its own: one that is alive and wears nothing there (`1.21.11-wear-use`, `u22` to `u35`).
    /// What a usual saddle does is part of the recorded answers to clicks on mobs.
    pub fn dresses(self, name: &str, wearer: &Entity, lookups: &RegistryLookups) -> bool {
        matches!(self, Self::Own(own) if own.equip_on_interact)
            && is_living(name)
            && self.is_for(name, lookups)
            && self.on().is_some_and(|on| {
                let now = wearer.equipment.get(&on.equipment_slot());
                now.is_none_or(Slot::is_empty)
            })
    }

    pub fn camera_overlay(self) -> Option<&'a str> {
        match self {
            Self::Own(own) => own.camera_overlay.as_deref(),
            Self::Usual(usual) => usual.get("camera_overlay")?.as_str(),
        }
    }

    /// Whether the entity type `wearer` may wear it.
    pub fn is_for(self, wearer: &str, lookups: &RegistryLookups) -> bool {
        let id = || {
            lookups
                .entity_type_id(wearer)
                .and_then(|id| i32::try_from(id).ok())
        };
        let tagged = |tag: &str| id().is_some_and(|id| lookups.entity_type_in_tag(tag, id));
        let named = |name: &Value| match name.as_str() {
            Some(name) => match name.strip_prefix('#') {
                Some(tag) => tagged(tag),
                None => name == wearer,
            },
            None => false,
        };
        match self {
            Self::Own(own) => match &own.allowed_entities {
                None => true,
                Some(HolderSet::Tag(tag)) => tagged(tag),
                Some(HolderSet::Ids(ids)) => id().is_some_and(|id| ids.contains(&id)),
            },
            Self::Usual(usual) => match usual.get("allowed_entities") {
                None => true,
                Some(Value::Array(names)) => names.iter().any(named),
                Some(name) => named(name),
            },
        }
    }

    pub fn is_for_players(self, lookups: &RegistryLookups) -> bool {
        self.is_for(PLAYER, lookups)
    }
}

/// Whether `worn` cannot be taken off: it has the enchantment `curse`, the Curse of Binding.
pub fn is_bound(worn: &Slot, curse: Option<i32>) -> bool {
    worn.added.iter().any(|component| match component {
        DataComponent::Enchantments(all) => all.iter().any(|(id, _)| Some(*id) == curse),
        _ => false,
    })
}

/// What lies where after a stack was put on by a use from the hand (`1.21.11-wear-use`).
#[derive(Debug, Clone, PartialEq)]
pub struct PutOn {
    pub worn: Slot,
    pub hand: Slot,
    /// The piece worn before, if the rest of the stack keeps the hand.
    pub aside: Slot,
}

impl PutOn {
    /// `used` goes where `now` is worn. `None` if it stays in the hand: the same is worn already, or
    /// something with the Curse of Binding, which holds only outside creative mode.
    pub fn of(used: &Slot, now: &Slot, creative: bool, curse: Option<i32>) -> Option<Self> {
        if same_kind(used, now) || !creative && is_bound(now, curse) {
            return None;
        }
        let with = |count: i32| Slot {
            count,
            ..used.clone()
        };
        let (hand, aside) = if used.count > 1 {
            (with(used.count - i32::from(!creative)), now.clone())
        } else if creative && now.is_empty() {
            (used.clone(), Slot::empty())
        } else {
            (now.clone(), Slot::empty())
        };
        Some(Self {
            worn: with(1),
            hand,
            aside,
        })
    }
}
