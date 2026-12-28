//! Heads, banners, pots and named chests through a session: placed, opened, broken, saved.

use std::sync::Arc;

use mako_protocol::packet::{Packet, packet_id};
use mako_protocol::v774::entities::clientbound::OpenScreen;
use mako_protocol::v774::entities::serverbound::{PlayerAction, UseItemOn};
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::play::BlockPos;
use mako_protocol::v774::play::clientbound::BlockEntityData;
use mako_protocol::v774::slot::{
    BannerPatternLayer, DataComponent, PlayerSkinPatch, ProfileKind, RegistryHolder,
    ResolvableProfile, Slot,
};
use mako_world_v774::{BlockRegistry, Dimension, ItemRegistry};

use super::super::world::{FlatBlocks, ServerWorld};
use super::{ACTION_START_DESTROY, HOTBAR_MENU_FIRST, Output, Phase, ServerConfig, Session};
use crate::save::GameMode;

const ITEMS: [&str; 7] = [
    "stone",
    "player_head",
    "white_banner",
    "decorated_pot",
    "chest",
    "brick",
    "stone_sword",
];

struct Scene {
    session: Session,
    world: ServerWorld,
}

fn scene() -> Scene {
    let one = |id: u32| serde_json::json!({"states": [{"id": id, "default": true}]});
    let chest = |id: u32, half: &str| {
        serde_json::json!({"id": id, "default": half == "single",
            "properties": {"facing": "north", "type": half}})
    };
    let report = serde_json::json!({
        "minecraft:air": one(0), "minecraft:stone": one(1), "minecraft:player_head": one(2),
        "minecraft:white_banner": one(3), "minecraft:decorated_pot": one(4),
        "minecraft:chest": {"states": [chest(5, "single"), chest(6, "right"), chest(7, "left")]},
    });
    let report = serde_json::to_vec(&report).unwrap();
    let blocks = Arc::new(BlockRegistry::from_blocks_report(&report).unwrap());
    let items = ItemRegistry::from_listing(
        ITEMS.map(|name| (format!("minecraft:{name}"), 64, serde_json::Map::new())),
    );
    let item_blocks = ITEMS[..5].iter().map(|name| {
        let name = format!("minecraft:{name}");
        let item = items.index(&name).unwrap();
        (i32::from(item), blocks.default_state(&name).unwrap())
    });
    let mut session = Session::new(ServerConfig {
        game_mode: GameMode::Creative,
        item_blocks: item_blocks.collect(),
        items: Arc::new(items.clone()),
        blocks: blocks.clone(),
        ..Default::default()
    });
    let mut world = ServerWorld::flat(Dimension::OVERWORLD, FlatBlocks::default());
    world.set_registry(blocks);
    for x in -8..=8 {
        for z in -8..=8 {
            assert!(world.set_block(x, 3, z, 1));
        }
    }
    session.position = [0.5, 4.0, 0.5];
    session.phase = Phase::Play;
    Scene { session, world }
}

impl Scene {
    fn hold(&mut self, name: &str, added: Vec<DataComponent>) {
        let item = self
            .session
            .config
            .items
            .index(&format!("minecraft:{name}"));
        self.session.inventory.player_slots[HOTBAR_MENU_FIRST] = Slot {
            count: 1,
            item_id: i32::from(item.unwrap()),
            added,
            removed: Vec::new(),
        };
    }

    fn feed(&mut self, packet: &impl Packet) -> Output {
        let mut out = Output::default();
        let payload = packet.encode().unwrap();
        self.session
            .handle(&payload, &mut self.world, None, &mut out)
            .unwrap();
        out
    }

    /// A click on the top of the block at `at`.
    fn click(&mut self, at: [i32; 3]) -> Output {
        self.feed(&UseItemOn {
            hand: 0,
            location: BlockPos {
                x: at[0],
                y: at[1],
                z: at[2],
            },
            direction: 1,
            cursor: [0.5, 1.0, 0.5],
            inside_block: false,
            world_border_hit: false,
            sequence: 1,
        })
    }

    /// Breaks a block in Creative, but with the drops of Survival.
    fn dig(&mut self, at: [i32; 3]) -> Vec<Slot> {
        let location = BlockPos {
            x: at[0],
            y: at[1],
            z: at[2],
        };
        let state = self.world.block(at[0], at[1], at[2]).unwrap();
        let key = (at[0], at[1], at[2]);
        let parts = crate::v774::block_items::parts(self.world.block_data(key));
        let mut out = self.feed(&PlayerAction {
            status: ACTION_START_DESTROY,
            location,
            face: 1,
            sequence: 2,
        });
        assert_eq!(self.world.block(at[0], at[1], at[2]), Some(0));
        assert!(self.world.block_data(key).is_none(), "nothing stays behind");
        self.session.drop_harvest(state, parts, location, &mut out);
        out.drops.into_iter().map(|drop| drop.stack).collect()
    }
}

fn sent(out: &Output) -> Option<BlockEntityData> {
    let mut packets = out.broadcast.iter();
    let data = packets.find(|p| packet_id(p).unwrap() == BlockEntityData::ID)?;
    Some(BlockEntityData::decode(data).unwrap())
}

fn named(name: &str) -> DataComponent {
    DataComponent::CustomName(Nbt::String(name.into()))
}

#[test]
fn heads_banners_and_pots_come_back_as_they_were() {
    let profile = DataComponent::Profile(Box::new(ResolvableProfile {
        profile: ProfileKind::Partial {
            name: Some("Steve".into()),
            uuid: None,
            properties: Vec::new(),
        },
        skin_patch: PlayerSkinPatch::default(),
    }));
    let patterns = DataComponent::BannerPatterns(vec![BannerPatternLayer {
        pattern: RegistryHolder::Registry(4),
        color: 11,
    }]);
    let sides = DataComponent::PotDecorations(vec![5, 5, 0, 5]);
    for (block, kind, parts, key) in [
        ("player_head", 16, vec![profile, named("Mine")], "profile"),
        (
            "white_banner",
            20,
            vec![patterns, named("Flag")],
            "patterns",
        ),
        ("decorated_pot", 42, vec![sides], "sherds"),
    ] {
        let mut scene = scene();
        scene.hold(block, parts.clone());
        let data = sent(&scene.click([0, 3, 2])).unwrap();
        assert_eq!((data.kind, data.location.y), (kind, 4), "{block}");
        assert!(data.data.as_ref().unwrap().get(key).is_some());
        assert!(data.data.as_ref().unwrap().get("mako:item").is_none());
        let chunk = scene.world.chunk_packet(0, 0);
        assert_eq!(chunk.block_entities[0].data, data.data, "also later");

        scene.hold("stone", Vec::new());
        let dropped = scene.dig([0, 4, 2]);
        assert_eq!(dropped.len(), 1, "{block}");
        assert_eq!(dropped[0].added, parts, "{block}");
    }
}

#[test]
fn a_sword_breaks_a_pot_into_four() {
    let mut scene = scene();
    scene.hold(
        "decorated_pot",
        vec![DataComponent::PotDecorations(vec![5, 0, 5, 5])],
    );
    scene.click([0, 3, 2]);
    scene.hold("stone_sword", Vec::new());
    let ids: Vec<i32> = scene.dig([0, 4, 2]).iter().map(|s| s.item_id).collect();
    assert_eq!(ids, [5, 0, 5, 5]);
}

#[test]
fn a_named_chest_shows_its_name_and_keeps_it() {
    let title = |out: &Output| {
        let mut packets = out.own.iter();
        let open = packets.find(|p| packet_id(p).unwrap() == OpenScreen::ID);
        OpenScreen::decode(open.unwrap()).unwrap().title
    };
    let mut scene = scene();
    let stones = Slot {
        count: 3,
        ..Slot::empty()
    };
    let contents = DataComponent::Container(vec![Slot::empty(), stones]);
    scene.hold("chest", vec![named("Box"), contents]);
    assert!(
        sent(&scene.click([0, 3, 2])).is_none(),
        "only the window shows it"
    );
    assert_eq!(title(&scene.click([0, 4, 2])), Nbt::String("Box".into()));
    let kept = scene.session.chests().slots((0, 4, 2));
    assert_eq!((kept[1].count, kept.len()), (3, 27), "what the item held");
    let dropped = scene.dig([0, 4, 2]);
    assert_eq!(dropped.len(), 2, "the stones and the chest");
    assert_eq!(dropped[1].added, [named("Box")]);

    // Of a double chest the right half's name counts (`names_double`).
    for (right, left, shown) in [
        (None, Some("L"), "L"),
        (Some("R"), None, "R"),
        (Some("R"), Some("L"), "R"),
    ] {
        let mut scene = self::scene();
        for (x, state, name) in [(0, 6, right), (-1, 7, left)] {
            assert!(scene.world.set_block(x, 4, 2, state));
            if let Some(name) = name {
                let name = Nbt::Compound(vec![("CustomName".into(), Nbt::String(name.into()))]);
                scene.world.keep_block_data((x, 4, 2), name);
            }
        }
        scene.hold("stone_sword", Vec::new());
        assert_eq!(title(&scene.click([0, 4, 2])), Nbt::String(shown.into()));
        assert_eq!(title(&scene.click([-1, 4, 2])), Nbt::String(shown.into()));
    }
}
