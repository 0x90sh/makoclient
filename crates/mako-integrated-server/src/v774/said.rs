//! What the clients were told about the place and the motion of a thing that lies or flies around, and
//! when they hear the next. They let it fly on their own in between.
//!
//! Measured on the real server for items (`1.21.11-ground`, run 53168765568) and looked at again for
//! orbs (run 53168766877).

use mako_protocol::packet::Packet;
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{
    MoveEntityPos, SetEntityMotion, SyncEntityPosition,
};

/// The server looks at each thing this often, in ticks since it told of it first.
pub const LOOK_EVERY: u32 = 20;
/// In such a look it names the place even if nothing moved.
const NAME_EVERY: u32 = 60;
/// Smaller changes of the motion and of the place, squared, are not worth a word.
const MOTION_TOLD: f64 = 1.0e-7;
const PLACE_TOLD: f64 = 1.0 / 131_072.0;
const STEPS_IN_A_BLOCK: f64 = 4096.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Said {
    pub position: [f64; 3],
    pub motion: [f64; 3],
    pub on_ground: bool,
}

fn squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum()
}

impl Said {
    /// As its spawn packet tells it.
    pub fn new(position: [f64; 3], motion: [f64; 3]) -> Self {
        Self {
            position,
            motion,
            on_ground: false,
        }
    }

    /// A look at how the thing is `now`, in tick `age` since the spawn packet.
    pub fn look(&mut self, entity_id: i32, now: Self, age: u32, out: &mut Vec<Vec<u8>>) {
        let stopped = now.motion == [0.0; 3] && self.motion != now.motion;
        if stopped || squared(now.motion, self.motion) > MOTION_TOLD {
            self.motion = now.motion;
            let velocity = LpVec3(now.motion);
            out.extend(
                (SetEntityMotion {
                    entity_id,
                    velocity,
                })
                .encode()
                .ok(),
            );
        }
        let steps = |v: f64| (v * STEPS_IN_A_BLOCK + 0.5).floor();
        let moved = [0, 1, 2].map(|i| steps(now.position[i]) - steps(self.position[i]));
        let far = moved
            .iter()
            .any(|by| !(f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(by));
        if far || now.on_ground != self.on_ground {
            let place = SyncEntityPosition {
                entity_id,
                position: now.position,
                motion: now.motion,
                yaw: 0.0,
                pitch: 0.0,
                on_ground: now.on_ground,
            };
            out.extend(place.encode().ok());
        } else if squared(now.position, self.position) >= PLACE_TOLD
            || age.is_multiple_of(NAME_EVERY)
        {
            let [dx, dy, dz] = moved.map(|by| by as i16);
            let step = MoveEntityPos {
                entity_id,
                dx,
                dy,
                dz,
                on_ground: now.on_ground,
            };
            out.extend(step.encode().ok());
        } else {
            return;
        }
        (self.position, self.on_ground) = (now.position, now.on_ground);
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::packet_id;

    use super::*;

    fn heard(said: &mut Said, now: Said, age: u32) -> Vec<i32> {
        let mut out = Vec::new();
        said.look(5, now, age, &mut out);
        out.iter()
            .map(|payload| packet_id(payload).unwrap())
            .collect()
    }

    #[test]
    fn only_what_changed_is_told() {
        let mut said = Said::new([0.5, 64.0, 0.5], [0.1, 0.0, 0.0]);
        let mut now = said;
        assert!(heard(&mut said, now, 20).is_empty());
        assert_eq!(heard(&mut said, now, 60), [MoveEntityPos::ID]);
        now.motion = [0.1 + 3.0e-4, 0.0, 0.0];
        assert!(heard(&mut said, now, 80).is_empty());
        now.motion = [0.1 + 3.2e-4, 0.0, 0.0];
        now.position[0] += 0.5;
        let both = [SetEntityMotion::ID, MoveEntityPos::ID];
        assert_eq!(heard(&mut said, now, 100), both);
        now.on_ground = true;
        assert_eq!(heard(&mut said, now, 120), [SyncEntityPosition::ID]);
        now.position[1] += 8.0;
        assert_eq!(heard(&mut said, now, 140), [SyncEntityPosition::ID]);
        now.motion = [1.0e-9, 0.0, 0.0];
        assert_eq!(heard(&mut said, now, 160), [SetEntityMotion::ID]);
        now.motion = [0.0; 3];
        assert_eq!(heard(&mut said, now, 200), [SetEntityMotion::ID]);
        assert!(heard(&mut said, now, 220).is_empty());
        assert_eq!(said, now);
    }

    /// Small steps must not add up to a place that is not the real one.
    #[test]
    fn steps_do_not_drift() {
        let mut said = Said::new([0.3; 3], [0.0; 3]);
        let (mut now, mut told) = (said, [0.3_f64; 3]);
        for look in 1..1000 {
            now.position = now.position.map(|v| v + 0.003_137);
            let mut out = Vec::new();
            said.look(5, now, look * 20, &mut out);
            for payload in out {
                let by = MoveEntityPos::decode(&payload).unwrap();
                for (at, by) in told.iter_mut().zip([by.dx, by.dy, by.dz]) {
                    *at += f64::from(by) / STEPS_IN_A_BLOCK;
                }
            }
        }
        let off = told.iter().zip(now.position).map(|(a, b)| (a - b).abs());
        assert!(off.fold(0.0, f64::max) < 0.003);
    }
}
