import collections, os, re, statistics as st, subprocess, sys
runs, T = int(sys.argv[1]), os.environ['RUNNER_TEMP']; d = collections.defaultdict(list); order = []
for load in (0, 4):
    busy = [subprocess.Popen([sys.executable, '-c', 'while True: pass']) for _ in range(load)]
    try:
        for i in range(runs + 1):
            for label in ('before', 'after'):
                o = subprocess.run([f'{T}/{label}', 'icon_bench::icons', '--ignored', '--nocapture'], capture_output=True, text=True, timeout=900)
                found = re.findall(r'ICON (\S+) (\d+) ([\d.]+) ([\d.]+) ([\d.]+)', o.stdout)
                if o.returncode or not found: sys.exit(o.stdout[-2500:] + o.stderr[-2500:])
                per = collections.defaultdict(list)
                for scene, *v in found: per[scene].append(list(map(float, v)))
                for scene, rows in per.items():
                    # one run: the worst step of all repeats, the average over them, the median time until all is there
                    r = (max(x[1] for x in rows), sum(x[0] * x[2] for x in rows) / sum(x[0] for x in rows), st.median(x[3] for x in rows), st.median(x[1] for x in rows))
                    print(load, i, label, scene, len(rows), *(f'{x:.3f}' for x in r), flush=True)
                    if scene not in order: order.append(scene)
                    if i: d[load, scene, label].append(r)
    finally:
        for p in busy: p.kill()
print('@@ | busy processes, scene, what (ms) | before | after |\n@@ |---|---:|---:|')
for load in (0, 4):
    for scene in order:
        for k, name in ((0, 'longest step of all'), (3, 'longest step, median screen'), (1, 'average step'), (2, 'until all is there')):
            print(f'@@ | {load}, {scene}, {name} | ' + ' | '.join(f'{st.median(x):.2f} ({min(x):.2f} to {max(x):.2f})' for x in ([r[k] for r in d[load, scene, l]] for l in ('before', 'after'))) + ' |')
