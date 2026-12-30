//! What the own player's clicks sound like. The real client starts these sounds itself in the tick
//! of the click, whatever the server answers later, and a server tells only the other players.
//!
//! The blocks and the volumes and pitches come from asking the real client what each of 1,505 items
//! does to every block and 30 items to every block state (`1.21.11-click-sounds`, Oracle run
//! 52212873990). A lever, a chest or a fire charge on a block is not here: those sounds the server
//! sends to everyone.

use std::borrow::Cow;

use mako_audio::Category;
use mako_physics_v774::EntityUse;
use mako_protocol::v774::hud::SoundHolder;
use mako_protocol::v774::slot::{DataComponent, EitherHolder, RegistryHolder, Slot};
use mako_world_v774::RegistryLookups;
use mako_world_v774::bundle::BundleSound;
use serde_json::{Map, Value};

const REGISTRY_INSTRUMENT: &str = "minecraft:instrument";

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Named(Cow<'static, str>),
    /// As an item's component names it.
    Holder(SoundHolder),
}

impl From<&'static str> for Event {
    fn from(name: &'static str) -> Self {
        Self::Named(Cow::Borrowed(name))
    }
}

/// How loud and high it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Manner {
    /// Its volume and the range its pitch is rolled in.
    Plain {
        volume: f32,
        pitch: [f32; 2],
    },
    /// Like a bite or a sip.
    Eat,
    Drink,
}

const PLAIN: Manner = Manner::Plain {
    volume: 1.0,
    pitch: [1.0, 1.0],
};
/// The pitch of doors, trapdoors and gates.
const HINGE: Manner = Manner::Plain {
    volume: 1.0,
    pitch: [0.9, 1.0],
};
const IGNITE: Manner = Manner::Plain {
    volume: 1.0,
    pitch: [0.8, 1.2],
};

/// Something going into a bundle or out of it.
const STUFF: Manner = Manner::Plain {
    volume: 0.8,
    pitch: [0.8, 1.2],
};

#[derive(Debug, Clone, PartialEq)]
pub struct ClickSound {
    pub event: Event,
    pub category: Category,
    pub manner: Manner,
    pub at: [f64; 3],
}

/// A click in a menu that puts something into a bundle or takes it out, heard at the player's feet.
pub fn on_bundle(sound: BundleSound, feet: [f64; 3]) -> ClickSound {
    let (event, manner) = match sound {
        BundleSound::Insert => ("item.bundle.insert", STUFF),
        BundleSound::InsertFail => ("item.bundle.insert_fail", PLAIN),
        BundleSound::Remove => ("item.bundle.remove_one", STUFF),
    };
    ClickSound {
        event: event.into(),
        category: Category::Player,
        manner,
        at: feet,
    }
}

/// Where a block click sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Block,
    /// The cell in front of the clicked face.
    Beside,
    Player,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OnBlock {
    pub event: Cow<'static, str>,
    pub manner: Manner,
    pub place: Place,
}

/// The kind of wood in the names of the events of `block`; plain wood has none for gates.
fn hinge_event(block: &str, part: &str, open: bool) -> String {
    let wood = if block.starts_with("cherry_") {
        "cherry_wood_"
    } else if block.starts_with("bamboo_") {
        "bamboo_wood_"
    } else if block.starts_with("crimson_") || block.starts_with("warped_") {
        "nether_wood_"
    } else if block.contains("copper_") {
        "copper_"
    } else if part == "fence_gate" {
        ""
    } else {
        "wooden_"
    };
    let action = match (part, open) {
        ("button", _) => "click_on",
        // It is open now, so this click closes it.
        (_, true) => "close",
        (_, false) => "open",
    };
    format!("block.{wood}{part}.{action}")
}

/// What a click that `block` or `item` takes with a swing sounds like, without the sound of a
/// placed block. `reacts` says that the block takes the click whatever is held. `item` has no
/// namespace.
pub fn on_block<'a>(
    block: &str,
    property: impl Fn(&str) -> Option<&'a str> + Copy,
    item: Option<&str>,
    reacts: bool,
) -> Option<OnBlock> {
    let plain = |event: &'static str| {
        Some(OnBlock {
            event: event.into(),
            manner: PLAIN,
            place: Place::Block,
        })
    };
    let statue = block.ends_with("copper_golem_statue");
    if reacts && !statue {
        for part in ["trapdoor", "door", "fence_gate", "button"] {
            if block
                .strip_suffix(part)
                .is_none_or(|kind| !kind.ends_with('_'))
            {
                continue;
            }
            let stone = matches!(block, "stone_button" | "polished_blackstone_button");
            return Some(OnBlock {
                event: if stone {
                    "block.stone_button.click_on".into()
                } else {
                    hinge_event(block, part, property("open") == Some("true")).into()
                },
                manner: if part == "button" { PLAIN } else { HINGE },
                place: Place::Block,
            });
        }
        if block == "comparator" {
            // The pitch of the mode it changes to.
            let pitch = if property("mode") == Some("compare") {
                0.55
            } else {
                0.5
            };
            return Some(OnBlock {
                event: "block.comparator.click".into(),
                manner: Manner::Plain {
                    volume: 0.3,
                    pitch: [pitch, pitch],
                },
                place: Place::Block,
            });
        }
    }
    let item = item?;
    if item == "glass_bottle" && matches!(block, "beehive" | "bee_nest") {
        return Some(OnBlock {
            event: "item.bottle.fill".into(),
            manner: PLAIN,
            place: Place::Player,
        });
    }
    let waxed = block.starts_with("waxed_");
    let worn = ["exposed_", "weathered_", "oxidized_"]
        .iter()
        .any(|stage| block.starts_with(stage));
    let axe = item.ends_with("_axe");
    if reacts && !(statue && (item == "honeycomb" && !waxed || axe && (waxed || worn))) {
        return None;
    }
    if axe {
        return plain(match (waxed, worn) {
            (true, _) => "item.axe.wax_off",
            (_, true) => "item.axe.scrape",
            _ => "item.axe.strip",
        });
    }
    if item.ends_with("_shovel") && !block.ends_with("campfire") {
        return plain("item.shovel.flatten");
    }
    if item.ends_with("_hoe") {
        return plain("item.hoe.till");
    }
    match item {
        "honeycomb" => plain("item.honeycomb.wax_on"),
        "shears"
            if matches!(
                block,
                "kelp" | "weeping_vines" | "twisting_vines" | "cave_vines"
            ) =>
        {
            plain("block.growing_plant.crop")
        }
        "flint_and_steel" if block != "tnt" => {
            let lights = block.ends_with("campfire") || block.contains("candle");
            let unlit = property("lit") == Some("false") && property("waterlogged") != Some("true");
            Some(OnBlock {
                event: "item.flintandsteel.use".into(),
                manner: IGNITE,
                place: if lights && unlit {
                    Place::Block
                } else {
                    Place::Beside
                },
            })
        }
        _ => None,
    }
}

/// What a click `kind` on a mob sounds like: the event, its category, volume and pitch, and whether
/// it comes from the player and not from the mob. `screams` is a goat's own flag.
pub fn on_entity(
    mob: &str,
    screams: bool,
    kind: EntityUse,
    item: Option<&str>,
) -> Option<(&'static str, Category, Manner, bool)> {
    if kind != EntityUse::ConsumeSwing {
        return None;
    }
    let mob = mob.strip_prefix("minecraft:").unwrap_or(mob);
    let item = item.map(|item| item.strip_prefix("minecraft:").unwrap_or(item));
    let allay = Manner::Plain {
        volume: 2.0,
        pitch: [1.0, 1.0],
    };
    Some(match (mob, item) {
        ("cow" | "mooshroom", Some("bucket")) => ("entity.cow.milk", Category::Player, PLAIN, true),
        ("goat", Some("bucket")) => {
            let event = if screams {
                "entity.goat.screaming.milk"
            } else {
                "entity.goat.milk"
            };
            (event, Category::Player, PLAIN, true)
        }
        ("sheep", Some(dye)) if dye.ends_with("_dye") => {
            ("item.dye.use", Category::Player, PLAIN, false)
        }
        ("creeper", Some("flint_and_steel")) => {
            ("item.flintandsteel.use", Category::Hostile, IGNITE, false)
        }
        ("creeper", Some("fire_charge")) => {
            ("item.firecharge.use", Category::Hostile, IGNITE, false)
        }
        ("allay", Some(_)) => ("entity.allay.item_given", Category::Neutral, allay, false),
        ("allay", None) => ("entity.allay.item_taken", Category::Neutral, allay, false),
        _ => return None,
    })
}

/// The sounds a kind of item names in its components.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemSounds {
    /// Of a bite or sip.
    consume: Option<Box<str>>,
    /// When a kinetic weapon is levelled.
    level: Option<Box<str>>,
    /// Of a stab.
    stab: Option<Box<str>>,
}

/// The sounds of an item from its default components.
pub fn default_sounds(components: &Map<String, Value>) -> ItemSounds {
    let sound = |component: &str| {
        let name = components.get(component)?.get("sound")?.as_str()?;
        Some(name.strip_prefix("minecraft:").unwrap_or(name).into())
    };
    ItemSounds {
        consume: sound("minecraft:consumable"),
        level: sound("minecraft:kinetic_weapon"),
        stab: sound("minecraft:piercing_weapon"),
    }
}

/// The event of `slot` itself, `Some(None)` where its component names none, or else the one of its
/// kind.
fn component_event(
    slot: &Slot,
    own: impl Fn(&DataComponent) -> Option<Option<&SoundHolder>>,
    kind: Option<&str>,
) -> Option<Event> {
    match slot.added.iter().find_map(own) {
        Some(holder) => holder.cloned().map(Event::Holder),
        None => kind.map(|name| Event::Named(name.to_string().into())),
    }
}

fn from_player(event: Event, category: Category, volume: f32, feet: [f64; 3]) -> ClickSound {
    ClickSound {
        event,
        category,
        manner: Manner::Plain {
            volume,
            pitch: [1.0, 1.0],
        },
        at: feet,
    }
}

/// A bite or sip of an item whose sound is not the ordinary one.
pub fn consume(
    slot: &Slot,
    sounds: &ItemSounds,
    drink: bool,
    feet: [f64; 3],
) -> Option<ClickSound> {
    let event = component_event(
        slot,
        |component| match component {
            DataComponent::Consumable(own) => Some(Some(&own.sound)),
            _ => None,
        },
        sounds.consume.as_deref(),
    )?;
    let ordinary = matches!(&event, Event::Named(name)
        if matches!(&**name, "entity.generic.eat" | "entity.generic.drink"));
    (!ordinary).then_some(ClickSound {
        event,
        category: Category::Player,
        manner: if drink { Manner::Drink } else { Manner::Eat },
        at: feet,
    })
}

/// The first tick of holding the use key with a spyglass, a spear or a goat horn.
pub fn started(
    slot: &Slot,
    name: &str,
    sounds: &ItemSounds,
    lookups: &RegistryLookups,
    feet: [f64; 3],
) -> Option<ClickSound> {
    if name.strip_prefix("minecraft:").unwrap_or(name) == "spyglass" {
        return Some(from_player(
            "item.spyglass.use".into(),
            Category::Player,
            1.0,
            feet,
        ));
    }
    if name.strip_prefix("minecraft:").unwrap_or(name) == "goat_horn" {
        return horn(slot, lookups, feet);
    }
    let event = component_event(
        slot,
        |component| match component {
            DataComponent::KineticWeapon(own) => Some(own.sound.as_ref()),
            _ => None,
        },
        sounds.level.as_deref(),
    )?;
    Some(from_player(event, Category::Player, 1.0, feet))
}

/// A horn is as loud as its range asks for: 16 for the 256 blocks of the ordinary ones.
fn horn(slot: &Slot, lookups: &RegistryLookups, feet: [f64; 3]) -> Option<ClickSound> {
    const DEFAULT: &str = "minecraft:ponder_goat_horn";
    let by_name = |name: &str| {
        let id = lookups.id(REGISTRY_INSTRUMENT, name)?;
        lookups.instrument(i32::try_from(id).ok()?)
    };
    let own = slot.added.iter().find_map(|component| match component {
        DataComponent::Instrument(own) => Some(&**own),
        _ => None,
    });
    let known = match own {
        Some(EitherHolder::Holder(RegistryHolder::Direct(data))) => {
            return Some(from_player(
                Event::Holder(data.sound.clone()),
                Category::Record,
                data.range / 16.0,
                feet,
            ));
        }
        Some(EitherHolder::Holder(RegistryHolder::Registry(id))) => lookups.instrument(*id),
        Some(EitherHolder::Key(name)) => by_name(name),
        None => by_name(DEFAULT),
    }?;
    Some(from_player(
        Event::Named(known.sound_event.clone().into()),
        Category::Record,
        known.range / 16.0,
        feet,
    ))
}

/// A spear stabs.
pub fn stabbed(slot: &Slot, sounds: &ItemSounds, feet: [f64; 3]) -> Option<ClickSound> {
    let event = component_event(
        slot,
        |component| match component {
            DataComponent::PiercingWeapon(own) => Some(own.sound.as_ref()),
            _ => None,
        },
        sounds.stab.as_deref(),
    )?;
    Some(from_player(event, Category::Player, 1.0, feet))
}

/// The spyglass is put down.
pub fn lowered(feet: [f64; 3]) -> ClickSound {
    from_player(
        "item.spyglass.stop_using".into(),
        Category::Player,
        1.0,
        feet,
    )
}

/// The stroke of a brush over `block`.
pub fn brushed(block: &str, at: [i32; 3]) -> ClickSound {
    let event = match block {
        "suspicious_sand" => "item.brush.brushing.sand",
        "suspicious_gravel" => "item.brush.brushing.gravel",
        _ => "item.brush.brushing.generic",
    };
    ClickSound {
        event: event.into(),
        category: Category::Block,
        manner: PLAIN,
        at: at.map(|v| f64::from(v) + 0.5),
    }
}

/// A full bucket is emptied into the cell `at`. Powder snow is placed like a block.
pub fn emptied(bucket: &str, at: [i32; 3]) -> Option<ClickSound> {
    let (event, category) = match bucket.strip_prefix("minecraft:").unwrap_or(bucket) {
        "water_bucket" => ("item.bucket.empty", Category::Block),
        "lava_bucket" => ("item.bucket.empty_lava", Category::Block),
        "cod_bucket" | "salmon_bucket" | "pufferfish_bucket" | "tropical_fish_bucket" => {
            ("item.bucket.empty_fish", Category::Neutral)
        }
        "axolotl_bucket" => ("item.bucket.empty_axolotl", Category::Neutral),
        "tadpole_bucket" => ("item.bucket.empty_tadpole", Category::Neutral),
        _ => return None,
    };
    Some(ClickSound {
        event: event.into(),
        category,
        manner: PLAIN,
        at: at.map(|v| f64::from(v) + 0.5),
    })
}

/// A bottle of water: a potion that holds `minecraft:water`.
pub const WATER_BOTTLE: &str = "minecraft:potion";

/// An empty bucket or bottle takes the liquid of `block`. Both take water out of a waterlogged
/// block as well, a bucket also powder snow (Minecraft Wiki, Bucket and Glass Bottle).
/// The item that comes of it stands beside the sound.
pub fn filled(
    item: &str,
    block: &str,
    waterlogged: bool,
    feet: [f64; 3],
) -> Option<(&'static str, ClickSound)> {
    let water = waterlogged || matches!(block, "water" | "bubble_column");
    let (full, event, category) = match (item.strip_prefix("minecraft:").unwrap_or(item), block) {
        ("glass_bottle", _) if water => (WATER_BOTTLE, "item.bottle.fill", Category::Neutral),
        ("bucket", _) if water => (
            "minecraft:water_bucket",
            "item.bucket.fill",
            Category::Player,
        ),
        ("bucket", "lava") => (
            "minecraft:lava_bucket",
            "item.bucket.fill_lava",
            Category::Player,
        ),
        ("bucket", "powder_snow") => (
            "minecraft:powder_snow_bucket",
            "item.bucket.fill_powder_snow",
            Category::Player,
        ),
        _ => return None,
    };
    Some((full, from_player(event.into(), category, 1.0, feet)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten buckets each from two goats of Oracle run 52309597508.
    #[test]
    fn a_goat_that_screams_is_heard_when_it_is_milked() {
        let milked = |mob, screams| {
            on_entity(mob, screams, EntityUse::ConsumeSwing, Some("bucket"))
                .map(|(event, _, _, by_player)| (event, by_player))
        };
        assert_eq!(
            milked("goat", true),
            Some(("entity.goat.screaming.milk", true))
        );
        assert_eq!(milked("goat", false), Some(("entity.goat.milk", true)));
        assert_eq!(milked("cow", false), Some(("entity.cow.milk", true)));
        assert_eq!(milked("pig", false), None);
    }
}
