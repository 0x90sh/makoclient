//! Writing, dyeing and waxing signs, as the real server does it (`1.21.11-own-signs`, runs
//! 52188752491, 52189181867 and 52189920643).

use mako_protocol::v774::hud::clientbound::LevelEvent;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound::{BlockEntityData, BlockUpdate};
use mako_protocol::v774::play::serverbound::SignUpdate;
use mako_protocol::v774::play::{BlockPos, clientbound as play_cb};
use mako_protocol::v774::screens::clientbound::OpenSignEditor;

use super::{MAIN_HAND, Output, Session, SessionError};
use crate::v774::block_data::{COMMAND_BLOCK, kind_of};
use crate::v774::mob_sounds::{DYE_USE, GLOW_INK_USE, INK_USE, WAXED_SIGN};
use crate::v774::mobs::sound_payload;
use crate::v774::special::is_dye_colour;
use crate::v774::world::ServerWorld;

/// The sparks of a waxed block.
const LEVEL_EVENT_WAX: i32 = 3003;
const SOURCE_BLOCKS: i32 = 4;
/// The middle of the two pixels of a board on a wall, from the middle of its block: the real server
/// changes the side between 0.43 and 0.46 blocks (run 52189920643).
const WALL_BOARD: f64 = -7.0 / 16.0;

#[derive(Debug, Clone, PartialEq)]
struct Side {
    lines: [Nbt; 4],
    colour: String,
    glowing: bool,
}

impl Default for Side {
    fn default() -> Self {
        Self {
            lines: std::array::from_fn(|_| Nbt::String(String::new())),
            colour: "black".into(),
            glowing: false,
        }
    }
}

impl Side {
    fn read(data: Option<&Nbt>) -> Self {
        let mut side = Self::default();
        let Some(data) = data else {
            return side;
        };
        if let Some(Nbt::List(lines)) = data.get("messages") {
            for (line, saved) in side.lines.iter_mut().zip(lines) {
                line.clone_from(saved);
            }
        }
        if let Some(colour) = data.get("color").and_then(Nbt::as_str) {
            side.colour = colour.into();
        }
        side.glowing = is_set(data.get("has_glowing_text"));
        side
    }

    fn write(self) -> Nbt {
        Nbt::Compound(vec![
            ("has_glowing_text".into(), Nbt::Byte(i8::from(self.glowing))),
            ("color".into(), Nbt::String(self.colour)),
            ("messages".into(), Nbt::List(self.lines.into())),
        ])
    }

    fn is_empty(&self) -> bool {
        self.lines.iter().all(|line| line.plain_text().is_empty())
    }
}

fn is_set(flag: Option<&Nbt>) -> bool {
    matches!(flag, Some(Nbt::Byte(value)) if *value != 0)
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Sign {
    front: Side,
    back: Side,
    waxed: bool,
}

impl Sign {
    fn read(data: Option<&Nbt>) -> Self {
        Self {
            front: Side::read(data.and_then(|data| data.get("front_text"))),
            back: Side::read(data.and_then(|data| data.get("back_text"))),
            waxed: is_set(data.and_then(|data| data.get("is_waxed"))),
        }
    }

    fn write(self) -> Nbt {
        Nbt::Compound(vec![
            ("back_text".into(), self.back.write()),
            ("is_waxed".into(), Nbt::Byte(i8::from(self.waxed))),
            ("front_text".into(), self.front.write()),
        ])
    }

    fn side(&mut self, front: bool) -> &mut Side {
        if front {
            &mut self.front
        } else {
            &mut self.back
        }
    }

    /// What the item does to the side that was clicked; `None` when it does nothing.
    fn apply(&mut self, item: &str, front: bool) -> Option<Applied> {
        if item == "honeycomb" {
            self.waxed = true;
            return Some(Applied::Wax);
        }
        let side = self.side(front);
        if side.is_empty() {
            return None;
        }
        match item {
            "glow_ink_sac" if !side.glowing => {
                side.glowing = true;
                Some(Applied::Sound(GLOW_INK_USE))
            }
            "ink_sac" if side.glowing => {
                side.glowing = false;
                Some(Applied::Sound(INK_USE))
            }
            _ => {
                let colour = item.strip_suffix("_dye")?;
                if !is_dye_colour(colour) || side.colour == colour {
                    return None;
                }
                side.colour = colour.into();
                Some(Applied::Sound(DYE_USE))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Applied {
    Sound(i32),
    Wax,
}

pub(super) fn is_sign(block: &str) -> bool {
    kind_of(block).is_some_and(|kind| kind != COMMAND_BLOCK)
}

/// Without formatting codes, as the real server stores a line (`1.21.11-sign-editor-text`, run
/// 52195294739: `§cred §lbold` becomes `red bold`, a line break stays).
fn clean(line: &str) -> Nbt {
    let mut kept = String::with_capacity(line.len());
    let mut rest = line.chars().peekable();
    while let Some(c) = rest.next() {
        let is_code = |next: &char| matches!(next.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r');
        if c == '\u{a7}' && rest.next_if(is_code).is_some() {
            continue;
        }
        kept.push(c);
    }
    Nbt::String(kept)
}

impl Session {
    /// A use click on a sign in the world.
    pub(super) fn use_sign(
        &mut self,
        pos: BlockPos,
        state: u32,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let front = self.faces_front(pos, state);
        let mut sign = Sign::read(world.block_data((pos.x, pos.y, pos.z)));
        if sign.waxed {
            self.sign_sound(WAXED_SIGN, pos, out);
            return Ok(());
        }
        let held = self.hand_item_name(MAIN_HAND);
        let item = held
            .as_deref()
            .and_then(|name| name.strip_prefix("minecraft:"));
        let Some(applied) = item.and_then(|item| sign.apply(item, front)) else {
            return self.edit_sign(pos, state, front, out);
        };
        if !Self::store_sign(pos, state, sign, world, out)? {
            return Ok(());
        }
        match applied {
            Applied::Sound(sound) => self.sign_sound(sound, pos, out),
            Applied::Wax => out.send_all(&LevelEvent {
                event: LEVEL_EVENT_WAX,
                location: pos,
                data: 0,
                global: false,
            })?,
        }
        self.spend_held(MAIN_HAND, out)
    }

    /// A sign was placed: it starts empty, and its editor opens.
    pub(super) fn placed_sign(
        &mut self,
        pos: BlockPos,
        state: u32,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        Self::store_sign(pos, state, Sign::default(), world, out)?;
        self.edit_sign(pos, state, true, out)
    }

    fn edit_sign(
        &mut self,
        pos: BlockPos,
        state: u32,
        front: bool,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        self.sign = Some(pos);
        // The client needs the block before it can open the editor of it.
        out.send(&BlockUpdate {
            location: pos,
            block_state: state as i32,
        })?;
        out.send(&OpenSignEditor { pos, front })
    }

    /// The player closed the editor. Only the sign this player opened last can be written.
    pub(super) fn write_sign(
        &mut self,
        update: &SignUpdate,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let pos = update.position;
        if self.sign.take() != Some(pos) || !self.within_reach(pos) {
            return Ok(());
        }
        let Some(state) = world.block(pos.x, pos.y, pos.z) else {
            return Ok(());
        };
        let still_sign = self.config.blocks.short_name(state).is_some_and(is_sign);
        let mut sign = Sign::read(world.block_data((pos.x, pos.y, pos.z)));
        if !still_sign || sign.waxed {
            return Ok(());
        }
        sign.side(update.front).lines = std::array::from_fn(|row| clean(&update.lines[row]));
        Self::store_sign(pos, state, sign, world, out)?;
        Ok(())
    }

    fn store_sign(
        pos: BlockPos,
        state: u32,
        sign: Sign,
        world: &mut ServerWorld,
        out: &mut Output,
    ) -> Result<bool, SessionError> {
        let data = sign.write();
        let Some(kind) = world.set_block_data((pos.x, pos.y, pos.z), data.clone()) else {
            return Ok(false);
        };
        out.send_all(&play_cb::BlockUpdate {
            location: pos,
            block_state: state as i32,
        })?;
        out.send_all(&BlockEntityData {
            location: pos,
            kind,
            data: Some(data),
        })?;
        Ok(true)
    }

    fn sign_sound(&mut self, sound: i32, pos: BlockPos, out: &mut Output) {
        let at = [pos.x, pos.y, pos.z].map(|v| f64::from(v) + 0.5);
        let seed = self.rng.seed();
        out.broadcast
            .extend(sound_payload(sound, SOURCE_BLOCKS, at, 1.0, 1.0, seed));
    }

    /// Whether the player stands before the front of the sign (recorded all around it).
    fn faces_front(&self, pos: BlockPos, state: u32) -> bool {
        let property = |name: &str| self.config.blocks.property(state, name);
        let [ahead_x, ahead_z] = match property("facing") {
            Some("north") => [0.0, -1.0],
            Some("east") => [1.0, 0.0],
            Some("west") => [-1.0, 0.0],
            Some(_) => [0.0, 1.0],
            None => {
                let steps: f64 = property("rotation").map_or(0.0, |r| r.parse().unwrap_or(0.0));
                let (sin, cos) = (steps * std::f64::consts::TAU / 16.0).sin_cos();
                [-sin, cos]
            }
        };
        let x = self.position[0] - (f64::from(pos.x) + 0.5);
        let z = self.position[2] - (f64::from(pos.z) + 0.5);
        let name = self.config.blocks.short_name(state).unwrap_or_default();
        let on_a_wall = name.ends_with("_wall_sign");
        x * ahead_x + z * ahead_z > if on_a_wall { WALL_BOARD } else { 0.0 }
    }
}
