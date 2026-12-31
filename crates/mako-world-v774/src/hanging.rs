//! Where item frames, paintings and leash knots are. The server sends the block they hang in, and
//! the client works out the rest from the way they face and a painting's size, also when a place
//! between the blocks is sent (`1.21.11-shots-hanging`, oracle run 52182062963).

use mako_protocol::v774::configuration::RegistryEntry;
use mako_protocol::v774::metadata::EntityDataValue;
use mako_protocol::v774::nbt::Nbt;
use mako_protocol::v774::slot::RegistryHolder;

use crate::entities::Entity;
use crate::registry::RegistryLookups;
use crate::sizes::entity_size;

pub const PAINTING_VARIANTS: &str = "minecraft:painting_variant";

/// Sides of a frame's box, and how thick it and a painting are.
const FRAME: f64 = 0.75;
const DEPTH: f64 = 1.0 / 16.0;
/// How high a knot is above the bottom of its block.
const KNOT_LIFT: f64 = 0.375;

/// The entity data with the way a frame or painting faces.
const FACING: u8 = 8;

/// The way a frame or painting faces (0 down, 1 up, 2 north, 3 south, 4 west, 5 east), from its
/// entity data or, before that arrives, from the spawn packet.
pub fn facing(entity: &Entity) -> i32 {
    match entity.metadata.get(&FACING) {
        Some(EntityDataValue::Direction(direction)) => *direction,
        _ => entity.data,
    }
}

/// What a painting shows and its size in blocks.
#[derive(Debug, Clone, PartialEq)]
pub struct Painting {
    pub width: i32,
    pub height: i32,
    /// Its picture, with the namespace: `minecraft:kebab` is `textures/painting/kebab.png`.
    pub asset: String,
    /// Its title and author if it has them. `None` for one of the game's own, which the language file
    /// names.
    pub texts: Option<[Option<Nbt>; 2]>,
}

/// Blocks along the largest painting a data pack can have (Minecraft Wiki, "Painting variant").
const LARGEST: i32 = 16;

impl Painting {
    /// An entry of the server's registry. It leaves out the data of the game's own ones.
    pub(crate) fn of_entry(entry: &RegistryEntry) -> Self {
        let field = |key: &str| entry.data.as_ref()?.get(key);
        let side = |key: &str| match field(key)? {
            Nbt::Int(v) => Some(*v),
            Nbt::Short(v) => Some(i32::from(*v)),
            Nbt::Byte(v) => Some(i32::from(*v)),
            _ => None,
        };
        let asset = field("asset_id").and_then(Nbt::as_str);
        match (side("width"), side("height"), asset) {
            (Some(width), Some(height), Some(asset)) => Self {
                width,
                height,
                asset: asset.to_string(),
                texts: Some(["title", "author"].map(|key| field(key).cloned())),
            },
            _ => Self::vanilla(&entry.id),
        }
    }

    pub(crate) fn vanilla(id: &str) -> Self {
        let name = id.strip_prefix("minecraft:").unwrap_or(id);
        let known = PAINTINGS.iter().find(|(painting, _)| *painting == name);
        let (width, height) = known.map_or((1, 1), |(_, size)| *size);
        Self {
            width,
            height,
            asset: id.to_string(),
            texts: None,
        }
    }
}

/// The size in blocks and the picture of a painting.
pub fn painting<'a>(registries: &'a RegistryLookups, entity: &'a Entity) -> ((i32, i32), &'a str) {
    let variant = entity.metadata.values().find_map(|value| match value {
        EntityDataValue::PaintingVariant(variant) => Some(&**variant),
        _ => None,
    });
    let (width, height, asset) = match variant {
        Some(RegistryHolder::Direct(data)) => (data.width, data.height, &data.asset_id),
        Some(RegistryHolder::Registry(id)) => match registries.painting(*id) {
            Some(painting) => (painting.width, painting.height, &painting.asset),
            None => return ((1, 1), FIRST_PAINTING),
        },
        None => return ((1, 1), FIRST_PAINTING),
    };
    let size = (width.clamp(1, LARGEST), height.clamp(1, LARGEST));
    (size, asset)
}

/// What a painting shows until the server says more.
const FIRST_PAINTING: &str = "minecraft:kebab";

/// The box of a frame, painting or knot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hanging {
    /// The entity's place for the client: the middle of a frame or painting, the bottom of a knot.
    pub place: [f64; 3],
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Hanging {
    /// `None` for every other kind of entity.
    pub fn of(kind: &str, registries: &RegistryLookups, entity: &Entity) -> Option<Self> {
        let block = entity.position.map(f64::floor);
        let (width, height) = match kind {
            "minecraft:item_frame" | "minecraft:glow_item_frame" => (FRAME, FRAME),
            "minecraft:painting" => {
                let ((width, height), _) = painting(registries, entity);
                (f64::from(width), f64::from(height))
            }
            "minecraft:leash_knot" => {
                let size = entity_size(kind)?;
                let half = f64::from(size.width) / 2.0;
                let place = [block[0] + 0.5, block[1] + KNOT_LIFT, block[2] + 0.5];
                let top = place[1] + f64::from(size.height);
                return Some(Self {
                    place,
                    min: [place[0] - half, place[1], place[2] - half],
                    max: [place[0] + half, top, place[2] + half],
                });
            }
            _ => return None,
        };
        // The way it faces, and the way from its left to its right side as one looks at it.
        let (out, right) = match facing(entity) {
            0 => ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]),
            1 => ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            2 => ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0]),
            4 => ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            5 => ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
            _ => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        };
        let up: [f64; 3] = if out[1] == 0.0 {
            [0.0, 1.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        // An even number of blocks has its middle between two of them.
        let aside = if width % 2.0 == 0.0 { 0.5 } else { 0.0 };
        let above = if height % 2.0 == 0.0 { 0.5 } else { 0.0 };
        let place: [f64; 3] = std::array::from_fn(|axis| {
            block[axis] + 0.5 - out[axis] * (0.5 - DEPTH / 2.0)
                + right[axis] * aside
                + up[axis] * above
        });
        let half: [f64; 3] = std::array::from_fn(|axis| {
            let side = |way: [f64; 3], length: f64| way[axis].abs() * length;
            (side(out, DEPTH) + side(right, width) + side(up, height)) / 2.0
        });
        Some(Self {
            place,
            min: std::array::from_fn(|axis| place[axis] - half[axis]),
            max: std::array::from_fn(|axis| place[axis] + half[axis]),
        })
    }
}

/// The game's own paintings and their sizes, in the order of its registry
/// (`data/minecraft/painting_variant`).
pub const PAINTINGS: [(&str, (i32, i32)); 51] = [
    ("alban", (1, 1)),
    ("aztec", (1, 1)),
    ("aztec2", (1, 1)),
    ("backyard", (3, 4)),
    ("baroque", (2, 2)),
    ("bomb", (1, 1)),
    ("bouquet", (3, 3)),
    ("burning_skull", (4, 4)),
    ("bust", (2, 2)),
    ("cavebird", (3, 3)),
    ("changing", (4, 2)),
    ("cotan", (3, 3)),
    ("courbet", (2, 1)),
    ("creebet", (2, 1)),
    ("dennis", (3, 3)),
    ("donkey_kong", (4, 3)),
    ("earth", (2, 2)),
    ("endboss", (3, 3)),
    ("fern", (3, 3)),
    ("fighters", (4, 2)),
    ("finding", (4, 2)),
    ("fire", (2, 2)),
    ("graham", (1, 2)),
    ("humble", (2, 2)),
    ("kebab", (1, 1)),
    ("lowmist", (4, 2)),
    ("match", (2, 2)),
    ("meditative", (1, 1)),
    ("orb", (4, 4)),
    ("owlemons", (3, 3)),
    ("passage", (4, 2)),
    ("pigscene", (4, 4)),
    ("plant", (1, 1)),
    ("pointer", (4, 4)),
    ("pond", (3, 4)),
    ("pool", (2, 1)),
    ("prairie_ride", (1, 2)),
    ("sea", (2, 1)),
    ("skeleton", (4, 3)),
    ("skull_and_roses", (2, 2)),
    ("stage", (2, 2)),
    ("sunflowers", (3, 3)),
    ("sunset", (2, 1)),
    ("tides", (3, 3)),
    ("unpacked", (4, 4)),
    ("void", (2, 2)),
    ("wanderer", (1, 2)),
    ("wasteland", (1, 1)),
    ("water", (2, 2)),
    ("wind", (2, 2)),
    ("wither", (2, 2)),
];

#[cfg(test)]
mod tests {
    use mako_protocol::v774::entities::LpVec3;
    use mako_protocol::v774::entities::clientbound::SpawnEntity;
    use mako_protocol::v774::metadata::EntityDataEntry;
    use mako_protocol::v774::metadata::clientbound::SetEntityData;
    use mako_protocol::v774::slot::PaintingVariantData;

    use super::*;
    use crate::entities::EntityStore;

    fn hanging(kind: &str, sent: [f64; 3], facing: i32, size: Option<(i32, i32)>) -> Hanging {
        let mut entities = EntityStore::default();
        entities.spawn(&SpawnEntity {
            entity_id: 1,
            uuid: 1,
            kind: 0,
            position: sent,
            velocity: LpVec3([0.0; 3]),
            pitch: 0,
            yaw: 0,
            head_yaw: 0,
            data: facing,
        });
        if let Some((width, height)) = size {
            entities.apply_metadata(&SetEntityData {
                entity_id: 1,
                entries: vec![EntityDataEntry {
                    index: 9,
                    value: EntityDataValue::PaintingVariant(Box::new(RegistryHolder::Direct(
                        Box::new(PaintingVariantData {
                            width,
                            height,
                            asset_id: "minecraft:kebab".into(),
                            title: None,
                            author: None,
                        }),
                    ))),
                }],
            });
        }
        let entity = entities.get(1).unwrap();
        Hanging::of(kind, &RegistryLookups::default(), entity).unwrap()
    }

    #[test]
    fn a_frame_hangs_on_the_wall_behind_the_block_it_is_sent_in() {
        for (facing, place) in [
            (0, [0.5, 5.96875, 2.5]),
            (1, [0.5, 5.03125, 2.5]),
            (2, [0.5, 5.5, 2.96875]),
            (3, [0.5, 5.5, 2.03125]),
            (4, [0.96875, 5.5, 2.5]),
            (5, [0.03125, 5.5, 2.5]),
        ] {
            let frame = hanging("minecraft:item_frame", [0.0, 5.0, 2.0], facing, None);
            assert_eq!(frame.place, place, "facing {facing}");
            for axis in 0..3 {
                let side = frame.max[axis] - frame.min[axis];
                let thin = axis == [1, 1, 2, 2, 0, 0][facing as usize];
                assert_eq!(side, if thin { DEPTH } else { FRAME });
            }
        }
    }

    #[test]
    fn a_painting_of_an_even_size_reaches_into_the_next_block() {
        let at = |facing, size| hanging("minecraft:painting", [0.0; 3], facing, Some(size)).place;
        assert_eq!(at(3, (1, 1)), [0.5, 0.5, 0.03125]);
        assert_eq!(at(3, (2, 1)), [1.0, 0.5, 0.03125]);
        assert_eq!(at(2, (2, 1)), [0.0, 0.5, 0.96875]);
        assert_eq!(at(4, (4, 3)), [0.96875, 0.5, 1.0]);
        assert_eq!(at(5, (4, 4)), [0.03125, 1.0, 0.0]);
        assert_eq!(at(3, (3, 3)), at(3, (1, 1)));
        let odd = hanging("minecraft:painting", [0.0; 3], 3, Some((i32::MAX, -7)));
        assert_eq!(odd.max[0] - odd.min[0], 16.0);
        assert_eq!(odd.max[1] - odd.min[1], 1.0);
    }

    #[test]
    fn a_knot_sits_in_the_middle_of_its_fence() {
        let knot = hanging("minecraft:leash_knot", [1.0, 4.0, 8.0], 0, None);
        assert_eq!(knot.place, [1.5, 4.375, 8.5]);
        assert_eq!(knot.max, [1.6875, 4.875, 8.6875]);
    }

    #[test]
    fn the_registry_names_the_servers_own_paintings_whole_and_ours_by_name() {
        let entry = |id: &str, data| RegistryEntry {
            id: id.into(),
            data,
        };
        let own = Nbt::Compound(vec![
            ("width".into(), Nbt::Int(3)),
            ("height".into(), Nbt::Int(2)),
            ("asset_id".into(), Nbt::String("shop:sign".into())),
        ]);
        let own = Painting::of_entry(&entry("shop:front", Some(own)));
        assert_eq!((own.width, own.height), (3, 2));
        assert_eq!(own.asset, "shop:sign");
        let ours = Painting::of_entry(&entry("minecraft:fighters", None));
        assert_eq!((ours.width, ours.height), (4, 2));
        assert_eq!(ours.asset, "minecraft:fighters");
    }
}
