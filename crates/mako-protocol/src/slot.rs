use std::io::Read;
use std::sync::Arc;

use mako_world::{Enchantment, ItemStack};

use crate::codec::{
    read_i8, read_i16, read_i32, read_u8, read_u16, write_i8, write_i16, write_i32, write_u8,
    write_u16,
};
use crate::error::{Error, Result};
use crate::frame::MAX_FRAME_LEN;

pub const MAX_NBT_DEPTH: usize = 512;
pub const MAX_ENCHANTMENTS: usize = 64;
const ENCHANTMENT_LIST: &[u8] = b"ench";
const ENCHANTMENT_ID: &[u8] = b"id";
const ENCHANTMENT_LEVEL: &[u8] = b"lvl";
const DISPLAY: &[u8] = b"display";
const DISPLAY_COLOR: &[u8] = b"color";
const EXPLOSION: &[u8] = b"Explosion";
const EXPLOSION_COLORS: &[u8] = b"Colors";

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

const HASH_MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;
const HASH_CHUNK: usize = 256;
const NAME_HEAD: usize = 9;
/// The longest tag that is kept for an item an entity holds, wears or shows: a server can send
/// thousands of those.
pub const MAX_RAW_TAG: usize = 16384;

fn mix(hash: u64, value: u64) -> u64 {
    (hash.rotate_left(5) ^ value).wrapping_mul(HASH_MULTIPLIER)
}

fn hash_bytes<R: Read>(r: &mut R, len: u64) -> Result<u64> {
    let mut buf = [0u8; HASH_CHUNK];
    let mut hash = mix(0, len);
    let mut left = len;
    while left > 0 {
        let take = left.min(HASH_CHUNK as u64) as usize;
        r.read_exact(&mut buf[..take])?;
        for &byte in &buf[..take] {
            hash = mix(hash, u64::from(byte));
        }
        left -= take as u64;
    }
    Ok(hash)
}

fn read_len<R: Read>(r: &mut R) -> Result<u64> {
    let len = read_i32(r)?;
    u64::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))
}

struct Name {
    hash: u64,
    matched: Option<usize>,
}

fn read_name<R: Read>(r: &mut R, keep: &[&[u8]]) -> Result<Name> {
    let len = u64::from(read_u16(r)?);
    let kept = len.min(NAME_HEAD as u64) as usize;
    let mut head = [0u8; NAME_HEAD];
    r.read_exact(&mut head[..kept])?;
    let mut hash = mix(0, len);
    for &byte in &head[..kept] {
        hash = mix(hash, u64::from(byte));
    }
    if len > kept as u64 {
        hash = mix(hash, hash_bytes(r, len - kept as u64)?);
    }
    let matched = if len <= NAME_HEAD as u64 {
        keep.iter().position(|k| *k == &head[..kept])
    } else {
        None
    };
    Ok(Name { hash, matched })
}

fn entry_hash(name: u64, tag: u8, payload: u64) -> u64 {
    mix(mix(name, u64::from(tag)), payload)
}

fn finish_compound(sum: u64, count: u64) -> u64 {
    mix(mix(u64::from(TAG_COMPOUND), sum), count)
}

fn short_hash(value: i16) -> u64 {
    let mut hash = mix(0, 2);
    for byte in value.to_be_bytes() {
        hash = mix(hash, u64::from(byte));
    }
    hash
}

fn hash_payload<R: Read>(r: &mut R, tag: u8, depth: usize) -> Result<u64> {
    if depth > MAX_NBT_DEPTH {
        return Err(Error::NbtTooDeep);
    }
    match tag {
        TAG_BYTE => hash_bytes(r, 1),
        TAG_SHORT => hash_bytes(r, 2),
        TAG_INT | TAG_FLOAT => hash_bytes(r, 4),
        TAG_LONG | TAG_DOUBLE => hash_bytes(r, 8),
        TAG_BYTE_ARRAY => {
            let len = read_len(r)?;
            hash_bytes(r, len)
        }
        TAG_STRING => {
            let len = u64::from(read_u16(r)?);
            hash_bytes(r, len)
        }
        TAG_INT_ARRAY => {
            let len = read_len(r)?;
            hash_bytes(r, len * 4)
        }
        TAG_LIST => {
            let element = read_u8(r)?;
            let len = read_len(r)?;
            let head = mix(mix(u64::from(TAG_LIST), u64::from(element)), len);
            let width = match element {
                TAG_END if len == 0 => return Ok(head),
                TAG_END => return Err(Error::InvalidNbt("list of end tags")),
                TAG_BYTE => 1,
                TAG_SHORT => 2,
                TAG_INT | TAG_FLOAT => 4,
                TAG_LONG | TAG_DOUBLE => 8,
                _ => 0,
            };
            if width > 0 {
                return Ok(mix(head, hash_bytes(r, len * width)?));
            }
            let mut hash = head;
            for _ in 0..len {
                hash = mix(hash, hash_payload(r, element, depth + 1)?);
            }
            Ok(hash)
        }
        TAG_COMPOUND => {
            let (mut sum, mut count) = (0u64, 0u64);
            loop {
                let child = read_u8(r)?;
                if child == TAG_END {
                    return Ok(finish_compound(sum, count));
                }
                let name = read_name(r, &[])?;
                let payload = hash_payload(r, child, depth + 1)?;
                sum = sum.wrapping_add(entry_hash(name.hash, child, payload));
                count += 1;
            }
        }
        _ => Err(Error::InvalidNbt("unknown tag type")),
    }
}

fn read_enchantment<R: Read>(r: &mut R) -> Result<(Enchantment, u64)> {
    let mut found = Enchantment { id: 0, level: 0 };
    let (mut sum, mut count) = (0u64, 0u64);
    loop {
        let tag = read_u8(r)?;
        if tag == TAG_END {
            return Ok((found, finish_compound(sum, count)));
        }
        let name = read_name(r, &[ENCHANTMENT_ID, ENCHANTMENT_LEVEL])?;
        let payload = match (name.matched, tag) {
            (Some(0), TAG_SHORT) => {
                found.id = read_i16(r)?;
                short_hash(found.id)
            }
            (Some(1), TAG_SHORT) => {
                found.level = read_i16(r)?;
                short_hash(found.level)
            }
            _ => hash_payload(r, tag, 3)?,
        };
        sum = sum.wrapping_add(entry_hash(name.hash, tag, payload));
        count += 1;
    }
}

fn int_hash(value: i32) -> u64 {
    let mut hash = mix(0, 4);
    for byte in value.to_be_bytes() {
        hash = mix(hash, u64::from(byte));
    }
    hash
}

fn read_display<R: Read>(r: &mut R, dye: &mut Option<u32>) -> Result<u64> {
    let (mut sum, mut count) = (0u64, 0u64);
    loop {
        let tag = read_u8(r)?;
        if tag == TAG_END {
            return Ok(finish_compound(sum, count));
        }
        let name = read_name(r, &[DISPLAY_COLOR])?;
        let payload = if name.matched == Some(0) && tag == TAG_INT {
            let value = read_i32(r)?;
            *dye = Some(value as u32 & 0x00ff_ffff);
            int_hash(value)
        } else {
            hash_payload(r, tag, 3)?
        };
        sum = sum.wrapping_add(entry_hash(name.hash, tag, payload));
        count += 1;
    }
}

fn read_explosion<R: Read>(r: &mut R, dye: &mut Option<u32>) -> Result<u64> {
    let (mut sum, mut count) = (0u64, 0u64);
    loop {
        let tag = read_u8(r)?;
        if tag == TAG_END {
            return Ok(finish_compound(sum, count));
        }
        let name = read_name(r, &[EXPLOSION_COLORS])?;
        let payload = if name.matched == Some(0) && tag == TAG_INT_ARRAY {
            let len = read_len(r)?;
            let mut hash = mix(0, len * 4);
            let mut sums = [0u64; 3];
            for _ in 0..len {
                let value = read_i32(r)? as u32;
                for (sum, shift) in sums.iter_mut().zip([16, 8, 0]) {
                    *sum += u64::from((value >> shift) & 0xff);
                }
                for byte in value.to_be_bytes() {
                    hash = mix(hash, u64::from(byte));
                }
            }
            if len > 0 {
                let [red, green, blue] = sums.map(|sum| (sum / len) as u32);
                *dye = Some(red << 16 | green << 8 | blue);
            }
            hash
        } else {
            hash_payload(r, tag, 3)?
        };
        sum = sum.wrapping_add(entry_hash(name.hash, tag, payload));
        count += 1;
    }
}

fn read_enchantments<R: Read>(r: &mut R, out: &mut Vec<Enchantment>) -> Result<u64> {
    let element = read_u8(r)?;
    let len = read_len(r)?;
    if element == TAG_END && len > 0 {
        return Err(Error::InvalidNbt("list of end tags"));
    }
    let mut hash = mix(mix(u64::from(TAG_LIST), u64::from(element)), len);
    if element != TAG_COMPOUND {
        let width = match element {
            TAG_BYTE => 1,
            TAG_SHORT => 2,
            TAG_INT | TAG_FLOAT => 4,
            TAG_LONG | TAG_DOUBLE => 8,
            _ => 0,
        };
        if width > 0 {
            return Ok(mix(hash, hash_bytes(r, len * width)?));
        }
    }
    for _ in 0..len {
        if element == TAG_COMPOUND {
            let (enchantment, entry) = read_enchantment(r)?;
            if out.len() < MAX_ENCHANTMENTS {
                out.push(enchantment);
            }
            hash = mix(hash, entry);
        } else {
            hash = mix(hash, hash_payload(r, element, 2)?);
        }
    }
    Ok(hash)
}

fn read_item_tag<R: Read>(
    r: &mut R,
    root: u8,
    out: &mut Vec<Enchantment>,
    dye: &mut Option<u32>,
) -> Result<u64> {
    let len = u64::from(read_u16(r)?);
    hash_bytes(r, len)?;
    if root != TAG_COMPOUND {
        return Ok(mix(u64::from(root), hash_payload(r, root, 1)?).max(1));
    }
    let (mut sum, mut count) = (0u64, 0u64);
    loop {
        let tag = read_u8(r)?;
        if tag == TAG_END {
            return Ok(finish_compound(sum, count).max(1));
        }
        let name = read_name(r, &[ENCHANTMENT_LIST, DISPLAY, EXPLOSION])?;
        let payload = if name.matched == Some(0) && tag == TAG_LIST {
            read_enchantments(r, out)?
        } else if name.matched == Some(1) && tag == TAG_COMPOUND {
            read_display(r, dye)?
        } else if name.matched == Some(2) && tag == TAG_COMPOUND {
            read_explosion(r, dye)?
        } else {
            hash_payload(r, tag, 2)?
        };
        sum = sum.wrapping_add(entry_hash(name.hash, tag, payload));
        count += 1;
    }
}

struct Capture<'a, R> {
    inner: &'a mut R,
    raw: Vec<u8>,
    max: usize,
    overflow: bool,
}

impl<R: Read> Read for Capture<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if self.raw.len() + n > self.max {
            self.overflow = true;
        } else {
            self.raw.extend_from_slice(&buf[..n]);
        }
        Ok(n)
    }
}

pub fn read_slot<R: Read>(r: &mut R) -> Result<Option<ItemStack>> {
    read_slot_keeping(r, MAX_RAW_TAG)
}

/// An item in a window or in the inventory. The player can edit it or send it back, so a tag that
/// is long, such as a book with many pages, is kept as well.
pub fn read_window_slot<R: Read>(r: &mut R) -> Result<Option<ItemStack>> {
    read_slot_keeping(r, MAX_FRAME_LEN)
}

fn read_slot_keeping<R: Read>(r: &mut R, max: usize) -> Result<Option<ItemStack>> {
    let item = read_i16(r)?;
    if item < 0 {
        return Ok(None);
    }
    let count = read_i8(r)?;
    let damage = read_i16(r)?;
    let root = read_u8(r)?;
    let mut enchantments = Vec::new();
    let mut dye = None;
    let (tag_hash, raw_tag) = if root == TAG_END {
        (0, None)
    } else {
        let mut capture = Capture {
            inner: r,
            raw: vec![root],
            max,
            overflow: false,
        };
        let hash = read_item_tag(&mut capture, root, &mut enchantments, &mut dye)?;
        let raw = (!capture.overflow).then(|| capture.raw.into_boxed_slice());
        (hash, raw)
    };
    let item = item as u16;
    let skull_owner = crate::skull::item_owner(item, damage, raw_tag.as_deref()).map(Arc::new);
    Ok(Some(ItemStack {
        item,
        count: count as u8,
        damage,
        enchantments,
        tag_hash,
        raw_tag,
        dye,
        skull_owner,
    }))
}

fn write_name(out: &mut Vec<u8>, name: &[u8]) {
    write_u16(out, name.len() as u16);
    out.extend_from_slice(name);
}

pub fn write_slot(out: &mut Vec<u8>, stack: Option<&ItemStack>) {
    let Some(stack) = stack else {
        write_i16(out, -1);
        return;
    };
    write_i16(out, stack.item as i16);
    write_i8(out, stack.count as i8);
    write_i16(out, stack.damage);
    if let Some(raw) = &stack.raw_tag {
        out.extend_from_slice(raw);
        return;
    }
    if stack.enchantments.is_empty() {
        write_u8(out, TAG_END);
        return;
    }
    write_u8(out, TAG_COMPOUND);
    write_name(out, b"");
    write_u8(out, TAG_LIST);
    write_name(out, ENCHANTMENT_LIST);
    write_u8(out, TAG_COMPOUND);
    write_i32(out, stack.enchantments.len() as i32);
    for e in &stack.enchantments {
        write_u8(out, TAG_SHORT);
        write_name(out, ENCHANTMENT_ID);
        write_i16(out, e.id);
        write_u8(out, TAG_SHORT);
        write_name(out, ENCHANTMENT_LEVEL);
        write_i16(out, e.level);
        write_u8(out, TAG_END);
    }
    write_u8(out, TAG_END);
}

#[cfg(test)]
pub(crate) fn reread(stack: ItemStack) -> ItemStack {
    let mut bytes = Vec::new();
    write_slot(&mut bytes, Some(&stack));
    read_slot(&mut bytes.as_slice()).unwrap().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: [u8; 5] = [0x01, 0x16, 1, 0, 0];

    fn stack(ench: &[(i16, i16)]) -> ItemStack {
        ItemStack {
            item: 278,
            count: 1,
            damage: 3,
            enchantments: ench
                .iter()
                .map(|&(id, level)| Enchantment { id, level })
                .collect(),
            tag_hash: 0,
            raw_tag: None,
            dye: None,
            skull_owner: None,
        }
    }

    fn round_trip(item: Option<ItemStack>) {
        let mut bytes = Vec::new();
        write_slot(&mut bytes, item.as_ref());
        let mut r = bytes.as_slice();
        let got = read_slot(&mut r).unwrap();
        assert!(r.is_empty());
        assert_eq!(got.as_ref().map(|s| s.item), item.as_ref().map(|s| s.item));
        assert_eq!(
            got.as_ref().map(|s| &s.enchantments),
            item.as_ref().map(|s| &s.enchantments)
        );
        let mut again = Vec::new();
        write_slot(&mut again, got.as_ref());
        assert_eq!(again, bytes);
    }

    fn with_root(tags: &[u8]) -> Vec<u8> {
        let mut bytes = HEADER.to_vec();
        bytes.extend([TAG_COMPOUND, 0, 0]);
        bytes.extend(tags);
        bytes
    }

    fn string_tag(name: &str, value: &str) -> Vec<u8> {
        let mut tag = vec![TAG_STRING];
        tag.extend((name.len() as u16).to_be_bytes());
        tag.extend(name.as_bytes());
        tag.extend((value.len() as u16).to_be_bytes());
        tag.extend(value.as_bytes());
        tag
    }

    fn display(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut tag = vec![TAG_COMPOUND, 0, 7];
        tag.extend(b"display");
        for entry in entries {
            tag.extend(entry);
        }
        tag.push(TAG_END);
        tag
    }

    fn hash_of(tags: &[u8]) -> u64 {
        let mut with_end = tags.to_vec();
        with_end.push(TAG_END);
        read_slot(&mut with_root(&with_end).as_slice())
            .unwrap()
            .unwrap()
            .tag_hash
    }

    #[test]
    fn slots_round_trip() {
        round_trip(None);
        round_trip(Some(stack(&[])));
        round_trip(Some(stack(&[(32, 5), (34, 3)])));
    }

    #[test]
    fn player_head_slots_keep_the_owner_and_round_trip_the_original_tag() {
        let mut tags = string_tag("SkullOwner", "Test_Player");
        tags.push(TAG_END);
        let mut bytes = with_root(&tags);
        bytes[..2].copy_from_slice(&397i16.to_be_bytes());
        bytes[3..5].copy_from_slice(&3i16.to_be_bytes());
        let stack = read_slot(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!(
            stack.skull_owner.as_deref(),
            Some(&mako_world::SkullOwner::Name("test_player".into()))
        );
        let mut written = Vec::new();
        write_slot(&mut written, Some(&stack));
        assert_eq!(written, bytes);

        bytes[4] = 4;
        let creeper = read_slot(&mut bytes.as_slice()).unwrap().unwrap();
        assert!(creeper.skull_owner.is_none());
    }

    #[test]
    fn unrelated_tags_are_skipped() {
        let mut tags = vec![TAG_COMPOUND, 0, 7];
        tags.extend(b"display");
        tags.extend([TAG_LIST, 0, 4]);
        tags.extend(b"Lore");
        tags.extend([TAG_STRING, 0, 0, 0, 1, 0, 2, b'h', b'i', TAG_END]);
        tags.extend([TAG_LIST, 0, 4]);
        tags.extend(b"ench");
        tags.extend([TAG_COMPOUND, 0, 0, 0, 1]);
        tags.extend([TAG_BYTE, 0, 1, b'x', 9]);
        tags.extend([TAG_SHORT, 0, 2, b'i', b'd', 0, 35]);
        tags.extend([TAG_SHORT, 0, 3, b'l', b'v', b'l', 0, 2]);
        tags.extend([TAG_END, TAG_END]);
        let item = read_slot(&mut with_root(&tags).as_slice())
            .unwrap()
            .unwrap();
        assert_eq!(item.item, 278);
        assert_eq!(item.enchantments, [Enchantment { id: 35, level: 2 }]);
    }

    #[test]
    fn tag_hash_ignores_compound_key_order() {
        let name = string_tag("Name", "Pick");
        let lore = string_tag("Owner", "Ann");
        let a = display(&[name.clone(), lore.clone()]);
        let b = display(&[lore, name]);
        assert_eq!(hash_of(&a), hash_of(&b));
    }

    #[test]
    fn tag_hash_sees_changed_values_and_missing_tags() {
        let plain = display(&[string_tag("Name", "Pick")]);
        let renamed = display(&[string_tag("Name", "Axe")]);
        assert_ne!(hash_of(&plain), hash_of(&renamed));
        let other_key = display(&[string_tag("Nome", "Pick")]);
        assert_ne!(hash_of(&plain), hash_of(&other_key));
        assert_ne!(hash_of(&plain), 0);
        assert_ne!(hash_of(&[]), 0);
        assert_eq!(
            read_slot(&mut [0, 1, 1, 0, 0, 0, TAG_END].as_slice())
                .unwrap()
                .unwrap()
                .tag_hash,
            0
        );
    }

    #[test]
    fn tag_hash_depends_on_list_order() {
        let list = |first: i32, second: i32| {
            let mut tag = vec![TAG_LIST, 0, 1, b'l', TAG_INT, 0, 0, 0, 2];
            tag.extend(first.to_be_bytes());
            tag.extend(second.to_be_bytes());
            tag
        };
        assert_ne!(hash_of(&list(1, 2)), hash_of(&list(2, 1)));
        assert_eq!(hash_of(&list(1, 2)), hash_of(&list(1, 2)));
    }

    #[test]
    fn tagged_slots_write_back_their_exact_tag_bytes() {
        let mut tags = display(&[string_tag("Name", "Pick"), string_tag("Owner", "Ann")]);
        tags.push(TAG_END);
        let bytes = with_root(&tags);
        let stack = read_slot(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!(stack.raw_tag.as_deref(), Some(&bytes[HEADER.len()..]));
        let mut again = Vec::new();
        write_slot(&mut again, Some(&stack));
        assert_eq!(again, bytes);

        let mut plain = HEADER.to_vec();
        plain.push(TAG_END);
        let stack = read_slot(&mut plain.as_slice()).unwrap().unwrap();
        assert!(stack.raw_tag.is_none());
        assert_eq!(stack.tag_hash, 0);
    }

    #[test]
    fn tag_hash_covers_enchantments() {
        let tag = |level: u8| {
            let mut tag = vec![TAG_LIST, 0, 4];
            tag.extend(b"ench");
            tag.extend([TAG_COMPOUND, 0, 0, 0, 1]);
            tag.extend([TAG_SHORT, 0, 2, b'i', b'd', 0, 32]);
            tag.extend([TAG_SHORT, 0, 3, b'l', b'v', b'l', 0, level]);
            tag.push(TAG_END);
            tag
        };
        assert_ne!(hash_of(&tag(1)), hash_of(&tag(2)));
        assert_eq!(hash_of(&tag(1)), hash_of(&tag(1)));
    }

    fn int_tag(name: &str, value: i32) -> Vec<u8> {
        let mut tag = vec![TAG_INT];
        tag.extend((name.len() as u16).to_be_bytes());
        tag.extend(name.as_bytes());
        tag.extend(value.to_be_bytes());
        tag
    }

    fn slot_with(tags: &[Vec<u8>]) -> ItemStack {
        let mut all = tags.concat();
        all.push(TAG_END);
        read_slot(&mut with_root(&all).as_slice()).unwrap().unwrap()
    }

    #[test]
    fn leather_dye_is_read_from_the_display_tag() {
        let dyed = slot_with(&[display(&[
            string_tag("Name", "Cap"),
            int_tag("color", 0x00ff_8040),
        ])]);
        assert_eq!(dyed.dye, Some(0x00ff_8040));
        let high_bits = slot_with(&[display(&[int_tag("color", -1)])]);
        assert_eq!(high_bits.dye, Some(0x00ff_ffff));
        assert_eq!(slot_with(&[]).dye, None);
        assert_eq!(slot_with(&[display(&[int_tag("Colour", 5)])]).dye, None);
        assert_eq!(
            slot_with(&[display(&[string_tag("Color", "red")])]).dye,
            None
        );
        let outside = slot_with(&[int_tag("color", 7)]);
        assert_eq!(outside.dye, None);
    }

    fn explosion(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut tag = vec![TAG_COMPOUND, 0, 9];
        tag.extend(b"Explosion");
        for entry in entries {
            tag.extend(entry);
        }
        tag.push(TAG_END);
        tag
    }

    fn colors(values: &[i32]) -> Vec<u8> {
        let mut tag = vec![TAG_INT_ARRAY, 0, 6];
        tag.extend(b"Colors");
        tag.extend((values.len() as i32).to_be_bytes());
        for value in values {
            tag.extend(value.to_be_bytes());
        }
        tag
    }

    #[test]
    fn firework_star_colour_is_the_average_explosion_colour() {
        let star = slot_with(&[explosion(&[colors(&[0x00aa_5511, 0x0000_00ff])])]);
        assert_eq!(star.dye, Some(0x0055_2a88));
        let single = slot_with(&[explosion(&[colors(&[0x00aa_5511])])]);
        assert_eq!(single.dye, Some(0x00aa_5511));
        assert_eq!(slot_with(&[explosion(&[colors(&[])])]).dye, None);
        assert_eq!(slot_with(&[explosion(&[])]).dye, None);
        assert_eq!(slot_with(&[colors(&[5])]).dye, None);
    }

    #[test]
    fn explosion_colours_change_the_tag_hash() {
        let a = slot_with(&[explosion(&[colors(&[1, 2])])]);
        let b = slot_with(&[explosion(&[colors(&[1, 3])])]);
        let again = slot_with(&[explosion(&[colors(&[1, 2])])]);
        assert_ne!(a.tag_hash, b.tag_hash);
        assert_eq!(a.tag_hash, again.tag_hash);
    }

    #[test]
    fn dye_reading_keeps_the_tag_hash_of_the_generic_path() {
        for value in [0i32, 1, -1, 0x00a0_6540] {
            let generic = hash_payload(&mut value.to_be_bytes().as_slice(), TAG_INT, 0).unwrap();
            assert_eq!(int_hash(value), generic);
        }
        let a = slot_with(&[display(&[int_tag("color", 1)])]);
        let b = slot_with(&[display(&[int_tag("color", 2)])]);
        assert_ne!(a.tag_hash, b.tag_hash);
        let reordered = slot_with(&[display(&[int_tag("color", 1), string_tag("Name", "x")])]);
        let swapped = slot_with(&[display(&[string_tag("Name", "x"), int_tag("color", 1)])]);
        assert_eq!(reordered.tag_hash, swapped.tag_hash);
    }

    #[test]
    fn a_truncated_dye_is_rejected() {
        let mut bytes = with_root(&display(&[])[..10]);
        bytes.extend([TAG_INT, 0, 5]);
        bytes.extend(b"Color");
        bytes.extend([0, 1]);
        assert!(read_slot(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn hostile_nbt_is_rejected() {
        let mut deep = with_root(&[]);
        for _ in 0..600 {
            deep.extend([TAG_COMPOUND, 0, 1, b'a']);
        }
        assert!(matches!(
            read_slot(&mut deep.as_slice()),
            Err(Error::NbtTooDeep)
        ));
        let huge = with_root(&[TAG_BYTE_ARRAY, 0, 1, b'a', 0x7f, 0xff, 0xff, 0xff]);
        assert!(read_slot(&mut huge.as_slice()).is_err());
        let negative = with_root(&[TAG_BYTE_ARRAY, 0, 1, b'a', 0xff, 0xff, 0xff, 0xff]);
        assert!(read_slot(&mut negative.as_slice()).is_err());
        let end_list = with_root(&[TAG_LIST, 0, 1, b'a', TAG_END, 0x7f, 0xff, 0xff, 0xff]);
        assert!(read_slot(&mut end_list.as_slice()).is_err());
        let ench_end_list = with_root(&[
            TAG_LIST, 0, 4, b'e', b'n', b'c', b'h', TAG_END, 0x7f, 0xff, 0xff, 0xff,
        ]);
        assert!(read_slot(&mut ench_end_list.as_slice()).is_err());
        let ench_huge = with_root(&[
            TAG_LIST, 0, 4, b'e', b'n', b'c', b'h', TAG_BYTE, 0x7f, 0xff, 0xff, 0xff,
        ]);
        assert!(read_slot(&mut ench_huge.as_slice()).is_err());
        assert!(read_slot(&mut with_root(&[]).as_slice()).is_err());
    }

    #[test]
    fn enchantment_count_is_capped() {
        let many: Vec<(i16, i16)> = (0..100).map(|i| (i, 1)).collect();
        let mut bytes = Vec::new();
        write_slot(&mut bytes, Some(&stack(&many)));
        let item = read_slot(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!(item.enchantments.len(), MAX_ENCHANTMENTS);
    }

    #[test]
    fn a_long_tag_is_kept_in_a_window_and_not_on_an_entity() {
        for len in [20_000, 30_000] {
            let bytes = with_root(&[string_tag("text", &"x".repeat(len)), vec![TAG_END]].concat());
            let item = read_window_slot(&mut bytes.as_slice()).unwrap();
            let mut again = Vec::new();
            write_slot(&mut again, item.as_ref());
            assert_eq!(again, bytes);
            let worn = read_slot(&mut bytes.as_slice()).unwrap().unwrap();
            assert!(worn.raw_tag.is_none());
            assert_eq!(worn.tag_hash, item.unwrap().tag_hash);
        }
    }
}
