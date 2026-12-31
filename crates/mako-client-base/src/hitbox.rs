use mako_mods::{HITBOX, ModConfig};
use mako_world::EntityKind;

const WHITE: u32 = 0xffffffff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitboxColors {
    players: u32,
    mobs: u32,
    other: u32,
}

impl Default for HitboxColors {
    fn default() -> Self {
        Self {
            players: WHITE,
            mobs: WHITE,
            other: WHITE,
        }
    }
}

impl HitboxColors {
    pub fn from_config(config: &ModConfig) -> Self {
        Self {
            players: config.color(HITBOX, "players"),
            mobs: config.color(HITBOX, "mobs"),
            other: config.color(HITBOX, "other"),
        }
    }

    pub fn color_of(&self, player: bool, living: bool) -> u32 {
        if player {
            self.players
        } else if living {
            self.mobs
        } else {
            self.other
        }
    }

    pub fn color(&self, kind: &EntityKind) -> u32 {
        match kind {
            EntityKind::Player { .. } => self.players,
            EntityKind::Mob { .. } => self.mobs,
            _ => self.other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_mods::SettingValue;

    #[test]
    fn defaults_are_vanilla_white() {
        let colors = HitboxColors::from_config(&ModConfig::default());
        assert_eq!(colors, HitboxColors::default());
        for kind in [
            EntityKind::Player { uuid: 1 },
            EntityKind::Mob { kind: 50 },
            EntityKind::Object { kind: 2, data: 0 },
            EntityKind::XpOrb { count: 1 },
        ] {
            assert_eq!(colors.color(&kind), WHITE);
        }
    }

    #[test]
    fn each_group_uses_its_own_color() {
        let mut config = ModConfig::default();
        assert!(config.set_value(HITBOX, "players", SettingValue::Color(0xff5555ff)));
        assert!(config.set_value(HITBOX, "mobs", SettingValue::Color(0x55ff55ff)));
        assert!(config.set_value(HITBOX, "other", SettingValue::Color(0x5555ffff)));
        let colors = HitboxColors::from_config(&config);
        assert_eq!(colors.color(&EntityKind::Player { uuid: 7 }), 0xff5555ff);
        assert_eq!(colors.color(&EntityKind::Mob { kind: 54 }), 0x55ff55ff);
        assert_eq!(
            colors.color(&EntityKind::Object { kind: 60, data: 0 }),
            0x5555ffff
        );
        assert_eq!(
            colors.color(&EntityKind::Painting {
                motive: 0,
                direction: 0
            }),
            0x5555ffff
        );
    }
}
