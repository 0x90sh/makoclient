//! What the others see of this player: its flags, the layers of its skin, its arm swings and the cracks
//! in the block it digs.

use mako_protocol::v774::hud::clientbound::Animate;
use mako_protocol::v774::play::BlockPos;

use super::{Output, Session, SessionError};
use crate::v774::world::ServerWorld;

const FLAG_BURNING: u8 = 0x01;
const FLAG_CROUCHING: u8 = 0x02;
const FLAG_SPRINTING: u8 = 0x08;
const ANIMATION_SWING: u8 = 0;
const ANIMATION_SWING_OFFHAND: u8 = 3;
/// Half a swing. The recorded server told nobody about a swing 2 ticks after another one, but about those 7
/// and 10 ticks after one, and the client starts its own arm again after this time.
const SWING_AGAIN: u64 = 3;
const CRACKS: f32 = 10.0;

impl Session {
    pub fn is_sneaking(&self) -> bool {
        self.sneaking
    }

    pub fn skin_parts(&self) -> u8 {
        self.skin_parts
    }

    pub fn flags(&self) -> u8 {
        let flag = |on: bool, flag: u8| if on { flag } else { 0 };
        flag(self.vitals.fire > 0, FLAG_BURNING)
            | flag(self.sneaking, FLAG_CROUCHING)
            | flag(self.sprinting, FLAG_SPRINTING)
    }

    pub(super) fn swing(&mut self, hand: i32, out: &mut Output) -> Result<(), SessionError> {
        if self
            .swung
            .is_some_and(|since| self.ticks - since < SWING_AGAIN)
        {
            return Ok(());
        }
        self.swung = Some(self.ticks);
        out.send_others(&Animate {
            entity_id: self.entity_id,
            animation: if hand == 0 {
                ANIMATION_SWING
            } else {
                ANIMATION_SWING_OFFHAND
            },
        })
    }

    /// The block this player digs, and how far the cracks in it are, from 0 to 9.
    pub fn cracks(&self, world: &mut ServerWorld) -> Option<(BlockPos, i8)> {
        let (pos, since) = self.digging?;
        let done = (self.ticks - since) as f32 * self.dig_speed(pos, world);
        Some((pos, (done * CRACKS).clamp(0.0, CRACKS - 1.0) as i8))
    }
}
