use std::io::Read;

use crate::error::{Error, Result};

pub const MAX_STRING_CHARS: usize = 32767;

/// Data is read in steps of this size, so a length without the bytes to back it never makes a
/// large buffer.
const READ_STEP: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

fn read_array<const N: usize, R: Read>(r: &mut R) -> Result<[u8; N]> {
    let mut buf = [0u8; N];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

pub fn read_u8<R: Read>(r: &mut R) -> Result<u8> {
    Ok(read_array::<1, _>(r)?[0])
}

pub fn read_i8<R: Read>(r: &mut R) -> Result<i8> {
    Ok(read_u8(r)? as i8)
}

pub fn read_bool<R: Read>(r: &mut R) -> Result<bool> {
    Ok(read_u8(r)? != 0)
}

pub fn read_u16<R: Read>(r: &mut R) -> Result<u16> {
    Ok(u16::from_be_bytes(read_array(r)?))
}

pub fn read_i16<R: Read>(r: &mut R) -> Result<i16> {
    Ok(i16::from_be_bytes(read_array(r)?))
}

pub fn read_i32<R: Read>(r: &mut R) -> Result<i32> {
    Ok(i32::from_be_bytes(read_array(r)?))
}

pub fn read_i64<R: Read>(r: &mut R) -> Result<i64> {
    Ok(i64::from_be_bytes(read_array(r)?))
}

pub fn read_f32<R: Read>(r: &mut R) -> Result<f32> {
    Ok(f32::from_be_bytes(read_array(r)?))
}

pub fn read_f64<R: Read>(r: &mut R) -> Result<f64> {
    Ok(f64::from_be_bytes(read_array(r)?))
}

pub fn read_uuid<R: Read>(r: &mut R) -> Result<u128> {
    Ok(u128::from_be_bytes(read_array(r)?))
}

pub fn read_var_int<R: Read>(r: &mut R) -> Result<i32> {
    let mut value = 0u32;
    for i in 0..5 {
        let byte = read_u8(r)?;
        value |= u32::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value as i32);
        }
    }
    Err(Error::VarIntTooLong)
}

pub fn read_var_long<R: Read>(r: &mut R) -> Result<i64> {
    let mut value = 0u64;
    for i in 0..10 {
        let byte = read_u8(r)?;
        value |= u64::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value as i64);
        }
    }
    Err(Error::VarIntTooLong)
}

fn read_length<R: Read>(r: &mut R) -> Result<usize> {
    let len = read_var_int(r)?;
    usize::try_from(len).map_err(|_| Error::NegativeLength(i64::from(len)))
}

pub(crate) fn read_exact_vec<R: Read>(r: &mut R, len: usize) -> Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(len.min(READ_STEP));
    read_exact_into(r, len, &mut buf)?;
    Ok(buf)
}

/// Replaces what is in `buf` with the next `len` bytes.
pub(crate) fn read_exact_into<R: Read>(r: &mut R, len: usize, buf: &mut Vec<u8>) -> Result<()> {
    buf.clear();
    while buf.len() < len {
        let start = buf.len();
        buf.resize(start + (len - start).min(READ_STEP), 0);
        r.read_exact(&mut buf[start..])?;
    }
    Ok(())
}

pub fn read_byte_array<R: Read>(r: &mut R, max_len: usize) -> Result<Vec<u8>> {
    let len = read_length(r)?;
    if len > max_len {
        return Err(Error::ArrayTooLong { len, max: max_len });
    }
    read_exact_vec(r, len)
}

/// Like [`read_byte_array`], but borrows the bytes from the packet.
pub(crate) fn read_byte_slice<'a>(r: &mut &'a [u8], max_len: usize) -> Result<&'a [u8]> {
    let len = read_length(r)?;
    if len > max_len {
        return Err(Error::ArrayTooLong { len, max: max_len });
    }
    let (data, rest) = r.split_at_checked(len).ok_or(Error::UnexpectedEof)?;
    *r = rest;
    Ok(data)
}

pub fn read_remaining<R: Read>(r: &mut R, max_len: usize) -> Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(64);
    r.take(max_len as u64 + 1).read_to_end(&mut buf)?;
    if buf.len() > max_len {
        return Err(Error::ArrayTooLong {
            len: buf.len(),
            max: max_len,
        });
    }
    Ok(buf)
}

pub fn read_string<R: Read>(r: &mut R, max_chars: usize) -> Result<String> {
    let len = read_length(r)?;
    let max_bytes = max_chars.saturating_mul(3);
    if len > max_bytes {
        return Err(Error::StringTooLong {
            len,
            max: max_bytes,
        });
    }
    let s = String::from_utf8(read_exact_vec(r, len)?)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    // A string never has more UTF-16 units than UTF-8 bytes, so only longer ones are counted.
    if len > max_chars {
        check_units(&s, max_chars)?;
    }
    Ok(s)
}

/// Steps over a string with the same checks as [`read_string`], without making one.
pub(crate) fn skip_string(r: &mut &[u8], max_chars: usize) -> Result<()> {
    let len = read_length(r)?;
    let max_bytes = max_chars.saturating_mul(3);
    if len > max_bytes {
        return Err(Error::StringTooLong {
            len,
            max: max_bytes,
        });
    }
    let (bytes, rest) = r.split_at_checked(len).ok_or(Error::UnexpectedEof)?;
    if len > max_chars {
        check_units(&String::from_utf8_lossy(bytes), max_chars)?;
    }
    *r = rest;
    Ok(())
}

fn check_units(s: &str, max_chars: usize) -> Result<()> {
    let units = s.encode_utf16().count();
    if units > max_chars {
        return Err(Error::StringTooLong {
            len: units,
            max: max_chars,
        });
    }
    Ok(())
}

pub fn read_position<R: Read>(r: &mut R) -> Result<Position> {
    let raw = read_i64(r)?;
    Ok(Position {
        x: (raw >> 38) as i32,
        y: ((raw << 26) >> 52) as i32,
        z: ((raw << 38) >> 38) as i32,
    })
}

pub fn write_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}

pub fn write_i8(out: &mut Vec<u8>, v: i8) {
    out.push(v as u8);
}

pub fn write_bool(out: &mut Vec<u8>, v: bool) {
    out.push(u8::from(v));
}

pub fn write_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn write_i16(out: &mut Vec<u8>, v: i16) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn write_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn write_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn write_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn write_f64(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn write_uuid(out: &mut Vec<u8>, v: u128) {
    out.extend_from_slice(&v.to_be_bytes());
}

pub fn write_var_int(out: &mut Vec<u8>, v: i32) {
    let mut v = v as u32;
    while v >= 0x80 {
        out.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub fn write_var_long(out: &mut Vec<u8>, v: i64) {
    let mut v = v as u64;
    while v >= 0x80 {
        out.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub fn var_int_len(v: i32) -> usize {
    let v = v as u32;
    match v {
        0..=0x7f => 1,
        0x80..=0x3fff => 2,
        0x4000..=0x1f_ffff => 3,
        0x20_0000..=0x0fff_ffff => 4,
        _ => 5,
    }
}

fn write_length(out: &mut Vec<u8>, len: usize) -> Result<()> {
    let len = i32::try_from(len).map_err(|_| Error::FrameTooLarge(len))?;
    write_var_int(out, len);
    Ok(())
}

pub fn write_byte_array(out: &mut Vec<u8>, data: &[u8], max_len: usize) -> Result<()> {
    if data.len() > max_len {
        return Err(Error::ArrayTooLong {
            len: data.len(),
            max: max_len,
        });
    }
    write_length(out, data.len())?;
    out.extend_from_slice(data);
    Ok(())
}

pub fn write_string(out: &mut Vec<u8>, s: &str, max_chars: usize) -> Result<()> {
    if s.len() > max_chars {
        check_units(s, max_chars)?;
    }
    write_length(out, s.len())?;
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

pub fn write_position(out: &mut Vec<u8>, p: Position) {
    let raw = ((i64::from(p.x) & 0x3ff_ffff) << 38)
        | ((i64::from(p.y) & 0xfff) << 26)
        | (i64::from(p.z) & 0x3ff_ffff);
    write_i64(out, raw);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var_int_bytes(v: i32) -> Vec<u8> {
        let mut out = Vec::new();
        write_var_int(&mut out, v);
        out
    }

    #[test]
    fn var_int_vectors() {
        let cases: &[(i32, &[u8])] = &[
            (0, &[0x00]),
            (1, &[0x01]),
            (127, &[0x7f]),
            (128, &[0x80, 0x01]),
            (255, &[0xff, 0x01]),
            (25565, &[0xdd, 0xc7, 0x01]),
            (2147483647, &[0xff, 0xff, 0xff, 0xff, 0x07]),
            (-1, &[0xff, 0xff, 0xff, 0xff, 0x0f]),
            (-2147483648, &[0x80, 0x80, 0x80, 0x80, 0x08]),
        ];
        for (value, bytes) in cases {
            assert_eq!(&var_int_bytes(*value), bytes);
            assert_eq!(var_int_len(*value), bytes.len());
            assert_eq!(read_var_int(&mut &bytes[..]).unwrap(), *value);
        }
    }

    #[test]
    fn var_long_vectors() {
        let cases: &[(i64, &[u8])] = &[
            (0, &[0x00]),
            (1, &[0x01]),
            (127, &[0x7f]),
            (128, &[0x80, 0x01]),
            (255, &[0xff, 0x01]),
            (2147483647, &[0xff, 0xff, 0xff, 0xff, 0x07]),
            (
                9223372036854775807,
                &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f],
            ),
            (
                -1,
                &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
            ),
            (
                -2147483648,
                &[0x80, 0x80, 0x80, 0x80, 0xf8, 0xff, 0xff, 0xff, 0xff, 0x01],
            ),
            (
                i64::MIN,
                &[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01],
            ),
        ];
        for (value, bytes) in cases {
            let mut out = Vec::new();
            write_var_long(&mut out, *value);
            assert_eq!(&out, bytes);
            assert_eq!(read_var_long(&mut &bytes[..]).unwrap(), *value);
        }
    }

    #[test]
    fn overlong_var_int_fails() {
        let bytes = [0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
        assert!(matches!(
            read_var_int(&mut &bytes[..]),
            Err(Error::VarIntTooLong)
        ));
        let bytes = [0x80u8; 11];
        assert!(matches!(
            read_var_long(&mut &bytes[..]),
            Err(Error::VarIntTooLong)
        ));
    }

    #[test]
    fn short_input_fails() {
        assert!(matches!(
            read_var_int(&mut &[0x80u8][..]),
            Err(Error::UnexpectedEof)
        ));
        assert!(matches!(
            read_i32(&mut &[0u8, 1][..]),
            Err(Error::UnexpectedEof)
        ));
        assert!(matches!(
            read_string(&mut &[5u8, b'a'][..], 10),
            Err(Error::UnexpectedEof)
        ));
    }

    #[test]
    fn fixed_width_round_trip() {
        let mut out = Vec::new();
        write_bool(&mut out, true);
        write_i8(&mut out, -5);
        write_u8(&mut out, 200);
        write_i16(&mut out, -1234);
        write_u16(&mut out, 65000);
        write_i32(&mut out, -123456789);
        write_i64(&mut out, i64::MIN + 7);
        write_f32(&mut out, 1.5);
        write_f64(&mut out, -2.25);
        write_uuid(&mut out, 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        let mut r = &out[..];
        assert!(read_bool(&mut r).unwrap());
        assert_eq!(read_i8(&mut r).unwrap(), -5);
        assert_eq!(read_u8(&mut r).unwrap(), 200);
        assert_eq!(read_i16(&mut r).unwrap(), -1234);
        assert_eq!(read_u16(&mut r).unwrap(), 65000);
        assert_eq!(read_i32(&mut r).unwrap(), -123456789);
        assert_eq!(read_i64(&mut r).unwrap(), i64::MIN + 7);
        assert_eq!(read_f32(&mut r).unwrap(), 1.5);
        assert_eq!(read_f64(&mut r).unwrap(), -2.25);
        assert_eq!(
            read_uuid(&mut r).unwrap(),
            0x0123_4567_89ab_cdef_0123_4567_89ab_cdef
        );
        assert!(r.is_empty());
    }

    #[test]
    fn string_round_trip() {
        let mut out = Vec::new();
        write_string(&mut out, "héllo §a 日本 😀", 100).unwrap();
        assert_eq!(read_string(&mut &out[..], 100).unwrap(), "héllo §a 日本 😀");
    }

    #[test]
    fn string_limits() {
        let mut out = Vec::new();
        assert!(matches!(
            write_string(&mut out, "abcdef", 5),
            Err(Error::StringTooLong { .. })
        ));
        let long = "a".repeat(MAX_STRING_CHARS);
        write_string(&mut out, &long, MAX_STRING_CHARS).unwrap();
        assert_eq!(read_string(&mut &out[..], MAX_STRING_CHARS).unwrap(), long);
        let too_long = "a".repeat(MAX_STRING_CHARS + 1);
        assert!(write_string(&mut Vec::new(), &too_long, MAX_STRING_CHARS).is_err());

        let mut out = Vec::new();
        write_string(&mut out, "abcdef", 100).unwrap();
        assert!(matches!(
            read_string(&mut &out[..], 5),
            Err(Error::StringTooLong { .. })
        ));
    }

    #[test]
    fn string_huge_declared_length_is_rejected_without_allocation() {
        let mut out = Vec::new();
        write_var_int(&mut out, i32::MAX);
        assert!(matches!(
            read_string(&mut &out[..], MAX_STRING_CHARS),
            Err(Error::StringTooLong { .. })
        ));
    }

    #[test]
    fn skipping_a_string_checks_the_same_things_as_reading_it() {
        let cases: [(&[u8], usize); 8] = [
            (&[0, 9], 5),
            (&[3, b'a', b'b', b'c', 9], 5),
            (&[3, b'a', b'b', b'c', 9], 2),
            (&[3, b'a', 0xff, b'b', 9], 10),
            (&[4, 0xff, 0xff, 0xff, 0xff, 9], 3),
            (&[4, 0xf0, 0x9f, 0x98, 0x80, 9], 2),
            (&[5, b'a'], 10),
            (&[40, b'a'], 10),
        ];
        for (bytes, max) in cases {
            let (mut read, mut skipped) = (bytes, bytes);
            let expected = read_string(&mut read, max).map(|_| read);
            let actual = skip_string(&mut skipped, max).map(|()| skipped);
            assert_eq!(format!("{expected:?}"), format!("{actual:?}"), "{bytes:?}");
        }
    }

    #[test]
    fn borrowed_byte_arrays_keep_the_limits() {
        let data = [3u8, 1, 2, 3, 9];
        let mut r = &data[..];
        assert_eq!(read_byte_slice(&mut r, 3).unwrap(), [1, 2, 3]);
        assert_eq!(r, [9]);
        assert!(matches!(
            read_byte_slice(&mut &data[..], 2),
            Err(Error::ArrayTooLong { len: 3, max: 2 })
        ));
        assert!(matches!(
            read_byte_slice(&mut &data[..3], 3),
            Err(Error::UnexpectedEof)
        ));
    }

    #[test]
    fn string_negative_length() {
        let mut out = Vec::new();
        write_var_int(&mut out, -1);
        assert!(matches!(
            read_string(&mut &out[..], 10),
            Err(Error::NegativeLength(-1))
        ));
    }

    #[test]
    fn string_invalid_utf8_is_replaced() {
        let bytes = [3u8, b'a', 0xff, b'b'];
        assert_eq!(read_string(&mut &bytes[..], 10).unwrap(), "a\u{fffd}b");
    }

    #[test]
    fn string_invalid_utf8_still_counts_length_limit() {
        let bytes = [4u8, 0xff, 0xff, 0xff, 0xff];
        assert!(matches!(
            read_string(&mut &bytes[..], 3),
            Err(Error::StringTooLong { len: 4, max: 3 })
        ));
    }

    #[test]
    fn byte_array_round_trip_and_limit() {
        let mut out = Vec::new();
        write_byte_array(&mut out, &[1, 2, 3], 4).unwrap();
        assert_eq!(read_byte_array(&mut &out[..], 4).unwrap(), vec![1, 2, 3]);
        assert!(matches!(
            read_byte_array(&mut &out[..], 2),
            Err(Error::ArrayTooLong { .. })
        ));
        assert!(write_byte_array(&mut Vec::new(), &[0; 5], 4).is_err());
    }

    #[test]
    fn long_byte_arrays_are_read_whole_and_short_input_is_an_error() {
        let data: Vec<u8> = (0..READ_STEP * 2 + 77).map(|i| (i % 251) as u8).collect();
        assert_eq!(read_exact_vec(&mut &data[..], data.len()).unwrap(), data);
        assert!(read_exact_vec(&mut &data[..], 0).unwrap().is_empty());
        assert!(matches!(
            read_exact_vec(&mut &data[..], data.len() + 1),
            Err(Error::UnexpectedEof)
        ));
    }

    #[test]
    fn position_round_trip() {
        let cases = [
            (0, 0, 0),
            (1, 2, 3),
            (-1, -1, -1),
            (-33554432, -2048, -33554432),
            (33554431, 2047, 33554431),
            (-100, 64, 250),
            (18357644, 831, -20882616),
        ];
        for (x, y, z) in cases {
            let p = Position { x, y, z };
            let mut out = Vec::new();
            write_position(&mut out, p);
            assert_eq!(out.len(), 8);
            assert_eq!(read_position(&mut &out[..]).unwrap(), p);
        }
    }

    #[test]
    fn position_known_encoding() {
        let mut out = Vec::new();
        write_position(
            &mut out,
            Position {
                x: 18357644,
                y: 831,
                z: -20882616,
            },
        );
        assert_eq!(out, 0x4607_630C_FEC1_5B48u64.to_be_bytes());
    }
}
