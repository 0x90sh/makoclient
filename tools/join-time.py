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
     (r'loading screen closed after (\d+)', 'Join Game to world shown'), (r'were drawn after (\d+)', 'Join Game to all terrain drawn'), (r'title drawn after (\d+)', 'leave to title')]
MUST = ('click to game window', 'Join Game to world shown', 'Join Game to all terrain drawn', 'longest frame while loading', 'longest frame, light changes', 'leave to title')
HERE = [(r'speed: files loaded', 'start to files loaded')]
EXTRA = ['longest frame while loading', '95 percent of frames while loading', 'frames while loading', 'longest frame, light changes', '95 percent of frames, light changes', 'median frame, light changes', 'frames, light changes', 'sections waiting at most, light changes']
busy = [subprocess.Popen([sys.executable, '-c', 'while True: pass']) for _ in range(int(os.environ.get('BUSY', '0')))]
print(len(busy), 'busy processes beside the client')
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
                                 env=env('client', MAKO_SPEED_CONNECT=f'127.0.0.1:{PORT}', MAKO_SPEED_WAIT='8', MAKO_SPEED_LEAVE=os.environ.get('LEAVE', '90')))
            begun = time.monotonic(); files = None
            killer = threading.Timer(240, p.kill); killer.start(); lines = []
            try:
                for l in p.stdout:
                    lines.append(l.rstrip())
                    if 'speed: files loaded' in l and files is None: files = (time.monotonic() - begun) * 1000
                    if 'start failed' in l or 'title drawn after' in l: break
            finally:
                killer.cancel(); p.kill()
                _, _, usage = os.wait4(p.pid, 0); p.returncode = 0
            text = '\n'.join(lines); open(f'last-{label}.log', 'w').write(text)
            row = {'round': i, 'build': label, 'peak memory (MiB)': usage.ru_maxrss / 1024}
            for pattern, name in P:
                m = re.search(pattern, text)
                if m: row[name] = float(m[1])
            if files: row['start to files loaded'] = files
            for part, name in (('loading', ' while loading'), ('lights', ', light changes')):
                m = re.search(r'speed: ' + part + r': (\d+) frames, longest ([\d.]+) ms, median ([\d.]+) ms, 95 percent ([\d.]+) ms', text)
                if m: row['frames' + name], row['longest frame' + name], row['median frame' + name], row['95 percent of frames' + name] = map(float, m.groups())
            m = re.search(r'speed: at most (\d+) sections waited', text)
            if m: row['sections waiting at most, light changes'] = float(m[1])
            gone = [n for n in MUST if n not in row]
            if gone: sys.exit(f'round {i}, {label}: run without {gone}\n' + '\n'.join(lines[-40:]))
            print(json.dumps(row), flush=True)
            if i: rows.append(row)
finally:
    server.kill()
    for p in busy: p.kill()
labels = [l for l, _ in builds]
print('\n@@ | median (min to max) | ' + ' | '.join(labels) + ' |\n@@ |---|' + '---:|' * len(labels))
names = ['start to files loaded'] + [n for _, n in P] + EXTRA + ['peak memory (MiB)']
for n in names:
    cells = []
    for l in labels:
        mine = [r for r in rows if r['build'] == l]; x = [r[n] for r in mine if n in r]
        lost = f', missing in {len(mine) - len(x)}' if len(x) < len(mine) else ''
        cells.append(f'{st.median(x):.4g} ({min(x):.4g} to {max(x):.4g}), {len(x)} runs{lost}' if x else f'in none of {len(mine)} runs')
    print(f'@@ | {n} | ' + ' | '.join(cells) + ' |')
