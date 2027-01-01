//! The chat line for everybody when a player finishes an advancement.

use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::screens::clientbound::{FRAME_CHALLENGE, FRAME_GOAL};

use super::super::commands::{compound, string};
use super::Advancements;

impl Advancements {
    /// The chat line when `player` finishes `id`; `None` when it has none.
    pub fn announcement(&self, id: &str, player: Nbt) -> Option<Nbt> {
        let entry = self.entry(id).filter(|entry| entry.announced)?;
        let display = entry.wire.display.as_ref()?;
        let (key, color) = match display.frame {
            FRAME_CHALLENGE => ("chat.type.advancement.challenge", "dark_purple"),
            FRAME_GOAL => ("chat.type.advancement.goal", "green"),
            _ => ("chat.type.advancement.task", "green"),
        };
        // All entries of an NBT list are of one kind.
        let line_break = match &display.description {
            Nbt::Compound(_) => compound(vec![("", string("\n"))]),
            _ => string("\n"),
        };
        let about = vec![line_break, display.description.clone()];
        let hover = styled(
            &display.title,
            vec![("color", string(color)), ("extra", Nbt::List(about))],
        );
        let hover = compound(vec![("action", string("show_text")), ("value", hover)]);
        let title = styled(&display.title, vec![("hover_event", hover)]);
        let title = compound(vec![
            ("translate", string("chat.square_brackets")),
            ("color", string(color)),
            ("with", Nbt::List(vec![title])),
        ]);
        Some(compound(vec![
            ("translate", string(key)),
            ("with", Nbt::List(vec![player, title])),
        ]))
    }
}

fn styled(text: &Nbt, more: Vec<(&str, Nbt)>) -> Nbt {
    let mut fields = match text {
        Nbt::Compound(fields) => fields.clone(),
        text => vec![("text".into(), text.clone())],
    };
    fields.retain(|(name, _)| more.iter().all(|(other, _)| *other != name.as_str()));
    fields.extend(more.into_iter().map(|(name, value)| (name.into(), value)));
    Nbt::Compound(fields)
}
