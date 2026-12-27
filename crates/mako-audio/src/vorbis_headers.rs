//! Checks the headers of an Ogg Vorbis file before the decoder reads them. The decoder reserves
//! the memory a header asks for, up to hundreds of gigabytes for a file of a few kilobytes, and
//! sounds come from resource packs a server sends.

use std::io::Cursor;

use ogg::PacketReader;

use crate::decode::DecodeError;

const COMMENT: &[u8] = b"\x03vorbis";
const SETUP: &[u8] = b"\x05vorbis";
const CODEBOOK_SYNC: u32 = 0x0056_4342;
/// The most numbers the codebooks of one header may hold together. The encoder's own largest
/// headers stay under a million.
const MAX_BOOK_VALUES: u64 = 1 << 22;

/// Fails for a file with a header that asks for more than it holds. A file can have several
/// streams one after the other, each with headers of its own.
pub(crate) fn check(bytes: &[u8]) -> Result<(), DecodeError> {
    let mut packets = PacketReader::new(Cursor::new(bytes));
    // What cannot be read here ends the decoder at the same place.
    while let Ok(Some(packet)) = packets.read_packet() {
        let sound = if let Some(body) = packet.data.strip_prefix(COMMENT) {
            comments_fit(body)
        } else if let Some(body) = packet.data.strip_prefix(SETUP) {
            codebooks_fit(body)
        } else {
            Some(())
        };
        sound.ok_or(DecodeError::Unsupported("broken vorbis header"))?;
    }
    Ok(())
}

fn comments_fit(mut body: &[u8]) -> Option<()> {
    let length = |body: &mut &[u8]| -> Option<usize> {
        let (head, rest) = body.split_first_chunk::<4>()?;
        *body = rest;
        usize::try_from(u32::from_le_bytes(*head)).ok()
    };
    let vendor = length(&mut body)?;
    body = body.get(vendor..)?;
    let count = length(&mut body)?;
    if count > body.len() / 4 {
        return None;
    }
    for _ in 0..count {
        let comment = length(&mut body)?;
        body = body.get(comment..)?;
    }
    Some(())
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, count: u32) -> Option<u32> {
        let mut value = 0;
        for bit in 0..count {
            let byte = *self.bytes.get(self.at / 8)?;
            value |= u32::from(byte >> (self.at % 8) & 1) << bit;
            self.at += 1;
        }
        Some(value)
    }

    fn skip(&mut self, count: u64) -> Option<()> {
        let at = usize::try_from(count).ok()?.checked_add(self.at)?;
        self.at = (at <= self.bytes.len() * 8).then_some(at)?;
        Some(())
    }
}

/// Reads the codebooks, the first part of a setup header (Vorbis I specification, 3.2.1).
fn codebooks_fit(body: &[u8]) -> Option<()> {
    let mut bits = Bits { bytes: body, at: 0 };
    let mut left = MAX_BOOK_VALUES;
    let books = bits.read(8)? + 1;
    for _ in 0..books {
        if bits.read(24)? != CODEBOOK_SYNC {
            return None;
        }
        let dimensions = bits.read(16)?;
        let entries = bits.read(24)?;
        if dimensions == 0 || entries == 0 {
            return None;
        }
        let values = u64::from(dimensions) * u64::from(entries);
        left = left.checked_sub(values)?;
        skip_lengths(&mut bits, entries)?;
        let kind = bits.read(4)?;
        let numbers = match kind {
            0 => continue,
            1 => u64::from(root(entries, dimensions)),
            2 => values,
            _ => return None,
        };
        bits.skip(64)?;
        let width = bits.read(4)? + 1;
        bits.skip(1)?;
        bits.skip(numbers * u64::from(width))?;
    }
    Some(())
}

fn skip_lengths(bits: &mut Bits<'_>, entries: u32) -> Option<()> {
    let ordered = bits.read(1)? == 1;
    if !ordered {
        let sparse = bits.read(1)? == 1;
        for _ in 0..entries {
            if !sparse || bits.read(1)? == 1 {
                bits.skip(5)?;
            }
        }
        return Some(());
    }
    bits.skip(5)?;
    let mut done = 0;
    while done < entries {
        let most = entries - done;
        let run = bits.read(u32::BITS - most.leading_zeros())?;
        done += (run <= most).then_some(run)?;
    }
    Some(())
}

/// The largest whole number that, to the power of `dimensions`, is at most `entries`.
fn root(entries: u32, dimensions: u32) -> u32 {
    let fits = |base: u32| {
        base.checked_pow(dimensions)
            .is_some_and(|power| power <= entries)
    };
    let mut base = 1;
    let mut step = 1 << 23;
    while step > 0 {
        if fits(base + step) {
            base += step;
        }
        step /= 2;
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_match_their_definition() {
        for (entries, dimensions, expected) in [
            (1, 1, 1),
            (81, 4, 3),
            (80, 4, 2),
            (6561, 8, 3),
            (0x00ff_ffff, 1, 0x00ff_ffff),
            (0x00ff_ffff, 2, 4095),
            (100, 65_535, 1),
        ] {
            assert_eq!(
                root(entries, dimensions),
                expected,
                "{entries} {dimensions}"
            );
        }
    }

    #[test]
    fn comment_lengths_must_fit_the_packet() {
        let packet = |parts: &[&[u8]]| parts.concat();
        let good = packet(&[
            &[2, 0, 0, 0],
            b"me",
            &[1, 0, 0, 0],
            &[3, 0, 0, 0],
            b"A=b",
            &[1],
        ]);
        assert!(comments_fit(&good).is_some());
        let many = packet(&[&[0; 4], &[0xff; 4], &[1]]);
        assert!(comments_fit(&many).is_none());
        let long = packet(&[&[0xff, 0xff, 0xff, 0x7f], b"me"]);
        assert!(comments_fit(&long).is_none());
    }

    #[test]
    fn a_codebook_of_billions_of_values_is_refused() {
        // One book: sync pattern, 65535 dimensions, 2^24 - 1 entries.
        let body = [0, 0x42, 0x43, 0x56, 0xff, 0xff, 0xff, 0xff, 0xff];
        let mut padded = body.to_vec();
        padded.resize(64 * 1024, 0);
        assert!(codebooks_fit(&padded).is_none());
    }
}
