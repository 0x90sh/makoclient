#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::BufReader;
use std::net::{Shutdown, TcpListener};
use std::thread;
use std::time::Duration;

use mako_client_v774::v774_player::{LocalPlayer, Outgoing};
use mako_protocol::FrameCodec;
use mako_protocol::packet::Packet;
use mako_protocol::v774::configuration::clientbound as config_cb;
use mako_protocol::v774::hud::clientbound::Animate;
use mako_protocol::v774::login::LoginSuccess;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::{SpawnInfo, clientbound as play_cb, serverbound as play_sb};
use mako_protocol::v774::session::{ConnectOptions, PlayEvent, connect};

const ENTITY: i32 = 5;
const WAIT: Duration = Duration::from_secs(10);

fn payload<P: Packet>(packet: &P) -> Vec<u8> {
    packet.encode().unwrap()
}

fn login() -> play_cb::Login {
    play_cb::Login {
        entity_id: ENTITY,
        hardcore: false,
        world_names: vec!["minecraft:the_end".into()],
        max_players: 1,
        view_distance: 0,
        simulation_distance: 0,
        reduced_debug_info: false,
        respawn_screen: true,
        limited_crafting: false,
        spawn: SpawnInfo {
            dimension_type: 0,
            dimension: "minecraft:the_end".into(),
            hashed_seed: 0,
            game_mode: 3,
            previous_game_mode: 255,
            debug: false,
            flat: false,
            death: None,
            portal_cooldown: 0,
            sea_level: 63,
        },
        enforces_secure_chat: false,
    }
}

#[test]
fn a_busy_game_loop_holds_back_every_answer_but_the_chunk_batch() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let codec = FrameCodec::new();
        let mut read = || codec.read_frame(&mut reader).unwrap();
        let mut send = |payload: Vec<u8>| {
            codec.write_frame(&mut stream, &payload).unwrap();
        };
        read();
        read();
        let success = LoginSuccess {
            uuid: 0,
            name: "Tester".into(),
            properties: Vec::new(),
        };
        send(payload(&success));
        for _ in 0..3 {
            read();
        }
        let cookie = config_cb::StoreCookie {
            key: "fixture:a".into(),
            value: vec![7; 12],
        };
        send(payload(&cookie));
        send(payload(&config_cb::FinishConfiguration));
        read();
        send(payload(&login()));
        let abilities = play_cb::PlayerAbilities {
            flags: 3,
            flying_speed: 0.0,
            walking_speed: 0.0,
        };
        send(payload(&abilities));
        let teleport = play_cb::SyncPosition {
            teleport_id: 0,
            position: [8.5, 400.0, 8.5],
            motion: [0.0; 3],
            yaw: 71000.0,
            pitch: -172.0,
            relative: 0,
        };
        send(payload(&teleport));
        let swing = Animate {
            entity_id: ENTITY,
            animation: 0,
        };
        send(payload(&swing));
        send(payload(&play_cb::SetHeldSlot { slot: 9 }));
        send(payload(&play_cb::ChunkBatchFinished { size: 0 }));
        let request = mako_protocol::v774::login::CookieRequest {
            key: "fixture:a".into(),
        };
        send(payload(&play_cb::CookieRequest(request)));
        let answers: Vec<Vec<u8>> = (0..5).map(|_| read()).collect();
        let bye = play_cb::Disconnect {
            reason: Nbt::String("done".into()),
        };
        send(payload(&bye));
        let _ = stream.shutdown(Shutdown::Write);
        answers
    });

    let options = ConnectOptions::default();
    let session = connect("127.0.0.1", port, "Tester", 0, None, &options).unwrap();
    let mut play = session.play().unwrap();
    play.reply_from_caller();
    let sender = play.sender();
    let mut local = LocalPlayer::new();
    let mut out: Vec<Outgoing> = Vec::new();
    let mut events = Vec::new();
    loop {
        let event = play.next_event(&options).unwrap();
        let last = matches!(event, PlayEvent::CookieRequest(_));
        events.push(event);
        if last {
            break;
        }
    }
    for event in events {
        if let PlayEvent::Joined(login) = &event {
            local.log_in(login.entity_id, login.spawn.game_mode, login.hardcore);
            local.begin_loading();
            continue;
        }
        local.apply_event(&event, &mut out);
        for packet in out.drain(..) {
            packet.send(&sender).unwrap();
        }
    }
    while play.next_event(&options).is_ok() {}

    let answers = server.join().unwrap();
    let ids: Vec<u8> = answers.iter().map(|answer| answer[0]).collect();
    assert_eq!(ids, [0x0a, 0x00, 0x1e, 0x3c, 0x14]);
    let moved = play_sb::MovePlayerPosRot::decode(&answers[2]).unwrap();
    assert_eq!((moved.yaw, moved.pitch, moved.flags), (71000.0, -90.0, 0));
    assert_eq!(
        answers[0],
        payload(&play_sb::ChunkBatchReceived {
            chunks_per_tick: 3.5
        })
    );
    let cookie = play_sb::CookieResponse::decode(&answers[4]).unwrap();
    assert_eq!(cookie.0.value, Some(vec![7; 12]));
}
