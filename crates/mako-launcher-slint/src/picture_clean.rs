//! Readies a picture for a theme file: no metadata (a phone photo's GPS position), upright, and at most
//! 2560x1440. Most pictures only lose their metadata, byte for byte (`mako_mods::picture_meta`). A picture
//! that is turned by its EXIF orientation or is larger is decoded, turned, shrunk and saved again in its own
//! format (JPEG at quality 90, PNG and WebP losslessly), keeping its colour profile.

use std::io::Cursor;

use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, codecs::jpeg::JpegEncoder,
    codecs::png::PngEncoder, codecs::webp::WebPEncoder, imageops::FilterType,
    metadata::Orientation,
};
use mako_mods::picture_meta::{PictureFormat, strip_metadata};

/// The largest picture a theme keeps; larger ones are shrunk to fit. A tall picture fits the box turned on
/// its side (1440x2560), so a portrait figure is not shrunk to a sliver.
pub const MAX_LONG_SIDE: u32 = 2560;
pub const MAX_SHORT_SIDE: u32 = 1440;
const JPEG_QUALITY: u8 = 90;

/// The cleaned picture in the same format, or a message for the player.
pub fn clean(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let stripped = strip_metadata(bytes).map_err(|error| format!("{error}."))?;
    let image_format = match stripped.format {
        PictureFormat::Png => ImageFormat::Png,
        PictureFormat::Jpeg => ImageFormat::Jpeg,
        PictureFormat::WebP => ImageFormat::WebP,
    };
    let reader = ImageReader::with_format(Cursor::new(stripped.bytes.as_slice()), image_format);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| "That picture could not be read.".to_string())?;
    let (width, height) = if stripped.orientation >= 5 {
        (height, width)
    } else {
        (width, height)
    };
    let target = fit(width, height);
    if stripped.orientation == 1 && target == (width, height) {
        return Ok(stripped.bytes);
    }
    // Decoded from the stripped bytes: the orientation is already known, the decoder needs nothing else.
    let mut decoder =
        ImageReader::with_format(Cursor::new(stripped.bytes.as_slice()), image_format)
            .into_decoder()
            .map_err(|_| "That picture could not be read.".to_string())?;
    let icc = decoder.icc_profile().ok().flatten();
    let mut picture = DynamicImage::from_decoder(decoder)
        .map_err(|_| "That picture could not be read.".to_string())?;
    if let Some(orientation) = Orientation::from_exif(stripped.orientation) {
        picture.apply_orientation(orientation);
    }
    if target != (picture.width(), picture.height()) {
        picture = picture.resize_exact(target.0, target.1, FilterType::Lanczos3);
    }
    let encoded = encode(&picture, stripped.format, icc)
        .map_err(|_| "That picture could not be saved again.".to_string())?;
    // The encoders write no metadata; check anyway, so nothing slips through.
    Ok(strip_metadata(&encoded)
        .map_err(|error| format!("{error}."))?
        .bytes)
}

/// The size a `width`x`height` picture is shrunk to, keeping its shape.
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    let (long, short) = if width >= height {
        (width, height)
    } else {
        (height, width)
    };
    if long <= MAX_LONG_SIDE && short <= MAX_SHORT_SIDE {
        return (width, height);
    }
    let scale = (f64::from(MAX_LONG_SIDE) / f64::from(long))
        .min(f64::from(MAX_SHORT_SIDE) / f64::from(short));
    let size = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (size(width), size(height))
}

fn encode(
    picture: &DynamicImage,
    format: PictureFormat,
    icc: Option<Vec<u8>>,
) -> image::ImageResult<Vec<u8>> {
    let mut out = Vec::new();
    let has_alpha = picture.color().has_alpha();
    match format {
        PictureFormat::Jpeg => {
            let rgb = picture.to_rgb8();
            let mut encoder = JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
            if let Some(icc) = icc {
                let _ = encoder.set_icc_profile(icc);
            }
            encoder.write_image(
                &rgb,
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )?;
        }
        PictureFormat::Png => {
            let mut encoder = PngEncoder::new(&mut out);
            if let Some(icc) = icc {
                let _ = encoder.set_icc_profile(icc);
            }
            encoder.write_image(
                picture.as_bytes(),
                picture.width(),
                picture.height(),
                picture.color().into(),
            )?;
        }
        PictureFormat::WebP => {
            let mut encoder = WebPEncoder::new_lossless(&mut out);
            if let Some(icc) = icc {
                let _ = encoder.set_icc_profile(icc);
            }
            if has_alpha {
                let rgba = picture.to_rgba8();
                encoder.write_image(
                    &rgba,
                    rgba.width(),
                    rgba.height(),
                    image::ExtendedColorType::Rgba8,
                )?;
            } else {
                let rgb = picture.to_rgb8();
                encoder.write_image(
                    &rgb,
                    rgb.width(),
                    rgb.height(),
                    image::ExtendedColorType::Rgb8,
                )?;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    /// A JPEG with an APP1 EXIF block (orientation and a GPS mark) put in after the start marker.
    pub(crate) fn with_exif(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let mut tiff = b"II*\0".to_vec();
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        tiff.extend_from_slice(GPS);
        let mut data = b"Exif\0\0".to_vec();
        data.extend(tiff);
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&u16::try_from(data.len() + 2).unwrap().to_be_bytes());
        out.extend(data);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    pub(crate) const GPS: &[u8] = b"GPS 50.0755N 14.4378E";

    pub(crate) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    /// 40x20: red on the left half, blue on the right.
    pub(crate) fn halves() -> RgbImage {
        RgbImage::from_fn(40, 20, |x, _| {
            if x < 20 {
                Rgb([230, 20, 20])
            } else {
                Rgb([20, 20, 230])
            }
        })
    }

    pub(crate) fn jpeg_of(picture: &RgbImage) -> Vec<u8> {
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 95)
            .write_image(
                picture,
                picture.width(),
                picture.height(),
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
        out
    }

    #[test]
    fn an_upright_jpeg_only_loses_its_metadata() {
        let plain = jpeg_of(&halves());
        let tagged = with_exif(&plain, 1);
        assert!(contains(&tagged, GPS));
        let cleaned = clean(&tagged).unwrap();
        assert!(!contains(&cleaned, GPS));
        assert_eq!(cleaned, plain, "the image data is not re-encoded");
    }

    #[test]
    fn a_turned_jpeg_is_turned_upright_without_metadata() {
        // Orientation 6: the camera held on its side, shown turned 90 degrees clockwise.
        let cleaned = clean(&with_exif(&jpeg_of(&halves()), 6)).unwrap();
        assert!(!contains(&cleaned, GPS));
        assert!(!contains(&cleaned, b"Exif"));
        let picture = image::load_from_memory(&cleaned).unwrap().to_rgb8();
        assert_eq!(picture.dimensions(), (20, 40));
        // Turned clockwise, the left (red) half is now on top.
        assert!(picture.get_pixel(10, 5)[0] > 150);
        assert!(picture.get_pixel(10, 35)[2] > 150);
    }

    #[test]
    fn a_large_picture_is_shrunk_to_fit() {
        assert_eq!(fit(1920, 1080), (1920, 1080));
        assert_eq!(fit(5120, 2880), (2560, 1440));
        assert_eq!(fit(4000, 3000), (1920, 1440));
        assert_eq!(fit(3000, 4000), (1440, 1920));
        assert_eq!(fit(1440, 2560), (1440, 2560));
        let big = RgbaImage::from_pixel(3000, 1000, Rgba([10, 200, 90, 128]));
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&big, 3000, 1000, image::ExtendedColorType::Rgba8)
            .unwrap();
        let cleaned = clean(&png).unwrap();
        let picture = image::load_from_memory(&cleaned).unwrap();
        assert_eq!((picture.width(), picture.height()), (2560, 853));
        assert!(picture.color().has_alpha());
        assert_eq!(image::guess_format(&cleaned).unwrap(), ImageFormat::Png);
    }

    #[test]
    fn a_webp_stays_a_webp_when_turned() {
        let mut webp = Vec::new();
        WebPEncoder::new_lossless(&mut webp)
            .write_image(&halves(), 40, 20, image::ExtendedColorType::Rgb8)
            .unwrap();
        // Wrap the simple WebP into an extended one with an EXIF chunk saying "turned 180 degrees".
        let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x03\0\0\0\0\0\0\0".to_vec();
        exif.extend_from_slice(GPS);
        let mut body = b"WEBP".to_vec();
        body.extend_from_slice(b"VP8X");
        body.extend_from_slice(&10u32.to_le_bytes());
        body.extend_from_slice(&[0x08, 0, 0, 0, 39, 0, 0, 19, 0, 0]);
        body.extend_from_slice(&webp[12..]);
        body.extend_from_slice(b"EXIF");
        body.extend_from_slice(&u32::try_from(exif.len()).unwrap().to_le_bytes());
        body.extend(exif);
        if body.len() % 2 == 1 {
            body.push(0);
        }
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        file.extend(body);
        let cleaned = clean(&file).unwrap();
        assert!(!contains(&cleaned, GPS));
        assert_eq!(image::guess_format(&cleaned).unwrap(), ImageFormat::WebP);
        let picture = image::load_from_memory(&cleaned).unwrap().to_rgb8();
        assert_eq!(picture.dimensions(), (40, 20));
        assert!(picture.get_pixel(5, 10)[2] > 150, "blue is on the left now");
    }

    #[test]
    fn something_else_is_refused() {
        assert!(clean(b"GIF89a....").is_err());
    }
}
