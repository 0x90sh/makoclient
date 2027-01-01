//! Dropped items and experience orbs between two server updates. The server names their place only
//! every now and then, and the client lets them fly, slide, sink and rest on its own.
//!
//! The numbers were read off the real 1.21.11 client's items and orbs, tick by tick
//! (`scenarios/1.21.11-dropped-items`, difftest `dropped_items_1211`); how a resting item moves and
//! when it rests came from items with a rider (`ride_item*`, `slide_*` in
//! `scenarios/1.21.11-network`).

use crate::aabb::Aabb;
use crate::collision::{BlockKind, CollisionWorld, collide_with};
use crate::math::floor_double;
use crate::projectile::{fluid_around, is_under_water};

const DRAG: f64 = 0.98;
/// Sideways the same number has single precision (`ride_item_moved`: 29 ticks, bit for bit).
const SIDE_DRAG: f32 = 0.98;
/// What flowing water adds, before the step and again after the drag (`drop_stream`: the first tick
/// that ends in it adds it once, the ones after that twice). An orb gets it only before the step
/// (`orbs_flow`).
const FLOW: f64 = 0.014;
/// The block this far below decides the slipperiness, and what slows on it (honey, soul sand) also
/// slows a thing that flies this low over it: soul sand slows at 0.917 blocks over it and not at
/// 1.091, honey at 0.954 and not at 1.103.
const GROUND_BELOW: f64 = 1.0;
/// A move shorter than this (squared) is none: a slide of 0.00035 blocks a tick shows, the
/// next one of 0.0002 does not (`slide_speeds`).
const SHORTEST_MOVE: f64 = 1.0e-7;
/// Slime slows what lands on it slower than this to 0.4 of its speed and a fifth of its fall, as it
/// does with a player: 0.0522 leaves 0.4104 (`drop_slime`, tick 40).
const SLIME_SLOW: f64 = 0.1;
const UNDERFOOT: f64 = 0.2;
/// Water lifts by this each tick (`drop_water`: 0.268093 down, then 0.262241).
const WATER_LIFT: f64 = 5.0e-4;
/// The lift ends at this speed: a bubble column took an item from 0.0593 with the lift and from
/// 0.1174 without, and a rising orb never got past it (`bubbles`, `orbs_water`).
const WATER_RISE: f64 = 0.06;

const ITEM_GRAVITY: f64 = 0.04;
pub const ITEM_SIZE: f32 = 0.25;
/// What water takes of the sideways motion before the step (`drop_water`, `orbs_water_side`).
const WATER_DRAG: f32 = 0.99;
/// The same for lava, where an item that does not burn swims (`lava_side`).
const LAVA_DRAG: f32 = 0.95;
/// An item swims once the water stands this far over its feet.
const SWIM_DEPTH: f64 = 0.1;
/// On the ground an item slower than this sideways (squared) rests: it moves in every fourth tick
/// only. 0.003158 blocks a tick rest, 0.003163 do not (`slide_threshold`).
const RESTS_BELOW: f64 = 1.0e-5;
const REST_TICKS: i64 = 4;

const ORB_GRAVITY: f64 = 0.03;
pub const ORB_SIZE: f32 = 0.5;
/// An orb swims once the water is over this height of it: it did with 0.433 blocks of water over
/// its feet and did not with 0.390.
const ORB_EYE: f64 = 0.425;
/// What is left of an orb's fall when it lands. One that fell slower than its gravity does not
/// bounce (0.0332 did, 0.03 did not).
const ORB_BOUNCE: f64 = -0.4;
/// An orb flies to a player nearer than this: from 5.004 blocks away it gained 0.01403 in a tick,
/// which is `(1 - distance / 8)² / 10` (`orbs_near`, `orbs_walk`).
const ORB_REACH: f64 = 8.0;
const ORB_PULL: f64 = 0.1;
const ORB_STEPS: u32 = 3;
/// More than from one end of the world to the other.
const FARTHEST_STEP: f64 = 1.0e8;

/// What the server last said about a thing that lies or flies around.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LooseState {
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    /// How many times it named the place, and the motion: naming the same again counts too.
    pub places: u32,
    pub motions: u32,
    pub on_ground: bool,
    pub no_gravity: bool,
}

impl LooseState {
    fn is_finite(&self) -> bool {
        self.position
            .iter()
            .chain(&self.velocity)
            .all(|v| v.is_finite())
    }
}

/// What items and orbs share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Body {
    size: f32,
    position: [f64; 3],
    previous: [f64; 3],
    velocity: [f64; 3],
    on_ground: bool,
    /// What the block it is stuck in leaves of the next step.
    stuck: Option<[f64; 3]>,
    seen: LooseState,
}

/// The depth of the water around a box and where it flows.
type Water = Option<(f64, [f64; 3])>;

/// How a step ended.
struct Step {
    /// The vertical speed it began with.
    fell: f64,
    /// What the ground or the air leaves of the sideways motion.
    side: f64,
}

impl Body {
    fn new(size: f32, server: LooseState) -> Self {
        Self {
            size,
            position: server.position,
            previous: server.position,
            velocity: server.velocity,
            on_ground: server.on_ground,
            stuck: None,
            seen: server,
        }
    }

    fn bounds(&self) -> Aabb {
        let [x, y, z] = self.position;
        Aabb::from_feet(x, y, z, self.size, self.size)
    }

    fn sync(&mut self, server: LooseState) {
        if !server.is_finite() {
            return;
        }
        let seen = std::mem::replace(&mut self.seen, server);
        if server.motions != seen.motions {
            self.velocity = server.velocity;
        }
        if server.places != seen.places {
            self.position = server.position;
            self.on_ground = server.on_ground;
        }
    }

    fn sample(&self, t: f32) -> [f64; 3] {
        let t = f64::from(t);
        [0, 1, 2].map(|i| self.previous[i] + (self.position[i] - self.previous[i]) * t)
    }

    /// Whether the chunk it is in is there: without it there is no ground to land on.
    fn is_in(&self, world: &impl CollisionWorld) -> bool {
        let [x, _, z] = self.position.map(floor_double);
        world.is_loaded(x >> 4, z >> 4)
    }

    /// Moves by the velocity as far as the blocks let it, then what they do to it.
    fn step(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) -> Step {
        // A speed no server means is not worth a search through that many blocks.
        let mut step = self.velocity.map(|v| v.clamp(-10.0, 10.0));
        if let Some(share) = self.stuck.take() {
            step = [0, 1, 2].map(|i| step[i] * share[i]);
            self.velocity = [0.0; 3];
        }
        let moved = if step == [0.0; 3] {
            step
        } else {
            collide_with(&self.bounds(), step, world, scratch)
        };
        if moved.iter().map(|m| m * m).sum::<f64>() > SHORTEST_MOVE {
            for (at, by) in self.position.iter_mut().zip(moved) {
                *at += by;
            }
        }
        self.on_ground = step[1] < 0.0 && moved[1] != step[1];
        for axis in [0, 2] {
            if moved[axis] != step[axis] {
                self.velocity[axis] = 0.0;
            }
        }
        if step[1] > 0.0 && moved[1] != step[1] {
            self.velocity[1] = 0.0;
        }
        let fell = self.velocity[1];
        if self.on_ground && fell.abs() < SLIME_SLOW {
            let [x, y, z] = self.position;
            let [x, y, z] = [x, y - UNDERFOOT, z].map(floor_double);
            if world.block_physics(x, y, z).kind == BlockKind::Slime {
                let slowed = 0.4 + fell.abs() * 0.2;
                self.velocity[0] *= slowed;
                self.velocity[2] *= slowed;
            }
        }
        self.touch_blocks(world);
        let block = |y: f64| {
            let [x, _, z] = self.position;
            world.block_physics(floor_double(x), floor_double(y), floor_double(z))
        };
        let below = block(self.position[1] - GROUND_BELOW);
        let mut slows = block(self.position[1]).speed_factor;
        if slows == 1.0 {
            slows = below.speed_factor;
        }
        for axis in [0, 2] {
            self.velocity[axis] *= f64::from(slows);
        }
        Step {
            fell: self.velocity[1],
            side: f64::from(if self.on_ground {
                below.friction * SIDE_DRAG
            } else {
                SIDE_DRAG
            }),
        }
    }

    /// Webs and powder snow hold what is in them, and a bubble column moves it (`cobweb`, `bubbles`).
    fn touch_blocks(&mut self, world: &impl CollisionWorld) {
        let bounds = self.bounds();
        let cells = |low: f64, high: f64| floor_double(low + 1.0e-5)..=floor_double(high - 1.0e-5);
        for x in cells(bounds.min_x, bounds.max_x) {
            for y in cells(bounds.min_y, bounds.max_y) {
                for z in cells(bounds.min_z, bounds.max_z) {
                    let kind = world.block_physics(x, y, z).kind;
                    match kind {
                        BlockKind::Cobweb => {
                            self.stuck = Some([0.25, f64::from(0.05f32), 0.25]);
                        }
                        BlockKind::PowderSnow => {
                            self.stuck = Some([f64::from(0.9f32), 1.5, f64::from(0.9f32)]);
                        }
                        BlockKind::BubbleColumnUp | BlockKind::BubbleColumnDown => {
                            let above = world.block_physics(x, y + 1, z).kind;
                            let open = matches!(above, BlockKind::Air | BlockKind::Passable)
                                && !world.has_water(x, y + 1, z);
                            let v = self.velocity[1];
                            self.velocity[1] = match (kind, open) {
                                (BlockKind::BubbleColumnUp, true) => (v + 0.1).min(1.8),
                                (BlockKind::BubbleColumnUp, false) => (v + 0.06).min(0.7),
                                (_, true) => (v - 0.03).max(-0.9),
                                (_, false) => (v - 0.03).max(-0.3),
                            };
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// The water around where the step ended: `before`, when that is where the tick began.
    fn water_now(&self, world: &impl CollisionWorld, before: Water) -> Water {
        if self.position == self.previous {
            before
        } else {
            fluid_around(world, false, &self.bounds())
        }
    }

    /// Flowing water carries it along.
    fn drift(&mut self, water: Water) {
        if let Some((_, flow)) = water {
            for (v, flow) in self.velocity.iter_mut().zip(flow) {
                *v += flow * FLOW;
            }
        }
    }
}

/// A dropped item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dropped {
    /// The entity id: with the age it decides in which ticks a resting item moves.
    id: i32,
    /// The ticks since the item came into the world.
    age: i64,
    body: Body,
}

impl Dropped {
    pub fn new(id: i32, server: LooseState) -> Self {
        Self::aged(id, 0, server)
    }

    /// An item that has been in the world for `age` ticks.
    pub fn aged(id: i32, age: i64, server: LooseState) -> Self {
        Self {
            id,
            age,
            body: Body::new(ITEM_SIZE, server),
        }
    }

    pub fn position(&self) -> [f64; 3] {
        self.body.position
    }

    pub fn velocity(&self) -> [f64; 3] {
        self.body.velocity
    }

    /// Takes in what the server said since the last call, before the tick. The real client puts the
    /// item where the server says at once.
    pub fn sync(&mut self, server: LooseState) {
        self.body.sync(server);
    }

    /// Where the item is once it has heard `server`: what the server named since the last tick
    /// counts at once (`pickup_own`, where it did so just before the pickup).
    pub fn place_after(&self, server: LooseState) -> [f64; 3] {
        let mut heard = self.body;
        heard.sync(server);
        heard.position
    }

    /// Where the item is `t` (0 to 1) of the way from the last tick to the next.
    pub fn sample(&self, t: f32) -> [f64; 3] {
        self.body.sample(t)
    }

    pub fn tick(&mut self, world: &impl CollisionWorld, scratch: &mut Vec<Aabb>) {
        self.age += 1;
        let body = &mut self.body;
        body.previous = body.position;
        if !body.is_in(world) {
            return;
        }
        let water = fluid_around(world, false, &body.bounds());
        body.drift(water);
        let swims = |fluid: Water| fluid.is_some_and(|(depth, _)| depth > SWIM_DEPTH);
        let drag = if swims(water) {
            Some(WATER_DRAG)
        } else if swims(fluid_around(world, true, &body.bounds())) {
            Some(LAVA_DRAG)
        } else {
            None
        };
        if let Some(drag) = drag {
            body.velocity[0] *= f64::from(drag);
            if body.velocity[1] < WATER_RISE {
                body.velocity[1] += WATER_LIFT;
            }
            body.velocity[2] *= f64::from(drag);
        } else if !body.seen.no_gravity {
            body.velocity[1] -= ITEM_GRAVITY;
        }
        let [x, _, z] = body.velocity;
        if !body.on_ground
            || x * x + z * z > RESTS_BELOW
            || (self.age + i64::from(self.id)) % REST_TICKS == 0
        {
            let step = body.step(world, scratch);
            body.velocity[0] *= step.side;
            body.velocity[1] *= DRAG;
            body.velocity[2] *= step.side;
            // Every landing gives half the speed back.
            if body.on_ground && body.velocity[1] < 0.0 {
                body.velocity[1] *= -0.5;
            }
        }
        body.drift(body.water_now(world, water));
    }
}

/// An experience orb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Orb {
    body: Body,
    /// The real client's orb stays where it is in its first tick.
    new: bool,
    /// The player it flies to.
    follows: Option<i32>,
    /// What each of the next ticks adds to reach the server's place, and how many do.
    correction: ([f64; 3], u32),
}

/// A player an orb can fly to: the entity id, the feet and the eye height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Collector {
    pub id: i32,
    pub feet: [f64; 3],
    pub eye_height: f32,
}

fn distance_squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|i| a[i] - b[i]);
    x * x + y * y + z * z
}

impl Orb {
    pub fn new(server: LooseState) -> Self {
        Self {
            body: Body::new(ORB_SIZE, server),
            new: true,
            follows: None,
            correction: ([0.0; 3], 0),
        }
    }

    pub fn position(&self) -> [f64; 3] {
        self.body.position
    }

    pub fn velocity(&self) -> [f64; 3] {
        self.body.velocity
    }

    pub fn on_ground(&self) -> bool {
        self.body.on_ground
    }

    /// See [`Dropped::sync`]. The way to the server's place is spread over three ticks, on top of
    /// the orb's own motion (`orbs_far`, tick 20).
    pub fn sync(&mut self, server: LooseState) {
        if !server.is_finite() {
            return;
        }
        let from = self.body.position;
        let named = server.places != self.body.seen.places;
        self.body.sync(server);
        if !named {
            return;
        }
        let step = [0, 1, 2].map(|i| (server.position[i] - from[i]) / f64::from(ORB_STEPS));
        // From a place no server means there is no way back in steps.
        self.correction = if step.iter().all(|by| by.abs() < FARTHEST_STEP) {
            self.body.position = from;
            (step, ORB_STEPS)
        } else {
            ([0.0; 3], 0)
        };
    }

    /// See [`Dropped::sample`].
    pub fn sample(&self, t: f32) -> [f64; 3] {
        self.body.sample(t)
    }

    /// One client tick. `players` are those an orb flies to: no spectators and none that are dead.
    pub fn tick(
        &mut self,
        world: &impl CollisionWorld,
        players: &[Collector],
        scratch: &mut Vec<Aabb>,
    ) {
        let body = &mut self.body;
        body.previous = body.position;
        if !body.is_in(world) {
            return;
        }
        if self.correction.1 > 0 {
            self.correction.1 -= 1;
            for (at, by) in body.position.iter_mut().zip(self.correction.0) {
                *at += by;
            }
        }
        if std::mem::take(&mut self.new) {
            return;
        }
        let step = self.fly(world, players, scratch);
        let body = &mut self.body;
        if body.on_ground && step.fell < -ORB_GRAVITY {
            body.velocity[1] = step.fell * ORB_BOUNCE;
        } else {
            body.velocity[1] *= step.side;
        }
    }

    /// One tick of the server, whose orb moves in its first tick and stops dead when it lands
    /// without a bounce (`1.21.11-experience/orbs.json`).
    pub fn server_tick(
        &mut self,
        world: &impl CollisionWorld,
        players: &[Collector],
        scratch: &mut Vec<Aabb>,
    ) {
        self.body.previous = self.body.position;
        let step = self.fly(world, players, scratch);
        let body = &mut self.body;
        body.velocity[1] = match body.on_ground {
            true if step.fell < -ORB_GRAVITY => step.fell * ORB_BOUNCE,
            true => 0.0,
            false => step.fell * step.side,
        };
    }

    /// The part of a tick that client and server share: all but the speed up and down after it.
    fn fly(
        &mut self,
        world: &impl CollisionWorld,
        players: &[Collector],
        scratch: &mut Vec<Aabb>,
    ) -> Step {
        let body = &mut self.body;
        let water = fluid_around(world, false, &body.bounds());
        body.drift(water);
        let [x, y, z] = body.position;
        if water.is_some() && is_under_water(world, [x, y + ORB_EYE, z]) {
            body.velocity[0] *= f64::from(WATER_DRAG);
            body.velocity[1] = (body.velocity[1] + WATER_LIFT).min(WATER_RISE);
            body.velocity[2] *= f64::from(WATER_DRAG);
        } else if !body.seen.no_gravity {
            body.velocity[1] -= ORB_GRAVITY;
        }
        self.pull(players);
        let body = &mut self.body;
        let step = body.step(world, scratch);
        body.velocity[0] *= step.side;
        body.velocity[2] *= step.side;
        step
    }

    fn pull(&mut self, players: &[Collector]) {
        let at = self.body.position;
        let near = |player: &&Collector| distance_squared(player.feet, at) < ORB_REACH * ORB_REACH;
        let followed = players
            .iter()
            .filter(near)
            .find(|player| self.follows == Some(player.id))
            .or_else(|| {
                players.iter().filter(near).min_by(|a, b| {
                    distance_squared(a.feet, at).total_cmp(&distance_squared(b.feet, at))
                })
            });
        self.follows = followed.map(|player| player.id);
        let Some(player) = followed else {
            return;
        };
        let to = [
            player.feet[0] - at[0],
            player.feet[1] + f64::from(player.eye_height) / 2.0 - at[1],
            player.feet[2] - at[2],
        ];
        let distance = distance_squared(to, [0.0; 3]);
        if distance >= ORB_REACH * ORB_REACH || distance == 0.0 {
            return;
        }
        let distance = distance.sqrt();
        let closeness = 1.0 - distance / ORB_REACH;
        for (v, to) in self.body.velocity.iter_mut().zip(to) {
            *v += to / distance * (closeness * closeness * ORB_PULL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::{BlockPhysics, push_block_boxes};

    /// Stone below y 4.
    struct Floor;

    impl CollisionWorld for Floor {
        fn is_loaded(&self, x: i32, _z: i32) -> bool {
            x < 100
        }

        fn block_physics(&self, _x: i32, y: i32, _z: i32) -> BlockPhysics {
            if y < 4 {
                BlockPhysics::SOLID
            } else {
                BlockPhysics::AIR
            }
        }

        fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
            push_block_boxes(self.block_physics(x, y, z), x, y, z, out);
        }
    }

    fn at(position: [f64; 3], velocity: [f64; 3]) -> LooseState {
        LooseState {
            position,
            velocity,
            places: 0,
            motions: 0,
            on_ground: false,
            no_gravity: false,
        }
    }

    #[test]
    fn nothing_falls_out_of_a_chunk_that_is_not_there() {
        let far = at([1600.5, 9.0, 0.5], [0.1, 0.0, 0.0]);
        let mut scratch = Vec::new();
        let (mut item, mut orb) = (Dropped::new(1, far), Orb::new(far));
        for _ in 0..5 {
            item.tick(&Floor, &mut scratch);
            orb.tick(&Floor, &[], &mut scratch);
        }
        assert_eq!(
            (item.position(), orb.position()),
            (far.position, far.position)
        );
    }

    /// Something that comes into the world at a place that is none stays there until the server
    /// names a real one.
    #[test]
    fn a_broken_place_at_first_sight_does_no_harm() {
        let mut scratch = Vec::new();
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1.0e300, -3.0e9] {
            for axis in 0..3 {
                let mut first = at([0.5, 5.0, 0.5], [0.1, 0.0, 0.0]);
                first.position[axis] = bad;
                let (mut item, mut orb) = (Dropped::new(1, first), Orb::new(first));
                let player = Collector {
                    id: 1,
                    feet: [0.5, 4.0, 0.5],
                    eye_height: 1.62,
                };
                for _ in 0..20 {
                    item.sync(first);
                    item.tick(&Floor, &mut scratch);
                    orb.sync(first);
                    orb.tick(&Floor, &[player], &mut scratch);
                }
                let mut real = at([0.5, 4.5, 0.5], [0.0; 3]);
                (real.places, real.motions) = (1, 1);
                for _ in 0..40 {
                    item.sync(real);
                    item.tick(&Floor, &mut scratch);
                    orb.sync(real);
                    orb.tick(&Floor, &[], &mut scratch);
                }
                let wanted = [0.5, 4.0, 0.5];
                assert_eq!(item.position(), wanted, "{bad} on axis {axis}");
                assert_eq!(orb.position(), wanted, "{bad} on axis {axis}");
            }
        }
    }

    #[test]
    fn numbers_no_server_means_do_no_harm() {
        let mut scratch = Vec::new();
        let near = at([0.5, 5.0, 0.5], [1.0e300, -1.0e300, 0.0]);
        let (mut item, mut orb) = (Dropped::new(i32::MAX, near), Orb::new(near));
        let mut broken = near;
        broken.places = 1;
        broken.position[1] = f64::NAN;
        for _ in 0..50 {
            item.sync(broken);
            item.tick(&Floor, &mut scratch);
            orb.sync(broken);
            orb.tick(&Floor, &[], &mut scratch);
        }
        let places = [item.position(), orb.position()];
        assert!(places.iter().flatten().all(|v| v.is_finite()), "{places:?}");
    }

    /// The flat ground at y 200 on which the real server's orbs were recorded, and its pool.
    struct Recorded {
        pool: bool,
    }

    impl CollisionWorld for Recorded {
        fn is_loaded(&self, _x: i32, _z: i32) -> bool {
            true
        }

        fn block_physics(&self, x: i32, y: i32, z: i32) -> BlockPhysics {
            if self.pool && y == 199 && x.abs() <= 6 && z.abs() <= 6 {
                BlockPhysics {
                    kind: BlockKind::Water,
                    ..BlockPhysics::AIR
                }
            } else if y < 200 {
                BlockPhysics::SOLID
            } else {
                BlockPhysics::AIR
            }
        }

        fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
            push_block_boxes(self.block_physics(x, y, z), x, y, z, out);
        }
    }

    /// Orbs of the real server tick by tick, to the last bit: thrown, rolling, flying to a player and
    /// in water (`1.21.11-experience/orbs.json`, runs 53168766877 and 53170707857).
    #[test]
    fn the_orbs_of_the_server_fly_like_the_real_ones() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-experience/orbs.json"
        );
        let recording = std::fs::read(path).unwrap();
        let recording: serde_json::Value = serde_json::from_slice(&recording).unwrap();
        let player = Collector {
            id: 1,
            feet: [0, 1, 2].map(|axis| recording["player"][axis].as_f64().unwrap()),
            eye_height: 1.62,
        };
        let mut scratch = Vec::new();
        let (mut steps, mut wrong) = (0, Vec::new());
        for (scene, players) in [("free", &[][..]), ("near", &[player]), ("water", &[])] {
            let world = Recorded {
                pool: scene == "water",
            };
            for orb in recording[scene].as_array().unwrap() {
                let ticks: Vec<[f64; 6]> = serde_json::from_value(orb["ticks"].clone()).unwrap();
                let halves = |line: &[f64; 6]| {
                    let [x, y, z, vx, vy, vz] = *line;
                    ([x, y, z], [vx, vy, vz])
                };
                let (place, motion) = halves(&ticks[0]);
                let mut ours = Orb::new(at(place, motion));
                for (tick, real) in ticks.iter().enumerate().skip(1) {
                    ours.server_tick(&world, players, &mut scratch);
                    steps += 1;
                    if (ours.position(), ours.velocity()) != halves(real) {
                        let value = &orb["value"];
                        wrong.push(format!(
                            "{scene} {value}, tick {tick}: {ours:?}, not {real:?}"
                        ));
                        break;
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert!(steps > 700, "{steps} steps");
    }
}
