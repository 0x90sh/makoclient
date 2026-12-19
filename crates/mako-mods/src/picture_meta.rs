//! Removes metadata (EXIF, XMP, IPTC, text and comments) from theme pictures without touching the image
//! data, so a phone photo's GPS position never ends up in a shared `.makotheme`.
//!
//! The pictures are walked as containers only, nothing is decoded: JPEG segments, PNG chunks and WebP RIFF
//! chunks. What is kept is what draws the picture: the image data, the colour profile (ICC) and the
//! container headers. Data after the end of the picture (a phone's extra pictures, such as depth or HDR
//! maps, which carry their own EXIF) is dropped too. The EXIF orientation is read first and returned, so a
//! caller that can decode pictures can turn the pixels before the tag is gone.

/// The picture formats a theme may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureFormat {
    Png,
    Jpeg,
    WebP,
}

impl PictureFormat {
    /// The format from the first bytes, or `None` for anything else.
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(PNG_SIGNATURE) {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::WebP)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PictureError {
    #[error("the file is not a PNG, JPEG or WebP picture")]
    NotAPicture,
    #[error("the picture is damaged")]
    Damaged,
}

/// A picture with its metadata removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stripped {
    pub bytes: Vec<u8>,
    pub format: PictureFormat,
    /// The EXIF orientation the picture had (1 to 8; 1 is upright and also used when there was none).
    pub orientation: u8,
    /// Whether anything was removed.
    pub removed: bool,
}

/// Removes metadata from a PNG, JPEG or WebP picture. The image data is copied byte for byte.
pub fn strip_metadata(bytes: &[u8]) -> Result<Stripped, PictureError> {
    let format = PictureFormat::sniff(bytes).ok_or(PictureError::NotAPicture)?;
    let (out, orientation) = match format {
        PictureFormat::Jpeg => strip_jpeg(bytes)?,
        PictureFormat::Png => strip_png(bytes)?,
        PictureFormat::WebP => strip_webp(bytes)?,
    };
    Ok(Stripped {
        removed: out.len() != bytes.len() || out != bytes,
        bytes: out,
        format,
        orientation: orientation.unwrap_or(1),
    })
}

const PNG_SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
const EXIF_HEADER: &[u8] = b"Exif\0\0";
const ICC_HEADER: &[u8] = b"ICC_PROFILE\0";

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// The orientation tag (0x0112) of the first image directory of a TIFF block, as EXIF stores it.
fn tiff_orientation(tiff: &[u8]) -> Option<u8> {
    let tiff = tiff.strip_prefix(EXIF_HEADER).unwrap_or(tiff);
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let pair: [u8; 2] = tiff.get(at..at + 2)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let quad: [u8; 4] = tiff.get(at..at + 4)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(quad)
        } else {
            u32::from_be_bytes(quad)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let directory = usize::try_from(u32_at(4)?).ok()?;
    let count = usize::from(u16_at(directory)?);
    (0..count).find_map(|index| {
        let entry = directory.checked_add(2 + index * 12)?;
        (u16_at(entry)? == 0x0112 && u16_at(entry + 2)? == 3)
            .then(|| u16_at(entry + 8))
            .flatten()
            .and_then(|value| u8::try_from(value).ok())
            .filter(|value| (1..=8).contains(value))
    })
}

/// JPEG segments that are kept: JFIF (APP0), the ICC profile (APP2 starting with `ICC_PROFILE`) and Adobe
/// (APP14, which says how the colours are stored). Every other APPn (EXIF, XMP, IPTC, maker data, the
/// multi-picture index) and comments are dropped.
fn keep_jpeg_segment(marker: u8, data: &[u8]) -> bool {
    match marker {
        0xE0 | 0xEE => true,
        0xE2 => data.starts_with(ICC_HEADER),
        0xE1 | 0xE3..=0xED | 0xEF | 0xFE => false,
        _ => true,
    }
}

fn strip_jpeg(bytes: &[u8]) -> Result<(Vec<u8>, Option<u8>), PictureError> {
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(&[0xFF, 0xD8]);
    let mut orientation = None;
    let mut at = 2;
    loop {
        if bytes.get(at) != Some(&0xFF) {
            return Err(PictureError::Damaged);
        }
        while bytes.get(at + 1) == Some(&0xFF) {
            at += 1;
        }
        let marker = *bytes.get(at + 1).ok_or(PictureError::Damaged)?;
        match marker {
            0xD9 => {
                out.extend_from_slice(&[0xFF, 0xD9]);
                return Ok((out, orientation));
            }
            0x01 | 0xD0..=0xD7 => {
                out.extend_from_slice(&[0xFF, marker]);
                at += 2;
                continue;
            }
            _ => {}
        }
        let length = usize::from(be16(bytes, at + 2).ok_or(PictureError::Damaged)?);
        if length < 2 {
            return Err(PictureError::Damaged);
        }
        let end = at + 2 + length;
        let segment = bytes.get(at..end).ok_or(PictureError::Damaged)?;
        let data = &segment[4..];
        if marker == 0xE1 && data.starts_with(EXIF_HEADER) && orientation.is_none() {
            orientation = tiff_orientation(data);
        }
        if keep_jpeg_segment(marker, data) {
            out.extend_from_slice(segment);
        }
        at = end;
        if marker == 0xDA {
            // Entropy-coded data runs to the next marker that is not a stuffed 0xFF00 or a restart marker.
            let start = at;
            loop {
                match (bytes.get(at), bytes.get(at + 1)) {
                    (Some(0xFF), Some(next)) if *next == 0x00 || (0xD0..=0xD7).contains(next) => {
                        at += 2;
                    }
                    (Some(0xFF), Some(_)) => break,
                    (Some(_), _) => at += 1,
                    (None, _) => return Err(PictureError::Damaged),
                }
            }
            out.extend_from_slice(&bytes[start..at]);
        }
    }
}

fn strip_png(bytes: &[u8]) -> Result<(Vec<u8>, Option<u8>), PictureError> {
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(PNG_SIGNATURE);
    let mut orientation = None;
    let mut at = PNG_SIGNATURE.len();
    loop {
        let length = usize::try_from(be32(bytes, at).ok_or(PictureError::Damaged)?)
            .map_err(|_| PictureError::Damaged)?;
        let end = at
            .checked_add(12)
            .and_then(|value| value.checked_add(length))
            .ok_or(PictureError::Damaged)?;
        let chunk = bytes.get(at..end).ok_or(PictureError::Damaged)?;
        let kind = &chunk[4..8];
        if kind == b"eXIf" && orientation.is_none() {
            orientation = tiff_orientation(&chunk[8..8 + length]);
        }
        if !matches!(kind, b"eXIf" | b"tEXt" | b"iTXt" | b"zTXt") {
            out.extend_from_slice(chunk);
        }
        at = end;
        if kind == b"IEND" {
            return Ok((out, orientation));
        }
    }
}

fn strip_webp(bytes: &[u8]) -> Result<(Vec<u8>, Option<u8>), PictureError> {
    let size = usize::try_from(le32(bytes, 4).ok_or(PictureError::Damaged)?)
        .map_err(|_| PictureError::Damaged)?;
    let end = size.checked_add(8).ok_or(PictureError::Damaged)?;
    let body = bytes.get(12..end).ok_or(PictureError::Damaged)?;
    let mut chunks = Vec::with_capacity(body.len());
    let mut orientation = None;
    let mut at = 0;
    while at < body.len() {
        let length = usize::try_from(le32(body, at + 4).ok_or(PictureError::Damaged)?)
            .map_err(|_| PictureError::Damaged)?;
        let padded = length
            .checked_add(length & 1)
            .ok_or(PictureError::Damaged)?;
        let next = at
            .checked_add(8)
            .and_then(|value| value.checked_add(padded))
            .ok_or(PictureError::Damaged)?;
        // The last chunk's padding byte is sometimes missing; take what is there.
        let chunk = body
            .get(at..next)
            .or_else(|| body.get(at..at + 8 + length))
            .ok_or(PictureError::Damaged)?;
        let kind = &chunk[..4];
        match kind {
            b"EXIF" => {
                if orientation.is_none() {
                    orientation = tiff_orientation(&chunk[8..8 + length]);
                }
            }
            b"XMP " => {}
            b"VP8X" => {
                let mut header = chunk.to_vec();
                if let Some(flags) = header.get_mut(8) {
                    *flags &= !(0x08 | 0x04);
                }
                chunks.extend_from_slice(&header);
            }
            _ => chunks.extend_from_slice(chunk),
        }
        at = next;
    }
    let riff_size = u32::try_from(chunks.len() + 4).map_err(|_| PictureError::Damaged)?;
    let mut out = Vec::with_capacity(chunks.len() + 12);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(&chunks);
    Ok((out, orientation))
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! Small hand-built pictures with GPS EXIF, XMP and text, for tests here and in the theme writer.

    /// A TIFF block (little-endian) with an orientation tag and a GPS pointer to a GPS latitude.
    pub fn exif_tiff(orientation: u16) -> Vec<u8> {
        let mut tiff = b"II*\0".to_vec();
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        // Orientation, SHORT, count 1.
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&[0, 0]);
        // GPS IFD pointer.
        tiff.extend_from_slice(&0x8825u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&38u32.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x0001u16.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&2u32.to_le_bytes());
        tiff.extend_from_slice(b"N\0\0\0");
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(GPS_MARK);
        tiff
    }

    /// Text that stands for the GPS position: a test checks it is gone.
    pub const GPS_MARK: &[u8] = b"GPS 50.0755N 14.4378E";

    fn segment(marker: u8, data: &[u8]) -> Vec<u8> {
        let mut out = vec![0xFF, marker];
        out.extend_from_slice(&u16::try_from(data.len() + 2).unwrap_or(0).to_be_bytes());
        out.extend_from_slice(data);
        out
    }

    /// A JPEG skeleton: JFIF, EXIF with GPS, XMP, ICC, IPTC, a comment, then a scan whose data holds a
    /// stuffed 0xFF00 and a restart marker, then a trailing extra picture after the end.
    pub fn jpeg(orientation: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        out.extend(segment(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"));
        let mut exif = b"Exif\0\0".to_vec();
        exif.extend(exif_tiff(orientation));
        out.extend(segment(0xE1, &exif));
        out.extend(segment(
            0xE1,
            b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>GPS 50.0755N 14.4378E</x:xmpmeta>",
        ));
        out.extend(segment(0xE2, b"ICC_PROFILE\0\x01\x01profile-bytes"));
        out.extend(segment(0xED, b"Photoshop 3.0\0IPTC city Prague"));
        out.extend(segment(0xFE, b"taken at home"));
        out.extend(segment(0xDB, &[0; 65]));
        out.extend(segment(0xC0, &[8, 0, 1, 0, 1, 1, 1, 0x11, 0]));
        out.extend(segment(0xDA, &[1, 1, 0, 0, 63, 0]));
        out.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34, 0xFF, 0xD0, 0x56]);
        out.extend_from_slice(&[0xFF, 0xD9]);
        out.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1]);
        out.extend_from_slice(GPS_MARK);
        out
    }

    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = u32::try_from(data.len())
            .unwrap_or(0)
            .to_be_bytes()
            .to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    }

    /// A PNG skeleton with eXIf (GPS), tEXt, iTXt and zTXt chunks next to IHDR, iCCP, IDAT and IEND.
    /// `pixels` goes into IDAT, so different calls make different files.
    pub fn png(pixels: &[u8]) -> Vec<u8> {
        let mut out = super::PNG_SIGNATURE.to_vec();
        out.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
        out.extend(chunk(b"iCCP", b"icc\0\0profile"));
        out.extend(chunk(b"eXIf", &exif_tiff(1)));
        out.extend(chunk(b"tEXt", b"Comment\0GPS 50.0755N 14.4378E"));
        out.extend(chunk(b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0<x/>"));
        out.extend(chunk(b"zTXt", b"Author\0\0x"));
        out.extend(chunk(b"IDAT", pixels));
        out.extend(chunk(b"IEND", &[]));
        out
    }

    /// The same PNG with only the drawing chunks.
    pub fn clean_png(pixels: &[u8]) -> Vec<u8> {
        let mut out = super::PNG_SIGNATURE.to_vec();
        out.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]));
        out.extend(chunk(b"iCCP", b"icc\0\0profile"));
        out.extend(chunk(b"IDAT", pixels));
        out.extend(chunk(b"IEND", &[]));
        out
    }

    fn riff_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = kind.to_vec();
        out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
        out
    }

    /// An extended WebP with ICC, EXIF (GPS) and XMP chunks around a VP8L image chunk.
    pub fn webp(orientation: u16) -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        body.extend(riff_chunk(b"VP8X", &[0x2C, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        body.extend(riff_chunk(b"ICCP", b"profile"));
        body.extend(riff_chunk(b"VP8L", b"\x2f\0\0\0\0image"));
        body.extend(riff_chunk(b"EXIF", &exif_tiff(orientation)));
        body.extend(riff_chunk(b"XMP ", b"<x>GPS 50.0755N 14.4378E</x>"));
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(0).to_le_bytes());
        out.extend(body);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    #[test]
    fn a_jpeg_loses_exif_xmp_iptc_comments_and_the_trailing_picture() {
        let source = jpeg(6);
        assert!(contains(&source, GPS_MARK));
        let stripped = strip_metadata(&source).unwrap();
        assert_eq!(stripped.format, PictureFormat::Jpeg);
        assert_eq!(stripped.orientation, 6);
        assert!(stripped.removed);
        let out = &stripped.bytes;
        assert!(!contains(out, GPS_MARK));
        assert!(!contains(out, b"Exif"));
        assert!(!contains(out, b"Photoshop"));
        assert!(!contains(out, b"taken at home"));
        assert!(contains(out, b"ICC_PROFILE"));
        assert!(contains(out, b"JFIF"));
        assert!(out.ends_with(&[0x12, 0xFF, 0x00, 0x34, 0xFF, 0xD0, 0x56, 0xFF, 0xD9]));
        let again = strip_metadata(out).unwrap();
        assert!(!again.removed);
        assert_eq!(again.orientation, 1);
    }

    #[test]
    fn a_png_keeps_only_drawing_chunks() {
        let stripped = strip_metadata(&png(b"pixels")).unwrap();
        assert_eq!(stripped.format, PictureFormat::Png);
        assert_eq!(stripped.bytes, clean_png(b"pixels"));
        assert!(stripped.removed);
        assert!(!strip_metadata(&clean_png(b"pixels")).unwrap().removed);
    }

    #[test]
    fn a_webp_loses_exif_and_xmp_and_its_flags() {
        let stripped = strip_metadata(&webp(8)).unwrap();
        assert_eq!(stripped.format, PictureFormat::WebP);
        assert_eq!(stripped.orientation, 8);
        let out = &stripped.bytes;
        assert!(!contains(out, GPS_MARK));
        assert!(!contains(out, b"EXIF"));
        assert!(contains(out, b"ICCP"));
        assert!(contains(out, b"image"));
        assert_eq!(out[20] & 0x0C, 0, "EXIF and XMP flags are cleared");
        assert_eq!(out[20] & 0x20, 0x20, "the ICC flag stays");
        let size = u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize;
        assert_eq!(size + 8, out.len());
        assert!(!strip_metadata(out).unwrap().removed);
    }

    #[test]
    fn other_files_and_damaged_pictures_are_refused() {
        assert_eq!(strip_metadata(b"GIF89a"), Err(PictureError::NotAPicture));
        assert_eq!(strip_metadata(b""), Err(PictureError::NotAPicture));
        let jpeg = jpeg(1);
        assert_eq!(strip_metadata(&jpeg[..40]), Err(PictureError::Damaged));
        let png = png(b"x");
        assert_eq!(strip_metadata(&png[..30]), Err(PictureError::Damaged));
        let mut webp = webp(1);
        webp[4] = 0xFF;
        assert_eq!(strip_metadata(&webp), Err(PictureError::Damaged));
    }

    #[test]
    fn a_big_endian_orientation_is_read() {
        let mut tiff = b"MM\0*\0\0\0\x08\0\x01".to_vec();
        tiff.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 3, 0, 0]);
        assert_eq!(tiff_orientation(&tiff), Some(3));
        assert_eq!(tiff_orientation(b"II*\0\xff\xff\xff\xff"), None);
    }
}
