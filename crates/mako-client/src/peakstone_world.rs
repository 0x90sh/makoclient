//! What the Peakstone permissions `world_map` and `world_entities` read from the loaded world: terrain column
//! samples for a minimap, nearby entities for a radar, and the roof check.

use mako_render::lod_mesh::fallback_color;
use mako_world::{
    Column, ColumnPos, Entity, EntityKind, OBJECT_ITEM, SECTION_SIZE, WORLD_HEIGHT, World,
};
use peakstone_host::{ColumnSample, RadarEntity, RadarEntityKind};

pub const MAX_RADAR_ENTITIES: usize = 256;
const MAX_RADAR_DISTANCE: f32 = 128.0;
const WATER_COLOR: [u8; 3] = [58, 104, 218];
const LAVA_COLOR: [u8; 3] = [207, 92, 15];
const DEEP_WATER: u32 = 12;

fn is_water(id: u16) -> bool {
    matches!(id, 8 | 9)
}

fn is_lava(id: u16) -> bool {
    matches!(id, 10 | 11)
}

fn is_foliage(id: u16) -> bool {
    matches!(id, 2 | 18 | 31 | 106 | 161 | 175)
}

fn is_see_through(id: u16) -> bool {
    matches!(
        id,
        0 | 6
            | 27
            | 28
            | 31
            | 32
            | 37
            | 38
            | 39
            | 40
            | 50
            | 55
            | 59
            | 63
            | 65
            | 66
            | 68
            | 69
            | 70
            | 72
            | 75
            | 76
            | 77
            | 83
            | 90
            | 106
            | 115
            | 131
            | 132
            | 141
            | 142
            | 143
            | 157
            | 171
            | 175
    )
}

fn block_at(column: &Column, x: usize, y: usize, z: usize) -> (u16, u8) {
    column
        .sections
        .get(y / SECTION_SIZE)
        .and_then(Option::as_ref)
        .map_or((0, 0), |section| {
            let state = section.get(x, y % SECTION_SIZE, z);
            (state.id(), state.meta())
        })
}

fn section_empty(column: &Column, y: usize) -> bool {
    column
        .sections
        .get(y / SECTION_SIZE)
        .and_then(Option::as_ref)
        .is_none_or(|section| section.is_empty())
}

fn surface_top(column: &Column, x: usize, z: usize) -> Option<usize> {
    let mut y = WORLD_HEIGHT as usize;
    while y > 0 {
        y -= 1;
        if y % SECTION_SIZE == SECTION_SIZE - 1 && section_empty(column, y) {
            y -= SECTION_SIZE - 1;
            continue;
        }
        if !is_see_through(block_at(column, x, y, z).0) {
            return Some(y);
        }
    }
    None
}

fn cave_floor(column: &Column, x: usize, z: usize, ceiling: usize) -> Option<usize> {
    let mut y = ceiling.min(WORLD_HEIGHT as usize - 1);
    while y > 0 && !is_see_through(block_at(column, x, y, z).0) {
        y -= 1;
    }
    while y > 0 {
        if !is_see_through(block_at(column, x, y, z).0) {
            return Some(y);
        }
        y -= 1;
    }
    None
}

fn mix(base: [u8; 3], with: [u8; 3], weight: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| {
        let value = f32::from(base[i]) * (1.0 - weight) + f32::from(with[i]) * weight;
        value.round().clamp(0.0, 255.0) as u8
    })
}

fn column_sample(
    world: &World,
    column: &Column,
    x: i32,
    z: i32,
    cave_y: Option<i32>,
) -> ColumnSample {
    let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
    let biome = world.biome_at(x, z);
    let mut sample = ColumnSample {
        flags: ColumnSample::FLAG_LOADED,
        biome,
        ..ColumnSample::default()
    };
    let top = match cave_y {
        Some(ceiling) => cave_floor(column, lx, lz, ceiling.max(0) as usize),
        None => surface_top(column, lx, lz),
    };
    let Some(top) = top else {
        return sample;
    };
    let (id, meta) = block_at(column, lx, top, lz);
    let mut color = fallback_color(id, meta, biome);
    let mut flags = sample.flags;
    if is_water(id) {
        let mut floor = top;
        let mut depth = 0u32;
        while floor > 0 && is_water(block_at(column, lx, floor, lz).0) {
            floor -= 1;
            depth += 1;
        }
        let (floor_id, floor_meta) = block_at(column, lx, floor, lz);
        let ground = fallback_color(floor_id, floor_meta, biome);
        let weight = 0.45 + 0.4 * (depth.min(DEEP_WATER) as f32 / DEEP_WATER as f32);
        color = mix(ground, WATER_COLOR, weight);
        flags |= ColumnSample::FLAG_WATER;
        sample.water_depth = depth.min(255) as u8;
    } else if is_lava(id) {
        color = LAVA_COLOR;
        flags |= ColumnSample::FLAG_LAVA;
    }
    if is_foliage(id) {
        flags |= ColumnSample::FLAG_FOLIAGE;
    }
    let above = (top as i32 + 1).min(WORLD_HEIGHT - 1);
    let light = world
        .sky_light_at(x, above, z)
        .max(world.block_light_at(x, above, z))
        .min(15);
    sample.r = color[0];
    sample.g = color[1];
    sample.b = color[2];
    sample.flags = flags | (light << ColumnSample::LIGHT_SHIFT);
    sample.height = top as i16;
    sample
}

/// Fills `out` (row by row, `width` columns per row) with the columns that start at `(origin_x, origin_z)`.
/// Columns in chunks that are not loaded stay at the default sample, which has no loaded flag.
pub fn sample_columns(
    world: &World,
    origin_x: i32,
    origin_z: i32,
    width: u32,
    height: u32,
    cave_y: Option<i32>,
    out: &mut [ColumnSample],
) -> bool {
    let cells = (width as usize).saturating_mul(height as usize);
    if width == 0 || height == 0 || out.len() < cells {
        return false;
    }
    let mut cached: Option<(ColumnPos, Option<&Column>)> = None;
    for row in 0..height as i32 {
        for col in 0..width as i32 {
            let (x, z) = (origin_x.wrapping_add(col), origin_z.wrapping_add(row));
            let pos = ColumnPos {
                x: x >> 4,
                z: z >> 4,
            };
            let column = match cached {
                Some((known, column)) if known == pos => column,
                _ => {
                    let column = world.column(pos);
                    cached = Some((pos, column));
                    column
                }
            };
            out[row as usize * width as usize + col as usize] = column
                .map_or_else(ColumnSample::default, |c| {
                    column_sample(world, c, x, z, cave_y)
                });
        }
    }
    true
}

/// Whether a block above the player's head blocks the sky.
pub fn under_roof(world: &World, x: i32, y: i32, z: i32) -> bool {
    let Some(column) = world.column(ColumnPos {
        x: x >> 4,
        z: z >> 4,
    }) else {
        return false;
    };
    let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
    let from = (y + 2).max(0) as usize;
    (from..WORLD_HEIGHT as usize).any(|top| {
        let (id, _) = block_at(column, lx, top, lz);
        !is_see_through(id) && !is_water(id)
    })
}

fn mob_kind(kind: u8) -> RadarEntityKind {
    match kind {
        50 | 51 | 52 | 53 | 54 | 55 | 56 | 60 | 61 | 62 | 63 | 64 | 66 | 67 | 68 => {
            RadarEntityKind::Hostile
        }
        57 | 58 | 59 | 95 | 99 => RadarEntityKind::Neutral,
        65 | 90 | 91 | 92 | 93 | 94 | 96 | 97 | 98 | 100 | 101 | 120 => RadarEntityKind::Passive,
        _ => RadarEntityKind::Other,
    }
}

fn describe(world: &World, id: i32, entity: &Entity) -> Option<(RadarEntityKind, String)> {
    match entity.kind {
        EntityKind::Player { uuid } => {
            let name = world.players.get(uuid).map(|info| info.name.clone());
            Some((
                RadarEntityKind::Player,
                name.or_else(|| world.entities.custom_name(id).map(str::to_owned))
                    .unwrap_or_default(),
            ))
        }
        EntityKind::Mob { kind } => Some((
            mob_kind(kind),
            world
                .entities
                .custom_name(id)
                .map(str::to_owned)
                .unwrap_or_default(),
        )),
        EntityKind::Object { kind, .. } if kind == OBJECT_ITEM => {
            Some((RadarEntityKind::Item, String::new()))
        }
        EntityKind::Object { .. } | EntityKind::XpOrb { .. } => {
            Some((RadarEntityKind::Other, String::new()))
        }
        EntityKind::Painting { .. } => None,
    }
}

/// Entities within `max_distance` blocks of `center`, nearest first, without the player's own entity.
pub fn nearby(
    world: &World,
    own: Option<i32>,
    center: (f64, f64, f64),
    max_distance: f32,
) -> Vec<RadarEntity> {
    let max = f64::from(if max_distance.is_finite() {
        max_distance.clamp(1.0, MAX_RADAR_DISTANCE)
    } else {
        1.0
    });
    let mut found: Vec<(f64, RadarEntity)> = world
        .entities
        .iter()
        .filter(|(id, _)| Some(**id) != own)
        .filter_map(|(&id, entity)| {
            let (x, y, z) = entity.pos.to_blocks();
            let distance = (x - center.0).hypot(z - center.2).hypot(y - center.1);
            if distance > max {
                return None;
            }
            let (kind, name) = describe(world, id, entity)?;
            Some((
                distance,
                RadarEntity {
                    id,
                    kind,
                    x,
                    y,
                    z,
                    yaw: entity.yaw_degrees(),
                    name,
                    invisible: entity.is_invisible(),
                },
            ))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
    found.truncate(MAX_RADAR_ENTITIES);
    found.into_iter().map(|(_, entity)| entity).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_world::{BlockState, FixedPos, Section};

    fn flat_world() -> World {
        let mut world = World::new();
        let mut column = Column::empty();
        let mut section = Section::empty();
        for x in 0..16 {
            for z in 0..16 {
                section.set(x, 3, z, BlockState::new(1, 0));
            }
        }
        column.sections[0] = Some(section);
        world.insert_column(ColumnPos { x: 0, z: 0 }, column);
        world
    }

    #[test]
    fn samples_the_surface_and_marks_unloaded_columns() {
        let world = flat_world();
        let mut out = vec![ColumnSample::default(); 4];
        assert!(sample_columns(&world, 15, 0, 2, 2, None, &mut out));
        assert_eq!(out[0].height, 3);
        assert_eq!(
            [out[0].r, out[0].g, out[0].b],
            fallback_color(1, 0, out[0].biome)
        );
        assert_ne!(out[0].flags & ColumnSample::FLAG_LOADED, 0);
        assert_eq!(out[1], ColumnSample::default());
    }

    #[test]
    fn refuses_a_buffer_that_is_too_small() {
        let world = flat_world();
        let mut out = vec![ColumnSample::default(); 3];
        assert!(!sample_columns(&world, 0, 0, 2, 2, None, &mut out));
    }

    #[test]
    fn cave_samples_start_below_the_ceiling() {
        let mut world = flat_world();
        world.set_block(1, 8, 1, BlockState::new(4, 0));
        let mut out = vec![ColumnSample::default(); 1];
        sample_columns(&world, 1, 1, 1, 1, Some(10), &mut out);
        assert_eq!(out[0].height, 8);
        sample_columns(&world, 1, 1, 1, 1, Some(6), &mut out);
        assert_eq!(out[0].height, 3);
    }

    #[test]
    fn water_has_a_depth_and_a_flag() {
        let mut world = flat_world();
        for y in 4..7 {
            world.set_block(2, y, 2, BlockState::new(9, 0));
        }
        let mut out = vec![ColumnSample::default(); 1];
        sample_columns(&world, 2, 2, 1, 1, None, &mut out);
        assert_ne!(out[0].flags & ColumnSample::FLAG_WATER, 0);
        assert_eq!(out[0].water_depth, 3);
    }

    #[test]
    fn roof_check_sees_blocks_above_the_head() {
        let mut world = flat_world();
        assert!(!under_roof(&world, 4, 4, 4));
        world.set_block(4, 9, 4, BlockState::new(5, 0));
        assert!(under_roof(&world, 4, 4, 4));
        assert!(!under_roof(&world, 40, 4, 4));
    }

    #[test]
    fn radar_lists_nearest_first_and_skips_the_player() {
        let mut world = World::new();
        let at = |x: i32| FixedPos {
            x: x * 32,
            y: 0,
            z: 0,
        };
        world
            .entities
            .spawn(1, Entity::new(EntityKind::Mob { kind: 54 }, at(10), 0, 0));
        world
            .entities
            .spawn(2, Entity::new(EntityKind::Mob { kind: 90 }, at(3), 0, 0));
        world
            .entities
            .spawn(3, Entity::new(EntityKind::Mob { kind: 54 }, at(200), 0, 0));
        world
            .entities
            .spawn(4, Entity::new(EntityKind::Player { uuid: 1 }, at(1), 0, 0));
        let found = nearby(&world, Some(4), (0.0, 0.0, 0.0), 64.0);
        let ids: Vec<i32> = found.iter().map(|e| e.id).collect();
        assert_eq!(ids, [2, 1]);
        assert_eq!(found[0].kind, RadarEntityKind::Passive);
        assert_eq!(found[1].kind, RadarEntityKind::Hostile);
        assert_eq!(nearby(&world, None, (0.0, 0.0, 0.0), f32::NAN).len(), 1);
    }
}
