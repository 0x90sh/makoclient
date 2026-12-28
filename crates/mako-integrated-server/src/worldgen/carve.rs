use std::f32::consts::{FRAC_PI_2, PI};

use super::blocks::{AIR, Blocks, LAVA, WATER, id_of, is_carvable, state};
use super::noise::Rng;

const REACH_CHUNKS: i32 = 8;
const MAX_LENGTH: i32 = 112;
const LAVA_LEVEL: i32 = 10;
const STEP_DRAWS: u64 = 5;
const BRANCH_DRAWS: u64 = 4;
const CHILD_DRAWS: u64 = 2;
// Beyond this, f32 positions are too coarse to bound how far a walker still gets.
const PRECISE: f32 = 8_000_000.0;

struct Walker {
    pos: [f32; 3],
    yaw: f32,
    pitch: f32,
}

pub fn carve(salt: u32, blocks: &mut Blocks) {
    let (cx, cz) = (blocks.cx, blocks.cz);
    for sz in cz - REACH_CHUNKS..=cz + REACH_CHUNKS {
        for sx in cx - REACH_CHUNKS..=cx + REACH_CHUNKS {
            let mut rng = Rng::at(salt, sx, sz, 31);
            let starts = if rng.one_in(4) {
                let a = rng.below(15) + 1;
                let b = rng.below(a) + 1;
                rng.below(b)
            } else {
                0
            };
            for _ in 0..starts {
                let ox = (sx * 16) as f32 + rng.below(16) as f32;
                let ceiling = rng.below(120) + 8;
                let oy = (rng.below(ceiling) + 4) as f32;
                let oz = (sz * 16) as f32 + rng.below(16) as f32;
                let origin = [ox, oy, oz];
                cave_system(blocks, &mut rng, origin);
            }
            let mut ravine_rng = Rng::at(salt, sx, sz, 32);
            if ravine_rng.one_in(60) {
                let origin = [
                    (sx * 16) as f32 + ravine_rng.below(16) as f32,
                    ravine_rng.range(24, 70) as f32,
                    (sz * 16) as f32 + ravine_rng.below(16) as f32,
                ];
                ravine(blocks, &mut ravine_rng, origin);
            }
        }
    }
}

fn cave_system(blocks: &mut Blocks, rng: &mut Rng, origin: [f32; 3]) {
    let mut tunnels = 1;
    let mut room = false;
    if rng.one_in(4) {
        room = true;
        tunnels += rng.below(4);
        let radius = 1.0 + rng.unit() * 6.0;
        ellipsoid(blocks, origin, radius, radius * 0.5);
    }
    for _ in 0..tunnels {
        let walker = Walker {
            pos: origin,
            yaw: rng.unit() * PI * 2.0,
            pitch: (rng.unit() - 0.5) * 0.25,
        };
        let radius = if room {
            (rng.unit() * 2.0 + rng.unit()) * 1.4 + 1.0
        } else {
            (rng.unit() * 2.0 + rng.unit()) * 1.0 + 0.7
        };
        let length = MAX_LENGTH - rng.range(0, 30);
        tunnel(blocks, rng, walker, radius, length, 0, true);
    }
}

fn tunnel(
    blocks: &mut Blocks,
    rng: &mut Rng,
    mut walker: Walker,
    radius: f32,
    length: i32,
    depth: u32,
    may_branch: bool,
) {
    let branch_at = if may_branch && radius > 1.0 && length > 20 {
        Some(rng.range(length / 4, length * 3 / 4))
    } else {
        None
    };
    let (mut yaw_drift, mut pitch_drift) = (0.0f32, 0.0f32);
    let (mid_x, mid_z) = (blocks.cx as f32 * 16.0 + 8.0, blocks.cz as f32 * 16.0 + 8.0);
    // Children start at this walker, move at most a block a step and are never wider.
    let widest = radius.max(0.8) * 2.0 + 18.0 + 2.0;
    let precise = mid_x.abs() < PRECISE && mid_z.abs() < PRECISE;
    for step in 0..length {
        let away = (walker.pos[0] - mid_x)
            .abs()
            .max((walker.pos[2] - mid_z).abs());
        if precise && away > widest + (length - step) as f32 {
            rng.skip(draws_left(step, length, branch_at.filter(|_| depth < 2)));
            return;
        }
        let swell = (PI * step as f32 / length as f32).sin();
        let r = (radius * (0.3 + 0.7 * swell)).max(0.8);
        let flat = walker.pitch.cos();
        walker.pos[0] += flat * walker.yaw.cos();
        walker.pos[2] += flat * walker.yaw.sin();
        walker.pos[1] += walker.pitch.sin();
        walker.pitch = walker.pitch * 0.72 + pitch_drift * 0.1;
        walker.yaw += yaw_drift * 0.1;
        pitch_drift = pitch_drift * 0.9 + (rng.unit() - rng.unit()) * 0.7;
        yaw_drift = yaw_drift * 0.75 + (rng.unit() - rng.unit()) * 2.0;
        if Some(step) == branch_at && depth < 2 {
            let remaining = length - step;
            for side in [-1.0f32, 1.0] {
                let child = Walker {
                    pos: walker.pos,
                    yaw: walker.yaw + side * FRAC_PI_2 + (rng.unit() - 0.5) * 0.5,
                    pitch: walker.pitch / 3.0,
                };
                let child_radius = radius * (0.6 + rng.unit() * 0.4);
                tunnel(
                    blocks,
                    rng,
                    child,
                    child_radius,
                    remaining,
                    depth + 1,
                    false,
                );
            }
            return;
        }
        if rng.one_in(4) {
            continue;
        }
        let reach = r * 2.0 + 18.0;
        if (walker.pos[0] - mid_x).abs() > reach || (walker.pos[2] - mid_z).abs() > reach {
            continue;
        }
        ellipsoid(blocks, walker.pos, r, r * 0.6);
    }
}

// How many numbers `tunnel` still takes from `step` on, so that stopping early leaves every
// later cave exactly as it was.
fn draws_left(step: i32, length: i32, branch_at: Option<i32>) -> u64 {
    let steps = |from: i32, to: i32| (to - from).max(0) as u64 * STEP_DRAWS;
    match branch_at.filter(|&at| at >= step) {
        Some(at) => steps(step, at) + BRANCH_DRAWS + 2 * (CHILD_DRAWS + steps(0, length - at)),
        None => steps(step, length),
    }
}

fn ravine(blocks: &mut Blocks, rng: &mut Rng, origin: [f32; 3]) {
    let mut walker = Walker {
        pos: origin,
        yaw: rng.unit() * PI * 2.0,
        pitch: (rng.unit() - 0.5) * 0.1,
    };
    let length = MAX_LENGTH - rng.range(0, 40);
    let width = 1.8 + rng.unit() * 2.4;
    let height = 5.0 + rng.unit() * 4.0;
    let mut wall = [1.0f32; 256];
    let mut run = 1.0f32;
    for slot in &mut wall {
        if rng.one_in(3) {
            run = 1.0 + rng.unit() * rng.unit() * 1.6;
        }
        *slot = run * run;
    }
    let mut yaw_drift = 0.0f32;
    let (mid_x, mid_z) = (blocks.cx as f32 * 16.0 + 8.0, blocks.cz as f32 * 16.0 + 8.0);
    let widest = width * 2.0 + 18.0 + 2.0;
    let precise = mid_x.abs() < PRECISE && mid_z.abs() < PRECISE;
    for step in 0..length {
        let away = (walker.pos[0] - mid_x)
            .abs()
            .max((walker.pos[2] - mid_z).abs());
        if precise && away > widest + (length - step) as f32 {
            break;
        }
        let swell = (PI * step as f32 / length as f32).sin().powf(0.6);
        walker.pos[0] += walker.pitch.cos() * walker.yaw.cos();
        walker.pos[2] += walker.pitch.cos() * walker.yaw.sin();
        walker.pos[1] += walker.pitch.sin() * 0.8;
        walker.yaw += yaw_drift * 0.05;
        yaw_drift = yaw_drift * 0.9 + (rng.unit() - rng.unit()) * 1.2;
        walker.pitch = (walker.pitch + (rng.unit() - 0.5) * 0.05).clamp(-0.2, 0.2);
        let rh = width * swell;
        let reach = rh * 2.0 + 18.0;
        if rh < 0.5
            || (walker.pos[0] - mid_x).abs() > reach
            || (walker.pos[2] - mid_z).abs() > reach
        {
            continue;
        }
        slab(blocks, walker.pos, rh, height * swell.max(0.4), &wall);
    }
}

fn bounds(blocks: &Blocks, centre: [f32; 3], rh: f32, rv: f32) -> Option<[i32; 6]> {
    let x0 = ((centre[0] - rh).floor() as i32).max(blocks.cx * 16);
    let x1 = ((centre[0] + rh).floor() as i32).min(blocks.cx * 16 + 15);
    let z0 = ((centre[2] - rh).floor() as i32).max(blocks.cz * 16);
    let z1 = ((centre[2] + rh).floor() as i32).min(blocks.cz * 16 + 15);
    let y0 = ((centre[1] - rv).floor() as i32).max(1);
    let y1 = ((centre[1] + rv).floor() as i32).min(250);
    if x0 > x1 || z0 > z1 || y0 > y1 {
        return None;
    }
    for z in z0..=z1 {
        for x in x0..=x1 {
            for y in y0..=y1 + 1 {
                if id_of(blocks.get(x, y, z)) == WATER {
                    return None;
                }
            }
        }
    }
    Some([x0, x1, y0, y1, z0, z1])
}

fn hollow(blocks: &mut Blocks, x: i32, y: i32, z: i32) {
    if is_carvable(id_of(blocks.get(x, y, z))) {
        let fill = if y < LAVA_LEVEL { state(LAVA, 0) } else { AIR };
        blocks.set(x, y, z, fill);
    }
}

fn ellipsoid(blocks: &mut Blocks, centre: [f32; 3], rh: f32, rv: f32) {
    let Some([x0, x1, y0, y1, z0, z1]) = bounds(blocks, centre, rh, rv) else {
        return;
    };
    for z in z0..=z1 {
        let dz = (z as f32 + 0.5 - centre[2]) / rh;
        for x in x0..=x1 {
            let dx = (x as f32 + 0.5 - centre[0]) / rh;
            if dx * dx + dz * dz >= 1.0 {
                continue;
            }
            for y in y0..=y1 {
                let dy = (y as f32 + 0.5 - centre[1]) / rv;
                if dx * dx + dz * dz + dy * dy < 1.0 {
                    hollow(blocks, x, y, z);
                }
            }
        }
    }
}

fn slab(blocks: &mut Blocks, centre: [f32; 3], rh: f32, rv: f32, wall: &[f32; 256]) {
    let reach = rh * 1.7;
    let Some([x0, x1, y0, y1, z0, z1]) = bounds(blocks, centre, reach, rv) else {
        return;
    };
    for z in z0..=z1 {
        let dz = z as f32 + 0.5 - centre[2];
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - centre[0];
            for y in y0..=y1 {
                let dy = (y as f32 + 0.5 - centre[1]) / rv;
                if (dx * dx + dz * dz) / (rh * rh * wall[y as usize]) + dy * dy < 1.0 {
                    hollow(blocks, x, y, z);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counted_draws_match_a_full_walk() {
        for seed in 0..32 {
            // Past PRECISE, so the walk is never cut short.
            let mut blocks = Blocks::new(1_000_000, 1_000_000);
            let mut rng = Rng::new(seed);
            let mut full = rng.clone();
            let walker = Walker {
                pos: [0.0, 40.0, 0.0],
                yaw: 0.0,
                pitch: 0.0,
            };
            let length = 90;
            tunnel(&mut blocks, &mut rng, walker, 3.0, length, 0, true);
            let at = full.range(length / 4, length * 3 / 4);
            full.skip(draws_left(0, length, Some(at)));
            assert_eq!(rng.next_u32(), full.next_u32());
        }
    }

    #[test]
    fn draws_add_up_with_and_without_a_branch() {
        assert_eq!(draws_left(0, 30, None), 150);
        assert_eq!(draws_left(20, 30, Some(10)), 50);
        assert_eq!(draws_left(0, 30, Some(10)), 50 + 4 + 2 * (2 + 100));
    }
}
