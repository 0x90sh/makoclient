//! The order in which the real client writes the fields of a compound it sends.
//!
//! It does not keep the server's order. Fitted to 24 recorded clicks with up to 48 fields
//! (`click_orders`, `click_dynamic_orders` in `scenarios/1.21.11-network`, Oracle traces run
//! 52133064866): the fields come as a `java.util.HashMap` that was filled in the order received
//! would give them. The string hash, the 16 places and twice as many whenever three quarters are
//! taken are in the Java API documentation. Its upper half mixed in by the shift, the place being
//! the hash cut to the number of places, and fields in one place keeping their order are not; the
//! clicks confirm them.

use super::nbt::Nbt;

fn hash(name: &str) -> u32 {
    let hash = name.encode_utf16().fold(0_u32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(u32::from(unit))
    });
    hash ^ (hash >> 16)
}

/// The same tag with the fields of every compound as the real client writes them.
pub fn as_sent(tag: &Nbt) -> Nbt {
    match tag {
        Nbt::List(items) => Nbt::List(items.iter().map(as_sent).collect()),
        Nbt::Compound(fields) => {
            let mut places = 16;
            while fields.len() > places / 4 * 3 {
                places *= 2;
            }
            let mut fields: Vec<_> = fields
                .iter()
                .map(|(name, value)| (hash(name) as usize & (places - 1), name, value))
                .collect();
            fields.sort_by_key(|(place, _, _)| *place);
            Nbt::Compound(
                fields
                    .into_iter()
                    .map(|(_, name, value)| (name.clone(), as_sent(value)))
                    .collect(),
            )
        }
        other => other.clone(),
    }
}
