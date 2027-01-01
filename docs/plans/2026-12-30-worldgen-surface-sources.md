# 1.21.11 surface rules: sources and state

Code: `crates/mako-integrated-server/src/v774/worldgen/surface.rs` (rules) and `badlands.rs` (bands and pillars), entry point `Surface::apply`. No Mojang code was read and no game data is committed. Nothing in the game calls it yet, and vanilla world generation stays off by default.

## Sources

| Fact | Source |
| --- | --- |
| Rule and condition types, form of the surface depth, vertical gradient probability, meaning of each condition | Minecraft Wiki "Material rule" (CC BY-NC-SA 3.0, facts only) |
| Temperature falls by 0.00125 per block above Y 80, snow below 0.15 | Minecraft Wiki "Biome" |
| Router entry `preliminary_surface_level` | Minecraft Wiki "Noise router" |
| Rule tree and field names, noise and biome values | Player's own jar, read at run time |
| Block position hash | `crates/mako-render/src/mesher.rs` |
| Positional random seeding | Same scheme as the named noises (`worldgen/rng.rs`), confirmed by bedrock and deepslate in the oracle |
| Everything below | Measured, see the probes |

## Probes

One data pack per question (`tools/worldgen-oracle/surface_probes.py`): one biome, flat or vanilla terrain, and a surface rule with one condition that places white wool. The real server makes the chunks; the region files show the answer. `tests/worldgen_surface_1211.rs` runs our code with the same packs and allows no wrong block. Run 53168133634 in `0x90sh/makoclient` unless noted.

| Probe | Result |
| --- | --- |
| `SP_FLOOR`, `SP_WATER_DEPTH` | The stone depth from above is a count that only air restarts. Water and lava leave it as it is. This was the wrong dirt, gravel and sand: our count restarted under cave water (27007, 74251 and 5505 wrong blocks in three worlds, 0 now) |
| `SP_CEILING` | The stone depth from below restarts at every block that is not stone |
| `SP_WATER` | The water height is one above the highest fluid block since the last air |
| `SP_DEPTH` | Surface depth is the noise `surface` times 2.75, plus 3, plus the column's random times 0.25, rounded down |
| `SP_HOLE`, `SP_HOLE_STRONG` | `hole` is a surface depth of 0 or less (run 53176667309) |
| `SP_SECONDARY` | `secondary_depth_range` is multiplied by half of (noise `surface_secondary` + 1) and rounded down |
| `SP_LEVEL_100`, `_FRACTION`, `_NEGATIVE` | `above_preliminary_surface` starts at the level, rounded down, minus 8, plus the surface depth |
| `SP_LEVEL_WAVES` | The level is taken at every 16th block, rounded down there, and straight between. Cells of 1, 2, 4, 8 and 32 do not fit, nor do corners that are not rounded |
| `SP_LEVEL_VANILLA` | The vanilla level: 0 of 327680 columns wrong in 5 worlds, so it was not the cause |
| `SP_TOP_*` | `find_top_surface` steps down on multiples of `cell_height` counted from Y 0 |
| `SP_STEEP` | South at least 4 higher than north, or west at least 4 higher than east. Height is the highest block that is not air; the neighbours stay inside the chunk. The only one of 196 rules without a wrong column |
| `SP_BANDS_PLAIN` | With the offset noise off, every column is the same and repeats every 192 blocks. Entry 0, at Y 0, is white in all 32 seeds |
| `SP_BANDS`, `SP_BANDS_SLOPE` | The table moves by four times the noise `clay_bands_offset`, rounded (shifts from -34 to 34) |
| `SP_PILLARS_*` | See below |

## Terracotta band table

The tables of 32 seeds were saved first (`worldgen/testdata/band_tables.txt`). Each step was then searched over all of them, and at each step exactly one rule had no wrong block:

1. Orange: 159 random sources (the world's random, and randoms named after every part of a noise file name) with steps of 0 to 3 plus up to 7. Only `minecraft:clay_bands` with steps of 2 to 6 fits; the loop ends at entry 191.
2. Yellow, brown, red, in this order: number of bands 0 to 12 plus up to 16, length 0 to 3 plus up to 6, length or start drawn first. Found: 6 to 15 bands; 1 to 3, 2 to 4 and 1 to 3 high; length first; cut off at the end of the table.
3. White with light gray: 1152 orders, bits and edge rules. Found: 9 to 15 whites, 4 to 19 apart, one bit for light gray below, one for above, then the step.

The rule then predicted the tables of 10 seeds that were not part of the search, all without a wrong block (run 53170672542).

## Pillars of eroded badlands

- The top is an absolute height; the ground does not change it. Ground under water gets no pillar.
- Blocks are added only above the highest ground. Gaps, caves and water below it do not matter (`SP_PILLARS_GAPS`, `SP_PILLARS_WET`, run 53170672542).
- Without the noise `badlands_surface` or `badlands_pillar` there is no pillar; without `badlands_pillar_roof` none is higher than 88.
- Height above 64 is the smallest of A times the surface noise squared, B times the pillar noise squared (read at 0.2 of the position, only where positive), and 24 plus the roof noise (read at 0.75, without its sign) times C, rounded up. The blocks allow only A from 170.15611 to 170.15679, B from 562.4944 to 562.5024 and C from 74.9961 to 75.0058. The code has 2.5 * 8.25^2, 2.5 * 15^2 and 75.

## Known before measuring

The AI that did this work wrote down before the first probe what it seemed to remember: the corners 16 apart with the margin of 8, the steep difference of 4 (both were in the branch already), a band table of about 192 entries from a random named `clay_bands` with orange first and white with light gray last, a rounded band offset, and the three noises of the pillars with a square and a cap. Each of these was then left open in the search or read from the measured tables, and the searches included values around it.

## Biomes at chunk borders

A block near a chunk border can take its biome from a cell of the next chunk. Where two biomes are exactly as close, the order of the lookups decides (see `BiomeSource::fill_chunk`), so such a cell is taken from the next chunk's own biomes. A lookup of the single cell gave wrong blocks along some borders.

## Result

Stage T0, 27 areas: three seeds, each near the origin, far away, amplified, and around the nearest badlands, eroded badlands, frozen ocean, swamp, mangrove swamp and windswept hills (run 53176667309). Of 103,192,891 blocks that are not air, 1,281,793 were wrong before this work and 36,714 are now:

| Wrong blocks | Cause |
| --- | --- |
| 36,081 | Icebergs of frozen oceans, not built yet. 23 of these are single blocks of `ice` on open water, which froze while the server ran |
| 632 | Exact biome ties, where the order of the game's own list decides (see the plan, "State") |
| 1 | Changed in the running server: a second run of the real server has the same block as we do |

The real server does not repeat itself exactly either: two runs of one area with a frozen ocean (seed 7489375462958107353, chunk 12000 -9000, run 53180707356) differ in 54 blocks.

21 of the 27 areas have no wrong block. All 32 probes have none in 104 worlds.

## Not matching yet

- Icebergs of frozen oceans.
- The noise in the biome temperature is left out. No area showed a difference that it explains.
