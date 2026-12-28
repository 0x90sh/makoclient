//! The written form of the values of data components, as commands and data files give them
//! (Minecraft Wiki, "Data component format"). A click packet names a stack's components by hashes of
//! this form ([`crate::component_hash`]). Which fields the real client leaves out, and which numbers
//! are whole, is from its clicks on 150 stacks (`mako-difftest`, `1.21.11-item-hashes`).

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::{
    AttributeModifierEntry, BlockPredicate, ConsumeEffect, DataComponent, EffectDetails,
    EitherHolder, FireworkExplosion, HolderSet, KineticCondition, ModifierDisplay, PotionEffect,
    ProfileKind, PropertyValue, RegistryHolder, ResolvableProfile, Slot, SoundHolder,
    TypedEntityData,
};

use crate::registry::RegistryLookups;

#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Bool(bool),
    Text(String),
    List(Vec<Form>),
    Map(Vec<(String, Form)>),
    Bytes(Vec<u8>),
    Ints(Vec<i32>),
    Longs(Vec<i64>),
}

impl From<i32> for Form {
    fn from(value: i32) -> Self {
        Self::Int(value)
    }
}

impl From<f32> for Form {
    fn from(value: f32) -> Self {
        Self::Float(value)
    }
}

impl From<bool> for Form {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<&str> for Form {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<&String> for Form {
    fn from(value: &String) -> Self {
        Self::Text(value.clone())
    }
}

/// The fields of a map, in any order.
#[derive(Default)]
struct Fields(Vec<(String, Form)>);

impl Fields {
    fn with(mut self, name: &str, value: impl Into<Form>) -> Self {
        self.0.push((name.to_owned(), value.into()));
        self
    }

    /// A field that is left out where it has its usual value.
    fn unless<T: PartialEq + Into<Form>>(self, usual: T, name: &str, value: T) -> Self {
        if value == usual {
            self
        } else {
            self.with(name, value)
        }
    }

    fn maybe(self, name: &str, value: Option<impl Into<Form>>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }

    /// A list that is left out when it is empty.
    fn some(self, name: &str, list: Vec<Form>) -> Self {
        if list.is_empty() {
            self
        } else {
            self.with(name, Form::List(list))
        }
    }

    fn done(self) -> Form {
        Form::Map(self.0)
    }
}

impl From<Fields> for Form {
    fn from(fields: Fields) -> Self {
        fields.done()
    }
}

fn fields() -> Fields {
    Fields::default()
}

const DYES: [&str; 16] = [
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
const RARITIES: [&str; 4] = ["common", "uncommon", "rare", "epic"];
const OPERATIONS: [&str; 3] = ["add_value", "add_multiplied_base", "add_multiplied_total"];
const SLOT_GROUPS: [&str; 11] = [
    "any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body",
    "saddle",
];
const EXPLOSIONS: [&str; 5] = ["small_ball", "large_ball", "star", "creeper", "burst"];

fn one_of(names: &[&str], index: i32) -> Option<Form> {
    names
        .get(usize::try_from(index).ok()?)
        .map(|&name| name.into())
}

/// The text of a component as the real client writes it: text without a look is only its letters, and
/// what a look says yes or no to is a truth value.
pub fn text(value: &Nbt) -> Option<Form> {
    text_at(value, 0)
}

const MAX_DEPTH: usize = 64;

fn text_at(value: &Nbt, depth: usize) -> Option<Form> {
    if depth > MAX_DEPTH {
        return None;
    }
    let entries = match value {
        Nbt::String(text) => return Some(text.into()),
        Nbt::List(parts) => return parts_of_text(parts, depth),
        Nbt::Compound(entries) => entries,
        _ => return None,
    };
    if let [(key, Nbt::String(text))] = entries.as_slice()
        && key == "text"
    {
        return Some(text.into());
    }
    let mut out = fields();
    for (key, value) in entries {
        out = match (key.as_str(), value) {
            ("type", _) => out,
            ("bold" | "italic" | "underlined" | "strikethrough" | "obfuscated", Nbt::Byte(on)) => {
                out.with(key, *on != 0)
            }
            ("extra", Nbt::List(parts)) => {
                let parts = parts
                    .iter()
                    .map(|part| text_at(part, depth + 1))
                    .collect::<Option<_>>()?;
                out.with(key, Form::List(parts))
            }
            ("with", Nbt::List(args)) => {
                let args = args
                    .iter()
                    .map(|arg| match arg {
                        Nbt::Compound(_) | Nbt::String(_) | Nbt::List(_) => text_at(arg, depth + 1),
                        number => Some(plain(number)),
                    })
                    .collect::<Option<_>>()?;
                out.with(key, Form::List(args))
            }
            ("separator", part) => out.with(key, text_at(part, depth + 1)?),
            ("interpret" | "hat", Nbt::Byte(on)) => out.with(key, *on != 0),
            ("hover_event", event) => out.with(key, hover_event(event, depth + 1)?),
            (_, value) => out.with(key, plain(value)),
        };
    }
    Some(out.done())
}

fn parts_of_text(parts: &[Nbt], depth: usize) -> Option<Form> {
    let (first, rest) = parts.split_first()?;
    let first = text_at(first, depth + 1)?;
    if rest.is_empty() {
        return Some(first);
    }
    let rest = rest
        .iter()
        .map(|part| text_at(part, depth + 1))
        .collect::<Option<Vec<_>>>()?;
    let mut entries = match first {
        Form::Text(text) => vec![("text".to_owned(), Form::Text(text))],
        Form::Map(entries) => entries,
        _ => return None,
    };
    match entries.iter_mut().find(|(key, _)| key == "extra") {
        Some((_, Form::List(own))) => own.extend(rest),
        _ => entries.push(("extra".to_owned(), Form::List(rest))),
    }
    Some(Form::Map(entries))
}

fn hover_event(event: &Nbt, depth: usize) -> Option<Form> {
    let Nbt::Compound(entries) = event else {
        return None;
    };
    let shows_text = event.get("action").and_then(Nbt::as_str) == Some("show_text");
    let mut out = fields();
    for (key, value) in entries {
        out = match key.as_str() {
            "value" if shows_text => out.with(key, text_at(value, depth + 1)?),
            "name" => out.with(key, text_at(value, depth + 1)?),
            _ => out.with(key, plain(value)),
        };
    }
    Some(out.done())
}

/// Data without a form of its own.
pub fn plain(value: &Nbt) -> Form {
    match value {
        Nbt::Byte(v) => Form::Byte(*v),
        Nbt::Short(v) => Form::Short(*v),
        Nbt::Int(v) => Form::Int(*v),
        Nbt::Long(v) => Form::Long(*v),
        Nbt::Float(v) => Form::Float(*v),
        Nbt::Double(v) => Form::Double(*v),
        Nbt::String(v) => v.into(),
        Nbt::List(items) => Form::List(items.iter().map(plain).collect()),
        Nbt::Compound(entries) => {
            Form::Map(entries.iter().map(|(k, v)| (k.clone(), plain(v))).collect())
        }
        Nbt::ByteArray(v) => Form::Bytes(v.clone()),
        Nbt::IntArray(v) => Form::Ints(v.clone()),
        Nbt::LongArray(v) => Form::Longs(v.clone()),
    }
}

struct Names<'a>(&'a RegistryLookups);

impl Names<'_> {
    fn of(&self, registry: &str, id: i32) -> Option<Form> {
        self.0
            .name(registry, id)
            .filter(|name| !name.is_empty())
            .map(Form::from)
    }

    fn holder<T>(
        &self,
        registry: &str,
        holder: &RegistryHolder<T>,
        direct: impl FnOnce(&T) -> Option<Form>,
    ) -> Option<Form> {
        match holder {
            RegistryHolder::Registry(id) => self.of(registry, *id),
            RegistryHolder::Direct(value) => direct(value),
        }
    }

    fn either<T>(
        &self,
        holder: &EitherHolder<T>,
        held: impl FnOnce(&T) -> Option<Form>,
    ) -> Option<Form> {
        match holder {
            EitherHolder::Holder(value) => held(value),
            EitherHolder::Key(name) => Some(name.into()),
        }
    }

    /// A tag, one name or a list of names.
    fn set(&self, registry: &str, set: &HolderSet) -> Option<Form> {
        match set {
            HolderSet::Tag(tag) => Some(Form::Text(format!("#{tag}"))),
            HolderSet::Ids(ids) => match ids.as_slice() {
                [id] => self.of(registry, *id),
                ids => ids
                    .iter()
                    .map(|&id| self.of(registry, id))
                    .collect::<Option<_>>()
                    .map(Form::List),
            },
        }
    }

    fn sound(&self, sound: &SoundHolder) -> Option<Form> {
        match sound {
            SoundHolder::Registry(id) => self.of("minecraft:sound_event", *id),
            SoundHolder::Direct(sound) => Some(
                fields()
                    .with("sound_id", &sound.name)
                    .maybe("range", sound.fixed_range)
                    .done(),
            ),
        }
    }

    fn effect(&self, effect: &PotionEffect) -> Option<Form> {
        let id = self.of("minecraft:mob_effect", effect.id)?;
        Some(effect_details(&effect.details).with("id", id).done())
    }

    fn effects(&self, effects: &[PotionEffect]) -> Option<Vec<Form>> {
        effects.iter().map(|effect| self.effect(effect)).collect()
    }

    fn consume_effect(&self, effect: &ConsumeEffect) -> Option<Form> {
        let of = |kind: &str| fields().with("type", kind);
        Some(
            match effect {
                ConsumeEffect::ApplyEffects {
                    effects,
                    probability,
                } => of("minecraft:apply_effects")
                    .with("effects", Form::List(self.effects(effects)?))
                    .unless(1.0, "probability", *probability),
                ConsumeEffect::RemoveEffects(set) => of("minecraft:remove_effects")
                    .with("effects", self.set("minecraft:mob_effect", set)?),
                ConsumeEffect::ClearAllEffects => of("minecraft:clear_all_effects"),
                ConsumeEffect::TeleportRandomly(diameter) => {
                    of("minecraft:teleport_randomly").unless(16.0, "diameter", *diameter)
                }
                ConsumeEffect::PlaySound(sound) => {
                    of("minecraft:play_sound").with("sound", self.sound(sound)?)
                }
            }
            .done(),
        )
    }

    fn consume_effects(&self, effects: &[ConsumeEffect]) -> Option<Vec<Form>> {
        effects
            .iter()
            .map(|effect| self.consume_effect(effect))
            .collect()
    }

    fn modifier(&self, entry: &AttributeModifierEntry) -> Option<Form> {
        let display = match &entry.display {
            ModifierDisplay::Default => None,
            ModifierDisplay::Hidden => Some(fields().with("type", "hidden")),
            ModifierDisplay::Override(shown) => Some(
                fields()
                    .with("type", "override")
                    .with("value", text(shown)?),
            ),
        };
        let slot = (entry.slot != 0).then(|| one_of(&SLOT_GROUPS, entry.slot));
        Some(
            fields()
                .with("type", self.of("minecraft:attribute", entry.attribute_id)?)
                .with("id", &entry.id)
                .with("amount", Form::Double(entry.value))
                .with("operation", one_of(&OPERATIONS, entry.operation)?)
                .maybe("slot", slot.flatten())
                .maybe("display", display)
                .done(),
        )
    }

    fn predicate(&self, predicate: &BlockPredicate) -> Option<Form> {
        if !predicate.components.exact.is_empty() || !predicate.components.partial.is_empty() {
            return None;
        }
        let blocks = match &predicate.blocks {
            Some(set) => Some(self.set("minecraft:block", set)?),
            None => None,
        };
        let state = predicate.properties.as_ref().map(|properties| {
            Form::Map(
                properties
                    .iter()
                    .map(|property| {
                        let value = match &property.value {
                            PropertyValue::Exact(value) => value.into(),
                            PropertyValue::Range { min, max } => {
                                fields().with("min", min).with("max", max).done()
                            }
                        };
                        (property.name.clone(), value)
                    })
                    .collect(),
            )
        });
        Some(
            fields()
                .maybe("blocks", blocks)
                .maybe("state", state)
                .maybe("nbt", predicate.nbt.as_ref().map(plain))
                .done(),
        )
    }

    fn predicates(&self, predicates: &[BlockPredicate]) -> Option<Form> {
        match predicates {
            [one] => self.predicate(one),
            all => all
                .iter()
                .map(|predicate| self.predicate(predicate))
                .collect::<Option<_>>()
                .map(Form::List),
        }
    }

    fn entity(&self, registry: &str, entity: &TypedEntityData) -> Option<Form> {
        let Form::Map(mut entries) = plain(&entity.data) else {
            return None;
        };
        entries.retain(|(key, _)| key != "id");
        entries.push(("id".to_owned(), self.of(registry, entity.kind)?));
        Some(Form::Map(entries))
    }

    /// A stack inside another one.
    fn stack(&self, stack: &Slot) -> Option<Fields> {
        let mut parts = Vec::with_capacity(stack.added.len() + stack.removed.len());
        let name = |id: i32| self.0.name("minecraft:data_component_type", id);
        for component in &stack.added {
            parts.push((name(component.id())?.to_owned(), form(component, self.0)?));
        }
        for &id in &stack.removed {
            parts.push((format!("!{}", name(id)?), Form::Map(Vec::new())));
        }
        let parts = (!parts.is_empty()).then_some(Form::Map(parts));
        Some(
            fields()
                .with("id", self.of("minecraft:item", stack.item_id)?)
                .with("count", stack.count)
                .maybe("components", parts),
        )
    }

    fn stacks(&self, stacks: &[Slot]) -> Option<Form> {
        stacks
            .iter()
            .map(|stack| Some(self.stack(stack)?.done()))
            .collect::<Option<_>>()
            .map(Form::List)
    }

    fn enchantments(&self, all: &[(i32, i32)]) -> Option<Form> {
        all.iter()
            .map(|&(id, level)| {
                let name = self.0.name("minecraft:enchantment", id)?;
                Some((name.to_owned(), level.into()))
            })
            .collect::<Option<_>>()
            .map(Form::Map)
    }
}

fn effect_details(details: &EffectDetails) -> Fields {
    let hidden = details.hidden_effect.as_deref().map(effect_details);
    fields()
        .unless(0, "amplifier", details.amplifier)
        .unless(0, "duration", details.duration)
        .unless(false, "ambient", details.ambient)
        .unless(true, "show_particles", details.show_particles)
        .with("show_icon", details.show_icon)
        .maybe("hidden_effect", hidden)
}

fn ints(values: &[i32]) -> Form {
    Form::List(values.iter().map(|&value| value.into()).collect())
}

fn explosion(explosion: &FireworkExplosion) -> Option<Form> {
    let colors = |colors: &[i32]| (!colors.is_empty()).then(|| ints(colors));
    Some(
        fields()
            .with("shape", one_of(&EXPLOSIONS, explosion.shape)?)
            .maybe("colors", colors(&explosion.colors))
            .maybe("fade_colors", colors(&explosion.fade_colors))
            .unless(false, "has_trail", explosion.has_trail)
            .unless(false, "has_twinkle", explosion.has_twinkle)
            .done(),
    )
}

fn condition(condition: &KineticCondition) -> Fields {
    fields()
        .with("max_duration_ticks", condition.max_duration_ticks)
        .unless(0.0, "min_speed", condition.min_speed)
        .unless(0.0, "min_relative_speed", condition.min_relative_speed)
}

fn profile(profile: &ResolvableProfile) -> Form {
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
    let id = uuid.map(|uuid| {
        Form::Ints(
            (0..4)
                .rev()
                .map(|part| (uuid >> (32 * part)) as u32 as i32)
                .collect(),
        )
    });
    let properties = properties
        .iter()
        .map(|property| {
            fields()
                .with("name", &property.name)
                .with("value", &property.value)
                .maybe("signature", property.signature.as_ref())
                .done()
        })
        .collect();
    let patch = &profile.skin_patch;
    let model = patch
        .model
        .and_then(|model| one_of(&["slim", "wide"], model));
    fields()
        .maybe("name", name)
        .maybe("id", id)
        .some("properties", properties)
        .maybe("texture", patch.body.as_ref())
        .maybe("cape", patch.cape.as_ref())
        .maybe("elytra", patch.elytra.as_ref())
        .maybe("model", model)
        .done()
}

/// The written form of a component's value, `None` where it is not known.
pub fn form(component: &DataComponent, lookups: &RegistryLookups) -> Option<Form> {
    let names = Names(lookups);
    let dye = |color: i32| one_of(&DYES, color);
    Some(match component {
        DataComponent::Damage(v)
        | DataComponent::MaxDamage(v)
        | DataComponent::MaxStackSize(v)
        | DataComponent::RepairCost(v)
        | DataComponent::DyedColor(v)
        | DataComponent::MapColor(v)
        | DataComponent::MapId(v)
        | DataComponent::OminousBottleAmplifier(v) => Form::Int(*v),
        DataComponent::Unbreakable | DataComponent::CreativeSlotLock | DataComponent::Glider => {
            Form::Map(Vec::new())
        }
        DataComponent::CustomName(name) | DataComponent::ItemName(name) => text(name)?,
        DataComponent::Lore(lines) => Form::List(lines.iter().map(text).collect::<Option<_>>()?),
        DataComponent::CustomData(data)
        | DataComponent::IntangibleProjectile(data)
        | DataComponent::MapDecorations(data)
        | DataComponent::DebugStickState(data)
        | DataComponent::BucketEntityData(data)
        | DataComponent::Recipes(data)
        | DataComponent::Lock(data)
        | DataComponent::ContainerLoot(data) => plain(data),
        DataComponent::ItemModel(name)
        | DataComponent::TooltipStyle(name)
        | DataComponent::NoteBlockSound(name) => name.into(),
        DataComponent::EnchantmentGlintOverride(on) => Form::Bool(*on),
        DataComponent::MinimumAttackCharge(v) | DataComponent::PotionDurationScale(v) => {
            Form::Float(*v)
        }
        DataComponent::Rarity(v) => one_of(&RARITIES, *v)?,
        DataComponent::Enchantments(all) | DataComponent::StoredEnchantments(all) => {
            names.enchantments(all)?
        }
        DataComponent::CanPlaceOn(all) | DataComponent::CanBreak(all) => names.predicates(all)?,
        DataComponent::AttributeModifiers(all) => Form::List(
            all.iter()
                .map(|entry| names.modifier(entry))
                .collect::<Option<_>>()?,
        ),
        DataComponent::CustomModelData(data) => fields()
            .some("floats", data.floats.iter().map(|&v| v.into()).collect())
            .some("flags", data.flags.iter().map(|&v| v.into()).collect())
            .some("strings", data.strings.iter().map(Form::from).collect())
            .some("colors", data.colors.iter().map(|&v| v.into()).collect())
            .done(),
        DataComponent::TooltipDisplay(display) => {
            let hidden = display
                .hidden_components
                .iter()
                .map(|&id| names.of("minecraft:data_component_type", id))
                .collect::<Option<_>>()?;
            fields()
                .unless(false, "hide_tooltip", display.hide_tooltip)
                .some("hidden_components", hidden)
                .done()
        }
        DataComponent::Food(food) => fields()
            .with("nutrition", food.nutrition)
            .with("saturation", food.saturation)
            .unless(false, "can_always_eat", food.can_always_eat)
            .done(),
        DataComponent::UseRemainder(stack) => names.stack(stack)?.done(),
        DataComponent::UseCooldown(cooldown) => fields()
            .with("seconds", cooldown.seconds)
            .maybe("cooldown_group", cooldown.cooldown_group.as_ref())
            .done(),
        DataComponent::DamageResistant(tag) => {
            fields().with("types", Form::Text(format!("#{tag}"))).done()
        }
        DataComponent::ProvidesBannerPatterns(tag) => Form::Text(format!("#{tag}")),
        DataComponent::Tool(tool) => {
            let rules = tool
                .rules
                .iter()
                .map(|rule| {
                    Some(
                        fields()
                            .with("blocks", names.set("minecraft:block", &rule.blocks)?)
                            .maybe("speed", rule.speed)
                            .maybe("correct_for_drops", rule.correct_drop_for_blocks)
                            .done(),
                    )
                })
                .collect::<Option<_>>()?;
            fields()
                .with("rules", Form::List(rules))
                .unless(1.0, "default_mining_speed", tool.default_mining_speed)
                .unless(1, "damage_per_block", tool.damage_per_block)
                .unless(
                    true,
                    "can_destroy_blocks_in_creative",
                    tool.can_destroy_blocks_in_creative,
                )
                .done()
        }
        DataComponent::Weapon(weapon) => fields()
            .unless(1, "item_damage_per_attack", weapon.item_damage_per_attack)
            .unless(
                0.0,
                "disable_blocking_for_seconds",
                weapon.disable_blocking_for_seconds,
            )
            .done(),
        DataComponent::Enchantable(value) => fields().with("value", *value).done(),
        DataComponent::Repairable(set) => fields()
            .with("items", names.set("minecraft:item", set)?)
            .done(),
        DataComponent::DeathProtection(effects) => fields()
            .some("death_effects", names.consume_effects(effects)?)
            .done(),
        DataComponent::KineticWeapon(weapon) => fields()
            .unless(10, "contact_cooldown_ticks", weapon.contact_cooldown_ticks)
            .unless(0, "delay_ticks", weapon.delay_ticks)
            .maybe(
                "dismount_conditions",
                weapon.dismount_conditions.as_ref().map(condition),
            )
            .maybe(
                "knockback_conditions",
                weapon.knockback_conditions.as_ref().map(condition),
            )
            .maybe(
                "damage_conditions",
                weapon.damage_conditions.as_ref().map(condition),
            )
            .unless(0.0, "forward_movement", weapon.forward_movement)
            .unless(1.0, "damage_multiplier", weapon.damage_multiplier)
            .maybe("sound", optional(&weapon.sound, |s| names.sound(s))?)
            .maybe(
                "hit_sound",
                optional(&weapon.hit_sound, |s| names.sound(s))?,
            )
            .done(),
        DataComponent::PiercingWeapon(weapon) => fields()
            .unless(true, "deals_knockback", weapon.deals_knockback)
            .unless(false, "dismounts", weapon.dismounts)
            .maybe("sound", optional(&weapon.sound, |s| names.sound(s))?)
            .maybe(
                "hit_sound",
                optional(&weapon.hit_sound, |s| names.sound(s))?,
            )
            .done(),
        DataComponent::ChargedProjectiles(stacks) | DataComponent::BundleContents(stacks) => {
            names.stacks(stacks)?
        }
        DataComponent::Container(stacks) => Form::List(
            stacks
                .iter()
                .enumerate()
                .filter(|(_, stack)| !stack.is_empty())
                .map(|(slot, stack)| {
                    let slot = i32::try_from(slot).ok()?;
                    Some(
                        fields()
                            .with("slot", slot)
                            .with("item", names.stack(stack)?)
                            .done(),
                    )
                })
                .collect::<Option<_>>()?,
        ),
        DataComponent::PotionContents(potion) => {
            let id = optional(&potion.potion_id, |&id| names.of("minecraft:potion", id))?;
            fields()
                .maybe("potion", id)
                .maybe("custom_color", potion.custom_color)
                .some("custom_effects", names.effects(&potion.custom_effects)?)
                .maybe("custom_name", potion.custom_name.as_ref())
                .done()
        }
        DataComponent::SuspiciousStewEffects(effects) => Form::List(
            effects
                .iter()
                .map(|effect| {
                    Some(
                        fields()
                            .with("id", names.of("minecraft:mob_effect", effect.effect_id)?)
                            .unless(160, "duration", effect.duration)
                            .done(),
                    )
                })
                .collect::<Option<_>>()?,
        ),
        DataComponent::WritableBookContent(pages) => {
            let pages = pages
                .iter()
                .map(|page| filtered((&page.raw).into(), page.filtered.as_ref().map(Form::from)))
                .collect();
            fields().some("pages", pages).done()
        }
        DataComponent::WrittenBookContent(book) => {
            let pages = book
                .pages
                .iter()
                .map(|page| {
                    let other = optional(&page.filtered, text)?;
                    Some(filtered(text(&page.raw)?, other))
                })
                .collect::<Option<_>>()?;
            let title = filtered(
                (&book.title.raw).into(),
                book.title.filtered.as_ref().map(Form::from),
            );
            fields()
                .with("title", title)
                .with("author", &book.author)
                .unless(0, "generation", book.generation)
                .some("pages", pages)
                .unless(false, "resolved", book.resolved)
                .done()
        }
        DataComponent::Trim(trim) => fields()
            .with(
                "material",
                names.holder("minecraft:trim_material", &trim.material, |_| None)?,
            )
            .with(
                "pattern",
                names.holder("minecraft:trim_pattern", &trim.pattern, |_| None)?,
            )
            .done(),
        DataComponent::EntityData(entity) => names.entity("minecraft:entity_type", entity)?,
        DataComponent::BlockEntityData(entity) => {
            names.entity("minecraft:block_entity_type", entity)?
        }
        DataComponent::Instrument(instrument) => names.either(instrument, |holder| {
            names.holder("minecraft:instrument", holder, |_| None)
        })?,
        DataComponent::ProvidesTrimMaterial(material) => names.either(material, |holder| {
            names.holder("minecraft:trim_material", holder, |_| None)
        })?,
        DataComponent::JukeboxPlayable(song) => names.either(song, |holder| {
            names.holder("minecraft:jukebox_song", holder, |_| None)
        })?,
        DataComponent::LodestoneTracker(tracker) => {
            let target = tracker.target.as_ref().map(|target| {
                let pos = target.pos;
                fields()
                    .with("dimension", &target.dimension)
                    .with("pos", Form::Ints(vec![pos.x, pos.y, pos.z]))
            });
            fields()
                .maybe("target", target)
                .unless(true, "tracked", tracker.tracked)
                .done()
        }
        DataComponent::FireworkExplosion(star) => explosion(star)?,
        DataComponent::Fireworks(rocket) => {
            let explosions = rocket
                .explosions
                .iter()
                .map(explosion)
                .collect::<Option<_>>()?;
            fields()
                .unless(0, "flight_duration", rocket.flight_duration)
                .some("explosions", explosions)
                .done()
        }
        DataComponent::Profile(owner) => profile(owner),
        DataComponent::BannerPatterns(layers) => Form::List(
            layers
                .iter()
                .map(|layer| {
                    let pattern =
                        names.holder("minecraft:banner_pattern", &layer.pattern, |data| {
                            Some(
                                fields()
                                    .with("asset_id", &data.asset_id)
                                    .with("translation_key", &data.translation_key)
                                    .done(),
                            )
                        })?;
                    Some(
                        fields()
                            .with("pattern", pattern)
                            .with("color", dye(layer.color)?)
                            .done(),
                    )
                })
                .collect::<Option<_>>()?,
        ),
        DataComponent::BaseColor(color)
        | DataComponent::WolfCollar(color)
        | DataComponent::CatCollar(color)
        | DataComponent::SheepColor(color)
        | DataComponent::ShulkerColor(color)
        | DataComponent::TropicalFishBaseColor(color)
        | DataComponent::TropicalFishPatternColor(color) => dye(*color)?,
        DataComponent::PotDecorations(items) => Form::List(
            items
                .iter()
                .map(|&id| names.of("minecraft:item", id))
                .collect::<Option<_>>()?,
        ),
        DataComponent::BlockState(properties) => Form::Map(
            properties
                .iter()
                .map(|(name, value)| (name.clone(), value.into()))
                .collect(),
        ),
        DataComponent::Bees(bees) => Form::List(
            bees.iter()
                .map(|bee| {
                    Some(
                        fields()
                            .with(
                                "entity_data",
                                names.entity("minecraft:entity_type", &bee.entity_data)?,
                            )
                            .with("ticks_in_hive", bee.ticks_in_hive)
                            .with("min_ticks_in_hive", bee.min_ticks_in_hive)
                            .done(),
                    )
                })
                .collect::<Option<_>>()?,
        ),
        DataComponent::BreakSound(sound) => names.sound(sound)?,
        _ => return None,
    })
}

fn filtered(raw: Form, filtered: Option<Form>) -> Form {
    match filtered {
        Some(filtered) => fields().with("raw", raw).with("filtered", filtered).done(),
        None => raw,
    }
}

/// `None` where the value is there and has no known form.
fn optional<T>(value: &Option<T>, form: impl FnOnce(&T) -> Option<Form>) -> Option<Option<Form>> {
    match value {
        Some(value) => form(value).map(Some),
        None => Some(None),
    }
}
