use mako_physics::{Aabb, floor_double};
use mako_world::World;

use super::walk::line_of_sight;
use crate::survival::Rng;

pub const CREEPER_POWER: f32 = 3.0;
const GRID: i32 = 16;
const RAY_STEP: f64 = 0.3;
const RAY_FADE: f32 = 0.225;
const STRENGTH_LOW: f64 = 0.7;
const STRENGTH_SPREAD: f64 = 0.6;
const DAMAGE_SCALE: f32 = 7.0;
const SAMPLES: [usize; 3] = [3, 4, 3];

pub fn resistance(id: u16) -> f32 {
    match id {
        0
        | 6
        | 31
        | 32
        | 37..=40
        | 46
        | 50
        | 51
        | 55
        | 59
        | 63
        | 64
        | 65
        | 66
        | 69..=72
        | 75..=78 => 0.0,
        175 => 0.0,
        7 | 90 | 119 | 120 => 3_600_000.0,
        8..=11 => 100.0,
        49 => 1200.0,
        3 | 12 | 88 | 110 => 0.5,
        2 | 13 | 82 => 0.6,
        18 | 161 => 0.2,
        20 | 95 | 102 | 160 => 0.3,
        35 | 171 => 0.8,
        1 | 4 | 43 | 44 | 45 | 97 | 98 | 109 | 139 => 6.0,
        17 | 162 => 2.0,
        _ => 3.0,
    }
}

pub fn blast_cells(world: &World, centre: [f64; 3], power: f32, rng: &mut Rng) -> Vec<[i32; 3]> {
    let mut cells: Vec<[i32; 3]> = Vec::new();
    let last = f64::from(GRID - 1);
    for i in 0..GRID {
        for j in 0..GRID {
            for k in 0..GRID {
                if i != 0 && i != GRID - 1 && j != 0 && j != GRID - 1 && k != 0 && k != GRID - 1 {
                    continue;
                }
                let mut dir = [i, j, k].map(|n| f64::from(n) / last * 2.0 - 1.0);
                let length = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
                dir = dir.map(|d| d / length * RAY_STEP);
                let mut strength = power * (STRENGTH_LOW + rng.unit() * STRENGTH_SPREAD) as f32;
                let mut at = centre;
                while strength > 0.0 {
                    let cell = [
                        floor_double(at[0]),
                        floor_double(at[1]),
                        floor_double(at[2]),
                    ];
                    let id = world.block(cell[0], cell[1], cell[2]).id();
                    if id != 0 {
                        strength -= (resistance(id) + 0.3) * RAY_STEP as f32;
                        if strength > 0.0 && !matches!(id, 8..=11) {
                            cells.push(cell);
                        }
                    }
                    for (a, d) in at.iter_mut().zip(dir) {
                        *a += d;
                    }
                    strength -= RAY_FADE;
                }
            }
        }
    }
    cells.sort_unstable();
    cells.dedup();
    cells
}

pub fn exposure(world: &World, centre: [f64; 3], body: &Aabb) -> f32 {
    let mut open = 0;
    let mut total = 0;
    for i in 0..SAMPLES[0] {
        for j in 0..SAMPLES[1] {
            for k in 0..SAMPLES[2] {
                let t = |n: usize, count: usize| (n as f64 + 0.5) / count as f64;
                let point = [
                    body.min_x + (body.max_x - body.min_x) * t(i, SAMPLES[0]),
                    body.min_y + (body.max_y - body.min_y) * t(j, SAMPLES[1]),
                    body.min_z + (body.max_z - body.min_z) * t(k, SAMPLES[2]),
                ];
                total += 1;
                if line_of_sight(world, centre, point) {
                    open += 1;
                }
            }
        }
    }
    open as f32 / total as f32
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    pub damage: f32,
    pub push: [f64; 3],
}

pub fn impact(world: &World, centre: [f64; 3], power: f32, body: &Aabb) -> Option<Impact> {
    let middle = [
        (body.min_x + body.max_x) / 2.0,
        (body.min_y + body.max_y) / 2.0,
        (body.min_z + body.max_z) / 2.0,
    ];
    let reach = f64::from(power) * 2.0;
    let delta = [0, 1, 2].map(|a| middle[a] - centre[a]);
    let distance = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    if distance >= reach || distance == 0.0 {
        return None;
    }
    let strength = (1.0 - distance / reach) * f64::from(exposure(world, centre, body));
    if strength <= 0.0 {
        return None;
    }
    let damage = ((strength * strength + strength) / 2.0 * f64::from(DAMAGE_SCALE) * reach + 1.0)
        .floor() as f32;
    Some(Impact {
        damage,
        push: delta.map(|d| d / distance * strength),
    })
}

#[cfg(test)]
mod tests {
    use mako_world::{BlockState, Column, ColumnPos};

    use super::*;

    fn open_air() -> World {
        let mut world = World::new();
        for cx in -2..=2 {
            for cz in -2..=2 {
                world.insert_column(ColumnPos { x: cx, z: cz }, Column::empty());
            }
        }
        world
    }

    fn stone_block(half: i32) -> World {
        let mut world = World::new();
        for cx in -2..=2 {
            for cz in -2..=2 {
                world.insert_column(ColumnPos { x: cx, z: cz }, Column::empty());
            }
        }
        for x in -half..=half {
            for y in 64 - half..=64 + half {
                for z in -half..=half {
                    world.set_block(x, y, z, BlockState::new(1, 0));
                }
            }
        }
        world
    }

    #[test]
    fn a_creeper_blast_in_dirt_digs_a_ball_of_about_two_to_three_blocks() {
        let mut world = stone_block(0);
        for x in -8..=8 {
            for y in 56..=72 {
                for z in -8..=8 {
                    world.set_block(x, y, z, BlockState::new(3, 0));
                }
            }
        }
        let mut rng = Rng::new(5);
        let cells = blast_cells(&world, [0.5, 64.5, 0.5], CREEPER_POWER, &mut rng);
        let farthest = cells
            .iter()
            .map(|c| {
                let d = [0, 1, 2].map(|a| f64::from(c[a]) + 0.5 - [0.5, 64.5, 0.5][a]);
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            })
            .fold(0.0, f64::max);
        assert!((2.0..=4.5).contains(&farthest), "{farthest}");
        assert!(cells.len() > 30 && cells.len() < 300, "{}", cells.len());
        for near in [
            [0, 64, 0],
            [1, 64, 0],
            [-1, 64, 0],
            [0, 65, 0],
            [0, 63, 0],
            [0, 64, 1],
        ] {
            assert!(cells.contains(&near), "{near:?}");
        }
    }

    #[test]
    fn stone_holds_the_blast_back_more_than_dirt() {
        let rng = &mut Rng::new(9);
        let mut dirt = stone_block(0);
        let mut stone = stone_block(0);
        for x in -8..=8 {
            for y in 56..=72 {
                for z in -8..=8 {
                    dirt.set_block(x, y, z, BlockState::new(3, 0));
                    stone.set_block(x, y, z, BlockState::new(1, 0));
                }
            }
        }
        let in_dirt = blast_cells(&dirt, [0.5, 64.5, 0.5], CREEPER_POWER, rng).len();
        let in_stone = blast_cells(&stone, [0.5, 64.5, 0.5], CREEPER_POWER, rng).len();
        assert!(in_stone < in_dirt, "{in_stone} {in_dirt}");
    }

    #[test]
    fn bedrock_and_water_survive_a_blast() {
        let mut world = stone_block(0);
        for x in -6..=6 {
            for z in -6..=6 {
                world.set_block(x, 63, z, BlockState::new(7, 0));
                world.set_block(x, 66, z, BlockState::new(9, 0));
            }
        }
        let mut rng = Rng::new(3);
        let cells = blast_cells(&world, [0.5, 64.5, 0.5], CREEPER_POWER, &mut rng);
        assert!(cells.iter().all(|c| c[1] != 63 && c[1] != 66));
    }

    #[test]
    fn point_blank_damage_matches_the_wiki_forty_three() {
        let world = open_air();
        let body = Aabb::new(0.2, 64.2, 0.2, 0.8, 65.9, 0.8);
        let near = impact(&world, [0.5, 65.0, 0.5], CREEPER_POWER, &body).expect("hit");
        assert!((41.0..=43.0).contains(&near.damage), "{}", near.damage);
        let body = Aabb::new(3.2, 64.0, 0.2, 3.8, 65.8, 0.8);
        let mid = impact(&world, [0.5, 65.0, 0.5], CREEPER_POWER, &body).expect("hit");
        assert!(mid.damage < 43.0 && mid.damage > 10.0, "{}", mid.damage);
        assert!(mid.push[0] > 0.0);
    }

    #[test]
    fn nobody_beyond_twice_the_power_is_hurt_and_walls_shield() {
        let mut world = open_air();
        let far = Aabb::new(7.0, 64.0, 0.2, 7.6, 65.8, 0.8);
        assert!(impact(&world, [0.5, 64.5, 0.5], CREEPER_POWER, &far).is_none());
        for y in 60..70 {
            for z in -3..=3 {
                world.set_block(3, y, z, BlockState::new(1, 0));
            }
        }
        let behind = Aabb::new(4.7, 64.0, 0.2, 5.3, 65.8, 0.8);
        assert!(impact(&world, [0.5, 64.5, 0.5], CREEPER_POWER, &behind).is_none());
    }
}
