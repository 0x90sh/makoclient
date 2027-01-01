//! What destroys an item, against the real 1.21.11 server: the same scenes as in `ground_tests`
//! (`harm` of GitHub run 53168765568). Every item has the usual health of 5.

use std::collections::BTreeMap;

use super::ground_tests::{Ground, Real, nothing_wrong, said_about};
use super::*;
use mako_protocol::packet::packet_id;

/// Lightning, a falling anvil and `/damage` are other tasks, and burning items that were summoned
/// so cannot come about here.
fn is_in_a_block(item: &Real) -> bool {
    let other = [
        "lightning",
        "anvil",
        "damage",
        "burning",
        "through",
        "cactus falls",
    ];
    let other = other.iter().chain(&["cactus rests", "cactus thrown"]);
    !other.into_iter().any(|label| item.label.starts_with(label)) && item.extra.is_empty()
}

#[test]
fn fire_lava_and_cactus_destroy_items_in_the_same_tick() {
    let mut ground = Ground::load("harm");
    let (mut wrong, mut of) = (BTreeMap::new(), 0);
    ground.play(is_in_a_block, |item, tick, ours, _| {
        of += usize::from(tick == 1);
        let (here, there) = (ours.is_some(), tick <= item.last);
        if here != there {
            let is = |there| if there { "there" } else { "gone" };
            wrong.entry(item.label.clone()).or_insert_with(|| {
                let (here, there) = (is(here), is(there));
                format!(
                    "{}: after tick {tick} {here}, the real one {there}",
                    item.label
                )
            });
        }
    });
    nothing_wrong(&wrong.into_values().collect::<Vec<_>>(), of);
}

/// The flames it is shown with, and the motion it is sent with each blow.
#[test]
fn a_dying_item_is_shown_like_the_real_one() {
    let mut ground = Ground::load("harm");
    let (mut wrong, mut of) = (BTreeMap::new(), 0);
    let end = ground.ticks;
    let dies = |item: &Real| is_in_a_block(item) && item.last < end;
    ground.play(dies, |item, tick, _, said| {
        let lived = tick - 1;
        if lived == 0 || lived > item.last {
            return;
        }
        of += 1;
        let ours = said_about(ID_BASE + item.id, said);
        let there = item.said_at(lived);
        if ours != there {
            wrong.entry(item.label.clone()).or_insert_with(|| {
                format!(
                    "{}: after {lived} ticks {ours:?}, the real one {there:?}",
                    item.label
                )
            });
        }
    });
    nothing_wrong(&wrong.into_values().collect::<Vec<_>>(), of);
}

/// Lava takes an item with the sound `entity.generic.burn`, category ambient, volume 0.4, pitch 2.006
/// to 2.392 in 65 samples; fire, soul fire and cactus without one (`burning`, GitHub run
/// 53170492533).
#[test]
fn only_lava_is_heard_when_it_takes_an_item() {
    use crate::v774::mob_sounds::GENERIC_BURN;
    use mako_protocol::v774::hud::SoundHolder;
    use mako_protocol::v774::hud::clientbound::Sound;
    const AMBIENT: i32 = 8;
    let mut ground = Ground::load("harm");
    for (label, heard) in [
        ("lava cobblestone", 1),
        ("fire cobblestone", 0),
        ("soul_fire cobblestone", 0),
        ("cactus cobblestone", 0),
    ] {
        let one = |item: &Real| is_in_a_block(item) && item.label.trim() == label;
        let (mut sounds, mut there) = (Vec::new(), true);
        ground.play(one, |_, _, ours, said| {
            there = ours.is_some();
            let of_kind = said.iter().filter(|p| packet_id(p).unwrap() == Sound::ID);
            sounds.extend(of_kind.map(|p| (there, Sound::decode(p).unwrap())));
        });
        assert!(!there, "{label} is still there");
        assert_eq!(sounds.len(), heard, "{label}: {sounds:?}");
        for (there, sound) in sounds {
            assert!(!there, "it is heard in the tick that takes the item");
            assert_eq!(sound.sound, SoundHolder::Registry(GENERIC_BURN));
            assert_eq!((sound.source, sound.volume), (AMBIENT, 0.4));
            assert!((2.0..2.4).contains(&sound.pitch), "{}", sound.pitch);
        }
    }
}
