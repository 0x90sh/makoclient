//! Readability check for the Theme Studio: text against what is behind it, as WCAG's contrast ratio. It runs on
//! the worker thread that builds the preview, once for each draft that is shown, and hands the window a short list
//! of problems. It is pure arithmetic on a few colours and the picture's luminance grid (`contrast.rs`); nothing
//! here runs per frame and nothing touches the disk.
//!
//! What is checked: the main, dim and nav text against the colours behind them, the button text against the
//! button's normal, hover and pressed colours, and (when the theme sets its own text colour over the picture)
//! that colour against the picture under each text area of the window. Below 4.5:1 is a problem for body text,
//! below 3:1 for large text (page titles).

use mako_mods::{LauncherParts, LauncherTheme};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::appearance::Look;
use crate::contrast::{self, Area, Grid, LIGHT_MUTED, MIN_CONTRAST};
use crate::ui::{AppWindow, ContrastRow, StudioIssues};
use mako_mods::picture_contrast::DARK_MUTED;

/// WCAG AA for body text.
pub const BODY: f32 = MIN_CONTRAST;
/// WCAG AA for large text (a page title).
pub const LARGE: f32 = 3.0;
/// The window colour a part's own colour is blended over (`theme_parts::BEHIND`).
const BEHIND: u32 = 0x111317;
/// The launcher's default size, which the Studio's preview shows.
pub const PREVIEW_SIZE: (f32, f32) = (1180.0, 780.0);
/// At most this many problems are listed.
const MAX_ISSUES: usize = 12;

/// The colour a problem is fixed by changing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Text,
    TextDim,
    /// The text on buttons (`Text on accent`).
    ButtonText,
    TopBar,
    Sidebar,
    /// The colour of text over the picture.
    PictureText,
}

impl Target {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::TextDim,
        Self::ButtonText,
        Self::TopBar,
        Self::Sidebar,
        Self::PictureText,
    ];

    pub fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index)
            .ok()
            .and_then(|index| Self::ALL.get(index))
            .copied()
    }

    pub fn index(self) -> i32 {
        Self::ALL
            .iter()
            .position(|target| *target == self)
            .unwrap_or(0) as i32
    }
}

/// The part of the preview a problem is marked on (`StudioIssues` in `ui/pick.slint`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Text,
    TopBar,
    Buttons,
}

/// What a fix does: set the colour, or hand the choice back to the launcher (Auto, which picks light or dark
/// text itself and shades the picture where needed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    Colour(u32),
    Auto,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub what: String,
    pub ratio: f32,
    pub needed: f32,
    pub target: Target,
    pub mark: Mark,
    pub fix: Fix,
}

impl Issue {
    pub fn detail(&self) -> String {
        format!("{:.1}:1, needs {:.1}:1", self.ratio, self.needed)
    }
}

/// WCAG contrast ratio of two 0xRRGGBB colours.
pub fn ratio(a: u32, b: u32) -> f32 {
    contrast::contrast(contrast::luminance_of(a), contrast::luminance_of(b))
}

fn channels(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

fn pack([r, g, b]: [f32; 3]) -> u32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    byte(r) << 16 | byte(g) << 8 | byte(b)
}

/// Hue (degrees), saturation and lightness, all HSL.
fn to_hsl(rgb: u32) -> (f32, f32, f32) {
    let [r, g, b] = channels(rgb);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (max + min) / 2.0;
    let delta = max - min;
    if delta < 1e-6 {
        return (0.0, 0.0, lightness);
    }
    let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    (hue * 60.0, saturation, lightness)
}

fn from_hsl(hue: f32, saturation: f32, lightness: f32) -> u32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    pack([r + m, g + m, b + m])
}

/// The colour `rgb` laid over `behind` at `opacity` (0 to 1).
fn blend(rgb: u32, opacity: f32, behind: u32) -> u32 {
    let (a, b) = (channels(rgb), channels(behind));
    pack([0, 1, 2].map(|i| a[i] * opacity + b[i] * (1.0 - opacity)))
}

/// The lowest contrast of `fg` against any of `backgrounds`.
fn worst(fg: u32, backgrounds: &[u32]) -> f32 {
    backgrounds
        .iter()
        .map(|background| ratio(fg, *background))
        .fold(f32::INFINITY, f32::min)
}

/// `fg` moved in lightness (hue and saturation kept) toward black or white, whichever reads better, until it has
/// `needed` contrast against every background. `None` when even black or white does not.
pub fn nudge(fg: u32, backgrounds: &[u32], needed: f32) -> Option<u32> {
    if worst(fg, backgrounds) >= needed {
        return Some(fg);
    }
    let (hue, saturation, lightness) = to_hsl(fg);
    let toward = |end: f32| -> Option<u32> {
        let steps = 100;
        (1..=steps)
            .map(|step| {
                let t = step as f32 / steps as f32;
                from_hsl(hue, saturation, lightness + (end - lightness) * t)
            })
            .find(|candidate| worst(*candidate, backgrounds) >= needed)
    };
    // The nearer fix wins when both directions work.
    let lighter = toward(1.0);
    let darker = toward(0.0);
    match (lighter, darker) {
        (Some(a), Some(b)) => {
            let distance = |c: u32| (to_hsl(c).2 - lightness).abs();
            Some(if distance(a) <= distance(b) { a } else { b })
        }
        (a, b) => a.or(b),
    }
}

/// A bar or menu colour (blended at `opacity` over the window colour) moved until the launcher's light or dark
/// ink reads on it. The launcher picks the better of the two inks for such a colour (`theme_parts::ink_for`).
fn nudge_backing(rgb: u32, opacity: f32, needed: f32) -> Option<u32> {
    let reads = |colour: u32| backing_ratio(colour, opacity) >= needed;
    if reads(rgb) {
        return Some(rgb);
    }
    let (hue, saturation, lightness) = to_hsl(rgb);
    let toward = |end: f32| {
        (1..=100)
            .map(|step| {
                from_hsl(
                    hue,
                    saturation,
                    lightness + (end - lightness) * step as f32 / 100.0,
                )
            })
            .find(|candidate| reads(*candidate))
    };
    match (toward(1.0), toward(0.0)) {
        (Some(a), Some(b)) => {
            let distance = |c: u32| (to_hsl(c).2 - lightness).abs();
            Some(if distance(a) <= distance(b) { a } else { b })
        }
        (a, b) => a.or(b),
    }
}

/// The contrast the better of the two inks has on a bar or menu colour.
fn backing_ratio(rgb: u32, opacity: f32) -> f32 {
    let shown = blend(rgb, opacity, BEHIND);
    ratio(shown, LIGHT_MUTED).max(ratio(shown, DARK_MUTED))
}

/// Everything the check reads of a theme as it will be shown.
pub struct Input<'a> {
    pub look: &'a Look,
    pub parts: &'a LauncherParts,
    /// The theme's own colour for text over the picture (`None`: the launcher picks and shades).
    pub picture_text: Option<u32>,
    /// The picture, when the theme has one.
    pub grid: Option<&'a Grid>,
    pub size: (f32, f32),
}

impl<'a> Input<'a> {
    pub fn new(launcher: &'a LauncherTheme, look: &'a Look, grid: Option<&'a Grid>) -> Self {
        Self {
            look,
            parts: &launcher.parts,
            picture_text: launcher.palette.picture_text,
            grid,
            size: PREVIEW_SIZE,
        }
    }
}

/// The problems of a theme, worst first. Empty when everything reads.
pub fn check(input: &Input<'_>) -> Vec<Issue> {
    let look = input.look;
    let mut issues = Vec::new();
    let mut add = |issue: Issue| {
        if issue.ratio < issue.needed && issues.len() < MAX_ISSUES {
            issues.push(issue);
        }
    };

    // The window colour: with a gradient, both ends.
    let window: Vec<u32> = match look.gradient {
        Some((from, to, _)) => vec![from, to],
        None => vec![look.bg],
    };
    // Cards: the surface colour at its opacity over the window.
    let card = blend(look.surface, f32::from(look.panel_alpha) / 255.0, look.bg);
    let mut text_backs = vec![card];
    let mut dim_backs = vec![card];
    if input.grid.is_none() {
        // Without a picture the text also sits straight on the window.
        text_backs.extend(&window);
        dim_backs.extend(&window);
    }
    let text_ratio = worst(look.text, &text_backs);
    let dim_ratio = worst(look.muted, &dim_backs);
    for (what, ratio, target, colour, backs) in [
        (
            "Main text",
            text_ratio,
            Target::Text,
            look.text,
            &text_backs,
        ),
        (
            "Dim text",
            dim_ratio,
            Target::TextDim,
            look.muted,
            &dim_backs,
        ),
    ] {
        add(Issue {
            what: what.into(),
            ratio,
            needed: BODY,
            target,
            mark: Mark::Text,
            fix: nudge(colour, backs, BODY).map_or(Fix::Auto, Fix::Colour),
        });
    }

    // Nav text: the top bar and the side menu, when they have a colour of their own.
    for (what, part, target, mark) in [
        (
            "Nav text",
            &input.parts.top_bar,
            Target::TopBar,
            Mark::TopBar,
        ),
        (
            "Menu text",
            &input.parts.sidebar,
            Target::Sidebar,
            Mark::Text,
        ),
    ] {
        let Some(bg) = part.bg else { continue };
        let opacity = part.opacity.unwrap_or(1.0);
        // A mostly clear colour leaves the picture behind it to decide (`theme_parts::ink_for`).
        if opacity < 0.5 {
            continue;
        }
        add(Issue {
            what: what.into(),
            ratio: backing_ratio(bg, opacity),
            needed: BODY,
            target,
            mark,
            fix: nudge_backing(bg, opacity, BODY).map_or(Fix::Auto, Fix::Colour),
        });
    }

    // Button text on the button's three states, the way `ThemeParts` in `ui/theme.slint` works them out. A
    // label is short and semibold, so it is held to the 3:1 of large text (the launcher's own blue with white
    // text is 4.3:1 and the preset accents go lower).
    let button = &input.parts.button;
    let text = button.text.unwrap_or(0xffffff);
    let normal = button.bg.unwrap_or(look.accent);
    let hover = button.hover.unwrap_or_else(|| match button.bg {
        Some(bg) => brighter(bg, 0.15),
        None => look.accent_hover,
    });
    let pressed = button.pressed.unwrap_or_else(|| match button.bg {
        Some(bg) => darker(bg, 0.15),
        None => look.accent,
    });
    let states = [normal, hover, pressed];
    for (state, background) in [("", normal), (" on hover", hover), (" pressed", pressed)] {
        add(Issue {
            what: format!("Button text{state}"),
            ratio: ratio(text, background),
            needed: LARGE,
            target: Target::ButtonText,
            mark: Mark::Buttons,
            // The one text colour has to read on all three, so the fix is worked out for all of them.
            fix: nudge(text, &states, LARGE).map_or(Fix::Auto, Fix::Colour),
        });
    }

    // Text over the picture, in a colour the theme chose. Auto needs no check: the launcher picks light or
    // dark per area and shades the picture where that is not enough.
    if let (Some(grid), Some(ink)) = (input.grid, input.picture_text) {
        let (width, height) = input.size;
        let mut lowest: Option<(f32, f32)> = None;
        let mut all = Vec::new();
        for (index, area) in contrast::areas(width, height).into_iter().enumerate() {
            let backs = backdrops(grid, width, height, area);
            all.extend(backs.iter().copied());
            // The first area is the top bar (dark glass); the second holds the page title (large text).
            if index == 0 {
                continue;
            }
            let needed = if index == 1 { LARGE } else { BODY };
            let got = backs
                .iter()
                .map(|back| contrast::contrast(contrast::luminance_of(ink), *back))
                .fold(f32::INFINITY, f32::min);
            if got < needed && lowest.is_none_or(|(ratio, _)| got < ratio) {
                lowest = Some((got, needed));
            }
        }
        if let Some((ratio, needed)) = lowest {
            let fix = nudge_over_picture(ink, &all, needed).map_or(Fix::Auto, Fix::Colour);
            add(Issue {
                what: "Text over picture".into(),
                ratio,
                needed,
                target: Target::PictureText,
                mark: Mark::Text,
                fix,
            });
        }
    }
    issues.sort_by(|a, b| (a.ratio / a.needed).total_cmp(&(b.ratio / b.needed)));
    issues
}

/// The backdrop luminance a text colour must beat in `area`: the lightest and the darkest cells under it, with a
/// few specks ignored as `Grid::pick_with` does.
fn backdrops(grid: &Grid, width: f32, height: f32, area: Area) -> [f32; 2] {
    let mut values = grid.under(width, height, area);
    if values.is_empty() {
        return [0.0, 0.0];
    }
    values.sort_by(f32::total_cmp);
    let last = values.len() - 1;
    let specks = last / 20;
    [values[specks], values[last - specks]]
}

/// A text colour over a picture whose cells run from dark to light: only a colour that reads on the darkest and the
/// lightest cell of every area works, which is rare, so the answer is often "use Auto".
fn nudge_over_picture(ink: u32, luminances: &[f32], needed: f32) -> Option<u32> {
    let reads = |colour: u32| {
        let lum = contrast::luminance_of(colour);
        luminances
            .iter()
            .all(|back| contrast::contrast(lum, *back) >= needed)
    };
    if reads(ink) {
        return Some(ink);
    }
    let (hue, saturation, lightness) = to_hsl(ink);
    [1.0, 0.0]
        .into_iter()
        .filter_map(|end| {
            (1..=100)
                .map(|step| {
                    from_hsl(
                        hue,
                        saturation,
                        lightness + (end - lightness) * step as f32 / 100.0,
                    )
                })
                .find(|candidate| reads(*candidate))
        })
        .min_by(|a, b| {
            (to_hsl(*a).2 - lightness)
                .abs()
                .total_cmp(&(to_hsl(*b).2 - lightness).abs())
        })
}

/// Slint's `brighter` and `darker` on a colour (value in HSV scaled by 1 + factor, or divided by it).
fn brighter(rgb: u32, factor: f32) -> u32 {
    scale_value(rgb, 1.0 + factor)
}

fn darker(rgb: u32, factor: f32) -> u32 {
    scale_value(rgb, 1.0 / (1.0 + factor))
}

fn scale_value(rgb: u32, scale: f32) -> u32 {
    let [r, g, b] = channels(rgb);
    pack([r * scale, g * scale, b * scale])
}

/// Which parts the list marks in the preview.
pub fn marks(issues: &[Issue]) -> [bool; 3] {
    let has = |mark| issues.iter().any(|issue| issue.mark == mark);
    [has(Mark::Text), has(Mark::TopBar), has(Mark::Buttons)]
}

/// Copies the problems into the window's `StudioIssues`. Main thread only.
pub fn show(app: &AppWindow, issues: &[Issue]) {
    let state = app.global::<StudioIssues>();
    let rows: Vec<ContrastRow> = issues
        .iter()
        .map(|issue| ContrastRow {
            what: issue.what.as_str().into(),
            detail: issue.detail().into(),
            target: issue.target.index(),
            rgb: match issue.fix {
                Fix::Colour(rgb) => rgb as i32,
                Fix::Auto => -1,
            },
        })
        .collect();
    state.set_count(rows.len() as i32);
    state.set_rows(ModelRc::new(VecModel::from(rows)));
    let [text, top_bar, buttons] = marks(issues);
    state.set_bad_text(text);
    state.set_bad_top_bar(top_bar);
    state.set_bad_buttons(buttons);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_mods::{LauncherButton, LauncherPart};

    fn issues_of(launcher: &LauncherTheme) -> Vec<Issue> {
        let look = Look::from_theme(launcher);
        check(&Input::new(launcher, &look, None))
    }

    #[test]
    fn the_ratio_is_wcag_s() {
        assert!((ratio(0x000000, 0xffffff) - 21.0).abs() < 1e-3);
        assert!((ratio(0x777777, 0xffffff) - 4.48).abs() < 0.01);
        assert!((ratio(0x123456, 0x123456) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_default_look_reads() {
        assert!(issues_of(&LauncherTheme::default()).is_empty());
    }

    #[test]
    fn dim_text_that_matches_the_window_is_found_and_fixed_keeping_its_hue() {
        let mut launcher = LauncherTheme::default();
        launcher.palette.text_dim = Some(0x1a2230);
        let issues = issues_of(&launcher);
        let dim = issues.iter().find(|i| i.target == Target::TextDim).unwrap();
        assert!(dim.ratio < BODY);
        let Fix::Colour(fixed) = dim.fix else {
            panic!("a colour fix");
        };
        assert!(ratio(fixed, 0x07090d) >= BODY);
        assert!(ratio(fixed, 0x0e1116) >= BODY);
        // Still bluish: the blue channel stays the largest.
        let [r, g, b] = channels(fixed);
        assert!(b >= g && g >= r);
        // And with the fix in place, nothing is left.
        launcher.palette.text_dim = Some(fixed);
        assert!(issues_of(&launcher).is_empty());
    }

    #[test]
    fn button_text_is_checked_on_all_three_states_and_one_fix_serves_them_all() {
        let mut launcher = LauncherTheme::default();
        launcher.parts.button = LauncherButton {
            bg: Some(0xf2e6a0),
            text: Some(0xffffff),
            ..LauncherButton::default()
        };
        let issues = issues_of(&launcher);
        let buttons: Vec<_> = issues
            .iter()
            .filter(|i| i.target == Target::ButtonText)
            .collect();
        assert!(buttons.len() >= 2, "normal and hover fail on a pale button");
        let Fix::Colour(fixed) = buttons[0].fix else {
            panic!("a colour fix");
        };
        launcher.parts.button.text = Some(fixed);
        assert!(
            issues_of(&launcher)
                .iter()
                .all(|i| i.target != Target::ButtonText)
        );
    }

    #[test]
    fn a_mid_tone_bar_is_a_problem_and_a_clear_one_is_left_to_the_picture() {
        let mut launcher = LauncherTheme::default();
        launcher.parts.top_bar = LauncherPart {
            bg: Some(0x7a7a7a),
            ..LauncherPart::default()
        };
        let issues = issues_of(&launcher);
        let bar = issues.iter().find(|i| i.target == Target::TopBar).unwrap();
        let Fix::Colour(fixed) = bar.fix else {
            panic!("a colour fix");
        };
        assert!(backing_ratio(fixed, 1.0) >= BODY);
        launcher.parts.top_bar.opacity = Some(0.3);
        assert!(
            issues_of(&launcher)
                .iter()
                .all(|i| i.target != Target::TopBar)
        );
    }

    #[test]
    fn nudge_fails_cleanly_when_no_colour_reads() {
        // One background is black and another white: the best grey has 4.58:1 on both, so 5:1 cannot be met.
        assert_eq!(nudge(0x808080, &[0x000000, 0xffffff], 5.0), None);
        assert!(nudge(0x808080, &[0x000000, 0xffffff], BODY).is_some());
        // Already fine: unchanged.
        assert_eq!(nudge(0xffffff, &[0x000000], BODY), Some(0xffffff));
    }

    #[test]
    fn text_over_a_picture_uses_the_grid_and_only_for_a_chosen_colour() {
        // A bright picture with white text of the theme's choice.
        let pixels = vec![235u8; 64 * 64 * 4];
        let grid = Grid::from_rgba(64, 64, &pixels, 0.0, 0x07090d, false).unwrap();
        let mut launcher = LauncherTheme::default();
        launcher.palette.picture_text = Some(0xffffff);
        let look = Look::from_theme(&launcher);
        let issues = check(&Input::new(&launcher, &look, Some(&grid)));
        let over = issues
            .iter()
            .find(|i| i.target == Target::PictureText)
            .unwrap();
        assert!(over.ratio < LARGE);
        // Dark text is fine there.
        launcher.palette.picture_text = Some(0x101010);
        let look = Look::from_theme(&launcher);
        assert!(
            check(&Input::new(&launcher, &look, Some(&grid)))
                .iter()
                .all(|i| i.target != Target::PictureText)
        );
        // Auto is never checked: the launcher picks and shades.
        launcher.palette.picture_text = None;
        let look = Look::from_theme(&launcher);
        assert!(
            check(&Input::new(&launcher, &look, Some(&grid)))
                .iter()
                .all(|i| i.target != Target::PictureText)
        );
    }

    #[test]
    fn the_list_is_worst_first_and_the_targets_round_trip() {
        let mut launcher = LauncherTheme::default();
        launcher.palette.text = Some(0x0e1116);
        launcher.palette.text_dim = Some(0x2a3340);
        let issues = issues_of(&launcher);
        assert!(issues.len() >= 2);
        assert!(
            issues
                .windows(2)
                .all(|pair| pair[0].ratio / pair[0].needed <= pair[1].ratio / pair[1].needed)
        );
        for target in Target::ALL {
            assert_eq!(Target::from_index(target.index()), Some(target));
        }
        assert_eq!(Target::from_index(-1), None);
    }

    #[test]
    fn the_check_follows_the_variant_being_shown() {
        use mako_mods::{LauncherVariant, LauncherVariants, SchemeMode};
        let mut light = LauncherVariant::default();
        light.palette.text_dim = Some(0x1a2230);
        let launcher = LauncherTheme {
            variants: Some(LauncherVariants {
                mode: SchemeMode::System,
                light,
                dark: LauncherVariant::default(),
            }),
            ..LauncherTheme::default()
        };
        // The preview resolves the edited variant first (`theme_art::scheme_of`), then checks it.
        assert!(issues_of(&launcher.resolved(true)).is_empty());
        assert!(
            issues_of(&launcher.resolved(false))
                .iter()
                .any(|i| i.target == Target::TextDim)
        );
    }

    #[test]
    fn hsl_round_trips() {
        for rgb in [0x000000, 0xffffff, 0xe0508a, 0x14a7b8, 0x808080, 0x2fbf71] {
            let (h, s, l) = to_hsl(rgb);
            let back = from_hsl(h, s, l);
            for shift in [16, 8, 0] {
                let a = ((rgb >> shift) & 0xff) as i32;
                let b = ((back >> shift) & 0xff) as i32;
                assert!((a - b).abs() <= 1, "{rgb:06x} -> {back:06x}");
            }
        }
    }
}
