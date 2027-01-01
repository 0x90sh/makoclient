# Aquifers of 1.21.11, measured from scratch: log

Order of entries is the order of the work. Times are local time of the PC. Every table is a file in
`sources-aquifers/` and, as a copy, in the branch `measure/aquifers` under `tools/worldgen-oracle/measured/aquifers/`.

## 2027-01-01 19:37 Start, read so far

BRIEF-MEASURE.md, MAKO-GUIDELINES.md, CONTRIBUTING.md, sections "Never" and "Tools" of the wave brief,
`tools/worldgen-oracle/oracle.py`, `.github/workflows/worldgen-oracle.yml`. From the code only file names.
Not opened: position.rs, carve.rs, terrain.rs, docs/plans, other branches, pull requests, issues, recordings.

## 2027-01-01 19:37 FROM MEMORY, NOT USED

Said openly, because it limits what this work can prove: the AI that does this work has ideas about this subject
from its training, before any probe. They are written here before the first run. None of them is a source, none
is tried first, and every search below is laid out so that it does not need them.
A rule that ends up equal to one of these is kept only if a full search leaves it as the only one.

- Position to number: something like (x * 3129871) xor (z * 116129781) xor y, then l*l*42317861 + l*11, then shifted right by 16.
- A named generator: world seed mixed with two odd 64-bit constants, a hash (MD5) of a name such as "minecraft:aquifer", then xor with the position number.
- Centres: one per box of 16 x 12 x 16 blocks, moved by integer draws below 10, 9, 10.
- A block looks at 12 or so boxes around it and keeps the three (newer versions: four) nearest centres.
- Strength between two centres: 1 - (difference of squared distances) / 25.
- Barrier: a pressure from half the level difference and the height over the middle, with different slopes above and below (1.5, 2.5, 3, 10), plus the barrier entry, times 2; not used when outside -2..2. Water against lava gives a fixed 2.
- Floodedness is compared with about 0.8 and 0.4 near the surface and about -0.3 and -0.8 deep down, changing linearly with depth over 64 blocks.
- Local level: boxes of 16 x 40 x 16, middle + 20, spread times 10, in steps of 3, not above the preliminary surface.
- Lava: read per box of 64 x 40 x 64, absolute value over 0.3, only for levels at or under -10. Everything under -54 is lava.
- Surface: 13 columns around the centre, chunk steps; 8 blocks; sea level when the surface is near.
- Deep dark: erosion under -0.225 and depth over 0.9 makes a centre empty.
- A fluid tick is scheduled at blocks where levels differ.
