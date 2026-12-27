import collections, os, re, statistics as st, subprocess, sys
runs, T = int(sys.argv[1]), os.environ['RUNNER_TEMP']; d = collections.defaultdict(list)
CASES = [('before', 'new', 'alone'), ('old', 'old', 'threads'), ('new', 'new', 'threads')]
for load in (0, 4, 8):
    busy = [subprocess.Popen([sys.executable, '-c', 'while True: pass']) for _ in range(load)]
    try:
        for i in range(runs + 1):
            for label, exe, bench in CASES:
                o = subprocess.run([f'{T}/{exe}', 'terrain::tests::stall', '--ignored', '--nocapture'], env=dict(os.environ, BENCH=bench), capture_output=True, text=True, timeout=600)
                found = re.findall(r'STALL (\w+) ([\d.]+) (\d+) ([\d.]+) ([\d.]+) ([\d.]+)', o.stdout)
                if len(found) != 2: sys.exit(o.stdout[-2000:] + o.stderr[-2000:])
                print(load, i, label, found, flush=True)
                if i:
                    for scene, *v in found: d[load, scene, label].append(list(map(float, v)))
    finally:
        for p in busy: p.kill()
print('@@ | busy processes, scene, what (ms) | ' + ' | '.join(c[0] for c in CASES) + ' |\n@@ |---|---:|---:|---:|')
for load in (0, 4, 8):
    for scene in ('loading', 'lights'):
        for k, name in ((0, 'whole time'), (2, 'median step'), (3, '99 percent of steps'), (4, 'longest step')):
            print(f'@@ | {load}, {scene}, {name} | ' + ' | '.join(f'{st.median(x):.1f} ({min(x):.1f} to {max(x):.1f})' for x in ([r[k] for r in d[load, scene, c[0]]] for c in CASES)) + ' |')
