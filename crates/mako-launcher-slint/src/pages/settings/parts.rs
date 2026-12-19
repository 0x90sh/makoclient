//! The Theme Studio's part controls (`ui/studio_parts.slint`): colours, sizes, effects and the font of the
//! launcher's parts. This file only copies the draft's choices into the window and turns the window's callbacks
//! into `PartEdit`s; the draft itself is `editor::Extras`.

use mako_mods::FONT_FAMILIES;
use slint::{Color, ComponentHandle, ModelRc, VecModel};

use super::editor::{self, Extras, PartColor, PartEdit, PartNumber};
use crate::ui::{AppWindow, PartColorRow, PartNumberRow, PartSwatch, StudioParts};

/// The value a size or strength starts at when the player presses "Set".
const fn start(number: PartNumber) -> i32 {
    match number {
        PartNumber::ButtonRadius => 8,
        PartNumber::CardRadius => 14,
        PartNumber::TopBarOpacity | PartNumber::SidebarOpacity => 85,
        PartNumber::Blur => 8,
        PartNumber::Vignette => 40,
        PartNumber::Pan => 30,
    }
}

const fn suffix(number: PartNumber) -> &'static str {
    match number {
        PartNumber::ButtonRadius | PartNumber::CardRadius | PartNumber::Blur => "px",
        _ => "%",
    }
}

fn color(rgb: u32) -> Color {
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Copies the draft's part choices into the window. Main thread only.
pub fn show(app: &AppWindow, extras: &Extras) {
    let state = app.global::<StudioParts>();
    let colors: Vec<PartColorRow> = PartColor::ALL
        .into_iter()
        .map(|part| {
            let value = extras.color(part);
            PartColorRow {
                hex: value.map(editor::hex).unwrap_or_default().into(),
                color: color(value.unwrap_or(0)),
                set: value.is_some(),
            }
        })
        .collect();
    state.set_colors(ModelRc::new(VecModel::from(colors)));
    let numbers: Vec<PartNumberRow> = PartNumber::ALL
        .into_iter()
        .map(|number| PartNumberRow {
            value: extras
                .number(number)
                .map_or(-1, |value| (value * number.scale()).round() as i32),
            maximum: (number.max() * number.scale()).round() as i32,
            suffix: suffix(number).into(),
            start: start(number),
        })
        .collect();
    state.set_numbers(ModelRc::new(VecModel::from(numbers)));
    state.set_font(extras.font.map_or(0, |font| font as i32 + 1));
}

/// The swatches: the main colours of the background picture first, then a light and a dark text colour and the
/// accent swatches.
pub fn show_swatches(app: &AppWindow, picture: &[u32]) {
    let swatches: Vec<PartSwatch> = picture
        .iter()
        .copied()
        .chain([editor::TEXT_LIGHT, editor::TEXT_DARK])
        .chain(editor::SWATCHES.into_iter().take(5))
        .map(|rgb| PartSwatch {
            color: color(rgb),
            hex: editor::hex(rgb).into(),
        })
        .collect();
    app.global::<StudioParts>()
        .set_swatches(ModelRc::new(VecModel::from(swatches)));
}

/// Connects the window's callbacks. `edit` gets every change; `error` a message for a colour that is not one;
/// `from_picture` runs when the player asks for colours from the background.
pub fn connect(
    app: &AppWindow,
    edit: impl Fn(PartEdit) + Clone + 'static,
    error: impl Fn(&str) + 'static,
    from_picture: impl Fn() + 'static,
) {
    let state = app.global::<StudioParts>();
    let fonts: Vec<slint::SharedString> = std::iter::once("Default")
        .chain(FONT_FAMILIES)
        .map(Into::into)
        .collect();
    state.set_fonts(ModelRc::new(VecModel::from(fonts)));
    show(app, &Extras::default());
    show_swatches(app, &[]);
    state.on_color({
        let edit = edit.clone();
        move |index, text| {
            let Some(part) = PartColor::from_index(index) else {
                return;
            };
            let text = text.trim();
            if text.is_empty() {
                edit(PartEdit::Color(part, None));
            } else if let Some(rgb) = editor::parse_hex(text) {
                edit(PartEdit::Color(part, Some(rgb)));
            } else {
                error("Type a colour like #e0508a, or leave it empty for Auto.");
            }
        }
    });
    state.on_number({
        let edit = edit.clone();
        move |index, value| {
            if let Some(number) = PartNumber::from_index(index) {
                edit(PartEdit::Number(
                    number,
                    (value >= 0).then(|| value as f32 / number.scale()),
                ));
            }
        }
    });
    state.on_font_picked(move |index| {
        edit(PartEdit::Font(usize::try_from(index - 1).ok()));
    });
    state.on_from_picture(from_picture);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_starts_inside_its_range() {
        for number in PartNumber::ALL {
            let maximum = (number.max() * number.scale()).round() as i32;
            assert!((0..=maximum).contains(&start(number)), "{number:?}");
        }
    }
}
