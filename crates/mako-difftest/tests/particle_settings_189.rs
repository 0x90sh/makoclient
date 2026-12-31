//! What the Particles option of 1.8.9 hides, against the real client
//! (`1.8.9-particles-settings`, reduced by `tools/particle-counts-reduce.py`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;

use mako_particles::{
    BlockTexture, ParticleSystem, Setting, break_block, death_puff, explosion, from_packet,
    hit_block,
};
use mako_protocol::play::particle::Particle as Packet;
use mako_world::World;
use serde_json::Value;

const EYE: [f64; 3] = [0.5, 5.62, 0.5];
const SETTINGS: [(Setting, &str); 3] = [
    (Setting::All, "all"),
    (Setting::Decreased, "decreased"),
    (Setting::Minimal, "minimal"),
];
const MOB_APPEARANCE: i32 = 41;
const TEXTURE: Option<BlockTexture> = Some(BlockTexture {
    rect: [0.0, 0.0, 0.25, 0.25],
    tint: [1.0; 3],
});

fn read(path: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_str(&fs::read_to_string(path).expect("fixture")).expect("json")
}

fn counts() -> Value {
    read("traces/1.8.9-particles-settings/counts.json")
}

fn total(fixture: &Value, scenario: &str, class: &str) -> u64 {
    fixture[scenario]
        .as_object()
        .unwrap()
        .values()
        .filter_map(|classes| classes[class].as_u64())
        .sum()
}

fn system(setting: Setting) -> ParticleSystem {
    let mut system = ParticleSystem::new(9);
    system.setting = setting;
    system
}

#[test]
fn mining_and_breaking_a_block_ignore_the_particles_option_like_vanilla_1_8_9() {
    let fixture = counts();
    for (setting, name) in SETTINGS {
        let real = total(&fixture, &format!("dig_{name}"), "BlockDustParticle");
        let mut system = system(setting);
        break_block(&mut system, [0, 5, 2], TEXTURE);
        let broken = system.len();
        for _ in broken as u64..real {
            hit_block(&mut system, [0, 5, 2], 2, TEXTURE);
        }
        assert_eq!(broken, 64, "{setting:?}");
        assert_eq!(system.len() as u64, real, "{setting:?}");
    }
}

#[test]
fn particle_packets_follow_the_particles_option_like_vanilla_1_8_9() {
    let fixture = counts();
    let cases = [
        ("FlameParticle", 26, false, 4.5, 100),
        ("CloudParticle", 29, true, 4.5, 100),
        ("EmotionParticle", 34, true, 40.5, 100),
        ("LargeExplosionParticle", 1, false, 6.5, 20),
    ];
    for (setting, name) in SETTINGS {
        for (class, id, long_distance, z, count) in cases {
            let real = total(&fixture, &format!("packets_{name}"), class) as f64;
            let packet = Packet {
                id,
                long_distance,
                position: [0.5, 5.5, z],
                offset: [0.5; 3],
                speed: 0.0,
                count,
                data: [0, 0],
            };
            let mut system = system(setting);
            from_packet(&mut system, &packet, EYE, |_, _| None);
            let ours = system.len() as f64;
            assert!(
                (ours - real).abs() <= real * 0.25,
                "{setting:?} {class}: {ours} against {real}"
            );
        }
    }
}

fn packet_of(hex: &str) -> Packet {
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
        .collect();
    let int = |at: usize| i32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let float = |at: usize| f32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let mut data = [0; 2];
    for (slot, byte) in data.iter_mut().zip(&bytes[37..]) {
        *slot = i32::from(*byte);
    }
    Packet {
        id: int(0),
        long_distance: bytes[4] != 0,
        position: [float(5), float(9), float(13)],
        offset: [float(17), float(21), float(25)],
        speed: float(29),
        count: int(33),
        data,
    }
}

/// Every particle type as a packet without the long distance flag, near and 40 blocks away. On
/// Minimal the real client drew the explosion types only, and drew them far away too.
#[test]
fn only_explosions_get_through_minimal_like_vanilla_1_8_9() {
    let fixture = counts();
    let scenario = read("scenarios/1.8.9-particles-settings/types_minimal.json");
    let mut compared = 0;
    for event in scenario["events"].as_array().unwrap() {
        let packet = packet_of(event["client_particle"].as_str().unwrap());
        if packet.id == MOB_APPEARANCE {
            continue;
        }
        let tick = event["tick"].as_u64().unwrap().to_string();
        let real = fixture["types_minimal"][&tick]
            .as_object()
            .is_some_and(|classes| classes.values().any(|n| n == 3));
        let mut system = system(Setting::Minimal);
        from_packet(&mut system, &packet, EYE, |_, _| None);
        let ours = !system.is_empty() || system.emitter_count() > 0;
        assert_eq!(
            ours, real,
            "particle {} at {:?}",
            packet.id, packet.position
        );
        compared += 1;
    }
    assert!(compared >= 40, "only {compared} types compared");
}

/// A pig dying and TNT going off on Minimal: the real client still drew the death puff, the
/// explosion and its debris, and no smoke.
#[test]
fn deaths_and_explosions_show_on_minimal_like_vanilla_1_8_9() {
    let fixture = counts();
    assert_eq!(total(&fixture, "blasts_minimal", "FireSmokeParticle"), 0);

    let mut puff = system(Setting::Minimal);
    death_puff(&mut puff, [0.5, 4.0, 6.5], 0.9, 0.9);
    let real = fixture["blasts_minimal"]["45"]["ExplosionSmokeParticle"]
        .as_u64()
        .unwrap();
    assert_eq!(puff.len() as u64, real);

    let blocks: Vec<(i32, i32, i32)> = (0..100).map(|i| (i % 10, 3, i / 10)).collect();
    let mut blast = system(Setting::Minimal);
    explosion(&mut blast, [5.5, 4.0, 9.5], 4.0, &blocks);
    assert_eq!(blast.len(), blocks.len());
    assert_eq!(blast.emitter_count(), 1);
    blast.tick(&World::new());
    let born = blast.particles().len() - blocks.len();
    let real = fixture["blasts_minimal"]["73"]["LargeExplosionParticle"]
        .as_u64()
        .unwrap();
    assert_eq!(born as u64, real);
}
