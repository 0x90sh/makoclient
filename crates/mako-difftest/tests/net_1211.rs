//! Protocol 774 (1.21.11) wire format and packet order verified against real-client captures
//! (`net-fixtures.json`, `join.json` and the play captures in `traces/1.21.11-sound`).

use std::error::Error;
use std::fs;
use std::io::BufReader;
use std::net::{Shutdown, TcpListener};
use std::path::Path;
use std::thread;
use std::time::Duration;

use mako_client_v774::v774_player::{LocalPlayer, Outgoing};
use mako_physics_v774::{Aabb, BlockPhysics, CollisionWorld, Input, MovePacket};
use mako_protocol::FrameCodec;
use mako_protocol::crypto::{CipherReader, CipherWriter};
use mako_protocol::packet::{Handshake, NextState, Packet};
use mako_protocol::v774::chunk::UnloadChunk;
use mako_protocol::v774::configuration::{clientbound as config_cb, serverbound as config_sb};
use mako_protocol::v774::entities::clientbound::{
    CloseContainer, EntityEvent, PlayerInfoUpdate, UpdateAttributes, UpdateMobEffect,
};
use mako_protocol::v774::hud::clientbound::{
    ChangeDifficulty, InitializeBorder, ServerData, TickingState, TickingStep,
};
use mako_protocol::v774::login::{
    CookieRequest, CookieResponse, LoginAcknowledged, LoginStart, LoginSuccess,
};
use mako_protocol::v774::metadata::clientbound::SetEntityData;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::{SpawnInfo, clientbound as play_cb, serverbound as play_sb};
use mako_protocol::v774::recipe_book::clientbound::RecipeBookSettings;
use mako_protocol::v774::session::{ConnectOptions, PlayEvent, connect};
use mako_protocol::v774::slot::clientbound::ContainerSetContent;
use serde_json::Value;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const SET: &str = "1.21.11-sound";
const WAIT: Duration = Duration::from_secs(5);

fn read_json(name: &str) -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("traces")
        .join(SET)
        .join(name);
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

fn hex_bytes(hex: &str) -> Result<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return Err(format!("odd hex length: {}", hex.len()).into());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&hex[i..i + 2], 16)?))
        .collect()
}

fn encode_body<P: Packet>(packet: &P) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    packet.encode_body(&mut out)?;
    Ok(out)
}

fn round_trip_body<P: Packet + PartialEq + std::fmt::Debug>(
    raw: &[u8],
    expected: &P,
) -> Result<()> {
    let mut reader = raw;
    let decoded = P::decode_body(&mut reader)?;
    assert!(reader.is_empty(), "trailing bytes after decode");
    assert_eq!(&decoded, expected);
    assert_eq!(encode_body(&decoded)?, raw);
    Ok(())
}

fn decode_whole<P: Packet>(raw: &[u8], name: &str) -> Result<P> {
    let mut reader = raw;
    let packet = P::decode_body(&mut reader)?;
    assert!(
        reader.is_empty(),
        "{name}: {} bytes left over",
        reader.len()
    );
    Ok(packet)
}

/// Every packet fixture recorded directly from vanilla 1.21.11's own stream codecs decodes and
/// re-encodes bit-for-bit across login, configuration and play.
#[test]
fn net_fixtures_match_vanilla_1_21_11() -> Result<()> {
    let fixtures = read_json("net-fixtures.json")?;
    let map = fixtures.as_object().ok_or("net-fixtures object")?;
    let raw = |key: &str| -> Result<Vec<u8>> {
        let hex = map
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("missing fixture {key}"))?;
        hex_bytes(hex)
    };

    let uuid = 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210_u128;
    let url = "https://example.com/pack.zip".to_string();
    let hash = "0123456789abcdef0123456789abcdef01234567".to_string();
    let prompt = Some(Nbt::String("Please accept".into()));

    round_trip_body(&raw("cb_ping")?, &config_cb::Ping { id: -123456 })?;
    round_trip_body(&raw("cb_ping")?, &play_cb::Ping { id: -123456 })?;

    let keep_alive_id = 0x1122_3344_5566_7788_i64;
    round_trip_body(
        &raw("cb_keep_alive")?,
        &config_cb::KeepAlive { id: keep_alive_id },
    )?;
    round_trip_body(
        &raw("cb_keep_alive")?,
        &play_cb::KeepAlive { id: keep_alive_id },
    )?;

    let push_forced = config_cb::AddResourcePack {
        uuid,
        url: url.clone(),
        hash: hash.clone(),
        forced: true,
        prompt,
    };
    round_trip_body(&raw("cb_resource_pack_push")?, &push_forced)?;
    round_trip_body(
        &raw("cb_resource_pack_push")?,
        &play_cb::ResourcePackPush(push_forced),
    )?;

    let push_plain = config_cb::AddResourcePack {
        uuid,
        url,
        hash: String::new(),
        forced: false,
        prompt: None,
    };
    round_trip_body(&raw("cb_resource_pack_push_plain")?, &push_plain)?;
    round_trip_body(
        &raw("cb_resource_pack_push_plain")?,
        &play_cb::ResourcePackPush(push_plain),
    )?;

    let pop_one = config_cb::RemoveResourcePack { uuid: Some(uuid) };
    round_trip_body(&raw("cb_resource_pack_pop")?, &pop_one)?;
    round_trip_body(
        &raw("cb_resource_pack_pop")?,
        &play_cb::ResourcePackPop(pop_one),
    )?;

    let pop_all = config_cb::RemoveResourcePack { uuid: None };
    round_trip_body(&raw("cb_resource_pack_pop_all")?, &pop_all)?;
    round_trip_body(
        &raw("cb_resource_pack_pop_all")?,
        &play_cb::ResourcePackPop(pop_all),
    )?;

    let transfer = config_cb::Transfer {
        host: "play.example.com".into(),
        port: 25570,
    };
    round_trip_body(&raw("cb_transfer")?, &transfer)?;
    round_trip_body(&raw("cb_transfer")?, &play_cb::Transfer(transfer))?;

    let store_cookie = config_cb::StoreCookie {
        key: "mako:token".into(),
        value: vec![1, 2, 3, 4],
    };
    round_trip_body(&raw("cb_store_cookie")?, &store_cookie)?;
    round_trip_body(
        &raw("cb_store_cookie")?,
        &play_cb::StoreCookie(store_cookie),
    )?;

    let cookie_req = CookieRequest {
        key: "mako:token".into(),
    };
    round_trip_body(&raw("cb_cookie_request")?, &cookie_req)?;
    round_trip_body(
        &raw("cb_cookie_request")?,
        &config_cb::CookieRequest(cookie_req.clone()),
    )?;
    round_trip_body(
        &raw("cb_cookie_request")?,
        &play_cb::CookieRequest(cookie_req),
    )?;

    let reason = Nbt::String("Kicked: flying".into());
    round_trip_body(
        &raw("cb_disconnect")?,
        &config_cb::Disconnect {
            reason: reason.clone(),
        },
    )?;
    round_trip_body(&raw("cb_disconnect")?, &play_cb::Disconnect { reason })?;

    round_trip_body(&raw("sb_pong")?, &config_sb::Pong { id: -123456 })?;
    round_trip_body(&raw("sb_pong")?, &play_sb::Pong { id: -123456 })?;

    round_trip_body(
        &raw("sb_keep_alive")?,
        &config_sb::KeepAlive { id: keep_alive_id },
    )?;
    round_trip_body(
        &raw("sb_keep_alive")?,
        &play_sb::KeepAlive { id: keep_alive_id },
    )?;

    let cookie_resp = CookieResponse {
        key: "mako:token".into(),
        value: Some(vec![9, 8, 7]),
    };
    round_trip_body(&raw("sb_cookie_response")?, &cookie_resp)?;
    round_trip_body(
        &raw("sb_cookie_response")?,
        &config_sb::CookieResponse(cookie_resp.clone()),
    )?;
    round_trip_body(
        &raw("sb_cookie_response")?,
        &play_sb::CookieResponse(cookie_resp),
    )?;

    let cookie_resp_none = CookieResponse {
        key: "mako:token".into(),
        value: None,
    };
    round_trip_body(&raw("sb_cookie_response_none")?, &cookie_resp_none)?;
    round_trip_body(
        &raw("sb_cookie_response_none")?,
        &config_sb::CookieResponse(cookie_resp_none.clone()),
    )?;
    round_trip_body(
        &raw("sb_cookie_response_none")?,
        &play_sb::CookieResponse(cookie_resp_none),
    )?;

    for (result, suffix) in [
        (0, "successfully_loaded"),
        (1, "declined"),
        (2, "failed_download"),
        (3, "accepted"),
        (4, "downloaded"),
        (5, "invalid_url"),
        (6, "failed_reload"),
        (7, "discarded"),
    ] {
        let key = format!("sb_resource_pack_{suffix}");
        let bytes = raw(&key)?;
        round_trip_body(&bytes, &config_sb::ResourcePackResponse { uuid, result })?;
        round_trip_body(&bytes, &play_sb::ResourcePackResponse { uuid, result })?;
    }

    Ok(())
}

/// Decodes every implemented wire packet captured in `join.json`, then replays the captured
/// server login, configuration and initial play packets to Mako's `connect` + `PlaySession` and
/// verifies that Mako sends the same packet order and matching wire payloads as vanilla.
#[test]
fn join_packet_order_and_wire_match_vanilla_1_21_11() -> Result<()> {
    let trace = read_json("join.json")?;
    let traffic = trace["traffic"].as_array().ok_or("traffic")?;

    let mut login_finished_wire = None;
    let mut server_brand_wire = None;
    let mut feature_flags_wire = None;
    let mut known_packs_wire = None;
    let mut registries_wire = Vec::new();
    let mut sync_pos_wire = None;
    let mut chunk_batch_finished_wire = None;
    let mut client_brand_wire = None;
    let mut client_info_wire = None;
    let mut client_hello = None;

    let mut decoded = 0usize;
    for p in traffic {
        let Some(hex) = p["wire"].as_str() else {
            continue;
        };
        let raw = hex_bytes(hex)?;
        let dir = p["dir"].as_str().ok_or("dir")?;
        let name = p["name"].as_str().ok_or("name")?;
        let kind = name.strip_prefix("minecraft:").unwrap_or(name);
        match (dir, kind) {
            ("serverbound", "hello") => {
                client_hello = Some(decode_whole::<LoginStart>(&raw, name)?);
                decoded += 1;
            }
            ("clientbound", "login_finished") => {
                let pkt = decode_whole::<LoginSuccess>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                login_finished_wire = Some(raw);
                decoded += 1;
            }
            ("serverbound", "login_acknowledged") => {
                decode_whole::<LoginAcknowledged>(&raw, name)?;
                decoded += 1;
            }
            ("serverbound", "custom_payload") => {
                let pkt = decode_whole::<config_sb::PluginMessage>(&raw, name)?;
                assert_eq!(pkt.channel, "minecraft:brand");
                assert_eq!(encode_body(&pkt)?, raw);
                client_brand_wire = Some(raw);
                decoded += 1;
            }
            ("serverbound", "client_information") => {
                let pkt = decode_whole::<config_sb::ClientInformation>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                client_info_wire = Some(raw);
                decoded += 1;
            }
            ("clientbound", "custom_payload") => {
                let pkt = decode_whole::<config_cb::PluginMessage>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                server_brand_wire = Some(raw);
                decoded += 1;
            }
            ("clientbound", "update_enabled_features") => {
                let pkt = decode_whole::<config_cb::FeatureFlags>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                feature_flags_wire = Some(raw);
                decoded += 1;
            }
            ("clientbound", "select_known_packs") => {
                let pkt = decode_whole::<config_cb::KnownPacks>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                known_packs_wire = Some(raw);
                decoded += 1;
            }
            ("serverbound", "select_known_packs") => {
                let pkt = decode_whole::<config_sb::KnownPacks>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                decoded += 1;
            }
            ("clientbound", "registry_data") => {
                let pkt = decode_whole::<config_cb::RegistryData>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                registries_wire.push(raw);
                decoded += 1;
            }
            ("clientbound", "finish_configuration") => {
                assert!(raw.is_empty());
                decoded += 1;
            }
            ("serverbound", "finish_configuration") => {
                decode_whole::<config_sb::AcknowledgeFinishConfiguration>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "player_position") => {
                let pkt = decode_whole::<play_cb::SyncPosition>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                sync_pos_wire.get_or_insert(raw);
                decoded += 1;
            }
            ("serverbound", "accept_teleportation") => {
                let pkt = decode_whole::<play_sb::ConfirmTeleport>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                decoded += 1;
            }
            ("serverbound", "move_player_pos_rot") => {
                let pkt = decode_whole::<play_sb::MovePlayerPosRot>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                decoded += 1;
            }
            ("serverbound", "move_player_pos") => {
                let pkt = decode_whole::<play_sb::MovePlayerPos>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                decoded += 1;
            }
            ("serverbound", "move_player_status_only") => {
                let pkt = decode_whole::<play_sb::MovePlayerStatusOnly>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                decoded += 1;
            }
            ("serverbound", "client_tick_end") => {
                decode_whole::<play_sb::ClientTickEnd>(&raw, name)?;
                decoded += 1;
            }
            ("serverbound", "player_loaded") => {
                decode_whole::<play_sb::PlayerLoaded>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "chunk_batch_start") => {
                decode_whole::<play_cb::ChunkBatchStart>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "chunk_batch_finished") => {
                let pkt = decode_whole::<play_cb::ChunkBatchFinished>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                chunk_batch_finished_wire.get_or_insert(raw);
                decoded += 1;
            }
            ("serverbound", "chunk_batch_received") => {
                let pkt = decode_whole::<play_sb::ChunkBatchReceived>(&raw, name)?;
                assert_eq!(encode_body(&pkt)?, raw);
                decoded += 1;
            }
            ("clientbound", "change_difficulty") => {
                decode_whole::<ChangeDifficulty>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "player_abilities") => {
                decode_whole::<play_cb::PlayerAbilities>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_held_slot") => {
                decode_whole::<play_cb::SetHeldSlot>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "entity_event") => {
                decode_whole::<EntityEvent>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "recipe_book_settings") => {
                decode_whole::<RecipeBookSettings>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "server_data") => {
                decode_whole::<ServerData>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "player_info_update") => {
                decode_whole::<PlayerInfoUpdate>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "initialize_border") => {
                decode_whole::<InitializeBorder>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_time") => {
                decode_whole::<play_cb::UpdateTime>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_default_spawn_position") => {
                decode_whole::<play_cb::SetDefaultSpawnPosition>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "game_event") => {
                decode_whole::<play_cb::GameEvent>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "ticking_state") => {
                decode_whole::<TickingState>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "ticking_step") => {
                decode_whole::<TickingStep>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_chunk_cache_center") => {
                decode_whole::<play_cb::SetChunkCacheCenter>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "container_set_content") => {
                decode_whole::<ContainerSetContent>(&raw, name)?;
                decoded += 1;
            }
            ("serverbound", "container_close") => {
                decode_whole::<CloseContainer>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_entity_data") => {
                decode_whole::<SetEntityData>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_health") => {
                decode_whole::<play_cb::SetHealth>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_experience") => {
                decode_whole::<play_cb::SetExperience>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_chunk_cache_radius") => {
                decode_whole::<play_cb::SetChunkCacheRadius>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "set_simulation_distance") => {
                decode_whole::<play_cb::SetSimulationDistance>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "update_mob_effect") => {
                decode_whole::<UpdateMobEffect>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "section_blocks_update") => {
                decode_whole::<play_cb::SectionBlocksUpdate>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "forget_level_chunk") => {
                decode_whole::<UnloadChunk>(&raw, name)?;
                decoded += 1;
            }
            ("clientbound", "update_attributes") => {
                decode_whole::<UpdateAttributes>(&raw, name)?;
                decoded += 1;
            }
            _ => {}
        }
    }
    assert!(
        decoded >= 500,
        "only decoded {decoded} packets in join.json"
    );

    // Check the vanilla handshake/config/join serverbound packet sequence in join.json.
    let sb_sequence: Vec<&str> = traffic
        .iter()
        .filter(|p| p["dir"] == "serverbound")
        .filter_map(|p| p["name"].as_str())
        .map(|n| n.strip_prefix("minecraft:").unwrap_or(n))
        .collect();
    assert_eq!(
        &sb_sequence[..9],
        &[
            "hello",
            "login_acknowledged",
            "custom_payload",
            "client_information",
            "select_known_packs",
            "finish_configuration",
            "accept_teleportation",
            "move_player_pos_rot",
            "client_tick_end",
        ]
    );
    let pos_loaded = sb_sequence
        .iter()
        .position(|&n| n == "player_loaded")
        .ok_or("player_loaded in join.json")?;
    let pos_batch = sb_sequence
        .iter()
        .position(|&n| n == "chunk_batch_received")
        .ok_or("chunk_batch_received in join.json")?;
    assert!(pos_batch < pos_loaded);

    // Replay the captured server packets to Mako's real protocol session and check the order and
    // wire encoding of everything Mako emits.
    let hello = client_hello.ok_or("hello")?;
    let login_finished_wire = login_finished_wire.ok_or("login_finished")?;
    let server_brand_wire = server_brand_wire.ok_or("server brand")?;
    let feature_flags_wire = feature_flags_wire.ok_or("feature flags")?;
    let known_packs_wire = known_packs_wire.ok_or("known packs")?;
    let sync_pos_wire = sync_pos_wire.ok_or("player_position")?;
    let chunk_batch_finished_wire = chunk_batch_finished_wire.ok_or("chunk_batch_finished")?;
    let client_brand_wire = client_brand_wire.ok_or("client brand")?;
    let client_info_wire = client_info_wire.ok_or("client info")?;
    assert_eq!(registries_wire.len(), 23);

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let expected_name = hello.name.clone();
    let expected_uuid = hello.uuid;

    let server = thread::spawn(
        move || -> std::result::Result<Vec<(&'static str, Vec<u8>)>, String> {
            let (stream, _) = listener.accept().map_err(|e| e.to_string())?;
            stream
                .set_read_timeout(Some(WAIT))
                .map_err(|e| e.to_string())?;
            let mut reader = CipherReader::new(BufReader::new(
                stream.try_clone().map_err(|e| e.to_string())?,
            ));
            let mut writer = CipherWriter::new(stream);
            let mut codec = FrameCodec::new();
            let mut sent_by_client = Vec::new();

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            let hs = Handshake::decode(&frame).map_err(|e| e.to_string())?;
            if hs.protocol_version != 774 || hs.next_state != NextState::Login {
                return Err(format!("bad handshake: {hs:?}"));
            }
            sent_by_client.push(("handshake", frame));

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            let start = LoginStart::decode(&frame).map_err(|e| e.to_string())?;
            if start.name != expected_name || start.uuid != expected_uuid {
                return Err(format!("bad LoginStart: {start:?}"));
            }
            sent_by_client.push(("hello", frame));

            let send_raw = |codec: &mut FrameCodec,
                            writer: &mut CipherWriter<_>,
                            id: i32,
                            body: &[u8]|
             -> std::result::Result<(), String> {
                let mut payload = Vec::new();
                mako_protocol::codec::write_var_int(&mut payload, id);
                payload.extend_from_slice(body);
                codec
                    .write_frame(writer, &payload)
                    .map_err(|e| e.to_string())
            };

            send_raw(
                &mut codec,
                &mut writer,
                LoginSuccess::ID,
                &login_finished_wire,
            )?;

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            LoginAcknowledged::decode(&frame).map_err(|e| e.to_string())?;
            sent_by_client.push(("login_acknowledged", frame));

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            config_sb::PluginMessage::decode(&frame).map_err(|e| e.to_string())?;
            sent_by_client.push(("custom_payload", frame));

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            config_sb::ClientInformation::decode(&frame).map_err(|e| e.to_string())?;
            sent_by_client.push(("client_information", frame));

            send_raw(
                &mut codec,
                &mut writer,
                config_cb::PluginMessage::ID,
                &server_brand_wire,
            )?;
            send_raw(
                &mut codec,
                &mut writer,
                config_cb::FeatureFlags::ID,
                &feature_flags_wire,
            )?;
            send_raw(
                &mut codec,
                &mut writer,
                config_cb::KnownPacks::ID,
                &known_packs_wire,
            )?;

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            config_sb::KnownPacks::decode(&frame).map_err(|e| e.to_string())?;
            sent_by_client.push(("select_known_packs", frame));

            for reg in &registries_wire {
                send_raw(&mut codec, &mut writer, config_cb::RegistryData::ID, reg)?;
            }
            send_raw(
                &mut codec,
                &mut writer,
                config_cb::FinishConfiguration::ID,
                &[],
            )?;

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            config_sb::AcknowledgeFinishConfiguration::decode(&frame).map_err(|e| e.to_string())?;
            sent_by_client.push(("finish_configuration", frame));

            let login_pkt = play_cb::Login {
                entity_id: 1,
                hardcore: false,
                world_names: vec!["minecraft:overworld".into()],
                max_players: 20,
                view_distance: 16,
                simulation_distance: 12,
                reduced_debug_info: false,
                respawn_screen: true,
                limited_crafting: false,
                spawn: SpawnInfo {
                    dimension_type: 0,
                    dimension: "minecraft:overworld".into(),
                    hashed_seed: 0,
                    game_mode: 0,
                    previous_game_mode: 255,
                    debug: false,
                    flat: false,
                    death: None,
                    portal_cooldown: 0,
                    sea_level: 63,
                },
                enforces_secure_chat: false,
            };
            send_raw(
                &mut codec,
                &mut writer,
                play_cb::Login::ID,
                &encode_body(&login_pkt).map_err(|e| e.to_string())?,
            )?;
            send_raw(
                &mut codec,
                &mut writer,
                play_cb::SyncPosition::ID,
                &sync_pos_wire,
            )?;
            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            play_sb::ConfirmTeleport::decode(&frame).map_err(|e| e.to_string())?;
            sent_by_client.push(("accept_teleportation", frame));

            send_raw(&mut codec, &mut writer, play_cb::ChunkBatchStart::ID, &[])?;
            send_raw(
                &mut codec,
                &mut writer,
                play_cb::ChunkBatchFinished::ID,
                &chunk_batch_finished_wire,
            )?;

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            play_sb::ChunkBatchReceived::decode(&frame).map_err(|e| e.to_string())?;
            sent_by_client.push(("chunk_batch_received", frame));

            let frame = codec.read_frame(&mut reader).map_err(|e| e.to_string())?;
            play_sb::PlayerLoaded::decode(&frame).map_err(|e| e.to_string())?;
            sent_by_client.push(("player_loaded", frame));

            send_raw(
                &mut codec,
                &mut writer,
                play_cb::Disconnect::ID,
                &encode_body(&play_cb::Disconnect {
                    reason: Nbt::String("done".into()),
                })
                .map_err(|e| e.to_string())?,
            )?;
            let _ = writer.get_ref().shutdown(Shutdown::Write);
            Ok(sent_by_client)
        },
    );

    let options = ConnectOptions {
        brand: "fabric".into(),
        client_information: config_sb::ClientInformation {
            view_distance: 16,
            ..config_sb::ClientInformation::default()
        },
        ..ConnectOptions::default()
    };
    let configured = connect("127.0.0.1", port, &hello.name, hello.uuid, None, &options)?;
    assert_eq!(configured.server_brand.as_deref(), Some("fabric"));
    assert_eq!(configured.registries.len(), 23);

    let mut play = configured.play()?;
    let mut events = Vec::new();
    let err = loop {
        match play.next_event(&options) {
            Ok(ev) => events.push(ev),
            Err(err) => break err,
        }
    };
    assert!(matches!(err, mako_protocol::Error::Kicked(ref m) if m == "done"));
    assert!(matches!(events.first(), Some(PlayEvent::Joined(_))));

    let emitted = server
        .join()
        .map_err(|_| "server thread panicked")?
        .map_err(|e| format!("server failed: {e}"))?;
    let order: Vec<&str> = emitted.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        order,
        [
            "handshake",
            "hello",
            "login_acknowledged",
            "custom_payload",
            "client_information",
            "select_known_packs",
            "finish_configuration",
            "accept_teleportation",
            "chunk_batch_received",
            "player_loaded",
        ]
    );
    // Exact wire parity for the configuration brand/client_information/ack packets and
    // accept_teleportation/player_loaded.
    assert_eq!(
        emitted[3].1,
        config_sb::PluginMessage {
            channel: "minecraft:brand".into(),
            data: decode_whole::<config_sb::PluginMessage>(&client_brand_wire, "brand")?.data,
        }
        .encode()?
    );
    assert_eq!(
        emitted[4].1,
        decode_whole::<config_sb::ClientInformation>(&client_info_wire, "client_info")?.encode()?
    );
    assert_eq!(
        emitted[6].1,
        config_sb::AcknowledgeFinishConfiguration.encode()?
    );
    assert_eq!(emitted[9].1, play_sb::PlayerLoaded.encode()?);

    Ok(())
}

struct FlatGround;

impl CollisionWorld for FlatGround {
    fn block_physics(&self, _x: i32, y: i32, _z: i32) -> BlockPhysics {
        if y < 4 {
            BlockPhysics::SOLID
        } else {
            BlockPhysics::AIR
        }
    }

    fn block_boxes(&self, x: i32, y: i32, z: i32, out: &mut Vec<Aabb>) {
        if y < 4 {
            let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
            out.push(Aabb::new(x, y, z, x + 1.0, y + 1.0, z + 1.0));
        }
    }

    fn is_loaded(&self, _chunk_x: i32, _chunk_z: i32) -> bool {
        true
    }
}

/// Checks the in-tick serverbound packet order in the real client captures (teleport confirmation
/// immediately before the position echo; actions/swings before `player_input`, before
/// `move_player_*`, and `client_tick_end` last) and verifies `LocalPlayer` emits the same order.
#[test]
fn tick_packet_order_matches_vanilla_1_21_11() -> Result<()> {
    // 1. Real client per-tick order across join, walk, dig, place, combat, and consume.
    for name in [
        "join",
        "walk_more",
        "dig_dirt",
        "place_dirt",
        "hit_zombie",
        "eat_beef",
    ] {
        let trace = read_json(&format!("{name}.json"))?;
        let traffic = trace["traffic"].as_array().ok_or("traffic")?;

        // Restrict to play traffic (after finish_configuration in join.json).
        let play_start = traffic
            .iter()
            .position(|p| {
                p["dir"] == "serverbound" && p["name"] == "minecraft:finish_configuration"
            })
            .map_or(0, |i| i + 1);
        let sb: Vec<&str> = traffic[play_start..]
            .iter()
            .filter(|p| p["dir"] == "serverbound")
            .filter_map(|p| p["name"].as_str())
            .map(|n| n.strip_prefix("minecraft:").unwrap_or(n))
            .collect();

        // Every `accept_teleportation` is immediately followed by the `move_player_pos_rot` echo
        // (ignoring asynchronous chunk batch acks).
        for (idx, &pkt) in sb.iter().enumerate() {
            if pkt == "accept_teleportation" {
                let echo = sb[idx + 1..]
                    .iter()
                    .copied()
                    .find(|&n| n != "chunk_batch_received");
                assert_eq!(echo, Some("move_player_pos_rot"), "{name} at {idx}: {sb:?}");
            }
        }

        // Split the play serverbound stream by `client_tick_end` (the wire tick delimiter).
        let rank = |pkt: &str| -> Option<u8> {
            match pkt {
                "player_action" | "use_item_on" | "use_item" | "interact" | "swing" => Some(0),
                "player_input" => Some(1),
                "move_player_pos"
                | "move_player_pos_rot"
                | "move_player_rot"
                | "move_player_status_only" => Some(2),
                "client_tick_end" => Some(3),
                _ => None,
            }
        };

        let mut checked_ticks = 0usize;
        let mut current = Vec::new();
        let mut skip_teleport_echo = false;
        for &pkt in &sb {
            if pkt == "accept_teleportation" {
                skip_teleport_echo = true;
                continue;
            }
            if skip_teleport_echo && pkt == "move_player_pos_rot" {
                skip_teleport_echo = false;
                continue;
            }
            current.push(pkt);
            if pkt == "client_tick_end" {
                let mut prev = 0u8;
                for &p in &current {
                    if let Some(r) = rank(p) {
                        assert!(
                            r >= prev,
                            "{name} tick {checked_ticks}: out-of-order {current:?}"
                        );
                        prev = r;
                    }
                }
                current.clear();
                checked_ticks += 1;
            }
        }
        assert!(
            checked_ticks >= 20,
            "{name}: only {checked_ticks} play ticks"
        );
    }

    // 2. Verify Mako's `LocalPlayer` matches: ConfirmTeleport -> MovePlayerPosRot on teleport, and
    // Input -> Move -> ClientTickEnd on movement ticks.
    let join_trace = read_json("join.json")?;
    let sync_hex = join_trace["traffic"]
        .as_array()
        .ok_or("traffic")?
        .iter()
        .find(|p| p["dir"] == "clientbound" && p["name"] == "minecraft:player_position")
        .and_then(|p| p["wire"].as_str())
        .ok_or("player_position wire")?;
    let sync = decode_whole::<play_cb::SyncPosition>(&hex_bytes(sync_hex)?, "player_position")?;

    let mut local = LocalPlayer::new();
    local.join(1, 0, false);
    let mut out = Vec::new();
    local.apply_position(&sync, &mut out);
    assert_eq!(out.len(), 2);
    assert!(matches!(
        out[0],
        Outgoing::ConfirmTeleport(play_sb::ConfirmTeleport { teleport_id }) if teleport_id == sync.teleport_id
    ));
    assert!(matches!(
        out[1],
        Outgoing::Move(MovePacket::PosRot(play_sb::MovePlayerPosRot {
            x,
            y,
            z,
            yaw,
            pitch,
            flags: 0,
        })) if x == sync.position[0]
            && y == sync.position[1]
            && z == sync.position[2]
            && yaw == sync.yaw
            && pitch == sync.pitch
    ));

    out.clear();
    local.advance(
        0.05,
        Input {
            forward: true,
            ..Input::default()
        },
        &FlatGround,
        &mut out,
    );
    let kinds: Vec<&str> = out
        .iter()
        .map(|p| match p {
            Outgoing::Input(_) => "input",
            Outgoing::Move(_) => "move",
            Outgoing::TickEnd(_) => "end",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["input", "move", "end"]);

    Ok(())
}
