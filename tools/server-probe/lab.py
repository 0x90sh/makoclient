"""Many small plots on the real 1.21.11 server, left to random ticks, and read back from its save.

An experiment is a tile of 16x16 blocks that is stacked from y -48 up and repeated over some chunks.
Everything is placed while the clock stands still; `step` lets game ticks pass; `snapshot` saves the
world and reads the region files. Only the server's console and its saved files are used."""
import json, os, shutil, sys, time
import numpy as np
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'worldgen-oracle'))
import oracle

Y0, Y1 = -48, 304          # sections -3..18
AIR = 'air'


class Tile:
    """cells[y][z][x] of block states as the console takes them."""

    def __init__(self, height, fill=AIR):
        self.h = height
        self.cells = [[[fill] * 16 for _ in range(16)] for _ in range(height)]
        self.late = []     # (x, y, z, state): placed last, in this order, with updates

    def layer(self, y, state):
        self.box(0, y, 0, 15, y, 15, state)
        return self

    def box(self, x0, y0, z0, x1, y1, z1, state):
        for y in range(y0, y1 + 1):
            for z in range(z0, z1 + 1):
                for x in range(x0, x1 + 1):
                    self.cells[y][z][x] = state
        return self

    def put(self, x, y, z, state):
        self.cells[y][z][x] = state
        return self

    def walls(self, state='stone'):
        for y in range(self.h):
            for i in range(16):
                for x, z in ((i, 0), (i, 15), (0, i), (15, i)):
                    self.cells[y][z][x] = state
        return self

    def commands(self, bx, by, bz):
        """Rows of equal blocks, equal rows taken together, from the bottom up."""
        for y in range(self.h):
            rows = self.cells[y]
            z = 0
            while z < 16:
                end = z
                while end < 15 and rows[end + 1] == rows[z]:
                    end += 1
                x = 0
                while x < 16:
                    to = x
                    while to < 15 and rows[z][to + 1] == rows[z][x]:
                        to += 1
                    if rows[z][x] != AIR:
                        yield (f'fill {bx + x} {by + y} {bz + z} {bx + to} {by + y} {bz + end} '
                               f'{rows[z][x]} strict')
                    x = to + 1
                z = end + 1


class Lab:
    def __init__(self, name, work, out, biome='minecraft:plains', **props):
        self.name, self.out = name, out
        os.makedirs(out, exist_ok=True)
        self.jar, _ = oracle.fetch_jars('1.21.11', work)
        self.root = os.path.join(work, name)
        shutil.rmtree(self.root, ignore_errors=True)
        os.makedirs(self.root)
        with open(os.path.join(self.root, 'eula.txt'), 'w') as f:
            f.write('eula=true\n')
        flat = {'layers': [{'block': 'minecraft:bedrock', 'height': 1}], 'biome': biome, 'features': False,
                'lakes': False, 'structure_overrides': []}
        values = {'level-name': 'world', 'online-mode': 'false', 'view-distance': '4', 'simulation-distance': '4',
                  'server-port': str(25600 + sum(map(ord, name)) % 300), 'level-seed': '1',
                  'level-type': 'minecraft:flat', 'generator-settings': json.dumps(flat).replace(':', '\\:'),
                  'pause-when-empty-seconds': '-1', 'generate-structures': 'false', 'max-tick-time': '-1',
                  'function-permission-level': '4', **props}
        with open(os.path.join(self.root, 'server.properties'), 'w') as f:
            f.writelines(f'{k}={v}\n' for k, v in values.items())
        self.errors, self.marks, self.exps, self.palette, self.index = [], 0, [], [], {}
        self.meta = {'experiments': {}, 'snapshots': []}
        self.server = oracle.Server(self.jar, self.root)
        self.server.wait_for('Done (', 300)
        self.next_chunk = 0
        for c in ('tick freeze', 'tick rate 10000', 'difficulty easy',
                  'gamerule max_block_modifications 10000000', 'gamerule advance_time false',
                  'gamerule advance_weather false', 'gamerule spawn_mobs false', 'gamerule random_tick_speed 0',
                  'gamerule block_drops false', 'time set noon', 'weather clear 1000000'):
            self.server.send(c)
        print(self.sync(), flush=True)

    def sync(self, limit=900):
        """Waits until the server has worked off every command, and returns what it said."""
        self.marks += 1
        mark = f'mark{self.marks}.'
        self.server.send(f'say {mark}')
        said, end = [], time.time() + limit
        while time.time() < end:
            try:
                line = self.server.lines.get(timeout=1).rstrip()
            except oracle.queue.Empty:
                if self.server.proc.poll() is not None:
                    raise SystemExit('the server is gone')
                continue
            if mark in line:
                bad = [s for s in said if 'HERE]' in s or 'not loaded' in s or 'Unknown' in s or 'Incorrect' in s]
                if bad:
                    self.errors += bad[:20]
                    print('ERROR', bad[:5], flush=True)
                return said
            said.append(line.split('] ', 1)[-1].split(']: ', 1)[-1])
        raise SystemExit('the server does not answer')

    def ask(self, command):
        self.server.send(command)
        return self.sync()

    def passes(self, condition):
        return any('passed' in s for s in self.ask(f'execute if {condition}'))

    def add(self, name, tile, chunks=1, stack=None, **note):
        """Claims chunks along x, one free chunk after each experiment."""
        stack = stack or (Y1 - Y0) // tile.h
        exp = {'name': name, 'cx': self.next_chunk, 'chunks': chunks, 'h': tile.h, 'stack': stack, **note}
        self.next_chunk += chunks + 1
        self.exps.append(exp)
        self.meta['experiments'][name] = exp
        x = exp['cx'] * 16
        self.server.send(f'forceload add {x} 0 {x + chunks * 16 - 1} 15')
        while not all(self.passes(f'loaded {x + i * 16 + 8} 0 8') for i in range(chunks)):
            time.sleep(0.5)
        for c in tile.commands(x, Y0, 0):
            self.server.send(c)
        have = 1
        while have < stack:
            more = min(have, stack - have)
            self.server.send(f'clone {x} {Y0} 0 {x + 15} {Y0 + more * tile.h - 1} 15 '
                             f'{x} {Y0 + have * tile.h} 0 strict replace force')
            have += more
        have = 1
        while have < chunks:
            more = min(have, chunks - have)
            self.server.send(f'clone {x} {Y0} 0 {x + more * 16 - 1} {Y0 + stack * tile.h - 1} 15 '
                             f'{x + have * 16} {Y0} 0 strict replace force')
            have += more
        self.sync()
        return exp

    def late(self, exp, state, *cells, strict=''):
        """Puts a block into the same cells of every tile; with updates unless `strict`."""
        for i in range(exp['chunks']):
            for n in range(exp['stack']):
                for x, y, z in cells:
                    self.server.send(f"setblock {(exp['cx'] + i) * 16 + x} {Y0 + n * exp['h'] + y} {z} {state} {strict}".rstrip())

    def time(self):
        for line in self.ask('time query gametime'):
            if 'time is' in line.lower():
                return int(line.split()[-1])
        raise SystemExit('no game time')

    def step(self, ticks, limit=3000):
        start, end = self.time(), time.time() + limit
        self.ask(f'tick step {ticks}')
        while self.time() < start + ticks:
            if time.time() > end:
                raise SystemExit('the ticks never end')
            time.sleep(0.2)
        got = self.time() - start
        if got != ticks:
            self.errors.append(f'{got} ticks instead of {ticks}')

    def snapshot(self, label, light=False, **note):
        self.server.send('save-all flush')
        self.server.wait_for('Saved the game', 900)
        want = {}
        for e in self.exps:
            for i in range(e['chunks']):
                want[(e['cx'] + i, 0)] = (e['name'], i)
        found = {e['name']: np.zeros((e['chunks'], Y1 - Y0, 16, 16), np.uint16) for e in self.exps}
        lit = {e['name']: np.zeros((2, e['chunks'], Y1 - Y0, 16, 16), np.uint8) for e in self.exps} if light else {}
        seen, left = 0, {}
        for cx, cz, nbt in oracle.region_chunks(self.region()):
            if (cx, cz) not in want:
                continue
            seen += 1
            name, i = want[(cx, cz)]
            for b in nbt.get('block_entities', []):
                if b.get('id') == 'minecraft:dispenser':
                    left.setdefault(name, []).append([i, b['x'] & 15, b['y'] - Y0, b['z'] & 15,
                                                      sum(s.get('count', 1) for s in b.get('Items', []))])
            for s in nbt.get('sections', []):
                at = s['Y'] * 16 - Y0
                if not 0 <= at < Y1 - Y0:
                    continue
                cells, palette = cells_of(s)
                table = np.array([self.number(p) for p in palette], np.uint16)
                found[name][i, at:at + 16] = table[cells]
                for k, key in enumerate(('BlockLight', 'SkyLight')):
                    if light and key in s:
                        raw = np.frombuffer(s[key], np.uint8)
                        lit[name][k, i, at:at + 16] = np.stack([raw & 15, raw >> 4], 1).reshape(16, 16, 16)
        if seen != len(want):
            self.errors.append(f'{label}: {seen} of {len(want)} chunks')
        np.savez_compressed(os.path.join(self.out, f'{self.name}-{label}.npz'), **found,
                            **{'light ' + k: v for k, v in lit.items()})
        if left:
            with open(os.path.join(self.out, f'{self.name}-{label}-dispensers.json'), 'w') as f:
                json.dump(left, f)
        self.meta['snapshots'].append({'label': label, 'gametime': self.time(), **note})
        self.write()
        print(f'{self.name} {label} {seen} chunks', flush=True)
        return found

    def region(self):
        world = os.path.join(self.root, 'world')
        for path in (os.path.join(world, 'region'), os.path.join(world, 'dimensions', 'minecraft', 'overworld', 'region')):
            if os.path.isdir(path):
                return path
        raise SystemExit(str([d for d, _, _ in os.walk(world)]))

    def number(self, state):
        state = state.replace('minecraft:', '')
        if state not in self.index:
            self.index[state] = len(self.palette)
            self.palette.append(state)
        return self.index[state]

    def write(self):
        with open(os.path.join(self.out, f'{self.name}.json'), 'w') as f:
            json.dump({**self.meta, 'palette': self.palette, 'errors': self.errors}, f)

    def close(self):
        self.write()
        self.server.stop()
        shutil.copy(os.path.join(self.root, 'server.log'), os.path.join(self.out, f'{self.name}.log'))


def cells_of(section):
    states = section.get('block_states') or {}
    palette = [oracle.state_string(e) for e in states.get('palette', [{'Name': 'minecraft:air'}])]
    data = states.get('data')
    if not data or len(palette) == 1:
        return np.zeros((16, 16, 16), np.int64), palette
    bits = max(4, (len(palette) - 1).bit_length())
    words = np.array(data, np.uint64)
    per = 64 // bits
    out = np.stack([(words >> np.uint64(k * bits)) & np.uint64((1 << bits) - 1) for k in range(per)], 1)
    return out.reshape(-1)[:4096].astype(np.int64).reshape(16, 16, 16), palette
