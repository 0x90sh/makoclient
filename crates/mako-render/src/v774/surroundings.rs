//! The blocks and the light of one section and of the two cells around it, copied out of the
//! world: a neighbour is an index away instead of a lookup in another chunk.

use mako_world::SectionPos;
use mako_world_v774::{AIR, BlockState, Column, LightSection, Section, World};

use super::models::{EMISSIVE, ModelSetV774, cell};

pub(super) const SECTION_SIZE: usize = 16;
/// The rows of cells along x in a section, by y and then z.
pub(super) const SECTION_ROWS: usize = SECTION_SIZE * SECTION_SIZE;
/// A face on the edge of the section is lit from the cells one step out, and asks what stands one
/// step further.
const BORDER: usize = 2;
pub(super) const PAD: usize = SECTION_SIZE + 2 * BORDER;
pub(super) const PAD_LAYER: usize = PAD * PAD;
const PAD_VOLUME: usize = PAD * PAD_LAYER;

/// The way to the cell in front of each face: up, down, north, south, east, west.
pub(super) const FACE_OFFSETS: [isize; 6] = [
    PAD_LAYER as isize,
    -(PAD_LAYER as isize),
    -(PAD as isize),
    PAD as isize,
    1,
    -1,
];

/// One value for every cell of the section and its border.
type Grid<T> = [T; PAD_VOLUME];

/// The columns of a section and of its eight neighbours, by z and then x.
pub(super) type Columns<'a> = [Option<&'a Column>; 9];

pub(super) fn columns_around(world: &World, pos: SectionPos) -> Columns<'_> {
    std::array::from_fn(|i| world.column(pos.x + (i % 3) as i32 - 1, pos.z + (i / 3) as i32 - 1))
}

/// The grid index of a cell of the section.
pub(super) const fn pad_index(x: usize, y: usize, z: usize) -> usize {
    (y + BORDER) * PAD_LAYER + (z + BORDER) * PAD + x + BORDER
}

/// The light of a cell in one byte: sky light in the high four bits, block light in the low.
pub(super) const fn cell_light(sky: u8, block: u8) -> u8 {
    (sky << 4) | block
}

/// The brighter sky light and the brighter block light of two cells.
pub(super) fn brighter(a: u8, b: u8) -> u8 {
    (a & 0xF0).max(b & 0xF0) | (a & 15).max(b & 15)
}

/// The light where no column is loaded.
const OPEN_SKY: u8 = cell_light(15, 0);

/// Along one axis, what comes from the section before, from the section itself and from the one
/// after it: the first cell in the grid, the first cell in that section, and how many.
const SPANS: [[usize; 3]; 3] = [
    [0, SECTION_SIZE - BORDER, BORDER],
    [BORDER, 0, SECTION_SIZE],
    [BORDER + SECTION_SIZE, 0, BORDER],
];

/// The cells of the grid that come from one of the 27 sections.
#[derive(Clone, Copy)]
struct Part {
    to: [usize; 3],
    from: [usize; 3],
    size: [usize; 3],
}

impl Part {
    /// `slot`: which of the three sections along each axis.
    fn of(slot: [usize; 3]) -> Self {
        let spans = slot.map(|slot| SPANS[slot]);
        Self {
            to: spans.map(|span| span[0]),
            from: spans.map(|span| span[1]),
            size: spans.map(|span| span[2]),
        }
    }

    /// Calls `fill` with each row of the part and the place of its first cell in the section.
    fn rows<T>(self, grid: &mut Grid<T>, mut fill: impl FnMut(&mut [T], [usize; 3])) {
        for y in 0..self.size[1] {
            for z in 0..self.size[2] {
                let start = (self.to[1] + y) * PAD_LAYER + (self.to[2] + z) * PAD + self.to[0];
                fill(
                    &mut grid[start..start + self.size[0]],
                    [self.from[0], self.from[1] + y, self.from[2] + z],
                );
            }
        }
    }
}

/// A state as the grid keeps it: a block report has no state above `u16::MAX`.
fn short(state: BlockState) -> u16 {
    u16::try_from(state).unwrap_or(u16::MAX)
}

fn copy_states(section: Option<&Section>, part: Part, grid: &mut Grid<u16>) {
    let uniform = match section {
        None => AIR,
        Some(Section::Uniform(state)) => *state,
        Some(section) => {
            part.rows(grid, |row, [x, y, z]| {
                for (state, from) in row.iter_mut().zip(&section.row(y, z)[x..]) {
                    *state = short(*from);
                }
            });
            return;
        }
    };
    part.rows(grid, |row, _| row.fill(short(uniform)));
}

/// `layer`: the one layer of the sky section that every height reads, if any.
fn copy_light(
    (sky, layer): (&LightSection, Option<usize>),
    block: Option<&LightSection>,
    part: Part,
    grid: &mut Grid<u8>,
) {
    if let LightSection::Uniform(level) = sky {
        let light = cell_light(*level, 0);
        part.rows(grid, |row, _| row.fill(light));
    } else {
        part.rows(grid, |row, [x, y, z]| {
            let y = layer.unwrap_or(y);
            for (light, level) in row.iter_mut().zip(&sky.row(y, z)[x..]) {
                *light = cell_light(*level, 0);
            }
        });
    }
    match block {
        None | Some(LightSection::Absent | LightSection::Uniform(0)) => {}
        Some(block) => part.rows(grid, |row, [x, y, z]| {
            for (light, level) in row.iter_mut().zip(&block.row(y, z)[x..]) {
                *light |= *level;
            }
        }),
    }
}

/// One bit for every cell of the section, a row along x per number.
pub(super) struct Scan {
    /// Cells one can look through.
    pub open: [u16; SECTION_ROWS],
    /// Cells with something to draw that their neighbours do not hide altogether.
    pub visible: [u16; SECTION_ROWS],
}

/// Packs sixteen bytes that are 0 or 1 into bits, the first into the lowest.
fn gather(flags: [u8; SECTION_SIZE]) -> u16 {
    // The product brings byte `i` of a half to bit `56 + i`, and no two bits meet.
    const LINE_UP: u64 = 0x0102_0408_1020_4080;
    let half = |bytes: u64| (bytes.wrapping_mul(LINE_UP) >> 56) as u16;
    let flags = u128::from_le_bytes(flags);
    half(flags as u64) | (half((flags >> 64) as u64) << 8)
}

pub(super) struct Surroundings {
    pub states: Grid<u16>,
    /// The bits of [`cell`] of every state. Leaves occlude too when they are drawn solid.
    pub cells: Grid<u8>,
    /// The [`cell_light`] of every cell as faces and corners take it.
    pub light: Grid<u8>,
    /// Where the blocks of full brightness are.
    emissive: Vec<u16>,
    piston_heads: Vec<u16>,
    /// Scratch of `light_piston_heads`.
    dark: Vec<(u16, u8)>,
}

impl Default for Surroundings {
    /// Air under an open sky.
    fn default() -> Self {
        Self {
            states: [AIR as u16; PAD_VOLUME],
            cells: [0; PAD_VOLUME],
            light: [OPEN_SKY; PAD_VOLUME],
            emissive: Vec::new(),
            piston_heads: Vec::new(),
            dark: Vec::new(),
        }
    }
}

impl Surroundings {
    /// Copies the blocks. `section` is the section's index in its column.
    pub fn load_blocks(
        &mut self,
        columns: &Columns<'_>,
        section: usize,
        models: &ModelSetV774,
        fancy: bool,
    ) {
        for (i, column) in columns.iter().enumerate() {
            for y in 0..3 {
                let blocks =
                    column.and_then(|column| column.sections.get((section + y).checked_sub(1)?));
                copy_states(blocks, Part::of([i % 3, y, i / 3]), &mut self.states);
            }
        }

        self.emissive.clear();
        self.piston_heads.clear();
        let look_at = |state: u16| {
            let look = models.look(u32::from(state));
            let solid = !fancy && look.cell & cell::LEAVES != 0;
            let bits = look.cell | if solid { cell::OCCLUDES } else { 0 };
            let head = models.is_piston_head(u32::from(state));
            (bits, look.more & EMISSIVE != 0, head)
        };
        let states = self.states.as_chunks::<PAD>().0;
        let cells = self.cells.as_chunks_mut::<PAD>().0;
        for (row, (states, cells)) in states.iter().zip(cells).enumerate() {
            let start = row * PAD;
            // Most rows hold one state: air or stone.
            if *states == [states[0]; PAD] {
                let (bits, emissive, head) = look_at(states[0]);
                cells.fill(bits);
                let all = (start..start + PAD).map(|i| i as u16);
                if emissive {
                    self.emissive.extend(all.clone());
                }
                if head {
                    self.piston_heads.extend(all);
                }
                continue;
            }
            for (x, (&state, cell)) in states.iter().zip(cells).enumerate() {
                let (bits, emissive, head) = look_at(state);
                *cell = bits;
                if emissive {
                    self.emissive.push((start + x) as u16);
                }
                if head {
                    self.piston_heads.push((start + x) as u16);
                }
            }
        }
    }

    pub fn scan(&self) -> Scan {
        const FLUID: u8 = cell::WATER | cell::LAVA;
        // What a neighbour covers: the side of a block when it occludes, the side of a fluid when
        // it occludes or holds the same fluid.
        let covers = |near: u8| {
            if near & cell::OCCLUDES == 0 {
                near
            } else {
                near | FLUID
            }
        };
        let mut scan = Scan {
            open: [0; SECTION_ROWS],
            visible: [0; SECTION_ROWS],
        };
        for (slot, (open, visible)) in scan.open.iter_mut().zip(&mut scan.visible).enumerate() {
            let start = pad_index(0, slot / SECTION_SIZE, slot % SECTION_SIZE);
            let row = |start: usize| {
                let mut row = [0u8; SECTION_SIZE];
                row.copy_from_slice(&self.cells[start..start + SECTION_SIZE]);
                row
            };
            let own = row(start);
            let [up, down, north, south, east, west] =
                FACE_OFFSETS.map(|offset| row(start.wrapping_add_signed(offset)));
            let mut is_open = [0u8; SECTION_SIZE];
            let mut is_visible = [0u8; SECTION_SIZE];
            for x in 0..SECTION_SIZE {
                let fluid = own[x] & FLUID;
                let needed = if fluid == 0 { cell::OCCLUDES } else { fluid };
                // The surface of a fluid can show under a block that occludes.
                let covered = up[x]
                    & covers(down[x])
                    & covers(north[x])
                    & covers(south[x])
                    & covers(east[x])
                    & covers(west[x]);
                let hidden = (own[x] & cell::ENCLOSED != 0) & (covered & needed != 0);
                is_open[x] = u8::from(own[x] & cell::OCCLUDES == 0);
                is_visible[x] = u8::from((own[x] & cell::DRAWN != 0) & !hidden);
            }
            *open = gather(is_open);
            *visible = gather(is_visible);
        }
        scan
    }

    /// Copies the light. The blocks have to be loaded already.
    pub fn load_light(&mut self, world: &World, columns: &Columns<'_>, section: usize) {
        for (i, column) in columns.iter().enumerate() {
            for y in 0..3 {
                let part = Part::of([i % 3, y, i / 3]);
                match column {
                    // Light sections start one below the world.
                    Some(column) => copy_light(
                        world.sky_source(column, section + y),
                        column.block_light.get(section + y),
                        part,
                        &mut self.light,
                    ),
                    None => part.rows(&mut self.light, |row, _| row.fill(OPEN_SKY)),
                }
            }
        }
        self.light_piston_heads();
        // Any other dark cell stays dark, whatever stands in it: tinted glass (oracle run
        // 52328976424, `02_outline-o8`), slabs and stairs that close a hole (52366033632).

        // A block of full brightness lights its own cell.
        for &i in &self.emissive {
            self.light[usize::from(i)] = u8::MAX;
        }
    }

    /// The head of a piston in a dark cell takes the brightest light beside it. In oracle run
    /// 52366033632 (`d0_roof_day-up1`) its arm is bright though the server sends no light there.
    /// This is not exact: ours has 106, 100, 89 and the real client 89, 84, 75.
    fn light_piston_heads(&mut self) {
        self.dark.clear();
        for &cell in &self.piston_heads {
            let i = usize::from(cell);
            let inside = [i % PAD, i / PAD % PAD, i / PAD_LAYER]
                .iter()
                .all(|at| (1..PAD - 1).contains(at));
            if inside && self.light[i] == 0 {
                let beside = FACE_OFFSETS.map(|offset| self.light[i.wrapping_add_signed(offset)]);
                self.dark.push((cell, beside.into_iter().fold(0, brighter)));
            }
        }
        // Only now: every one of them reads what the server sent.
        for &(i, light) in &self.dark {
            self.light[usize::from(i)] = light;
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_world_v774::{BiomeSection, BlockRegistry, Dimension};

    use super::*;

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:stone": {"states": [{"id": 1, "default": true}]},
        "minecraft:oak_leaves": {"states": [{"id": 2, "default": true}]},
        "minecraft:water": {"states": [{"id": 3, "default": true, "properties": {"level": "0"}}]},
        "minecraft:lava": {"states": [{"id": 4, "default": true, "properties": {"level": "0"}}]},
        "minecraft:glass": {"states": [{"id": 5, "default": true}]},
        "minecraft:piston_head": {"states": [{"id": 6, "default": true}, {"id": 7}]},
        "minecraft:tinted_glass": {"states": [{"id": 8, "default": true}]}
    }"#;
    const CUBE: &str = r##"{
        "textures": {"all": "minecraft:block/stone"},
        "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
            "down": {"texture": "#all", "cullface": "down"},
            "up": {"texture": "#all", "cullface": "up"},
            "north": {"texture": "#all", "cullface": "north"},
            "south": {"texture": "#all", "cullface": "south"},
            "west": {"texture": "#all", "cullface": "west"},
            "east": {"texture": "#all", "cullface": "east"}
        }}]
    }"##;
    const POS: SectionPos = SectionPos { x: 0, y: -3, z: 0 };
    const CELLS: usize = SECTION_SIZE * SECTION_ROWS;

    fn models() -> ModelSetV774 {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        ModelSetV774::build(&registry, &mut |path| {
            let text = if path.starts_with("assets/minecraft/blockstates/") {
                r#"{"variants": {"": {"model": "minecraft:block/cube"}}}"#
            } else if path == "assets/minecraft/models/block/cube.json" {
                CUBE
            } else {
                return None;
            };
            Some(text.as_bytes().to_vec())
        })
    }

    /// Numbers without a pattern, the same in every run.
    struct Mix(u32);

    impl Mix {
        fn below(&mut self, n: u32) -> u32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 16) % n
        }

        fn light(&mut self) -> LightSection {
            let bytes: Vec<u8> = (0..CELLS / 2)
                .map(|_| {
                    if self.below(3) == 0 {
                        0
                    } else {
                        self.below(256) as u8
                    }
                })
                .collect();
            LightSection::from_bytes(&bytes).unwrap()
        }
    }

    /// Three by three columns whose lowest sections hold a jumble of `states`.
    fn jumble(states: &[BlockState]) -> World {
        let mut mix = Mix(7);
        let mut world = World::new(Dimension::OVERWORLD);
        let dimension = world.dimension;
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            let sections = (0..dimension.sections()).map(|section| {
                if section > 3 {
                    return Section::Uniform(AIR);
                }
                let cells: [BlockState; CELLS] =
                    std::array::from_fn(|_| states[mix.below(states.len() as u32) as usize]);
                Section::from_states(&cells)
            });
            let sections = sections.collect();
            let sky_light = (0..dimension.light_sections())
                .map(|_| mix.light())
                .collect();
            let block_light = (0..dimension.light_sections())
                .map(|_| mix.light())
                .collect();
            let column = Column {
                sections,
                biomes: vec![BiomeSection::Uniform(0); dimension.sections()],
                sky_light,
                block_light,
                block_entities: Default::default(),
            };
            world.insert_column(x, z, column);
        }
        world
    }

    fn section_index(world: &World) -> usize {
        (POS.y - world.dimension.min_section_y()) as usize
    }

    /// The world position of a cell of the grid.
    fn at(i: usize) -> [i32; 3] {
        let border = BORDER as i32;
        [
            POS.x * 16 + (i % PAD) as i32 - border,
            POS.y * 16 + (i / PAD_LAYER) as i32 - border,
            POS.z * 16 + (i / PAD % PAD) as i32 - border,
        ]
    }

    /// The light that the world has in a cell of the grid.
    fn sent(world: &World, i: usize) -> u8 {
        let [x, y, z] = at(i);
        cell_light(
            world.sky_light(x, y, z).unwrap_or(15),
            world.block_light(x, y, z).unwrap_or(0),
        )
    }

    #[test]
    fn sixteen_flags_become_sixteen_bits() {
        for bits in 0..=u16::MAX {
            let flags = std::array::from_fn(|i| (bits >> i & 1) as u8);
            assert_eq!(gather(flags), bits);
        }
    }

    #[test]
    fn the_grid_holds_what_the_world_does_two_cells_past_every_side() {
        let models = models();
        let mut world = jumble(&[0, 1, 2, 3, 5]);
        world.unload(1, -1);
        let mut around = Surroundings::default();
        let columns = columns_around(&world, POS);
        around.load_blocks(&columns, section_index(&world), &models, true);
        around.load_light(&world, &columns, section_index(&world));
        for i in 0..PAD_VOLUME {
            let [x, y, z] = at(i);
            let state = world.block(x, y, z).unwrap_or(AIR);
            assert_eq!(u32::from(around.states[i]), state, "{x} {y} {z}");
            // Also in a dark cell that holds glass or water.
            assert_eq!(around.light[i], sent(&world, i), "{x} {y} {z}");
        }
    }

    /// Looks at every dark cell inside the grid that holds `state`: what it holds then, and the
    /// brightest light that was sent beside it.
    fn dark_cells_of(state: BlockState) -> Vec<[u8; 2]> {
        let models = models();
        let world = jumble(&[0, 1, 5, 6, 7, 8]);
        let mut around = Surroundings::default();
        let columns = columns_around(&world, POS);
        around.load_blocks(&columns, section_index(&world), &models, true);
        around.load_light(&world, &columns, section_index(&world));
        let sent = |i: usize| sent(&world, i);
        let inside = |i: usize| {
            [i % PAD, i / PAD % PAD, i / PAD_LAYER]
                .iter()
                .all(|v| (1..PAD - 1).contains(v))
        };
        (0..PAD_VOLUME)
            .filter(|&i| inside(i) && u32::from(around.states[i]) == state && sent(i) == 0)
            .map(|i| {
                let beside = FACE_OFFSETS.map(|offset| sent(i.wrapping_add_signed(offset)));
                [around.light[i], beside.into_iter().fold(0, brighter)]
            })
            .collect()
    }

    #[test]
    fn a_piston_head_in_the_dark_takes_the_brightest_light_beside_it() {
        for state in [6, 7] {
            let cells = dark_cells_of(state);
            assert!(cells.iter().any(|[_, beside]| *beside != 0), "{state}");
            assert!(
                cells.iter().all(|[light, beside]| light == beside),
                "{state}"
            );
        }
    }

    #[test]
    fn tinted_glass_in_the_dark_stays_dark() {
        let cells = dark_cells_of(8);
        assert!(cells.iter().any(|[_, beside]| *beside != 0));
        assert!(cells.iter().all(|[light, _]| *light == 0));
    }

    #[test]
    fn a_cell_is_left_out_only_when_no_side_of_it_shows() {
        let models = models();
        // Mostly solid, so that many cells are hidden.
        for states in [&[1, 1, 1, 1, 1, 1, 0, 2][..], &[3, 3, 3, 3, 3, 1, 1, 0, 4]] {
            let world = jumble(states);
            for fancy in [true, false] {
                let mut around = Surroundings::default();
                let columns = columns_around(&world, POS);
                around.load_blocks(&columns, section_index(&world), &models, fancy);
                let scan = around.scan();
                let mut hidden = 0;
                for cell in 0..CELLS {
                    let (x, row) = (cell % SECTION_SIZE, cell / SECTION_SIZE);
                    let i = pad_index(x, row / SECTION_SIZE, row % SECTION_SIZE);
                    let state = around.states[i];
                    let solid = |state: u16| state == 1 || (!fancy && state == 2);
                    let shows = match state {
                        0 => false,
                        3 | 4 => FACE_OFFSETS.iter().enumerate().any(|(face, &offset)| {
                            let near = around.states[i.wrapping_add_signed(offset)];
                            near != state && (face == 0 || !solid(near))
                        }),
                        _ => FACE_OFFSETS
                            .iter()
                            .any(|&offset| !solid(around.states[i.wrapping_add_signed(offset)])),
                    };
                    assert_eq!(scan.visible[row] >> x & 1 != 0, shows, "{state} at {cell}");
                    assert_eq!(scan.open[row] >> x & 1 != 0, !solid(state));
                    hidden += usize::from(state != 0 && !shows);
                }
                assert!(hidden > 0);
            }
        }
    }
}
