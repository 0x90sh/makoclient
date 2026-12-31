//! Made-up skin files through the real clients and through ours: which pixels are left to see. The pictures are the
//! ones of `SkinProbe.java` in both recorders. Scenarios: `1.8.9-skins` (oracle run 52962577635) and `1.21.11-skins`
//! (oracle run 52961849315).

use std::error::Error;
use std::fs;
use std::path::Path;

use mako_assets::{Image, encode_png, player_skin, player_skin_189};
use serde_json::{Map, Value};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SIZE: u32 = 64;
/// Where the recorder also wrote the color down, one pixel in each part of a skin.
const SAMPLES: [(u32, u32); 6] = [(8, 9), (41, 10), (20, 21), (20, 37), (20, 53), (5, 53)];

fn recorded(version: &str) -> Result<Map<String, Value>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(format!("{version}-skins/skins.json"));
    let skins: Map<String, Value> = serde_json::from_slice(&fs::read(path)?)?;
    assert_eq!(skins.len(), 422);
    Ok(skins)
}

/// The file behind a name: `[legacy_]solid`, `all_ALPHA`, `hat_ALPHA` or `hole_X_Y`.
fn file(name: &str) -> Result<Vec<u8>> {
    let (height, rest) = match name.strip_prefix("legacy_") {
        Some(rest) => (SIZE / 2, rest),
        None => (SIZE, name),
    };
    let words: Vec<&str> = rest.split('_').collect();
    let (all, hole) = match words[..] {
        ["solid"] => (255, None),
        ["all", alpha] => (alpha.parse()?, None),
        ["hat", alpha] => (255, Some((41, 10, alpha.parse()?))),
        ["hole", x, y] => (255, Some((x.parse()?, y.parse()?, 0))),
        _ => return Err(name.into()),
    };
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..SIZE {
            let alpha: u8 = match hole {
                Some((hx, hy, alpha)) if (hx, hy) == (x, y) => alpha,
                _ => all,
            };
            rgba.extend([x as u8 * 3 + 20, y as u8 * 3 + 20, 90, alpha]);
        }
    }
    Ok(encode_png(&Image {
        width: SIZE,
        height,
        rgba,
    })?)
}

fn alphas(skin: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for run in skin["alpha"].as_str().ok_or("alpha")?.split(' ') {
        let (alpha, count) = run.split_once('*').ok_or("run")?;
        out.resize(out.len() + count.parse::<usize>()?, alpha.parse()?);
    }
    Ok(out)
}

fn pixel(skin: &Image, (x, y): (u32, u32)) -> [u8; 4] {
    let at = ((y * SIZE + x) * 4) as usize;
    std::array::from_fn(|channel| skin.rgba[at + channel])
}

/// The pixels with another alpha than the real client's, and that the solid ones have its color.
fn wrong_pixels(name: &str, ours: &Image, real: &Value) -> Result<Vec<(u32, u32)>> {
    assert_eq!((ours.width, ours.height), (SIZE, SIZE));
    let alphas = alphas(real)?;
    assert_eq!(alphas.len(), (SIZE * SIZE) as usize, "{name}");
    // The client of 1.8.9 loses the color of pixels that are hardly there.
    if !name.contains("all_") {
        for at in SAMPLES {
            let color = real[format!("{},{}", at.0, at.1)].as_str().ok_or("color")?;
            let color = u32::from_str_radix(color, 16)?.to_be_bytes();
            let ours = pixel(ours, at);
            if ours[3] == 255 {
                assert_eq!(ours, color, "{name} {at:?}");
            }
        }
    }
    let places = (0..SIZE * SIZE).map(|i| (i % SIZE, i / SIZE));
    Ok(places
        .zip(alphas)
        .filter(|(at, alpha)| pixel(ours, *at)[3] != *alpha)
        .map(|(at, _)| at)
        .collect())
}

#[test]
fn skins_of_1_8_9_show_what_the_real_client_shows() -> Result {
    for (name, real) in recorded("1.8.9")? {
        let wrong = wrong_pixels(&name, &player_skin_189(&file(&name)?)?, &real)?;
        assert!(wrong.is_empty(), "{name}: {wrong:?}");
    }
    Ok(())
}

/// But for one thing: a 64 x 64 skin whose hat has no see-through pixel wears it in the real client.
#[test]
fn skins_of_1_21_11_show_what_the_real_client_shows() -> Result {
    let in_hat = |(x, y): (u32, u32)| x >= 32 && y < 16;
    for (name, real) in recorded("1.21.11")? {
        let mut wrong = wrong_pixels(&name, &player_skin(&file(&name)?)?, &real)?;
        if !name.starts_with("legacy_") {
            wrong.retain(|at| !in_hat(*at));
        }
        assert!(wrong.is_empty(), "{name}: {wrong:?}");
    }
    Ok(())
}
