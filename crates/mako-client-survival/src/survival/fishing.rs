use mako_physics::{Aabb, Player, Projectile, hook_cast_motion, hook_cast_start};
use mako_world::{Entity, EntityKind, FixedPos, World};

use super::rng::Rng;

pub const LOCAL_PLAYER_ID: i32 = 0x6fff_ffff;
pub const ITEM_FISHING_ROD: u16 = 346;
const HOOK_FIRST_ID: i32 = 0x6800_0000;
const HOOK_IDS: i32 = 0x0100_0000;
const OBJECT_BOBBER: u8 = 90;
const LINE_REACH_SQUARED: f64 = 1024.0;
const GROUND_LIFETIME: u32 = 1200;
const GROUND_WEAR: i16 = 2;
const FIXED_SCALE: f64 = 32.0;
const VELOCITY_SCALE: f64 = 8000.0;
const VELOCITY_LIMIT: f64 = 3.9;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RodUse {
    Cast { pitch: f32 },
    Reeled { wear: i16 },
}

struct Hook {
    id: i32,
    shot: Projectile,
    ground_ticks: u32,
}

#[derive(Default)]
pub struct Fishing {
    hook: Option<Hook>,
    next: i32,
    scratch: Vec<Aabb>,
}

fn gaussian(rng: &mut Rng) -> f64 {
    let u = 1.0 - rng.unit();
    let v = rng.unit();
    (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
}

fn floor_fixed(pos: [f64; 3]) -> FixedPos {
    let scaled = |v: f64| (v * FIXED_SCALE).floor() as i32;
    FixedPos {
        x: scaled(pos[0]),
        y: scaled(pos[1]),
        z: scaled(pos[2]),
    }
}

fn packed(motion: [f64; 3]) -> [i16; 3] {
    motion.map(|v| (v.clamp(-VELOCITY_LIMIT, VELOCITY_LIMIT) * VELOCITY_SCALE) as i16)
}

impl Fishing {
    #[cfg(test)]
    fn hook_id(&self) -> Option<i32> {
        self.hook.as_ref().map(|hook| hook.id)
    }

    pub fn use_rod(&mut self, world: &mut World, player: &Player, rng: &mut Rng) -> RodUse {
        if let Some(hook) = self.hook.take() {
            world.entities.remove(hook.id);
            let wear = if hook.shot.is_in_ground() {
                GROUND_WEAR
            } else {
                0
            };
            return RodUse::Reeled { wear };
        }
        let pitch = 0.4 / (rng.unit() as f32 * 0.4 + 0.8);
        let spread = [gaussian(rng), gaussian(rng), gaussian(rng)];
        let motion = packed(hook_cast_motion(player, spread));
        let pos = floor_fixed(hook_cast_start(player));
        let id = HOOK_FIRST_ID + self.next;
        self.next = (self.next + 1) % HOOK_IDS;
        let kind = EntityKind::Object {
            kind: OBJECT_BOBBER,
            data: LOCAL_PLAYER_ID,
        };
        if !world.entities.spawn(id, Entity::new(kind, pos, 0, 0)) {
            return RodUse::Cast { pitch };
        }
        world.entities.set_velocity(id, motion);
        let (x, y, z) = pos.to_blocks();
        if let Some(mut shot) = Projectile::spawn(OBJECT_BOBBER, [x, y, z], 0.0, 0.0, None) {
            shot.set_velocity(motion);
            shot.set_owner(Some(LOCAL_PLAYER_ID));
            shot.seed_random(i64::from(id));
            self.hook = Some(Hook {
                id,
                shot,
                ground_ticks: 0,
            });
        }
        RodUse::Cast { pitch }
    }

    pub fn tick(&mut self, world: &mut World, player: &Player) {
        let Some(hook) = self.hook.as_mut() else {
            return;
        };
        let holds_rod = world
            .inventory
            .held()
            .is_some_and(|stack| stack.item == ITEM_FISHING_ROD);
        let at = hook.shot.position();
        let far =
            (at[0] - player.x).powi(2) + (at[1] - player.y).powi(2) + (at[2] - player.z).powi(2)
                > LINE_REACH_SQUARED;
        let mut done = !holds_rod || far;
        if !done {
            hook.shot.tick(world, &[], &mut self.scratch);
            if hook.shot.is_in_ground() {
                hook.ground_ticks += 1;
                done = hook.ground_ticks >= GROUND_LIFETIME;
            } else {
                hook.ground_ticks = 0;
            }
        }
        if done {
            self.clear(world);
        }
    }

    pub fn clear(&mut self, world: &mut World) {
        if let Some(hook) = self.hook.take() {
            world.entities.remove(hook.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(yaw: f32, pitch: f32) -> Player {
        Player::new(0.5, 64.0, 0.5, yaw, pitch)
    }

    #[test]
    fn the_rod_casts_then_reels_in_and_removes_the_hook() {
        let mut world = World::default();
        world.inventory.set_slot(
            mako_world::inventory::HOTBAR_START,
            Some(mako_world::ItemStack::new(ITEM_FISHING_ROD, 1, 0)),
        );
        let p = player(0.0, 0.0);
        let mut rng = Rng::new(5);
        let mut fishing = Fishing::default();
        assert!(matches!(
            fishing.use_rod(&mut world, &p, &mut rng),
            RodUse::Cast { .. }
        ));
        let id = fishing.hook_id().unwrap();
        let hook = world.entities.get(id).unwrap();
        assert_eq!(hook.velocity_updates, 1);
        assert!(hook.velocity[2] > 11_000, "{:?}", hook.velocity);
        assert!(matches!(
            hook.kind,
            EntityKind::Object {
                kind: OBJECT_BOBBER,
                data: LOCAL_PLAYER_ID
            }
        ));
        fishing.tick(&mut world, &p);
        assert!(fishing.hook_id().is_some());
        assert_eq!(
            fishing.use_rod(&mut world, &p, &mut rng),
            RodUse::Reeled { wear: 0 }
        );
        assert!(world.entities.get(id).is_none());
        assert!(fishing.hook_id().is_none());
    }

    #[test]
    fn the_hook_vanishes_when_the_rod_leaves_the_hand() {
        let mut world = World::default();
        world.inventory.set_slot(
            mako_world::inventory::HOTBAR_START,
            Some(mako_world::ItemStack::new(ITEM_FISHING_ROD, 1, 0)),
        );
        let p = player(0.0, 0.0);
        let mut fishing = Fishing::default();
        fishing.use_rod(&mut world, &p, &mut Rng::new(1));
        let id = fishing.hook_id().unwrap();
        world.inventory.clear_held();
        fishing.tick(&mut world, &p);
        assert!(world.entities.get(id).is_none());
        assert!(fishing.hook_id().is_none());
    }
}
