//! The text of an item tooltip: name, the lines of the components that show one
//! (potion effects, fireworks, books, containers, trims, banners, ...),
//! enchantments, lore, attribute changes, `Unbreakable` and the block lists, in
//! the order the real client prints them.

use std::collections::HashMap;

use mako_protocol::v774::login::ProfileProperty;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::{
    ArmorTrim, AttributeModifierEntry, BannerPatternLayer, CustomModelData, DataComponent,
    ModifierDisplay, PaintingVariantData, PlayerSkinPatch, PotionContents, ProfileKind,
    RegistryHolder, ResolvableProfile, Slot, TooltipDisplay,
};
use mako_world_v774::{ItemRegistry, RegistryLookups};

use crate::v774_chat::{
    FlatSpan, MARK_ITALIC, coded_spans_in, fill_line, flatten_in, flatten_marked, flatten_with,
};
use crate::v774_item_name::{bare_name, defaults, display_name, rarity, registry_name};

type Lang = HashMap<String, String>;

/// One line of a tooltip: every part has looks of its own.
pub type TooltipLine = Vec<FlatSpan>;

/// A line in one colour, but for the colour codes a language file can have.
pub fn line(text: String, color: u32) -> TooltipLine {
    coded_spans_in(&text, color, 0)
}

fn slanted(text: String, color: u32) -> TooltipLine {
    coded_spans_in(&text, color, MARK_ITALIC)
}

const GRAY: u32 = 0xaaaaaa;
const TOOLTIP_ORDER_TAG: &str = "minecraft:tooltip_order";
const CURSE_TAG: &str = "minecraft:curse";
const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";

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
        out.extend(enchantment_name(id, level, lookups, lang));
    }
}

/// An enchantment and its level, as items, books and the enchanting table name it: red for a curse
/// and gray for the others where the server's text sets no colour. The level takes the looks of the
/// whole text (runs 52968647899 and 52969282978).
fn enchantment_name(
    id: i32,
    level: i32,
    lookups: &RegistryLookups,
    lang: &Lang,
) -> Option<TooltipLine> {
    let name = lookups.name(ENCHANTMENT_REGISTRY, id)?;
    let curses = lookups.tag(ENCHANTMENT_REGISTRY, CURSE_TAG);
    let curse = curses.is_some_and(|curses| curses.contains(&id));
    let color = if curse { RED } else { GRAY };
    let mut more = String::new();
    if level != 1 || lookups.enchantment_max_level(id).unwrap_or(1) != 1 {
        more = format!(" {}", roman(lang, level));
    }
    let text = lookups.enchantment_text(id).cloned().unwrap_or_else(|| {
        let (namespace, path) = split_name(name);
        let key = format!("enchantment.{namespace}.{path}");
        Nbt::Compound(vec![("translate".into(), Nbt::String(key))])
    });
    Some(flatten_with(&text, lang, color, &more))
}

/// The stack a chat `show_item` hover describes, with the components its tooltip reads.
/// `None` for an item the registry does not know. Anything unreadable is left out.
pub fn hover_stack(
    id: &str,
    count: i32,
    components: Option<&Nbt>,
    lookups: &RegistryLookups,
    items: &ItemRegistry,
) -> Option<Slot> {
    let item_id = items.index(&full_name(id)).map(i32::from)?;
    let mut added = Vec::new();
    if let Some(Nbt::Compound(entries)) = components {
        for (key, value) in entries {
            let component = match key.strip_prefix("minecraft:").unwrap_or(key) {
                "custom_name" => Some(DataComponent::CustomName(value.clone())),
                "item_name" => Some(DataComponent::ItemName(value.clone())),
                "lore" => match value {
                    Nbt::List(lines) => Some(DataComponent::Lore(
                        lines.iter().take(MAX_HOVER_LORE).cloned().collect(),
                    )),
                    _ => None,
                },
                "enchantments" => Some(DataComponent::Enchantments(levels(value, lookups))),
                "stored_enchantments" => {
                    Some(DataComponent::StoredEnchantments(levels(value, lookups)))
                }
                "damage" => whole(value).map(DataComponent::Damage),
                "max_damage" => whole(value).map(DataComponent::MaxDamage),
                "unbreakable" => Some(DataComponent::Unbreakable),
                "rarity" => value
                    .as_str()
                    .and_then(|name| {
                        ["common", "uncommon", "rare", "epic"]
                            .iter()
                            .position(|rarity| *rarity == name)
                    })
                    .map(|rarity| DataComponent::Rarity(rarity as i32)),
                "dyed_color" => {
                    whole(value.get("rgb").unwrap_or(value)).map(DataComponent::DyedColor)
                }
                "tooltip_display" => Some(DataComponent::TooltipDisplay(TooltipDisplay {
                    hide_tooltip: value.get("hide_tooltip").and_then(whole) == Some(1),
                    hidden_components: Vec::new(),
                })),
                "potion_contents" => {
                    let potion = value.get("potion").unwrap_or(value).as_str();
                    Some(DataComponent::PotionContents(Box::new(PotionContents {
                        potion_id: potion
                            .and_then(|name| registry_id(lookups, POTION_REGISTRY, name)),
                        custom_color: value.get("custom_color").and_then(whole),
                        custom_effects: Vec::new(),
                        custom_name: None,
                    })))
                }
                "enchantment_glint_override" => {
                    whole(value).map(|on| DataComponent::EnchantmentGlintOverride(on != 0))
                }
                "banner_patterns" => Some(DataComponent::BannerPatterns(layers(value, lookups))),
                "item_model" => value
                    .as_str()
                    .map(|name| DataComponent::ItemModel(full_name(name))),
                "custom_model_data" => {
                    Some(DataComponent::CustomModelData(Box::new(model_data(value))))
                }
                "trim" => trim(value, lookups),
                "profile" => Some(DataComponent::Profile(Box::new(profile(value)))),
                "attribute_modifiers" => Some(DataComponent::AttributeModifiers(modifiers(
                    value.get("modifiers").unwrap_or(value),
                    lookups,
                ))),
                _ => None,
            };
            added.extend(component);
        }
    }
    Some(Slot {
        count: count.max(1),
        item_id,
        added,
        removed: Vec::new(),
    })
}

fn model_data(value: &Nbt) -> CustomModelData {
    fn list<T>(value: &Nbt, key: &str, read: impl Fn(&Nbt) -> Option<T>) -> Vec<T> {
        match value.get(key) {
            Some(Nbt::List(entries)) => entries.iter().filter_map(read).collect(),
            Some(Nbt::IntArray(entries)) => {
                entries.iter().filter_map(|v| read(&Nbt::Int(*v))).collect()
            }
            Some(Nbt::ByteArray(entries)) => entries
                .iter()
                .filter_map(|v| read(&Nbt::Byte(*v as i8)))
                .collect(),
            _ => Vec::new(),
        }
    }
    CustomModelData {
        floats: list(value, "floats", |v| decimal(v).map(|v| v as f32)),
        flags: list(value, "flags", |v| whole(v).map(|v| v != 0)),
        strings: list(value, "strings", |v| v.as_str().map(str::to_string)),
        colors: list(value, "colors", whole),
    }
}

fn trim(value: &Nbt, lookups: &RegistryLookups) -> Option<DataComponent> {
    let id = |key: &str, registry| registry_id(lookups, registry, value.get(key)?.as_str()?);
    Some(DataComponent::Trim(Box::new(ArmorTrim {
        material: RegistryHolder::Registry(id("material", TRIM_MATERIAL_REGISTRY)?),
        pattern: RegistryHolder::Registry(id("pattern", TRIM_PATTERN_REGISTRY)?),
    })))
}

/// A head's profile: a name alone, or the id, name, properties and textures of its own.
pub(crate) fn profile(value: &Nbt) -> ResolvableProfile {
    let text = |key: &str| value.get(key).and_then(Nbt::as_str).map(str::to_string);
    let uuid = match value.get("id") {
        Some(Nbt::IntArray(words)) if words.len() == 4 => Some(
            words
                .iter()
                .fold(0, |id, word| id << 32 | u128::from(*word as u32)),
        ),
        _ => None,
    };
    let properties = match value.get("properties") {
        Some(Nbt::List(list)) => list.as_slice(),
        _ => &[],
    }
    .iter()
    .take(MAX_PROFILE_PROPERTIES)
    .filter_map(|property| {
        let text = |key: &str| property.get(key).and_then(Nbt::as_str).map(str::to_string);
        Some(ProfileProperty {
            name: text("name")?,
            value: text("value")?,
            signature: text("signature"),
        })
    })
    .collect();
    ResolvableProfile {
        profile: ProfileKind::Partial {
            name: value.as_str().map(str::to_string).or_else(|| text("name")),
            uuid,
            properties,
        },
        skin_patch: PlayerSkinPatch {
            body: text("texture"),
            cape: text("cape"),
            elytra: text("elytra"),
            model: text("model").map(|model| i32::from(model == "slim")),
        },
    }
}

/// The layers of a banner, by their names. A pattern written out in the item is left out.
fn layers(value: &Nbt, lookups: &RegistryLookups) -> Vec<BannerPatternLayer> {
    let Nbt::List(list) = value else {
        return Vec::new();
    };
    list.iter()
        .take(MAX_HOVER_LORE)
        .filter_map(|layer| {
            let pattern = layer.get("pattern")?.as_str()?;
            let pattern = registry_id(lookups, BANNER_PATTERN_REGISTRY, pattern)?;
            let color = layer.get("color")?.as_str()?;
            let color = DYES.iter().position(|dye| *dye == color)?;
            Some(BannerPatternLayer {
                pattern: RegistryHolder::Registry(pattern),
                color: color as i32,
            })
        })
        .collect()
}

/// A hover lists no more lore than the game lets an item carry.
const MAX_HOVER_LORE: usize = 256;
const MAX_PROFILE_PROPERTIES: usize = 16;
/// Past any registry a server sends; the lookup stops at the first missing id anyway.
const MAX_REGISTRY_IDS: i32 = 4096;

fn full_name(id: &str) -> String {
    if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    }
}

fn registry_id(lookups: &RegistryLookups, registry: &str, name: &str) -> Option<i32> {
    let name = full_name(name);
    (0..MAX_REGISTRY_IDS)
        .map_while(|id| lookups.name(registry, id).map(|found| (id, found)))
        .find(|(_, found)| *found == name)
        .map(|(id, _)| id)
}

fn whole(value: &Nbt) -> Option<i32> {
    match value {
        Nbt::Byte(v) => Some(i32::from(*v)),
        Nbt::Short(v) => Some(i32::from(*v)),
        Nbt::Int(v) => Some(*v),
        Nbt::Long(v) => i32::try_from(*v).ok(),
        _ => None,
    }
}

fn decimal(value: &Nbt) -> Option<f64> {
    match value {
        Nbt::Float(v) => Some(f64::from(*v)),
        Nbt::Double(v) => Some(*v),
        other => whole(other).map(f64::from),
    }
}

/// `{name: level}`, or the same under `levels`.
fn levels(value: &Nbt, lookups: &RegistryLookups) -> Vec<(i32, i32)> {
    let Nbt::Compound(entries) = value.get("levels").unwrap_or(value) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|(name, level)| {
            Some((
                registry_id(lookups, ENCHANTMENT_REGISTRY, name)?,
                whole(level)?,
            ))
        })
        .collect()
}

fn modifiers(value: &Nbt, lookups: &RegistryLookups) -> Vec<AttributeModifierEntry> {
    let Nbt::List(list) = value else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let text = |key: &str| entry.get(key).and_then(Nbt::as_str);
            let slot = text("slot").unwrap_or("any");
            Some(AttributeModifierEntry {
                attribute_id: registry_id(lookups, ATTRIBUTE_REGISTRY, text("type")?)?,
                id: text("id").unwrap_or_default().to_string(),
                value: entry.get("amount").and_then(decimal)?,
                operation: match text("operation") {
                    Some("add_multiplied_base") => 1,
                    Some("add_multiplied_total") => 2,
                    _ => 0,
                },
                slot: ATTRIBUTE_SLOTS.iter().position(|name| *name == slot)? as i32,
                display: ModifierDisplay::Default,
            })
        })
        .collect()
}

const RED: u32 = 0xff5555;
const WHITE: u32 = 0xffffff;

/// The tooltip over an enchanting table offer, as the real client shows it (frames of run
/// 50489123115): nothing when the offer has no clue; else the clue ("Efficiency III . . . ?",
/// the name as on an item and the dots and question mark white), for a player who is not in creative an
/// empty line and then either the level requirement in red when the levels fall short, or the
/// lapis and level costs, gray, the lapis red when the player has too little. Every plain line
/// is gray (168,168,168 in the real frames).
pub fn enchant_offer_lines(
    offer: &crate::v774_containers::EnchantOffer,
    xp_level: i32,
    creative: bool,
    lookups: &RegistryLookups,
    lang: &Lang,
) -> Vec<Vec<FlatSpan>> {
    let span = |text: String, color: u32| FlatSpan {
        text,
        color,
        bold: false,
        marks: 0,
        events: None,
        look: None,
    };
    let mut out = Vec::new();
    let Some(name) = enchantment_name(offer.clue, offer.clue_level, lookups, lang) else {
        return out;
    };
    let pattern = lang
        .get("container.enchant.clue")
        .map_or("%s . . . ?", String::as_str);
    out.push(fill_line(pattern, &[name], WHITE));
    if creative {
        return out;
    }
    out.push(vec![span(String::new(), GRAY)]);
    let rows = offer.row as i32 + 1;
    let counted = |one: &str, many: &str, fallback: &str, fallback_many: &str| {
        if rows == 1 {
            lang.get(one).map_or(fallback, String::as_str).to_string()
        } else {
            lang.get(many)
                .map_or(fallback_many, String::as_str)
                .replace("%s", &rows.to_string())
        }
    };
    if xp_level < offer.cost {
        out.push(vec![span(
            lang.get("container.enchant.level.requirement")
                .map_or("Level Requirement: %s", String::as_str)
                .replace("%s", &offer.cost.to_string()),
            RED,
        )]);
    } else {
        out.push(vec![span(
            counted(
                "container.enchant.lapis.one",
                "container.enchant.lapis.many",
                "1 Lapis Lazuli",
                "%s Lapis Lazuli",
            ),
            if offer.lapis >= rows { GRAY } else { RED },
        )]);
        out.push(vec![span(
            counted(
                "container.enchant.level.one",
                "container.enchant.level.many",
                "1 Enchantment Level",
                "%s Enchantment Levels",
            ),
            GRAY,
        )]);
    }
    out
}

const BLUE: u32 = 0x5555ff;
const YELLOW: u32 = 0xffff55;
const DARK_PURPLE: u32 = 0xaa00aa;

/// The colour of a trim material's name (Minecraft Wiki, Armor Trim; gold measured on the real
/// client's frame, the others not yet).
fn trim_material_color(material: &str) -> u32 {
    match material {
        "amethyst" => 0x9a5cc6,
        "copper" => 0xb4684d,
        "diamond" => 0x6eecd2,
        "emerald" => 0x11a036,
        "gold" => 0xdeb12d,
        "iron" => 0xececec,
        "lapis" => 0x416e97,
        "netherite" => 0x625859,
        "quartz" => 0xe3d4c4,
        "redstone" => 0x971607,
        "resin" => 0xfc7812,
        _ => GRAY,
    }
}
const DARK_GREEN: u32 = 0x00aa00;
const DARK_GRAY: u32 = 0x555555;

const COMPONENT_UNBREAKABLE: i32 = 4;
const COMPONENT_CAN_PLACE: i32 = 14;
const COMPONENT_CAN_BREAK: i32 = 15;
const COMPONENT_ATTRIBUTES: i32 = 16;
const COMPONENT_ENCHANTMENTS: i32 = 13;
const COMPONENT_LORE: i32 = 11;
const COMPONENT_POTION: i32 = 49;
const COMPONENT_OMINOUS: i32 = 61;
const COMPONENT_STORED_ENCHANTMENTS: i32 = 41;

const ATTRIBUTE_REGISTRY: &str = "minecraft:attribute";
const EFFECT_REGISTRY: &str = "minecraft:mob_effect";
const POTION_REGISTRY: &str = "minecraft:potion";
const TRIM_PATTERN_REGISTRY: &str = "minecraft:trim_pattern";
const TRIM_MATERIAL_REGISTRY: &str = "minecraft:trim_material";
const BANNER_PATTERN_REGISTRY: &str = "minecraft:banner_pattern";
const INSTRUMENT_REGISTRY: &str = "minecraft:instrument";

/// `DyeColor` ids in the order the protocol numbers them.
pub(crate) const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// The colour a dye gives a firework star (Minecraft Wiki, Dye: firework colours), `DYES` order.
const FIREWORK_COLORS: [i32; 16] = [
    0x00f0_f0f0,
    0x00ee_7e44,
    0x00c3_4aad,
    0x0066_99d3,
    0x00fa_c82a,
    0x0041_cd34,
    0x00d8_6b98,
    0x0040_4040,
    0x00ab_abab,
    0x0028_6e8f,
    0x007b_2fbe,
    0x0025_4eb1,
    0x0051_3023,
    0x003b_511a,
    0x00b3_312c,
    0x001d_1d21,
];

/// Pattern names by packed id (wire value): low byte 0 small shape / 1 large shape, the next
/// byte the pattern within the shape. Names are the real client's lines for the oracle's fish.
const TROPICAL_PATTERNS_SMALL: [&str; 6] =
    ["kob", "sunstreak", "snooper", "dasher", "brinely", "spotty"];
const TROPICAL_PATTERNS_LARGE: [&str; 6] = [
    "flopper",
    "stripey",
    "glitter",
    "blockfish",
    "betty",
    "clayfish",
];

fn tropical_pattern(id: i32) -> Option<&'static str> {
    let (shape, index) = (id & 0xff, usize::try_from(id >> 8).ok()?);
    match shape {
        0 => TROPICAL_PATTERNS_SMALL.get(index).copied(),
        1 => TROPICAL_PATTERNS_LARGE.get(index).copied(),
        _ => None,
    }
}

const TROPICAL_PREDEFINED: [(&str, &str, &str); 22] = [
    ("stripey", "orange", "gray"),
    ("flopper", "gray", "gray"),
    ("flopper", "gray", "blue"),
    ("clayfish", "white", "gray"),
    ("sunstreak", "blue", "gray"),
    ("kob", "orange", "white"),
    ("spotty", "pink", "light_blue"),
    ("blockfish", "purple", "yellow"),
    ("clayfish", "white", "red"),
    ("spotty", "white", "yellow"),
    ("glitter", "white", "gray"),
    ("clayfish", "white", "orange"),
    ("dasher", "cyan", "pink"),
    ("brinely", "lime", "light_blue"),
    ("betty", "red", "white"),
    ("snooper", "gray", "red"),
    ("blockfish", "red", "white"),
    ("flopper", "white", "yellow"),
    ("kob", "red", "white"),
    ("sunstreak", "gray", "white"),
    ("dasher", "cyan", "yellow"),
    ("flopper", "yellow", "yellow"),
];

const ATTRIBUTE_SLOTS: [&str; 11] = [
    "any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body",
    "saddle",
];

/// The effects of each potion: (effect, duration in ticks, amplifier). Instant effects have a
/// duration of 1 (Minecraft Wiki, Potion).
fn potion_effects(name: &str) -> &'static [(&'static str, i32, i32)] {
    match name {
        "night_vision" => &[("night_vision", 3600, 0)],
        "long_night_vision" => &[("night_vision", 9600, 0)],
        "invisibility" => &[("invisibility", 3600, 0)],
        "long_invisibility" => &[("invisibility", 9600, 0)],
        "leaping" => &[("jump_boost", 3600, 0)],
        "long_leaping" => &[("jump_boost", 9600, 0)],
        "strong_leaping" => &[("jump_boost", 1800, 1)],
        "fire_resistance" => &[("fire_resistance", 3600, 0)],
        "long_fire_resistance" => &[("fire_resistance", 9600, 0)],
        "swiftness" => &[("speed", 3600, 0)],
        "long_swiftness" => &[("speed", 9600, 0)],
        "strong_swiftness" => &[("speed", 1800, 1)],
        "slowness" => &[("slowness", 1800, 0)],
        "long_slowness" => &[("slowness", 4800, 0)],
        "strong_slowness" => &[("slowness", 400, 3)],
        "turtle_master" => &[("slowness", 400, 3), ("resistance", 400, 2)],
        "long_turtle_master" => &[("slowness", 800, 3), ("resistance", 800, 2)],
        "strong_turtle_master" => &[("slowness", 400, 5), ("resistance", 400, 3)],
        "water_breathing" => &[("water_breathing", 3600, 0)],
        "long_water_breathing" => &[("water_breathing", 9600, 0)],
        "healing" => &[("instant_health", 1, 0)],
        "strong_healing" => &[("instant_health", 1, 1)],
        "harming" => &[("instant_damage", 1, 0)],
        "strong_harming" => &[("instant_damage", 1, 1)],
        "poison" => &[("poison", 900, 0)],
        "long_poison" => &[("poison", 1800, 0)],
        "strong_poison" => &[("poison", 432, 1)],
        "regeneration" => &[("regeneration", 900, 0)],
        "long_regeneration" => &[("regeneration", 1800, 0)],
        "strong_regeneration" => &[("regeneration", 450, 1)],
        "strength" => &[("strength", 3600, 0)],
        "long_strength" => &[("strength", 9600, 0)],
        "strong_strength" => &[("strength", 1800, 1)],
        "weakness" => &[("weakness", 1800, 0)],
        "long_weakness" => &[("weakness", 4800, 0)],
        "luck" => &[("luck", 6000, 0)],
        "slow_falling" => &[("slow_falling", 1800, 0)],
        "long_slow_falling" => &[("slow_falling", 4800, 0)],
        "wind_charged" => &[("wind_charged", 3600, 0)],
        "weaving" => &[("weaving", 3600, 0)],
        "oozing" => &[("oozing", 3600, 0)],
        "infested" => &[("infested", 3600, 0)],
        _ => &[],
    }
}

/// The colour of a potion: its custom colour, else the effects' colours averaged by amplifier + 1
/// (Minecraft Wiki, Potion; no effects is the water colour 0x385DC6).
pub fn potion_color(
    contents: &mako_protocol::v774::slot::PotionContents,
    lookups: &RegistryLookups,
) -> u32 {
    const WATER: u32 = 0x385dc6;
    if let Some(color) = contents.custom_color {
        return color as u32 & 0xff_ffff;
    }
    let (mut sum, mut weight) = ([0u32; 3], 0u32);
    let mut add = |name: &str, amplifier: i32| {
        let color = crate::v774_effect_colors::effect_color(&format!("minecraft:{name}"));
        let w = (amplifier + 1).max(1) as u32;
        sum[0] += w * ((color >> 16) & 0xff);
        sum[1] += w * ((color >> 8) & 0xff);
        sum[2] += w * (color & 0xff);
        weight += w;
    };
    if let Some(base) = contents
        .potion_id
        .and_then(|id| lookups.name(POTION_REGISTRY, id))
    {
        for (effect, _, amplifier) in potion_effects(base.trim_start_matches("minecraft:")) {
            add(effect, *amplifier);
        }
    }
    for custom in &contents.custom_effects {
        if let Some(effect) = lookups.name(EFFECT_REGISTRY, custom.id) {
            add(
                effect.trim_start_matches("minecraft:"),
                custom.details.amplifier,
            );
        }
    }
    if weight == 0 {
        return WATER;
    }
    (sum[0] / weight) << 16 | (sum[1] / weight) << 8 | (sum[2] / weight)
}

fn effect_is_instant(path: &str) -> bool {
    matches!(path, "instant_health" | "instant_damage")
}

fn effect_is_harmful(path: &str) -> bool {
    matches!(
        path,
        "slowness"
            | "mining_fatigue"
            | "instant_damage"
            | "nausea"
            | "blindness"
            | "hunger"
            | "weakness"
            | "poison"
            | "wither"
            | "levitation"
            | "unluck"
            | "darkness"
            | "infested"
            | "oozing"
            | "weaving"
            | "wind_charged"
    )
}

/// What an effect does to attributes per level: (attribute, amount, operation).
fn effect_modifier(path: &str) -> Option<(&'static str, f64, i32)> {
    Some(match path {
        "speed" => ("movement_speed", 0.2, 2),
        "slowness" => ("movement_speed", -0.15, 2),
        "haste" => ("attack_speed", 0.1, 2),
        "mining_fatigue" => ("attack_speed", -0.1, 2),
        "strength" => ("attack_damage", 3.0, 0),
        "weakness" => ("attack_damage", -4.0, 0),
        "health_boost" => ("max_health", 4.0, 0),
        "absorption" => ("max_absorption", 4.0, 0),
        "luck" => ("luck", 1.0, 0),
        "unluck" => ("luck", -1.0, 0),
        "invisibility" => ("waypoint_transmit_range", -1.0, 2),
        "jump_boost" => ("safe_fall_distance", 1.0, 0),
        _ => return None,
    })
}

fn tr(lang: &Lang, key: &str) -> String {
    lang.get(key).cloned().unwrap_or_else(|| key.to_string())
}

fn split_name(name: &str) -> (&str, &str) {
    name.split_once(':').unwrap_or(("minecraft", name))
}

/// `#.##`: up to two decimals, no trailing zeros.
fn number(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let mut text = format!("{rounded:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" { "0".into() } else { text }
}

/// A duration the way potion lines show it: `mm:ss`, or `hh:mm:ss` from an hour on.
fn duration_text(ticks: i64) -> String {
    let seconds = ticks.max(0) / 20;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn effect_line(
    path: &str,
    ticks: i32,
    amplifier: i32,
    scale: f32,
    lang: &Lang,
    out: &mut Vec<TooltipLine>,
) {
    let (namespace, path) = split_name(path);
    let mut text = tr(lang, &format!("effect.{namespace}.{path}"));
    if amplifier > 0 {
        text.push(' ');
        text.push_str(&tr(lang, &format!("potion.potency.{amplifier}")));
    }
    if !(effect_is_instant(path) && ticks == 1) {
        let shown = if ticks < 0 {
            tr(lang, "effect.duration.infinite")
        } else {
            duration_text((f64::from(ticks) * f64::from(scale)).floor() as i64)
        };
        text = format!("{text} ({shown})");
    }
    let color = if effect_is_harmful(path) { RED } else { BLUE };
    out.push(line(text, color));
}

/// One attribute change as a line: `+3 Armor`, `-4 Attack Damage`, `+40% Speed`, and the
/// base values of weapons as ` 7 Attack Damage` in dark green.
fn modifier_line(
    attribute: &str,
    amount: f64,
    operation: i32,
    base: Option<f64>,
    lang: &Lang,
) -> Option<TooltipLine> {
    let (_, path) = split_name(attribute);
    let name = tr(lang, &format!("attribute.name.{path}"));
    let (mut value, percent) = match operation {
        0 => (amount, false),
        _ => (amount * 100.0, true),
    };
    if let Some(base) = base {
        let text = format!("{} {name}", number(value + base));
        return Some(line(format!(" {text}"), DARK_GREEN));
    }
    if path == "knockback_resistance" && !percent {
        value *= 10.0;
    }
    if value == 0.0 {
        return None;
    }
    let negative = value < 0.0;
    let kind = if percent { 1 } else { 0 };
    let key = format!(
        "attribute.modifier.{}.{kind}",
        if negative { "take" } else { "plus" }
    );
    let fallback = match (negative, percent) {
        (false, false) => "+%s %s",
        (true, false) => "-%s %s",
        (false, true) => "+%s%% %s",
        (true, true) => "-%s%% %s",
    };
    let text = lang
        .get(&key)
        .map_or(fallback, String::as_str)
        .replacen("%s", &number(value.abs()), 1)
        .replacen("%s", &name, 1)
        .replace("%%", "%");
    // More of some is worse, and some are neither (`1.21.11-shots-tooltip-attributes`, run
    // 52150788460).
    let color = match path {
        "burning_time" | "fall_damage_multiplier" => [BLUE, RED],
        "gravity" | "scale" | "waypoint_receive_range" | "waypoint_transmit_range" => [GRAY; 2],
        _ => [RED, BLUE],
    }[usize::from(!negative)];
    Some(line(text, color))
}

fn component(slot: &Slot, id: i32) -> Option<&DataComponent> {
    slot.added.iter().find(|c| c.id() == id)
}

/// What an item has by itself and its tooltip tells: the song of a disc, the flight of a rocket. The
/// server only sends what differs.
fn own_components(
    slot: &Slot,
    lookups: &RegistryLookups,
    items: &ItemRegistry,
) -> Vec<DataComponent> {
    use mako_protocol::v774::slot::{EitherHolder, Fireworks};

    let Some(defaults) = defaults(slot, lookups, items) else {
        return Vec::new();
    };
    let value = |name: &str| defaults.get(&format!("minecraft:{name}"));
    let whole = |value: &serde_json::Value| i32::try_from(value.as_i64()?).ok();
    let entry = |registry: &str, name: &str| {
        let id = lookups
            .id(registry, name)
            .and_then(|id| i32::try_from(id).ok());
        id.ok_or_else(|| name.to_string())
    };
    let parts = [
        value("instrument").and_then(|name| {
            let holder = match entry(INSTRUMENT_REGISTRY, name.as_str()?) {
                Ok(id) => EitherHolder::Holder(RegistryHolder::Registry(id)),
                Err(name) => EitherHolder::Key(name),
            };
            Some(DataComponent::Instrument(Box::new(holder)))
        }),
        value("ominous_bottle_amplifier")
            .and_then(whole)
            .map(DataComponent::OminousBottleAmplifier),
        value("jukebox_playable").and_then(|name| {
            let holder = match entry("minecraft:jukebox_song", name.as_str()?) {
                Ok(id) => EitherHolder::Holder(RegistryHolder::Registry(id)),
                Err(name) => EitherHolder::Key(name),
            };
            Some(DataComponent::JukeboxPlayable(Box::new(holder)))
        }),
        value("fireworks").and_then(|fireworks| {
            Some(DataComponent::Fireworks(Box::new(Fireworks {
                flight_duration: whole(fireworks.get("flight_duration")?)?,
                explosions: Vec::new(),
            })))
        }),
        value("block_state").and_then(|state| {
            let level = state.get("honey_level")?.as_str()?;
            let state = vec![("honey_level".to_string(), level.to_string())];
            Some(DataComponent::BlockState(state))
        }),
        value("bees").map(|_| DataComponent::Bees(Vec::new())),
    ];
    let sent = |id: i32| component(slot, id).is_some() || slot.removed.contains(&id);
    parts
        .into_iter()
        .flatten()
        .filter(|part| !sent(part.id()))
        .collect()
}

fn hidden(slot: &Slot, id: i32) -> bool {
    slot.added.iter().any(|c| {
        matches!(c, DataComponent::TooltipDisplay(display) if display.hidden_components.contains(&id))
    })
}

fn color_names(colors: &[i32], lang: &Lang) -> String {
    let named = |color: i32| {
        FIREWORK_COLORS
            .iter()
            .position(|dye| *dye == color)
            .map_or_else(
                || tr(lang, "item.minecraft.firework_star.custom_color"),
                |index| {
                    tr(
                        lang,
                        &format!("item.minecraft.firework_star.{}", DYES[index]),
                    )
                },
            )
    };
    colors
        .iter()
        .map(|color| named(*color))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The lines of one firework explosion: the shape, then the colours, the fade and the effects, each
/// with its own indent.
fn explosion_lines(
    explosion: &mako_protocol::v774::slot::FireworkExplosion,
    [shape_indent, indent]: [&str; 2],
    lang: &Lang,
    out: &mut Vec<TooltipLine>,
) {
    let shape = ["small_ball", "large_ball", "star", "creeper", "burst"]
        .get(usize::try_from(explosion.shape).unwrap_or(usize::MAX))
        .map_or_else(
            || tr(lang, "item.minecraft.firework_star.shape"),
            |shape| tr(lang, &format!("item.minecraft.firework_star.shape.{shape}")),
        );
    let mut push = |text: String, indent: &str| {
        out.push(line(format!("{indent}{text}"), GRAY));
    };
    push(shape, shape_indent);
    if !explosion.colors.is_empty() {
        push(color_names(&explosion.colors, lang), indent);
    }
    if !explosion.fade_colors.is_empty() {
        push(
            format!(
                "{} {}",
                tr(lang, "item.minecraft.firework_star.fade_to"),
                color_names(&explosion.fade_colors, lang)
            ),
            indent,
        );
    }
    if explosion.has_trail {
        push(tr(lang, "item.minecraft.firework_star.trail"), indent);
    }
    if explosion.has_twinkle {
        push(tr(lang, "item.minecraft.firework_star.flicker"), indent);
    }
}

fn holder_name(
    holder: &mako_protocol::v774::slot::RegistryHolder<impl Sized>,
    registry: &str,
    lookups: &RegistryLookups,
) -> Option<String> {
    match holder {
        mako_protocol::v774::slot::RegistryHolder::Registry(id) => {
            lookups.name(registry, *id).map(str::to_string)
        }
        mako_protocol::v774::slot::RegistryHolder::Direct(_) => None,
    }
}

/// The lines a filled map adds under its name: its id, then "Locked" for a locked map. The
/// real client shows no zoom line without advanced tooltips (measured with an unlocked map of
/// scale 2). `locked` is known once the map's data has arrived.
pub fn map_lines(slot: &Slot, locked: Option<bool>, lang: &Lang, out: &mut Vec<TooltipLine>) {
    let Some(id) = slot.added.iter().find_map(|c| match c {
        DataComponent::MapId(id) => Some(*id),
        _ => None,
    }) else {
        return;
    };
    let text =
        |key: &str, fallback: &str| lang.get(key).cloned().unwrap_or_else(|| fallback.into());
    let Some(locked) = locked else {
        // Without its data the map is just "Unknown Map" (real frame: an unlocked map the
        // server never sent).
        out.insert(
            1.min(out.len()),
            line(text("filled_map.unknown", "Unknown Map"), GRAY),
        );
        return;
    };
    out.insert(
        1.min(out.len()),
        line(
            text("filled_map.id", "Id #%s").replace("%s", &id.to_string()),
            GRAY,
        ),
    );
    if locked {
        out.insert(
            2.min(out.len()),
            line(text("filled_map.locked", "Locked"), GRAY),
        );
    }
}

/// What advanced tooltips (F3+H) add under an item's lines: its wear and its id.
pub fn advanced_lines(
    slot: &Slot,
    lookups: &RegistryLookups,
    items: &ItemRegistry,
    lang: &Lang,
    out: &mut Vec<TooltipLine>,
) {
    let (damage, max) = crate::v774_hud_mods::durability(slot, items);
    if damage > 0 && max > 0 {
        let text = tr(lang, "item.durability")
            .replacen("%s", &(max - damage).max(0).to_string(), 1)
            .replacen("%s", &max.to_string(), 1);
        out.push(line(text, WHITE));
    }
    if let Some(id) = registry_name(slot, lookups, items) {
        out.push(line(id.to_string(), DARK_GRAY));
    }
    // The count of a patched stack needs the id of every component's name, which we lack.
    if slot.added.is_empty()
        && slot.removed.is_empty()
        && let Some(defaults) = crate::v774_item_name::defaults(slot, lookups, items)
    {
        let text = tr(lang, "item.components").replacen("%s", &defaults.len().to_string(), 1);
        out.push(line(text, DARK_GRAY));
    }
}

/// The tooltip of `slot`; empty for an empty slot.
pub fn lines(
    slot: &Slot,
    lookups: &RegistryLookups,
    items: &ItemRegistry,
    lang: &Lang,
) -> Vec<TooltipLine> {
    use mako_protocol::v774::slot::{EitherHolder, ProfileKind, RegistryHolder};

    if slot.is_empty()
        || slot
            .added
            .iter()
            .any(|c| matches!(c, DataComponent::TooltipDisplay(display) if display.hide_tooltip))
    {
        return Vec::new();
    }
    let item = registry_name(slot, lookups, items)
        .unwrap_or("")
        .trim_start_matches("minecraft:")
        .to_string();
    let mut out = vec![display_name(slot, lookups, items, lang)];
    let shown = |id: i32| !hidden(slot, id);
    let own = own_components(slot, lookups, items);
    let parts = || slot.added.iter().chain(&own);
    let gray = |text: String| line(text, GRAY);

    // Potions: the base potion's effects, then the stack's own, then their attribute changes.
    let potion_item = matches!(
        item.as_str(),
        "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow"
    );
    let scale = slot
        .added
        .iter()
        .find_map(|c| match c {
            DataComponent::PotionDurationScale(scale) => Some(*scale),
            _ => None,
        })
        .or_else(|| {
            defaults(slot, lookups, items)
                .and_then(|map| map.get("minecraft:potion_duration_scale"))
                .and_then(serde_json::Value::as_f64)
                .map(|scale| scale as f32)
        })
        .unwrap_or(1.0);
    let mut applied: Vec<(String, i32)> = Vec::new();
    if shown(COMPONENT_POTION)
        && let Some(DataComponent::PotionContents(contents)) = component(slot, COMPONENT_POTION)
    {
        let mut any = false;
        if let Some(base) = contents
            .potion_id
            .and_then(|id| lookups.name(POTION_REGISTRY, id))
        {
            for (effect, ticks, amplifier) in potion_effects(base.trim_start_matches("minecraft:"))
            {
                effect_line(effect, *ticks, *amplifier, scale, lang, &mut out);
                applied.push(((*effect).to_string(), *amplifier));
                any = true;
            }
        }
        for custom in &contents.custom_effects {
            if let Some(effect) = lookups.name(EFFECT_REGISTRY, custom.id) {
                let path = effect.trim_start_matches("minecraft:");
                effect_line(
                    path,
                    custom.details.duration,
                    custom.details.amplifier,
                    scale,
                    lang,
                    &mut out,
                );
                applied.push((path.to_string(), custom.details.amplifier));
                any = true;
            }
        }
        if !any {
            out.push(gray(tr(lang, "effect.none")));
        }
    } else if potion_item && shown(COMPONENT_POTION) && !removed_has(slot, COMPONENT_POTION) {
        out.push(gray(tr(lang, "effect.none")));
    }
    if shown(COMPONENT_OMINOUS)
        && let Some(DataComponent::OminousBottleAmplifier(level)) =
            parts().find(|part| part.id() == COMPONENT_OMINOUS)
    {
        effect_line("bad_omen", 120_000, *level, 1.0, lang, &mut out);
    }
    if !applied.is_empty() {
        let mut modifiers = Vec::new();
        for (effect, amplifier) in &applied {
            if let Some((attribute, per_level, operation)) = effect_modifier(effect)
                && let Some(line) = modifier_line(
                    attribute,
                    per_level * f64::from(amplifier + 1),
                    operation,
                    None,
                    lang,
                )
            {
                modifiers.push(line);
            }
        }
        if !modifiers.is_empty() {
            out.push(gray(String::new()));
            out.push(line(tr(lang, "potion.whenDrank"), DARK_PURPLE));
            out.extend(modifiers);
        }
    }

    if matches!(item.as_str(), "spawner" | "trial_spawner")
        && !slot
            .added
            .iter()
            .any(|c| matches!(c, DataComponent::BlockEntityData(..)))
    {
        out.push(gray(String::new()));
        out.push(gray(tr(lang, "block.minecraft.spawner.desc1")));
        out.push(line(
            format!(" {}", tr(lang, "block.minecraft.spawner.desc2")),
            BLUE,
        ));
    }

    for c in parts().filter(|c| shown(c.id())) {
        match c {
            DataComponent::Fireworks(fireworks) => {
                out.push(gray(format!(
                    "{} {}",
                    tr(lang, "item.minecraft.firework_rocket.flight"),
                    fireworks.flight_duration
                )));
                for explosion in &fireworks.explosions {
                    explosion_lines(explosion, ["", "  "], lang, &mut out);
                }
            }
            DataComponent::FireworkExplosion(explosion) => {
                explosion_lines(explosion, [""; 2], lang, &mut out);
            }
            DataComponent::WrittenBookContent(book) => {
                if !book.author.is_empty() {
                    let author = gray(book.author.clone());
                    out.push(fill_line(&tr(lang, "book.byAuthor"), &[author], GRAY));
                }
                let generation = book.generation.clamp(0, 3);
                out.push(gray(tr(lang, &format!("book.generation.{generation}"))));
            }
            DataComponent::Container(contents) => {
                let mut shown_count = 0;
                let mut more = 0;
                for stack in contents.iter().filter(|stack| !stack.is_empty()) {
                    if shown_count < 5 {
                        shown_count += 1;
                        let name = bare_name(stack, lookups, items, lang);
                        let count = line(stack.count.to_string(), WHITE);
                        let pattern = tr(lang, "container.shulkerBox.itemCount");
                        out.push(fill_line(&pattern, &[name, count], WHITE));
                    } else {
                        more += 1;
                    }
                }
                if more > 0 {
                    out.push(slanted(
                        tr(lang, "container.shulkerBox.more").replace("%s", &more.to_string()),
                        WHITE,
                    ));
                }
            }
            DataComponent::DyedColor(_) => out.push(slanted(tr(lang, "item.dyed"), GRAY)),
            DataComponent::Trim(trim) => {
                out.push(gray(tr(lang, "item.minecraft.smithing_template.upgrade")));
                // Both lines take the colour of the trim material.
                let material = holder_name(&trim.material, TRIM_MATERIAL_REGISTRY, lookups);
                let color = material
                    .as_deref()
                    .map_or(GRAY, |name| trim_material_color(split_name(name).1));
                if let Some(pattern) = holder_name(&trim.pattern, TRIM_PATTERN_REGISTRY, lookups) {
                    let (ns, path) = split_name(&pattern);
                    out.push(line(
                        format!(" {}", tr(lang, &format!("trim_pattern.{ns}.{path}"))),
                        color,
                    ));
                }
                if let Some(material) = material {
                    let (ns, path) = split_name(&material);
                    out.push(line(
                        format!(" {}", tr(lang, &format!("trim_material.{ns}.{path}"))),
                        color,
                    ));
                }
            }
            DataComponent::ChargedProjectiles(list) => {
                // One line for equal ones in a row, each with its own flight and stars.
                for equal in list.chunk_by(|a, b| a == b) {
                    let stack = &equal[0];
                    if stack.is_empty() {
                        continue;
                    }
                    let color = rarity(stack, lookups, items).color();
                    let name = display_name(stack, lookups, items, lang);
                    let name = fill_line("[%s]", &[name], color);
                    out.push(if equal.len() > 1 {
                        let count = line(equal.len().to_string(), WHITE);
                        let pattern = tr(lang, "item.minecraft.crossbow.projectile.multiple");
                        fill_line(&pattern, &[count, name], WHITE)
                    } else {
                        let pattern = tr(lang, "item.minecraft.crossbow.projectile.single");
                        fill_line(&pattern, &[name], WHITE)
                    });
                    let own = own_components(stack, lookups, items);
                    for c in stack.added.iter().chain(&own) {
                        if let DataComponent::Fireworks(fireworks) = c {
                            out.push(gray(format!(
                                "  {} {}",
                                tr(lang, "item.minecraft.firework_rocket.flight"),
                                fireworks.flight_duration
                            )));
                            for explosion in &fireworks.explosions {
                                explosion_lines(explosion, ["  ", "    "], lang, &mut out);
                            }
                        }
                    }
                }
            }
            DataComponent::Instrument(instrument) => {
                let key = match &**instrument {
                    EitherHolder::Holder(RegistryHolder::Registry(id)) => {
                        lookups.name(INSTRUMENT_REGISTRY, *id).map(str::to_string)
                    }
                    EitherHolder::Key(key) => Some(key.clone()),
                    EitherHolder::Holder(RegistryHolder::Direct(data)) => {
                        out.push(flatten_in(&data.description, lang, GRAY));
                        None
                    }
                };
                if let Some(key) = key {
                    let (ns, path) = split_name(&key);
                    out.push(gray(tr(lang, &format!("instrument.{ns}.{path}"))));
                }
            }
            DataComponent::JukeboxPlayable(song) => {
                let named = |name: &str| {
                    let (ns, path) = split_name(name);
                    gray(tr(lang, &format!("jukebox_song.{ns}.{path}")))
                };
                let title = match &**song {
                    // A client that knows the server's data pack gets no entry data: the title
                    // is then the language entry named after the song.
                    EitherHolder::Holder(RegistryHolder::Registry(id)) => lookups
                        .jukebox_song(*id)
                        .map(|song| flatten_in(&song.description, lang, GRAY))
                        .filter(|title| !title.is_empty())
                        .or_else(|| Some(named(lookups.name("minecraft:jukebox_song", *id)?))),
                    EitherHolder::Holder(RegistryHolder::Direct(data)) => {
                        Some(flatten_in(&data.description, lang, GRAY))
                    }
                    EitherHolder::Key(key) => Some(named(key)),
                };
                out.extend(title);
            }
            DataComponent::PaintingVariant(variant) => {
                painting_lines(variant, lookups, lang, &mut out)
            }
            DataComponent::Profile(profile) if item == "player_head" => {
                if matches!(profile.profile, ProfileKind::Partial { .. }) {
                    out.push(gray(tr(lang, "component.profile.dynamic")));
                }
            }
            DataComponent::BannerPatterns(layers) => {
                for layer in layers {
                    let Some(pattern) =
                        holder_name(&layer.pattern, BANNER_PATTERN_REGISTRY, lookups)
                    else {
                        continue;
                    };
                    let (ns, path) = split_name(&pattern);
                    let Some(dye) = usize::try_from(layer.color).ok().and_then(|i| DYES.get(i))
                    else {
                        continue;
                    };
                    out.push(gray(tr(lang, &format!("block.{ns}.banner.{path}.{dye}"))));
                }
            }
            DataComponent::Bees(bees) => {
                out.push(gray(
                    tr(lang, "container.beehive.bees")
                        .replacen("%s", &bees.len().to_string(), 1)
                        .replacen("%s", "3", 1),
                ));
            }
            DataComponent::BlockState(states) => {
                if let Some((_, level)) = states.iter().find(|(key, _)| key == "honey_level") {
                    out.push(gray(
                        tr(lang, "container.beehive.honey")
                            .replacen("%s", level, 1)
                            .replacen("%s", "5", 1),
                    ));
                }
            }
            _ => {}
        }
    }
    tropical_fish_lines(slot, lang, &mut out);

    // What a book holds comes before what the item itself has (run 52968647899).
    for id in [COMPONENT_STORED_ENCHANTMENTS, COMPONENT_ENCHANTMENTS] {
        if shown(id)
            && let Some(
                DataComponent::StoredEnchantments(entries) | DataComponent::Enchantments(entries),
            ) = component(slot, id)
        {
            enchantment_lines(entries, lookups, lang, &mut out);
        }
    }
    if shown(COMPONENT_LORE)
        && let Some(DataComponent::Lore(list)) = component(slot, COMPONENT_LORE)
    {
        let looks = |text: &Nbt| flatten_marked(text, lang, DARK_PURPLE, MARK_ITALIC);
        out.extend(list.iter().map(looks));
    }
    if shown(COMPONENT_ATTRIBUTES) {
        attribute_lines(slot, lookups, items, lang, &mut out);
    }
    if shown(COMPONENT_UNBREAKABLE) && component(slot, COMPONENT_UNBREAKABLE).is_some() {
        out.push(line(tr(lang, "item.unbreakable"), BLUE));
    }
    for (id, header_key) in [
        (COMPONENT_CAN_BREAK, "item.canBreak"),
        (COMPONENT_CAN_PLACE, "item.canPlace"),
    ] {
        let list = match component(slot, id) {
            Some(DataComponent::CanBreak(list) | DataComponent::CanPlaceOn(list)) if shown(id) => {
                list
            }
            _ => continue,
        };
        out.push(gray(String::new()));
        out.push(line(tr(lang, header_key), GRAY));
        for predicate in list {
            match &predicate.blocks {
                Some(mako_protocol::v774::slot::HolderSet::Ids(ids)) => {
                    for id in ids {
                        if let Some(block) = lookups.block_name(*id) {
                            let (ns, path) = split_name(block);
                            out.push(line(tr(lang, &format!("block.{ns}.{path}")), DARK_GRAY));
                        }
                    }
                }
                Some(mako_protocol::v774::slot::HolderSet::Tag(tag)) => {
                    out.push(line(format!("#{tag}"), DARK_GRAY));
                }
                None => {}
            }
        }
    }
    out
}

/// What a painting shows: its title, its author and its size in blocks.
fn painting_lines(
    variant: &RegistryHolder<PaintingVariantData>,
    lookups: &RegistryLookups,
    lang: &Lang,
    out: &mut Vec<TooltipLine>,
) {
    let styled = |text: &Option<Nbt>| Some(flatten_in(text.as_ref()?, lang, WHITE));
    let (texts, width, height) = match variant {
        RegistryHolder::Direct(data) => {
            let texts = [&data.title, &data.author].map(styled);
            (texts, data.width, data.height)
        }
        RegistryHolder::Registry(id) => {
            let Some(painting) = lookups.painting(*id) else {
                return;
            };
            let texts = match &painting.texts {
                Some(texts) => texts.each_ref().map(styled),
                None => {
                    let (ns, path) = split_name(&painting.asset);
                    [("title", YELLOW), ("author", GRAY)].map(|(part, color)| {
                        Some(line(
                            tr(lang, &format!("painting.{ns}.{path}.{part}")),
                            color,
                        ))
                    })
                }
            };
            (texts, painting.width, painting.height)
        }
    };
    out.extend(texts.into_iter().flatten());
    let sides = [width, height].map(|side| line(side.to_string(), WHITE));
    out.push(fill_line(&tr(lang, "painting.dimensions"), &sides, WHITE));
}

fn removed_has(slot: &Slot, id: i32) -> bool {
    slot.removed.contains(&id)
}

fn tropical_fish_lines(slot: &Slot, lang: &Lang, out: &mut Vec<TooltipLine>) {
    let mut pattern = None;
    let (mut base, mut pattern_color) = (None, None);
    for c in &slot.added {
        match c {
            DataComponent::TropicalFishPattern(id) => pattern = Some(*id),
            DataComponent::TropicalFishBaseColor(id) => base = Some(*id),
            DataComponent::TropicalFishPatternColor(id) => pattern_color = Some(*id),
            _ => {}
        }
    }
    let dye = |id: i32| {
        usize::try_from(id)
            .ok()
            .and_then(|i| DYES.get(i))
            .map(|dye| tr(lang, &format!("color.minecraft.{dye}")))
    };
    let pattern_name = pattern.and_then(tropical_pattern);
    let color_name = |id: Option<i32>| {
        id.and_then(|id| usize::try_from(id).ok())
            .and_then(|i| DYES.get(i))
    };
    // The 22 fish the game names: one line with that name, nothing else (real 1.21.11 client).
    if let (Some(pattern), Some(base), Some(over)) =
        (pattern_name, color_name(base), color_name(pattern_color))
        && let Some(index) = TROPICAL_PREDEFINED
            .iter()
            .position(|known| *known == (pattern, *base, *over))
    {
        out.push(slanted(
            tr(
                lang,
                &format!("entity.minecraft.tropical_fish.predefined.{index}"),
            ),
            GRAY,
        ));
        return;
    }
    if let Some(pattern) = pattern_name {
        out.push(slanted(
            tr(
                lang,
                &format!("entity.minecraft.tropical_fish.type.{pattern}"),
            ),
            GRAY,
        ));
    }
    if let (Some(base), Some(over)) = (base.and_then(dye), pattern_color.and_then(dye)) {
        let text = if base == over {
            base
        } else {
            format!("{base}, {over}")
        };
        out.push(slanted(text, GRAY));
    }
}

/// The attribute lines: grouped by slot in the game's order, each group under its header.
fn attribute_lines(
    slot: &Slot,
    lookups: &RegistryLookups,
    items: &ItemRegistry,
    lang: &Lang,
    out: &mut Vec<TooltipLine>,
) {
    // (attribute path, amount, operation, slot, base weapon value)
    let mut entries: Vec<(String, f64, i32, usize, bool)> = Vec::new();
    if let Some(DataComponent::AttributeModifiers(list)) = component(slot, COMPONENT_ATTRIBUTES) {
        for entry in list {
            let Some(attribute) = lookups.name(ATTRIBUTE_REGISTRY, entry.attribute_id) else {
                continue;
            };
            if matches!(
                entry.display,
                mako_protocol::v774::slot::ModifierDisplay::Hidden
            ) {
                continue;
            }
            entries.push((
                attribute.to_string(),
                entry.value,
                entry.operation,
                usize::try_from(entry.slot).unwrap_or(0),
                is_base_modifier(&entry.id),
            ));
        }
    } else if !slot.removed.contains(&COMPONENT_ATTRIBUTES) {
        let list = defaults(slot, lookups, items)
            .and_then(|map| map.get("minecraft:attribute_modifiers"))
            .and_then(serde_json::Value::as_array);
        for entry in list.into_iter().flatten() {
            let (Some(kind), Some(amount)) = (entry["type"].as_str(), entry["amount"].as_f64())
            else {
                continue;
            };
            // What keeps a player under a mob's or player's head off the locator bar.
            if entry["display"]["type"] == "hidden" {
                continue;
            }
            let operation = match entry["operation"].as_str() {
                Some("add_multiplied_base") => 1,
                Some("add_multiplied_total") => 2,
                _ => 0,
            };
            let group = entry["slot"].as_str().unwrap_or("any");
            let Some(group) = ATTRIBUTE_SLOTS.iter().position(|name| *name == group) else {
                continue;
            };
            entries.push((
                kind.to_string(),
                amount,
                operation,
                group,
                entry["id"].as_str().is_some_and(is_base_modifier),
            ));
        }
    }
    if let Some(DataComponent::Enchantments(list)) = component(slot, COMPONENT_ENCHANTMENTS) {
        for (id, level) in list {
            for added in lookups.enchantment_attributes(*id) {
                let groups = added.slots.iter().filter_map(|name| {
                    let name = name.as_str();
                    ATTRIBUTE_SLOTS.iter().position(|group| *group == name)
                });
                entries.extend(groups.map(|group| {
                    let amount = f64::from(added.amount(*level));
                    let attribute = added.attribute.clone();
                    (attribute, amount, added.operation, group, false)
                }));
            }
        }
    }
    for (group, group_name) in ATTRIBUTE_SLOTS.iter().enumerate() {
        let mut lines = Vec::new();
        for (attribute, amount, operation, entry_group, base) in &entries {
            if *entry_group != group {
                continue;
            }
            let base_value = base.then(|| match attribute.trim_start_matches("minecraft:") {
                "attack_damage" => 1.0,
                "attack_speed" => 4.0,
                _ => 0.0,
            });
            if let Some(line) = modifier_line(attribute, *amount, *operation, base_value, lang) {
                lines.push(line);
            }
        }
        if lines.is_empty() {
            continue;
        }
        out.push(line(String::new(), GRAY));
        out.push(line(
            tr(lang, &format!("item.modifiers.{group_name}")),
            GRAY,
        ));
        out.extend(lines);
    }
}

/// The two modifier ids that carry a weapon's own damage and speed; their lines add the
/// player's base value and show as a total.
fn is_base_modifier(id: &str) -> bool {
    matches!(
        id,
        "minecraft:base_attack_damage" | "minecraft:base_attack_speed"
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mako_protocol::Packet;
    use mako_protocol::v774::configuration::{Registry, RegistryEntry, RegistryTags, TagSet};
    use mako_protocol::v774::play::clientbound::UpdateTags;
    use mako_protocol::v774::slot::clientbound::ContainerSetSlot;
    use serde_json::Value;

    use super::*;
    use crate::v774_chat::{MARK_OBFUSCATED, MARK_STRIKE, MARK_UNDERLINE};
    use crate::v774_server_screens::plain_text;

    fn crate_file(parts: &[&str]) -> Vec<u8> {
        let mut path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mako-difftest/traces");
        for part in parts {
            path = path.join(part);
        }
        std::fs::read(&path).unwrap()
    }

    /// The strings of the 1.21.11 language file the lines above use.
    const TOOLTIP_LANG: &[(&str, &str)] = &[
        ("item.minecraft.firework_rocket.flight", "Flight Duration:"),
        ("item.minecraft.firework_star.custom_color", "Custom"),
        ("item.minecraft.firework_star.fade_to", "Fade to"),
        ("item.minecraft.firework_star.trail", "Trail"),
        ("item.minecraft.firework_star.flicker", "Twinkle"),
        ("item.minecraft.firework_star.shape.star", "Star-shaped"),
        (
            "item.minecraft.firework_star.shape.creeper",
            "Creeper-shaped",
        ),
        ("book.byAuthor", "by %1$s"),
        ("book.generation.0", "Original"),
        ("book.generation.1", "Copy of original"),
        ("book.generation.2", "Copy of a copy"),
        ("book.generation.3", "Tattered"),
        ("container.shulkerBox.itemCount", "%s x%s"),
        ("container.shulkerBox.more", "and %s more..."),
        ("item.modifiers.chest", "When on Chest:"),
        ("item.modifiers.mainhand", "When in Main Hand:"),
        ("attribute.modifier.plus.0", "+%s %s"),
        ("attribute.modifier.plus.1", "+%s%% %s"),
        ("attribute.modifier.take.0", "-%s %s"),
        ("attribute.name.armor", "Armor"),
        ("attribute.name.attack_damage", "Attack Damage"),
        ("attribute.name.attack_speed", "Attack Speed"),
        ("attribute.name.movement_speed", "Speed"),
        ("item.dyed", "Dyed"),
        ("item.minecraft.smithing_template.upgrade", "Upgrade: "),
        (
            "item.minecraft.crossbow.projectile.single",
            "Projectile: %s",
        ),
        (
            "item.minecraft.crossbow.projectile.multiple",
            "Projectile: %s x %s",
        ),
        ("container.beehive.bees", "Bees: %s / %s"),
        ("container.beehive.honey", "Honey: %s / %s"),
        ("item.canBreak", "Can break:"),
        ("item.canPlace", "Can be placed on:"),
        ("potion.whenDrank", "When Applied:"),
        ("potion.withDuration", "%s (%s)"),
        ("potion.potency.1", "II"),
        ("potion.potency.2", "III"),
        ("effect.minecraft.instant_health", "Instant Health"),
        ("effect.minecraft.speed", "Speed"),
        ("effect.minecraft.bad_omen", "Bad Omen"),
        ("trim_pattern.minecraft.coast", "Coast Armor Trim"),
        ("trim_material.minecraft.gold", "Gold Material"),
        ("instrument.minecraft.ponder_goat_horn", "Ponder"),
        ("jukebox_song.minecraft.13", "C418 - 13"),
        ("jukebox_song.minecraft.cat", "C418 - cat"),
        ("block.minecraft.player_head.named", "%s's Head"),
        ("component.profile.dynamic", "Dynamic"),
        ("entity.minecraft.tropical_fish.type.kob", "Kob"),
        ("color.minecraft.red", "Red"),
        ("color.minecraft.blue", "Blue"),
        ("block.minecraft.banner.creeper.red", "Red Creeper Charge"),
        ("block.minecraft.banner.flower.blue", "Blue Flower Charge"),
        ("block.minecraft.banner.globe.white", "White Globe"),
        ("item.minecraft.shield.red", "Red Shield"),
        ("block.minecraft.stone", "Stone"),
        ("item.minecraft.writable_book", "Book and Quill"),
        ("item.minecraft.leather_chestplate", "Leather Tunic"),
        (
            "item.minecraft.tropical_fish_bucket",
            "Bucket of Tropical Fish",
        ),
        ("item.minecraft.axolotl_bucket", "Bucket of Axolotl"),
        ("item.minecraft.cod_bucket", "Bucket of Cod"),
        ("item.minecraft.music_disc_13", "Music Disc"),
        ("item.minecraft.lodestone_compass", "Lodestone Compass"),
        ("block.minecraft.dirt", "Dirt"),
        ("effect.none", "No Effects"),
        ("painting.dimensions", "%sx%s"),
        ("painting.minecraft.kebab.title", "Kebab med tre pepperoni"),
        ("painting.minecraft.kebab.author", "Kristoffer Zetterstrand"),
        ("potion.potency.0", ""),
    ];

    /// The registries the real server sent when a client joined (the join trace).
    fn join_registries() -> Vec<Registry> {
        use mako_protocol::v774::configuration::clientbound::RegistryData;
        let trace: Value =
            serde_json::from_slice(&crate_file(&["1.21.11-sound", "join.json"])).unwrap();
        trace["traffic"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|packet| packet["name"] == "minecraft:registry_data")
            .map(|packet| {
                let wire = packet["wire"].as_str().unwrap();
                let raw: Vec<u8> = (0..wire.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&wire[i..i + 2], 16).unwrap())
                    .collect();
                RegistryData::decode_body(&mut raw.as_slice())
                    .unwrap()
                    .registry
            })
            .collect()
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

    /// Our lines for the stacks the real server gave must equal the lines the real 1.21.11
    /// client listed after the name.
    #[test]
    fn a_map_lists_its_id_and_whether_it_is_locked() {
        let slot = Slot {
            item_id: 1,
            count: 1,
            added: vec![DataComponent::MapId(100)],
            ..Slot::default()
        };
        let lang = Lang::new();
        let mut out = vec![line("Map".into(), 0xffffff)];
        map_lines(&slot, Some(true), &lang, &mut out);
        let texts: Vec<String> = out.iter().map(|line| plain_text(line)).collect();
        assert_eq!(texts, ["Map", "Id #100", "Locked"]);
        let mut unknown = vec![out[0].clone()];
        map_lines(&slot, None, &lang, &mut unknown);
        assert_eq!(plain_text(&unknown[1]), "Unknown Map");
        let mut bare = vec![out[0].clone()];
        map_lines(&Slot::default(), None, &lang, &mut bare);
        assert_eq!(bare.len(), 1);
    }

    #[test]
    fn lines_match_the_real_clients_tooltips() {
        check_trace(&["1.21.11-components", "components_give.json"], 20, 60);
    }

    #[test]
    fn more_stacks_match_the_real_clients_tooltips() {
        check_trace(&["1.21.11-tooltips2", "tooltips_potions.json"], 30, 60);
        check_trace(&["1.21.11-tooltips2", "tooltips_misc.json"], 20, 60);
    }

    /// The stacks of the player's inventory at the end of a trace, and the lines the real client
    /// showed for each: as `tooltips` or as `tooltip_styles`.
    fn recorded(trace_file: &[&str], kind: &str) -> (Vec<Slot>, Vec<Value>) {
        let trace: Value = serde_json::from_slice(&crate_file(trace_file)).unwrap();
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
            .find_map(|tick| tick["ui"][kind].as_array())
            .expect("tooltips in the trace");
        (slots, tooltips.clone())
    }

    /// Text of one look in a line.
    #[derive(Debug, Clone, PartialEq)]
    struct Part {
        text: String,
        color: u32,
        bold: bool,
        marks: u8,
        font: Option<String>,
        shadow: Option<u32>,
    }

    /// Puts neighbours of one look together: the real client cuts its lines in other places. Nobody
    /// sees the colour of a space without a line under or through it.
    fn joined(parts: impl Iterator<Item = Part>) -> Vec<Part> {
        let mut out: Vec<Part> = Vec::new();
        for part in parts {
            for c in part.text.chars() {
                let mut letter = Part {
                    text: c.to_string(),
                    ..part.clone()
                };
                if c == ' ' && part.marks & (MARK_UNDERLINE | MARK_STRIKE) == 0 {
                    letter.color = out.last().map_or(0, |last| last.color);
                }
                let text = std::mem::take(&mut letter.text);
                if let Some(last) = out.last_mut() {
                    letter.text.clone_from(&last.text);
                    if letter == *last {
                        last.text.push_str(&text);
                        continue;
                    }
                }
                letter.text = text;
                out.push(letter);
            }
        }
        out
    }

    fn parts_of(line: &[FlatSpan]) -> Vec<Part> {
        joined(line.iter().map(|span| {
            let font = span.font().filter(|_| !span.is_object());
            Part {
                text: span.text.clone(),
                color: span.color,
                bold: span.bold,
                marks: span.marks,
                font: font.map(str::to_string),
                shadow: span.look.as_ref().and_then(|look| look.shadow),
            }
        }))
    }

    /// The same of a line in `tooltip_styles`, whose texts still have their colour codes.
    fn recorded_parts(line: &Value) -> Vec<Part> {
        let parts = line.as_array().unwrap().iter().flat_map(|part| {
            let on = |key: &str| part[key] == true;
            let marks = [
                ("italic", MARK_ITALIC),
                ("underlined", MARK_UNDERLINE),
                ("strikethrough", MARK_STRIKE),
                ("obfuscated", MARK_OBFUSCATED),
            ];
            let marks = marks.iter().filter(|(key, _)| on(key));
            let marks = marks.fold(0, |all, (_, mark)| all | mark);
            let color = part["color"].as_u64().unwrap_or(0xffffff) as u32;
            // A sprite or a head has a font of another kind.
            let font = part["font"].as_str();
            let font = font.and_then(|font| font.strip_prefix("Resource[id="));
            let font = font.map(|font| font.trim_end_matches(']').to_string());
            let text = part["text"].as_str().unwrap();
            coded_spans_in(text, color, marks)
                .into_iter()
                .map(move |span| Part {
                    text: span.text,
                    color: span.color,
                    bold: span.bold || on("bold"),
                    marks: span.marks,
                    font: font.clone(),
                    shadow: part["shadow_color"].as_i64().map(|color| color as u32),
                })
        });
        joined(parts)
    }

    /// Checks the look of every letter in one trace's tooltips, and returns their number.
    fn check_looks(
        file: &[&str],
        (lookups, items, lang): &(RegistryLookups, ItemRegistry, Lang),
    ) -> usize {
        let (slots, tooltips) = recorded(file, "tooltip_styles");
        let shown = |(_, real): &(&Slot, &Value)| real.is_array();
        let both: Vec<_> = slots.iter().zip(&tooltips).filter(shown).collect();
        for &(slot, real) in &both {
            let mut ours = lines(slot, lookups, items, lang);
            map_lines(slot, None, lang, &mut ours);
            let ours: Vec<Vec<Part>> = ours.iter().map(|line| parts_of(line)).collect();
            let real = real.as_array().unwrap().iter();
            let real: Vec<Vec<Part>> = real.map(recorded_parts).collect();
            assert_eq!(ours, real, "{slot:?}");
        }
        both.len()
    }

    /// Names, lore and what a stack holds, with looks of their own (runs 52957716008 and
    /// 52958719700).
    #[test]
    fn every_letter_looks_as_in_the_real_clients_tooltips() {
        let game = game();
        for (file, stacks) in [("names.json", 36), ("lore.json", 30), ("more.json", 22)] {
            let trace = ["1.21.11-shots-tooltip-styles", file];
            assert_eq!(check_looks(&trace, &game), stacks);
        }
    }

    /// The registries, items and texts of `1.21.11-shots-enchantment-names`: the enchantments of its
    /// data pack among the game's own, with the tags the real server sent and the pack's curses.
    fn enchantment_pack() -> (RegistryLookups, ItemRegistry, Lang) {
        let (_, items, mut lang) = game();
        for (key, text) in [
            ("minecraft.vanishing_curse", "Curse of Vanishing"),
            ("minecraft.binding_curse", "Curse of Binding"),
            ("level.6", "VI"),
        ] {
            lang.insert(format!("enchantment.{key}"), text.into());
        }
        let difftest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mako-difftest");
        let pack = difftest.join("scenarios/1.21.11-shots-enchantment-names/worldpack/server/data");
        let json = |path: std::path::PathBuf| -> Value {
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
        };
        let rules = json(difftest.join("fixtures/enchantment-rules-1211.json"));
        let order = |folder: &str| -> Vec<String> {
            serde_json::from_slice(&crate_file(&[folder, "enchantments.json"])).unwrap()
        };
        let names = order("1.21.11-shots-enchantment-names");
        let entries = names.iter().map(|id| {
            let data = match id.strip_prefix("server:") {
                Some(own) => json(pack.join(format!("server/enchantment/{own}.json"))),
                None => serde_json::json!({
                    "description": {"translate": format!("enchantment.{}", id.replace(':', "."))},
                    "max_level": rules[id]["max_level"],
                }),
            };
            RegistryEntry {
                id: id.clone(),
                data: Nbt::from_json(&data),
            }
        });
        let registry = Registry {
            id: ENCHANTMENT_REGISTRY.into(),
            entries: entries.collect(),
        };
        let wire = std::fs::read(difftest.join("fixtures/update-tags-1211.hex")).unwrap();
        let wire = String::from_utf8(wire).unwrap();
        let bytes = (0..wire.trim().len()).step_by(2);
        let bytes = bytes.map(|i| u8::from_str_radix(&wire[i..i + 2], 16).unwrap());
        let bytes: Vec<u8> = bytes.collect();
        let mut tags = UpdateTags::decode_body(&mut bytes.as_slice())
            .unwrap()
            .0
            .registries;
        tags.retain(|tags| tags.registry == ENCHANTMENT_REGISTRY);
        let id = |name: &str| names.iter().position(|known| known == name).unwrap() as i32;
        let before = order("1.21.11-inventory");
        for tag in &mut tags[0].tags {
            for entry in &mut tag.entries {
                *entry = id(&before[*entry as usize]);
            }
            if tag.name == CURSE_TAG {
                let own = json(pack.join("minecraft/tags/enchantment/curse.json"));
                let own = own["values"].as_array().unwrap().iter();
                tag.entries
                    .extend(own.map(|name| id(name.as_str().unwrap())));
            }
        }
        let mut lookups = RegistryLookups::from_registries(&[registry], &tags).unwrap();
        let statics: HashMap<String, Vec<String>> =
            serde_json::from_slice(&crate_file(&["1.21.11-tooltips", "static-registries.json"]))
                .unwrap();
        for (registry, names) in &statics {
            lookups.set_names(registry, names);
        }
        (lookups, items, lang)
    }

    /// Curses, enchantments a server's data pack adds and levels past the highest, on items and in
    /// books (run 52968647899).
    #[test]
    fn enchantments_are_named_as_the_server_says() {
        let game = enchantment_pack();
        for (file, stacks) in [("items.json", 36), ("books.json", 36), ("mixed.json", 13)] {
            let trace = ["1.21.11-shots-enchantment-names", file];
            assert_eq!(check_looks(&trace, &game), stacks);
        }
    }

    /// The same names over an enchanting table's offers, and no level where one is the highest
    /// (frames `clue0_shots` to `clue5_shots` of run 52969282978).
    #[test]
    fn an_offer_names_its_enchantment_as_an_item_does() {
        use crate::v774_containers::EnchantOffer;
        const GOLD: u32 = 0xffaa00;
        const AQUA: u32 = 0x55ffff;
        let (lookups, _, mut lang) = enchantment_pack();
        lang.insert("container.enchant.clue".into(), "%s . . . ?".into());
        for (name, level, shown) in [
            ("minecraft:silk_touch", 1, vec![("Silk Touch", GRAY)]),
            (
                "minecraft:vanishing_curse",
                1,
                vec![("Curse of Vanishing", RED)],
            ),
            ("server:plain", 1, vec![("Plain Words I", GRAY)]),
            ("server:single", 1, vec![("Single", GRAY)]),
            ("server:single", 2, vec![("Single II", GRAY)]),
            ("server:gold", 3, vec![("Golden III", GOLD)]),
            (
                "server:parts",
                2,
                vec![("Fi", RED), ("re", GOLD), (" II", GRAY)],
            ),
            ("server:curse_plain", 1, vec![("Server Curse", RED)]),
            ("server:curse_gold", 2, vec![("Golden Curse II", GOLD)]),
            (
                "server:curse_parts",
                2,
                vec![("Mixed ", RED), ("Curse", AQUA), (" II", RED)],
            ),
            (
                "server:list",
                2,
                vec![("Two ", AQUA), ("parts", AQUA), (" II", AQUA)],
            ),
            (
                "server:codes",
                2,
                vec![("Old ", RED), ("codes", RED), (" II", GRAY)],
            ),
        ] {
            let offer = EnchantOffer {
                row: 0,
                cost: 10,
                clue: lookups.id(ENCHANTMENT_REGISTRY, name).unwrap() as i32,
                clue_level: level,
                lapis: 5,
            };
            let clue = enchant_offer_lines(&offer, 40, true, &lookups, &lang).remove(0);
            let clue: Vec<(&str, u32)> = clue.iter().map(|s| (&*s.text, s.color)).collect();
            assert_eq!(clue, [shown, vec![(" . . . ?", WHITE)]].concat(), "{name}");
        }
    }

    /// Eight enchantments change attributes, by the game's data files.
    fn enchantment_data(name: &str) -> Option<Nbt> {
        let text = |value: &str| Nbt::String(value.into());
        let compound = |entries: Vec<(&str, Nbt)>| {
            Nbt::Compound(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        let linear = |base: f32, more: f32| {
            compound(vec![
                ("type", text("minecraft:linear")),
                ("base", Nbt::Float(base)),
                ("per_level_above_first", Nbt::Float(more)),
            ])
        };
        let (slot, attribute, operation, amount) = match name.strip_prefix("minecraft:")? {
            "aqua_affinity" => (
                "head",
                "submerged_mining_speed",
                "add_multiplied_total",
                linear(4.0, 4.0),
            ),
            "blast_protection" => (
                "armor",
                "explosion_knockback_resistance",
                "add_value",
                linear(0.15, 0.15),
            ),
            "depth_strider" => (
                "feet",
                "water_movement_efficiency",
                "add_value",
                linear(0.333_333_34, 0.333_333_34),
            ),
            "efficiency" => (
                "mainhand",
                "mining_efficiency",
                "add_value",
                compound(vec![
                    ("type", text("minecraft:levels_squared")),
                    ("added", Nbt::Float(1.0)),
                ]),
            ),
            "fire_protection" => (
                "armor",
                "burning_time",
                "add_multiplied_base",
                linear(-0.15, -0.15),
            ),
            "respiration" => ("head", "oxygen_bonus", "add_value", linear(1.0, 1.0)),
            "sweeping_edge" => (
                "mainhand",
                "sweeping_damage_ratio",
                "add_value",
                compound(vec![
                    ("type", text("minecraft:fraction")),
                    ("numerator", linear(1.0, 1.0)),
                    ("denominator", linear(2.0, 1.0)),
                ]),
            ),
            "swift_sneak" => ("legs", "sneaking_speed", "add_value", linear(0.15, 0.15)),
            _ => return None,
        };
        let attribute = format!("minecraft:{attribute}");
        let effect = compound(vec![
            ("attribute", text(&attribute)),
            ("operation", text(operation)),
            ("amount", amount),
        ]);
        let effects = compound(vec![("minecraft:attributes", Nbt::List(vec![effect]))]);
        Some(compound(vec![
            ("slots", Nbt::List(vec![text(slot)])),
            ("effects", effects),
        ]))
    }

    /// The attribute lines of 31 stacks, most of them enchanted (`1.21.11-tooltips5`, run
    /// 52150645862).
    #[test]
    fn enchantments_add_their_attribute_lines_like_the_real_client() {
        let list: Value =
            serde_json::from_slice(&crate_file(&["1.21.11-inventory", "items.json"])).unwrap();
        let modifier = |kind: &str, amount: f64, id: &str, slot: &str| {
            serde_json::json!({"type": format!("minecraft:{kind}"), "amount": amount,
                "id": format!("minecraft:{id}"), "operation": "add_value", "slot": slot})
        };
        let armor = |amount, slot| vec![modifier("armor", amount, "armor", slot)];
        let weapon = |damage, speed| {
            vec![
                modifier("attack_damage", damage, "base_attack_damage", "mainhand"),
                modifier("attack_speed", speed, "base_attack_speed", "mainhand"),
            ]
        };
        let listing = list.as_array().unwrap().iter().map(|entry| {
            let name = entry["name"].as_str().unwrap().to_string();
            let own = match name.trim_start_matches("minecraft:") {
                "diamond_pickaxe" => weapon(4.0, -2.8),
                "diamond_sword" => weapon(6.0, -2.4),
                "stone_axe" => weapon(8.0, -3.2),
                "iron_helmet" | "turtle_helmet" => armor(2.0, "head"),
                "iron_chestplate" => armor(6.0, "chest"),
                "iron_leggings" => armor(5.0, "legs"),
                "iron_boots" => armor(2.0, "feet"),
                _ => Vec::new(),
            };
            let mut components = serde_json::Map::new();
            components.insert("minecraft:attribute_modifiers".into(), Value::Array(own));
            (name, 64, components)
        });
        let items = ItemRegistry::from_listing(listing.collect::<Vec<_>>());
        let names: Vec<String> =
            serde_json::from_slice(&crate_file(&["1.21.11-inventory", "enchantments.json"]))
                .unwrap();
        let entries = names.into_iter().map(|id| RegistryEntry {
            data: enchantment_data(&id),
            id,
        });
        let registry = Registry {
            id: ENCHANTMENT_REGISTRY.into(),
            entries: entries.collect(),
        };
        let mut lookups = RegistryLookups::from_registries(&[registry], &[]).unwrap();
        let statics: HashMap<String, Vec<String>> =
            serde_json::from_slice(&crate_file(&["1.21.11-tooltips", "static-registries.json"]))
                .unwrap();
        for (registry, names) in &statics {
            lookups.set_names(registry, names);
        }
        let mut lang = Lang::new();
        for name in &statics[ATTRIBUTE_REGISTRY] {
            let path = name.trim_start_matches("minecraft:");
            let shown = match path {
                "follow_range" => "Mob Follow Range".into(),
                "movement_speed" => "Speed".into(),
                "spawn_reinforcements" => "Zombie Reinforcements".into(),
                "tempt_range" => "Mob Tempt Range".into(),
                path => title(path),
            };
            lang.insert(format!("attribute.name.{path}"), shown);
        }
        for (slot, shown) in [
            ("mainhand", "When in Main Hand:"),
            ("offhand", "When in Off Hand:"),
            ("feet", "When on Feet:"),
            ("legs", "When on Legs:"),
            ("chest", "When on Chest:"),
            ("head", "When on Head:"),
            ("armor", "When worn:"),
        ] {
            lang.insert(format!("item.modifiers.{slot}"), shown.into());
        }
        let file = &["1.21.11-tooltips5", "enchantment_attributes.json"];
        let (slots, tooltips) = recorded(file, "tooltips");
        let mut checked = 0;
        for (slot, real) in slots.iter().zip(&tooltips) {
            let Some(real) = real.as_array() else {
                continue;
            };
            let mut ours = Vec::new();
            if !hidden(slot, COMPONENT_ATTRIBUTES) {
                attribute_lines(slot, &lookups, &items, &lang, &mut ours);
            }
            let ours: Vec<String> = ours.iter().map(|line| plain_text(line)).collect();
            let real = real.iter().filter_map(Value::as_str);
            let real: Vec<&str> = real.skip_while(|line| !line.is_empty()).collect();
            assert_eq!(ours, real, "{slot:?}");
            checked += 1;
        }
        assert_eq!(checked, 31);
    }

    /// The registries, items and texts of the game the traces were recorded with, as far as their
    /// stacks need them.
    fn game() -> (RegistryLookups, ItemRegistry, Lang) {
        let list: Value =
            serde_json::from_slice(&crate_file(&["1.21.11-inventory", "items.json"])).unwrap();
        let mut listing = Vec::new();
        let mut lang = Lang::new();
        for entry in list.as_array().unwrap() {
            let name = entry["name"].as_str().unwrap().to_string();
            let path = name.trim_start_matches("minecraft:");
            let disc = path.starts_with("music_disc_");
            let shown = title(if disc { "music_disc" } else { path });
            lang.insert(format!("item.minecraft.{path}"), shown.clone());
            lang.insert(format!("block.minecraft.{path}"), shown);
            // The default attribute modifiers of the stacks the trace holds, from the game's
            // own items report.
            let mut components = serde_json::Map::new();
            let defaults = match path {
                "leather_chestplate" => Some(("armor", 3.0, "chest", "armor.chestplate")),
                "iron_chestplate" => Some(("armor", 6.0, "chest", "armor.chestplate")),
                _ => None,
            };
            if let Some((attribute, amount, group, id)) = defaults {
                components.insert(
                    "minecraft:attribute_modifiers".into(),
                    serde_json::json!([
                        {"type": format!("minecraft:{attribute}"), "amount": amount,
                         "id": format!("minecraft:{id}"), "operation": "add_value", "slot": group},
                        {"type": "minecraft:armor_toughness", "amount": 0.0,
                         "id": format!("minecraft:{id}"), "operation": "add_value", "slot": group}
                    ]),
                );
            }
            if path == "player_head" {
                components.insert(
                    "minecraft:attribute_modifiers".into(),
                    serde_json::json!([{"type": "minecraft:waypoint_transmit_range",
                        "amount": -1.0, "display": {"type": "hidden"},
                        "id": "minecraft:waypoint_transmit_range_hide",
                        "operation": "add_multiplied_total", "slot": "head"}]),
                );
            }
            if path == "diamond_sword" {
                components.insert(
                    "minecraft:attribute_modifiers".into(),
                    serde_json::json!([
                        {"type": "minecraft:attack_damage", "amount": 6.0,
                         "id": "minecraft:base_attack_damage", "operation": "add_value",
                         "slot": "mainhand"},
                        {"type": "minecraft:attack_speed", "amount": -2.4000000953674316,
                         "id": "minecraft:base_attack_speed", "operation": "add_value",
                         "slot": "mainhand"}
                    ]),
                );
            }
            let own = match path {
                "firework_rocket" => Some(("fireworks", serde_json::json!({"flight_duration": 1}))),
                "goat_horn" => Some(("instrument", "minecraft:ponder_goat_horn".into())),
                "music_disc_cat" => Some(("jukebox_playable", "minecraft:cat".into())),
                "bee_nest" => Some(("bees", serde_json::json!([]))),
                _ => None,
            };
            if let Some((component, value)) = own {
                components.insert(format!("minecraft:{component}"), value);
            }
            let rarity = match path {
                "player_head" | "goat_horn" | "music_disc_cat" | "ominous_bottle" => {
                    Some("uncommon")
                }
                "enchanted_golden_apple" | "enchanted_book" => Some("rare"),
                _ => None,
            };
            if let Some(rarity) = rarity {
                components.insert("minecraft:rarity".into(), rarity.into());
            }
            listing.push((
                name,
                i32::try_from(entry["max"].as_i64().unwrap()).unwrap(),
                components,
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
        // The jar's own strings for effects, attributes, trims, fish and containers.
        let jar_lang: std::collections::HashMap<String, String> =
            serde_json::from_slice(&crate_file(&["1.21.11-tooltips", "lang.json"])).unwrap();
        for (key, text) in jar_lang {
            lang.insert(key, text);
        }
        // Names of the effects, attributes, trims and fish the new traces show.
        for effect in [
            "speed",
            "slowness",
            "haste",
            "mining_fatigue",
            "strength",
            "instant_health",
            "instant_damage",
            "jump_boost",
            "nausea",
            "regeneration",
            "resistance",
            "fire_resistance",
            "water_breathing",
            "invisibility",
            "blindness",
            "night_vision",
            "hunger",
            "weakness",
            "poison",
            "wither",
            "health_boost",
            "absorption",
            "saturation",
            "glowing",
            "levitation",
            "luck",
            "slow_falling",
            "conduit_power",
            "darkness",
            "infested",
        ] {
            lang.insert(format!("effect.minecraft.{effect}"), title(effect));
        }
        for (key, text) in [
            ("item.minecraft.potion.effect.empty", "Uncraftable Potion"),
            (
                "item.minecraft.potion.effect.swiftness",
                "Potion of Swiftness",
            ),
            ("effect.minecraft.unluck", "Bad Luck"),
            ("effect.minecraft.dolphins_grace", "Dolphin's Grace"),
            (
                "effect.minecraft.hero_of_the_village",
                "Hero of the Village",
            ),
            (
                "attribute.name.waypoint_transmit_range",
                "Waypoint Transmit Range",
            ),
            ("attribute.name.safe_fall_distance", "Safe Fall Distance"),
        ] {
            lang.insert(key.into(), text.into());
        }
        for (key, text) in TOOLTIP_LANG {
            lang.insert((*key).into(), (*text).into());
        }
        crate::v774_chat::name_keys(&Default::default(), &lang);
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
        let mut registries = join_registries();
        registries.retain(|registry| registry.id != ENCHANTMENT_REGISTRY);
        registries.push(Registry {
            id: ENCHANTMENT_REGISTRY.into(),
            entries: names
                .into_iter()
                .map(|id| RegistryEntry { id, data: None })
                .collect(),
        });
        let mut lookups = RegistryLookups::from_registries(&registries, &[tags]).unwrap();
        // The static registries the server never sends, at the ids of the game's registries report.
        let at = |names: &[(usize, &str)]| {
            let mut list = vec![String::new(); names.iter().map(|n| n.0).max().unwrap() + 1];
            for (id, name) in names {
                list[*id] = format!("minecraft:{name}");
            }
            list
        };
        lookups.set_names(
            "minecraft:mob_effect",
            &at(&[(0, "speed"), (5, "instant_health"), (30, "bad_omen")]),
        );
        lookups.set_names("minecraft:potion", &at(&[(25, "strong_healing")]));
        lookups.set_names(
            "minecraft:attribute",
            &at(&[(0, "armor"), (2, "attack_damage"), (4, "attack_speed")]),
        );
        lookups.set_names("minecraft:block", &at(&[(1, "stone"), (9, "dirt")]));
        let statics: std::collections::HashMap<String, Vec<String>> =
            serde_json::from_slice(&crate_file(&["1.21.11-tooltips", "static-registries.json"]))
                .unwrap();
        for (registry, names) in &statics {
            lookups.set_names(registry, names);
        }
        (lookups, items, lang)
    }

    /// Checks the stacks of one trace against the lines the real client listed for them.
    fn check_trace(trace_file: &[&str], min_stacks: usize, min_extra: usize) {
        let (lookups, items, lang) = game();
        let (slots, tooltips) = recorded(trace_file, "tooltips");

        let (mut checked, mut with_extra, mut name_misses) = (0, 0, 0);
        for (index, real) in tooltips.iter().enumerate() {
            let Some(real) = real.as_array() else {
                continue;
            };
            let real: Vec<&str> = real.iter().filter_map(Value::as_str).collect();
            let slot = &slots[index];
            let ours = lines(slot, &lookups, &items, &lang);
            let ours: Vec<String> = ours.iter().map(|line| plain_text(line)).collect();
            println!("SLOT {index}\n  real {real:?}\n  ours {ours:?}");
            assert!(!ours.is_empty(), "slot {index} has no lines");
            // The probe's custom names carry literal quotes, one potion shows its
            // translation key and the item names come from a generated language table, so the
            // first line only has to match for plain stacks; every other line must be equal.
            let quirk = real[0].starts_with('"') || real[0].starts_with("item.");
            if !quirk && ours[0] != real[0] {
                println!("name differs, slot {index}: {:?} vs {:?}", ours[0], real[0]);
                name_misses += 1;
            }
            assert_eq!(ours[1..], real[1..], "slot {index}: {}", real[0]);
            with_extra += ours.len() - 1;
            checked += 1;
        }
        assert_eq!(name_misses, 0, "names differ");
        println!("{checked} stacks checked, {with_extra} extra lines matched");
        assert!(checked >= min_stacks);
        assert!(with_extra >= min_extra);
    }

    #[test]
    fn enchant_offer_lines_follow_the_real_tooltips() {
        use crate::v774_containers::EnchantOffer;
        let mut lang = Lang::new();
        lang.insert(
            "enchantment.minecraft.efficiency".into(),
            "Efficiency".into(),
        );
        lang.insert("enchantment.level.3".into(), "III".into());
        lang.insert("container.enchant.clue".into(), "%s . . . ?".into());
        let mut lookups = RegistryLookups::default();
        lookups.set_names(ENCHANTMENT_REGISTRY, &["minecraft:efficiency".to_string()]);
        let offer = |row, cost, lapis, clue| EnchantOffer {
            row,
            cost,
            clue,
            clue_level: 3,
            lapis,
        };
        let texts = |lines: Vec<Vec<FlatSpan>>| -> Vec<Vec<(String, u32)>> {
            lines
                .into_iter()
                .map(|line| line.into_iter().map(|s| (s.text, s.color)).collect())
                .collect()
        };
        // Enough levels and lapis: the clue (name gray, the rest white), an empty line, the
        // plain costs in gray.
        let shown = texts(enchant_offer_lines(
            &offer(1, 20, 5, 0),
            25,
            false,
            &lookups,
            &lang,
        ));
        assert_eq!(
            shown[0],
            vec![
                ("Efficiency III".to_string(), GRAY),
                (" . . . ?".to_string(), WHITE)
            ]
        );
        assert_eq!(shown[1], vec![(String::new(), GRAY)]);
        assert_eq!(shown[2], vec![("2 Lapis Lazuli".to_string(), GRAY)]);
        assert_eq!(shown[3], vec![("2 Enchantment Levels".to_string(), GRAY)]);
        // Too few levels: only the requirement, in red.
        let lines = enchant_offer_lines(&offer(2, 30, 5, 0), 5, false, &lookups, &lang);
        assert_eq!(lines.len(), 3);
        assert_eq!(
            texts(lines)[2],
            vec![("Level Requirement: 30".to_string(), RED)]
        );
        // One lapis for the second row: the lapis line turns red, the levels stay gray.
        let lines = enchant_offer_lines(&offer(1, 20, 1, 0), 40, false, &lookups, &lang);
        assert_eq!((lines[2][0].color, lines[3][0].color), (RED, GRAY));
        // Creative players pay nothing: the clue alone. No clue, no tooltip.
        assert_eq!(
            enchant_offer_lines(&offer(0, 10, 0, 0), 0, true, &lookups, &lang).len(),
            1
        );
        assert!(enchant_offer_lines(&offer(0, 10, 5, -1), 25, false, &lookups, &lang).is_empty());
    }

    #[test]
    fn a_hover_keeps_what_changes_the_look_of_its_icon() {
        let text = |v: &str| Nbt::String(v.into());
        let compound = |entries: Vec<(&str, Nbt)>| {
            Nbt::Compound(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
            )
        };
        let components = compound(vec![
            ("minecraft:item_model", text("diamond")),
            (
                "custom_model_data",
                compound(vec![
                    ("floats", Nbt::List(vec![Nbt::Float(2.0)])),
                    ("flags", Nbt::ByteArray(vec![1])),
                    ("strings", Nbt::List(vec![text("a")])),
                    ("colors", Nbt::IntArray(vec![255])),
                ]),
            ),
            (
                "profile",
                compound(vec![
                    ("id", Nbt::IntArray(vec![0, 0, 0, 1])),
                    ("texture", text("minecraft:entity/player/wide/alex")),
                ]),
            ),
        ]);
        let added = [
            DataComponent::ItemModel("minecraft:diamond".into()),
            DataComponent::CustomModelData(Box::new(CustomModelData {
                floats: vec![2.0],
                flags: vec![true],
                strings: vec!["a".into()],
                colors: vec![255],
            })),
            DataComponent::Profile(Box::new(ResolvableProfile {
                profile: ProfileKind::Partial {
                    name: None,
                    uuid: Some(1),
                    properties: Vec::new(),
                },
                skin_patch: PlayerSkinPatch {
                    body: Some("minecraft:entity/player/wide/alex".into()),
                    ..Default::default()
                },
            })),
        ];
        let items =
            ItemRegistry::from_items_report(br#"{"minecraft:stick": {}}"#.as_slice()).unwrap();
        let stack = hover_stack(
            "stick",
            1,
            Some(&components),
            &RegistryLookups::empty(),
            &items,
        )
        .unwrap();
        assert_eq!(stack.added, added);
    }

    #[test]
    fn a_chat_item_hover_gets_the_tooltip_of_that_stack() {
        let items =
            ItemRegistry::from_items_report(br#"{"minecraft:diamond_sword": {}}"#.as_slice())
                .unwrap();
        let mut lookups = RegistryLookups::empty();
        lookups.set_names(
            "minecraft:enchantment",
            &["minecraft:sharpness".to_string()],
        );
        let lang: Lang = [
            ("item.minecraft.diamond_sword", "Diamond Sword"),
            ("enchantment.minecraft.sharpness", "Sharpness"),
            ("enchantment.level.5", "V"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
        let components = Nbt::Compound(vec![
            (
                "minecraft:enchantments".into(),
                Nbt::Compound(vec![("minecraft:sharpness".into(), Nbt::Int(5))]),
            ),
            (
                "minecraft:lore".into(),
                Nbt::List(vec![Nbt::String("Lore line".into())]),
            ),
            ("minecraft:unknown".into(), Nbt::Int(1)),
        ]);
        let stack = hover_stack(
            "minecraft:diamond_sword",
            1,
            Some(&components),
            &lookups,
            &items,
        )
        .unwrap();
        let text: Vec<String> = lines(&stack, &lookups, &items, &lang)
            .iter()
            .map(|line| plain_text(line))
            .collect();
        assert_eq!(text[..3], ["Diamond Sword", "Sharpness V", "Lore line"]);
        assert!(hover_stack("minecraft:made_up", 1, None, &lookups, &items).is_none());
    }
}
