//! The brewing stand, tick by tick as the real server answered (scenes `brew` and `mixes`).

use mako_protocol::v774::slot::PotionContents;

use mako_world_v774::menu_click::MODE_THROW;

use super::shared::{everything_is_saved_when_the_world_closes, nothing_is_lost_or_doubled};
use super::*;

const STAND: u32 = 227;
const INGREDIENT: i16 = 3;
const FUEL: i16 = 4;
/// Where the hotbar starts behind five slots and the rows.
const HOTBAR_HERE: i16 = 32;
/// The level event of bottles that are done; the client plays the sound.
const BREWED: i32 = 1035;
const WATER: &str = "water";

struct Mixes(Value);

impl Mixes {
    fn recorded() -> Self {
        Self(recording("traces/1.21.11-stations/mixes.json"))
    }

    fn names(&self, list: &str) -> Vec<&str> {
        let list = self.0[list].as_array().unwrap();
        list.iter().map(|name| name.as_str().unwrap()).collect()
    }

    /// The potion's number in the game's registry.
    fn number(&self, potion: &str) -> i32 {
        let names = self.names("potions");
        names.iter().position(|name| *name == potion).unwrap() as i32
    }

    fn bottle(&self, seat: &Seat, kind: &str, potion: &str) -> Slot {
        let contents = PotionContents {
            potion_id: Some(self.number(potion)),
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        };
        seat.with(
            kind,
            1,
            vec![DataComponent::PotionContents(Box::new(contents))],
        )
    }
}

/// Puts a stack into a slot of the stand, by hand.
fn put(seat: &mut Seat, slot: i16, stack: Slot) {
    seat.give([(HOTBAR, stack)]);
    seat.click(HOTBAR_HERE, LEFT, MODE_PICKUP);
    seat.click(slot, LEFT, MODE_PICKUP);
    seat.click(HOTBAR_HERE, LEFT, MODE_PICKUP);
}

fn tick(seat: &mut Seat, times: usize) {
    for _ in 0..times {
        seat.server.state.tick();
    }
    seat.read();
}

fn numbers(seat: &Seat) -> (i16, i16) {
    (seat.numbers[&0], seat.numbers[&1])
}

fn block(seat: &mut Seat) -> u32 {
    let (x, z) = AT;
    seat.server.state.world.block(x, seat.server.y, z).unwrap()
}

/// An open stand with bottles of water in the first `bottles` slots, two nether warts and two blaze
/// powders. No tick has passed.
fn stand(mixes: &Mixes, bottles: i16) -> Seat {
    let mut seat = Seat::at(STAND);
    seat.open();
    for slot in 0..bottles {
        let water = mixes.bottle(&seat, "potion", WATER);
        put(&mut seat, slot, water);
    }
    let (wart, powder) = (seat.stack("nether_wart", 2), seat.stack("blaze_powder", 2));
    put(&mut seat, INGREDIENT, wart);
    put(&mut seat, FUEL, powder);
    seat
}

#[test]
fn a_stand_opens_like_the_real_one() {
    let mut seat = Seat::at(STAND);
    seat.open();
    let title = Nbt::String("container.brewing".into());
    let title = Nbt::Compound(vec![("translate".into(), title)]);
    let told = [
        Told::Open(11, title),
        Told::Content,
        Told::Number(0, 0),
        Told::Number(1, 0),
    ];
    assert_eq!(seat.told, told);
    assert_eq!((seat.state, seat.slots.len()), (1, 41));
}

#[test]
fn water_and_nether_wart_take_four_hundred_ticks() {
    let (x, z) = AT;
    let mixes = Mixes::recorded();
    let mut seat = stand(&mixes, 2);
    seat.ask();
    assert_eq!(
        numbers(&seat),
        (0, 0),
        "nothing happens before the next tick"
    );
    seat.told.clear();
    for left in (1..=400).rev() {
        tick(&mut seat, 1);
        assert_eq!(numbers(&seat), (left, 19));
    }
    assert_eq!(block(&mut seat), 221, "two bottles hang in it");
    seat.ask();
    assert_eq!(seat.slots[FUEL as usize].count, 1);
    assert_eq!(seat.slots[INGREDIENT as usize].count, 2);
    assert!(!seat.told.iter().any(|told| matches!(told, Told::Event(..))));

    tick(&mut seat, 1);
    assert_eq!(numbers(&seat), (0, 19));
    let at = BlockPos {
        x,
        y: seat.server.y,
        z,
    };
    assert!(seat.told.contains(&Told::Event(BREWED, at)));
    seat.ask();
    let awkward = mixes.bottle(&seat, "potion", "awkward");
    assert_eq!(seat.slots[..2], [awkward.clone(), awkward]);
    assert_eq!(seat.slots[INGREDIENT as usize].count, 1);
    tick(&mut seat, 30);
    assert_eq!(numbers(&seat), (0, 19), "awkward potions take no more wart");
}

/// Twenty brewings for one powder, which is taken when the last one is used up, also when there is
/// nothing to brew.
#[test]
fn the_fuel_lasts_for_twenty() {
    let mixes = Mixes::recorded();
    let mut seat = Seat::at(STAND);
    seat.open();
    let powder = seat.stack("blaze_powder", 3);
    put(&mut seat, FUEL, powder);
    tick(&mut seat, 1);
    assert_eq!(numbers(&seat), (0, 20));
    seat.ask();
    assert_eq!(seat.slots[FUEL as usize].count, 2);
    let water = mixes.bottle(&seat, "potion", WATER);
    let wart = seat.stack("nether_wart", 64);
    put(&mut seat, INGREDIENT, wart);
    for used in 1..=20 {
        put(&mut seat, 0, water.clone());
        tick(&mut seat, 1);
        assert_eq!(numbers(&seat), (400, 20 - used));
        seat.click(0, 1, MODE_THROW);
        tick(&mut seat, 1);
        assert_eq!(numbers(&seat).0, 0, "no bottle, no brewing");
    }
    assert_eq!(numbers(&seat), (0, 20), "the next powder");
    seat.ask();
    assert_eq!(seat.slots[FUEL as usize].count, 1);
}

#[test]
fn without_fuel_nothing_brews() {
    let mixes = Mixes::recorded();
    let mut seat = Seat::at(STAND);
    seat.open();
    let water = mixes.bottle(&seat, "potion", WATER);
    put(&mut seat, 2, water);
    let wart = seat.stack("nether_wart", 2);
    put(&mut seat, INGREDIENT, wart);
    tick(&mut seat, 5);
    assert_eq!(numbers(&seat), (0, 0));
    assert_eq!(block(&mut seat), 226, "the bottle hangs in it all the same");
}

/// What the brewing survives: more bottles, more of the ingredient, no fuel. What ends it, with the
/// fuel gone: no bottle that takes it, no ingredient, another ingredient.
#[test]
fn a_change_ends_it_or_not() {
    let mixes = Mixes::recorded();
    let took_thirty = || {
        let mut seat = stand(&mixes, 1);
        tick(&mut seat, 30);
        assert_eq!(numbers(&seat), (371, 19));
        seat
    };

    let mut seat = took_thirty();
    let water = mixes.bottle(&seat, "potion", WATER);
    put(&mut seat, 1, water);
    let wart = seat.stack("nether_wart", 7);
    put(&mut seat, INGREDIENT, wart);
    seat.click(FUEL, LEFT, MODE_QUICK_MOVE);
    tick(&mut seat, 1);
    assert_eq!(numbers(&seat), (370, 19));
    tick(&mut seat, 370);
    seat.ask();
    let awkward = mixes.bottle(&seat, "potion", "awkward");
    assert_eq!(seat.slots[..2], [awkward.clone(), awkward]);
    assert_eq!(seat.slots[INGREDIENT as usize].count, 8);

    for slot in [0, INGREDIENT] {
        let mut seat = took_thirty();
        seat.click(slot, LEFT, MODE_QUICK_MOVE);
        tick(&mut seat, 1);
        assert_eq!(numbers(&seat), (0, 19), "slot {slot} is empty");
        tick(&mut seat, 10);
        assert_eq!(numbers(&seat), (0, 19));
    }

    let mut seat = took_thirty();
    seat.click(INGREDIENT, LEFT, MODE_QUICK_MOVE);
    let redstone = seat.stack("redstone", 3);
    put(&mut seat, INGREDIENT, redstone);
    tick(&mut seat, 1);
    assert_eq!(numbers(&seat), (0, 19), "another ingredient that brews too");
    tick(&mut seat, 1);
    assert_eq!(numbers(&seat), (400, 18), "it starts anew");
    tick(&mut seat, 400);
    seat.ask();
    assert_eq!(seat.slots[0], mixes.bottle(&seat, "potion", "mundane"));
}

#[test]
fn a_shut_stand_goes_on_also_after_a_load() {
    let mixes = Mixes::recorded();
    let mut seat = stand(&mixes, 3);
    tick(&mut seat, 10);
    seat.close();
    tick(&mut seat, 40);
    seat.save_and_load_containers();
    tick(&mut seat, 50);
    seat.open();
    assert_eq!(numbers(&seat), (301, 19));
    tick(&mut seat, 301);
    assert_eq!(numbers(&seat), (0, 19));
    seat.ask();
    let awkward = mixes.bottle(&seat, "potion", "awkward");
    assert_eq!(seat.slots[..3], [awkward.clone(), awkward.clone(), awkward]);
    assert_eq!(block(&mut seat), 220);
    for slot in 0..3 {
        seat.click(slot, LEFT, MODE_QUICK_MOVE);
    }
    tick(&mut seat, 1);
    assert_eq!(block(&mut seat), STAND);
}

/// Dragon's breath leaves its bottle on the ground, but the last one leaves nothing.
#[test]
fn the_bottle_of_dragon_breath_falls_out() {
    let mixes = Mixes::recorded();
    for (count, fallen) in [(1, 0), (3, 1)] {
        let mut seat = Seat::at(STAND);
        seat.open();
        let bottle = mixes.bottle(&seat, "splash_potion", "healing");
        put(&mut seat, 0, bottle);
        let (breath, powder) = (
            seat.stack("dragon_breath", count),
            seat.stack("blaze_powder", 1),
        );
        put(&mut seat, INGREDIENT, breath);
        put(&mut seat, FUEL, powder);
        tick(&mut seat, 401);
        seat.ask();
        assert_eq!(
            seat.slots[0],
            mixes.bottle(&seat, "lingering_potion", "healing")
        );
        assert_eq!(seat.slots[INGREDIENT as usize].count, count - 1);
        let bottles = vec![("minecraft:glass_bottle".to_owned(), 1); fallen];
        assert_eq!(seat.on_the_ground(), bottles);
    }
}

/// A brewed bottle is a new one: name, colour and effects of its own are gone. A bottle with no
/// potion and a glass bottle stay as they are.
#[test]
fn a_brewed_bottle_keeps_nothing_else() {
    let mixes = Mixes::recorded();
    let mut seat = Seat::at(STAND);
    seat.open();
    let mut named = mixes.bottle(&seat, "potion", WATER);
    if let Some(DataComponent::PotionContents(contents)) = named.added.first_mut() {
        contents.custom_color = Some(255);
    }
    named
        .added
        .push(DataComponent::CustomName(Nbt::String("Mine".into())));
    let (empty, glass) = (seat.stack("potion", 1), seat.stack("glass_bottle", 1));
    for (slot, stack) in (0..).zip([named, empty.clone(), glass.clone()]) {
        put(&mut seat, slot, stack);
    }
    let (wart, powder) = (seat.stack("nether_wart", 2), seat.stack("blaze_powder", 1));
    put(&mut seat, INGREDIENT, wart);
    put(&mut seat, FUEL, powder);
    tick(&mut seat, 401);
    seat.ask();
    let awkward = mixes.bottle(&seat, "potion", "awkward");
    assert_eq!(seat.slots[..3], [awkward, empty, glass]);
}

/// Every potion with every ingredient.
#[test]
fn every_mix_is_the_real_one() {
    let mixes = Mixes::recorded();
    let mut seat = Seat::at(STAND);
    seat.open();
    let powder = seat.stack("blaze_powder", 64);
    put(&mut seat, FUEL, powder);
    tick(&mut seat, 1);
    let potions = mixes.names("potions");
    let mut wrong = Vec::new();
    for ingredient in mixes.names("ingredients") {
        let item = seat.stack(ingredient, 1);
        for three in potions.chunks(3) {
            let results = three.iter().map(|potion| {
                let kind = mixes.0["kinds"][ingredient]["potion"].as_str();
                let potion = mixes.0["mixes"][ingredient][*potion]
                    .as_str()
                    .unwrap_or(potion);
                mixes.bottle(&seat, kind.unwrap_or("potion"), potion)
            });
            let wanted: Vec<Slot> = results.collect();
            let bottles: Vec<Slot> = three
                .iter()
                .map(|potion| mixes.bottle(&seat, "potion", potion))
                .collect();
            for (slot, bottle) in (0..).zip(&bottles) {
                put(&mut seat, slot, bottle.clone());
            }
            put(&mut seat, INGREDIENT, item.clone());
            tick(&mut seat, 1);
            let brews = numbers(&seat).0 != 0;
            if brews {
                tick(&mut seat, 400);
            }
            seat.ask();
            if brews != (wanted != bottles) || seat.slots[..three.len()] != wanted {
                wrong.push(format!("{ingredient} with {three:?}"));
            }
            for slot in 0..=INGREDIENT {
                seat.click(slot, 1, MODE_THROW);
            }
            seat.server.state.items = ItemEntities::new();
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Splash and lingering potions brew like the others, and only a splash potion takes the breath.
#[test]
fn the_kind_of_the_bottle_stays() {
    let mixes = Mixes::recorded();
    for (ingredient, potion, after) in [
        (
            "sugar",
            ["awkward"; 3],
            [
                ("potion", "swiftness"),
                ("splash_potion", "swiftness"),
                ("lingering_potion", "swiftness"),
            ],
        ),
        (
            "gunpowder",
            ["water"; 3],
            [
                ("splash_potion", "water"),
                ("splash_potion", "water"),
                ("lingering_potion", "water"),
            ],
        ),
        (
            "dragon_breath",
            ["luck"; 3],
            [
                ("potion", "luck"),
                ("lingering_potion", "luck"),
                ("lingering_potion", "luck"),
            ],
        ),
    ] {
        let mut seat = Seat::at(STAND);
        seat.open();
        for (slot, kind) in (0..).zip(["potion", "splash_potion", "lingering_potion"]) {
            let bottle = mixes.bottle(&seat, kind, potion[slot as usize]);
            put(&mut seat, slot, bottle);
        }
        let (item, powder) = (seat.stack(ingredient, 1), seat.stack("blaze_powder", 1));
        put(&mut seat, INGREDIENT, item);
        put(&mut seat, FUEL, powder);
        tick(&mut seat, 401);
        seat.ask();
        let after = after.map(|(kind, potion)| mixes.bottle(&seat, kind, potion));
        assert_eq!(seat.slots[..3], after, "{ingredient}");
    }
}

#[test]
fn two_players_neither_lose_nor_double_anything() {
    let items = ["glass_bottle", "potion", "nether_wart", "stone"];
    nothing_is_lost_or_doubled(STAND, 5, &items);
}

#[test]
fn a_closed_world_has_everything() {
    let put_in = [(0, "glass_bottle", 1), (2, "potion", 1), (3, "sugar", 7)];
    everything_is_saved_when_the_world_closes(STAND, HOTBAR_HERE, &put_in, ("blaze_powder", 9));
}

/// Everything falls out of a stand at work, and the next one in its place has no fuel.
#[test]
fn a_broken_stand_leaves_what_was_in_it() {
    let (x, z) = AT;
    let mixes = Mixes::recorded();
    let mut seat = stand(&mixes, 3);
    tick(&mut seat, 10);
    let window = seat.window;
    seat.told.clear();
    seat.order("gamemode creative @s");
    let location = BlockPos {
        x,
        y: seat.server.y,
        z,
    };
    seat.send(&ent_sb::PlayerAction {
        status: 0,
        location,
        face: 1,
        sequence: 9,
    });
    assert!(seat.told.contains(&Told::Close(window)));
    let fallen = [
        ("blaze_powder", 1),
        ("nether_wart", 2),
        ("potion", 1),
        ("potion", 1),
        ("potion", 1),
    ];
    let fallen = fallen.map(|(item, count)| (format!("minecraft:{item}"), count));
    assert_eq!(seat.on_the_ground(), fallen);
    drop(seat.server.state.set_block(location, STAND));
    seat.open();
    tick(&mut seat, 2);
    assert_eq!(numbers(&seat), (0, 0));
}

fn awake(seat: &Seat) -> usize {
    let chests = seat.server.state.config.chests.lock().unwrap();
    chests.awake_stands().count()
}

/// Brewing waits for somebody near, as the furnaces do, and a stand with nothing to do is not looked
/// at.
#[test]
fn a_stand_far_away_waits_and_an_idle_one_sleeps() {
    let mixes = Mixes::recorded();
    let mut seat = stand(&mixes, 1);
    tick(&mut seat, 10);
    assert_eq!(numbers(&seat), (391, 19));
    let y = seat.server.y;
    seat.order(&format!("tp @s 2000.5 {y} 0.5"));
    tick(&mut seat, 50);
    assert_eq!(seat.window, 0);
    assert_eq!(awake(&seat), 1);
    seat.order(&format!("tp @s 0.5 {y} 0.5"));
    seat.open();
    assert_eq!(numbers(&seat), (391, 19));
    tick(&mut seat, 391);
    assert_eq!((numbers(&seat), awake(&seat)), ((0, 19), 0));
    let water = mixes.bottle(&seat, "potion", WATER);
    put(&mut seat, 1, water);
    tick(&mut seat, 1);
    assert_eq!((numbers(&seat), awake(&seat)), ((400, 18), 1));
}

/// A stand that is set anew keeps its bottles, and the block shows them again.
#[test]
fn a_stand_set_anew_shows_its_bottles() {
    let (x, z) = AT;
    let mixes = Mixes::recorded();
    let mut seat = stand(&mixes, 3);
    seat.click(INGREDIENT, LEFT, MODE_QUICK_MOVE);
    tick(&mut seat, 3);
    assert_eq!((block(&mut seat), awake(&seat)), (220, 0));
    let location = BlockPos {
        x,
        y: seat.server.y,
        z,
    };
    assert!(seat.server.state.set_block(location, STAND).is_empty());
    assert_eq!(block(&mut seat), STAND);
    tick(&mut seat, 1);
    assert_eq!(block(&mut seat), 220);
}
