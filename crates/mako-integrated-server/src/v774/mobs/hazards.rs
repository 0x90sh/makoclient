//! Lava, fire, campfires, cactus, magma, powder snow, water and walls hurt mobs. Measured on the real
//! server (`1.21.11-mobs-hurt`, runs 53168190143, 53169368915 and 53170736112).

use mako_physics_v774::FluidState;
use mako_protocol::v774::metadata::{EntityDataEntry, EntityDataValue};
use mako_world_v774::AIR;

use super::{
    DAMAGE_CACTUS, DAMAGE_CAMPFIRE, DAMAGE_DROWN, DAMAGE_FREEZE, DAMAGE_HOT_FLOOR, DAMAGE_IN_FIRE,
    DAMAGE_IN_WALL, DAMAGE_LAVA, DAMAGE_ON_FIRE, Mob, MobKind, MobOutput, Mobs, World,
};
use crate::v774::vitals::{AIR_REFILL, DROWN_AIR, MAX_AIR};
use crate::v774::world::ServerWorld;

/// How long a mob burns on after one tick in fire and in lava.
const FIRE_BURNS: u32 = 160;
const LAVA_BURNS: u32 = 300;
/// Ticks in powder snow until a mob is frozen, and how often it is hurt from then on.
pub(super) const FROZEN: u32 = 140;
const FREEZE_EVERY: u32 = 40;
const THAW: u32 = 2;
/// A head is stuck where a block reaches into this part of the body's width.
const HEAD: f64 = 0.8;
const SKIN: f64 = 1.0e-5;
const COLD_INDEX: u8 = 7;

/// What the body touches. The numbers are damage, 0 for nothing.
#[derive(Debug, Default, Clone, Copy)]
struct Contact {
    lava: f32,
    fire: f32,
    campfire: f32,
    cactus: f32,
    magma: f32,
    powder_snow: bool,
}

/// Shows `found` every block of a box that is not air, with the one above it. Most mobs stand in air, and
/// this asks for their chunk once instead of for each cell.
fn blocks_in(
    world: &mut ServerWorld,
    low: [i32; 3],
    high: [i32; 3],
    mut found: impl FnMut([i32; 3], u32, u32),
) {
    let bottom = world.dimension().min_y;
    for cx in low[0] >> 4..=high[0] >> 4 {
        for cz in low[2] >> 4..=high[2] >> 4 {
            let column = world.column(cx, cz);
            let state = |x: i32, y: i32, z: i32| {
                usize::try_from(y.saturating_sub(bottom))
                    .ok()
                    .and_then(|up| Some((column.get(up / 16)?, up & 15)))
                    .map_or(AIR, |(section, up)| {
                        section.get((x & 15) as usize, up, (z & 15) as usize)
                    })
            };
            for y in low[1]..=high[1] {
                for z in low[2].max(cz * 16)..=high[2].min(cz * 16 + 15) {
                    for x in low[0].max(cx * 16)..=high[0].min(cx * 16 + 15) {
                        let here = state(x, y, z);
                        if here != AIR {
                            found([x, y, z], here, state(x, y.saturating_add(1), z));
                        }
                    }
                }
            }
        }
    }
}

/// Whether a fluid in the cell at `cell_y` reaches over `y`. It fills its cell when there is more of it above.
fn reaches(here: FluidState, above: FluidState, cell_y: i32, y: f64) -> bool {
    let height = if above.is_empty() {
        here.own_height()
    } else {
        1.0
    };
    !here.is_empty() && f64::from(cell_y) + f64::from(height) > y
}

fn contact(mob: &Mob, ctx: &mut World) -> Contact {
    let mut found = Contact::default();
    let (width, height) = mob.size();
    let [x, y, z] = mob.position;
    let half = width / 2.0;
    let low = [x - half, y, z - half].map(|v| (v + SKIN).floor() as i32);
    let high = [x + half, y + height, z + half].map(|v| (v - SKIN).floor() as i32);
    let (blocks, physics) = (ctx.blocks, ctx.physics);
    blocks_in(ctx.world, low, high, |cell, state, above| {
        let (lava, more) = (physics.lava(blocks, state), physics.lava(blocks, above));
        if reaches(lava, more, cell[1], y) {
            found.lava = 4.0;
        }
        let lit = || blocks.property(state, "lit") == Some("true");
        match blocks.short_name(state) {
            Some("fire") => found.fire = found.fire.max(1.0),
            Some("soul_fire") => found.fire = 2.0,
            Some("campfire") if lit() => found.campfire = found.campfire.max(1.0),
            Some("soul_campfire") if lit() => found.campfire = 2.0,
            Some("cactus") => found.cactus = 1.0,
            Some("powder_snow") => found.powder_snow = true,
            _ => {}
        }
    });
    if mob.on_ground {
        let below = [x, y - 0.001, z].map(|v| v.floor() as i32);
        let below = ctx.world.block(below[0], below[1], below[2]);
        if below.is_some_and(|state| blocks.short_name(state) == Some("magma_block")) {
            found.magma = 1.0;
        }
    }
    found
}

impl MobKind {
    fn breathes(self) -> bool {
        !matches!(self, Self::Zombie | Self::Skeleton)
    }

    fn freezes(self) -> bool {
        self != Self::Skeleton
    }
}

impl Mob {
    /// Whether the head is stuck in a block, and whether the eyes are in water.
    fn head_in(&self, ctx: &mut World) -> (bool, bool) {
        let [x, y, z] = self.position;
        let half = self.size().0 * HEAD / 2.0;
        let y = y + self.eye_height();
        let eye = [x, y, z].map(|v| v.floor() as i32);
        let low = [x - half, y, z - half].map(|v| v.floor() as i32);
        let high = [x + half, y, z + half].map(|v| v.floor() as i32);
        let (blocks, physics) = (ctx.blocks, ctx.physics);
        let (mut stuck, mut under) = (false, false);
        blocks_in(ctx.world, low, high, |cell, state, above| {
            stuck |= physics.suffocates(blocks, state);
            let (water, more) = (physics.fluid(blocks, state), physics.fluid(blocks, above));
            under |= cell == eye && reaches(water, more, cell[1], y);
        });
        (stuck, under)
    }

    pub(super) fn cold_entry(&self) -> EntityDataEntry {
        EntityDataEntry {
            index: COLD_INDEX,
            value: EntityDataValue::Int(self.cold as i32),
        }
    }
}

impl Mobs {
    fn harm(&mut self, mob: &mut Mob, amount: f32, damage_type: i32, out: &mut MobOutput) {
        if self.damage_mob(mob, amount, damage_type, None, None, out).0 {
            out.broadcast.extend(mob.motion_payload());
        }
    }

    /// The dangers that come before the protection of the last hit counts down.
    pub(super) fn smother(&mut self, mob: &mut Mob, ctx: &mut World, out: &mut MobOutput) {
        if mob.burning > 0 {
            let hurts = mob.burning.is_multiple_of(20);
            mob.burning -= 1;
            if hurts {
                self.harm(mob, 1.0, DAMAGE_ON_FIRE, out);
            }
        }
        if !*super::zz_flags::HARM {
            return;
        }
        let (stuck, under_water) = mob.head_in(ctx);
        if stuck {
            self.harm(mob, 1.0, DAMAGE_IN_WALL, out);
        }
        if !mob.kind.breathes() {
            return;
        }
        if !under_water {
            mob.air = (mob.air + AIR_REFILL).min(MAX_AIR);
            return;
        }
        mob.air -= 1;
        if mob.air <= DROWN_AIR {
            mob.air = 0;
            self.harm(mob, 2.0, DAMAGE_DROWN, out);
        }
    }

    /// The dangers a mob has walked into. Water and rain keep it from burning, not from being hurt.
    pub(super) fn scorch(
        &mut self,
        mob: &mut Mob,
        ctx: &mut World,
        wet: bool,
        out: &mut MobOutput,
    ) {
        let found = contact(mob, ctx);
        if !wet {
            if found.lava > 0.0 {
                mob.burning = mob.burning.max(LAVA_BURNS);
            } else if found.fire > 0.0 {
                mob.burning = mob.burning.max(FIRE_BURNS);
            }
        }
        for (amount, damage_type) in [
            (found.lava, DAMAGE_LAVA),
            (found.fire, DAMAGE_IN_FIRE),
            (found.campfire, DAMAGE_CAMPFIRE),
            (found.cactus, DAMAGE_CACTUS),
            (found.magma, DAMAGE_HOT_FLOOR),
        ] {
            self.harm(mob, amount, damage_type, out);
        }
        self.chill(mob, found.powder_snow, out);
    }

    fn chill(&mut self, mob: &mut Mob, in_snow: bool, out: &mut MobOutput) {
        let before = mob.cold;
        mob.cold = if in_snow && mob.kind.freezes() {
            (before + 1).min(FROZEN)
        } else {
            before.saturating_sub(THAW)
        };
        // Nothing else of it shows: a client lets a frozen mob shake.
        if (before == FROZEN) != (mob.cold == FROZEN) {
            out.broadcast
                .extend(mob.data_payload(vec![mob.cold_entry()]));
        }
        if mob.cold == FROZEN && mob.age.is_multiple_of(FREEZE_EVERY) {
            self.harm(mob, 1.0, DAMAGE_FREEZE, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::{Packet, packet_id};
    use mako_protocol::v774::entities::clientbound::SetEntityMotion;
    use mako_protocol::v774::hud::SoundHolder;
    use mako_protocol::v774::hud::clientbound::{DamageEvent, Sound};
    use mako_protocol::v774::metadata::clientbound::SetEntityData;

    use super::super::Husbandry;
    use super::*;
    use crate::v774::commands::Sky;
    use crate::v774::mob_sounds::COW_HURT;
    use crate::v774::mob_yard::{Yard, damage_types};

    fn cold_sent(payloads: &[Vec<u8>]) -> Vec<i32> {
        payloads
            .iter()
            .filter_map(|payload| SetEntityData::decode(payload).ok())
            .flat_map(|data| data.entries)
            .filter_map(|entry| match entry.value {
                EntityDataValue::Int(cold) if entry.index == COLD_INDEX => Some(cold),
                _ => None,
            })
            .collect()
    }

    const LID: &str = "stone_slab[type=top,waterlogged=true]";

    fn pool(middle: [f64; 3], block: &str) -> Yard {
        let mut yard = Yard::new(middle, &[block, LID]);
        let [x, _, z] = middle.map(|v| v.floor() as i32);
        yard.fill([x - 2, -6, z - 2], [x + 2, -1, z + 2], block);
        yard
    }

    /// Animals, creepers and spiders swim, so nothing with air above it drowns, calves and chicks neither.
    #[test]
    fn nobody_drowns_who_can_come_up() {
        for kind in MobKind::ALL.into_iter().filter(|kind| kind.breathes()) {
            for baby in [false, true] {
                let mut yard = pool([0.5, 0.0, 0.5], "water");
                let name = kind.name().trim_start_matches("minecraft:");
                let id = yard.spawn(name, [0.5, -2.0, 0.5]);
                yard.mobs.list[0].persistent = true;
                if baby && !kind.hostile() {
                    yard.mobs.list[0].farm = Husbandry::wild(0, true);
                }
                for tick in 0..2000 {
                    yard.tick();
                    let mob = yard.mob(id);
                    assert!(
                        mob.health == kind.max_health() && mob.air > 0,
                        "{kind:?}, baby {baby}, tick {tick}: {} health, {} air",
                        mob.health,
                        mob.air
                    );
                }
            }
        }
    }

    #[test]
    fn a_mob_that_nobody_is_near_is_not_hurt() {
        for block in ["lava", "water", "powder_snow"] {
            let mut yard = pool([0.5, 0.0, 0.5], block);
            if block == "water" {
                yard.fill([-2, -1, -2], [2, -1, 2], LID);
            }
            let id = yard.spawn("cow", [0.5, -5.0, 0.5]);
            yard.players[0].position[0] = 150.0;
            for _ in 0..600 {
                yard.tick();
            }
            let cow = yard.mob(id);
            assert_eq!((cow.health, cow.air, cow.cold), (10.0, MAX_AIR, 0));
            yard.players[0].position[0] = 30.0;
            for _ in 0..600 {
                yard.tick();
            }
            assert!(yard.mobs.get(id).is_none(), "{block} spares the cow");
        }
    }

    /// Run 53170736112, `rain`: the fire goes out in every tick and goes on hurting.
    #[test]
    fn rain_puts_out_who_stands_in_fire_and_does_not_help() {
        for (roof, burns) in [(false, 0), (true, FIRE_BURNS)] {
            let mut yard = Yard::new([0.5, 0.0, 0.5], &["fire"]);
            yard.mobs.set_sky(Sky::Rain);
            yard.fill([-1, 0, -1], [1, 0, 1], "fire");
            if roof {
                yard.fill([-2, 3, -2], [2, 3, 2], "stone");
            }
            let id = yard.spawn("zombie", [0.5, 0.0, 0.5]);
            let mut hits = Vec::new();
            for tick in 1..=21 {
                if !damage_types(&yard.tick(), id).is_empty() {
                    hits.push(tick);
                }
                assert_eq!(yard.mob(id).burning, burns, "tick {tick}, roof {roof}");
            }
            assert_eq!(hits, [1, 11, 21]);
        }
    }

    #[test]
    fn a_frozen_mob_shakes_for_everybody_until_it_is_out() {
        let mut yard = pool([0.5, 0.0, 0.5], "powder_snow");
        let id = yard.spawn("zombie", [0.5, -6.0, 0.5]);
        for tick in 1..=200 {
            let sent = cold_sent(&yard.tick().broadcast);
            let expected = if tick == 140 { vec![140] } else { Vec::new() };
            assert_eq!(sent, expected, "tick {tick}");
        }
        assert_eq!(cold_sent(&yard.mobs.announce()), [140]);
        yard.fill([-2, -6, -2], [2, -1, 2], "air");
        assert_eq!(cold_sent(&yard.tick().broadcast), [138]);
        assert!(cold_sent(&yard.mobs.announce()).is_empty());
        for _ in 0..70 {
            yard.tick();
        }
        assert_eq!(yard.mob(id).cold, 0);
    }

    /// Run 53169368915, `packets`: the damage and the sound of the kind, then motion and health.
    #[test]
    fn a_hit_is_told_as_by_the_real_server() {
        let mut yard = Yard::new([0.5, 0.0, 0.5], &["campfire[lit=true]"]);
        yard.fill([0, 0, 0], [0, 0, 0], "campfire");
        let id = yard.spawn("cow", [0.5, 0.0, 0.5]);
        let sent = yard.tick().broadcast;
        let hit = sent
            .iter()
            .position(|payload| DamageEvent::decode(payload).is_ok())
            .unwrap();
        let event = DamageEvent::decode(&sent[hit]).unwrap();
        assert_eq!(
            (event.entity_id, event.source_type_id),
            (id, DAMAGE_CAMPFIRE)
        );
        assert_eq!(
            (event.source_cause_id, event.source_direct_id),
            (None, None)
        );
        assert!(event.source_position.is_none());
        let sound = Sound::decode(&sent[hit + 1]).unwrap();
        assert_eq!(sound.sound, SoundHolder::Registry(COW_HURT));
        let ids: Vec<_> = sent[hit + 2..]
            .iter()
            .filter_map(|payload| packet_id(payload).ok())
            .collect();
        assert_eq!(ids[..2], [SetEntityData::ID, SetEntityMotion::ID]);
    }

    #[test]
    fn fire_gives_experience_only_after_a_players_hit() {
        for struck in [false, true] {
            let mut yard = Yard::new([0.5, 0.0, 0.5], &["fire"]);
            yard.fill([-14, 0, -14], [14, 0, 14], "fire");
            let id = yard.spawn("cow", [0.5, 0.0, 0.5]);
            yard.mobs.list[0].player_hit = struck.then_some(0);
            for _ in 0..120 {
                yard.tick();
            }
            assert!(yard.mobs.get(id).is_none());
            assert_eq!(yard.mobs.orb_count(), usize::from(struck));
        }
    }
}
