"""More questions about growth, asked like growth.py does: light, rain, water, covers, leaves, room for trees,
falling on farmland and bone meal (out of dispensers, so no player is needed).

Usage: growth_more.py <work folder> <out folder> <set>   (the sets stand at the end of the file; `sky` needs the
hour or weather behind it, as `sky-night`). Writes the same files as growth.py."""
import sys, time
from growth import AIR_OR, AROUND, DIAG, DRY, LAMP, ORTH, PLOTS, ROWS, SAPLINGS, WATER, WET, field, soil, spread
from lab import AIR, Y0, Lab, Tile


def run(lab, speed, steps, light=False):
    time.sleep(5)
    lab.sync()
    lab.snapshot('0', light=light, speed=speed, ticks=0)
    lab.server.send(f'gamerule random_tick_speed {speed}')
    done = 0
    for n in steps:
        lab.step(n)
        done += n
        lab.snapshot(str(done), speed=speed, ticks=done)


def rate(lab):
    """How often a block is picked at several values of the rule, and in which chunks around a forced one."""
    for speed, ticks in ((3, 2000), (100, 41), (4096, 1), (0, 400)):
        t = Tile(4).layer(0, 'stone').layer(1, WET)
        a = lab.add(f'{speed}', t, 3)
        b = lab.add(f'{speed} leaves', Tile(2).layer(0, 'stone').layer(1, 'oak_leaves[distance=7,persistent=false]'), 2)
        ring = lab.add(f'{speed} ring', t, 9)
        x = ring['cx'] * 16
        lab.server.send(f'forceload remove {x} 0 {x + 63} 15')
        lab.server.send(f'forceload remove {x + 80} 0 {x + 143} 15')
        time.sleep(15)
        lab.step(40)
        lab.server.send(f'gamerule random_tick_speed {speed}')
        lab.sync()
        lab.step(ticks)
        lab.server.send('gamerule random_tick_speed 0')
        if speed == 100:
            lab.server.send('gamerule block_drops true')
        lab.server.send(f'forceload add {x} 0 {x + 143} 15')
        time.sleep(3)
        lab.sync()
        every, lab.exps = lab.exps, [a, b, ring]
        lab.snapshot(str(speed), speed=speed, ticks=ticks)
        lab.exps = every
    drops = lab.add('drops', Tile(8).layer(0, 'stone').walls().box(1, 1, 1, 14, 7, 14, 'oak_leaves[distance=7,persistent=false]'), 4)
    time.sleep(5)
    lab.server.send('gamerule random_tick_speed 4096')
    lab.step(12)
    x = drops['cx'] * 16
    found = {}
    for item in ('oak_sapling', 'stick', 'apple', 'oak_leaves'):
        found[item] = lab.ask(f'execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{item}"}}}}]')
    lab.meta['drops'] = found
    lab.snapshot('drops', speed=4096, ticks=12)


def soils(lab):
    """Wheat with other numbers of wet and dry cells around it."""
    w, keep = 'wheat[age=0]', 'carrots[age=0]'
    for n in (2, 3):
        lab.add(f'wet {n} orth', field(w, soil(ORTH[:n], WET), {}), 4, target=w)
    for n in (1, 2, 3):
        lab.add(f'wet 4 orth {n} diag', field(w, soil(ORTH + DIAG[:n], WET), {}), 4, target=w)
    for n in (2, 4):
        d = {p: keep for p in ORTH[:n]}
        lab.add(f'dry {n} orth', field(w, soil(ORTH[:n], DRY), d, wet=False), 4, target=w)
    lab.add('dry 4 diag', field(w, soil(DIAG, DRY), {p: keep for p in DIAG}, wet=False), 4, target=w)
    around = [d for d in AROUND if d != (0, 0)]
    lab.add('wet middle dry around', field(w, soil(AROUND, DRY, WET), {p: keep for p in around}, wet=False), 6, target=w)
    lab.add('wet middle dry orth', field(w, soil(ORTH, DRY, WET), {p: keep for p in ORTH}, wet=False), 6, target=w)
    lab.add('dry middle wet around', field(w, soil(AROUND, WET, DRY), {p: keep for p in around}, wet=False), 6, target=w)
    lab.add('dry middle wet orth', field(w, soil(ORTH, WET, DRY), {p: keep for p in ORTH}, wet=False), 6, target=w)
    lab.add('dry row both', field(w, soil(AROUND, DRY), {p: w for p in around}, wet=False), 4, target=w)
    lab.add('dry wheat orth only', field(w, soil(ORTH, DRY), {p: w for p in ORTH}, wet=False), 4, target=w)
    lab.add('melon beside pumpkin', field('melon_stem[age=0]', soil(AROUND, WET), {p: 'pumpkin_stem[age=0]' for p in around}), 3,
            target='melon_stem')
    lab.add('crops beside attached', field('melon_stem[age=0]', soil(AROUND, WET),
            {p: 'attached_melon_stem[facing=north]' for p in around}), 2, target='melon_stem')
    run(lab, 512, (4, 4, 8, 16, 32))


SKY = ROWS[:4] + [(WET, None), (DRY, 'torchflower_crop[age=0]'), (DRY, None), ('grass', None), ('dirt', 'bamboo_sapling'),
                  ('roofed', None), ('grass_block', 'oak_sapling[stage=0]')]


def sky(lab):
    """The open sky: day, night, rain, thunder."""
    when = lab.name.split('-')[1]
    lab.server.send({'day': 'time set noon', 'night': 'time set midnight', 'dusk': 'time set 13000',
                     'rain': 'weather rain 1000000', 'thunder': 'weather thunder 1000000'}[when])
    t = Tile(6).layer(0, 'stone').layer(1, 'stone')
    for z, (ground, plant) in zip(range(1, 15), SKY):
        if ground == 'grass':
            t.box(1, 1, z, 14, 1, z, 'dirt')
            for x in range(1, 15, 2):
                t.put(x, 1, z, 'grass_block')
        elif ground == 'roofed':
            t.box(1, 1, z, 14, 1, z, 'farmland[moisture=3]').box(1, 4, z, 14, 4, z, 'glass')
        else:
            t.box(1, 1, z, 14, 1, z, ground)
            if plant:
                t.box(1, 2, z, 14, 2, z, plant)
    lab.add('open', t, 16, stack=1)
    hidden = Tile(6).layer(0, 'stone').layer(1, 'farmland[moisture=0]').layer(5, 'stone')
    lab.add('stone roof', hidden, 2, stack=1)
    lab.step(200)
    lab.meta['said'] = lab.ask('time query daytime')
    run(lab, 512, (1, 7, 24, 96, 128), light=True)


COVERS = ['stone', 'glass', 'oak_leaves[persistent=true]', 'snow[layers=1]', 'snow[layers=8]', 'oak_slab[type=bottom]',
          'oak_slab[type=top]', 'oak_slab[type=double]', 'oak_stairs[half=bottom]', 'oak_stairs[half=top]', 'ice', 'tinted_glass',
          'slime_block', 'honey_block', 'white_carpet', 'short_grass', 'oak_fence', 'cobweb', 'farmland', 'dirt_path', 'chest',
          'anvil', 'oak_trapdoor[half=top]', 'oak_trapdoor[half=bottom]', 'hopper', 'melon', 'pumpkin', 'bamboo[leaves=none]',
          'redstone_block', 'mud', 'soul_sand', 'beacon', 'oak_fence_gate', 'moving_piston', 'piston[extended=false,facing=up]',
          'oak_pressure_plate', 'stone_button[face=floor]', 'rail', 'lantern', 'cactus', 'scaffolding', 'sea_lantern',
          'cauldron', 'composter', 'lectern', 'enchanting_table', 'daylight_detector', 'snow[layers=2]', 'cake']
SPOTS = [(x, z) for z in range(1, 15, 2) for x in range(1, 15, 2)]


def water(lab):
    """How far water reaches, what covers farmland and paths, what is water to farmland."""
    for dy in (-1, 0, 1, 2):
        t = Tile(6).layer(0, 'stone').layer(1, 'stone').layer(2, WET).walls()
        for x, z in ORTH + [(0, 0)]:
            t.put(7 + x, 2 + dy, 7 + z, 'glass' if (x, z) != (0, 0) else WATER)
        if dy > 0:
            t.put(7, 2, 7, 'glass').put(7, 1 + dy, 7, 'glass')
        if dy == 0:
            t.layer(2, WET).walls().put(7, 2, 7, WATER)
        lab.add(f'water {dy}', t, 1)
    wets = ['water[level=1]', 'water[level=7]', 'water[level=8]', 'oak_fence[waterlogged=true]', 'oak_slab[type=bottom,waterlogged=true]',
            'kelp', 'seagrass', 'bubble_column', 'water_cauldron[level=3]', 'ice', 'lava', 'oak_leaves[waterlogged=true,persistent=true]',
            'tube_coral', 'sea_pickle[waterlogged=true]', 'frosted_ice', 'stone']
    for s in wets:
        lab.add(f'wet by {s}', Tile(4).layer(0, 'stone').layer(1, 'stone').put(7, 1, 7, s).put(8, 1, 7, WET), 1, stack=20)
    for ground in ('farmland[moisture=7]', 'dirt_path'):
        t = Tile(4).layer(0, 'stone').layer(1, 'stone').walls()
        for x, z in SPOTS:
            t.put(x, 1, z, ground)
        e = lab.add(f'{ground} covered', t, 1, stack=10, at=SPOTS, covers=COVERS)
        for spot, cover in zip(SPOTS, COVERS):
            lab.late(e, cover, (spot[0], 2, spot[1]))
    lab.sync()
    lab.snapshot('0', speed=0, ticks=0)
    lab.step(1)
    lab.snapshot('1', speed=0, ticks=1)
    lab.step(20)
    lab.snapshot('21', speed=0, ticks=21)
    lab.server.send('gamerule random_tick_speed 512')
    for n in (8, 120, 400):
        lab.step(n)
        lab.snapshot(f'r{n}', speed=512, ticks=n)


def leaves(lab):
    """The distance of leaves to the next log: what counts, how fast it spreads, with and without the log."""
    leaf = 'oak_leaves[distance=7,persistent=false]'
    t = Tile(6).layer(0, 'stone')
    t.box(2, 2, 1, 12, 2, 1, leaf)
    t.box(2, 2, 4, 12, 2, 4, leaf).put(4, 2, 4, 'birch_leaves[distance=7,persistent=true]').put(6, 2, 4, 'azalea_leaves[distance=7,persistent=false]')
    t.box(2, 2, 7, 12, 2, 7, leaf).put(4, 2, 7, 'glass')
    t.put(2, 3, 11, leaf).put(3, 2, 11, leaf).put(3, 3, 11, leaf).put(2, 2, 12, leaf).put(4, 4, 12, leaf).box(1, 3, 13, 12, 3, 13, leaf)
    line = lab.add('lines', t, 1, stack=20)
    woods = ['oak_log', 'stripped_oak_log', 'oak_wood', 'stripped_birch_wood', 'crimson_stem', 'warped_hyphae', 'mangrove_roots',
             'muddy_mangrove_roots', 'bamboo_block', 'oak_planks', 'creaking_heart', 'mushroom_stem', 'pale_oak_log', 'stripped_warped_stem']
    t = Tile(4).layer(0, 'stone')
    for z in range(1, 15):
        t.put(5, 2, z, leaf if z % 2 else AIR)
    kinds = lab.add('woods', t, 1, stack=20, woods=woods)
    time.sleep(3)
    lab.snapshot('0', speed=0, ticks=0)
    lab.late(line, 'oak_log', (1, 2, 1), (1, 2, 4), (1, 2, 7), (2, 2, 11), (1, 2, 13))
    for i, wood in enumerate(woods[:7]):
        lab.late(kinds, wood, (4, 2, 1 + 2 * i))
    for i, wood in enumerate(woods[7:]):
        lab.late(kinds, wood, (6, 2, 1 + 2 * i))
    lab.sync()
    lab.snapshot('placed', speed=0, ticks=0)
    for i in range(1, 10):
        lab.step(1)
        lab.snapshot(f'on{i}', speed=0, ticks=i)
    lab.late(line, 'air', (1, 2, 1), (1, 2, 4), (1, 2, 7), (2, 2, 11), (1, 2, 13))
    lab.sync()
    for i in range(1, 15):
        lab.step(1)
        lab.snapshot(f'off{i}', speed=0, ticks=i)


def grass(lab):
    """Where grass goes: the light and the cover over the dirt, and other soils."""
    def tile(over=None, target='dirt', source='grass_block'):
        t = Tile(4).layer(0, 'stone').layer(1, 'stone').layer(2, 'stone').layer(3, 'stone')
        for px, pz in PLOTS:
            x, z = px + 1, pz + 1
            t.put(x, 1, z, source).put(x, 2, z, LAMP)
            for dx, dz in DIAG:
                t.put(x + dx, 1, z + dz, target)
                if over is None:
                    t.put(x + dx, 2, z + dz, LAMP)
                else:
                    t.put(x + dx, 2, z + dz, over)
                    if not over.startswith('light') and over != AIR:
                        t.put(x + dx, 3, z + dz, LAMP)
        return t
    for level in (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 15):
        lab.add(f'light {level}', tile(AIR_OR(level)), 1)
    for target in ('coarse_dirt', 'rooted_dirt', 'podzol', 'mud', WET, 'dirt_path', 'moss_block', 'netherrack', 'mycelium'):
        lab.add(f'on {target}', tile(target=target), 1)
    for over in (WATER, 'water[level=7]', 'water[level=8]', 'glass', 'oak_slab[type=top]', 'oak_slab[type=bottom]', 'snow[layers=1]',
                 'snow[layers=2]', 'oak_leaves[persistent=true]', 'short_grass', 'oak_fence[waterlogged=true]', 'white_carpet', 'ice',
                 'tinted_glass', 'lava'):
        lab.add(f'under {over}', tile(over), 1)
        lab.add(f'mycelium under {over}', tile(over, source='mycelium'), 1)
    for over in ('water[level=1]', 'water[level=7]', 'water[level=8]', 'snow[layers=1]', 'snow[layers=2]', 'snow[layers=3]',
                 'oak_leaves[persistent=true,waterlogged=true]', 'iron_bars[waterlogged=true]', 'cake', 'daylight_detector',
                 'lectern', 'enchanting_table', 'composter', 'cauldron', 'stone_brick_wall', 'lightning_rod'):
        t = Tile(4).layer(0, 'stone').layer(1, 'stone').layer(2, 'stone').layer(3, 'stone')
        for px, pz in PLOTS:
            t.put(px, 1, pz, 'grass_block').put(px, 2, pz, over)
            t.put(px + 2, 1, pz, 'mycelium').put(px + 2, 2, pz, over).put(px, 1, pz + 2, 'warped_nylium').put(px, 2, pz + 2, over)
        lab.add(f'dies under {over}', t, 1)
    for dy in range(-3, 2):
        lab.add(f'many {dy}', spread('grass_block', 'dirt', dy), 8, dy=dy)
    run(lab, 512, (1, 15, 48), light=True)


def room(lab):
    """Which saplings become trees under a lid, and between walls."""
    kinds = [(f'{k}_sapling', 1) for k in SAPLINGS if k not in ('dark_oak', 'pale_oak')]
    kinds += [(f'{k}_sapling', 2) for k in ('spruce', 'jungle', 'dark_oak', 'pale_oak')] + [('mangrove_propagule', 1)]
    kinds += [('dark_oak_sapling', 1), ('pale_oak_sapling', 1)]
    def tile(kind, wide, free, wall=None):
        t = Tile(free + 2).layer(0, 'stone').layer(1, 'dirt').layer(free + 1, 'stone')
        if free + 2 > 2 and wall:
            t.box(0, 2, 0, 15, free, 15, 'stone').box(8 - wall, 2, 8 - wall, 7 + wide + wall, free, 7 + wide + wall, AIR)
        for x, z in ((6, 6), (6, 11), (11, 6), (11, 11), (7, 10), (10, 7)):
            if not wall or wall > 2:
                t.put(x, 1, z, 'glowstone')
        t.put(7, 1, 8, 'glowstone').put(8, 1, 7, 'glowstone')
        s = f'{kind}[stage=1]' if kind != 'mangrove_propagule' else f'{kind}[age=4,hanging=false,stage=1]'
        return t.box(8, 2, 8, 7 + wide, 2, 7 + wide, s)
    for kind, wide in kinds:
        for free in (2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14) if (kind, wide) not in (('spruce_sapling', 2), ('jungle_sapling', 2)) else (6, 8, 10, 12, 13, 14, 16, 20, 30):
            lab.add(f'{kind} {wide} free {free}', tile(kind, wide, free), 1, kind=kind, wide=wide, free=free)
        for wall in (1, 2):
            lab.add(f'{kind} {wide} wall {wall}', tile(kind, wide, 20, wall), 1, kind=kind, wide=wide, wall=wall)
    lab.sync()
    lab.server.send('gamerule random_tick_speed 0')
    run(lab, 512, (56, 200, 700), light=True)


def trample(lab):
    """Mobs fall on farmland."""
    cases = [('cow', d, {}) for d in (0.4, 0.6, 0.8, 1.0, 1.25, 1.5, 2.0, 3.0)]
    cases += [(m, d, {}) for m in ('zombie', 'chicken', 'rabbit', 'pig', 'villager', 'armor_stand', 'slime', 'fox', 'bat', 'iron_golem', 'silverfish')
              for d in (1.0, 2.0)]
    made = []
    for mob, drop, _ in cases:
        t = Tile(8).layer(0, 'stone').layer(1, 'stone').walls('glass').box(1, 1, 1, 14, 1, 14, DRY)
        t.box(1, 2, 1, 14, 2, 14, AIR)
        e = lab.add(f'{mob} {drop}', t, 1, stack=20, mob=mob, drop=drop)
        made.append(e)
        for n in range(20):
            for x, z in PLOTS:
                # The top of farmland is 15/16 of a block.
                y = Y0 + 8 * n + 1 + 0.9375 + drop
                more = ',Size:1' if mob == 'slime' else ''
                lab.server.send(f"summon {mob} {e['cx'] * 16 + x + 1.5} {y} {z + 1.5} {{Silent:1b{more}}}")
    lab.sync()
    lab.snapshot('0', speed=0, ticks=0)
    for n in (3, 5, 8, 14):
        lab.step(n)
        lab.snapshot(f't{n}', speed=0, ticks=n)
    lab.server.send('kill @e')
    quiet = lab.add('cow 3.0 no griefing', Tile(8).layer(0, 'stone').walls('glass').box(1, 1, 1, 14, 1, 14, DRY), 1, stack=20)
    crop = lab.add('cow 3.0 on wheat', Tile(8).layer(0, 'stone').walls('glass').box(1, 1, 1, 14, 1, 14, DRY)
                   .box(1, 2, 1, 14, 2, 14, 'wheat[age=3]'), 1, stack=20)
    lab.server.send('gamerule mob_griefing false')
    def drop_cows(e):
        for n in range(20):
            for x, z in PLOTS:
                lab.server.send(f"summon cow {e['cx'] * 16 + x + 1.5} {Y0 + 8 * n + 4.9375} {z + 1.5}")
    drop_cows(quiet)
    lab.step(25)
    lab.server.send('kill @e')
    lab.server.send('gamerule mob_griefing true')
    drop_cows(crop)
    lab.step(25)
    lab.snapshot('late', speed=0, ticks=25)


def climb(lab):
    """Vines, chorus, cactus flowers, the light bamboo needs, kelp in flowing water."""
    def plots(h, build):
        t = Tile(h).layer(0, 'stone')
        for px in (0, 8):
            for pz in (0, 8):
                build(t, px, pz)
        return t
    def wall(t, x, z):
        t.box(x + 2, 1, z + 1, x + 2, 7, z + 7, 'stone').put(x + 3, 4, z + 4, 'vine[west=true]')
    lab.add('vine on a wall', plots(9, wall), 8)
    def ceiling(t, x, z):
        t.box(x + 1, 6, z + 1, x + 6, 6, z + 6, 'stone').put(x + 3, 5, z + 3, 'vine[up=true]')
    lab.add('vine under a ceiling', plots(8, ceiling), 8)
    def post(t, x, z):
        t.box(x + 3, 1, z + 3, x + 3, 7, z + 3, 'stone').put(x + 4, 4, z + 3, 'vine[west=true]')
    lab.add('vine on a post', plots(9, post), 8)
    def niche(t, x, z):
        t.box(x + 2, 1, z + 1, x + 2, 7, z + 6, 'stone').box(x + 2, 1, z + 5, x + 6, 7, z + 5, 'stone').put(x + 3, 4, z + 4, 'vine[west=true]')
    lab.add('vine in a corner', plots(9, niche), 8)
    def hang(t, x, z):
        t.put(x + 3, 7, z + 3, 'stone').put(x + 4, 7, z + 3, 'vine[west=true]')
    lab.add('vine hanging', plots(9, hang), 8)
    def two(t, x, z):
        t.put(x + 3, 7, z + 3, 'stone').put(x + 4, 7, z + 4, 'stone').put(x + 4, 7, z + 3, 'vine[west=true,south=true]')
    lab.add('vine hanging two', plots(9, two), 4)
    for others in range(0, 7):
        def crowd(t, x, z, others=others):
            wall(t, x, z)
            for i in range(others):
                t.put(x + 6, 4, z + 1 + i, 'stone').put(x + 5, 4, z + 1 + i, 'vine[east=true]')
        t = Tile(9).layer(0, 'stone')
        crowd(t, 4, 4)
        lab.add(f'vine crowd {others}', t, 8, others=others)
    for tall in (1, 2, 3):
        t = Tile(8).layer(0, 'stone').layer(1, 'sand').walls()
        for x in range(2, 14, 3):
            for z in range(2, 14, 3):
                for y in range(tall):
                    t.put(x, 2 + y, z, f'cactus[age={8 if y == tall - 1 else 0}]')
        lab.add(f'flower {tall}', t, 12, tall=tall)
    blocked = Tile(8).layer(0, 'stone').layer(1, 'sand').walls()
    for x in range(2, 14, 3):
        for z in range(2, 14, 3):
            blocked.put(x, 2, z, 'cactus[age=8]').put(x + 1, 3, z, ('stone', 'glass', 'oak_fence', 'short_grass')[(x // 3) % 4])
    lab.add('flower blocked', blocked, 3)
    for level in range(8, 14):
        for where in ('above', 'beside'):
            t = Tile(8).layer(0, 'stone').layer(1, 'dirt').walls()
            for x in range(2, 14, 3):
                for z in range(2, 14, 2):
                    t.put(x, 2, z, 'bamboo_sapling').put(x + 1, 3 if where == 'above' else 2, z, AIR_OR(level))
            lab.add(f'bamboo {where} {level}', t, 1, level=level)
    for above in ('water[level=1]', 'water[level=8]', 'air', 'seagrass', WATER):
        t = Tile(6).layer(0, 'stone').walls().box(1, 1, 1, 14, 1, 14, 'kelp[age=0]').box(1, 2, 1, 14, 2, 14, above)
        t.box(1, 3, 1, 14, 3, 14, 'glass')
        lab.add(f'kelp under {above}', t, 1, stack=10)
    for under in ('short_grass', 'water', 'cave_air', 'light[level=3]', 'snow[layers=1]'):
        t = Tile(6).layer(0, 'stone').walls().box(1, 1, 1, 14, 1, 14, 'dirt' if under == 'short_grass' else 'stone')
        t.box(1, 3, 1, 14, 3, 14, 'twisting_vines[age=0]').box(1, 4, 1, 14, 4, 14, under).box(1, 2, 1, 14, 2, 14, 'stone').layer(5, 'stone')
        lab.add(f'twisting under {under}', t, 1, stack=10)
    t = Tile(22).layer(0, 'end_stone').put(8, 1, 8, 'chorus_flower[age=0]')
    lab.add('chorus', t, 12)
    time.sleep(5)
    lab.snapshot('0', light=True, speed=0, ticks=0)
    lab.server.send('gamerule random_tick_speed 512')
    done = 0
    for n in [2] * 8 + [4] * 12 + [64, 128, 256]:
        lab.step(n)
        done += n
        lab.snapshot(str(done), speed=512, ticks=done)


MEAL = [
    # ground, plant, name
    *[(WET, f'wheat[age={a}]') for a in range(8)], *[(WET, f'beetroots[age={a}]') for a in range(4)],
    (WET, 'carrots[age=0]'), (WET, 'potatoes[age=0]'), (WET, 'torchflower_crop[age=0]'), (WET, 'torchflower_crop[age=1]'),
    *[(WET, f'melon_stem[age={a}]') for a in (0, 2, 5, 7)], (WET, 'pumpkin_stem[age=0]'),
    *[(WET, f'pitcher_crop[age={a},half=lower]') for a in range(3)],
    ('grass_block', 'sweet_berry_bush[age=0]'), ('grass_block', 'sweet_berry_bush[age=2]'), ('grass_block', 'sweet_berry_bush[age=3]'),
    ('soul_sand', 'nether_wart[age=0]'), ('dirt', 'bamboo_sapling'), ('sand', 'cactus'), ('grass_block', 'short_grass'),
    ('grass_block', 'fern'), ('grass_block', 'dead_bush'), ('grass_block', 'bush'), ('grass_block', 'firefly_bush'),
    ('sand', 'short_dry_grass'), ('sand', 'tall_dry_grass'), ('grass_block', 'pink_petals[flower_amount=1]'),
    ('grass_block', 'pink_petals[flower_amount=4]'), ('grass_block', 'wildflowers[flower_amount=2]'), ('grass_block', 'leaf_litter'),
    ('grass_block', 'dandelion'), ('grass_block', 'torchflower'), ('grass_block', 'closed_eyeblossom'), ('grass_block', 'moss_carpet'),
    ('grass_block', 'pale_moss_carpet'), ('grass_block', 'sunflower'), ('grass_block', 'lilac'), ('grass_block', 'pitcher_plant'),
    ('clay', 'small_dripleaf'), ('clay', 'big_dripleaf'), ('grass_block', 'oak_sapling[stage=0]'), ('grass_block', 'oak_sapling[stage=1]'),
    ('grass_block', 'dark_oak_sapling[stage=0]'), ('grass_block', 'azalea'), ('grass_block', 'flowering_azalea'),
    ('mud', 'mangrove_propagule[age=4,hanging=false,stage=0]'), ('mycelium', 'brown_mushroom'), ('mycelium', 'red_mushroom'),
    ('stone', 'brown_mushroom'), ('crimson_nylium', 'crimson_fungus'), ('warped_nylium', 'warped_fungus'), ('dirt', 'crimson_fungus'),
    ('crimson_nylium', 'crimson_roots'), ('stone', 'twisting_vines[age=0]'), ('stone', 'twisting_vines[age=25]'),
    ('end_stone', 'chorus_flower[age=0]'), ('stone', 'glow_lichen[down=true]'), ('stone', 'cactus_flower'), ('stone', 'sugar_cane'),
    ('stone', 'moss_block'), ('stone', 'pale_moss_block'), ('stone', 'netherrack'), ('stone', 'dirt'), ('stone', 'mycelium'),
    ('stone', 'podzol'), ('stone', 'grass_block'), ('stone', 'crimson_nylium'), ('stone', 'warped_nylium'), ('stone', 'mossy_cobblestone'),
    ('stone', 'vine[west=true]'), ('grass_block', 'bamboo[age=0,leaves=small,stage=0]'), ('grass_block', 'bamboo[age=1,leaves=large,stage=1]'),
    ('stone', 'farmland[moisture=7]'), ('stone', 'sculk'), ('stone', 'hanging_roots'), ('stone', 'spore_blossom'),
]


def meal(lab):
    """One bone meal out of a dispenser on one plant: 4 plots a layer, 8 blocks apart."""
    box = 'dispenser[facing=east]{Items:[{Slot:0b,id:"minecraft:bone_meal",count:5}]}'
    triggers = []
    def finish(name, t, chunks, cells, **note):
        e = lab.add(name, t, chunks, **note)
        triggers.append((e, cells))
    for i, (ground, plant) in enumerate(MEAL):
        tall = 7
        t = Tile(tall).layer(0, 'stone').layer(1, ground if ground != WET else 'stone').layer(tall - 1, 'glass')
        cells = []
        for px in (1, 9):
            for pz in (2, 10):
                t.put(px + 2, 1, pz, ground).put(px + 2, 2, pz, plant)
                if plant.startswith('sunflower') or plant.startswith('lilac') or plant.startswith('pitcher_plant') or plant.startswith('small_dripleaf'):
                    t.put(px + 2, 3, pz, plant + '[half=upper]').put(px + 2, 2, pz, plant + '[half=lower]')
                t.put(px + 1, 2, pz, box).put(px + 1, 1, pz, 'stone').put(px + 3, 4, pz, LAMP)
                cells.append((px + 1, 1, pz))
        finish(plant + ' on ' + ground, t, 1, cells, plant=plant)
    for name, top, plant in (('weeping', 'stone', 'weeping_vines[age=0]'), ('glow', 'stone', 'cave_vines[age=0,berries=false]'),
                             ('glow full', 'stone', 'cave_vines[age=0,berries=true]'), ('glow 25', 'stone', 'cave_vines[age=25,berries=false]'),
                             ('mangrove leaves', 'stone', 'mangrove_leaves[persistent=true]'), ('oak leaves', 'stone', 'oak_leaves[persistent=true]'),
                             ('cherry leaves', 'stone', 'cherry_leaves[persistent=true]'),
                             ('rooted dirt', 'stone', 'rooted_dirt'), ('hanging propagule', 'mangrove_leaves[persistent=true]', 'mangrove_propagule[age=0,hanging=true,stage=0]'),
                             ('ripe propagule', 'mangrove_leaves[persistent=true]', 'mangrove_propagule[age=4,hanging=true,stage=0]'),
                             ('hanging moss', 'pale_oak_leaves[persistent=true]', 'pale_hanging_moss[tip=true]')):
        t, cells = Tile(7).layer(0, 'stone'), []
        for px in (1, 9):
            for pz in (2, 10):
                t.put(px + 2, 6, pz, top).put(px + 2, 5, pz, plant).put(px + 1, 5, pz, box).put(px + 1, 4, pz, 'stone')
                cells.append((px + 1, 4, pz))
        finish(name, t, 1, cells, plant=plant)
    for name, plant in (('seagrass', 'seagrass'), ('kelp', 'kelp[age=0]'), ('pickle on coral', 'sea_pickle[pickles=1,waterlogged=true]'),
                        ('pickle on stone', 'sea_pickle[pickles=1,waterlogged=true]'), ('water', WATER), ('coral fan', 'tube_coral_fan[waterlogged=true]'),
                        ('kelp 25', 'kelp[age=25]')):
        ground = 'tube_coral_block' if name == 'pickle on coral' else 'stone' if name == 'pickle on stone' else 'dirt'
        t = Tile(7).layer(0, 'stone').layer(1, ground).walls().box(1, 2, 1, 14, 5, 14, WATER).layer(6, 'glass')
        t.put(7, 2, 7, plant).put(6, 2, 7, box).put(6, 1, 7, 'stone')
        finish(name + ' wet', t, 2, [(6, 1, 7)], plant=plant)
    for name, ground in (('grass field', 'grass_block'), ('moss field', 'moss_block'), ('pale moss field', 'pale_moss_block'),
                         ('crimson field', 'crimson_nylium'), ('warped field', 'warped_nylium'), ('netherrack field', 'netherrack')):
        t = Tile(8).layer(0, 'stone').layer(1, 'stone').layer(2, ground if 'moss' not in name else 'stone').layer(7, LAMP)
        t.put(7, 2, 8, ground).put(6, 2, 8, box)
        if name == 'netherrack field':
            t.put(8, 2, 9, 'crimson_nylium').put(8, 2, 7, 'warped_nylium')
        finish(name, t, 6, [(6, 1, 8)])
    time.sleep(3)
    lab.snapshot('0', speed=0, ticks=0)
    lab.step(2)
    for e, cells in triggers:
        lab.late(e, 'redstone_block', *cells)
    lab.sync()
    lab.step(10)
    lab.snapshot('1', speed=0, ticks=10)
    found = {}
    for e, _ in triggers:
        x = e['cx'] * 16
        found[e['name']] = [s for s in lab.ask(f"execute if entity @e[type=item,x={x},y=-60,z=0,dx={e['chunks'] * 16 - 1},dy=400,dz=15]")]
    lab.meta['items'] = found
    lab.write()


def vines(lab):
    """Vines beside other vines, under ceilings, and how many others stop them."""
    def add(name, build, chunks=8, h=9):
        t = Tile(h).layer(0, 'stone')
        for px in (0, 8):
            for pz in (0, 8):
                build(lambda dx, dy, dz, s: t.put(px + 3 + dx, 4 + dy, pz + 3 + dz, s))
        lab.add(name, t, chunks)
    def wall(p, height=3):
        for dy in range(-3, height + 1):
            for dz in range(-3, 5):
                p(-1, dy, dz, 'stone')
        p(0, 0, 0, 'vine[west=true]')
    def ceiling(p):
        for dx in range(-3, 5):
            for dz in range(-3, 5):
                p(dx, 1, dz, 'stone')
        p(0, 0, 0, 'vine[up=true]')
    add('ceiling', ceiling, 16)
    def edge(p):
        ceiling(p)
        wall(p, 0)
    add('wall and ceiling', edge)
    def full_edge(p):
        edge(p)
        p(0, 0, 0, 'vine[west=true,up=true]')
    add('wall and ceiling both', full_edge)
    def onto(p):
        wall(p)
        p(0, 0, 1, 'stone')
        p(0, 0, 0, 'vine[west=true,south=true]')
        p(0, -1, 0, 'vine[west=true]')
    add('two sides over a vine', onto)
    def up_two(p):
        wall(p)
        for dy in range(-3, 4):
            p(0, dy, 1, 'stone')
        p(0, 0, 0, 'vine[west=true,south=true]')
    add('two sides in a corner', up_two)
    def blocked(p):
        wall(p)
        p(0, 1, 0, 'short_grass')
        p(0, -1, 0, 'water')
        p(0, 0, 1, 'short_grass')
    add('other things around', blocked, 4)
    def none(p):
        p(-1, 0, 0, 'glass')
        p(0, 0, 0, 'vine[west=true]')
        p(-1, 0, 1, 'oak_fence')
        p(-1, 0, -1, 'oak_leaves[persistent=true]')
    add('glass and leaves behind', none, 4)
    for dx, dy, dz in ((4, 0, 0), (5, 0, 0), (0, 0, 4), (0, 0, 5), (3, 1, 0), (3, 2, 0), (3, -1, 0), (3, -2, 0), (4, 1, 4)):
        t = Tile(11).layer(0, 'stone')
        t.box(2, 1, 1, 2, 9, 15, 'stone').put(3, 5, 5, 'vine[west=true]')
        for i in range(4):
            # Four others whose nearest is that far away: in a row along z, or along x when dz is given.
            ox, oz = (0, i) if not dz else (i, 0)
            t.put(3 + dx + ox, 5 + dy, 5 + dz + oz, 'vine[up=true]').put(3 + dx + ox, 6 + dy, 5 + dz + oz, 'stone')
        lab.add(f'four others at {dx} {dy} {dz}', t, 12)
    run(lab, 512, (4, 4, 8, 16))


def chorus(lab):
    """What one flower does, by its age and by the stem under it, on the ground or in the air."""
    for age in range(5):
        for stem in range(6):
            for ground in (True, False):
                if age > 1 and stem not in (0, 2, 4):
                    continue
                t = Tile(12)
                for px in (0, 8):
                    for pz in (0, 8):
                        x, z = px + 3, pz + 3
                        t.put(x, 1, z, 'end_stone')
                        if ground:
                            for i in range(stem):
                                t.put(x, 2 + i, z, 'chorus_plant[down=true,up=true]')
                            t.put(x, 2 + stem, z, f'chorus_flower[age={age}]')
                        else:
                            t.put(x, 2, z, 'chorus_plant[down=true,up=true]').put(x, 3, z, 'chorus_plant[down=true,east=true]')
                            for i in range(stem):
                                t.put(x + 1, 3 + i, z, f'chorus_plant[up=true,{"west" if i == 0 else "down"}=true]')
                            t.put(x + 1, 3 + stem, z, f'chorus_flower[age={age}]')
                lab.add(f'age {age} stem {stem} {"ground" if ground else "air"}', t, 2, age=age, stem=stem, ground=ground)
    run(lab, 512, (1, 1, 2, 4))


def update(lab):
    """Light a crop needs to stay when a block beside it changes, and what a stem does without its fruit."""
    plants = [(WET, 'wheat[age=1]'), (WET, 'carrots[age=1]'), (WET, 'beetroots[age=1]'), (WET, 'melon_stem[age=1]'),
              (WET, 'attached_pumpkin_stem[facing=north]'), (WET, 'torchflower_crop[age=1]'), (WET, 'pitcher_crop[age=1,half=lower]'),
              ('grass_block', 'sweet_berry_bush[age=1]'), ('soul_sand', 'nether_wart[age=1]'), ('grass_block', 'oak_sapling[stage=0]')]
    made = []
    for level in (0, 5, 6, 7, 8, 9, 10, 11):
        t = Tile(6).layer(0, 'stone').layer(1, 'stone').walls()
        for i, (ground, plant) in enumerate(plants):
            x, z = 2 + 4 * (i % 3), 2 + 3 * (i // 3)
            t.put(x, 1, z, ground).put(x, 2, z, plant).put(x, 3, z, AIR_OR(level))
            if 'attached' in plant:
                t.put(x, 2, z - 1, 'pumpkin')
        made.append(lab.add(f'update {level}', t, 1, stack=10, level=level, plants=[p for _, p in plants]))
    fruit = Tile(6).layer(0, 'stone').layer(1, WET).put(7, 2, 7, 'attached_melon_stem[facing=north]').put(7, 2, 6, 'melon')
    fruit.put(7, 3, 7, LAMP).put(11, 2, 7, 'attached_pumpkin_stem[facing=north]').put(11, 2, 6, 'pumpkin').put(11, 3, 7, LAMP)
    fruit = lab.add('fruit gone', fruit, 1, stack=10)
    kelp = Tile(6).layer(0, 'stone').walls().box(1, 1, 1, 14, 4, 14, WATER).put(5, 1, 5, 'kelp[age=3]').put(9, 1, 9, 'kelp_plant').put(9, 2, 9, 'kelp[age=3]')
    kelp = lab.add('kelp cut', kelp, 1, stack=10)
    time.sleep(5)
    lab.snapshot('0', light=True, speed=0, ticks=0)
    for e in made:
        lab.late(e, 'glass', *[(3 + 4 * (i % 3), 2, 2 + 3 * (i // 3)) for i in range(len(plants))])
    lab.late(fruit, 'air', (7, 2, 6), (11, 2, 6))
    lab.late(kelp, WATER, (9, 2, 9))
    lab.sync()
    lab.snapshot('at once', speed=0, ticks=0)
    for n in (1, 1, 20):
        lab.step(n)
        lab.snapshot(f'after {n} {lab.time()}', speed=0, ticks=n)


def dark(lab):
    """The light the game's own predicate sees under the open sky, by hour and weather."""
    x = lab.add('roof', Tile(8).layer(0, 'stone').box(0, 6, 0, 15, 6, 15, 'stone').box(0, 0, 0, 0, 7, 0, AIR), 1, stack=1)['cx'] * 16
    lab.step(20)
    def light(at):
        for level in range(15, -1, -1):
            test = f'{{condition:"minecraft:location_check",predicate:{{light:{{light:{level}}}}}}}'
            if any('passed' in s for s in lab.ask(f'execute positioned {at} if predicate {test}')):
                return level
    found = {}
    for sky in ('clear', 'rain', 'thunder'):
        lab.ask(f'weather {sky} 1000000')
        lab.step(200)
        rows = []
        for hour in [*range(0, 24000, 1000), *range(11000, 14000, 100), *range(22000, 24000, 100)]:
            lab.ask(f'time set {hour}')
            lab.step(1)
            rows.append((hour, light(f'{x + 8} {Y0 + 40} 8'), light(f'{x + 1} {Y0 + 3} -2')))
        found[sky] = sorted(rows)
    lab.meta['dark'] = found
    lab.write()
    print(found)

def last(lab):
    """What was still open: single woods beside leaves, bone meal with more room, on slopes and under water."""
    woods = ['oak_log', 'stripped_oak_log', 'oak_wood', 'crimson_stem', 'stripped_warped_hyphae', 'mangrove_roots', 'muddy_mangrove_roots',
             'bamboo_block', 'stripped_bamboo_block', 'oak_planks', 'creaking_heart', 'mushroom_stem', 'oak_leaves[distance=1,persistent=true]']
    t = Tile(4).layer(0, 'stone')
    for z in range(len(woods)):
        t.put(5, 2, z + 1, AIR).put(5, 2, z + 1, 'oak_leaves[distance=7,persistent=false]' if z % 2 == 0 else AIR)
        t.put(11, 2, z + 1, 'oak_leaves[distance=7,persistent=false]' if z % 2 else AIR)
    kinds = lab.add('woods', t, 1, stack=4, woods=woods)
    box = 'dispenser[facing=east]{Items:[{Slot:0b,id:"minecraft:bone_meal",count:5}]}'
    triggers = []

    def single(name, t, x, y, z, chunks, **note):
        t.put(x - 1, y, z, box).put(x - 1, y - 1, z, 'stone')
        triggers.append((lab.add(name, t, chunks, **note), (x - 1, y - 1, z)))

    for plant, ground in (('twisting_vines[age=0]', 'stone'), ('twisting_vines[age=23]', 'stone'), ('small_dripleaf', 'clay'),
                          ('bamboo[age=1,leaves=large,stage=0]', 'dirt'), ('bamboo_sapling', 'dirt'),
                          ('oak_sapling[stage=1]', 'dirt'), ('birch_sapling[stage=0]', 'dirt'), ('azalea', 'dirt'), ('brown_mushroom', 'mycelium'),
                          ('red_mushroom', 'mycelium'), ('brown_mushroom', 'dirt'), ('crimson_fungus', 'crimson_nylium'), ('dark_oak_sapling[stage=1]', 'dirt')):
        t = Tile(22).layer(0, 'stone').layer(1, 'stone').box(3, 1, 3, 12, 1, 12, ground).put(8, 2, 8, plant)
        if 'dripleaf' in plant:
            t.put(8, 2, 8, 'small_dripleaf[half=lower]').put(8, 3, 8, 'small_dripleaf[half=upper]')
        if 'large' in plant:
            for y in range(2, 12):
                t.put(8, y, 8, 'bamboo[age=1,leaves=none,stage=0]')
            t.put(8, 11, 8, plant)
        single(f'{plant} on {ground}', t, 8, 2, 8, 12, plant=plant)
    t = Tile(22).layer(21, 'stone').put(8, 20, 8, 'weeping_vines[age=0]')
    single('weeping vines', t, 8, 20, 8, 12, plant='weeping_vines')
    slope = Tile(12).layer(0, 'stone')
    for x in range(16):
        slope.box(x, 1, 0, x, 2 + x // 2, 15, 'grass_block')
    single('grass on a slope', slope, 7, 5, 8, 12)
    steep = Tile(20).layer(0, 'stone')
    for x in range(16):
        steep.box(x, 1, 0, x, 2 + x, 15, 'grass_block')
    single('grass on a steep slope', steep, 7, 9, 8, 12)
    mixed = Tile(8).layer(0, 'stone').layer(1, 'stone').layer(2, 'grass_block')
    for x in range(16):
        for z in range(16):
            if (x + z) % 2:
                mixed.put(x, 3, z, 'short_grass')
    mixed.put(6, 3, 8, AIR).layer(7, LAMP)
    single('grass with short grass', mixed, 7, 2, 8, 6)
    deep = Tile(10).layer(0, 'stone').layer(1, 'dirt').walls().box(1, 2, 1, 14, 9, 14, WATER)
    single('sea floor', deep, 7, 2, 7, 6)
    shallow = Tile(5).layer(0, 'stone').layer(1, 'dirt').walls().box(1, 2, 1, 14, 2, 14, WATER)
    single('shallow water', shallow, 7, 2, 7, 4)
    coral = Tile(6).layer(0, 'stone').layer(1, 'tube_coral_block').walls().box(1, 2, 1, 14, 4, 14, WATER).put(7, 2, 7, 'sea_pickle[pickles=1,waterlogged=true]')
    single('pickle on coral', coral, 7, 2, 7, 8)
    time.sleep(5)
    lab.snapshot('0', speed=0, ticks=0)
    for i, wood in enumerate(woods):
        lab.late(kinds, wood, ((4 if i % 2 == 0 else 10), 2, i + 1))
    lab.step(2)
    for e, cell in triggers:
        lab.late(e, 'redstone_block', cell)
    lab.sync()
    lab.step(10)
    lab.snapshot('1', speed=0, ticks=10)


def crowd(lab):
    """A vine with four others near it: does it still take a second face?"""
    for others in (0, 4):
        t = Tile(9).layer(0, 'stone')
        for dy in range(-3, 1):
            for dz in range(-3, 5):
                t.put(3, 4 + dy, 8 + dz, 'stone')
        t.box(3, 5, 5, 7, 5, 12, 'stone').put(4, 4, 8, 'vine[west=true]')
        for i in range(others):
            t.put(7, 4, 6 + i, 'vine[up=true]')
        lab.add(f'face with {others}', t, 16, others=others)
    run(lab, 512, (4, 4))

def limits(lab):
    """From which size on a falling mob tramples: one scale for each kind, halved again and again. A fall of
    2.5 blocks tramples whenever the mob is big enough, so every step is all or nothing."""
    kinds = ('zombie', 'enderman', 'cow', 'pig', 'spider', 'turtle')
    spots = [(x, z) for x in (3, 7, 11) for z in (3, 7, 11)]
    lab.server.send('time set midnight')
    t = Tile(8).layer(0, 'stone').walls().box(1, 1, 1, 14, 1, 14, DRY)
    place = {k: lab.add(k, t, 1, stack=6) for k in kinds}
    low, high, steps = {k: 0.3 for k in kinds}, {k: 3.0 for k in kinds}, {k: [] for k in kinds}

    def drop(kind, scale, more='', layers=range(6), height=2.5):
        x = place[kind]['cx'] * 16
        for n in layers:
            for dx, dz in spots:
                lab.server.send(f'summon {kind} {x + dx + 0.5} {Y0 + 8 * n + 1.9375 + height} {dz + 0.5} '
                                f'{{Silent:1b,attributes:[{{id:"minecraft:scale",base:{scale}d}}]{more}}}')

    def trampled(kind):
        """How many cells are dirt; they are farmland again afterwards."""
        x, n = place[kind]['cx'] * 16, 0
        for layer in range(6):
            y = Y0 + 8 * layer + 1
            for line in lab.ask(f'fill {x + 1} {y} 1 {x + 14} {y} 14 {DRY} replace dirt'):
                n += next((int(w) for w in line.split() if w.isdigit()), 0) if 'Successfully filled' in line else 0
        return n

    for turn in range(18):
        middle = {k: (low[k] * high[k]) ** 0.5 if turn < 4 else (low[k] + high[k]) / 2 for k in kinds}
        for k in kinds:
            drop(k, middle[k])
        lab.sync()
        lab.step(25)
        lab.server.send('kill @e')
        for k in kinds:
            n = trampled(k)
            steps[k].append((middle[k], n))
            if n * 2 > len(spots) * 6:
                high[k] = middle[k]
            else:
                low[k] = middle[k]
        lab.step(25)
    # The size the game gives a mob of that scale: the edge where its box stops touching a selector's.
    sizes = {}
    for k in kinds:
        x = place[k]['cx'] * 16 + 7.5
        lab.server.send(f'summon {k} {x} {Y0 + 2} 7.5 {{NoAI:1b,NoGravity:1b,attributes:[{{id:"minecraft:scale",base:{high[k]}d}}]}}')
        lab.sync()
        lab.step(3)
        def reach(box):
            a, b = 0.0, 4.0
            for _ in range(16):
                m = (a + b) / 2
                if any('passed' in l for l in lab.ask(f'execute if entity @e[type={k},{box(m)},dx=0,dy=0,dz=0]')):
                    a = m
                else:
                    b = m
            return a
        sizes[k] = {'height': reach(lambda m: f'x={x},y={Y0 + 2 + m},z=7.5'), 'half width': reach(lambda m: f'x={x + m},y={Y0 + 2},z=7.5')}
        lab.server.send('kill @e')
        lab.step(2)
    lab.meta['limits'] = {k: {'never': low[k], 'always': high[k], 'size at always': sizes[k], 'steps': steps[k]} for k in kinds}
    lab.write()
    print(lab.meta['limits'], flush=True)


def details(lab):
    """Vines: which side comes first, whether others stop a second side, and what stands in the way above."""
    def add(name, build, chunks=8):
        t = Tile(9).layer(0, 'stone')
        for px in (0, 8):
            for pz in (0, 8):
                build(lambda dx, dy, dz, s: t.put(px + 3 + dx, 4 + dy, pz + 3 + dz, s))
        lab.add(name, t, chunks)
    def both(p, sides, hold):
        for side in (-1, 1):
            for along in hold(side):
                p(*((along, 0, side) if sides == 'ns' else (side, 0, along)), 'stone')
        p(0, 0, 0, 'vine[north=true,south=true]' if sides == 'ns' else 'vine[east=true,west=true]')
    for sides in ('ns', 'ew'):
        add(f'{sides} both walls', lambda p, sides=sides: both(p, sides, lambda side: (-1, 0, 1)))
        add(f'{sides} both corners', lambda p, sides=sides: both(p, sides, lambda side: (0,)))
        add(f'{sides} wall at -1 and corner at 1', lambda p, sides=sides: both(p, sides, lambda side: (-1, 0, 1) if side < 0 else (0,)))
    for others in (0, 4):
        def corner(p, others=others):
            p(-1, 0, 0, 'stone')
            p(0, 0, 1, 'stone')
            p(0, 0, 0, 'vine[west=true]')
            for i in range(others):
                p(3, 0, -2 + i, 'vine[up=true]')
                p(3, 1, -2 + i, 'stone')
        add(f'second side with {others}', corner)
    for above in ('air', 'vine[west=true]', 'short_grass', 'oak_slab[type=top]', WATER):
        def wall(p, above=above):
            for dy in (-1, 0, 1):
                p(-1, dy, 0, 'stone')
            p(0, 0, 0, 'vine[west=true]')
            p(0, 1, 0, above)
        add(f'above {above}', wall, 12)
    run(lab, 512, (4, 4))

if __name__ == '__main__':
    work, out, which = sys.argv[1], sys.argv[2], sys.argv[3]
    lab = Lab(which, work, out)
    {'rate2': rate, 'soils': soils, 'sky': sky, 'water': water, 'leaves': leaves, 'grass': grass, 'room': room,
     'trample': trample, 'climb': climb, 'meal': meal, 'vines': vines, 'chorus': chorus, 'update': update, 'dark': dark,
     'last': last, 'crowd': crowd, 'limits': limits, 'details': details}[which.split('-')[0]](lab)
    lab.close()
