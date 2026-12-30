#!/usr/bin/env python3
"""The same routes at one delay with our headless client (one or more builds) and with the real client, on one Grim server.

  run.py OUT RTT:JITTER route,route,... name=binary ... [--real]
"""
import json
import os
import pathlib
import subprocess
import sys
import time

root = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(root / 'tools/lag'))
import session  # noqa: E402

PORT = 26000
out = pathlib.Path(sys.argv[1]).resolve()
rtt, _, grim = sys.argv[2].partition('#')
rtt, _, version = rtt.partition('@')
version = version or '1.21.11'
routes = sys.argv[3].split(',')
builds = dict(part.split('=', 1) for part in sys.argv[4:] if '=' in part)
real = '--real' in sys.argv
server_log = root / '.local/grim-server/logs/latest.log'
folder = root / 'tools/anticheat-1211/scenarios'
own = root / 'tools/lag/routes'
out.mkdir(parents=True, exist_ok=True)
(out / 'cap').mkdir(exist_ok=True)
marks = open(out / 'marks.txt', 'a')


def text_of(name):
    for place in (own, folder):
        if (place / f'{name}.route').exists():
            return (place / f'{name}.route').read_text(encoding='utf-8')
    sys.exit(f'no route {name}')


def mark(what):
    lines = server_log.read_bytes().count(b'\n') if server_log.exists() else 0
    line = f'{lines} {time.time():.3f} {time.monotonic():.3f} {what}'
    print(line, flush=True)
    marks.write(line + '\n')
    marks.flush()


env = dict(os.environ, MAKO_CLIENT_BIN=next(iter(builds.values())), MAKO_ACCEPT_EULA='1', LAG_GRIM=grim)
with open(out / 'server-start.log', 'w') as log:
    subprocess.run(['bash', str(root / 'tools/anticheat-test.sh'), '--mc-version', version, '--scenarios', 'idle',
                    '--keep-running'], stdout=log, stderr=subprocess.STDOUT, env=env)
proxy = subprocess.Popen([sys.executable, str(root / 'tools/lag/proxy.py'), '--out', str(out / 'cap'), f'{PORT}:{rtt}'],
                         stdout=open(out / 'proxy.log', 'w'), stderr=subprocess.STDOUT)
time.sleep(1)
reports = root / '.local/grim-server/minecraft'
for name in routes:
    for label, binary in builds.items():
        player = 'Bot' if label == 'new' else 'Old'
        route = out / f'{name}.{player}.route'
        route.write_text(text_of(name).replace(' Bot', f' {player}'), encoding='utf-8')
        mark(f'{label} {name}')
        with open(out / f'{label}.{name}.log', 'w') as log:
            try:
                code = subprocess.run([binary, '--connect', f'127.0.0.1:{PORT}', '--game-version', '1.21.11', '--headless', '--name', player,
                                       '--bot-route', str(route)], stdout=log, stderr=subprocess.STDOUT, timeout=150,
                                      env=dict(os.environ, MAKO_MINECRAFT_DIR=str(reports), MAKO_BOT_TICKS='1')).returncode
            except subprocess.TimeoutExpired:
                code = 'timeout'
        if code:
            print(f'{label} {name} ended with {code}', flush=True)
        time.sleep(2)
if real:
    joins = [session.scenario(name, text_of(name).replace(' Bot', f' {session.NAME}'), f'127.0.0.1:{PORT}') for name in routes]
    list_file = root / 'crates/mako-difftest/scenarios/1.21.11-network/lag-list.json'
    list_file.write_text(json.dumps(joins), encoding='utf-8')
    mark('real')
    with open(out / 'oracle.log', 'w') as log:
        try:
            subprocess.run(['xvfb-run', '-a', '-s', '-screen 0 1280x720x24', './gradlew', '--no-daemon', 'runClient',
                            f'-PoracleScenarios={root}/crates/mako-difftest/scenarios/1.21.11-packserver', f'-PoracleOut={out}',
                            f'-PoraclePackServer=127.0.0.1:{PORT}', f'-PoraclePackScenarios={list_file}'],
                           cwd=root / 'tools/oracle-1211', stdout=log, stderr=subprocess.STDOUT,
                           timeout=600 + sum(join['end_ticks'] for join in joins) / 10)
        except subprocess.TimeoutExpired:
            print('the real client ran out of time', flush=True)
mark('end')
time.sleep(2)
(out / 'server.log').write_bytes(server_log.read_bytes())
subprocess.run(['bash', str(root / 'tools/grim-server.sh'), '--stop'])
proxy.terminate()
failed = {}
for line in open(out / 'server.log', encoding='utf-8', errors='replace'):
    if ' failed ' in line:
        words = line.split(' failed ')
        key = words[0].split()[-1], words[1].split()[0]
        failed[key] = failed.get(key, 0) + 1
for key, count in sorted(failed.items()):
    print(*key, count, flush=True)
