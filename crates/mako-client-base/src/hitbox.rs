use glam::{DVec3, Vec3};
use mako_mods::{HITBOX, ModConfig, SettingValue};
use mako_render::boxes::{Boxes, LineView};
use mako_render::rgba;
use mako_world::EntityKind;

const WHITE: u32 = 0xffffffff;
const EYE_RED: u32 = 0xff0000ff;
const LOOK_BLUE: u32 = 0x0000ffff;
pub const LINE_WIDTH: f32 = 2.5;
const LOOK_REACH: f32 = 2.0;
const HEAD: f32 = 0.2;
const MODEL_SIDE: f64 = 0.2;
const MODEL_SIDE_PER_WIDTH: f64 = 0.3;
const MODEL_TOP: f64 = 0.25;
const TOUCH: f64 = 1.0e-3;
const MOST_CELLS: i64 = 1024;

pub type Bounds = (DVec3, DVec3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Player,
    Mob,
    Other,
}

impl Group {
    pub fn of(player: bool, living: bool) -> Self {
        if player {
            Self::Player
        } else if living {
            Self::Mob
        } else {
            Self::Other
        }
    }
}

impl From<&EntityKind> for Group {
    fn from(kind: &EntityKind) -> Self {
        Self::of(
            matches!(kind, EntityKind::Player { .. }),
            matches!(kind, EntityKind::Mob { .. }),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitboxStyle {
    players: u32,
    mobs: u32,
    other: u32,
    show_players: bool,
    show_mobs: bool,
    show_other: bool,
    pub show_self: bool,
    pub line_width: f32,
    pub over_body: bool,
    pub eye_line: bool,
    pub eye_color: u32,
    pub look_line: bool,
    pub look_color: u32,
}

impl Default for HitboxStyle {
    fn default() -> Self {
        Self {
            players: WHITE,
            mobs: WHITE,
            other: WHITE,
            show_players: true,
            show_mobs: true,
            show_other: true,
            show_self: true,
            line_width: LINE_WIDTH,
            over_body: false,
            eye_line: false,
            eye_color: EYE_RED,
            look_line: false,
            look_color: LOOK_BLUE,
        }
    }
}

impl HitboxStyle {
    pub fn from_config(config: &ModConfig) -> Self {
        let line_width = match config.value(HITBOX, "line_width") {
            Some(SettingValue::Number(width)) if width.is_finite() => width.clamp(1.0, 6.0),
            _ => LINE_WIDTH,
        };
        Self {
            players: config.color(HITBOX, "players"),
            mobs: config.color(HITBOX, "mobs"),
            other: config.color(HITBOX, "other"),
            show_players: config.flag(HITBOX, "show_players"),
            show_mobs: config.flag(HITBOX, "show_mobs"),
            show_other: config.flag(HITBOX, "show_other"),
            show_self: config.flag(HITBOX, "show_self"),
            line_width,
            over_body: config.flag(HITBOX, "over_body"),
            eye_line: config.flag(HITBOX, "eye_line"),
            eye_color: config.color(HITBOX, "eye_color"),
            look_line: config.flag(HITBOX, "look_line"),
            look_color: config.color(HITBOX, "look_color"),
        }
    }

    pub fn color(&self, group: Group) -> u32 {
        match group {
            Group::Player => self.players,
            Group::Mob => self.mobs,
            Group::Other => self.other,
        }
    }

    pub fn shows(&self, group: Group) -> bool {
        match group {
            Group::Player => self.show_players,
            Group::Mob => self.show_mobs,
            Group::Other => self.show_other,
        }
    }
}

pub fn model_volume((min, max): Bounds) -> Bounds {
    let size = max - min;
    let side = MODEL_SIDE + size.x.max(size.z) * MODEL_SIDE_PER_WIDTH;
    (
        min - DVec3::new(side, 0.0, side),
        max + DVec3::new(side, MODEL_TOP, side),
    )
}

pub fn overlaps(a: Bounds, b: Bounds) -> bool {
    a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all()
}

/// `blocks` is asked about every cell the volume touches and about the ring of cells around it,
/// where only a block that is drawn beyond its own cell matters (`inside` is false).
pub fn free_of_blocks(volume: Bounds, mut blocks: impl FnMut([i32; 3], bool) -> bool) -> bool {
    let low = (volume.0 + DVec3::splat(TOUCH)).floor().as_ivec3();
    let high = (volume.1 - DVec3::splat(TOUCH)).floor().as_ivec3();
    let cells = (high - low + 3).to_array().map(i64::from);
    if cells.iter().any(|&n| n <= 0 || n > MOST_CELLS) || cells.iter().product::<i64>() > MOST_CELLS
    {
        return false;
    }
    for x in low.x - 1..=high.x + 1 {
        for y in low.y - 1..=high.y + 1 {
            for z in low.z - 1..=high.z + 1 {
                let inside = (low.x..=high.x).contains(&x)
                    && (low.y..=high.y).contains(&y)
                    && (low.z..=high.z).contains(&z);
                if blocks([x, y, z], inside) {
                    return false;
                }
            }
        }
    }
    true
}

/// The entity bodies of one frame, so that lines are never put over a box another body is in.
#[derive(Debug, Default)]
pub struct Bodies(Vec<(i32, Bounds)>);

impl Bodies {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn push(&mut self, id: i32, bounds: Bounds) {
        self.0.push((id, bounds));
    }

    fn alone(&self, id: i32, volume: Bounds) -> bool {
        self.0
            .iter()
            .all(|&(other, bounds)| other == id || !overlaps(volume, bounds))
    }

    /// The space in front of which the lines of this entity are drawn: the room of its model, or
    /// just its box where that room holds a block or another body. `None` draws the lines at
    /// their own depth.
    pub fn over(&self, id: i32, bounds: Bounds, free: impl Fn(Bounds) -> bool) -> Option<Bounds> {
        [model_volume(bounds), bounds]
            .into_iter()
            .find(|&volume| self.alone(id, volume) && free(volume))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Outline {
    pub bounds: Option<(Vec3, Vec3)>,
    pub body: Option<(Vec3, Vec3)>,
    pub color: u32,
    pub eye: Option<(f32, u32)>,
    pub look: Option<(Vec3, Vec3, u32)>,
}

pub fn look_vector(yaw: f32, pitch: f32) -> Vec3 {
    let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
    Vec3::new(
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    )
}

pub fn draw(boxes: &mut Boxes, view: &LineView, width: f32, outline: &Outline) {
    let mut line = |a: Vec3, b: Vec3, color: u32| {
        let color = rgba(color >> 8, (color & 0xff) as f32 / 255.0);
        match outline.body {
            Some(body) => boxes.stroke_over(a, b, view, width, color, body),
            None => boxes.stroke(a, b, view, width, color),
        }
    };
    if let Some((min, max)) = outline.bounds {
        let ring = |y: f32| {
            [
                Vec3::new(min.x, y, min.z),
                Vec3::new(max.x, y, min.z),
                Vec3::new(max.x, y, max.z),
                Vec3::new(min.x, y, max.z),
            ]
        };
        for level in [min.y, max.y] {
            let ring = ring(level);
            for i in 0..4 {
                line(ring[i], ring[(i + 1) % 4], outline.color);
            }
        }
        for (a, b) in ring(min.y).into_iter().zip(ring(max.y)) {
            line(a, b, outline.color);
        }
        if let Some((y, color)) = outline.eye {
            let ring = ring(y);
            for i in 0..4 {
                line(ring[i], ring[(i + 1) % 4], color);
            }
        }
    }
    if let Some((from, look, color)) = outline.look {
        let tip = from + look * LOOK_REACH;
        line(from, tip, color);
        let side = look.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        let up = side.cross(look);
        for out in [side, -side, up, -up] {
            line(tip, tip + (out - look) * HEAD, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUPS: [Group; 3] = [Group::Player, Group::Mob, Group::Other];

    fn player(x: f64) -> Bounds {
        (
            DVec3::new(x - 0.3, 64.0, -0.3),
            DVec3::new(x + 0.3, 65.8, 0.3),
        )
    }

    #[test]
    fn a_fresh_config_shows_everything_in_white_over_the_body() {
        let style = HitboxStyle::from_config(&ModConfig::default());
        assert_eq!(
            style,
            HitboxStyle {
                over_body: true,
                ..HitboxStyle::default()
            }
        );
        for group in GROUPS {
            assert!(style.shows(group));
            assert_eq!(style.color(group), WHITE);
        }
    }

    #[test]
    fn every_setting_is_read() {
        let mut config = ModConfig::default();
        for (key, color) in [
            ("players", 0xff5555ff),
            ("mobs", 0x55ff55ff),
            ("other", 0x5555ffff),
            ("eye_color", 0x112233ff),
            ("look_color", 0x445566ff),
        ] {
            assert!(config.set_value(HITBOX, key, SettingValue::Color(color)));
        }
        for (key, on) in [
            ("show_players", false),
            ("show_mobs", false),
            ("show_other", false),
            ("show_self", false),
            ("over_body", false),
            ("eye_line", true),
            ("look_line", true),
        ] {
            assert!(config.set_value(HITBOX, key, SettingValue::Bool(on)));
        }
        assert!(config.set_value(HITBOX, "line_width", SettingValue::Number(4.0)));
        let style = HitboxStyle::from_config(&config);
        assert_eq!(
            GROUPS.map(|group| style.color(group)),
            [0xff5555ff, 0x55ff55ff, 0x5555ffff]
        );
        assert!(GROUPS.iter().all(|&group| !style.shows(group)));
        assert!(!style.show_self && !style.over_body && style.eye_line && style.look_line);
        assert_eq!(style.line_width, 4.0);
        assert_eq!(
            (style.eye_color, style.look_color),
            (0x112233ff, 0x445566ff)
        );
    }

    #[test]
    fn entities_fall_into_the_three_groups() {
        assert_eq!(Group::from(&EntityKind::Player { uuid: 1 }), Group::Player);
        assert_eq!(Group::from(&EntityKind::Mob { kind: 50 }), Group::Mob);
        assert_eq!(
            Group::from(&EntityKind::Object { kind: 2, data: 0 }),
            Group::Other
        );
    }

    #[test]
    fn the_model_room_is_wider_and_taller_but_starts_at_the_feet() {
        let (min, max) = model_volume(player(0.0));
        assert_eq!(min.y, 64.0);
        assert!((max.y - 66.05).abs() < 1e-9);
        assert!((max.x - 0.68).abs() < 1e-9 && (min.z + 0.68).abs() < 1e-9);
    }

    #[test]
    fn a_block_in_the_room_is_found_and_the_floor_is_not_in_it() {
        let volume = player(0.5);
        assert!(free_of_blocks(volume, |cell, inside| inside && cell[1] < 64));
        assert!(!free_of_blocks(volume, |cell, inside| inside && cell == [0, 65, 0]));
        assert!(free_of_blocks(volume, |cell, inside| inside && cell == [2, 65, 0]));
        assert!(!free_of_blocks(volume, |cell, inside| !inside && cell == [0, 63, 0]));
        assert!(!free_of_blocks(
            (DVec3::ZERO, DVec3::splat(100.0)),
            |_, _| false
        ));
    }

    #[test]
    fn lines_go_over_only_a_room_nothing_else_is_in() {
        let mut bodies = Bodies::default();
        bodies.push(1, player(0.0));
        let own = player(0.0);
        assert_eq!(bodies.over(1, own, |_| true), Some(model_volume(own)));
        assert_eq!(
            bodies.over(1, own, |volume| volume == own),
            Some(own),
            "a wall beside it leaves the box alone"
        );
        assert_eq!(bodies.over(1, own, |_| false), None);
        bodies.push(2, player(0.8));
        assert_eq!(bodies.over(1, own, |_| true), Some(own));
        bodies.push(3, player(0.2));
        assert_eq!(bodies.over(1, own, |_| true), None);
        bodies.clear();
        assert_eq!(bodies.over(1, own, |_| true), Some(model_volume(own)));
    }

    #[test]
    fn a_box_has_its_edges_and_the_extras() {
        let view = LineView {
            eye: Vec3::ZERO,
            forward: Vec3::Z,
            per_pixel: 0.001,
        };
        let outline = Outline {
            bounds: Some((Vec3::new(-0.3, -1.0, 3.0), Vec3::new(0.3, 0.8, 3.6))),
            color: WHITE,
            ..Outline::default()
        };
        let mut boxes = Boxes::default();
        draw(&mut boxes, &view, LINE_WIDTH, &outline);
        assert_eq!(boxes.quad_count(), 12);
        boxes.clear();
        let extras = Outline {
            eye: Some((0.5, EYE_RED)),
            look: Some((Vec3::new(0.0, 0.5, 3.3), Vec3::Z, LOOK_BLUE)),
            ..outline
        };
        draw(&mut boxes, &view, LINE_WIDTH, &extras);
        assert_eq!(boxes.quad_count(), 12 + 4 + 5);
    }
}
