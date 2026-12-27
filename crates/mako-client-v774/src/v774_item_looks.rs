//! Which model a stack shows where a server chose one: by the component `item_model`, or by the
//! item definitions of a resource pack, which look at `custom_model_data`.
//!
//! A look is a name like that of an item (`look:shop:item/sword#ff8800`), so icons and hands keep
//! and bake it the way they do items.

use std::borrow::Cow;
use std::sync::{Arc, PoisonError, RwLock};

use mako_assets::{Facts, ItemDefinitions, Look, MISSING_MODEL, MODEL_LOOK, Place, full_id};
use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::RegistryLookups;

use crate::v774_hand::stack_colour;

/// The definitions of the resource packs in use.
static DEFINITIONS: RwLock<Option<Arc<ItemDefinitions>>> = RwLock::new(None);

pub fn use_definitions(definitions: &Arc<ItemDefinitions>) {
    let definitions = (!definitions.is_empty()).then(|| Arc::clone(definitions));
    *DEFINITIONS.write().unwrap_or_else(PoisonError::into_inner) = definitions;
}

fn definitions() -> Option<Arc<ItemDefinitions>> {
    DEFINITIONS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The look of a stack, or the name of another item of the game whose look it takes. `None` for a
/// stack that looks like the item it is.
pub fn look(stack: &Slot, lookups: &RegistryLookups, place: Place) -> Option<String> {
    look_in(definitions().as_deref(), stack, lookups, place)
}

fn look_in(
    definitions: Option<&ItemDefinitions>,
    stack: &Slot,
    lookups: &RegistryLookups,
    place: Place,
) -> Option<String> {
    let asked = stack.added.iter().find_map(|component| match component {
        DataComponent::ItemModel(name) => Some(name.as_str()),
        _ => None,
    });
    if asked.is_none() && definitions.is_none() {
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
    if let Some(definitions) = definitions {
        let mut facts = Facts::at(place);
        facts.named = asked.is_some_and(|_| own != Some(&*name));
        for component in &stack.added {
            match component {
                DataComponent::CustomModelData(data) => {
                    facts.floats = &data.floats;
                    facts.flags = &data.flags;
                    facts.strings = &data.strings;
                    facts.colors = &data.colors;
                }
                DataComponent::DyedColor(colour) => facts.dye = Some(*colour as u32 & 0xff_ffff),
                DataComponent::PotionContents(contents) => {
                    facts.potion = Some(crate::v774_tooltip::potion_color(contents, lookups));
                }
                _ => {}
            }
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
    Some(match stack_colour(&name, stack, lookups) {
        Some(colour) => format!("{name}|tint:{colour:06x}"),
        None => name.into_owned(),
    })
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
        let look = |stack: &Slot| look_in(None, stack, &lookups, Place::Gui);
        assert_eq!(look(&stack(Vec::new())), None);
        let missing = format!("{MODEL_LOOK}{MISSING_MODEL}");
        for name in ["shop:sword", "Shop:Sword", "../x", ""] {
            let asked = stack(vec![DataComponent::ItemModel(name.into())]);
            assert_eq!(look(&asked).as_deref(), Some(missing.as_str()), "{name}");
        }
    }
}
