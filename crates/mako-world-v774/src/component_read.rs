//! Reads a stack back from its written form (Minecraft Wiki, "Data component format"), as the game
//! keeps it in its own files.

use mako_protocol::v774::hud::{CustomSound, SoundHolder};
use mako_protocol::v774::login::ProfileProperty;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::{BlockPos, GlobalPos};
use mako_protocol::v774::slot::{
    ArmorTrim, AttributeModifierEntry, BannerPatternLayer, BlockPredicate, Consumable,
    ConsumeEffect, CustomModelData, DataComponent, DataComponentMatchers, EffectDetails,
    EitherHolder, Equippable, FilterableNbt, FilterableString, FireworkExplosion, Fireworks, Food,
    HolderSet, LodestoneTracker, MAX_SLOT_DEPTH, ModifierDisplay, PlayerSkinPatch, PotionContents,
    PotionEffect, ProfileKind, RegistryHolder, ResolvableProfile, Slot, SuspiciousStewEffect,
    TooltipDisplay, TypedEntityData, UseCooldown, Weapon, WrittenBookContent,
};

use crate::component_form::{
    AXOLOTLS, DYES, EVIL_RABBIT, EXPLOSIONS, FISH, FOXES, Form, HORSES, LLAMAS, MOOSHROOMS,
    OPERATIONS, PARROTS, RABBITS, RARITIES, SALMONS, SLOT_GROUPS, USES, WORN_ON, stack_form,
    unwrapped,
};
use crate::registry::RegistryLookups;

const COMPONENTS: &str = "minecraft:data_component_type";
/// How deep effects lie in one another at most. Stacks go as deep as in a packet.
const MAX_DEPTH: usize = 8;
const MAX_SLOTS: usize = 256;
/// How many items a stack may have, and what may be set as its limit (Minecraft Wiki, "Item format" and
/// "Data component format").
const COUNTS: std::ops::RangeInclusive<i32> = 1..=99;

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

fn count(value: &Nbt) -> Option<i32> {
    int(value).filter(|count| COUNTS.contains(count))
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

fn float(value: &Nbt) -> Option<f32> {
    match value {
        Nbt::Float(v) => Some(*v),
        _ => None,
    }
}

/// The name behind the `#` of a tag.
fn tag(value: &Nbt) -> Option<String> {
    value.as_str()?.strip_prefix('#').map(str::to_owned)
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
    let profile = match (name, uuid) {
        (Some(name), Some(uuid)) => ProfileKind::Complete {
            uuid,
            name,
            properties,
        },
        (name, uuid) => ProfileKind::Partial {
            name,
            uuid,
            properties,
        },
    };
    Some(ResolvableProfile {
        profile,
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
        if depth >= MAX_SLOT_DEPTH {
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
            count: field(value, "count", 1, count)?,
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

    /// A tag, one name or a list of names.
    fn set(&self, registry: &str, value: &Nbt) -> Option<HolderSet> {
        if let Some(tag) = tag(value) {
            return Some(HolderSet::Tag(tag));
        }
        Some(HolderSet::Ids(match value {
            Nbt::List(_) => all(value, |name| self.named(registry, name))?,
            name => vec![self.named(registry, name)?],
        }))
    }

    fn sound(&self, value: &Nbt) -> Option<SoundHolder> {
        if let Nbt::String(name) = value {
            let id = self.number("minecraft:sound_event", name)?;
            return Some(SoundHolder::Registry(id));
        }
        Some(SoundHolder::Direct(CustomSound {
            name: words(value.get("sound_id")?)?,
            fixed_range: value.get("range").and_then(float),
        }))
    }

    fn sound_or(&self, value: &Nbt, key: &str, usual: &str) -> Option<SoundHolder> {
        match value.get(key) {
            Some(sound) => self.sound(sound),
            None => self.sound(&Nbt::String(usual.into())),
        }
    }

    /// What an entity or a block entity keeps, with its kind beside the rest under `id`.
    fn entity(&self, registry: &str, value: &Nbt) -> Option<Box<TypedEntityData>> {
        let rest = entries(value)?.iter().filter(|(key, _)| key != "id");
        Some(Box::new(TypedEntityData {
            kind: self.named(registry, value.get("id")?)?,
            data: Nbt::Compound(rest.cloned().collect()),
        }))
    }

    fn effects(&self, value: &Nbt) -> Option<Vec<PotionEffect>> {
        all(value, |value| {
            Some(PotionEffect {
                id: self.named("minecraft:mob_effect", value.get("id")?)?,
                details: effect(value, 0)?,
            })
        })
    }

    fn consume_effect(&self, value: &Nbt) -> Option<ConsumeEffect> {
        Some(match value.get("type")?.as_str()? {
            "minecraft:apply_effects" => ConsumeEffect::ApplyEffects {
                effects: self.effects(value.get("effects")?)?,
                probability: field(value, "probability", 1.0, float)?,
            },
            "minecraft:remove_effects" => {
                let effects = self.set("minecraft:mob_effect", value.get("effects")?)?;
                ConsumeEffect::RemoveEffects(effects)
            }
            "minecraft:clear_all_effects" => ConsumeEffect::ClearAllEffects,
            "minecraft:teleport_randomly" => {
                ConsumeEffect::TeleportRandomly(field(value, "diameter", 16.0, float)?)
            }
            "minecraft:play_sound" => ConsumeEffect::PlaySound(self.sound(value.get("sound")?)?),
            _ => return None,
        })
    }

    fn block_predicates(&self, value: &Nbt) -> Option<Vec<BlockPredicate>> {
        let one = |value: &Nbt| {
            Some(BlockPredicate {
                blocks: Some(self.set("minecraft:block", value.get("blocks")?)?),
                properties: None,
                nbt: None,
                components: DataComponentMatchers {
                    exact: Vec::new(),
                    partial: Vec::new(),
                },
            })
        };
        match value {
            Nbt::List(_) => all(value, one),
            single => Some(vec![one(single)?]),
        }
    }

    fn potion(&self, value: &Nbt) -> Option<PotionContents> {
        let potion_id = match value.get("potion") {
            Some(potion) => Some(self.named("minecraft:potion", potion)?),
            None => None,
        };
        let custom_effects = field(value, "custom_effects", Vec::new(), |effects| {
            self.effects(effects)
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
        let registered = |registry: &str| self.named(registry, value);
        Some(match name.strip_prefix("minecraft:")? {
            "custom_data" => C::CustomData(value.clone()),
            "max_stack_size" => C::MaxStackSize(count(value)?),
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
                floats: field(value, "floats", Vec::new(), |floats| all(floats, float))?,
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
            "fox/variant" => C::FoxVariant(number_of(&FOXES, value)?),
            "salmon/size" => C::SalmonSize(number_of(&SALMONS, value)?),
            "parrot/variant" => C::ParrotVariant(number_of(&PARROTS, value)?),
            "mooshroom/variant" => C::MooshroomVariant(number_of(&MOOSHROOMS, value)?),
            "horse/variant" => C::HorseVariant(number_of(&HORSES, value)?),
            "llama/variant" => C::LlamaVariant(number_of(&LLAMAS, value)?),
            "rabbit/variant" => C::RabbitVariant(match value.as_str()? {
                "evil" => EVIL_RABBIT,
                _ => number_of(&RABBITS, value)?,
            }),
            "tropical_fish/base_color" => C::TropicalFishBaseColor(dye()?),
            "tropical_fish/pattern_color" => C::TropicalFishPatternColor(dye()?),
            "tropical_fish/pattern" => C::TropicalFishPattern(
                (0..)
                    .zip(&FISH)
                    .find_map(|(size, shapes)| Some(number_of(shapes, value)? << 8 | size))?,
            ),
            "villager/variant" => C::VillagerVariant(registered("minecraft:villager_type")?),
            "wolf/variant" => C::WolfVariant(registered("minecraft:wolf_variant")?),
            "wolf/sound_variant" => {
                C::WolfSoundVariant(registered("minecraft:wolf_sound_variant")?)
            }
            "pig/variant" => C::PigVariant(registered("minecraft:pig_variant")?),
            "cow/variant" => C::CowVariant(registered("minecraft:cow_variant")?),
            "frog/variant" => C::FrogVariant(registered("minecraft:frog_variant")?),
            "cat/variant" => C::CatVariant(registered("minecraft:cat_variant")?),
            "chicken/variant" => C::ChickenVariant(EitherHolder::Holder(registered(
                "minecraft:chicken_variant",
            )?)),
            "zombie_nautilus/variant" => C::ZombieNautilusVariant(EitherHolder::Holder(
                registered("minecraft:zombie_nautilus_variant")?,
            )),
            "painting/variant" => {
                C::PaintingVariant(Box::new(self.held("minecraft:painting_variant", value)?))
            }
            "entity_data" => C::EntityData(self.entity("minecraft:entity_type", value)?),
            "block_entity_data" => {
                C::BlockEntityData(self.entity("minecraft:block_entity_type", value)?)
            }
            "bucket_entity_data" => C::BucketEntityData(value.clone()),
            "lock" => C::Lock(value.clone()),
            "container_loot" => C::ContainerLoot(value.clone()),
            "can_break" => C::CanBreak(self.block_predicates(value)?),
            "can_place_on" => C::CanPlaceOn(self.block_predicates(value)?),
            "damage_resistant" => C::DamageResistant(tag(value.get("types")?)?),
            "enchantable" => C::Enchantable(int(value.get("value")?)?),
            "repairable" => C::Repairable(self.set("minecraft:item", value.get("items")?)?),
            "use_remainder" => C::UseRemainder(Box::new(self.stack(value, depth + 1)?)),
            "use_cooldown" => C::UseCooldown(UseCooldown {
                seconds: float(value.get("seconds")?)?,
                cooldown_group: value.get("cooldown_group").and_then(words),
            }),
            "weapon" => C::Weapon(Weapon {
                item_damage_per_attack: field(value, "item_damage_per_attack", 1, int)?,
                disable_blocking_for_seconds: field(
                    value,
                    "disable_blocking_for_seconds",
                    0.0,
                    float,
                )?,
            }),
            "food" => C::Food(Food {
                nutrition: int(value.get("nutrition")?)?,
                saturation: float(value.get("saturation")?)?,
                can_always_eat: field(value, "can_always_eat", false, yes)?,
            }),
            "consumable" => C::Consumable(Box::new(Consumable {
                consume_seconds: field(value, "consume_seconds", 1.6, float)?,
                animation: field(value, "animation", 1, |name| number_of(&USES, name))?,
                sound: self.sound_or(value, "sound", "minecraft:entity.generic.eat")?,
                makes_particles: field(value, "has_consume_particles", true, yes)?,
                effects: field(value, "on_consume_effects", Vec::new(), |effects| {
                    all(effects, |effect| self.consume_effect(effect))
                })?,
            })),
            "equippable" => C::Equippable(Box::new(Equippable {
                slot: number_of(&WORN_ON, value.get("slot")?)?,
                sound: self.sound_or(value, "equip_sound", "minecraft:item.armor.equip_generic")?,
                model: value.get("asset_id").and_then(words),
                camera_overlay: value.get("camera_overlay").and_then(words),
                allowed_entities: match value.get("allowed_entities") {
                    Some(set) => Some(self.set("minecraft:entity_type", set)?),
                    None => None,
                },
                dispensable: field(value, "dispensable", true, yes)?,
                swappable: field(value, "swappable", true, yes)?,
                damageable: field(value, "damage_on_hurt", true, yes)?,
                equip_on_interact: field(value, "equip_on_interact", false, yes)?,
                shearable: field(value, "can_be_sheared", false, yes)?,
                shearing_sound: self.sound_or(
                    value,
                    "shearing_sound",
                    "minecraft:item.shears.snip",
                )?,
            })),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shulker box with seventeen bundles in one another, kept in a saved hotbar.
    #[test]
    fn a_chain_of_bundles_from_survival_is_read_from_a_file() {
        let mut lookups = RegistryLookups::empty();
        lookups.set_names(
            "minecraft:item",
            &["minecraft:bundle", "minecraft:shulker_box"].map(String::from),
        );
        let mut names = vec!["minecraft:unknown".to_string(); 74];
        names[48] = "minecraft:bundle_contents".into();
        names[73] = "minecraft:container".into();
        lookups.set_names(COMPONENTS, &names);
        let stack_of = |item_id, added| Slot {
            count: 1,
            item_id,
            added,
            removed: Vec::new(),
        };
        let written = |id: &str, component: &str, inside: Nbt| {
            Nbt::Compound(vec![
                ("id".into(), Nbt::String(id.into())),
                ("count".into(), Nbt::Int(1)),
                (
                    "components".into(),
                    Nbt::Compound(vec![(component.into(), Nbt::List(vec![inside]))]),
                ),
            ])
        };
        let mut file = Nbt::Compound(vec![
            ("id".into(), Nbt::String("minecraft:bundle".into())),
            ("count".into(), Nbt::Int(1)),
        ]);
        let mut want = stack_of(0, Vec::new());
        for _ in 0..16 {
            file = written("minecraft:bundle", "minecraft:bundle_contents", file);
            want = stack_of(0, vec![DataComponent::BundleContents(vec![want])]);
        }
        let in_slot = Nbt::Compound(vec![("slot".into(), Nbt::Int(0)), ("item".into(), file)]);
        let file = written("minecraft:shulker_box", "minecraft:container", in_slot);
        let want = stack_of(1, vec![DataComponent::Container(vec![want])]);
        assert_eq!(stack(&file, &lookups), Some(want));
    }
}
