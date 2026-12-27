//! The wake a fish draws to the bobber, against the real 1.21.11 client's particles
//! (`1.21.11-particles-fishing-bite`, oracle run 52140562391: a real cast and three bites).

use std::error::Error;

use mako_client_v774::v774_effects::Effects;
use mako_protocol::v774::metadata::{Particle, ParticleData};
use mako_protocol::v774::play::clientbound::LevelParticles;

const WAKES: &str = include_str!("../traces/1.21.11-particles-fishing-bite/wakes.json");
const FISHING: i32 = 31;
/// The floor of the recorded pool, which the world of this test does not have.
const FLOOR: f64 = 2.0;

/// Every wake as the server sends it (no count, its speed as the offset), then place and speed
/// tick by tick for as long as both live.
#[test]
fn the_wake_of_a_fish_matches_1_21_11() -> Result<(), Box<dyn Error>> {
    let wakes: Vec<Vec<[f64; 6]>> = serde_json::from_str(WAKES)?;
    assert_eq!(wakes.len(), 80);
    let mut compared = 0;
    for (n, track) in wakes.iter().enumerate() {
        let [x, y, z, vx, vy, vz] = track[0];
        let mut effects = Effects::new(n as u64);
        let packet = LevelParticles {
            long_distance: false,
            always_show: false,
            position: [x, y, z],
            offset: [vx, vy, vz].map(|v| v as f32),
            speed: 1.0,
            count: 0,
            particle: Particle {
                id: FISHING,
                data: ParticleData::None,
            },
        };
        effects.on_packet(&packet, [x, y, z], |_| None);
        for (tick, real) in track.iter().enumerate() {
            let Some(ours) = effects.particles().first() else {
                assert!(tick >= 8, "wake {n} is gone after {tick} ticks");
                break;
            };
            if real[1] <= FLOOR {
                break;
            }
            for axis in 0..3 {
                assert!(
                    (ours.pos[axis] - real[axis]).abs() < 1e-5,
                    "wake {n} tick {tick}: {:?} against {real:?}",
                    ours.pos
                );
                assert!(
                    (ours.vel[axis] - real[axis + 3]).abs() < 1e-6,
                    "wake {n} tick {tick}: speed {:?} against {real:?}",
                    ours.vel
                );
            }
            compared += 1;
            effects.tick(|_, _, _| [15, 0]);
        }
    }
    assert!(compared > 800, "{compared}");
    Ok(())
}
