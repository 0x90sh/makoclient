//! Particles that blocks make by themselves: bubble columns, firefly bushes, campfires, torches,
//! candles, nether portals and spore blossoms. A list of the
//! emitting blocks near the player is kept by scanning two sections a tick round and round (no
//! allocation once the list has grown), and each emitter rolls its own chance every tick.
//!
//! Rates and places come from the real client's recording (`1.21.11-particles-world/28`,
//! `1.21.11-particles-ambient`): a bubble column block spawns bubble column up about 0.05 a
//! tick, as a pair (one at the block's middle and its y, one within 0.5 sideways and 0 to 1
//! above); over magma it spawns current down at x + 0.5, y + 0.8, z about 0.035 a tick; a firefly
//! bush spawns 0.053 fireflies a tick at night within 5 blocks sideways and 0 to 5 above it.

use mako_protocol::v774::metadata::ParticleData;
use mako_world_v774::World;
use mako_world_v774::registry::BlockRegistry;

use crate::v774_effects::Effects;

const NONE: u8 = 0;
const UP: u8 = 1;
const DOWN: u8 = 2;
const BUSH: u8 = 3;
const CAMPFIRE: u8 = 4;
const TORCH: u8 = 5;
const SOUL_TORCH: u8 = 6;
const CANDLE: u8 = 7;
const PORTAL_X: u8 = 8;
const PORTAL_Z: u8 = 9;
const BLOSSOM: u8 = 10;
const CHERRY: u8 = 11;
const PALE_OAK: u8 = 12;
const OAK: u8 = 13;
const END_ROD: u8 = 14;
const LAVA: u8 = 15;
/// Wall torches by the way they face (north, south, west, east).
const WALL_N: u8 = 16;
const WALL_S: u8 = 17;
const WALL_W: u8 = 18;
const WALL_E: u8 = 19;
const REDSTONE: u8 = 20;
/// The tip of a stalactite.
const TIP: u8 = 21;
const ID_DUST: i32 = 14;
const ID_DRIP_WATER: i32 = 95;
const ID_DRIP_LAVA: i32 = 93;
const WATER: u8 = 1;
const LAVA_SOURCE: u8 = 2;

const ID_BUBBLE_UP: i32 = 72;
const ID_CURRENT_DOWN: i32 = 71;
const ID_FIREFLY: i32 = 114;
const ID_FLAME: i32 = 32;
const ID_SMOKE: i32 = 60;
const ID_SOUL_FIRE_FLAME: i32 = 40;
const ID_COSY_SMOKE: i32 = 75;
const ID_PORTAL: i32 = 58;
const ID_LAVA: i32 = 54;
const ID_END_ROD: i32 = 20;
const ID_LARGE_SMOKE: i32 = 53;
const ID_CHERRY: i32 = 34;
const ID_PALE_OAK: i32 = 35;
const ID_TINTED: i32 = 36;
/// The foliage colour the real client showed on falling oak leaves.
const FOLIAGE: i32 = 0x70A64D;
const ID_FALLING_SPORE: i32 = 81;
const ID_SPORE_AIR: i32 = 85;

const UP_RATE: f64 = 0.05;
const DOWN_RATE: f64 = 0.035;
const BUSH_RATE: f64 = 0.053;
const CAMPFIRE_RATE: f64 = 0.31;
/// A torch's flame and smoke a tick close by; it falls off with the distance (`falloff`).
const TORCH_RATE: f64 = 0.15;
const REDSTONE_RATE: f64 = 0.22;
const TIP_RATE: f64 = 0.0021;
const PORTAL_RATE: f64 = 0.152;
/// Sections scanned a tick, and the reach of the scan in sections sideways and up and down.
const PER_TICK: usize = 2;
const REACH: i32 = 3;
const REACH_Y: i32 = 2;
const SIDE: i32 = 2 * REACH + 1;
const HIGH: i32 = 2 * REACH_Y + 1;
const CYCLE: usize = (SIDE * SIDE * HIGH) as usize;
/// Emitters farther than this from the player stay quiet.
const RANGE_SQUARED: f64 = 32.0 * 32.0;

#[derive(Default)]
pub struct Ambient {
    classes: Vec<u8>,
    fluids: Vec<u8>,
    ready: bool,
    list: Vec<([i32; 3], u8)>,
    cursor: usize,
}

impl Ambient {
    pub fn clear(&mut self) {
        self.list.clear();
        self.cursor = 0;
    }

    fn classify(&mut self, registry: &BlockRegistry) {
        self.ready = true;
        self.fluids = (0..registry.state_count())
            .map(|id| match registry.short_name(id as u32) {
                Some("water") if registry.property(id as u32, "level") == Some("0") => WATER,
                Some("lava") if registry.property(id as u32, "level") == Some("0") => LAVA_SOURCE,
                _ => NONE,
            })
            .collect();
        self.classes = (0..registry.state_count())
            .map(|id| {
                let id = id as u32;
                match registry.short_name(id) {
                    Some("bubble_column") => {
                        if registry.property(id, "drag") == Some("true") {
                            DOWN
                        } else {
                            UP
                        }
                    }
                    Some("firefly_bush") => BUSH,
                    Some("campfire" | "soul_campfire")
                        if registry.property(id, "lit") == Some("true") =>
                    {
                        CAMPFIRE
                    }
                    Some("torch") => TORCH,
                    Some("wall_torch") => match registry.property(id, "facing") {
                        Some("north") => WALL_N,
                        Some("south") => WALL_S,
                        Some("west") => WALL_W,
                        Some("east") => WALL_E,
                        _ => NONE,
                    },
                    Some("redstone_torch") if registry.property(id, "lit") == Some("true") => {
                        REDSTONE
                    }
                    Some("pointed_dripstone")
                        if registry.property(id, "vertical_direction") == Some("down")
                            && registry.property(id, "thickness") == Some("tip") =>
                    {
                        TIP
                    }
                    Some("soul_torch") => SOUL_TORCH,
                    Some(name)
                        if (name == "candle" || name.ends_with("_candle"))
                            && registry.property(id, "lit") == Some("true") =>
                    {
                        CANDLE
                    }
                    Some("nether_portal") => {
                        if registry.property(id, "axis") == Some("z") {
                            PORTAL_Z
                        } else {
                            PORTAL_X
                        }
                    }
                    Some("spore_blossom") => BLOSSOM,
                    Some("cherry_leaves") => CHERRY,
                    Some("pale_oak_leaves") => PALE_OAK,
                    Some("oak_leaves") => OAK,
                    Some("end_rod") => END_ROD,
                    Some("lava") if registry.property(id, "level") == Some("0") => LAVA,
                    _ => NONE,
                }
            })
            .collect();
    }

    fn fluid(&self, state: u32) -> u8 {
        self.fluids.get(state as usize).copied().unwrap_or(NONE)
    }

    fn air(&self, state: u32) -> bool {
        state == 0
    }

    fn class(&self, state: u32) -> u8 {
        self.classes.get(state as usize).copied().unwrap_or(NONE)
    }

    fn scan(&mut self, world: &World, centre: [i32; 3]) {
        let n = self.cursor as i32;
        self.cursor = (self.cursor + 1) % CYCLE;
        let (sx, sz, sy) = (
            centre[0] + n % SIDE - REACH,
            centre[2] + (n / SIDE) % SIDE - REACH,
            centre[1] + n / (SIDE * SIDE) - REACH_Y,
        );
        self.list
            .retain(|(at, _)| !(at[0] >> 4 == sx && at[1] >> 4 == sy && at[2] >> 4 == sz));
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..16 {
                    let at = [sx * 16 + x, sy * 16 + y, sz * 16 + z];
                    if let Some(state) = world.block(at[0], at[1], at[2]) {
                        let class = self.class(state);
                        if class != NONE {
                            self.list.push((at, class));
                        }
                    }
                }
            }
        }
    }

    /// One game tick: scans, then lets every emitter near `eye` roll. `night` is the time of day
    /// after 13000 and before 23000.
    pub fn tick(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        effects: &mut Effects,
        eye: [f64; 3],
        night: bool,
    ) {
        if !self.ready {
            self.classify(registry);
        }
        let centre = [
            (eye[0].floor() as i32) >> 4,
            (eye[1].floor() as i32) >> 4,
            (eye[2].floor() as i32) >> 4,
        ];
        for _ in 0..PER_TICK {
            self.scan(world, centre);
        }
        self.emit(world, effects, eye, night);
    }

    /// Lets every listed emitter near `eye` roll once.
    fn emit(&mut self, world: &World, effects: &mut Effects, eye: [f64; 3], night: bool) {
        let mut i = 0;
        while i < self.list.len() {
            let (at, class) = self.list[i];
            let still = world
                .block(at[0], at[1], at[2])
                .is_some_and(|state| self.class(state) == class);
            if !still {
                self.list.swap_remove(i);
                continue;
            }
            i += 1;
            let d = [
                f64::from(at[0]) + 0.5 - eye[0],
                f64::from(at[1]) + 0.5 - eye[1],
                f64::from(at[2]) + 0.5 - eye[2],
            ];
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > RANGE_SQUARED {
                continue;
            }
            let [x, y, z] = at.map(f64::from);
            match class {
                UP if effects.roll(UP_RATE) => {
                    effects.spawn_id(ID_BUBBLE_UP, [x + 0.5, y, z + 0.5], [0.0; 3]);
                    let (a, b, c) = (effects.signed(), effects.unit(), effects.signed());
                    effects.spawn_id(
                        ID_BUBBLE_UP,
                        [x + 0.5 + a * 0.5, y + b, z + 0.5 + c * 0.5],
                        [0.0; 3],
                    );
                }
                DOWN if effects.roll(DOWN_RATE) => {
                    effects.spawn_id(ID_CURRENT_DOWN, [x + 0.5, y + 0.8, z], [0.0; 3]);
                }
                BUSH if night && effects.roll(BUSH_RATE) => {
                    let (a, b, c) = (effects.signed(), effects.unit(), effects.signed());
                    effects.spawn_id(
                        ID_FIREFLY,
                        [x + 0.5 + a * 5.0, y + b * 5.0, z + 0.5 + c * 5.0],
                        [0.0; 3],
                    );
                }
                CAMPFIRE => {
                    if effects.roll(CAMPFIRE_RATE) {
                        let (a, b, c) = (effects.signed(), effects.unit(), effects.signed());
                        effects.spawn_id(
                            ID_COSY_SMOKE,
                            [x + 0.5 + a * 0.33, y + 0.07 + b * 0.4, z + 0.5 + c * 0.33],
                            [0.0, 0.07, 0.0],
                        );
                    }
                    if effects.roll(0.008) {
                        effects.spawn_id(ID_LAVA, [x + 0.5, y + 0.5, z + 0.5], [0.0; 3]);
                    }
                }
                TORCH | SOUL_TORCH | WALL_N | WALL_S | WALL_W | WALL_E => {
                    let rate = TORCH_RATE * falloff(d[0], d[1], d[2]);
                    let flame = if class == SOUL_TORCH {
                        ID_SOUL_FIRE_FLAME
                    } else {
                        ID_FLAME
                    };
                    // A wall torch burns 0.27 toward its wall and a little higher.
                    let (dx, dy, dz) = match class {
                        WALL_N => (0.0, 0.92, 0.27),
                        WALL_S => (0.0, 0.92, -0.27),
                        WALL_W => (0.27, 0.92, 0.0),
                        WALL_E => (-0.27, 0.92, 0.0),
                        _ => (0.0, 0.7, 0.0),
                    };
                    let pos = [x + 0.5 + dx, y + dy, z + 0.5 + dz];
                    if effects.roll(rate) {
                        effects.spawn_id(flame, pos, [0.0; 3]);
                    }
                    if effects.roll(rate) {
                        effects.spawn_id(ID_SMOKE, pos, [0.0; 3]);
                    }
                }
                REDSTONE => {
                    if effects.roll(REDSTONE_RATE * falloff(d[0], d[1], d[2])) {
                        let (a, b, c) = (effects.signed(), effects.unit(), effects.signed());
                        effects.spawn_id_with(
                            ID_DUST,
                            [x + 0.5 + a * 0.1, y + 0.6 + b * 0.36, z + 0.5 + c * 0.1],
                            [0.0; 3],
                            &ParticleData::Dust {
                                color: 0xFF0000,
                                scale: 1.0,
                            },
                        );
                    }
                }
                TIP => {
                    // The stalactite drips when a source of water or lava sits above the block
                    // it hangs from (the drip's place on the tip is the same every time).
                    let mut top = at[1] + 1;
                    let mut guard = 0;
                    while guard < 8
                        && world
                            .block(at[0], top, at[2])
                            .is_some_and(|state| self.class(state) == TIP)
                    {
                        top += 1;
                        guard += 1;
                    }
                    let fluid = world
                        .block(at[0], top + 1, at[2])
                        .map_or(NONE, |state| self.fluid(state));
                    if fluid != NONE && effects.roll(TIP_RATE) {
                        let hx = hash01(at[0], at[1], at[2]);
                        let hz = hash01(at[2], at[1], at[0]);
                        let id = if fluid == WATER {
                            ID_DRIP_WATER
                        } else {
                            ID_DRIP_LAVA
                        };
                        effects.spawn_id(
                            id,
                            [x + 0.38 + 0.24 * hx, y + 0.25, z + 0.38 + 0.24 * hz],
                            [0.0; 3],
                        );
                    }
                }
                CANDLE => {
                    if effects.roll(0.04) {
                        effects.spawn_id(ID_FLAME, [x + 0.5, y + 0.5, z + 0.5], [0.0; 3]);
                    }
                    if effects.roll(0.008) {
                        effects.spawn_id(ID_SMOKE, [x + 0.5, y + 0.5, z + 0.5], [0.0; 3]);
                    }
                }
                PORTAL_X | PORTAL_Z => {
                    if effects.roll(PORTAL_RATE) {
                        let (a, b, c) = (effects.unit(), effects.unit(), effects.unit());
                        let (u, v, w) = (effects.signed(), effects.signed(), effects.signed());
                        // Along the thin side the particle starts within 0.25 of the middle and
                        // flies fast, along the wide side it starts anywhere in the block.
                        let thin = 0.25 + a * 0.5;
                        let (pos, vel) = if class == PORTAL_X {
                            ([x + thin, y + b, z + c], [u * 2.0, v * 0.25, w * 0.25])
                        } else {
                            ([x + c, y + b, z + thin], [w * 0.25, v * 0.25, u * 2.0])
                        };
                        effects.spawn_id(ID_PORTAL, pos, vel);
                    }
                }
                CHERRY | PALE_OAK | OAK => {
                    let rate = match class {
                        CHERRY => 0.002,
                        PALE_OAK => 0.0005,
                        _ => 0.00017,
                    };
                    let below_is_air = world
                        .block(at[0], at[1] - 1, at[2])
                        .is_some_and(|state| self.air(state));
                    if below_is_air && effects.roll(rate) {
                        let (a, b) = (effects.unit(), effects.unit());
                        let pos = [x + a, y - 0.05, z + b];
                        match class {
                            CHERRY => effects.spawn_id(ID_CHERRY, pos, [0.0; 3]),
                            PALE_OAK => effects.spawn_id(ID_PALE_OAK, pos, [0.0; 3]),
                            _ => effects.spawn_id_with(
                                ID_TINTED,
                                pos,
                                [0.0; 3],
                                &ParticleData::Color(FOLIAGE),
                            ),
                        }
                    }
                }
                END_ROD => {
                    if effects.roll(0.0013) {
                        let (a, b, c) = (effects.signed(), effects.unit(), effects.signed());
                        effects.spawn_id(
                            ID_END_ROD,
                            [x + 0.5 + a * 0.03, y + 0.27 + b * 0.44, z + 0.5 + c * 0.03],
                            [0.0; 3],
                        );
                    }
                }
                LAVA => {
                    let open = world
                        .block(at[0], at[1] + 1, at[2])
                        .is_some_and(|state| self.air(state));
                    if open && effects.roll(0.0063) {
                        let (a, b) = (effects.unit(), effects.unit());
                        effects.spawn_id(ID_LARGE_SMOKE, [x + a, y + 1.2, z + b], [0.0; 3]);
                    }
                }
                BLOSSOM => {
                    if effects.roll(0.008) {
                        let (a, b) = (effects.unit(), effects.unit());
                        effects.spawn_id(
                            ID_FALLING_SPORE,
                            [x + 0.07 + a * 0.9, y + 0.7, z + 0.07 + b * 0.9],
                            [0.0; 3],
                        );
                    }
                    if effects.roll(0.094) {
                        let (a, b, c) = (effects.signed(), effects.unit(), effects.signed());
                        effects.spawn_id(
                            ID_SPORE_AIR,
                            [x + 0.5 + a * 10.0, y - 9.0 + b * 9.8, z + 0.5 + c * 10.0],
                            [0.0; 3],
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

/// How much of a torch's rate is left at distance `d` from the player: 0.15 e^(-d / 9) falling
/// to nothing between 18 and 24 blocks (fitted to eight real torches 3 to 25 blocks away,
/// `1.21.11-particles-rare`: 0.126, 0.080, 0.061, 0.042, 0.032, 0.019, 0.0024, 0.0036 a tick).
fn falloff(dx: f64, dy: f64, dz: f64) -> f64 {
    let d = (dx * dx + dy * dy + dz * dz).sqrt();
    (-d / 9.0).exp() * ((24.0 - d) / 6.0).clamp(0.0, 1.0)
}

/// A fixed number in 0..1 from a block position.
fn hash01(a: i32, b: i32, c: i32) -> f64 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1)
        ^ (b as u32).wrapping_mul(0x85EB_CA77)
        ^ (c as u32).wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    f64::from(h & 0xFFFF) / 65536.0
}

/// Whether `time` of day (ticks) is night for the firefly bush.
pub fn is_night(time: f64) -> bool {
    let t = time.rem_euclid(24000.0);
    (13000.0..23000.0).contains(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_is_between_13000_and_23000() {
        assert!(!is_night(12999.0));
        assert!(is_night(13000.0));
        assert!(is_night(22999.0));
        assert!(!is_night(23000.0));
        assert!(is_night(24000.0 * 7.0 + 18000.0));
    }

    const REPORT: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:bubble_column": {"states": [
            {"id": 1, "default": true, "properties": {"drag": "true"}},
            {"id": 2, "properties": {"drag": "false"}}]},
        "minecraft:campfire": {"states": [
            {"id": 3, "default": true, "properties": {"lit": "true"}},
            {"id": 4, "properties": {"lit": "false"}}]},
        "minecraft:torch": {"states": [{"id": 5, "default": true}]},
        "minecraft:soul_torch": {"states": [{"id": 6, "default": true}]},
        "minecraft:firefly_bush": {"states": [{"id": 7, "default": true}]},
        "minecraft:nether_portal": {"states": [
            {"id": 8, "default": true, "properties": {"axis": "x"}},
            {"id": 9, "properties": {"axis": "z"}}]},
        "minecraft:candle": {"states": [
            {"id": 10, "default": true, "properties": {"lit": "true"}},
            {"id": 11, "properties": {"lit": "false"}}]},
        "minecraft:spore_blossom": {"states": [{"id": 12, "default": true}]},
        "minecraft:cherry_leaves": {"states": [{"id": 13, "default": true}]},
        "minecraft:end_rod": {"states": [{"id": 14, "default": true}]},
        "minecraft:wall_torch": {"states": [{"id": 15, "default": true, "properties": {"facing": "north"}}]},
        "minecraft:redstone_torch": {"states": [{"id": 16, "default": true, "properties": {"lit": "true"}}]}
    }"#;

    /// Particles a single block of `state` asks for per tick over `ticks` ticks, at night.
    fn rate(state: u32, ticks: u32) -> f64 {
        let registry = BlockRegistry::from_blocks_report(REPORT).unwrap();
        let dimension = mako_world_v774::Dimension::OVERWORLD;
        let mut world = World::new(dimension);
        world.insert_column(
            0,
            0,
            mako_world_v774::Column {
                sections: vec![mako_world_v774::Section::Uniform(0); dimension.sections()],
                biomes: Vec::new(),
                sky_light: Vec::new(),
                block_light: Vec::new(),
                block_entities: Default::default(),
            },
        );
        world.set_block(4, 64, 4, state);
        let mut ambient = Ambient::default();
        let mut effects = Effects::new(11);
        // One full cycle of scans finds the block; after that only the rolls are timed.
        for _ in 0..CYCLE {
            ambient.tick(&world, &registry, &mut effects, [8.0, 64.0, 8.0], true);
        }
        let before = effects.block_spawns();
        for _ in 0..ticks {
            ambient.emit(&world, &mut effects, [8.0, 64.0, 8.0], true);
        }
        (effects.block_spawns() - before) as f64 / f64::from(ticks)
    }

    /// The rates the real client showed for `1.21.11-particles-blocks/30_block_emitters`
    /// (spawns per block per tick, counted from the recorded births).
    #[test]
    fn our_block_rates_match_the_recorded_ones() {
        // (state, recorded particles per tick from one block, tolerance)
        let cases = [
            (1, 0.035, 0.012),
            (2, 2.0 * 0.05, 0.02),
            (3, 0.31 + 0.008, 0.03),
            (5, 2.0 * 0.15 * (-5.66f64 / 9.0).exp(), 0.03),
            (6, 2.0 * 0.15 * (-5.66f64 / 9.0).exp(), 0.03),
            (7, 0.053, 0.012),
            (8, 0.152, 0.02),
            (10, 0.048, 0.012),
            (13, 0.002, 0.001),
            (14, 0.0013, 0.001),
            (15, 2.0 * 0.15 * (-5.66f64 / 9.0).exp(), 0.03),
            (16, 0.22 * (-5.66f64 / 9.0).exp(), 0.03),
        ];
        for (state, want, tolerance) in cases {
            let got = rate(state, 20000);
            assert!(
                (got - want).abs() < tolerance,
                "state {state}: {got} against {want}"
            );
        }
        // A lit-off campfire and a bush by day are quiet.
        assert_eq!(rate(4, 500), 0.0);
    }

    #[test]
    fn the_emitter_types_exist() {
        let mut effects = Effects::new(5);
        for id in [ID_BUBBLE_UP, ID_CURRENT_DOWN, ID_FIREFLY] {
            effects.spawn_id(id, [0.5, 64.0, 0.5], [0.0; 3]);
        }
        assert_eq!(effects.particles().len(), 3);
    }
}
