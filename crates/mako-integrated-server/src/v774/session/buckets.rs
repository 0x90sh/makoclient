//! Buckets, glass bottles, lily pads and frogspawn: the server looks for the liquid itself, from the
//! eyes of the player (`1.21.11-buckets`, runs 53168905284 and 53171626725).

use std::cell::RefCell;
use std::collections::HashSet;

use mako_physics_v774::{
    Aabb, BlockHit, BlockPhysics, CollisionWorld, Direction, Pose, Spot, breaks_in_liquid,
    classify_block, floats, holds_water, push_block_boxes, push_outline, raycast_pick_block,
    raycast_source, raycast_still_water, view_vector,
};
use mako_protocol::v774::entities::serverbound::UseItem;
use mako_protocol::v774::hud::clientbound as hud_cb;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::slot::{DataComponent, PotionContents, Slot};
use mako_world_v774::{AIR, BlockRegistry, BlockState};

use super::{
    AcknowledgeBlockChange, LEVEL_EVENT_BLOCK_BREAK, Output, PlayerMode, SOUND_CATEGORY_PLAYERS,
    Session, SessionError,
};
use crate::v774::doubled;
use crate::v774::mobs::named_sound_payload;
use crate::v774::world::ServerWorld;

const REACH: f64 = 4.5;
const CREATIVE_REACH: f64 = 5.0;
const SOUND_CATEGORY_NEUTRAL: i32 = 6;
/// The number of water among the potions, as the packets of the real server name it.
const WATER_POTION: i32 = 0;
const PLACED_PITCH: f32 = 0.8;
const BUCKET: &str = "minecraft:bucket";
const POWDER_SNOW_BUCKET: &str = "minecraft:powder_snow_bucket";

/// The chunks a player has, as the crosshair sees them.
struct Sight<'a> {
    world: RefCell<&'a mut ServerWorld>,
    blocks: &'a BlockRegistry,
    loaded: &'a HashSet<(i32, i32)>,
}

impl Sight<'_> {
    fn state(&self, [x, y, z]: [i32; 3]) -> Option<BlockState> {
        // Asking for any other block would make its chunk.
        self.is_loaded(x >> 4, z >> 4)
            .then(|| self.world.borrow_mut().block(x, y, z))
            .flatten()
    }
}

impl CollisionWorld for Sight<'_> {
    fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
        self.state([x, y, z]).map_or(BlockPhysics::AIR, |state| {
            classify_block(self.blocks, state)
        })
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        push_block_boxes(self.block_physics(x, y, z), x, y, z, out);
    }

    fn pick_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if let Some(state) = self.state([x, y, z]) {
            push_outline(self.blocks, state, [x, y, z], out);
        }
    }

    fn is_loaded(&self, chunk_x: i32, chunk_z: i32) -> bool {
        self.loaded.contains(&(chunk_x, chunk_z))
    }

    fn block_name(&self, x: i32, y: i32, z: i32) -> Option<&str> {
        self.blocks.short_name(self.state([x, y, z])?)
    }
}

/// The eyes of a player and where they look.
#[derive(Clone, Copy)]
struct Look {
    eyes: [f64; 3],
    ahead: [f64; 3],
    reach: f64,
}

fn place([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

impl Session {
    /// Use Item with something that is filled, poured out or laid on water. Returns whether the
    /// item is one of these.
    pub(super) fn use_on_liquid(
        &mut self,
        used: &UseItem,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        let Some(name) = self.hand_item_name(used.hand) else {
            return Ok(false);
        };
        let item = name.strip_prefix("minecraft:").unwrap_or(&name);
        let empty = matches!(item, "bucket" | "glass_bottle");
        let full = item.ends_with("_bucket") && item != "milk_bucket";
        if !empty && !full && !floats(item) {
            return Ok(false);
        }
        let told = out.own.len();
        let changed = if !used.yaw.is_finite() || !used.pitch.is_finite() {
            None
        } else {
            let look = self.look(used);
            match item {
                "bucket" => self.fill_bucket(used.hand, look, world, out)?,
                "glass_bottle" => self.fill_bottle(used.hand, look, world, out)?,
                "water_bucket" | "lava_bucket" => {
                    let lava = item == "lava_bucket";
                    self.pour(used.hand, lava, look, world, out)?
                }
                // There is no animal yet that could come out of the others: they stay as they are.
                _ if floats(item) => self.lay(used.hand, item, look, world, out)?,
                _ => None,
            }
        };
        if let Some(at) = changed {
            // The whole inventory instead of single slots.
            out.own.truncate(told);
            self.send_inventory(out)?;
            self.resend_block(at, world, out)?;
        } else if !empty {
            // The client has used it up already.
            self.send_slot_updates(&[self.hand_menu_slot(used.hand)], out)?;
        }
        out.send(&AcknowledgeBlockChange {
            sequence: used.sequence,
        })?;
        Ok(true)
    }

    fn look(&self, used: &UseItem) -> Look {
        let [x, y, z] = self.position;
        let eyes = self.pose_of_click().dimensions().eye_height;
        Look {
            eyes: [x, y + f64::from(eyes), z],
            ahead: view_vector(used.yaw, used.pitch),
            reach: if self.mode == PlayerMode::Creative {
                CREATIVE_REACH
            } else {
                REACH
            },
        }
    }

    fn source_in_sight(&self, look: Look, world: &mut ServerWorld) -> Option<BlockHit> {
        let blocks = &self.config.blocks;
        let sight = Sight {
            world: RefCell::new(world),
            blocks,
            loaded: &self.loaded,
        };
        raycast_source(
            &sight,
            blocks,
            |at| sight.state(at),
            look.eyes,
            look.ahead,
            look.reach,
            &mut Vec::new(),
        )
    }

    fn fill_bucket(
        &mut self,
        hand: i32,
        look: Look,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<Option<BlockPos>, SessionError> {
        if self.mode == PlayerMode::Adventure {
            return Ok(None);
        }
        let Some(hit) = self.source_in_sight(look, world) else {
            return Ok(None);
        };
        let at = place(hit.pos);
        let Some(state) = world.block(at.x, at.y, at.z) else {
            return Ok(None);
        };
        let blocks = &self.config.blocks;
        let is = |key: &str, value: &str| blocks.property(state, key) == Some(value);
        let dry = is("waterlogged", "true")
            .then(|| blocks.with_property(state, "waterlogged", "false"))
            .flatten();
        let (left, full, sound) = match (blocks.short_name(state), dry) {
            (_, Some(dry)) => (dry, "minecraft:water_bucket", "item.bucket.fill"),
            (Some("water"), _) if is("level", "0") => {
                (AIR, "minecraft:water_bucket", "item.bucket.fill")
            }
            (Some("bubble_column"), _) => (AIR, "minecraft:water_bucket", "item.bucket.fill"),
            (Some("lava"), _) if is("level", "0") => {
                (AIR, "minecraft:lava_bucket", "item.bucket.fill_lava")
            }
            (Some("powder_snow"), _) => (AIR, POWDER_SNOW_BUCKET, "item.bucket.fill_powder_snow"),
            _ => return Ok(None),
        };
        let Some(full) = self.stack_named(full, 1) else {
            return Ok(None);
        };
        self.change_block(at, left, world, out)?;
        if sound == "item.bucket.fill_powder_snow" {
            self.show_broken(at, state, out)?;
        }
        self.take_full(hand, full, (sound, SOUND_CATEGORY_PLAYERS), out)?;
        Ok(Some(at))
    }

    fn fill_bottle(
        &mut self,
        hand: i32,
        look: Look,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<Option<BlockPos>, SessionError> {
        let Some(hit) = self.source_in_sight(look, world) else {
            return Ok(None);
        };
        let at = place(hit.pos);
        let Some(state) = world.block(at.x, at.y, at.z) else {
            return Ok(None);
        };
        if !mako_physics_v774::is_full_of_water(&self.config.blocks, state) {
            return Ok(None);
        }
        let Some(mut full) = self.stack_named("minecraft:potion", 1) else {
            return Ok(None);
        };
        full.added
            .push(DataComponent::PotionContents(Box::new(PotionContents {
                potion_id: Some(WATER_POTION),
                custom_color: None,
                custom_effects: Vec::new(),
                custom_name: None,
            })));
        let sound = ("item.bottle.fill", SOUND_CATEGORY_NEUTRAL);
        self.take_full(hand, full, sound, out)?;
        Ok(Some(at))
    }

    /// The container in the hand is full. What finds no room is thrown.
    fn take_full(
        &mut self,
        hand: i32,
        full: Slot,
        (sound, category): (&str, i32),
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let seed = self.rng.seed();
        out.others.extend(named_sound_payload(
            sound,
            category,
            self.position,
            1.0,
            1.0,
            seed,
        ));
        if let Some(rest) = self.fill_held_with(hand, full, out)? {
            self.throw(rest, out);
        }
        Ok(())
    }

    fn pour(
        &mut self,
        hand: i32,
        lava: bool,
        look: Look,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<Option<BlockPos>, SessionError> {
        if self.mode == PlayerMode::Adventure {
            return Ok(None);
        }
        let blocks = self.config.blocks.clone();
        let sight = Sight {
            world: RefCell::new(&mut *world),
            blocks: &blocks,
            loaded: &self.loaded,
        };
        let hit = raycast_pick_block(&sight, look.eyes, look.ahead, look.reach);
        let Some(hit) = hit else {
            return Ok(None);
        };
        let takes_water = |at: [i32; 3]| {
            let state = sight.state(at);
            !lava && state.is_some_and(|state| holds_water(&blocks, state))
        };
        let cell = if !self.sneaking && takes_water(hit.pos) {
            hit.pos
        } else {
            let (dx, dy, dz) = hit.face.offset();
            [hit.pos[0] + dx, hit.pos[1] + dy, hit.pos[2] + dz]
        };
        let Some(state) = sight.state(cell) else {
            return Ok(None);
        };
        let wet = takes_water(cell);
        let (liquid, sound) = if lava {
            ("minecraft:lava", "item.bucket.empty_lava")
        } else {
            ("minecraft:water", "item.bucket.empty")
        };
        let Some(source) = blocks.default_state(liquid) else {
            return Ok(None);
        };
        let gives_way = blocks.is_air(state)
            || matches!(
                blocks.short_name(state),
                Some("water" | "lava" | "bubble_column" | "fire" | "soul_fire")
            );
        let at = place(cell);
        if !wet && !gives_way && !breaks_in_liquid(&blocks, state) {
            return Ok(None);
        }
        if !lava && world.dries_up() {
            let pitch = 2.6 + self.rng.triangle(0.8) as f32;
            out.others
                .extend(self.block_sound("block.fire.extinguish", at, 0.5, pitch));
        } else {
            if wet {
                self.soak(at, state, world, out)?;
            } else {
                if !gives_way {
                    self.wash_away(at, state, world, out)?;
                }
                if state != source {
                    self.change_block(at, source, world, out)?;
                }
            }
            out.others.extend(self.block_sound(sound, at, 1.0, 1.0));
        }
        self.leave_bucket(hand, out)?;
        Ok(Some(at))
    }

    /// Water goes into a block that stays. A campfire goes out.
    fn soak(
        &mut self,
        at: BlockPos,
        state: BlockState,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let blocks = &self.config.blocks;
        // Kelp and seagrass are always full of water.
        let Some(mut soaked) = blocks.with_property(state, "waterlogged", "true") else {
            return Ok(());
        };
        let doused = blocks
            .short_name(state)
            .is_some_and(|name| name.ends_with("campfire"))
            && blocks.property(state, "lit") == Some("true");
        if doused {
            soaked = blocks
                .with_property(soaked, "lit", "false")
                .unwrap_or(soaked);
            out.broadcast
                .extend(self.block_sound("entity.generic.extinguish_fire", at, 1.0, 1.0));
        }
        if soaked != state {
            self.change_block(at, soaked, world, out)?;
        }
        Ok(())
    }

    /// A liquid takes a block away, which drops what it drops without a tool.
    fn wash_away(
        &mut self,
        at: BlockPos,
        state: BlockState,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        if let Some(other) = doubled::other_half(&self.config.blocks, world, at, state) {
            self.change_block(other, AIR, world, out)?;
        }
        self.show_broken(at, state, out)?;
        self.drop_block_items(state, at, out);
        Ok(())
    }

    fn show_broken(
        &self,
        at: BlockPos,
        state: BlockState,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        out.send_all(&hud_cb::LevelEvent {
            event: LEVEL_EVENT_BLOCK_BREAK,
            location: at,
            data: state as i32,
            global: false,
        })
    }

    /// A full bucket is empty now; in Creative Mode it stays full.
    fn leave_bucket(&mut self, hand: i32, out: &mut Output) -> Result<(), SessionError> {
        if self.mode.mortal()
            && let Some(bucket) = self.stack_named(BUCKET, 1)
            && let Some(rest) = self.fill_held_with(hand, bucket, out)?
        {
            self.throw(rest, out);
        }
        Ok(())
    }

    /// A lily pad or frogspawn goes on top of the water the player looks at.
    fn lay(
        &mut self,
        hand: i32,
        item: &str,
        look: Look,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<Option<BlockPos>, SessionError> {
        let blocks = self.config.blocks.clone();
        let Some(pad) = blocks.default_state(&format!("minecraft:{item}")) else {
            return Ok(None);
        };
        let sight = Sight {
            world: RefCell::new(&mut *world),
            blocks: &blocks,
            loaded: &self.loaded,
        };
        let hit = raycast_still_water(
            &sight,
            &blocks,
            |at| sight.state(at),
            look.eyes,
            look.ahead,
            look.reach,
            &mut Vec::new(),
        );
        let Some(hit) = hit else {
            return Ok(None);
        };
        let cell = [hit.pos[0], hit.pos[1] + 1, hit.pos[2]];
        let free = sight
            .state(cell)
            .is_some_and(|state| blocks.can_replace(state, pad));
        let stands = Spot {
            registry: &blocks,
            tags: None,
            block_at: |x, y, z| sight.state([x, y, z]),
            at: cell,
            light: 0..=15,
            face: Direction::Up,
        }
        .holds(pad);
        let mut boxes = Vec::new();
        let [x, y, z] = cell;
        push_block_boxes(classify_block(&blocks, pad), x, y, z, &mut boxes);
        let [feet_x, feet_y, feet_z] = self.position;
        let body = self.pose_of_click().aabb_at(feet_x, feet_y, feet_z);
        if !free || !stands || boxes.iter().any(|part| part.intersects(&body)) {
            return Ok(None);
        }
        let at = place(cell);
        self.change_block(at, pad, world, out)?;
        let sound = format!("block.{item}.place");
        out.others
            .extend(self.block_sound(&sound, at, 1.0, PLACED_PITCH));
        self.spend_held(hand, out)?;
        Ok(Some(at))
    }

    pub(super) fn holds_powder_snow(&self, hand: i32) -> bool {
        self.hand_item_name(hand).as_deref() == Some(POWDER_SNOW_BUCKET)
    }

    /// A lily pad or frogspawn, which a click on a block does not place.
    pub(super) fn holds_a_pad(&self, hand: i32) -> bool {
        self.hand_item_name(hand).is_some_and(|name| floats(&name))
    }

    /// Uses up what was placed at `at`. Powder snow leaves its bucket.
    pub(super) fn consume_placed(
        &mut self,
        hand: i32,
        at: BlockPos,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        if !self.holds_powder_snow(hand) {
            return self.consume_held(hand, out);
        }
        let sound = "item.bucket.empty_powder_snow";
        out.others
            .extend(self.block_sound(sound, at, 1.0, PLACED_PITCH));
        self.leave_bucket(hand, out)
    }

    /// The pose the eyes of a click are in: who begins to sneak does it with the packet, not with
    /// the next tick.
    fn pose_of_click(&self) -> Pose {
        match self.pose() {
            Pose::Standing if self.sneaking && !self.flying() => Pose::Crouching,
            pose => pose,
        }
    }
}
