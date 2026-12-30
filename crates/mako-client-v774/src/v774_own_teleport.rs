//! Teleport Entity for the player's own entity id. The real client walks its player there in
//! three ticks, before each tick's own movement, and sends the ordinary movement packets for it
//! (`own_entity` and `own_teleport_*` in `scenarios/1.21.11-network`). The other entity packets
//! with that id change nothing.

use mako_physics_v774::{Glide, Player};
use mako_protocol::v774::entities::clientbound::TeleportEntity;
use mako_protocol::v774::play::clientbound::SyncPosition;

const STEPS: u32 = 3;
/// Further than this the player is there at once (`own_teleport_threshold`).
const WALK_LIMIT: f64 = 64.0;

#[derive(Debug, Clone, PartialEq)]
pub struct OwnTeleport {
    place: Glide,
    /// Where the pitch goes, what it was after the last step, and the steps left.
    pitch: f32,
    pitched: Option<f32>,
    steps: u32,
}

impl OwnTeleport {
    pub const NONE: Self = Self {
        place: Glide::NONE,
        pitch: 0.0,
        pitched: None,
        steps: 0,
    };

    pub fn apply(&mut self, player: &mut Player, packet: &TeleportEntity) {
        let (from, yaw, pitch) = (player.position, player.yaw, player.pitch);
        let fallen = player.fall_distance;
        player.apply_sync_position(&SyncPosition {
            teleport_id: 0,
            position: packet.position,
            motion: packet.motion,
            yaw: packet.yaw,
            pitch: packet.pitch,
            relative: packet.relative,
        });
        player.fall_distance = fallen;
        player.on_ground = packet.on_ground;
        let to = player.position;
        let apart: f64 = (0..3).map(|axis| (to[axis] - from[axis]).powi(2)).sum();
        if apart > WALK_LIMIT * WALK_LIMIT {
            *self = Self::NONE;
            return;
        }
        *self = Self {
            place: Glide::new(to, STEPS).turning(player.yaw),
            pitch: player.pitch,
            pitched: None,
            steps: STEPS,
        };
        (player.position, player.yaw, player.pitch) = (from, yaw, pitch);
    }

    pub fn step(&mut self, player: &mut Player) {
        self.place
            .step(&mut player.position, &mut player.yaw, &mut 0.0, |_| true);
        if self.steps == 0 {
            return;
        }
        // What turned the head in between turns the target too, as for the place.
        if let Some(pitched) = self.pitched {
            self.pitch += player.pitch - pitched;
        }
        let from = f64::from(player.pitch);
        player.pitch = (from + (f64::from(self.pitch) - from) / f64::from(self.steps)) as f32;
        self.pitched = Some(player.pitch);
        self.steps -= 1;
    }
}
