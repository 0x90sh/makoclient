//! What a death is called, and who hears of it (`1.21.11-hazards/deaths.json`, Oracle traces runs
//! 53171237045, 53178633340 and 53182082653). The game's language file has the texts.

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::clientbound as play_cb;

use super::{EVENT_DEATH, Output, Session, SessionError};
use crate::v774::mobs::{
    DAMAGE_EXPLOSION, DAMAGE_FALLING_ANVIL, DAMAGE_FALLING_STALACTITE, DAMAGE_GENERIC_KILL,
    DAMAGE_LIGHTNING, DAMAGE_MOB_ATTACK, DAMAGE_MOB_PROJECTILE,
};
use crate::v774::vitals::is_climbable;
use crate::v774::world::ServerWorld;

/// A mob that hurt the player this long ago is named, whatever kills in the end, and a long fall is
/// called after any wound that is no older: 99 ticks were recorded, and 101 were too many.
const KILL_CREDIT_TICKS: u64 = 100;
/// Longer falls than this have names of their own.
const LONG_FALL: f64 = 5.0;
const SHORT_FALL: &str = "death.attack.fall";
const FALL_BY_ACCIDENT: &str = "death.fell.accident.generic";

/// The death of each damage type without a mob behind it, by the number of the built-in registry.
fn by_type(damage_type: i32) -> &'static str {
    match damage_type {
        2 => "death.attack.cactus",
        3 | 21 => "death.attack.inFire",
        6 => "death.attack.drown",
        DAMAGE_EXPLOSION => "death.attack.explosion",
        10 => SHORT_FALL,
        DAMAGE_FALLING_ANVIL => "death.attack.anvil",
        DAMAGE_FALLING_STALACTITE => "death.attack.fallingStalactite",
        17 => "death.attack.freeze",
        DAMAGE_GENERIC_KILL => "death.attack.genericKill",
        20 => "death.attack.hotFloor",
        22 => "death.attack.inWall",
        24 => "death.attack.lava",
        DAMAGE_LIGHTNING => "death.attack.lightningBolt",
        DAMAGE_MOB_ATTACK => "death.attack.mob",
        DAMAGE_MOB_PROJECTILE => "death.attack.arrow",
        31 => "death.attack.onFire",
        32 => "death.attack.outOfWorld",
        39 => "death.attack.stalagmite",
        40 => "death.attack.starve",
        42 => "death.attack.sweetBerryBush",
        _ => "death.attack.generic",
    }
}

impl Session {
    /// Names the mob behind the damage that follows, for the death message.
    pub fn set_killer(&mut self, killer: Option<&'static str>) {
        if let Some(name) = killer {
            self.attacker = Some((name, self.ticks));
        }
    }

    fn recent(&self, at: u64) -> bool {
        self.ticks.saturating_sub(at) <= KILL_CREDIT_TICKS
    }

    /// Who climbs and falls afterwards, without having stood on the ground, fell off that block.
    pub(super) fn climbs(&mut self, world: &mut ServerWorld, from: [f64; 3], to: [f64; 3]) {
        for at in [from, to] {
            let cell = at.map(|v| v.floor() as i32);
            if self.block_name(world, cell).is_some_and(is_climbable) {
                self.body.climbed = Some(cell);
            }
        }
    }

    fn block_name(&self, world: &mut ServerWorld, [x, y, z]: [i32; 3]) -> Option<&str> {
        let state = world.block(x, y, z)?;
        self.config.blocks.block_name(state)
    }

    /// What a death by a fall of this length is called when nobody is to blame.
    pub(super) fn name_of_fall(&self, world: &mut ServerWorld, length: f64) -> &'static str {
        if length <= LONG_FALL {
            return SHORT_FALL;
        }
        let Some(climbed) = self.body.climbed else {
            return FALL_BY_ACCIDENT;
        };
        // The block may be gone by now.
        let name = self.block_name(world, climbed).unwrap_or_default();
        match name.trim_start_matches("minecraft:") {
            "ladder" => "death.fell.accident.ladder",
            "vine" => "death.fell.accident.vines",
            "weeping_vines" | "weeping_vines_plant" => "death.fell.accident.weeping_vines",
            "twisting_vines" | "twisting_vines_plant" => "death.fell.accident.twisting_vines",
            "scaffolding" => "death.fell.accident.scaffolding",
            _ => "death.fell.accident.other_climbable",
        }
    }

    /// The message of the death screen. `fall` is the name of a fall that killed.
    fn death_message(&self, cause: i32, fall: Option<&'static str>) -> Nbt {
        let killer = self.attacker.filter(|&(_, at)| self.recent(at));
        let key = fall.unwrap_or_else(|| by_type(cause));
        let long_fall = fall.is_some_and(|name| name != SHORT_FALL);
        let key = match killer {
            Some(_) if long_fall => "death.fell.assist".to_string(),
            Some(_) if matches!(cause, DAMAGE_MOB_ATTACK | DAMAGE_MOB_PROJECTILE) => key.into(),
            Some(_) => format!("{key}.player"),
            None if long_fall && self.wounded.is_some_and(|at| self.recent(at)) => {
                "death.fell.killer".to_string()
            }
            None => key.to_string(),
        };
        let mut with = vec![self.chat_name()];
        with.extend(killer.map(|(name, _)| {
            let name = Nbt::String(format!("entity.minecraft.{name}"));
            Nbt::Compound(vec![("translate".into(), name)])
        }));
        Nbt::Compound(vec![
            ("translate".into(), Nbt::String(key)),
            ("with".into(), Nbt::List(with)),
        ])
    }

    pub(super) fn send_death(
        &mut self,
        cause: i32,
        fall: Option<&'static str>,
        out: &mut Output,
    ) -> Result<(), SessionError> {
        let message = self.death_message(cause, fall);
        out.send_all(&mako_protocol::v774::entities::clientbound::EntityEvent {
            entity_id: self.entity_id,
            status: EVENT_DEATH,
        })?;
        out.send(&mako_protocol::v774::hud::clientbound::PlayerCombatKill {
            player_id: self.entity_id,
            message: message.clone(),
        })?;
        out.send_all(&play_cb::SystemChat {
            content: message,
            action_bar: false,
        })?;
        self.attacker = None;
        self.wounded = None;
        Ok(())
    }
}
