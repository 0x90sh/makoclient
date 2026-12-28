use super::quad::Quad;
use super::{Color, Ui};

/// What else the quads of a part depend on, besides what its caller draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Surroundings {
    generation: u32,
    game_font: bool,
    size: [f32; 2],
    scale: f32,
    clip: [f32; 4],
    icon_nudge: f32,
    glint: (Color, f32),
}

/// The quads of one part of the interface (the scoreboard, a list) from the last time it was drawn, see [`Ui::keep`].
/// `K` is everything the part shows.
#[derive(Debug)]
pub struct Kept<K> {
    drawn: Option<(K, Surroundings)>,
    quads: Vec<Quad>,
    blurs: bool,
}

impl<K> Default for Kept<K> {
    fn default() -> Self {
        Self {
            drawn: None,
            quads: Vec::new(),
            blurs: false,
        }
    }
}

impl Ui {
    /// Draws a part of the interface, or puts its quads from last time here again when neither `state` nor the
    /// screen changed. `state` has to name everything `draw` reads, also the font and the pictures of a resource pack.
    /// Obfuscated text changes every frame, so a part that shows some must not be drawn through this.
    pub fn keep<K: PartialEq>(
        &mut self,
        kept: &mut Kept<K>,
        state: K,
        draw: impl FnOnce(&mut Self),
    ) {
        let before = self.surroundings();
        if let Some((drawn, surroundings)) = &kept.drawn
            && *drawn == state
            && *surroundings == before
        {
            self.quads.extend_from_slice(&kept.quads);
            self.blurs |= kept.blurs;
            return;
        }
        let start = self.quads.len();
        let marks = (self.model_split, self.blur_split, self.invert.clone());
        let blurs = std::mem::take(&mut self.blurs);
        let unfinished = std::mem::take(&mut self.unfinished);
        draw(self);
        kept.blurs = self.blurs;
        self.blurs |= blurs;
        let whole = !self.unfinished;
        self.unfinished |= unfinished;
        kept.quads.clear();
        kept.drawn = None;
        // A glyph atlas that started again in between has moved the glyphs of the first quads.
        if whole
            && self.surroundings() == before
            && marks == (self.model_split, self.blur_split, self.invert.clone())
        {
            kept.quads.extend_from_slice(&self.quads[start..]);
            kept.drawn = Some((state, before));
        }
    }

    fn surroundings(&self) -> Surroundings {
        Surroundings {
            generation: self.generation,
            game_font: self.mc.is_some(),
            size: [self.width, self.height],
            scale: self.scale,
            clip: self.clip,
            icon_nudge: self.icon_nudge,
            glint: (self.glint_tint, self.item_glint.1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Weight, rgb};

    fn frame(ui: &mut Ui, kept: &mut Kept<u32>, state: u32, scale: f32) -> bool {
        let mut drawn = false;
        ui.begin(200, 200, scale);
        ui.rect(0.0, 0.0, 5.0, 5.0, rgb(0), 0.0);
        ui.keep(kept, state, |ui| {
            drawn = true;
            ui.text(10.0, 10.0, "Kept", 8.0, Weight::Regular, rgb(0xffffff));
            ui.blur_rect(1.0, 1.0, 4.0, 4.0, rgb(0), 0.0);
        });
        drawn
    }

    #[test]
    fn a_part_is_drawn_again_only_when_something_changed() {
        let mut ui = Ui::new();
        let mut kept = Kept::default();
        assert!(frame(&mut ui, &mut kept, 1, 2.0));
        let first = ui.quads.clone();
        assert!(first.len() > 2);

        assert!(!frame(&mut ui, &mut kept, 1, 2.0));
        assert_eq!(ui.quads, first);
        assert!(ui.has_blur());

        assert!(frame(&mut ui, &mut kept, 2, 2.0), "other content");
        assert!(frame(&mut ui, &mut kept, 2, 3.0), "another GUI scale");
        assert!(!frame(&mut ui, &mut kept, 2, 3.0));
        ui.reset_atlas();
        assert!(frame(&mut ui, &mut kept, 2, 3.0), "the glyphs moved");
    }

    #[test]
    fn a_part_is_kept_only_once_all_its_glyphs_are_there() {
        let mut ui = Ui::new();
        let mut kept = Kept::default();
        let mut frame = |page_read: bool| {
            let mut drawn = false;
            ui.begin(100, 100, 1.0);
            ui.keep(&mut kept, (), |ui| {
                drawn = true;
                ui.glyph_cell(7, || {
                    page_read.then_some([255; mako_assets::GLYPH_CELL_BYTES])
                });
            });
            drawn
        };
        assert!(frame(false));
        assert!(frame(false));
        assert!(frame(true));
        assert!(!frame(true));
    }

    #[test]
    fn a_part_that_splits_the_interface_is_never_kept() {
        let mut ui = Ui::new();
        let mut kept = Kept::default();
        for _ in 0..2 {
            let mut drawn = false;
            ui.begin(100, 100, 1.0);
            ui.keep(&mut kept, (), |ui| {
                drawn = true;
                ui.rect(0.0, 0.0, 5.0, 5.0, rgb(0), 0.0);
                ui.split_for_models();
            });
            assert!(drawn);
        }
    }
}
