//! The holes of far cutout textures (oracle run 52346044609, `c0_cutouts` and `c1_cutouts`).
//!
//! `drawn.txt` holds patterns of our own (16 rows of 16 pixels, drawn or clear), and for pixels of
//! the pictures that lie near the level of a smaller copy: where on the texture they are, in
//! hundredths of a pixel, and whether the real client drew them.

use mako_assets::{MipRule, MipStrategy, finish_texture};

const DRAWN: &str = include_str!("../traces/1.21.11-smaller-copies/drawn.txt");
const SIDE: usize = 16;

/// The alpha of a copy at a place of the texture, blended between its pixels.
fn blended(copy: &[u8], [u, v]: [f32; 2]) -> f32 {
    let side = (copy.len() / 4).isqrt();
    let last = side as f32 - 1.0;
    let [x, y] = [u, v].map(|c| (c * side as f32 / SIDE as f32 - 0.5).clamp(0.0, last));
    let at = |x: f32, y: f32| {
        let [x, y] = [x, y].map(|c| c.min(last) as usize);
        f32::from(copy[(y * side + x) * 4 + 3]) / 255.0
    };
    let (left, top) = (x.floor(), y.floor());
    let across = |y| at(left, y) + (at(left + 1.0, y) - at(left, y)) * (x - left);
    across(top) + (across(top + 1.0) - across(top)) * (y - top)
}

#[test]
fn far_cutout_textures_have_their_holes_where_the_real_client_has_them() {
    let mut copies: Vec<Vec<u8>> = Vec::new();
    let mut strategy = MipStrategy::Auto;
    // Pixels compared and pixels that differ: textures without a strategy, strict ones, leaves.
    let mut counts = [[0u32; 2]; 3];
    for line in DRAWN.lines() {
        let mut words = line.split(' ');
        match words.next() {
            Some("pattern") => {
                strategy = match words.next() {
                    Some("strict_cutout") => MipStrategy::StrictCutout,
                    Some("dark_cutout") => MipStrategy::DarkCutout,
                    _ => MipStrategy::Auto,
                };
                let mut texture = Vec::new();
                for row in words {
                    let row = u16::from_str_radix(row, 16).unwrap();
                    for x in 0..SIDE {
                        let drawn = row >> (SIDE - 1 - x) & 1 == 1;
                        texture.extend([90, 90, 90, if drawn { 255 } else { 0 }]);
                    }
                }
                assert_eq!(texture.len(), SIDE * SIDE * 4);
                let rule = MipRule {
                    strategy,
                    cutoff_bias: 0.0,
                };
                copies = finish_texture(&mut texture, SIDE as u32, rule);
            }
            Some("level") => {
                let level: usize = words.next().unwrap().parse().unwrap();
                let count = match strategy {
                    MipStrategy::StrictCutout => &mut counts[1],
                    MipStrategy::DarkCutout => &mut counts[2],
                    _ => &mut counts[0],
                };
                for pixel in words {
                    let mut numbers = pixel.split(',').map(|n| n.parse::<u16>().unwrap());
                    let at = [(); 2].map(|()| f32::from(numbers.next().unwrap()) / 100.0);
                    let drawn = numbers.next() == Some(1);
                    count[0] += 1;
                    count[1] += u32::from((blended(&copies[level - 1], at) >= 0.5) != drawn);
                }
            }
            _ => panic!("{line}"),
        }
    }
    let shares = counts.map(|[all, wrong]| {
        assert!(all > 400, "{counts:?}");
        f64::from(wrong) / f64::from(all)
    });
    // Leaves keep a rest that is not explained.
    assert!(shares[0] < 0.015, "{counts:?}");
    assert!(shares[1] < 0.015, "{counts:?}");
    assert!(shares[2] < 0.035, "{counts:?}");
}
