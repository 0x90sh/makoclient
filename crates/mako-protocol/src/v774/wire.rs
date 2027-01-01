//! Readers for packet bodies that are already in memory. They give the same values, limits and
//! errors as the ones in `crate::codec`, which read from any stream, but take whole runs of bytes
//! at once.

use crate::error::{Error, Result};

/// The next `len` bytes.
pub(super) fn take<'a>(r: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let bytes = *r;
    let (head, rest) = bytes.split_at_checked(len).ok_or(Error::UnexpectedEof)?;
    *r = rest;
    Ok(head)
}

#[inline]
pub(super) fn read_var_int(r: &mut &[u8]) -> Result<i32> {
    let bytes = *r;
    if let Some((&byte, rest)) = bytes.split_first()
        && byte < 0x80
    {
        *r = rest;
        return Ok(i32::from(byte));
    }
    read_var::<5>(r).map(|value| value as i32)
}

#[inline]
pub(super) fn read_var_long(r: &mut &[u8]) -> Result<i64> {
    read_var::<10>(r).map(|value| value as i64)
}

fn read_var<const MAX_BYTES: usize>(r: &mut &[u8]) -> Result<u64> {
    let bytes = *r;
    let mut value = 0u64;
    for (i, &byte) in bytes.iter().take(MAX_BYTES).enumerate() {
        value |= u64::from(byte & 0x7f) << (7 * i);
        if byte < 0x80 {
            *r = &bytes[i + 1..];
            return Ok(value);
        }
    }
    Err(if bytes.len() < MAX_BYTES {
        Error::UnexpectedEof
    } else {
        Error::VarIntTooLong
    })
}

fn read_length(r: &mut &[u8]) -> Result<usize> {
    let len = read_var_int(r)?;
    usize::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))
}

pub(super) fn read_string(r: &mut &[u8], max_chars: usize) -> Result<String> {
    let len = read_length(r)?;
    let max_bytes = max_chars.saturating_mul(3);
    if len > max_bytes {
        return Err(Error::StringTooLong {
            len,
            max: max_bytes,
        });
    }
    let text = String::from_utf8_lossy(take(r, len)?).into_owned();
    // No byte becomes more than one UTF-16 unit, so only a longer text needs counting.
    if len > max_chars {
        let units = text.encode_utf16().count();
        if units > max_chars {
            return Err(Error::StringTooLong {
                len: units,
                max: max_chars,
            });
        }
    }
    Ok(text)
}

pub(super) fn read_byte_array(r: &mut &[u8], max_len: usize) -> Result<Vec<u8>> {
    let len = read_length(r)?;
    if len > max_len {
        return Err(Error::ArrayTooLong { len, max: max_len });
    }
    Ok(take(r, len)?.to_vec())
}

/// An identifier. Without a namespace it is one of `minecraft` (Minecraft Wiki, "Identifier").
/// ViaVersion leaves the namespace out, for example `sprinting` on a server of 1.20.4.
pub(super) fn read_identifier(r: &mut &[u8], max_chars: usize) -> Result<String> {
    let id = read_string(r, max_chars)?;
    Ok(match id.contains(':') {
        true => id,
        false => format!("minecraft:{id}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{self, write_string, write_var_int, write_var_long};

    /// Both readers must agree on the value or the error, and on where a good value ends.
    fn same<T: PartialEq + std::fmt::Debug>(
        bytes: &[u8],
        ours: impl Fn(&mut &[u8]) -> Result<T>,
        codec: impl Fn(&mut &[u8]) -> Result<T>,
    ) {
        let (mut a, mut b) = (bytes, bytes);
        match (ours(&mut a), codec(&mut b)) {
            (Ok(x), Ok(y)) => assert_eq!((x, a), (y, b), "{bytes:?}"),
            (Err(x), Err(y)) => assert_eq!(x.to_string(), y.to_string(), "{bytes:?}"),
            (x, y) => panic!("{bytes:?}: {x:?} and {y:?}"),
        }
    }

    #[test]
    fn var_ints_and_longs_read_like_the_codec() {
        let mut inputs: Vec<Vec<u8>> = vec![vec![], vec![0x80; 4], vec![0x80; 9], vec![0xff; 12]];
        for value in [0, 1, 127, 128, 16_383, 16_384, i32::MAX, -1, i32::MIN] {
            let mut bytes = Vec::new();
            write_var_int(&mut bytes, value);
            bytes.push(7);
            inputs.push(bytes);
        }
        for value in [i64::MAX, i64::MIN, -1, 1 << 35] {
            let mut bytes = Vec::new();
            write_var_long(&mut bytes, value);
            inputs.push(bytes);
        }
        for bytes in &inputs {
            for end in 0..=bytes.len() {
                same(&bytes[..end], read_var_int, |r| codec::read_var_int(r));
                same(&bytes[..end], read_var_long, |r| codec::read_var_long(r));
            }
        }
    }

    #[test]
    fn strings_and_byte_arrays_read_like_the_codec() {
        let mut inputs: Vec<Vec<u8>> = Vec::new();
        for text in ["", "abcd", "abcde", "ěščřž", "日本語", "😀😀", "😀😀😀"] {
            let mut bytes = Vec::new();
            write_string(&mut bytes, text, 100).unwrap();
            inputs.push(bytes);
        }
        inputs.push(vec![3, b'a', 0xff, b'b']);
        inputs.push(vec![4, 0xf0, 0x9f, 0x98, b'x', b'y']);
        let mut negative = Vec::new();
        write_var_int(&mut negative, -5);
        inputs.push(negative);
        for bytes in &inputs {
            for end in 0..=bytes.len() {
                for max in [0, 2, 4, 5, 100] {
                    same(
                        &bytes[..end],
                        |r| read_string(r, max),
                        |r| codec::read_string(r, max),
                    );
                    same(
                        &bytes[..end],
                        |r| read_byte_array(r, max),
                        |r| codec::read_byte_array(r, max),
                    );
                }
            }
        }
    }
}
