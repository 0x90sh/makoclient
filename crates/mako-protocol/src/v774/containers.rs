//! Container packets that do not fit the slot and entity modules: the
//! recipe declaration the stonecutter reads its choices from, and the beacon
//! effect choice. Ids and layouts follow minecraft-data `pc/1.21.11`.

use std::io::Read;

use super::configuration::whole_body;
use super::hud::{bounded_count, check_len};
use super::slot::{HolderSet, MAX_SLOT_DEPTH, RegistryHolder, Slot, TrimPatternData};
use crate::codec::{MAX_STRING_CHARS, read_string, read_var_int, write_string, write_var_int};
use crate::error::{Error, Result};
use crate::packet::Packet;

pub const MAX_PROPERTY_SETS: usize = 1024;
pub const MAX_PROPERTY_SET_ITEMS: usize = 8192;
pub const MAX_STONECUTTER_RECIPES: usize = 8192;
pub const MAX_COMPOSITE_DISPLAYS: usize = 256;

/// How a recipe shows an item (`SlotDisplay`). The stonecutter list only
/// needs the shown result; every variant is read so the packet stays in step.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotDisplay {
    Empty,
    AnyFuel,
    Item(i32),
    ItemStack(Slot),
    Tag(String),
    SmithingTrim {
        base: Box<SlotDisplay>,
        material: Box<SlotDisplay>,
        pattern: RegistryHolder<TrimPatternData>,
    },
    WithRemainder {
        input: Box<SlotDisplay>,
        remainder: Box<SlotDisplay>,
    },
    Composite(Vec<SlotDisplay>),
}

impl SlotDisplay {
    pub fn read(r: &mut &[u8]) -> Result<Self> {
        Self::read_depth(r, 0)
    }

    fn read_depth(r: &mut &[u8], depth: usize) -> Result<Self> {
        if depth >= MAX_SLOT_DEPTH {
            return Err(Error::SlotTooDeep);
        }
        let nested = |r: &mut &[u8]| Self::read_depth(r, depth + 1).map(Box::new);
        Ok(match read_var_int(r)? {
            0 => Self::Empty,
            1 => Self::AnyFuel,
            2 => Self::Item(read_var_int(r)?),
            3 => Self::ItemStack(Slot::read(r)?),
            4 => Self::Tag(read_string(r, MAX_STRING_CHARS)?),
            5 => Self::SmithingTrim {
                base: nested(r)?,
                material: nested(r)?,
                pattern: RegistryHolder::read_with(r, TrimPatternData::read)?,
            },
            6 => Self::WithRemainder {
                input: nested(r)?,
                remainder: nested(r)?,
            },
            7 => {
                let count = bounded_count(r, MAX_COMPOSITE_DISPLAYS)?;
                let mut all = Vec::with_capacity(count.min(16));
                for _ in 0..count {
                    all.push(Self::read_depth(r, depth + 1)?);
                }
                Self::Composite(all)
            }
            other => {
                return Err(Error::InvalidAction {
                    what: "slot display",
                    value: other,
                });
            }
        })
    }

    pub fn write(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Self::Empty => write_var_int(out, 0),
            Self::AnyFuel => write_var_int(out, 1),
            Self::Item(id) => {
                write_var_int(out, 2);
                write_var_int(out, *id);
            }
            Self::ItemStack(slot) => {
                write_var_int(out, 3);
                slot.write(out)?;
            }
            Self::Tag(tag) => {
                write_var_int(out, 4);
                write_string(out, tag, MAX_STRING_CHARS)?;
            }
            Self::SmithingTrim {
                base,
                material,
                pattern,
            } => {
                write_var_int(out, 5);
                base.write(out)?;
                material.write(out)?;
                pattern.write_with(out, TrimPatternData::write)?;
            }
            Self::WithRemainder { input, remainder } => {
                write_var_int(out, 6);
                input.write(out)?;
                remainder.write(out)?;
            }
            Self::Composite(all) => {
                write_var_int(out, 7);
                write_var_int(out, check_len(all.len(), MAX_COMPOSITE_DISPLAYS)?);
                for display in all {
                    display.write(out)?;
                }
            }
        }
        Ok(())
    }

    /// The item and count this display shows first, if it names one.
    pub fn shown_item(&self) -> Option<(i32, i32)> {
        match self {
            Self::Item(id) => Some((*id, 1)),
            Self::ItemStack(slot) if !slot.is_empty() => Some((slot.item_id, slot.count)),
            Self::WithRemainder { input, .. } => input.shown_item(),
            Self::Composite(all) => all.iter().find_map(Self::shown_item),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySet {
    pub name: String,
    pub items: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StonecutterRecipe {
    pub input: HolderSet,
    pub result: SlotDisplay,
}

pub mod clientbound {
    use super::*;

    /// Update Recipes: the item property sets and every stonecutter recipe,
    /// in the order the stonecutter lists them.
    #[derive(Debug, Clone, PartialEq)]
    pub struct DeclareRecipes {
        pub property_sets: Vec<PropertySet>,
        pub stonecutter: Vec<StonecutterRecipe>,
    }

    impl Packet for DeclareRecipes {
        const ID: i32 = 0x83;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            write_var_int(out, check_len(self.property_sets.len(), MAX_PROPERTY_SETS)?);
            for set in &self.property_sets {
                write_string(out, &set.name, MAX_STRING_CHARS)?;
                write_var_int(out, check_len(set.items.len(), MAX_PROPERTY_SET_ITEMS)?);
                for &item in &set.items {
                    write_var_int(out, item);
                }
            }
            write_var_int(
                out,
                check_len(self.stonecutter.len(), MAX_STONECUTTER_RECIPES)?,
            );
            for recipe in &self.stonecutter {
                recipe.input.write(out)?;
                recipe.result.write(out)?;
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let sets = bounded_count(s, MAX_PROPERTY_SETS)?;
                let mut property_sets = Vec::with_capacity(sets.min(64));
                for _ in 0..sets {
                    let name = read_string(s, MAX_STRING_CHARS)?;
                    let count = bounded_count(s, MAX_PROPERTY_SET_ITEMS)?;
                    let mut items = Vec::with_capacity(count.min(256));
                    for _ in 0..count {
                        items.push(read_var_int(s)?);
                    }
                    property_sets.push(PropertySet { name, items });
                }
                let recipes = bounded_count(s, MAX_STONECUTTER_RECIPES)?;
                let mut stonecutter = Vec::with_capacity(recipes.min(512));
                for _ in 0..recipes {
                    stonecutter.push(StonecutterRecipe {
                        input: HolderSet::read(s)?,
                        result: SlotDisplay::read(s)?,
                    });
                }
                Ok(Self {
                    property_sets,
                    stonecutter,
                })
            })
        }
    }
}

pub mod serverbound {
    use super::*;

    /// The beacon effects the player confirmed, as `minecraft:mob_effect`
    /// network ids.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct SetBeaconEffect {
        pub primary: Option<i32>,
        pub secondary: Option<i32>,
    }

    impl Packet for SetBeaconEffect {
        const ID: i32 = 0x33;

        fn encode_body(&self, out: &mut Vec<u8>) -> Result<()> {
            for effect in [self.primary, self.secondary] {
                match effect {
                    Some(id) => {
                        out.push(1);
                        write_var_int(out, id);
                    }
                    None => out.push(0),
                }
            }
            Ok(())
        }

        fn decode_body<R: Read>(r: &mut R) -> Result<Self> {
            whole_body(r, |s| {
                let read = |s: &mut &[u8]| -> Result<Option<i32>> {
                    match crate::codec::read_bool(s)? {
                        true => Ok(Some(read_var_int(s)?)),
                        false => Ok(None),
                    }
                };
                Ok(Self {
                    primary: read(s)?,
                    secondary: read(s)?,
                })
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clientbound::DeclareRecipes;
    use super::serverbound::SetBeaconEffect;
    use super::*;
    use crate::codec::write_var_int;
    use crate::v774::nbt::Nbt;

    fn decode_cut(recipes: &DeclareRecipes) -> DeclareRecipes {
        DeclareRecipes::decode(&recipes.encode().unwrap()).unwrap()
    }

    #[test]
    fn declare_recipes_round_trips_every_display() {
        let recipes = DeclareRecipes {
            property_sets: vec![PropertySet {
                name: "minecraft:furnace_input".into(),
                items: vec![1, 2, 3],
            }],
            stonecutter: vec![
                StonecutterRecipe {
                    input: HolderSet::Ids(vec![1]),
                    result: SlotDisplay::ItemStack(Slot {
                        count: 2,
                        item_id: 9,
                        ..Slot::empty()
                    }),
                },
                StonecutterRecipe {
                    input: HolderSet::Tag("minecraft:stone_bricks".into()),
                    result: SlotDisplay::Composite(vec![
                        SlotDisplay::Empty,
                        SlotDisplay::AnyFuel,
                        SlotDisplay::Item(4),
                        SlotDisplay::Tag("minecraft:logs".into()),
                        SlotDisplay::WithRemainder {
                            input: Box::new(SlotDisplay::Item(5)),
                            remainder: Box::new(SlotDisplay::Item(6)),
                        },
                        SlotDisplay::SmithingTrim {
                            base: Box::new(SlotDisplay::Item(7)),
                            material: Box::new(SlotDisplay::Item(8)),
                            pattern: RegistryHolder::Direct(Box::new(TrimPatternData {
                                asset_id: "minecraft:coast".into(),
                                description: Nbt::String("Coast".into()),
                                decal: false,
                            })),
                        },
                    ]),
                },
            ],
        };
        assert_eq!(decode_cut(&recipes), recipes);
        assert_eq!(recipes.stonecutter[0].result.shown_item(), Some((9, 2)));
        assert_eq!(recipes.stonecutter[1].result.shown_item(), Some((4, 1)));
    }

    #[test]
    fn declare_recipes_reads_the_wire_layout() {
        let mut body = Vec::new();
        write_var_int(&mut body, DeclareRecipes::ID);
        write_var_int(&mut body, 0);
        write_var_int(&mut body, 1);
        write_var_int(&mut body, 3);
        write_var_int(&mut body, 10);
        write_var_int(&mut body, 11);
        write_var_int(&mut body, 2);
        write_var_int(&mut body, 12);
        let decoded = DeclareRecipes::decode(&body).unwrap();
        assert_eq!(decoded.stonecutter.len(), 1);
        assert_eq!(decoded.stonecutter[0].input, HolderSet::Ids(vec![10, 11]));
        assert_eq!(decoded.stonecutter[0].result, SlotDisplay::Item(12));
    }

    #[test]
    fn hostile_recipe_lists_are_refused() {
        let mut deep = Vec::new();
        write_var_int(&mut deep, DeclareRecipes::ID);
        write_var_int(&mut deep, 0);
        write_var_int(&mut deep, 1);
        write_var_int(&mut deep, 1);
        for _ in 0..MAX_SLOT_DEPTH + 1 {
            write_var_int(&mut deep, 6);
        }
        assert!(DeclareRecipes::decode(&deep).is_err());

        let mut unknown = Vec::new();
        write_var_int(&mut unknown, DeclareRecipes::ID);
        write_var_int(&mut unknown, 0);
        write_var_int(&mut unknown, 1);
        write_var_int(&mut unknown, 1);
        write_var_int(&mut unknown, 99);
        assert!(DeclareRecipes::decode(&unknown).is_err());

        let mut huge = Vec::new();
        write_var_int(&mut huge, DeclareRecipes::ID);
        write_var_int(&mut huge, MAX_PROPERTY_SETS as i32 + 1);
        assert!(DeclareRecipes::decode(&huge).is_err());
    }

    #[test]
    fn beacon_effects_are_optional_varints() {
        let both = SetBeaconEffect {
            primary: Some(1),
            secondary: Some(9),
        };
        assert_eq!(both.encode().unwrap(), vec![0x33, 1, 1, 1, 9]);
        assert_eq!(
            SetBeaconEffect::decode(&both.encode().unwrap()).unwrap(),
            both
        );
        let none = SetBeaconEffect {
            primary: Some(0),
            secondary: None,
        };
        assert_eq!(none.encode().unwrap(), vec![0x33, 1, 0, 0]);
        assert_eq!(
            SetBeaconEffect::decode(&none.encode().unwrap()).unwrap(),
            none
        );
    }
}
