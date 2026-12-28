//! How hard every block of 1.21.11 is to break, and which tool fits.
//!
//! The hardness and whether a block drops only for the right tool come from minecraft-data
//! `pc/1.21.11/blocks.json` and the Minecraft Wiki, page "Breaking". The kind of tool and its lowest
//! tier come from the block tags in the game's data files. All blocks that can be dug were then dug
//! in the real client (`1.21.11-dig-times`).

use super::dig::{Hardness, INSTANT, ToolKind, UNBREAKABLE, any, needs, pick, soft};

pub(crate) const BLOCKS: &[(Hardness, &str)] = &[
    (
        UNBREAKABLE,
        "air barrier bedrock bubble_column cave_air chain_command_block command_block \
         end_gateway end_portal end_portal_frame jigsaw lava light moving_piston nether_portal \
         repeating_command_block structure_block test_block test_instance_block void_air water",
    ),
    (
        INSTANT,
        "acacia_sapling allium attached_melon_stem attached_pumpkin_stem azalea azure_bluet \
         beetroots birch_sapling blue_orchid brain_coral brain_coral_fan brain_coral_wall_fan \
         brown_mushroom bubble_coral bubble_coral_fan bubble_coral_wall_fan bush cactus_flower \
         carrots cave_vines cave_vines_plant cherry_sapling closed_eyeblossom comparator \
         copper_torch copper_wall_torch cornflower crimson_fungus crimson_roots dandelion \
         dark_oak_sapling dead_bush decorated_pot dried_ghast end_rod fern fire fire_coral \
         fire_coral_fan fire_coral_wall_fan firefly_bush flower_pot flowering_azalea frogspawn \
         hanging_roots honey_block horn_coral horn_coral_fan horn_coral_wall_fan jungle_sapling \
         kelp kelp_plant large_fern leaf_litter lilac lily_of_the_valley lily_pad \
         mangrove_propagule melon_stem nether_sprouts nether_wart oak_sapling open_eyeblossom \
         orange_tulip oxeye_daisy pale_hanging_moss pale_oak_sapling peony pink_petals \
         pink_tulip pitcher_crop pitcher_plant poppy potatoes potted_acacia_sapling \
         potted_allium potted_azalea_bush potted_azure_bluet potted_bamboo potted_birch_sapling \
         potted_blue_orchid potted_brown_mushroom potted_cactus potted_cherry_sapling \
         potted_closed_eyeblossom potted_cornflower potted_crimson_fungus potted_crimson_roots \
         potted_dandelion potted_dark_oak_sapling potted_dead_bush potted_fern \
         potted_flowering_azalea_bush potted_jungle_sapling potted_lily_of_the_valley \
         potted_mangrove_propagule potted_oak_sapling potted_open_eyeblossom \
         potted_orange_tulip potted_oxeye_daisy potted_pale_oak_sapling potted_pink_tulip \
         potted_poppy potted_red_mushroom potted_red_tulip potted_spruce_sapling \
         potted_torchflower potted_warped_fungus potted_warped_roots potted_white_tulip \
         potted_wither_rose pumpkin_stem red_mushroom red_tulip redstone_torch \
         redstone_wall_torch redstone_wire repeater resin_block resin_clump rose_bush \
         scaffolding sea_pickle seagrass short_dry_grass short_grass slime_block small_dripleaf \
         soul_fire soul_torch soul_wall_torch spore_blossom spruce_sapling structure_void \
         sugar_cane sunflower sweet_berry_bush tall_dry_grass tall_grass tall_seagrass tnt \
         torch torchflower torchflower_crop tripwire tripwire_hook tube_coral tube_coral_fan \
         tube_coral_wall_fan twisting_vines twisting_vines_plant wall_torch warped_fungus \
         warped_roots weeping_vines weeping_vines_plant wheat white_tulip wildflowers \
         wither_rose",
    ),
    (
        pick(0.0),
        "dead_brain_coral dead_brain_coral_fan dead_brain_coral_wall_fan dead_bubble_coral \
         dead_bubble_coral_fan dead_bubble_coral_wall_fan dead_fire_coral dead_fire_coral_fan \
         dead_fire_coral_wall_fan dead_horn_coral dead_horn_coral_fan dead_horn_coral_wall_fan \
         dead_tube_coral dead_tube_coral_fan dead_tube_coral_wall_fan",
    ),
    (soft(0.1, ToolKind::Axe), "big_dripleaf big_dripleaf_stem"),
    (
        soft(0.1, ToolKind::Hoe),
        "moss_block moss_carpet pale_moss_block pale_moss_carpet",
    ),
    (
        any(0.1),
        "black_candle black_carpet blue_candle blue_carpet brown_candle brown_carpet candle \
         cyan_candle cyan_carpet gray_candle gray_carpet green_candle green_carpet \
         light_blue_candle light_blue_carpet light_gray_candle light_gray_carpet lime_candle \
         lime_carpet magenta_candle magenta_carpet orange_candle orange_carpet pink_candle \
         pink_carpet purple_candle purple_carpet red_candle red_carpet white_candle \
         white_carpet yellow_candle yellow_carpet",
    ),
    (needs(0.1, ToolKind::Shovel, 0), "snow"),
    (
        soft(0.2, ToolKind::Axe),
        "brown_mushroom_block cocoa daylight_detector glow_lichen mushroom_stem \
         red_mushroom_block vine",
    ),
    (
        soft(0.2, ToolKind::Hoe),
        "acacia_leaves azalea_leaves birch_leaves cherry_leaves dark_oak_leaves \
         flowering_azalea_leaves jungle_leaves mangrove_leaves oak_leaves pale_oak_leaves sculk \
         sculk_vein spruce_leaves",
    ),
    (
        any(0.2),
        "black_bed blue_bed brown_bed cyan_bed gray_bed green_bed light_blue_bed light_gray_bed \
         lime_bed magenta_bed orange_bed pink_bed purple_bed red_bed white_bed yellow_bed",
    ),
    (needs(0.2, ToolKind::Shovel, 0), "snow_block"),
    (any(0.25), "powder_snow"),
    (
        soft(0.25, ToolKind::Shovel),
        "suspicious_gravel suspicious_sand",
    ),
    (soft(0.3, ToolKind::Axe), "bee_nest"),
    (
        any(0.3),
        "black_stained_glass black_stained_glass_pane blue_stained_glass \
         blue_stained_glass_pane brown_stained_glass brown_stained_glass_pane \
         cyan_stained_glass cyan_stained_glass_pane glass glass_pane glowstone \
         gray_stained_glass gray_stained_glass_pane green_stained_glass \
         green_stained_glass_pane light_blue_stained_glass light_blue_stained_glass_pane \
         light_gray_stained_glass light_gray_stained_glass_pane lime_stained_glass \
         lime_stained_glass_pane magenta_stained_glass magenta_stained_glass_pane \
         ochre_froglight orange_stained_glass orange_stained_glass_pane pearlescent_froglight \
         pink_stained_glass pink_stained_glass_pane purple_stained_glass \
         purple_stained_glass_pane red_stained_glass red_stained_glass_pane redstone_lamp \
         sea_lantern tinted_glass verdant_froglight white_stained_glass \
         white_stained_glass_pane yellow_stained_glass yellow_stained_glass_pane",
    ),
    (
        soft(0.4, ToolKind::Axe),
        "chorus_flower chorus_plant ladder",
    ),
    (any(0.4), "cactus"),
    (pick(0.4), "crimson_nylium netherrack warped_nylium"),
    (
        soft(0.5, ToolKind::Axe),
        "acacia_button acacia_pressure_plate bamboo_button bamboo_pressure_plate birch_button \
         birch_pressure_plate cherry_button cherry_pressure_plate crimson_button \
         crimson_pressure_plate dark_oak_button dark_oak_pressure_plate jungle_button \
         jungle_pressure_plate mangrove_button mangrove_pressure_plate oak_button \
         oak_pressure_plate pale_oak_button pale_oak_pressure_plate spruce_button \
         spruce_pressure_plate warped_button warped_pressure_plate",
    ),
    (
        soft(0.5, ToolKind::Hoe),
        "dried_kelp_block hay_block target",
    ),
    (
        any(0.5),
        "black_candle_cake blue_candle_cake brown_candle_cake cake candle_cake cyan_candle_cake \
         frosted_ice gray_candle_cake green_candle_cake lever light_blue_candle_cake \
         light_gray_candle_cake lime_candle_cake magenta_candle_cake orange_candle_cake \
         pink_candle_cake purple_candle_cake red_candle_cake sniffer_egg turtle_egg \
         white_candle_cake yellow_candle_cake",
    ),
    (
        soft(0.5, ToolKind::Pickaxe),
        "brewing_stand heavy_weighted_pressure_plate ice light_weighted_pressure_plate \
         packed_ice polished_blackstone_button polished_blackstone_pressure_plate stone_button \
         stone_pressure_plate",
    ),
    (
        soft(0.5, ToolKind::Shovel),
        "black_concrete_powder blue_concrete_powder brown_concrete_powder coarse_dirt \
         cyan_concrete_powder dirt gray_concrete_powder green_concrete_powder \
         light_blue_concrete_powder light_gray_concrete_powder lime_concrete_powder \
         magenta_concrete_powder mud orange_concrete_powder pink_concrete_powder podzol \
         purple_concrete_powder red_concrete_powder red_sand rooted_dirt sand soul_sand \
         soul_soil white_concrete_powder yellow_concrete_powder",
    ),
    (pick(0.5), "magma_block"),
    (soft(0.6, ToolKind::Axe), "beehive composter"),
    (soft(0.6, ToolKind::Hoe), "sponge wet_sponge"),
    (any(0.6), "honeycomb_block"),
    (
        soft(0.6, ToolKind::Shovel),
        "clay farmland grass_block gravel mycelium",
    ),
    (soft(0.65, ToolKind::Shovel), "dirt_path"),
    (soft(0.7, ToolKind::Axe), "mangrove_roots"),
    (
        soft(0.7, ToolKind::Pickaxe),
        "activator_rail detector_rail powered_rail rail",
    ),
    (soft(0.7, ToolKind::Shovel), "muddy_mangrove_roots"),
    (
        soft(0.75, ToolKind::Pickaxe),
        "infested_chiseled_stone_bricks infested_cracked_stone_bricks \
         infested_mossy_stone_bricks infested_stone infested_stone_bricks",
    ),
    (pick(0.75), "calcite"),
    (soft(0.8, ToolKind::Axe), "note_block"),
    (
        any(0.8),
        "black_wool blue_wool brown_wool cyan_wool gray_wool green_wool light_blue_wool \
         light_gray_wool lime_wool magenta_wool orange_wool pink_wool purple_wool red_wool \
         white_wool yellow_wool",
    ),
    (
        pick(0.8),
        "chiseled_quartz_block chiseled_red_sandstone chiseled_sandstone cut_red_sandstone \
         cut_sandstone quartz_block quartz_bricks quartz_pillar quartz_stairs red_sandstone \
         red_sandstone_stairs red_sandstone_wall sandstone sandstone_stairs sandstone_wall",
    ),
    (
        soft(1.0, ToolKind::Axe),
        "acacia_hanging_sign acacia_sign acacia_wall_hanging_sign acacia_wall_sign bamboo \
         bamboo_hanging_sign bamboo_sign bamboo_wall_hanging_sign bamboo_wall_sign \
         birch_hanging_sign birch_sign birch_wall_hanging_sign birch_wall_sign black_banner \
         black_wall_banner blue_banner blue_wall_banner brown_banner brown_wall_banner \
         carved_pumpkin cherry_hanging_sign cherry_sign cherry_wall_hanging_sign \
         cherry_wall_sign crimson_hanging_sign crimson_sign crimson_wall_hanging_sign \
         crimson_wall_sign cyan_banner cyan_wall_banner dark_oak_hanging_sign dark_oak_sign \
         dark_oak_wall_hanging_sign dark_oak_wall_sign gray_banner gray_wall_banner \
         green_banner green_wall_banner jack_o_lantern jungle_hanging_sign jungle_sign \
         jungle_wall_hanging_sign jungle_wall_sign light_blue_banner light_blue_wall_banner \
         light_gray_banner light_gray_wall_banner lime_banner lime_wall_banner magenta_banner \
         magenta_wall_banner mangrove_hanging_sign mangrove_sign mangrove_wall_hanging_sign \
         mangrove_wall_sign melon oak_hanging_sign oak_sign oak_wall_hanging_sign oak_wall_sign \
         orange_banner orange_wall_banner pale_oak_hanging_sign pale_oak_sign \
         pale_oak_wall_hanging_sign pale_oak_wall_sign pink_banner pink_wall_banner pumpkin \
         purple_banner purple_wall_banner red_banner red_wall_banner spruce_hanging_sign \
         spruce_sign spruce_wall_hanging_sign spruce_wall_sign warped_hanging_sign warped_sign \
         warped_wall_hanging_sign warped_wall_sign white_banner white_wall_banner yellow_banner \
         yellow_wall_banner",
    ),
    (
        soft(1.0, ToolKind::Hoe),
        "nether_wart_block shroomlight warped_wart_block",
    ),
    (
        any(1.0),
        "bamboo_sapling creeper_head creeper_wall_head dragon_head dragon_wall_head piglin_head \
         piglin_wall_head player_head player_wall_head skeleton_skull skeleton_wall_skull \
         wither_skeleton_skull wither_skeleton_wall_skull zombie_head zombie_wall_head",
    ),
    (
        soft(1.0, ToolKind::Pickaxe),
        "infested_cobblestone packed_mud",
    ),
    (
        pick(1.25),
        "basalt black_terracotta blue_terracotta brown_terracotta cyan_terracotta \
         gray_terracotta green_terracotta light_blue_terracotta light_gray_terracotta \
         lime_terracotta magenta_terracotta orange_terracotta pink_terracotta polished_basalt \
         purple_terracotta red_terracotta smooth_basalt terracotta white_terracotta \
         yellow_terracotta",
    ),
    (
        pick(1.4),
        "black_glazed_terracotta blue_glazed_terracotta brown_glazed_terracotta \
         cyan_glazed_terracotta gray_glazed_terracotta green_glazed_terracotta \
         light_blue_glazed_terracotta light_gray_glazed_terracotta lime_glazed_terracotta \
         magenta_glazed_terracotta orange_glazed_terracotta pink_glazed_terracotta \
         purple_glazed_terracotta red_glazed_terracotta white_glazed_terracotta \
         yellow_glazed_terracotta",
    ),
    (soft(1.5, ToolKind::Axe), "bookshelf chiseled_bookshelf"),
    (
        soft(1.5, ToolKind::Hoe),
        "calibrated_sculk_sensor sculk_sensor",
    ),
    (
        soft(1.5, ToolKind::Pickaxe),
        "amethyst_cluster crafter infested_deepslate large_amethyst_bud medium_amethyst_bud \
         piston piston_head pointed_dripstone small_amethyst_bud sticky_piston",
    ),
    (
        pick(1.5),
        "amethyst_block andesite andesite_slab andesite_stairs andesite_wall blackstone \
         blackstone_stairs blackstone_wall brain_coral_block bubble_coral_block \
         budding_amethyst chiseled_polished_blackstone chiseled_resin_bricks \
         chiseled_stone_bricks chiseled_tuff chiseled_tuff_bricks \
         cracked_polished_blackstone_bricks cracked_stone_bricks dark_prismarine \
         dark_prismarine_slab dark_prismarine_stairs dead_brain_coral_block \
         dead_bubble_coral_block dead_fire_coral_block dead_horn_coral_block \
         dead_tube_coral_block diorite diorite_slab diorite_stairs diorite_wall dripstone_block \
         fire_coral_block gilded_blackstone granite granite_slab granite_stairs granite_wall \
         horn_coral_block mossy_stone_brick_slab mossy_stone_brick_stairs \
         mossy_stone_brick_wall mossy_stone_bricks mud_brick_slab mud_brick_stairs \
         mud_brick_wall mud_bricks polished_andesite polished_andesite_slab \
         polished_andesite_stairs polished_blackstone_brick_stairs \
         polished_blackstone_brick_wall polished_blackstone_bricks polished_diorite \
         polished_diorite_slab polished_diorite_stairs polished_granite polished_granite_slab \
         polished_granite_stairs polished_tuff polished_tuff_slab polished_tuff_stairs \
         polished_tuff_wall prismarine prismarine_brick_slab prismarine_brick_stairs \
         prismarine_bricks prismarine_slab prismarine_stairs prismarine_wall purpur_block \
         purpur_pillar purpur_stairs resin_brick_slab resin_brick_stairs resin_brick_wall \
         resin_bricks stone stone_brick_stairs stone_brick_wall stone_bricks stone_stairs \
         tube_coral_block tuff tuff_brick_slab tuff_brick_stairs tuff_brick_wall tuff_bricks \
         tuff_slab tuff_stairs tuff_wall",
    ),
    (
        pick(1.8),
        "black_concrete blue_concrete brown_concrete cyan_concrete gray_concrete green_concrete \
         light_blue_concrete light_gray_concrete lime_concrete magenta_concrete orange_concrete \
         pink_concrete purple_concrete red_concrete white_concrete yellow_concrete",
    ),
    (
        soft(2.0, ToolKind::Axe),
        "acacia_fence acacia_fence_gate acacia_log acacia_planks acacia_shelf acacia_slab \
         acacia_stairs acacia_wood bamboo_block bamboo_fence bamboo_fence_gate bamboo_mosaic \
         bamboo_mosaic_slab bamboo_mosaic_stairs bamboo_planks bamboo_shelf bamboo_slab \
         bamboo_stairs birch_fence birch_fence_gate birch_log birch_planks birch_shelf \
         birch_slab birch_stairs birch_wood campfire cherry_fence cherry_fence_gate cherry_log \
         cherry_planks cherry_shelf cherry_slab cherry_stairs cherry_wood crimson_fence \
         crimson_fence_gate crimson_hyphae crimson_planks crimson_shelf crimson_slab \
         crimson_stairs crimson_stem dark_oak_fence dark_oak_fence_gate dark_oak_log \
         dark_oak_planks dark_oak_shelf dark_oak_slab dark_oak_stairs dark_oak_wood jukebox \
         jungle_fence jungle_fence_gate jungle_log jungle_planks jungle_shelf jungle_slab \
         jungle_stairs jungle_wood mangrove_fence mangrove_fence_gate mangrove_log \
         mangrove_planks mangrove_shelf mangrove_slab mangrove_stairs mangrove_wood oak_fence \
         oak_fence_gate oak_log oak_planks oak_shelf oak_slab oak_stairs oak_wood \
         pale_oak_fence pale_oak_fence_gate pale_oak_log pale_oak_planks pale_oak_shelf \
         pale_oak_slab pale_oak_stairs pale_oak_wood soul_campfire spruce_fence \
         spruce_fence_gate spruce_log spruce_planks spruce_shelf spruce_slab spruce_stairs \
         spruce_wood stripped_acacia_log stripped_acacia_wood stripped_bamboo_block \
         stripped_birch_log stripped_birch_wood stripped_cherry_log stripped_cherry_wood \
         stripped_crimson_hyphae stripped_crimson_stem stripped_dark_oak_log \
         stripped_dark_oak_wood stripped_jungle_log stripped_jungle_wood stripped_mangrove_log \
         stripped_mangrove_wood stripped_oak_log stripped_oak_wood stripped_pale_oak_log \
         stripped_pale_oak_wood stripped_spruce_log stripped_spruce_wood stripped_warped_hyphae \
         stripped_warped_stem warped_fence warped_fence_gate warped_hyphae warped_planks \
         warped_shelf warped_slab warped_stairs warped_stem",
    ),
    (
        soft(2.0, ToolKind::Pickaxe),
        "black_shulker_box blue_shulker_box brown_shulker_box cyan_shulker_box gray_shulker_box \
         green_shulker_box light_blue_shulker_box light_gray_shulker_box lime_shulker_box \
         magenta_shulker_box orange_shulker_box pink_shulker_box purple_shulker_box \
         red_shulker_box shulker_box white_shulker_box yellow_shulker_box",
    ),
    (
        pick(2.0),
        "blackstone_slab bone_block brick_slab brick_stairs brick_wall bricks cauldron \
         chiseled_nether_bricks cobblestone cobblestone_slab cobblestone_stairs \
         cobblestone_wall cracked_nether_bricks cut_red_sandstone_slab cut_sandstone_slab \
         grindstone lava_cauldron mossy_cobblestone mossy_cobblestone_slab \
         mossy_cobblestone_stairs mossy_cobblestone_wall nether_brick_fence nether_brick_slab \
         nether_brick_stairs nether_brick_wall nether_bricks petrified_oak_slab \
         polished_blackstone polished_blackstone_brick_slab polished_blackstone_slab \
         polished_blackstone_stairs polished_blackstone_wall powder_snow_cauldron purpur_slab \
         quartz_slab red_nether_brick_slab red_nether_brick_stairs red_nether_brick_wall \
         red_nether_bricks red_sandstone_slab sandstone_slab smooth_quartz smooth_quartz_slab \
         smooth_quartz_stairs smooth_red_sandstone smooth_red_sandstone_slab \
         smooth_red_sandstone_stairs smooth_sandstone smooth_sandstone_slab \
         smooth_sandstone_stairs smooth_stone smooth_stone_slab stone_brick_slab stone_slab \
         water_cauldron",
    ),
    (
        soft(2.5, ToolKind::Axe),
        "barrel cartography_table chest crafting_table fletching_table lectern loom \
         smithing_table trapped_chest",
    ),
    (soft(2.8, ToolKind::Pickaxe), "blue_ice"),
    (
        soft(3.0, ToolKind::Axe),
        "acacia_door acacia_trapdoor bamboo_door bamboo_trapdoor birch_door birch_trapdoor \
         cherry_door cherry_trapdoor crimson_door crimson_trapdoor dark_oak_door \
         dark_oak_trapdoor jungle_door jungle_trapdoor mangrove_door mangrove_trapdoor oak_door \
         oak_trapdoor pale_oak_door pale_oak_trapdoor spruce_door spruce_trapdoor warped_door \
         warped_trapdoor",
    ),
    (soft(3.0, ToolKind::Hoe), "sculk_catalyst sculk_shrieker"),
    (any(3.0), "beacon dragon_egg"),
    (
        soft(3.0, ToolKind::Pickaxe),
        "conduit copper_door copper_golem_statue exposed_copper_door \
         exposed_copper_golem_statue oxidized_copper_door oxidized_copper_golem_statue \
         waxed_copper_door waxed_copper_golem_statue waxed_exposed_copper_door \
         waxed_exposed_copper_golem_statue waxed_oxidized_copper_door \
         waxed_oxidized_copper_golem_statue waxed_weathered_copper_door \
         waxed_weathered_copper_golem_statue weathered_copper_door \
         weathered_copper_golem_statue",
    ),
    (
        pick(3.0),
        "coal_ore deepslate end_stone end_stone_brick_slab end_stone_brick_stairs \
         end_stone_brick_wall end_stone_bricks hopper nether_gold_ore nether_quartz_ore \
         observer",
    ),
    (
        needs(3.0, ToolKind::Pickaxe, 1),
        "chiseled_copper copper_block copper_bulb copper_chest copper_grate copper_ore \
         copper_trapdoor cut_copper cut_copper_slab cut_copper_stairs exposed_chiseled_copper \
         exposed_copper exposed_copper_bulb exposed_copper_chest exposed_copper_grate \
         exposed_copper_trapdoor exposed_cut_copper exposed_cut_copper_slab \
         exposed_cut_copper_stairs exposed_lightning_rod iron_ore lapis_block lapis_ore \
         lightning_rod oxidized_chiseled_copper oxidized_copper oxidized_copper_bulb \
         oxidized_copper_chest oxidized_copper_grate oxidized_copper_trapdoor \
         oxidized_cut_copper oxidized_cut_copper_slab oxidized_cut_copper_stairs \
         oxidized_lightning_rod waxed_chiseled_copper waxed_copper_block waxed_copper_bulb \
         waxed_copper_chest waxed_copper_grate waxed_copper_trapdoor waxed_cut_copper \
         waxed_cut_copper_slab waxed_cut_copper_stairs waxed_exposed_chiseled_copper \
         waxed_exposed_copper waxed_exposed_copper_bulb waxed_exposed_copper_chest \
         waxed_exposed_copper_grate waxed_exposed_copper_trapdoor waxed_exposed_cut_copper \
         waxed_exposed_cut_copper_slab waxed_exposed_cut_copper_stairs \
         waxed_exposed_lightning_rod waxed_lightning_rod waxed_oxidized_chiseled_copper \
         waxed_oxidized_copper waxed_oxidized_copper_bulb waxed_oxidized_copper_chest \
         waxed_oxidized_copper_grate waxed_oxidized_copper_trapdoor waxed_oxidized_cut_copper \
         waxed_oxidized_cut_copper_slab waxed_oxidized_cut_copper_stairs \
         waxed_oxidized_lightning_rod waxed_weathered_chiseled_copper waxed_weathered_copper \
         waxed_weathered_copper_bulb waxed_weathered_copper_chest waxed_weathered_copper_grate \
         waxed_weathered_copper_trapdoor waxed_weathered_cut_copper \
         waxed_weathered_cut_copper_slab waxed_weathered_cut_copper_stairs \
         waxed_weathered_lightning_rod weathered_chiseled_copper weathered_copper \
         weathered_copper_bulb weathered_copper_chest weathered_copper_grate \
         weathered_copper_trapdoor weathered_cut_copper weathered_cut_copper_slab \
         weathered_cut_copper_stairs weathered_lightning_rod",
    ),
    (
        needs(3.0, ToolKind::Pickaxe, 2),
        "diamond_ore emerald_ore gold_block gold_ore redstone_ore",
    ),
    (
        soft(3.5, ToolKind::Pickaxe),
        "copper_lantern exposed_copper_lantern lantern oxidized_copper_lantern soul_lantern \
         waxed_copper_lantern waxed_exposed_copper_lantern waxed_oxidized_copper_lantern \
         waxed_weathered_copper_lantern weathered_copper_lantern",
    ),
    (
        pick(3.5),
        "blast_furnace chiseled_deepslate cobbled_deepslate cobbled_deepslate_slab \
         cobbled_deepslate_stairs cobbled_deepslate_wall cracked_deepslate_bricks \
         cracked_deepslate_tiles deepslate_brick_slab deepslate_brick_stairs \
         deepslate_brick_wall deepslate_bricks deepslate_tile_slab deepslate_tile_stairs \
         deepslate_tile_wall deepslate_tiles dispenser dropper furnace lodestone \
         polished_deepslate polished_deepslate_slab polished_deepslate_stairs \
         polished_deepslate_wall smoker stonecutter",
    ),
    (needs(4.0, ToolKind::None, 0), "cobweb"),
    (pick(4.5), "deepslate_coal_ore"),
    (
        needs(4.5, ToolKind::Pickaxe, 1),
        "deepslate_copper_ore deepslate_iron_ore deepslate_lapis_ore",
    ),
    (
        needs(4.5, ToolKind::Pickaxe, 2),
        "deepslate_diamond_ore deepslate_emerald_ore deepslate_gold_ore deepslate_redstone_ore",
    ),
    (soft(5.0, ToolKind::Pickaxe), "bell iron_door"),
    (
        pick(5.0),
        "anvil chipped_anvil coal_block copper_bars copper_chain damaged_anvil enchanting_table \
         exposed_copper_bars exposed_copper_chain iron_bars iron_chain iron_trapdoor \
         oxidized_copper_bars oxidized_copper_chain redstone_block spawner waxed_copper_bars \
         waxed_copper_chain waxed_exposed_copper_bars waxed_exposed_copper_chain \
         waxed_oxidized_copper_bars waxed_oxidized_copper_chain waxed_weathered_copper_bars \
         waxed_weathered_copper_chain weathered_copper_bars weathered_copper_chain",
    ),
    (
        needs(5.0, ToolKind::Pickaxe, 1),
        "iron_block raw_copper_block raw_iron_block",
    ),
    (
        needs(5.0, ToolKind::Pickaxe, 2),
        "diamond_block emerald_block raw_gold_block",
    ),
    (soft(10.0, ToolKind::Axe), "creaking_heart"),
    (soft(10.0, ToolKind::Pickaxe), "heavy_core"),
    (soft(22.5, ToolKind::Pickaxe), "ender_chest"),
    (needs(30.0, ToolKind::Pickaxe, 3), "ancient_debris"),
    (any(50.0), "trial_spawner vault"),
    (
        needs(50.0, ToolKind::Pickaxe, 3),
        "crying_obsidian netherite_block obsidian respawn_anchor",
    ),
    (any(55.0), "reinforced_deepslate"),
];
