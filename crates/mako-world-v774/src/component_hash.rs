//! The hashes of data components that a click packet carries for the stacks
//! it describes: CRC-32C over a typed encoding of the component's value.
//!
//! The encoding was found by matching recorded 1.21.11 click packets
//! (`mako-difftest`, `1.21.11-inventory` and `1.21.11-item-hashes`): each value
//! starts with a type tag byte (map start 2, map end 3, list start 4, list end
//! 5, byte 6, short 7, int 8, long 9, float 10, double 11, string 12, boolean
//! 13; arrays of bytes 14, ints 16 and longs 18, which end with the next
//! number), numbers are little endian, a string is its length in UTF-16 units
//! (little endian int) followed by the UTF-16 little endian code units, and a
//! map hashes its entries as key hash then value hash, between the map tags.
//! A component without a known form ([`crate::component_form`]) is left out of
//! the packet; the server then resends the slot, as it does for any slot it
//! disagrees about.

use mako_protocol::v774::slot::{DataComponent, Slot};

use crate::component_form::{Form, form};
use crate::registry::RegistryLookups;

const TAG_MAP_START: u8 = 2;
const TAG_MAP_END: u8 = 3;
const TAG_LIST_START: u8 = 4;
const TAG_LIST_END: u8 = 5;
const TAG_BYTE: u8 = 6;
const TAG_SHORT: u8 = 7;
const TAG_INT: u8 = 8;
const TAG_LONG: u8 = 9;
const TAG_FLOAT: u8 = 10;
const TAG_DOUBLE: u8 = 11;
const TAG_STRING: u8 = 12;
const TAG_BOOLEAN: u8 = 13;
const TAG_BYTES: u8 = 14;
const TAG_INTS: u8 = 16;
const TAG_LONGS: u8 = 18;

const fn table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 == 1 {
                (c >> 1) ^ 0x82F6_3B78
            } else {
                c >> 1
            };
            bit += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

static TABLE: [u32; 256] = table();

pub fn crc32c(bytes: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in bytes {
        c = TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

fn string(value: &str) -> u32 {
    let units: Vec<u16> = value.encode_utf16().collect();
    let mut b = Vec::with_capacity(5 + units.len() * 2);
    b.push(TAG_STRING);
    b.extend_from_slice(&(units.len() as i32).to_le_bytes());
    for unit in units {
        b.extend_from_slice(&unit.to_le_bytes());
    }
    crc32c(&b)
}

fn map(mut entries: Vec<(u32, u32)>) -> u32 {
    entries.sort_unstable();
    let mut b = Vec::with_capacity(2 + entries.len() * 8);
    b.push(TAG_MAP_START);
    for (k, v) in entries {
        b.extend_from_slice(&k.to_le_bytes());
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.push(TAG_MAP_END);
    crc32c(&b)
}

fn list(items: &[u32]) -> u32 {
    let mut b = Vec::with_capacity(2 + items.len() * 4);
    b.push(TAG_LIST_START);
    for item in items {
        b.extend_from_slice(&item.to_le_bytes());
    }
    b.push(TAG_LIST_END);
    crc32c(&b)
}

/// An array of numbers; the tag after `tag` ends it.
fn array<const N: usize>(tag: u8, items: impl Iterator<Item = [u8; N]>) -> u32 {
    let mut b = vec![tag];
    b.extend(items.flatten());
    b.push(tag + 1);
    crc32c(&b)
}

fn hash(form: &Form) -> u32 {
    let tagged = |tag: u8, bytes: &[u8]| {
        let mut all = Vec::with_capacity(1 + bytes.len());
        all.push(tag);
        all.extend_from_slice(bytes);
        crc32c(&all)
    };
    match form {
        Form::Byte(v) => tagged(TAG_BYTE, &v.to_le_bytes()),
        Form::Short(v) => tagged(TAG_SHORT, &v.to_le_bytes()),
        Form::Int(v) => tagged(TAG_INT, &v.to_le_bytes()),
        Form::Long(v) => tagged(TAG_LONG, &v.to_le_bytes()),
        Form::Float(v) => tagged(TAG_FLOAT, &v.to_bits().to_le_bytes()),
        Form::Double(v) => tagged(TAG_DOUBLE, &v.to_bits().to_le_bytes()),
        Form::Bool(v) => tagged(TAG_BOOLEAN, &[u8::from(*v)]),
        Form::Text(v) => string(v),
        Form::List(items) => list(&items.iter().map(hash).collect::<Vec<_>>()),
        Form::Map(entries) => map(entries.iter().map(|(k, v)| (string(k), hash(v))).collect()),
        Form::Bytes(all) => array(TAG_BYTES, all.iter().map(|v| v.to_le_bytes())),
        Form::Ints(all) => array(TAG_INTS, all.iter().map(|v| v.to_le_bytes())),
        Form::Longs(all) => array(TAG_LONGS, all.iter().map(|v| v.to_le_bytes())),
    }
}

/// The hash of one component's value, `None` for components not encoded here.
pub fn component_hash(component: &DataComponent, lookups: &RegistryLookups) -> Option<i32> {
    Some(hash(&form(component, lookups)?) as i32)
}

/// The hashed components of `slot`, ordered by component id, for a click packet.
pub fn slot_components(slot: &Slot, lookups: &RegistryLookups) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = slot
        .added
        .iter()
        .filter_map(|c| Some((c.id(), component_hash(c, lookups)?)))
        .collect();
    out.sort_unstable_by_key(|&(id, _)| id);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32c_matches_the_standard_check_value() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
    }

    #[test]
    fn a_single_enchantment_matches_a_recorded_click() {
        // Sharpness 5 in a recorded 1.21.11 click packet.
        let entry = Form::Map(vec![("minecraft:sharpness".into(), Form::Int(5))]);
        assert_eq!(hash(&entry), 1_722_377_199);
    }
}
