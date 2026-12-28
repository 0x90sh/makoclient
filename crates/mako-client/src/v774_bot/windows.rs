//! The windows of the 1.21.11 bot: its own inventory and what the server opens. The words of the
//! route go through the screen of the windowed game ([`ContainerScreen`]), so the clicks on the
//! wire are the real client's.
//!
//! A server answers a click only when it saw another result than the client, so every slot it
//! sends after a click is counted: `corrected` if it changed something here, `repeated` if it did
//! not, which is what a wrong item hash in the click looks like. A route has to keep everything
//! else away from the inventory while a window is open.
//!
//! Not here: the creative window, the recipe book, scrolling and picking inside bundles.

use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use mako_client_v774::keybinds::Bind;
use mako_client_v774::v774_containers::{
    ContainerPacket, ContainerScreen, ContainerTextures, PlayerView, swings,
};
use mako_client_v774::v774_crafting::{menu_slot_under, table_open, table_slot_rect};
use mako_client_v774::v774_edit::Mods;
use mako_client_v774::v774_hud::{inventory_origin, inventory_slot_rect};
use mako_client_v774::v774_menu_keys::BoundInput;
use mako_protocol::v774::PlayEvent;
use mako_protocol::v774::entities::clientbound::CloseContainer as ClosedContainer;
use mako_protocol::v774::entities::serverbound::{CloseContainer, ContainerClick, PlayerCommand};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::Slot;
use mako_world_v774::menus::{mount_menu, vehicle_has_inventory};
use mako_world_v774::{InventoryState, ItemRegistry, World};
use winit::keyboard::KeyCode;

use crate::bot::route::{Spot, WindowAction, WindowKey};
use crate::game_options::GameOptions;

/// The GUI the pointer moves in; only places inside the window matter.
const SIZE: (f32, f32) = (427.0, 240.0);
const PANEL: (f32, f32) = (3.0, 3.0);
const BESIDE: (f32, f32) = (-20.0, 20.0);
/// From the corner of a slot's cell in the inventory and the crafting table to its middle.
const CELL_MIDDLE: f32 = 9.0;

#[derive(Debug, Clone, PartialEq)]
pub enum WindowPacket {
    /// A stack is thrown: the arm swings before the click.
    Swing,
    /// The inventory key on a mount: the server opens the window.
    Ask(PlayerCommand),
    Container(ContainerPacket),
}

/// What the words of a route need besides the windows themselves.
pub struct Hands<'a> {
    pub items: &'a ItemRegistry,
    pub options: &'a GameOptions,
    pub player: PlayerView,
    /// What the player rides, and the packet that asks for its inventory.
    pub vehicle: Option<(i32, PlayerCommand)>,
    pub button: u8,
    pub shift: bool,
}

/// Where the pointer is when a window opens: nowhere the words for windows lead to.
const AWAY: (f32, f32) = (-1.0, -1.0);

/// The slots a packet can change: the cursor, the player's and those of the open window.
#[derive(PartialEq)]
struct Contents(Vec<Slot>);

impl Contents {
    fn of(inventory: &InventoryState) -> Self {
        let window = inventory.open_container.iter();
        let window = window.flat_map(|open| &open.slots);
        let own = std::iter::once(&inventory.cursor).chain(&inventory.player_slots);
        Self(own.chain(window).cloned().collect())
    }

    /// The first stack that is another one in `after`: how it was and how it is.
    fn first_change(&self, after: &Self) -> Option<String> {
        for (at, (was, is)) in self.0.iter().zip(&after.0).enumerate() {
            if was != is {
                log::info!("window slot {at}: was {was:?} is {is:?}");
            }
        }
        let mut stacks = self.0.iter().zip(&after.0);
        let (was, is) = stacks.find(|(was, is)| was != is)?;
        let text = |stack: &Slot| format!("{} of item {}", stack.count, stack.item_id);
        Some(format!("{}, not {}", text(is), text(was)))
    }
}

pub struct Windows {
    screen: ContainerScreen,
    textures: ContainerTextures,
    language: HashMap<String, String>,
    /// The names of the entity types, which the bot's world does not have.
    kinds: Vec<String>,
    open: bool,
    pointer: (f32, f32),
    /// A click went out since the window opened.
    clicked: bool,
    clicks: u32,
    corrected: u32,
    repeated: u32,
    outgoing: Vec<WindowPacket>,
    #[cfg(test)]
    said: Vec<String>,
}

impl Windows {
    pub fn new() -> Self {
        Self {
            screen: ContainerScreen::new(),
            textures: ContainerTextures::empty(),
            language: HashMap::new(),
            kinds: Vec::new(),
            open: false,
            pointer: AWAY,
            clicked: false,
            clicks: 0,
            corrected: 0,
            repeated: 0,
            outgoing: Vec::new(),
            #[cfg(test)]
            said: Vec::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The packets to send, in order.
    pub fn outgoing(&mut self) -> impl Iterator<Item = WindowPacket> + '_ {
        self.outgoing
            .drain(..)
            .inspect(|packet| log::info!("window sends {packet:?}"))
    }

    pub fn set_kinds(&mut self, kinds: Vec<String>) {
        self.kinds = kinds;
    }

    fn kind_of(&self, world: &World, entity: i32) -> Option<String> {
        let kind = world.entities.get(entity)?.kind;
        self.kinds.get(usize::try_from(kind).ok()?).cloned()
    }

    /// The names the item hashes in the clicks are made from.
    pub fn set_lookups(&mut self, lookups: &mako_world_v774::RegistryLookups) {
        let mut lookups = lookups.clone();
        crate::v774_game::fill_static_registries(&mut lookups);
        self.screen.set_lookups(&lookups);
    }

    fn say(&mut self, line: String) {
        log::info!("{line}");
        #[cfg(test)]
        self.said.push(line);
    }

    /// The last lines of a route's log.
    pub fn report(&mut self) {
        self.say(format!("window clicks: {}", self.clicks));
        self.say(format!(
            "window answers: {} corrected, {} repeated",
            self.corrected, self.repeated
        ));
    }

    /// Takes over an event about windows and slots. Returns whether it was one.
    pub fn apply(&mut self, event: &PlayEvent, world: &mut World, items: &ItemRegistry) -> bool {
        let before = (self.open && self.clicked).then(|| Contents::of(&world.inventory));
        let what = match event {
            PlayEvent::OpenScreen(screen) => {
                world.inventory.open_screen(screen);
                let handled = self.screen.open(&world.inventory, &self.language);
                self.open = handled || table_open(&world.inventory);
                self.opened();
                self.say(format!("window opened: kind {}", screen.kind));
                return true;
            }
            PlayEvent::OpenHorseScreen(screen) => {
                if let Some(name) = self.kind_of(world, screen.entity_id)
                    && let Some(kind) = mount_menu(&name, screen.columns)
                {
                    let (id, mob) = (screen.container_id, screen.entity_id);
                    let title = Nbt::String(name.clone());
                    world.inventory.open_mount(id, kind, mob, title);
                    self.open = self.screen.open(&world.inventory, &self.language);
                    self.clicked = false;
                    self.say(format!("window opened: {name}"));
                }
                return true;
            }
            PlayEvent::CloseContainer(container) => {
                if world.inventory.close_container(container) && self.open {
                    self.screen.close();
                    self.open = false;
                    self.say("window closed by the server".into());
                }
                return true;
            }
            PlayEvent::DeclareRecipes(recipes) => {
                world.inventory.set_property_sets(&recipes.property_sets);
                self.screen.set_recipes(recipes);
                return true;
            }
            PlayEvent::MerchantOffers(offers) => {
                self.screen.set_offers(&mut world.inventory, offers);
                return true;
            }
            PlayEvent::ContainerSetContent(content) => {
                world.inventory.apply_content(content, items);
                self.follow(world, items);
                format!("all slots of window {}", content.container_id)
            }
            PlayEvent::ContainerSetSlot(slot) => {
                world.inventory.apply_slot(slot, items);
                self.follow(world, items);
                format!("slot {} of window {}", slot.slot, slot.container_id)
            }
            PlayEvent::SetCursorItem(item) => {
                world.inventory.apply_cursor(item);
                "the cursor".into()
            }
            PlayEvent::SetPlayerInventory(slot) => {
                world.inventory.apply_player_inventory(slot);
                format!("inventory slot {}", slot.slot)
            }
            _ => return false,
        };
        if let Some(before) = before {
            let after = Contents::of(&world.inventory);
            if before == after {
                self.repeated += 1;
                self.say(format!("window answer: the server repeated {what}"));
            } else {
                self.corrected += 1;
                let change = before.first_change(&after).unwrap_or_default();
                self.say(format!(
                    "window answer: the server corrected {what}: {change}"
                ));
            }
        }
        true
    }

    /// An anvil tells the server the name of a new item.
    fn follow(&mut self, world: &mut World, items: &ItemRegistry) {
        let packet = self.screen.sync(
            &mut world.inventory,
            &world.registries,
            items,
            &self.language,
        );
        self.outgoing.extend(packet.map(WindowPacket::Container));
    }

    pub fn act(
        &mut self,
        action: WindowAction,
        world: &mut World,
        hands: &Hands<'_>,
    ) -> Result<()> {
        if !self.open && action != WindowAction::Inventory {
            bail!("no window is open for {action:?}");
        }
        if action == WindowAction::Inventory
            && !self.open
            && let Some((id, ask)) = hands.vehicle
            && let Some(name) = self.kind_of(world, id)
            && vehicle_has_inventory(&name)
        {
            self.outgoing.push(WindowPacket::Ask(ask));
            self.say(format!("window asked for: {name}"));
            return Ok(());
        }
        world.inventory.creative = hands.player.creative;
        world.inventory.xp_level = hands.player.xp_level;
        let inventory = &mut world.inventory;
        let packets = match action {
            WindowAction::Inventory if !self.open => {
                if hands.player.creative {
                    bail!("the bot has no creative window");
                }
                self.open = true;
                self.opened();
                self.screen.own_inventory_opened();
                self.say("window opened: own inventory".into());
                Vec::new()
            }
            WindowAction::Inventory | WindowAction::Close => vec![self.close(inventory)],
            WindowAction::Over(spot) => {
                self.point_at(spot, true, inventory, hands.items)?;
                Vec::new()
            }
            WindowAction::Down(spot) => {
                self.point_at(spot, false, inventory, hands.items)?;
                self.press(inventory, hands)
            }
            WindowAction::Up(spot) => {
                self.point_at(spot, false, inventory, hands.items)?;
                self.release(inventory, hands)
            }
            WindowAction::Key(key) => self.key(key, inventory, hands),
        };
        // An anvil takes over the name of a new item as the click is played out.
        if packets
            .iter()
            .any(|packet| matches!(packet, ContainerPacket::Click(_)))
        {
            self.follow(world, hands.items);
        }
        for packet in packets {
            let packet = match packet {
                ContainerPacket::Close(_) if self.open => self.close(&mut world.inventory),
                ContainerPacket::Click(click) => {
                    self.count(&click);
                    if swings(&click) {
                        self.outgoing.push(WindowPacket::Swing);
                    }
                    ContainerPacket::Click(click)
                }
                packet => packet,
            };
            self.outgoing.push(WindowPacket::Container(packet));
        }
        Ok(())
    }

    fn opened(&mut self) {
        self.clicked = false;
        self.pointer = AWAY;
    }

    fn count(&mut self, click: &ContainerClick) {
        self.clicked = true;
        self.clicks += 1;
        self.say(format!(
            "window click: slot {} button {} mode {}{}",
            click.slot,
            click.button,
            click.mode,
            if swings(click) { ", arm swing" } else { "" }
        ));
    }

    fn close(&mut self, inventory: &mut InventoryState) -> ContainerPacket {
        let container_id = inventory.open_container.as_ref().map_or(0, |open| open.id);
        inventory.close_container(&ClosedContainer { container_id });
        self.screen.close();
        self.open = false;
        self.say("window closed".into());
        ContainerPacket::Close(CloseContainer { container_id })
    }

    /// Moves the pointer, which spreads a stack over the slots it passes with a button held. A press
    /// or a release where the pointer already is moves nothing.
    fn point_at(
        &mut self,
        spot: Spot,
        moved: bool,
        inventory: &InventoryState,
        items: &ItemRegistry,
    ) -> Result<()> {
        let served = self.screen.is_open(inventory);
        let corner = self
            .screen
            .corner(SIZE)
            .filter(|_| served)
            .unwrap_or_else(|| inventory_origin(SIZE.0, SIZE.1));
        let cell = if table_open(inventory) {
            table_slot_rect
        } else {
            inventory_slot_rect
        };
        let (x, y) = match spot {
            Spot::Slot(menu) if served => self.screen.slot_middle(menu),
            Spot::Slot(menu) => {
                cell((0.0, 0.0), menu).map(|(x, y)| (x + CELL_MIDDLE, y + CELL_MIDDLE))
            }
            Spot::Panel => Some(PANEL),
            Spot::Beside => Some(BESIDE),
            Spot::At(x, y) => Some((x, y)),
        }
        .with_context(|| format!("the window has no {spot:?}"))?;
        let pointer = (corner.0 + x, corner.1 + y);
        if !moved && pointer == self.pointer {
            return Ok(());
        }
        self.pointer = pointer;
        self.screen.drag(self.pointer, SIZE);
        if served {
            self.screen.drag_over(inventory, items);
        } else {
            let slot = self.own_slot(inventory);
            self.screen.menu_drag(inventory, items, slot);
        }
        Ok(())
    }

    /// The slot of the own inventory or the crafting table under the pointer.
    fn own_slot(&self, inventory: &InventoryState) -> i16 {
        menu_slot_under(self.pointer, SIZE, SIZE.0, table_open(inventory))
    }

    fn slot(&self, inventory: &InventoryState) -> i16 {
        if self.screen.is_open(inventory) {
            self.screen.pointer_slot()
        } else {
            self.own_slot(inventory)
        }
    }

    fn press(&mut self, inventory: &mut InventoryState, hands: &Hands<'_>) -> Vec<ContainerPacket> {
        let button = hands.button as i8;
        if hands.button > 1 {
            let input = bound(Bind::Mouse(hands.button), hands);
            let slot = self.slot(inventory);
            let creative = hands.player.creative;
            let click =
                self.screen
                    .extra_press(inventory, hands.items, slot, input, button, creative);
            return clicks(click);
        }
        if self.screen.is_open(inventory) {
            return self.screen.press(
                inventory,
                hands.items,
                &self.textures,
                self.pointer,
                SIZE,
                button,
                hands.shift,
                hands.player,
            );
        }
        let slot = self.own_slot(inventory);
        clicks(
            self.screen
                .menu_press(inventory, hands.items, slot, button, hands.shift),
        )
    }

    fn release(
        &mut self,
        inventory: &mut InventoryState,
        hands: &Hands<'_>,
    ) -> Vec<ContainerPacket> {
        let button = hands.button as i8;
        if hands.button > 1 {
            let input = bound(Bind::Mouse(hands.button), hands);
            let slot = self.slot(inventory);
            return clicks(
                self.screen
                    .extra_release(inventory, hands.items, slot, input, button),
            );
        }
        self.screen.release();
        if self.screen.is_open(inventory) {
            return self
                .screen
                .release_click(inventory, hands.items, button, hands.shift);
        }
        let slot = self.own_slot(inventory);
        clicks(
            self.screen
                .menu_release(inventory, hands.items, slot, button, hands.shift),
        )
    }

    fn key(
        &mut self,
        key: WindowKey,
        inventory: &mut InventoryState,
        hands: &Hands<'_>,
    ) -> Vec<ContainerPacket> {
        let code = match key {
            WindowKey::Hotbar(slot) => DIGITS[usize::from(slot).min(DIGITS.len() - 1)],
            WindowKey::Offhand => KeyCode::KeyF,
            WindowKey::Drop => KeyCode::KeyQ,
        };
        let input = bound(Bind::Key(code), hands);
        let creative = hands.player.creative;
        if self.screen.is_open(inventory) {
            let mods = Mods {
                shift: hands.shift,
                ..Mods::default()
            };
            return self
                .screen
                .key(
                    inventory,
                    hands.items,
                    code,
                    None,
                    input,
                    mods,
                    creative,
                    &self.language,
                )
                .unwrap_or_default();
        }
        let slot = self.own_slot(inventory).max(-1);
        clicks(
            self.screen
                .menu_key(inventory, hands.items, slot, input, 0, false, creative),
        )
    }
}

const DIGITS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

fn bound(bind: Bind, hands: &Hands<'_>) -> BoundInput {
    BoundInput::of(bind, &hands.options.keys, &hands.options.modern)
}

fn clicks(clicks: impl IntoIterator<Item = ContainerClick>) -> Vec<ContainerPacket> {
    clicks.into_iter().map(ContainerPacket::Click).collect()
}

#[cfg(test)]
mod tests {
    use mako_client_v774::v774_containers::ContainerPacket::{Click, Close};
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::{OpenHorseScreen, OpenScreen, SpawnEntity};
    use mako_protocol::v774::slot::clientbound::{ContainerSetContent, ContainerSetSlot};
    use mako_world_v774::Dimension;

    use super::*;
    use crate::bot::route::Route;

    const CHEST: i32 = 2;
    const CHEST_SLOTS: usize = 27;
    const ANVIL: i32 = 8;
    const FURNACE: i32 = 14;
    const SHULKER_BOX: i32 = 20;
    /// Slots of a donkey's window above the player's, with a chest, and those of a horse.
    const DONKEY_SLOTS: usize = 17;
    const HORSE_SLOTS: usize = 2;
    const MOUNTS: [&str; 2] = ["minecraft:donkey", "minecraft:horse"];
    const ITEMS: [(&str, i32); 13] = [
        ("cobblestone", 64),
        ("dirt", 64),
        ("stone", 64),
        ("diamond_sword", 1),
        ("diamond", 64),
        ("saddle", 1),
        ("iron_horse_armor", 1),
        ("raw_iron", 64),
        ("bundle", 1),
        ("shulker_box", 1),
        ("enchanted_book", 1),
        ("diamond_pickaxe", 1),
        ("potion", 1),
    ];

    /// What `window-stacks.route` puts into its shulker box.
    const IN_THE_BOX: [&str; 3] = ["diamond_pickaxe", "potion", "bundle"];

    fn items() -> ItemRegistry {
        ItemRegistry::from_listing(
            ITEMS.map(|(name, max)| (format!("minecraft:{name}"), max, serde_json::Map::new())),
        )
    }

    fn stack(name: &str, count: i32) -> Slot {
        let item_id = ITEMS.iter().position(|(item, _)| *item == name).unwrap();
        Slot {
            count,
            item_id: item_id as i32,
            ..Slot::empty()
        }
    }

    /// Plays routes without a server: it opens the block that was set last, first a chest, or the window
    /// of the mount, and gives back what the cursor holds when a window closes.
    struct Game {
        world: World,
        items: ItemRegistry,
        options: GameOptions,
        windows: Windows,
        kind: i32,
        chest: Vec<Slot>,
        /// The entity id of what the player rides.
        mount: Option<i32>,
        sent: Vec<WindowPacket>,
    }

    impl Game {
        fn new(chest: &[(usize, &str, i32)]) -> Self {
            let mut slots = vec![Slot::empty(); CHEST_SLOTS];
            for &(slot, name, count) in chest {
                slots[slot] = stack(name, count);
            }
            let mut windows = Windows::new();
            windows.set_kinds(MOUNTS.map(String::from).to_vec());
            Self {
                world: World::new(Dimension::OVERWORLD),
                items: items(),
                options: GameOptions::default(),
                windows,
                kind: CHEST,
                chest: slots,
                mount: None,
                sent: Vec::new(),
            }
        }

        fn receive(&mut self, event: &PlayEvent) {
            assert!(self.windows.apply(event, &mut self.world, &self.items));
        }

        fn open_chest(&mut self) {
            self.receive(&PlayEvent::OpenScreen(OpenScreen {
                container_id: 3,
                kind: self.kind,
                title: Nbt::String("Chest".into()),
            }));
            self.fill();
        }

        fn open_mount(&mut self, entity_id: i32) {
            let columns = if self.chest.len() == DONKEY_SLOTS {
                5
            } else {
                0
            };
            self.receive(&PlayEvent::OpenHorseScreen(OpenHorseScreen {
                container_id: 3,
                columns,
                entity_id,
            }));
            self.fill();
        }

        /// The player gets on a mount with a saddle.
        fn mount(&mut self, name: &str) {
            let kind = MOUNTS
                .iter()
                .position(|mount| name.contains(mount))
                .unwrap() as i32;
            let id = 20 + kind;
            self.world.entities.spawn(&SpawnEntity {
                entity_id: id,
                uuid: id as u128,
                kind,
                position: [0.0; 3],
                velocity: LpVec3([0.0; 3]),
                pitch: 0,
                yaw: 0,
                head_yaw: 0,
                data: 0,
            });
            let slots = [DONKEY_SLOTS, HORSE_SLOTS][kind as usize];
            self.chest = vec![Slot::empty(); slots];
            self.chest[0] = stack("saddle", 1);
            if slots > HORSE_SLOTS {
                self.chest[HORSE_SLOTS] = stack("cobblestone", 64);
            }
            self.mount = Some(id);
        }

        fn fill(&mut self) {
            let player = &self.world.inventory.player_slots[9..45];
            let content = ContainerSetContent {
                container_id: 3,
                state_id: 1,
                items: self.chest.iter().chain(player).cloned().collect(),
                carried_item: Slot::empty(),
            };
            self.receive(&PlayEvent::ContainerSetContent(Box::new(content)));
        }

        fn command(&mut self, command: &str) {
            let words: Vec<_> = command.split(' ').collect();
            let slots = &mut self.world.inventory.player_slots;
            match words.as_slice() {
                ["/clear", ..] => slots.fill(Slot::empty()),
                ["/ride", _, "dismount"] => self.mount = None,
                ["/ride", _, "mount", mount] => self.mount(mount),
                ["/give", _, item @ .., count] => {
                    let name = item[0].split('[').next().unwrap();
                    let free = (36..45).find(|&slot| slots[slot].is_empty()).unwrap();
                    slots[free] = stack(name, count.parse().unwrap());
                }
                ["/setblock", _, _, _, block, ..] => {
                    let (kind, slots) = match block.split(['[', '{']).next() {
                        Some("anvil") => (ANVIL, vec![Slot::empty(); 3]),
                        Some("furnace") => (FURNACE, vec![Slot::empty(); 3]),
                        Some("shulker_box") => {
                            let mut slots = vec![Slot::empty(); CHEST_SLOTS];
                            for (slot, name) in slots.iter_mut().zip(IN_THE_BOX) {
                                *slot = stack(name, 1);
                            }
                            (SHULKER_BOX, slots)
                        }
                        _ => return,
                    };
                    (self.kind, self.chest) = (kind, slots);
                }
                _ => {}
            }
        }

        fn play(&mut self, route: &str) -> Result<()> {
            let route = Route::parse(route)?;
            for tick in 0..route.len() {
                let frame = route.frame(tick).unwrap();
                if let Some(chat) = &frame.chat {
                    self.command(chat);
                }
                let hands = Hands {
                    items: &self.items,
                    options: &self.options,
                    player: PlayerView {
                        xp_level: 0,
                        creative: false,
                    },
                    vehicle: self.mount.map(|id| {
                        let ask = PlayerCommand {
                            entity_id: 1,
                            action: 0,
                            jump_boost: 0,
                        };
                        (id, ask)
                    }),
                    button: frame.button,
                    shift: frame.shift,
                };
                let mut asked = false;
                for action in &frame.window {
                    let held = self.world.inventory.cursor.clone();
                    self.windows.act(*action, &mut self.world, &hands)?;
                    let sent: Vec<_> = self.windows.outgoing().collect();
                    if let Some(open) = &self.world.inventory.open_container {
                        let slots = self.chest.len();
                        self.chest.clone_from_slice(&open.slots[..slots]);
                    }
                    if sent.iter().any(is_close) {
                        self.world.inventory.cursor = Slot::empty();
                        self.world.inventory.insert_stack(held, &self.items);
                    }
                    asked |= sent
                        .iter()
                        .any(|packet| matches!(packet, WindowPacket::Ask(_)));
                    self.sent.extend(sent);
                }
                if let Some(mount) = self.mount.filter(|_| asked) {
                    self.open_mount(mount);
                }
                if frame.right_click && !self.windows.is_open() {
                    self.open_chest();
                }
            }
            Ok(())
        }

        /// The slot, button and mode of the clicks sent, `None` for a swing or a close.
        fn clicked(&mut self) -> Vec<Option<(i16, i8, i32)>> {
            let sent = self.sent.drain(..);
            sent.map(|packet| match packet {
                WindowPacket::Container(Click(click)) => {
                    Some((click.slot, click.button, click.mode))
                }
                _ => None,
            })
            .collect()
        }
    }

    fn is_close(packet: &WindowPacket) -> bool {
        matches!(packet, WindowPacket::Container(Close(_)))
    }

    #[test]
    fn a_stack_from_a_chest_goes_over_the_panel_and_beside_the_window() {
        let mut game = Game::new(&[(0, "cobblestone", 64)]);
        game.play("1 rclick\n1 click=0\n1 click=panel\n1 click=panel button=3\n1 click=beside")
            .unwrap();
        assert_eq!(
            game.clicked(),
            [
                Some((0, 0, 0)),
                Some((-1, 0, 0)),
                Some((-1, 3, 0)),
                None,
                Some((-999, 0, 0)),
            ]
        );
        assert!(game.world.inventory.cursor.is_empty());
    }

    #[test]
    fn stacks_move_with_shift_and_keys_and_spread() {
        let mut game = Game::new(&[(0, "cobblestone", 30), (1, "dirt", 5)]);
        game.play("1 rclick\n1 click=1 shift\n1 over=0 key=2\n1 over=55 key=drop\n1 close")
            .unwrap();
        assert_eq!(
            game.clicked(),
            [
                Some((1, 0, 1)),
                Some((0, 1, 2)),
                None,
                Some((55, 0, 4)),
                None,
            ]
        );
        assert!(!game.windows.is_open());
        game.play("1 inventory\n1 click=37\n1 down=9 over=9 over=10 up=11 button=1")
            .unwrap();
        let slots = &game.world.inventory.player_slots;
        assert!((9..12).all(|slot| slots[slot] == stack("cobblestone", 1)));
        assert_eq!(game.windows.said[0], "window opened: kind 2");
        assert!(game.windows.is_open());
        game.play("1 inventory").unwrap();
        assert!(!game.windows.is_open());
    }

    #[test]
    fn an_answer_counts_only_after_a_click_in_an_open_window() {
        let mut game = Game::new(&[(0, "cobblestone", 64)]);
        let slot = |slot, item| {
            PlayEvent::ContainerSetSlot(Box::new(ContainerSetSlot {
                container_id: 3,
                state_id: 2,
                slot,
                item,
            }))
        };
        game.play("1 rclick").unwrap();
        game.receive(&slot(5, stack("diamond", 1)));
        game.play("1 click=0").unwrap();
        assert_eq!((game.windows.corrected, game.windows.repeated), (0, 0));
        game.receive(&slot(0, Slot::empty()));
        game.receive(&slot(0, stack("cobblestone", 64)));
        assert_eq!((game.windows.corrected, game.windows.repeated), (1, 1));
        game.play("1 close").unwrap();
        game.receive(&slot(6, stack("diamond", 1)));
        assert_eq!((game.windows.corrected, game.windows.repeated), (1, 1));
    }

    #[test]
    fn words_that_reach_nothing_stop_the_route() {
        let mut game = Game::new(&[]);
        assert!(game.play("1 click=0").is_err());
        assert!(game.play("1 rclick\n1 click=63").is_err());
    }

    #[test]
    fn the_inventory_key_asks_a_mount_for_its_window() {
        let mut game = Game::new(&[]);
        game.play("chat /ride Bot mount @e[type=minecraft:donkey]\n1 inventory\n1 click=2")
            .unwrap();
        assert!(matches!(
            game.sent[..],
            [WindowPacket::Ask(_), WindowPacket::Container(Click(_))]
        ));
        assert_eq!(game.world.inventory.cursor, stack("cobblestone", 64));
        game.play("1 close\nchat /ride Bot dismount\n1 inventory")
            .unwrap();
        assert_eq!(
            game.windows.said.last().unwrap(),
            "window opened: own inventory"
        );
    }

    /// The route's own `expect-log` lines, so a change to it that clicks less is seen here and not
    /// first on the server.
    #[test]
    fn the_route_for_the_anticheat_clicks_what_it_expects() {
        plays_as_expected(
            include_str!("../../../../tools/anticheat-1211/scenarios/window-clicks.route"),
            &[
                (0, "cobblestone", 64),
                (1, "cobblestone", 20),
                (4, "dirt", 33),
            ],
        );
    }

    #[test]
    fn the_route_with_component_stacks_clicks_what_it_expects() {
        plays_as_expected(
            include_str!("../../../../tools/anticheat-1211/scenarios/window-stacks.route"),
            &[],
        );
    }

    #[test]
    fn the_route_on_mounts_clicks_what_it_expects() {
        plays_as_expected(
            include_str!("../../../../tools/anticheat-1211/scenarios/window-mount.route"),
            &[],
        );
    }

    fn plays_as_expected(route: &str, chest: &[(usize, &str, i32)]) {
        let mut game = Game::new(chest);
        game.play(route).unwrap();
        game.windows.report();
        let said = game.windows.said.join("\n");
        let expected: Vec<_> = route
            .lines()
            .filter_map(|line| line.strip_prefix("# expect-log: "))
            .collect();
        assert!(expected.len() > 10);
        for line in expected {
            assert!(said.contains(line), "no {line:?} in\n{said}");
        }
        assert!(!game.windows.is_open());
    }
}
