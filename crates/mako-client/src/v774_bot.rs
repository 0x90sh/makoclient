//! A headless 1.21.11 player that follows a route file, for the anticheat tests.
//!
//! It joins a server, keeps a world and the same `LocalPlayer` the windowed game uses,
//! and feeds one route frame into it every 50 ms, so the packets on the wire are the
//! ones the real client sends. The route format is the one of the 1.8.9 bot
//! (`bot::route`); `chat` lines starting with `/` are sent as commands.

mod windows;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use mako_assets::MinecraftDir;
use mako_client_v774::v774_containers::PlayerView;
use mako_mods::FreeLook;
use mako_physics_v774::combat::{PickTarget, entity_reach_distance};
use mako_physics_v774::interact::MAIN_HAND;
use mako_physics_v774::{BlockPhysicsTable, Input, InteractionPacket, WorldCollider};
use mako_protocol::v774::PlayEvent;
use mako_protocol::v774::entities::serverbound::{Interact, InteractKind};
use mako_protocol::v774::play::serverbound::{CLIENT_COMMAND_RESPAWN, ClientCommand, SwingArm};
use mako_world_v774::{BlockRegistry, Dimension, Entity, ItemRegistry, World, sizes};

use crate::bot::route::{Frame, Route};
use crate::game_options::GameOptions;
use crate::net::Target;
use crate::v774_controls::Controls;
use crate::v774_end_roll;
use crate::v774_game::mouse_look::{self, MouseLook};
use crate::v774_game::{NetMessage, VERSION_ID, fill_entity_types, spawn_network};
use crate::v774_join;
use crate::v774_loading::{GAME_EVENT_WAIT_FOR_CHUNKS, LoadingBackdrop, LoadingScreen};
use crate::v774_player::{Key, LocalPlayer, Outgoing};
use windows::{Hands, WindowPacket, Windows};

const TICK: Duration = Duration::from_millis(50);
const SETTLE_TICKS: u32 = 60;
const MOUSE_DEGREES_PER_COUNT: f32 = 0.15;
const ENTITY_PLAYER: &str = "minecraft:player";
const TARGET_BODY_HEIGHT: f64 = 1.0;
const GAME_MODE_CREATIVE: i8 = 1;
/// Middle to middle in blocks, only to name the entity in the log line of a push.
const TOUCH: f64 = 1.0;
const CONNECTION_LOST: &str = "the 1.21.11 connection was lost";

struct Data {
    registry: BlockRegistry,
    physics: BlockPhysicsTable,
    items: ItemRegistry,
}

fn load_data() -> Result<Data> {
    let dir = MinecraftDir::locate().context("cannot find the Minecraft folder")?;
    let report = dir.blocks_report_path(VERSION_ID).with_context(|| {
        format!("no blocks report for {VERSION_ID} (set MAKO_MINECRAFT_DIR to a folder with versions/{VERSION_ID}/reports)")
    })?;
    let registry = BlockRegistry::from_file(&report)
        .map_err(|error| anyhow!("cannot read the blocks report: {error}"))?;
    let items = dir
        .items_report_path(VERSION_ID)
        .map(|path| ItemRegistry::from_file(&path))
        .transpose()
        .map_err(|error| anyhow!("cannot read the items report: {error}"))?
        .unwrap_or_default();
    Ok(Data {
        items,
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
fn mouse_step(sensitivity: f32) -> f32 {
    let f = sensitivity * 0.6 + 0.2;
    MOUSE_DEGREES_PER_COUNT * f * f * f * 8.0
}

fn counts(degrees: f32, sensitivity: f32) -> f64 {
    f64::from((degrees / mouse_step(sensitivity)).round())
}

const RIDE_TRACE_TICKS: u32 = 12;

struct Bot {
    items: ItemRegistry,
    world: World,
    local: LocalPlayer,
    options: GameOptions,
    controls: Controls,
    look: MouseLook,
    /// The bot never looks around freely.
    free: FreeLook,
    outgoing: Vec<Outgoing>,
    name: String,
    attack_down: bool,
    use_down: bool,
    ready_ticks: u32,
    chunks: usize,
    /// Only in routes that act in windows: in the others a window the server opens stops nothing.
    windows: Option<Windows>,
    /// The loading screen nobody sees: the bot starts to move when the game would.
    loading: LoadingScreen,
    trace: bool,
    /// The player steers a mount of its own (logged once, so a route can expect it).
    steering: bool,
    /// The walking keys were held in the last tick.
    walked: bool,
    ride_ticks: u32,
    /// The current dimension type's `ultrawarm` flag, given to the player on join.
    ultrawarm: bool,
    /// How many ticks an end poem stays open, and how many are left of the one that is.
    poem_length: u32,
    poem: Option<u32>,
}

impl mouse_look::Frame for Bot {
    fn held(&self) -> bool {
        true
    }

    fn first_person(&self) -> bool {
        true
    }

    fn view(&mut self) -> (&mut MouseLook, &Controls, &mut LocalPlayer, &mut FreeLook) {
        (
            &mut self.look,
            &self.controls,
            &mut self.local,
            &mut self.free,
        )
    }
}

impl Bot {
    fn new(name: String, items: ItemRegistry) -> Self {
        Self {
            items,
            world: World::new(Dimension::OVERWORLD),
            local: LocalPlayer::new(),
            options: GameOptions::default(),
            controls: Controls::new(&GameOptions::default()),
            look: MouseLook::default(),
            free: FreeLook::default(),
            outgoing: Vec::new(),
            name,
            attack_down: false,
            use_down: false,
            ready_ticks: 0,
            chunks: 0,
            windows: None,
            loading: LoadingScreen::default(),
            trace: false,
            steering: false,
            walked: false,
            ride_ticks: 0,
            ultrawarm: false,
            poem_length: 0,
            poem: None,
        }
    }

    fn begin_loading(&mut self) {
        self.local.begin_loading();
        self.loading.begin(Instant::now(), LoadingBackdrop::Plain);
    }

    fn update_loading(&mut self, now: Instant) {
        self.loading.follow(&self.world, self.local.position());
        let ready = self
            .loading
            .terrain_in(&self.world, &self.local, |_, _| true);
        if let Some(open) = self.loading.update(now, ready) {
            log::info!("terrain loaded after {} ms", open.as_millis());
            self.local.finish_loading(&mut self.outgoing);
        }
    }

    fn log_vehicle(&self, id: i32, what: &str) {
        if !self.trace {
            return;
        }
        let Some(entity) = self.world.entities.get(id) else {
            return;
        };
        let name = self.world.registries.entity_type_name(entity.kind);
        if name.is_some_and(|name| {
            name.ends_with("_boat")
                || name.ends_with("_raft")
                || ["strider", "pig", "horse", "camel"]
                    .iter()
                    .any(|mount| name.ends_with(mount))
        }) {
            log::info!(
                "ride trace recv {what} {id} {name:?} pos {:?} on_ground {} yaw {}",
                entity.position,
                entity.on_ground,
                entity.yaw
            );
        }
    }

    fn who(&self, id: i32) -> String {
        if id == self.local.entity_id() {
            return "we".into();
        }
        format!("{} {id}", self.world.entity_name(id).unwrap_or("unknown"))
    }

    /// The log line for a click on an entity. `eye` is where the player looked from; the distance
    /// goes to the box at the place the server gave.
    fn clicked(&self, click: &Interact, eye: [f64; 3]) -> String {
        let what = match click.kind {
            InteractKind::Attack => "hit sent",
            InteractKind::Interact { .. } | InteractKind::InteractAt { .. } => "use sent",
        };
        let distance = self.world.entities.get(click.target).and_then(|entity| {
            let name = self.world.entity_name(entity.id)?;
            let target = PickTarget::from_entity(name, entity, entity.position, None)?;
            Some(entity_reach_distance(eye, &target.bounds))
        });
        let distance = distance.map_or("unknown".into(), |far| format!("{far:.4}"));
        format!("{what}: {} at distance {distance}", self.who(click.target))
    }

    /// A mob or player at the player's place, for the log line of a push.
    fn touching(&self) -> Option<&Entity> {
        let at = self.local.position();
        self.world.entities.iter().find(|entity| {
            entity.id != self.local.entity_id()
                && (0..3).all(|axis| (entity.position[axis] - at[axis]).abs() < TOUCH)
                && self
                    .world
                    .entity_name(entity.id)
                    .is_some_and(sizes::pushes_player)
        })
    }

    fn nearest_other_player(&self) -> Option<[f64; 3]> {
        let me = self.local.position();
        self.world
            .entities
            .iter()
            .filter(|entity| {
                entity.id != self.local.entity_id()
                    && self.world.registries.entity_type_name(entity.kind) == Some(ENTITY_PLAYER)
            })
            .map(|entity| self.local.place_of(entity))
            .min_by(|a, b| {
                let da = (a[0] - me[0]).powi(2) + (a[2] - me[2]).powi(2);
                let db = (b[0] - me[0]).powi(2) + (b[2] - me[2]).powi(2);
                da.total_cmp(&db)
            })
    }

    /// Moves the mouse. The view follows at the end of the next frame.
    fn steer(&mut self, frame: &Frame) {
        if let Some(sensitivity) = frame.sensitivity {
            self.options.sensitivity = sensitivity;
            self.controls.apply_options(&self.options);
        }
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
        // Two reports, as a mouse sends several between two frames.
        let sensitivity = self.options.sensitivity;
        self.look.add(counts(yaw_delta, sensitivity), 0.0);
        self.look.add(0.0, counts(pitch_delta, sensitivity));
    }

    /// The server's side of a dig, next to the `dig trace sent` lines.
    fn log_blocks(&self, event: &PlayEvent) {
        match event {
            PlayEvent::AcknowledgeBlockChange(sequence) => {
                log::info!("dig trace recv ack {sequence}");
            }
            PlayEvent::BlockUpdate(update) => {
                let at = update.location;
                log::info!(
                    "dig trace recv block {} {} {} is {}",
                    at.x,
                    at.y,
                    at.z,
                    update.block_state
                );
            }
            PlayEvent::SectionBlocksUpdate(update) => {
                let blocks: Vec<_> = update
                    .records
                    .iter()
                    .map(|change| (change.x, change.y, change.z, change.state))
                    .collect();
                log::info!("dig trace recv section {:?} {blocks:?}", update.section);
            }
            _ => {}
        }
    }

    fn apply(&mut self, event: PlayEvent) {
        if self.trace {
            self.log_blocks(&event);
        }
        if let PlayEvent::EntityMotion(motion) = &event {
            self.world.entities.set_velocity(motion);
            if motion.entity_id == self.local.entity_id() && motion.velocity.0 != [0.0; 3] {
                log::info!("knockback received {:?}", motion.velocity.0);
            }
        }
        if let PlayEvent::DamageEvent(damage) = &event
            && let Some(cause) = damage.source_cause_id
        {
            log::info!("{} hurt by {}", self.who(damage.entity_id), self.who(cause));
        }
        if let PlayEvent::Position(sync) = &event {
            log::info!(
                "position {} at {:?} motion {:?} relative {:#x}",
                sync.teleport_id,
                sync.position,
                sync.motion,
                sync.relative
            );
        }
        if let PlayEvent::GameEvent(event) = &event
            && event.reason == GAME_EVENT_WAIT_FOR_CHUNKS
        {
            self.loading.chunks_coming(Instant::now());
        }
        let consumed = self.local.apply_event(&event, &mut self.outgoing);
        if matches!(event, PlayEvent::Position(_)) {
            self.loading.place(&self.world, self.local.position());
        }
        self.local.commit_spent(&mut self.world);
        if matches!(event, PlayEvent::PlayerRotation(_)) {
            log::info!(
                "the server turned the view to {} {}",
                self.local.yaw(),
                self.local.pitch()
            );
        }
        if consumed {
            return;
        }
        if let Some(windows) = &mut self.windows
            && windows.apply(&event, &mut self.world, &self.items)
        {
            return;
        }
        match event {
            PlayEvent::Joined(login) => {
                log::info!("joined 1.21.11: entity {}", login.entity_id);
                self.outgoing.push(Outgoing::Joined);
                self.local
                    .join(login.entity_id, login.spawn.game_mode, login.hardcore);
                self.local.set_ultrawarm(self.ultrawarm);
                self.begin_loading();
            }
            PlayEvent::Respawn(respawn) => {
                log::info!(
                    "respawn: dimension {} type {} game mode {} kept {:#04x} flat {}",
                    respawn.spawn.dimension,
                    respawn.spawn.dimension_type,
                    respawn.spawn.game_mode,
                    respawn.copy_metadata,
                    respawn.spawn.flat
                );
                self.poem = None;
                let entity_id = self.local.entity_id();
                let hardcore = self.local.hardcore();
                self.local.respawn(
                    entity_id,
                    respawn.spawn.game_mode,
                    hardcore,
                    respawn.copy_metadata,
                );
                self.local.set_ultrawarm(self.ultrawarm);
                self.begin_loading();
            }
            PlayEvent::GameEvent(event) if v774_end_roll::starts(&event) => {
                log::info!("the end poem opens for {} ticks", self.poem_length);
                self.poem = Some(self.poem_length);
            }
            PlayEvent::Chunk(chunk) => {
                if self.world.load_chunk(&chunk).is_ok() {
                    self.chunks += 1;
                }
            }
            PlayEvent::Unload(unload) => {
                self.world.unload(unload.x, unload.z);
            }
            PlayEvent::AcknowledgeBlockChange(sequence) => {
                self.local
                    .acknowledge_block_changes(&mut self.world, sequence);
            }
            PlayEvent::BlockUpdate(update)
                if self.local.hold_block_update(
                    [update.location.x, update.location.y, update.location.z],
                    update.block_state as mako_world_v774::BlockState,
                ) => {}
            PlayEvent::BlockUpdate(update) => {
                let _ = self.world.apply_block_update(&update);
            }
            PlayEvent::SectionBlocksUpdate(update) => {
                self.local.apply_section_update(&mut self.world, &update);
            }
            PlayEvent::Chat { text, .. } => log::info!("chat: {text}"),
            PlayEvent::PlayerChat(chat) => log::info!("chat: {}", chat.plain_text()),
            PlayEvent::ContainerSetContent(content) => {
                self.world.inventory.apply_content(&content, &self.items);
            }
            PlayEvent::ContainerSetSlot(slot) => {
                self.world.inventory.apply_slot(&slot, &self.items);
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
                self.local.entities_removed(&remove.entity_ids);
                self.world.entities.remove(&remove);
            }
            PlayEvent::MoveEntityPos(p) => {
                self.world.entities.move_rel(&p);
                self.log_vehicle(p.entity_id, "move");
            }
            PlayEvent::MoveEntityPosRot(p) => {
                self.world.entities.move_rel_rot(&p);
                self.log_vehicle(p.entity_id, "move");
            }
            PlayEvent::MoveEntityRot(p) => {
                self.world.entities.rotate(&p);
            }
            PlayEvent::RotateHead(p) => {
                self.world.entities.rotate_head(&p);
            }
            PlayEvent::SyncEntityPosition(p) => {
                self.world.entities.sync_position(&p);
                self.log_vehicle(p.entity_id, &format!("sync motion {:?}", p.motion));
            }
            PlayEvent::TeleportEntity(p) => {
                self.world.entities.teleport(&p);
                self.log_vehicle(p.entity_id, &format!("teleport motion {:?}", p.motion));
            }
            PlayEvent::PlayerLookAt(p) => self.local.look_at(&p, &self.world),
            PlayEvent::TickingState(p) => {
                log::info!("tick rate {} frozen {}", p.tick_rate, p.is_frozen);
                self.world.ui.apply_ticking_state(&p);
            }
            PlayEvent::TickingStep(p) => self.world.ui.apply_ticking_step(&p),
            PlayEvent::Passengers(p) => {
                log::info!(
                    "passengers of {}: {:?} (we are {}, kind name {:?})",
                    p.entity_id,
                    p.passengers,
                    self.local.entity_id(),
                    self.world
                        .entities
                        .get(p.entity_id)
                        .map(|e| (e.kind, self.world.registries.entity_type_name(e.kind)))
                );
                self.local.passengers_changed(p.entity_id, &p.passengers);
                self.world.entities.set_passengers(&p);
                self.log_vehicle(p.entity_id, "passengers");
            }
            PlayEvent::VehicleMove(p) => self.local.vehicle_moved(&p, &mut self.outgoing),
            PlayEvent::Explosion(explosion) => {
                if explosion.player_knockback.is_some() {
                    log::info!("explosion knockback {:?}", explosion.player_knockback);
                }
                self.local.apply_explosion(explosion.player_knockback);
            }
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
                self.world.inventory.apply_mount_equipment(&p);
            }
            PlayEvent::PlayerInfoUpdate(p) => self.world.players.apply_update(&p),
            PlayEvent::PlayerInfoRemove(p) => {
                self.world.players.apply_remove(&p);
            }
            other => {
                if self.world.ui.border.apply(&other) {
                    log::info!("world border {:?}", self.world.ui.border.edges(0.0));
                }
            }
        }
    }

    /// What the route does in windows before this tick. Returns whether a window is open now, which
    /// takes the keys and the mouse away from the player.
    fn act_in_windows(&mut self, frame: &Frame) -> Result<bool> {
        let Some(windows) = &mut self.windows else {
            return Ok(false);
        };
        let creative = self.local.game_mode() == GAME_MODE_CREATIVE;
        for action in &frame.window {
            let hands = Hands {
                items: &self.items,
                options: &self.options,
                player: PlayerView {
                    xp_level: self.local.xp_level(),
                    creative,
                },
                vehicle: self
                    .local
                    .vehicle_id()
                    .map(|id| (id, self.local.ask_vehicle_inventory())),
                button: frame.button,
                shift: frame.shift,
            };
            windows.act(*action, &mut self.world, &hands)?;
            self.local.keep_xp_level(self.world.inventory.xp_level);
        }
        Ok(windows.is_open())
    }

    /// What the hands hold, for the log.
    fn held_name(&self) -> String {
        let inventory = &self.world.inventory;
        let slot = inventory.hotbar_item(self.local.selected_slot());
        let [main, off] = [slot, inventory.offhand_item()].map(|stack| {
            if stack.is_empty() {
                return "nothing";
            }
            let index = u16::try_from(stack.item_id).ok();
            index
                .and_then(|index| self.items.name(index))
                .unwrap_or("something unknown")
        });
        format!("{main} and {off}")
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

fn receive(bot: &mut Bot, message: NetMessage) -> Result<()> {
    match message {
        NetMessage::Event(event) => bot.apply(*event),
        NetMessage::Dimension(dimension) => {
            bot.world.reset(dimension);
            bot.local.world_emptied();
        }
        NetMessage::Ultrawarm(flag) => bot.ultrawarm = flag,
        NetMessage::SkyLight(flag) => bot.world.set_has_sky_light(flag),
        NetMessage::DimensionType(_)
        | NetMessage::DimensionLight(_)
        | NetMessage::DimensionAir(_)
        | NetMessage::ChatTypes(_)
        | NetMessage::Server(..)
        | NetMessage::Config(_) => {}
        NetMessage::Registries(mut lookups) => {
            // Without the names the crosshair finds no entity and nothing pushes the player.
            fill_entity_types(&mut lookups);
            bot.world.registries = *lookups;
            if let Some(windows) = &mut bot.windows {
                windows.set_lookups(&bot.world.registries);
            }
        }
        NetMessage::Transferring(to) => bail!("the server transfers the bot to {to}"),
        NetMessage::Transferred(..) | NetMessage::TransferFailed(..) => {}
        NetMessage::Closed(reason) => bail!("the 1.21.11 connection ended: {reason}"),
    }
    Ok(())
}

fn drain(rx: &Receiver<NetMessage>, bot: &mut Bot) -> Result<()> {
    loop {
        match rx.try_recv() {
            Ok(message) => receive(bot, message)?,
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => bail!(CONNECTION_LOST),
        }
    }
}

/// Waits for one message and applies it, or returns once `wait` is over.
fn receive_within(rx: &Receiver<NetMessage>, bot: &mut Bot, wait: Duration) -> Result<()> {
    match rx.recv_timeout(wait) {
        Ok(message) => receive(bot, message),
        Err(RecvTimeoutError::Timeout) => Ok(()),
        Err(RecvTimeoutError::Disconnected) => bail!(CONNECTION_LOST),
    }
}

pub fn run(target: &Target, route: Option<&Route>, seconds: u64, label: &str) -> Result<()> {
    let mut data = load_data()?;
    let (options, signing) = v774_join::connect_options(target);
    mako_client_base::crash_log::connecting(&target.host, target.port);
    let play = v774_join::connect(target, &options)?;
    let sender = play.sender();
    let (tx, rx) = mpsc::channel();
    spawn_network(play, target, options, signing, tx, None)?;

    let mut bot = Bot::new(target.name.clone(), std::mem::take(&mut data.items));
    bot.windows = route.filter(|route| route.uses_windows()).map(|_| {
        let mut windows = Windows::new();
        windows.set_kinds(crate::v774_game::report_entity_types());
        windows
    });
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
            if let Err(error) = receive_within(&rx, &mut bot, next_tick - now) {
                result = Err(error);
                break;
            }
            continue;
        }
        let tick = TICK.div_f64(f64::from(bot.world.ui.ticking.own(1.0)));
        bot.world.ui.ticking.world(TICK.as_secs_f32());
        next_tick += tick;
        if next_tick + tick * 5 < Instant::now() {
            next_tick = Instant::now() + tick;
        }
        // Like the windowed game, tick as soon as Join Game has come, placed and loaded or not:
        // these ticks still send Client Tick End.
        if !bot.local.in_world() {
            bot.ready_ticks = 0;
            continue;
        }
        bot.update_loading(now);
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
        let mut used = frame.unwrap_or(&default);
        if frame.is_some() {
            route_tick += 1;
        }
        if let Some(length) = used.poem {
            bot.poem_length = length;
        }
        // The end poem takes the keys, and the server hears that it is over when it closes.
        if let Some(left) = bot.poem {
            used = &default;
            bot.poem = left.checked_sub(1);
            if bot.poem.is_none() {
                log::info!("the end poem closes after {} ticks", bot.poem_length);
                bot.outgoing.push(Outgoing::Command(ClientCommand {
                    action: CLIENT_COMMAND_RESPAWN,
                }));
            }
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
    if let Some(windows) = &mut bot.windows {
        windows.report();
    }
    log::info!(
        "route actions: ticks {route_tick} of {}, chunks {}, bot {label}",
        route.map_or(0, Route::len),
        bot.chunks
    );
    result
}

fn flush(bot: &mut Bot, sender: &mako_protocol::v774::PlaySender) -> Result<()> {
    for packet in bot.outgoing.drain(..) {
        packet
            .send(sender)
            .map_err(|error| anyhow!("cannot send a packet: {error}"))?;
    }
    for packet in bot.windows.iter_mut().flat_map(Windows::outgoing) {
        match packet {
            WindowPacket::Swing => sender.send(&SwingArm { hand: 0 }),
            WindowPacket::Ask(command) => sender.send(&command),
            WindowPacket::Container(packet) => packet.send(sender),
        }
        .map_err(|error| anyhow!("cannot send a packet: {error}"))?;
    }
    Ok(())
}

/// The use packets and swings of a tick in their order.
fn clicks_of(packets: &[Outgoing]) -> String {
    let mut clicks = String::new();
    for packet in packets {
        clicks.push_str(match packet {
            Outgoing::Interact(InteractionPacket::UseItemOn(_)) => " use_item_on",
            Outgoing::Interact(InteractionPacket::UseItem(_)) => " use_item",
            Outgoing::Interact(InteractionPacket::Swing(swing)) if swing.hand == MAIN_HAND => {
                " swing"
            }
            Outgoing::Interact(InteractionPacket::Swing(_)) => " swing_off",
            _ => "",
        });
    }
    clicks
}

/// Moves the player by a tick and then the border, like the windowed game.
fn advance(bot: &mut Bot, data: &Data, input: Input) {
    let before = bot.local.ticks();
    mouse_look::frame(bot, |bot| {
        let collider = WorldCollider::new(&bot.world, &data.registry).with_table(&data.physics);
        bot.local
            .advance(TICK.as_secs_f32(), input, &collider, &mut bot.outgoing);
    });
    for _ in before..bot.local.ticks() {
        bot.world.ui.border.tick();
    }
}

fn is_still(bot: &Bot) -> bool {
    let [x, _, z] = bot.local.velocity();
    x == 0.0 && z == 0.0
}

fn run_tick(
    bot: &mut Bot,
    data: &Data,
    frame: &Frame,
    sender: &mako_protocol::v774::PlaySender,
    trace: bool,
    number: u64,
) -> Result<()> {
    let released = Frame::default();
    let frame = if bot.act_in_windows(frame)? {
        &released
    } else {
        frame
    };
    flush(bot, sender)?;
    if let Some(slot) = frame.slot {
        bot.local.press(Key::Hotbar(i16::from(slot)));
    }
    bot.steer(frame);
    bot.local.set_charts(frame.tps_chart, frame.ping_chart);
    if !frame.late {
        // A frame without a tick, so that the tick has the new look.
        mouse_look::frame(bot, |_| ());
    }
    // A click is a press and a release before the tick; a hold keeps the key down.
    if frame.left_held || frame.left_click {
        if !bot.attack_down {
            bot.local.press(Key::Attack);
            bot.attack_down = true;
        }
        if !frame.left_held {
            bot.local.release_attack();
            bot.attack_down = false;
        }
    } else if bot.attack_down {
        bot.local.release_attack();
        bot.attack_down = false;
    }
    if frame.right_held || frame.right_click {
        if !bot.use_down {
            bot.local.press(Key::Use);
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
    let using = (frame.right_held || frame.right_click).then(|| bot.held_name());
    let input = Bot::input_of(frame);
    let eye = bot.local.eye().to_array();
    let still = is_still(bot) && input == Input::default();
    let afoot = bot.local.vehicle_id().is_none();
    bot.local.gather_pushers(&bot.world, &bot.name);
    let ride_before = if trace && bot.ride_ticks < RIDE_TRACE_TICKS {
        bot.local.ride_report()
    } else {
        None
    };
    advance(bot, data, input);
    if let Some(before) = ride_before {
        log::info!(
            "ride trace {number} before: {before} after: {}",
            bot.local.ride_report().unwrap_or_default()
        );
        bot.ride_ticks += 1;
    }
    if still
        && !is_still(bot)
        && let Some(by) = bot.touching()
    {
        log::info!("pushed by {} in tick {number}", bot.who(by.id));
    }
    if afoot && bot.local.vehicle_id().is_some() {
        let how = if bot.walked { "walking" } else { "standing" };
        log::info!("sat down while {how} in tick {number}");
    }
    bot.walked = input.forward || input.backward || input.left || input.right;
    bot.local.commit_predicted_placements(&mut bot.world);
    let steered = bot.local.controlled_vehicle();
    if let Some((id, position, yaw)) = steered {
        bot.world.entities.place(id, position, yaw);
    }
    if steered.is_none() && bot.local.vehicle_id().is_some() && number.is_multiple_of(100) {
        log::info!(
            "riding without steering: {}",
            bot.local.mount_report(&bot.world).unwrap_or_default()
        );
    }
    if steered.is_some() != bot.steering {
        bot.steering = steered.is_some();
        bot.ride_ticks = 0;
        log::info!("steering mount {}", if bot.steering { "on" } else { "off" });
    }
    if let Some(item) = using {
        let clicks = clicks_of(&bot.outgoing);
        if !clicks.is_empty() {
            log::info!("click with {item}:{clicks}");
        }
    }
    for packet in &bot.outgoing {
        if let Outgoing::Interact(InteractionPacket::Attack(click)) = packet {
            log::info!("{} in tick {number}", bot.clicked(click, eye));
        }
    }
    for packet in bot.outgoing.drain(..) {
        if let Outgoing::PlayerCommand(command) = &packet
            && command.action == mako_physics_v774::mount::COMMAND_START_RIDING_JUMP
        {
            log::info!("mount jump sent {}", command.jump_boost);
        }
        match &packet {
            Outgoing::PingRequest(ping) if trace => {
                log::info!("ping {} sent in tick {number}", ping.payload);
            }
            Outgoing::TickTimes(on) => log::info!("tick times asked {on} in tick {number}"),
            _ => {}
        }
        if trace && let Outgoing::Interact(InteractionPacket::Action(action)) = &packet {
            let at = action.location;
            log::info!(
                "dig trace sent status {} at {} {} {} sequence {} in tick {number}",
                action.status,
                at.x,
                at.y,
                at.z,
                action.sequence
            );
        }
        packet
            .send(sender)
            .map_err(|error| anyhow!("cannot send a packet: {error}"))?;
    }
    if trace {
        let p = bot.local.position();
        log::info!(
            "tick trace {number} pos {:.6} {:.6} {:.6} yaw {:.3} pitch {:.3} sprint {} sneak {} vel {:?} loading {}",
            p[0],
            p[1],
            p[2],
            bot.local.yaw(),
            bot.local.pitch(),
            bot.local.sprinting(),
            bot.local.crouching(),
            bot.local.velocity(),
            bot.local.is_loading()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use mako_protocol::packet::Packet;
    use mako_protocol::v774::play::clientbound::{GameEvent, SyncPosition};
    use mako_protocol::v774::play::serverbound::PlayerLoaded;

    use super::*;
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::{SpawnEntity, SyncEntityPosition};
    use mako_protocol::v774::hud::clientbound::{
        InitializeBorder, SetBorderCenter, SetBorderLerpSize, SetBorderSize,
    };
    use mako_world_v774::{Column, Section};

    const BLOCKS: &[u8] = br#"{
        "minecraft:air": {"states": [{"id": 0, "default": true}]},
        "minecraft:stone": {"states": [{"id": 1, "default": true}]}
    }"#;

    /// The place of the route `world-border`, with a floor of stone.
    fn on_stone() -> (Bot, Data) {
        let mut bot = Bot::new("Bot".into(), ItemRegistry::empty());
        bot.local.join(1, 0, false);
        let dimension = Dimension::OVERWORLD;
        let column = || Column {
            sections: vec![Section::Uniform(0); dimension.sections()],
            biomes: Vec::new(),
            sky_light: Vec::new(),
            block_light: Vec::new(),
            block_entities: Default::default(),
        };
        for x in 12..=14 {
            for z in -4..=-2 {
                bot.world.insert_column(x, z, column());
            }
        }
        for x in 200..=230 {
            for z in -56..=-25 {
                bot.world.set_block(x, 66, z, 1);
            }
        }
        let registry = BlockRegistry::from_blocks_report(BLOCKS).unwrap();
        let data = Data {
            physics: BlockPhysicsTable::new(&registry),
            items: ItemRegistry::empty(),
            registry,
        };
        (bot, data)
    }

    fn tell(bot: &mut Bot, event: PlayEvent) {
        receive(bot, NetMessage::Event(Box::new(event))).unwrap();
    }

    fn put_back(bot: &mut Bot) {
        let place = SyncPosition {
            teleport_id: 1,
            position: [212.5, 67.0, -40.5],
            motion: [0.0; 3],
            yaw: -90.0,
            pitch: 0.0,
            relative: 0,
        };
        tell(bot, PlayEvent::Position(place));
    }

    fn walk(bot: &mut Bot, data: &Data, ticks: u32) -> f64 {
        let input = Input {
            forward: true,
            ..Input::default()
        };
        for _ in 0..ticks {
            advance(bot, data, input);
        }
        bot.local.position()[0]
    }

    #[test]
    fn the_border_the_server_sets_stops_the_bot() {
        let (mut bot, data) = on_stone();
        let wide = 59_999_968.0;
        let first = InitializeBorder {
            center_x: 0.0,
            center_z: 0.0,
            old_diameter: wide,
            new_diameter: wide,
            lerp_time: 0,
            portal_teleport_boundary: 29_999_984,
            warning_blocks: 5,
            warning_time: 15,
        };
        tell(&mut bot, PlayEvent::InitializeBorder(Box::new(first)));
        put_back(&mut bot);
        assert!(walk(&mut bot, &data, 60) > 221.0);

        let center = SetBorderCenter { x: 212.5, z: -40.5 };
        tell(&mut bot, PlayEvent::BorderCenter(center));
        let small = SetBorderSize { diameter: 16.0 };
        tell(&mut bot, PlayEvent::BorderSize(small));
        put_back(&mut bot);
        // The edge is at 220.5 and the wall at the next whole block, 0.3 from the middle of the
        // body: the real client stops like that at an edge inside a block
        // (`1.21.11-border/size_0`).
        let far = walk(&mut bot, &data, 60);
        assert!((far - 220.7).abs() < 1.0e-6, "{far}");

        put_back(&mut bot);
        let shrink = SetBorderLerpSize {
            old_diameter: 16.0,
            new_diameter: 5.0,
            lerp_time: 100,
        };
        tell(&mut bot, PlayEvent::BorderLerpSize(shrink));
        for _ in 0..100 {
            advance(&mut bot, &data, Input::default());
        }
        assert_eq!(bot.world.ui.border.edges(0.0)[2], 215.0);
        let far = walk(&mut bot, &data, 60);
        assert!((far - 214.7).abs() < 1.0e-6, "{far}");
    }

    #[test]
    fn waiting_ends_at_a_message_at_the_timeout_and_on_a_lost_connection() {
        let (tx, rx) = mpsc::channel();
        let mut bot = Bot::new("Bot".into(), ItemRegistry::empty());
        tx.send(NetMessage::Ultrawarm(true)).unwrap();
        let start = Instant::now();
        receive_within(&rx, &mut bot, Duration::from_secs(30)).unwrap();
        assert!(bot.ultrawarm);
        assert!(start.elapsed() < Duration::from_secs(10));

        let start = Instant::now();
        receive_within(&rx, &mut bot, Duration::from_millis(20)).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(20));

        drop(tx);
        assert!(receive_within(&rx, &mut bot, Duration::from_secs(30)).is_err());
    }

    /// The real client joined a Grim server eight times, on the ground and in the air (Oracle
    /// traces run 52153000446): it moves only once the eight chunks around it are in. A bot that
    /// moved as soon as it had its own chunk was set back, and flagged where it fell.
    #[test]
    fn the_bot_starts_to_move_when_the_real_client_does() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mako-difftest/traces/1.21.11-network/grim-joins.json"
        );
        let joins: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let joins = joins.as_array().unwrap();
        assert_eq!(joins.len(), 8);
        for join in joins {
            let mut bot = Bot::new("Bot".into(), ItemRegistry::empty());
            bot.local.join(1, 0, false);
            bot.begin_loading();
            let mut chunks = std::collections::HashSet::new();
            let mut moves_with = None;
            for event in join["events"].as_array().unwrap() {
                let hex = event[4].as_str().unwrap();
                let body: Vec<u8> = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect();
                let id = event[2].as_i64().unwrap() as i32;
                if event[1] == "out" {
                    if id == PlayerLoaded::ID {
                        break;
                    }
                    continue;
                }
                match id {
                    SyncPosition::ID => {
                        let sync = SyncPosition::decode_body(&mut body.as_slice()).unwrap();
                        bot.apply(PlayEvent::Position(sync));
                    }
                    GameEvent::ID => {
                        let event = GameEvent::decode_body(&mut body.as_slice()).unwrap();
                        bot.apply(PlayEvent::GameEvent(event));
                    }
                    CHUNK_DATA => {
                        let at = |i: usize| i32::from_be_bytes(body[i..i + 4].try_into().unwrap());
                        chunks.insert((at(0), at(4)));
                        bot.world.insert_column(at(0), at(4), empty_column());
                    }
                    _ => {}
                }
                bot.update_loading(Instant::now());
                if !bot.local.is_loading() && moves_with.is_none() {
                    moves_with = Some(chunks.clone());
                }
            }
            let place = &join["place"];
            let chunks = moves_with.unwrap_or_else(|| panic!("still loading at {place}"));
            let [x, _, z] = bot.local.position();
            let (x, z) = ((x.floor() as i32) >> 4, (z.floor() as i32) >> 4);
            for (dx, dz) in [
                (-1, -1),
                (-1, 0),
                (-1, 1),
                (0, -1),
                (0, 1),
                (1, -1),
                (1, 0),
                (1, 1),
            ] {
                assert!(chunks.contains(&(x + dx, z + dz)), "{place}: {dx} {dz}");
            }
        }
    }

    /// Level Chunk with Light (protocol wiki); the recording has only its first bytes.
    const CHUNK_DATA: i32 = 0x2c;

    /// The server does not send the names of the items, so they have to come from the bot's own list.
    #[test]
    fn the_log_names_what_the_hands_hold() {
        let bucket = ("minecraft:bucket".into(), 0, serde_json::Map::new());
        let mut bot = Bot::new("Bot".into(), ItemRegistry::from_listing([bucket]));
        let slots = &mut bot.world.inventory.player_slots;
        for (slot, item_id) in [(36, 0), (45, 7)] {
            slots[slot].item_id = item_id;
            slots[slot].count = 1;
        }
        assert_eq!(bot.held_name(), "minecraft:bucket and something unknown");
        bot.world.inventory.player_slots[45].count = 0;
        assert_eq!(bot.held_name(), "minecraft:bucket and nothing");
    }

    const OWN_ID: i32 = 7;
    const HORSE: i32 = 25;
    const PARTNER: i32 = 26;

    fn empty_column() -> mako_world_v774::Column {
        mako_world_v774::Column {
            sections: vec![mako_world_v774::Section::Uniform(0); Dimension::OVERWORLD.sections()],
            biomes: Vec::new(),
            sky_light: Vec::new(),
            block_light: Vec::new(),
            block_entities: Default::default(),
        }
    }

    /// The real client moves only once the chunks around it are in (oracle run 52744569105). A bot
    /// that starts on its own chunk alone takes a wall in the next one for open space and is pushed
    /// into it.
    #[test]
    fn the_bot_waits_for_the_chunks_around_it() {
        let (mut bot, _) = beside_a_horse(&["minecraft:horse", ENTITY_PLAYER]);
        bot.begin_loading();
        bot.loading.chunks_coming(Instant::now());
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            if (x, z) == (0, 0) {
                continue;
            }
            bot.update_loading(Instant::now());
            assert!(bot.local.is_loading(), "started without chunk {x} {z}");
            bot.world.insert_column(x, z, empty_column());
        }
        bot.update_loading(Instant::now());
        assert!(!bot.local.is_loading());
        assert!(!bot.loading.is_open());
        assert!(matches!(bot.outgoing[..], [Outgoing::PlayerLoaded(_)]));
    }

    /// The bot on a stone floor, a horse 2 blocks in front of it (east) and a player behind it.
    fn beside_a_horse(names: &[&str]) -> (Bot, Data) {
        let mut bot = Bot::new("Bot".into(), ItemRegistry::empty());
        let blocks = br#"{
            "minecraft:air": {"states": [{"id": 0, "default": true}]},
            "minecraft:stone": {"states": [{"id": 1, "default": true}]}
        }"#;
        let registry = BlockRegistry::from_blocks_report(blocks).unwrap();
        bot.world.insert_column(0, 0, empty_column());
        for x in 0..16 {
            for z in 0..16 {
                bot.world.set_block(x, 66, z, 1);
            }
        }
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        let mut lookups = mako_world_v774::RegistryLookups::empty();
        lookups.set_names("minecraft:entity_type", &names);
        bot.world.registries = lookups;
        bot.local.join(OWN_ID, 0, false);
        bot.apply(PlayEvent::Position(SyncPosition {
            teleport_id: 1,
            position: [4.5, 67.0, 8.5],
            motion: [0.0; 3],
            yaw: -90.0,
            pitch: 20.0,
            relative: 0,
        }));
        bot.local.finish_loading(&mut bot.outgoing);
        bot.outgoing.clear();
        for (entity_id, kind, x) in [(HORSE, 0, 6.5), (PARTNER, 1, 1.5)] {
            bot.apply(PlayEvent::SpawnEntity(Box::new(SpawnEntity {
                entity_id,
                uuid: entity_id as u128,
                kind,
                position: [x, 67.0, 8.5],
                velocity: LpVec3([0.0; 3]),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
            })));
        }
        let data = Data {
            physics: BlockPhysicsTable::new(&registry),
            items: ItemRegistry::empty(),
            registry,
        };
        (bot, data)
    }

    fn click(bot: &mut Bot, data: &Data, key: Key) -> Vec<String> {
        let eye = bot.local.eye().to_array();
        bot.local.press(key);
        bot.local.gather_pushers(&bot.world, &bot.name);
        mouse_look::frame(bot, |bot| {
            let collider = WorldCollider::new(&bot.world, &data.registry).with_table(&data.physics);
            bot.local.advance(
                TICK.as_secs_f32(),
                Input::default(),
                &collider,
                &mut bot.outgoing,
            );
        });
        let sent = std::mem::take(&mut bot.outgoing);
        let clicks = sent.iter().filter_map(|packet| match packet {
            Outgoing::Interact(InteractionPacket::Attack(click)) => Some(click),
            _ => None,
        });
        clicks.map(|click| bot.clicked(click, eye)).collect()
    }

    #[test]
    fn a_click_reaches_an_entity_only_when_its_kind_has_a_name() {
        let named = ["minecraft:horse", ENTITY_PLAYER];
        let (mut bot, data) = beside_a_horse(&named);
        let used = click(&mut bot, &data, Key::Use);
        assert!(!used.is_empty());
        for line in used {
            assert!(
                line.starts_with("use sent: minecraft:horse 25 at distance 1."),
                "{line}"
            );
        }
        let (mut bot, data) = beside_a_horse(&named);
        let hit = click(&mut bot, &data, Key::Attack);
        assert_eq!(hit.len(), 1);
        assert!(hit[0].starts_with("hit sent: minecraft:horse 25 at distance 1."));

        let (mut bot, data) = beside_a_horse(&[]);
        assert_eq!(click(&mut bot, &data, Key::Use), Vec::<String>::new());
        let (mut bot, data) = beside_a_horse(&[]);
        assert_eq!(click(&mut bot, &data, Key::Attack), Vec::<String>::new());
    }

    #[test]
    fn it_turns_to_another_player_and_not_to_a_horse() {
        let (bot, _) = beside_a_horse(&["minecraft:horse", ENTITY_PLAYER]);
        assert_eq!(bot.nearest_other_player(), Some([1.5, 67.0, 8.5]));
        let (bot, _) = beside_a_horse(&[]);
        assert_eq!(bot.nearest_other_player(), None);
    }

    /// The crosshair goes by the place a moving player is shown at. In Grim run 52815233408 a player
    /// ran past the bot: the bot looked at the newer place from the server and hit only the ground.
    #[test]
    fn it_aims_at_a_running_player_where_the_crosshair_finds_them() {
        let (mut bot, data) = beside_a_horse(&["minecraft:horse", ENTITY_PLAYER]);
        bot.apply(PlayEvent::SyncEntityPosition(SyncEntityPosition {
            entity_id: PARTNER,
            position: [6.0, 67.0, 8.5],
            motion: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
        }));
        click(&mut bot, &data, Key::Use);
        assert_eq!(bot.nearest_other_player(), Some([3.0, 67.0, 8.5]));
    }
}
