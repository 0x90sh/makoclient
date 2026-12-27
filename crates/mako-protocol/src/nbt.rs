use std::io::Read;

use crate::codec::{
    read_exact_vec, read_f32, read_f64, read_i8, read_i16, read_i32, read_i64, read_u8, read_u16,
    write_f32, write_f64, write_i8, write_i16, write_i32, write_i64, write_u8, write_u16,
};
use crate::error::{Error, Result};
use crate::v774::nbt::{decode_modified_utf8, encode_modified_utf8};

pub const MAX_DEPTH: usize = 512;
pub const MAX_NODES: usize = 32768;
pub const MAX_BYTES: usize = 262_144;

#[derive(Debug, Clone, PartialEq)]
pub enum Nbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Bytes(Vec<u8>),
    String(String),
    List(Vec<Nbt>),
    Compound(Vec<(String, Nbt)>),
    Ints(Vec<i32>),
}

impl Nbt {
    pub fn get(&self, key: &str) -> Option<&Nbt> {
        match self {
            Self::Compound(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i32> {
        match *self {
            Self::Byte(v) => Some(i32::from(v)),
            Self::Short(v) => Some(i32::from(v)),
            Self::Int(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Nbt]> {
        match self {
            Self::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn int(&self, key: &str) -> Option<i32> {
        self.get(key)?.as_int()
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }
}

struct Budget {
    nodes: usize,
    bytes: usize,
}

impl Budget {
    fn node(&mut self) -> Result<()> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err(Error::TooManyEntries {
                len: self.nodes,
                max: MAX_NODES,
            });
        }
        Ok(())
    }

    fn take(&mut self, len: usize) -> Result<()> {
        self.bytes = self.bytes.saturating_add(len);
        if self.bytes > MAX_BYTES {
            return Err(Error::ArrayTooLong {
                len: self.bytes,
                max: MAX_BYTES,
            });
        }
        Ok(())
    }
}

fn read_name<R: Read>(r: &mut R, budget: &mut Budget) -> Result<String> {
    let len = usize::from(read_u16(r)?);
    budget.take(len)?;
    Ok(decode_modified_utf8(&read_exact_vec(r, len)?))
}

fn read_len<R: Read>(r: &mut R) -> Result<usize> {
    let len = read_i32(r)?;
    usize::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))
}

fn read_payload<R: Read>(r: &mut R, tag: u8, depth: usize, budget: &mut Budget) -> Result<Nbt> {
    if depth > MAX_DEPTH {
        return Err(Error::NbtTooDeep);
    }
    budget.node()?;
    Ok(match tag {
        1 => Nbt::Byte(read_i8(r)?),
        2 => Nbt::Short(read_i16(r)?),
        3 => Nbt::Int(read_i32(r)?),
        4 => Nbt::Long(read_i64(r)?),
        5 => Nbt::Float(read_f32(r)?),
        6 => Nbt::Double(read_f64(r)?),
        7 => {
            let len = read_len(r)?;
            budget.take(len)?;
            Nbt::Bytes(read_exact_vec(r, len)?)
        }
        8 => Nbt::String(read_name(r, budget)?),
        9 => {
            let inner = read_u8(r)?;
            let len = read_len(r)?;
            if len > MAX_NODES {
                return Err(Error::TooManyEntries {
                    len,
                    max: MAX_NODES,
                });
            }
            if inner == 0 && len > 0 {
                return Err(Error::InvalidAction {
                    what: "nbt list type",
                    value: 0,
                });
            }
            let mut items = Vec::with_capacity(len.min(64));
            for _ in 0..len {
                items.push(read_payload(r, inner, depth + 1, budget)?);
            }
            Nbt::List(items)
        }
        10 => {
            let mut entries = Vec::new();
            loop {
                let inner = read_u8(r)?;
                if inner == 0 {
                    break;
                }
                let name = read_name(r, budget)?;
                entries.push((name, read_payload(r, inner, depth + 1, budget)?));
            }
            Nbt::Compound(entries)
        }
        11 => {
            let len = read_len(r)?;
            budget.take(len.saturating_mul(4))?;
            let mut ints = Vec::with_capacity(len.min(256));
            for _ in 0..len {
                ints.push(read_i32(r)?);
            }
            Nbt::Ints(ints)
        }
        other => {
            return Err(Error::InvalidAction {
                what: "nbt tag",
                value: i32::from(other),
            });
        }
    })
}

pub fn read_root<R: Read>(r: &mut R) -> Result<Option<Nbt>> {
    let tag = read_u8(r)?;
    if tag == 0 {
        return Ok(None);
    }
    let mut budget = Budget { nodes: 0, bytes: 0 };
    read_name(r, &mut budget)?;
    read_payload(r, tag, 0, &mut budget).map(Some)
}

fn tag_of(nbt: &Nbt) -> u8 {
    match nbt {
        Nbt::Byte(_) => 1,
        Nbt::Short(_) => 2,
        Nbt::Int(_) => 3,
        Nbt::Long(_) => 4,
        Nbt::Float(_) => 5,
        Nbt::Double(_) => 6,
        Nbt::Bytes(_) => 7,
        Nbt::String(_) => 8,
        Nbt::List(_) => 9,
        Nbt::Compound(_) => 10,
        Nbt::Ints(_) => 11,
    }
}

fn write_name(out: &mut Vec<u8>, name: &str) {
    let bytes = encode_modified_utf8(name);
    let mut len = bytes.len().min(usize::from(u16::MAX));
    // Longer text is cut between two characters.
    while bytes.get(len).is_some_and(|b| b & 0xc0 == 0x80) {
        len -= 1;
    }
    write_u16(out, len as u16);
    out.extend_from_slice(&bytes[..len]);
}

fn write_payload(out: &mut Vec<u8>, nbt: &Nbt) {
    match nbt {
        Nbt::Byte(v) => write_i8(out, *v),
        Nbt::Short(v) => write_i16(out, *v),
        Nbt::Int(v) => write_i32(out, *v),
        Nbt::Long(v) => write_i64(out, *v),
        Nbt::Float(v) => write_f32(out, *v),
        Nbt::Double(v) => write_f64(out, *v),
        Nbt::Bytes(v) => {
            write_i32(out, v.len() as i32);
            out.extend_from_slice(v);
        }
        Nbt::String(s) => write_name(out, s),
        Nbt::List(items) => {
            write_u8(out, items.first().map_or(0, tag_of));
            write_i32(out, items.len() as i32);
            for item in items {
                write_payload(out, item);
            }
        }
        Nbt::Compound(entries) => {
            for (name, value) in entries {
                write_u8(out, tag_of(value));
                write_name(out, name);
                write_payload(out, value);
            }
            write_u8(out, 0);
        }
        Nbt::Ints(v) => {
            write_i32(out, v.len() as i32);
            for value in v {
                write_i32(out, *value);
            }
        }
    }
}

pub fn write_root(out: &mut Vec<u8>, nbt: Option<&Nbt>) {
    match nbt {
        None => write_u8(out, 0),
        Some(nbt) => {
            write_u8(out, tag_of(nbt));
            write_name(out, "");
            write_payload(out, nbt);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn sample() -> Nbt {
        Nbt::Compound(vec![
            ("id".into(), Nbt::String("Banner".into())),
            ("Base".into(), Nbt::Int(4)),
            (
                "Patterns".into(),
                Nbt::List(vec![Nbt::Compound(vec![
                    ("Pattern".into(), Nbt::String("bs".into())),
                    ("Color".into(), Nbt::Int(2)),
                ])]),
            ),
            ("Ints".into(), Nbt::Ints(vec![1, -2])),
            ("Raw".into(), Nbt::Bytes(vec![1, 2, 3])),
        ])
    }

    #[test]
    fn round_trips() {
        let mut out = Vec::new();
        write_root(&mut out, Some(&sample()));
        assert_eq!(read_root(&mut &out[..]).unwrap(), Some(sample()));
        let mut none = Vec::new();
        write_root(&mut none, None);
        assert_eq!(read_root(&mut &none[..]).unwrap(), None);
    }

    /// Any player may put an emoji in a skull's owner; the block entity must still decode.
    #[test]
    fn text_in_javas_modified_utf8_is_read() {
        let emoji = [0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80];
        let mut bytes = vec![10, 0, 0, 8, 0, 1, b'a', 0, 9, b'x'];
        bytes.extend_from_slice(&emoji);
        bytes.extend_from_slice(&[0xc0, 0x80, 0]);
        let root = read_root(&mut &bytes[..]).unwrap().unwrap();
        assert_eq!(root.str("a"), Some("x\u{1f600}\0"));
        // The server gets the item back when it is clicked, in the same bytes.
        let mut written = Vec::new();
        write_root(&mut written, Some(&root));
        assert_eq!(written, bytes);
        let mut long = Vec::new();
        write_name(&mut long, &"€".repeat(30_000));
        assert_eq!((&long[..2], long.len()), (&[0xff, 0xff][..], 2 + 65_535));
        long.clear();
        write_name(&mut long, &format!("a{}", "€".repeat(30_000)));
        assert_eq!(usize::from(u16::from_be_bytes([long[0], long[1]])), 65_533);
        let broken = [10, 0, 0, 8, 0, 1, b'a', 0, 1, 0xff, 0];
        let root = read_root(&mut &broken[..]).unwrap().unwrap();
        assert_eq!(root.str("a"), Some("\u{fffd}"));
    }

    #[test]
    fn lookups_work() {
        let nbt = sample();
        assert_eq!(nbt.int("Base"), Some(4));
        assert_eq!(nbt.str("id"), Some("Banner"));
        assert_eq!(nbt.get("Patterns").and_then(Nbt::as_list).unwrap().len(), 1);
        assert!(nbt.get("Missing").is_none());
    }

    #[test]
    fn deep_nesting_is_rejected() {
        let mut bytes = vec![10, 0, 0];
        for _ in 0..=MAX_DEPTH {
            bytes.extend_from_slice(&[10, 0, 1, b'a']);
        }
        assert!(matches!(read_root(&mut &bytes[..]), Err(Error::NbtTooDeep)));
    }

    #[test]
    fn command_block_sized_strings_are_accepted() {
        let command = "a".repeat(crate::codec::MAX_STRING_CHARS);
        let tag = Nbt::Compound(vec![("Command".into(), Nbt::String(command))]);
        let mut out = Vec::new();
        write_root(&mut out, Some(&tag));
        assert_eq!(read_root(&mut &out[..]).unwrap(), Some(tag));
        let mut nested = vec![10, 0, 0];
        for _ in 0..64 {
            nested.extend_from_slice(&[10, 0, 1, b'a']);
        }
        nested.extend(std::iter::repeat_n(0, 65));
        assert!(read_root(&mut &nested[..]).unwrap().is_some());
    }

    #[test]
    fn huge_lengths_and_truncation_are_rejected() {
        let list = [10, 0, 0, 9, 0, 1, b'a', 10, 0x7f, 0xff, 0xff, 0xff];
        assert!(read_root(&mut &list[..]).is_err());
        let bytes = [10, 0, 0, 7, 0, 1, b'a', 0x7f, 0xff, 0xff, 0xff];
        assert!(read_root(&mut &bytes[..]).is_err());
        let mut out = Vec::new();
        write_root(&mut out, Some(&sample()));
        assert!(read_root(&mut &out[..out.len() - 3]).is_err());
    }
}
