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

## 2027-01-01 19:41 Tool, and what the first run asks (written before the run)

Tool: `tools/worldgen-oracle/aquifers/probe.py` (worlds in `probes.py`, workflow `aquifer-probe.yml`). One server holds
many dimensions; each has the jar's noise settings with every router entry set to 0 except those the probe names.
The fluid of the settings (`default_fluid`) is a marker that cannot flow (glass) except in the water probes.
Sources read from main for it: `rng.rs` (Xoroshiro128++, world seed to generator, generator per name) and
`noise.rs` (normal noise), both under `crates/mako-integrated-server/src/v774/worldgen/`.

**R0, which blocks differ between two runs?** World w2 repeats nine dimensions of w1. Answers: none; or only flowing
fluid (then the marker has none); or also centres or barriers (then something depends on threads).

**A0, how to read chunks before fluids move?** The same dimensions with water and with glass, frozen with
`/tick freeze` (w1), and not frozen with 20 s of waiting (w3). Answers: water and glass agree in frozen worlds; or only
in chunks that are not full yet; or never. If glass gives exactly the water sources, every later probe uses glass.

**R1, the number made from a block position.** A surface rule marks each block of solid stone with its draw in steps
of 1/256 (a tree of `vertical_gradient` conditions with the same `random_name`). Two kinds of generator: the settings
with `legacy_random_source` true and false. Twelve names each, 32 chunks, y -64..191.
Search plan:
1. At the block (0, 0, 0), all chains "world seed -> generator -> number k (long or int) -> joined by xor or plus with
   the name's hash -> number k -> ... -> number k as a float", k = 0..3 in each place, name with and without "mako:",
   Java's Random for legacy, the named generator of main for the other. 12 samples of 8 bits; a chance hit is 2^-96.
   It supposes that the position (0, 0, 0) adds nothing. If no chain fits, take a constant as unknown as well.
2. With the chain known, the number h(x, y, z) is solved for each block alone, as 48 unknown bits from 12 x 8 known
   ones. That is a table of numbers without any formula. It is saved and committed.
3. Only then rules for h: for each axis alone, differences of first to third order, straight lines, squares, cubes,
   each also with the low 0 to 32 bits cut off and with 32 or 64 bit wrap; then how the axes join (plus, xor, or).

**A1 to A4, a first coarse look**, density -1000 (far from any barrier), barrier entry 0, height -2032..2031:
- `c_flood_*`, `c_lava_*`, `c_spread_*`: one entry is a strong noise, so centres differ at random. Sixteen colourings give
  each region its own code. Answers: regions like cells around points (then the points can be found), or boxes, or smooth.
- `flood_*`: floodedness constant at 26 values from -1.25 to 1.25, preliminary surface 2000, 0 and -2000.
- `spread_*`: spread at 26 values, floodedness 0 and 0.5. `lava_*`: lava at 26 values.
The result is a table: which block at which height for which value.

## 2027-01-01 20:55 Runs

53182231582 cancelled (an empty server would have paused), 53183492363 failed (no numpy), 53185743101 has all worlds in
one job and is slow; the same worlds are started again as four jobs, without any change to a probe.

## 2027-01-01 21:04 R1, step 1: the chain at (0, 0, 0) (run 53185743101, world w1, ten names before the run ended)

Draws of the block (0, 0, 0) in steps of 1/256 for the names mako:r0 .. mako:r9:
107 76 97 74 26 214 169 174 55 184.
Search: start = the seed or its long/int number 0..3; name's Java hash with or without "mako:"; joined by xor, plus, only
the hash, or nothing; zero, one or two more generators (long or int, number 0..3); float number 0..3; also 1 - draw.
**One chain fits all ten:** first long of Random(world seed), xor hash of "mako:r<i>"; first long of Random(that); the
position (0, 0, 0) changes nothing; first float of Random(that). The gradient is true when the draw is the smaller one.
Next: the table of h (48 bits) for 400 blocks, solved without a formula, supposing it is joined by xor. If it is joined
by plus, no h will solve ten draws (chance 2^-32), so this also decides xor or plus.

## 2027-01-01 21:14 R1, step 2: the table of h (`r1_h48.csv`), before any rule

405 blocks, every one solved (so xor joins h to the seed). The last three or four bits of h are not fixed by ten draws;
the column holds all numbers that fit. No rule has been tried yet.

Plan for step 3, as written before the first run, in this order: (a) the spread of the first to fourth differences along
each axis, which gives the degree of a polynomial without its numbers; (b) the numbers of that polynomial from
differences over longer and longer distances, with the cut of 0 to 32 low bits as a result and not as an input;
(c) where the axis leaves the polynomial (32 bit wrap); (d) plus, xor and or as the join of the axes.

## 2027-01-01 21:16 R1, step 3: the rule (scripts hrule1 to hrule4 in `search/`)

(a) Along x, y and z the second difference of h is constant up to the uncertainty of the table (spread 23 to 53), the
    first is not: a square in every axis. (b) z: over distances up to 2^23 the square coefficient becomes a whole number
    only with 16 (or more) low bits cut, -1361170246294304387 / 2^16; with cut 16 one line coefficient fits (1277427591), with
    17 and 18 none. y: 88 pairs (A, B) explain all 96 blocks. Of these, one pair makes z the same square of a
    multiplied coordinate: A = 42317861, B = 11, z times 116129781. (c) x: of all whole numbers up to 2^26 in size only
    3129871 explains |x| < 32; beyond |x| = 686 only a signed 32 bit wrap of that product explains all 95 blocks (none: 58,
    unsigned: 63). z has no 32 bit wrap. (d) Joins: of plus, xor, or in every order only xor explains 405 of 405.
**Rule:** l = int32(3129871 x) xor 116129781 z xor y (64 bit); h = (42317861 l^2 + 11 l) >> 16.
Check on every recorded block of the ten legacy worlds: 399,769,600 draws, **0 wrong**.
This is equal to the entry under "from memory"; it was found here without using it, from the table in `r1_h48.csv`.
Note: that table lists at most eight fitting numbers for a block; the scripts therefore test against the draws.
Still open: bits 48 to 63 of h, and how the other generator (Xoroshiro) takes it: world r1_modern.

## 2027-01-01 21:31 R0 and A0, results (run 53191187000, job a0; vanilla entries, density -0.1 and -0.5, 64 chunks each)

Only full chunks are saved: a forced square gives itself and two rings around it.
- R0: glass and water, frozen, two servers: **0 of 6,291,456 blocks differ** in all four worlds; also 0 for c_flood_0.
- Glass, frozen against running for 20 s: **0 differ**. So with the marker as fluid nothing has to be frozen.
- Water, frozen against running: 6,240 and 12,858 differ (flowing water, obsidian), nearly all in the forced square and
  the ring next to it, 5 and 12 in the outer ring (saved as full, never ticked).
- Water against glass, both frozen: 69 and 173 differ: flowing water and sources made by it. Even a frozen server lets
  water run once when a chunk is loaded.
**Every later probe uses glass.** Blocks left out of later counts: none. No flowing lava was seen with glass.
Also seen: under -54 every block is lava, for every setting so far (also with min_y -2032), so deep worlds only cost time.
The server does not free chunks when frozen (job flood ran out of memory after 50 dimensions): later jobs restart it.

## 2027-01-01 21:38 A1, the regions and their points (run 53191187000, job a0, world w1, y 1290..1385, 128 x 128 blocks)

Sixteen worlds with a strong noise as floodedness colour each region at random: 777 different codes, 718 regions of at
least 60 blocks. Supposed for the fit: a block belongs to the nearest of some points (plain distance); nothing about where
the points are. Each point starts in the middle of its region and is pushed by the wrong blocks until none is left.
- The fit ends with 19 or fewer of 1,571,355 blocks wrong, and the points of the 374 regions that lie whole in the box come out
  0.01 to 0.02 from whole numbers, without having been asked to. Rounded: 3 of 1,146,045 blocks wrong (next to
  regions cut by the edge, whose points are not exact). So the distance is plain, and points are whole blocks.
- Table: `centres_w1_y1290.csv`. Remainders of x, y and z for every period from 4 to 64: the periods with the most empty
  remainders are 16, 12 and 16 (and multiples): x only 0..9, y only 0..8, z only 0..9, every one of these about equally often,
  one point for each box. So: **one centre in each box of 16 x 12 x 16, at 0..9, 0..8, 0..9 from its low corner.**

Plan for the search of the draws (written before it): the generator of a name on main, then 0 to 2 times "two longs as a new
seed", then the position number of the box: its index (X, Y, Z), its low corner in blocks, each also one box lower or
higher. Draw numbers 0..5 for each of x, y and z, as a whole number below n (n = 2..64), float times n, double times n.
Names: every key and word of the noise settings file (barrier, continents, depth, erosion, final_density, fluid_level_..., lava,
preliminary_surface_level, ridges, temperature, vegetation, vein_..., aquifers_enabled, default_block, default_fluid,
ore_veins_enabled, sea_level, surface_rule, spawn_target, noise, noise_router), whole and in parts, with and without a
last "s", with "minecraft:" or nothing in front. First the second generator's way to take the position (world r1_modern).

## 2027-01-01 21:40 R1, step 4: the second generator, and a seed never used (run 53193754635, job r1m)

- At (0, 0, 0) twelve names, chains of 0 to 3 steps (two longs as new seed, or one long through the seed mixing): one fits:
  the generator of the name on main, its first two longs (lo, hi); first float of Xoroshiro(lo, hi).
- Joins tried: lo xor h, hi xor h, both, lo plus h, hi plus h; top bits of h by sign, by zero, or cut to 32 bits. Only
  **lo xor h with the sign kept (arithmetic shift)** has 0 of 6,160,384 draws wrong, for all twelve names.
- Seed -987654321012345 and names never used before: 0 wrong of 2 x 3,276,800 (second generator) and 2 x 3,276,800 (Java's).
**R1 is done:** h = (42317861 l^2 + 11 l) >> 16 (signed, 64 bit), l = int32(3129871 x) xor 116129781 z xor y;
second generator: Xoroshiro(lo xor h, hi). Java's: Random(h xor seed).

## 2027-01-01 21:40 A1, the draws of the centres

Search as planned (146 names, 0 to 2 forks, 54 places, draws 0 to 5, three uses, n 2 to 64), 374 centres, seed 20270101.
**One fit:** name "minecraft:aquifer" (a word of the settings key aquifers_enabled), one fork, position = index of the box
(floor of x/16, y/12, z/16); draw 0 below 10 is x, draw 1 below 9 is y, draw 2 below 10 is z, as whole numbers. 0 of 1,122 wrong.
Not seen yet: boxes below y 0 and other seeds (they follow with the next probes).

## 2027-01-01 21:45 A2, a first coarse table (run 53191187000, job flood, density -1000, barrier 0, sea level 63, min_y -2032)

`floodtab.txt`: state of every centre by its height and the floodedness, with the preliminary surface at 0.
E = no fluid seen, S = fluid up to sea level, L = a level of its own. With the surface at 2000 (deep): 0.35 and lower gives
E, 0.45 to 0.75 gives L at -20, 20, 60, 100, ... (every 40), 0.85 and higher gives S. With the surface at 0 the two borders move down
with the height of the centre, and from -4 up (0 and higher seen) all centres are S, whatever the value.
In each case every block under -54 is lava.

Questions for the next run (jobs read and steps), before it:
- **Where is an entry read, and where are the borders?** Floodedness, spread and lava each as one smooth noise of ours
  (rf, rs, rl). Supposed reading points: for x and z the centre, its box corner, or the centre divided by n (floor) for n
  in 1..128, used as it is or times n, with a shift of 0 or n/2; the same for y with its own n. A point fits only if the states
  then follow the value without one exception (the highest value of one state lies under the lowest of the next).
- **A3:** the level against the spread: constants (job steps, 26 values) and noise. Kinds of rule: straight line, rounded down
  to a step (1 to 16), with a limit.
- **A4:** lava: constants, 26 values, and noise. Kinds: value over or under a border, absolute value over a border, with a
  limit on the level or on the height.
- **A2 near the surface:** surface constant at 300, 200, 100 (cf). Kinds: borders constant, a straight line in the depth of
  the centre, a line with ends.
- **A8:** surface as a noise of x and z, with floodedness -10 (only the surface can make fluid) (ps).
- **A9:** erosion and depth as noises, and the other four climate entries together (cl), with floodedness 10.
- Sea level under the lava level and just over it (se).

## 2027-01-01 21:48 A2, where floodedness is read (run 53191187000, c_flood_0, 1, 2, 7; about 2,930 centres each, y 1300..1700)

Search over 638 x 638 reading points (see the plan; n 2 to 128). **One point has no exception in all four worlds: the centre
itself (x, y, z).** The next best (x, z right, y off by one) has 131 to 149 wrong centres. The border sea level / less lies
between 0.00055 and 0.00092 in units of 1000, so near 0.8 (fixed better in the next run).

## 2027-01-01 22:00 A2, A3, A4, A8, A9: tables (run 53197146344, jobs read and steps), before any fit

`states_run53197146344.npz`: for every dimension one row for each centre: x, y, z, highest fluid block, lowest air block, number of
marker, lava and air blocks nearest to it. `spreadtab.txt`: the levels seen for each constant spread; `lavatab.txt` the fluids.
Seen without a fit: for spread 0.05 to 0.25 the levels are 20 + 40 k, and from 0.35, 0.65, 0.95, 1.25 (and below 0 from -0.05, -0.35,
-0.65, -0.95, -1.25) they are 3 higher (lower) each time. Lava at -0.35 and lower and at 0.35 and higher, for centres with the
level -20, not with 20 and higher.
Three or four centres in each world are "not flat": a few blocks nearest to them show another centre's level. To look at:
perhaps the server does not look at all boxes around a block.

## 2027-01-01 22:05 A10 first part: which boxes a block looks at (run 53191187000, sixteen colourings, y 1290..1989, 11,468,800 blocks)

With "nearest of all centres", 65 blocks show another centre than the nearest. Their places in the box: x (or z) 4 with the
nearest one box to the right, 5 with the nearest one box to the left, never others. Every window floor((p + s) / size) + lo..hi
for s -9..9 (x and z alike) and s -6..6 (y):
- x and z: **floor((x - 5) / 16) + 0 and + 1** has 0 of 11,273,812 blocks wrong; the next has 30.
- y: with three boxes, floor((y + 1) / 12) + (-1, 0, 1) and floor((y + 2) / 12) + (-1, 0, 1) have 0 wrong, the others 18 or more.
  Two are left; they differ only where y mod 12 is 10. To be separated with a probe at chosen places.
With this window the centres that were "not flat" before are all flat (0 left in all 26 spread worlds).
125,210 blocks (1.1 %) have two nearest centres at the same distance; they are left out of all counts until A10.

## 2027-01-01 22:07 A3, the fit of the level (run 53197146344)

Blocks of flowing lava (one block sideways, seen only in two centres of rl2) count as air from here on.
- Reading point: all 638 rules for x and z with all 638 for y on three worlds: x and z index floor(x / 16), floor(z / 16) (used
  as they are, not times 16); y index floor(y / n) with n 39 to 41, and over five worlds together only **n = 40** has no overlap
  between two neighbouring levels (41: 0.12, 39: 0.17).
- Level: 40 floor(cy / 40) + 20 + step, step -12 to 12 by 3; the borders lie between (largest below, smallest above):
  -0.60058 / -0.59994, -0.30005 / -0.29984, -0.00006 / 0.00020, 0.2999896 / 0.3000024, 0.599965 / 0.600002, 0.89984 / 0.90007, 1.19976 / 1.20043.
**Rule: level = 40 floor(cy / 40) + 20 + 3 floor(spread / 0.3)**, spread read at (floor(cx/16), floor(cy/40), floor(cz/16)). 0 of 19,626 centres
wrong. (spread / 0.3 or spread x 10 / 3: not told apart, they differ only by rounding.) Seen at levels from -51 to 383.
Not known yet: larger spreads, and whether the surface limits the level.

## A4, first fit

Of the centres at -40 to -1 (1,142 in two worlds), lava against the absolute value of the entry: index floor(x / n) for n 58 to 64 fits
without exception, y cannot be told (36 or more). Glass up to 0.29662, lava from 0.30465. The level limit lies between -17
(lava) and 11 (none). Next probe: min_y -192, spread with a large factor (so that every level occurs at many heights), more places.

## 2027-01-01 22:08 A2, the borders of floodedness (run 53197146344)

Deep (surface 2000): empty up to 0.39998, own level from 0.40047 to 0.79993, sea level from 0.80007: borders **0.4 and 0.8** (two worlds,
9,000 centres, no exception; a centre counts as "empty" only if a block of it lies under the level it would have).
Surface 300, sea level 2031 (cf1), by depth d = surface - cy: at d <= 0 always sea level, whatever the value; the next seen depth, 4, is not.
For d from 4 on both borders are straight lines and no others of the kinds tried (constant; line; line with ends) fit:
empty / own level: -0.650 + 0.01877 d (slope between 0.01855 and 0.01900); own level / sea level: -0.161 + 0.01708 d (0.01671 to 0.01729),
up to d about 56, where they meet 0.4 and 0.8. One line for the whole range has no solution.
Surface 100, sea level 63 (cf2), surface 200, sea level -20 (cf3): **no lines at all**, 0.4 and 0.8 at every depth. So the lines need the sea
level over (or near) the surface. In cf3 fourteen centres at cy >= 200 have the level 200 instead of 220: the surface limits the level.
To do: a probe along the two lines with a small noise, to fix their ends; depths 1 to 3; where the sea level switches the lines on.

## 2027-01-01 22:08 A8, which columns the surface is read for (run 53197146344, ps1 and ps2: floodedness -10, sea level 2031)

Each centre is at sea level or empty, never between. Probe of the map: for each offset (ox, oz) the smallest depth (surface there minus
cy) of an empty centre; a column that counts gives a clean bound, another one a low number. Kinds tried: the column as it is, or rounded
down to 2, 4, 8, 16 blocks with every shift; offsets -160 to 160.
- Exactly **13 columns** have a clean bound (4.06 to 4.83), all others are under -1.8: from (cx, cz), then rounded down to a multiple of 4:
  (0, 0), (-16, 0), (-32, 0), (-48, 0), (16, 0), and (-32, -16, 0, 16) each with z -16 and +16.
- **A centre is at sea level when the lowest of the 13 surfaces is less than 4 over it** (min P - cy < 4): at sea level up to 3.9956, empty
  from 4.0591; 0 of 21,367 centres wrong. Left out one at a time, each of the 13 gives 3 to 43 wrong centres, so all are needed.
  Whether P is rounded down first cannot be told here.
This is with the sea level far over the surface. To do: sea level near and under the surface; the order of the columns has no effect seen.

## 2027-01-01 22:10 A9 (run 53197146344, cl1 and cl2), sea level, and A10 (ties)

- cl1, floodedness 10 (all would be at sea level), erosion and depth as noises, read at the centre: 661 centres empty, 10,012 at sea level.
  The empty ones fill exactly one corner: erosion up to -0.22603 (sea level from -0.22340) **and** depth from 0.90005 (sea level up to
  0.89945). 0 exceptions. Candidates for the borders: -0.225 and 0.9. cl2: continents, ridges, temperature and vegetation from about -1.2 to 1.2: no effect on 10,685 centres.
- se1, se2: with sea level -10 everything under -54 is lava; with sea level -60 lava starts under -60. So lava is under the lower one of -54 and the sea level.
- **Ties:** of the 126,000 blocks with two or three nearest centres, 123,574 can tell which one is shown (1,096 with three). All 48 orders of
  boxes: one has 0 wrong: **compare x, then y, then z of the box; the highest one is shown** (loops upward in x, y, z, where an equal
  distance replaces). The next order has 5,017 wrong.

## 2027-01-01 22:10 Questions for the next run (job fine), before it

1. yw: places where floor((y+1)/12) and floor((y+2)/12) give different nearest centres (found by calculation).
2. lv1, lv2, lv3: sea level -1000 takes the global lava away, so levels and lava can be seen at every height: where lava is read in y, up to
   which level it goes, spread up to +-6; lava entry with centres at a sea level of -20.
3. ln1, ln2: floodedness along the two lines with a small noise (ends of the lines: kinds as before). ln3: surface 300 +- 8 (is P rounded
   down?), ln4: steep surface (is the depth taken from the own column, the lowest, the mean of the 13?). Kinds for depth: own column, the lowest, the
   highest, the mean, each rounded down or not.
4. sw1 to sw4: sea level 100 with the surface between 40 and 160, floodedness -10 and 0.35: where does the surface count, and what
   switches the lines on? Kinds: sea level against surface + c for own, lowest, any, all columns.
5. lm1: the limit of the level by the surface: lowest or own column, rounded down or not.
6. cm1: climate with a low surface: which one wins? cm2, fl1: borders with a small noise.

## 2027-01-01 22:15 Tables of job fine (run 53200299769): `states_run53200299769.npz`, same columns, before any fit. The seeds of job check are not looked at yet.

## 2027-01-01 22:16 Results of job fine, part 1 (run 53200299769)

- yw: of 54 blocks where the two y windows differ, 40 have a barrier in one world; the other 14 all show window
  **floor((y + 1) / 12) + (-1, 0, 1)**, none the other. The window is now fixed: 2 x 3 x 2 boxes.
- lv1, lv2, lv4: level rule of A3 again 0 wrong of 11,167 centres, at levels from -509 to 125, steps from -30 to +12 (spread -3 to 1.5): no limit on the
  spread seen. Lava entry 1: lava up to level -10, marker from level -7; -9 and -8 not seen (needs a probe).
  The reading point of lava stays open: as a noise over box numbers the entry changed too little (55 lava centres). lv3 (sea
  level -20) too: all 367 centres at level -20 are lava, and the entry was under -0.3 everywhere. So lava can also fill centres at sea level.
- Borders near the surface (ln1 to ln5; 1,870 to 2,436 centres for each way). Ways to take the depth: own column, lowest, highest, mean of the
  13, each rounded down or not. Only **the lowest of the 13, rounded down**, has a line without exceptions:
  empty / own level: -0.80 (between -0.80008 and -0.79945) at d = -8 and 0.40 (0.39990 to 0.40023) at d = 56;
  own level / sea level: -0.30 (-0.30011 to -0.29991) at d = -8 and 0.80 (0.79995 to 0.80005) at d = 56; d = floor(lowest P) - cy.
  That is a line over 64 blocks with its ends at d + 8 = 0 and 64; from 56 on the borders stay 0.4 and 0.8.
Kinds for the switch by the sea level (sw1 to sw5), before the fit: a column counts when P < cy + 4 (known) and P < sea - c or P <= sea - c, with c
from -40 to 40, for the own, any, all, or the lowest column; the same for the lines.

## 2027-01-01 22:17 Results of job fine, part 2: the switches near the surface (run 53200299769)

P = the 13 surfaces of A8, each rounded down; own = the column of the centre; sea = sea level.
- sw1, sw2 (sea level 100, surface 40..160 and 80..120, floodedness -10), 3,663 centres each. Searched: c from -20 to 30, and "one column does
  both", "some column near, lowest under", "some near, own under". **Sea level because of the surface: some column has P < cy + 4 and P + 8 < sea.**
  0 wrong; c = 7 has 5 and 41 wrong. ("Some near and the lowest under" is the same thing; "own under" is wrong.)
- sw3, sw4, sw5 (floodedness 0.35 and noise), 10,755 centres each; which column switches the lines on (own, any, all), c from -20 to 30,
  and depth from the lowest or the own column: only **own P + 8 < sea, depth from the lowest of the 13** has 0 wrong in all three
  (next: 13, 2 and 1 wrong). Else the borders are 0.4 and 0.8.
- lm1, lm2: **own level = the smaller one of the level of A3 and the lowest P** (rounded down; 0 of 10,981 wrong, 271 and 422 centres show the
  limit). Own column, highest, rounded to nearest or up: wrong.
- cm1: of 680 centres in the corner of A9, 419 are also at sea level because of the surface, and all 419 are wet: **the surface comes first**,
  the climate only decides for the others. cm2: borders erosion between -0.2250006 and -0.2249979, depth between 0.899998 and 0.900002:
  empty when erosion < -0.225 and depth > 0.9. fl1, fl2: 0.399998 to 0.400002, 0.7999975 to 0.8000007.
- What cannot be seen: whether values equal to a border belong to one side; centres so far over the surface that no fluid
  block is near them.
Next (job lava): reading point of lava with a noise that changes from box to box, on long rows of chunks; its limit at the levels -10, -9, -8
(through the surface and through the sea level); centres at sea level; the border with a small noise, both signs.

## 2027-01-01 22:26 A4, lava (run 53201060250, job lava; table `states_run53201060250.npz`)

- Reading point: 638 x 638 rules, 15,228 centres (4,880 lava) on two rows of 68 x 5 chunks, y -512..127: one has 0 wrong:
  **(floor(cx / 64), floor(cy / 40), floor(cz / 64))**, used as box numbers; the next has 58.
- Border: |entry| between 0.2999982 and 0.3000058 (positive side), 0.299958 and 0.300043 (negative side): **lava when |entry| > 0.3**.
- Limit: with the level set through the surface or through the sea level: lava at -10, -11, -20, marker at -9 and -8: **level <= -10**.
  It also holds for centres at sea level (sea level -20 with a noise: 0 of 702 wrong).
- The level rule of A3 with a fast noise: 0 of 18,751 wrong.

## 2027-01-01 22:26 The rules of A1 to A4, A8, A9 and A10, fixed before the seeds of job check are opened

1. One centre in each box of 16 x 12 x 16: generator "minecraft:aquifer", one fork, position number of (X, Y, Z); x + int below 10,
   y + int below 9, z + int below 10.
2. A block under min(-54, sea level) is lava. Otherwise it takes the state of the nearest centre among the boxes floor((x-5)/16) + 0..1,
   floor((y+1)/12) - 1..1, floor((z-5)/16) + 0..1; at equal distance the last one in the order x, y, z (all upward).
   It is fluid when y < level.
3. State of a centre (cx, cy, cz), first match counts. P_i = the preliminary surface, rounded down, at the 13 columns
   floor4(cx + a), floor4(cz + b) (A8); m = the lowest of them.
   a. some P_i < cy + 4 and P_i + 8 < sea: level = sea level.
   b. erosion < -0.225 and depth > 0.9 at the centre: empty.
   c. v = floodedness at the centre; borders (0.4, 0.8), or if P_0 + 8 < sea: with u = clamp((m - cy + 8) / 64, 0, 1): (-0.8 + 1.2 u, -0.3 + 1.1 u).
      v > second: level = sea level; v > first: level = min(m, 40 floor(cy/40) + 20 + 3 floor(spread / 0.3)); else empty.
4. Fluid: lava when level <= -10 and |lava entry| > 0.3, else the default fluid.
Check: script `model.py`; job check, three seeds never used, two sets of settings (sea level 63 and 150, every entry a noise), 256 chunks each.
Blocks of stone (barriers) are left out of it and counted.

## 2027-01-01 22:26 First look at job check (run 53200299769): the rules were NOT complete

Wrong blocks (of 29,360,128 each, no stone): 11,913, 10,416 (seed 424242424242), 1,790, 8,696 (-5), 4,229, 1,402 (777777777777777).
The ones listed first all belong to centres under -54 which rule 3 puts at sea level: the server shows air there. All fits
above had left out centres under -50 or -42, so this case was never looked at. These seeds are used up now; a new check needs others.
Supposed next: "sea level" for a centre means what the world has at the height of the centre: under min(-54, sea level) that is lava up
to there. To be tested on all worlds so far, for the border of the centre's height from -60 to -48.

## 2027-01-01 22:30 Corrections after the check, and the rules against every world so far

- "Sea level" for a centre is what the world has at the height of the centre: under min(-54, sea level) it is **lava up to -54** (also when the
  sea level is under -54: se2, sea level -60, 7,858 blocks), else the sea level. Border of the height tried from -6 to +6: only 0 has no wrong block.
- A centre under that border with a level of its own holds **lava** whatever the lava entry says (983 blocks of seed -5; centre at -55, level -48).
With both, the three check seeds have 0 wrong in all six worlds, and `regress.py` runs the rules over 45 earlier worlds: **0 wrong of
1,253,428,367 blocks**, except in ps3 (14,310 blocks, 8 centres). In these 8 the floodedness 0.1 is the border itself (d = 40):
the server does not count it as over the border, our way to write the line gives 0.0999...98. So it is a question of rounding.
Next (job exact): constants that are equal to the border in one way of writing and not in another, for the two lines (10 ways) and
for the spread (4 ways); values exactly on 0.4, 0.8, 0.3, -0.225 and 0.9, as double and as float. Job check2: three new seeds, three settings, not
looked at before the ways are fixed.

## 2027-01-01 22:44 Table of job exact (run 53202541854): `states_run53202541854.npz`, before the comparison with the ways of writing. Job check2 not opened.

## 2027-01-01 22:45 Values on a border (run 53202541854, `exact.py`)

- Lines: 42 values, each chosen where the ten ways to write the line give different last digits. All 42 were "not over". Ways without a wrong
  one: -0.8 + u (0.4 - -0.8) and -0.3 + u (0.8 - -0.3) with u = (d + 8) / 64, as double, compared with "value > border"; three other
  ways starting from the lower end are not told apart yet. Starting from the upper end, both ends weighted, and float: 7 to 21 wrong. Deep down it is the same formula with u = 1: the value
  0.4000000000000001 is still empty, as -0.8 + 1.2000000000000002 is 0.40000000000000013.
- Spread: 3 floor(x * 10 / 3) 0 wrong; x / 0.3 and x * (10 / 3) 2 wrong, 10 (x / 3) 5 wrong (six values that could be seen).
- Lava: 0.3 and -0.3 are not lava, the next double is. Floodedness 0.8 is not over, the next double is.
- Erosion: empty at -0.224999997, not at -0.22499999403953552, which is the float nearest to -0.225; depth: empty at 0.899999988, not
  at 0.8999999761581421, the float nearest to 0.9. So both are compared with the **float** constants: erosion < -0.225f, depth > 0.9f.
The model uses these now. Job exact2 separates the last ways. Now job check2 is opened (seeds 987654321987, -31337, 20260606; settings a and b, and c and d
around the lava level; 256 chunks each).

## 2027-01-01 22:47 Job check2 opened (run 53202541854)

Settings a and b (sea level 63 and 150, surface 80 +- 60 and 150 +- 80) on three seeds never used: **0 wrong of 6 x 29,360,128 blocks.**
Settings c and d (sea level -20 and -60, surface around -30 and -40, min_y -128): **wrong** (c: 805,489, 224,012, 403,469; d: 62,592, 53,713, 31,373 of 20,971,520).
So the rules miss something when the surface or the sea level is near the lava level. First a table of these centres, then a search.

Seen in the table (`low.py`, seed 987654321987, 432 and 53 wrong centres): with the sea level -60 all of them have a surface under -68 near
them and hold lava up to -54; with -20 they hold the marker although the lava entry is strong, or air over -54 where the lowest surface is under -62.
Supposed: rule 3a gives the centre what the world has at the height **P_i + 8** of the column that fires (lava up to -54 when P_i + 8 < min(-54, sea)),
without the lava entry. When columns of both kinds fire, one of them must come first. Search for that: orders of the 13 columns, taken from
the centres where both kinds fire, one column after the other (a column can be first only if no such centre speaks against it); also "the lowest", "the highest", "the nearest to the centre".

## 2027-01-01 22:52 The order of the 13 columns, and a centre far over the surface (setting c, three seeds, 3,172 centres; `order.py` to `order3.py`)

- One kind of column only: what the world has at P_i + 8, without the lava entry: 0 wrong of 6,625 centres (all settings).
- Both kinds (567 centres): "the lowest" 452 wrong, "the highest" 115 wrong, and no fixed order of the 13 fits alone. The table of the own
  column by its distance: it always decides while it lies up to 20 under the centre; from 21 on the centre has what the world has **at its
  own height**. With that case put first, every distance from 4 to 39 was tried: **only 20** has an order without a wrong centre, and the
  order follows step by step with one column possible each time:
  own; z -16: x -32, -16, 0, 16; z 0: x -48, -32, -16, 16; z +16: x -32, -16, 0, 16. (Only (-16, 0) and (16, 0) could be swapped.)
**Rule 3a, corrected:** go through the columns in this order. Own column: if cy - P_0 > 20, the centre has the world's state at cy. Any column: if
P_i < cy + 4 and P_i + 8 < sea, the centre has the world's state at P_i + 8. First one that fits. The world's state at a height y: y < min(-54, sea):
lava up to -54; else the default fluid up to the sea level. The lava entry is not asked.
Whether "cy - P_0 > 20" also counts when no column is under the sea level cannot be seen without barriers (no block of such a centre can be wet).
With it all twelve worlds of check2 and the three older seeds have 0 wrong. These seeds are used up now; the next check takes new ones.

## 2027-01-01 22:56 Job exact2 (run 53204339441) and all earlier worlds again

- Lines at d = 40: the value of -0.8 + u (0.4 - -0.8), 0.10000000000000009, is not over the border, the next double is; the same for -0.3 + u (0.8 - -0.3),
  0.5250000000000001. So both lines are fixed to the last digit, with "value > border". (The three other ways left give the same doubles at every depth.)
- Spread: 3 floor((x * 10) / 3) has 0 wrong of the nine values that can be seen; x / 0.3 and x * (10 / 3) two, 10 (x / 3) five.
- `regress.py` with the complete rules: see `regress.txt`.
Job check3 (run 53205183099; seeds 5577006791947779410, -8674665223082153551, 31; settings a to f, e with sea level -54 and surface -70 +- 60, f with sea level 230 and
surface 220 +- 120) is opened now; the rules are not changed any more before it.

## 2027-01-01 23:05 Check on unseen seeds (run 53205183099, `check3.txt`)

Seeds 5577006791947779410, -8674665223082153551, 31, six settings each, 256 chunks each: **0 wrong blocks in all 18 worlds** (453 million blocks, no stone).
Setting e proves nothing over y -54: it has no fluid there at all. Settings a, b, c, d and f do (marker and lava over -54 in most of them).
The order of (-16, 0) and (16, 0) is still not decided: no centre in six worlds of setting c can tell (`order4.py`). Job order: the same with
a surface that changes faster (octaves -4, -3, -2).

## 2027-01-01 23:19 The last open order (run 53206767399, job order, `order5.py`)

Surface -25 +- 70 with octaves -4, -3, -2, sea level -20, seed 20270101: the rules have 0 wrong of 3 x 21,233,664 blocks; three centres can tell (-16, 0) from
(16, 0), all three show **(-16, 0) first**. So the order of all 13 columns is known. Spec: `sources-aquifers/spec-centres.md`.

## 2027-01-01 23:19 FROM MEMORY, late entries and how far memory may have shaped the searches

Written after the fact; they should have been logged when they came up. During the work these also came to mind, before they were measured, and are
missing in the first list: the list of the 13 offsets itself (-3..1 and -1..1 in chunks); that a surface counts through the fluid at P + 8; that the
own column is compared with the centre's height minus 12 (the same as the "20" above); that the own level is not above the lowest surface.
What was done against it: the columns come from a map over every offset (-96..96 by 4, then -160..160 by 16), the numbers 4, 8 and 20 from
scans over every whole number in a range, the order from elimination. But **choosing which kind of rule to scan was sometimes quick, and memory can
have helped there**: the chain for the named generators, "the same square for x, y and z", the limit by the surface, the world's state at P + 8, the own column as a case
of its own, and testing the float constants. Nobody can prove the contrary, so whoever decides about the provenance should know it.
Nearly all results equal the entries of the first list. Different or more exact than remembered: constants -0.225 and 0.9 as float, the
order of the columns, the y window, ties, lava for centres under -54, and that the borders 0.4 / 0.8 are the lines at u = 1.

## 2027-01-01 23:27 Decisions after the first report

The provenance (see the late entries above) is accepted as it is and is told openly everywhere: much was known beforehand, a list went
into the log before the first probe, four things were logged late, memory may have helped to choose which kind of rule was scanned. From now on
an idea goes into the log when it comes up, before the next probe. Tables of the real server leave git: only their hashes stay there
(`tables.sha256`); the tables are in `sources-aquifers/tables/`. The old history with the tables is the local branch keep/aquifers-full.

## 2027-01-01 23:27 FROM MEMORY, NOT USED: barriers (written before the first barrier probe)

What comes to mind about the barriers, as completely as possible:
- The three nearest centres take part; a fourth is only for starting fluid ticks.
- Weight of a pair: 1 - (d2^2 - d1^2) / 25, nothing when it is 0 or less.
- Strength of a pair: nothing when the levels are equal; 2 when one is lava and the other water. Else with j = difference of the levels,
  mid = their mean, t = y + 0.5 - mid, r = j / 2 - |t|: over the middle r / 1.5 when r > 0, else r / 2.5; under the middle (3 + r) / 3 when over 0, else
  (3 + r) / 10. The barrier entry is added when the value lies in -2..2. All times 2.
- Order: density > 0 is stone at once; where the world itself has lava, lava at once, no barrier. Pair 1-2 first: density + weight * strength > 0 is stone.
  Then weight12 * weight13 * strength13, then weight12 * weight23 * strength23, each again added to the density and compared with 0.
- A water block with lava of the world right under it (y - 1) stays water without a barrier test.
- The level of an empty centre counts as a very low number.
None of this is tried first. The search tables below are made without it, and the kinds of rules are listed before each search.

## 2027-01-01 23:32 A5, first probe (job bar1), written before the run

**Question:** for each block, the density at which it turns to stone; "strength" = minus that density. And first of all: what does it depend on?
Barrier entry 0. Density constant at 40 values from -0.005 to -3000, each 1.41 times the one before; in all 40 worlds the same seed, centres
and states. So the strength of each block is known to within that factor, without a formula.
Scenes: se, sehigh (empty next to sea level 100 and 300), ll (levels of their own, spread random), ll0 (levels 20 + 40 k only, so equal levels side by
side), ls (own level next to sea level 100), lava (no sea; lava and marker side by side, y -256..127).
What is already known: some blocks are stone even at -1000, others not; so the strength is not limited to a small range.
Table: for every block that is stone in at least one world: position, the four nearest centres (distance squared, level, fluid) and the strength
interval. `bar1.npz`.
Then, before any formula, one variable at a time with the others held:
 (a) is a stone block at one density stone at every higher one (is there one border for each block)?
 (b) blocks where the third centre is far: does the strength change with the third at all? At which distance does the third begin to matter?
 (c) equal levels: is there ever stone? (d) lava next to marker at the same level? (e) blocks above both levels, between them, under both.
 (f) distance: with pair of levels and y held, strength against d1, d2: which single number u(d1, d2) orders it without exception? Kinds:
     D2 - D1, D2 / D1, and (D2 - D1) / D1, sqrt D2 - sqrt D1, sqrt D1 / sqrt D2, D1 alone, D2 alone, D1 + D2 (D = distance squared).
 (g) height: with u held: strength against y and the two levels; kinds as in the brief (steps, straight pieces, low polynomials, products).

## 2027-01-02 00:01 A5, table `bar1.npz` (run 53209988495), before any formula

(a) Yes: every block has one border. In six scenes of 40 worlds (31.5 million blocks each time) no stone came back at a lower density, and every block that
is not stone is what the rules of A4 say. At density -3000 nothing is stone. Blocks that are ever stone: se 354,853, sehigh 846,437, ll 669,054,
ll0 366,052, ls 354,904, lava 575,752. Columns: x, y, z, number of worlds with stone, four squared distances, four levels (-9999 empty), four fluids.

## 2027-01-02 00:02 A5, answers (b), (c), (f) from `bar1.npz` (scripts `bar_a.py`, `bar_f.py`)

- Equal level and fluid of the three nearest: never stone (0 of 686,950). Nearest two equal, a third different: often stone.
- A pair counts only while D2 - D1 is at most 24 (D = distance squared): at 24 there is stone, at 25 and more there is none when the third
  centre is far. With nearest two equal the third counts up to D3 - D1 = 48 = 2 x 24.
- (f): with the third centre further than 48 and equal height and levels (506,773 blocks in three scenes), nine numbers made of D1 and D2 were compared. Only
  **D2 - D1** orders the strength without exception, and blocks with the same D2 - D1 always have the same strength step. All others have 28,538 or more out of order.
- Different fluids, one is lava: stone is common also where the levels are equal or close.

**Next probe (job bar2), before it:** the density as a known noise instead of a constant: -S |noise|, S = 0.5, 2, 8, 32, 128, 800, five noises each.
Blocks with the same D2 - D1, height and levels are one group; each block of the group and each world gives one comparison, so the strength of a group
is enclosed much closer than with constants. Table `bar2.npz`: group (D2 - D1, y, L1, L2, fluids) with the largest |density| that
was stone and the smallest that was not. Questions: (g1) is the strength a product of a part from D2 - D1 and a part from height and levels? (g2) the
first part against D2 - D1, kinds: straight, square, root, with the end at 24, 24.5, 25, ...; (g3) the second part against the height for each pair of
levels: steps, straight pieces; does it depend on the levels only through their difference and mean? (g4) which of the two is the nearer one: any effect?

## 2027-01-02 00:21 Table `bar2.npz` (run 53213445661), before any formula

Six scenes, 30 worlds each: for 10.8 million blocks the largest |density| that was stone and the smallest that was not. No block contradicts itself, no stone
at blocks with D2 - D1 > 30 and D3 - D1 > 60.

## 2027-01-02 00:24 A5, the two parts of the strength (`bar_g.py`, `bar_g2.py`, `bar_h.py`)

- (g1) Groups of equal D2 - D1, height and levels: no contradiction in 631,933 groups. g(u) / g(1) enclosed for u = 0 to 24 without a formula (width about 0.1 %),
  never crossing, so the strength is a product.
- (g2) Of 305 kinds (power 0.5 to 3 of 1 - u/E with E from 24.1 to 29.9, 1 - (u/E)^2, exponentials) only **1 - u / 25** has no wrong group; the next has 1,410.
- (g4) Nearer and further swapped: same strength.
- (g3) Second part, as a table over t = y - mean of the levels for each difference j (`bar_h.npz`, made from bar2). For j = 40: 0 up to t = -24,
  2.33, 2.99, 3.66, ... 14.33, 15.00 (steps of 2/3) up to t = -1, then 26.00, 24.67, 23.33, ... 0.667 (steps of -4/3) from t = 0 to 19, 0 from 20 on. j = 49:
  18.33 at t = -0.5, 31.33 at 0.5. The same shape for j = 10.
  143 of 1,876 groups (j, t) contradict themselves, all with small j: some blocks there have no strength at all. To be looked at first.

## 2027-01-02 00:25 A5, a pair with the third centre far (`bar_odd.py`)

The 143 groups: blocks under min(-54, sea level) have no barrier at all, and a pair with equal levels (and fluids) has none. Without these:
**strength = (1 - (D2 - D1) / 25) * h**, with s = y + 0.5 - (L1 + L2) / 2, r = |L1 - L2| / 2 - |s|:
h = 4/3 r for s > 0 (0 when r <= 0); h = 2/3 (r + 3) for s <= 0 (0 when r <= -3). 0 of 1,518,529 blocks in five scenes stronger or weaker than that.
Whether h goes below 0 further away cannot be seen with a barrier entry of 0. Next: empty next to fluid, different fluids, the third centre.

## 2027-01-02 00:25 FROM MEMORY, not used yet (written when it came up, before the probe)

"Lava next to water has a fixed strength" and "a water block right over the world's lava has no barrier" may ask for the block water. With our marker
(glass) such a rule would never show. So everything about barriers has to be measured a second time with real water, in frozen worlds, and
compared with the marker worlds block by block. That probe is right whatever the memory is worth.

## 2027-01-02 00:26 A5, every kind of pair (`bar_mix2.py`), marker as fluid, third centre far

The same h fits all pairs: 4,145,000 blocks in six scenes, none weaker or stronger. An empty centre counts as a level far below everything
(h = 4/3 (level - y - 0.5) under the level; how low cannot be seen). Lava next to the marker has no rule of its own.

## 2027-01-02 00:26 A7, the third centre: plan before the search

Table: the same bar2.npz, blocks with D3 - D1 <= 48. w12, w13, w23 = 1 - (difference of the squared distances) / 25, h12, h13, h23 as above.
First without a formula: blocks where the nearest two have the same level (then h12 = 0 and h13 = h23): strength / h13 in groups of equal (D2 - D1, D3 - D1).
Then kinds: strength = the largest of, or the sum of, w12 h12, c13 h13, c23 h23, with c13 and c23 each one of: product of any choice of w12, w13, w23 (8 choices),
or the smallest of two or three of them (4 choices), never below 0; 12 x 12 x 2 = 288 rules. Then the fourth centre the same way if blocks are left.

## 2027-01-02 00:28 A7, results (`bar3.py`, `bar4.py`; table bar2, run 53213445661)

- Nearest two equal: strength / h13 enclosed in 1,326 groups of (D2 - D1, D3 - D1), no group contradicts itself; 0 from D2 - D1 = 25 on.
- Of 288 rules one has 0 wrong in 3,472,048 blocks: **strength = the largest of w12 h12, w12 w13 h13, w12 w23 h23** (next: 3,461 wrong). So nothing when D2 - D1 >= 25.
- The fourth centre: 1,285,330 blocks where it is near, half of them with another level: 0 wrong without it. It does not take part.
- Second and third nearest at the same distance: the tie order of A10 holds for them too (the third and fourth equally far: 66,654 blocks, 0 wrong).
Together: barrier entry 0, marker as fluid: 4.76 million blocks where something can happen, 0 wrong.

## 2027-01-02 00:28 A6 and real water (jobs bentry and bwater), before the run

**Barrier entry.** Constant at 14 values from -4 to 10, the density a known noise (S = 1, 8, 64, two noises each), scenes ll0, ll and se; and the entry as a noise
of ours (factor 2 and 0.5). Questions: what becomes of the strength of a pair, as a table over the h of A5, for each value of the entry? Kinds: added to h
(with any factor), multiplied, added only for some range of h or only when h is not 0, added to the density itself. Is there stone between equal levels? What does
h do where it was 0 (it may go on below 0; the slopes are then seen)? Where is the entry read: the block, or one of the 638 x 638 points of A2?
**Density** 0, 0.000001 and -0.000001 as constants: on which side is 0? And under the world's lava?
**Real water**, frozen: scenes lava, ll, ls, se with the same density noises as bar2; compared block by block with the marker worlds of the same settings.
Blocks that flowed (water or lava with a level, obsidian) are counted and left out. Differences are collected first: fluids and levels of the centres, height, what
is under the block.
