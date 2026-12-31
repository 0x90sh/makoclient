//! The held item name above the hotbar of the 1.21.11 client, counted in client ticks.
//!
//! Measured on the real client's frames after each tick (`1.21.11-shots-held-name`): the name is
//! full from the tick a slot change is told to the server, fades from the 31st tick after it and
//! is last seen on the 38th.

use mako_protocol::v774::slot::Slot;

use crate::v774_chat::FlatSpan;

const SHOW_TICKS: u32 = 40;
const FADE_TICKS: u32 = 10;
/// The real client draws the name at alpha 51 and not at 25: text under a tenth is left out.
const LEAST_ALPHA: u32 = 26;

#[derive(Debug, Default)]
pub struct HeldName {
    seen: Slot,
    spans: Vec<FlatSpan>,
    remaining: u32,
}

impl HeldName {
    /// Runs the client ticks since the last call with the stack the name is of. `name` runs only
    /// when the stack changed, so a frame with the same item allocates nothing.
    pub fn tick(&mut self, ticks: u32, slot: &Slot, name: impl FnOnce() -> Vec<FlatSpan>) {
        if ticks == 0 {
            return;
        }
        let mut renamed = false;
        if *slot != self.seen {
            let spans = if slot.is_empty() { Vec::new() } else { name() };
            renamed = slot.item_id != self.seen.item_id || !same_text(&spans, &self.spans);
            self.seen.clone_from(slot);
            self.spans = spans;
        }
        self.remaining = if self.spans.is_empty() {
            0
        } else if renamed {
            SHOW_TICKS
        } else {
            self.remaining.saturating_sub(ticks)
        };
    }

    pub fn spans(&self) -> &[FlatSpan] {
        &self.spans
    }

    pub fn alpha(&self) -> Option<f32> {
        let alpha = (self.remaining * 256 / FADE_TICKS).min(255);
        (alpha >= LEAST_ALPHA).then_some(alpha as f32 / 255.0)
    }
}

fn same_text(a: &[FlatSpan], b: &[FlatSpan]) -> bool {
    let text = |spans: &[FlatSpan]| spans.iter().map(|span| span.text.len()).sum::<usize>();
    text(a) == text(b)
        && a.iter()
            .flat_map(|span| span.text.bytes())
            .eq(b.iter().flat_map(|span| span.text.bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(item_id: i32, count: i32) -> Slot {
        Slot {
            count,
            item_id,
            added: Vec::new(),
            removed: Vec::new(),
        }
    }

    fn span(text: &str) -> Vec<FlatSpan> {
        vec![FlatSpan {
            text: text.to_string(),
            color: 0xffffff,
            bold: false,
            marks: 0,
            events: None,
            look: None,
        }]
    }

    #[test]
    fn the_name_is_built_only_when_the_stack_changes() {
        let mut held = HeldName::default();
        let mut builds = 0;
        for slot in [stack(1, 1), stack(1, 1), stack(2, 1), stack(2, 1)] {
            held.tick(1, &slot, || {
                builds += 1;
                span("Item")
            });
        }
        assert_eq!(builds, 2);
        held.tick(1, &Slot::empty(), || panic!("an empty hand has no name"));
        assert_eq!(held.alpha(), None);
    }

    #[test]
    fn nothing_changes_between_ticks() {
        let mut held = HeldName::default();
        held.tick(0, &stack(1, 1), || span("Item"));
        assert_eq!(held.alpha(), None);
        held.tick(1, &stack(1, 1), || span("Item"));
        held.tick(35, &stack(1, 1), || span("Item"));
        let alpha = held.alpha();
        held.tick(0, &stack(1, 1), || span("Item"));
        assert_eq!(held.alpha(), alpha);
    }

    /// `same_item`: another stack of the item with the same name does not start the name again;
    /// a custom name does, and so does the same item after an empty slot.
    #[test]
    fn only_another_item_or_name_starts_again() {
        let mut held = HeldName::default();
        held.tick(1, &stack(1, 5), || span("Apple"));
        held.tick(20, &stack(1, 5), || span("Apple"));
        held.tick(1, &stack(1, 3), || span("Apple"));
        held.tick(18, &stack(1, 3), || span("Apple"));
        assert_eq!(held.alpha(), None);
        held.tick(1, &Slot::empty(), Vec::new);
        held.tick(1, &stack(1, 3), || span("Apple"));
        assert_eq!(held.alpha(), Some(1.0));
        held.tick(50, &stack(1, 3), || span("Apple"));
        assert_eq!(held.alpha(), None);
        held.tick(1, &stack(1, 5), || span("Snack"));
        assert_eq!(held.alpha(), Some(1.0));
    }
}
