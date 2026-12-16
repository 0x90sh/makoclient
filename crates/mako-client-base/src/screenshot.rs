use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use mako_render::Screenshot;

const MAX_DUPLICATES: u32 = 1000;

pub fn file_stem(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    stem_in(seconds, &TimeZone::system())
}

fn stem_in(seconds: i64, tz: &TimeZone) -> String {
    Timestamp::from_second(seconds)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned(tz.clone())
        .strftime("%Y-%m-%d_%H.%M.%S")
        .to_string()
}

pub fn unique_path(dir: &Path, stem: &str) -> Result<PathBuf> {
    let first = dir.join(format!("{stem}.png"));
    if !first.exists() {
        return Ok(first);
    }
    for n in 1..=MAX_DUPLICATES {
        let candidate = dir.join(format!("{stem}_{n}.png"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    bail!("too many screenshots with the same name")
}

fn check_size(shot: &Screenshot) -> Result<()> {
    let expected = shot.width as usize * shot.height as usize * 4;
    if shot.width == 0 || shot.height == 0 || shot.rgba.len() != expected {
        bail!("screenshot has an invalid size");
    }
    Ok(())
}

pub fn png_bytes(shot: &Screenshot) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    encode_png(&mut bytes, shot)?;
    Ok(bytes)
}

pub fn write_png(path: &Path, shot: &Screenshot) -> Result<()> {
    check_size(shot)?;
    let file = File::create(path).with_context(|| format!("cannot create {}", path.display()))?;
    encode_png(BufWriter::new(file), shot)
}

fn encode_png(out: impl Write, shot: &Screenshot) -> Result<()> {
    check_size(shot)?;
    let (pixels, _) = shot.rgba.as_chunks::<4>();
    let rgb: Vec<u8> = pixels.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut encoder = png::Encoder::new(out, shot.width, shot.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().context("cannot write png header")?;
    writer
        .write_image_data(&rgb)
        .context("cannot write png data")?;
    Ok(())
}

pub fn save(dir: &Path, shot: &Screenshot, time: SystemTime) -> Result<PathBuf> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let path = unique_path(dir, &file_stem(time))?;
    write_png(&path, shot)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn names_follow_the_vanilla_pattern() {
        let utc = TimeZone::UTC;
        assert_eq!(stem_in(0, &utc), "1970-01-01_00.00.00");
        assert_eq!(stem_in(951_827_696, &utc), "2000-02-29_12.34.56");
        assert_eq!(stem_in(1_794_361_506, &utc), "2026-11-11_01.45.06");
        assert_eq!(stem_in(4_107_542_399, &utc), "2100-02-28_23.59.59");
        assert_eq!(stem_in(4_107_542_400, &utc), "2100-03-01_00.00.00");
    }

    #[test]
    fn a_non_zero_offset_shifts_the_local_time() {
        let ahead = TimeZone::fixed(jiff::tz::offset(5));
        assert_eq!(stem_in(0, &ahead), "1970-01-01_05.00.00");
        assert_eq!(stem_in(951_827_696, &ahead), "2000-02-29_17.34.56");
        assert_eq!(stem_in(4_107_542_399, &ahead), "2100-03-01_04.59.59");
        let behind = TimeZone::fixed(jiff::tz::offset(-3));
        assert_eq!(stem_in(1_794_361_506, &behind), "2026-11-10_22.45.06");
    }

    #[test]
    fn saved_files_are_valid_png_and_never_overwrite() {
        let dir = std::env::temp_dir().join(format!("mako-shot-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shot = Screenshot {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
        };
        let first = save(&dir, &shot, at(100)).unwrap();
        let second = save(&dir, &shot, at(100)).unwrap();
        assert_ne!(first, second);
        assert!(second.to_string_lossy().ends_with("_1.png"));
        let image = mako_assets::decode_png(&std::fs::read(&first).unwrap()).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba[..4], [255, 0, 0, 255]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn invalid_screenshots_are_refused() {
        let bad = Screenshot {
            width: 4,
            height: 4,
            rgba: vec![0; 3],
        };
        assert!(write_png(Path::new("/nonexistent/x.png"), &bad).is_err());
        let empty = Screenshot {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        assert!(write_png(Path::new("/nonexistent/x.png"), &empty).is_err());
    }
}
