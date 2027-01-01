//! What a loom weaves.

use mako_protocol::v774::slot::{BannerPatternLayer, RegistryHolder};

use super::replay::{TO_THE_END, plays_like_the_real_one};
use super::*;

#[test]
fn a_loom_weaves_like_the_real_one() {
    let scenes = [
        ("l1_loom", 204),
        ("l2_loom_rules", 440),
        ("l3_loom_again", TO_THE_END),
    ];
    plays_like_the_real_one(LOOM, &scenes);
}

/// Answers of the real server (scene `loom`): the banner keeps its name and its layers and gets one
/// more, the button is the place in the tag `no_item_required`, a button beyond its end does nothing.
#[test]
fn a_banner_gets_one_more_layer() {
    let layer = |pattern, color| BannerPatternLayer {
        pattern: RegistryHolder::Registry(pattern),
        color,
    };
    let named = DataComponent::CustomName(Nbt::String("Mine".into()));
    let mut seat = Seat::at(LOOM);
    let before = vec![
        DataComponent::BannerPatterns(vec![layer(1, 14); 5]),
        named.clone(),
    ];
    let stacks = [
        seat.with("white_banner", 2, before),
        seat.stack("blue_dye", 4),
    ];
    seat.give((HOTBAR..).zip(stacks));
    seat.open();
    seat.click(31, LEFT, MODE_QUICK_MOVE);
    seat.click(32, LEFT, MODE_QUICK_MOVE);
    for button in [50, 127, -1] {
        seat.button(button);
        seat.ask();
        assert!(seat.slots[3].is_empty());
        assert_eq!(seat.numbers[&0], -1, "button {button}");
    }
    seat.button(3);
    seat.ask();
    let mut layers = vec![layer(1, 14); 5];
    layers.push(layer(29, 11));
    let made = [named, DataComponent::BannerPatterns(layers)];
    let sorted = |all: &[DataComponent]| {
        let mut all: Vec<String> = all.iter().map(|one| format!("{one:?}")).collect();
        all.sort_unstable();
        all
    };
    assert_eq!((seat.slots[3].count, seat.numbers[&0]), (1, 3));
    assert_eq!(sorted(&seat.slots[3].added), sorted(&made));
    seat.click(3, LEFT, MODE_QUICK_MOVE);
    seat.ask();
    assert!(seat.slots[0].is_empty() && seat.slots[3].is_empty());
    assert_eq!((seat.slots[1].count, seat.slots[39].count), (2, 2));
    assert_eq!(seat.numbers[&0], -1);
}
