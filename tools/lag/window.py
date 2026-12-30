#!/usr/bin/env python3
"""Our windowed client on the Grim server at one delay, played with xdotool in real time.

  window.py OUT RTT:JITTER smooth|hitch|small label=binary ...
Hitch stops the client for 60 to 350 ms every second or so.
"""
import os
import pathlib
import random
import re
import shutil
import signal
import subprocess
import sys
import threading
import time

root = pathlib.Path(__file__).resolve().parents[2]
PORT = 26000
out = pathlib.Path(sys.argv[1]).resolve()
rtt, _, grim = sys.argv[2].partition('#')
rtt, _, version = rtt.partition('@')
mode = sys.argv[3]
builds = dict(part.split('=', 1) for part in sys.argv[4:])
server_log = root / '.local/grim-server/logs/latest.log'
console = root / '.local/grim-server/stdin.txt'
out.mkdir(parents=True, exist_ok=True)
(out / 'cap').mkdir(exist_ok=True)
marks = open(out / 'marks.txt', 'a')
NAME = 'Win'
rng = random.Random(7)


def mark(what):
    lines = server_log.read_bytes().count(b'\n') if server_log.exists() else 0
    line = f'{lines} {time.time():.3f} {time.monotonic():.3f} {what}'
    print(line, flush=True)
    marks.write(line + '\n')
    marks.flush()


def say(*commands):
    with open(console, 'a') as f:
        for command in commands:
            f.write(command + '\n')


class Hands:
    KEYS = {'w': 'w', 'a': 'a', 's': 's', 'd': 'd', 'J': 'space', 'N': 'shift', 'R': 'ctrl'}

    def __init__(self):
        self.tool = subprocess.Popen(['xdotool', '-'], stdin=subprocess.PIPE, text=True)
        self.down = set()
        self.turns = None
        self.pull = 0.0

    def do(self, line):
        self.tool.stdin.write(line + '\n')
        self.tool.stdin.flush()

    def hold(self, keys):
        want = set(keys)
        for key in self.down - want:
            self.do('mouseup 3' if key == 'U' else 'mouseup 1' if key == 'L' else f'keyup {self.KEYS[key]}')
        for key in want - self.down:
            self.do('mousedown 3' if key == 'U' else 'mousedown 1' if key == 'L' else f'keydown {self.KEYS[key]}')
        self.down = want

    def play(self, *steps):
        for seconds, keys, *more in steps:
            self.hold(keys)
            for extra in more:
                self.do(extra)
            if not self.turns:
                time.sleep(seconds)
                continue
            end = time.monotonic() + seconds
            while (left := end - time.monotonic()) > 0:
                self.pull = (self.pull * 0.95 + rng.uniform(-9, 9)) if self.turns == 'aim' else 14
                self.do(f'mousemove_relative -- {round(self.pull)} {rng.randint(-1, 1)}')
                time.sleep(min(left, 0.008))
        self.hold('')


def at(place):
    say(f'tp {NAME} {place}')
    time.sleep(1.5)


def field():
    for line in (root / 'tools/lag/routes/slab-field.route').read_text().splitlines()[:40]:
        if line.startswith('chat /fill'):
            say(line[6:])




def taps(keys, count, low, high, pause):
    for _ in range(count):
        yield rng.uniform(low, high), keys + 'U'
        yield rng.uniform(*pause), keys


def scenes(h):
    slabs, stairs, bow, slab_field = '200.5 67 10.5 -90 0', '200.5 67 0.5 -90 0', '212.5 67 -90.5 90 -5', '200.5 67 -19.5 -90 0'
    yield 'walk', lambda: (at(bow), h.play((3, 'w'), (1, 'wa'), (1, 'wd'), (.5, 's'), (2, 'wR'), (.2, ''), (2, 'wR')))
    yield 'sprint-jump', lambda: (at(bow), h.play((6, 'wRJ'), (.3, ''), (4, 'wRJ')))
    yield 'taps', lambda: (at(bow), h.play(*[(rng.uniform(.03, .4), rng.choice(['w', 'wR', 'wRJ', 'wd', '', 'wRa', 'wN', 'wRN', 's'])) for _ in range(40)]))
    for run in range(2):
        yield f'bow-walk-{run}', lambda: (at(bow), h.play((1, 'w'), *taps('w', 14, .05, .9, (.05, .4))))
        yield f'bow-sprint-{run}', lambda: (at(bow), h.play((1, 'wR'), *taps('wR', 14, .05, .9, (.05, .4))))
        yield f'bow-jump-{run}', lambda: (at(bow), h.play((1, 'wRJ'), *taps('wRJ', 14, .05, .9, (.05, .4))))
        yield f'slabs-{run}', lambda: (at(slabs), h.play((1.2, 'wR'), (4, 'wRJ'), (1, 'w')))
        yield f'stairs-{run}', lambda: (at(stairs), h.play((4, 'wRJ'), (1, 'w')))
        yield f'slab-field-walk-{run}', lambda: (at(slab_field), h.play((7, 'w')))
        yield f'slab-field-sprint-{run}', lambda: (at(slab_field), h.play((6, 'wR')))
        yield f'slab-field-jump-{run}', lambda: (at(slab_field), h.play((7, 'wRJ')))
        yield f'slab-field-hops-{run}', lambda: (at(slab_field), h.play(*[(rng.uniform(.1, .4), k) for _ in range(12) for k in ('wRJ', 'wR')]))
    def turning(kind, steps):
        at(bow)
        h.turns = kind
        h.play(*steps)
        h.turns = None
    for kind in ('aim', 'spin'):
        yield f'turn-walk-{kind}', lambda: turning(kind, [(4, 'w'), (4, 'wR'), (5, 'wRJ'), (2, 'wRa'), (2, 'wRJd')])
        yield f'turn-bow-walk-{kind}', lambda: turning(kind, list(taps('w', 12, .05, 1.2, (.05, .4))))
        yield f'turn-bow-sprint-{kind}', lambda: turning(kind, list(taps('wR', 12, .05, 1.2, (.05, .4))))
        yield f'turn-bow-jump-{kind}', lambda: turning(kind, list(taps('wRJ', 12, .05, 1.2, (.05, .4))))
    yield 'switch', lambda: (at(bow), h.play((1, 'wR'), *[s for _ in range(8) for s in ((rng.uniform(.1, .6), 'wRU'), (.05, 'wRU', 'key 2'), (.3, 'wR'), (.1, 'wR', 'key 1'))]))
    yield 'idle', lambda: time.sleep(3)


def hitches(pid, stop):
    while not stop.wait(rng.uniform(.4, 1.6)):
        os.kill(pid, signal.SIGSTOP)
        time.sleep(rng.uniform(.06, .35))
        os.kill(pid, signal.SIGCONT)


env = dict(os.environ, MAKO_CLIENT_BIN=next(iter(builds.values())), MAKO_ACCEPT_EULA='1', LAG_GRIM=grim)
with open(out / 'server-start.log', 'w') as log:
    subprocess.run(['bash', str(root / 'tools/anticheat-test.sh'), '--mc-version', version or '1.21.11', '--scenarios', 'idle',
                    '--keep-running'], stdout=log, stderr=subprocess.STDOUT, env=env)
proxy = subprocess.Popen([sys.executable, str(root / 'tools/lag/proxy.py'), '--out', str(out / 'cap'), f'{PORT}:{rtt}'],
                         stdout=open(out / 'proxy.log', 'w'), stderr=subprocess.STDOUT)
time.sleep(1)
have = pathlib.Path.home() / '.minecraft/versions/1.21.11/reports'
have.mkdir(parents=True, exist_ok=True)
for name in ('blocks', 'items', 'registries'):
    shutil.copy(next((root / '.local/grim-server/minecraft').rglob(f'{name}.json')), have)
field()
size = ('420', '260') if mode == 'small' else ('854', '480')
for label, binary in builds.items():
    config = root / f'.local/config-{label}'
    config.mkdir(parents=True, exist_ok=True)
    log = open(out / f'{label}.log', 'w')
    client = subprocess.Popen([binary, '--game-version', '1.21.11', '--name', NAME, '--connect', f'127.0.0.1:{PORT}'], stdout=log, stderr=subprocess.STDOUT,
                              env=dict(os.environ, MAKO_CONFIG_DIR=str(config), MAKO_MINECRAFT_DIR=str(pathlib.Path.home() / '.minecraft'), RUST_LOG='info', WGPU_BACKEND='vulkan'))
    before = server_log.read_text(errors='replace').count(f'{NAME} joined the game')
    for _ in range(240):
        if server_log.read_text(errors='replace').count(f'{NAME} joined the game') > before or client.poll() is not None:
            break
        time.sleep(1)
    if client.poll() is not None:
        print(f'{label} ended with {client.returncode}', flush=True)
        continue
    time.sleep(25)
    windows = subprocess.run(['xdotool', 'search', '--onlyvisible', '--name', '.'], capture_output=True, text=True).stdout.split()
    print('windows', windows, flush=True)
    window = windows[-1]
    for args in (['windowmove', window, '0', '0'], ['windowsize', window, *size], ['windowfocus', window], ['mousemove', '200', '130']):
        subprocess.run(['xdotool', *args])
        time.sleep(.3)
    say(f'clear {NAME}', f'effect clear {NAME}', f'gamemode survival {NAME}', f'give {NAME} bow', f'give {NAME} stone_sword', f'give {NAME} arrow 512')
    time.sleep(2)
    hands = Hands()
    hands.do('key 1')
    stop = threading.Event()
    if mode == 'hitch':
        threading.Thread(target=hitches, args=(client.pid, stop), daemon=True).start()
    for name, scene in scenes(hands):
        mark(f'{label} {name}')
        scene()
        if name in ('walk', 'bow-walk-0', 'slab-field-walk-0'):
            subprocess.run(['import', '-window', 'root', str(out / f'{label}-{name}.png')], timeout=60)
        time.sleep(1)
    mark(f'{label} end')
    stop.set()
    time.sleep(.5)
    client.terminate()
    try:
        client.wait(15)
    except subprocess.TimeoutExpired:
        client.kill()
    time.sleep(3)
mark('end')
(out / 'server.log').write_bytes(server_log.read_bytes())
subprocess.run(['bash', str(root / 'tools/grim-server.sh'), '--stop'])
proxy.terminate()

# What each build was flagged for in each scene, and the corrections it logged.
rows = [line.split(' ', 3) for line in open(out / 'marks.txt')]
lines = open(out / 'server.log', encoding='utf-8', errors='replace').read().split('\n')
for (start, *_, what), (stop_at, *_) in zip(rows, rows[1:]):
    checks = {}
    for line in lines[int(start):int(stop_at)]:
        found = re.search(r'Win failed (\S+)', line)
        if found:
            checks[found[1]] = checks.get(found[1], 0) + 1
    print(what.strip(), checks or '', flush=True)
