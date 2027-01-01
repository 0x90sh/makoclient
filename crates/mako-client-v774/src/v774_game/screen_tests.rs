//! What stays open, and what the server hears of it, when the server closes a screen, opens one
//! over another or moves the player.

use std::net::TcpListener;
use std::thread::JoinHandle;

use mako_protocol::v774::configuration::clientbound::FinishConfiguration;
use mako_protocol::v774::configuration::serverbound::ClientInformation as ConfigInformation;
use mako_protocol::v774::configuration::{Registry, RegistryEntry};
use mako_protocol::v774::entities::LpVec3;
use mako_protocol::v774::entities::clientbound::{EntityEvent, SpawnEntity};
use mako_protocol::v774::entities::serverbound::{Interact, InteractKind};
use mako_protocol::v774::hud::clientbound::{Animate, StatisticEntry, Statistics};
use mako_protocol::v774::login::LoginSuccess;
use mako_protocol::v774::play::clientbound::{GameEvent, Login, Respawn, SetHealth};
use mako_protocol::v774::play::{BlockPos, SpawnInfo};
use mako_protocol::v774::screens::clientbound::{
    OpenSignEditor, ServerLink, ServerLinkLabel, ServerLinks,
};
use mako_protocol::v774::screens::serverbound::UpdateSign;
use mako_protocol::{FrameCodec, Packet};
use serde_json::Value;

use super::second_game_tests::assets;
use super::*;

const WAIT: Duration = Duration::from_secs(10);

/// The frames of one connection: `answer` says what the server sends back to each.
fn serve(
    listener: &TcpListener,
    mut answer: impl FnMut(usize, &[u8]) -> Vec<Vec<u8>>,
) -> Vec<Vec<u8>> {
    let (mut stream, _) = listener.accept().unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let codec = FrameCodec::new();
    let mut frames = Vec::new();
    while let Ok(frame) = codec.read_frame(&mut stream) {
        for packet in answer(frames.len(), &frame) {
            codec.write_frame(&mut stream, &packet).unwrap();
        }
        frames.push(frame);
    }
    frames
}

/// Lets a player in: a frame each of Handshake and Login Start, then Login Acknowledged, the brand
/// and Client Information.
fn let_in(at: usize) -> Vec<Vec<u8>> {
    let success = LoginSuccess {
        uuid: 7,
        name: "Steve".into(),
        properties: Vec::new(),
    };
    match at {
        1 => vec![success.encode().unwrap()],
        _ => Vec::new(),
    }
}

const INFORMATION: usize = 4;

struct Playing {
    game: Game,
    /// The packets after the join.
    server: JoinHandle<Vec<Vec<u8>>>,
    _play: PlaySession,
    _messages: Sender<GameMessage>,
    _root: tempfile::TempDir,
}

/// A game without a window that plays on a server.
fn playing(game_mode: i8) -> Playing {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let server = std::thread::spawn(move || {
        let mut frames = serve(&listener, |at, _| match at {
            INFORMATION => vec![FinishConfiguration.encode().unwrap()],
            _ => let_in(at),
        });
        // The answer to Finish Configuration is the last one of the join.
        frames.split_off(INFORMATION + 2)
    });
    let target = Target::parse(&address, "Steve").unwrap();
    let options = ConnectOptions::default();
    let mut play = v774_join::log_in(&target, &options).unwrap();
    let first = play.next_event(&options).unwrap();
    assert_eq!(first, PlayEvent::Reconfigured);

    let (root, assets) = assets();
    let mut game = Game::hosted(Start::Singleplayer(target), assets).unwrap();
    let (messages, rx) = mpsc::channel();
    game.net = Some(Net {
        rx,
        sender: play.sender(),
        uuid: 7,
        brand: None,
        received: play.received(),
        information: Default::default(),
    });
    game.worlds = None;
    game.singleplayer = false;
    game.local.join(1, game_mode, false);
    game.dimension_name = "minecraft:overworld".into();
    Playing {
        game,
        server,
        _play: play,
        _messages: messages,
        _root: root,
    }
}

/// The screens that are open, by the names the recorder gives them.
fn open(game: &Game) -> Vec<&'static str> {
    let window = game.world.inventory.open_container.is_some();
    let inventory = match (window, game.creative.is_some()) {
        (true, _) => "ContainerScreen",
        (_, true) => "CreativeModeInventoryScreen",
        _ => "InventoryScreen",
    };
    [
        (game.death.screen_open(), "DeathScreen"),
        (game.inventory_open, inventory),
        (game.chat.is_open(), "ChatScreen"),
        (game.pause.is_open(), "PauseScreen"),
        (game.advancements.is_open(), "AdvancementsScreen"),
        (game.server_screens.is_open(), "server"),
    ]
    .into_iter()
    .filter_map(|(open, name)| open.then_some(name))
    .collect()
}

/// The recorded names; the dialogs, books and signs are one to us here, and the loading screen is
/// none.
fn recorded(screen: &str) -> Vec<&str> {
    match screen {
        "" | "LevelLoadingScreen" => Vec::new(),
        "BookEditScreen" | "BookViewScreen" | "SignEditScreen" => vec!["server"],
        name if name.contains("Dialog") => vec!["server"],
        name => vec![name],
    }
}

fn wire<P: Packet>(packet: &Value) -> P {
    let text = packet["wire"].as_str().unwrap();
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect();
    P::decode_body(&mut bytes.as_slice()).unwrap()
}

/// The packets of the server that open, close or move something.
fn receive(game: &mut Game, packet: &Value) {
    let event = match packet["type"].as_str().unwrap() {
        "recv_open_screen" => PlayEvent::OpenScreen(wire(packet)),
        "recv_container_close" => PlayEvent::CloseContainer(wire(packet)),
        "recv_game_event" => PlayEvent::GameEvent(wire::<GameEvent>(packet)),
        "recv_set_health" => PlayEvent::Health(wire::<SetHealth>(packet)),
        "recv_respawn" => {
            let respawn: Respawn = wire(packet);
            if respawn.spawn.dimension != game.dimension_name {
                game.enter_dimension(Dimension::OVERWORLD);
            }
            PlayEvent::Respawn(Box::new(respawn))
        }
        _ => return,
    };
    game.apply(event);
}

type Open = fn(&mut Game);

fn inventory(game: &mut Game) {
    game.open_inventory_screen();
    game.set_grab(false);
}

fn typed(game: &mut Game) {
    game.chat.open("", Instant::now());
    for key in ["h", "i"] {
        game.chat.key(KeyCode::KeyH, Some(key), false, false, false);
    }
    game.set_grab(false);
}

fn pause(game: &mut Game) {
    game.open_pause();
}

fn advancements(game: &mut Game) {
    game.open_advancements(false);
}

fn book(game: &mut Game) {
    game.server_screens
        .open_edit_book(vec![String::new()], 0, "Steve", Instant::now());
    game.screen_opened();
}

fn sign(game: &mut Game) {
    game.apply(PlayEvent::OpenSignEditor(OpenSignEditor {
        pos: BlockPos { x: 0, y: 4, z: 2 },
        front: true,
    }));
}

fn dialog(game: &mut Game) {
    let text = |key: &str, value: &str| (key.to_owned(), Nbt::String(value.into()));
    game.show_dialog(&Nbt::Compound(vec![
        text("type", "minecraft:notice"),
        text("title", "Shop"),
    ]));
}

fn chest(_: &mut Game) {}

/// The recorded screens of each scene from the tick the player opens one until the player does
/// something else, and the closes and signs the real client sent by then.
#[test]
fn a_screen_closes_when_it_does_in_the_real_client() {
    let scenes: &[(&str, Open, i64, i64)] = &[
        ("1.21.11-screens-closed/01_close_own", inventory, 5, 30),
        ("1.21.11-screens-closed/02_close_own_held", inventory, 8, 34),
        ("1.21.11-screens-closed/03_close_creative", inventory, 5, 35),
        ("1.21.11-screens-closed/04_close_chat", typed, 5, 25),
        ("1.21.11-screens-closed/05_close_wrong_id", chest, 0, 35),
        ("1.21.11-screens-closed/06_close_zero_id", chest, 0, 35),
        ("1.21.11-screens-closed/07_close_book", book, 5, 35),
        ("1.21.11-screens-closed/08_close_sign", sign, 6, 40),
        ("1.21.11-screens-closed/10_close_dialog", dialog, 6, 35),
        ("1.21.11-screens-closed/11_close_written_book", book, 9, 38),
        ("1.21.11-screens-closed/20_chat_then_chest", typed, 5, 30),
        ("1.21.11-screens-closed/21_own_then_chest", inventory, 5, 30),
        ("1.21.11-screens-closed/22_book_then_chest", book, 5, 30),
        ("1.21.11-screens-closed/23_sign_then_chest", sign, 7, 30),
        ("1.21.11-screens-closed/30_immediate_own", inventory, 5, 54),
        (
            "1.21.11-screens-closed/31_immediate_creative",
            inventory,
            5,
            54,
        ),
        ("1.21.11-screens-closed/32_immediate_chat", typed, 5, 45),
        ("1.21.11-screens-closed/33_immediate_chest", chest, 0, 54),
        ("1.21.11-screens-closed/34_immediate_book", book, 5, 54),
        ("1.21.11-screens-closed/35_immediate_sign", sign, 6, 54),
        ("1.21.11-screens-closed/36_immediate_dialog", dialog, 9, 54),
        ("1.21.11-screens-closed/90_close_pause", pause, 10, 40),
        (
            "1.21.11-screens-closed/91_close_advancements",
            advancements,
            5,
            35,
        ),
        ("1.21.11-screens-closed/92_pause_then_chest", pause, 5, 30),
        ("1.21.11-screens-closed/93_immediate_pause", pause, 8, 54),
        (
            "1.21.11-screens-closed/94_immediate_advancements",
            advancements,
            8,
            54,
        ),
        (
            "1.21.11-dimension-screens/40_dimension_own",
            inventory,
            30,
            110,
        ),
        (
            "1.21.11-dimension-screens/41_dimension_creative",
            inventory,
            30,
            110,
        ),
        (
            "1.21.11-dimension-screens/42_dimension_chat",
            typed,
            30,
            100,
        ),
        (
            "1.21.11-dimension-screens/43_dimension_chest",
            chest,
            0,
            110,
        ),
        (
            "1.21.11-dimension-screens/44_death_chest_other_dimension",
            chest,
            0,
            110,
        ),
        (
            "1.21.11-dimension-screens/45_death_chest_closed_late",
            chest,
            0,
            70,
        ),
        (
            "1.21.11-dimension-screens/95_dimension_pause",
            pause,
            30,
            110,
        ),
        (
            "1.21.11-dimension-screens/96_dimension_advancements",
            advancements,
            30,
            110,
        ),
    ];
    let mut wrong = Vec::new();
    for &(name, open_screen, from, until) in scenes {
        let traces = concat!(env!("CARGO_MANIFEST_DIR"), "/../mako-difftest/traces");
        let trace = std::fs::read(format!("{traces}/{name}.json")).unwrap();
        let trace: Value = serde_json::from_slice(&trace).unwrap();
        let creative = trace["ticks"][1]["game_mode"] == "CREATIVE";
        let mut playing = playing(i8::from(creative));
        if name.contains("other_dimension") {
            playing.game.dimension_name = "minecraft:the_end".into();
        }
        let (mut windows, mut signs) = (Vec::new(), 0);
        for tick in trace["ticks"].as_array().unwrap() {
            let at = tick["tick"].as_i64().unwrap();
            if !(0..until).contains(&at) {
                continue;
            }
            let game = &mut playing.game;
            if at == from {
                open_screen(game);
            }
            for packet in tick["packets"].as_array().into_iter().flatten() {
                receive(game, packet);
                if packet["type"] == "close_window" {
                    windows.push(packet["window"].as_i64().unwrap());
                }
                if packet["class"] == "ServerboundSignUpdatePacket" {
                    signs += 1;
                }
            }
            let screen = tick["screen"].as_str().unwrap();
            let ours = open(game);
            // The chat waits behind the loading screen.
            let hidden = screen == "LevelLoadingScreen" && ours == ["ChatScreen"];
            if ours != recorded(screen) && !hidden {
                wrong.push(format!("{name} tick {at}: {ours:?}, recorded {screen:?}"));
                break;
            }
        }
        playing.game.net = None;
        let frames = playing.server.join().unwrap();
        let closed: Vec<i64> = frames
            .iter()
            .filter_map(|frame| CloseContainer::decode(frame).ok())
            .map(|close| i64::from(close.container_id))
            .collect();
        if closed != windows {
            wrong.push(format!("{name}: closed {closed:?}, recorded {windows:?}"));
        }
        let written = frames.iter().filter(|f| UpdateSign::decode(f).is_ok());
        if written.count() != signs {
            wrong.push(format!("{name}: recorded {signs} signs"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The chat the server put away has what was typed the next time it opens (the Enter after
/// `04_close_chat`, `20_chat_then_chest` and `42_dimension_chat` sends it), also with the
/// suggestions open.
#[test]
fn what_was_typed_is_back_after_the_server_closed_the_chat() {
    let mut playing = playing(0);
    let game = &mut playing.game;
    typed(game);
    game.apply(PlayEvent::CloseContainer(ClosedContainer {
        container_id: 0,
    }));
    assert!(!game.chat.is_open());
    game.chat.open("", Instant::now());
    let enter = game.chat.key(KeyCode::Enter, None, false, false, false);
    assert_eq!(
        enter.send,
        Some(crate::v774_chat::Send::Message("hi".into()))
    );
}

/// Whether the game took its keys back, as it does with the mouse.
fn walks(game: &mut Game) -> bool {
    game.controls.input().forward
}

#[test]
fn a_window_the_server_closes_leaves_the_mouse_to_another_application() {
    for focused in [true, false] {
        let mut playing = playing(0);
        let game = &mut playing.game;
        inventory(game);
        game.window_activity.event(&WindowEvent::Focused(focused));
        game.track_key(KeyCode::KeyW, true);
        assert!(!walks(game));
        game.apply(PlayEvent::CloseContainer(ClosedContainer {
            container_id: 0,
        }));
        assert!(!game.inventory_open);
        assert_eq!(walks(game), focused);
    }
}

/// Our own menus go like the screens of the game, and the game takes the mouse only when nothing
/// is left.
#[test]
fn a_respawn_closes_the_waypoint_menu() {
    let mut playing = playing(0);
    let game = &mut playing.game;
    game.extras.menu = Some(waypoint_menu(game));
    game.track_key(KeyCode::KeyW, true);
    game.take_mouse_if_free();
    assert!(!walks(game), "the menu is open");
    let respawn = Respawn {
        spawn: overworld(),
        copy_metadata: 0,
    };
    game.apply(PlayEvent::Respawn(Box::new(respawn)));
    assert!(game.extras.menu.is_none());
}

fn overworld() -> SpawnInfo {
    SpawnInfo {
        dimension_type: 0,
        dimension: "minecraft:overworld".into(),
        hashed_seed: 0,
        game_mode: 0,
        previous_game_mode: 0xff,
        debug: false,
        flat: true,
        death: None,
        portal_cooldown: 0,
        sea_level: 63,
    }
}

/// Set in a process of its own: the names come from the game's folder, and the environment says
/// where that is.
const STATISTICS_TEST: &str = "MAKO_STATISTICS_TEST";

/// What the real client shows after a respawn, a second Login and a new configuration (run
/// 53197793301).
#[test]
fn the_statistics_on_the_screen_last_until_the_next_configuration() {
    if std::env::var_os(STATISTICS_TEST).is_none() {
        let dir = tempfile::tempdir().unwrap();
        let reports = dir.path().join("versions").join(VERSION_ID).join("reports");
        std::fs::create_dir_all(&reports).unwrap();
        let names = r#"{
            "minecraft:stat_type": {"entries": {"minecraft:custom": {"protocol_id": 0}}},
            "minecraft:custom_stat": {"entries": {
                "minecraft:deaths": {"protocol_id": 0},
                "minecraft:jump": {"protocol_id": 1}}},
            "minecraft:block": {"entries": {}},
            "minecraft:item": {"entries": {}},
            "minecraft:entity_type": {"entries": {}}}"#;
        std::fs::write(reports.join("registries.json"), names).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg("v774_game::screen_tests::the_statistics_on_the_screen_last_until_the_next_configuration")
            .env(STATISTICS_TEST, "1")
            .env("MAKO_CONFIG_DIR", dir.path())
            .env("MAKO_MINECRAFT_DIR", dir.path())
            .env("RUST_MIN_STACK", "67108864")
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        assert!(log.contains("1 passed"), "{log}");
        return;
    }
    let answer = |game: &mut Game, entries: &[(i32, i32)]| {
        let entries = entries.iter().map(|&(statistic_id, value)| StatisticEntry {
            category_id: 0,
            statistic_id,
            value,
        });
        let entries = entries.collect();
        game.apply(PlayEvent::Statistics(Statistics { entries }));
        game.show_statistics();
        let rows = game.pause.statistics_rows().unwrap();
        let values = rows.iter().map(|(_, value)| value.clone());
        values.collect::<Vec<_>>()
    };
    let mut playing = playing(0);
    let game = &mut playing.game;
    assert_eq!(answer(game, &[(0, 3), (1, 90)]), ["3", "90"]);
    let names = mako_assets::MinecraftDir::locate().unwrap();
    let names = names.registries_report_path(VERSION_ID).unwrap();
    std::fs::remove_file(names).expect("the names are read only once");
    game.apply(PlayEvent::Respawn(Box::new(Respawn {
        spawn: overworld(),
        copy_metadata: 0,
    })));
    assert_eq!(answer(game, &[(1, 95)]), ["3", "95"]);

    let login = Login {
        entity_id: 7,
        hardcore: false,
        world_names: vec!["minecraft:overworld".into()],
        max_players: 20,
        view_distance: 8,
        simulation_distance: 8,
        reduced_debug_info: false,
        respawn_screen: true,
        limited_crafting: false,
        spawn: overworld(),
        enforces_secure_chat: false,
    };
    game.apply(PlayEvent::Joined(Box::new(login.clone())));
    assert_eq!(answer(game, &[(0, 4)]), ["4", "95"]);

    // The first event of every connection.
    game.apply(PlayEvent::Reconfigured);
    game.apply(PlayEvent::Joined(Box::new(login)));
    assert_eq!(answer(game, &[(1, 2)]), ["0", "2"]);
}

/// The menu of the place the player is in: one of another place closes at the next key.
fn waypoint_menu(game: &mut Game) -> mako_client_base::waypoints::WaypointMenu {
    game.update_waypoint_place();
    let scope = game.extras.place.scope().unwrap().clone();
    mako_client_base::waypoints::WaypointMenu::new(scope, "Home", 0)
}

/// W is let go while the menu is open: the player stands still when it closes.
#[test]
fn a_key_let_go_in_the_waypoint_menu_does_not_walk_on() {
    let mut playing = playing(0);
    let game = &mut playing.game;
    game.mod_hud
        .mods
        .config
        .set_enabled(mako_mods::WAYPOINTS, true);
    game.track_key(KeyCode::KeyW, true);
    game.extras.menu = Some(waypoint_menu(game));
    let key = |code, pressed| MenuInput::Key {
        code,
        text: None,
        pressed,
        repeat: false,
    };
    assert!(game.waypoint_input(key(KeyCode::KeyW, false)));
    assert!(game.waypoint_input(key(KeyCode::Escape, true)));
    assert!(game.extras.menu.is_none());
    assert!(!walks(game));
}

#[test]
fn a_transfer_takes_the_links_out_of_the_pause_menu() {
    let mut playing = playing(0);
    let game = &mut playing.game;
    let link = ServerLink {
        label: ServerLinkLabel::Known(0),
        url: "https://example.org".into(),
    };
    game.apply(PlayEvent::ServerLinks(Box::new(ServerLinks {
        links: vec![link],
    })));
    // The second button of the third row.
    let button = |game: &mut Game| {
        game.pause.open();
        let (cursor, size) = ((480.0, 186.0), (854.0, 480.0));
        game.pause
            .press(MouseButton::Left, cursor, size, &mut game.options)
    };
    assert_eq!(button(game), PauseAction::ServerLinks);
    game.leave_for_server("127.0.0.1:1".into());
    assert!(matches!(button(game), PauseAction::OpenUrl(_)));
}

/// The next server hears the settings as they are, not as they were at the first join.
#[test]
fn a_transfer_tells_the_settings_of_now() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        [(); 2].map(|()| {
            let frames = serve(&listener, |at, _| let_in(at));
            let information = frames.get(INFORMATION)?;
            Some(ConfigInformation::decode(information).unwrap())
        })
    });
    let mut target = Target::parse(&format!("127.0.0.1:{port}"), "Steve").unwrap();
    let mut options = ConnectOptions::default();
    let mut play = v774_join::log_in(&target, &options).unwrap();
    let now = ConfigInformation {
        view_distance: 21,
        ..options.client_information.clone()
    };
    let information = Arc::new(Mutex::new(now.clone()));
    let to = ("127.0.0.1".into(), i32::from(port));
    follow_transfer(
        &mut play,
        &mut target,
        &mut options,
        &information,
        to,
        &mut |_| true,
    )
    .unwrap();
    // The configuration begins with the first event asked for.
    let sender = play.sender();
    let reader = std::thread::spawn(move || play.next_event(&options).is_err());
    std::thread::sleep(Duration::from_millis(300));
    sender.close();
    assert!(reader.join().unwrap());
    assert_eq!(server.join().unwrap(), [None, Some(now)]);
}

/// "Scroll Only in Menus" stops the wheel over the hotbar.
#[test]
fn the_wheel_leaves_the_hotbar_alone_when_it_is_kept_for_menus() {
    let mut playing = playing(0);
    let game = &mut playing.game;
    let slot = game.local.selected_slot();
    game.options.scroll_only_in_menus = true;
    game.scroll_hotbar(-1);
    assert_eq!(game.local.selected_slot(), slot);
    game.options.scroll_only_in_menus = false;
    game.scroll_hotbar(-1);
    assert_eq!(game.local.selected_slot(), slot + 1);
}

/// A spectator's wheel changes the flying speed, but over the open spectator menu it picks an entry.
#[test]
fn a_spectator_keeps_the_wheel_for_the_menu_only() {
    let mut playing = playing(GAME_MODE_SPECTATOR);
    let game = &mut playing.game;
    let speed = |game: &Game| game.local.physics().abilities.flying_speed;
    let before = speed(game);
    game.options.scroll_only_in_menus = true;
    game.scroll_hotbar(1);
    assert_eq!(speed(game), before);

    let now = game.toast_clock(Instant::now());
    game.spectator_menu
        .use_selected(&game.world, game.chat.lang(), now);
    let picked = |game: &Game| game.spectator_menu.menu(now).unwrap().0.selected();
    assert_eq!(picked(game), None);
    game.scroll_hotbar(-1);
    assert!(picked(game).is_some());
    assert_eq!(speed(game), before);

    game.spectator_menu.close();
    game.options.scroll_only_in_menus = false;
    game.scroll_hotbar(1);
    assert!(speed(game) > before);
}

/// A game whose server showed a pig (7), a painting (8) and a player (9) next to the player.
fn with_a_pig(playing: &mut Playing) -> &mut Game {
    let game = &mut playing.game;
    let names = ["minecraft:pig", "minecraft:painting", "minecraft:player"];
    let entries = names.map(|id| RegistryEntry {
        id: id.into(),
        data: None,
    });
    let types = Registry {
        id: "minecraft:entity_type".into(),
        entries: entries.to_vec(),
    };
    game.world.registries = RegistryLookups::from_registries(&[types], &[]).unwrap();
    for (entity_id, kind) in [(7, 0), (8, 1), (9, 2)] {
        game.world.entities.spawn(&SpawnEntity {
            entity_id,
            uuid: entity_id as u128,
            kind,
            // Near the player, who stands at 0: particles more than 32 blocks away are not made.
            position: [2.0, 0.0, 0.0],
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: 0,
        });
    }
    game
}

/// The hit particles a tick after `change`.
fn new_particles(game: &mut Game, change: impl FnOnce(&mut Game)) -> usize {
    let own_hits = game.effects.own_hits.clone();
    game.effects.clear();
    game.effects.own_hits = own_hits;
    change(game);
    game.effects.tick_in(|_, _, _| [15, 15], |_, _, _| false);
    game.effects.particles().len()
}

fn hit(game: &mut Game, target: i32) {
    game.outgoing
        .push(Outgoing::Interact(InteractionPacket::Attack(Interact {
            target,
            kind: InteractKind::Attack,
            sneaking: false,
        })));
    game.step_player(0.0, 0.0);
}

/// "Always sharpness" in the Particle Changer mod shows an own hit at once and leaves out the
/// server's packet for it, but not the packet for a crit or for somebody else's hit.
#[test]
fn always_sharpness_shows_every_own_hit_once() {
    let mut playing = playing(0);
    let game = with_a_pig(&mut playing);
    let animate = |game: &mut Game, animation| {
        game.apply(PlayEvent::Animate(Animate {
            entity_id: 7,
            animation,
        }));
    };
    assert_eq!(new_particles(game, |game| hit(game, 7)), 0);

    game.mod_hud.mods.visual.hit_particles.always_sharpness = true;
    assert_eq!(new_particles(game, |game| hit(game, 8)), 0, "a painting");
    assert!(new_particles(game, |game| hit(game, 7)) > 0);
    assert_eq!(new_particles(game, |game| animate(game, 5)), 0);
    assert!(new_particles(game, |game| animate(game, 5)) > 0);
    hit(game, 7);
    assert!(new_particles(game, |game| animate(game, 4)) > 0);
}

#[test]
fn always_show_draws_an_own_crit_once() {
    let mut playing = playing(0);
    let game = with_a_pig(&mut playing);
    game.mod_hud.mods.visual.hit_particles.always_show = true;
    let crit = |game: &mut Game| {
        game.apply(PlayEvent::Animate(Animate {
            entity_id: 7,
            animation: 4,
        }));
    };
    let strike = |game: &mut Game| {
        game.local.note_blow(7, 1.0);
        hit(game, 7);
    };
    assert_eq!(new_particles(game, strike), 0, "no crit on the ground");

    let mut falling = game.local.physics().clone();
    falling.on_ground = false;
    falling.fall_distance = 1.0;
    game.local.replace_physics(falling);
    assert!(new_particles(game, strike) > 0);
    assert_eq!(new_particles(game, crit), 0);
    assert!(new_particles(game, crit) > 0);
}

#[test]
fn a_spectators_click_shows_no_sharpness() {
    let mut playing = playing(GAME_MODE_SPECTATOR);
    let game = with_a_pig(&mut playing);
    game.mod_hud.mods.visual.hit_particles.always_sharpness = true;
    assert_eq!(new_particles(game, |game| hit(game, 7)), 0);
    let sent = PlayEvent::Animate(Animate {
        entity_id: 7,
        animation: 5,
    });
    assert!(new_particles(game, |game| game.apply(sent)) > 0);
}

/// The trade indicator follows the last player hit, until it dies or the player respawns.
#[test]
fn the_trade_indicator_follows_the_player_hit_last() {
    let mut playing = playing(0);
    let game = with_a_pig(&mut playing);
    let target = |game: &Game| {
        let hold = Duration::from_secs(60);
        game.mod_hud.mods.trade.target(hold, Instant::now())
    };
    hit(game, 7);
    assert_eq!(target(game), None, "a pig");
    hit(game, 9);
    assert_eq!(target(game), Some(9));
    let dies = |entity_id| EntityEvent {
        entity_id,
        status: ENTITY_EVENT_DEATH,
    };
    game.apply(PlayEvent::EntityEvent(dies(7)));
    assert_eq!(target(game), Some(9));
    game.apply(PlayEvent::EntityEvent(dies(9)));
    assert_eq!(target(game), None);
    hit(game, 9);
    game.mod_hud.respawned();
    assert_eq!(target(game), None);
}

#[test]
fn a_spectators_click_starts_no_fight() {
    let mut playing = playing(GAME_MODE_SPECTATOR);
    let game = with_a_pig(&mut playing);
    hit(game, 9);
    let hold = Duration::from_secs(60);
    let target = game.mod_hud.mods.trade.target(hold, Instant::now());
    assert_eq!(target, None);
}
