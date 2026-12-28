//! Particles of 1.8.9 keep their size and light over their whole life. 1.21.11 has particles that
//! grow, shrink and light up, and both versions use this crate.

use mako_protocol::play::particle::Particle as Packet;
use mako_render::{ParticleBatch, ParticleInstance};
use mako_world::{BlockState, Column, ColumnPos, World};

use crate::firework::{Explosion, Shape, burst, rocket_trail, twinkling_off};
use crate::{BlockTexture, Growth, ParticleSystem, Sprite};

const BLOCK: BlockTexture = BlockTexture::plain([0.0, 0.0, 0.25, 0.25]);
const ITEM: Sprite = Sprite::Item {
    rect: [0.5, 0.5, 0.6, 0.7],
};
const AT: [f64; 3] = [8.5, 61.0, 8.5];

/// A floor of `id` with air above, and one block of water in the way.
fn world(id: u16) -> World {
    let mut world = World::new();
    for x in -1..=1 {
        for z in -1..=1 {
            let mut column = Column::empty();
            column.biomes = Some(Box::new([1; 256]));
            world.insert_column(ColumnPos { x, z }, column);
        }
    }
    for x in -16..32 {
        for z in -16..32 {
            world.set_block(x, 60, z, BlockState::new(id, 0));
        }
    }
    world.set_block(9, 61, 8, BlockState::new(9, 0));
    world
}

/// Follows every particle until the last one is gone and compares what is drawn with the size it
/// was born with and the light of its place. Returns how many squares that were.
fn follow(name: &str, system: &mut ParticleSystem, world: &World) -> usize {
    let mut batch = ParticleBatch::default();
    let mut drawn = 0;
    let mut tick = 0;
    while !system.is_empty() || system.emitter_count() > 0 || tick < 12 {
        assert!(tick < 1000, "{name} never ends");
        for (i, p) in system.items.iter_mut().enumerate() {
            assert_eq!((p.growth, p.kindles), (Growth::None, false), "{name}");
            p.light = [(tick + i) as u8 % 16, (tick / 3) as u8 % 16];
        }
        for partial in [0.0, 0.4, 1.0] {
            let mut wanted: [Vec<(u32, [u8; 4])>; 4] = Default::default();
            for p in system.items.iter().filter(|p| !twinkling_off(p)) {
                let mut light = if p.full_bright {
                    ParticleInstance::FULL_BRIGHT
                } else {
                    ParticleInstance::lit(p.light[0], p.light[1])
                };
                let layer = match p.sprite {
                    Sprite::Sheet { .. } => 0,
                    Sprite::Block { .. } => 1,
                    Sprite::Item { .. } => 2,
                    Sprite::Footprint => {
                        light = ParticleInstance::flat(light);
                        3
                    }
                };
                wanted[layer].push(((0.1 * p.scale).to_bits(), light));
            }
            system.fill(&mut batch, partial);
            let ours = [&batch.sheet, &batch.blocks, &batch.items, &batch.footprints]
                .map(|layer| layer.iter().map(|q| (q.half_size.to_bits(), q.light)));
            for (ours, wanted) in ours.into_iter().zip(wanted) {
                drawn += wanted.len();
                assert_eq!(ours.collect::<Vec<_>>(), wanted, "{name}, tick {tick}");
            }
        }
        system.tick(world);
        tick += 1;
    }
    drawn
}

#[test]
fn every_kind_a_1_8_9_packet_can_name_keeps_its_size_and_light() {
    let world = world(1);
    for id in 0..=40 {
        for (count, speed) in [(0, 1.0), (30, 0.1)] {
            let mut system = ParticleSystem::new(7);
            let packet = Packet {
                id,
                long_distance: false,
                position: AT.map(|v| v as f32),
                offset: [0.5; 3],
                speed,
                count,
                data: [1, 0],
            };
            crate::from_packet(&mut system, &packet, AT, |id, _| match id {
                31 | 33 | 36 => Some(ITEM),
                37 | 38 => Some(Sprite::Block {
                    rect: BLOCK.rect,
                    tint: BLOCK.tint,
                }),
                _ => None,
            });
            let drawn = follow(&format!("kind {id}"), &mut system, &world);
            assert_eq!(drawn > 0, id < 40, "kind {id}: {drawn}");
        }
    }
}

type Effect = (&'static str, fn(&mut ParticleSystem, &World));

#[test]
fn everything_the_1_8_9_client_throws_by_itself_keeps_its_size_and_light() {
    let effects: [Effect; 17] = [
        ("note", |s, _| crate::note(s, [8, 61, 8], 5)),
        ("eating", |s, _| {
            crate::item_crack(s, AT, 30.0, 10.0, 16, ITEM);
        }),
        ("snowball", |s, _| {
            crate::thrown_impact(s, 61, AT, Some(ITEM));
        }),
        ("egg", |s, _| crate::thrown_impact(s, 62, AT, Some(ITEM))),
        ("pearl", |s, _| crate::thrown_impact(s, 65, AT, None)),
        ("rain", |s, w| crate::rain_splashes(s, w, AT, 1.0, true)),
        ("dive", |s, _| {
            crate::water_entry(s, AT, AT[1], 0.6, [0.1, -0.5, 0.0]);
        }),
        ("swirl", |s, _| {
            crate::potion_swirl(s, AT, (0.6, 1.8), 0x0033_6699, false);
            crate::potion_swirl(s, AT, (0.6, 1.8), 0x0033_6699, true);
        }),
        ("break", |s, _| {
            crate::break_block(s, [8, 61, 8], Some(BLOCK))
        }),
        ("hit", |s, _| {
            for face in 0..6 {
                crate::hit_block(s, [8, 61, 8], face, Some(BLOCK));
            }
        }),
        ("sprint", |s, _| {
            crate::sprint_dust(s, AT, [0.2, 0.0, 0.1], Some(BLOCK));
        }),
        ("crit", |s, w| {
            crate::critical_wave(s, w, AT, 0.6, 1.8, false, 1.0);
            crate::critical_wave(s, w, AT, 0.6, 1.8, true, 1.5);
        }),
        ("death", |s, _| crate::death_puff(s, AT, 0.6, 1.8)),
        ("blast", |s, _| {
            crate::explosion(s, [8.5, 61.0, 8.5], 4.0, &[(8, 61, 7), (7, 61, 8)]);
            crate::explosion(s, [8.5, 61.0, 8.5], 1.0, &[]);
        }),
        ("world effects", |s, _| {
            for id in [2000, 2001, 2002, 2004, 2005] {
                crate::world_effect(s, id, [8, 61, 8], 4, Some(BLOCK));
            }
        }),
        ("status", |s, _| {
            for status in [6, 7, 12, 13, 14, 15, 18, 20] {
                crate::entity_status(s, status, AT, (0.6, 1.8));
            }
        }),
        ("rocket", |s, _| {
            rocket_trail(s, AT, [0.0, 0.5, 0.0]);
            let explosions = [
                Shape::SmallBall,
                Shape::LargeBall,
                Shape::Star,
                Shape::Creeper,
                Shape::Burst,
            ]
            .map(|shape| Explosion {
                shape,
                flicker: shape == Shape::Star,
                trail: shape != Shape::Star,
                colours: vec![0x00ff_0000, 0x0000_ff00],
                fades: vec![0x0000_00ff],
            });
            burst(s, AT, &explosions);
        }),
    ];
    let world = world(1);
    for (name, effect) in effects {
        let mut system = ParticleSystem::new(11);
        effect(&mut system, &world);
        assert!(follow(name, &mut system, &world) > 0, "{name}");
    }
}

#[test]
fn blocks_that_make_particles_in_1_8_9_keep_their_size_and_light() {
    for id in [10, 50, 51, 74, 75, 76, 90, 116] {
        let world = world(id);
        let mut system = ParticleSystem::new(13);
        for _ in 0..40 {
            crate::ambient(&mut system, &world, [8, 61, 8]);
        }
        let drawn = follow(&format!("block {id}"), &mut system, &world);
        assert!(drawn > 0, "block {id}");
    }
}
