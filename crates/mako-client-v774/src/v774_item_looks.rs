//! Which model a stack shows where a server chose one: by the component `item_model`, or by the
//! item definitions of a resource pack, which look at `custom_model_data`.
//!
//! A look is a name like that of an item (`look:shop:item/sword#ff8800`), so icons and hands keep
//! and bake it the way they do items.

use std::borrow::Cow;
use std::sync::{Arc, PoisonError, RwLock};

use mako_assets::{Facts, InUse, ItemDefinitions, Look, MISSING_MODEL, MODEL_LOOK, Place, full_id};
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::{ItemRegistry, RegistryLookups};

use crate::v774_hand::{coloured, trim_material};
use crate::v774_item_use::loaded_crossbow_model;

const CROSSBOW: &str = "minecraft:crossbow";
const COMPONENT_REGISTRY: &str = "minecraft:data_component_type";

/// The definitions of the resource packs in use, with what the game's items are like.
static DEFINITIONS: RwLock<Option<Known>> = RwLock::new(None);

type Known = (Arc<ItemDefinitions>, Arc<ItemRegistry>);

pub fn use_definitions(definitions: &Arc<ItemDefinitions>, items: &Arc<ItemRegistry>) {
    let known = (!definitions.is_empty()).then(|| (Arc::clone(definitions), Arc::clone(items)));
    *DEFINITIONS.write().unwrap_or_else(PoisonError::into_inner) = known;
}

/// The look of a stack, or the name of another item of the game whose look it takes. `None` for a
/// stack that looks like the item it is.
pub fn look(
    stack: &Slot,
    lookups: &RegistryLookups,
    place: Place,
    in_use: InUse,
) -> Option<String> {
    let known = DEFINITIONS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let known = known.as_ref().map(|(all, items)| (&**all, &**items));
    look_in(known, stack, lookups, place, in_use)
}

fn look_in(
    known: Option<(&ItemDefinitions, &ItemRegistry)>,
    stack: &Slot,
    lookups: &RegistryLookups,
    place: Place,
    in_use: InUse,
) -> Option<String> {
    let asked = stack.added.iter().find_map(|component| match component {
        DataComponent::ItemModel(name) => Some(name.as_str()),
        _ => None,
    });
    if asked.is_none() && known.is_none() {
        return None;
    }
    let own = lookups.item_name(stack.item_id);
    let missing = || Some(format!("{MODEL_LOOK}{MISSING_MODEL}"));
    let mut name = match asked {
        Some(name) => match full_id(name) {
            Some(name) => Cow::Owned(name),
            None => return missing(),
        },
        None => Cow::Borrowed(own?),
    };
    // Asked for every item in the world in every frame, and most packs define a few items only.
    if let Some((definitions, items)) = known.filter(|(definitions, _)| definitions.has(&name)) {
        let mut facts = Facts::at(place);
        facts.in_use = in_use;
        facts.named = asked.is_some_and(|_| own != Some(&*name));
        let item_name = |id: i32| lookups.item_name(id);
        facts.charge = match loaded_crossbow_model(CROSSBOW, stack, item_name) {
            None => "none",
            Some("minecraft:crossbow_firework") => "rocket",
            Some(_) => "arrow",
        };
        let item = own.and_then(|own| items.item(items.index(own)?));
        facts.damage[1] = item.map_or(0, |item| item.max_damage);
        facts.count = [stack.count, item.map_or(64, |item| item.max_stack_size)];
        facts.trim = trim_material(stack, lookups);
        let components: Vec<&str> = stack
            .added
            .iter()
            .filter_map(|component| lookups.name(COMPONENT_REGISTRY, component.id()))
            .collect();
        facts.components = &components;
        let removed: Vec<&str> = stack
            .removed
            .iter()
            .filter_map(|id| lookups.name(COMPONENT_REGISTRY, *id))
            .collect();
        let by_default = |name: &str| {
            !removed.contains(&name) && item.is_some_and(|item| item.components.contains_key(name))
        };
        facts.by_default = &by_default;
        for component in &stack.added {
            match component {
                DataComponent::CustomModelData(data) => {
                    facts.floats = &data.floats;
                    facts.flags = &data.flags;
                    facts.strings = &data.strings;
                    facts.colors = &data.colors;
                }
                DataComponent::Damage(damage) => facts.damage[0] = *damage,
                DataComponent::MaxDamage(most) => facts.damage[1] = *most,
                DataComponent::MaxStackSize(most) => facts.count[1] = *most,
                DataComponent::DyedColor(colour) => facts.dye = Some(*colour as u32 & 0xff_ffff),
                DataComponent::PotionContents(contents) => {
                    facts.potion = Some(crate::v774_tooltip::potion_color(contents, lookups));
                }
                _ => {}
            }
        }
        if stack.added.contains(&DataComponent::Unbreakable) {
            facts.damage[1] = 0;
        }
        match definitions.look(&name, &facts) {
            Some(Look::Models(look)) => return Some(look),
            Some(Look::Item(item)) => name = Cow::Owned(item),
            Some(Look::Unknown) | None => {}
        }
    }
    if own == Some(&*name) {
        return None;
    }
    if lookups.item_id(&name).is_none() {
        return missing();
    }
    Some(coloured(&name, stack, lookups).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stack_without_a_model_of_its_own_keeps_its_items() {
        let lookups = RegistryLookups::default();
        let stack = |added: Vec<DataComponent>| Slot {
            count: 1,
            item_id: 5,
            added,
            ..Slot::empty()
        };
        let look = |stack: &Slot| look_in(None, stack, &lookups, Place::Gui, InUse::default());
        assert_eq!(look(&stack(Vec::new())), None);
        let missing = format!("{MODEL_LOOK}{MISSING_MODEL}");
        for name in ["shop:sword", "Shop:Sword", "../x", ""] {
            let asked = stack(vec![DataComponent::ItemModel(name.into())]);
            assert_eq!(look(&asked).as_deref(), Some(missing.as_str()), "{name}");
        }
    }

    /// A bow of a server's own: `item_model` names its definition, which asks for the draw.
    #[test]
    fn a_bow_with_a_model_of_its_own_is_drawn_in_stages() {
        let model = |name: &str| format!(r#"{{"type":"model","model":"shop:{name}"}}"#);
        let bow = format!(
            r#"{{"model":{{"type":"condition","property":"using_item","on_false":{},"on_true":
                {{"type":"range_dispatch","property":"use_duration","scale":0.05,"entries":[
                    {{"threshold":0.65,"model":{}}},{{"threshold":0.9,"model":{}}}],"fallback":{}}}}}}}"#,
            model("bow"),
            model("pulling_1"),
            model("pulling_2"),
            model("pulling_0"),
        );
        let definitions = ItemDefinitions::from_files([("shop:bow", bow.as_bytes())]);
        let mut lookups = RegistryLookups::empty();
        let names = ["minecraft:air".to_string(), "minecraft:bow".to_string()];
        lookups.set_names("minecraft:item", &names);
        let stack = Slot {
            count: 1,
            item_id: 1,
            added: vec![DataComponent::ItemModel("shop:bow".into())],
            ..Slot::empty()
        };
        for (ticks, name) in [
            (None, "bow"),
            (Some(0.0), "pulling_0"),
            (Some(13.0), "pulling_1"),
            (Some(18.0), "pulling_2"),
        ] {
            let in_use = InUse {
                ticks,
                ..InUse::default()
            };
            for place in [Place::FirstPersonRight, Place::ThirdPersonLeft, Place::Gui] {
                let known = Some((&definitions, &ItemRegistry::empty()));
                let look = look_in(known, &stack, &lookups, place, in_use);
                assert_eq!(look, Some(format!("look:shop:{name}")), "{ticks:?}");
            }
        }
    }

    /// The pictures of loaded crossbows and trimmed boots do not change when a pack holds copies of
    /// the game's own definitions.
    #[test]
    fn a_copy_of_the_games_definitions_changes_no_picture() {
        let model =
            |name: &str| format!(r#"{{"type":"minecraft:model","model":"minecraft:item/{name}"}}"#);
        let crossbow = format!(
            r#"{{"model":{{"type":"minecraft:condition","property":"minecraft:using_item",
                "on_false":{{"type":"minecraft:select","property":"minecraft:charge_type","cases":[
                    {{"when":"arrow","model":{}}},{{"when":"rocket","model":{}}}],"fallback":{}}},
                "on_true":{}}}}}"#,
            model("crossbow_arrow"),
            model("crossbow_firework"),
            model("crossbow"),
            model("crossbow_pulling_0"),
        );
        let boots = format!(
            r#"{{"model":{{"type":"minecraft:select","property":"minecraft:trim_material","cases":[
                {{"when":"minecraft:quartz","model":{}}}],"fallback":{}}}}}"#,
            model("iron_boots_quartz_trim"),
            model("iron_boots"),
        );
        let definitions = ItemDefinitions::from_files([
            ("minecraft:crossbow", crossbow.as_bytes()),
            ("minecraft:iron_boots", boots.as_bytes()),
        ]);
        let mut lookups = RegistryLookups::empty();
        let names = ["air", "crossbow", "arrow", "firework_rocket", "iron_boots"];
        let names: Vec<String> = names.map(|name| format!("minecraft:{name}")).into();
        lookups.set_names("minecraft:item", &names);
        lookups.set_names("minecraft:trim_material", &["minecraft:quartz".into()]);
        let stack = |item_id: i32, added: Vec<DataComponent>| Slot {
            count: 1,
            item_id,
            added,
            ..Slot::empty()
        };
        let loaded = |with: i32| {
            vec![DataComponent::ChargedProjectiles(vec![stack(
                with,
                Vec::new(),
            )])]
        };
        let trim = || {
            vec![DataComponent::Trim(Box::new(
                mako_protocol::v774::slot::ArmorTrim {
                    material: mako_protocol::v774::slot::RegistryHolder::Registry(0),
                    pattern: mako_protocol::v774::slot::RegistryHolder::Registry(0),
                },
            ))]
        };
        let used = InUse {
            ticks: Some(20.0),
            pull: 0.8,
            cast: false,
        };
        for (place, in_use) in [
            (Place::Gui, InUse::default()),
            (Place::FirstPersonRight, InUse::default()),
            (Place::FirstPersonRight, used),
        ] {
            for (item, added, alone, copied) in [
                (1, Vec::new(), "minecraft:crossbow", None),
                (1, loaded(2), "minecraft:crossbow_arrow", None),
                (1, loaded(3), "minecraft:crossbow_firework", None),
                (
                    4,
                    Vec::new(),
                    "minecraft:iron_boots",
                    Some("look:minecraft:item/iron_boots"),
                ),
                (
                    4,
                    trim(),
                    "minecraft:iron_boots|trim:minecraft:quartz",
                    Some("look:minecraft:item/iron_boots_quartz_trim"),
                ),
            ] {
                let stack = stack(item, added);
                let name = lookups.item_name(item).unwrap();
                assert_eq!(coloured(name, &stack, &lookups), alone);
                let look = look_in(
                    Some((&definitions, &ItemRegistry::empty())),
                    &stack,
                    &lookups,
                    place,
                    in_use,
                );
                assert_eq!(look.as_deref(), copied, "{alone} {place:?}");
            }
        }
    }
}
