# 1.21.11 worldgen: the decoration engine

Companion to [2026-12-10-vanilla-worldgen.md](2026-12-10-vanilla-worldgen.md). It covers the order of features, their seeds, the placement modifiers, and the first feature types: ores, disks, springs, lakes and single blocks. Code: `crates/mako-integrated-server/src/v774/worldgen/decorate/`. The code has no comments, so the sources and measurements are here.

The game uses it for worlds of the vanilla generator (`MAKO_VANILLA_WORLDGEN=1`, `v774/terrain_vanilla.rs`). Today it gets the bare terrain: no surface rules and no carvers. Disks look for dirt and the like, so until the surface stage is there they only show where an ore vein of dirt lies open.

## Neighbour chunks

A feature writes into the 3x3 chunks around its own and reads what earlier ones left there. So the blocks depend on the order in which chunks are decorated. In the real server the order comes from its threads, and two runs with one seed differ. We need one answer: a chunk that is made again after it was dropped, or to find out what a player changed, must be the same as before.

`decorate/finish.rs` gives every chunk a turn from its position alone:

- Chunks up to two apart can touch the same blocks, so they have different turns. The pattern is four kinds of 2x2 squares and repeats every four chunks.
- The decoration of a chunk starts from the bare terrain of its 3x3 chunks. What the chunks with an earlier turn wrote there is played again first, in the order of the turns. What the chunk itself writes is kept as a list.
- A finished chunk is the bare terrain plus the lists of its 3x3 chunks.

So each list follows from the seed and the position only, and it does not matter which chunk is asked for first or what the memory (1024 chunks) has dropped. The result is exactly what decorating all chunks one after the other by their turn gives, which is an order that the real server could take too. One chunk alone needs up to 52 decorations; in an area the lists are shared, so it is one or two per chunk.

A feature must not read outside the 3x3 chunks: there it sees air.

## Add a feature type

1. Make a new file in `decorate/`, for example `tree.rs`.
2. Write `pub fn build(value: &Value, builder: &mut Builder<'_>) -> Result<Box<dyn Feature>, String>`. `value` is the `config` object from the data file. Read every field here, so that `place` has no parsing.
3. Implement `Feature` for your struct: `fn place(&self, cx: &mut Context<'_>, at: Pos) -> bool`. The result says whether something was placed.
4. Add one line to the `match` in `feature_type` in `decorate/mod.rs`.

What a feature can use:

| Need | Use |
| --- | --- |
| Read a block, a height, a biome | `cx.level.state(at)`, `cx.level.surface(kind, x, z)`, `cx.level.biome(at)` |
| Write a block | `cx.set(at, state)`. Only ores use `cx.set_below_heightmaps`. Writes outside the 3x3 chunks around the decorated chunk are dropped |
| Random numbers | `cx.random`. The seed is already set. The order of the draws matters |
| A block state from data | `builder.blocks.parse(json)` when building, never in `place` |
| A changed property | `builder.blocks.with(state, key, value)` when building |
| A block tag or list | `builder.blocks.set_of(json)`, `builder.blocks.tag(name)` |
| A nested feature | `builder.placed(json)` or `builder.configured(json)` when building, then `cx.place(id, at)` or `cx.place_configured(id, at)` |
| Numbers, predicates, state providers | `IntProvider`, `HeightProvider`, `Predicate`, `RuleTest`, `StateProvider`. Add missing kinds there, not in the feature |

A type that is not known does not stop the world. `Decorator::unsupported()` lists it with the reason, its place in the order stays, and only that feature is missing.

## How it was measured

`tools/worldgen-oracle/decoration.py` runs the real server with a data pack for each question and reads the region files. `crates/mako-difftest/tests/worldgen_features_1211.rs` makes the same chunks with our code and compares every block. The workflow `worldgen-features.yml` does both. No server output is committed.

| Stage | World | Question |
| --- | --- | --- |
| PD | Air rooms in solid stone, dry and under water | Pointed dripstone, and the choice between equal features |
| PF | Flat stone, 30 marker features | Placement modifiers, number and height providers |
| OR | Flat stone | Ore and disk shapes at fixed places |
| OS | Vanilla shape | Ores at the surface |
| LK | Flat stone | Lakes |
| HM | Flat stone with loose blobs above | Which heightmaps follow new blocks |
| SP | Vanilla shape | Springs |
| IX | Dense vanilla biomes, one marker for each placed feature | The order index of every feature |
| RF | Vanilla shape, biomes and lists. Only supported types place blocks | Everything together |

The real server decorates neighbouring chunks in an order that depends on its threads: two runs with one seed differ where features of two chunks touch. So the test first finds the order of this run. For every two chunks that can touch the same blocks it plays both orders on the bare terrain and looks which one the server's blocks agree with, by blocks that no third chunk touches where there are any. These answers give one order for the whole area. Some pairs leave no trace: coal in the place of coal looks the same, but the second chunk draws fewer numbers, and all its later veins move. So while blocks are wrong, chunks near them are moved within the order, one at a time, as long as that leaves fewer wrong blocks. Our decoration is played in that one order, and then every single block has to be the same.

Before, the test tried eight fixed orders and accepted a block that matched in any of them. That was weaker, because the orders could change from block to block, and it also reported errors that were none: no fixed row by row order puts two opposite neighbours before the chunk between them.

Three things are kept apart because they are not about the rules for features:

- **Biomes.** Our biome stage gives other cells at some exact ties. One such cell lets a badlands gold vein start or not, and every later vein of that feature moves. The test takes the biomes that the server recorded and prints how many cells differ. `worldgen_1211.rs` checks the biomes themselves.
- **Flowing fluid.** Features place still fluid only. In a few places the server has flowing water or lava where we have air: it flowed after the decoration. The test prints these places and does not count them as wrong.
- **The edge.** Chunks on the edge of the recorded area get blocks from chunks outside, and what those drew depends on neighbours that are not recorded. Wrong blocks there are printed, but only the 196 inner chunks have to be exact.

Frozen oceans cannot be compared yet: the real server puts icebergs there in the surface step, also without a surface rule, and ores ask for the height of the sea floor.

## Rules

"Measured" names the stage. "cubiomes" is commit `e61f905`.

| Rule | Source |
| --- | --- |
| Feature random: xoroshiro128++ with Java-style bounded draws | cubiomes `rng.h`, measured PF |
| Decoration seed of a chunk, plus index, plus 10000 for each step | cubiomes `finders.c`, measured PF and IX |
| Gaussian numbers: polar method | Java SE documentation of `Random.nextGaussian`, measured PF |
| Order: a depth-first sort of (step, first appearance) with edges between neighbours in each biome list. Biomes come in the order of the biome parameter report | Own hypothesis, measured IX (all indices) |
| Repeats run depth-first: one copy goes through all later modifiers and the feature before the next copy starts | Measured PF |
| Draw order of `in_square`, `random_offset`, `rarity_filter`, and every number and height provider in `number.rs` | Fields from the wiki, draws measured PF |
| `environment_scan` reaches `max_steps` blocks. `surface_relative_threshold_filter` includes both ends | Measured PF |
| Noise counts use one 2D simplex noise with the fixed seed 2345 for all worlds | Formula from the wiki, noise from cubiomes `noise.c`, seed found by search over PF output |
| `WORLD_SURFACE_WG` and `OCEAN_FLOOR_WG` stay as the terrain left them. The other four follow new blocks, and are made again from the blocks when the decoration of the chunk starts | Measured HM |
| `very_biased_to_bottom` with `inner` above 1 can give up to `inner` - 2 more than the top | Follows from the formula measured in PF |
| Ore: a line of spheres, spheres inside other spheres removed, sine table for the radius, exact sine for the direction | Own fit, measured OR for sizes 3 to 64 |
| Ore blocks do not update any heightmap, so later features still see the old surface | Measured HM |
| Ore: starts only if the ocean floor is high enough somewhere under its box | Hint in the wiki, limits measured OS |
| Ore: the direction and both heights are drawn before that check | Measured OS |
| Ore: one draw for each matching block when the discard chance is between 0 and 1 | Measured OR |
| Scattered ore: distance grows with the attempt number, up to 7 | Measured OR |
| Disk: full circle, from the top layer down, one draw for the radius | Measured OR |
| Lake: 4 to 7 ellipsoids in a 16x8x16 box, lower half fluid, upper half `cave_air`, then the border | Measured LK |
| Spring: valid block above, counts of valid and empty blocks on the four sides and below | Fields from the wiki, measured SP |
| `simple_random_selector`: one whole number below the count of features | Measured PD |
| Pointed dripstone: needs dripstone or a block of `dripstone_replaceable_blocks` above or below. With both, one draw decides | Measured PD |
| Pointed dripstone: the base turns into dripstone first, then the sides north, east, south, west. Each side has its chance; after it one step in one of six directions, and then one more, each with its own chance | Measured PD |
| Pointed dripstone: the draw for the second block comes last, also when there is no room. Tips that meet stay tips | Measured PD |

How the dripstone rules were found: in run 53171266924 each setting had its own room, and every outcome was compared with the first 41 draws of the feature, read as a float, a bool or a whole number. For each rule one draw agrees with all 1,152 samples. The order of the sides and of the six directions was searched on seed `0` only and then checked on seed `mako`. The full list of the biome, with its scan for a floor or a ceiling, is compared in two dripstone caves (RF around chunks -58 76, seed `0`, and 0 28, seed `mako`).

Not measured, written from the field descriptions only: `fixed_placement`, `environment_scan` upwards, `allowed_search_condition`, lakes next to other liquids. `count_on_every_layer`, the `random` rule tests and the Nether and End are not supported.

## Sources

Minecraft Wiki (CC BY-NC-SA 3.0, facts only, own words), the last revision before 26.1:

| Page | Revision |
| --- | --- |
| Placed feature | 3447769 |
| Configured feature | 3425411 |
| Ore (feature) | 3301709 |
| Disk | 3427149 |
| Lava Lake | 3337463 |
| Spring | 3475556 |
| Feature | 3315261 |
| Block predicate | 3427779 |
| Block state provider | 3339436 |
| Simple Block | 3186449 |

Newer revisions of these pages were opened first, by mistake (Placed feature 3948718, Configured feature 3964657, Disk 3964295, Ore (feature) 3953008, Lava Lake 3964286, Spring 3964530, Feature 3964915, Block predicate 3934456, Block state provider 3950146, Simple block 3949948, Freeze top layer 3818598, Number provider 3962716). The field names were then looked up in the old texts. Two things have no older page: the number provider kinds (the old "Number provider" page only redirects to "Loot table") and the `if_true`/`then` fields of state provider rules. Their names are also in the game's data files, and their behaviour is measured in PF, OR and RF, so nothing depends on the newer text alone.

cubiomes is MIT, see `THIRD_PARTY_NOTICES.md`. Field names and values are read at run time from the player's own jar.

## State

The two blocks of seed `mako` that matched in none of the eight orders, (-18, 35, 16) and (-17, 35, 16), were no missing rule: the eight orders could not express the order of that run.

Five seeds in three areas (around chunks 0 0, 12000 -9000 and -310 470) are exact in every inner chunk, apart from one block of water that flowed. Each time it is one single order for the whole area.

Open:

- Worlds made with the switch before this change get other blocks where nothing was built. The generator has to be pinned for each world first (G1).
- A lone chunk needs the terrain of up to about 90 chunks. For the 17x17 chunks around a new player that is about twice the terrain of before. Walking on costs the same as before.
- Biome ties, icebergs and flowing fluid, see above.
