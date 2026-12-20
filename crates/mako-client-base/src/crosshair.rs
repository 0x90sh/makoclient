use mako_mods::{CROSSHAIR_GRID, CUSTOM_CROSSHAIR, CrosshairPixels, ModConfig, SettingValue};
use mako_render::{Color, Ui, rgba};

const FIXED_SCALE: f32 = 2.0;
const CUSTOM_COLOR: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Cross,
    Gapped,
    Dot,
    Circle,
    CircleDot,
    CrossDot,
    Tee,
    Ex,
    Square,
    Arrow,
}

impl Shape {
    fn from_choice(choice: usize) -> Self {
        match choice {
            1 => Self::Gapped,
            2 => Self::Dot,
            3 => Self::Circle,
            4 => Self::CircleDot,
            5 => Self::CrossDot,
            6 => Self::Tee,
            7 => Self::Ex,
            8 => Self::Square,
            9 => Self::Arrow,
            _ => Self::Cross,
        }
    }

    fn has_dot(self) -> bool {
        matches!(self, Self::CircleDot | Self::CrossDot)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CrosshairContext {
    pub third_person: bool,
    pub spectator: bool,
    pub targeting: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Outline {
    color: Color,
    width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crosshair {
    shape: Shape,
    size: f32,
    color: Color,
    thickness: f32,
    gap: f32,
    dot: Option<f32>,
    outline: Option<Outline>,
    blend: bool,
    scale: f32,
    fixed_scale: bool,
    highlight: Option<Color>,
    third_person: bool,
    hide_in_chat: bool,
    hide_spectator: bool,
    pixels: Option<CrosshairPixels>,
}

impl Crosshair {
    pub fn from_config(config: &ModConfig) -> Self {
        let choice = config.choice(CUSTOM_CROSSHAIR, "color");
        let hex = match choice {
            1 => 0xff5050,
            2 => 0x55ff55,
            3 => 0x55ffff,
            4 => 0xffff55,
            CUSTOM_COLOR => config.color(CUSTOM_CROSSHAIR, "custom_color") >> 8,
            // The default colour is the one a theme may replace; a colour the player picked is kept.
            _ => config.hud_theme.crosshair.unwrap_or(0xffffff),
        };
        let number = |key, default| match config.value(CUSTOM_CROSSHAIR, key) {
            Some(SettingValue::Number(value)) => value,
            _ => default,
        };
        let flag = |key| config.flag(CUSTOM_CROSSHAIR, key);
        let opacity = (number("opacity", 100.0) / 100.0).clamp(0.0, 1.0);
        let tint = |key| rgba(config.color(CUSTOM_CROSSHAIR, key) >> 8, opacity);
        let shape = Shape::from_choice(config.choice(CUSTOM_CROSSHAIR, "shape"));
        let dot = (flag("dot") || shape.has_dot()).then(|| number("dot_size", 1.0));
        Self {
            shape,
            size: number("size", 5.0),
            color: rgba(hex, opacity),
            thickness: number("thickness", 1.0),
            gap: number("gap", 1.0),
            dot,
            outline: match (flag("outline"), config.hud_theme.crosshair_outline) {
                (true, theme) => Some(Outline {
                    color: match theme {
                        Some(theme) if config.is_default(CUSTOM_CROSSHAIR, "outline_color") => {
                            rgba(theme, opacity)
                        }
                        _ => tint("outline_color"),
                    },
                    width: number("outline_thickness", 0.5),
                }),
                (false, Some(theme)) => Some(Outline {
                    color: rgba(theme, opacity),
                    width: number("outline_thickness", 0.5),
                }),
                (false, None) => None,
            },
            blend: flag("vanilla_blend"),
            scale: number("scale", 1.0),
            fixed_scale: flag("fixed_scale"),
            highlight: flag("highlight").then(|| tint("highlight_color")),
            third_person: flag("third_person"),
            hide_in_chat: flag("hide_in_chat"),
            hide_spectator: flag("hide_spectator"),
            pixels: config.crosshair_pixels(),
        }
    }

    pub fn visible(self, context: CrosshairContext, chat: bool) -> bool {
        (self.third_person || !context.third_person)
            && !(self.hide_spectator && context.spectator)
            && !(self.hide_in_chat && chat)
    }

    pub fn for_preview(mut self) -> Self {
        self.blend = false;
        self
    }

    pub fn highlights(self) -> bool {
        self.highlight.is_some()
    }

    pub fn color(self) -> Color {
        self.color
    }

    fn current_color(self, targeting: bool) -> Color {
        match self.highlight {
            Some(highlight) if targeting => highlight,
            _ => self.color,
        }
    }

    pub fn pixels(self) -> CrosshairPixels {
        self.pixels.unwrap_or_else(|| {
            let mut pixels = CrosshairPixels::EMPTY;
            let half = self.thickness / 2.0;
            let center = (CROSSHAIR_GRID / 2) as f32;
            let size = self.size;
            let (off, len) = arrow_extent(size);
            for y in 0..CROSSHAIR_GRID {
                for x in 0..CROSSHAIR_GRID {
                    let sy = y as f32 - center;
                    let dx = (x as f32 - center).abs();
                    let dy = sy.abs();
                    let near = dx.min(dy);
                    let far = dx.max(dy);
                    let round = (dx * dx + dy * dy).sqrt();
                    let cross = near <= half && far < size;
                    let circle = (round - size).abs() <= half.max(0.5);
                    let on = match self.shape {
                        Shape::Cross | Shape::CrossDot => cross,
                        Shape::Gapped => near <= half && far > self.gap && far < self.gap + size,
                        Shape::Dot => dx * dx + dy * dy <= (size / 4.0).powi(2),
                        Shape::Circle | Shape::CircleDot => circle,
                        Shape::Tee => {
                            (dy <= half && dx < size) || (dx <= half && (0.0..size).contains(&sy))
                        }
                        Shape::Ex => (dx - dy).abs() <= half * SQRT_2 && far <= size * 0.75,
                        Shape::Square => (far - size).abs() <= half.max(0.5),
                        Shape::Arrow => {
                            let down = sy + off;
                            (0.0..=len).contains(&down) && (dx - down).abs() <= half * SQRT_2
                        }
                    };
                    let dotted = self
                        .dot
                        .is_some_and(|width| dx * dx + dy * dy <= (width / 2.0).powi(2));
                    pixels.set(x, y, on || dotted);
                }
            }
            pixels
        })
    }

    pub fn draw(self, ui: &mut Ui, (x, y): (f32, f32), targeting: bool) {
        let base = ui.scale();
        let unit = if self.fixed_scale { FIXED_SCALE } else { base };
        let scale = unit * self.scale;
        ui.set_scale(scale);
        let at = (x * base / scale, y * base / scale);
        self.paint(ui, at, self.current_color(targeting));
        ui.set_scale(base);
    }

    fn paint(self, ui: &mut Ui, (x, y): (f32, f32), color: Color) {
        if let Some(pixels) = self.pixels {
            let origin = (
                x - CROSSHAIR_GRID as f32 / 2.0,
                y - CROSSHAIR_GRID as f32 / 2.0,
            );
            self.blended(ui, |ui| draw_pixels(ui, pixels, origin, 1.0, color));
            return;
        }
        if let Some(outline) = self.outline {
            self.draw_layer(ui, (x, y), outline.color, outline.width);
        }
        self.blended(ui, |ui| self.draw_layer(ui, (x, y), color, 0.0));
    }

    fn blended(self, ui: &mut Ui, draw: impl FnOnce(&mut Ui)) {
        if self.blend {
            ui.begin_invert();
        }
        draw(ui);
        if self.blend {
            ui.end_invert();
        }
    }

    fn draw_layer(self, ui: &mut Ui, (x, y): (f32, f32), color: Color, padding: f32) {
        let size = self.size;
        let half = self.thickness / 2.0;
        let width = self.thickness + 2.0 * padding;
        let mut rect = |left, top, width, height, radius| {
            ui.rect(
                x + left - padding,
                y + top - padding,
                width + 2.0 * padding,
                height + 2.0 * padding,
                color,
                radius,
            );
        };
        match self.shape {
            Shape::Cross | Shape::CrossDot => {
                rect(-size, -half, 2.0 * size, self.thickness, 0.0);
                rect(-half, -size, self.thickness, size - half, 0.0);
                rect(-half, half, self.thickness, size - half, 0.0);
            }
            Shape::Gapped => {
                let arm = size - 1.0;
                let gap = self.gap;
                let extent = gap + arm;
                rect(-extent, -half, arm, self.thickness, 0.0);
                rect(gap, -half, arm, self.thickness, 0.0);
                rect(-half, -extent, self.thickness, arm, 0.0);
                rect(-half, gap, self.thickness, arm, 0.0);
            }
            Shape::Dot => {
                let radius = size / 4.0;
                rect(
                    -radius,
                    -radius,
                    2.0 * radius,
                    2.0 * radius,
                    radius + padding,
                );
            }
            Shape::Tee => {
                rect(-size, -half, 2.0 * size, self.thickness, 0.0);
                rect(-half, half, self.thickness, size - half, 0.0);
            }
            Shape::Circle | Shape::CircleDot => {
                let outer = size + half;
                ui.stroke(
                    x - outer - padding,
                    y - outer - padding,
                    2.0 * (outer + padding),
                    2.0 * (outer + padding),
                    color,
                    outer + padding,
                    width,
                );
            }
            Shape::Square => {
                let outer = size + half;
                ui.stroke(
                    x - outer - padding,
                    y - outer - padding,
                    2.0 * (outer + padding),
                    2.0 * (outer + padding),
                    color,
                    0.0,
                    width,
                );
            }
            Shape::Ex => {
                let reach = size * 0.75;
                ui.line((x - reach, y - reach), (x + reach, y + reach), width, color);
                ui.line((x - reach, y + reach), (x + reach, y - reach), width, color);
            }
            Shape::Arrow => {
                let (off, len) = arrow_extent(size);
                let apex = (x, y - off);
                ui.line(apex, (x - len, y + len - off), width, color);
                ui.line(apex, (x + len, y + len - off), width, color);
            }
        }
        if let Some(diameter) = self.dot {
            let radius = diameter / 2.0 + padding;
            ui.rect(
                x - radius,
                y - radius,
                2.0 * radius,
                2.0 * radius,
                color,
                radius,
            );
        }
    }
}

const SQRT_2: f32 = std::f32::consts::SQRT_2;

fn arrow_extent(size: f32) -> (f32, f32) {
    ((size * 0.3).round(), (size * 0.6).round())
}

pub fn draw_pixels(
    ui: &mut Ui,
    pixels: CrosshairPixels,
    (x, y): (f32, f32),
    cell: f32,
    color: Color,
) {
    for (line, mut row) in pixels.rows().into_iter().enumerate() {
        while row != 0 {
            let start = row.trailing_zeros();
            let count = (row >> start).trailing_ones();
            row &= !(((1 << count) - 1) << start);
            ui.rect(
                x + start as f32 * cell,
                y + line as f32 * cell,
                count as f32 * cell,
                cell,
                color,
                0.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_render::rgb;

    fn config(settings: &str) -> Result<ModConfig, mako_mods::ConfigError> {
        ModConfig::from_json(&format!(
            r#"{{"mods":{{"custom_crosshair":{{"settings":{settings}}}}}}}"#
        ))
    }

    #[test]
    fn a_theme_colours_the_default_crosshair_only() {
        let themed = |settings: &str| {
            let mut config = config(settings).unwrap();
            config.hud_theme = mako_mods::HudColors {
                crosshair: Some(0x123456),
                crosshair_outline: Some(0xabcdef),
                ..Default::default()
            };
            Crosshair::from_config(&config)
        };
        let plain = themed("{}");
        assert_eq!(plain.color(), rgba(0x123456, 1.0));
        assert_eq!(plain.outline.map(|o| o.color), Some(rgba(0xabcdef, 1.0)));
        // A colour the player picked stays; so does an outline the player turned on and coloured.
        let own = themed(r#"{"color":"Red"}"#);
        assert_eq!(own.color(), rgba(0xff5050, 1.0));
        // Nothing from the theme: as before.
        let vanilla = Crosshair::from_config(&config("{}").unwrap());
        assert_eq!(vanilla.color(), rgba(0xffffff, 1.0));
        assert!(vanilla.outline.is_none());
    }

    fn defaults() -> Crosshair {
        Crosshair {
            shape: Shape::Cross,
            size: 5.0,
            color: rgb(0xffffff),
            thickness: 1.0,
            gap: 1.0,
            dot: None,
            outline: None,
            blend: false,
            scale: 1.0,
            fixed_scale: false,
            highlight: None,
            third_person: false,
            hide_in_chat: false,
            hide_spectator: false,
            pixels: None,
        }
    }

    fn shaped(shape: &str, extra: &str) -> Result<Crosshair, mako_mods::ConfigError> {
        let comma = if extra.is_empty() { "" } else { "," };
        let settings = format!(r#"{{"shape":"{shape}"{comma}{extra}}}"#);
        Ok(Crosshair::from_config(&config(&settings)?))
    }

    fn set(crosshair: Crosshair, points: &[(usize, usize)]) -> bool {
        let pixels = crosshair.pixels();
        points.iter().all(|&(x, y)| pixels.is_set(x, y))
    }

    fn clear(crosshair: Crosshair, points: &[(usize, usize)]) -> bool {
        let pixels = crosshair.pixels();
        points.iter().all(|&(x, y)| !pixels.is_set(x, y))
    }

    #[test]
    fn empty_config_gives_the_old_defaults() -> Result<(), mako_mods::ConfigError> {
        assert_eq!(Crosshair::from_config(&config("{}")?), defaults());
        Ok(())
    }

    #[test]
    fn loads_saved_shape_size_and_color() -> Result<(), mako_mods::ConfigError> {
        let config = ModConfig::from_json(
            r#"{"mods":{"custom_crosshair":{"settings":{"shape":"Dot","size":7,"color":"Cyan"}}}}"#,
        )?;
        assert_eq!(
            Crosshair::from_config(&config),
            Crosshair {
                shape: Shape::Dot,
                size: 7.0,
                color: rgb(0x55ffff),
                ..defaults()
            },
        );
        Ok(())
    }

    #[test]
    fn saves_custom_line_thickness_gap_and_outline() -> Result<(), mako_mods::ConfigError> {
        let config = ModConfig::from_json(
            r#"{"mods":{"custom_crosshair":{"settings":{"shape":"Gapped cross","size":2,"thickness":2.5,"gap":5,"outline":true}}}}"#,
        )?;
        let saved = ModConfig::from_json(&config.to_json())?;
        assert_eq!(
            Crosshair::from_config(&saved),
            Crosshair {
                shape: Shape::Gapped,
                size: 2.0,
                thickness: 2.5,
                gap: 5.0,
                outline: Some(Outline {
                    color: rgb(0x000000),
                    width: 0.5,
                }),
                ..defaults()
            },
        );
        Ok(())
    }

    #[test]
    fn loads_every_new_setting_and_keeps_them_after_saving() -> Result<(), mako_mods::ConfigError> {
        let config = config(
            r##"{"shape":"Arrow","color":"Custom","custom_color":"#336699ff","opacity":50,"scale":2,"fixed_scale":true,"dot":true,"dot_size":2,"outline":true,"outline_color":"#ff0000ff","outline_thickness":1.5,"vanilla_blend":true,"third_person":true,"hide_in_chat":true,"hide_spectator":true,"highlight":true,"highlight_color":"#00ff00ff"}"##,
        )?;
        let expected = Crosshair {
            shape: Shape::Arrow,
            color: rgba(0x336699, 0.5),
            dot: Some(2.0),
            outline: Some(Outline {
                color: rgba(0xff0000, 0.5),
                width: 1.5,
            }),
            blend: true,
            scale: 2.0,
            fixed_scale: true,
            highlight: Some(rgba(0x00ff00, 0.5)),
            third_person: true,
            hide_in_chat: true,
            hide_spectator: true,
            ..defaults()
        };
        assert_eq!(Crosshair::from_config(&config), expected);
        let saved = ModConfig::from_json(&config.to_json())?;
        assert_eq!(Crosshair::from_config(&saved), expected);
        Ok(())
    }

    #[test]
    fn every_shape_name_and_preset_color_keeps_its_choice() -> Result<(), mako_mods::ConfigError> {
        let names = [
            ("Cross", Shape::Cross),
            ("Gapped cross", Shape::Gapped),
            ("Dot", Shape::Dot),
            ("Circle", Shape::Circle),
            ("Circle with dot", Shape::CircleDot),
            ("Cross with dot", Shape::CrossDot),
            ("T-shape", Shape::Tee),
            ("X", Shape::Ex),
            ("Square", Shape::Square),
            ("Arrow", Shape::Arrow),
        ];
        for (name, shape) in names {
            assert_eq!(shaped(name, "")?.shape, shape, "{name}");
        }
        let colors = [
            ("White", 0xffffff),
            ("Red", 0xff5050),
            ("Green", 0x55ff55),
            ("Cyan", 0x55ffff),
            ("Yellow", 0xffff55),
        ];
        for (name, hex) in colors {
            let color = Crosshair::from_config(&config(&format!(r#"{{"color":"{name}"}}"#))?);
            assert_eq!(color.color, rgb(hex), "{name}");
        }
        Ok(())
    }

    #[test]
    fn composite_shapes_always_have_a_center_dot() -> Result<(), mako_mods::ConfigError> {
        assert_eq!(shaped("Circle with dot", "")?.dot, Some(1.0));
        assert_eq!(shaped("Cross with dot", r#""dot_size":3"#)?.dot, Some(3.0));
        assert_eq!(shaped("Circle", "")?.dot, None);
        assert_eq!(shaped("Square", r#""dot":true"#)?.dot, Some(1.0));
        Ok(())
    }

    #[test]
    fn cross_covers_both_axes() -> Result<(), mako_mods::ConfigError> {
        let cross = shaped("Cross", "")?;
        assert!(set(cross, &[(7, 7), (3, 7), (11, 7), (7, 3), (7, 11)]));
        assert!(clear(cross, &[(2, 7), (12, 7), (8, 8), (10, 10)]));
        Ok(())
    }

    #[test]
    fn circle_is_a_ring_with_an_empty_center() -> Result<(), mako_mods::ConfigError> {
        let circle = shaped("Circle", "")?;
        assert!(set(circle, &[(12, 7), (2, 7), (7, 2), (7, 12)]));
        assert!(clear(circle, &[(7, 7), (10, 10), (14, 7)]));
        Ok(())
    }

    #[test]
    fn circle_with_dot_fills_the_center() -> Result<(), mako_mods::ConfigError> {
        let circle = shaped("Circle with dot", "")?;
        assert!(set(circle, &[(7, 7), (12, 7)]));
        assert!(clear(circle, &[(8, 7), (7, 8)]));
        Ok(())
    }

    #[test]
    fn cross_with_dot_grows_a_blob_at_the_center() -> Result<(), mako_mods::ConfigError> {
        let plain = shaped("Cross", "")?;
        let dotted = shaped("Cross with dot", r#""dot_size":3"#)?;
        assert!(clear(plain, &[(8, 8), (6, 6)]));
        assert!(set(dotted, &[(8, 8), (6, 6), (3, 7)]));
        Ok(())
    }

    #[test]
    fn center_dot_toggle_works_with_any_shape() -> Result<(), mako_mods::ConfigError> {
        let probes = [
            ("Gapped cross", (8, 8)),
            ("Square", (8, 8)),
            ("X", (8, 7)),
            ("Arrow", (8, 8)),
            ("T-shape", (8, 8)),
        ];
        for (shape, probe) in probes {
            let plain = shaped(shape, "")?;
            let dotted = shaped(shape, r#""dot":true,"dot_size":3"#)?;
            assert!(clear(plain, &[probe]), "{shape}");
            assert!(set(dotted, &[(7, 7), probe]), "{shape}");
        }
        Ok(())
    }

    #[test]
    fn t_shape_has_a_bar_and_a_stem_down_only() -> Result<(), mako_mods::ConfigError> {
        let tee = shaped("T-shape", "")?;
        assert!(set(tee, &[(3, 7), (11, 7), (7, 7), (7, 11)]));
        assert!(clear(tee, &[(2, 7), (7, 12), (7, 6), (7, 3)]));
        Ok(())
    }

    #[test]
    fn x_runs_along_both_diagonals() -> Result<(), mako_mods::ConfigError> {
        let ex = shaped("X", "")?;
        assert!(set(ex, &[(7, 7), (10, 10), (4, 4), (10, 4), (4, 10)]));
        assert!(clear(ex, &[(11, 11), (8, 7), (7, 8)]));
        Ok(())
    }

    #[test]
    fn square_is_an_outline_box() -> Result<(), mako_mods::ConfigError> {
        let square = shaped("Square", "")?;
        assert!(set(square, &[(12, 7), (2, 2), (12, 12), (7, 12)]));
        assert!(clear(square, &[(7, 7), (10, 10), (13, 7)]));
        Ok(())
    }

    #[test]
    fn arrow_points_up() -> Result<(), mako_mods::ConfigError> {
        let arrow = shaped("Arrow", "")?;
        assert!(set(arrow, &[(7, 5), (8, 6), (6, 6), (9, 7), (5, 7)]));
        assert!(clear(arrow, &[(7, 4), (7, 6), (7, 7), (11, 9)]));
        Ok(())
    }

    #[test]
    fn thicker_lines_cover_more_pixels() -> Result<(), mako_mods::ConfigError> {
        let thin = shaped("Cross", "")?;
        let thick = shaped("Cross", r#""thickness":3"#)?;
        assert!(clear(thin, &[(8, 8), (6, 6)]));
        assert!(set(thick, &[(8, 8), (6, 6), (7, 8)]));
        Ok(())
    }

    fn visible(settings: &str, context: CrosshairContext, chat: bool) -> bool {
        let Ok(config) = config(settings) else {
            return false;
        };
        Crosshair::from_config(&config).visible(context, chat)
    }

    #[test]
    fn hides_in_third_person_like_vanilla_unless_enabled() {
        let third = CrosshairContext {
            third_person: true,
            ..CrosshairContext::default()
        };
        assert!(visible("{}", CrosshairContext::default(), false));
        assert!(!visible("{}", third, false));
        assert!(visible(r#"{"third_person":true}"#, third, false));
    }

    #[test]
    fn hides_in_chat_and_spectator_only_when_enabled() {
        let spectator = CrosshairContext {
            spectator: true,
            ..CrosshairContext::default()
        };
        assert!(visible("{}", spectator, true));
        assert!(!visible(r#"{"hide_spectator":true}"#, spectator, false));
        assert!(visible(
            r#"{"hide_spectator":true}"#,
            CrosshairContext::default(),
            false
        ));
        assert!(!visible(
            r#"{"hide_in_chat":true}"#,
            CrosshairContext::default(),
            true
        ));
        assert!(visible(
            r#"{"hide_in_chat":true}"#,
            CrosshairContext::default(),
            false
        ));
    }

    #[test]
    fn highlight_changes_color_only_when_aiming_at_an_entity() -> Result<(), mako_mods::ConfigError>
    {
        let off = Crosshair::from_config(&config("{}")?);
        assert_eq!(off.current_color(true), off.color);
        let on = Crosshair::from_config(&config(
            r##"{"highlight":true,"highlight_color":"#00ff00ff"}"##,
        )?);
        assert_eq!(on.current_color(false), rgb(0xffffff));
        assert_eq!(on.current_color(true), rgb(0x00ff00));
        Ok(())
    }

    #[test]
    fn saved_drawing_wins_over_the_shape() -> Result<(), mako_mods::ConfigError> {
        let mut config = config(r#"{"shape":"Circle"}"#)?;
        config.set_crosshair_pixels(Some(CrosshairPixels::EMPTY));
        assert_eq!(
            Crosshair::from_config(&config).pixels(),
            CrosshairPixels::EMPTY
        );
        Ok(())
    }
}
