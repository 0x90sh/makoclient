use mako_world::inventory::HOTBAR_START;
use mako_world::{
    BlockState, Column, ColumnPos, Inventory, ItemStack, SECTION_SIZE, Section, SectionPos,
    TileData, World,
};

const RADIUS: i32 = 2;
const GROUND: i32 = 60;
const SEA: i32 = 59;
const PLATEAU_X: std::ops::Range<i32> = 0..24;
const PLATEAU_Z: std::ops::Range<i32> = 0..16;

const STONE: BlockState = BlockState::new(1, 0);
const GRASS: BlockState = BlockState::new(2, 0);
const DIRT: BlockState = BlockState::new(3, 0);
const BEDROCK: BlockState = BlockState::new(7, 0);
const WATER: BlockState = BlockState::new(9, 0);
const SAND: BlockState = BlockState::new(12, 0);
const GLASS: BlockState = BlockState::new(20, 0);
const PLANKS: BlockState = BlockState::new(5, 0);
const OAK_STAIRS_SOUTH: BlockState = BlockState::new(53, 2);

pub const SPAWN: (f64, f64, f64, f32, f32) = (1.5, 61.0, 0.5, 0.0, 0.0);

fn height(x: i32, z: i32) -> i32 {
    if PLATEAU_X.contains(&x) && PLATEAU_Z.contains(&z) {
        return GROUND;
    }
    let wave = (x as f32 * 0.17).sin() * (z as f32 * 0.13).cos() * 3.0
        + (x as f32 * 0.05 + z as f32 * 0.07).sin() * 2.0;
    GROUND + wave.round() as i32
}

fn column(cx: i32, cz: i32) -> Column {
    let mut column = Column::empty();
    for lx in 0..SECTION_SIZE as i32 {
        for lz in 0..SECTION_SIZE as i32 {
            let (x, z) = (cx * 16 + lx, cz * 16 + lz);
            let h = height(x, z);
            let shore = h <= SEA;
            for y in 0..=h.max(SEA) {
                let state = if y == 0 {
                    BEDROCK
                } else if y > h {
                    WATER
                } else if y <= h - 4 {
                    STONE
                } else if shore {
                    SAND
                } else if y == h {
                    GRASS
                } else {
                    DIRT
                };
                column.sections[(y >> 4) as usize]
                    .get_or_insert_with(Section::empty)
                    .set(lx as usize, (y & 15) as usize, lz as usize, state);
            }
        }
    }
    column
}

fn tree(world: &mut World, x: i32, z: i32, log: BlockState, leaves: BlockState) {
    let base = GROUND + 1;
    for y in base..base + 5 {
        world.set_block(x, y, z, log);
    }
    for y in base + 2..base + 6 {
        let r: i32 = if y >= base + 5 { 1 } else { 2 };
        for dx in -r..=r {
            for dz in -r..=r {
                let corner = dx.abs() == r && dz.abs() == r;
                if (dx != 0 || dz != 0 || y >= base + 5) && !(corner && y % 2 == 0) {
                    world.set_block(x + dx, y, z + dz, leaves);
                }
            }
        }
    }
}

pub fn demo_world() -> World {
    let mut world = World::new();
    for cx in -RADIUS..=RADIUS {
        for cz in -RADIUS..=RADIUS {
            world.insert_column(ColumnPos { x: cx, z: cz }, column(cx, cz));
        }
    }
    let top = GROUND + 1;

    for i in 0..5 {
        for y in top..top + i {
            world.set_block(1, y, 3 + i, STONE);
        }
        world.set_block(1, top + i, 3 + i, OAK_STAIRS_SOUTH);
    }

    tree(
        &mut world,
        4,
        4,
        BlockState::new(17, 0),
        BlockState::new(18, 0),
    );
    tree(
        &mut world,
        4,
        12,
        BlockState::new(17, 2),
        BlockState::new(18, 2),
    );

    for i in 0..16 {
        world.set_block(8 + i, top, 2, BlockState::new(35, i as u8));
        world.set_block(8 + i, top, 4, BlockState::new(95, i as u8));
        world.set_block(8 + i, top + 1, 4, BlockState::new(95, i as u8));
        world.set_block(8 + i, GROUND, 14, BlockState::new(159, i as u8));
    }

    for x in 10..15 {
        for z in 8..13 {
            world.set_block(x, GROUND, z, PLANKS);
            world.set_block(x, top + 3, z, PLANKS);
            let wall = x == 10 || x == 14 || z == 8 || z == 12;
            if wall {
                for y in top..top + 3 {
                    world.set_block(x, y, z, GLASS);
                }
            }
        }
    }

    for x in 18..22 {
        for z in 8..12 {
            world.set_block(x, GROUND, z, WATER);
            world.set_block(x, GROUND - 1, z, WATER);
        }
    }

    let showcase: [BlockState; 12] = [
        BlockState::new(17, 4),
        BlockState::new(17, 8),
        BlockState::new(61, 3),
        BlockState::new(86, 0),
        BlockState::new(46, 0),
        BlockState::new(47, 0),
        BlockState::new(24, 0),
        BlockState::new(155, 0),
        BlockState::new(89, 0),
        BlockState::new(79, 0),
        BlockState::new(1, 5),
        BlockState::new(58, 0),
    ];
    for (i, state) in showcase.iter().enumerate() {
        world.set_block(8 + i as i32, top, 6, *state);
    }

    let plants: [BlockState; 14] = [
        BlockState::new(37, 0),
        BlockState::new(38, 0),
        BlockState::new(38, 1),
        BlockState::new(38, 4),
        BlockState::new(38, 8),
        BlockState::new(31, 1),
        BlockState::new(31, 2),
        BlockState::new(6, 0),
        BlockState::new(39, 0),
        BlockState::new(40, 0),
        BlockState::new(175, 0),
        BlockState::new(175, 8),
        BlockState::new(175, 4),
        BlockState::new(175, 8),
    ];
    for (i, state) in plants.iter().enumerate() {
        let x = 8 + i as i32;
        match state.id() == 175 && state.meta() & 8 != 0 {
            true => world.set_block(x - 1, top + 1, 15, *state),
            false => world.set_block(x, top, 15, *state),
        };
    }
    fill_hotbar(&mut world.inventory);
    world.compute_light();
    world
}

pub const LIGHTING_SPAWN: (f64, f64, f64, f32, f32) = (14.5, 53.0, 8.5, 90.0, 4.0);

#[cfg(feature = "dev")]
pub const MOVEMENT_SPAWN: (f64, f64, f64, f32, f32) = (8.0, 65.0, -2.0, 0.0, 26.0);

#[cfg(feature = "dev")]
pub fn movement_world() -> World {
    let mut world = World::new();
    for cz in -1..=1 {
        for cx in -1..=1 {
            world.insert_column(ColumnPos { x: cx, z: cz }, Column::empty());
        }
    }
    let mut place = |x, y, z, id, meta| {
        world.set_block(x, y, z, BlockState::new(id, meta));
    };
    for x in -1..=16 {
        for z in -3..=11 {
            place(x, 60, z, 43, 0);
        }
    }
    for x in 1..=5 {
        place(x, 61, 8, 139, u8::from(x % 2 == 0));
    }
    for x in 9..=14 {
        place(x, 61, 8, 160, 3);
    }
    place(15, 61, 8, 20, 0);
    for y in 61..=64 {
        for x in 6..=9 {
            place(x, y, 10, 98, 0);
        }
        place(7, y, 9, 65, 2);
        place(8, y, 9, 106, 1);
    }
    for x in 1..=3 {
        for z in 1..=5 {
            place(x, 60, z, 9, (z - 1) as u8);
        }
    }
    for x in 5..=6 {
        for z in 1..=3 {
            place(x, 60, z, 165, 0);
        }
    }
    for x in 9..=10 {
        for z in 1..=3 {
            place(x, 60, z, 170, 0);
        }
    }
    place(12, 61, 2, 26, 0);
    place(12, 61, 3, 26, 8);
    place(13, 61, 6, 64, 1);
    place(13, 62, 6, 64, 8);
    place(15, 61, 6, 64, 5);
    place(15, 62, 6, 64, 9);
    place(14, 61, 2, 96, 0);
    place(15, 61, 2, 96, 4);
    world.compute_light();
    world
}

const TORCH: BlockState = BlockState::new(50, 5);
const GLOWSTONE: BlockState = BlockState::new(89, 0);
const COBBLE: BlockState = BlockState::new(4, 0);
const TRENCH_X: std::ops::Range<i32> = -6..8;
const TRENCH_Z: std::ops::Range<i32> = 5..12;
const ROOM_X: std::ops::Range<i32> = 8..24;
const ROOF_X: std::ops::Range<i32> = 3..8;
const ROOM_Z: std::ops::Range<i32> = 4..13;

pub fn lighting_world() -> World {
    let mut world = World::new();
    for cx in -RADIUS..=RADIUS {
        for cz in -RADIUS..=RADIUS {
            let mut column = Column::empty();
            for lx in 0..SECTION_SIZE as i32 {
                for lz in 0..SECTION_SIZE as i32 {
                    for y in 0..=GROUND {
                        let state = match y {
                            0 => BEDROCK,
                            GROUND => GRASS,
                            y if y > GROUND - 4 => DIRT,
                            _ => STONE,
                        };
                        column.sections[(y >> 4) as usize]
                            .get_or_insert_with(Section::empty)
                            .set(lx as usize, (y & 15) as usize, lz as usize, state);
                    }
                }
            }
            world.insert_column(ColumnPos { x: cx, z: cz }, column);
        }
    }
    for x in TRENCH_X {
        let floor = GROUND - (x - TRENCH_X.start) * 8 / (TRENCH_X.end - TRENCH_X.start);
        for z in TRENCH_Z {
            for y in floor..=GROUND {
                world.set_block(x, y, z, BlockState::AIR);
            }
        }
    }
    for x in ROOM_X {
        for z in ROOM_Z {
            for y in GROUND - 8..GROUND - 3 {
                world.set_block(x, y, z, BlockState::AIR);
            }
        }
    }
    for x in ROOF_X {
        for z in TRENCH_Z.start - 1..=TRENCH_Z.end {
            world.set_block(x, GROUND + 1, z, COBBLE);
        }
    }
    world.set_block(11, GROUND - 7, 5, TORCH);
    world.set_block(11, GROUND - 8, 10, GLOWSTONE);
    world.set_block(12, GROUND - 5, ROOM_Z.end, GLOWSTONE);
    world.set_block(9, GROUND - 6, ROOM_Z.start - 1, GLOWSTONE);
    world.compute_light();
    world
}

fn fill_hotbar(inventory: &mut Inventory) {
    let hotbar = [
        ItemStack::new(276, 1, 700),
        ItemStack::new(261, 1, 90),
        ItemStack::new(2, 64, 0),
        ItemStack::new(4, 64, 0),
        ItemStack::new(5, 32, 0),
        ItemStack::new(20, 16, 0),
        ItemStack::new(85, 8, 0),
        ItemStack::new(322, 5, 0),
        ItemStack::new(368, 16, 0),
    ];
    for (i, stack) in hotbar.into_iter().enumerate() {
        inventory.set_slot(HOTBAR_START + i, Some(stack));
    }
}

pub fn section_positions(world: &World) -> Vec<SectionPos> {
    let mut out = Vec::new();
    for (pos, column) in world.columns() {
        for (y, section) in column.sections.iter().enumerate() {
            if section.is_some() {
                out.push(SectionPos {
                    x: pos.x,
                    y: y as i32,
                    z: pos.z,
                });
            }
        }
    }
    out
}

pub const MODEL_SCENES: [&str; 10] = [
    "models-light",
    "models-stairs",
    "models-fences",
    "models-walls",
    "models-doors",
    "models-flat",
    "models-misc",
    "models-liquids",
    "models-redstone",
    "models-nature",
];
const BAY_WIDTH: i32 = 12;

pub fn model_spawn(name: &str) -> (f64, f64, f64, f32, f32) {
    let bay = MODEL_SCENES.iter().position(|n| *n == name).unwrap_or(0) as i32;
    let (z, pitch) = if matches!(name, "models-flat" | "models-misc" | "models-redstone") {
        (0.0, 44.0)
    } else {
        (2.0, 24.0)
    };
    (f64::from(bay * BAY_WIDTH) + 5.0, 61.5, z, 180.0, pitch)
}

pub fn models_world() -> World {
    let mut world = World::new();
    let radius = 5;
    for cx in -radius..=radius + 4 {
        for cz in -radius..=radius {
            let mut column = Column::empty();
            for lx in 0..SECTION_SIZE {
                for lz in 0..SECTION_SIZE {
                    for y in 0..=GROUND {
                        let state = match y {
                            0 => BEDROCK,
                            GROUND => GRASS,
                            y if y > GROUND - 4 => DIRT,
                            _ => STONE,
                        };
                        column.sections[(y >> 4) as usize]
                            .get_or_insert_with(Section::empty)
                            .set(lx, (y & 15) as usize, lz, state);
                    }
                }
            }
            world.insert_column(ColumnPos { x: cx, z: cz }, column);
        }
    }
    let mut put = |bay: i32, x: i32, y: i32, z: i32, id: u16, meta: u8| {
        world.set_block(
            bay * BAY_WIDTH + x,
            GROUND + y,
            z,
            BlockState::new(id, meta),
        );
    };
    put(0, 0, 1, -2, 50, 5);
    put(0, 2, 1, -2, 1, 0);
    put(0, 3, 1, -2, 50, 1);
    put(0, 5, 1, -2, 76, 5);
    put(0, 6, 1, -2, 75, 5);
    put(0, 8, 1, -2, 44, 0);
    put(0, 9, 1, -2, 44, 8);
    put(0, 0, 1, -4, 126, 0);
    put(0, 1, 1, -4, 126, 9);
    put(0, 2, 1, -4, 44, 4);
    put(0, 3, 1, -4, 44, 1);
    put(0, 5, 1, -4, 1, 0);
    put(0, 6, 1, -4, 44, 0);
    put(0, 8, 1, -4, 182, 0);
    put(0, 0, 1, -6, 50, 3);
    put(0, 0, 1, -7, 1, 0);
    put(0, 2, 1, -6, 50, 4);
    put(0, 2, 1, -5, 1, 0);

    for (i, meta) in [0u8, 1, 2, 3].into_iter().enumerate() {
        put(1, i as i32, 1, -2, 53, meta);
        put(1, i as i32, 1, -4, 53, meta | 4);
    }
    put(1, 5, 1, -2, 53, 0);
    put(1, 6, 1, -2, 53, 3);
    put(1, 8, 1, -2, 53, 3);
    put(1, 9, 1, -2, 53, 0);
    put(1, 5, 1, -5, 156, 0);
    put(1, 6, 1, -5, 156, 3);
    put(1, 7, 1, -5, 156, 3);
    put(1, 8, 1, -5, 156, 1);
    put(1, 10, 1, -5, 108, 2);
    put(1, 10, 1, -6, 108, 2);
    put(1, 11, 1, -5, 108, 0);

    for x in 0..4 {
        put(2, x, 1, -2, 85, 0);
    }
    put(2, 3, 1, -3, 85, 0);
    put(2, 4, 1, -2, 107, 0);
    put(2, 5, 1, -2, 85, 0);
    put(2, 6, 1, -2, 1, 0);
    put(2, 7, 1, -2, 113, 0);
    put(2, 8, 1, -2, 188, 0);
    put(2, 9, 1, -2, 107, 4);
    put(2, 10, 1, -2, 190, 0);
    for x in 0..3 {
        put(2, x, 1, -5, 102, 0);
    }
    for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
        put(2, 5 + dx, 1, -5 + dz, 101, 0);
        put(2, 9 + dx, 1, -5 + dz, 160, 14);
    }

    for x in 0..4 {
        put(3, x, 1, -2, 139, 0);
    }
    put(3, 4, 1, -2, 139, 0);
    put(3, 4, 1, -3, 139, 0);
    put(3, 6, 1, -2, 139, 1);
    put(3, 6, 1, -3, 139, 1);
    put(3, 6, 2, -2, 139, 1);
    put(3, 8, 1, -2, 139, 0);
    put(3, 9, 1, -2, 107, 0);
    put(3, 10, 1, -2, 139, 0);
    put(3, 1, 2, -2, 1, 0);
    put(3, 0, 1, -5, 139, 0);
    put(3, 1, 1, -5, 1, 0);
    put(3, 2, 1, -5, 139, 0);

    let mut door = |bay: i32, x: i32, id: u16, lower: u8, hinge: u8| {
        put(bay, x, 1, -2, id, lower);
        put(bay, x, 2, -2, id, 8 | hinge);
    };
    door(4, 0, 64, 1, 0);
    door(4, 2, 64, 5, 0);
    door(4, 4, 71, 3, 1);
    door(4, 6, 193, 0, 0);
    door(4, 8, 194, 4, 1);
    put(4, 10, 1, -2, 96, 0);
    put(4, 11, 1, -2, 96, 4);
    put(4, 0, 1, -5, 96, 8);
    put(4, 1, 1, -5, 167, 3);
    for y in 1..4 {
        put(4, 5, y, -6, 1, 0);
        put(4, 5, y, -5, 65, 3);
        put(4, 7, y, -6, 1, 0);
        put(4, 7, y, -5, 65, 3);
    }

    for layer in 0..8u8 {
        put(5, i32::from(layer), 1, -9, 78, layer);
    }
    put(5, 0, 1, -4, 171, 14);
    put(5, 1, 1, -4, 171, 11);
    put(5, 2, 1, -4, 70, 0);
    put(5, 3, 1, -4, 70, 1);
    put(5, 4, 1, -4, 72, 0);
    put(5, 5, 1, -4, 147, 4);
    put(5, 6, 1, -4, 148, 0);
    put(5, 8, 1, -4, 69, 5);
    put(5, 9, 1, -4, 69, 13);
    put(5, 10, 1, -4, 1, 0);
    put(5, 11, 1, -4, 77, 2);
    put(5, 10, 1, -5, 1, 0);
    put(5, 10, 1, -6, 143, 3);
    put(5, 0, 1, -6, 66, 0);
    put(5, 1, 1, -6, 66, 1);
    put(5, 2, 1, -6, 66, 6);
    put(5, 3, 1, -6, 66, 9);
    put(5, 5, 1, -6, 1, 0);
    put(5, 6, 1, -6, 66, 2);
    put(5, 7, 1, -6, 27, 9);
    put(5, 5, 1, -7, 1, 0);
    put(5, 5, 2, -7, 69, 3);

    for age in 0..8u8 {
        put(6, i32::from(age), 0, -2, 60, 7);
        put(6, i32::from(age), 1, -2, 59, age);
    }
    for age in 0..4u8 {
        put(6, i32::from(age), 0, -4, 60, 0);
        put(6, i32::from(age), 1, -4, 141, age * 2);
        put(6, 5 + i32::from(age), 1, -4, 115, age);
    }
    put(6, 0, 1, -6, 118, 3);
    put(6, 1, 1, -6, 154, 0);
    put(6, 2, 1, -6, 145, 1);
    put(6, 4, 1, -6, 26, 0);
    put(6, 4, 1, -7, 26, 8);
    put(6, 6, 1, -6, 116, 0);
    put(6, 7, 1, -6, 122, 0);
    put(6, 8, 1, -6, 117, 3);
    put(6, 9, 1, -6, 92, 2);
    put(6, 10, 1, -6, 81, 0);
    put(6, 11, 1, -6, 33, 1);
    put(6, 10, 0, -2, 9, 0);
    put(6, 10, 1, -2, 111, 0);
    put(6, 9, 1, -3, 1, 0);
    put(6, 9, 2, -3, 1, 0);
    put(6, 10, 1, -3, 106, 2);
    put(6, 10, 2, -3, 106, 2);

    for x in 0..4 {
        for z in -5..=-2 {
            put(7, x, 0, z, 9, 0);
        }
    }
    put(7, 1, 0, -3, 1, 0);
    for level in 1..8u8 {
        put(7, 4 + i32::from(level), 0, -2, 8, level);
    }
    for x in 5..9 {
        for z in -6..=-4 {
            put(7, x, 0, z, 11, 0);
        }
    }
    put(7, 10, 0, -5, 8, 0);
    put(7, 10, 1, -5, 8, 8);
    for (x, power) in [15u8, 11, 7, 3, 0].into_iter().enumerate() {
        put(8, x as i32, 1, -2, 55, power);
    }
    put(8, 5, 1, -2, 69, 5);
    put(8, 7, 1, -2, 1, 0);
    put(8, 6, 1, -2, 55, 9);
    put(8, 7, 2, -2, 55, 12);
    for (dx, dz, power) in [(0, 0, 14u8), (1, 0, 10), (-1, 0, 6), (0, 1, 2), (0, -1, 0)] {
        put(8, 2 + dx, 1, -5 + dz, 55, power);
    }
    put(8, 8, 1, -5, 93, 0);
    put(8, 9, 1, -5, 94, 3);
    put(8, 10, 1, -5, 93, 0);
    put(8, 7, 1, -5, 93, 1);
    put(8, 0, 1, -7, 131, 7);
    for x in 1..4 {
        put(8, x, 1, -7, 132, 4);
    }
    put(8, 4, 1, -7, 131, 5);
    for x in 6..9 {
        put(8, x, 1, -7, 132, 0);
    }
    put(8, 9, 1, -7, 132, 2);

    for age in 0..8u8 {
        put(9, i32::from(age), 0, -2, 60, 7);
        put(9, i32::from(age), 1, -2, 104, age);
    }
    put(9, 0, 0, -4, 60, 7);
    put(9, 0, 1, -4, 105, 7);
    put(9, 1, 1, -4, 103, 0);
    put(9, 3, 0, -4, 60, 7);
    put(9, 3, 1, -4, 104, 7);
    put(9, 3, 1, -5, 86, 0);
    put(9, 5, 0, -4, 60, 7);
    put(9, 5, 1, -4, 105, 4);
    put(9, 6, 1, -4, 51, 0);
    put(9, 0, 1, -7, 51, 0);
    put(9, 2, 2, -7, 51, 0);
    put(9, 3, 2, -7, 5, 0);
    put(9, 2, 3, -7, 5, 0);
    for x in 8..=9 {
        put(9, x, 1, -7, 49, 0);
        put(9, x, 5, -7, 49, 0);
        for y in 2..=4 {
            put(9, x, y, -7, 90, 1);
        }
    }
    for y in 2..=4 {
        put(9, 7, y, -7, 49, 0);
        put(9, 10, y, -7, 49, 0);
    }
    let pots = [0u8, 1, 10, 11, 17, 20, 21];
    for (x, _) in pots.iter().enumerate() {
        put(9, x as i32, 1, -9, 140, 0);
    }
    for (x, contents) in pots.into_iter().enumerate() {
        world.tiles.set_data(
            [9 * BAY_WIDTH + x as i32, GROUND + 1, -9],
            TileData::FlowerPot { contents },
        );
    }
    world.compute_light();
    world
}

#[cfg(test)]
mod tests {
    use mako_render::{SectionMesh, mesh_sections};

    use super::*;

    #[test]
    fn terrain_layers_are_stacked() {
        let world = demo_world();
        assert_eq!(world.block(5, 0, 5), BEDROCK);
        assert_eq!(world.block(5, 30, 5), STONE);
        assert_eq!(world.block(5, 58, 5), DIRT);
        assert_eq!(world.block(5, GROUND, 5), GRASS);
        assert_eq!(world.block(5, GROUND + 20, 5), BlockState::AIR);
        assert_eq!(world.block(19, GROUND, 9), WATER);
    }

    #[test]
    fn demo_meshes_into_every_pass() {
        let world = demo_world();
        let positions = section_positions(&world);
        assert!(!positions.is_empty());
        let meshes: Vec<SectionMesh> = mesh_sections(&world, &positions)
            .into_iter()
            .map(|(_, m)| m)
            .collect();
        for pass in 0..3 {
            assert!(
                meshes.iter().any(|m| !m.pass(pass).is_empty()),
                "pass {pass} is empty"
            );
        }
    }
}
