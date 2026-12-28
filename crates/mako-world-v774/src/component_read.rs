//! Reads a stack back from its written form (Minecraft Wiki, "Data component format"), as the game
//! keeps it in its own files.

use mako_protocol::v774::login::ProfileProperty;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::{BlockPos, GlobalPos};
use mako_protocol::v774::slot::{
    ArmorTrim, AttributeModifierEntry, BannerPatternLayer, CustomModelData, DataComponent,
    EffectDetails, EitherHolder, FilterableNbt, FilterableString, FireworkExplosion, Fireworks,
    LodestoneTracker, ModifierDisplay, PlayerSkinPatch, PotionContents, PotionEffect, ProfileKind,
    RegistryHolder, ResolvableProfile, Slot, SuspiciousStewEffect, TooltipDisplay,
    WrittenBookContent,
};

use crate::component_form::{
    AXOLOTLS, DYES, EXPLOSIONS, Form, OPERATIONS, RARITIES, SLOT_GROUPS, stack_form, unwrapped,
};
use crate::registry::RegistryLookups;

const COMPONENTS: &str = "minecraft:data_component_type";
/// How deep stacks lie in one another at most.
const MAX_DEPTH: usize = 8;
const MAX_SLOTS: usize = 256;

/// The stack `value` describes. `None` if a part of it is not known here: a stack is right or left
/// out, never half of what was saved.
pub fn stack(value: &Nbt, lookups: &RegistryLookups) -> Option<Slot> {
    let stack = Reader(lookups).stack(value, 0)?;
    same(&stack_form(&stack, lookups)?, value).then_some(stack)
}

/// Whether the file says the same: it has no truth values, and its lists of numbers are arrays.
fn same(form: &Form, value: &Nbt) -> bool {
    let whole = |want: i64| match value {
        Nbt::Byte(v) => i64::from(*v) == want,
        Nbt::Short(v) => i64::from(*v) == want,
        Nbt::Int(v) => i64::from(*v) == want,
        Nbt::Long(v) => *v == want,
        _ => false,
    };
    match form {
        Form::Bool(v) => whole(i64::from(*v)),
        Form::Byte(v) => whole(i64::from(*v)),
        Form::Short(v) => whole(i64::from(*v)),
        Form::Int(v) => whole(i64::from(*v)),
        Form::Long(v) => whole(*v),
        Form::Float(v) => matches!(value, Nbt::Float(own) if own == v),
        Form::Double(v) => matches!(value, Nbt::Double(own) if own == v),
        Form::Text(v) => value.as_str() == Some(v),
        Form::Bytes(v) => matches!(value, Nbt::ByteArray(own) if own == v),
        Form::Ints(v) => matches!(value, Nbt::IntArray(own) if own == v),
        Form::Longs(v) => matches!(value, Nbt::LongArray(own) if own == v),
        Form::List(all) => match value {
            Nbt::List(own) => {
                own.len() == all.len() && all.iter().zip(own).all(|(a, b)| same(a, unwrapped(b)))
            }
            Nbt::IntArray(own) => {
                own.len() == all.len() && all.iter().zip(own).all(|(a, b)| *a == Form::Int(*b))
            }
            _ => false,
        },
        Form::Map(all) => match value {
            Nbt::Compound(own) => {
                own.len() == all.len()
                    && all
                        .iter()
                        .all(|(key, part)| value.get(key).is_some_and(|own| same(part, own)))
            }
            _ => false,
        },
    }
}

fn int(value: &Nbt) -> Option<i32> {
    match value {
        Nbt::Byte(v) => Some(i32::from(*v)),
        Nbt::Short(v) => Some(i32::from(*v)),
        Nbt::Int(v) => Some(*v),
        _ => None,
    }
}

fn list(value: &Nbt) -> Option<&[Nbt]> {
    match value {
        Nbt::List(all) => Some(all),
        _ => None,
    }
}

fn entries(value: &Nbt) -> Option<&[(String, Nbt)]> {
    match value {
        Nbt::Compound(all) => Some(all),
        _ => None,
    }
}

fn words(value: &Nbt) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn number_of(names: &[&str], value: &Nbt) -> Option<i32> {
    let name = value.as_str()?;
    let at = names.iter().position(|known| *known == name)?;
    i32::try_from(at).ok()
}

/// The field `key`, or its usual value where the file leaves it out.
fn field<T>(value: &Nbt, key: &str, usual: T, read: impl FnOnce(&Nbt) -> Option<T>) -> Option<T> {
    match value.get(key) {
        Some(part) => read(part),
        None => Some(usual),
    }
}

fn yes(value: &Nbt) -> Option<bool> {
    int(value).map(|v| v != 0)
}

fn ints(value: &Nbt) -> Option<Vec<i32>> {
    match value {
        Nbt::IntArray(all) => Some(all.clone()),
        value => list(value)?.iter().map(int).collect(),
    }
}

fn all<T>(value: &Nbt, read: impl FnMut(&Nbt) -> Option<T>) -> Option<Vec<T>> {
    list(value)?.iter().map(unwrapped).map(read).collect()
}

fn effect(value: &Nbt, depth: usize) -> Option<EffectDetails> {
    if depth > MAX_DEPTH {
        return None;
    }
    let shown = field(value, "show_particles", true, yes)?;
    let hidden = match value.get("hidden_effect") {
        Some(hidden) => Some(Box::new(effect(hidden, depth + 1)?)),
        None => None,
    };
    Some(EffectDetails {
        amplifier: field(value, "amplifier", 0, int)?,
        duration: field(value, "duration", 0, int)?,
        ambient: field(value, "ambient", false, yes)?,
        show_particles: shown,
        show_icon: field(value, "show_icon", shown, yes)?,
        hidden_effect: hidden,
    })
}

fn explosion(value: &Nbt) -> Option<FireworkExplosion> {
    Some(FireworkExplosion {
        shape: number_of(&EXPLOSIONS, value.get("shape")?)?,
        colors: field(value, "colors", Vec::new(), ints)?,
        fade_colors: field(value, "fade_colors", Vec::new(), ints)?,
        has_trail: field(value, "has_trail", false, yes)?,
        has_twinkle: field(value, "has_twinkle", false, yes)?,
    })
}

fn profile(value: &Nbt) -> Option<ResolvableProfile> {
    let uuid = match value.get("id") {
        Some(Nbt::IntArray(parts)) if parts.len() == 4 => Some(
            parts
                .iter()
                .fold(0u128, |id, part| id << 32 | u128::from(*part as u32)),
        ),
        Some(_) => return None,
        None => None,
    };
    let properties = field(value, "properties", Vec::new(), |value| {
        all(value, |property| {
            Some(ProfileProperty {
                name: words(property.get("name")?)?,
                value: words(property.get("value")?)?,
                signature: property.get("signature").and_then(words),
            })
        })
    })?;
    let name = value.get("name").and_then(words);
    Some(ResolvableProfile {
        profile: ProfileKind::Partial {
            name,
            uuid,
            properties,
        },
        skin_patch: PlayerSkinPatch::default(),
    })
}

/// What a filter for words made of a text stays with the text; without one the text stands alone.
fn unfiltered(value: &Nbt) -> &Nbt {
    value.get("raw").unwrap_or(value)
}

struct Reader<'a>(&'a RegistryLookups);

impl Reader<'_> {
    fn number(&self, registry: &str, name: &str) -> Option<i32> {
        i32::try_from(self.0.id(registry, name)?).ok()
    }

    fn named(&self, registry: &str, value: &Nbt) -> Option<i32> {
        self.number(registry, value.as_str()?)
    }

    fn held<T>(&self, registry: &str, value: &Nbt) -> Option<RegistryHolder<T>> {
        self.named(registry, value).map(RegistryHolder::Registry)
    }

    fn stack(&self, value: &Nbt, depth: usize) -> Option<Slot> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut added = Vec::new();
        let mut removed = Vec::new();
        if let Some(components) = value.get("components") {
            for (name, value) in entries(components)? {
                match name.strip_prefix('!') {
                    Some(name) => removed.push(self.number(COMPONENTS, name)?),
                    None => added.push(self.component(name, value, depth)?),
                }
            }
        }
        Some(Slot {
            count: field(value, "count", 1, int)?,
            item_id: self.named("minecraft:item", value.get("id")?)?,
            added,
            removed,
        })
    }

    fn stacks(&self, value: &Nbt, depth: usize) -> Option<Vec<Slot>> {
        all(value, |stack| self.stack(stack, depth + 1))
    }

    fn slots(&self, value: &Nbt, depth: usize) -> Option<Vec<Slot>> {
        let mut slots = Vec::new();
        for entry in list(value)? {
            let at = usize::try_from(int(entry.get("slot")?)?).ok()?;
            if at >= MAX_SLOTS {
                return None;
            }
            if slots.len() <= at {
                slots.resize(at + 1, Slot::empty());
            }
            slots[at] = self.stack(entry.get("item")?, depth + 1)?;
        }
        Some(slots)
    }

    fn enchantments(&self, value: &Nbt) -> Option<Vec<(i32, i32)>> {
        entries(value)?
            .iter()
            .map(|(name, level)| Some((self.number("minecraft:enchantment", name)?, int(level)?)))
            .collect()
    }

    fn modifier(&self, value: &Nbt) -> Option<AttributeModifierEntry> {
        let display = match value.get("display") {
            None => ModifierDisplay::Default,
            Some(display) => match display.get("type")?.as_str()? {
                "hidden" => ModifierDisplay::Hidden,
                "override" => ModifierDisplay::Override(display.get("value")?.clone()),
                _ => return None,
            },
        };
        Some(AttributeModifierEntry {
            attribute_id: self.named("minecraft:attribute", value.get("type")?)?,
            id: words(value.get("id")?)?,
            value: value.get("amount")?.as_f64()?,
            operation: number_of(&OPERATIONS, value.get("operation")?)?,
            slot: field(value, "slot", 0, |slot| number_of(&SLOT_GROUPS, slot))?,
            display,
        })
    }

    fn potion(&self, value: &Nbt) -> Option<PotionContents> {
        let potion_id = match value.get("potion") {
            Some(potion) => Some(self.named("minecraft:potion", potion)?),
            None => None,
        };
        let custom_effects = field(value, "custom_effects", Vec::new(), |effects| {
            all(effects, |value| {
                Some(PotionEffect {
                    id: self.named("minecraft:mob_effect", value.get("id")?)?,
                    details: effect(value, 0)?,
                })
            })
        })?;
        Some(PotionContents {
            potion_id,
            custom_color: value.get("custom_color").and_then(int),
            custom_effects,
            custom_name: value.get("custom_name").and_then(words),
        })
    }

    fn component(&self, name: &str, value: &Nbt, depth: usize) -> Option<DataComponent> {
        use DataComponent as C;
        let dye = || number_of(&DYES, value);
        Some(match name.strip_prefix("minecraft:")? {
            "custom_data" => C::CustomData(value.clone()),
            "max_stack_size" => C::MaxStackSize(int(value)?),
            "max_damage" => C::MaxDamage(int(value)?),
            "damage" => C::Damage(int(value)?),
            "repair_cost" => C::RepairCost(int(value)?),
            "dyed_color" => C::DyedColor(int(value)?),
            "map_id" => C::MapId(int(value)?),
            "ominous_bottle_amplifier" => C::OminousBottleAmplifier(int(value)?),
            "unbreakable" => C::Unbreakable,
            "glider" => C::Glider,
            "custom_name" => C::CustomName(value.clone()),
            "item_name" => C::ItemName(value.clone()),
            "lore" => C::Lore(all(value, |line| Some(line.clone()))?),
            "item_model" => C::ItemModel(words(value)?),
            "tooltip_style" => C::TooltipStyle(words(value)?),
            "note_block_sound" => C::NoteBlockSound(words(value)?),
            "rarity" => C::Rarity(number_of(&RARITIES, value)?),
            "enchantment_glint_override" => C::EnchantmentGlintOverride(yes(value)?),
            "enchantments" => C::Enchantments(self.enchantments(value)?),
            "stored_enchantments" => C::StoredEnchantments(self.enchantments(value)?),
            "attribute_modifiers" => {
                C::AttributeModifiers(all(value, |entry| self.modifier(entry))?)
            }
            "custom_model_data" => C::CustomModelData(Box::new(CustomModelData {
                floats: field(value, "floats", Vec::new(), |floats| {
                    all(floats, |float| match float {
                        Nbt::Float(v) => Some(*v),
                        _ => None,
                    })
                })?,
                flags: field(value, "flags", Vec::new(), |flags| all(flags, yes))?,
                strings: field(value, "strings", Vec::new(), |names| all(names, words))?,
                colors: field(value, "colors", Vec::new(), ints)?,
            })),
            "tooltip_display" => C::TooltipDisplay(TooltipDisplay {
                hide_tooltip: field(value, "hide_tooltip", false, yes)?,
                hidden_components: field(value, "hidden_components", Vec::new(), |names| {
                    all(names, |name| self.named(COMPONENTS, name))
                })?,
            }),
            "charged_projectiles" => C::ChargedProjectiles(self.stacks(value, depth)?),
            "bundle_contents" => C::BundleContents(self.stacks(value, depth)?),
            "container" => C::Container(self.slots(value, depth)?),
            "potion_contents" => C::PotionContents(Box::new(self.potion(value)?)),
            "suspicious_stew_effects" => C::SuspiciousStewEffects(all(value, |effect| {
                Some(SuspiciousStewEffect {
                    effect_id: self.named("minecraft:mob_effect", effect.get("id")?)?,
                    duration: field(effect, "duration", 160, int)?,
                })
            })?),
            "writable_book_content" => {
                C::WritableBookContent(field(value, "pages", Vec::new(), |pages| {
                    all(pages, |page| {
                        Some(FilterableString {
                            raw: words(unfiltered(page))?,
                            filtered: page.get("filtered").and_then(words),
                        })
                    })
                })?)
            }
            "written_book_content" => {
                let title = value.get("title")?;
                C::WrittenBookContent(Box::new(WrittenBookContent {
                    title: FilterableString {
                        raw: words(unfiltered(title))?,
                        filtered: title.get("filtered").and_then(words),
                    },
                    author: words(value.get("author")?)?,
                    generation: field(value, "generation", 0, int)?,
                    pages: field(value, "pages", Vec::new(), |pages| {
                        all(pages, |page| {
                            Some(FilterableNbt {
                                raw: unfiltered(page).clone(),
                                filtered: page.get("filtered").cloned(),
                            })
                        })
                    })?,
                    resolved: field(value, "resolved", false, yes)?,
                }))
            }
            "trim" => C::Trim(Box::new(ArmorTrim {
                material: self.held("minecraft:trim_material", value.get("material")?)?,
                pattern: self.held("minecraft:trim_pattern", value.get("pattern")?)?,
            })),
            "instrument" => C::Instrument(Box::new(EitherHolder::Holder(
                self.held("minecraft:instrument", value)?,
            ))),
            "lodestone_tracker" => {
                let target = match value.get("target") {
                    Some(target) => {
                        let Nbt::IntArray(pos) = target.get("pos")? else {
                            return None;
                        };
                        let &[x, y, z] = pos.as_slice() else {
                            return None;
                        };
                        Some(GlobalPos {
                            dimension: words(target.get("dimension")?)?,
                            position: BlockPos { x, y, z }.to_packed(),
                        })
                    }
                    None => None,
                };
                C::LodestoneTracker(Box::new(LodestoneTracker {
                    target,
                    tracked: field(value, "tracked", true, yes)?,
                }))
            }
            "firework_explosion" => C::FireworkExplosion(Box::new(explosion(value)?)),
            "fireworks" => C::Fireworks(Box::new(Fireworks {
                flight_duration: field(value, "flight_duration", 0, int)?,
                explosions: field(value, "explosions", Vec::new(), |value| {
                    all(value, explosion)
                })?,
            })),
            "profile" => C::Profile(Box::new(profile(value)?)),
            "banner_patterns" => C::BannerPatterns(all(value, |layer| {
                Some(BannerPatternLayer {
                    pattern: self.held("minecraft:banner_pattern", layer.get("pattern")?)?,
                    color: number_of(&DYES, layer.get("color")?)?,
                })
            })?),
            "base_color" => C::BaseColor(dye()?),
            "pot_decorations" => {
                C::PotDecorations(all(value, |name| self.named("minecraft:item", name))?)
            }
            "block_state" => C::BlockState(
                entries(value)?
                    .iter()
                    .map(|(name, value)| Some((name.clone(), words(value)?)))
                    .collect::<Option<_>>()?,
            ),
            "wolf/collar" => C::WolfCollar(dye()?),
            "cat/collar" => C::CatCollar(dye()?),
            "sheep/color" => C::SheepColor(dye()?),
            "shulker/color" => C::ShulkerColor(dye()?),
            "axolotl/variant" => C::AxolotlVariant(number_of(&AXOLOTLS, value)?),
            _ => return None,
        })
    }
}
