//! Blocks that answer a use click by themselves, as on the real server (`1.21.11-block-answers`, runs
//! 53168905284 and 53171626725). Doors and levers are in `use_blocks`, windows in `windows`.

use mako_physics_v774::{BlockClick, Direction, click, click_changes, faces_front, front_only};
use mako_protocol::v774::entities::serverbound::UseItemOn;
use mako_protocol::v774::hud::clientbound as hud_cb;
use mako_protocol::v774::play::BlockPos;
use mako_world_v774::{BlockState, placed_block_name};

use super::{MAIN_HAND, Output, PlayerMode, Session, SessionError};
use crate::v774::mob_sounds::SOUND_CATEGORY_BLOCKS;
use crate::v774::mobs::named_sound_payload;
use crate::v774::vitals::MAX_FOOD;
use crate::v774::world::ServerWorld;

const SOUND_CATEGORY_RECORDS: i32 = 2;
const HIGHEST_NOTE: i32 = 24;
const NOTE_VOLUME: f32 = 3.0;
const BELL_VOLUME: f32 = 2.0;
const EVENT_BELL_RINGS: u8 = 1;
/// The part of a bell that can be struck ends here.
const BELL_TOP: f32 = 0.8125;
const PICK_SPREAD: f64 = 0.2;
const COMPARATOR_VOLUME: f32 = 0.3;
const SUBTRACT_PITCH: f32 = 0.55;
const COMPARE_PITCH: f32 = 0.5;
const HONEYCOMBS: i32 = 3;
/// Instruments of the heads on top of a note block.
const HEADS: [&str; 6] = [
    "zombie",
    "skeleton",
    "creeper",
    "dragon",
    "wither_skeleton",
    "piglin",
];

fn is_head(item: &str) -> bool {
    item.ends_with("_head") || item.ends_with("_skull")
}

impl Session {
    /// A use click on a block that has an answer of its own. Returns whether it took the click.
    pub(super) fn answer(
        &mut self,
        action: &UseItemOn,
        state: BlockState,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        let blocks = self.config.blocks.clone();
        let name = blocks.short_name(state).unwrap_or_default();
        if matches!(name, "beehive" | "bee_nest") {
            return self.harvest_hive(action, state, world, out);
        }
        if action.hand != MAIN_HAND {
            return Ok(false);
        }
        let pos = action.location;
        let item = self.hand_item_name(MAIN_HAND);
        match name {
            "repeater" | "comparator" | "redstone_wire" | "daylight_detector"
                if self.mode == PlayerMode::Adventure && !mako_physics_v774::rv::on(1) =>
            {
                Ok(false)
            }
            "repeater" | "comparator" | "redstone_wire" => {
                let how = BlockClick {
                    item: item.as_deref(),
                    yaw: self.yaw,
                    height: f64::from(action.cursor[1]),
                    hungry: self.is_hungry(),
                    item_only: false,
                };
                let at = [pos.x, pos.y, pos.z];
                let changes = click_changes(&blocks, |[x, y, z]| world.block(x, y, z), at, how);
                let Some(&(changed, _)) = changes.cells.first() else {
                    return Ok(false);
                };
                self.change_block(pos, changed, world, out)?;
                if name == "comparator" {
                    let pitch = if blocks.property(changed, "mode") == Some("subtract") {
                        SUBTRACT_PITCH
                    } else {
                        COMPARE_PITCH
                    };
                    let event = "block.comparator.click";
                    let sound = self.block_sound(event, pos, COMPARATOR_VOLUME, pitch);
                    let to = if mako_physics_v774::rv::on(28) {
                        &mut out.broadcast
                    } else {
                        &mut out.others
                    };
                    to.extend(sound);
                }
                Ok(true)
            }
            "daylight_detector" => {
                let inverted = blocks.property(state, "inverted") == Some("true");
                let turned = if inverted { "false" } else { "true" };
                if let Some(changed) = blocks.with_property(state, "inverted", turned) {
                    self.change_block(pos, changed, world, out)?;
                }
                Ok(true)
            }
            "note_block" => {
                let on_top = action.direction == Direction::Up.id();
                if (on_top || mako_physics_v774::rv::on(2)) && item.as_deref().is_some_and(is_head)
                {
                    return Ok(false);
                }
                let note = self.note_of(state).unwrap_or(0);
                let next = if note >= HIGHEST_NOTE { 0 } else { note + 1 };
                if let Some(changed) = blocks.with_property(state, "note", &next.to_string()) {
                    self.change_block(pos, changed, world, out)?;
                    self.play_note(pos, changed, world, out)?;
                }
                Ok(true)
            }
            "bell" => self.ring(action, state, out),
            "sweet_berry_bush" => {
                let age = blocks.property(state, "age");
                let stacks = match age {
                    Some("2") => 1,
                    Some("3") => 2,
                    _ => return Ok(false),
                };
                if let Some(picked) = blocks.with_property(state, "age", "1") {
                    self.change_block(pos, picked, world, out)?;
                    self.pick("sweet_berry_bush", pos, out);
                    for more in 1..=stacks {
                        // The last stack has one or two, the one before it one.
                        let count = 1 + i32::from(
                            (more == stacks || mako_physics_v774::rv::on(27))
                                && self.rng.unit() < 0.5,
                        );
                        self.drop_named("minecraft:sweet_berries", count, pos, out);
                    }
                }
                Ok(true)
            }
            "cave_vines" | "cave_vines_plant"
                if blocks.property(state, "berries") == Some("true") =>
            {
                if let Some(picked) = blocks.with_property(state, "berries", "false") {
                    self.change_block(pos, picked, world, out)?;
                    self.pick("cave_vines", pos, out);
                    self.drop_named("minecraft:glow_berries", 1, pos, out);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Whether the block takes the click away from what is in the main hand, as the client thinks
    /// too. What it does then may still be missing.
    pub(super) fn takes_click(&self, state: BlockState, face: Direction) -> bool {
        let blocks = &self.config.blocks;
        let Some(name) = blocks.short_name(state) else {
            return false;
        };
        let item = self.hand_item_name(MAIN_HAND);
        let item = item.as_deref();
        match name {
            // `answer` has said what these do.
            "bell" | "note_block" | "redstone_wire" => return false,
            // The client's table was made by a hungry player.
            "cake" | "candle_cake" => {
                return mako_physics_v774::rv::on(20)
                    || self.is_hungry()
                    || self.adds_candle(state, item);
            }
            name if name.ends_with("_candle_cake") => return self.is_hungry(),
            _ => {}
        }
        let reacts = click(blocks, state, Some("stick")).is_some()
            && (mako_physics_v774::rv::on(14) || faces_front(blocks, state, face));
        let own_kind = item.is_some_and(|item| {
            blocks
                .default_state(placed_block_name(item))
                .is_some_and(|placed| blocks.block_name(placed) == blocks.block_name(state))
        });
        (reacts || !((own_kind && !mako_physics_v774::rv::on(15)) || front_only(blocks, state)))
            && click(blocks, state, item).is_some()
    }

    fn adds_candle(&self, cake: BlockState, item: Option<&str>) -> bool {
        self.config.blocks.property(cake, "bites") == Some("0")
            && item.is_some_and(|item| item.ends_with("candle"))
    }

    fn is_hungry(&self) -> bool {
        self.mode == PlayerMode::Creative || self.vitals.food < MAX_FOOD
    }

    fn note_of(&self, state: BlockState) -> Option<i32> {
        self.config.blocks.property(state, "note")?.parse().ok()
    }

    /// Who begins to dig a note block hears its note.
    pub(super) fn strike_note_block(
        &mut self,
        pos: BlockPos,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        match world.block(pos.x, pos.y, pos.z) {
            Some(state) if self.config.blocks.short_name(state) == Some("note_block") => {
                self.play_note(pos, state, world, out)
            }
            _ => Ok(()),
        }
    }

    fn play_note(
        &mut self,
        pos: BlockPos,
        state: BlockState,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let blocks = self.config.blocks.clone();
        let (Some(instrument), Some(note)) =
            (blocks.property(state, "instrument"), self.note_of(state))
        else {
            return Ok(());
        };
        let (sound, pitch) = if instrument == "custom_head" {
            return Ok(());
        } else if HEADS.contains(&instrument) {
            let mob = if instrument == "dragon" {
                "ender_dragon"
            } else {
                instrument
            };
            (format!("block.note_block.imitate.{mob}"), 1.0)
        } else {
            let above = world.block(pos.x, pos.y + 1, pos.z);
            if !mako_physics_v774::rv::on(26) && !above.is_some_and(|above| blocks.is_air(above)) {
                return Ok(());
            }
            let pitch = 2f64.powf(f64::from(note - 12) / 12.0) as f32;
            (format!("block.note_block.{instrument}"), pitch)
        };
        let middle = [pos.x, pos.y, pos.z].map(|v| f64::from(v) + 0.5);
        let seed = self.rng.seed();
        out.broadcast.extend(named_sound_payload(
            &sound,
            SOUND_CATEGORY_RECORDS,
            middle,
            NOTE_VOLUME,
            pitch,
            seed,
        ));
        self.send_block_event(pos, state, 0, 0, out)
    }

    fn send_block_event(
        &self,
        location: BlockPos,
        state: BlockState,
        b0: u8,
        b1: u8,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        out.send_all(&hud_cb::BlockEvent {
            location,
            b0,
            b1,
            block_id: if mako_physics_v774::rv::on(6) {
                0
            } else {
                self.config.blocks.block_protocol_id(state).unwrap_or(0)
            },
        })
    }

    fn ring(
        &mut self,
        action: &UseItemOn,
        state: BlockState,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        let blocks = &self.config.blocks;
        let along_z = match Direction::from_id(action.direction) {
            Some(Direction::North | Direction::South) => true,
            Some(Direction::West | Direction::East) => false,
            _ => return Ok(false),
        };
        let faces_z = matches!(blocks.property(state, "facing"), Some("north" | "south"));
        let rings = match blocks.property(state, "attachment") {
            Some("floor") => along_z == faces_z,
            Some("double_wall") if mako_physics_v774::rv::on(4) => along_z == faces_z,
            Some("single_wall" | "double_wall") => along_z != faces_z,
            _ => true,
        };
        if !rings
            || (action.cursor[1] >= BELL_TOP && !mako_physics_v774::rv::on(3))
            || action.cursor[1] > BELL_TOP
        {
            return Ok(false);
        }
        let pos = action.location;
        out.broadcast
            .extend(self.block_sound("block.bell.use", pos, BELL_VOLUME, 1.0));
        let face = action.direction as u8;
        self.send_block_event(pos, state, EVENT_BELL_RINGS, face, out)?;
        Ok(true)
    }

    fn pick(&mut self, plant: &str, pos: BlockPos, out: &mut Output) {
        let pitch = 1.0 + self.rng.spread(PICK_SPREAD) as f32;
        let sound = format!("block.{plant}.pick_berries");
        out.broadcast
            .extend(self.block_sound(&sound, pos, 1.0, pitch));
    }

    fn drop_named(&mut self, item: &str, count: i32, pos: BlockPos, out: &mut Output) {
        if let Some(stack) = self.stack_named(item, count) {
            self.drop_at(stack, pos, out);
        }
    }

    /// Shears cut the combs of a full hive, a bottle takes its honey.
    fn harvest_hive(
        &mut self,
        action: &UseItemOn,
        state: BlockState,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        let blocks = &self.config.blocks;
        let item = self.hand_item_name(action.hand);
        let shears = match item.as_deref() {
            Some("minecraft:shears") => true,
            Some("minecraft:glass_bottle") => false,
            _ => return Ok(false),
        };
        if blocks.property(state, "honey_level") != Some("5")
            && !(mako_physics_v774::rv::on(30)
                && blocks.property(state, "honey_level") == Some("4"))
        {
            return Ok(false);
        }
        let Some(empty) = blocks.with_property(state, "honey_level", "0") else {
            return Ok(false);
        };
        let pos = action.location;
        self.change_block(pos, empty, world, out)?;
        let seed = self.rng.seed();
        let sound = if shears {
            "block.beehive.shear"
        } else {
            "item.bottle.fill"
        };
        let sound =
            named_sound_payload(sound, SOUND_CATEGORY_BLOCKS, self.position, 1.0, 1.0, seed);
        if shears {
            out.broadcast.extend(sound);
            self.drop_named("minecraft:honeycomb", HONEYCOMBS, pos, out);
            self.wear_tool(
                if mako_physics_v774::rv::on(21) {
                    MAIN_HAND
                } else {
                    action.hand
                },
                out,
            )?;
        } else {
            out.others.extend(sound);
            self.fill_with_honey(action.hand, out)?;
        }
        Ok(true)
    }

    /// Unlike a bucket, a bottle is used up in Creative Mode too.
    fn fill_with_honey(&mut self, hand: i32, out: &mut Output) -> Result<(), SessionError> {
        let Some(honey) = self.stack_named("minecraft:honey_bottle", 1) else {
            return Ok(());
        };
        let menu = self.hand_menu_slot(hand);
        let mut changed = vec![menu];
        let bottles = &mut self.inventory.player_slots[menu];
        if bottles.count <= 1 {
            *bottles = honey;
        } else {
            bottles.count -= 1;
            let (more, rest) = self.inventory.insert_stack(honey, &self.config.items);
            changed.extend(more);
            if !rest.is_empty() && !mako_physics_v774::rv::on(19) {
                self.throw(rest, out);
            }
        }
        if mako_physics_v774::rv::on(5) {
            return Ok(());
        }
        self.send_slot_updates(&changed, out)
    }
}
