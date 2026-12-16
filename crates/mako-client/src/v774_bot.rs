//! A headless 1.21.11 player that follows a route file, for the anticheat tests.
//!
//! It joins a server, keeps a world and the same `LocalPlayer` the windowed game uses,
//! and feeds one route frame into it every 50 ms, so the packets on the wire are the
//! ones the real client sends. The route format is the one of the 1.8.9 bot
//! (`bot::route`); `chat` lines starting with `/` are sent as commands.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use mako_assets::MinecraftDir;
use mako_physics_v774::{BlockPhysicsTable, Input, MovePacket, WorldCollider};
use mako_protocol::v774::PlayEvent;
use mako_protocol::v774::play::serverbound::{
    CLIENT_COMMAND_RESPAWN, ClientCommand, MovePlayerPos, MovePlayerStatusOnly,
};
use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry, World};

use crate::bot::route::{Frame, Route};
use crate::net::Target;
use crate::v774_game::{NetMessage, VERSION_ID, spawn_network};
use crate::v774_join;
use crate::v774_player::{LocalPlayer, Outgoing, pick_targets};

const TICK: Duration = Duration::from_millis(50);
const SETTLE_TICKS: u32 = 60;
const MOUSE_DEGREES_PER_COUNT: f32 = 0.15;
const SENSITIVITY: f32 = 0.5;
const ENTITY_PLAYER: &str = "minecraft:player";
const TARGET_BODY_HEIGHT: f64 = 1.0;

struct Data {
    registry: BlockRegistry,
    physics: BlockPhysicsTable,
}

fn load_data() -> Result<Data> {
    let dir = MinecraftDir::locate().context("cannot find the Minecraft folder")?;
    let report = dir.blocks_report_path(VERSION_ID).with_context(|| {
        format!("no blocks report for {VERSION_ID} (set MAKO_MINECRAFT_DIR to a folder with versions/{VERSION_ID}/reports)")
    })?;
    let registry = BlockRegistry::from_file(&report)
        .map_err(|error| anyhow!("cannot read the blocks report: {error}"))?;
    let _items = dir
        .items_report_path(VERSION_ID)
        .map(|path| ItemRegistry::from_file(&path))
        .transpose()
        .map_err(|error| anyhow!("cannot read the items report: {error}"))?;
    Ok(Data {
        physics: BlockPhysicsTable::new(&registry),
        registry,
    })
}

fn wrap_degrees(mut degrees: f32) -> f32 {
    while degrees > 180.0 {
        degrees -= 360.0;
    }
    while degrees < -180.0 {
        degrees += 360.0;
    }
    degrees
}

/// Whole mouse counts for a turn, like a real mouse at the default sensitivity.
fn mouse_step() -> f32 {
    let f = SENSITIVITY * 0.6 + 0.2;
    MOUSE_DEGREES_PER_COUNT * f * f * f * 8.0
}

fn counts(degrees: f32) -> f32 {
    (degrees / mouse_step()).round()
}

struct Bot {
    world: World,
    local: LocalPlayer,
    outgoing: Vec<Outgoing>,
    name: String,
    attack_down: bool,
    use_down: bool,
    ready_ticks: u32,
    chunks: usize,
    trace: bool,
    late_confirm: bool,
    held_echo: Option<(Instant, Outgoing)>,
}

impl Bot {
    fn nearest_other_player(&self) -> Option<[f64; 3]> {
        let me = self.local.position();
        self.world
            .entities
            .iter()
            .filter(|entity| {
                entity.id != self.local.entity_id()
                    && self.world.registries.entity_type_name(entity.kind) == Some(ENTITY_PLAYER)
            })
            .map(|entity| entity.position)
            .min_by(|a, b| {
                let da = (a[0] - me[0]).powi(2) + (a[2] - me[2]).powi(2);
                let db = (b[0] - me[0]).powi(2) + (b[2] - me[2]).powi(2);
                da.total_cmp(&db)
            })
    }

    fn steer(&mut self, frame: &Frame) {
        let (yaw, pitch) = (self.local.yaw(), self.local.pitch());
        let (mut want_yaw, mut want_pitch) = (None, None);
        if frame.aim {
            if let Some(at) = self.nearest_other_player() {
                let eye = self.local.eye();
                let dx = at[0] - eye.x;
                let dy = at[1] + TARGET_BODY_HEIGHT - eye.y;
                let dz = at[2] - eye.z;
                want_yaw = Some((-dx).atan2(dz).to_degrees() as f32);
                want_pitch = Some(-(dy.atan2(dx.hypot(dz)).to_degrees() as f32));
            }
        } else {
            want_yaw = frame.yaw;
            want_pitch = frame.pitch;
        }
        let mut yaw_delta = frame.turn;
        if let Some(target) = want_yaw {
            yaw_delta += wrap_degrees(target - yaw);
        }
        let pitch_delta = want_pitch.map_or(0.0, |target| target - pitch);
        if yaw_delta == 0.0 && pitch_delta == 0.0 {
            return;
        }
        let step = mouse_step();
        self.local
            .turn(counts(yaw_delta) * step, counts(pitch_delta) * step);
    }

    fn apply(&mut self, event: PlayEvent) {
        if self.trace {
            match &event {
                PlayEvent::Position(sync) => log::info!("bot recv position {sync:?}"),
                PlayEvent::PlayerRotation(rotation) => log::info!("bot recv rotation {rotation:?}"),
                PlayEvent::Abilities(abilities) => log::info!("bot recv abilities {abilities:?}"),
                PlayEvent::Health(health) => log::info!("bot recv health {health:?}"),
                _ => {}
            }
        }
        if self.late_confirm
            && let PlayEvent::Position(sync) = &event
        {
            self.outgoing.push(Outgoing::ConfirmTeleport(
                mako_protocol::v774::play::serverbound::ConfirmTeleport {
                    teleport_id: sync.teleport_id,
                },
            ));
        }
        if let PlayEvent::EntityMotion(motion) = &event {
            self.world.entities.set_velocity(motion);
        }
        if self.local.apply_event(&event, &mut self.outgoing) {
            return;
        }
        match event {
            PlayEvent::Joined(login) => {
                log::info!("joined 1.21.11: entity {}", login.entity_id);
                self.local
                    .join(login.entity_id, login.spawn.game_mode, login.hardcore);
            }
            PlayEvent::Respawn(respawn) => {
                let entity_id = self.local.entity_id();
                let hardcore = self.local.hardcore();
                self.local
                    .join(entity_id, respawn.spawn.game_mode, hardcore);
            }
            PlayEvent::Chunk(chunk) => {
                if self.world.load_chunk(&chunk).is_ok() {
                    self.chunks += 1;
                }
            }
            PlayEvent::Unload(unload) => {
                self.world.unload(unload.x, unload.z);
            }
            PlayEvent::BlockUpdate(update) => {
                let _ = self.world.apply_block_update(&update);
            }
            PlayEvent::SectionBlocksUpdate(update) => {
                self.world.apply_section_blocks_update(&update);
            }
            PlayEvent::Chat { text, .. } => log::info!("chat: {text}"),
            PlayEvent::PlayerChat(chat) => log::info!("chat: {}", chat.plain_text()),
            PlayEvent::ContainerSetContent(content) => {
                self.world.inventory.apply_content(&content);
            }
            PlayEvent::ContainerSetSlot(slot) => {
                self.world.inventory.apply_slot(&slot);
            }
            PlayEvent::ContainerSetData(data) => {
                self.world.inventory.apply_data(&data);
            }
            PlayEvent::SetCursorItem(item) => self.world.inventory.apply_cursor(&item),
            PlayEvent::SetPlayerInventory(slot) => {
                self.world.inventory.apply_player_inventory(&slot);
            }
            PlayEvent::SpawnEntity(spawn) => self.world.entities.spawn(&spawn),
            PlayEvent::RemoveEntities(remove) => {
                self.world.entities.remove(&remove);
            }
            PlayEvent::MoveEntityPos(p) => {
                self.world.entities.move_rel(&p);
            }
            PlayEvent::MoveEntityPosRot(p) => {
                self.world.entities.move_rel_rot(&p);
            }
            PlayEvent::MoveEntityRot(p) => {
                self.world.entities.rotate(&p);
            }
            PlayEvent::RotateHead(p) => {
                self.world.entities.rotate_head(&p);
            }
            PlayEvent::SyncEntityPosition(p) => {
                self.world.entities.sync_position(&p);
            }
            PlayEvent::TeleportEntity(p) => {
                self.world.entities.teleport(&p);
            }
            PlayEvent::Passengers(p) => {
                self.world.entities.set_passengers(&p);
            }
            PlayEvent::VehicleMove(p) => self.local.vehicle_moved(&p, &mut self.outgoing),
            PlayEvent::Attributes(p) => {
                self.world.entities.update_attributes(&p);
            }
            PlayEvent::MobEffect(p) => {
                self.world.entities.update_effect(&p);
            }
            PlayEvent::RemoveMobEffect(p) => {
                self.world.entities.remove_effect(&p);
            }
            PlayEvent::SetEntityData(p) => {
                self.world.entities.apply_metadata(&p);
            }
            PlayEvent::SetEquipment(p) => {
                self.world.entities.apply_equipment(&p);
            }
            PlayEvent::PlayerInfoUpdate(p) => self.world.players.apply_update(&p),
            PlayEvent::PlayerInfoRemove(p) => {
                self.world.players.apply_remove(&p);
            }
            _ => {}
        }
    }

    fn input_of(frame: &Frame) -> Input {
        Input {
            forward: frame.input.forward,
            backward: frame.input.back,
            left: frame.input.left,
            right: frame.input.right,
            jump: frame.input.jump,
            shift: frame.input.sneak,
            sprint: frame.input.sprint,
            using_item: false,
        }
    }
}

fn drain(rx: &Receiver<NetMessage>, bot: &mut Bot) -> Result<()> {
    loop {
        match rx.try_recv() {
            Ok(NetMessage::Event(event)) => bot.apply(*event),
            Ok(NetMessage::Dimension(dimension)) => bot.world.reset(dimension),
            Ok(NetMessage::Registries(lookups)) => bot.world.registries = *lookups,
            Ok(NetMessage::ChatTypes(_)) => {}
            Ok(NetMessage::Closed(reason)) => bail!("the 1.21.11 connection ended: {reason}"),
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => bail!("the 1.21.11 connection was lost"),
        }
    }
}

pub fn run(target: &Target, route: Option<&Route>, seconds: u64, label: &str) -> Result<()> {
    let data = load_data()?;
    let (options, signing) = v774_join::connect_options(target);
    log::info!("connecting to {}:{}", target.host, target.port);
    let mut play = v774_join::connect(target, &options)?;
    let late_confirm = std::env::var("MAKO_BOT_VARIANT").is_ok_and(|v| v == "lateconfirm");
    if late_confirm {
        play.confirm_teleports_manually();
    }
    let sender = play.sender();
    let (tx, rx) = mpsc::channel();
    spawn_network(play, options, signing, tx)?;

    let mut bot = Bot {
        world: World::new(Dimension::OVERWORLD),
        local: LocalPlayer::new(),
        outgoing: Vec::new(),
        name: target.name.clone(),
        attack_down: false,
        use_down: false,
        ready_ticks: 0,
        chunks: 0,
        trace: false,
        late_confirm,
        held_echo: None,
    };
    let trace = std::env::var_os("MAKO_BOT_TICKS").is_some();
    bot.trace = trace;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut next_tick = Instant::now();
    let mut route_tick = 0u64;
    let mut result = Ok(());
    let mut dead_ticks = 0u32;
    while Instant::now() < deadline {
        if let Err(error) = drain(&rx, &mut bot) {
            result = Err(error);
            break;
        }
        // Answers to the server (teleport echoes) go out at once, like in the windowed game,
        // which flushes its packets every frame.
        if let Err(error) = flush(&mut bot, &sender) {
            result = Err(error);
            break;
        }
        let now = Instant::now();
        if now < next_tick {
            std::thread::sleep((next_tick - now).min(Duration::from_millis(5)));
            continue;
        }
        next_tick += TICK;
        if next_tick + TICK * 5 < Instant::now() {
            next_tick = Instant::now() + TICK;
        }
        let at = bot.local.position();
        let loaded = bot
            .world
            .column((at[0].floor() as i32) >> 4, (at[2].floor() as i32) >> 4)
            .is_some();
        if std::env::var("MAKO_BOT_VARIANT").is_ok_and(|v| v == "joinonly") {
            continue;
        }
        // Like the windowed game, tick as soon as the server has placed the player, loaded
        // chunks or not: ticks without chunks still send Client Tick End.
        let _ = loaded;
        if !bot.local.is_positioned() {
            bot.ready_ticks = 0;
            continue;
        }
        if bot.ready_ticks < SETTLE_TICKS {
            bot.ready_ticks += 1;
        }
        let waiting = bot.ready_ticks < SETTLE_TICKS;
        let frame = match route {
            Some(route) if !waiting => match route.frame(route_tick) {
                Some(frame) => Some(frame),
                None => break,
            },
            _ => None,
        };
        let default = Frame::default();
        let used = frame.unwrap_or(&default);
        if frame.is_some() {
            route_tick += 1;
        }
        if let Some(chat) = &used.chat {
            let sent = match chat.strip_prefix('/') {
                Some(command) => sender.send_command(command),
                None => sender.send_chat(chat),
            };
            if let Err(error) = sent {
                result = Err(error).context("cannot send chat");
                break;
            }
        }
        if bot.local.vitals().health <= 0.0 {
            dead_ticks += 1;
            if dead_ticks == 20 {
                bot.outgoing.push(Outgoing::Command(ClientCommand {
                    action: CLIENT_COMMAND_RESPAWN,
                }));
            }
        } else {
            dead_ticks = 0;
        }
        let number = route_tick.saturating_sub(1);
        if let Err(error) = run_tick(&mut bot, &data, used, &sender, trace, number) {
            result = Err(error);
            break;
        }
    }
    log::info!(
        "route actions: ticks {route_tick} of {}, chunks {}, bot {label}",
        route.map_or(0, Route::len),
        bot.chunks
    );
    result
}

fn flush(bot: &mut Bot, sender: &mako_protocol::v774::PlaySender) -> Result<()> {
    let variant = std::env::var("MAKO_BOT_VARIANT").unwrap_or_default();
    if let Some((due, _)) = &bot.held_echo
        && Instant::now() >= *due
        && let Some((_, packet)) = bot.held_echo.take()
    {
        packet
            .send(sender)
            .map_err(|error| anyhow!("cannot send a packet: {error}"))?;
    }
    for packet in bot.outgoing.drain(..) {
        let packet = match (variant.as_str(), packet) {
            ("noecho" | "joinonly", Outgoing::Move(MovePacket::PosRot(_))) => continue,
            ("echopos", Outgoing::Move(MovePacket::PosRot(echo))) => {
                Outgoing::Move(MovePacket::Pos(MovePlayerPos {
                    x: echo.x,
                    y: echo.y,
                    z: echo.z,
                    flags: echo.flags,
                }))
            }
            ("echostatus", Outgoing::Move(MovePacket::PosRot(echo))) => {
                Outgoing::Move(MovePacket::StatusOnly(MovePlayerStatusOnly {
                    flags: echo.flags,
                }))
            }
            ("echodelay", Outgoing::Move(MovePacket::PosRot(echo))) => {
                bot.held_echo = Some((
                    Instant::now() + Duration::from_secs(2),
                    Outgoing::Move(MovePacket::PosRot(echo)),
                ));
                continue;
            }
            ("groundecho", Outgoing::Move(MovePacket::PosRot(mut echo))) => {
                echo.flags = 1;
                Outgoing::Move(MovePacket::PosRot(echo))
            }
            (_, packet) => packet,
        };
        packet
            .send(sender)
            .map_err(|error| anyhow!("cannot send a packet: {error}"))?;
    }
    Ok(())
}

fn run_tick(
    bot: &mut Bot,
    data: &Data,
    frame: &Frame,
    sender: &mako_protocol::v774::PlaySender,
    trace: bool,
    number: u64,
) -> Result<()> {
    if let Some(slot) = frame.slot {
        bot.local.select_slot(i16::from(slot), &mut bot.outgoing);
    }
    bot.steer(frame);
    let collider = WorldCollider::new(&bot.world, &data.registry).with_table(&data.physics);
    let targets = || pick_targets(&bot.world, bot.local.scale_attribute_id());
    // A click is a press and a release before the tick; a hold keeps the key down.
    if frame.left_held || frame.left_click {
        if !bot.attack_down {
            bot.local
                .press_attack(&collider, targets(), &mut bot.outgoing);
            bot.attack_down = true;
        }
        if !frame.left_held {
            bot.local.release_attack(&mut bot.outgoing);
            bot.attack_down = false;
        }
    } else if bot.attack_down {
        bot.local.release_attack(&mut bot.outgoing);
        bot.attack_down = false;
    }
    if frame.right_held || frame.right_click {
        if !bot.use_down {
            bot.local.press_use(&collider, &mut bot.outgoing);
            bot.use_down = true;
        }
        if !frame.right_held {
            bot.local.release_use();
            bot.use_down = false;
        }
    } else if bot.use_down {
        bot.local.release_use();
        bot.use_down = false;
    }
    let input = Bot::input_of(frame);
    bot.local.gather_pushers(&bot.world, &bot.name);
    let collider = WorldCollider::new(&bot.world, &data.registry).with_table(&data.physics);
    bot.local
        .advance(TICK.as_secs_f32(), input, &collider, &mut bot.outgoing);
    if trace {
        log::info!(
            "bot tick {number} sends {:?} ground {}",
            bot.outgoing,
            bot.local.physics().on_ground
        );
        let physics = bot.local.physics();
        let p = physics.position;
        let (bx, by, bz) = (
            p[0].floor() as i32,
            p[1].floor() as i32,
            p[2].floor() as i32,
        );
        let name = |y: i32| {
            bot.world
                .block(bx, y, bz)
                .and_then(|state| data.registry.short_name(state).map(str::to_owned))
        };
        log::info!(
            "bot tick {number} state velocity {:?} water {} lava {} flying {} feet {:?} below {:?} loaded {}",
            physics.velocity,
            physics.in_water,
            physics.in_lava,
            physics.abilities.flying,
            name(by),
            name(by - 1),
            bot.world.column(bx >> 4, bz >> 4).is_some()
        );
    }
    for packet in bot.outgoing.drain(..) {
        packet
            .send(sender)
            .map_err(|error| anyhow!("cannot send a packet: {error}"))?;
    }
    if trace {
        let p = bot.local.position();
        log::info!(
            "bot tick {number} pos {:.6} {:.6} {:.6} yaw {:.3} pitch {:.3} sprint {} sneak {}",
            p[0],
            p[1],
            p[2],
            bot.local.yaw(),
            bot.local.pitch(),
            bot.local.sprinting(),
            bot.local.crouching()
        );
    }
    Ok(())
}
