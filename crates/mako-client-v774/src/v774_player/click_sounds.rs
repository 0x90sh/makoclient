//! Queues what the own player's clicks sound like, see `v774_click_sounds`.

use mako_physics_v774::{lit_fire, raycast_source};
use mako_protocol::v774::slot::PotionContents;

use super::*;
use crate::v774_click_sounds::{self, Place};
pub(super) use crate::v774_click_sounds::{ClickSound, ItemSounds, default_sounds};

const MIDDLE: f64 = 0.5;
const GOAT_SCREAMS_INDEX: u8 = 17;

fn middle(at: [i32; 3]) -> [f64; 3] {
    at.map(|v| f64::from(v) + MIDDLE)
}

fn beside(hit: &BlockHit) -> [i32; 3] {
    let (dx, dy, dz) = hit.face.offset();
    let [x, y, z] = hit.pos;
    [x + dx, y + dy, z + dz]
}

/// A bucket or a bottle that takes a liquid.
pub(super) struct Filling {
    pub(super) sound: ClickSound,
    pub(super) full: Slot,
    /// The block that is left where the liquid was.
    pub(super) left: Option<PlacedCell>,
}

impl LocalPlayer {
    pub fn drain_click_sounds(&mut self) -> std::vec::Drain<'_, ClickSound> {
        self.click_sounds.drain(..)
    }

    pub(super) fn hand(&self, offhand: bool) -> &Slot {
        if offhand { &self.offhand } else { &self.held }
    }

    /// The name of the item in a hand and the sounds its kind names.
    fn heard_item<'a>(
        &'a self,
        lookups: &'a RegistryLookups,
        offhand: bool,
    ) -> Option<(&'a str, ItemSounds)> {
        let slot = self.hand(offhand);
        if slot.is_empty() {
            return None;
        }
        let name = self.dig_data.item_name(slot.item_id, lookups)?;
        let sounds = self.dig_data.sounds.get(name).cloned();
        Some((name, sounds.unwrap_or_default()))
    }

    /// The block or the held item took the click on `hit` with a swing, and nothing was placed.
    pub(super) fn sound_on_block(
        &mut self,
        world: &impl CollisionWorld,
        hit: &BlockHit,
        offhand: bool,
        bypass_actions: bool,
    ) {
        let Some(view) = world.dig_world() else {
            return;
        };
        let Some(state) = self.block_now(&view, hit.pos) else {
            return;
        };
        let Some(block) = view.registry.short_name(state) else {
            return;
        };
        let item = self
            .heard_item(&view.world.registries, offhand)
            .map(|(name, _)| name.strip_prefix("minecraft:").unwrap_or(name));
        let reacts = !bypass_actions && click(view.registry, state, Some("stick")).is_some();
        let property = |key: &str| view.registry.property(state, key);
        let Some(sound) = v774_click_sounds::on_block(block, property, item, reacts) else {
            return;
        };
        let at = match sound.place {
            Place::Block => middle(hit.pos),
            Place::Beside => middle(beside(hit)),
            Place::Player => self.player.position,
        };
        self.click_sounds.push(ClickSound {
            event: v774_click_sounds::Event::Named(sound.event),
            category: mako_audio::Category::Block,
            manner: sound.manner,
            at,
        });
    }

    /// The fire that flint and steel or a fire charge lights beside the block at `hit`, if that
    /// block has no answer of its own, and whether it uses the item up.
    pub(super) fn lighting(
        &self,
        world: &impl CollisionWorld,
        hit: &BlockHit,
        offhand: bool,
        bypass_actions: bool,
    ) -> Option<(PlacedCell, bool)> {
        let view = world.dig_world()?;
        let (item, _) = self.heard_item(&view.world.registries, offhand)?;
        if !v774_item_use::lights_fire(item) {
            return None;
        }
        let clicked = self.block_now(&view, hit.pos)?;
        if !bypass_actions && click(view.registry, clicked, Some("stick")).is_some() {
            return None;
        }
        let at = beside(hit);
        let fire = lit_fire(view.registry, |at| self.block_now(&view, at), at)?;
        Some(((fire, at), item == "minecraft:fire_charge"))
    }

    /// A mob took the click.
    pub(super) fn sound_on_entity(
        &mut self,
        world: &impl CollisionWorld,
        target: i32,
        kind: EntityUse,
        offhand: bool,
    ) {
        let Some(view) = world.dig_world() else {
            return;
        };
        let lookups = &view.world.registries;
        let Some((mob, entity)) = view
            .world
            .entities
            .get(target)
            .and_then(|entity| Some((lookups.entity_type_name(entity.kind)?, entity)))
        else {
            return;
        };
        let item = self.heard_item(lookups, offhand).map(|(name, _)| name);
        let screams = matches!(
            entity.metadata.get(&GOAT_SCREAMS_INDEX),
            Some(EntityDataValue::Boolean(true))
        );
        let sound = v774_click_sounds::on_entity(mob, screams, kind, item);
        if let Some((event, category, manner, by_player)) = sound {
            let at = if by_player {
                self.player.position
            } else {
                self.place_of(entity)
            };
            self.click_sounds.push(ClickSound {
                event: event.into(),
                category,
                manner,
                at,
            });
        }
    }

    /// A full bucket is emptied at `hit`: into a block that takes water, or else beside it. In the
    /// Nether water is gone with a hiss, which is not one of these sounds.
    pub(super) fn sound_of_pouring(
        &mut self,
        world: &impl CollisionWorld,
        hit: &BlockHit,
        offhand: bool,
    ) {
        let Some(view) = world.dig_world() else {
            return;
        };
        let Some((name, _)) = self.heard_item(&view.world.registries, offhand) else {
            return;
        };
        let water = !name.ends_with("lava_bucket");
        if water && self.player.ultrawarm {
            return;
        }
        let takes_water = |at: [i32; 3]| {
            water
                && self.block_now(&view, at).is_some_and(|state| {
                    view.registry.property(state, "waterlogged") == Some("false")
                })
        };
        let cell = beside(hit);
        let at = if takes_water(hit.pos) {
            hit.pos
        } else if takes_water(cell)
            || self
                .block_now(&view, cell)
                .is_some_and(|state| view.registry.is_replaceable(state))
        {
            cell
        } else {
            return;
        };
        let sound = v774_click_sounds::emptied(name, at);
        self.click_sounds.extend(sound);
    }

    /// Use Item with an empty bucket or bottle: what the liquid under the crosshair makes of it, and
    /// what it leaves of the block. Adventure Mode keeps a bucket without permission from it, but no
    /// bottle (`fill_adventure`, `bottle_adventure`).
    pub(super) fn filling(&self, world: &impl CollisionWorld, offhand: bool) -> Option<Filling> {
        let view = world.dig_world()?;
        let lookups = &view.world.registries;
        let (name, _) = self.heard_item(lookups, offhand)?;
        let bottle = match name {
            "minecraft:bucket" => false,
            "minecraft:glass_bottle" => true,
            _ => return None,
        };
        let hit = raycast_source(
            world,
            view.registry,
            |at| self.block_now(&view, at),
            self.eye_array(),
            view_vector(self.player.yaw, self.player.pitch),
            self.player.attributes.block_interaction_range,
            &mut self.raycast_scratch.borrow_mut(),
        )
        .filter(|hit| bottle || self.may_use_on(world, self.hand(offhand), hit.pos))?;
        let state = self.block_now(&view, hit.pos)?;
        let wet = view.registry.property(state, "waterlogged") == Some("true");
        let block = view.registry.short_name(state)?;
        let (full, sound) = v774_click_sounds::filled(name, block, wet, self.player.position)?;
        let mut full = self.dig_data.stack_of(full, 1, lookups)?;
        if bottle && let Some(water) = lookups.id("minecraft:potion", "minecraft:water") {
            full.added
                .push(DataComponent::PotionContents(Box::new(PotionContents {
                    potion_id: i32::try_from(water).ok(),
                    custom_color: None,
                    custom_effects: Vec::new(),
                    custom_name: None,
                })));
        }
        let left = if bottle {
            None
        } else if wet {
            view.registry.with_property(state, "waterlogged", "false")
        } else {
            Some(mako_world_v774::AIR)
        };
        Some(Filling {
            sound,
            full,
            left: left.map(|state| (state, hit.pos)),
        })
    }

    /// The held item starts to be used: a spyglass, a horn, a spear.
    pub(super) fn sound_of_start(&mut self, world: &impl CollisionWorld, offhand: bool) {
        let sound = world.dig_world().and_then(|view| {
            let lookups = &view.world.registries;
            let (name, sounds) = self.heard_item(lookups, offhand)?;
            v774_click_sounds::started(
                self.hand(offhand),
                name,
                &sounds,
                lookups,
                self.player.position,
            )
        });
        self.click_sounds.extend(sound);
    }

    pub(super) fn sound_of_stab(&mut self, world: &impl CollisionWorld) {
        let sound = world.dig_world().and_then(|view| {
            let (_, sounds) = self.heard_item(&view.world.registries, false)?;
            v774_click_sounds::stabbed(&self.held, &sounds, self.player.position)
        });
        self.click_sounds.extend(sound);
    }

    pub(super) fn sound_of_brush(&mut self, world: &impl CollisionWorld, at: [i32; 3]) {
        let sound = world.dig_world().and_then(|view| {
            let state = view.world.block(at[0], at[1], at[2])?;
            Some(v774_click_sounds::brushed(
                view.registry.short_name(state)?,
                at,
            ))
        });
        self.click_sounds.extend(sound);
    }

    /// A bite or sip, when the item has a sound of its own for it.
    pub(super) fn sound_of_bite(&mut self, world: &impl CollisionWorld, drink: bool) -> bool {
        let offhand = self.using_offhand;
        let sound = world.dig_world().and_then(|view| {
            let (_, sounds) = self.heard_item(&view.world.registries, offhand)?;
            v774_click_sounds::consume(self.hand(offhand), &sounds, drink, self.player.position)
        });
        let own = sound.is_some();
        self.click_sounds.extend(sound);
        own
    }
}
