use mako_protocol::packet::Packet;
use mako_protocol::v774::entities::clientbound::RemoveEntities;
use mako_protocol::v774::hud::clientbound::TakeItemEntity;

use super::*;
use crate::v774::save::{MAX_SAVED_ORBS, SavedOrbV774};

#[test]
fn a_death_orb_carries_the_points() {
    let mut mobs = quiet();
    let packets = mobs.drop_experience([0.5, 64.0, 0.5], 42);
    assert_eq!(packets.len(), 2 * mobs.orb_count(), "spawn and value data");
    assert_eq!(points(&mobs), 42);
    assert!(mobs.drop_experience([0.5, 64.0, 0.5], 0).is_empty());
}

#[test]
fn orbs_fly_to_the_player_and_give_experience() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let (id, _) = mobs.spawn(MobKind::Zombie, [0.5, ground, 0.5], 0.0);
    let mut swing = attacker(100);
    swing.position[1] = ground;
    mobs.player_attack(id, swing, 30.0, 1.6, &fx.items);
    assert_eq!(points(&mobs), 5);
    let players = [player([4.5, ground, 0.5])];
    let mut out = MobOutput::default();
    for _ in 0..80 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    let taken: i32 = out.experience.iter().map(|(_, points)| points).sum();
    assert_eq!(taken, 5, "a zombie is worth 5 points");
    assert_eq!(mobs.orb_count(), 0);
    assert!(ids(&out.broadcast).contains(&TakeItemEntity::ID));
}

#[test]
fn the_oldest_orbs_are_left_out_when_there_are_too_many() {
    let items = Fixture::new().items;
    let saved: Vec<SavedOrbV774> = (1..=MAX_SAVED_ORBS as u32 + 1)
        .rev()
        .map(|age| SavedOrbV774 {
            position: [0.5, 64.0, 0.5],
            velocity: [0.01, -0.02, 0.03],
            value: 3,
            count: 2,
            age,
            health: 5,
        })
        .collect();
    let mut mobs = quiet();
    mobs.restore_orbs(&saved);
    assert_eq!(mobs.to_saved(&items).orbs, saved[1..]);
}

/// Of 250 times 3 points at one place, while nothing moved, the real server let 168 join (run
/// 53170707857). 172 are expected, 6 more or less, when the numbers of the orbs fall into any of the
/// 40 groups because other entities take some in between.
#[test]
fn orbs_of_one_place_become_one_as_often_as_the_real_ones() {
    let mut mobs = quiet();
    let born: usize = (0..250)
        .map(|_| {
            mobs.next_id += (mobs.rng().unit() * 40.0) as i32;
            mobs.drop_experience([0.5, 64.0, 0.5], 3).len() / 2
        })
        .sum();
    assert!((154..=190).contains(&(250 - born)), "{born} orbs");
    assert_eq!(mobs.orb_count(), born);
    assert_eq!(points(&mobs), 750);
}

/// Forty orbs of all groups: a new one joined at 0.70 aside and not at 0.75, up to 0.45 above it and
/// not at 0.50, down to 0.95 below and not at 1.00 (run 53170707857).
#[test]
fn an_orb_joins_only_what_is_near() {
    for (off, joins) in [
        ([0.70, 0.0, 0.0], true),
        ([0.75, 0.0, 0.0], false),
        ([0.0, 0.0, -0.70], true),
        ([0.0, 0.0, -0.75], false),
        ([0.0, 0.45, 0.0], true),
        ([0.0, 0.50, 0.0], false),
        ([0.0, -0.95, 0.0], true),
        ([0.0, -1.0, 0.0], false),
    ] {
        let place = [0.0, 64.0, 0.0];
        let mut mobs = quiet();
        while mobs.orb_count() < 40 {
            mobs.drop_experience([0, 1, 2].map(|axis| place[axis] + off[axis]), 7);
            let last = mobs.orbs.len() - 1;
            mobs.orbs[last].id = last as i32;
        }
        let packets = mobs.drop_experience(place, 7);
        assert_eq!(packets.is_empty(), joins, "{off:?}");
        let other_value = mobs.drop_experience(place, 3);
        assert!(!other_value.is_empty());
    }
}

/// Every one of the 168 went to the oldest of its group (run 53170707857).
#[test]
fn an_orb_joins_the_oldest_of_its_group() {
    let mut mobs = quiet();
    let old = SavedOrbV774 {
        position: [0.5, 64.0, 0.5],
        velocity: [0.0; 3],
        value: 3,
        count: 1,
        age: 50,
        health: 5,
    };
    // Two of each group. The younger ones are nearer.
    for near in [0.3, 0.0] {
        let [x, y, z] = old.position;
        let position = [x + near, y, z];
        mobs.restore_orbs(&[SavedOrbV774 { position, ..old }; 40]);
    }
    for _ in 0..400 {
        assert!(mobs.drop_experience(old.position, 3).is_empty());
    }
    let pieces = |orbs: &[Orb]| -> u32 { orbs.iter().map(|orb| orb.count).sum() };
    assert_eq!(pieces(&mobs.orbs[..40]), 440);
    assert_eq!(pieces(&mobs.orbs[40..]), 40);
}

#[test]
fn a_full_world_loses_no_points() {
    let mut mobs = quiet();
    for n in 0..5000 {
        mobs.drop_experience([f64::from(n) * 2.0, 64.0, 0.0], 1);
    }
    mobs.drop_experience([0.0; 3], 5000);
    assert_eq!(points(&mobs), 10_000);
    let items = Fixture::new().items;
    let saved = mobs.to_saved(&items);
    assert!(saved.orbs.len() <= MAX_SAVED_ORBS);
    let mut back = quiet();
    back.restore(&saved, &items);
    assert_eq!(points(&back), 10_000);
}

/// An orb that lies on the ground.
fn lying(ground: f64, x: f64, count: u32) -> SavedOrbV774 {
    SavedOrbV774 {
        position: [x, ground, 0.5],
        velocity: [0.0; 3],
        value: 3,
        count,
        age: 50,
        health: 5,
    }
}

/// An orb with a count of 6 was taken in ticks 0, 2, 4, 6, 8 and 10 of the real server, and two players
/// at one place took one each in every second tick (run 53170707857).
#[test]
fn players_take_piece_after_piece() {
    for players in [1, 2] {
        let mut fx = Fixture::new();
        let ground = fx.surface();
        let mut mobs = quiet();
        mobs.restore_orbs(&[lying(ground, 0.5, 6 * players as u32)]);
        let all: Vec<PlayerRef> = (1..=players)
            .map(|peer| PlayerRef {
                peer,
                entity_id: peer as i32,
                // Who is in Creative takes them as well.
                targetable: false,
                ..player([0.5, ground, 0.5])
            })
            .collect();
        for tick in 0..14 {
            let mut out = MobOutput::default();
            fx.tick(&mut mobs, &all, 6000, &mut out);
            let real: Vec<(u64, i32)> = match tick {
                0 | 2 | 4 | 6 | 8 | 10 => all.iter().map(|player| (player.peer, 3)).collect(),
                _ => Vec::new(),
            };
            assert_eq!(out.experience, real, "tick {tick}");
            let gone = ids(&out.broadcast).contains(&RemoveEntities::ID);
            assert_eq!(gone, tick == 10, "tick {tick}");
        }
        assert_eq!(mobs.orb_count(), 0);
    }
}

/// On the real server two orbs 0.95 apart joined and two 1.00 apart did not.
#[test]
fn orbs_near_each_other_join_in_their_first_tick() {
    for (apart, left) in [(0.95, 1), (1.0, 2)] {
        let mut fx = Fixture::new();
        let ground = fx.surface();
        let mut mobs = quiet();
        mobs.restore_orbs(&[lying(ground, 0.5, 2)]);
        mobs.next_id += 39;
        let younger = SavedOrbV774 {
            age: 7,
            ..lying(ground, 0.5 + apart, 3)
        };
        mobs.restore_orbs(&[younger]);
        let older = mobs.orbs[0].id;
        let players = [player([40.5, ground, 0.5])];
        fx.tick(&mut mobs, &players, 6000, &mut MobOutput::default());
        assert_eq!(mobs.orb_count(), left, "{apart}");
        assert_eq!(mobs.orbs[0].id, older);
        assert_eq!(points(&mobs), 15);
        let age = if left == 1 { 8 } else { 51 };
        assert_eq!(mobs.orbs[0].age, age, "the smaller one, and a tick more");
    }
}

/// Two heaps that drifted together were in reach from tick 14 and joined in tick 21 (run 53174494883).
#[test]
fn orbs_that_meet_later_join_when_they_look() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let rolling = SavedOrbV774 {
        velocity: [0.12, 0.0, 0.0],
        ..lying(ground, 0.5, 1)
    };
    mobs.restore_orbs(&[rolling]);
    mobs.next_id += 39;
    mobs.restore_orbs(&[lying(ground, 1.7, 1)]);
    let players = [player([40.5, ground, 0.5])];
    for tick in 1..=21 {
        fx.tick(&mut mobs, &players, 6000, &mut MobOutput::default());
        assert_eq!(
            mobs.orb_count(),
            if tick < 21 { 2 } else { 1 },
            "tick {tick}"
        );
    }
}

/// With a simulation distance of 5 an orb 119 blocks away had not aged after 100 ticks, and one 72
/// blocks away had (run 53168766877).
#[test]
fn an_orb_waits_where_nobody_is() {
    let mut fx = Fixture::new();
    let ground = fx.surface();
    let mut mobs = quiet();
    let [far, near] = [119.5, 72.5].map(|x| SavedOrbV774 {
        velocity: [0.1, 0.2, 0.0],
        ..lying(ground, x, 1)
    });
    mobs.restore_orbs(&[far, near]);
    let players = [PlayerRef {
        radius: 5,
        ..player([0.5, ground, 0.5])
    }];
    let mut out = MobOutput::default();
    for _ in 0..100 {
        fx.tick(&mut mobs, &players, 6000, &mut out);
    }
    let items = &fx.items;
    let orbs = mobs.to_saved(items).orbs;
    assert_eq!(orbs[0], far);
    assert_eq!(orbs[1].age, 150);
}
