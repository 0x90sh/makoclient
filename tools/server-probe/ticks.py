"""Asks the real 1.21.11 server what happens to waiting block ticks when chunks unload and the world is closed.

Only the server's console and its saved files are used. `python3 ticks.py WORK OUT`."""
import json, os, shutil, sys, time
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'worldgen-oracle'))
import oracle

WORK, OUT = sys.argv[1:3]
os.makedirs(OUT, exist_ok=True); os.makedirs(WORK, exist_ok=True)
COLOURS = 'white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black'.split()
result = {}


class Lab:
    def __init__(self, name):
        self.jar, _ = oracle.fetch_jars('1.21.11', WORK)
        self.root = os.path.join(WORK, name)
        shutil.rmtree(self.root, ignore_errors=True)
        pack = os.path.join(self.root, 'world', 'datapacks', 'still', 'data')
        os.makedirs(os.path.join(pack, 'minecraft', 'tags', 'function')); os.makedirs(os.path.join(pack, 'still', 'function'))
        open(os.path.join(self.root, 'world', 'datapacks', 'still', 'pack.mcmeta'), 'w').write(
            json.dumps({'pack': {'description': 'x', 'min_format': 94, 'max_format': 94, 'pack_format': 94}}))
        open(os.path.join(pack, 'minecraft', 'tags', 'function', 'load.json'), 'w').write('{"values":["still:still"]}')
        open(os.path.join(pack, 'still', 'function', 'still.mcfunction'), 'w').write('tick freeze\n')
        open(os.path.join(self.root, 'eula.txt'), 'w').write('eula=true\n')
        flat = {'layers': [{'block': 'minecraft:bedrock', 'height': 1}, {'block': 'minecraft:stone', 'height': 3}],
                'biome': 'minecraft:plains', 'features': False, 'lakes': False, 'structure_overrides': []}
        props = {'level-name': 'world', 'online-mode': 'false', 'view-distance': '4', 'simulation-distance': '4',
                 'server-port': '25611', 'level-seed': '1', 'level-type': 'minecraft:flat',
                 'generator-settings': json.dumps(flat).replace(':', '\\:'), 'pause-when-empty-seconds': '-1',
                 'generate-structures': 'false', 'max-tick-time': '-1', 'function-permission-level': '4'}
        open(os.path.join(self.root, 'server.properties'), 'w').writelines(f'{k}={v}\n' for k, v in props.items())
        self.marks = 0
        self.log = []
        self.start()
        for c in ('gamerule advance_time false', 'gamerule advance_weather false', 'gamerule spawn_mobs false',
                  'gamerule random_tick_speed 0', 'difficulty easy'):
            self.ask(c)

    def start(self):
        self.server = oracle.Server(self.jar, self.root)
        self.server.wait_for('Done (', 300)

    def ask(self, command):
        self.marks += 1
        mark = f'mark{self.marks}.'
        self.server.send(command); self.server.send(f'say {mark}')
        said, end = [], time.time() + 300
        while time.time() < end:
            try:
                line = self.server.lines.get(timeout=1).rstrip()
            except oracle.queue.Empty:
                if self.server.proc.poll() is not None: raise SystemExit('the server is gone')
                continue
            if mark in line:
                self.log.append([command, said])
                return said
            said.append(line.split(']: ', 1)[-1])
        raise SystemExit('no answer')

    def time(self):
        return int(next(s for s in self.ask('time query gametime') if 'time is' in s.lower()).split()[-1])

    def step(self, n):
        start = self.time(); self.ask(f'tick step {n}')
        end = time.time() + 120
        while self.time() < start + n:
            if time.time() > end: raise SystemExit('no ticks')
            time.sleep(0.05)
        return self.time() - start

    def has(self, x, y, z, state):
        return any('passed' in s for s in self.ask(f'execute if block {x} {y} {z} {state}'))

    def loaded(self, cx, cz):
        return any('passed' in s for s in self.ask(f'execute if loaded {cx*16+8} 0 {cz*16+8}'))

    def force(self, *chunks):
        for cx, cz in chunks:
            self.ask(f'forceload add {cx*16} {cz*16}')
        for cx, cz in chunks:
            while not self.loaded(cx, cz): time.sleep(0.2)
        time.sleep(1)

    def falling(self):
        said = self.ask('execute as @e[type=falling_block,sort=arbitrary] run data get entity @s BlockState.Name')
        return [s.split('"')[1].replace('minecraft:', '').replace('_concrete_powder', '') for s in said if '"' in s]

    def chunks(self):
        self.server.send('save-all flush'); self.server.wait_for('Saved the game', 300)
        world = os.path.join(self.root, 'world')
        for path in (os.path.join(world, 'region'), os.path.join(world, 'dimensions', 'minecraft', 'overworld', 'region')):
            if os.path.isdir(path): break
        out = {}
        for cx, cz, nbt in oracle.region_chunks(path):
            out[f'{cx} {cz}'] = {'status': nbt.get('Status'), 'block_ticks': plain(nbt.get('block_ticks')),
                                 'fluid_ticks': plain(nbt.get('fluid_ticks')), 'last_update': plain(nbt.get('LastUpdate')),
                                 'other': sorted(k for k in nbt if k not in ('sections', 'Heightmaps'))}
        return out

    def stop(self): self.server.stop()


def plain(v):
    if isinstance(v, dict): return {k: plain(x) for k, x in v.items()}
    if isinstance(v, (list, tuple)): return [plain(x) for x in v]
    return v


def write():
    json.dump(result, open(os.path.join(OUT, 'ticks.json'), 'w'), indent=1)


def powder(lab, colour, x, y, z):
    said = lab.ask(f'setblock {x} {y} {z} {colour}_concrete_powder')
    if not any('Changed' in s for s in said): result.setdefault('errors', []).append([colour, x, y, z, said])


lab = Lab('a')
try:
    lab.force((0, 0), (1, 0), (-1, 0), (0, 1))
    # 1. The order of ticks that are due together, over chunks, in one session.
    spots = [(20, 20, 4), (-4, 20, 4), (4, 20, 20), (4, 20, 4), (20, 20, 8), (-4, 20, 8), (4, 20, 24), (4, 20, 8)]
    for c, at in zip(COLOURS, spots): powder(lab, c, *at)
    lab.step(2)
    result['order in one session'] = {'asked': COLOURS[:8], 'fell': lab.falling()}
    lab.step(60); lab.ask('kill @e[type=item]')
    # 2. The same, saved and opened again in the middle of the delay, with one tick between the two halves.
    lab.ask('fill -16 -60 0 31 -50 31 air')
    for c, at in zip(COLOURS[:4], spots[:4]): powder(lab, c, *at)
    lab.step(1)
    for c, at in zip(COLOURS[4:8], spots[4:]): powder(lab, c, *at)
    lab.ask('setblock 8 -60 4 repeater[facing=north,delay=4]'); lab.ask('setblock 8 -60 3 redstone_block')
    lab.ask('setblock 10 -60 10 water')
    lab.ask('setblock 12 -60 4 piston[facing=south]'); lab.ask('setblock 12 -60 3 redstone_block')
    lab.ask('setblock 14 -60 4 note_block'); lab.ask('setblock 14 -60 3 redstone_block')
    result['before closing'] = {'time': lab.time(), 'chunks': {k: v for k, v in lab.chunks().items() if v['block_ticks'] or v['fluid_ticks']}}
    lab.stop(); lab.start()
    now = {'time': lab.time(), 'frozen': lab.ask('tick query'), 'falling at once': lab.falling(),
           'chunks': {k: v for k, v in lab.chunks().items() if v['block_ticks'] or v['fluid_ticks']}, 'steps': []}
    lab.force((0, 0), (1, 0), (-1, 0), (0, 1))
    for _ in range(10):
        lab.step(1)
        now['steps'].append({'time': lab.time(), 'falling': lab.falling(), 'repeater': lab.has(8, -60, 4, 'repeater[powered=true]'),
                             'flows': lab.has(11, -60, 10, 'water'), 'piston': lab.has(12, -60, 4, 'piston[extended=true]')})
    lab.ask('setblock 13 -60 4 stone')
    lab.step(3)
    now['piston after an update'] = lab.has(12, -60, 4, 'piston[extended=true]')
    result['after opening'] = now
    write()

    # 3. A chunk that unloads while a tick waits, and comes back 100 ticks later.
    far = (20, 0); x = far[0] * 16 + 8
    lab.force(far)
    powder(lab, 'white', x, 20, 8)
    lab.ask(f'setblock {x} -60 4 repeater[facing=north,delay=4]'); lab.ask(f'setblock {x} -60 3 redstone_block')
    gone = {'asked at': lab.time()}
    lab.step(1)
    lab.ask(f'forceload remove {x} 8')
    for _ in range(100):
        if not lab.loaded(*far): break
        time.sleep(0.5)
    gone['unloaded while frozen'] = not lab.loaded(*far)
    lab.step(100)
    gone['unloaded'] = not lab.loaded(*far); gone['saved'] = lab.chunks().get('20 0')
    lab.force(far)
    gone['back at'] = lab.time(); gone['saved again'] = lab.chunks().get('20 0'); gone['steps'] = []
    for _ in range(12):
        gone['steps'].append({'time': lab.time(), 'still': lab.has(x, 20, 8, 'white_concrete_powder'),
                              'repeater': lab.has(x, -60, 4, 'repeater[powered=true]')})
        lab.step(1)
    result['unloaded in the middle'] = gone
    write()

    # 4. The edge: one chunk that ticks, loaded ones beside it that do not.
    edge = (40, 0); x = edge[0] * 16
    before = sorted(k for k in lab.chunks())
    lab.force(edge)
    side = {'loaded': {f'{cx} {cz}': lab.loaded(cx, cz) for cx in range(37, 44) for cz in (0, 1, 2)}}
    lab.step(5)
    first = sorted(set(lab.chunks()) - set(before)); side['chunks made by loading'] = first
    powder(lab, 'white', x + 18, 20, 8)
    lab.ask(f'fill {x+8} -60 4 {x+30} -60 4 redstone_wire')
    lab.ask(f'setblock {x+15} -60 12 water')
    lab.ask(f'setblock {x+24} -60 5 repeater[facing=north,delay=1]')
    side['two chunks away'] = {'sand': lab.ask(f'setblock {x+34} 20 8 yellow_concrete_powder'), 'dust': lab.ask(f'fill {x+31} -60 4 {x+40} -60 4 redstone_wire'),
        'repeater': lab.ask(f'setblock {x+15} -60 7 stone')}
    lab.step(5)
    lab.ask(f'setblock {x+15} -60 3 redstone_block')
    lab.step(60)
    side['sand in the chunk beside is still there'] = lab.has(x + 18, 20, 8, 'white_concrete_powder')
    side['dust power by x'] = {i: next((p for p in range(16) if lab.has(x + i, -60, 4, f'redstone_wire[power={p}]')), None) for i in range(8, 31)}
    side['repeater in the chunk beside'] = lab.has(x + 24, -60, 5, 'repeater[powered=true]')
    side['water by x'] = {i: next((p for p in range(9) if lab.has(x + i, -60, 12, f'water[level={p}]')), None) for i in range(6, 25)}
    side['sand two chunks away is still there'] = lab.has(x + 34, 20, 8, 'yellow_concrete_powder')
    now = lab.chunks()
    side['ticks two chunks away'] = now.get('42 0')
    side['chunks made'] = sorted(set(now) - set(before) - set(first)); side['ticks beside'] = now.get('41 0')
    lab.force((41, 0)); side['steps'] = []; side['sand two chunks away, one chunk nearer'] = []
    for _ in range(4):
        lab.step(1)
        side['sand two chunks away, one chunk nearer'].append(lab.has(x + 34, 20, 8, 'yellow_concrete_powder'))
        side['steps'].append({'sand': lab.has(x + 18, 20, 8, 'white_concrete_powder'), 'repeater': lab.has(x + 24, -60, 5, 'repeater[powered=true]'),
                              'water': lab.has(x + 17, -60, 12, 'water')})
    result['edge'] = side
    write()

    # 5. A world whose blocks wait for nothing: everything put there without an update, closed and opened.
    lab.force((60, 0)); x = 960
    odd = {'sand in the air': (x + 2, 10, 2, 'sand'), 'torch on nothing': (x + 4, 10, 2, 'torch'), 'water': (x + 8, -60, 8, 'water'),
           'lava': (x + 2, -60, 12, 'lava'), 'dust beside power': (x + 12, -60, 2, 'redstone_wire'), 'pressed button': (x + 12, -60, 6, 'stone_button[face=floor,powered=true]'),
           'leaves': (x + 14, 10, 14, 'oak_leaves[distance=3,persistent=false]'), 'lamp lit': (x + 6, 10, 6, 'redstone_lamp[lit=true]'),
           'half a door': (x + 10, -60, 12, 'oak_door[half=lower]'), 'cane without water': (x + 14, -60, 8, 'sugar_cane'),
           'fence': (x + 6, -60, 2, 'oak_fence[east=true]'), 'pressed plate': (x + 14, -60, 4, 'stone_pressure_plate[powered=true]'),
           'fire': (x + 2, -60, 6, 'fire'), 'scaffolding': (x + 8, 20, 12, 'scaffolding[distance=3]'), 'observer': (x + 12, 20, 12, 'observer[powered=true]'),
           'repeater': (x + 4, -60, 14, 'repeater[powered=true]'), 'farmland under stone': (x + 14, 20, 2, 'farmland')}
    lab.ask(f'setblock {x+12} -60 1 redstone_block strict')
    for at in odd.values(): lab.ask(f'setblock {at[0]} {at[1]} {at[2]} {at[3]} strict')
    look = lambda: {k: lab.has(*at[:3], at[3].split('{')[0]) for k, at in odd.items()}
    old = {'placed': look()}
    lab.step(200); old['after 200 ticks'] = look()
    old['saved'] = lab.chunks().get('60 0')
    lab.stop(); lab.start(); lab.force((60, 0))
    old['opened'] = look(); old['saved after opening'] = lab.chunks().get('60 0')
    lab.step(200); old['200 ticks after opening'] = look()
    result['nothing waits'] = old
    write()
finally:
    write()
    json.dump(lab.log, open(os.path.join(OUT, 'console.json'), 'w'), indent=0)
    lab.stop()
    shutil.copy(os.path.join(lab.root, 'server.log'), OUT)
