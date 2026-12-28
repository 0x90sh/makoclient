"""Start to the 1.21.11 files loaded behind the title screen: stages, frames drawn meanwhile, CPU time per thread."""
import collections, os, re, statistics as st, subprocess, sys, threading, time
runs, T = int(sys.argv[1]), os.environ['RUNNER_TEMP']; tick = os.sysconf('SC_CLK_TCK')
CASES = [('before #1040', 'pre', {}), ('with #1040', 'post', {}), ('this', 'fix', {})]
env = {k: v for k, v in os.environ.items() if not k.startswith('MAKO_') or k == 'MAKO_MINECRAFT_DIR'}
for key, d in (('XDG_CONFIG_HOME', 'config'), ('XDG_CACHE_HOME', 'cache'), ('XDG_DATA_HOME', 'data')): env[key] = f'{T}/client/{d}'; os.makedirs(env[key], exist_ok=True)
def cpu(pid):
    c = collections.Counter()
    for t in os.listdir(f'/proc/{pid}/task'):
        try: name, rest = re.match(r'\d+ \((.*)\) (.*)', open(f'/proc/{pid}/task/{t}/stat').read()).groups()
        except OSError: continue
        f = rest.split(); c[re.sub(r'[-:]?\d+$', '', name) + f' (nice {f[16]})'] += (int(f[11]) + int(f[12])) * 1000 / tick
    f = open(f'/proc/{pid}/stat').read().rsplit(')', 1)[1].split()
    c['threads that ended, the loaders among them'] = (int(f[11]) + int(f[12])) * 1000 / tick - sum(c.values())
    return c
for busy_n in (0, 4):
    busy = [subprocess.Popen([sys.executable, '-c', 'while True: pass']) for _ in range(busy_n)]
    data = {c[0]: [] for c in CASES}
    try:
        for i in range(runs + 1):
            for label, exe, extra in CASES:
                s = time.monotonic(); p = subprocess.Popen([f'{T}/{exe}', '--no-crash-reports', '--game-version', '1.21.11'], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, text=True, errors='replace', env=dict(env, **extra))
                k = threading.Timer(60, p.kill); k.start(); marks = {}; tail = []; frames = None; use = collections.Counter(); first = collections.Counter()
                for l in p.stdout:
                    tail = (tail + [l.rstrip()])[-30:]
                    m = re.search(r'startup ([\d.]+) ms: (.*)', l)
                    if m: marks.setdefault(m[2].strip(), float(m[1]))
                    if 'first frame drawn' in l: first = cpu(p.pid)
                    m = re.search(r'speed: files loaded, (\d+) frames', l)
                    if m: frames = int(m[1]); marks['files loaded'] = (time.monotonic() - s) * 1000; marks['files loaded: peak memory until then (MiB)'] = int(re.search(r'VmHWM:\s+(\d+)', open(f'/proc/{p.pid}/status').read())[1]) / 1024; use = cpu(p.pid); break
                k.cancel(); p.kill(); p.wait()
                if frames is None: sys.exit(f'{label}: no files loaded\n' + '\n'.join(tail))
                if i: data[label].append((marks, frames, use - first))
    finally:
        for p in busy: p.kill()
    print(f'@@ ### {busy_n} busy processes\n@@')
    print('@@ | ms since the start | ' + ' | '.join(data) + ' |\n@@ |---|' + '---:|' * len(data))
    names = sorted({n for v in data.values() for m, _, _ in v for n in m if n.startswith(('1.21.11', 'first frame', 'files'))}, key=lambda n: st.median([m[n] for v in data.values() for m, _, _ in v if n in m]))
    for n in names: print(f'@@ | {n} | ' + ' | '.join((lambda x: f'{st.median(x):.0f} ({min(x):.0f} to {max(x):.0f})' if x else '-')([m[n] for m, _, _ in v if n in m]) for v in data.values()) + ' |')
    print('@@ | frames until the files are loaded | ' + ' | '.join(f'{st.median(f for _, f, _ in v):.0f}' for v in data.values()) + ' |')
    threads = collections.Counter()
    for v in data.values():
        for _, _, u in v: threads.update(u)
    for n, _ in threads.most_common(16): print(f'@@ | CPU ms after the first frame: {n} | ' + ' | '.join(f'{st.median(u[n] for _, _, u in v):.0f}' for v in data.values()) + ' |')
    print('@@ | CPU ms after the first frame: all | ' + ' | '.join(f'{st.median(sum(u.values()) for _, _, u in v):.0f}' for v in data.values()) + ' |\n@@')
