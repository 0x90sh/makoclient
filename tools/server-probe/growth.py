"""How plants, farmland, grass and leaves of the real 1.21.11 server change with random ticks.

Usage: growth.py <work folder> <out folder> <set> ...   (needs Java 21, numpy and lab.py beside it)
Writes <set>-<label>.npz (the block of every cell, by number) and <set>.json (what stands where)."""
import sys
from lab import AIR, Lab, Tile

LAMP = 'light[level=15]'
WET, DRY = 'farmland[moisture=7]', 'farmland[moisture=0]'
WATER = 'water'
# Plots of 3x3 with one free row between them; the four waters reach every plot.
PLOTS = [(x, z) for z in (1, 5, 9, 13) for x in (1, 5, 9, 13)]
WELLS = [(4, 4), (4, 12), (12, 4), (12, 12)]
AROUND = [(dx, dz) for dz in (-1, 0, 1) for dx in (-1, 0, 1)]
ORTH = [(1, 0), (-1, 0), (0, 1), (0, -1)]
DIAG = [(1, 1), (-1, 1), (1, -1), (-1, -1)]


def field(crop, soil, plants, wet=True, h=5):
    """16 plots: `crop` in the middle, `soil` and `plants` by offset from it, a lamp two above."""
    t = Tile(h).layer(0, 'stone').layer(1, 'stone')
    if wet:
        for x, z in WELLS:
            t.put(x, 1, z, WATER)
    for px, pz in PLOTS:
        for (dx, dz), s in soil.items():
            t.put(px + 1 + dx, 1, pz + 1 + dz, s)
        for (dx, dz), s in plants.items():
            t.put(px + 1 + dx, 2, pz + 1 + dz, s)
        t.put(px + 1, 2, pz + 1, crop)
        t.put(px + 1, h - 1, pz + 1, LAMP)
    return t


def soil(where, state, middle=None):
    return {**{d: state for d in where}, (0, 0): middle or state}


def wheat(lab):
    """What stands around a crop."""
    c, w = {}, 'wheat[age=0]'
    add = lambda name, n, *a, **k: lab.add(name, field(*a, **k), n, target=w)
    every = soil(AROUND, WET)
    ew, ns = [(1, 0), (-1, 0)], [(0, 1), (0, -1)]
    add('alone', 4, w, soil([], WET), c)
    add('orth soil', 3, w, soil(ORTH, WET), c)
    add('diag soil', 3, w, soil(DIAG, WET), c)
    add('one orth soil', 4, w, soil([(-1, 0)], WET), c)
    add('one diag soil', 4, w, soil([(-1, -1)], WET), c)
    add('full', 2, w, every, c)
    add('full ew', 3, w, every, {d: w for d in ew})
    add('full ns', 3, w, every, {d: w for d in ns})
    add('full w', 3, w, every, {(-1, 0): w})
    add('full corner', 3, w, every, {(-1, 0): w, (0, -1): w})
    add('full one diag', 3, w, every, {(-1, -1): w})
    add('full diag', 3, w, every, {d: w for d in DIAG})
    add('full w and se', 3, w, every, {(-1, 0): w, (1, 1): w})
    add('full wheat', 3, w, every, {d: w for d in AROUND})
    add('full carrots', 3, w, every, {d: 'carrots[age=0]' for d in AROUND})
    add('full carrots ew wheat ns', 3, w, every, {**{d: 'carrots[age=0]' for d in ew}, **{d: w for d in ns}})
    add('dry alone', 4, w, soil([], DRY), c, wet=False)
    add('dry carrots', 4, w, soil(AROUND, DRY), {d: 'carrots[age=0]' for d in AROUND}, wet=False)
    add('dry one orth', 4, w, soil([(-1, 0)], DRY), {(-1, 0): 'carrots[age=0]'}, wet=False)
    add('drying 1', 4, w, soil([], 'farmland[moisture=1]'), c, wet=False)
    add('drying 3', 4, w, soil([], 'farmland[moisture=3]'), c, wet=False)
    add('drying 7', 4, w, soil([], WET), c, wet=False)


def crops(lab):
    """The other plants on farmland, and the ones with chances of their own."""
    every = soil(AROUND, WET)
    for name in ('carrots', 'potatoes', 'beetroots', 'torchflower_crop', 'melon_stem', 'pumpkin_stem'):
        crop = f'{name}[age=0]'
        lab.add(f'{name} alone', field(crop, soil([], WET), {}), 3, target=name)
        lab.add(f'{name} full', field(crop, every, {}), 2, target=name)
        lab.add(f'{name} crowded', field(crop, every, {d: crop for d in AROUND}), 2, target=name)
    pitcher = 'pitcher_crop[age=0,half=lower]'
    lab.add('pitcher alone', field(pitcher, soil([], WET), {}, h=7), 3, target='pitcher_crop')
    lab.add('pitcher full', field(pitcher, every, {}, h=7), 2, target='pitcher_crop')
    lab.add('pitcher crowded', field(pitcher, every, {d: pitcher for d in AROUND}, h=7), 2, target='pitcher_crop')
    lab.add('pitcher low roof', field(pitcher, every, {(0, 0): pitcher}, h=4), 1, target='pitcher_crop')
    lab.add('sweet berries and wart', bushes(), 3)


def bushes(level=15):
    t = Tile(4).layer(0, 'stone').layer(1, 'stone').walls()
    for z in range(1, 15, 2):
        kind = (z // 2) % 3
        t.box(1, 1, z, 14, 1, z, ('grass_block', 'soul_sand', 'stone')[kind])
        if kind < 2:
            t.box(1, 2, z, 14, 2, z, ('sweet_berry_bush[age=0]', 'nether_wart[age=0]')[kind])
        else:
            t.box(1, 2, z, 14, 2, z, 'jungle_log').box(1, 2, z + 1, 14, 2, z + 1, 'cocoa[age=0,facing=north]')
        t.box(1, 3, z, 14, 3, z, f'light[level={level}]')
    return t


SAPLINGS = ['oak', 'spruce', 'birch', 'jungle', 'acacia', 'dark_oak', 'cherry', 'pale_oak']


def light(lab):
    """Which light lets a plant go on. `above`: the lamp is in the cell above the plant, so the plant has one
    level less. `beside`: lamps and plants in turns, so the plant has one level less and the cell above it two."""
    for level in range(16):
        lamp = AIR_OR(level)
        t = Tile(4).layer(0, 'stone').layer(1, 'stone').walls()
        rows(t, range(1, 15))
        t.box(1, 3, 1, 14, 3, 14, lamp)
        lab.add(f'above {level}', t, 1, level=level)
    for level in range(6, 15):
        lamp = AIR_OR(level)
        t = Tile(5).layer(0, 'stone').layer(1, 'stone').walls()
        rows(t, range(2, 14, 2))
        t.box(1, 3, 1, 14, 3, 14, AIR)
        for x in range(1, 15):
            for z in (1, 3, 5, 7, 9, 11, 13):
                t.put(x, 2, z, lamp)
        lab.add(f'beside {level}', t, 2, level=level)


def AIR_OR(level):
    return f'light[level={level}]' if level else 'air'


ROWS = [(DRY, 'wheat[age=0]'), (DRY, 'melon_stem[age=0]'), ('grass_block', 'oak_sapling[stage=0]'),
        ('grass_block', 'sweet_berry_bush[age=0]'), (DRY, 'pitcher_crop[age=0,half=lower]'),
        ('soul_sand', 'nether_wart[age=0]'), (DRY, 'torchflower_crop[age=0]'), (DRY, 'beetroots[age=0]'),
        ('grass_block', 'birch_sapling[stage=0]'), ('mud', 'mangrove_propagule[age=4,hanging=false,stage=0]'),
        (DRY, 'carrots[age=0]'), (DRY, 'potatoes[age=0]'), ('dirt', 'cherry_sapling[stage=0]'),
        ('dirt', 'pale_oak_sapling[stage=0]')]


def rows(t, where):
    for z, (ground, plant) in zip(where, ROWS):
        t.box(1, 1, z, 14, 1, z, ground).box(1, 2, z, 14, 2, z, plant)


def columns(lab):
    """Plants that grow up or down."""
    def cane(lamps, age=0):
        t = Tile(8).layer(0, 'stone').layer(1, 'dirt').walls()
        for z in range(2, 14, 3):
            t.box(1, 1, z, 14, 1, z, WATER)
            for side in (z - 1, z + 1):
                t.box(1, 2, side, 14, 2, side, f'sugar_cane[age={age}]')
        if lamps:
            t.box(1, 7, 1, 14, 7, 14, LAMP)
        return t
    lab.add('cane dark', cane(False), 1)
    lab.add('cane lit', cane(True), 2)

    def cactus(lamps, tall=1, age=0, sides=None, roof=8):
        t = Tile(roof).layer(0, 'stone').layer(1, 'sand').walls()
        for x in range(2, 14, 2):
            for z in range(2, 14, 2):
                for y in range(tall):
                    t.put(x, 2 + y, z, f'cactus[age={age if y == tall - 1 else 0}]')
                if sides:
                    t.put(x + 1, sides[0], z, sides[1])
        if lamps:
            t.box(1, roof - 1, 1, 14, roof - 1, 14, LAMP)
        return t
    lab.add('cactus dark', cactus(False), 2)
    lab.add('cactus lit', cactus(True), 2)
    for tall in (1, 2, 3, 4):
        lab.add(f'cactus {tall} age 8', cactus(True, tall, 8, roof=9), 3)
        lab.add(f'cactus {tall} age 15', cactus(True, tall, 15, roof=9), 2)
    lab.add('cactus stone beside the next cell', cactus(True, 1, 0, (3, 'stone')), 1)
    lab.add('cactus roof', cactus(False, 1, 0, None, 3), 1)

    bamboo = Tile(22).layer(0, 'stone').layer(1, 'dirt').walls()
    for x in range(1, 15, 2):
        for z in range(1, 15, 2):
            bamboo.put(x, 2, z, 'bamboo_sapling')
            for y in range(3, 22, 4):
                if x < 13 and z < 13:
                    bamboo.put(x + 1, y, z + 1, LAMP)
    lab.add('bamboo', bamboo, 4)
    lab.add('bamboo dark', dark(bamboo), 1)

    lab.add('kelp', Tile(32).layer(0, 'stone').walls().box(1, 1, 1, 14, 31, 14, WATER)
            .box(1, 1, 1, 14, 1, 14, 'kelp[age=0]'), 1)
    lab.add('kelp old', Tile(8).layer(0, 'stone').walls().box(1, 1, 1, 14, 7, 14, WATER)
            .box(1, 1, 1, 14, 1, 14, 'kelp[age=23]'), 1)
    lab.add('twisting', Tile(32).layer(0, 'stone').walls().box(1, 1, 1, 14, 1, 14, 'twisting_vines[age=0]'), 1)
    hang = Tile(32).layer(31, 'stone').walls()
    lab.add('weeping', Tile(32).layer(31, 'stone').walls().box(1, 30, 1, 14, 30, 14, 'weeping_vines[age=0]'), 1)
    lab.add('glow berries', hang.box(1, 30, 1, 14, 30, 14, 'cave_vines[age=0,berries=false]'), 1)
    lab.add('propagules', Tile(4).layer(3, 'mangrove_leaves[persistent=true]').walls()
            .box(1, 2, 1, 14, 2, 14, 'mangrove_propagule[age=0,hanging=true,stage=0]').layer(0, 'stone'), 1)


def dark(tile):
    t = Tile(tile.h)
    t.cells = [[[AIR if 'light' in c else c for c in row] for row in layer] for layer in tile.cells]
    return t


FRUIT_SOILS = ['farmland[moisture=0]', 'dirt', 'grass_block', 'coarse_dirt', 'podzol', 'rooted_dirt', 'moss_block',
               'mud', 'sand', 'stone', 'mycelium', 'snow_block', 'clay', 'gravel', 'dirt_path', 'pale_moss_block']


def ground(lab):
    """Farmland, grass, leaves, fruit."""
    dry = Tile(4).layer(0, 'stone').layer(1, 'farmland[moisture=7]').layer(2, 'torchflower_crop[age=0]').walls()
    lab.add('farmland under a plant', dry, 2)
    lab.add('farmland bare', Tile(4).layer(0, 'stone').layer(1, 'farmland[moisture=7]').walls(), 2)
    lab.add('farmland bare dry', Tile(4).layer(0, 'stone').layer(1, 'farmland[moisture=0]').walls(), 1)
    lab.add('leaves', Tile(2).layer(0, 'stone').layer(1, 'oak_leaves[distance=7,persistent=false]'), 2)
    keep = Tile(2).layer(0, 'stone').layer(1, 'oak_leaves[distance=7,persistent=true]')
    keep.box(0, 1, 0, 15, 1, 7, 'oak_leaves[distance=6,persistent=false]')
    lab.add('leaves that stay', keep, 1)

    every = soil(AROUND, WET)
    for stem in ('melon_stem', 'pumpkin_stem'):
        lab.add(f'{stem} ripe alone', field(f'{stem}[age=7]', soil([], WET), {}), 2)
        lab.add(f'{stem} ripe full', field(f'{stem}[age=7]', every, {}), 2)
    soils = field('melon_stem[age=7]', soil([], WET), {})
    for (px, pz), s in zip(PLOTS, FRUIT_SOILS):
        soils.put(px, 1, pz + 1, s)
    lab.add('fruit soils', soils, 2, soils=FRUIT_SOILS)
    one = field('melon_stem[age=7]', soil(ORTH, 'dirt', WET), {(1, 0): 'stone', (0, 1): 'stone', (0, -1): 'short_grass'})
    lab.add('fruit one side free', one, 1)

    for kind, other in (('grass_block', 'dirt'), ('mycelium', 'dirt')):
        for dy in range(-5, 4) if kind == 'grass_block' else (0,):
            lab.add(f'{kind} {dy}', spread(kind, other, dy), 3, dy=dy)
    for level in range(16):
        t = Tile(4).layer(0, 'stone').layer(1, 'dirt').walls()
        for x in range(1, 15, 2):
            for z in range(1, 15):
                t.put(x, 1, z, 'grass_block')
        t.box(1, 2, 1, 14, 2, 14, AIR_OR(level))
        lab.add(f'grass light {level}', t, 1, level=level)
    covers = ['air', 'stone', 'glass', 'oak_leaves[persistent=true]', 'snow[layers=1]', 'snow[layers=2]', 'snow[layers=8]',
              'snow_block', 'oak_slab[type=bottom]', 'oak_slab[type=top]', 'oak_slab[type=double]',
              'oak_slab[type=bottom,waterlogged=true]', 'oak_stairs[half=bottom]', 'oak_stairs[half=top]', 'ice', 'tinted_glass',
              'slime_block', 'honey_block', 'white_carpet', 'short_grass', 'oak_fence', 'water', 'cobweb', 'farmland', 'dirt_path',
              'chest', 'anvil', 'oak_trapdoor[half=top]', 'sea_lantern', 'hopper', 'oak_fence[waterlogged=true]', 'lava',
              'moss_carpet', 'scaffolding', 'bamboo[leaves=none]', 'redstone_block', 'mud', 'soul_sand', 'packed_ice', 'beacon']
    for kind in ('grass_block', 'mycelium', 'crimson_nylium', 'warped_nylium'):
        t = Tile(4).layer(0, 'stone').layer(1, 'stone').layer(2, 'stone').walls()
        where = [(x, z) for z in range(1, 15, 2) for x in range(1, 15, 2)]
        for (x, z), cover in zip(where, covers):
            t.put(x, 1, z, kind).put(x, 2, z, cover).put(x, 3, z, LAMP)
            if cover in ('water', 'lava'):
                t.put(x, 2, z, cover)
        lab.add(f'{kind} covered', t, 1, covers=covers, at=where)


def spread(kind, other, dy):
    t = Tile(14).layer(0, 'stone')
    for px in (0, 8):
        for pz in (0, 8):
            cx, cz = px + 3, pz + 3
            for x in range(px, px + 7):
                for z in range(pz, pz + 7):
                    if (x, z) != (cx, cz):
                        t.put(x, 6 + dy, z, other)
                    t.put(x, 13, z, LAMP)
            t.box(cx, 1, cz, cx, 5, cz, 'stone').put(cx, 6, cz, kind)
            if dy < 0:
                t.put(cx, 5, cz, other)
    return t


SETS = {
    # random ticks per section and game tick, game ticks between the snapshots
    'wheat': (wheat, 512, (4, 4, 8, 16, 32, 64)),
    'crops': (crops, 512, (4, 4, 8, 16, 32, 64, 128)),
    'light': (light, 512, (32, 224)),
    'columns': (columns, 512, (8, 24, 32, 64, 128, 128, 128, 512)),
    'ground': (ground, 512, (1, 3, 4, 8, 16, 32)),
}


def rate(work, out):
    """How often a block is picked, at several values of the game rule."""
    lab = Lab('rate', work, out)
    for name in ('3', '100', '4096', '20000', '0'):
        t = Tile(4).layer(0, 'stone').layer(1, 'farmland[moisture=7]').layer(2, 'torchflower_crop[age=0]')
        lab.add(name, t, 2 if name != '4096' else 4)
        lab.add(name + ' leaves', Tile(2).layer(0, 'stone').layer(1, 'oak_leaves[distance=7,persistent=false]'), 1)
        lab.server.send(f'gamerule random_tick_speed {name}')
        print(lab.ask('gamerule random_tick_speed'), flush=True)
        ticks = {'3': 2000, '100': 41, '4096': 1, '20000': 1, '0': 400}[name]
        lab.step(ticks)
        lab.server.send('gamerule random_tick_speed 0')
        lab.sync()
        exps, lab.exps = lab.exps, lab.exps[-2:]
        lab.snapshot(name, speed=int(name), ticks=ticks)
        lab.exps = exps
    lab.close()


def main():
    work, out, which = sys.argv[1], sys.argv[2], sys.argv[3]
    if which == 'rate':
        return rate(work, out)
    build, speed, steps = SETS[which]
    lab = Lab(which, work, out)
    build(lab)
    print('built', lab.errors[:5], flush=True)
    lab.sync()
    lab.snapshot('0', light=True, speed=speed, ticks=0)
    lab.server.send(f'gamerule random_tick_speed {speed}')
    done = 0
    for n in steps:
        lab.step(n)
        done += n
        lab.snapshot(str(done), speed=speed, ticks=done)
    lab.close()


if __name__ == '__main__':
    main()
