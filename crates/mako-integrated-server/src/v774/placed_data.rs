//! What a placed block keeps of its item: what of that the item gets back when the block breaks, and
//! what everybody sees of it (`1.21.11-own-block-items`, runs 53168524547 and 53171417460).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::{
    BannerPatternLayer, DataComponent, ProfileKind, RegistryHolder, ResolvableProfile, Slot,
};
use mako_world_v774::{BlockRegistry, ItemRegistry};

use super::block_data::{BANNER, DECORATED_POT, HEAD, kind_of};
use super::doubled::is_chest;
use super::special::dye_colour;

/// In the order of their numbers, as the real server lists them (`1.21.11-inventory`,
/// `banner_patterns.json`).
const PATTERNS: [&str; 43] = [
    "base",
    "border",
    "bricks",
    "circle",
    "creeper",
    "cross",
    "curly_border",
    "diagonal_left",
    "diagonal_right",
    "diagonal_up_left",
    "diagonal_up_right",
    "flow",
    "flower",
    "globe",
    "gradient",
    "gradient_up",
    "guster",
    "half_horizontal",
    "half_horizontal_bottom",
    "half_vertical",
    "half_vertical_right",
    "mojang",
    "piglin",
    "rhombus",
    "skull",
    "small_stripes",
    "square_bottom_left",
    "square_bottom_right",
    "square_top_left",
    "square_top_right",
    "straight_cross",
    "stripe_bottom",
    "stripe_center",
    "stripe_downleft",
    "stripe_downright",
    "stripe_left",
    "stripe_middle",
    "stripe_right",
    "stripe_top",
    "triangle_bottom",
    "triangle_top",
    "triangles_bottom",
    "triangles_top",
];

fn is_hive(block: &str) -> bool {
    matches!(block, "bee_nest" | "beehive")
}

fn is_statue(block: &str) -> bool {
    block.ends_with("copper_golem_statue")
}

fn keeps_its_name(block: &str) -> bool {
    matches!(
        block,
        "barrel"
            | "furnace"
            | "blast_furnace"
            | "smoker"
            | "hopper"
            | "dispenser"
            | "dropper"
            | "brewing_stand"
            | "enchanting_table"
            | "beacon"
    ) || is_chest(block)
        || is_statue(block)
        || matches!(kind_of(block), Some(BANNER | HEAD))
}

/// What the item gets that `block` breaks into, from `placed`, the item it was placed from: what the
/// block's loot table copies. Everything else a block was given is gone.
pub fn handed_back(registry: &BlockRegistry, state: u32, mut placed: Slot) -> Vec<DataComponent> {
    let Some(block) = registry.short_name(state) else {
        return Vec::new();
    };
    let named = keeps_its_name(block);
    let kind = kind_of(block);
    let player = matches!(block, "player_head" | "player_wall_head");
    placed.added.retain(|component| match component {
        DataComponent::CustomName(_) => named,
        DataComponent::ItemName(_)
        | DataComponent::TooltipDisplay(_)
        | DataComponent::BannerPatterns(_)
        | DataComponent::Rarity(_) => kind == Some(BANNER),
        DataComponent::Profile(_) | DataComponent::NoteBlockSound(_) => player,
        DataComponent::PotDecorations(_) => kind == Some(DECORATED_POT),
        DataComponent::Bees(bees) => is_hive(block) && !bees.is_empty(),
        _ => false,
    });
    let property = if is_hive(block) {
        // Without bees it is an item like any other hive.
        (!placed.added.is_empty()).then_some("honey_level")
    } else {
        is_statue(block).then_some("copper_golem_pose")
    };
    if let Some(property) = property
        && let Some(value) = registry.property(state, property)
    {
        let pair = (property.into(), value.into());
        placed.added.push(DataComponent::BlockState(vec![pair]));
    }
    placed.added.sort_by_key(DataComponent::id);
    placed.added
}

/// Whether the block comes back with all its data although a player in Creative broke it.
pub fn survives_creative(block: &str, placed: &Slot) -> bool {
    let bees = |component: &DataComponent| matches!(component, DataComponent::Bees(bees) if !bees.is_empty());
    is_hive(block) && placed.added.iter().any(bees)
}

/// The state a block is placed in by an item that names one.
pub fn placed_state(registry: &BlockRegistry, mut state: u32, item: &Slot) -> u32 {
    for component in &item.added {
        if let DataComponent::BlockState(properties) = component {
            for (key, value) in properties {
                state = registry.with_property(state, key, value).unwrap_or(state);
            }
        }
    }
    state
}

fn text(value: &str) -> Nbt {
    Nbt::String(value.into())
}

fn item_name(id: i32, items: &ItemRegistry) -> Option<Nbt> {
    items.name(u16::try_from(id).ok()?).map(text)
}

/// What everybody is told of a block placed from `item`, which others draw. The real server also
/// sends the rest of a banner's item, which nobody draws.
pub fn shown(block: &str, item: &Slot, items: &ItemRegistry) -> Option<Nbt> {
    let kind = kind_of(block)?;
    if !matches!(kind, BANNER | HEAD | DECORATED_POT) {
        return None;
    }
    let mut data: Vec<(String, Nbt)> = Vec::new();
    for component in &item.added {
        let (key, value) = match (kind, component) {
            (BANNER, DataComponent::CustomName(name)) => ("CustomName", name.clone()),
            (BANNER, DataComponent::BannerPatterns(layers)) => (
                "patterns",
                Nbt::List(layers.iter().filter_map(pattern).collect()),
            ),
            (HEAD, DataComponent::CustomName(name)) => ("custom_name", name.clone()),
            (HEAD, DataComponent::NoteBlockSound(sound)) => ("note_block_sound", text(sound)),
            (HEAD, DataComponent::Profile(owner)) => ("profile", profile(owner)),
            (DECORATED_POT, DataComponent::PotDecorations(sherds)) => {
                let names = sherds.iter().filter_map(|id| item_name(*id, items));
                ("sherds", Nbt::List(names.collect()))
            }
            (DECORATED_POT, DataComponent::Container(held)) => {
                let Some(held) = held.first().filter(|held| !held.is_empty()) else {
                    continue;
                };
                let Some(name) = item_name(held.item_id, items) else {
                    continue;
                };
                let stack = vec![("count".into(), Nbt::Int(held.count)), ("id".into(), name)];
                ("item", Nbt::Compound(stack))
            }
            _ => continue,
        };
        data.push((key.into(), value));
    }
    (!data.is_empty()).then_some(Nbt::Compound(data))
}

/// A pattern that is not one of the game's own is left out: no name stands for it.
fn pattern(layer: &BannerPatternLayer) -> Option<Nbt> {
    let RegistryHolder::Registry(id) = layer.pattern else {
        return None;
    };
    let name = PATTERNS.get(usize::try_from(id).ok()?)?;
    let colour = dye_colour(layer.color)?;
    Some(Nbt::Compound(vec![
        ("color".into(), text(colour)),
        ("pattern".into(), text(&format!("minecraft:{name}"))),
    ]))
}

fn profile(owner: &ResolvableProfile) -> Nbt {
    let (name, uuid, properties) = match &owner.profile {
        ProfileKind::Partial {
            name,
            uuid,
            properties,
        } => (name.as_ref(), *uuid, properties),
        ProfileKind::Complete {
            uuid,
            name,
            properties,
        } => (Some(name), Some(*uuid), properties),
    };
    let mut data: Vec<(String, Nbt)> = Vec::new();
    data.extend(name.map(|name| ("name".into(), text(name))));
    if let Some(uuid) = uuid {
        let word = |part: i32| (uuid >> (32 * part)) as u32 as i32;
        data.push(("id".into(), Nbt::IntArray((0..4).rev().map(word).collect())));
    }
    if !properties.is_empty() {
        let properties = properties.iter().map(|property| {
            let mut data = vec![
                ("name".into(), text(&property.name)),
                ("value".into(), text(&property.value)),
            ];
            let signature = property.signature.as_ref();
            data.extend(signature.map(|signature| ("signature".into(), text(signature))));
            Nbt::Compound(data)
        });
        data.push(("properties".into(), Nbt::List(properties.collect())));
    }
    data.extend(
        owner
            .skin_patch
            .body
            .as_ref()
            .map(|skin| ("texture".into(), text(skin))),
    );
    Nbt::Compound(data)
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::slot::TooltipDisplay;

    use super::*;

    /// A banner hands back more than the recorded one had (the game's loot table `white_banner`).
    #[test]
    fn a_banner_keeps_how_its_item_looks_and_nothing_else() {
        let registry = BlockRegistry::from_blocks_report(
            br#"{"minecraft:white_banner": {"states": [{"id": 0, "default": true}]},
                "minecraft:chest": {"states": [{"id": 1, "default": true}]}}"#,
        )
        .unwrap();
        let text = |text: &str| Nbt::String(text.into());
        let kept = [
            DataComponent::CustomName(text("Mine")),
            DataComponent::ItemName(text("Flag")),
            DataComponent::Rarity(2),
            DataComponent::TooltipDisplay(TooltipDisplay {
                hide_tooltip: false,
                hidden_components: vec![70],
            }),
        ];
        let mut added = vec![DataComponent::Lore(vec![text("Line")])];
        added.extend(kept.iter().rev().cloned());
        added.push(DataComponent::RepairCost(3));
        let placed = Slot {
            count: 1,
            item_id: 1,
            added,
            removed: vec![5],
        };
        assert_eq!(handed_back(&registry, 0, placed.clone()), kept);
        assert_eq!(handed_back(&registry, 1, placed), kept[..1]);
    }
}
