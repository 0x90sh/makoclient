//! Which items a guest may make in Creative: everything in them is checked like the item itself.

use mako_protocol::v774::slot::{DataComponent, Slot};
use mako_world_v774::{ItemRegistry, bundle, stack_limit};

use super::{MAX_GUEST_STACK, Session, data_size};

/// A box with a bundle that is full of sixteen bundles, one in another.
const MOST_LEVELS: usize = 18;
/// Twice what a box of 27 bundles with 64 stacks each needs, and more.
const MOST_ENTRIES: usize = 4096;
/// No block has more places for items.
const MOST_PLACES: usize = 27;

impl Session {
    pub(super) fn may_make(&self, stack: &Slot) -> bool {
        stack.is_empty()
            || (Check::new(&self.config.items).passes(stack, MOST_LEVELS)
                && data_size(stack).is_some_and(|size| size <= MAX_GUEST_STACK))
    }
}

struct Check<'a> {
    items: &'a ItemRegistry,
    /// How many more entries are looked at.
    left: usize,
}

impl<'a> Check<'a> {
    fn new(items: &'a ItemRegistry) -> Self {
        Self {
            items,
            left: MOST_ENTRIES,
        }
    }

    fn count(&mut self, entries: usize) -> bool {
        let left = self.left.checked_sub(entries);
        self.left = left.unwrap_or(0);
        left.is_some()
    }

    fn passes(&mut self, stack: &Slot, levels: usize) -> bool {
        let Some(levels) = levels.checked_sub(1) else {
            return false;
        };
        let id = u16::try_from(stack.item_id).ok().filter(|&id| id != 0);
        self.count(1)
            && id.is_some_and(|id| self.items.item(id).is_some())
            && (1..=stack_limit(self.items, stack)).contains(&stack.count)
            && stack
                .added
                .iter()
                .all(|component| self.component_passes(component, levels))
    }

    fn component_passes(&mut self, component: &DataComponent, levels: usize) -> bool {
        match component {
            DataComponent::BundleContents(held) => {
                held.iter().all(|stack| self.passes(stack, levels))
                    && bundle::weight(self.items, held) <= bundle::UNITS
            }
            DataComponent::ChargedProjectiles(held) => {
                held.iter().all(|stack| self.passes(stack, levels))
            }
            DataComponent::UseRemainder(stack) => self.passes(stack, levels),
            // The place of a stack in the list is its slot, so there are gaps.
            DataComponent::Container(slots) => {
                let (places, beyond) = slots.split_at(slots.len().min(MOST_PLACES));
                beyond.iter().all(Slot::is_empty)
                    && places
                        .iter()
                        .all(|stack| stack.is_empty() || self.passes(stack, levels))
            }
            DataComponent::AttributeModifiers(modifiers) => {
                self.count(modifiers.len())
                    && modifiers.iter().all(|modifier| modifier.value.is_finite())
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use mako_protocol::packet::Packet;
    use mako_protocol::v774::nbt::Nbt;
    use mako_protocol::v774::slot::serverbound::SetCreativeModeSlot;
    use mako_protocol::v774::slot::{
        AttributeModifierEntry, FilterableNbt, FilterableString, ModifierDisplay,
        WrittenBookContent,
    };
    use serde_json::Value;

    use super::super::ServerConfig;
    use super::*;

    fn traces() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../mako-difftest/traces")
    }

    fn json(path: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    /// Every item of the game with its number and its largest stack.
    fn guest() -> Session {
        let listing = json(&traces().join("1.21.11-creative-clicks/items.json"));
        let items = listing.as_array().unwrap().iter().map(|item| {
            let name = item["name"].as_str().unwrap().to_owned();
            let max = item["max"].as_i64().unwrap() as i32;
            (name, max, serde_json::Map::new())
        });
        Session::new(ServerConfig {
            items: Arc::new(ItemRegistry::from_listing(items)),
            ..Default::default()
        })
    }

    fn item(session: &Session, name: &str, count: i32) -> Slot {
        let id = session.config.items.index(&format!("minecraft:{name}"));
        Slot {
            count,
            item_id: i32::from(id.unwrap()),
            ..Slot::empty()
        }
    }

    fn with(stack: &Slot, component: DataComponent) -> Slot {
        let mut stack = stack.clone();
        stack.added.push(component);
        stack
    }

    fn modifier(value: f64) -> DataComponent {
        DataComponent::AttributeModifiers(vec![AttributeModifierEntry {
            attribute_id: 1,
            id: "mine".into(),
            value,
            operation: 0,
            slot: 0,
            display: ModifierDisplay::Default,
        }])
    }

    /// Three stones and a sword: a command put more into this bundle than a hand can
    /// (`1.21.11-hotbar-file`), and the client only passed it on.
    const TOO_FULL: &str = "0024018c080100300c020301000001a80701000305";

    #[test]
    fn everything_the_real_client_made_passes() {
        let guest = guest();
        let (mut made, mut refused) = (0, Vec::new());
        for set in [
            "bundle-tooltip",
            "creative-big-stacks",
            "creative-clicks",
            "creative-hotbars",
            "creative-search",
            "hotbar-file",
            "menu-keys",
            "wear-creative",
        ] {
            for file in std::fs::read_dir(traces().join(format!("1.21.11-{set}"))).unwrap() {
                let trace = json(&file.unwrap().path());
                let ticks = trace["ticks"].as_array().into_iter().flatten();
                let packets = ticks
                    .filter_map(|tick| tick["packets"].as_array())
                    .flatten();
                for packet in packets.filter(|packet| packet["type"] == "creative_action") {
                    let wire = packet["wire"].as_str().unwrap();
                    let mut bytes = vec![SetCreativeModeSlot::ID as u8];
                    bytes.extend(
                        (0..wire.len())
                            .step_by(2)
                            .map(|at| u8::from_str_radix(&wire[at..at + 2], 16).unwrap()),
                    );
                    let set = SetCreativeModeSlot::decode(&bytes).unwrap();
                    made += 1;
                    if !guest.may_make(&set.item) {
                        refused.push(wire.to_owned());
                    }
                }
            }
        }
        assert!(made > 2000, "{made}");
        assert_eq!(refused, [TOO_FULL]);
    }

    #[test]
    fn full_boxes_bundles_and_books_pass() {
        let guest = guest();
        let item = |name, count| item(&guest, name, count);
        let bundle = |held| with(&item("bundle", 1), DataComponent::BundleContents(held));
        let chest = |held| with(&item("shulker_box", 1), DataComponent::Container(held));
        let named = with(
            &with(
                &item("diamond_sword", 1),
                DataComponent::Enchantments(vec![(13, 5), (40, 3)]),
            ),
            DataComponent::CustomName(Nbt::String("Mine".into())),
        );
        let page = FilterableNbt {
            raw: Nbt::String("\u{4e2d}".repeat(1024)),
            filtered: None,
        };
        let content = WrittenBookContent {
            title: FilterableString {
                raw: "Mine".into(),
                filtered: None,
            },
            author: "Me".into(),
            generation: 0,
            pages: vec![page; 100],
            resolved: true,
        };
        let book = with(
            &item("written_book", 1),
            DataComponent::WrittenBookContent(Box::new(content)),
        );
        let singles = bundle(vec![item("dirt", 1); 64]);
        let nested = (0..16).fold(item("bundle", 1), |inner, _| bundle(vec![inner]));
        let mut gaps = vec![Slot::empty(); 27];
        gaps[26] = item("ender_pearl", 16);
        let mut trailing = gaps.clone();
        trailing.resize(54, Slot::empty());
        let arrows = DataComponent::ChargedProjectiles(vec![item("arrow", 1); 3]);
        for (what, made) in [
            ("a full box", chest(vec![item("stone", 64); 27])),
            ("a box with a gap", chest(gaps)),
            ("empty places at the end", chest(trailing)),
            (
                "a box in a bundle",
                bundle(vec![chest(vec![named.clone()])]),
            ),
            ("a full bundle", bundle(vec![item("dirt", 64)])),
            ("a bundle of single items", singles.clone()),
            ("a box of full bundles", chest(vec![singles; 27])),
            ("bundles in bundles in a box", chest(vec![nested])),
            ("a named, enchanted sword", named.clone()),
            ("a sword with a modifier", with(&named, modifier(7.0))),
            ("a book", book.clone()),
            ("a book in a box", chest(vec![book])),
            ("a loaded crossbow", with(&item("crossbow", 1), arrows)),
            ("nothing", Slot::empty()),
        ] {
            assert!(guest.may_make(&made), "{what}");
        }
    }

    #[test]
    fn what_an_item_holds_is_checked_like_the_item() {
        let guest = guest();
        let item = |name, count| item(&guest, name, count);
        let bundle = |held| with(&item("bundle", 1), DataComponent::BundleContents(held));
        let chest = |held| with(&item("shulker_box", 1), DataComponent::Container(held));
        let of = |item_id, count| Slot {
            count,
            item_id,
            ..Slot::empty()
        };
        let in_boxes = |depth| (0..depth).fold(item("dirt", 1), |inner, _| chest(vec![inner]));
        for (what, bad) in [
            ("an unknown item", of(30_000, 1)),
            ("a negative item", of(-1, 1)),
            ("air", of(0, 1)),
            ("too many", item("dirt", 65)),
            ("far too many", item("dirt", i32::MAX)),
            ("two swords", item("diamond_sword", 2)),
            ("no number", with(&item("dirt", 1), modifier(f64::NAN))),
            ("endless", with(&item("dirt", 1), modifier(f64::INFINITY))),
            (
                "a heavy bundle",
                bundle(vec![item("dirt", 64), item("dirt", 1)]),
            ),
            (
                "a full bundle in a bundle",
                bundle(vec![bundle(vec![item("dirt", 64)])]),
            ),
            ("nothing in a bundle", bundle(vec![Slot::empty()])),
            (
                "less than nothing in a bundle",
                bundle(vec![item("dirt", -1)]),
            ),
        ] {
            let projectiles = DataComponent::ChargedProjectiles(vec![bad.clone()]);
            let remainder = DataComponent::UseRemainder(Box::new(bad.clone()));
            for (within, made) in [
                ("alone", bad.clone()),
                ("in a box", chest(vec![item("dirt", 1), bad.clone()])),
                ("in a bundle", bundle(vec![bad.clone()])),
                ("in both", chest(vec![bundle(vec![bad.clone()])])),
                ("loaded", with(&item("crossbow", 1), projectiles)),
                ("left over", with(&item("apple", 1), remainder)),
            ] {
                assert!(!guest.may_make(&made), "{what}, {within}");
            }
        }
        let mut places = vec![Slot::empty(); 27];
        places.push(item("dirt", 1));
        assert!(!guest.may_make(&chest(places)), "a place no box has");
        assert!(guest.may_make(&in_boxes(MOST_LEVELS - 1)));
        assert!(!guest.may_make(&in_boxes(MOST_LEVELS)), "too deep");
    }

    /// As many entries as fit into one packet: only the first ones are looked at.
    #[test]
    fn the_check_ends_early() {
        let guest = guest();
        let mut plain = item(&guest, "dirt", 1);
        plain.added.push(DataComponent::MaxStackSize(99));
        let many = vec![plain.clone(); 300_000];
        let modifiers = vec![
            AttributeModifierEntry {
                attribute_id: 1,
                id: String::new(),
                value: 1.0,
                operation: 0,
                slot: 0,
                display: ModifierDisplay::Default,
            };
            130_000
        ];
        for component in [
            DataComponent::BundleContents(many.clone()),
            DataComponent::ChargedProjectiles(many),
            DataComponent::AttributeModifiers(modifiers),
        ] {
            let made = with(&item(&guest, "bundle", 1), component);
            let mut check = Check::new(&guest.config.items);
            assert!(!check.passes(&made, MOST_LEVELS));
            assert_eq!(check.left, 0);
        }
    }

    #[test]
    fn measure_check() {
        use std::time::Instant;
        let guest = guest();
        let item = |name, count| item(&guest, name, count);
        let bundle = |held| with(&item("bundle", 1), DataComponent::BundleContents(held));
        let chest = |held| with(&item("shulker_box", 1), DataComponent::Container(held));
        let data = |bytes: usize| {
            with(
                &item("dirt", 1),
                DataComponent::CustomData(Nbt::ByteArray(vec![1; bytes])),
            )
        };
        let singles = bundle(vec![item("dirt", 1); 64]);
        let chain = (0..16).fold(item("bundle", 1), |inner, _| bundle(vec![inner]));
        let heavy = |name, bytes: usize| {
            with(
                &item(name, 1),
                DataComponent::CustomData(Nbt::ByteArray(vec![1; bytes])),
            )
        };
        let boxes = |bytes| (0..17).fold(heavy("dirt", bytes), |inner, _| chest(vec![inner]));
        let loaded = |held| {
            with(
                &item("crossbow", 1),
                DataComponent::ChargedProjectiles(held),
            )
        };
        for (what, made) in [
            ("plain stone", item("stone", 64)),
            ("full box", chest(vec![item("stone", 64); 27])),
            ("box of 27 full bundles", chest(vec![singles.clone(); 27])),
            ("27 chains of bundles in a box", chest(vec![chain; 27])),
            (
                "512 KiB flat in a box",
                chest(vec![heavy("dirt", 19_300); 27]),
            ),
            ("512 KiB in 17 boxes", boxes(523_000)),
            (
                "512 KiB in 4,096 entries",
                loaded(vec![heavy("arrow", 110); 4095]),
            ),
            ("4,097 entries", loaded(vec![heavy("arrow", 110); 4096])),
            ("2 MB in one item", data(2_000_000)),
            (
                "bundle with 520,000 entries",
                bundle(vec![item("dirt", 1); 520_000]),
            ),
        ] {
            let mut bytes = Vec::new();
            made.write(&mut bytes).unwrap();
            let (mut best, mut sum) = (f64::MAX, 0.0);
            let mut ok = false;
            for _ in 0..200 {
                let began = Instant::now();
                ok = std::hint::black_box(guest.may_make(std::hint::black_box(&made)));
                let took = began.elapsed().as_nanos() as f64 / 1000.0;
                best = best.min(took);
                sum += took / 200.0;
            }
            println!(
                "MEASURE {what}: {} bytes, passes {ok}, {sum:.1} us mean, {best:.1} us best",
                bytes.len()
            );
        }
        panic!("end of the measurement");
    }
}
