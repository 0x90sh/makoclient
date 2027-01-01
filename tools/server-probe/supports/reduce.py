"""Makes the small tables that the tests read out of the block logs of `tables.py`:

    python3 reduce.py <blocks.json> <index.json> <folder of the recording> <blocks.txt of 1.21.11-block-place-probe> <folder of traces> <run number>
"""
import collections, glob, itertools, json, re, sys
INDEX, REC, BLOCKS, TRACES, RUN = sys.argv[2:7]
IDS = {}
def load():
    for line in open(BLOCKS, encoding='utf8'):
        name, props, first, dflt = line.rstrip('\n').split('|')
        props = [(k, v.split(',')) for k, v in (p.split(':') for p in props.split(';') if p)]
        for i, vals in enumerate(itertools.product(*(v for _, v in props))):
            kv = dict(zip([k for k, _ in props], vals))
            IDS[name + ('[' + ','.join(f'{k}={v}' for k, v in sorted(kv.items())) + ']' if kv else '')] = int(first) + i
load()
def ranges(l):
    l = sorted(l); out = []
    for i in l:
        if out and out[-1][1] == i - 1: out[-1][1] = i
        else: out.append([i, i])
    return ','.join(f'{a}-{b}' if a != b else str(a) for a, b in out)
def log(name):
    f = glob.glob(f'{REC}/**/{name}.block-log.json', recursive=True)[0]
    return json.load(open(f, encoding='utf8'))
def lines(d):
    """(tick, depth, words, chain of the words around it)"""
    t, stack = 0, []
    for l in d['log']:
        if l[0] == '@': t = int(l[1:]); stack = []; continue
        if l[0] == '!': print('BROKEN', l); continue
        n, x = l.split(' ', 1); n = int(n); w = x.split(' ')
        del stack[n:]
        yield t, n, w, list(stack)
        stack.append(w)
def cells(d, side='start'):
    out = {}
    for s, rows in d[side].items():
        for r in rows:
            xs, y, z = r.split(' ')
            a, _, b = xs.partition('..')
            for x in range(int(a), int(b or a) + 1): out[x, int(y), int(z)] = s
    return out

# ---- every block, one side at a time ----
ix = json.load(open(INDEX))
g = ix['grid']; W, D = g['wide'], g['deep']; T = ix['tested']
d = log('table_sides')
where = {}
for r, (scene, side, l, y) in enumerate(ix['rigs']):
    for i in range(W * D * l, min(len(T), W * D * (l + 1))):
        j = i - W * D * l
        where[g['x0'] + 3 * (j % W), y, g['z0'] + 3 * (j // W)] = (scene, side, i, 5 + r)
start = cells(d)
built = sum(start.get(c) == T[w[2]] for c, w in where.items())
print('rigs', len(where), 'built as asked', built)
bad = [(T[w[2]], start.get(c)) for c, w in where.items() if start.get(c) != T[w[2]]]
print(collections.Counter(bad).most_common(12))
NEAR = [(0, 0, 0), (0, -1, 0), (0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)]
seen = collections.defaultdict(list)   # cell -> what happened
for t, n, w, chain in lines(d):
    if w[0] in ('set', 'chunk', 'spawn', 'ask', 'level_event', 'ask_event'):
        c = tuple(map(int, w[1:4]))
        if c in where:
            cause = [x[0] for x in chain if x[0] not in ('command', 'set', 'tick')]
            seen[c].append((t, w[0], w[4:], cause, chain))
out = {}
for c, (scene, side, i, t0) in where.items():
    ev = []
    for t, k, rest, cause, chain in seen.get(c, []):
        why = cause[-1] if cause else '-'
        if k in ('set', 'chunk'): ev.append((t - t0, why, rest[1]))
        elif k == 'spawn': ev.append((t - t0, why, '+' + ' '.join(rest[0:])))
        elif k == 'ask': ev.append((t - t0, why, '?' + rest[1]))
        elif k == 'ask_event': ev.append((t - t0, why, '!event'))
    out[T[i], scene, side] = ev
sides = out

# ---- many neighbours on one side ----
g = ix['neighbour_grid']; W, D = g['wide'], g['deep']; N = ix['neighbours']
res, alone = {}, {}
for number in sorted({k[0] for k in ix['kinds']}):
    name = f'sweep_{(number - 23) // 2}'
    d = log(name); start, end = cells(d), cells(d, 'end')
    act = {}
    for t, n, w, chain in lines(d):
        if w[0] == 'set':
            c = tuple(map(int, w[1:4])); act.setdefault(c, []).append((t, [x[0] for x in chain if x[0] in ('shape', 'update', 'run')][-1:], w[5]))
    t0 = 4
    for num, side, state, support, l, sy, ny, dz in ix['kinds']:
        if num != number: continue
        t0 += 1
        for j in range(W * D):
            i = W * D * l + j
            if i >= len(N): break
            x, z = g['x0'] + 2 * (j % W), g['z0'] + 3 * (j // W)
            nb = end.get((x, ny, z + dz), 'air')
            if state is None: alone[number, N[i]] = nb; continue
            s0, s1 = start.get((x, sy, z), 'air'), end.get((x, sy, z), 'air')
            res[side, state, i] = (s0, s1, nb, [(t - t0, *a) for t, *a in act.get((x, sy, z), [])])
# A neighbour that breaks or turns while it is put there shows the block something else first.
steady = {}
for number in sorted({k[0] for k in ix['kinds']}):
    d = log(f'sweep_{(number - 23) // 2}')
    first = collections.defaultdict(list)
    for t, n, w, chain in lines(d):
        if w[0] == 'set': first[tuple(map(int, w[1:4]))].append((t, w[4], w[5]))
    act = 4
    for num, side, state, support, l, sy, ny, dz in ix['kinds']:
        if num != number: continue
        act += 1
        if state is None: continue
        for j in range(W * D):
            i = W * D * l + j
            if i >= len(N): break
            x, z = g['x0'] + 2 * (j % W), g['z0'] + 3 * (j // W) + dz
            ev = first[x, ny, z]
            steady[side, state, i] = all(new in (N[i], 'barrier[waterlogged=false]') for t, old, new in ev if t <= act + 3)
clean = collections.OrderedDict()
for (side, st, i), (s0, s1, nb, ev) in res.items():
    if not steady[side, st, i] or N[i].startswith('barrier'): continue
    # What the block is four ticks later.
    now, at = s0, None
    for t, why, new in ev:
        if t <= 4: now, at = new, (t, why)
    clean.setdefault((side, st), {})[N[i]] = (now if now != s0 else None, at, s0)

# ---- the files ----
SIDES = ['down', 'up', 'north', 'south', 'west', 'east']
# Not here: what senses or measures something else, and redstone, which has recordings of its own.
SKIP = re.compile(r'sculk_(sensor|shrieker)|daylight_detector|observer|redstone_wire|(?<!dead_)(tube|brain|bubble|fire|horn)_coral')
AGED = re.compile(r'(weeping_vines|twisting_vines|cave_vines|kelp)\[age=\d+')
def code(ev, me):
    """- nothing, 0 gone at once, 3 gone after 3 ticks, 2f falls after 2 ticks, =id another state at once, 1=id after a tick."""
    sets = [(t, x) for t, why, x in ev if x[0] not in '+?!']
    if not sets: return '-'
    t, x = sets[-1]
    if x == 'air': return f'{t}' + ('f' if falls(me) else '')
    x = AGED.sub(r'\1[age=0', x)
    return (str(t) if t else '') + '=' + str(IDS[x])
def falls(me):
    n = me.split('[')[0]
    return n in ('sand', 'red_sand', 'gravel', 'suspicious_sand', 'suspicious_gravel', 'dragon_egg') or n.endswith(('anvil', 'concrete_powder')) or 'vertical_direction=down' in me
rows = collections.defaultdict(list); left = collections.Counter()
below = dict(zip(ix['tested'], ix['below']))
for me in ix['tested']:
    if SKIP.search(me): left[me.split('[')[0]] += 1; continue
    held = [code(sides[me, 'sides', s], me) for s in SIDES]
    alone = [code(sides[me, 'hanging', s], me) for s in SIDES]
    if falls(me) and 'dripstone' not in me or me.startswith(('scaffolding', 'pointed_dripstone', 'sand')) : alone = ['?'] * 6
    rows[below[me], ' '.join(held), ' '.join(alone)].append(IDS[me])
with open(TRACES + '/sides.txt', 'w', newline='\n') as f:
    f.write(f'# GitHub run {RUN}. What a block does when one of its six neighbours goes (held) and when a cobweb comes beside it while it stands in the air (alone).\n'
            '# - nothing, 0 gone at once, 3 gone after 3 ticks, 2f falls after 2 ticks, =5 state 5 at once, 1=5 state 5 after a tick (any age), ? not asked\n'
            '# block below|held: down up north south west east|alone: the same|state ids\n')
    for (b, h, a), l in sorted(rows.items(), key=lambda x: (-len(x[1]), x[0])): f.write(f'{b}|{h}|{a}|{ranges(l)}\n')
print('left out', dict(left)); print(len(rows), 'rows')
POWER = re.compile(r'^redstone_(block|torch|wall_torch)')
asked = {}
for (side, st), m in clean.items():
    s = {n for n in m if not POWER.match(n)}
    asked[side] = asked.get(side, s) & s
groups = collections.OrderedDict()
support = {(k[1], k[2]): k[3] for k in ix['kinds'] if k[2]}
for (side, st), m in clean.items():
    if SKIP.search(st) or 'mushroom' in st and side == 'down': continue
    full = next(v[2] for v in m.values())
    # Some neighbours settled beside this block only; they are named with what they lead to.
    res, more = collections.defaultdict(list), collections.defaultdict(list)
    for n in m:
        if POWER.match(n): continue
        now, at, s0 = m[n]; t = at[0] if at else 0
        (res if n in asked[side] else more)['-' if now is None else str(t) + ('f' if falls(st) else '') if now == 'air' else (str(t) if t else '') + '=' + str(IDS[now])].append(IDS[n])
    common = max(res, key=lambda k: len(res[k]))
    key = (side, support[side, st], common, tuple((k, ranges(v)) for k in sorted({*res, *more}) if (v := (res[k] if k != common else []) + more[k])))
    groups.setdefault(key, []).append(IDS[full])
with open(TRACES + '/neighbours.txt', 'w', newline='\n') as f:
    f.write(f'# GitHub run {RUN}. What a block does when its neighbour on one side becomes another block, for many neighbours. Words as in sides.txt.\n'
            '# First the neighbours that were asked: side|state ids. Then side|block there before|state ids of the blocks|what most neighbours lead to|what others lead to:their ids;... Others may be neighbours that are not in the first lists.\n')
    for side, s in asked.items(): f.write(f'{side}|{ranges(IDS[n] for n in s)}\n'); print(side, len(s))
    for (side, sup, common, rest), l in groups.items(): f.write(f'{side}|{sup}|{ranges(l)}|{common}|' + ';'.join(f'{k}:{r}' for k, r in rest) + '\n')
print(len(groups), 'groups', sum(len(l) for l in groups.values()))
