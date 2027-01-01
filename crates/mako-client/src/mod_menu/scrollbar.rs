//! The menu's scroll bars: drawing, dragging them with the mouse and paging with the keyboard.

use super::{Hit, ModMenu, Rect, Ui, Viewport};
use crate::smooth_scroll::SmoothScroll;

const GRAB_W: f32 = 6.0;
/// A page keeps a little of the old one in sight.
const PAGE: f32 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scroller {
    Grid,
    List,
    Packs,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Bar {
    which: Scroller,
    track: Rect,
    thumb: f32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct BarDrag {
    which: Scroller,
    /// How far below the top of the thumb the mouse took hold of it.
    held: f32,
}

impl ModMenu {
    fn scroller(&mut self, which: Scroller) -> &mut SmoothScroll {
        match which {
            Scroller::Grid => &mut self.grid_scroll,
            Scroller::List => &mut self.list_scroll,
            Scroller::Packs => &mut self.shaders.pack_scroll,
        }
    }

    pub(super) fn scrollbar(&mut self, ui: &mut Ui, track: Rect, which: Scroller, content: f32) {
        let scroll = *self.scroller(which);
        if scroll.max() <= 0.0 || content <= 0.0 {
            return;
        }
        ui.rect(track.x, track.y, track.w, track.h, self.palette.card, 1.25);
        let span = (track.h * (content - scroll.max()) / content).max(12.0);
        let offset = (track.h - span) * (scroll.offset() / scroll.max()).clamp(0.0, 1.0);
        ui.rect(
            track.x,
            track.y + offset,
            track.w,
            span,
            self.palette.accent,
            1.25,
        );
        self.bars.push(Bar {
            which,
            track,
            thumb: span,
        });
        let grab = Rect::new(track.x + track.w - GRAB_W, track.y, GRAB_W, track.h);
        self.push(grab, Hit::ScrollBar(which));
    }

    /// The thumb follows the mouse from where it was taken; a press on the track beside it
    /// brings the middle of the thumb there first.
    pub(super) fn grab_bar(&mut self, which: Scroller, view: Viewport) {
        let Some(bar) = self
            .bars
            .iter()
            .rev()
            .find(|bar| bar.which == which)
            .copied()
        else {
            return;
        };
        let scroll = *self.scroller(which);
        let share = scroll.offset() / scroll.max().max(f32::EPSILON);
        let top = bar.track.y + (bar.track.h - bar.thumb) * share.clamp(0.0, 1.0);
        let y = self.menu_point(view).1;
        let held = if (top..top + bar.thumb).contains(&y) {
            y - top
        } else {
            bar.thumb / 2.0
        };
        self.bar_drag = Some(BarDrag { which, held });
        self.drag_bar(view);
    }

    pub(super) fn drag_bar(&mut self, view: Viewport) {
        let Some(BarDrag { which, held }) = self.bar_drag else {
            return;
        };
        let Some(bar) = self
            .bars
            .iter()
            .rev()
            .find(|bar| bar.which == which)
            .copied()
        else {
            return;
        };
        let y = self.menu_point(view).1;
        let share = (y - held - bar.track.y) / (bar.track.h - bar.thumb).max(1.0);
        let scroll = self.scroller(which);
        scroll.jump(share.clamp(0.0, 1.0) * scroll.max());
    }

    /// Page Up and Page Down move the page's own list, not the shader pack list inside it.
    pub(super) fn page_scroll(&mut self, down: bool) {
        let Some(bar) = self.bars.iter().find(|bar| bar.which != Scroller::Packs) else {
            return;
        };
        let (which, page) = (bar.which, bar.track.h * PAGE);
        self.scroller(which).by(if down { page } else { -page });
        self.focus = None;
        self.picker = None;
    }
}
