mod effects;
pub mod firework;
#[cfg(test)]
mod kinds_189;
mod rng;
pub mod spawn;
mod spec;

use mako_physics::{Aabb, collision_boxes};
use mako_render::{ParticleBatch, ParticleInstance};
use mako_world::{BlockState, Column, ColumnPos, SECTIONS_PER_COLUMN, WORLD_HEIGHT, World};

pub use effects::{
    ambient, break_block, critical_wave, death_puff, explosion, hit_block, item_crack, note,
    potion_swirl, rain_splashes, sprint_dust, thrown_impact, water_entry, world_effect,
};
pub use rng::Rng;
pub use spawn::{entity_status, from_packet, make};
pub use spec::{Anim, Behaviour, BlockTexture, Sprite, sheet_uv, sheet_uv_rows};

pub const CAP: usize = 4000;
const MAX_PER_PACKET: i32 = 1000;
const NEAR_SQUARED: f64 = 256.0;
const FOOTPRINT_UV: [f32; 4] = [0.0, 1.0, 1.0, 0.0];
const FAR_SQUARED: f64 = 65536.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    /// A particle this one wants made at the end of its tick (see `ParticleSystem::take_requests`).
    pub spawn: Option<SpawnRequest>,
    pub pos: [f64; 3],
    pub prev: [f64; 3],
    pub vel: [f64; 3],
    pub bb: Aabb,
    pub age: i32,
    pub max_age: i32,
    pub scale: f32,
    pub colour: [f32; 3],
    pub alpha: f32,
    pub gravity: f32,
    pub sprite: Sprite,
    pub behaviour: Behaviour,
    pub on_ground: bool,
    pub collides: bool,
    pub full_bright: bool,
    pub growth: Growth,
    /// It lights up over its life, from the light around it to full brightness.
    pub kindles: bool,
    pub light: [u8; 2],
    pub light_cell: [i32; 3],
    /// How far the square is turned about the line of sight, radians, and a tick ago.
    pub roll: f32,
    pub prev_roll: f32,
}

/// What part of its size a 1.21.11 particle is drawn with, by the share `f` of its life. Fitted to
/// frames of the real client next to its particle list (`1.21.11-shots-particle-size`,
/// `1.21.11-shots-specks`). 1.8.9 has none of these: its particles are [`Growth::None`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Growth {
    #[default]
    None,
    /// Full size after a 32nd of the life.
    Appear,
    /// From nothing to full size, slower towards the end (portals).
    Swell,
    /// Down to a third (reverse portals).
    Shrink,
    /// Down to a half, slowly first (flames).
    Burn,
    /// Down to nothing, slowly first (lava sparks).
    Dwindle,
    /// As large as a block, whatever size it was born with (block markers).
    Block,
}

impl Growth {
    pub fn at(self, f: f32) -> f32 {
        match self {
            Self::None | Self::Block => 1.0,
            Self::Appear => (f * 32.0).min(1.0),
            Self::Swell => 1.0 - (1.0 - f) * (1.0 - f),
            Self::Shrink => 1.0 - f / 1.5,
            Self::Burn => 1.0 - f * f * 0.5,
            Self::Dwindle => 1.0 - f * f,
        }
    }
}

/// The request kind of the smoke a 1.21.11 lava spark leaves.
pub const LAVA_SMOKE: u8 = 1;
/// The first request kind of the falling drips a hanging drip lets go: `DRIP_FALL + n` is the
/// n-th entry of the owner's list.
pub const DRIP_FALL: u8 = 2;
/// The first request kind of what a falling drip becomes when it lands: `DRIP_LAND + n` is the
/// n-th entry of the owner's list.
pub const DRIP_LAND: u8 = 16;

/// A request for a new particle: `kind` is the owner's own code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnRequest {
    pub kind: u8,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
}

impl Particle {
    pub fn new(pos: [f64; 3], vel: [f64; 3], behaviour: Behaviour) -> Self {
        let half = f64::from(0.2f32) / 2.0;
        let height = f64::from(0.2f32);
        Self {
            spawn: None,
            pos,
            prev: pos,
            vel,
            bb: Aabb::new(
                pos[0] - half,
                pos[1],
                pos[2] - half,
                pos[0] + half,
                pos[1] + height,
                pos[2] + half,
            ),
            age: 0,
            max_age: 0,
            scale: 1.0,
            colour: [1.0; 3],
            alpha: 1.0,
            gravity: 0.0,
            sprite: Sprite::Sheet { cell: [0, 0] },
            behaviour,
            on_ground: false,
            collides: true,
            full_bright: false,
            growth: Growth::None,
            kindles: false,
            light: [15, 0],
            light_cell: [i32::MIN; 3],
            roll: 0.0,
            prev_roll: 0.0,
        }
    }

    pub fn set_index(&mut self, index: i32) {
        self.sprite = Sprite::Sheet {
            cell: [index % 16, index / 16],
        };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Setting {
    #[default]
    All,
    Decreased,
    Minimal,
}

impl Setting {
    pub fn from_option(value: u8) -> Self {
        match value {
            1 => Self::Decreased,
            2 => Self::Minimal,
            _ => Self::All,
        }
    }
}

const HUGE_EXPLOSION_TICKS: i32 = 8;
const HUGE_EXPLOSION_CHILDREN: usize = 6;
const HUGE_EXPLOSION_SPREAD: f64 = 4.0;
const MAX_EMITTERS: usize = 64;
const MAX_PENDING: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Emitter {
    pos: [f64; 3],
    age: i32,
}

pub struct ParticleSystem {
    items: Vec<Particle>,
    cursor: usize,
    pub rng: Rng,
    pub setting: Setting,
    /// How many cells tall the sprite sheet is (16 wide); 16 for the 1.8.9 sheet.
    pub sheet_rows: i32,
    /// The share of a cell that is left out at each of its edges, so that no pixel on the edge of a
    /// particle shows the next cell; 0 for 1.8.9.
    pub sheet_inset: f32,
    /// The first of the eight spark cells on a sheet that does not keep them at 160.
    pub spark_cell: Option<i32>,
    /// Firework sparks ignore the Particles option (1.21.11).
    pub sparks_always: bool,
    /// Ticks since the start, for the picture of the vibrations.
    clock: i32,
    boxes: Vec<Aabb>,
    requests: Vec<SpawnRequest>,
    emitters: Vec<Emitter>,
    spawned: Vec<Particle>,
    pending: Vec<firework::Pending>,
    scratch: Vec<[f64; 3]>,
}

impl ParticleSystem {
    pub fn new(seed: u64) -> Self {
        Self {
            items: Vec::new(),
            cursor: 0,
            rng: Rng::new(seed),
            setting: Setting::All,
            sheet_rows: 16,
            sheet_inset: 0.0,
            spark_cell: None,
            sparks_always: false,
            clock: 0,
            boxes: Vec::with_capacity(16),
            requests: Vec::with_capacity(32),
            emitters: Vec::new(),
            spawned: Vec::with_capacity(64),
            pending: Vec::new(),
            scratch: Vec::with_capacity(400),
        }
    }

    pub fn huge_explosion(&mut self, pos: [f64; 3]) {
        if self.emitters.len() < MAX_EMITTERS {
            self.emitters.push(Emitter { pos, age: 0 });
        }
    }

    pub fn emitter_count(&self) -> usize {
        self.emitters.len()
    }

    fn tick_emitters(&mut self) {
        let mut emitters = std::mem::take(&mut self.emitters);
        for emitter in &mut emitters {
            let scale = f64::from(emitter.age as f32 / HUGE_EXPLOSION_TICKS as f32);
            for _ in 0..HUGE_EXPLOSION_CHILDREN {
                let rng = &mut self.rng;
                let pos = [
                    emitter.pos[0] + (rng.unit() - rng.unit()) * HUGE_EXPLOSION_SPREAD,
                    emitter.pos[1] + (rng.unit() - rng.unit()) * HUGE_EXPLOSION_SPREAD,
                    emitter.pos[2] + (rng.unit() - rng.unit()) * HUGE_EXPLOSION_SPREAD,
                ];
                if self.allowed()
                    && let Some(p) = make(
                        spawn::EXPLOSION_LARGE,
                        pos,
                        [scale, 0.0, 0.0],
                        None,
                        &mut self.rng,
                    )
                {
                    self.push(p);
                }
            }
            emitter.age += 1;
        }
        emitters.retain(|e| e.age < HUGE_EXPLOSION_TICKS);
        self.emitters = emitters;
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn queue_explosion(&mut self, pending: firework::Pending) {
        if self.pending.len() < MAX_PENDING {
            self.pending.push(pending);
        }
    }

    fn tick_pending(&mut self) {
        let mut pending = std::mem::take(&mut self.pending);
        pending.retain_mut(|p| {
            let due = p.tick();
            if due {
                p.fire(self);
            }
            !due
        });
        self.pending = pending;
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.items = Vec::new();
        self.emitters.clear();
        self.cursor = 0;
    }

    pub fn particles(&self) -> &[Particle] {
        &self.items
    }

    pub fn push(&mut self, particle: Particle) {
        if self.items.len() < CAP {
            self.items.push(particle);
        } else {
            self.items[self.cursor] = particle;
            self.cursor = (self.cursor + 1) % CAP;
        }
    }

    pub fn allowed(&mut self) -> bool {
        match self.setting {
            Setting::All => true,
            Setting::Decreased => self.rng.below(3) != 0,
            Setting::Minimal => false,
        }
    }

    pub fn in_range(eye: [f64; 3], at: [f64; 3], long_distance: bool) -> bool {
        let d = [eye[0] - at[0], eye[1] - at[1], eye[2] - at[2]];
        let squared = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
        squared
            <= if long_distance {
                FAR_SQUARED
            } else {
                NEAR_SQUARED
            }
    }

    pub fn clamp_count(count: i32) -> usize {
        count.clamp(0, MAX_PER_PACKET) as usize
    }

    /// Turns the vibrations on their way to an entity to its eyes; `at` finds its feet.
    pub fn aim_signals(&mut self, mut at: impl FnMut(i32) -> Option<[f64; 3]>) {
        for p in &mut self.items {
            if let Behaviour::Signal {
                target,
                entity: Some((entity, eyes)),
                ..
            } = &mut p.behaviour
                && let Some([x, y, z]) = at(*entity)
            {
                *target = [x, y + f64::from(*eyes), z];
            }
        }
    }

    pub fn tick(&mut self, world: &World) {
        self.run(world, None, None);
    }

    /// A tick in a world this crate does not know: `light` and `water` say what is in a cell.
    pub fn tick_with(
        &mut self,
        world: &World,
        light: impl Fn(i32, i32, i32) -> [u8; 2],
        water: impl Fn(i32, i32, i32) -> bool,
    ) {
        self.run(world, Some(&light), Some(&water));
    }

    fn run(
        &mut self,
        world: &World,
        light: Option<&dyn Fn(i32, i32, i32) -> [u8; 2]>,
        water: Option<&dyn Fn(i32, i32, i32) -> bool>,
    ) {
        profiling::scope!("particles tick");
        self.clock = (self.clock + 1) % spec::SIGNAL_FRAMES;
        self.tick_emitters();
        self.tick_pending();
        let mut i = 0;
        // Neighbouring particles mostly share a block, so the last light answer is kept.
        let mut lit: Option<([i32; 3], [u8; 2])> = None;
        while i < self.items.len() {
            let item = &mut self.items[i];
            let alive = step_in(item, world, water, &mut self.boxes, &mut self.rng);
            if let Some(request) = self.items[i].spawn.take() {
                self.requests.push(request);
            }
            if alive {
                let p = &self.items[i];
                if firework::trails(p) {
                    self.spawned.push(firework::trail_spark(p, &mut self.rng));
                }
                if let Some(light) = light {
                    let p = &mut self.items[i];
                    let cell = p.pos.map(|v| v.floor() as i32);
                    p.light = match lit {
                        Some((last, value)) if last == cell => value,
                        _ => light(cell[0], cell[1], cell[2]),
                    };
                    lit = Some((cell, p.light));
                }
                i += 1;
            } else {
                self.items.swap_remove(i);
                if self.cursor >= self.items.len() {
                    self.cursor = 0;
                }
            }
        }
        while let Some(p) = self.spawned.pop() {
            self.push(p);
        }
    }

    /// The particles that other particles asked for during the last tick (a hanging drip that
    /// lets go, a lava spark that smokes); the owner makes them and pushes them.
    pub fn take_requests(&mut self, out: &mut Vec<SpawnRequest>) {
        out.append(&mut self.requests);
    }

    pub fn fill(&self, batch: &mut ParticleBatch, partial: f64) {
        profiling::scope!("particles fill");
        batch.clear();
        let t = partial.clamp(0.0, 1.0);
        // Relative to the batch's origin in f64, so particles keep their
        // precision far from 0,0.
        let origin = batch.origin.as_dvec3().to_array();
        for p in &self.items {
            if firework::twinkling_off(p) {
                continue;
            }
            let position: [f32; 3] = std::array::from_fn(|i| {
                (p.prev[i] + (p.pos[i] - p.prev[i]) * t - origin[i]) as f32
            });
            // The sparks of 1.21.11 rockets glow in the dark.
            let spark = self.spark_cell.is_some() && matches!(p.behaviour, Behaviour::Burst { .. });
            let mut light = if p.full_bright || spark {
                ParticleInstance::FULL_BRIGHT
            } else {
                ParticleInstance::lit(p.light[0], p.light[1])
            };
            let mut half_size = 0.1 * p.scale;
            if p.growth != Growth::None || p.kindles {
                let share = (p.age as f32 + t as f32) / p.max_age.max(1) as f32;
                let share = share.clamp(0.0, 1.0);
                half_size *= p.growth.at(share);
                if p.growth == Growth::Block {
                    half_size = 0.5;
                }
                if p.kindles {
                    light[1] = light[1].saturating_add((share * 255.0) as u8);
                }
            }
            if let Behaviour::Signal { target, .. } = p.behaviour {
                let way: [f32; 3] =
                    std::array::from_fn(|i| (target[i] - origin[i]) as f32 - position[i]);
                let roll = p.prev_roll + (p.roll - p.prev_roll) * t as f32;
                light = ParticleInstance::along(way, roll);
            }
            let mut alpha = p.alpha;
            let (uv, layer) = match p.sprite {
                Sprite::Sheet { mut cell } => {
                    if let Some(first) = self.spark_cell
                        && matches!(p.behaviour, Behaviour::Burst { .. })
                    {
                        let index = first + cell[1] * 16 + cell[0] - 160;
                        cell = [index % 16, index / 16];
                    }
                    if let Behaviour::Signal { cell: first, .. } = p.behaviour {
                        let index = first + self.clock;
                        cell = [index % 16, index / 16];
                    }
                    let [u0, v0, u1, v1] = sheet_uv_rows(cell, self.sheet_rows);
                    let [u, v] = [u1 - u0, v1 - v0].map(|side| side * self.sheet_inset);
                    ([u0 + u, v0 + v, u1 - u, v1 - v], &mut batch.sheet)
                }
                Sprite::Block { rect, .. } => (rect, &mut batch.blocks),
                Sprite::Item { rect } => (rect, &mut batch.items),
                Sprite::Footprint => {
                    light = ParticleInstance::flat(light);
                    alpha = footprint_alpha(p, t);
                    (FOOTPRINT_UV, &mut batch.footprints)
                }
            };
            let roll = p.prev_roll + (p.roll - p.prev_roll) * t as f32;
            if roll != 0.0 && light[3] == 0 {
                light = ParticleInstance::turned(light, roll);
            }
            layer.push(ParticleInstance {
                position,
                half_size,
                uv,
                color: [
                    (p.colour[0].clamp(0.0, 1.0) * 255.0) as u8,
                    (p.colour[1].clamp(0.0, 1.0) * 255.0) as u8,
                    (p.colour[2].clamp(0.0, 1.0) * 255.0) as u8,
                    (alpha.clamp(0.0, 1.0) * 255.0) as u8,
                ],
                light,
            });
        }
    }
}

fn footprint_alpha(p: &Particle, partial: f64) -> f32 {
    let Behaviour::Fixed { frame, frames } = p.behaviour else {
        return p.alpha;
    };
    let f = (frame as f32 + partial as f32) / frames.max(1) as f32;
    let f = f * f;
    (2.0 - f * 2.0).min(1.0) * 0.2
}

pub fn step(p: &mut Particle, world: &World, boxes: &mut Vec<Aabb>, rng: &mut Rng) -> bool {
    step_in(p, world, None, boxes, rng)
}

fn step_in(
    p: &mut Particle,
    world: &World,
    water: Option<&dyn Fn(i32, i32, i32) -> bool>,
    boxes: &mut Vec<Aabb>,
    rng: &mut Rng,
) -> bool {
    p.prev = p.pos;
    let alive = spec::tick(p, world, water, boxes, rng);
    if alive {
        refresh_light(p, world);
    }
    alive
}

fn refresh_light(p: &mut Particle, world: &World) {
    if p.full_bright {
        return;
    }
    let cell = [
        p.pos[0].floor() as i32,
        p.pos[1].floor() as i32,
        p.pos[2].floor() as i32,
    ];
    if cell != p.light_cell {
        p.light_cell = cell;
        let (sky, block) = world.entity_light(cell[0], cell[1], cell[2]);
        p.light = [sky, block];
    }
}

fn column_block(column: Option<&Column>, bx: i32, by: i32, bz: i32) -> BlockState {
    if !(0..WORLD_HEIGHT).contains(&by) {
        return BlockState::AIR;
    }
    let Some(column) = column else {
        return BlockState::AIR;
    };
    let sy = (by >> 4) as usize;
    if sy >= SECTIONS_PER_COLUMN {
        return BlockState::AIR;
    }
    let Some(section) = &column.sections[sy] else {
        return BlockState::AIR;
    };
    if section.is_empty() {
        return BlockState::AIR;
    }
    section.get((bx & 15) as usize, (by & 15) as usize, (bz & 15) as usize)
}

fn move_by(p: &mut Particle, world: &World, boxes: &mut Vec<Aabb>) {
    let [ox, oy, oz] = p.vel;
    let (mut dx, mut dy, mut dz) = (ox, oy, oz);
    let mut bb = p.bb;
    if p.collides {
        let sweep = bb.add_coord(dx, dy, dz);
        if !sweep.is_searchable() || p.vel.iter().any(|v| v.is_nan()) {
            p.vel = [0.0; 3];
            return;
        }
        boxes.clear();
        let (x0, x1) = (
            sweep.min_x.floor() as i32,
            (sweep.max_x + 1.0).floor() as i32,
        );
        let (y0, y1) = (
            (sweep.min_y.floor() as i32 - 1).max(0),
            ((sweep.max_y + 1.0).floor() as i32).min(WORLD_HEIGHT),
        );
        let (z0, z1) = (
            sweep.min_z.floor() as i32,
            (sweep.max_z + 1.0).floor() as i32,
        );
        let mut cached_pos = ColumnPos {
            x: i32::MIN,
            z: i32::MIN,
        };
        let mut cached_col = None;
        for bx in x0..x1 {
            let cx = bx >> 4;
            for bz in z0..z1 {
                let cz = bz >> 4;
                if cx != cached_pos.x || cz != cached_pos.z {
                    cached_pos = ColumnPos { x: cx, z: cz };
                    cached_col = world.column(cached_pos);
                }
                let Some(col) = cached_col else {
                    continue;
                };
                for by in y0..y1 {
                    let state = column_block(Some(col), bx, by, bz);
                    if !state.is_air() {
                        collision_boxes(world, bx, by, bz, state, &sweep, boxes);
                    }
                }
            }
        }
        for b in boxes.iter() {
            dy = b.calculate_y_offset(&bb, dy);
        }
        bb = bb.offset(0.0, dy, 0.0);
        for b in boxes.iter() {
            dx = b.calculate_x_offset(&bb, dx);
        }
        bb = bb.offset(dx, 0.0, 0.0);
        for b in boxes.iter() {
            dz = b.calculate_z_offset(&bb, dz);
        }
        bb = bb.offset(0.0, 0.0, dz);
    } else {
        bb = bb.offset(dx, dy, dz);
    }
    p.bb = bb;
    p.pos = [
        (bb.min_x + bb.max_x) / 2.0,
        bb.min_y,
        (bb.min_z + bb.max_z) / 2.0,
    ];
    p.on_ground = oy != dy && oy < 0.0;
    if ox != dx {
        p.vel[0] = 0.0;
    }
    if oy != dy {
        p.vel[1] = 0.0;
    }
    if oz != dz {
        p.vel[2] = 0.0;
    }
}

#[cfg(test)]
mod fill_tests {
    use super::*;

    #[test]
    fn footprints_go_flat_into_their_own_layer_and_fade_out() {
        let mut system = ParticleSystem::new(1);
        let mut rng = Rng::new(1);
        let p = make(spawn::FOOTSTEP, [0.0; 3], [0.0; 3], None, &mut rng).unwrap();
        system.push(p);
        let mut batch = ParticleBatch::default();
        system.fill(&mut batch, 0.0);
        assert_eq!(batch.footprints.len(), 1);
        let step = batch.footprints[0];
        assert_eq!(step.light[3], 255);
        assert!((step.half_size - 0.125).abs() < 1e-6);
        assert_eq!(step.color[3], (0.2f32 * 255.0) as u8);
        let mut old = p;
        old.behaviour = Behaviour::Fixed {
            frame: 190,
            frames: 200,
        };
        assert!(footprint_alpha(&old, 0.0) < 0.2 * 0.2);
    }

    /// `1.21.11-vibration/03_targets`, run 52142083810: to an entity the client never knew it is
    /// gone at its first tick; one that dies on the way does not stop it.
    #[test]
    fn a_vibration_needs_a_target_only_at_its_start() {
        let mut rng = Rng::new(1);
        let mut p = make(spawn::HEART, [0.0; 3], [0.0; 3], None, &mut rng).unwrap();
        p.max_age = 40;
        p.behaviour = Behaviour::Signal {
            target: [f64::NAN; 3],
            entity: Some((7, 1.0)),
            cell: 386,
        };
        let world = World::default();
        let mut unknown = ParticleSystem::new(1);
        unknown.push(p);
        unknown.aim_signals(|_| None);
        unknown.tick(&world);
        assert!(unknown.is_empty());
        let mut killed = ParticleSystem::new(1);
        killed.push(p);
        for tick in 0..39 {
            killed.aim_signals(|_| (tick < 12).then_some([-6.0, -1.0, 0.0]));
            killed.tick(&world);
        }
        assert!((killed.items[0].pos[0] + 6.0).abs() < 1e-9);
    }

    #[test]
    fn the_edges_of_a_sprite_stay_inside_its_cell_where_that_is_asked_for() {
        let mut system = ParticleSystem::new(1);
        let mut rng = Rng::new(1);
        system.push(make(spawn::HEART, [0.0; 3], [0.0; 3], None, &mut rng).unwrap());
        let uv = |system: &ParticleSystem| {
            let mut batch = ParticleBatch::default();
            system.fill(&mut batch, 1.0);
            batch.sheet[0].uv
        };
        let cell = uv(&system);
        assert_eq!([cell[2] - cell[0], cell[3] - cell[1]], [1.0 / 16.0; 2]);
        system.sheet_inset = 0.25;
        let inner = uv(&system);
        assert_eq!([inner[2] - inner[0], inner[3] - inner[1]], [1.0 / 32.0; 2]);
        assert_eq!([inner[0] - cell[0], inner[1] - cell[1]], [1.0 / 64.0; 2]);
    }

    #[test]
    fn a_vibration_lies_along_its_way_and_turns_to_a_moving_target() {
        let mut system = ParticleSystem::new(1);
        let mut rng = Rng::new(1);
        let mut p = make(spawn::HEART, [0.0; 3], [0.0; 3], None, &mut rng).unwrap();
        p.max_age = 40;
        p.behaviour = Behaviour::Signal {
            target: [0.0; 3],
            entity: Some((7, 1.5)),
            cell: 386,
        };
        system.push(p);
        let batch_of = |system: &ParticleSystem| {
            let mut batch = ParticleBatch::default();
            system.fill(&mut batch, 1.0);
            batch.sheet[0]
        };
        let world = World::default();
        system.aim_signals(|id| (id == 7).then_some([0.0, 0.0, 10.0]));
        system.tick(&world);
        let ahead = batch_of(&system);
        assert!((129..255).contains(&ahead.light[2]));
        assert_eq!(ahead.light[0], 0);
        assert!(ahead.light[1] > 127);
        system.aim_signals(|_| Some([10.0, -1.5, 0.0]));
        system.tick(&world);
        let aside = batch_of(&system);
        assert!((62..=65).contains(&aside.light[0]), "{:?}", aside.light);
        assert_ne!(ahead.uv, aside.uv);
    }
}

#[cfg(test)]
mod growth_tests {
    use super::*;

    /// The share of its size a particle of the real client was drawn with, by tenths or fifths of its
    /// life (`1.21.11-shots-particle-size`, runs 52199692134 and 52201015313; portals
    /// `1.21.11-shots-specks`, run 52197993384).
    #[test]
    fn particles_grow_and_shrink_like_in_the_real_client() {
        let seen: [(Growth, &[(f32, f32)]); 5] = [
            (
                Growth::Burn,
                &[
                    (0.05, 1.0),
                    (0.25, 0.97),
                    (0.45, 0.9),
                    (0.65, 0.8),
                    (0.75, 0.72),
                    (0.95, 0.54),
                ],
            ),
            (
                Growth::Swell,
                &[
                    (0.05, 0.18),
                    (0.25, 0.46),
                    (0.45, 0.72),
                    (0.65, 0.88),
                    (0.95, 0.99),
                ],
            ),
            (
                Growth::Shrink,
                &[(0.1, 0.94), (0.5, 0.66), (0.7, 0.56), (0.9, 0.41)],
            ),
            (
                Growth::Dwindle,
                &[(0.03, 1.0), (0.64, 0.57), (0.75, 0.42), (0.94, 0.15)],
            ),
            // Picture and list are a part of a tick apart, which matters in the first ticks.
            (
                Growth::Appear,
                &[(0.009, 0.3), (0.021, 0.73), (0.036, 1.03), (0.5, 1.0)],
            ),
        ];
        for (growth, points) in seen {
            for &(f, size) in points {
                let ours = growth.at(f);
                assert!(
                    (ours - size).abs() < 0.09,
                    "{growth:?} at {f}: {ours} {size}"
                );
            }
        }
        assert_eq!(Growth::None.at(0.3), 1.0);
    }

    /// Not a test: prints how long a frame of 4,000 particles takes, without and with a course.
    #[test]
    #[ignore = "a measurement, run with --release --ignored --nocapture"]
    fn time_a_frame_of_4000_particles() {
        for (growth, kindles) in [(Growth::None, false), (Growth::Burn, true)] {
            let mut system = ParticleSystem::new(1);
            for i in 0..4000 {
                let mut p = Particle::new([f64::from(i), 0.0, 0.0], [0.0; 3], Behaviour::Falling);
                (p.age, p.max_age, p.growth, p.kindles) = (i % 40, 40, growth, kindles);
                system.push(p);
            }
            let mut batch = ParticleBatch::default();
            let mut best = std::time::Duration::MAX;
            for frame in 0..2000 {
                let start = std::time::Instant::now();
                system.fill(&mut batch, f64::from(frame % 10) / 10.0);
                best = best.min(start.elapsed());
            }
            println!("{growth:?}: {best:?} a frame, {}", batch.len());
        }
    }

    #[test]
    fn a_flame_lights_up_and_shrinks_and_an_old_particle_does_not() {
        let mut system = ParticleSystem::new(1);
        let mut flame = Particle::new([0.0; 3], [0.0; 3], Behaviour::Falling);
        (flame.max_age, flame.age, flame.scale) = (10, 5, 1.0);
        flame.light = [0, 2];
        let old = flame;
        flame.growth = Growth::Burn;
        flame.kindles = true;
        system.push(flame);
        system.push(old);
        let mut batch = ParticleBatch::default();
        system.fill(&mut batch, 0.0);
        let [flame, old] = [batch.sheet[0], batch.sheet[1]];
        assert_eq!((old.half_size, old.light), (0.1, [0, 34, 0, 0]));
        assert!((flame.half_size - 0.0875).abs() < 1e-6);
        assert_eq!(flame.light, [0, 34 + 127, 0, 0]);
    }
}
