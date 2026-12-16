use mako_physics::can_harvest_with;
use mako_world::BlockState;

use super::rng::Rng;

const SHEARS: u16 = 359;

const BLOCK_DIRT: u16 = 3;
const BLOCK_COBBLESTONE: u16 = 4;
const BLOCK_SAPLING: u16 = 6;
const BLOCK_LEAVES: u16 = 18;
const BLOCK_LEAVES_ACACIA: u16 = 161;
const BLOCK_TALL_GRASS: u16 = 31;
const BLOCK_DOUBLE_PLANT: u16 = 175;

const ITEM_APPLE: u16 = 260;
const ITEM_COAL: u16 = 263;
const ITEM_DIAMOND: u16 = 264;
const ITEM_STRING: u16 = 287;
const ITEM_FLINT: u16 = 318;
const ITEM_WHEAT_SEEDS: u16 = 295;
const ITEM_WHEAT: u16 = 296;
const ITEM_REDSTONE: u16 = 331;
const ITEM_SNOWBALL: u16 = 332;
const ITEM_CLAY_BALL: u16 = 337;
const ITEM_REEDS: u16 = 338;
const ITEM_BOOK: u16 = 340;
const ITEM_GLOWSTONE_DUST: u16 = 348;
const ITEM_DYE: u16 = 351;
const ITEM_BED: u16 = 355;
const ITEM_REPEATER: u16 = 356;
const ITEM_MELON_SLICE: u16 = 360;
const ITEM_PUMPKIN_SEEDS: u16 = 361;
const ITEM_MELON_SEEDS: u16 = 362;
const ITEM_NETHER_WART: u16 = 372;
const ITEM_BREWING_STAND: u16 = 379;
const ITEM_CAULDRON: u16 = 380;
const ITEM_EMERALD: u16 = 388;
const ITEM_FLOWER_POT: u16 = 390;
const ITEM_CARROT: u16 = 391;
const ITEM_POTATO: u16 = 392;
const ITEM_POISONOUS_POTATO: u16 = 394;
const ITEM_SKULL: u16 = 397;
const ITEM_COMPARATOR: u16 = 404;
const ITEM_QUARTZ: u16 = 406;
const ITEM_HOPPER: u16 = 410;
const ITEM_PRISMARINE_CRYSTALS: u16 = 422;
const ITEM_SIGN: u16 = 323;
const ITEM_OAK_DOOR: u16 = 324;
const ITEM_IRON_DOOR: u16 = 330;
const ITEM_SPRUCE_DOOR: u16 = 427;

const LAPIS_DAMAGE: i16 = 4;
const COCOA_DAMAGE: i16 = 3;
const FULL_GROWTH: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loot {
    pub item: u16,
    pub count: u8,
    pub damage: i16,
}

fn give(out: &mut Vec<Loot>, item: u16, count: u32, damage: i16) {
    if count > 0 {
        out.push(Loot {
            item,
            count: count.min(64) as u8,
            damage,
        });
    }
}

pub fn block_drops(state: BlockState, tool: Option<u16>, rng: &mut Rng) -> Vec<Loot> {
    let id = state.id();
    let meta = (state.meta() & 15) as i16;
    let mut out = Vec::new();
    if !can_harvest_with(tool, id) {
        return out;
    }
    if tool == Some(SHEARS) && sheared(id, meta, &mut out) {
        return out;
    }
    roll(id, meta, rng, &mut out);
    out
}

fn sheared(id: u16, meta: i16, out: &mut Vec<Loot>) -> bool {
    match id {
        BLOCK_LEAVES | BLOCK_LEAVES_ACACIA => give(out, id, 1, meta & 3),
        BLOCK_TALL_GRASS => give(out, id, 1, meta),
        32 | 106 => give(out, id, 1, 0),
        BLOCK_DOUBLE_PLANT if meta & 8 == 0 && matches!(meta & 7, 2 | 3) => {
            give(out, BLOCK_TALL_GRASS, 2, (meta & 7) - 1);
        }
        _ => return false,
    }
    true
}

fn leaves(id: u16, meta: i16, rng: &mut Rng, out: &mut Vec<Loot>) {
    let variant = meta & 3;
    let (sapling, odds) = if id == BLOCK_LEAVES {
        (variant, if variant == 3 { 40 } else { 20 })
    } else {
        (4 + variant, 20)
    };
    if rng.one_in(odds) {
        give(out, BLOCK_SAPLING, 1, sapling);
    }
    let apple_tree = (id == BLOCK_LEAVES && variant == 0) || (id != BLOCK_LEAVES && variant == 1);
    if apple_tree && rng.one_in(200) {
        give(out, ITEM_APPLE, 1, 0);
    }
}

fn extra_seeds(rng: &mut Rng, age: u8) -> u32 {
    (0..3).filter(|_| rng.below(15) <= u32::from(age)).count() as u32
}

fn grown_crop(
    rng: &mut Rng,
    out: &mut Vec<Loot>,
    crop: u16,
    seed: u16,
    age: u8,
    bonus: Option<u16>,
) {
    if age >= FULL_GROWTH {
        give(out, crop, 1, 0);
        give(out, seed, extra_seeds(rng, age), 0);
        if let Some(bonus) = bonus
            && rng.below(50) == 0
        {
            give(out, bonus, 1, 0);
        }
    } else {
        give(out, seed, 1, 0);
    }
}

fn roll(id: u16, meta: i16, rng: &mut Rng, out: &mut Vec<Loot>) {
    let age = (meta & 15) as u8;
    match id {
        0
        | 7..=11
        | 20
        | 32
        | 34
        | 36
        | 51
        | 52
        | 79
        | 90
        | 92
        | 95
        | 97
        | 102
        | 106
        | 119
        | 120
        | 137
        | 160
        | 166
        | 174 => {}
        1 if meta == 0 => give(out, BLOCK_COBBLESTONE, 1, 0),
        2 | 60 | 110 => give(out, BLOCK_DIRT, 1, 0),
        3 => give(out, BLOCK_DIRT, 1, meta & 1),
        5 | 6 => give(out, id, 1, meta & 7),
        12 | 19 => give(out, id, 1, meta & 1),
        13 => {
            if rng.one_in(10) {
                give(out, ITEM_FLINT, 1, 0);
            } else {
                give(out, id, 1, 0);
            }
        }
        16 => give(out, ITEM_COAL, 1, 0),
        17 | 162 | 98 | 24 | 179 | 168 => give(out, id, 1, meta & 3),
        BLOCK_LEAVES | BLOCK_LEAVES_ACACIA => leaves(id, meta, rng, out),
        21 => give(out, ITEM_DYE, rng.between(4, 8), LAPIS_DAMAGE),
        26 if meta & 8 == 0 => give(out, ITEM_BED, 1, 0),
        26 => {}
        30 | 132 => give(out, ITEM_STRING, 1, 0),
        BLOCK_TALL_GRASS => {
            if rng.one_in(8) {
                give(out, ITEM_WHEAT_SEEDS, 1, 0);
            }
        }
        35 | 159 | 171 => give(out, id, 1, meta & 15),
        37 | 38 => give(out, id, 1, meta),
        43 => give(out, 44, 2, meta & 7),
        125 => give(out, 126, 2, meta & 7),
        181 => give(out, 182, 2, 0),
        44 | 126 | 182 => give(out, id, 1, meta & 7),
        47 => give(out, ITEM_BOOK, 3, 0),
        55 => give(out, ITEM_REDSTONE, 1, 0),
        56 => give(out, ITEM_DIAMOND, 1, 0),
        59 => grown_crop(rng, out, ITEM_WHEAT, ITEM_WHEAT_SEEDS, age & 7, None),
        62 => give(out, 61, 1, 0),
        124 => give(out, 123, 1, 0),
        63 | 68 => give(out, ITEM_SIGN, 1, 0),
        64 if meta & 8 == 0 => give(out, ITEM_OAK_DOOR, 1, 0),
        71 if meta & 8 == 0 => give(out, ITEM_IRON_DOOR, 1, 0),
        193..=197 if meta & 8 == 0 => give(out, ITEM_SPRUCE_DOOR + (id - 193), 1, 0),
        64 | 71 | 193..=197 => {}
        73 | 74 => give(out, ITEM_REDSTONE, rng.between(4, 5), 0),
        75 | 76 => give(out, 76, 1, 0),
        78 => give(out, ITEM_SNOWBALL, u32::from(age & 7) + 1, 0),
        80 => give(out, ITEM_SNOWBALL, 4, 0),
        82 => give(out, ITEM_CLAY_BALL, 4, 0),
        83 => give(out, ITEM_REEDS, 1, 0),
        89 => give(out, ITEM_GLOWSTONE_DUST, rng.between(2, 4), 0),
        93 | 94 => give(out, ITEM_REPEATER, 1, 0),
        99 | 100 => give(out, id - 60, rng.below(10).saturating_sub(7), 0),
        103 => give(out, ITEM_MELON_SLICE, rng.between(3, 7), 0),
        104 => give(out, ITEM_PUMPKIN_SEEDS, extra_seeds(rng, age & 7), 0),
        105 => give(out, ITEM_MELON_SEEDS, extra_seeds(rng, age & 7), 0),
        115 => {
            let count = if age >= 3 { rng.between(2, 4) } else { 1 };
            give(out, ITEM_NETHER_WART, count, 0);
        }
        117 => give(out, ITEM_BREWING_STAND, 1, 0),
        118 => give(out, ITEM_CAULDRON, 1, 0),
        127 => {
            let count = if (age >> 2) >= 2 { 3 } else { 1 };
            give(out, ITEM_DYE, count, COCOA_DAMAGE);
        }
        129 => give(out, ITEM_EMERALD, 1, 0),
        130 => give(out, 49, 8, 0),
        140 => give(out, ITEM_FLOWER_POT, 1, 0),
        141 => grown_crop(rng, out, ITEM_CARROT, ITEM_CARROT, age & 7, None),
        142 => grown_crop(
            rng,
            out,
            ITEM_POTATO,
            ITEM_POTATO,
            age & 7,
            Some(ITEM_POISONOUS_POTATO),
        ),
        144 => give(out, ITEM_SKULL, 1, 0),
        145 => give(out, id, 1, (meta >> 2) & 3),
        149 | 150 => give(out, ITEM_COMPARATOR, 1, 0),
        151 | 178 => give(out, 151, 1, 0),
        153 => give(out, ITEM_QUARTZ, 1, 0),
        154 => give(out, ITEM_HOPPER, 1, 0),
        155 => give(out, id, 1, meta.min(2)),
        169 => give(out, ITEM_PRISMARINE_CRYSTALS, rng.between(2, 3), 0),
        BLOCK_DOUBLE_PLANT if meta & 8 != 0 => {}
        BLOCK_DOUBLE_PLANT if matches!(meta & 7, 2 | 3) => {
            if rng.one_in(8) {
                give(out, ITEM_WHEAT_SEEDS, 1, 0);
            }
        }
        BLOCK_DOUBLE_PLANT => give(out, id, 1, meta & 7),
        1 => give(out, id, 1, meta),
        _ => give(out, id, 1, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WOOD_PICKAXE: u16 = 270;
    const STONE_PICKAXE: u16 = 274;
    const IRON_PICKAXE: u16 = 257;

    fn drops(id: u16, meta: u8, tool: Option<u16>) -> Vec<Loot> {
        block_drops(BlockState::new(id, meta), tool, &mut Rng::new(5))
    }

    fn only(item: u16, count: u8, damage: i16) -> Vec<Loot> {
        vec![Loot {
            item,
            count,
            damage,
        }]
    }

    #[test]
    fn stone_drops_cobblestone_but_only_to_a_pickaxe() {
        assert!(drops(1, 0, None).is_empty());
        assert_eq!(drops(1, 0, Some(WOOD_PICKAXE)), only(4, 1, 0));
        assert_eq!(drops(1, 1, Some(WOOD_PICKAXE)), only(1, 1, 1));
    }

    #[test]
    fn grass_and_mycelium_drop_dirt_and_coarse_dirt_stays_coarse() {
        assert_eq!(drops(2, 0, None), only(3, 1, 0));
        assert_eq!(drops(110, 0, None), only(3, 1, 0));
        assert_eq!(drops(3, 1, None), only(3, 1, 1));
        assert_eq!(drops(3, 2, None), only(3, 1, 0));
    }

    #[test]
    fn ores_need_the_right_tier_and_drop_their_product() {
        assert_eq!(drops(16, 0, Some(WOOD_PICKAXE)), only(263, 1, 0));
        assert!(drops(15, 0, Some(WOOD_PICKAXE)).is_empty());
        assert_eq!(drops(15, 0, Some(STONE_PICKAXE)), only(15, 1, 0));
        assert!(drops(56, 0, Some(STONE_PICKAXE)).is_empty());
        assert_eq!(drops(56, 0, Some(IRON_PICKAXE)), only(264, 1, 0));
        assert_eq!(drops(129, 0, Some(IRON_PICKAXE)), only(388, 1, 0));
    }

    #[test]
    fn multi_drop_ores_stay_inside_their_ranges() {
        let mut rng = Rng::new(11);
        for _ in 0..200 {
            let lapis = block_drops(BlockState::new(21, 0), Some(STONE_PICKAXE), &mut rng);
            assert!(lapis[0].item == 351 && lapis[0].damage == 4);
            assert!((4..=8).contains(&lapis[0].count));
            let redstone = block_drops(BlockState::new(73, 0), Some(IRON_PICKAXE), &mut rng);
            assert!((4..=5).contains(&redstone[0].count));
            let glowstone = block_drops(BlockState::new(89, 0), None, &mut rng);
            assert!((2..=4).contains(&glowstone[0].count));
        }
    }

    #[test]
    fn glass_ice_and_spawners_drop_nothing() {
        for id in [20u16, 95, 102, 79, 174, 52, 7] {
            assert!(drops(id, 0, Some(IRON_PICKAXE)).is_empty(), "block {id}");
        }
    }

    #[test]
    fn leaves_rarely_drop_saplings_and_apples_and_shears_keep_the_block() {
        let mut rng = Rng::new(1234);
        let (mut saplings, mut apples) = (0, 0);
        for _ in 0..20_000 {
            for loot in block_drops(BlockState::new(18, 0), None, &mut rng) {
                match loot.item {
                    6 => saplings += 1,
                    260 => apples += 1,
                    other => panic!("unexpected {other}"),
                }
            }
        }
        assert!((800..=1200).contains(&saplings), "{saplings}");
        assert!((60..=140).contains(&apples), "{apples}");
        assert_eq!(drops(18, 2 | 4, Some(SHEARS)), only(18, 1, 2));
    }

    #[test]
    fn jungle_leaves_drop_saplings_half_as_often() {
        let mut rng = Rng::new(77);
        let saplings = (0..20_000)
            .flat_map(|_| block_drops(BlockState::new(18, 3), None, &mut rng))
            .count();
        assert!((350..=650).contains(&saplings), "{saplings}");
    }

    #[test]
    fn gravel_gives_flint_one_time_in_ten() {
        let mut rng = Rng::new(3);
        let flint = (0..10_000)
            .flat_map(|_| block_drops(BlockState::new(13, 0), None, &mut rng))
            .filter(|loot| loot.item == ITEM_FLINT)
            .count();
        assert!((800..=1200).contains(&flint), "{flint}");
    }

    #[test]
    fn logs_planks_and_slabs_drop_their_variant_without_orientation() {
        assert_eq!(drops(17, 1 | 4, None), only(17, 1, 1));
        assert_eq!(drops(5, 3, None), only(5, 1, 3));
        assert_eq!(drops(44, 8 | 2, Some(WOOD_PICKAXE)), only(44, 1, 2));
        assert_eq!(drops(43, 3, Some(WOOD_PICKAXE)), only(44, 2, 3));
    }

    #[test]
    fn doors_drop_one_item_from_the_lower_half_only() {
        assert_eq!(drops(64, 0, None), only(324, 1, 0));
        assert!(drops(64, 8, None).is_empty());
        assert_eq!(drops(195, 0, None), only(429, 1, 0));
    }

    #[test]
    fn mature_wheat_gives_wheat_and_young_wheat_only_seeds() {
        assert_eq!(drops(59, 0, None), only(295, 1, 0));
        let mature = drops(59, 7, None);
        assert_eq!(
            mature[0],
            Loot {
                item: 296,
                count: 1,
                damage: 0
            }
        );
    }

    #[test]
    fn tall_grass_gives_seeds_sometimes_and_shears_give_the_plant() {
        let mut rng = Rng::new(21);
        let seeds = (0..8_000)
            .flat_map(|_| block_drops(BlockState::new(31, 1), None, &mut rng))
            .count();
        assert!((800..=1200).contains(&seeds), "{seeds}");
        assert_eq!(drops(31, 1, Some(SHEARS)), only(31, 1, 1));
        assert_eq!(drops(175, 2, Some(SHEARS)), only(31, 2, 1));
        assert!(drops(175, 8, None).is_empty());
        assert_eq!(drops(175, 4, None), only(175, 1, 4));
    }

    #[test]
    fn unlisted_solid_blocks_drop_themselves() {
        assert_eq!(drops(45, 0, Some(WOOD_PICKAXE)), only(45, 1, 0));
        assert_eq!(drops(54, 2, None), only(54, 1, 0));
    }
}
