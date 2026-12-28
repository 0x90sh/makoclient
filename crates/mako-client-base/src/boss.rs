use std::sync::LazyLock;

use mako_mods::Placement;
use mako_render::{Ui, rgb};
use mako_world::{Entities, Entity, EntityKind};
use rustc_hash::FxHashMap;

use crate::chat::{self, Span, Translations};
use crate::font::BitmapFont;
use crate::hud::icon;
use crate::hud_mods::element_rect;
use crate::text::{draw_spans, spans_width};
use crate::ui_style::BossStyle;
use crate::widgets::Rect;

pub const MOB_ENDER_DRAGON: u8 = 63;
pub const MOB_WITHER: u8 = 64;
const WITHER_MAX_HEALTH: f32 = 300.0;
const DRAGON_MAX_HEALTH: f32 = 200.0;
const DEFAULT_HEALTH: f32 = 1.0;
const LINGER_FRAMES: u32 = 100;
const BAR_WIDTH: f32 = 182.0;
const BAR_TOP: f32 = 12.0;
const MAX_TRACKED: usize = 64;
const WHITE: u32 = 0xffffff;

pub fn max_health(kind: u8) -> Option<f32> {
    match kind {
        MOB_WITHER => Some(WITHER_MAX_HEALTH),
        MOB_ENDER_DRAGON => Some(DRAGON_MAX_HEALTH),
        _ => None,
    }
}

fn default_name_key(kind: u8) -> &'static str {
    if kind == MOB_WITHER {
        "entity.WitherBoss.name"
    } else {
        "entity.EnderDragon.name"
    }
}

fn default_name(kind: u8) -> &'static str {
    if kind == MOB_WITHER {
        "Wither"
    } else {
        "Ender Dragon"
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Tracked {
    name: Option<String>,
    health: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct Shown {
    source: String,
    name: Vec<Span>,
    ratio: f32,
}

#[derive(Debug, Default)]
pub struct BossBar {
    tracked: FxHashMap<i32, Tracked>,
    shown: Option<Shown>,
    frames: u32,
}

impl BossBar {
    pub fn preview() -> &'static Self {
        static SAMPLE: LazyLock<BossBar> = LazyLock::new(|| BossBar {
            shown: Some(Shown {
                source: "Wither".to_owned(),
                name: chat::legacy("Wither", rgb(WHITE)),
                ratio: 0.65,
            }),
            frames: 1,
            ..BossBar::default()
        });
        &SAMPLE
    }

    pub fn apply(&mut self, id: i32, name: Option<String>, health: Option<f32>) {
        if self.tracked.len() >= MAX_TRACKED && !self.tracked.contains_key(&id) {
            return;
        }
        let entry = self.tracked.entry(id).or_insert(Tracked {
            name: None,
            health: DEFAULT_HEALTH,
        });
        if name.is_some() {
            entry.name = name;
        }
        if let Some(health) = health {
            entry.health = health;
        }
    }

    pub fn is_showing(&self) -> bool {
        self.shown.is_some() && self.frames > 0
    }

    pub fn update(
        &mut self,
        entities: &Entities,
        lang: &Translations,
        visible: impl Fn(&Entity) -> bool,
    ) {
        self.tracked.retain(|id, _| entities.get(*id).is_some());
        let mut best: Option<(i32, u8)> = None;
        for (id, entity) in entities.iter() {
            let EntityKind::Mob { kind } = entity.kind else {
                continue;
            };
            if max_health(kind).is_none()
                || !self.tracked.contains_key(id)
                || !visible(entity)
                || best.is_some_and(|(best_id, _)| best_id < *id)
            {
                continue;
            }
            best = Some((*id, kind));
        }
        if let Some((id, kind)) = best
            && let Some(tracked) = self.tracked.get(&id)
            && let Some(max) = entities
                .get(id)
                .and_then(|e| e.max_health)
                .or(max_health(kind))
        {
            let source = match &tracked.name {
                Some(custom) => custom.as_str(),
                None => lang
                    .get(default_name_key(kind))
                    .unwrap_or_else(|| default_name(kind)),
            };
            let ratio = (tracked.health / max).clamp(0.0, 1.0);
            match &mut self.shown {
                Some(shown) if shown.source == source => shown.ratio = ratio,
                _ => {
                    self.shown = Some(Shown {
                        source: source.to_owned(),
                        name: chat::legacy(source, rgb(WHITE)),
                        ratio,
                    });
                }
            }
            self.frames = LINGER_FRAMES;
        } else if self.frames > 0 {
            self.frames -= 1;
        }
    }

    fn visible(&self, style: BossStyle) -> Option<&Shown> {
        self.shown
            .as_ref()
            .filter(|_| self.frames > 0 && !style.hidden)
    }

    fn bounds(&self, font: &BitmapFont, style: BossStyle) -> Option<Rect> {
        let shown = self.visible(style)?;
        let half = BAR_WIDTH / 2.0;
        if !style.name {
            return Some(Rect::new(-half, 0.0, BAR_WIDTH, 5.0));
        }
        let text = spans_width(font, &shown.name);
        let text_half = (text as i32 / 2) as f32;
        let left = -half.max(text_half);
        let right = half.max(text - text_half);
        Some(Rect::new(left, -10.0, right - left, 15.0))
    }

    pub fn size(&self, font: &BitmapFont, style: BossStyle) -> Option<(f32, f32)> {
        self.bounds(font, style).map(|rect| (rect.w, rect.h))
    }

    pub fn layout(
        &self,
        font: &BitmapFont,
        screen: (f32, f32),
        style: BossStyle,
        placement: Option<Placement>,
    ) -> Option<(Rect, f32)> {
        let bounds = self.bounds(font, style)?;
        let scale = placement.map_or(style.scale, |p| p.scale);
        let rect = if let Some(placement) = placement {
            element_rect(placement, (bounds.w, bounds.h), screen)
        } else {
            let center = ((screen.0 / scale).ceil() / 2.0).floor();
            let top = BAR_TOP + style.offset;
            Rect {
                x: (center + bounds.x) * scale,
                y: (top + bounds.y) * scale,
                w: bounds.w * scale,
                h: bounds.h * scale,
            }
        };
        Some((rect, scale))
    }

    pub fn draw(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        style: BossStyle,
        placement: Option<Placement>,
    ) {
        if let Some(placement) = placement {
            if let Some((rect, scale)) = self.layout(font, ui.size(), style, Some(placement)) {
                self.draw_positioned(ui, font, style, rect, scale);
            }
            return;
        }
        if let Some(shown) = self.visible(style) {
            let base = ui.scale();
            ui.set_scale(base * style.scale);
            let center = (ui.size().0.ceil() / 2.0).floor();
            Self::draw_at(shown, ui, font, style, (center, BAR_TOP + style.offset));
            ui.set_scale(base);
        }
    }

    pub fn draw_positioned(
        &self,
        ui: &mut Ui,
        font: &BitmapFont,
        style: BossStyle,
        rect: Rect,
        scale: f32,
    ) {
        let (Some(shown), Some(bounds)) = (self.shown.as_ref(), self.bounds(font, style)) else {
            return;
        };
        let base = ui.scale();
        ui.set_scale(base * scale);
        let center = rect.x / scale - bounds.x;
        let top = rect.y / scale - bounds.y;
        Self::draw_at(shown, ui, font, style, (center, top));
        ui.set_scale(base);
    }

    fn draw_at(
        shown: &Shown,
        ui: &mut Ui,
        font: &BitmapFont,
        style: BossStyle,
        (center, top): (f32, f32),
    ) {
        let x = center - BAR_WIDTH / 2.0;
        let filled = (shown.ratio * (BAR_WIDTH + 1.0)).floor().min(BAR_WIDTH);
        ui.sprite(
            x,
            top,
            BAR_WIDTH,
            5.0,
            icon(0.0, 74.0, BAR_WIDTH, 5.0),
            rgb(WHITE),
        );
        if filled > 0.0 {
            ui.sprite(
                x,
                top,
                filled,
                5.0,
                icon(0.0, 79.0, filled, 5.0),
                rgb(WHITE),
            );
        }
        if !style.name {
            return;
        }
        let half = ((spans_width(font, &shown.name) as i32) / 2) as f32;
        draw_spans(
            font,
            ui,
            (center - half, top - 10.0),
            &shown.name,
            1.0,
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use mako_world::FixedPos;

    use super::*;

    fn spawn(entities: &mut Entities, id: i32, kind: u8) {
        entities.spawn(
            id,
            Entity::new(
                EntityKind::Mob { kind },
                FixedPos { x: 0, y: 0, z: 0 },
                0,
                0,
            ),
        );
    }

    fn lang() -> Translations {
        Translations::parse("entity.WitherBoss.name=Wither\n")
    }

    #[test]
    fn health_ratio_uses_the_entity_maximum() {
        let mut entities = Entities::default();
        spawn(&mut entities, 5, MOB_WITHER);
        spawn(&mut entities, 6, 54);
        let mut bar = BossBar::default();
        bar.apply(5, None, Some(150.0));
        bar.apply(6, None, Some(20.0));
        bar.update(&entities, &lang(), |_| true);
        let shown = bar.shown.as_ref().unwrap();
        assert!((shown.ratio - 0.5).abs() < 1e-6);
        assert_eq!(chat::plain(&shown.name), "Wither");
        assert!(bar.is_showing());
    }

    #[test]
    fn server_max_health_replaces_the_default_maximum() {
        let mut entities = Entities::default();
        spawn(&mut entities, 5, MOB_WITHER);
        let mut bar = BossBar::default();
        bar.apply(5, None, Some(150.0));
        bar.update(&entities, &lang(), |_| true);
        assert!((bar.shown.as_ref().unwrap().ratio - 0.5).abs() < 1e-6);
        entities.set_max_health(5, 600.0);
        bar.update(&entities, &lang(), |_| true);
        assert!((bar.shown.as_ref().unwrap().ratio - 0.25).abs() < 1e-6);
    }

    #[test]
    fn custom_names_and_overflow_health() {
        let mut entities = Entities::default();
        spawn(&mut entities, 1, MOB_ENDER_DRAGON);
        let mut bar = BossBar::default();
        bar.apply(1, Some("§6Server".into()), Some(9999.0));
        bar.update(&entities, &Translations::default(), |_| true);
        let shown = bar.shown.as_ref().unwrap();
        assert_eq!(shown.ratio, 1.0);
        assert_eq!(chat::plain(&shown.name), "Server");
        bar.apply(1, None, Some(-5.0));
        bar.update(&entities, &Translations::default(), |_| true);
        assert_eq!(bar.shown.as_ref().unwrap().ratio, 0.0);
    }

    #[test]
    fn missing_health_defaults_to_one_point_and_keeps_the_name() {
        let mut entities = Entities::default();
        spawn(&mut entities, 1, MOB_WITHER);
        let mut bar = BossBar::default();
        bar.apply(1, Some("Hi".into()), None);
        bar.apply(1, None, None);
        bar.update(&entities, &lang(), |_| true);
        let shown = bar.shown.as_ref().unwrap();
        assert!((shown.ratio - 1.0 / 300.0).abs() < 1e-6);
        assert_eq!(chat::plain(&shown.name), "Hi");
    }

    #[test]
    fn bar_lingers_for_a_hundred_frames_after_the_boss_leaves_view() {
        let mut entities = Entities::default();
        spawn(&mut entities, 1, MOB_WITHER);
        let mut bar = BossBar::default();
        bar.apply(1, None, Some(300.0));
        bar.update(&entities, &lang(), |_| true);
        for _ in 0..LINGER_FRAMES - 1 {
            bar.update(&entities, &lang(), |_| false);
            assert!(bar.is_showing());
        }
        bar.update(&entities, &lang(), |_| false);
        assert!(!bar.is_showing());
    }

    #[test]
    fn destroyed_bosses_are_forgotten_and_tracking_is_bounded() {
        let mut entities = Entities::default();
        spawn(&mut entities, 1, MOB_WITHER);
        let mut bar = BossBar::default();
        bar.apply(1, None, Some(10.0));
        entities.remove(1);
        bar.update(&entities, &lang(), |_| true);
        assert!(bar.tracked.is_empty());
        for id in 0..1000 {
            bar.apply(id, None, None);
        }
        assert_eq!(bar.tracked.len(), MAX_TRACKED);
    }

    #[test]
    fn draws_without_panicking() {
        let mut entities = Entities::default();
        spawn(&mut entities, 1, MOB_WITHER);
        let mut bar = BossBar::default();
        bar.apply(1, None, Some(300.0));
        bar.update(&entities, &lang(), |_| true);
        let mut ui = Ui::new();
        ui.begin(1280, 720, 3.0);
        bar.draw(
            &mut ui,
            &BitmapFont::from_atlas(&[]),
            crate::ui_style::UiStyle::default().boss,
            None,
        );
    }
}
