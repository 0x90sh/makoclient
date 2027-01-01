//! Windows whose slots belong to the block: whatever two players do at one of them, nothing is lost
//! or doubled.

use super::super::super::super::chests::MAX_CONTAINERS;
use super::super::super::super::guests::Guest as Known;
use super::super::super::super::items::Rng;
use super::super::super::super::save::SavedItemV774;
use super::super::super::hostile_tests::Guest;
use super::*;

const GUEST: u64 = 2;
const PLAYERS: [u64; 2] = [OWNER, GUEST];
const ROUNDS: usize = 8;
const STEPS: usize = 250;
const MOST_ITEMS: usize = 20;

/// The window of one player as the server told it.
#[derive(Default)]
struct Seen {
    window: i32,
    state: i32,
    slots: Vec<Slot>,
    numbers: BTreeMap<i16, i16>,
}

impl Seen {
    fn hear(&mut self, payloads: Vec<Vec<u8>>) {
        for payload in payloads {
            if let Ok(open) = OpenScreen::decode(&payload) {
                self.window = open.container_id;
                self.numbers.clear();
            } else if let Ok(content) = ContainerSetContent::decode(&payload) {
                if content.container_id == self.window {
                    self.state = content.state_id;
                    self.slots = content.items;
                }
            } else if let Ok(number) = ContainerSetData::decode(&payload) {
                assert_eq!(number.container_id, self.window);
                self.numbers.insert(number.property, number.value);
            } else if CloseContainer::decode(&payload).is_ok() {
                self.window = 0;
            }
        }
    }
}

/// The own menu makes one button of each of these.
fn made_of(item: &str) -> String {
    let item = match item {
        "minecraft:stone_button" => "minecraft:stone",
        "minecraft:oak_button" => "minecraft:oak_planks",
        other => other,
    };
    item.to_owned()
}

struct Two {
    seat: Seat,
    guest: Guest,
    seen: [Seen; 2],
}

impl Two {
    fn at(block: u32) -> Self {
        let mut seat = Seat::at(block);
        let known = Known::new("Guest".into(), None);
        let guest = seat
            .server
            .guest_known(known, GUEST, PlayerMode::Survival, false);
        seat.order(&format!("tp Guest 1.5 {} 0.5", seat.server.y));
        Self {
            seat,
            guest,
            seen: Default::default(),
        }
    }

    fn hear(&mut self) {
        let [own, other] = &mut self.seen;
        own.hear(self.seat.server.owner.try_iter().collect());
        other.hear(self.guest.read());
    }

    fn send(&mut self, who: usize, packet: &impl Packet) {
        self.seat.server.send(PLAYERS[who], packet);
        self.hear();
    }

    fn order(&mut self, line: &str) {
        self.send(0, &command(line));
    }

    fn stored(&self) -> Vec<Slot> {
        let (x, z) = AT;
        let chests = self.seat.server.state.config.chests.lock().unwrap();
        chests.slots((x, self.seat.server.y, z))
    }

    /// How many there are of each item: in the block, at the players and on the ground.
    fn everything(&self) -> BTreeMap<String, i64> {
        let server = &self.seat.server;
        let mut stacks = self.stored();
        for id in PLAYERS {
            let inventory = server.session(id).inventory();
            // The first slot of the own menu only shows what its grid would make.
            stacks.extend(inventory.player_slots[1..].iter().cloned());
            stacks.push(inventory.cursor.clone());
        }
        let items = &server.state.config.items;
        let mut all = BTreeMap::new();
        for stack in stacks.iter().filter(|stack| !stack.is_empty()) {
            assert!(stack.count > 0);
            let name = items.name(stack.item_id as u16).unwrap();
            *all.entry(made_of(name)).or_default() += i64::from(stack.count);
        }
        for (name, count) in self.seat.on_the_ground() {
            *all.entry(made_of(&name)).or_default() += count;
        }
        all
    }

    /// The owner breaks the block, and a new one comes in its place.
    fn renew(&mut self, block: u32) {
        let (x, z) = AT;
        let y = self.seat.server.y;
        let location = BlockPos { x, y, z };
        self.order("gamemode creative @s");
        self.send(
            0,
            &ent_sb::PlayerAction {
                status: 0,
                location,
                face: 1,
                sequence: 1,
            },
        );
        self.order("gamemode survival @s");
        assert_eq!([self.seen[0].window, self.seen[1].window], [0, 0]);
        assert!(self.stored().iter().all(Slot::is_empty));
        drop(self.seat.server.state.set_block(location, block));
        self.hear();
    }
}

/// Clicks, drags, switches, closings and openings of two players, while the block is broken and the
/// containers go through the save. `own` slots belong to the block.
pub(super) fn nothing_is_lost_or_doubled(block: u32, own: usize, items: &[&str]) {
    let mut two = Two::at(block);
    let mut rng = Rng::new(block.into());
    let mut below = move |end: usize| (rng.unit() * end as f64) as usize;
    let (x, z) = AT;
    let y = two.seat.server.y;
    for round in 0..ROUNDS {
        two.renew(block);
        two.seat.server.state.items = ItemEntities::new();
        for name in ["@s", "Guest"] {
            two.order(&format!("clear {name}"));
            for _ in 0..[4, MOST_ITEMS][round % 2] {
                let (item, count) = (items[below(items.len())], 1 + below(64));
                two.order(&format!("give {name} minecraft:{item} {count}"));
            }
        }
        // What found no room lies on the ground.
        let all = two.everything();
        for who in 0..2 {
            two.send(who, &use_on(x, y, z));
            assert_ne!(two.seen[who].window, 0);
        }
        for step in 0..STEPS {
            let who = below(2);
            let window = two.seen[who].window;
            let action = below(40);
            match action {
                0 if window != 0 => {
                    two.seen[who].window = 0;
                    let container_id = window;
                    two.send(who, &ent_sb::CloseContainer { container_id });
                }
                1 | 2 => two.send(who, &use_on(x, y, z)),
                3 => {
                    two.renew(block);
                }
                4 => two.seat.save_and_load_containers(),
                5..8 => {
                    two.seat.server.state.tick();
                    two.hear();
                }
                8..14 => {
                    let change = play_sb::ContainerSlotStateChanged {
                        slot_id: below(own + 2) as i32 - 1,
                        container_id: window,
                        state: below(2) == 0,
                    };
                    two.send(who, &change);
                }
                _ => {
                    let slot = match below(12) {
                        0 => OUTSIDE,
                        1 => own as i16 + 36,
                        2..7 => below(own) as i16,
                        _ => below(own + 40) as i16 - 1,
                    };
                    let click = ent_sb::ContainerClick {
                        container_id: window,
                        state_id: two.seen[who].state - i32::from(below(6) == 0),
                        slot,
                        button: [0, 0, 0, 1, 1, 2, 4, 5, 6, 40][below(10)],
                        mode: below(8) as i32,
                        changed_slots: vec![(slot, None)],
                        cursor: None,
                    };
                    two.send(who, &click);
                }
            }
            let what = format!("{block}, round {round}, step {step}, action {action}");
            assert_eq!(two.everything(), all, "{what}");
            let stored = two.stored();
            assert!(stored[own..].iter().all(Slot::is_empty), "{what}");
            let live = two.seen.iter().filter(|seen| !seen.numbers.is_empty());
            if (5..8).contains(&action) {
                for seen in live.filter(|seen| seen.window != 0) {
                    assert_eq!(seen.slots[..own], stored[..own], "{what}");
                }
            }
        }
    }
}

/// `put_in` goes into the slots named and `carried` stays on the cursor while the world closes.
pub(super) fn everything_is_saved_when_the_world_closes(
    block: u32,
    hotbar: i16,
    put_in: &[(i16, &str, i32)],
    carried: (&str, i32),
) {
    for full in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let saves = SavesV774::new(Some(temp.path().join("saves")));
        let (folder, _) = saves
            .create("Test", 0, GameMode::Survival, WorldTypeV774::Flat, now_ms())
            .unwrap();
        let mut seat = Seat::at(block);
        let config = seat.server.state.config.clone();
        let open = || {
            let (blocks, items) = (config.blocks.clone(), config.items.clone());
            saves.open_locked(&folder, blocks, items).unwrap()
        };
        seat.server.state.save = Some(open());
        let held = seat.stack(carried.0, carried.1);
        seat.give([(HOTBAR, held)]);
        let stacks: Vec<_> = put_in
            .iter()
            .map(|(_, item, count)| seat.stack(item, *count))
            .collect();
        seat.give((HOTBAR + 1..).zip(stacks.iter().cloned()));
        seat.open();
        for (from, (to, ..)) in (hotbar + 1..).zip(put_in) {
            seat.click(from, LEFT, MODE_PICKUP);
            seat.click(*to, LEFT, MODE_PICKUP);
        }
        seat.click(hotbar, LEFT, MODE_PICKUP);
        if full {
            let dirt = seat.stack("dirt", 64);
            seat.give((FIRST_OWN..OFF_HAND).map(|slot| (slot, dirt.clone())));
        }
        let file = seat.server.session(OWNER).file();
        seat.server.state.handle(Inbound::Shutdown);
        assert!(seat.server.state.save_error.is_none());
        let key = (AT.0, seat.server.y, AT.1);
        drop(seat);

        let saved = open();
        let kept = ChestStore::restore(&saved.containers, &config.items).slots(key);
        for ((slot, ..), stack) in put_in.iter().zip(&stacks) {
            assert_eq!(kept[*slot as usize], *stack, "{block}, full {full}");
        }
        let inventory = saved.load_player(file).unwrap().unwrap().inventory;
        let count = |stacks: &mut dyn Iterator<Item = &SavedItemV774>| {
            let name = format!("minecraft:{}", carried.0);
            let same = stacks.filter(|stack| stack.item == name);
            same.map(|stack| stack.count).sum::<i64>()
        };
        let held = count(&mut inventory.iter().map(|slot| &slot.stack));
        let ground = count(&mut saved.item_entities.iter().map(|item| &item.stack));
        let all = i64::from(carried.1);
        let wanted = if full { (0, all) } else { (all, 0) };
        assert_eq!((held, ground), wanted, "{block}, full {full}");
    }
}

#[test]
fn two_players_at_a_chest_neither_lose_nor_double_anything() {
    let items = ["stone", "oak_planks", "arrow", "iron_sword"];
    nothing_is_lost_or_doubled(SINGLE_CHEST, 27, &items);
}

#[test]
fn a_closed_world_has_what_was_in_a_chest() {
    let put_in = [(0, "arrow", 7), (26, "stone", 3)];
    everything_is_saved_when_the_world_closes(SINGLE_CHEST, 54, &put_in, ("diamond", 9));
}

/// A save takes no more blocks than that, so one more must not swallow anything.
#[test]
fn a_block_that_finds_no_room_in_the_save_takes_nothing() {
    let mut seat = Seat::at(SINGLE_CHEST);
    let stone = seat.stack("stone", 5);
    seat.give([(HOTBAR, stone.clone())]);
    {
        let mut chests = seat.server.state.config.chests.lock().unwrap();
        for x in 0..MAX_CONTAINERS as i32 {
            chests.set((x, 300, 0), std::slice::from_ref(&stone));
        }
    }
    seat.open();
    seat.click(54, LEFT, MODE_QUICK_MOVE);
    assert_eq!(seat.slots[54], stone);
    assert!(seat.slots[0].is_empty());
    seat.click(54, LEFT, MODE_PICKUP);
    seat.click(0, LEFT, MODE_PICKUP);
    seat.close();
    assert_eq!(hotbar_of(&mut seat), [stone]);
}
