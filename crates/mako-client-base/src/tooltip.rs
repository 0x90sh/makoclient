use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use mako_inventory::items::{DYES, block_language_key, language_key};
use mako_protocol::nbt::{Nbt, read_root};
use mako_render::tile_mesh::pattern_file;
use mako_render::{Color, Ui, rgb, rgba};
use mako_world::blocks::block_id;
use mako_world::item_data::max_damage;
use mako_world::{Enchantment, ItemStack};

use crate::chat::{self, Span, Translations};
use crate::font::{BitmapFont, Format};
use crate::hud_mods::POTIONS;
use crate::text::{draw_spans, spans_width};

const MAX_LORE_LINES: usize = 32;
const MAX_EFFECTS: usize = 32;
const MAX_PATTERN_LINES: usize = 6;
const WHITE: u32 = 0xffffff;
const AQUA: u32 = 0x55ffff;
const GRAY: u32 = 0xaaaaaa;
const BLUE: u32 = 0x5555ff;
const RED: u32 = 0xff5555;
const DARK_PURPLE: u32 = 0xaa00aa;
const DARK_GRAY: u32 = 0x555555;
const YELLOW: u32 = 0xffff55;
const LIGHT_PURPLE: u32 = 0xff55ff;
const ENCHANTED_BOOK: u16 = 403;
const GOLDEN_APPLE: u16 = 322;
const DRAGON_EGG: u16 = 122;
const BEACON: u16 = 138;
const EXPERIENCE_BOTTLE: u16 = 384;
const SKULL: u16 = 397;
const NETHER_STAR: u16 = 399;
const FIRST_MUSIC_DISC: u16 = 2256;
const LAST_MUSIC_DISC: u16 = 2267;
const MAX_STORED_ENCHANTMENTS: usize = 32;
const POTION: u16 = 373;
const SPAWN_EGG: u16 = 383;
const BANNER: u16 = 425;
const SPLASH_BIT: u16 = 0x4000;
const DRINKABLE_BIT: u16 = 0x2000;
const AWKWARD_BIT: u16 = 0x10;
const THICK_BIT: u16 = 0x20;
const LEVEL_TWO_BIT: u16 = 0x20;
const EXTENDED_BIT: u16 = 0x40;
const MUNDANE_BIT: u16 = 0x40;
const HIDE_ADDITIONAL: i32 = 32;
const HIDE_ATTRIBUTES: i32 = 2;
const HIDE_UNBREAKABLE: i32 = 4;
const HIDE_CAN_DESTROY: i32 = 8;
const HIDE_CAN_PLACE_ON: i32 = 16;
const MAX_ATTRIBUTE_LINES: usize = 32;
const MAX_BLOCK_LINES: usize = 32;
const ATTACK_DAMAGE: &str = "generic.attackDamage";
const HARMFUL: [u8; 9] = [2, 4, 7, 9, 15, 17, 18, 19, 20];
// Name id, effect id, duration in ticks for regular, level II and extended.
const POTION_TYPES: [(u16, u8, [u32; 3]); 13] = [
    (1, 10, [900, 440, 1800]),
    (2, 1, [3600, 1800, 9600]),
    (3, 12, [3600, 0, 9600]),
    (4, 19, [900, 430, 1800]),
    (5, 6, [0, 0, 0]),
    (6, 16, [3600, 0, 9600]),
    (8, 18, [1800, 0, 4800]),
    (9, 5, [3600, 1800, 9600]),
    (10, 2, [1800, 0, 4800]),
    (11, 8, [3600, 1800, 9600]),
    (12, 7, [0, 0, 0]),
    (13, 13, [3600, 0, 9600]),
    (14, 14, [3600, 0, 9600]),
];
/// Every entity id the 1.8.9 client registers: a spawn egg with any of these damage values is named after it,
/// not only the eggs in the creative tab (all 256 damage values recorded with the oracle, `tooltips-189.json`).
const EGGS: [(u16, &str); 62] = [
    (1, "Item"),
    (2, "XPOrb"),
    (7, "ThrownEgg"),
    (8, "LeashKnot"),
    (9, "Painting"),
    (10, "Arrow"),
    (11, "Snowball"),
    (12, "Fireball"),
    (13, "SmallFireball"),
    (14, "ThrownEnderpearl"),
    (15, "EyeOfEnderSignal"),
    (16, "ThrownPotion"),
    (17, "ThrownExpBottle"),
    (18, "ItemFrame"),
    (19, "WitherSkull"),
    (20, "PrimedTnt"),
    (21, "FallingSand"),
    (22, "FireworksRocketEntity"),
    (30, "ArmorStand"),
    (40, "MinecartCommandBlock"),
    (41, "Boat"),
    (42, "MinecartRideable"),
    (43, "MinecartChest"),
    (44, "MinecartFurnace"),
    (45, "MinecartTNT"),
    (46, "MinecartHopper"),
    (47, "MinecartSpawner"),
    (48, "Mob"),
    (49, "Monster"),
    (50, "Creeper"),
    (51, "Skeleton"),
    (52, "Spider"),
    (53, "Giant"),
    (54, "Zombie"),
    (55, "Slime"),
    (56, "Ghast"),
    (57, "PigZombie"),
    (58, "Enderman"),
    (59, "CaveSpider"),
    (60, "Silverfish"),
    (61, "Blaze"),
    (62, "LavaSlime"),
    (63, "EnderDragon"),
    (64, "WitherBoss"),
    (65, "Bat"),
    (66, "Witch"),
    (67, "Endermite"),
    (68, "Guardian"),
    (90, "Pig"),
    (91, "Sheep"),
    (92, "Cow"),
    (93, "Chicken"),
    (94, "Squid"),
    (95, "Wolf"),
    (96, "MushroomCow"),
    (97, "SnowMan"),
    (98, "Ozelot"),
    (99, "VillagerGolem"),
    (100, "EntityHorse"),
    (101, "Rabbit"),
    (120, "Villager"),
    (200, "EnderCrystal"),
];
const ENCHANTMENTS: [(i16, &str); 25] = [
    (0, "protect.all"),
    (1, "protect.fire"),
    (2, "protect.fall"),
    (3, "protect.explosion"),
    (4, "protect.projectile"),
    (5, "oxygen"),
    (6, "waterWorker"),
    (7, "thorns"),
    (8, "waterWalker"),
    (16, "damage.all"),
    (17, "damage.undead"),
    (18, "damage.arthropods"),
    (19, "knockback"),
    (20, "fire"),
    (21, "lootBonus"),
    (32, "digging"),
    (33, "untouching"),
    (34, "durability"),
    (35, "lootBonusDigger"),
    (48, "arrowDamage"),
    (49, "arrowKnockback"),
    (50, "arrowFire"),
    (51, "arrowInfinite"),
    (61, "lootBonusFishing"),
    (62, "fishingSpeed"),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub color: Color,
    pub spans: Vec<Span>,
}

impl Line {
    pub fn plain(text: String, color: Color) -> Self {
        let spans = vec![Span {
            text: text.clone(),
            color,
            format: Format::default(),
        }];
        Self { text, color, spans }
    }

    pub fn coded(raw: &str, start: (Color, Format)) -> Self {
        let spans = chat::legacy_from(raw, start, rgb(WHITE));
        let color = spans.last().map_or(start.0, |span| span.color);
        Self {
            text: chat::plain(&spans),
            color,
            spans,
        }
    }

    fn append(&mut self, text: String, color: Color) {
        self.text.push_str(&text);
        self.spans.push(Span {
            text,
            color,
            format: Format::default(),
        });
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Display {
    name: Option<String>,
    lore: Vec<String>,
    hide_flags: i32,
    stored_enchantments: Vec<Enchantment>,
}

fn tag_nbt(stack: &ItemStack) -> Option<Nbt> {
    let mut raw = stack.raw_tag.as_deref()?;
    read_root(&mut raw).ok().flatten()
}

fn display(stack: &ItemStack, tag: Option<&Nbt>) -> Display {
    let Some(tag) = tag else {
        return Display::default();
    };
    let display = tag.get("display");
    let name = display.and_then(|tag| tag.str("Name")).map(str::to_owned);
    let lore = display
        .and_then(|tag| tag.get("Lore"))
        .and_then(Nbt::as_list)
        .into_iter()
        .flatten()
        .filter_map(Nbt::as_str)
        .take(MAX_LORE_LINES)
        .map(str::to_owned)
        .collect();
    let stored_enchantments = if stack.item == ENCHANTED_BOOK {
        tag.get("StoredEnchantments")
            .and_then(Nbt::as_list)
            .into_iter()
            .flatten()
            .filter_map(|tag| {
                Some(Enchantment {
                    id: i16::try_from(tag.int("id")?).ok()?,
                    level: i16::try_from(tag.int("lvl")?).ok()?,
                })
            })
            .take(MAX_STORED_ENCHANTMENTS)
            .collect()
    } else {
        Vec::new()
    };
    Display {
        name,
        lore,
        hide_flags: tag.int("HideFlags").unwrap_or(0),
        stored_enchantments,
    }
}

fn translate_with(lang: &Translations, key: &str, args: &[String]) -> String {
    let json = serde_json::json!({ "translate": key, "with": args }).to_string();
    crate::chat::plain(&crate::chat::parse(&json, lang))
}

fn translate(lang: &Translations, key: &str) -> String {
    let json = serde_json::json!({ "translate": key }).to_string();
    crate::chat::plain(&crate::chat::parse(&json, lang))
}

pub fn enchantment_name(lang: &Translations, id: i16, level: i16) -> String {
    let name = ENCHANTMENTS.iter().find(|(i, _)| *i == id).map_or_else(
        || format!("Unknown {id}"),
        |(_, key)| translate(lang, &format!("enchantment.{key}")),
    );
    let level = if (1..=10).contains(&level) {
        translate(lang, &format!("enchantment.level.{level}"))
    } else {
        level.to_string()
    };
    format!("{name} {level}")
}

struct Effect {
    id: u8,
    amplifier: u8,
    ticks: u32,
}

fn brewed_effects(meta: u16) -> Vec<Effect> {
    if meta & (SPLASH_BIT | DRINKABLE_BIT) == 0 {
        return Vec::new();
    }
    let Some(&(_, id, ticks)) = POTION_TYPES.iter().find(|(name, _, _)| *name == meta & 15) else {
        return Vec::new();
    };
    let index = if meta & EXTENDED_BIT != 0 {
        2
    } else if meta & LEVEL_TWO_BIT != 0 {
        1
    } else {
        0
    };
    let ticks = ticks[index];
    let ticks = if meta & SPLASH_BIT != 0 {
        ticks * 3 / 4
    } else {
        ticks
    };
    vec![Effect {
        id,
        amplifier: u8::from(meta & LEVEL_TWO_BIT != 0),
        ticks,
    }]
}

fn custom_effects(nbt: &Nbt) -> Vec<Effect> {
    nbt.get("CustomPotionEffects")
        .and_then(Nbt::as_list)
        .map(|list| {
            list.iter()
                .take(MAX_EFFECTS)
                .filter_map(|entry| {
                    Some(Effect {
                        id: u8::try_from(entry.int("Id")?).ok()?,
                        amplifier: u8::try_from(entry.int("Amplifier").unwrap_or(0)).unwrap_or(0),
                        ticks: u32::try_from(entry.int("Duration").unwrap_or(0)).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn potion_key(id: u8) -> Option<&'static str> {
    POTIONS
        .iter()
        .find(|kind| kind.id == id)
        .map(|kind| kind.key)
}

fn duration(ticks: u32) -> String {
    let seconds = ticks / 20;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn potency(lang: &Translations, amplifier: u8) -> String {
    if (1..=3).contains(&amplifier) {
        translate(lang, &format!("potion.potency.{amplifier}"))
    } else {
        (usize::from(amplifier) + 1).to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Modifier {
    attribute: String,
    amount: f64,
    operation: i32,
    uuid: (i64, i64),
}

const WEAPON_UUID: (i64, i64) = (-3801225194067177672, -6586624321849018929);
const ENCHANTMENT_SHARPNESS: i16 = 16;

fn default_attack(item: u16) -> Option<f64> {
    let amount = match item {
        269 | 284 => 1.0,
        270 | 273 | 285 => 2.0,
        256 | 271 | 274 | 286 => 3.0,
        257 | 268 | 275 | 277 | 283 => 4.0,
        258 | 272 | 278 => 5.0,
        267 | 279 => 6.0,
        276 => 7.0,
        _ => return None,
    };
    Some(amount)
}

fn tag_long(tag: &Nbt, key: &str) -> i64 {
    match tag.get(key) {
        Some(Nbt::Long(v)) => *v,
        Some(other) => other.as_int().map_or(0, i64::from),
        None => 0,
    }
}

fn attribute_modifiers(item: u16, tag: Option<&Nbt>, sharpness: i16) -> Vec<Modifier> {
    if let Some(list) = tag.and_then(|tag| tag.get("AttributeModifiers")) {
        let Some(list) = list.as_list() else {
            return Vec::new();
        };
        let read = list
            .iter()
            .filter_map(|entry| {
                let operation = entry.int("Operation").unwrap_or(0);
                let uuid = (tag_long(entry, "UUIDMost"), tag_long(entry, "UUIDLeast"));
                if entry.str("Name").is_none_or(str::is_empty)
                    || !(0..=2).contains(&operation)
                    || uuid.0 == 0
                    || uuid.1 == 0
                {
                    return None;
                }
                Some(Modifier {
                    attribute: entry.str("AttributeName")?.to_owned(),
                    amount: match entry.get("Amount")? {
                        Nbt::Double(v) => *v,
                        Nbt::Float(v) => f64::from(*v),
                        other => f64::from(other.as_int()?),
                    },
                    operation,
                    uuid,
                })
            })
            .take(MAX_ATTRIBUTE_LINES)
            .collect();
        return java_order(read);
    }
    default_attack(item)
        .map(|amount| Modifier {
            attribute: ATTACK_DAMAGE.to_owned(),
            amount: amount + f64::from(sharpness.max(0)) * 1.25,
            operation: 0,
            uuid: WEAPON_UUID,
        })
        .into_iter()
        .collect()
}

fn java_string_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0i32, |h, unit| {
        h.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}

fn java_uuid_hash((most, least): (i64, i64)) -> i32 {
    let hilo = most ^ least;
    ((hilo >> 32) as i32) ^ (hilo as i32)
}

fn hash_index(hash: i32, capacity: usize) -> usize {
    let hash = hash as u32;
    ((hash ^ (hash >> 16)) as usize) & (capacity - 1)
}

fn hash_capacity(initial: usize, count: usize) -> usize {
    let mut capacity = initial;
    while count > capacity * 3 / 4 {
        capacity *= 2;
    }
    capacity
}

fn java_order(modifiers: Vec<Modifier>) -> Vec<Modifier> {
    let mut groups: Vec<(i32, Vec<Modifier>)> = Vec::new();
    for modifier in modifiers {
        match groups
            .iter_mut()
            .find(|(_, group)| group[0].attribute == modifier.attribute)
        {
            Some((_, group)) => {
                if !group.iter().any(|m| m.uuid == modifier.uuid) {
                    group.push(modifier);
                }
            }
            None => groups.push((java_string_hash(&modifier.attribute), vec![modifier])),
        }
    }
    let keys = hash_capacity(16, groups.len());
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by_key(|&n| (hash_index(groups[n].0, keys), n));
    let mut out = Vec::new();
    for n in order {
        let group = std::mem::take(&mut groups[n].1);
        let values = hash_capacity(4, group.len());
        let mut inner: Vec<(usize, Modifier)> = group.into_iter().enumerate().collect();
        inner.sort_by_key(|(n, m)| (hash_index(java_uuid_hash(m.uuid), values), *n));
        out.extend(inner.into_iter().map(|(_, m)| m));
    }
    out
}

fn modifier_amount(amount: f64) -> String {
    let text = format!("{:.3}", amount.abs());
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// The attribute an effect changes, as shown under "When Applied:". The amount grows with each level; recorded
/// with the oracle for every effect at levels I to III (`brew_fx_*`).
fn effect_modifier(effect: &Effect) -> Option<Modifier> {
    let (attribute, amount, operation) = match effect.id {
        1 => ("generic.movementSpeed", 0.2, 2),
        2 => ("generic.movementSpeed", -0.15, 2),
        5 => ("generic.attackDamage", 1.3, 2),
        18 => ("generic.attackDamage", -0.5, 0),
        21 => ("generic.maxHealth", 4.0, 0),
        _ => return None,
    };
    Some(Modifier {
        attribute: attribute.to_owned(),
        amount: amount * f64::from(u16::from(effect.amplifier) + 1),
        operation,
        uuid: (0, 0),
    })
}

fn modifier_line(lang: &Translations, modifier: &Modifier) -> Option<Line> {
    let shown = if matches!(modifier.operation, 1 | 2) {
        modifier.amount * 100.0
    } else {
        modifier.amount
    };
    let (sign, color) = if shown > 0.0 {
        ("plus", BLUE)
    } else if shown < 0.0 {
        ("take", RED)
    } else {
        return None;
    };
    let name = translate(lang, &format!("attribute.name.{}", modifier.attribute));
    let key = format!("attribute.modifier.{sign}.{}", modifier.operation);
    Some(Line::plain(
        translate_with(lang, &key, &[modifier_amount(shown), name]),
        rgb(color),
    ))
}

fn block_list(out: &mut Vec<Line>, lang: &Translations, tag: &Nbt, field: &str, title: &str) {
    let Some(blocks) = tag.get(field).and_then(Nbt::as_list) else {
        return;
    };
    let blocks: Vec<&str> = blocks.iter().filter_map(Nbt::as_str).collect();
    if blocks.is_empty() {
        return;
    }
    out.push(Line::plain(String::new(), rgb(WHITE)));
    out.push(Line::plain(translate(lang, title), rgb(GRAY)));
    for name in blocks.into_iter().take(MAX_BLOCK_LINES) {
        let text = block_id(name)
            .and_then(block_language_key)
            .map_or_else(|| "missingno".to_owned(), |key| translate(lang, &key));
        out.push(Line::plain(text, rgb(DARK_GRAY)));
    }
}

fn effect_line(lang: &Translations, effect: &Effect) -> Line {
    let name = potion_key(effect.id).map_or_else(
        || format!("Effect {}", effect.id),
        |key| translate(lang, key),
    );
    let name = if effect.amplifier == 0 {
        name
    } else {
        format!("{name} {}", potency(lang, effect.amplifier))
    };
    let text = if effect.ticks == 0 {
        name
    } else {
        format!("{name} ({})", duration(effect.ticks))
    };
    let color = if HARMFUL.contains(&effect.id) {
        RED
    } else {
        GRAY
    };
    Line::plain(text, rgb(color))
}

/// The effects a potion shows and is named after. Custom effects in the tag replace the brewed ones, except on a
/// water bottle (damage 0), which shows none either way (recorded with the oracle, `brew_custom_*`).
fn potion_effects(meta: u16, tag: Option<&Nbt>) -> Vec<Effect> {
    if meta == 0 {
        return Vec::new();
    }
    let custom = tag.map(custom_effects).unwrap_or_default();
    if custom.is_empty() {
        brewed_effects(meta)
    } else {
        custom
    }
}

fn potion_name(lang: &Translations, meta: u16, effects: &[Effect]) -> Option<String> {
    if meta == 0 {
        return None;
    }
    let splash = if meta & SPLASH_BIT != 0 {
        format!("{} ", translate(lang, "potion.prefix.grenade"))
    } else {
        String::new()
    };
    if let Some(first) = effects.first() {
        let key = potion_key(first.id)?;
        return Some(format!(
            "{splash}{}",
            translate(lang, &format!("{key}.postfix"))
        ));
    }
    let base = if meta & AWKWARD_BIT != 0 {
        "awkward"
    } else if meta & THICK_BIT != 0 {
        "thick"
    } else if meta & MUNDANE_BIT != 0 {
        "mundane"
    } else {
        return None;
    };
    Some(format!(
        "{splash}{} {}",
        translate(lang, &format!("potion.prefix.{base}")),
        translate(lang, "item.potion.name")
    ))
}

fn spawn_egg_name(lang: &Translations, meta: u16) -> Option<String> {
    let (_, entity) = EGGS.iter().find(|(id, _)| *id == meta)?;
    Some(format!(
        "{} {}",
        translate(lang, "item.monsterPlacer.name"),
        translate(lang, &format!("entity.{entity}.name"))
    ))
}

fn special_name(stack: &ItemStack, lang: &Translations) -> Option<String> {
    let meta = u16::try_from(stack.damage).ok()?;
    match stack.item {
        POTION => potion_name(lang, meta, &potion_effects(meta, tag_nbt(stack).as_ref())),
        SPAWN_EGG => spawn_egg_name(lang, meta),
        _ => None,
    }
}

fn banner_lines(lang: &Translations, nbt: &Nbt) -> Vec<Line> {
    nbt.get("BlockEntityTag")
        .and_then(|tag| tag.get("Patterns"))
        .and_then(Nbt::as_list)
        .map_or_else(Vec::new, |list| {
            list.iter()
                .filter_map(|entry| {
                    let file = pattern_file(entry.str("Pattern")?)?;
                    if file == "base" {
                        return None;
                    }
                    let color = DYES[usize::try_from(entry.int("Color")?).ok()? & 15];
                    Some(Line::plain(
                        translate(lang, &format!("item.banner.{file}.{color}")),
                        rgb(GRAY),
                    ))
                })
                .take(MAX_PATTERN_LINES)
                .collect()
        })
}

pub fn strip_codes(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{a7}' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

fn name_of(stack: &ItemStack, lang: &Translations, custom: Option<&String>) -> String {
    match custom {
        Some(custom) => custom.clone(),
        None => special_name(stack, lang).unwrap_or_else(|| match language_key(stack) {
            Some(key) => translate(lang, &key),
            None => format!("Item {}", stack.item),
        }),
    }
}

pub fn display_name(stack: &ItemStack, lang: &Translations) -> String {
    let tag = tag_nbt(stack);
    let extra = display(stack, tag.as_ref());
    name_of(stack, lang, extra.name.as_ref())
}

pub fn has_custom_name(stack: &ItemStack) -> bool {
    let tag = tag_nbt(stack);
    display(stack, tag.as_ref()).name.is_some()
}

static ADVANCED: AtomicBool = AtomicBool::new(false);

pub fn set_advanced(on: bool) {
    ADVANCED.store(on, Ordering::Relaxed);
}

pub fn advanced() -> bool {
    ADVANCED.load(Ordering::Relaxed)
}

pub fn has_subtypes(item: u16) -> bool {
    matches!(
        item,
        1 | 3
            | 5
            | 6
            | 12
            | 17
            | 18
            | 19
            | 24
            | 31
            | 35
            | 37
            | 38
            | 44
            | 95
            | 97
            | 98
            | 126
            | 139
            | 145
            | 155
            | 159
            | 160
            | 161
            | 162
            | 168
            | 171
            | 175
            | 179
            | 182
            | 263
            | 322
            | 349
            | 350
            | 351
            | 373
            | 383
            | 397
            | 425
    )
}

struct Kept {
    stack: ItemStack,
    lang: u64,
    advanced: bool,
    lines: Vec<Line>,
}

/// A hovered item asks every frame, so the last answer is kept: building it parses the item's
/// tag and translates each line.
pub fn lines(stack: &ItemStack, lang: &Translations) -> Vec<Line> {
    thread_local! {
        static LAST: RefCell<Option<Kept>> = const { RefCell::new(None) };
    }
    let advanced = advanced();
    LAST.with_borrow_mut(|last| {
        if let Some(kept) = last
            && kept.lang == lang.generation()
            && kept.advanced == advanced
            && kept.stack == *stack
        {
            return kept.lines.clone();
        }
        let lines = lines_with(stack, lang, advanced);
        *last = Some(Kept {
            stack: stack.clone(),
            lang: lang.generation(),
            advanced,
            lines: lines.clone(),
        });
        lines
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl Rarity {
    fn color(self) -> u32 {
        match self {
            Self::Common => WHITE,
            Self::Uncommon => YELLOW,
            Self::Rare => AQUA,
            Self::Epic => LIGHT_PURPLE,
        }
    }
}

fn rarity(stack: &ItemStack, stored_enchantments: bool) -> Rarity {
    let base = match stack.item {
        DRAGON_EGG => Rarity::Epic,
        GOLDEN_APPLE if stack.damage == 0 => Rarity::Rare,
        GOLDEN_APPLE => Rarity::Epic,
        BEACON | FIRST_MUSIC_DISC..=LAST_MUSIC_DISC => Rarity::Rare,
        EXPERIENCE_BOTTLE | SKULL | NETHER_STAR => Rarity::Uncommon,
        ENCHANTED_BOOK if stored_enchantments => Rarity::Uncommon,
        _ => Rarity::Common,
    };
    if stack.enchantments.is_empty() {
        return base;
    }
    match base {
        Rarity::Common | Rarity::Uncommon => Rarity::Rare,
        Rarity::Rare | Rarity::Epic => Rarity::Epic,
    }
}

pub fn held_name(stack: &ItemStack, lang: &Translations) -> Vec<Span> {
    let tag = tag_nbt(stack);
    let extra = display(stack, tag.as_ref());
    let name = name_of(stack, lang, extra.name.as_ref());
    let start = Format {
        italic: extra.name.is_some(),
        ..Format::default()
    };
    Line::coded(&name, (rgb(WHITE), start)).spans
}

pub fn lines_with(stack: &ItemStack, lang: &Translations, advanced: bool) -> Vec<Line> {
    let tag = tag_nbt(stack);
    let extra = display(stack, tag.as_ref());
    let meta = u16::try_from(stack.damage).unwrap_or(0);
    let base = rarity(stack, !extra.stored_enchantments.is_empty()).color();
    let name = name_of(stack, lang, extra.name.as_ref());
    let start = Format {
        italic: extra.name.is_some(),
        ..Format::default()
    };
    let mut title = Line::coded(&name, (rgb(base), start));
    if advanced && !title.text.is_empty() {
        let suffix = if has_subtypes(stack.item) {
            format!(" (#{:04}/{})", stack.item, stack.damage)
        } else {
            format!(" (#{:04})", stack.item)
        };
        title.append(suffix, rgb(WHITE));
    }
    let mut out = vec![title];
    let enchants = if stack.item == ENCHANTED_BOOK && extra.hide_flags & 32 == 0 {
        extra.stored_enchantments.as_slice()
    } else if extra.hide_flags & 1 == 0 {
        stack.enchantments.as_slice()
    } else {
        &[]
    };
    for e in enchants {
        out.push(Line::plain(
            enchantment_name(lang, e.id, e.level),
            rgb(GRAY),
        ));
    }
    if stack.item == POTION && extra.hide_flags & HIDE_ADDITIONAL == 0 {
        let effects = potion_effects(meta, tag.as_ref());
        if effects.is_empty() && meta != 0 {
            out.push(Line::plain(translate(lang, "potion.empty"), rgb(GRAY)));
        }
        out.extend(effects.iter().map(|effect| effect_line(lang, effect)));
        let applied: Vec<Line> = effects
            .iter()
            .filter_map(effect_modifier)
            .filter_map(|modifier| modifier_line(lang, &modifier))
            .collect();
        if !applied.is_empty() {
            out.push(Line::plain(String::new(), rgb(WHITE)));
            out.push(Line::plain(
                translate(lang, "potion.effects.whenDrank"),
                rgb(DARK_PURPLE),
            ));
            out.extend(applied);
        }
    }
    if stack.item == BANNER
        && extra.hide_flags & HIDE_ADDITIONAL == 0
        && let Some(tag) = &tag
    {
        out.extend(banner_lines(lang, tag));
    }
    for lore in &extra.lore {
        let italic = Format {
            italic: true,
            ..Format::default()
        };
        out.push(Line::coded(lore, (rgb(DARK_PURPLE), italic)));
    }
    if extra.hide_flags & HIDE_ATTRIBUTES == 0 {
        let sharpness = stack.enchantment_level(ENCHANTMENT_SHARPNESS);
        let modifiers = attribute_modifiers(stack.item, tag.as_ref(), sharpness);
        if !modifiers.is_empty() {
            out.push(Line::plain(String::new(), rgb(WHITE)));
        }
        out.extend(modifiers.iter().filter_map(|m| modifier_line(lang, m)));
    }
    if let Some(tag) = &tag {
        if extra.hide_flags & HIDE_UNBREAKABLE == 0
            && tag.int("Unbreakable").is_some_and(|v| v != 0)
        {
            out.push(Line::plain(translate(lang, "item.unbreakable"), rgb(BLUE)));
        }
        if extra.hide_flags & HIDE_CAN_DESTROY == 0 {
            block_list(&mut out, lang, tag, "CanDestroy", "item.canBreak");
        }
        if extra.hide_flags & HIDE_CAN_PLACE_ON == 0 {
            block_list(&mut out, lang, tag, "CanPlaceOn", "item.canPlace");
        }
    }
    if advanced {
        let max = max_damage(stack.item);
        if max > 0 && stack.damage > 0 {
            out.push(Line::plain(
                format!(
                    "Durability: {} / {max}",
                    i32::from(max) - i32::from(stack.damage)
                ),
                rgb(GRAY),
            ));
        }
        out.push(Line::plain(
            crate::chat_item::registry_name(stack.item).map_or_else(
                || format!("minecraft:{}", stack.item),
                |name| format!("minecraft:{name}"),
            ),
            rgb(DARK_GRAY),
        ));
        if let Some(Nbt::Compound(tags)) = &tag {
            out.push(Line::plain(
                format!("NBT: {} tag(s)", tags.len()),
                rgb(DARK_GRAY),
            ));
        }
    }
    out
}

const LINE_STEP: f32 = 10.0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TooltipScroll {
    lines_per_notch: u32,
    offset: u32,
    max: u32,
    target: Option<u64>,
    shown: bool,
}

impl TooltipScroll {
    pub fn configure(&mut self, lines_per_notch: Option<u32>) {
        self.lines_per_notch = lines_per_notch.unwrap_or(0);
        if self.lines_per_notch == 0 {
            self.offset = 0;
        }
    }

    pub fn begin_frame(&mut self) {
        self.shown = false;
    }

    pub fn end_frame(&mut self) {
        if !self.shown {
            self.target = None;
            self.offset = 0;
            self.max = 0;
        }
    }

    pub fn show(&mut self, target: u64, overflow: f32) -> f32 {
        if self.target != Some(target) {
            self.target = Some(target);
            self.offset = 0;
        }
        self.shown = true;
        let overflow = if overflow.is_finite() {
            overflow.max(0.0)
        } else {
            0.0
        };
        self.max = if self.lines_per_notch == 0 {
            0
        } else {
            (overflow / LINE_STEP).ceil() as u32
        };
        self.offset = self.offset.min(self.max);
        (self.offset as f32 * LINE_STEP).min(overflow)
    }

    pub fn wheel(&mut self, notches: i32) -> bool {
        if self.lines_per_notch == 0 || self.max == 0 || self.target.is_none() || notches == 0 {
            return false;
        }
        let lines = notches.unsigned_abs().saturating_mul(self.lines_per_notch);
        self.offset = if notches < 0 {
            self.offset.saturating_add(lines).min(self.max)
        } else {
            self.offset.saturating_sub(lines)
        };
        true
    }
}

pub fn draw_lines(ui: &mut Ui, font: &BitmapFont, lines: &[Line], x: f32, y: f32) {
    draw_lines_scrolled(ui, font, lines, (x, y), None);
}

pub fn draw_lines_scrolled(
    ui: &mut Ui,
    font: &BitmapFont,
    lines: &[Line],
    (x, y): (f32, f32),
    scroll: Option<(&mut TooltipScroll, u64)>,
) {
    let (w, h) = ui.size();
    let width = lines
        .iter()
        .map(|l| spans_width(font, &l.spans))
        .fold(0.0, f32::max);
    let height = 8.0 + (lines.len().saturating_sub(1)) as f32 * 10.0 + 2.0;
    let mut left = x + 12.0;
    if left + width + 4.0 > w {
        left = x - 16.0 - width;
    }
    let left = left.max(4.0);
    let top = (y - 12.0).clamp(4.0, (h - height - 4.0).max(4.0));
    let top = match scroll {
        Some((scroll, target)) => top - scroll.show(target, height + 8.0 - h),
        None => top,
    };
    ui.rect(
        left - 3.0,
        top - 4.0,
        width + 6.0,
        height + 8.0,
        rgba(0x100010, 0.94),
        0.0,
    );
    ui.rect(
        left - 3.0,
        top - 4.0,
        width + 6.0,
        1.0,
        rgba(0x5000ff, 0.8),
        0.0,
    );
    ui.rect(
        left - 3.0,
        top + height + 3.0,
        width + 6.0,
        1.0,
        rgba(0x28007f, 0.8),
        0.0,
    );
    let mut at = top;
    for (i, line) in lines.iter().enumerate() {
        draw_spans(font, ui, (left, at), &line.spans, 1.0, true);
        at += if i == 0 { 12.0 } else { 10.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enchanted(item: u16, damage: i16) -> ItemStack {
        let mut stack = ItemStack::new(item, 1, damage);
        stack.enchantments.push(Enchantment { id: 16, level: 1 });
        stack
    }

    #[test]
    fn the_title_colour_follows_the_item_rarity() {
        assert_eq!(rarity(&ItemStack::new(276, 1, 0), false).color(), WHITE);
        assert_eq!(rarity(&enchanted(276, 0), false).color(), AQUA);
        assert_eq!(rarity(&ItemStack::new(322, 1, 0), false).color(), AQUA);
        assert_eq!(
            rarity(&ItemStack::new(322, 1, 1), false).color(),
            LIGHT_PURPLE
        );
        assert_eq!(
            rarity(&ItemStack::new(122, 1, 0), false).color(),
            LIGHT_PURPLE
        );
        assert_eq!(rarity(&ItemStack::new(138, 1, 0), false).color(), AQUA);
        assert_eq!(rarity(&ItemStack::new(384, 1, 0), false).color(), YELLOW);
        assert_eq!(rarity(&ItemStack::new(397, 1, 0), false).color(), YELLOW);
        assert_eq!(rarity(&ItemStack::new(397, 1, 4), false).color(), YELLOW);
        assert_eq!(rarity(&ItemStack::new(399, 1, 0), false).color(), YELLOW);
        assert_eq!(rarity(&enchanted(138, 0), false).color(), LIGHT_PURPLE);
        assert_eq!(rarity(&enchanted(322, 0), false).color(), LIGHT_PURPLE);
        assert_eq!(rarity(&enchanted(322, 1), false).color(), LIGHT_PURPLE);
        assert_eq!(rarity(&enchanted(399, 0), false).color(), AQUA);
        assert_eq!(rarity(&ItemStack::new(2256, 1, 0), false).color(), AQUA);
        assert_eq!(rarity(&ItemStack::new(2267, 1, 0), false).color(), AQUA);
        assert_eq!(rarity(&ItemStack::new(2268, 1, 0), false).color(), WHITE);
        assert_eq!(rarity(&ItemStack::new(403, 1, 0), true).color(), YELLOW);
        assert_eq!(rarity(&ItemStack::new(403, 1, 0), false).color(), WHITE);
    }

    #[test]
    fn the_floating_held_name_is_white_even_for_enchanted_items() {
        let lang = Translations::default();
        let spans = held_name(&enchanted(276, 0), &lang);
        assert!(!spans.is_empty());
        assert!(spans.iter().all(|span| span.color == rgb(WHITE)));
        let title = lines_with(&enchanted(276, 0), &lang, false);
        assert_eq!(title[0].spans[0].color, rgb(AQUA));
    }

    #[test]
    fn wheel_scrolls_only_tooltips_taller_than_the_screen() {
        let mut scroll = TooltipScroll::default();
        scroll.configure(Some(1));
        scroll.begin_frame();
        assert_eq!(scroll.show(7, -20.0), 0.0);
        scroll.end_frame();
        assert!(!scroll.wheel(-1));
        scroll.begin_frame();
        assert_eq!(scroll.show(7, 25.0), 0.0);
        scroll.end_frame();
        assert!(scroll.wheel(-1));
        scroll.begin_frame();
        assert_eq!(scroll.show(7, 25.0), 10.0);
        assert!(scroll.wheel(-5));
        assert_eq!(scroll.show(7, 25.0), 25.0);
        assert!(scroll.wheel(1));
        assert_eq!(scroll.show(7, 25.0), 20.0);
        assert!(scroll.wheel(9));
        assert_eq!(scroll.show(7, 25.0), 0.0);
    }

    #[test]
    fn scroll_resets_for_a_new_item_when_hidden_or_when_disabled() {
        let mut scroll = TooltipScroll::default();
        scroll.configure(Some(2));
        scroll.show(1, 100.0);
        assert!(scroll.wheel(-1));
        assert_eq!(scroll.show(1, 100.0), 20.0);
        assert_eq!(scroll.show(2, 100.0), 0.0);
        assert!(scroll.wheel(-1));
        scroll.begin_frame();
        scroll.end_frame();
        assert!(!scroll.wheel(-1));
        assert_eq!(scroll.show(2, 100.0), 0.0);
        assert!(scroll.wheel(-1));
        scroll.configure(None);
        assert_eq!(scroll.show(2, 100.0), 0.0);
        assert!(!scroll.wheel(-1));
    }
    use mako_protocol::nbt::write_root;

    fn lang() -> Translations {
        Translations::parse(
            "item.swordIron.name=Iron Sword\nenchantment.damage.all=Sharpness\nenchantment.level.2=II\nattribute.modifier.plus.0=+%s %s\nattribute.modifier.plus.1=+%s%% %s\nattribute.modifier.take.0=-%s %s\nattribute.name.generic.attackDamage=Attack Damage\nattribute.name.generic.movementSpeed=Speed\nitem.unbreakable=Unbreakable\nitem.canBreak=Can break:\nitem.canPlace=Can be placed on:\ntile.stone.stone.name=Stone\ntile.dirt.name=Dirt\n",
        )
    }

    fn sword() -> ItemStack {
        ItemStack {
            item: 267,
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            tag_hash: 0,
            raw_tag: None,
            dye: None,
            skull_owner: None,
        }
    }

    fn name(out: &mut Vec<u8>, text: &str) {
        out.extend((text.len() as u16).to_be_bytes());
        out.extend(text.as_bytes());
    }

    #[test]
    fn plain_item_shows_its_language_name() {
        let out = lines(&sword(), &lang());
        let text: Vec<&str> = out.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(text, ["Iron Sword", "", "+6 Attack Damage"]);
        assert_eq!(out[2].color, rgb(BLUE));
    }

    #[test]
    fn enchantments_use_numerals_from_the_language_file() {
        let mut stack = sword();
        stack.enchantments.push(Enchantment { id: 16, level: 2 });
        let out = lines(&stack, &lang());
        assert_eq!(out[0].color, rgb(AQUA));
        assert_eq!(out[1].text, "Sharpness II");
        stack.enchantments[0].level = 11;
        assert_eq!(lines(&stack, &lang())[1].text, "Sharpness 11");
    }

    #[test]
    fn custom_name_and_lore_come_from_the_tag() {
        let mut raw = vec![10];
        name(&mut raw, "");
        raw.push(10);
        name(&mut raw, "display");
        raw.push(8);
        name(&mut raw, "Name");
        name(&mut raw, "\u{a7}cBlade");
        raw.push(9);
        name(&mut raw, "Lore");
        raw.push(8);
        raw.extend(2i32.to_be_bytes());
        name(&mut raw, "\u{a7}9first");
        name(&mut raw, "second");
        raw.extend([0, 0]);
        let mut stack = sword();
        stack.tag_hash = 1;
        stack.raw_tag = Some(raw.into_boxed_slice());
        let out = lines(&stack, &lang());
        assert_eq!(out[0].text, "Blade");
        assert_eq!(out[0].color, rgb(0xff5555));
        assert_eq!(out[1].text, "first");
        assert_eq!(out[1].color, rgb(0x5555ff));
        assert_eq!(out[2].text, "second");
        assert_eq!(out[2].color, rgb(DARK_PURPLE));
    }

    #[test]
    fn custom_names_and_lore_are_italic_and_plain_names_are_not() {
        let mut raw = vec![10];
        name(&mut raw, "");
        raw.push(10);
        name(&mut raw, "display");
        raw.push(8);
        name(&mut raw, "Name");
        name(&mut raw, "Blade");
        raw.push(9);
        name(&mut raw, "Lore");
        raw.push(8);
        raw.extend(1i32.to_be_bytes());
        name(&mut raw, "\u{a7}9first");
        raw.extend([0, 0]);
        let mut stack = sword();
        stack.tag_hash = 1;
        stack.raw_tag = Some(raw.into_boxed_slice());
        let out = lines(&stack, &lang());
        assert!(out[0].spans[0].format.italic);
        assert!(!out[1].spans[0].format.italic);
        assert!(!lines(&sword(), &lang())[0].spans[0].format.italic);
        let lore = &lines(&item_with_lore("plain"), &lang())[1];
        assert!(lore.spans[0].format.italic);
    }

    fn item_with_lore(text: &str) -> ItemStack {
        let mut raw = vec![10];
        name(&mut raw, "");
        raw.push(10);
        name(&mut raw, "display");
        raw.push(9);
        name(&mut raw, "Lore");
        raw.push(8);
        raw.extend(1i32.to_be_bytes());
        name(&mut raw, text);
        raw.extend([0, 0]);
        let mut stack = sword();
        stack.tag_hash = 1;
        stack.raw_tag = Some(raw.into_boxed_slice());
        stack
    }

    #[test]
    fn advanced_suffix_is_white_even_for_coloured_names() {
        let mut stack = sword();
        stack.enchantments.push(Enchantment { id: 16, level: 1 });
        let out = lines_with(&stack, &lang(), true);
        assert_eq!(out[0].spans[0].color, rgb(AQUA));
        assert_eq!(out[0].spans[1].color, rgb(WHITE));
        assert!(!out[0].spans[1].format.italic);
    }

    #[test]
    fn advanced_tooltips_add_the_item_id_and_registry_name() {
        let out = lines_with(&sword(), &lang(), true);
        assert_eq!(out[0].text, "Iron Sword (#0267)");
        assert_eq!(
            out.last().map(|l| l.text.as_str()),
            Some("minecraft:iron_sword")
        );
        assert_eq!(out.last().map(|l| l.color), Some(rgb(DARK_GRAY)));
        assert_eq!(lines_with(&sword(), &lang(), false).len(), 3);
    }

    #[test]
    fn advanced_tooltips_show_damage_values_and_durability() {
        let mut stack = sword();
        stack.damage = 50;
        let out = lines_with(&stack, &lang(), true);
        assert_eq!(out[3].text, "Durability: 200 / 250");
        assert_eq!(out[4].text, "minecraft:iron_sword");
        let wool = lines_with(&item(35, 14), &lang(), true);
        assert_eq!(wool[0].text, "tile.cloth.red.name (#0035/14)");
        assert!(
            !lines_with(&sword(), &lang(), true)
                .iter()
                .any(|l| l.text.starts_with("Durability"))
        );
    }

    #[test]
    fn advanced_tooltips_count_the_tags() {
        let mut raw = vec![10];
        name(&mut raw, "");
        raw.push(3);
        name(&mut raw, "RepairCost");
        raw.extend(1i32.to_be_bytes());
        raw.extend([0]);
        let mut stack = sword();
        stack.tag_hash = 1;
        stack.raw_tag = Some(raw.into_boxed_slice());
        let out = lines_with(&stack, &lang(), true);
        assert_eq!(out.last().map(|l| l.text.as_str()), Some("NBT: 1 tag(s)"));
    }

    #[test]
    fn broken_tags_are_ignored() {
        let mut stack = sword();
        stack.raw_tag = Some(vec![10, 0, 0, 9, 255].into_boxed_slice());
        assert_eq!(lines(&stack, &lang()), lines(&sword(), &lang()));
    }

    fn text_of(stack: &ItemStack) -> Vec<String> {
        lines(stack, &lang()).into_iter().map(|l| l.text).collect()
    }

    fn with_tag(mut stack: ItemStack, fields: Vec<(&str, Nbt)>) -> ItemStack {
        let fields = fields
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();
        stack.raw_tag = tagged(Nbt::Compound(fields));
        stack.tag_hash = 1;
        stack
    }

    fn strings(items: &[&str]) -> Nbt {
        Nbt::List(items.iter().map(|s| Nbt::String((*s).to_owned())).collect())
    }

    fn modifier(name: &str, amount: f64, operation: i32, most: i64) -> Nbt {
        Nbt::Compound(vec![
            ("AttributeName".to_owned(), Nbt::String(name.to_owned())),
            ("Name".to_owned(), Nbt::String("probe".to_owned())),
            ("Amount".to_owned(), Nbt::Double(amount)),
            ("Operation".to_owned(), Nbt::Int(operation)),
            ("UUIDMost".to_owned(), Nbt::Long(most)),
            ("UUIDLeast".to_owned(), Nbt::Long(1)),
        ])
    }

    #[test]
    fn tools_show_their_attack_damage() {
        assert_eq!(text_of(&item(276, 0))[2], "+7 Attack Damage");
        assert_eq!(text_of(&item(279, 0))[2], "+6 Attack Damage");
        assert_eq!(text_of(&item(285, 0))[2], "+2 Attack Damage");
        assert_eq!(text_of(&item(269, 0))[2], "+1 Attack Damage");
        assert_eq!(text_of(&item(290, 0)).len(), 1);
        assert_eq!(text_of(&item(1, 0)).len(), 1);
    }

    #[test]
    fn custom_attribute_modifiers_replace_the_defaults() {
        let stack = with_tag(
            sword(),
            vec![(
                "AttributeModifiers",
                Nbt::List(vec![
                    modifier("generic.attackDamage", 2.5, 0, 1),
                    modifier("generic.movementSpeed", 0.125, 1, 2),
                    modifier("generic.attackDamage", -1.0, 0, 4),
                    modifier("generic.attackDamage", 0.0, 0, 5),
                ]),
            )],
        );
        let out = lines(&stack, &lang());
        let text: Vec<&str> = out.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            text,
            [
                "Iron Sword",
                "",
                "+12.5% Speed",
                "+2.5 Attack Damage",
                "-1 Attack Damage"
            ]
        );
        assert_eq!(out[4].color, rgb(RED));
        let none = with_tag(sword(), vec![("AttributeModifiers", Nbt::List(Vec::new()))]);
        assert_eq!(text_of(&none), ["Iron Sword"]);
    }

    #[test]
    fn sharpness_adds_to_the_weapon_damage_only() {
        let mut sword = item(267, 0);
        sword.enchantments.push(Enchantment { id: 16, level: 1 });
        assert_eq!(text_of(&sword)[3], "+7.25 Attack Damage");
        let mut stick = item(280, 0);
        stick.enchantments.push(Enchantment { id: 16, level: 3 });
        assert_eq!(text_of(&stick).len(), 2);
    }

    #[test]
    fn unbreakable_and_block_lists_follow_the_attributes() {
        let stack = with_tag(
            sword(),
            vec![
                ("Unbreakable", Nbt::Byte(1)),
                ("CanDestroy", strings(&["minecraft:stone", "nothing"])),
                ("CanPlaceOn", strings(&["dirt"])),
            ],
        );
        let out = lines(&stack, &lang());
        let text: Vec<&str> = out.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            text,
            [
                "Iron Sword",
                "",
                "+6 Attack Damage",
                "Unbreakable",
                "",
                "Can break:",
                "Stone",
                "missingno",
                "",
                "Can be placed on:",
                "Dirt",
            ]
        );
        assert_eq!(out[3].color, rgb(BLUE));
        assert_eq!(out[5].color, rgb(GRAY));
        assert_eq!(out[6].color, rgb(DARK_GRAY));
    }

    #[test]
    fn hide_flags_hide_each_section() {
        let fields = |flags: i32| {
            vec![
                ("HideFlags", Nbt::Int(flags)),
                ("Unbreakable", Nbt::Byte(1)),
                ("CanDestroy", strings(&["stone"])),
                ("CanPlaceOn", strings(&["dirt"])),
            ]
        };
        assert_eq!(
            text_of(&with_tag(sword(), fields(2 | 4 | 8 | 16))),
            ["Iron Sword"]
        );
        assert!(!text_of(&with_tag(sword(), fields(2))).contains(&"+6 Attack Damage".to_owned()));
        assert!(!text_of(&with_tag(sword(), fields(4))).contains(&"Unbreakable".to_owned()));
        assert!(!text_of(&with_tag(sword(), fields(8))).contains(&"Can break:".to_owned()));
        assert!(!text_of(&with_tag(sword(), fields(16))).contains(&"Can be placed on:".to_owned()));
    }

    const CODES: [u32; 16] = [
        0x000000, 0x0000aa, 0x00aa00, 0x00aaaa, 0xaa0000, 0xaa00aa, 0xffaa00, 0xaaaaaa, 0x555555,
        0x5555ff, 0x55ff55, 0x55ffff, 0xff5555, 0xff55ff, 0xffff55, 0xffffff,
    ];

    fn last_color(raw: &str) -> Color {
        let mut color = rgb(GRAY);
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            if c == '\u{a7}'
                && let Some(code) = chars.next().and_then(|code| code.to_digit(16))
            {
                color = rgb(CODES[code as usize]);
            }
        }
        color
    }

    /// Potions, spawn eggs and banners need many language keys, so this test reads the real `en_US.lang` from the
    /// 1.8.9 jar (CI downloads it from Mojang) and compares every line, the name included.
    #[test]
    fn brewing_egg_and_banner_tooltips_match_the_real_client() -> anyhow::Result<()> {
        let jar = mako_assets::MinecraftDir::locate().and_then(|dir| dir.version("1.8.9"));
        let mut jar = match jar {
            Ok(jar) => jar,
            Err(error) if std::env::var_os("CI").is_some() => {
                anyhow::bail!("CI has no 1.8.9 jar: {error}")
            }
            Err(_) => return Ok(()),
        };
        let mut lang = Translations::default();
        for layer in jar.read_layers("assets/minecraft/lang/en_US.lang")? {
            lang.extend(&String::from_utf8_lossy(&layer));
        }
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../mako-client/tests/fixtures/tooltips-189.json"
        ))?;
        let samples = fixture
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("fixture is not an object"))?;
        let mut checked = 0;
        let mut failures = Vec::new();
        for (name, sample) in samples.iter().filter(|(name, _)| name.starts_with("brew_")) {
            let slot = sample["slot"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing slot in {name}"))?;
            let wire: Vec<u8> = (0..slot.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&slot[i..i + 2], 16))
                .collect::<Result<_, _>>()?;
            let stack = mako_protocol::slot::read_slot(&mut wire.as_slice())?
                .ok_or_else(|| anyhow::anyhow!("empty slot in {name}"))?;
            let expected: Vec<String> = serde_json::from_value(sample["tooltip"].clone())?;
            let actual = lines_with(&stack, &lang, false);
            let text: Vec<&str> = actual.iter().map(|l| l.text.as_str()).collect();
            let want: Vec<String> = expected.iter().map(|l| strip_codes(l)).collect();
            if text != want {
                failures.push(format!("{name}: {text:?}, java {want:?}"));
                continue;
            }
            for (line, raw) in actual[1..].iter().zip(&expected[1..]) {
                if !raw.is_empty() && line.color != last_color(raw) {
                    failures.push(format!("{name}: colour of {raw:?}"));
                }
            }
            checked += 1;
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        assert!(checked >= 300, "only {checked} samples");
        Ok(())
    }

    #[test]
    fn tooltips_match_the_real_client() -> anyhow::Result<()> {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../mako-client/tests/fixtures/tooltips-189.json"
        ))?;
        let lang = Translations::parse(
            "enchantment.damage.all=Sharpness\nenchantment.damage.undead=Smite\n\
             enchantment.damage.arthropods=Bane of Arthropods\nenchantment.level.1=I\n\
             enchantment.level.2=II\nenchantment.level.3=III\nenchantment.level.5=V\n\
             attribute.modifier.plus.0=+%s %s\nattribute.modifier.plus.1=+%s%% %s\n\
             attribute.modifier.plus.2=+%s%% %s\nattribute.modifier.take.0=-%s %s\n\
             attribute.name.generic.attackDamage=Attack Damage\n\
             attribute.name.generic.movementSpeed=Speed\n\
             attribute.name.generic.maxHealth=Max Health\n\
             attribute.name.generic.knockbackResistance=Knockback Resistance\n\
             item.unbreakable=Unbreakable\nitem.canBreak=Can break:\n\
             item.canPlace=Can be placed on:\ntile.stone.stone.name=Stone\ntile.dirt.name=Dirt\n\
             tile.redstoneDust.name=Redstone Dust\ntile.cloth.name=Wool\n\
             tile.wood.name=Wooden Planks",
        );
        let samples = fixture
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("fixture is not an object"))?;
        for (name, sample) in samples
            .iter()
            .filter(|(name, _)| !name.starts_with("brew_"))
        {
            let slot = sample["slot"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing slot in {name}"))?;
            let wire: Vec<u8> = (0..slot.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&slot[i..i + 2], 16))
                .collect::<Result<_, _>>()?;
            let stack = mako_protocol::slot::read_slot(&mut wire.as_slice())?
                .ok_or_else(|| anyhow::anyhow!("empty slot in {name}"))?;
            let expected: Vec<String> = serde_json::from_value(sample["tooltip"].clone())?;
            let actual = lines_with(&stack, &lang, false);
            let text: Vec<&str> = actual[1..].iter().map(|l| l.text.as_str()).collect();
            let want: Vec<String> = expected[1..].iter().map(|l| strip_codes(l)).collect();
            assert_eq!(text, want, "{name}");
            for (line, raw) in actual[1..].iter().zip(&expected[1..]) {
                if !raw.is_empty() {
                    assert_eq!(line.color, last_color(raw), "{name}: {raw}");
                }
            }
        }
        Ok(())
    }

    fn item(item: u16, damage: i16) -> ItemStack {
        ItemStack {
            item,
            count: 1,
            damage,
            enchantments: Vec::new(),
            tag_hash: 0,
            raw_tag: None,
            dye: None,
            skull_owner: None,
        }
    }

    fn tagged(root: Nbt) -> Option<Box<[u8]>> {
        let mut out = Vec::new();
        write_root(&mut out, Some(&root));
        Some(out.into_boxed_slice())
    }

    fn brewing_lang() -> Translations {
        Translations::parse(
            "item.potion.name=Potion\nitem.emptyPotion.name=Water Bottle\nitem.monsterPlacer.name=Spawn\nentity.Creeper.name=Creeper\npotion.prefix.grenade=Splash\npotion.prefix.awkward=Awkward\npotion.prefix.mundane=Mundane\npotion.empty=No Effects\npotion.potency.1=II\npotion.moveSpeed=Speed\npotion.moveSpeed.postfix=Potion of Swiftness\npotion.poison=Poison\npotion.poison.postfix=Potion of Poison\npotion.heal=Instant Health\npotion.heal.postfix=Potion of Healing\nitem.banner.cross.red=Red Saltire\nitem.banner.stripe_bottom.red=Red Base Fess\n",
        )
    }

    #[test]
    fn potion_names_follow_the_damage_value() {
        let lang = brewing_lang();
        assert_eq!(
            lines(&item(POTION, 8194), &lang)[0].text,
            "Potion of Swiftness"
        );
        assert_eq!(
            lines(&item(POTION, 16386), &lang)[0].text,
            "Splash Potion of Swiftness"
        );
        assert_eq!(lines(&item(POTION, 16), &lang)[0].text, "Awkward Potion");
        assert_eq!(lines(&item(POTION, 64), &lang)[0].text, "Mundane Potion");
        assert_eq!(lines(&item(POTION, 0), &lang)[0].text, "Water Bottle");
    }

    #[test]
    fn potion_effect_lines_show_level_duration_and_harm() {
        let lang = brewing_lang();
        let level_two = lines(&item(POTION, 8226), &lang);
        assert_eq!(level_two[1].text, "Speed II (1:30)");
        assert_eq!(level_two[1].color, rgb(GRAY));
        let poison = lines(&item(POTION, 8196), &lang);
        assert_eq!(poison[1].text, "Poison (0:45)");
        assert_eq!(poison[1].color, rgb(RED));
        assert_eq!(lines(&item(POTION, 8258), &lang)[1].text, "Speed (8:00)");
        let splash = lines(&item(POTION, 16386), &lang);
        assert_eq!(splash[0].text, "Splash Potion of Swiftness");
        assert_eq!(splash[1].text, "Speed (2:15)");
        assert_eq!(lines(&item(POTION, 8197), &lang)[1].text, "Instant Health");
        assert_eq!(lines(&item(POTION, 16), &lang)[1].text, "No Effects");
    }

    #[test]
    fn custom_potion_effects_come_from_the_tag() {
        let lang = brewing_lang();
        let effect = Nbt::Compound(vec![
            ("Id".into(), Nbt::Byte(19)),
            ("Amplifier".into(), Nbt::Byte(1)),
            ("Duration".into(), Nbt::Int(600)),
        ]);
        let mut stack = item(POTION, 8194);
        stack.raw_tag = tagged(Nbt::Compound(vec![(
            "CustomPotionEffects".into(),
            Nbt::List(vec![effect]),
        )]));
        let out = lines(&stack, &lang);
        assert_eq!(out[0].text, "Potion of Poison");
        assert_eq!(out[1].text, "Poison II (0:30)");
        assert_eq!(out[1].color, rgb(RED));
        stack.damage = 0;
        let water = lines(&stack, &lang);
        assert_eq!(water.len(), 1, "a water bottle shows no custom effects");
    }

    #[test]
    fn spawn_eggs_are_named_after_their_entity() {
        let lang = brewing_lang();
        assert_eq!(lines(&item(SPAWN_EGG, 50), &lang)[0].text, "Spawn Creeper");
        assert_eq!(
            lines(&item(SPAWN_EGG, 99), &lang)[0].text,
            "Spawn entity.VillagerGolem.name"
        );
        assert_eq!(lines(&item(SPAWN_EGG, 3), &lang)[0].text, "Spawn");
    }

    #[test]
    fn banner_patterns_list_colour_and_pattern_names() {
        let lang = brewing_lang();
        let pattern = |code: &str| {
            Nbt::Compound(vec![
                ("Color".into(), Nbt::Byte(1)),
                ("Pattern".into(), Nbt::String(code.into())),
            ])
        };
        let banner = |patterns: Vec<Nbt>| {
            tagged(Nbt::Compound(vec![(
                "BlockEntityTag".into(),
                Nbt::Compound(vec![("Patterns".into(), Nbt::List(patterns))]),
            )]))
        };
        let mut stack = item(BANNER, 0);
        stack.raw_tag = banner(vec![pattern("cr"), pattern("bs")]);
        let out = lines(&stack, &lang);
        assert_eq!(out[1].text, "Red Saltire");
        assert_eq!(out[1].color, rgb(GRAY));
        assert_eq!(out[2].text, "Red Base Fess");
        let mut many = item(BANNER, 0);
        many.raw_tag = banner(vec![pattern("bs"); 10]);
        assert_eq!(lines(&many, &lang).len(), 1 + MAX_PATTERN_LINES);
    }
}
