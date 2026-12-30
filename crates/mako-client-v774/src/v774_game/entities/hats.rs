//! Mako's model cosmetics on the players: hats, and whatever else hangs on a body. Who wears what, the
//! shapes and the textures come from [`model_cosmetics`], the same as in 1.8.9; here is which gear of this
//! version hides them, and which parts of its models they follow.

use std::sync::Arc;

use glam::{Mat4, Vec3};
use mako_client_cosmetics::model_cosmetics::{self, Slots};
use mako_protocol::v774::slot::Slot;
use mako_render::v774::{
    ArmourPiece, EntityMeshV774, MobModel, Wearer, cosmetic_texture_at, cosmetic_white_at,
};
use mako_render::{Attach, WornModel};
use mako_world_v774::{Entity, World};

use super::cosmetics::Cosmetics;
use super::{EntitiesV774Client, armour, worn_head};
use crate::v774_game::sheet::Area;
use crate::v774_server_hud::PLAYER;

/// The parts of the player models in the order of `PartKind`, which the cosmetics follow.
const PARTS: [&str; 6] = [
    "head",
    "body",
    "right_arm",
    "left_arm",
    "right_leg",
    "left_leg",
];

/// The armour in the order of [`Attach::armour_slot`], and where the inventory has it.
const PIECES: [ArmourPiece; 4] = [
    ArmourPiece::Feet,
    ArmourPiece::Legs,
    ArmourPiece::Chest,
    ArmourPiece::Head,
];
const ARMOUR_MENU: [usize; 4] = [8, 7, 6, 5];

#[derive(Default)]
pub(super) struct Hats {
    pub(super) own: Option<Arc<str>>,
    slots: Slots,
    white: bool,
    /// What everybody wears in the pictures of the shot tool.
    #[cfg(feature = "dev")]
    pub(super) shown_on_all: Option<Arc<str>>,
}

#[cfg(feature = "dev")]
impl Hats {
    /// `MAKO_SHOT_HAT=test` puts the test hat on all players, `test_moving` one that moves and shines. Anything
    /// else is a folder with the `geometry.json` and `texture.png` of a hat, to look at it on this computer.
    pub(super) fn wear_for_pictures(&mut self) {
        use super::test_hat::{MOVING, hat};
        const NAME: &str = "hat_shown";
        let Some(choice) = std::env::var_os("MAKO_SHOT_HAT") else {
            return;
        };
        let item = match choice.to_str() {
            Some("test") => Ok(hat(NAME, Attach::Head, "")),
            Some("test_moving") => Ok(hat(NAME, Attach::Head, MOVING)),
            _ => read_hat(NAME, std::path::Path::new(&choice)),
        };
        match item {
            Ok(item) => {
                self.shown_on_all = Some(item.item.clone());
                model_cosmetics::apply(vec![item]);
            }
            Err(error) => log::warn!("cannot read the hat in MAKO_SHOT_HAT: {error:#}"),
        }
    }
}

#[cfg(feature = "dev")]
fn read_hat(
    name: &str,
    folder: &std::path::Path,
) -> anyhow::Result<model_cosmetics::ModelItem> {
    let file = |name: &str| std::fs::read(folder.join(name));
    let (geometry, png) = (file("geometry.json")?, file("texture.png")?);
    let (model, image) = model_cosmetics::read_art(name, &geometry, &png, Attach::Head)?;
    Ok(model_cosmetics::ModelItem {
        model: Arc::new(model),
        texture: Arc::new(image),
        ..super::test_hat::hat(name, Attach::Head, "")
    })
}

/// What a player wears that a cosmetic can be in the way of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Gear {
    /// In the order of [`PIECES`].
    armour: [bool; 4],
    /// Something that is no armour is on the head: a block, a skull or any other item.
    crowned: bool,
    wings: bool,
}

impl Gear {
    fn hides(self, worn: &WornModel) -> bool {
        let back = worn.model.attach() == Attach::Back && !worn.over_armour;
        let chest = |slot| slot == 2 && self.wings;
        worn.is_hidden(|slot| self.armour[slot] || chest(slot), self.crowned) || back && self.wings
    }
}

impl Cosmetics {
    /// The item on a player, as far as it can be drawn: known, allowed, and with its texture loaded.
    fn worn(&mut self, uuid: u128, own: bool) -> Option<WornModel> {
        if !self.allowed {
            return None;
        }
        #[cfg(feature = "dev")]
        let shown_on_all = self.hats.shown_on_all.clone();
        #[cfg(not(feature = "dev"))]
        let shown_on_all = None;
        let item = shown_on_all.or_else(|| {
            if own {
                self.hats.own.clone()
            } else {
                model_cosmetics::hat_of(uuid)
            }
        })?;
        self.hats.slots.worn_by(&item, if own { 0 } else { uuid })
    }

    /// Once per frame: puts textures that are missing on the sheet, `write` takes the place of a picture.
    pub fn load_hats(&mut self, write: impl Fn([u32; 2], &mako_assets::Image) -> bool) {
        let first = Area::Hats.start();
        if !self.hats.white {
            let white = mako_assets::Image {
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            };
            self.hats.white = write(cosmetic_white_at(first), &white);
        }
        self.hats
            .slots
            .load(|index, texture| write(cosmetic_texture_at(first, index), texture));
    }

    /// Changes whenever a kept picture of the own player shows an old state of what it wears.
    pub fn own_hat_key(&mut self, uuid: u128) -> Option<(usize, u16, bool, u32)> {
        let worn = self.worn(uuid, true)?;
        Some((
            Arc::as_ptr(&worn.model) as usize,
            worn.texture,
            worn.replaces_helmet,
            worn.phase.to_bits(),
        ))
    }
}

impl EntitiesV774Client {
    /// What an entity of the world shows.
    pub(super) fn hat_on(&mut self, world: &World, entity: &Entity, name: &str) -> Option<HatOn> {
        if name != PLAYER {
            return None;
        }
        let own = self.own_profile.uuid == Some(entity.uuid);
        let stacks = PIECES.map(|piece| entity.equipment.get(&armour::equipment_slot(piece)));
        self.hat_over(world, entity.uuid, own, stacks)
    }

    /// What the own player shows in a screen, in the armour of the inventory.
    pub(super) fn own_hat(&mut self, world: &World, uuid: u128) -> Option<HatOn> {
        let stacks = ARMOUR_MENU.map(|menu| world.inventory.player_slots.get(menu));
        self.hat_over(world, uuid, true, stacks)
    }

    fn hat_over(
        &mut self,
        world: &World,
        uuid: u128,
        own: bool,
        stacks: [Option<&Slot>; 4],
    ) -> Option<HatOn> {
        let worn = self.cosmetics.worn(uuid, own)?;
        let gear = self.gear(world, stacks);
        (!gear.hides(&worn)).then(|| HatOn {
            helmet_off: worn.takes_helmet_off(gear.crowned),
            worn,
        })
    }

    fn gear(&self, world: &World, stacks: [Option<&Slot>; 4]) -> Gear {
        let mut gear = Gear::default();
        for ((stack, piece), worn) in stacks.into_iter().zip(PIECES).zip(&mut gear.armour) {
            let Some((stack, item)) = stack
                .filter(|stack| !stack.is_empty())
                .and_then(|stack| Some((stack, world.item_name(stack.item_id)?)))
            else {
                continue;
            };
            let skull = piece == ArmourPiece::Head && worn_head::HeadKind::of_item(item).is_some();
            match armour::asset_of(item, stack, piece) {
                Some(_) if skull => gear.crowned = true,
                // An asset that no pack has shows nothing.
                Some(armour::Asset::Custom(id)) => {
                    *worn = !self.custom_armour.layers(id, piece).is_empty();
                }
                Some(armour::Asset::Material(_)) => *worn = true,
                None => gear.crowned |= piece == ArmourPiece::Head,
            }
            gear.wings |= piece == ArmourPiece::Chest && armour::wears_wings(Some(item), stack);
        }
        gear
    }

    /// Draws it on the player whose part matrices were just made. `scene` takes them to where they are
    /// drawn.
    pub(super) fn draw_hat(
        &mut self,
        hat: &HatOn,
        model: &MobModel,
        scene: Mat4,
        brightness: f32,
        eye: Vec3,
        mesh: &mut EntityMeshV774,
    ) {
        let mats = &self.part_mats.0;
        let parts = PARTS.map(|name| {
            model.part_index(name).map_or(Mat4::IDENTITY, |part| {
                let joint = Vec3::from(model.parts[part].pivot) / 16.0;
                scene * mats[part] * Mat4::from_translation(-joint)
            })
        });
        let wearer = Wearer {
            parts,
            brightness,
            eye,
        };
        mesh.push_cosmetic(
            &hat.worn,
            &wearer,
            Area::Hats.start(),
            &mut self.armour_quads,
        );
    }
}

/// A cosmetic that is drawn now.
pub(super) struct HatOn {
    worn: WornModel,
    helmet_off: bool,
}

/// Whether `hat` takes this piece of armour off.
pub(super) fn off(piece: ArmourPiece, hat: &Option<HatOn>) -> bool {
    piece == ArmourPiece::Head && hat.as_ref().is_some_and(|hat| hat.helmet_off)
}
