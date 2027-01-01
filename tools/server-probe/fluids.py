#!/usr/bin/env python3
"""Water and lava beside every block of the real 1.21.11 server, as a black box (no game code is read).

    python3 tools/server-probe/fluids.py <work folder> <out folder> <part> ...     (needs Java 21, numpy, lab.py)

  enter    every block state with water or lava beside it or above it: what is left of it, what it drops, does the fluid pass
  leave    every state that holds water: through which sides it runs out
  many     how many waiting fluids run in one tick
  border   water at the end of the land that is kept loaded, and what the chunk beside it keeps in its file
  fresh    waiting fluids in land the server has just made
Every block is placed `strict` (nobody beside it is told) while the clock stands still."""
import json, os, struct, sys, time, zlib
from lab import Lab, oracle, cells_of
import numpy as np

BOTTOM, TOP = 0, 250


def states(work):
    made = os.path.join(work, 'generated')
    jar, _ = oracle.fetch_jars('1.21.11', work)
    if not os.path.exists(os.path.join(made, 'reports', 'blocks.json')):
        try:
            oracle.run_reports(jar, made)
        except SystemExit:
            pass
    found = []
    for name, block in json.load(open(os.path.join(made, 'reports', 'blocks.json'))).items():
        for state in block['states']:
            given = state.get('properties', {})
            inner = ','.join(f'{k}={given[k]}' for k in sorted(given))
            found.append(name[10:] + (f'[{inner}]' if inner else ''))
    return found


def folder(lab, kind):
    world = os.path.join(lab.root, 'world')
    for path in (os.path.join(world, kind), os.path.join(world, 'dimensions', 'minecraft', 'overworld', kind)):
        if os.path.isdir(path):
            return path
    return None


def save(lab):
    lab.server.send('save-all flush')
    lab.server.wait_for('Saved the game', 900)


class Blocks:
    """The saved blocks of the whole world."""

    def __init__(self, lab):
        save(lab)
        self.chunks = {}
        for cx, cz, nbt in oracle.region_chunks(folder(lab, 'region')):
            found = {}
            for s in nbt.get('sections', []):
                cells, palette = cells_of(s)
                found[s['Y']] = cells, [p.replace('minecraft:', '') for p in palette]
            self.chunks[cx, cz] = found, nbt

    def at(self, x, y, z):
        cells, palette = self.chunks[x >> 4, z >> 4][0][y >> 4]
        return palette[cells[y & 15, z & 15, x & 15]]


def items(lab):
    found = {}
    where = folder(lab, 'entities')
    for cx, cz, nbt in oracle.region_chunks(where) if where else ():
        for e in nbt.get('Entities', []):
            x, y, z = (int(np.floor(v)) for v in e['Pos'])
            what = e.get('Item') or {}
            found.setdefault((x, y, z), []).append([e['id'].replace('minecraft:', ''), what.get('id', '').replace('minecraft:', ''), what.get('count', 0)])
    return found


def prepare(lab, chunks):
    """A solid field of stone, `chunks` wide along x and z."""
    lab.server.send('gamerule max_block_modifications 100000000')
    for cx in range(0, chunks, 8):
        for cz in range(0, chunks, 8):
            lab.server.send(f'forceload add {cx * 16} {cz * 16} {min(cx + 8, chunks) * 16 - 1} {min(cz + 8, chunks) * 16 - 1}')
    for cx in range(chunks):
        for cz in range(chunks):
            while not lab.passes(f'loaded {cx * 16 + 8} 0 {cz * 16 + 8}'):
                time.sleep(0.3)
            lab.server.send(f'fill {cx * 16} {BOTTOM - 1} {cz * 16} {cx * 16 + 15} {TOP} {cz * 16 + 15} stone strict')
    lab.sync()


def places(chunks, sx, sy, sz):
    """Corners of cells of this size."""
    for y in range(BOTTOM, TOP - sy, sy):
        for z in range(0, chunks * 16 - sz, sz):
            for x in range(0, chunks * 16 - sx, sx):
                yield x, y, z


def enter(work, out):
    known = states(work)
    done = {}
    for fluid, ticks in (('water', 11), ('lava', 61)):
        for where in ('side', 'above'):
            lab = Lab(f'enter-{fluid}-{where}', work, out)
            prepare(lab, 8)
            lab.ask('gamerule block_drops true')
            spots = places(8, *((5, 3, 3) if where == 'side' else (3, 5, 3)))
            put = []
            for state in known:
                x, y, z = next(spots)
                a, b, c = ((1, 1, 1), (2, 1, 1), (3, 1, 1)) if where == 'side' else ((1, 3, 1), (1, 2, 1), (1, 1, 1))
                a, b, c = ((x + v[0], y + v[1], z + v[2]) for v in (a, b, c))
                put.append((state, a, b, c))
                lab.server.send('setblock %d %d %d air strict' % c)
                lab.server.send('setblock %d %d %d %s strict' % (*b, state))
            lab.sync()
            before = Blocks(lab)
            for state, a, b, c in put:
                lab.server.send('setblock %d %d %d %s' % (*a, fluid))
            lab.sync()
            placed = Blocks(lab)
            lab.step(ticks)
            after = Blocks(lab)
            dropped = items(lab)
            for state, a, b, c in put:
                things = [e for p in (a, b, c) for e in dropped.get(p, [])]
                now = [after.at(*p) for p in (a, b, c)]
                done.setdefault(state, {})[f'{fluid} {where}'] = [before.at(*b), placed.at(*b), *now, things]
            lab.close()
    with open(os.path.join(out, 'enter.json'), 'w') as f:
        f.write('{\n' + ',\n'.join(f'{json.dumps(k)}:{json.dumps(v, separators=(",", ":"))}' for k, v in done.items()) + '\n}\n')


def floor(work, out):
    """A gap between two sources of water above every state: does a source come?"""
    known, done, put = states(work), {}, []
    lab = Lab('floor', work, out)
    prepare(lab, 8)
    spots = places(8, 5, 3, 3)
    for state in known:
        x, y, z = next(spots)
        put.append((state, (x + 2, y + 2, z + 1), (x + 2, y + 1, z + 1)))
        for dx in (1, 2, 3):
            lab.server.send(f'setblock {x + dx} {y + 2} {z + 1} air strict')
        lab.server.send(f'setblock {x + 2} {y + 1} {z + 1} {state} strict')
    lab.sync()
    for state, (x, y, z), _ in put:
        for dx in (-1, 1):
            lab.server.send(f'setblock {x + dx} {y} {z} water')
    lab.sync()
    lab.step(5)
    now = Blocks(lab)
    for state, gap, below in put:
        done[state] = [now.at(*gap), now.at(*below)]
    lab.close()
    with open(os.path.join(out, 'floor.json'), 'w') as f:
        f.write('{\n' + ',\n'.join(f'{json.dumps(k)}:{json.dumps(v)}' for k, v in done.items()) + '\n}\n')


GROUNDS = ('grass_block', 'farmland[moisture=7]', 'soul_sand', 'sand', 'crimson_nylium', 'end_stone', 'soul_soil', 'water')
PLANTS = ('_sapling', 'attached_', 'azalea', 'beetroots', 'mushroom', 'bush', 'carrots', 'eyeblossom', 'fungus', 'roots', 'fern', 'frogspawn', 'lilac', 'lily', 'propagule', '_stem', 'sprouts',
          'nether_wart', 'peony', 'petals', 'pitcher', 'potatoes', 'grass', 'soul_fire', 'sunflower', 'torchflower', 'wheat', 'wildflowers', 'wither_rose', 'allium', 'bluet', 'orchid', 'cornflower', 'dandelion',
          'tulip', 'daisy', 'poppy', 'small_dripleaf', 'sea_pickle', 'rail', 'hanging')


def plants(work, out):
    """Blocks that stood on the wrong ground in `enter`, with every ground."""
    known = [s for s in states(work) if any(p in s for p in PLANTS) and 'potted' not in s and 'grass_block' not in s and 'waterlogged=true' not in s]
    done = {}
    for fluid, ticks in (('water', 11), ('lava', 61)):
        lab = Lab(f'plants-{fluid}', work, out)
        prepare(lab, 8)
        lab.ask('gamerule block_drops true')
        spots, put = places(8, 5, 3, 3), []
        for state in known:
            for ground in GROUNDS:
                x, y, z = next(spots)
                put.append((state, ground, (x + 1, y + 1, z + 1)))
                lab.server.send(f'setblock {x + 2} {y} {z + 1} {ground} strict')
                lab.server.send(f'setblock {x + 3} {y + 1} {z + 1} air strict')
                lab.server.send(f'setblock {x + 2} {y + 1} {z + 1} {state} strict')
        lab.sync()
        for _, _, a in put:
            lab.server.send('setblock %d %d %d %s' % (*a, fluid))
        lab.sync()
        placed = Blocks(lab)
        lab.step(ticks)
        after, dropped = Blocks(lab), items(lab)
        for state, ground, (x, y, z) in put:
            things = [e for d in range(3) for e in dropped.get((x + d, y, z), [])]
            done.setdefault(state, {})[f'{fluid} {ground}'] = [placed.at(x + 1, y, z), after.at(x + 1, y, z), after.at(x + 2, y, z), things]
        lab.close()
    with open(os.path.join(out, 'plants.json'), 'w') as f:
        f.write('{\n' + ',\n'.join(f'{json.dumps(k)}:{json.dumps(v, separators=(",", ":"))}' for k, v in done.items()) + '\n}\n')


def rest(work, out):
    """Water that stands open after the server was closed and opened: with `strict` nobody asked for it."""
    lab = Lab('rest', work, out)
    lab.ask('forceload add 0 0 15 15')
    while not lab.passes('loaded 8 0 8'):
        time.sleep(0.3)
    found = {}
    lab.ask('fill 4 -58 4 5 -58 5 water strict')
    lab.ask('setblock 11 -58 11 water')
    lab.step(3)

    def look(label):
        now = Blocks(lab)
        sections, nbt = now.chunks[0, 0]
        wet = {}
        for y, (cells, palette) in sections.items():
            for i, p in enumerate(palette):
                if p.startswith('water'):
                    wet[p] = wet.get(p, 0) + int((cells == i).sum())
        found[label] = {'wet': wet, 'fluid_ticks': nbt.get('fluid_ticks')}
    look('before')
    lab.server.stop()
    lab.server = oracle.Server(lab.jar, lab.root)
    lab.server.wait_for('Done (', 300)
    lab.ask('tick freeze')
    while not lab.passes('loaded 8 0 8'):
        time.sleep(0.3)
    look('opened again')
    for n in (1, 1, 1, 5, 40):
        lab.step(n)
        look(f'{n} more ticks')
    lab.ask('setblock 4 -57 4 stone')
    lab.step(5)
    look('touched, 5 ticks')
    lab.close()
    json.dump(found, open(os.path.join(out, 'rest.json'), 'w'), indent=0)


SIDES = {'north': (0, 0, -1), 'south': (0, 0, 1), 'west': (-1, 0, 0), 'east': (1, 0, 0), 'down': (0, -1, 0), 'up': (0, 1, 0)}


def leave(work, out):
    wet = [s for s in states(work) if 'waterlogged=true' in s or s.split('[')[0] in ('kelp', 'kelp_plant', 'seagrass', 'tall_seagrass', 'bubble_column')]
    lab = Lab('leave', work, out)
    prepare(lab, 10)
    spots, put, done = places(10, 4, 4, 4), [], {}
    for state in wet:
        x, y, z = next(spots)
        mid = (x + 2, y + 2, z + 2)
        put.append((state, mid))
        for d in SIDES.values():
            lab.server.send('setblock %d %d %d air strict' % tuple(a + b for a, b in zip(mid, d)))
        lab.server.send('setblock %d %d %d %s strict' % (*mid, state))
    lab.sync()
    for state, (x, y, z) in put:      # one that touches from below the floor's corner tells nobody: ask the block itself
        lab.server.send(f'setblock {x} {y + 1} {z} light[level=0] strict')
        lab.server.send(f'setblock {x} {y + 1} {z} air')
    lab.sync()
    lab.step(11)
    now = Blocks(lab)
    for state, mid in put:
        done[state] = [now.at(*mid)] + [now.at(*(a + b for a, b in zip(mid, d))) for d in SIDES.values()]
    lab.close()
    with open(os.path.join(out, 'leave.json'), 'w') as f:
        f.write('{\n' + ',\n'.join(f'{json.dumps(k)}:{json.dumps(v)}' for k, v in done.items()) + '\n}\n')


def many(work, out):
    lab = Lab('many', work, out)
    prepare(lab, 6)
    layers = 0
    for y in range(BOTTOM + 1, TOP - 2, 2):
        for cx in range(6):
            lab.server.send(f'fill {cx * 16} {y} 0 {cx * 16 + 15} {y} 31 air strict')
        layers += 1
    for y in range(BOTTOM + 2, TOP - 1, 2):
        for cx in range(6):
            lab.server.send(f'fill {cx * 16} {y} 0 {cx * 16 + 15} {y} 31 water')
    lab.sync()
    rows = []
    for ticks in (4, 1, 1, 1, 1, 1, 1, 1):
        began = time.time()
        lab.step(ticks)
        took = time.time() - began
        now = Blocks(lab)
        wet = 0
        for (cx, cz), (sections, _) in now.chunks.items():
            for y, (cells, palette) in sections.items():
                wet += sum(int((cells == i).sum()) for i, p in enumerate(palette) if p == 'water[level=8]')
        rows.append([ticks, wet, round(took, 2)])
    lab.close()
    json.dump({'sources': layers * 96 * 32, 'falling after': rows}, open(os.path.join(out, 'many.json'), 'w'))


def border(work, out):
    lab = Lab('border', work, out)
    lab.ask('forceload add 0 0 15 15')
    while not lab.passes('loaded 8 0 8'):
        time.sleep(0.3)
    found = {}

    def look(label):
        now = Blocks(lab)
        rows = {}
        for (cx, cz), (sections, nbt) in sorted(now.chunks.items()):
            wet = {}
            for y, (cells, palette) in sections.items():
                for i, p in enumerate(palette):
                    if p.startswith('water'):
                        for cy, z, x in np.argwhere(cells == i):
                            wet[f'{cx * 16 + x} {y * 16 + cy} {cz * 16 + z}'] = p
            rows[f'{cx} {cz}'] = {'status': nbt.get('Status'), 'wet': wet, 'fluid_ticks': nbt.get('fluid_ticks'), 'PostProcessing': sum(map(bool, nbt.get('PostProcessing') or []))}
        found[label] = rows

    lab.ask('setblock 13 -63 8 water')
    for n in range(1, 9):
        lab.step(5)
        look(f'{n * 5} ticks')
    lab.ask('forceload add 16 0 31 15')
    time.sleep(3)
    look('the land beside it is kept too')
    for n in range(1, 7):
        lab.step(5)
        look(f'{n * 5} ticks later')
    lab.close()
    json.dump(found, open(os.path.join(out, 'border.json'), 'w'), indent=0)


def fresh(work, out):
    """Vanilla land, frozen from the start."""
    lab = Lab('fresh', work, out, **{'level-type': 'minecraft:normal', 'level-seed': 'mako', 'generate-structures': 'true'})
    for cx in range(-8, 8, 8):
        for cz in range(-8, 8, 8):
            lab.server.send(f'forceload add {cx * 16} {cz * 16} {cx * 16 + 127} {cz * 16 + 127}')
    for cx in range(-8, 8):
        for cz in range(-8, 8):
            while not lab.passes(f'loaded {cx * 16 + 8} 0 {cz * 16 + 8}'):
                time.sleep(0.5)
    lab.sync()
    found = {}

    def look(label):
        now = Blocks(lab)
        rows = {'chunks': 0, 'wet': {}, 'waiting': [], 'post': 0}
        for (cx, cz), (sections, nbt) in now.chunks.items():
            if not (-8 <= cx < 8 and -8 <= cz < 8):
                continue
            rows['chunks'] += 1
            rows['waiting'] += [[t['i'].replace('minecraft:', ''), t['x'], t['y'], t['z'], t['t'], t['p'], now.at(t['x'], t['y'], t['z'])] for t in nbt.get('fluid_ticks') or []]
            rows['post'] += sum(len(p or []) for p in nbt.get('PostProcessing') or [])
            for y, (cells, palette) in sections.items():
                for i, p in enumerate(palette):
                    if p.startswith(('water', 'lava')):
                        rows['wet'][p] = rows['wet'].get(p, 0) + int((cells == i).sum())
        found[label] = rows

    look('made')
    for n in (1, 5, 60, 200, 400):
        lab.step(n)
        look(f'{n} more ticks')
    lab.close()
    json.dump(found, open(os.path.join(out, 'fresh.json'), 'w'))


if __name__ == '__main__':
    os.makedirs(sys.argv[2], exist_ok=True)
    for name in sys.argv[3:]:
        began = time.time()
        globals()[name](sys.argv[1], sys.argv[2])
        print(name, round(time.time() - began), 's', flush=True)
