//! Where a stack can be worn: its own `equippable` component decides, and that of its item where the
//! stack has none. A server can make any item wearable, move it to another slot or take that away, so
//! everything that asks for it goes through [`Worn`] (`1.21.11-wear-clicks`, `-wear-creative`,
//! `-wear-use`).

use mako_protocol::v774::slot::{DataComponent, Equippable, HolderSet, Slot};
use serde_json::Value;

use crate::component_form::WORN_ON;
use crate::registry::{ItemEntry, ItemRegistry, RegistryLookups};

/// The number of the `equippable` component, as in [`DataComponent`].
const EQUIPPABLE_ID: i32 = 32;

const PLAYER: &str = "minecraft:player";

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
    const ALL: [Self; 8] = [
        Self::MainHand,
        Self::Feet,
        Self::Legs,
        Self::Chest,
        Self::Head,
        Self::OffHand,
        Self::Body,
        Self::Saddle,
    ];

    fn of_name(name: &str) -> Option<Self> {
        let at = WORN_ON.iter().position(|known| *known == name)?;
        Self::ALL.get(at).copied()
    }

    /// Its slot in the menu of the player's own inventory. The main hand has none of its own there,
    /// body and saddle are not shown.
    pub const fn menu_slot(self) -> Option<usize> {
        match self {
            Self::Head => Some(5),
            Self::Chest => Some(6),
            Self::Legs => Some(7),
            Self::Feet => Some(8),
            Self::OffHand => Some(45),
            Self::MainHand | Self::Body | Self::Saddle => None,
        }
    }

    pub const fn is_armor(self) -> bool {
        matches!(self, Self::Head | Self::Chest | Self::Legs | Self::Feet)
    }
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
        let own = stack.added.iter().find_map(|component| match component {
            DataComponent::Equippable(own) => Some(Self::Own(own)),
            _ => None,
        });
        if own.is_some() || stack.is_empty() || stack.removed.contains(&EQUIPPABLE_ID) {
            return own;
        }
        item?
            .components
            .get("minecraft:equippable")
            .map(Self::Usual)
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

    pub fn camera_overlay(self) -> Option<&'a str> {
        match self {
            Self::Own(own) => own.camera_overlay.as_deref(),
            Self::Usual(usual) => usual.get("camera_overlay")?.as_str(),
        }
    }

    /// Whether the entity type `wearer` may wear it.
    pub fn is_for(self, wearer: &str, lookups: &RegistryLookups) -> bool {
        let id = || lookups.entity_type_id(wearer).and_then(|id| i32::try_from(id).ok());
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
