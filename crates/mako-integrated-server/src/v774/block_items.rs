//! What a block keeps of the item it was placed from, what the players see of that, and what goes
//! back into the item when it breaks (`1.21.11-item-data`, run 52207784931;
//! `1.21.11-item-names`, run 52210858092).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::{
    DataComponent, ProfileKind, RegistryHolder, ResolvableProfile, Slot,
};
use mako_world_v774::ItemRegistry;

use super::doubled::is_chest;
use super::registries::BANNER_PATTERNS;
use super::special::dye_colour;

/// Under this name the store keeps the parts of the item, which no player is sent.
const ITEM: &str = "mako:item";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keeps {
    Head,
    Banner,
    Pot,
    /// Only the name, which stands above its window.
    Name,
}

fn keeps(block: &str) -> Option<Keeps> {
    if block.ends_with("_head") && block != "piston_head" || block.ends_with("_skull") {
        Some(Keeps::Head)
    } else if block.ends_with("_banner") {
        Some(Keeps::Banner)
    } else if block == "decorated_pot" {
        Some(Keeps::Pot)
    } else if is_chest(block)
        || matches!(
            block,
            "barrel"
                | "beacon"
                | "blast_furnace"
                | "brewing_stand"
                | "dispenser"
                | "dropper"
                | "enchanting_table"
                | "furnace"
                | "hopper"
                | "smoker"
        )
    {
        Some(Keeps::Name)
    } else {
        None
    }
}

/// The other parts of an item are lost in the block, as lore is on the real server.
fn is_kept(keeps: Keeps, part: &DataComponent) -> bool {
    use DataComponent as C;
    match part {
        C::CustomName(_) => keeps != Keeps::Pot,
        C::Profile(_) | C::NoteBlockSound(_) => keeps == Keeps::Head,
        C::BannerPatterns(_) => keeps == Keeps::Banner,
        C::PotDecorations(_) => keeps == Keeps::Pot,
        _ => false,
    }
}

/// The data of a block that was placed from `item`, if there is anything to keep.
pub fn placed(block: &str, item: &Slot, items: &ItemRegistry) -> Option<Nbt> {
    let keeps = keeps(block)?;
    let parts: Vec<DataComponent> = item
        .added
        .iter()
        .filter(|part| is_kept(keeps, part))
        .cloned()
        .collect();
    if parts.is_empty() {
        return None;
    }
    let mut data: Vec<(String, Nbt)> = Vec::new();
    if keeps == Keeps::Banner {
        data.push(("components".into(), Nbt::Compound(Vec::new())));
    }
    for part in &parts {
        let shown = match part {
            DataComponent::CustomName(name) if keeps == Keeps::Head => {
                ("custom_name", name.clone())
            }
            DataComponent::CustomName(name) => ("CustomName", name.clone()),
            DataComponent::Profile(profile) => ("profile", profile_data(profile)),
            DataComponent::NoteBlockSound(sound) => {
                ("note_block_sound", Nbt::String(sound.clone()))
            }
            DataComponent::BannerPatterns(layers) => {
                let layer = |layer: &mako_protocol::v774::slot::BannerPatternLayer| {
                    let RegistryHolder::Registry(id) = layer.pattern else {
                        return None;
                    };
                    let pattern = BANNER_PATTERNS.get(usize::try_from(id).ok()?)?;
                    let colour = dye_colour(layer.color)?;
                    Some(Nbt::Compound(vec![
                        ("color".into(), Nbt::String(colour.into())),
                        ("pattern".into(), Nbt::String((*pattern).into())),
                    ]))
                };
                (
                    "patterns",
                    Nbt::List(layers.iter().filter_map(layer).collect()),
                )
            }
            DataComponent::PotDecorations(sides) => (
                "sherds",
                Nbt::List(sherds(sides, items).map(Nbt::String).into()),
            ),
            _ => continue,
        };
        data.push((shown.0.into(), shown.1));
    }
    let item = Slot {
        count: 1,
        item_id: 0,
        added: parts,
        removed: Vec::new(),
    };
    let mut bytes = Vec::new();
    item.write(&mut bytes).ok()?;
    data.push((ITEM.into(), Nbt::ByteArray(bytes)));
    Some(Nbt::Compound(data))
}

/// The four sides of a pot; one without a sherd is of brick.
fn sherds(sides: &[i32], items: &ItemRegistry) -> [String; 4] {
    std::array::from_fn(|side| {
        let id = sides.get(side).and_then(|id| u16::try_from(*id).ok());
        let name = id.and_then(|id| items.name(id));
        name.unwrap_or("minecraft:brick").to_string()
    })
}

fn profile_data(profile: &ResolvableProfile) -> Nbt {
    let (name, uuid, properties) = match &profile.profile {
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
    let mut data = Vec::new();
    data.extend(name.map(|name| ("name".into(), Nbt::String(name.clone()))));
    data.extend(uuid.map(|uuid| {
        let part = |shift: u32| (uuid >> shift) as u32 as i32;
        ("id".into(), Nbt::IntArray([96, 64, 32, 0].map(part).into()))
    }));
    if !properties.is_empty() {
        let property = |property: &mako_protocol::v774::login::ProfileProperty| {
            let mut entries = vec![
                ("name".into(), Nbt::String(property.name.clone())),
                ("value".into(), Nbt::String(property.value.clone())),
            ];
            let signature = property.signature.clone();
            entries.extend(signature.map(|text| ("signature".into(), Nbt::String(text))));
            Nbt::Compound(entries)
        };
        let list = properties.iter().map(property).collect();
        data.push(("properties".into(), Nbt::List(list)));
    }
    Nbt::Compound(data)
}

/// The data as the players get it.
pub fn shown(data: &Nbt) -> Nbt {
    match data {
        Nbt::Compound(entries) => {
            let sent = entries.iter().filter(|(name, _)| name != ITEM);
            Nbt::Compound(sent.cloned().collect())
        }
        other => other.clone(),
    }
}

/// What the item gets back when the block breaks.
pub fn parts(data: Option<&Nbt>) -> Vec<DataComponent> {
    let Some(Nbt::ByteArray(bytes)) = data.and_then(|data| data.get(ITEM)) else {
        return Vec::new();
    };
    Slot::read(&mut bytes.as_slice()).map_or_else(|_| Vec::new(), |item| item.added)
}

/// The name above the window of a chest.
pub fn name(data: Option<&Nbt>) -> Option<Nbt> {
    data?.get("CustomName").cloned()
}

/// The tools that break a pot into its four sides.
pub fn shatters_pots(tool: &str) -> bool {
    let kinds = ["_sword", "_axe", "_pickaxe", "_shovel", "_hoe"];
    kinds.iter().any(|kind| tool.ends_with(kind))
        || matches!(tool, "minecraft:trident" | "minecraft:mace")
}

/// What a pot falls into.
pub fn shards(parts: &[DataComponent], items: &ItemRegistry) -> Vec<Slot> {
    let sides = parts.iter().find_map(|part| match part {
        DataComponent::PotDecorations(sides) => Some(sides.as_slice()),
        _ => None,
    });
    let shard = |name: String| {
        Some(Slot {
            count: 1,
            item_id: i32::from(items.index(&name)?),
            ..Slot::empty()
        })
    };
    let sides = sherds(sides.unwrap_or_default(), items);
    sides.into_iter().filter_map(shard).collect()
}

#[cfg(test)]
mod tests {
    use mako_protocol::v774::nbt::read_network_nbt;
    use serde_json::Value;

    use super::*;

    /// Items under the numbers they have in the recording.
    fn items() -> ItemRegistry {
        let name = |id: i32| match id {
            1025 => "brick".into(),
            1447 => "arms_up_pottery_sherd".into(),
            1456 => "heart_pottery_sherd".into(),
            _ => format!("item_{id}"),
        };
        ItemRegistry::from_listing((0..1500).map(|id| {
            let name = format!("minecraft:{}", name(id));
            (name, 64, serde_json::Map::new())
        }))
    }

    fn hex(value: &Value) -> Vec<u8> {
        let text = value.as_str().unwrap();
        let byte = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).unwrap();
        (0..text.len()).step_by(2).map(byte).collect()
    }

    /// A stack of one of item 0 with the recorded parts.
    fn item(value: &Value) -> Slot {
        let mut bytes = vec![1, 0];
        bytes.extend(hex(value));
        Slot::read(&mut bytes.as_slice()).unwrap()
    }

    fn sorted(nbt: &Nbt) -> Nbt {
        match nbt {
            Nbt::Compound(entries) => {
                let mut entries: Vec<_> = entries
                    .iter()
                    // Lore and other parts of a banner's item are lost here.
                    .map(|(name, value)| match name.as_str() {
                        "components" => (name.clone(), Nbt::Compound(Vec::new())),
                        _ => (name.clone(), sorted(value)),
                    })
                    .collect();
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                Nbt::Compound(entries)
            }
            Nbt::List(list) => Nbt::List(list.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }

    #[test]
    fn blocks_show_and_give_back_what_the_real_ones_do() {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-item-data/blocks.json"
        );
        let cases: Vec<Value> = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!(cases.len(), 11);
        let items = items();
        for case in &cases {
            let block = case["block"].as_str().unwrap();
            let data = placed(block, &item(&case["item"]), &items).unwrap();
            let theirs = read_network_nbt(&mut hex(&case["data"]).as_slice()).unwrap();
            assert_eq!(sorted(&shown(&data)), sorted(&theirs), "{}", case["case"]);
            assert_eq!(
                parts(Some(&data)),
                item(&case["back"]).added,
                "{}",
                case["case"]
            );
        }
    }

    #[test]
    fn plain_items_and_other_blocks_leave_nothing() {
        let items = items();
        let named = Slot {
            count: 1,
            added: vec![DataComponent::CustomName(Nbt::String("Mine".into()))],
            ..Slot::empty()
        };
        assert!(placed("player_head", &Slot::empty(), &items).is_none());
        assert!(placed("stone", &named, &items).is_none());
        assert!(placed("piston_head", &named, &items).is_none());
        assert!(
            placed("decorated_pot", &named, &items).is_none(),
            "recorded"
        );
        let chest = placed("chest", &named, &items).unwrap();
        assert_eq!(name(Some(&chest)), Some(Nbt::String("Mine".into())));
        assert!(parts(None).is_empty() && name(None).is_none());
    }

    #[test]
    fn a_pot_falls_into_its_sides() {
        let items = items();
        let sides = [DataComponent::PotDecorations(vec![1447, 1025, 1456])];
        let ids = |parts: &[DataComponent]| -> Vec<i32> {
            shards(parts, &items).iter().map(|s| s.item_id).collect()
        };
        assert_eq!(ids(&sides), [1447, 1025, 1456, 1025]);
        assert_eq!(ids(&[]), [1025; 4]);
        assert!(shatters_pots("minecraft:stone_sword") && !shatters_pots("minecraft:stick"));
    }
}
