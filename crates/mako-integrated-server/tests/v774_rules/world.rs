//! The rules about time, weather, sleeping and what appears by itself.

use mako_integrated_server::v774::{EntityIds, MobKind};
use mako_protocol::v774::entities::serverbound::UseItemOn;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound as play_cb;

use crate::harness::*;

fn time_of_day(client: &Client) -> i64 {
    // Whoever slept has not read their own lines yet.
    let said = all::<play_cb::SystemChat>(&client.run("time query daytime"));
    let line = said
        .iter()
        .find(|line| plain(&line.content).contains("commands.time.query"));
    let Some(Nbt::List(with)) = line.and_then(|line| line.content.get("with")) else {
        panic!("no time: {said:?}");
    };
    plain(&with[0])
        .trim_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap()
}

#[test]
fn time_stands_still_without_advance_time() {
    with_rules(&["advance_time false"], |_, client| {
        client.run("time set 5000");
        let came = client.wait(2.5);
        assert_eq!(time_of_day(client), 5000);
        let told = all::<play_cb::UpdateTime>(&came);
        assert!(!told.is_empty(), "the world's age still goes out");
        for time in &told {
            assert_eq!((time.time_of_day, time.tick_day_time), (5000, false));
        }
        assert!(
            told.windows(2)
                .all(|two| two[0].world_age < two[1].world_age)
        );
        client.run("gamerule advance_time true");
        let came = client.wait(1.5);
        assert!(time_of_day(client) > 5000);
        assert!(
            all::<play_cb::UpdateTime>(&came)
                .last()
                .unwrap()
                .tick_day_time
        );
    });
}

/// Rain for two seconds goes on for ever when the weather stands still.
#[test]
fn weather_stays_without_advance_weather() {
    const END_RAIN: u8 = 2;
    for (rule, ends) in [
        ("advance_weather true", true),
        ("advance_weather false", false),
    ] {
        with_rules(&[rule], |_, client| {
            client.run("weather rain 2s");
            let came = client.wait(4.0);
            let ended = all::<play_cb::GameEvent>(&came)
                .iter()
                .any(|event| event.reason == END_RAIN);
            assert_eq!(ended, ends, "{rule}");
        });
    }
}

fn lie_down(client: &Client, x: i32) {
    client.run(&format!(
        "setblock {x} {FLOOR} 1 red_bed[facing=south,part=foot]"
    ));
    client.run(&format!(
        "setblock {x} {FLOOR} 2 red_bed[facing=south,part=head]"
    ));
    client.run(&format!("tp {x}.5 {FLOOR} -0.5"));
    client.send(&UseItemOn {
        hand: 0,
        location: BlockPos { x, y: FLOOR, z: 1 },
        direction: 1,
        cursor: [0.5, 0.5, 0.5],
        inside_block: false,
        world_border_hit: false,
        sequence: 1,
    });
}

/// One of two players sleeps in a thunderstorm at 14000: the time afterwards, the
/// lines above the hotbar of the other one and whether the rain ends.
fn one_of_two_sleeps(rules: &[&str]) -> (i64, Vec<String>, bool) {
    const END_RAIN: u8 = 2;
    with_rules(rules, |server, client| {
        let other = Client::join(server, "Other", 8);
        client.run("difficulty peaceful");
        client.run("weather thunder 10000s");
        client.run("time set 14000");
        // The thunder needs five seconds to come up.
        other.wait(5.5);
        lie_down(client, 3);
        // The night is over after five seconds, and the rain is heard of no more four seconds later.
        let came = other.wait(11.0);
        let bar = all::<play_cb::SystemChat>(&came)
            .iter()
            .filter(|line| line.action_bar)
            .map(|line| plain(&line.content))
            .collect();
        let ends = all::<play_cb::GameEvent>(&came)
            .iter()
            .any(|event| event.reason == END_RAIN);
        (time_of_day(client), bar, ends)
    })
}

/// Recorded with three players and 14 shares: as many as the share, rounded up, and at least one.
#[test]
fn a_share_of_the_players_ends_the_night() {
    for (share, over, says) in [
        (100, false, "sleep.players_sleeping"),
        (51, false, "sleep.players_sleeping"),
        (50, true, "sleep.skipping_night"),
        (0, true, "sleep.skipping_night"),
        (101, false, "sleep.not_possible"),
    ] {
        let rule = format!("players_sleeping_percentage {share}");
        let (time, bar, clear) = one_of_two_sleeps(&[&rule]);
        assert_eq!(time < 12_000, over, "{share}: {time}");
        assert_eq!(clear, over, "{share}: the weather");
        assert!(bar.len() == 1 && bar[0].contains(says), "{share}: {bar:?}");
    }
}

/// Recorded: who slept long enough gets up, but only what may move on moves on.
#[test]
fn a_night_ends_only_as_far_as_time_and_weather_may() {
    let half = "players_sleeping_percentage 50";
    let (time, _, clear) = one_of_two_sleeps(&[half, "advance_time false"]);
    assert_eq!((time, clear), (14_000, true));
    let (time, _, clear) = one_of_two_sleeps(&[half, "advance_weather false"]);
    assert!(time < 12_000 && !clear, "{time} {clear}");
}

/// How many mobs come into a dark flat world within fifteen seconds, monsters and animals.
fn spawned(rules: &[&str]) -> (usize, usize) {
    with_rules(rules, |_, client| {
        client.run("gamemode creative");
        client.run("time set 14000");
        // Away from the animals that were there before the rules were typed.
        client.run("tp 2000 -60 2000");
        client.answers();
        let came = client.wait(15.0);
        let ids = EntityIds::default();
        let count = |monsters: bool| {
            let kinds = MobKind::ALL
                .into_iter()
                .filter(|kind| kind.hostile() == monsters)
                .map(|kind| ids.mob(kind));
            kinds.map(|kind| came_in(&came, kind)).sum::<usize>()
        };
        (count(true), count(false))
    })
}

/// Recorded in 6000 ticks of night: 72 monsters and 12 animals; only 12 animals; nothing at all.
#[test]
fn mobs_come_only_as_far_as_the_rules_let_them() {
    let (monsters, _) = spawned(&[]);
    assert!(monsters > 0);
    assert_eq!(spawned(&["spawn_mobs false"]), (0, 0));
    assert_eq!(spawned(&["spawn_monsters false"]).0, 0);
}
