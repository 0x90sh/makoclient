use std::collections::BTreeMap;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use mako_protocol::v774::{self, ConnectOptions, PlayEvent};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(host) = args.first() else {
        eprintln!("usage: play <host> [port] [name] [seconds]");
        return ExitCode::from(2);
    };
    let port = args.get(1).and_then(|p| p.parse().ok()).unwrap_or(25565);
    let name = args.get(2).map_or("MakoTest", String::as_str);
    let seconds = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(40);
    let options = ConnectOptions::default();

    let session = match v774::connect(host, port, name, 0, None, &options) {
        Ok(session) => session,
        Err(e) => {
            eprintln!("configuration failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut play = match session.play() {
        Ok(play) => play,
        Err(e) => {
            eprintln!("cannot enter play: {e}");
            return ExitCode::FAILURE;
        }
    };
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut other: BTreeMap<i32, usize> = BTreeMap::new();
    let mut chunks = 0;
    let mut chunk_packets = 0;
    let mut unloads = 0;
    let mut dimension_type = 0;
    let code = loop {
        if Instant::now() > deadline {
            println!("stayed connected for {seconds} s");
            break ExitCode::SUCCESS;
        }
        match play.next_event(&options) {
            Ok(PlayEvent::Joined(login)) => {
                dimension_type = login.spawn.dimension_type;
                println!(
                    "joined: entity {}, {} worlds, view {}, game mode {}, dimension {}",
                    login.entity_id,
                    login.world_names.len(),
                    login.view_distance,
                    login.spawn.game_mode,
                    login.spawn.dimension
                )
            }
            Ok(PlayEvent::Chunk(chunk)) => {
                chunk_packets += 1;
                if (chunk.x, chunk.z) == (0, 0) {
                    describe(&play, dimension_type, &chunk);
                }
            }
            Ok(PlayEvent::Unload(_)) => unloads += 1,
            Ok(PlayEvent::Position(p)) => println!(
                "position {:?} yaw {} pitch {} (teleport {})",
                p.position, p.yaw, p.pitch, p.teleport_id
            ),
            Ok(PlayEvent::Chat {
                text, action_bar, ..
            }) => {
                println!("{}: {text}", if action_bar { "action bar" } else { "chat" });
            }
            Ok(PlayEvent::PlayerChat(c)) => println!("player chat: {}", c.plain_text()),
            Ok(PlayEvent::DisguisedChat(c)) => {
                println!("disguised chat: {}", c.message.plain_text())
            }
            Ok(PlayEvent::ChunkBatch { size, .. }) => chunks += size,
            Ok(PlayEvent::Respawn(r)) => {
                dimension_type = r.spawn.dimension_type;
                println!("respawn: dimension {}", r.spawn.dimension);
            }
            Ok(PlayEvent::Ping(_)) => {}
            Ok(PlayEvent::Reconfigured) => println!("reconfigured"),
            Ok(
                PlayEvent::BlockUpdate(_)
                | PlayEvent::SectionBlocksUpdate(_)
                | PlayEvent::LightUpdate(_)
                | PlayEvent::BlockEntity(_)
                | PlayEvent::ChunkCenter { .. }
                | PlayEvent::ViewDistance(_)
                | PlayEvent::SimulationDistance(_)
                | PlayEvent::SpawnPosition(_)
                | PlayEvent::Time(_)
                | PlayEvent::GameEvent(_)
                | PlayEvent::Abilities(_)
                | PlayEvent::Health(_)
                | PlayEvent::Experience(_)
                | PlayEvent::HeldSlot(_)
                | PlayEvent::SpawnEntity(_)
                | PlayEvent::RemoveEntities(_)
                | PlayEvent::MoveEntityPos(_)
                | PlayEvent::MoveEntityPosRot(_)
                | PlayEvent::MoveEntityRot(_)
                | PlayEvent::RotateHead(_)
                | PlayEvent::SyncEntityPosition(_)
                | PlayEvent::TeleportEntity(_)
                | PlayEvent::EntityMotion(_)
                | PlayEvent::ProjectilePower(_)
                | PlayEvent::EntityEvent(_)
                | PlayEvent::HurtAnimation(_)
                | PlayEvent::Passengers(_)
                | PlayEvent::Attributes(_)
                | PlayEvent::MobEffect(_)
                | PlayEvent::RemoveMobEffect(_)
                | PlayEvent::PlayerInfoUpdate(_)
                | PlayEvent::PlayerInfoRemove(_)
                | PlayEvent::OpenScreen(_)
                | PlayEvent::OpenHorseScreen(_)
                | PlayEvent::CloseContainer(_)
                | PlayEvent::AcknowledgeBlockChange(_)
                | PlayEvent::AttachEntity(_)
                | PlayEvent::VehicleMove(_)
                | PlayEvent::MoveMinecart(_)
                | PlayEvent::Animate(_)
                | PlayEvent::BlockDestruction(_)
                | PlayEvent::BlockEvent(_)
                | PlayEvent::BossEvent(_)
                | PlayEvent::ChangeDifficulty(_)
                | PlayEvent::ClearTitles(_)
                | PlayEvent::DamageEvent(_)
                | PlayEvent::DeleteChat(_)
                | PlayEvent::InitializeBorder(_)
                | PlayEvent::LevelEvent(_)
                | PlayEvent::PongResponse(_)
                | PlayEvent::PlayerCombatKill(_)
                | PlayEvent::PlayerRotation(_)
                | PlayEvent::ResetScore(_)
                | PlayEvent::ServerData(_)
                | PlayEvent::ActionBar(_)
                | PlayEvent::BorderCenter(_)
                | PlayEvent::BorderLerpSize(_)
                | PlayEvent::BorderSize(_)
                | PlayEvent::BorderWarningDelay(_)
                | PlayEvent::BorderWarningDistance(_)
                | PlayEvent::Camera(_)
                | PlayEvent::DisplayObjective(_)
                | PlayEvent::Objective(_)
                | PlayEvent::Team(_)
                | PlayEvent::Score(_)
                | PlayEvent::Subtitle(_)
                | PlayEvent::Title(_)
                | PlayEvent::TitleTimes(_)
                | PlayEvent::Sound(_)
                | PlayEvent::SoundEntity(_)
                | PlayEvent::StopSound(_)
                | PlayEvent::Statistics(_)
                | PlayEvent::CommandCompletions(_)
                | PlayEvent::ChatSuggestions(_)
                | PlayEvent::UpdateTags(_)
                | PlayEvent::TabList(_)
                | PlayEvent::TakeItemEntity(_)
                | PlayEvent::TickingState(_)
                | PlayEvent::TickingStep(_)
                | PlayEvent::ContainerSetContent(_)
                | PlayEvent::ContainerSetData(_)
                | PlayEvent::ContainerSetSlot(_)
                | PlayEvent::Cooldown(_)
                | PlayEvent::SetCursorItem(_)
                | PlayEvent::SetEntityData(_)
                | PlayEvent::SetEquipment(_)
                | PlayEvent::SetPlayerInventory(_)
                | PlayEvent::Commands(_)
                | PlayEvent::ChunkBiomes(_)
                | PlayEvent::CookieRequest(_)
                | PlayEvent::StoreCookie(_)
                | PlayEvent::ResourcePackPush(_)
                | PlayEvent::ResourcePackPop(_)
                | PlayEvent::Transfer(_)
                | PlayEvent::StartConfiguration
                | PlayEvent::PluginMessage(_)
                | PlayEvent::LevelParticles(_)
                | PlayEvent::Explosion(_)
                | PlayEvent::PlayerCombatEnter
                | PlayEvent::PlayerCombatEnd(_)
                | PlayEvent::PlayerLookAt(_)
                | PlayEvent::TrackedWaypoint(_)
                | PlayEvent::MapItemData(_)
                | PlayEvent::DeclareRecipes(_)
                | PlayEvent::MerchantOffers(_)
                | PlayEvent::RecipeBookAdd(_)
                | PlayEvent::RecipeBookRemove(_)
                | PlayEvent::RecipeBookSettings(_)
                | PlayEvent::PlaceGhostRecipe(_)
                | PlayEvent::OpenSignEditor(_)
                | PlayEvent::OpenBook(_)
                | PlayEvent::ShowDialog(_)
                | PlayEvent::ClearDialog
                | PlayEvent::ServerLinks(_)
                | PlayEvent::SelectAdvancementsTab(_)
                | PlayEvent::UpdateAdvancements(_),
            ) => {}
            Ok(PlayEvent::Other(id)) => *other.entry(id).or_default() += 1,
            Err(e) => {
                println!("ended: {e}");
                break ExitCode::FAILURE;
            }
        }
    };
    println!(
        "chunks received in batches: {chunks}, chunk packets: {chunk_packets}, unloads: {unloads}"
    );
    println!("other packets by id: {other:x?}");
    play.close();
    code
}

fn describe(play: &v774::PlaySession, dimension_type: i32, chunk: &v774::chunk::ChunkData) {
    let Some(count) = play.configured().dimension_sections(dimension_type) else {
        println!("chunk 0,0: unknown dimension height");
        return;
    };
    match chunk.sections(count) {
        Ok(sections) => {
            let bottom = &sections[0];
            let layers: Vec<i32> = (0..5).filter_map(|y| bottom.block(0, y, 0)).collect();
            println!(
                "chunk 0,0: {} sections, bottom block count {}, palette {:?}, column 0,0 from the bottom {:?}, block entities {}, sky light arrays {}",
                sections.len(),
                bottom.block_count,
                bottom.blocks.palette,
                layers,
                chunk.block_entities.len(),
                chunk.light.sky.len()
            );
        }
        Err(e) => println!("chunk 0,0: cannot read sections: {e}"),
    }
}
