use mako_physics::{Player, Projectile, entity_box};
use mako_world::{BlockState, Entity, EntityKind, World};

use super::{FIRST_ID, MobSound, Mobs, fixed};
use crate::survival::Survival;

pub const TNT: u16 = 46;
const OBJECT_TNT: u8 = 50;
const POWER: f32 = 4.0;
const FUSE: u32 = 80;
const CHAIN_FUSE_LOW: u32 = 10;
const CHAIN_FUSE_SPAN: u32 = 20;
const SIZE: f32 = 0.98;
const HOP: f64 = 0.2;
const DRIFT: f64 = 0.02;
const VELOCITY_SCALE: f64 = 8000.0;
const VELOCITY_LIMIT: f64 = 3.9;

pub(super) struct Primed {
    id: i32,
    shot: Projectile,
    fuse: u32,
}

fn packed(velocity: [f64; 3]) -> [i16; 3] {
    velocity.map(|v| (v.clamp(-VELOCITY_LIMIT, VELOCITY_LIMIT) * VELOCITY_SCALE) as i16)
}

impl Mobs {
    /// Lights the TNT that stood at `at`. The caller has already taken the block away.
    pub fn light_tnt(&mut self, world: &mut World, at: [i32; 3]) {
        if self.prime(world, at, FUSE) {
            self.out.sounds.push(MobSound {
                event: "game.tnt.primed",
                at: [
                    f64::from(at[0]) + 0.5,
                    f64::from(at[1]),
                    f64::from(at[2]) + 0.5,
                ],
                volume: 1.0,
                pitch: 1.0,
            });
        }
    }

    fn prime(&mut self, world: &mut World, at: [i32; 3], fuse: u32) -> bool {
        let start = fixed([
            f64::from(at[0]) + 0.5,
            f64::from(at[1]),
            f64::from(at[2]) + 0.5,
        ]);
        let angle = self.rng.unit() * std::f64::consts::TAU;
        let velocity = packed([-angle.sin() * DRIFT, HOP, -angle.cos() * DRIFT]);
        let (x, y, z) = start.to_blocks();
        let Some(shot) = Projectile::spawn(OBJECT_TNT, [x, y, z], 0.0, 0.0, Some(velocity)) else {
            return false;
        };
        let id = FIRST_ID + self.next;
        self.next += 1;
        let kind = EntityKind::Object {
            kind: OBJECT_TNT,
            data: 0,
        };
        if !world.entities.spawn(id, Entity::new(kind, start, 0, 0)) {
            return false;
        }
        world.entities.set_velocity(id, velocity);
        self.primed.push(Primed { id, shot, fuse });
        true
    }

    pub(super) fn burn_fuses(
        &mut self,
        world: &mut World,
        player: &mut Player,
        survival: &mut Survival,
        changed: &mut Vec<[i32; 3]>,
    ) {
        let mut blasts = Vec::new();
        let scratch = &mut self.scratch;
        self.primed.retain_mut(|tnt| {
            let [x, _, z] = tnt.shot.position();
            if !super::column_loaded(world, x, z) {
                return true;
            }
            tnt.shot.tick(world, &[], scratch);
            tnt.fuse = tnt.fuse.saturating_sub(1);
            if tnt.fuse > 0 {
                return true;
            }
            let [x, y, z] = tnt.shot.position();
            blasts.push([x, y + f64::from(SIZE) / 16.0, z]);
            world.entities.remove(tnt.id);
            false
        });
        for at in blasts {
            self.blast(world, player, survival, at, POWER, changed);
        }
    }

    pub(super) fn push_primed(&mut self, world: &mut World, at: [f64; 3], power: f32) {
        for tnt in &mut self.primed {
            let [x, y, z] = tnt.shot.position();
            let body = entity_box(x, y, z, SIZE, SIZE);
            let Some(hit) = super::impact(world, at, power, &body) else {
                continue;
            };
            let motion = tnt.shot.motion();
            let velocity = packed([0, 1, 2].map(|axis| motion[axis] + hit.push[axis]));
            tnt.shot.set_velocity(velocity);
            world.entities.set_velocity(tnt.id, velocity);
        }
    }

    pub(super) fn chain_tnt(
        &mut self,
        world: &mut World,
        cells: &[[i32; 3]],
        changed: &mut Vec<[i32; 3]>,
    ) {
        for &at in cells {
            if world.block(at[0], at[1], at[2]).id() != TNT {
                continue;
            }
            world.set_block(at[0], at[1], at[2], BlockState::AIR);
            changed.push(at);
            let fuse = CHAIN_FUSE_LOW + self.rng.below(CHAIN_FUSE_SPAN);
            self.prime(world, at, fuse);
        }
    }
}
