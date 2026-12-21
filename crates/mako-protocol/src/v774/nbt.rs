use std::io::Read;

use crate::codec::{read_i8, read_i16, read_i32, read_i64, read_u8, read_u16};
use crate::error::{Error, Result};
use crate::slot::MAX_NBT_DEPTH;

const TAG_END: u8 = 0;
const TAG_BYTE: u8 = 1;
const TAG_SHORT: u8 = 2;
const TAG_INT: u8 = 3;
const TAG_LONG: u8 = 4;
const TAG_FLOAT: u8 = 5;
const TAG_DOUBLE: u8 = 6;
const TAG_BYTE_ARRAY: u8 = 7;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;
const TAG_INT_ARRAY: u8 = 11;
const TAG_LONG_ARRAY: u8 = 12;

#[derive(Debug, Clone, PartialEq)]
pub enum Nbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Nbt>),
    Compound(Vec<(String, Nbt)>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    pub fn get(&self, key: &str) -> Option<&Nbt> {
        match self {
            Nbt::Compound(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Nbt::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        append_text(self, &mut out, 0);
        out
    }
}

fn append_text(tag: &Nbt, out: &mut String, depth: usize) {
    if depth > 32 {
        return;
    }
    match tag {
        Nbt::String(s) => out.push_str(s),
        Nbt::List(items) => {
            for item in items {
                append_text(item, out, depth + 1);
            }
        }
        Nbt::Compound(_) => {
            if let Some(text) = tag.get("text").and_then(Nbt::as_str) {
                out.push_str(text);
            } else if let Some(key) = tag.get("translate").and_then(Nbt::as_str) {
                out.push_str(key);
            }
            if let Some(extra) = tag.get("extra") {
                append_text(extra, out, depth + 1);
            }
        }
        _ => {}
    }
}

/// The most memory, counted in bytes, that one root NBT value may take once decoded. A packet is
/// at most 8 MiB, and the densest content (a node every few bytes) costs about 14 times its wire
/// size, so this lets about 4.5 MiB of the densest valid NBT through and anything made of
/// strings or arrays far more.
const MAX_NBT_COST: usize = 64 * 1024 * 1024;
const NODE_COST: usize = size_of::<Nbt>();
const ENTRY_COST: usize = size_of::<(String, Nbt)>();

fn charge(budget: &mut usize, cost: usize) -> Result<()> {
    *budget = budget
        .checked_sub(cost)
        .ok_or(Error::InvalidNbt("NBT value too large"))?;
    Ok(())
}

pub fn read_network_nbt(r: &mut &[u8]) -> Result<Nbt> {
    read_nbt_with_budget(r, MAX_NBT_COST)
}

fn read_nbt_with_budget(r: &mut &[u8], mut budget: usize) -> Result<Nbt> {
    let tag = read_u8(r)?;
    if tag == TAG_END {
        return Err(Error::InvalidNbt("missing root tag"));
    }
    charge(&mut budget, NODE_COST)?;
    read_payload(r, tag, 0, &mut budget)
}

pub fn read_optional_network_nbt(r: &mut &[u8]) -> Result<Option<Nbt>> {
    if r.first() == Some(&TAG_END) {
        *r = &r[1..];
        return Ok(None);
    }
    read_network_nbt(r).map(Some)
}

fn read_len(r: &mut &[u8]) -> Result<usize> {
    let len = read_i32(r)?;
    usize::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))
}

fn check_remaining(r: &[u8], len: usize, element: usize) -> Result<()> {
    match len.checked_mul(element) {
        Some(bytes) if bytes <= r.len() => Ok(()),
        _ => Err(Error::UnexpectedEof),
    }
}

fn read_nbt_string(r: &mut &[u8], budget: &mut usize) -> Result<String> {
    let len = usize::from(read_u16(r)?);
    check_remaining(r, len, 1)?;
    charge(budget, len)?;
    let (bytes, rest) = r.split_at(len);
    *r = rest;
    Ok(decode_modified_utf8(bytes))
}

fn decode_modified_utf8(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes)
        && !bytes.contains(&0xc0)
    {
        return s.to_owned();
    }
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let (unit, used) = if b & 0x80 == 0 {
            (u16::from(b), 1)
        } else if b & 0xe0 == 0xc0 && i + 1 < bytes.len() {
            (u16::from(b & 0x1f) << 6 | u16::from(bytes[i + 1] & 0x3f), 2)
        } else if b & 0xf0 == 0xe0 && i + 2 < bytes.len() {
            (
                u16::from(b & 0x0f) << 12
                    | u16::from(bytes[i + 1] & 0x3f) << 6
                    | u16::from(bytes[i + 2] & 0x3f),
                3,
            )
        } else {
            (0xfffd, 1)
        };
        units.push(unit);
        i += used;
    }
    String::from_utf16_lossy(&units)
}

fn read_payload(r: &mut &[u8], tag: u8, depth: usize, budget: &mut usize) -> Result<Nbt> {
    if depth > MAX_NBT_DEPTH {
        return Err(Error::NbtTooDeep);
    }
    Ok(match tag {
        TAG_BYTE => Nbt::Byte(read_i8(r)?),
        TAG_SHORT => Nbt::Short(read_i16(r)?),
        TAG_INT => Nbt::Int(read_i32(r)?),
        TAG_LONG => Nbt::Long(read_i64(r)?),
        TAG_FLOAT => Nbt::Float(f32::from_bits(read_i32(r)? as u32)),
        TAG_DOUBLE => Nbt::Double(f64::from_bits(read_i64(r)? as u64)),
        TAG_BYTE_ARRAY => {
            let len = read_len(r)?;
            check_remaining(r, len, 1)?;
            charge(budget, len)?;
            let mut buf = vec![0; len];
            r.read_exact(&mut buf)?;
            Nbt::ByteArray(buf)
        }
        TAG_STRING => Nbt::String(read_nbt_string(r, budget)?),
        TAG_LIST => {
            let element = read_u8(r)?;
            let len = read_len(r)?;
            if len == 0 {
                return Ok(Nbt::List(Vec::new()));
            }
            if element == TAG_END {
                return Err(Error::InvalidNbt("list of end tags"));
            }
            check_remaining(r, len, 1)?;
            charge(budget, len.saturating_mul(NODE_COST))?;
            let mut items = Vec::with_capacity(len);
            for _ in 0..len {
                items.push(read_payload(r, element, depth + 1, budget)?);
            }
            Nbt::List(items)
        }
        TAG_COMPOUND => {
            let mut entries = Vec::new();
            loop {
                let tag = read_u8(r)?;
                if tag == TAG_END {
                    break;
                }
                charge(budget, ENTRY_COST)?;
                let name = read_nbt_string(r, budget)?;
                entries.push((name, read_payload(r, tag, depth + 1, budget)?));
            }
            Nbt::Compound(entries)
        }
        TAG_INT_ARRAY => {
            let len = read_len(r)?;
            check_remaining(r, len, 4)?;
            charge(budget, len.saturating_mul(4))?;
            let mut values = Vec::with_capacity(len);
            for _ in 0..len {
                values.push(read_i32(r)?);
            }
            Nbt::IntArray(values)
        }
        TAG_LONG_ARRAY => {
            let len = read_len(r)?;
            check_remaining(r, len, 8)?;
            charge(budget, len.saturating_mul(8))?;
            let mut values = Vec::with_capacity(len);
            for _ in 0..len {
                values.push(read_i64(r)?);
            }
            Nbt::LongArray(values)
        }
        _ => return Err(Error::InvalidNbt("unknown tag type")),
    })
}

pub fn write_network_nbt(out: &mut Vec<u8>, tag: &Nbt) -> Result<()> {
    out.push(tag_id(tag));
    write_payload(out, tag)
}

pub fn write_optional_network_nbt(out: &mut Vec<u8>, tag: Option<&Nbt>) -> Result<()> {
    match tag {
        Some(tag) => write_network_nbt(out, tag),
        None => {
            out.push(TAG_END);
            Ok(())
        }
    }
}

fn write_nbt_string(out: &mut Vec<u8>, s: &str) -> Result<()> {
    let len = u16::try_from(s.len()).map_err(|_| Error::StringTooLong {
        len: s.len(),
        max: usize::from(u16::MAX),
    })?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

fn tag_id(tag: &Nbt) -> u8 {
    match tag {
        Nbt::Byte(_) => TAG_BYTE,
        Nbt::Short(_) => TAG_SHORT,
        Nbt::Int(_) => TAG_INT,
        Nbt::Long(_) => TAG_LONG,
        Nbt::Float(_) => TAG_FLOAT,
        Nbt::Double(_) => TAG_DOUBLE,
        Nbt::ByteArray(_) => TAG_BYTE_ARRAY,
        Nbt::String(_) => TAG_STRING,
        Nbt::List(_) => TAG_LIST,
        Nbt::Compound(_) => TAG_COMPOUND,
        Nbt::IntArray(_) => TAG_INT_ARRAY,
        Nbt::LongArray(_) => TAG_LONG_ARRAY,
    }
}

fn write_payload(out: &mut Vec<u8>, tag: &Nbt) -> Result<()> {
    match tag {
        Nbt::Byte(v) => out.push(*v as u8),
        Nbt::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        Nbt::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        Nbt::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        Nbt::Float(v) => out.extend_from_slice(&v.to_bits().to_be_bytes()),
        Nbt::Double(v) => out.extend_from_slice(&v.to_bits().to_be_bytes()),
        Nbt::ByteArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            out.extend_from_slice(v);
        }
        Nbt::String(s) => write_nbt_string(out, s)?,
        Nbt::List(items) => {
            out.push(items.first().map_or(TAG_END, tag_id));
            out.extend_from_slice(&(items.len() as i32).to_be_bytes());
            for item in items {
                write_payload(out, item)?;
            }
        }
        Nbt::Compound(entries) => {
            for (name, value) in entries {
                out.push(tag_id(value));
                write_nbt_string(out, name)?;
                write_payload(out, value)?;
            }
            out.push(TAG_END);
        }
        Nbt::IntArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            for n in v {
                out.extend_from_slice(&n.to_be_bytes());
            }
        }
        Nbt::LongArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            for n in v {
                out.extend_from_slice(&n.to_be_bytes());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Nbt {
        Nbt::Compound(vec![
            ("text".into(), Nbt::String("Hello ".into())),
            (
                "extra".into(),
                Nbt::List(vec![
                    Nbt::Compound(vec![("text".into(), Nbt::String("world".into()))]),
                    Nbt::Compound(vec![("translate".into(), Nbt::String("k.x".into()))]),
                ]),
            ),
            ("n".into(), Nbt::Int(-7)),
            ("f".into(), Nbt::Float(1.5)),
            ("d".into(), Nbt::Double(-0.25)),
            ("b".into(), Nbt::Byte(-1)),
            ("s".into(), Nbt::Short(300)),
            ("l".into(), Nbt::Long(i64::MIN)),
            ("ba".into(), Nbt::ByteArray(vec![1, 2, 3])),
            ("ia".into(), Nbt::IntArray(vec![1, -2])),
            ("la".into(), Nbt::LongArray(vec![5, 6])),
            ("empty".into(), Nbt::List(Vec::new())),
        ])
    }

    #[test]
    fn network_nbt_round_trips() {
        let mut bytes = Vec::new();
        write_network_nbt(&mut bytes, &sample()).unwrap();
        assert_eq!(bytes[0], TAG_COMPOUND);
        let mut r = bytes.as_slice();
        assert_eq!(read_network_nbt(&mut r).unwrap(), sample());
        assert!(r.is_empty());
    }

    #[test]
    fn plain_text_follows_text_and_extra() {
        assert_eq!(sample().plain_text(), "Hello worldk.x");
        assert_eq!(Nbt::String("hi".into()).plain_text(), "hi");
        assert_eq!(Nbt::Int(1).plain_text(), "");
    }

    #[test]
    fn optional_nbt_reads_the_end_tag_as_none() {
        let mut r: &[u8] = &[TAG_END, 9];
        assert_eq!(read_optional_network_nbt(&mut r).unwrap(), None);
        assert_eq!(r, &[9]);
        let mut bytes = Vec::new();
        write_network_nbt(&mut bytes, &Nbt::String("x".into())).unwrap();
        let mut r = bytes.as_slice();
        assert_eq!(
            read_optional_network_nbt(&mut r).unwrap(),
            Some(Nbt::String("x".into()))
        );
    }

    #[test]
    fn modified_utf8_nul_and_surrogates_decode() {
        assert_eq!(decode_modified_utf8(&[b'a', 0xc0, 0x80, b'b']), "a\0b");
        assert_eq!(
            decode_modified_utf8(&[0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]),
            "\u{1f600}"
        );
    }

    #[test]
    fn oversized_nbt_strings_are_refused_on_write() {
        let long = Nbt::String("x".repeat(70_000));
        assert!(write_network_nbt(&mut Vec::new(), &long).is_err());
    }

    fn within(nbt: &Nbt, budget: usize) -> bool {
        let mut bytes = Vec::new();
        write_network_nbt(&mut bytes, nbt).unwrap();
        let mut r = bytes.as_slice();
        matches!(read_nbt_with_budget(&mut r, budget), Ok(read) if &read == nbt)
    }

    #[test]
    fn the_budget_counts_nodes_strings_arrays_and_names() {
        let cases = [
            (Nbt::Int(1), NODE_COST),
            (Nbt::String("abc".into()), NODE_COST + 3),
            (Nbt::ByteArray(vec![7; 100]), NODE_COST + 100),
            (Nbt::IntArray(vec![7; 10]), NODE_COST + 40),
            (Nbt::LongArray(vec![7; 3]), NODE_COST + 24),
            (Nbt::List(vec![Nbt::Byte(1); 5]), NODE_COST * 6),
            (
                Nbt::Compound(vec![("ab".into(), Nbt::Int(1))]),
                NODE_COST + ENTRY_COST + 2,
            ),
        ];
        for (nbt, cost) in cases {
            assert!(within(&nbt, cost), "{nbt:?}");
            assert!(within(&nbt, cost + 1), "{nbt:?}");
            assert!(!within(&nbt, cost - 1), "{nbt:?}");
        }
    }

    #[test]
    fn a_long_list_is_refused_before_it_is_allocated() {
        let count = 100_000usize;
        let mut bytes = vec![TAG_LIST, TAG_COMPOUND];
        bytes.extend_from_slice(&(count as i32).to_be_bytes());
        bytes.resize(bytes.len() + count, TAG_END);
        let exact = NODE_COST * (count + 1);
        let mut r = bytes.as_slice();
        assert!(read_nbt_with_budget(&mut r, exact).is_ok());
        let mut r = bytes.as_slice();
        assert!(matches!(
            read_nbt_with_budget(&mut r, exact - 1),
            Err(Error::InvalidNbt(_))
        ));
        let mut r = bytes.as_slice();
        assert!(read_nbt_with_budget(&mut r, 1024 * 1024).is_err());
    }

    #[test]
    fn large_valid_values_fit_the_default_budget() {
        let book = Nbt::List(vec![Nbt::String("p".repeat(1024)); 4096]);
        let mut bytes = Vec::new();
        write_network_nbt(&mut bytes, &book).unwrap();
        assert_eq!(read_network_nbt(&mut bytes.as_slice()).unwrap(), book);

        let dense = Nbt::List(vec![Nbt::Byte(1); 500_000]);
        let mut bytes = Vec::new();
        write_network_nbt(&mut bytes, &dense).unwrap();
        assert_eq!(read_network_nbt(&mut bytes.as_slice()).unwrap(), dense);
    }

    #[test]
    fn hostile_nbt_is_rejected() {
        let mut r: &[u8] = &[TAG_END];
        assert!(read_network_nbt(&mut r).is_err());

        let mut deep = vec![TAG_COMPOUND];
        for _ in 0..=MAX_NBT_DEPTH + 1 {
            deep.extend_from_slice(&[TAG_COMPOUND, 0, 0]);
        }
        let mut r = deep.as_slice();
        assert!(matches!(read_network_nbt(&mut r), Err(Error::NbtTooDeep)));

        let huge_list = [TAG_LIST, TAG_INT, 0x7f, 0xff, 0xff, 0xff];
        let mut r = &huge_list[..];
        assert!(read_network_nbt(&mut r).is_err());

        let huge_array = [TAG_LONG_ARRAY, 0x3f, 0xff, 0xff, 0xff];
        let mut r = &huge_array[..];
        assert!(read_network_nbt(&mut r).is_err());

        let negative = [TAG_BYTE_ARRAY, 0xff, 0xff, 0xff, 0xff];
        let mut r = &negative[..];
        assert!(matches!(
            read_network_nbt(&mut r),
            Err(Error::NegativeLength(-1))
        ));

        let end_list = [TAG_LIST, TAG_END, 0, 0, 0, 1];
        let mut r = &end_list[..];
        assert!(read_network_nbt(&mut r).is_err());

        let unknown = [99u8];
        let mut r = &unknown[..];
        assert!(read_network_nbt(&mut r).is_err());

        let mut short = Vec::new();
        write_network_nbt(&mut short, &sample()).unwrap();
        short.truncate(short.len() - 3);
        let mut r = short.as_slice();
        assert!(read_network_nbt(&mut r).is_err());
    }
}
