"""Title screen -> join a local 1.21.11 server -> world -> title screen, builds alternating. Every run must reach the world and come back."""
import json, os, re, socket, statistics as st, subprocess, sys, threading, time
runs, serve, builds = int(sys.argv[1]), sys.argv[2], [b.split('=') for b in sys.argv[3:]]
PORT = 25577; tmp = os.environ['RUNNER_TEMP']
def env(name, **more):
    e = {k: v for k, v in os.environ.items() if not k.startswith('MAKO_') or k == 'MAKO_MINECRAFT_DIR'}
    for key, d in (('XDG_CONFIG_HOME', 'config'), ('XDG_CACHE_HOME', 'cache'), ('XDG_DATA_HOME', 'data')):
        e[key] = f'{tmp}/{name}/{d}'; os.makedirs(e[key], exist_ok=True)
    e.update(more); return e
def answers():
    try: socket.create_connection(('127.0.0.1', PORT), 2).close(); return True
    except OSError: return False
P = [(r'startup ([\d.]+) ms: first frame drawn', 'start to title'), (r'game has the window after (\d+)', 'click to game window'), (r'took the window in (\d+)', 'of this: taking the window'),
     (r'loading screen closed after (\d+)', 'Join Game to world shown'), (r'were drawn after (\d+)', 'Join Game to all terrain drawn'), (r'terrain: (\d+) columns', 'columns'), (r'title drawn after (\d+)', 'leave to title')]
server = subprocess.Popen([serve], env=env('server'), stdout=open('server.log', 'w'), stderr=subprocess.STDOUT)
rows = []
try:
    t = time.time()
    while not answers():
        if server.poll() is not None or time.time() - t > 120: sys.exit('the test server does not answer: ' + open('server.log').read()[-2000:])
        time.sleep(0.5)
    for i in range(runs + 1):
        for label, exe in builds:
            if server.poll() is not None or not answers(): sys.exit('the test server is gone')
            p = subprocess.Popen([exe, '--no-crash-reports', '--game-version', '1.21.11'], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, text=True, errors='replace',
                                 env=env('client', MAKO_SPEED_CONNECT=f'127.0.0.1:{PORT}', MAKO_SPEED_WAIT='8', MAKO_SPEED_LEAVE='25'))
            killer = threading.Timer(150, p.kill); killer.start(); lines = []
            try:
                for l in p.stdout:
                    lines.append(l.rstrip())
                    if 'start failed' in l or 'title drawn after' in l: break
            finally:
                killer.cancel(); p.kill()
                _, _, usage = os.wait4(p.pid, 0); p.returncode = 0
            text = '\n'.join(lines); open(f'last-{label}.log', 'w').write(text)
            row = {'round': i, 'build': label, 'peak memory (MiB)': usage.ru_maxrss / 1024}
            for pattern, name in P:
                m = re.search(pattern, text)
                if m: row[name] = float(m[1])
            gone = [n for _, n in P if n not in row]
            if gone: sys.exit(f'round {i}, {label}: run without {gone}\n' + '\n'.join(lines[-40:]))
            print(json.dumps(row), flush=True)
            if i: rows.append(row)
finally: server.kill()
labels = [l for l, _ in builds]
print('\n@@ | median (min to max) | ' + ' | '.join(labels) + ' |\n@@ |---|' + '---:|' * len(labels))
for n in [n for _, n in P] + ['peak memory (MiB)']:
    v = [[r[n] for r in rows if r['build'] == l] for l in labels]
    print(f'@@ | {n} | ' + ' | '.join(f'{st.median(x):.0f} ({min(x):.0f} to {max(x):.0f}), {len(x)} runs' for x in v) + ' |')
