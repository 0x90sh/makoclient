//! The owner's pause menu holds the world, and only the world.

use mako_protocol::v774::play::clientbound::{KeepAlive, UpdateTime};

use super::super::guests::Guest as Known;
use super::hostile_tests::{OWNER, Server, config};
use super::*;

const GUEST: u64 = 2;

/// One round of the server's loop; true when the world went on.
fn round(server: &mut Server) -> bool {
    let rests = server.state.rest();
    if !rests {
        server.state.tick();
    }
    !rests
}

type Snapshot = (u64, i64, i64, Vec<[f64; 3]>);

fn snapshot(state: &State) -> Snapshot {
    let mobs = state.mobs.iter().map(|mob| mob.position).collect();
    (state.tick, state.world_age, state.time_of_day, mobs)
}

fn came<P: Packet>(server: &Server) -> usize {
    let is_one = |payload: &Vec<u8>| packet_id(payload).is_ok_and(|id| id == P::ID);
    server.owner.try_iter().filter(is_one).count()
}

#[test]
fn the_pause_menu_stops_the_world_but_not_the_connection() {
    let mut server = Server::owned_by("Owner", 7, config());
    let pause = server.state.config.pause.clone();
    assert!((0..40).all(|_| round(&mut server)));
    let before = snapshot(&server.state);
    assert!(!before.3.is_empty());
    pause.want(true);
    assert!(!pause.stands(), "the server has not heard of it yet");
    // More than half a minute, after which both ends give up a silent connection.
    server.owner.try_iter().for_each(drop);
    assert!(!(0..700).any(|_| round(&mut server)));
    assert!(pause.stands());
    assert_eq!(snapshot(&server.state), before);
    assert!((2..=3).contains(&came::<KeepAlive>(&server)));

    server.send(OWNER, &command("time set 6000"));
    assert_eq!(
        server.state.time_of_day, 6000,
        "the owner is still listened to"
    );
    server.owner.try_iter().for_each(drop);
    pause.want(false);
    assert!((0..40).all(|_| round(&mut server)));
    assert!(!pause.stands());
    assert_eq!(server.state.time_of_day, 6040);
    assert_eq!(came::<UpdateTime>(&server), 2);
}

fn command(command: &str) -> mako_protocol::v774::play::serverbound::ChatCommand {
    mako_protocol::v774::play::serverbound::ChatCommand {
        command: command.into(),
    }
}

#[test]
fn a_guest_keeps_a_paused_world_going() {
    let mut server = Server::owned_by("Owner", 7, config());
    let pause = server.state.config.pause.clone();
    pause.want(true);
    assert!(!round(&mut server));
    let known = Known::new("Guest".into(), None);
    let _guest = server.guest_known(known, GUEST, PlayerMode::Survival, false);
    assert!(round(&mut server), "the guest plays");
    assert!(!pause.stands());
    server.state.handle(Inbound::Close(GUEST));
    assert!(!round(&mut server), "alone again");
    server.state.handle(Inbound::Close(OWNER));
    assert!(round(&mut server), "nobody waits for anything");
}
