"""Writes the scenes that ask the real 1.21.11 server about every block of the game at once, and `index.json` beside
them, which says what stands where:

    python3 tables.py <blocks.json> <folder of scenes>

A scene `*_build` sets everything up with commands that tell nobody (`strict`), the one after it changes one side
of everything and writes the block log. `table_sides`: every block, in every way it can be turned, with one of its
six neighbours gone, and standing in the air with a cobweb coming to one side. `sweep_*`: about 130 blocks whose
one neighbour becomes each of 2,052 others. Record them with `oracle-traces.yml` (about 10 minutes, 50 MB a file),
then run `reduce.py`. The scenes are 1.5 MB, so they are not committed.
"""
import json, os, sys
from lists import *
OUT = sys.argv[2]
os.makedirs(OUT, exist_ok=True)
def b(a, z, s): return {"from": a, "to": z, "state": "minecraft:" + s}
def write(number, d):
    def dump(v, ind=1):
        if isinstance(v, dict) and ind < 3:
            return '{\n' + ',\n'.join(' ' * ind + json.dumps(k) + ': ' + dump(x, ind + 1) for k, x in v.items()) + '\n' + ' ' * (ind - 1) + '}'
        if isinstance(v, list) and v and isinstance(v[0], dict):
            return '[\n' + ',\n'.join(' ' * ind + json.dumps(x) for x in v) + '\n' + ' ' * (ind - 1) + ']'
        return json.dumps(v)
    open(f'{OUT}/{number:02d}_{d["name"]}.json', 'w', newline='\n').write(dump(d) + '\n')
def plain(number, name, events, ticks):
    write(number, {"name": name, "loose": True, "creative": True, "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0}, "settle": 20,
        "blocks": [b([-3, 3, -3], [3, 3, 3], 'stone')], "events": [{"tick": t, "commands": c} for t, c in events], "steps": [{"ticks": ticks, "keys": ""}]})
# ---- tables ---------------------------------------------------------------------------------------------------
RULES = ['gamerule random_tick_speed 0', 'gamerule send_command_feedback false', 'gamerule log_admin_commands false', 'gamerule max_block_modifications 2147483647']
index = {}
def spread(commands, first, each=400): return [(first + i, commands[k:k + each]) for i, k in enumerate(range(0, len(commands), each))]
def dots(x0, y, z0, wide, deep, dx, dz, state):
    """One block at every place of a plate."""
    out, n = [f'setblock {x0} {y} {z0} {state} strict'], 1
    while n < wide:
        k = min(n, wide - n); out.append(f'clone {x0} {y} {z0} {x0 + (k - 1) * dx} {y} {z0} {x0 + n * dx} {y} {z0} strict'); n += k
    n, x1 = 1, x0 + (wide - 1) * dx
    while n < deep:
        k = min(n, deep - n); out.append(f'clone {x0} {y} {z0} {x1} {y} {z0 + (k - 1) * dz} {x0} {y} {z0 + n * dz} strict'); n += k
    return out

T = [(n, s) for n, s in tested() if n not in ('fire', 'soul_fire')]
WIDE, DEEP, X0, Z0 = 31, 30, -46, 9
X1, Z1 = X0 + 3 * (WIDE - 1), Z0 + 3 * (DEEP - 1)
LEVELS = -(-len(T) // (WIDE * DEEP))
SOILS = {'farmland': {'wheat', 'carrots', 'potatoes', 'beetroots', 'torchflower_crop', 'pitcher_crop', 'melon_stem', 'pumpkin_stem', 'attached_melon_stem', 'attached_pumpkin_stem'},
         'soul_sand': {'nether_wart'}, 'sand': {'cactus'}, 'end_stone': {'chorus_plant', 'chorus_flower'}, 'warped_nylium': {'crimson_fungus', 'warped_fungus', 'crimson_roots', 'warped_roots', 'nether_sprouts'},
         'mycelium': {'red_mushroom', 'brown_mushroom'}, 'clay': {'small_dripleaf', 'big_dripleaf', 'big_dripleaf_stem'}, 'ice': {'lily_pad', 'frogspawn'},
         'dirt': {'short_grass', 'fern', 'bush', 'firefly_bush', 'tall_grass', 'large_fern', 'sunflower', 'lilac', 'rose_bush', 'peony', 'pitcher_plant', 'dandelion', 'golden_dandelion', 'open_eyeblossom', 'closed_eyeblossom',
                  'poppy', 'blue_orchid', 'allium', 'azure_bluet', 'red_tulip', 'orange_tulip', 'white_tulip', 'pink_tulip', 'oxeye_daisy', 'cornflower', 'lily_of_the_valley', 'torchflower', 'pink_petals', 'wildflowers',
                  'sweet_berry_bush', 'wither_rose', 'azalea', 'flowering_azalea', 'mangrove_propagule', 'dead_bush', 'short_dry_grass', 'tall_dry_grass', 'bamboo', 'bamboo_sapling', *[n for n in B if n.endswith('_sapling')]}}
SOIL = {n: soil for soil, names in SOILS.items() for n in names}
def place(i): return X0 + 3 * (i % WIDE), Z0 + 3 * (i // WIDE % DEEP), i // (WIDE * DEEP)
side = {'down': (0, -1, 0), 'up': (0, 1, 0), 'north': (0, 0, -1), 'south': (0, 0, 1), 'west': (-1, 0, 0), 'east': (1, 0, 0)}
build = [*RULES, f'forceload add {X0 - 4} {Z0 - 4} {X1 + 4} {Z1 + 4}']
# The plates: 4 (below and block), glass, light, cobweb.
base = 4
for i, (n, s) in enumerate(T):
    x, z, l = place(i)
    build += [f'setblock {x} {base + 3 * l} {z} {SOIL.get(n, "stone")} strict', f'setblock {x} {base + 3 * l + 1} {z} {text(n, s)} strict']
kinds = base + 3 * LEVELS + 1
G, L, C = kinds, kinds + 1, kinds + 2
for y, s in ((G, 'glass'), (L, 'light[level=12]'), (C, 'cobweb')): build += dots(X0, y, Z0, WIDE, DEEP, 3, 3, s)
def plate(y, to, dx, dz, way='strict', deep=1): return f'clone {X0} {y} {Z0} {X1} {y + deep - 1} {Z1} {X0 + dx} {to} {Z0 + dz} {way} masked'
rigs, y = [], C + 4
acts = {'sides': [], 'hanging': []}
for scene_, d in [(k, d) for k in acts for d in side]:
    dx, dy, dz = side[d]
    for l in range(LEVELS):
        # y is the height of the tested block.
        if scene_ == 'sides':
            build += [plate(base + 3 * l, y - 1, 0, 0, deep=2)] + [plate(G, y + b_, a, c) for k, (a, b_, c) in side.items() if k != 'down']
            lx = -1 if d == 'east' else 1
            build += [plate(L, y, lx, 1)]
            if dy: acts[scene_].append([f'fill {X0} {y + dy} {Z0} {X1} {y + dy} {Z1} air'])
            elif dx: acts[scene_].append([f'fill {X0 + 3 * k + dx} {y} {Z0} {X0 + 3 * k + dx} {y} {Z1} air' for k in range(WIDE)])
            else: acts[scene_].append([f'fill {X0} {y} {Z0 + 3 * k + dz} {X1} {y} {Z0 + 3 * k + dz} air' for k in range(DEEP)])
        else:
            build += [plate(base + 3 * l + 1, y, 0, 0), plate(L, y, 1, 1)]
            acts[scene_].append([plate(C, y + dy, dx, dz, 'replace').replace(' replace masked', ' masked')])
        rigs.append([scene_, d, l, y]); y += 3
        if scene_ == 'hanging': y += 1
# What falls has no place among the floating ones.
for s_, d, l, yy in rigs:
    if s_ == 'hanging':
        build += [f'setblock {place(i)[0]} {yy} {place(i)[1]} air strict' for i, (n, s) in enumerate(T) if n in FALL and place(i)[2] == l]
TOP = y
plan = spread(build, 20)
plain(20, 'table_build', plan, plan[-1][0] + 300)
LOGBOX = [X0 - 2, C + 2, Z0 - 2, X1 + 2, TOP, Z1 + 2]
lines = [(5 + i, c) for i, c in enumerate([*acts['sides'], *acts['hanging']])]
def table(number, name, box, ticks, at, before, cleanup):
    write(number, {"name": name, "loose": True, "creative": True, "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0}, "settle": 20,
        "blocks": [b([-3, 3, -3], [3, 3, 3], 'stone')], "block_log": {"box": box, "ticks": ticks, "updates": False, "random_tick_speed": 0, "at": [{"tick": t, "commands": c} for t, c in at]},
        "cleanup": cleanup, "steps": [{"ticks": ticks + 5, "keys": ""}]})
WIPE = lambda top: ['kill @e[type=!minecraft:player]', *[f'fill -50 {y} 5 50 {min(y + 31, top, 319)} 100 air strict' for y in range(4, top, 32)]]
table(21, 'table_sides', LOGBOX, 200, [*lines, (80, ['kill @e[type=item]'])], [], WIPE(TOP + 4))
index['tested'] = [text(n, s) for n, s in T]
index['below'] = [SOIL.get(n, 'stone') for n, s in T]
index['rigs'] = rigs
index['grid'] = dict(wide=WIDE, deep=DEEP, x0=X0, z0=Z0, step=[3, 3])

N = [('air', {}), *neighbours()]
# side, name, support it stands with, block, other cells of the same thing (offset, state)
KINDS = []
def k(side_, state, support, *more): KINDS.append((side_, state, support, more))
for s, g in [('short_grass', 'dirt'), ('oak_sapling', 'dirt'), ('pink_petals', 'dirt'), ('sweet_berry_bush', 'dirt'), ('wither_rose', 'dirt'), ('azalea', 'dirt'), ('mangrove_propagule', 'dirt'), ('crimson_fungus', 'dirt'),
             ('crimson_roots', 'dirt'), ('dead_bush', 'sand'), ('short_dry_grass', 'sand'), ('wheat', 'farmland'), ('pumpkin_stem', 'farmland'), ('attached_pumpkin_stem[facing=north]', 'farmland'), ('torchflower_crop', 'farmland'),
             ('nether_wart', 'soul_sand'), ('sea_pickle[waterlogged=false]', 'stone'), ('leaf_litter', 'stone'), ('cactus_flower', 'stone'), ('snow', 'stone'), ('redstone_wire', 'stone'), ('repeater', 'stone'), ('comparator', 'stone'),
             ('rail', 'stone'), ('powered_rail', 'stone'), ('torch', 'stone'), ('redstone_torch', 'stone'), ('oak_pressure_plate', 'stone'), ('oak_sign', 'stone'), ('white_banner', 'stone'), ('cake', 'stone'), ('candle', 'stone'), ('candle_cake', 'stone'),
             ('lantern', 'stone'), ('white_carpet', 'stone'), ('moss_carpet', 'stone'), ('pale_moss_carpet[bottom=true]', 'stone'), ('tube_coral[waterlogged=false]', 'stone'), ('dead_tube_coral_fan[waterlogged=false]', 'stone'), ('brown_mushroom', 'mycelium'),
             ('bamboo', 'dirt'), ('bamboo_sapling', 'dirt'), ('sugar_cane', 'dirt'), ('cactus', 'sand'), ('big_dripleaf', 'clay'), ('big_dripleaf_stem', 'clay'), ('twisting_vines', 'stone'), ('twisting_vines_plant', 'stone'),
             ('pointed_dripstone[vertical_direction=up]', 'stone'), ('scaffolding[distance=0]', 'stone'), ('chorus_flower', 'end_stone'), ('chorus_plant[down=true]', 'end_stone'), ('bell[attachment=floor]', 'stone'), ('lever[face=floor]', 'stone'),
             ('oak_button[face=floor]', 'stone'), ('glow_lichen[down=true]', 'stone'), ('sculk_vein[down=true]', 'stone'), ('amethyst_cluster[facing=up]', 'stone'), ('lily_pad', 'ice'), ('turtle_egg', 'sand'), ('flower_pot', 'stone'), ('skeleton_skull', 'stone'),
             ('campfire', 'stone'), ('note_block', 'stone'), ('dried_ghast', 'stone'), ('tripwire', 'stone'), ('oak_fence', 'stone'), ('tube_coral_wall_fan[facing=north,waterlogged=false]', 'stone')]:
    k('down', s, g)
for n, g in (('tall_grass', 'dirt'), ('oak_door', 'stone'), ('small_dripleaf', 'clay'), ('pitcher_plant', 'dirt')):
    k('down', f'{n}[half=lower]', g, ((0, 1, 0), f'{n}[half=upper]'))
for s in ['hanging_roots', 'weeping_vines', 'weeping_vines_plant', 'cave_vines', 'pale_hanging_moss', 'spore_blossom', 'lantern[hanging=true]', 'oak_hanging_sign[attached=false]', 'oak_hanging_sign[attached=true]',
          'pointed_dripstone[vertical_direction=down]', 'mangrove_propagule[hanging=true]', 'bell[attachment=ceiling]', 'lever[face=ceiling]', 'oak_button[face=ceiling]', 'glow_lichen[up=true]', 'vine[up=true]', 'vine[south=true]',
          'note_block', 'grass_block', 'cobblestone_wall[east=low,west=low,up=false]', 'cobblestone_wall[north=low]', 'farmland', 'dirt_path', 'snow', 'cactus', 'redstone_wire', 'sea_pickle[waterlogged=false]', 'beehive']:
    k('up', s, 'stone')
for s in ['wall_torch[facing=south]', 'redstone_wall_torch[facing=south]', 'ladder[facing=south]', 'tripwire_hook[facing=south]', 'lever[face=wall,facing=south]', 'oak_button[face=wall,facing=south]', 'cocoa[facing=north]', 'oak_wall_sign[facing=south]',
          'white_wall_banner[facing=south]', 'dead_tube_coral_wall_fan[facing=south,waterlogged=false]', 'glow_lichen[north=true]', 'vine[north=true]', 'bell[attachment=single_wall,facing=north]', 'bell[attachment=double_wall,facing=north]', 'amethyst_cluster[facing=south]', 'skeleton_wall_skull[facing=south]',
          'oak_wall_hanging_sign[facing=east]', 'oak_fence[north=true]', 'nether_brick_fence[north=true]', 'glass_pane[north=true]', 'iron_bars[north=true]', 'cobblestone_wall[north=low,up=true]', 'tripwire', 'pale_moss_carpet[bottom=true,north=low]',
          'oak_fence_gate[facing=east]', 'oak_stairs[facing=north]', 'oak_stairs[facing=south]', 'redstone_wire', 'chorus_plant[north=true]', 'cactus', 'attached_pumpkin_stem[facing=north]', 'red_mushroom_block', 'chest[type=left,facing=east]', 'chest[type=right,facing=east]', 'oak_shelf', 'scaffolding[distance=1]']:
    k('north', s, 'jungle_log' if s.startswith('cocoa') else 'stone')
NW, ND, NX, NZ = 36, 29, -36, 8
NX1, NZ1 = NX + 2 * (NW - 1), NZ + 3 * (ND - 1)
NL = -(-len(N) // (NW * ND))
def nplace(i): return NX + 2 * (i % NW), NZ + 3 * (i // NW % ND), i // (NW * ND)
def nplate(y, to, dz=0, way='strict masked', deep=1): return f'clone {NX} {y} {NZ} {NX1} {y + deep - 1} {NZ1} {NX} {to} {NZ + dz} {way}'.rstrip()
def nfill(y, state, dz=0): return f'fill {NX} {y} {NZ + dz} {NX1} {y} {NZ1 + dz} {state} replace stone strict'
index['neighbours'] = [text(n, s) for n, s in N]
index['neighbour_grid'] = dict(wide=NW, deep=ND, x0=NX, z0=NZ, step=[2, 3])
index['kinds'] = []
TEMPLATES = 4 + 2 * NL + 2
HIGH = 5
each = (310 - TEMPLATES) // (HIGH * NL)
parts_ = [KINDS[i:i + each] for i in range(0, len(KINDS), each)]
number = 22
for p, group in enumerate(parts_):
    build = [*RULES, 'gamerule block_drops false', f'forceload add {NX - 4} {NZ - 4} {NX1 + 4} {NZ1 + 4}']
    for i, (n, s) in enumerate(N):
        x, z, l = nplace(i)
        if n != 'air': build.append(f'setblock {x} {4 + 2 * l} {z} {text(n, s)} strict')
    D = 4 + 2 * NL
    build += dots(NX, D, NZ, NW, ND, 2, 3, 'stone')
    act, y = [], TEMPLATES
    # First the neighbours alone: which of them don't stay by themselves.
    for side_, state, support, more in group + [('down', None, 'stone', ())]:
        for l in range(NL):
            # y floor, then the cell of the neighbour, the block and what belongs to it.
            n_y, s_y, dz = {'down': (y + 1, y + 2, 0), 'up': (y + 2, y + 1, 0), 'north': (y + 1, y + 1, -1)}[side_]
            if side_ != 'up': build.append(f'fill {NX - 1} {y} {NZ - 2} {NX1 + 1} {y} {NZ1 + 1} stone strict')
            if state:
                build += [nplate(D, s_y), nfill(s_y, state)] if state != 'stone' else []
                for (ox, oy, oz), other in more: build += [nplate(D, s_y + oy), nfill(s_y + oy, other)]
            if support == 'stone': build.append(nplate(D, n_y, dz))
            else: build += [nplate(D, n_y, dz), nfill(n_y, support, dz)]
            if side_ != 'north': act.append([nplate(4 + 2 * l, n_y, dz, 'replace')])
            # Beside the block only the rows of the neighbours may be written.
            else: act.append([f'clone {NX} {4 + 2 * l} {NZ + 3 * r} {NX1} {4 + 2 * l} {NZ + 3 * r} {NX} {n_y} {NZ + 3 * r + dz} replace' for r in range(ND)])
            if support == 'farmland': build += [f'clone {NX} {D} {NZ} {NX1} {D} {NZ1} {NX + 1} {s_y + 1} {NZ} strict masked', f'fill {NX + 1} {s_y + 1} {NZ} {NX1 + 1} {s_y + 1} {NZ1} light[level=12] replace stone strict']
            index['kinds'].append([number + 1, side_, state, support, l, s_y, n_y, dz])
            y += HIGH
    plan = spread(build, 20)
    plain(number, f'sweep_{p}_build', plan, plan[-1][0] + 300)
    top = y
    table(number + 1, f'sweep_{p}', [NX - 2, TEMPLATES, NZ - 3, NX1 + 2, top, NZ1 + 2], 60 + len(act), [(5 + i, c) for i, c in enumerate(act)], [], [*WIPE(top + 4), 'gamerule block_drops true'])
    number += 2
json.dump(index, open(os.path.join(os.path.dirname(OUT.rstrip('/')), 'index.json'), 'w'))
print(len(T), 'tested', LEVELS, 'levels, top', TOP, '|', len(N), 'neighbours', NL, 'levels', len(KINDS), 'kinds', len(parts_), 'scenes', each)
