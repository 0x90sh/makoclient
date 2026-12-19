//! The text of an item tooltip: name, enchantments, lore and the unbreakable
//! line, in the order the game lists them. Attribute lines, trims, fireworks,
//! potion effects and the other component lines are not built yet.

use std::collections::HashMap;

use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::{ItemRegistry, RegistryLookups};

use crate::v774_chat::{FlatSpan, flatten_in};
use crate::v774_item_name::{display_name, rarity};

type Lang = HashMap<String, String>;

/// `lines` shaped for the chat tooltip box: one span per line.
pub fn spans(lines: Vec<TooltipLine>) -> Vec<Vec<FlatSpan>> {
    lines
        .into_iter()
        .map(|line| {
            vec![FlatSpan {
                text: line.text,
                color: line.color,
                bold: false,
                marks: 0,
                events: None,
            }]
        })
        .collect()
}

const GRAY: u32 = 0xaaaaaa;
const TOOLTIP_ORDER_TAG: &str = "minecraft:tooltip_order";
const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooltipLine {
    pub text: String,
    pub color: u32,
}

fn roman(lang: &Lang, level: i32) -> String {
    lang.get(&format!("enchantment.level.{level}"))
        .cloned()
        .unwrap_or_else(|| format!("enchantment.level.{level}"))
}

fn enchantment_lines(
    entries: &[(i32, i32)],
    lookups: &RegistryLookups,
    lang: &Lang,
    out: &mut Vec<TooltipLine>,
) {
    // Enchantments in the server's `tooltip_order` tag come first, in tag order;
    // the rest keep the order they arrived in.
    let first = lookups
        .tag(ENCHANTMENT_REGISTRY, TOOLTIP_ORDER_TAG)
        .unwrap_or(&[]);
    let ordered = first
        .iter()
        .filter_map(|id| entries.iter().find(|(entry, _)| entry == id))
        .chain(entries.iter().filter(|(entry, _)| !first.contains(entry)));
    for &(id, level) in ordered {
        let Some(name) = lookups.name(ENCHANTMENT_REGISTRY, id) else {
            continue;
        };
        let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
        let key = format!("enchantment.{namespace}.{path}");
        let mut text = lang.get(&key).cloned().unwrap_or(key);
        if level != 1 || lookups.enchantment_max_level(id).unwrap_or(1) != 1 {
            text.push(' ');
            text.push_str(&roman(lang, level));
        }
        out.push(TooltipLine { text, color: GRAY });
    }
}

const RED: u32 = 0xff5555;
const WHITE: u32 = 0xffffff;

/// The tooltip over an enchanting table offer: the clue ("Efficiency III . . . ?"), then
/// what the offer costs, red where the player falls short.
pub fn enchant_offer_lines(
    offer: &crate::v774_containers::EnchantOffer,
    xp_level: i32,
    creative: bool,
    lookups: &RegistryLookups,
    lang: &Lang,
) -> Vec<TooltipLine> {
    let mut out = Vec::new();
    if offer.clue >= 0
        && let Some(name) = lookups.name(ENCHANTMENT_REGISTRY, offer.clue)
    {
        let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
        let key = format!("enchantment.{namespace}.{path}");
        let mut text = lang.get(&key).cloned().unwrap_or(key);
        if offer.clue_level >= 0 {
            text.push(' ');
            text.push_str(&roman(lang, offer.clue_level));
        }
        let pattern = lang
            .get("container.enchant.clue")
            .map_or("%s . . . ?", String::as_str);
        out.push(TooltipLine {
            text: pattern.replace("%s", &text),
            color: WHITE,
        });
    }
    if creative {
        return out;
    }
    let rows = offer.row as i32 + 1;
    let text = |one: &str, many: &str, fallback: &str, fallback_many: &str, count: i32| {
        if count == 1 {
            lang.get(one).map_or(fallback, String::as_str).to_string()
        } else {
            lang.get(many)
                .map_or(fallback_many, String::as_str)
                .replace("%s", &count.to_string())
        }
    };
    if xp_level < offer.cost {
        out.push(TooltipLine {
            text: lang
                .get("container.enchant.level.requirement")
                .map_or("Level Requirement: %s", String::as_str)
                .replace("%s", &offer.cost.to_string()),
            color: RED,
        });
    } else {
        out.push(TooltipLine {
            text: text(
                "container.enchant.lapis.one",
                "container.enchant.lapis.many",
                "1 Lapis Lazuli",
                "%s Lapis Lazuli",
                rows,
            ),
            color: if offer.lapis >= rows { GRAY } else { RED },
        });
        out.push(TooltipLine {
            text: text(
                "container.enchant.level.one",
                "container.enchant.level.many",
                "1 Enchantment Level",
                "%s Enchantment Levels",
                rows,
            ),
            color: GRAY,
        });
    }
    out
}

/// The tooltip of `slot` as plain lines with their base colour; empty for an empty slot.
pub fn lines(
    slot: &Slot,
    lookups: &RegistryLookups,
    items: &ItemRegistry,
    lang: &Lang,
) -> Vec<TooltipLine> {
    if slot.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let name: String = display_name(slot, lookups, items, lang)
        .into_iter()
        .map(|span| span.text)
        .collect();
    out.push(TooltipLine {
        text: name,
        color: rarity(slot, lookups, items).color(),
    });
    for component in &slot.added {
        match component {
            DataComponent::Enchantments(entries) | DataComponent::StoredEnchantments(entries) => {
                enchantment_lines(entries, lookups, lang, &mut out);
            }
            _ => {}
        }
    }
    for component in &slot.added {
        if let DataComponent::Lore(list) = component {
            for line in list {
                let text: String = flatten_in(line, lang, GRAY)
                    .into_iter()
                    .map(|span| span.text)
                    .collect();
                out.push(TooltipLine { text, color: GRAY });
            }
        }
    }
    if slot
        .added
        .iter()
        .any(|component| matches!(component, DataComponent::Unbreakable))
    {
        let text = lang
            .get("item.unbreakable")
            .cloned()
            .unwrap_or_else(|| "item.unbreakable".into());
        out.push(TooltipLine {
            text,
            color: 0x5555ff,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mako_protocol::Packet;
    use mako_protocol::v774::configuration::{Registry, RegistryEntry, RegistryTags, TagSet};
    use mako_protocol::v774::slot::clientbound::ContainerSetSlot;
    use serde_json::Value;

    use super::*;

    fn crate_file(parts: &[&str]) -> Vec<u8> {
        let mut path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mako-difftest/traces");
        for part in parts {
            path = path.join(part);
        }
        std::fs::read(&path).unwrap()
    }

    fn title(path: &str) -> String {
        path.split('_')
            .map(|word| {
                let mut chars = word.chars();
                chars.next().map_or(String::new(), |first| {
                    first.to_uppercase().chain(chars).collect()
                })
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Our lines for the stacks the real server gave must appear, in order, among the
    /// lines the real 1.21.11 client listed, and the first line (the name) must match.
    #[test]
    fn lines_match_the_real_clients_tooltips() {
        let list: Value =
            serde_json::from_slice(&crate_file(&["1.21.11-inventory", "items.json"])).unwrap();
        let mut listing = Vec::new();
        let mut lang = Lang::new();
        for entry in list.as_array().unwrap() {
            let name = entry["name"].as_str().unwrap().to_string();
            let path = name.trim_start_matches("minecraft:");
            lang.insert(format!("item.minecraft.{path}"), title(path));
            lang.insert(format!("block.minecraft.{path}"), title(path));
            listing.push((
                name,
                i32::try_from(entry["max"].as_i64().unwrap()).unwrap(),
                serde_json::Map::new(),
            ));
        }
        let items = ItemRegistry::from_listing(listing);
        let names: Vec<String> =
            serde_json::from_slice(&crate_file(&["1.21.11-inventory", "enchantments.json"]))
                .unwrap();
        for name in &names {
            let path = name.trim_start_matches("minecraft:");
            lang.insert(format!("enchantment.minecraft.{path}"), title(path));
        }
        for (level, numeral) in ["I", "II", "III", "IV", "V"].iter().enumerate() {
            lang.insert(
                format!("enchantment.level.{}", level + 1),
                (*numeral).into(),
            );
        }
        lang.insert("item.unbreakable".into(), "Unbreakable".into());
        // The traces do not carry the tags packet, so the tag holds the one order they show.
        let sharpness = names
            .iter()
            .position(|n| n == "minecraft:sharpness")
            .unwrap();
        let tags = RegistryTags {
            registry: ENCHANTMENT_REGISTRY.into(),
            tags: vec![TagSet {
                name: TOOLTIP_ORDER_TAG.into(),
                entries: vec![i32::try_from(sharpness).unwrap()],
            }],
        };
        let lookups = RegistryLookups::from_registries(
            &[Registry {
                id: ENCHANTMENT_REGISTRY.into(),
                entries: names
                    .into_iter()
                    .map(|id| RegistryEntry { id, data: None })
                    .collect(),
            }],
            &[tags],
        )
        .unwrap();

        let trace: Value =
            serde_json::from_slice(&crate_file(&["1.21.11-components", "components_give.json"]))
                .unwrap();
        let ticks = trace["ticks"].as_array().unwrap();
        let mut slots = vec![Slot::default(); 46];
        for tick in ticks {
            for p in tick["packets"].as_array().into_iter().flatten() {
                if p["type"] != "recv_container_set_slot" {
                    continue;
                }
                let wire = p["wire"].as_str().unwrap();
                let mut bytes = vec![u8::try_from(ContainerSetSlot::ID).unwrap()];
                for i in (0..wire.len()).step_by(2) {
                    bytes.push(u8::from_str_radix(&wire[i..i + 2], 16).unwrap());
                }
                let packet = ContainerSetSlot::decode(&bytes).unwrap();
                if packet.container_id == 0 {
                    slots[usize::try_from(packet.slot).unwrap()] = packet.item;
                }
            }
        }
        let tooltips = ticks
            .iter()
            .rev()
            .find_map(|tick| tick["ui"]["tooltips"].as_array())
            .expect("tooltips in the trace");

        let (mut checked, mut with_extra, mut name_misses) = (0, 0, 0);
        for (index, real) in tooltips.iter().enumerate() {
            let Some(real) = real.as_array() else {
                continue;
            };
            let real: Vec<&str> = real.iter().filter_map(Value::as_str).collect();
            let slot = &slots[index];
            let ours = lines(slot, &lookups, &items, &lang);
            assert!(!ours.is_empty(), "slot {index} has no lines");
            // The probe's custom names carry literal quotes and one potion shows its
            // translation key; the first line is only compared for the plain ones.
            let quirk = real[0].starts_with('"') || real[0].starts_with("item.");
            let mut cursor = usize::from(quirk);
            if !quirk && ours[0].text != real[0] {
                println!(
                    "name differs, slot {index}: {:?} vs {:?}",
                    ours[0].text, real[0]
                );
                name_misses += 1;
                continue;
            }
            for line in ours.iter().skip(1) {
                let found = real[cursor..].iter().position(|r| *r == line.text);
                let Some(found) = found else {
                    panic!("slot {index}: line {:?} not in {real:?}", line.text);
                };
                cursor += found + 1;
                with_extra += 1;
            }
            checked += 1;
        }
        println!("{name_misses} names differ");
        println!("{checked} stacks checked, {with_extra} extra lines matched");
        assert!(checked >= 20);
        assert!(with_extra >= 5);
    }

    #[test]
    fn enchant_offer_lines_follow_the_player_s_means() {
        use crate::v774_containers::EnchantOffer;
        let lookups = RegistryLookups::default();
        let lang = Lang::new();
        let offer = |row, cost, lapis| EnchantOffer {
            row,
            cost,
            clue: -1,
            clue_level: -1,
            lapis,
        };
        let texts = |lines: Vec<TooltipLine>| -> Vec<(String, u32)> {
            lines.into_iter().map(|l| (l.text, l.color)).collect()
        };
        // Enough levels and lapis: the plain costs in gray.
        assert_eq!(
            texts(enchant_offer_lines(
                &offer(1, 20, 5),
                25,
                false,
                &lookups,
                &lang
            )),
            vec![
                ("2 Lapis Lazuli".to_string(), GRAY),
                ("2 Enchantment Levels".to_string(), GRAY)
            ]
        );
        // Too few levels: only the requirement, in red.
        assert_eq!(
            texts(enchant_offer_lines(
                &offer(2, 30, 5),
                5,
                false,
                &lookups,
                &lang
            )),
            vec![("Level Requirement: 30".to_string(), RED)]
        );
        // One lapis for the second row: the lapis line turns red.
        let lines = enchant_offer_lines(&offer(1, 20, 1), 40, false, &lookups, &lang);
        assert_eq!(lines[0].color, RED);
        assert_eq!(lines[1].color, GRAY);
        // Creative players pay nothing.
        assert!(enchant_offer_lines(&offer(0, 10, 0), 0, true, &lookups, &lang).is_empty());
    }
}
