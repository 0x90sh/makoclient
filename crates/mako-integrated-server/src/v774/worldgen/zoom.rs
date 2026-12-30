//! Per-block biome zoom: which of the eight surrounding quart cells a block takes its biome from.
//!
//! Sources: cubiomes `layers.c` (MIT) `getVoronoiSHA` (the first 8 bytes of the SHA-256 of the
//! world seed as 8 little-endian bytes, read little endian; this is also the hashed seed sent to
//! the client at login) and `voronoiAccess3D` / `getVoronoiCell` (the jitter of each cell from the
//! 64-bit LCG step `s * (s * 6364136223846793005 + 1442695040888963407) + salt`, in units of
//! 1/10240 of a quart). SHA-256 itself is FIPS 180-4, from the `sha2` crate.

use sha2::{Digest, Sha256};

/// The seed hash used by the zoom (and sent as the hashed seed in the login packet).
pub fn zoom_seed(world_seed: i64) -> i64 {
    let digest = Sha256::digest(world_seed.to_le_bytes());
    let mut b = [0u8; 8];
    b.copy_from_slice(&digest[..8]);
    i64::from_le_bytes(b)
}

/// cubiomes `mcStepSeed`.
#[inline]
fn step(s: u64, salt: u64) -> u64 {
    s.wrapping_mul(
        s.wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407),
    )
    .wrapping_add(salt)
}

/// cubiomes `getVoronoiCell`: the offset of quart cell (a, b, c), each axis in -512 * 36 ..
/// 511 * 36.
#[inline]
fn cell_offset(sha: u64, a: i32, b: i32, c: i32) -> (i64, i64, i64) {
    let (a, b, c) = (a as i64 as u64, b as i64 as u64, c as i64 as u64);
    let mut s = sha;
    for salt in [a, b, c, a, b, c] {
        s = step(s, salt);
    }
    let x = (((s >> 24) & 1023) as i64 - 512) * 36;
    s = step(s, sha);
    let y = (((s >> 24) & 1023) as i64 - 512) * 36;
    s = step(s, sha);
    let z = (((s >> 24) & 1023) as i64 - 512) * 36;
    (x, y, z)
}

/// The quart cell whose biome block (x, y, z) shows (cubiomes `voronoiAccess3D`). `sha` is
/// [`zoom_seed`].
pub fn zoom(sha: i64, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
    let sha = sha as u64;
    let (x, y, z) = (x - 2, y - 2, z - 2);
    let (px, py, pz) = (x >> 2, y >> 2, z >> 2);
    let dx = i64::from(x & 3) * 10240;
    let dy = i64::from(y & 3) * 10240;
    let dz = i64::from(z & 3) * 10240;
    let mut best = (u64::MAX, (px, py, pz));
    for i in 0..8 {
        let (bx, by, bz) = (
            i32::from(i & 4 != 0),
            i32::from(i & 2 != 0),
            i32::from(i & 1 != 0),
        );
        let (cx, cy, cz) = (px + bx, py + by, pz + bz);
        let (rx, ry, rz) = cell_offset(sha, cx, cy, cz);
        let rx = rx + dx - 40 * 1024 * i64::from(bx);
        let ry = ry + dy - 40 * 1024 * i64::from(by);
        let rz = rz + dz - 40 * 1024 * i64::from(bz);
        let d = (rx * rx + ry * ry + rz * rz) as u64;
        if d < best.0 {
            best = (d, (cx, cy, cz));
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against cubiomes `getVoronoiSHA` and `voronoiAccess3D`; the table was printed by cubiomes.
    #[test]
    fn zoom_matches_cubiomes() {
        let mut rows = 0;
        for line in include_str!("testdata/cubiomes_zoom.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
        {
            let f: Vec<&str> = line.split_whitespace().collect();
            let seed: i64 = f[0].parse().expect("seed");
            let sha = u64::from_str_radix(f[1], 16).expect("sha") as i64;
            let n: Vec<i32> = f[2..].iter().map(|v| v.parse().expect("number")).collect();
            assert_eq!(zoom_seed(seed), sha, "{line}");
            assert_eq!(zoom(sha, n[0], n[1], n[2]), (n[3], n[4], n[5]), "{line}");
            rows += 1;
        }
        assert_eq!(rows, 72);
    }
}
