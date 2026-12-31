use glam::Vec3;
use mako_mods::{HEALTH_INDICATOR, ModConfig};
use mako_protocol::play::players::METADATA_ABSORPTION;
use mako_render::entities::NAME_TAG_SCALE;
use mako_render::hearts::{HeartBar, HeartColor, ROW_HEIGHT};
use mako_render::{Color, EntityMesh, HealthLabel, rgb};
use mako_world::entities::DEFAULT_HEALTH;
use mako_world::{Entity, EntityKind};

use crate::font::BitmapFont;

#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub hearts: bool,
    pub color_by_health: bool,
}

impl Style {
    pub fn read(config: &ModConfig) -> Self {
        Self {
            hearts: config.choice(HEALTH_INDICATOR, "display") == 0,
            color_by_health: config.flag(HEALTH_INDICATOR, "color_by_health"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Vitals {
    pub health: f32,
    pub max_health: Option<f32>,
    pub absorption: f32,
    pub color: HeartColor,
}

impl Vitals {
    pub fn reported(entity: &Entity) -> Option<Self> {
        let health = entity.reported_health.filter(|health| health.is_finite())?;
        let absorption = match entity.kind {
            EntityKind::Player { .. } => entity.meta_float(usize::from(METADATA_ABSORPTION)),
            _ => 0.0,
        };
        let color = match entity.health_effects() {
            (true, _) => HeartColor::Poison,
            (_, true) => HeartColor::Wither,
            _ => HeartColor::Normal,
        };
        Some(Self {
            health,
            max_health: entity.max_health,
            absorption,
            color,
        })
    }

    fn max(self) -> f32 {
        self.max_health
            .filter(|max| max.is_finite() && *max > 0.0)
            .unwrap_or_else(|| DEFAULT_HEALTH.max(self.health))
    }

    fn color_by_fraction(self) -> u32 {
        let fraction = self.health / self.max();
        if fraction > 0.6 {
            0x55ff55
        } else if fraction > 0.3 {
            0xffff55
        } else {
            0xff5555
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HealthTag {
    pub vitals: Vitals,
    pub style: Style,
}

impl HealthTag {
    fn content<'a>(
        self,
        font: &'a BitmapFont,
        buffer: &'a mut itoa::Buffer,
    ) -> (
        HealthLabel<impl Iterator<Item = (u8, f32)> + Clone + 'a>,
        Color,
    ) {
        let vitals = self.vitals;
        let color = if self.style.color_by_health {
            rgb(vitals.color_by_fraction())
        } else {
            [1.0; 4]
        };
        let content = if self.style.hearts {
            HealthLabel::Hearts(HeartBar::new(
                vitals.health,
                vitals.max(),
                vitals.absorption,
                vitals.color,
            ))
        } else {
            let text = buffer.format(vitals.health.max(0.0).ceil() as u32);
            HealthLabel::Text {
                width: font.width(text),
                glyphs: font.glyph_positions(text),
            }
        };
        (content, color)
    }

    pub fn draw_world(
        self,
        mesh: &mut EntityMesh,
        font: &BitmapFont,
        anchor: Vec3,
        (right, up): (Vec3, Vec3),
        sneaking: bool,
    ) -> f32 {
        let mut buffer = itoa::Buffer::new();
        let (content, color) = self.content(font, &mut buffer);
        let rise = match content {
            HealthLabel::Hearts(bar) => (bar.rows() - 1) as f32 * ROW_HEIGHT * NAME_TAG_SCALE,
            HealthLabel::Text { .. } => 0.0,
        };
        mesh.health_label(anchor, right, up, content, color, sneaking);
        rise
    }

    pub fn draw_gui(
        self,
        mesh: &mut EntityMesh,
        font: &BitmapFont,
        anchor: (f32, f32),
        scale: f32,
    ) {
        let mut buffer = itoa::Buffer::new();
        let (content, color) = self.content(font, &mut buffer);
        mesh.gui_health_label(anchor, scale, content, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_mods::SettingValue;
    use mako_world::entities::META_HEALTH;
    use mako_world::{Entities, FixedPos, MetaValue};

    #[test]
    fn colors_follow_the_fraction_of_reported_max_health() {
        let color = |health, max_health| {
            Vitals {
                health,
                max_health,
                absorption: 0.0,
                color: HeartColor::Normal,
            }
            .color_by_fraction()
        };
        assert_eq!(color(20.0, None), 0x55ff55);
        assert_eq!(color(12.0, None), 0xffff55);
        assert_eq!(color(6.0, None), 0xff5555);
        assert_eq!(color(24.0, Some(40.0)), 0xffff55);
        assert_eq!(color(10.0, Some(60.0)), 0xff5555);
        assert_eq!(color(20.0, Some(f32::NAN)), 0x55ff55);
    }

    #[test]
    fn style_keeps_the_saved_number_choice_and_makes_tint_opt_in() {
        let mut config = ModConfig::default();
        let normal = Style::read(&config);
        assert!(normal.hearts);
        assert!(!normal.color_by_health);
        config.set_value(HEALTH_INDICATOR, "display", SettingValue::Choice(1));
        config.set_value(
            HEALTH_INDICATOR,
            "color_by_health",
            SettingValue::Bool(true),
        );
        let numbers = Style::read(&config);
        assert!(!numbers.hearts);
        assert!(numbers.color_by_health);
    }

    #[test]
    fn absorption_only_uses_the_player_metadata_slot() {
        let mut entities = Entities::default();
        for (id, kind) in [
            (1, EntityKind::Player { uuid: 1 }),
            (2, EntityKind::Mob { kind: 54 }),
        ] {
            let entity = Entity::new(kind, FixedPos { x: 0, y: 0, z: 0 }, 0, 0);
            assert!(entities.spawn(id, entity));
            assert!(Vitals::reported(entities.get(id).unwrap()).is_none());
            entities.apply_meta(id, META_HEALTH as u8, MetaValue::Float(7.0));
            entities.apply_meta(id, METADATA_ABSORPTION, MetaValue::Float(3.0));
            entities.set_health_effect(id, 19, 40);
        }
        let player = Vitals::reported(entities.get(1).unwrap()).unwrap();
        let mob = Vitals::reported(entities.get(2).unwrap()).unwrap();
        assert_eq!(player.health, 7.0);
        assert_eq!(player.color, HeartColor::Poison);
        assert_eq!(player.absorption, 3.0);
        assert_eq!(mob.absorption, 0.0);
    }
}
