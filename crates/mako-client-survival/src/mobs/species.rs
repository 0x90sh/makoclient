use mako_world::mob_size;

pub const ITEM_ARROW: u16 = 262;
pub const ITEM_BOW: u16 = 261;
const ITEM_BONE: u16 = 352;
const ITEM_FEATHER: u16 = 288;
const ITEM_GUNPOWDER: u16 = 289;
const ITEM_LEATHER: u16 = 334;
const ITEM_PORKCHOP: u16 = 319;
const ITEM_COOKED_PORKCHOP: u16 = 320;
const ITEM_BEEF: u16 = 363;
const ITEM_STEAK: u16 = 364;
const ITEM_CHICKEN: u16 = 365;
const ITEM_COOKED_CHICKEN: u16 = 366;
const ITEM_ROTTEN_FLESH: u16 = 367;
const ITEM_STRING: u16 = 287;
const ITEM_SPIDER_EYE: u16 = 375;
const ITEM_DYE: u16 = 351;
const ITEM_RAW_RABBIT: u16 = 411;
const ITEM_COOKED_RABBIT: u16 = 412;
const ITEM_RABBIT_HIDE: u16 = 415;
const BLOCK_WOOL: u16 = 35;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Species {
    Pig,
    Cow,
    Sheep,
    Chicken,
    Zombie,
    Skeleton,
    Creeper,
    Spider,
    Squid,
    Wolf,
    Mooshroom,
    Ocelot,
    Horse,
    Rabbit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drop {
    pub item: u16,
    pub damage: i16,
    pub low: u32,
    pub high: u32,
}

const fn drop(item: u16, low: u32, high: u32) -> Drop {
    Drop {
        item,
        damage: 0,
        low,
        high,
    }
}

impl Species {
    pub const HOSTILE: [Species; 4] = [
        Species::Zombie,
        Species::Skeleton,
        Species::Creeper,
        Species::Spider,
    ];
    pub const ALL: [Species; 14] = [
        Species::Pig,
        Species::Cow,
        Species::Sheep,
        Species::Chicken,
        Species::Zombie,
        Species::Skeleton,
        Species::Creeper,
        Species::Spider,
        Species::Squid,
        Species::Wolf,
        Species::Mooshroom,
        Species::Ocelot,
        Species::Horse,
        Species::Rabbit,
    ];

    pub fn entity_kind(self) -> u8 {
        match self {
            Self::Creeper => 50,
            Self::Skeleton => 51,
            Self::Spider => 52,
            Self::Zombie => 54,
            Self::Pig => 90,
            Self::Sheep => 91,
            Self::Cow => 92,
            Self::Chicken => 93,
            Self::Squid => 94,
            Self::Wolf => 95,
            Self::Mooshroom => 96,
            Self::Ocelot => 98,
            Self::Horse => 100,
            Self::Rabbit => 101,
        }
    }

    pub fn from_entity_kind(kind: u8) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|species| species.entity_kind() == kind)
    }

    pub fn is_aquatic(self) -> bool {
        self == Self::Squid
    }

    pub fn is_ageable(self) -> bool {
        !self.is_hostile() && self != Self::Squid
    }

    pub fn is_hostile(self) -> bool {
        Self::HOSTILE.contains(&self)
    }

    pub fn size(self) -> (f64, f64) {
        mob_size(self.entity_kind()).map_or((0.6, 1.8), |size| {
            (f64::from(size.width), f64::from(size.height))
        })
    }

    pub fn max_health(self) -> f32 {
        match self {
            Self::Pig | Self::Cow | Self::Mooshroom | Self::Ocelot | Self::Squid => 10.0,
            Self::Sheep | Self::Wolf => 8.0,
            Self::Chicken => 4.0,
            Self::Rabbit => 3.0,
            Self::Horse => 22.0,
            Self::Spider => 16.0,
            Self::Zombie | Self::Skeleton | Self::Creeper => 20.0,
        }
    }

    pub fn speed(self) -> f64 {
        match self {
            Self::Cow | Self::Mooshroom => 0.1,
            Self::Horse => 0.11,
            Self::Sheep => 0.115,
            Self::Pig | Self::Chicken => 0.12,
            Self::Wolf | Self::Ocelot | Self::Rabbit => 0.15,
            Self::Squid => 0.0,
            Self::Zombie => 0.17,
            Self::Skeleton | Self::Creeper => 0.185,
            Self::Spider => 0.24,
        }
    }

    pub fn follow_range(self) -> f64 {
        match self {
            Self::Zombie => 40.0,
            Self::Skeleton | Self::Creeper | Self::Spider => 16.0,
            _ => 0.0,
        }
    }

    pub fn burns_in_daylight(self) -> bool {
        matches!(self, Self::Zombie | Self::Skeleton)
    }

    pub fn climbs(self) -> bool {
        self == Self::Spider
    }

    pub fn glides(self) -> bool {
        self == Self::Chicken
    }

    pub fn melee_damage(self) -> f32 {
        match self {
            Self::Zombie => 3.0,
            Self::Spider => 2.0,
            _ => 0.0,
        }
    }

    pub fn drops(self, colour: u8) -> Vec<Drop> {
        match self {
            Self::Pig => vec![drop(ITEM_PORKCHOP, 1, 3)],
            Self::Cow | Self::Mooshroom => vec![drop(ITEM_LEATHER, 0, 2), drop(ITEM_BEEF, 1, 3)],
            Self::Horse => vec![drop(ITEM_LEATHER, 0, 2)],
            Self::Rabbit => vec![drop(ITEM_RABBIT_HIDE, 0, 1), drop(ITEM_RAW_RABBIT, 0, 1)],
            Self::Squid => vec![drop(ITEM_DYE, 1, 3)],
            Self::Wolf | Self::Ocelot => Vec::new(),
            Self::Sheep => vec![Drop {
                item: BLOCK_WOOL,
                damage: i16::from(colour & 15),
                low: 1,
                high: 1,
            }],
            Self::Chicken => vec![drop(ITEM_FEATHER, 0, 2), drop(ITEM_CHICKEN, 1, 1)],
            Self::Zombie => vec![drop(ITEM_ROTTEN_FLESH, 0, 2)],
            Self::Skeleton => vec![drop(ITEM_ARROW, 0, 2), drop(ITEM_BONE, 0, 2)],
            Self::Creeper => vec![drop(ITEM_GUNPOWDER, 0, 2)],
            Self::Spider => vec![drop(ITEM_STRING, 0, 2), drop(ITEM_SPIDER_EYE, 0, 1)],
        }
    }
}

pub fn cooked(item: u16) -> u16 {
    match item {
        ITEM_PORKCHOP => ITEM_COOKED_PORKCHOP,
        ITEM_BEEF => ITEM_STEAK,
        ITEM_CHICKEN => ITEM_COOKED_CHICKEN,
        ITEM_RAW_RABBIT => ITEM_COOKED_RABBIT,
        other => other,
    }
}

pub fn wool_colour(roll: u32) -> u8 {
    match roll {
        0..=817 => 0,
        818..=867 => 15,
        868..=917 => 7,
        918..=967 => 8,
        968..=997 => 12,
        _ => 6,
    }
}
