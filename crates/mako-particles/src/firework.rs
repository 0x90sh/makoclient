use mako_protocol::nbt::{Nbt, read_root};

use crate::{Behaviour, Particle, ParticleSystem, Rng, Sprite};

const MAX_EXPLOSIONS: usize = 16;
const MAX_COLOURS: usize = 16;
const MAX_SPARKS: usize = 600;
const SMALL_SPEED: f64 = 0.25;
const SMALL_SIZE: i32 = 2;
const LARGE_SPEED: f64 = 0.5;
const LARGE_SIZE: i32 = 4;
const SHAPE_SPEED: f64 = 0.5;
const BURST_SPARKS: usize = 40;
const PLAIN_SPARKS: usize = 8;
const SPARK_LIFE: i32 = 48;
const SPARK_LIFE_SPREAD: u32 = 12;
const SPARK_SCALE: f32 = 0.75;
const TRAIL_LIFE: i32 = 5;
const TRAIL_LIFE_SPREAD: u32 = 4;
const TRAIL_SCALE: f32 = 0.5;
const STAR_POINTS: usize = 5;
const STAR_INNER: f64 = 0.4;
const STAR_EDGE_STEPS: usize = 3;
const CREEPER_FACE: [&str; 8] = [
    "........", ".XX..XX.", ".XX..XX.", "...XX...", "..XXXX..", "..XXXX..", "..X..X..", "........",
];

pub const DYE_COLOURS: [u32; 16] = [
    1_973_019, 11_743_532, 3_887_386, 5_320_730, 2_437_522, 8_073_150, 2_651_799, 11_250_603,
    4_408_131, 14_188_952, 4_312_372, 14_602_026, 6_719_955, 12_801_229, 15_435_844, 15_790_320,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    SmallBall,
    LargeBall,
    Star,
    Creeper,
    Burst,
}

impl Shape {
    fn from_type(value: i32) -> Self {
        match value {
            1 => Self::LargeBall,
            2 => Self::Star,
            3 => Self::Creeper,
            4 => Self::Burst,
            _ => Self::SmallBall,
        }
    }

    pub fn is_large(self) -> bool {
        self != Self::SmallBall
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Explosion {
    pub shape: Shape,
    pub flicker: bool,
    pub trail: bool,
    pub colours: Vec<u32>,
    pub fades: Vec<u32>,
}

fn colours(tag: &Nbt, key: &str) -> Vec<u32> {
    match tag.get(key) {
        Some(Nbt::Ints(values)) => values
            .iter()
            .take(MAX_COLOURS)
            .map(|&v| v as u32 & 0xff_ffff)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn explosions(raw_tag: &[u8]) -> Vec<Explosion> {
    let mut raw = raw_tag;
    let Ok(Some(root)) = read_root(&mut raw) else {
        return Vec::new();
    };
    let list = root
        .get("Fireworks")
        .and_then(|fireworks| fireworks.get("Explosions"))
        .and_then(Nbt::as_list)
        .unwrap_or_default();
    list.iter()
        .take(MAX_EXPLOSIONS)
        .map(|tag| Explosion {
            shape: Shape::from_type(tag.int("Type").unwrap_or(0)),
            flicker: tag.int("Flicker").unwrap_or(0) != 0,
            trail: tag.int("Trail").unwrap_or(0) != 0,
            colours: colours(tag, "Colors"),
            fades: colours(tag, "FadeColors"),
        })
        .collect()
}

pub fn rgb(colour: u32) -> [f32; 3] {
    [
        ((colour >> 16) & 0xff) as f32 / 255.0,
        ((colour >> 8) & 0xff) as f32 / 255.0,
        (colour & 0xff) as f32 / 255.0,
    ]
}

fn pick(list: &[u32], rng: &mut Rng) -> Option<u32> {
    (!list.is_empty()).then(|| list[rng.below(list.len() as u32) as usize])
}

fn spark(pos: [f64; 3], vel: [f64; 3], rng: &mut Rng, explosion: &Explosion) -> Particle {
    let base = pick(&explosion.colours, rng).map_or([1.0; 3], rgb);
    let fade = pick(&explosion.fades, rng).map(rgb);
    let mut p = Particle::new(
        pos,
        vel,
        Behaviour::Burst {
            base,
            fade,
            flicker: explosion.flicker,
            trail: explosion.trail,
        },
    );
    p.colour = base;
    p.max_age = SPARK_LIFE + rng.below(SPARK_LIFE_SPREAD) as i32;
    p.scale = SPARK_SCALE;
    p.sprite = Sprite::Sheet { cell: [0, 10] };
    p
}

pub(crate) fn trail_spark(from: &Particle, rng: &mut Rng) -> Particle {
    let Behaviour::Burst {
        base,
        fade,
        flicker,
        ..
    } = from.behaviour
    else {
        return *from;
    };
    let mut p = Particle::new(
        from.pos,
        [0.0; 3],
        Behaviour::Burst {
            base,
            fade,
            flicker,
            trail: false,
        },
    );
    p.colour = from.colour;
    p.max_age = TRAIL_LIFE + rng.below(TRAIL_LIFE_SPREAD) as i32;
    p.scale = TRAIL_SCALE;
    p.sprite = from.sprite;
    p
}

fn ball(speed: f64, size: i32, each: &mut impl FnMut([f64; 3])) {
    for i in -size..=size {
        for j in -size..=size {
            for k in -size..=size {
                if i.abs().max(j.abs()).max(k.abs()) != size {
                    continue;
                }
                let d = [f64::from(i), f64::from(j), f64::from(k)];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                each(d.map(|c| c / len * speed));
            }
        }
    }
}

fn plane(yaw: f64, across: f64, up: f64, speed: f64) -> [f64; 3] {
    [
        across * yaw.cos() * speed,
        up * speed,
        across * yaw.sin() * speed,
    ]
}

fn star(yaw: f64, each: &mut impl FnMut([f64; 3])) {
    let vertex = |i: usize| {
        let turn = std::f64::consts::TAU * i as f64 / (STAR_POINTS * 2) as f64;
        let radius = if i.is_multiple_of(2) { 1.0 } else { STAR_INNER };
        [turn.sin() * radius, turn.cos() * radius]
    };
    for i in 0..STAR_POINTS * 2 {
        let (a, b) = (vertex(i), vertex(i + 1));
        for step in 0..=STAR_EDGE_STEPS {
            let t = step as f64 / (STAR_EDGE_STEPS + 1) as f64;
            each(plane(
                yaw,
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                SHAPE_SPEED,
            ));
        }
    }
}

fn creeper(yaw: f64, each: &mut impl FnMut([f64; 3])) {
    let centre = (CREEPER_FACE.len() - 1) as f64 / 2.0;
    for (row, line) in CREEPER_FACE.iter().enumerate() {
        for (col, cell) in line.bytes().enumerate() {
            if cell == b'X' {
                each(plane(
                    yaw,
                    (col as f64 - centre) / centre,
                    (centre - row as f64) / centre,
                    SHAPE_SPEED,
                ));
            }
        }
    }
}

fn velocities(shape: Shape, yaw: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    let mut each = |v| out.push(v);
    match shape {
        Shape::SmallBall => ball(SMALL_SPEED, SMALL_SIZE, &mut each),
        Shape::LargeBall => ball(LARGE_SPEED, LARGE_SIZE, &mut each),
        Shape::Star => star(yaw, &mut each),
        Shape::Creeper => creeper(yaw, &mut each),
        Shape::Burst => {}
    }
    out
}

pub fn burst(system: &mut ParticleSystem, at: [f64; 3], explosions: &[Explosion]) {
    let mut sparks = 0;
    if explosions.is_empty() {
        let plain = Explosion {
            shape: Shape::Burst,
            flicker: false,
            trail: false,
            colours: vec![DYE_COLOURS[15]],
            fades: Vec::new(),
        };
        for _ in 0..PLAIN_SPARKS {
            let vel = random_direction(&mut system.rng, SMALL_SPEED);
            if system.allowed() {
                let p = spark(at, vel, &mut system.rng, &plain);
                system.push(p);
            }
        }
        return;
    }
    for explosion in explosions {
        if explosion.shape == Shape::Burst {
            for _ in 0..BURST_SPARKS {
                if sparks >= MAX_SPARKS || !system.allowed() {
                    continue;
                }
                let vel = random_direction(&mut system.rng, SHAPE_SPEED);
                let p = spark(at, vel, &mut system.rng, explosion);
                system.push(p);
                sparks += 1;
            }
            continue;
        }
        let yaw = system.rng.unit() * std::f64::consts::TAU;
        for vel in velocities(explosion.shape, yaw) {
            if sparks >= MAX_SPARKS || !system.allowed() {
                continue;
            }
            let p = spark(at, vel, &mut system.rng, explosion);
            system.push(p);
            sparks += 1;
        }
    }
}

fn random_direction(rng: &mut Rng, speed: f64) -> [f64; 3] {
    loop {
        let d = [rng.signed(), rng.signed(), rng.signed()];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if len > 0.05 && len <= 1.0 {
            return d.map(|c| c / len * speed * (0.5 + rng.unit() * 0.5));
        }
    }
}

pub fn rocket_trail(system: &mut ParticleSystem, at: [f64; 3], motion: [f64; 3]) {
    if !system.allowed() {
        return;
    }
    let rng = &mut system.rng;
    let vel = [
        rng.gaussian() * 0.05,
        -motion[1] * 0.5,
        rng.gaussian() * 0.05,
    ];
    let mut p = Particle::new(
        at,
        vel,
        Behaviour::Burst {
            base: [1.0; 3],
            fade: None,
            flicker: false,
            trail: false,
        },
    );
    p.max_age = SPARK_LIFE / 2 + rng.below(SPARK_LIFE_SPREAD) as i32;
    p.scale = TRAIL_SCALE;
    p.sprite = Sprite::Sheet { cell: [0, 10] };
    system.push(p);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mako_world::World;

    fn tag(explosions: Vec<Nbt>) -> Vec<u8> {
        let mut raw = Vec::new();
        let root = Nbt::Compound(vec![(
            "Fireworks".to_owned(),
            Nbt::Compound(vec![
                ("Flight".to_owned(), Nbt::Byte(1)),
                ("Explosions".to_owned(), Nbt::List(explosions)),
            ]),
        )]);
        mako_protocol::nbt::write_root(&mut raw, Some(&root));
        raw
    }

    fn star(kind: i8, flicker: i8, trail: i8, colours: &[i32], fades: &[i32]) -> Nbt {
        Nbt::Compound(vec![
            ("Type".to_owned(), Nbt::Byte(kind)),
            ("Flicker".to_owned(), Nbt::Byte(flicker)),
            ("Trail".to_owned(), Nbt::Byte(trail)),
            ("Colors".to_owned(), Nbt::Ints(colours.to_vec())),
            ("FadeColors".to_owned(), Nbt::Ints(fades.to_vec())),
        ])
    }

    fn plain(shape: Shape) -> Explosion {
        Explosion {
            shape,
            flicker: false,
            trail: false,
            colours: vec![0xff0000],
            fades: Vec::new(),
        }
    }

    #[test]
    fn explosions_are_read_from_the_rocket_item_tag() {
        let raw = tag(vec![
            star(1, 1, 0, &[0xb3312c, 0xf0f0f0], &[0x253192]),
            star(4, 0, 1, &[0x41cd34], &[]),
        ]);
        let list = explosions(&raw);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].shape, Shape::LargeBall);
        assert!(list[0].flicker && !list[0].trail);
        assert_eq!(list[0].colours, [0xb3312c, 0xf0f0f0]);
        assert_eq!(list[0].fades, [0x253192]);
        assert_eq!(list[1].shape, Shape::Burst);
        assert!(!list[1].flicker && list[1].trail);
        assert!(list[1].fades.is_empty());
        assert!(explosions(&[]).is_empty());
        assert!(explosions(&[10, 0, 0, 0]).is_empty());
    }

    #[test]
    fn dye_colours_are_the_sixteen_firework_colours() {
        assert_eq!(rgb(DYE_COLOURS[15]), [240.0 / 255.0; 3]);
        assert_eq!(
            rgb(DYE_COLOURS[1]),
            [179.0 / 255.0, 49.0 / 255.0, 44.0 / 255.0]
        );
    }

    #[test]
    fn each_shape_spawns_its_pattern() {
        let count = |shape| {
            let mut system = ParticleSystem::new(1);
            burst(&mut system, [0.0; 3], &[plain(shape)]);
            system.len()
        };
        assert_eq!(count(Shape::SmallBall), 98);
        assert_eq!(count(Shape::LargeBall), 386);
        assert_eq!(count(Shape::Star), 40);
        assert_eq!(
            count(Shape::Creeper),
            CREEPER_FACE
                .iter()
                .map(|line| line.bytes().filter(|&c| c == b'X').count())
                .sum::<usize>()
        );
        assert_eq!(count(Shape::Burst), BURST_SPARKS);
        let mut system = ParticleSystem::new(1);
        burst(&mut system, [0.0; 3], &[]);
        assert_eq!(system.len(), PLAIN_SPARKS);
    }

    #[test]
    fn balls_leave_at_the_shape_speed_in_every_direction() {
        let mut system = ParticleSystem::new(1);
        burst(&mut system, [5.0, 70.0, 5.0], &[plain(Shape::LargeBall)]);
        for p in system.particles() {
            let speed = p.vel.iter().map(|v| v * v).sum::<f64>().sqrt();
            assert!((speed - LARGE_SPEED).abs() < 1e-9);
            assert_eq!(p.pos, [5.0, 70.0, 5.0]);
            assert_eq!(p.colour, [1.0, 0.0, 0.0]);
            assert!((48..60).contains(&p.max_age));
        }
        let up = system.particles().iter().filter(|p| p.vel[1] > 0.1).count();
        let down = system
            .particles()
            .iter()
            .filter(|p| p.vel[1] < -0.1)
            .count();
        assert_eq!(up, down);
    }

    #[test]
    fn plane_shapes_stay_flat() {
        let mut system = ParticleSystem::new(9);
        burst(&mut system, [0.0; 3], &[plain(Shape::Creeper)]);
        let first = system.particles()[0].vel;
        let normal = [first[2], 0.0, -first[0]];
        for p in system.particles() {
            let side = p.vel[0] * normal[0] + p.vel[2] * normal[2];
            assert!(side.abs() < 1e-9 || first[0].abs() + first[2].abs() < 1e-9);
        }
    }

    fn run(system: &mut ParticleSystem, ticks: usize) {
        let world = World::new();
        for _ in 0..ticks {
            system.tick(&world);
        }
    }

    #[test]
    fn sparks_move_from_their_colour_to_the_fade_colour_and_fade_out() {
        let mut system = ParticleSystem::new(2);
        let mut explosion = plain(Shape::SmallBall);
        explosion.fades = vec![0x0000ff];
        burst(&mut system, [0.0; 3], &[explosion]);
        let max_age = system.particles()[0].max_age;
        run(&mut system, (max_age / 2) as usize);
        let p = system.particles()[0];
        assert_eq!(p.colour, [1.0, 0.0, 0.0]);
        assert_eq!(p.alpha, 1.0);
        run(&mut system, (max_age - max_age / 2 - 2) as usize);
        let p = system.particles()[0];
        assert!(p.colour[2] > 0.5 && p.colour[0] < 0.5);
        assert!(p.alpha < 0.6);
        run(&mut system, 20);
        assert!(system.is_empty());
    }

    #[test]
    fn twinkling_sparks_dim_on_alternate_stretches() {
        let mut system = ParticleSystem::new(2);
        let mut explosion = plain(Shape::Burst);
        explosion.flicker = true;
        burst(&mut system, [0.0; 3], &[explosion]);
        let mut seen = std::collections::BTreeSet::new();
        let world = World::new();
        for _ in 0..30 {
            system.tick(&world);
            let p = system.particles()[0];
            if p.age < p.max_age / 2 {
                seen.insert((p.alpha * 100.0) as i32);
            }
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [25, 100]);
    }

    #[test]
    fn trails_add_short_lived_sparks_every_other_tick_in_the_first_half() {
        let mut system = ParticleSystem::new(4);
        let mut explosion = plain(Shape::Burst);
        explosion.trail = true;
        let mut parent = spark([0.0; 3], [0.0; 3], &mut system.rng, &explosion);
        parent.max_age = 48;
        system.push(parent);
        let mut sizes = Vec::new();
        let world = World::new();
        for _ in 0..48 {
            system.tick(&world);
            sizes.push(system.len());
        }
        assert_eq!(sizes[..4], [1, 2, 2, 3]);
        let children = system
            .particles()
            .iter()
            .filter(|p| matches!(p.behaviour, Behaviour::Burst { trail: false, .. }))
            .count();
        assert!(children <= 4);
        for p in system.particles() {
            if matches!(p.behaviour, Behaviour::Burst { trail: false, .. }) {
                assert!(p.max_age < TRAIL_LIFE + TRAIL_LIFE_SPREAD as i32);
                assert_eq!(p.scale, TRAIL_SCALE);
            }
        }
        run(&mut system, 20);
        assert!(system.is_empty());
    }

    #[test]
    fn the_particle_setting_thins_a_burst() {
        let mut system = ParticleSystem::new(5);
        system.setting = crate::Setting::Minimal;
        burst(&mut system, [0.0; 3], &[plain(Shape::LargeBall)]);
        assert!(system.is_empty());
        system.setting = crate::Setting::Decreased;
        burst(&mut system, [0.0; 3], &[plain(Shape::LargeBall)]);
        assert!(system.len() > 150 && system.len() < 350);
    }

    #[test]
    fn a_burst_never_exceeds_its_spark_cap() {
        let mut system = ParticleSystem::new(6);
        burst(&mut system, [0.0; 3], &vec![plain(Shape::LargeBall); 16]);
        assert_eq!(system.len(), MAX_SPARKS);
    }

    #[test]
    fn a_rocket_trail_spark_falls_behind_the_rocket() {
        let mut system = ParticleSystem::new(7);
        rocket_trail(&mut system, [1.0, 80.0, 1.0], [0.0, 0.4, 0.0]);
        let p = system.particles()[0];
        assert!((p.vel[1] + 0.2).abs() < 1e-12);
        assert_eq!(p.pos, [1.0, 80.0, 1.0]);
        assert_eq!(p.colour, [1.0; 3]);
    }
}
