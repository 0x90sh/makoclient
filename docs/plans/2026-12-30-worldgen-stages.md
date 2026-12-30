# 1.21.11 worldgen: surface rules, aquifers and ore veins, carvers

Companion to [2026-12-10-vanilla-worldgen.md](2026-12-10-vanilla-worldgen.md) (milestones M3, M4, M5). The clean-room rules there apply. This file only adds behaviour, order of work, checks and open questions. Terrain density and biomes are inputs from M1 and M2 and are not covered.

Words used below:

- **[doc]**: stated on a public page (list at the end). Not yet checked against the game.
- **[jar]**: seen as an entry name or field name in the player's 1.21.11 jar.
- **[design]**: our own proposal for how to build it.
- **[probe]**: unknown. Must be measured with the oracle.

Every constant marked [doc] is a starting guess until an oracle stage confirms it.

## 0. Shared by all three stages

### Order in one chunk

1. Density fill: solid or empty (M1).
2. For empty blocks, the aquifer picks air, water, lava or a barrier block. For solid blocks, ore veins may replace the default block. Both belong to the base terrain [doc].
3. Surface rules replace default blocks [doc].
4. Carvers cut the result [doc].

Status order is `biomes`, `noise`, `surface`, `carvers` [doc].

### Oracle stages to add

The harness is on the branch of draft PR #236 (`tools/worldgen-oracle/oracle.py`), not on `main`. The plan's S1 to S4 stay. S3 mixes surface rules with aquifers and veins, so add stages that isolate one thing [design]:

| Stage | Data pack | Isolates |
| --- | --- | --- |
| T0 | S0 plus the vanilla surface rule | Surface rules without fluids or veins |
| S1 | S0 plus aquifers | Aquifers |
| V0 | S0 plus ore veins | Ore veins without aquifers |
| S3 | S2 plus the vanilla surface rule | Surface together with fluids |
| C0.x | S0 plus one configured carver | One carver at a time |
| S4 | S3 plus all carvers | Interplay |

S0 also pins the biome to plains. T0, S3, C0 and S4 need the real biome source (M2, stage B0 on branch `feat/vanilla-worldgen-m2`), with feature lists still emptied. Frozen oceans get icebergs from a built-in step that stays active even with a default-block surface rule (seen by our oracle, see the comment in `oracle.py`).

### Probe method

A data pack can replace any router entry with a constant or a simple gradient, and the whole surface rule with one condition that places a marker block. So most questions can be asked one at a time: flat terrain, one input changed, read the region files. Each probe answer goes into the code as a cited oracle result (scenario name and seed), as the plan requires.

## 1. Surface rules (M3)

### Inputs

- The `surface_rule` tree in the noise settings [jar]. Rule types in the overworld tree: `sequence`, `condition`, `block`, `bandlands`. Condition fields:

| Condition | Fields [jar] |
| --- | --- |
| `biome` | `biome_is` |
| `noise_threshold` | `noise`, `min_threshold`, `max_threshold` |
| `stone_depth` | `surface_type`, `offset`, `add_surface_depth`, `secondary_depth_range` |
| `water` | `offset`, `surface_depth_multiplier`, `add_stone_depth` |
| `y_above` | `anchor`, `surface_depth_multiplier`, `add_stone_depth` |
| `vertical_gradient` | `random_name`, `true_at_and_below`, `false_at_and_above` |
| `not` | `invert` |
| `steep`, `hole`, `temperature`, `above_preliminary_surface` | none |

- Noises named by the tree: `surface`, `surface_swamp`, `calcite`, `gravel`, `ice`, `packed_ice`, `powder_snow` [jar].
- Noise files that the tree does not name, so hard-coded behaviour must use them: `surface_secondary`, `clay_bands_offset`, `badlands_pillar`, `badlands_pillar_roof`, `badlands_surface`, `iceberg_pillar`, `iceberg_pillar_roof`, `iceberg_surface` [jar, use is inferred].
- The base blocks of the chunk and of its neighbour columns, per-block biome (with zoom), biome temperature, sea level, the `preliminary_surface_level` router entry, world seed.

### Behaviour

- A sequence stops at the first rule that places a block [doc].
- **Surface depth** is one integer per column: the `surface` noise times 2.75, plus 3, plus a per-column random value in [0, 1) times 0.25, rounded down [doc].
- **Secondary depth** comes from `surface_secondary`, in [-1, 1] per column. `stone_depth` maps it to 0..`secondary_depth_range` [doc].
- `stone_depth` `floor` counts from the surface above the block, `ceiling` from the cavity below it. Surface depth and the mapped secondary depth are added to `offset` when asked [doc].
- `water` passes when there is no water above the block. Otherwise it compares the block's position with the water surface, shifted by `offset` and the depth terms [doc].
- `y_above` is exclusive, with the anchor moved by the depth terms [doc].
- `vertical_gradient` always passes at or below the lower anchor, never at or above the upper one, and in between passes with probability (upper - y) / (upper - lower) [doc].
- `hole` is true where surface depth is 0 [doc]. `steep` reacts to steep slopes facing north or east [doc]. `temperature` is true where the biome is cold enough to snow at this block [doc].
- `above_preliminary_surface` keeps surface blocks out of noise caves [doc].

### Version note

Since 1.21.9 the preliminary surface comes directly from the `preliminary_surface_level` router entry, which in the overworld uses `find_top_surface` [doc, jar]. It replaced `initial_density_without_jaggedness`. The "Material rule" page still describes the old field, so do not follow it on this point. Rule types `ore_vein` and newer `steep` behaviour described for 26.x do not apply.

### Order of work [design]

1. Compile the tree once: resolve noises, anchors, biome sets to indices. Test it with hand-written trees.
2. Per column: surface depth, secondary depth, preliminary level, steepness.
3. Walk the column from the top down, keeping the floor depth and water height. Find the ceiling depth with a look-ahead to the next non-solid block. Only default blocks are replaced.
4. Simple conditions first (`biome`, `y_above`, `stone_depth`, `water`, `noise_threshold`, `not`, `hole`), then `vertical_gradient`, `temperature`, `steep`, `above_preliminary_surface`.
5. Last: `bandlands`, eroded badlands pillars, frozen ocean icebergs.

### Compare

1. One probe pack per condition with marker blocks, fixed plains biome, several seeds.
2. T0 on the real biome source, mismatches grouped by biome and by expected block.
3. Badlands, frozen ocean, swamp, mangrove swamp and windswept hills chosen explicitly by seed and position, because a square at the origin rarely holds them.
4. S3 for water-related rules.

### Unknown [probe]

- Seeding and name of the per-column random value in surface depth, and of `vertical_gradient` (how `random_name` seeds a positional random). First guess to test: the same MD5 and positional scheme as noise seeding.
- Whether `noise_threshold` bounds are inclusive, and at which Y the noise is sampled.
- Exact `stone_depth` and `water` off-by-one rules, and how water height restarts below a cave or an overhang.
- `steep`: height difference, which heightmap, and what happens at chunk borders.
- `temperature`: threshold, height adjustment and its noise.
- Preliminary surface: where the 2D function is sampled, whether it is interpolated between samples, and the margin below it.
- `bandlands`: the whole band table and its offset. Read it column by column from the region files of one badlands area per seed.
- Badlands pillars and icebergs: the complete shape. Expect fitting work; approximate at first.
- Whether the surface rule also applies to stone placed as an aquifer barrier.

## 2. Aquifers and ore veins (M4)

### Inputs

- Settings flags `aquifers_enabled`, `ore_veins_enabled`, `sea_level`, `default_block`, `default_fluid` [jar].
- Router entries `barrier`, `fluid_level_floodedness`, `fluid_level_spread`, `lava` (each a plain `noise` with `xz_scale` and `y_scale`), `erosion`, `depth`, `preliminary_surface_level`, `vein_toggle`, `vein_ridged`, `vein_gap` [jar].
- `vein_toggle` and `vein_ridged` are built on `ore_veininess`, `ore_vein_a`, `ore_vein_b` with Y range choices and interpolation; `vein_gap` is the `ore_gap` noise without interpolation [jar]. The M1 evaluator already covers these.
- World seed, final density at the block.

### Aquifer behaviour

The plan lists cell sizes and thresholds. In addition:

- Each block ends in one of three states: empty (air), flooded as if there were no aquifers, or a local fluid level [doc].
- Above the preliminary surface the flooded state applies. In low-erosion, deep areas (the deep dark) it is empty. Elsewhere floodedness noise picks: below 0.4 empty, above 0.8 flooded, between them local level [doc].
- Near places where the preliminary surface is under sea level, both thresholds fall linearly over the top 64 blocks, to -0.8 and -0.3 at the surface [doc].
- Fluid type is water above Y -10; lower, a third noise can choose lava, threshold 0.3 [doc].
- Barrier blocks separate different liquids, and liquid from air. The fourth noise varies them, so fluid sometimes spills over [doc].

### Ore vein behaviour

- Positive toggle means a copper attempt, otherwise iron. Copper only in Y 0..50, iron only in -60..-8 [doc].
- The absolute toggle must reach 0.4 when 20 or more blocks inside the range, rising linearly to 0.6 at its limits [doc].
- Non-negative ridged: not part of the vein. Negative: about 30 % of blocks are changed [doc].
- Gap at or below -0.3: filler. Otherwise ore with a chance that maps toggle strength 0.4..0.6 to 10..30 %, clamped; about 2 % of ore is a raw metal block [doc].
- Copper: copper ore, raw copper block, granite. Iron: deepslate iron ore, raw iron block, tuff [doc]. These are not in any data file.

### Order of work [design]

1. Ore veins first. They are per block, need no neighbours, and give a fast test of positional randomness.
2. Global fluid rule (no aquifer).
3. Aquifer cell status: floodedness, level, type, cached per cell.
4. Block assignment from nearby cells.
5. Barriers.
6. Positions that need a fluid tick after generation, so lakes settle the same way. Keep them as data; flowing is the server's job.

### Compare

1. V0. First compare only "vein block or not", then filler against ore, then raw blocks. A ridged and gap override (constants) turns every block of a large box into a vein, which gives many samples of the random draws.
2. S1 with probes, in this order: constant floodedness far above and far below the thresholds; constant spread; constant lava; constant barrier; a flat preliminary surface at several heights; final density constant negative, so the whole world is fluid logic.
3. S1 unmodified, mismatches split into air/fluid, fluid type, barrier. Also compare after the server has ticked, and record which blocks changed.
4. S2 for both together.

### Unknown [probe]

- How a block chooses its cell: cell centres, their random offsets and seeding, how many cells are compared, how ties break.
- Local level formula from the spread noise: base height, range, rounding, sample position.
- Which preliminary surface samples a cell looks at, and the order of the dry, sea and noise decisions.
- Barrier formula: how distance to the two cells, their levels and the barrier noise combine with density.
- Exact deep dark limits. Pages give about -0.22 erosion and 0.9 depth.
- Lava floor: pages say below -54 in one place and below -55 in another.
- Vein random source: its seed name, the order of the draws, and whether a skipped block still consumes a draw.
- Whether ridged equal to 0 counts as inside (two pages disagree).
- Whether an aquifer barrier or a fluid can be replaced by a vein block.

## 3. Carvers (M5)

### Inputs

- `configured_carver` entries: `cave`, `cave_extra_underground`, `canyon` (overworld), `nether_cave` [jar].
- Common config fields: `probability`, `y` (a height provider), `yScale`, `lava_level`, `replaceable` (the overworld uses the `overworld_carver_replaceables` block tag), `debug_settings` [jar].
- Cave fields: `horizontal_radius_multiplier`, `vertical_radius_multiplier`, `floor_level` [jar].
- Canyon fields: `vertical_rotation`, `shape` with `distance_factor`, `thickness`, `width_smoothness`, `horizontal_radius_factor`, `vertical_radius_default_factor`, `vertical_radius_center_factor` [jar].
- Number providers in use: `uniform`, `trapezoid`; height anchors `absolute`, `above_bottom`, `below_top` [jar].
- Each biome's `carvers` list. Overworld biomes that carve list `cave`, `cave_extra_underground`, `canyon` in that order [jar]; the index may matter for seeding.
- World seed, chunk position, the chunk after the surface step, the aquifer.

### Behaviour

- For each carver, a chunk decides with `probability` whether a cave or canyon starts in it; the path then runs through this and other chunks [doc].
- Caves: a path that may start at a round room, with up to a few trunks and branches, thickness varying along the path, usually a flattened floor. About one start in four has a room [doc].
- Canyons: one long, narrow, tall cut; `width_smoothness` controls how smooth the walls are along Y [doc].
- Carved space below `lava_level` is lava; elsewhere the aquifer decides between air and fluid. `nether_cave` ignores aquifers and fills its lowest 32 layers with lava [doc].
- Only blocks in `replaceable` are removed [doc].

The wiki gives rough size and length ranges. Use them only as sanity checks.

### Order of work [design]

1. Seeding per source chunk and carver.
2. Source chunk search: for a target chunk, run every start in a square of chunks around it and carve only inside the target. This is deterministic and needs no neighbour state.
3. Path walk, then ellipsoid carving with a per-chunk mask so a block is carved once.
4. Height and number providers, replaceable tag, lava level, aquifer fill.
5. Canyon after cave.

### Compare

- `debug_settings` is the main tool [jar, doc]: with `debug_mode` on, carved air, water, lava and barriers become chosen marker blocks. This separates carver holes from noise caves exactly [probe: confirm in 1.21.11].
- C0.x with `probability` raised to 1 or lowered to a tiny value, one carver only, on flat solid terrain (constant density). One isolated start shows one path.
- Sweep one config field at a time, using constant providers, and measure how the marker set changes.
- Compare the set of carved positions first (share of marker blocks matched in both directions), contents second.
- Then S4.

### Unknown [probe]

Public pages give no path algorithm. This stage starts as approximate, as the plan says.

- Seeding. First guess to test: the chunk seed scheme in cubiomes `chunkGenerateRnd` (`finders.h`), with the carver's list index added to the world seed. cubiomes documents it for older versions only.
- How far the source chunk search reaches.
- Order and number of random draws for starts, rooms, branches and per-step jitter. This is the main risk: one wrong draw moves everything after it.
- Which biome's carver list applies to a source chunk.
- Step length, turning, branching rule, radius along the path, floor cut rule.
- What happens when a segment meets water, and how surface blocks under a removed top block change.

How to attack it: fix every provider to a constant, find the start position of one isolated path for many seeds, and fit the first draws (start X, Y, Z) before anything about the shape.

## Warnings for whoever implements this

- The wikitext of the "Cave" page contains hidden comments with what looks like decompiled game code. They were seen while this file was written and nothing from them is used here. Read rendered pages only, never the wiki source or edit view.
- A detailed "Aquifer" page now exists (at the cutoff the title redirected to "Cave"). It describes a newer version and its level of detail suggests it may come from game code. The plan's revision rule excludes it, and nothing from it is used here. Owner decision before anyone uses it.

## Sources

Minecraft Wiki (CC BY-NC-SA 3.0; facts only, own words). Latest revision before 26.1 (released 2026-03-24):

| Page | Revision |
| --- | --- |
| Material rule | 3066946 |
| Noise router | 3347200 |
| Noise settings | 3315421 |
| Density function | 3378123 |
| World generation | 3479462 |
| Ore vein | 3492254 |
| Cave | 3488561 |
| Canyon | 3455328 |
| Carver definition | 2995570 |
| Java Edition 1.21.9 | 3477156 |
| Java Edition 1.21.11 | 3463074 |

- cubiomes `finders.h`, MIT, commit `e61f905`.
- Field and entry names from the 1.21.11 client jar. No file contents or values copied.
- Our own `tools/worldgen-oracle/oracle.py` on branch `feat/vanilla-worldgen-m0`.

The 1.21.11 and 1.21.9 changelogs were searched by keyword for worldgen terms. The one format change found that touches these stages is the preliminary surface field (1.21.9). This search does not prove there is no other change.
