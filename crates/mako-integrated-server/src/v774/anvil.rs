//! What the server alone decides about an anvil: names and wear. What it makes and asks is in
//! `mako_world_v774::menu_results`, which the client uses as well. The numbers are measured
//! (`tools/server-probe/anvil.py`, run 53178996359 for names and run 53183404110 for the wear).

use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::menu_results::AnvilName;

/// How often a taken result makes the anvil worse: 2,176 times in 18,000.
pub const WEAR_CHANCE: f64 = 0.12;
/// In units of UTF-16.
const LONGEST_NAME: usize = 50;

/// A name as it arrives in the name field; `None` for one that is too long and changes nothing.
pub fn typed_name(text: &str) -> Option<String> {
    let kept = |c: &char| !matches!(c, '\0'..' ' | '\u{7f}' | '\u{a7}');
    let name: String = text.chars().filter(kept).collect();
    (name.encode_utf16().count() <= LONGEST_NAME).then_some(name)
}

/// What the name field makes of the stack's name.
pub fn name_for(stack: &Slot, typed: &str) -> AnvilName {
    let own = stack.added.iter().find_map(|component| match component {
        DataComponent::CustomName(name) => Some(name.plain_text()),
        _ => None,
    });
    if typed.trim().is_empty() {
        AnvilName::Remove
    } else if own.as_deref() == Some(typed) {
        AnvilName::Keep
    } else {
        AnvilName::Give(typed.to_owned())
    }
}

/// What the block becomes when it gets worse; `None` when it breaks.
pub fn next_stage(block: &str) -> Option<&'static str> {
    match block {
        "anvil" => Some("minecraft:chipped_anvil"),
        "chipped_anvil" => Some("minecraft:damaged_anvil"),
        _ => None,
    }
}
