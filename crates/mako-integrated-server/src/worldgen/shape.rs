use std::cell::OnceCell;

use super::blocks::{Blocks, STONE, WATER};
use super::climate::{Gen, SEA, Shape, pick, shape_of};

pub const GRID: usize = 13;
pub const LEVELS: usize = 23;
pub const REACH: i32 = 16;
const CELL: i32 = 4;
const BLEND: i32 = 3;
const KERNEL: usize = 2 * BLEND as usize + 1;
const WIDE: usize = GRID + 2 * BLEND as usize;

// Cells and columns are computed when first read: filling a chunk touches a small part of the
// region, and only nearby trees and lakes ask for the rest.
pub struct Region {
    g: Gen,
    origin_x: i32,
    origin_z: i32,
    weights: [[f32; KERNEL]; KERNEL],
    cells: Vec<OnceCell<Shape>>,
    columns: Vec<OnceCell<[f32; LEVELS]>>,
}

impl Region {
    pub fn new(g: &Gen, cx: i32, cz: i32) -> Self {
        let mut weights = [[0.0f32; KERNEL]; KERNEL];
        for (dj, row) in weights.iter_mut().enumerate() {
            for (di, w) in row.iter_mut().enumerate() {
                let (a, b) = (di as i32 - BLEND, dj as i32 - BLEND);
                *w = 1.0 / (0.6 + (a * a + b * b) as f32).sqrt();
            }
        }
        Self {
            g: *g,
            origin_x: cx * 16 - REACH,
            origin_z: cz * 16 - REACH,
            weights,
            cells: vec![OnceCell::new(); WIDE * WIDE],
            columns: vec![OnceCell::new(); GRID * GRID],
        }
    }

    fn cell(&self, i: usize, j: usize) -> &Shape {
        self.cells[j * WIDE + i].get_or_init(|| {
            let x = self.origin_x + (i as i32 - BLEND) * CELL;
            let z = self.origin_z + (j as i32 - BLEND) * CELL;
            let climate = self.g.climate(x as f32, z as f32);
            shape_of(pick(&climate), &climate)
        })
    }

    fn column(&self, ix: usize, iz: usize) -> &[f32; LEVELS] {
        self.columns[iz * GRID + ix].get_or_init(|| {
            let (mut base, mut spread, mut overhang, mut total) = (0.0, 0.0, 0.0, 0.0);
            for (dj, row) in self.weights.iter().enumerate() {
                for (di, &w) in row.iter().enumerate() {
                    let cell = self.cell(ix + di, iz + dj);
                    base += cell.base * w;
                    spread += cell.spread * w;
                    overhang += cell.overhang * w;
                    total += w;
                }
            }
            let (base, spread, overhang) = (base / total, spread / total, overhang / total);
            let x = (self.origin_x + ix as i32 * CELL) as f32;
            let z = (self.origin_z + iz as i32 * CELL) as f32;
            let wobble = self.g.height.fbm2(x / 70.0, z / 70.0, 3) * 1.6;
            let target = base + spread * wobble;
            let mut column = [0.0f32; LEVELS];
            for (iy, slot) in column.iter_mut().enumerate() {
                let y = (iy * 8) as f32;
                let blob = self.g.overhang.fbm3(x / 38.0, y / 22.0, z / 38.0, 2) * 1.5;
                *slot = target - y + overhang * blob;
            }
            column
        })
    }

    fn corners(&self, x: i32, z: i32) -> ([&[f32; LEVELS]; 4], [f32; 4]) {
        let rx = x - self.origin_x;
        let rz = z - self.origin_z;
        let (ix, iz) = ((rx / CELL) as usize, (rz / CELL) as usize);
        let fx = (rx % CELL) as f32 / CELL as f32;
        let fz = (rz % CELL) as f32 / CELL as f32;
        (
            [
                self.column(ix, iz),
                self.column(ix + 1, iz),
                self.column(ix, iz + 1),
                self.column(ix + 1, iz + 1),
            ],
            [
                (1.0 - fx) * (1.0 - fz),
                fx * (1.0 - fz),
                (1.0 - fx) * fz,
                fx * fz,
            ],
        )
    }

    fn level(base: &[&[f32; LEVELS]; 4], w: &[f32; 4], iy: usize) -> f32 {
        base[0][iy] * w[0] + base[1][iy] * w[1] + base[2][iy] * w[2] + base[3][iy] * w[3]
    }

    pub fn covers(&self, x: i32, z: i32) -> bool {
        let span = (GRID as i32 - 1) * CELL;
        (self.origin_x..self.origin_x + span).contains(&x)
            && (self.origin_z..self.origin_z + span).contains(&z)
    }

    pub fn top_at(&self, x: i32, z: i32) -> Option<i32> {
        if !self.covers(x, z) {
            return None;
        }
        let (base, w) = self.corners(x, z);
        for iy in (0..LEVELS - 1).rev() {
            let lo = Self::level(&base, &w, iy);
            let hi = Self::level(&base, &w, iy + 1);
            if lo.max(hi) <= 0.0 {
                continue;
            }
            for step in (0..8).rev() {
                if lo + (hi - lo) * step as f32 / 8.0 > 0.0 {
                    return Some((iy * 8 + step) as i32);
                }
            }
        }
        None
    }

    pub fn fill(&self, blocks: &mut Blocks) -> [i16; 256] {
        let mut tops = [-1i16; 256];
        let (cx, cz) = (blocks.cx, blocks.cz);
        for lz in 0..16usize {
            for lx in 0..16usize {
                let (base, w) = self.corners(cx * 16 + lx as i32, cz * 16 + lz as i32);
                let mut top = -1;
                for iy in 0..LEVELS - 1 {
                    let lo = Self::level(&base, &w, iy);
                    let hi = Self::level(&base, &w, iy + 1);
                    for step in 0..8 {
                        let y = (iy * 8 + step) as i32;
                        let d = lo + (hi - lo) * step as f32 / 8.0;
                        if d > 0.0 {
                            blocks.set_local(lx, y, lz, super::blocks::state(STONE, 0));
                            top = y;
                        } else if y < SEA {
                            blocks.set_local(lx, y, lz, super::blocks::state(WATER, 0));
                        }
                    }
                }
                tops[lz * 16 + lx] = top as i16;
            }
        }
        tops
    }
}
