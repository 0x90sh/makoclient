#!/usr/bin/env python3
"""What blocks of Minecraft 1.8.9 do by themselves, asked from a real server (see server189.py).

  supports   which neighbour every attached block needs, which blocks hold it, when it breaks and what it drops
  circuits   pistons, delays, comparators on containers, tripwire, note blocks, daylight sensors, random circuits
  saved      which waiting block ticks are in a saved chunk and how they go on after a restart or an unload

Usage: ticks189.py --work DIR --out DIR [--only supports circuits saved]
Needs Java 8. Writes one JSON file per part; `crates/mako-difftest/traces/1.8.9-block-ticks` keeps reduced ones.
"""

import argparse
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from server189 import Lab  # noqa: E402

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
AROUND = [(0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)]


def names():
    with open(os.path.join(ROOT, "crates/mako-world/src/blocks.rs"), encoding="utf-8") as f:
        table = f.read().split("static BLOCKS", 1)[1]
    found = re.findall(r'^    \w+\("([a-z_0-9]+)"', table, re.M)
    assert len(found) == 198 and found[197] == "dark_oak_door"
    return found


NAMES = names()


def put(at, block, tag=""):
    state, meta = block if isinstance(block, tuple) else (block, 0)
    return f"setblock {at[0]} {at[1]} {at[2]} {NAMES[state]} {meta} replace {tag}".rstrip()


def add(a, b):
    return [p + q for p, q in zip(a, b)]


def clear(lab, half=72, top=24):
    step = 32
    fills = [
        f"fill {x} {y} {z} {min(x + step - 1, half)} {min(y + 15, top)} {min(z + step - 1, half)} air"
        for x in range(-half, half + 1, step)
        for z in range(-half, half + 1, step)
        for y in range(4, top + 1, 16)
    ]
    lab.run("gamerule doTileDrops false", *fills, settle=3)
    lab.run(*fills, "fill -72 3 -72 72 3 72 stone", settle=3)
    lab.rest()


def cells(spacing, half, y=8):
    return [[x, y, z] for z in range(-half, half, spacing) for x in range(-half, half, spacing)]


# ------------------------------------------------------------------ supports

PLANTS = [6, 31, 32, 37, 38, 39, 40, 59, 104, 105, 141, 142, 175]
GROUND = {
    **{i: (2, 0) for i in PLANTS}, 59: (60, 7), 104: (60, 7), 105: (60, 7), 141: (60, 7), 142: (60, 7),
    115: (88, 0), 111: (9, 0), 81: (12, 0), 83: (2, 0), 32: (12, 0),
}
ATTACHED = {
    **{i: [0] for i in (6, 32, 37, 38, 39, 40, 51, 55, 59, 104, 105, 141, 142, 115, 111, 81, 83, 171, 92, 140, 132, 30)},
    31: [0, 1, 2], 50: range(1, 6), 75: range(1, 6), 76: range(1, 6), 65: range(2, 6), 68: range(2, 6),
    177: range(2, 6), 63: [0, 4], 176: [0, 4], 69: range(16), 77: range(6), 143: range(6), 70: [0], 72: [0],
    147: [0], 148: [0], 66: range(10), 27: range(6), 28: range(6), 157: range(6), 93: range(4), 94: range(4),
    149: range(4), 150: range(4), 96: [0, 1, 2, 3, 4, 8, 12], 167: [0, 1, 2, 3], 78: [0, 3, 7], 106: [0, 1, 2, 4, 8, 3, 15],
    127: [0, 1, 2, 3, 8, 9, 10, 11], 131: [0, 1, 2, 3], 144: [1, 2, 3, 4, 5], 90: [1, 2], 122: [0], 145: [0],
    33: [1], 154: [0], 117: [0], 120: [0], 151: [0], 102: [0], 85: [0], 107: [0], 26: [0], 64: [0], 175: [0],
}
BARE = {81, 83, 175, 64, 26}  # what stands beside or above would break these


def standing(block, full):
    """The neighbours a block gets: proper ground, and stone on the other sides where that does no harm."""
    state, meta = block
    around = {d: (1, 0) for d in AROUND} if full and state not in BARE and state not in PLANTS else {}
    around[(0, -1, 0)] = GROUND.get(state, (1, 0))
    if state == 127:
        around.update({d: (17, 3) for d in AROUND[2:]})
    if state == 104 or state == 105:
        pass
    return around


def above(block):
    return {64: (64, 8), 175: (175, 8)}.get(block[0])


def which_side(lab):
    """Every attached block between six neighbours; one of them goes."""
    tests = [((state, meta), side) for state, metas in ATTACHED.items() for meta in metas for side in range(6)]
    spots, out = cells(4, 64), []
    for start in range(0, len(tests), len(spots)):
        clear(lab)
        part = list(zip(tests[start:], spots))
        floor, top, pull = [], [], []
        for (block, side), at in part:
            around = standing(block, True)
            if block[0] == 83:
                around[(1, -1, 0)] = (9, 0)
            if block[0] == 111:
                floor += [put(add(at, (0, -2, 0)), (1, 0))]
                floor += [put(add(at, (d[0], -1, d[2])), (1, 0)) for d in AROUND[2:]]
            if block[0] == 83:
                floor += [put(add(at, d), (1, 0)) for d in ((1, -2, 0), (2, -1, 0), (1, -1, 1), (1, -1, -1), (0, -2, 0))]
            if GROUND.get(block[0], (1, 0))[0] in (12, 13):
                floor += [put(add(at, (0, -2, 0)), (1, 0))]
            floor += [put(add(at, d), b) for d, b in around.items()]
            top.append(put(at, block))
            if above(block):
                top.append(put(add(at, (0, 1, 0)), above(block)))
            pull.append(put(add(at, AROUND[side]), (0, 0)))
        lab.run("gamerule doTileDrops false", *floor)
        lab.run(*top, settle=6)
        before = [lab.bot.block(*at) for _, at in part]
        begin = len(lab.bot.events)
        lab.run(*pull, settle=12)
        when = {}
        for e in lab.since(begin, "block"):
            when.setdefault(tuple(e[2]), (e[0], e[5:]))
        for ((block, side), at), stood in zip(part, before):
            pulled = when.get(tuple(add(at, AROUND[side])))
            gone = when.get(tuple(at))
            out.append({
                "block": block, "side": side, "stood": stood, "after": lab.bot.block(*at),
                "ticks": gone[0] - pulled[0] if gone and pulled else None,
            })
    return out


SHAPES = {
    **{i: [0, 8] for i in (44, 126, 182)}, **{i: [0, 8] for i in (43, 181)},
    **{i: range(8) for i in (53, 67, 108, 109, 114, 128, 134, 135, 136, 156, 163, 164, 180)},
    78: range(8), 29: [0, 1, 2, 5, 8, 9, 10, 13], 33: [0, 1, 2, 5, 8, 9, 10, 13], 34: [0, 1, 2, 5],
    96: [0, 1, 2, 3, 4, 8, 9, 12], 167: [0, 4, 8, 12], 3: [0, 1, 2], 12: [0, 1], 17: [0, 1, 2, 3, 7, 11, 15], 162: [0, 1],
    5: [0, 5], 18: [0, 3], 161: [0], 1: [0, 1], 60: [0, 7], 26: [0, 8], 154: [0, 2], 155: [0, 1, 2], 99: [0, 10, 14],
    98: [0, 3], 97: [0], 145: [0, 1], 118: [0, 3], 120: [0, 4], 86: [0], 107: [0, 4], 54: [2], 130: [2], 146: [2],
    61: [2], 62: [2], 65: [2], 68: [2], 23: [1], 158: [1], 127: [0], 131: [0], 50: [5], 76: [5], 75: [5], 177: [2],
    144: [1], 175: [0], 106: [1], 9: [0], 11: [0], 92: [0], 84: [0, 1], 46: [0], 151: [0], 178: [0],
}
NO_SUPPORT = {0, 8, 10, 36, 51, 90, 119}
# Attached block, offset of what holds it, and what holds it at first.
HELD = [
    *[((i, 0), (0, -1, 0), GROUND.get(i, (1, 0))) for i in (
        6, 32, 37, 38, 39, 40, 55, 59, 104, 105, 141, 142, 115, 81, 83, 171, 92, 140, 70, 72, 147, 148, 66, 27, 28, 157,
        93, 149, 78, 63, 176, 132, 64, 51, 111)],
    ((31, 1), (0, -1, 0), (2, 0)), ((31, 0), (0, -1, 0), (2, 0)), ((175, 0), (0, -1, 0), (2, 0)),
    ((50, 5), (0, -1, 0), (1, 0)), ((76, 5), (0, -1, 0), (1, 0)), ((50, 4), (0, 0, 1), (1, 0)), ((50, 1), (-1, 0, 0), (1, 0)),
    ((69, 5), (0, -1, 0), (1, 0)), ((69, 4), (0, 0, 1), (1, 0)), ((69, 0), (0, 1, 0), (1, 0)),
    ((77, 5), (0, -1, 0), (1, 0)), ((77, 4), (0, 0, 1), (1, 0)), ((77, 0), (0, 1, 0), (1, 0)),
    ((143, 4), (0, 0, 1), (1, 0)),
    ((65, 2), (0, 0, 1), (1, 0)), ((68, 2), (0, 0, 1), (1, 0)), ((177, 2), (0, 0, 1), (1, 0)), ((96, 0), (0, 0, 1), (1, 0)),
    ((131, 2), (0, 0, 1), (1, 0)), ((127, 0), (0, 0, 1), (17, 3)), ((106, 1), (0, 0, 1), (1, 0)),
]


# The same block again is no change and tells nobody, so a good holder is tried starting from another one.
OTHER_GOOD = {(2, 0): (3, 0), (1, 0): (4, 0), (60, 7): (60, 0), (12, 0): (12, 1), (17, 3): (17, 7), (88, 0): (88, 0), (9, 0): (9, 0)}


def what_holds(lab):
    """Every kind of attached block, and what holds it turned into every other block."""
    with_shape = [(i, m) for i in range(1, 198) if i not in NO_SUPPORT for m in SHAPES.get(i, [0])]
    tests = []
    for block, offset, good in HELD:
        for other in with_shape:
            first = good
            if other == good:
                first = {39: (110, 0), 40: (110, 0), 32: (172, 0)}.get(block[0], OTHER_GOOD[good])
            tests.append(((block, offset, first), other))
    spots, out = cells(4, 64), {}
    for start in range(0, len(tests), len(spots)):
        clear(lab)
        part = list(zip(tests[start:], spots))
        floor, top, turn = [], [], []
        for ((block, offset, good), other), at in part:
            under = add(at, offset)
            if offset[1] <= 0:
                floor.append(put(add(under, (0, -1, 0)), (1, 0)))
            floor.append(put(under, good))
            if block[0] == 83:
                floor += [put(add(at, d), (1, 0)) for d in ((1, -2, 0), (2, -1, 0), (1, -1, 1), (1, -1, -1))]
                floor.append(put(add(at, (1, -1, 0)), (9, 0)))
            if block[0] == 111:
                floor += [put(add(under, d), (1, 0)) for d in AROUND[2:]]
            top.append(put(at, block))
            if above(block):
                top.append(put(add(at, (0, 1, 0)), above(block)))
            turn.append(put(under, other))
        lab.run("gamerule doTileDrops false", *floor)
        lab.run(*top, settle=3)
        before = [lab.bot.block(*at) for _, at in part]
        lab.run(*turn, settle=2)
        for (((block, offset, good), other), at), stood in zip(part, before):
            row = out.setdefault(f"{block[0]}:{block[1]}", {"offset": offset, "held": [], "broke": [], "odd": []})
            now, holder = lab.bot.block(*at), lab.bot.block(*add(at, offset))
            if stood is None or stood[0] != block[0] or holder is None or holder[0] != other[0]:
                row["odd"].append([other, stood, now, holder])
            else:
                row["held" if now[0] == block[0] else "broke"].append(other)
        print("holders", min(start + len(spots), len(tests)), "of", len(tests), flush=True)
    return out


def near_cell(spots, at):
    return min(spots, key=lambda s: sum((a - b - 0.5) ** 2 for a, b in zip(at, s)))


def drops(lab, repeat=12):
    """What an attached block leaves when what holds it goes, and in which tick."""
    kinds = [(block, offset, good) for block, offset, good in HELD]
    kinds += [((m[0], m[1]), (0, -1, 0), GROUND.get(m[0], (1, 0))) for m in (
        (59, 7), (141, 7), (142, 7), (104, 7), (105, 7), (115, 3), (31, 2), (175, 2), (175, 3), (175, 1), (175, 4), (175, 5),
        (78, 4), (78, 7), (6, 4), (37, 0), (38, 5), (171, 14), (92, 3), (71, 0), (193, 0), (197, 0), (55, 9))]
    kinds += [((127, 8), (0, 0, 1), (17, 3)), ((127, 4), (0, 0, 1), (17, 3))]
    tests = [k for k in kinds for _ in range(repeat)]
    spots, out = [c for c in cells(5, 50)], []
    for start in range(0, len(tests), len(spots)):
        clear(lab)
        part = list(zip(tests[start:], spots))
        floor, top = [], []
        for (block, offset, good), at in part:
            under = add(at, offset)
            if offset[1] <= 0:
                floor.append(put(add(under, (0, -1, 0)), (1, 0)))
            floor.append(put(under, good))
            if block[0] == 83:
                floor += [put(add(at, d), (1, 0)) for d in ((1, -2, 0), (2, -1, 0), (1, -1, 1), (1, -1, -1))]
                floor.append(put(add(at, (1, -1, 0)), (9, 0)))
            if block[0] == 111:
                floor += [put(add(under, d), (1, 0)) for d in AROUND[2:]]
            top.append(put(at, block))
            if block[0] in (71, 193, 197, 64):
                top.append(put(add(at, (0, 1, 0)), (block[0], 8)))
            if block[0] == 175:
                top.append(put(add(at, (0, 1, 0)), (175, 8)))
        lab.run("gamerule doTileDrops false", *floor)
        lab.run(*top, settle=3)
        lab.run("gamerule doTileDrops true", settle=3)
        begin = len(lab.bot.events)
        lab.run(*[put(add(at, offset), (0, 0)) for (_, offset, _), at in part], settle=14)
        events = lab.bot.events[begin:]
        where, when = {}, {}
        found = {tuple(at): [] for _, at in part}
        for e in events:
            if e[1] == "spawn" and e[3] == 2:
                where[e[2]] = (near_cell([at for _, at in part], e[4]), e[4], e[6], e[0])
            elif e[1] == "item" and e[2] in where:
                cell, at, motion, t = where[e[2]]
                found[tuple(cell)].append([t, e[3], [round(a - b, 3) for a, b in zip(at, cell)], [round(m, 3) for m in motion]])
            elif e[1] == "block":
                when.setdefault(tuple(e[2]), []).append([e[0], *e[3:]])
        for (block, offset, good), at in part:
            pulled = when.get(tuple(add(at, offset)), [[None]])[0][0]
            own = when.get(tuple(at), [])
            out.append({
                "block": block, "good": good,
                "ticks": own[0][0] - pulled if own and pulled else None,
                "items": [[t - pulled if pulled else None, item, at_, motion] for t, item, at_, motion in found[tuple(at)]],
            })
    return out


class Scene:
    """A small build of its own in a free chunk. `steps` are commands or calls with a pause in ticks before each."""

    def __init__(self, name, build, steps, ticks=20, late=()):
        self.name, self.build, self.steps, self.ticks, self.late = name, build, steps, ticks, late


def play(lab, scenes, spacing=16, half=64, y=8):
    """Builds all scenes at once and plays them side by side. Positions in the answer count from the scene's middle."""
    spots, out = [[x + 8, y, z + 8] for x, _, z in cells(spacing, half)], {}
    for start in range(0, len(scenes), len(spots)):
        part = list(zip(scenes[start:], spots))
        clear(lab)
        lab.run("gamerule doTileDrops false")
        depth = max(len(s.build) for s, _ in part)
        for i in range(depth):
            lab.run(*[put(add(at, b[0]), b[1], *b[2:]) for s, at in part if i < len(s.build) for b in s.build[i]], settle=8)
        built = {s.name: len(lab.bot.events) for s, _ in part}
        lab.run("gamerule doTileDrops true", settle=3)
        begin, zero = len(lab.bot.events), lab.bot.now
        depth = max(len(s.steps) for s, _ in part)
        for i in range(depth):
            commands = []
            for s, at in part:
                if i < len(s.steps):
                    for b in s.steps[i]:
                        commands.append(b(at) if callable(b) else put(add(at, b[0]), b[1], *b[2:]))
            pause = max((s.ticks for s, _ in part if i < len(s.steps)), default=10)
            lab.run(*commands, settle=pause)
        ids = {}
        for s, at in part:
            out[s.name] = []
        for e in lab.bot.events[begin:]:
            spot = None
            if e[1] in ("block", "action"):
                spot, rest = e[2], e[3:]
            elif e[1] == "effect":
                spot, rest = e[3], [e[2], e[4]]
            elif e[1] == "sound":
                spot, rest = e[3], [e[2], *e[4:]]
            elif e[1] == "spawn":
                spot, rest = e[4], [e[2], e[3], e[5], e[6]]
            elif e[1] == "item" and e[2] in ids:
                spot, rest = ids[e[2]], e[2:]
            elif e[1] in ("moved", "teleported", "velocity") and e[2] in ids:
                if e[1] == "moved":
                    ids[e[2]] = add(ids[e[2]], e[3])
                elif e[1] == "teleported":
                    ids[e[2]] = e[3]
                spot, rest = ids[e[2]], [e[2], *(e[3:] if e[1] == "velocity" else [])]
            if spot is None:
                continue
            if e[1] == "spawn":
                ids[e[2]] = spot
            for s, at in part:
                if abs(spot[0] - at[0]) <= 8 and abs(spot[2] - at[2]) <= 8:
                    out[s.name].append([e[0] - zero, e[1], [round(a - b, 3) for a, b in zip(spot, at)], *rest])
                    break
        del built
    return out


def support_scenes():
    stone, air = (1, 0), (0, 0)
    column = lambda b, n, ground, extra=(): [[((0, -2, 0), stone), ((0, -1, 0), ground), *extra], [((0, i, 0), b) for i in range(n)]]
    water = [((1, -2, 0), stone), ((2, -1, 0), stone), ((1, -1, 1), stone), ((1, -1, -1), stone), ((1, -1, 0), (9, 0))]
    wall = [((0, i, 1), stone) for i in range(4)]
    return [
        Scene("reeds lose their ground", column((83, 0), 3, (2, 0), water), [[((0, -1, 0), air)]]),
        Scene("reeds lose their water", column((83, 0), 3, (2, 0), water), [[((1, -1, 0), stone)]], 60),
        Scene("reeds lose the middle", column((83, 0), 3, (2, 0), water), [[((0, 1, 0), air)]]),
        Scene("reeds get stone beside", column((83, 0), 2, (2, 0), water), [[((0, 0, 1), stone)]]),
        Scene("cactus gets stone beside", column((81, 0), 3, (12, 0)), [[((1, 1, 0), stone)]]),
        Scene("cactus gets a torch beside", column((81, 0), 3, (12, 0), [((1, 0, 0), stone)][:0]), [[((1, -1, 0), stone), ((1, 0, 0), (50, 5))]]),
        Scene("cactus loses its ground", column((81, 0), 3, (12, 0)), [[((0, -1, 0), air)]]),
        Scene("vines hang and lose the wall", [wall, [((0, 3, 0), (106, 1))], [((0, 2, 0), (106, 1))], [((0, 1, 0), (106, 1))]], [[((0, i, 1), air) for i in range(3)], [((0, 3, 1), air)]], 30),
        Scene("vine on two walls loses one", [[((0, 0, 1), stone), ((-1, 0, 0), stone)], [((0, 0, 0), (106, 3))]], [[((-1, 0, 0), air)], [((0, 0, 1), air)]]),
        Scene("vine below a block loses it", [[((0, 1, 0), stone), ((0, 0, 1), stone)], [((0, 0, 0), (106, 1))]], [[((0, 1, 0), air)], [((0, 0, 1), air)]]),
        Scene("bed loses the foot", [[((0, -1, 0), stone), ((0, -1, 1), stone)], [((0, 0, 0), (26, 0)), ((0, 0, 1), (26, 8))]], [[((0, 0, 0), air)]]),
        Scene("bed loses the head", [[((0, -1, 0), stone), ((0, -1, 1), stone)], [((0, 0, 0), (26, 0)), ((0, 0, 1), (26, 8))]], [[((0, 0, 1), air)]]),
        Scene("bed loses the ground", [[((0, -1, 0), stone), ((0, -1, 1), stone)], [((0, 0, 0), (26, 0)), ((0, 0, 1), (26, 8))]], [[((0, -1, 0), air), ((0, -1, 1), air)]]),
        Scene("door loses the top", [[((0, -1, 0), stone)], [((0, 0, 0), (64, 0)), ((0, 1, 0), (64, 8))]], [[((0, 1, 0), air)]]),
        Scene("door loses the bottom", [[((0, -1, 0), stone)], [((0, 0, 0), (64, 0)), ((0, 1, 0), (64, 8))]], [[((0, 0, 0), air)]]),
        Scene("door loses the ground", [[((0, -1, 0), stone)], [((0, 0, 0), (64, 0)), ((0, 1, 0), (64, 8))]], [[((0, -1, 0), air)]]),
        Scene("sunflower loses the top", [[((0, -1, 0), (2, 0))], [((0, 0, 0), (175, 0)), ((0, 1, 0), (175, 8))]], [[((0, 1, 0), air)]]),
        Scene("sunflower loses the bottom", [[((0, -1, 0), (2, 0))], [((0, 0, 0), (175, 0)), ((0, 1, 0), (175, 8))]], [[((0, 0, 0), air)]]),
        Scene("torch on sand that falls", [[((0, -4, 0), stone), ((0, -3, 0), stone), ((0, -2, 0), stone), ((0, -1, 0), (12, 0))], [((0, 0, 0), (50, 5)), ((1, -1, 0), (50, 2))]], [[((0, -2, 0), air)]]),
        Scene("torch on a block a piston pulls", [[((0, -1, 0), stone), ((0, 0, 0), (29, 5)), ((2, 0, 0), stone)], [((-1, 0, 0), (152, 0))], [((2, 1, 0), (50, 5))], [((2, 0, 1), (50, 3))]], [[((-1, 0, 0), air)]]),
        Scene("torch on a block a piston pushes", [[((0, -1, 0), stone), ((0, 0, 0), (33, 5)), ((1, 0, 0), stone), ((1, 1, 0), (50, 5)), ((1, 0, 1), (50, 3))]], [[((-1, 0, 0), (152, 0))]]),
        Scene("rail on a slope loses the step", [[((0, -1, 0), stone), ((1, 0, 0), stone), ((-1, -1, 0), stone)], [((1, 1, 0), (66, 1))], [((0, 0, 0), (66, 2))]], [[((1, 0, 0), air)]]),
        Scene("carpet and snow on a carpet", [[((0, -1, 0), stone)], [((0, 0, 0), (171, 1))], [((0, 1, 0), (171, 2))]], [[((0, -1, 0), air)]]),
        Scene("pot with a flower loses the ground", [[((0, -1, 0), stone)], [((0, 0, 0), (140, 0), '{Item:"minecraft:red_flower",Data:5}')]], [[((0, -1, 0), air)]]),
        Scene("hook and string lose the wall", [[((-1, 0, 0), stone), ((4, 0, 0), stone), *[((i, -1, 0), stone) for i in range(-1, 5)]], [((0, 0, 0), (131, 3)), ((3, 0, 0), (131, 1))], [((1, 0, 0), (132, 0)), ((2, 0, 0), (132, 0))]], [[((-1, 0, 0), air)]]),
        Scene("wall sign of a wall sign", [[((0, 0, 1), stone)], [((0, 0, 0), (68, 2))], [((0, 0, -1), (68, 2))]], [[((0, 0, 1), air)]]),
        Scene("lily pad on water that goes", [[((0, -2, 0), stone), *[((d[0], -1, d[2]), stone) for d in AROUND[2:]], ((0, -1, 0), (9, 0))], [((0, 0, 0), (111, 0))]], [[((0, -1, 0), (79, 0))], [((0, -1, 0), stone)]]),
        Scene("mushroom in the light", [[((0, -1, 0), stone)], [((0, 0, 0), (39, 0))]], [[((1, -1, 0), stone)]]),
        Scene("mushroom in the dark", [[((x, h, z), stone) for x in (-1, 0, 1) for h in (-1, 0, 1) for z in (-1, 0, 1)]], [[((0, 0, 0), (39, 0))], [((1, -1, 0), (4, 0))], [((0, 1, 0), air)], [((1, -1, 0), stone)]]),
        Scene("wheat in the dark", [[*[((x, h, z), stone) for x in (-1, 0, 1) for h in (-1, 0, 1) for z in (-1, 0, 1)], ((0, -1, 0), (60, 7))]], [[((0, 0, 0), (59, 3))], [((1, 0, 0), (4, 0))], [((1, -1, 0), (4, 0))]]),
        Scene("fire loses its ground", [[((0, -1, 0), (87, 0))], [((0, 0, 0), (51, 0))]], [[((0, -1, 0), air)]]),
        Scene("repeater loses the ground", [[((0, -1, 0), stone), ((1, -1, 0), stone), ((-1, -1, 0), stone)], [((0, 0, 0), (93, 1)), ((1, 0, 0), (55, 0)), ((-1, 0, 0), (152, 0))]], [[((0, -1, 0), air)]]),
        Scene("water meets what it washes away", [[((x, -1, 0), stone) for x in range(-1, 8)], [((1, 0, 0), (50, 5)), ((2, 0, 0), (37, 0)), ((3, 0, 0), (55, 0)), ((4, 0, 0), (66, 0)), ((5, 0, 0), (171, 3)), ((6, 0, 0), (78, 2))]], [[((0, 0, 0), (8, 0))]], 60),
        Scene("lava meets what it burns away", [[((x, -1, 0), stone) for x in range(-1, 5)], [((1, 0, 0), (50, 5)), ((2, 0, 0), (55, 0))]], [[((0, 0, 0), (10, 0))]], 90),
        Scene("cocoa loses the log", [[((0, 0, 1), (17, 3))], [((0, 0, 0), (127, 8))]], [[((0, 0, 1), (17, 0))]]),
        Scene("farmland gets covered", [[((0, -1, 0), (60, 7)), ((2, -1, 0), (60, 7)), ((4, -1, 0), (60, 7)), ((6, -1, 0), (60, 7))], [((0, 0, 0), (59, 4))]], [[((0, 0, 0), stone), ((2, 0, 0), (20, 0)), ((4, 0, 0), (44, 0)), ((6, 0, 0), (86, 0))]]),
    ]


def light_rows(lab):
    """Plants in a closed corridor, a glowstone at its end: which light makes them break when a block beside changes,
    and which when they only get a random tick."""
    out = {}
    plants = [((39, 0), (1, 0)), ((40, 0), (1, 0)), ((59, 3), (60, 7)), ((141, 3), (60, 7)), ((142, 3), (60, 7)), ((104, 3), (60, 7)),
              ((105, 3), (60, 7)), ((6, 0), (3, 0)), ((37, 0), (3, 0)), ((31, 1), (3, 0)), ((115, 0), (88, 0)), ((32, 0), (12, 0)), ((175, 0), (3, 0))]
    for how in ("poke", "random tick"):
        clear(lab)
        lab.run("gamerule randomTickSpeed 0", "gamerule doTileDrops false", "fill -2 5 -4 18 12 56 stone")
        for i, (plant, ground) in enumerate(plants):
            z = i * 4
            lab.run(f"fill 1 7 {z} 15 7 {z} {NAMES[ground[0]]} {ground[1]}", f"fill 1 8 {z} 15 {8 + (plant[0] == 175)} {z} air", put([0, 8, z], (89, 0)))
            lab.run(*[put([x, 8, z], plant) for x in range(1, 16)], *([put([x, 9, z], (175, 8)) for x in range(1, 16)] if plant[0] == 175 else []))
        lab.wait(4)
        if how == "poke":
            lab.run(*[put([x, 8, i * 4 + 1], (4, 0)) for i in range(len(plants)) for x in range(1, 16)], settle=4)
        else:
            lab.run("gamerule randomTickSpeed 4000", settle=30)
            lab.run("gamerule randomTickSpeed 0")
        for i, (plant, _) in enumerate(plants):
            out[f"{how} {plant[0]}"] = [lab.bot.block(x, 8, i * 4) for x in range(1, 16)]
    clear(lab)
    return out


def buckets(lab):
    """A full bucket emptied into the cell of a plant or torch, the player looking down past it."""
    out = {}
    clear(lab)
    for i, block in enumerate([(50, 5), (37, 0), (31, 1), (66, 0), (55, 0), (76, 5), (59, 7), (78, 1), (171, 0)]):
        for j, item in enumerate((326, 327)):
            at = [i * 6 - 20, 4, j * 10]
            ground = GROUND.get(block[0], (1, 0))
            lab.run("gamerule doTileDrops true", put(add(at, (0, -1, 0)), ground), put(at, block), f"tp probe {at[0] + 0.04} {at[1] + 1} {at[2] + 0.04} 0 90", settle=8)
            lab.bot.hold(item)
            lab.wait(4)
            begin, zero = len(lab.bot.events), lab.bot.now
            lab.bot.use_air((item, 1, 0))
            lab.wait(12)
            out[f"{item} on {block[0]}:{block[1]}"] = [
                [e[0] - zero, *e[1:]] for e in lab.since(begin, "block", "spawn", "item", "effect", "sound")][:20]
            lab.run(*[f"fill {x0} 4 -30 {x0 + 23} 7 50 air" for x0 in range(-48, 48, 24)], settle=4)
    return out


def supports(lab):
    lab.run("gamerule randomTickSpeed 0", "gamerule doDaylightCycle false", "gamerule doMobSpawning false", "time set 6000", "weather clear 999999")
    lab.write("supports-scenes.json", play(lab, support_scenes()))
    lab.write("supports-light.json", light_rows(lab))
    lab.write("supports-side.json", which_side(lab))
    lab.write("supports-drops.json", drops(lab))
    lab.write("supports-holders.json", what_holds(lab))
    lab.write("supports-buckets.json", buckets(lab))


# ------------------------------------------------------------------ circuits

STONE, AIR, POWER, DUST, LAMP = (1, 0), (0, 0), (152, 0), (55, 0), (123, 0)
# Repeaters and comparators that take their input from the west.
REPEATER, COMPARATOR = lambda delay: (93, 1 | (delay - 1) << 2), (149, 1)


def command(text):
    return (137, 0), '{Command:"%s"}' % text


def floor(x0, x1, z0=-1, z1=1, y=-1):
    return [((x, y, z), STONE) for x in range(x0, x1 + 1) for z in range(z0, z1 + 1)]


def pulse(length, target):
    """Sets a redstone block at `target` for so many ticks after power comes to (-7, 0, 6): two command blocks,
    one of them behind a repeater. A command block waits one tick, for both alike."""
    x, y, z = target
    far = {2: 1, 4: 2, 6: 3, 8: 4}[length]
    place = lambda at, what: f"setblock ~{x - at[0]} ~{y - at[1]} ~{z - at[2]} {what}"
    a, b = (-7, 0, 5), (-5, 0, 6)
    return [(a, *command(place(a, "redstone_block"))), ((-6, 0, 6), REPEATER(far)), (b, *command(place(b, "air")))]


def circuit_scenes():
    on = lambda at=(-1, 0, 0): [(at, POWER)]
    off = lambda at=(-1, 0, 0): [(at, AIR)]
    row = floor(-2, 7)
    out = []
    for name, base in (("plain", 33), ("sticky", 29)):
        out.append(Scene(f"{name} piston pushes a stone and goes back", [row, [((0, 0, 0), (base, 5)), ((1, 0, 0), STONE)]], [on(), off()], 12))
        out.append(Scene(f"{name} piston pushes nothing and goes back", [row, [((0, 0, 0), (base, 5))]], [on(), off()], 12))
        out.append(Scene(f"{name} piston power comes and goes in one tick", [row, [((0, 0, 0), (base, 5)), ((1, 0, 0), STONE)]], [on() + off()], 20))
        for length in (2, 4, 6):
            out.append(Scene(f"{name} piston pulse of {length}", [row + floor(-7, -5, 5, 7), [((0, 0, 0), (base, 5)), ((1, 0, 0), STONE), *pulse(length, (-1, 0, 0))]], [[((-7, 0, 6), POWER)]], 30))
        out.append(Scene(f"{name} piston pushes 12", [[((0, 0, 0), (base, 1)), *[((0, i, 0), STONE) for i in range(1, 13)]]], [on(), off()], 12))
        out.append(Scene(f"{name} piston pushes 13", [[((0, 0, 0), (base, 1)), *[((0, i, 0), STONE) for i in range(1, 14)]]], [on()], 12))
        out.append(Scene(f"{name} piston loses its head", [row, [((0, 0, 0), (base, 5))], on()], [[((1, 0, 0), AIR)]], 10))
        out.append(Scene(f"{name} piston loses its base", [row, [((0, 0, 0), (base, 5))], on()], [[((0, 0, 0), AIR)]], 10))
        out.append(Scene(f"{name} piston in front of a stand", [row, [((0, 0, 0), (base, 5))]], [[lambda at: f"summon ArmorStand {at[0] + 1.3} {at[1]} {at[2] + 0.5}"], [], on(), off()], 20))
        out.append(Scene(f"{name} piston pushes a stone at a stand", [row, [((0, 0, 0), (base, 5)), ((1, 0, 0), STONE)]], [[lambda at: f"summon ArmorStand {at[0] + 2.3} {at[1]} {at[2] + 0.5}"], [], on(), off()], 20))
        out.append(Scene(f"{name} piston lifts a stand on a stone", [[((0, 0, 0), (base, 1)), ((0, 1, 0), STONE)]], [[lambda at: f"summon ArmorStand {at[0] + 0.5} {at[1] + 2} {at[2] + 0.5}"], [], on(), off()], 20))
        out.append(Scene(f"{name} piston lifts a stand on slime", [[((0, 0, 0), (base, 1)), ((0, 1, 0), (165, 0))]], [[lambda at: f"summon ArmorStand {at[0] + 0.5} {at[1] + 2} {at[2] + 0.5}"], [], on(), off()], 30))
        sides = [((1, 1, 0), (1, 1)), ((1, 0, 1), (1, 2)), ((1, 0, -1), (1, 3)), ((1, -1, 0), (1, 4)), ((2, 0, 0), (1, 5))]
        out.append(Scene(f"{name} piston pushes slime with stone on five sides", [[((0, 0, 0), (base, 5)), ((1, 0, 0), (165, 0)), *sides]], [on(), off()], 12))
        out.append(Scene(f"{name} piston slime next to obsidian", [[((0, 0, 0), (base, 5)), ((1, 0, 0), (165, 0)), ((1, 0, 1), (49, 0)), ((1, 1, 0), STONE)]], [on(), off()], 12))
        out.append(Scene(f"{name} piston slime, its stone runs against obsidian", [[((0, 0, 0), (base, 5)), ((1, 0, 0), (165, 0)), ((1, 1, 0), STONE), ((2, 1, 0), (49, 0))]], [on(), off()], 12))
        out.append(Scene(f"{name} piston slime, its stone pushes another", [[((0, 0, 0), (base, 5)), ((1, 0, 0), (165, 0)), ((1, 1, 0), STONE), ((2, 1, 0), (4, 0)), ((3, 1, 0), (5, 0))]], [on(), off()], 12))
        out.append(Scene(f"{name} piston slime chain", [[((0, 0, 0), (base, 5)), ((1, 0, 0), (165, 0)), ((1, 1, 0), (165, 0)), ((1, 2, 0), (165, 0)), ((1, 2, 1), (4, 0)), ((0, 2, 0), (5, 0))]], [on(), off()], 12))
        out.append(Scene(f"{name} piston slime with a torch and a flower pot beside", [[((0, 0, 0), (base, 5)), ((1, -1, 0), STONE), ((1, -1, 1), (49, 0)), ((1, 0, 0), (165, 0))], [((1, 0, 1), (50, 5))]], [on(), off()], 12))
        for count in (11, 12):
            cells_ = [((1, i, 0), (165, 0)) for i in range(6)] + [((1, i, 1), STONE) for i in range(6)] + [((2, 0, 0), STONE)]
            cells_ = cells_[: count + 1]
            out.append(Scene(f"{name} piston slime tower with {len(cells_)} blocks", [[((0, 0, 0), (base, 5)), *cells_]], [on(), off()], 12))
        out.append(Scene(f"{name} piston pulls slime with a stone beside", [[((0, 0, 0), (base, 5)), ((2, 0, 0), (165, 0)), ((2, 1, 0), STONE), ((3, 0, 0), (4, 0))]], [on((-1, 0, 0)), off()], 12))
        out.append(Scene(f"{name} piston with power above its side", [row, [((0, 0, 0), (base, 5))]], [[((-1, 1, 0), POWER)], [((0, 0, 1), STONE)], [((-1, 1, 0), AIR)], [((0, 0, 1), AIR)]], 10))
        out.append(Scene(f"{name} piston with power two above", [row, [((0, 0, 0), (base, 5))]], [[((0, 2, 0), POWER)], [((0, 0, 1), STONE)], [((0, 2, 0), AIR)], [((0, 0, 1), AIR)]], 10))
        out.append(Scene(f"{name} piston with power above its side and a change two away", [row, [((0, 0, 0), (base, 5))]], [[((-1, 1, 0), POWER)], [((0, 0, 2), STONE)], [((0, 2, 0), STONE)], [((-2, 0, 0), STONE)]], 10))
        out.append(Scene(f"{name} piston up with power in front of it", [row, [((0, 0, 0), (base, 5))]], [[((1, 0, 0), POWER)], [((0, 0, 1), STONE)]], 10))
    out.append(Scene("lever above the side of a piston", [row, [((0, 0, 0), (33, 5)), ((-1, 1, 0), (69, 5))]], [[((-1, 1, 0), (69, 13))], [((0, 0, 1), STONE)]], 10))
    out.append(Scene("dust above the side of a piston", [row, [((0, 0, 0), (33, 5)), ((-1, 0, 0), STONE)], [((-1, 1, 0), DUST), ((-2, 0, 0), STONE)]], [[((-2, 1, 0), POWER)], [((-2, 1, 0), AIR)]], 10))
    for delay in (1, 2, 3, 4):
        out.append(Scene(f"repeater {delay}", [row, [((1, 0, 0), REPEATER(delay)), ((2, 0, 0), LAMP)]], [on((0, 0, 0)), off((0, 0, 0))], 20))
        for length in (2, 4, 6):
            out.append(Scene(f"repeater {delay} gets a pulse of {length}", [row + floor(-7, -5, 5, 7), [((1, 0, 0), REPEATER(delay)), ((2, 0, 0), DUST), *pulse(length, (0, 0, 0))]], [[((-7, 0, 6), POWER)]], 40))
    for length in (2, 4):
        out.append(Scene(f"comparator gets a pulse of {length}", [row + floor(-7, -5, 5, 7), [((1, 0, 0), COMPARATOR), ((2, 0, 0), DUST), *pulse(length, (0, 0, 0))]], [[((-7, 0, 6), POWER)]], 30))
        out.append(Scene(f"torch gets a pulse of {length}", [row + floor(-7, -5, 5, 7), [((1, 0, 0), STONE), *pulse(length, (0, 0, 0))], [((2, 0, 0), (76, 1))], [((3, 0, 0), DUST)]], [[((-7, 0, 6), POWER)]], 30))
        out.append(Scene(f"lamp gets a pulse of {length}", [row + floor(-7, -5, 5, 7), [((1, 0, 0), LAMP), *pulse(length, (0, 0, 0))]], [[((-7, 0, 6), POWER)]], 30))
    out.append(Scene("comparator", [row, [((1, 0, 0), COMPARATOR), ((2, 0, 0), LAMP)]], [on((0, 0, 0)), off((0, 0, 0))], 12))
    out.append(Scene("torch on a stone", [row, [((1, 0, 0), STONE)], [((2, 0, 0), (76, 1)), ((1, 1, 0), (76, 5))], [((3, 0, 0), DUST)]], [on((0, 0, 0)), off((0, 0, 0))], 12))
    out.append(Scene("lamp", [row, [((1, 0, 0), LAMP)]], [on((0, 0, 0)), off((0, 0, 0))], 12))
    out.append(Scene("repeater locked from the side", [row, [((1, 0, 0), REPEATER(1)), ((1, 0, 1), (93, 0)), ((2, 0, 0), DUST)]], [on((0, 0, 0)), [((1, 0, 2), POWER)], off((0, 0, 0)), [((1, 0, 2), AIR)]], 12))
    out.append(Scene("torch that burns out", [floor(-1, 4, -1, 2), [((1, 0, 0), STONE)], [((1, 1, 0), DUST), ((2, 0, 0), DUST), ((2, 1, 0), AIR)]], [[((0, 0, 0), (76, 2))], [((1, 1, 0), DUST), ((0, 1, 0), STONE)]], 100))
    out.append(Scene("torch under its own dust", [[((0, 0, 0), STONE), ((1, 0, 0), STONE), ((0, 2, 0), STONE), ((1, 1, 0), STONE)], [((0, 1, 1), AIR), ((0, 1, 0), DUST)]], [[((0, 0, 1), (76, 3)), ((0, 1, 1), STONE)], [((0, 1, 1), AIR)]], 60))
    for name, button in (("stone", 77), ("wooden", 143)):
        out.append(Scene(f"{name} button pressed by setblock", [row, [((0, 0, 0), (button, 5))]], [[((0, 0, 0), (button, 13))]], 50))
    for name, plate in (("stone", 70), ("wooden", 72), ("gold", 147), ("iron", 148)):
        for what in ("ArmorStand", "Item"):
            tag = ' {Item:{id:"stone",Count:1b},PickupDelay:32767s}' if what == "Item" else ""
            call = lambda at, what=what, tag=tag: f"summon {what} {at[0] + 0.5} {at[1] + 0.2} {at[2] + 0.5}{tag}"
            gone = lambda at, what=what: f"kill @e[type={what},x={at[0]},y={at[1]},z={at[2]},r=2]"
            out.append(Scene(f"{name} plate with {what}", [row, [((0, 0, 0), (plate, 0)), ((1, 0, 0), DUST)]], [[call], [gone]], 40))
            out.append(Scene(f"{name} plate with 3 {what}", [row, [((0, 0, 0), (plate, 0)), ((1, 0, 0), DUST)]], [[call, call, call], [gone]], 40))
    for name, block, top in (("wooden door", (64, 0), (64, 8)), ("iron door", (71, 0), (71, 8))):
        out.append(Scene(name, [row, [((1, 0, 0), block), ((1, 1, 0), top)]], [on((0, 0, 0)), off((0, 0, 0))], 8))
    for name, block in (("trapdoor", (96, 0)), ("iron trapdoor", (167, 0)), ("gate", (107, 0)), ("spruce gate", (183, 0))):
        out.append(Scene(name, [row, [((1, 0, 1), STONE), ((1, 0, 0), block)]], [on((0, 0, 0)), off((0, 0, 0))], 8))
    return out


def holds(items, slots=1):
    """A chest's tag with so many stones in it."""
    parts, left, i = [], items, 0
    while left > 0:
        parts.append('{Slot:%db,id:"stone",Count:%db,Damage:0s}' % (i, min(left, 64)))
        left, i = left - 64, i + 1
    return "{Items:[%s]}" % ",".join(parts)


def container_scenes():
    row, out = floor(-2, 4), []
    boxes = (("chest", (54, 3), 27), ("trapped chest", (146, 3), 27), ("furnace", (61, 3), 3), ("hopper", (154, 8), 5), ("dispenser", (23, 3), 9), ("dropper", (158, 3), 9))

    def reads(name, first, tag="", through=False, steps=([],)):
        shift = 1 if through else 0
        build = [row, [((0, 0, 0), first, tag) if tag else ((0, 0, 0), first), *([((1, 0, 0), STONE)] if through else []), ((2 + shift, 0, 0), DUST)], [((1 + shift, 0, 0), COMPARATOR)]]
        out.append(Scene(name, build, list(steps), 6))

    for name, block, slots in boxes:
        full = slots * 64
        for items in sorted({0, 1, 2, full // 15, full // 14, full // 14 + 1, full // 2, full - 1, full}):
            reads(f"{name} with {items}", block, holds(items))
        reads(f"{name} with {full // 2} behind a stone", block, holds(full // 2), True)
    reads("chest with an egg stack", (54, 3), '{Items:[{Slot:0b,id:"egg",Count:16b}]}')
    reads("chest with 5 swords", (54, 3), "{Items:[%s]}" % ",".join('{Slot:%db,id:"iron_sword",Count:1b}' % i for i in range(5)))
    for i in range(7):
        reads(f"cake {i}", (92, i))
    for i in range(4):
        reads(f"cauldron {i}", (118, i))
    for i in (0, 4):
        reads(f"end frame {i}", (120, i))
    for i, record in enumerate(["13", "cat", "blocks", "chirp", "far", "mall", "mellohi", "stal", "strad", "ward", "11", "wait"]):
        reads(f"jukebox {record}", (84, 1), '{RecordItem:{id:"record_%s",Count:1b}}' % record)
    for i in (0, 1, 7, 20):
        reads(f"command block {i}", (137, 0), "{SuccessCount:%d}" % i)
    reads("brewing stand full", (117, 0), '{Items:[{Slot:0b,id:"potion",Count:1b},{Slot:1b,id:"potion",Count:1b},{Slot:2b,id:"potion",Count:1b},{Slot:3b,id:"nether_wart",Count:64b}]}')
    reads("brewing stand with wart", (117, 0), '{Items:[{Slot:3b,id:"nether_wart",Count:64b}]}')
    for turn in range(8):
        frame = lambda at, turn=turn: 'summon ItemFrame %d %d %d {TileX:%d,TileY:%d,TileZ:%d,Facing:1b,Item:{id:"stone",Count:1b},ItemRotation:%db}' % (*at, *at, turn)
        reads(f"item frame turned {turn}", AIR, "", True, steps=([frame], [((3, 0, 1), STONE)], [((2, 1, 0), STONE)]))
    fill = lambda slot, count: (lambda at: f"replaceitem block {at[0]} {at[1]} {at[2]} slot.container.{slot} stone {count}")
    reads("chest is filled while the comparator watches", (54, 3), "", steps=([fill(0, 64)], [fill(1, 64)], [fill(0, 0)]))
    reads("chest is filled behind a stone", (54, 3), "", True, steps=([fill(0, 64)], [fill(1, 64)], [fill(0, 0)]))
    reads("cake is eaten while the comparator watches", (92, 0), steps=([((0, 0, 0), (92, 3))], [((0, 0, 0), AIR)]))
    reads("cauldron is filled while the comparator watches", (118, 0), steps=([((0, 0, 0), (118, 3))], [((0, 0, 0), (118, 1))]))
    return out


def device_scenes():
    out = []
    wire = [[((-1, 0, 0), STONE), ((5, 0, 0), STONE), *floor(-1, 5, 0, 1)], [((0, 0, 0), (131, 3)), ((4, 0, 0), (131, 1)), *[((i, 0, 0), (132, 0)) for i in (1, 2, 3)]]]
    stand = lambda at: f"summon ArmorStand {at[0] + 2.5} {at[1]} {at[2] + 0.5}"
    item = lambda at: f'summon Item {at[0] + 2.5} {at[1] + 0.1} {at[2] + 0.5} {{Item:{{id:"stone",Count:1b}},PickupDelay:32767s}}'
    gone = lambda at: f"kill @e[type=!Player,x={at[0] + 2},y={at[1]},z={at[2]},r=3]"
    out.append(Scene("tripwire laid last in the middle", [wire[0], wire[1][:-2] + wire[1][-1:]], [[((2, 0, 0), (132, 0))]], 20))
    out.append(Scene("tripwire laid, then the hook", [wire[0], wire[1][1:]], [[((0, 0, 0), (131, 3))]], 20))
    full = [wire[0], [((4, 0, 0), (131, 1)), *[((i, 0, 0), (132, 0)) for i in (1, 2, 3)]], [((0, 0, 0), (131, 3))], [((-1, 1, 0), DUST), ((-1, 0, 1), DUST), ((1, 1, 0), AIR)]]
    out.append(Scene("tripwire with a stand", full, [[stand], [gone]], 40))
    out.append(Scene("tripwire with an item", full, [[item], [gone]], 40))
    out.append(Scene("tripwire cut by a command", full, [[((2, 0, 0), AIR)]], 40))
    out.append(Scene("tripwire loses a hook", full, [[((4, 0, 0), AIR)]], 40))
    notes = [0, 1, 5, 12, 13, 24]
    for n in notes:
        out.append(Scene(f"note {n}", [[((0, -1, 0), (2, 0)), ((0, 0, 0), (25, 0), "{note:%db}" % n)]], [[((1, 0, 0), POWER)], [((0, 0, 1), STONE)], [((1, 0, 0), AIR)], [((1, 0, 0), POWER)]], 8))
    for under in (0, 1, 2, 3, 4, 5, 12, 13, 17, 20, 24, 35, 42, 45, 46, 47, 49, 79, 82, 86, 87, 88, 89, 95, 103, 121, 152, 155, 165, 169, 170, 171, 54, 58, 85, 145, 7, 173, 133, 19, 18, 130, 23, 61, 84, 25, 99, 159, 174, 65):
        out.append(Scene(f"note on {under}", [[((0, -1, 0), (under, 0)), ((0, 0, 0), (25, 0), "{note:3b}")]], [[((1, 0, 0), POWER)]], 8))
    for over in (1, 20, 50, 171, 9, 44):
        out.append(Scene(f"note under {over}", [[((0, -1, 0), STONE), ((0, 0, 0), (25, 0), "{note:3b}"), ((0, 1, 0), (over, 5 if over == 50 else 0))]], [[((1, 0, 0), POWER)]], 8))
    return out


RANDOM_PARTS = [
    *[(55, 0)] * 9, *[(93, m) for m in range(8)], *[(149, m) for m in (0, 1, 2, 3, 4, 5, 6, 7)], (1, 0), (1, 0), (1, 0), (1, 0), (1, 0),
    (123, 0), (123, 0), (76, 5), (76, 5), (76, 1), (76, 2), (76, 3), (76, 4), (20, 0), (44, 8), (152, 0), (96, 0), (107, 0),
]


def random_scenes(count=110, seed=189):
    """Small heaps of redstone parts with two levers that are thrown again and again."""
    import random

    dice, out = random.Random(seed), []
    for n in range(count):
        base = floor(-3, 3, -3, 3)
        spots = [(x, 0, z) for x in range(-2, 3) for z in range(-2, 3)]
        dice.shuffle(spots)
        levers, lay = spots[:2], {}
        for spot in spots[2 : 2 + dice.randint(8, 20)]:
            lay[spot] = dice.choice(RANDOM_PARTS)
        solid = [s for s, b in lay.items() if b == STONE]
        upper = {(x, 1, z): dice.choice([(55, 0), (55, 0), (76, 5), (93, dice.randint(0, 3))]) for x, _, z in solid if dice.random() < 0.6}
        walls = {50, 75, 76}
        keep = {}
        for (x, y, z), block in lay.items():
            if block[0] in walls and block[1] != 5:
                dx, dz = {1: (-1, 0), 2: (1, 0), 3: (0, -1), 4: (0, 1)}[block[1]]
                if lay.get((x + dx, y, z + dz)) != STONE:
                    block = (55, 0)
            if block[0] == 96 and lay.get((x, y, z + 1)) != STONE:
                block = (55, 0)
            keep[(x, y, z)] = block
        first = [(s, b) for s, b in keep.items() if b[0] in (1, 20, 44, 123, 152)]
        then = [(s, b) for s, b in keep.items() if b[0] not in (1, 20, 44, 123, 152)] + [(s, (69, 5)) for s in levers]
        steps = [[(levers[i % 2], (69, 13 if i % 4 < 2 else 5))] for i in range(6)]
        scene = Scene(f"random {n}", [base, first, then, list(upper.items())], steps, 24)
        out.append(scene)
    return out


def written(scenes):
    """The builds as plain data, so that a test can lay them out again."""
    plain = lambda part: [[list(b[0]), *b[1], *b[2:]] if not callable(b) else b([0, 0, 0]) for b in part]
    return {s.name: {"build": [plain(p) for p in s.build], "steps": [plain(p) for p in s.steps], "ticks": s.ticks} for s in scenes}


def quiet(lab, speed=0):
    lab.run(f"gamerule randomTickSpeed {speed}", "gamerule doDaylightCycle false", "gamerule doMobSpawning false", "time set 6000", "weather clear 999999")


def circuits(lab):
    quiet(lab)
    for name, scenes in (("circuits", circuit_scenes()), ("containers", container_scenes()), ("devices", device_scenes()), ("random", random_scenes())):
        lab.write(f"{name}-builds.json", written(scenes))
        lab.write(f"{name}.json", play(lab, scenes))
    daylight(lab)
    pushes(lab)


def daylight(lab):
    """What a daylight sensor gives at each time of the day, and in which tick it changes."""
    clear(lab)
    spots = {"open": [0, 8, 0], "glass above": [4, 8, 0], "two leaves above": [8, 8, 0], "stone above": [12, 8, 0], "open, turned over": [16, 8, 0], "water above": [20, 8, 0]}
    lab.run(*[put(at, (178 if "turned" in name else 151, 0)) for name, at in spots.items()],
            put([4, 10, 0], (20, 0)), put([8, 10, 0], (18, 4)), put([8, 11, 0], (18, 4)), put([12, 10, 0], STONE),
            put([20, 9, 0], (9, 0)), *[put([20 + d[0], 9, d[2]], STONE) for d in AROUND[2:]])
    out = {"table": {}, "changes": []}
    for sky in ("clear", "rain", "thunder"):
        lab.run(f"weather {sky} 999999", settle=110 if sky != "clear" else 30)
        for time_ in range(0, 24000, 250 if sky == "clear" else 1000):
            lab.run(f"time set {time_}", settle=24)
            out["table"][f"{sky} {time_}"] = {name: lab.bot.block(*at)[1] for name, at in spots.items()}
    out["changes"] = [[e[0], e[2], *e[3:]] for e in lab.since(0, "block") if e[3] in (151, 178)][-400:]
    lab.write("daylight.json", out)


def pushes(lab):
    """Every block in front of a piston: pushed, pulled back, broken or in the way."""
    lab.run("weather clear 999999", "time set 6000")
    blocks = [(i, m) for i in range(1, 198) if i not in (36, 119, 90) for m in ([0, 8] if i in (29, 33) else SHAPES.get(i, [0])[:1])]
    spots, out = cells(8, 64), {}
    for start in range(0, len(blocks), len(spots)):
        clear(lab)
        part = list(zip(blocks[start:], spots))
        lab.run("gamerule doTileDrops true", *[c for _, at in part for c in (put(add(at, (0, -1, 0)), STONE), put(add(at, (1, -1, 0)), STONE), put(add(at, (2, -1, 0)), STONE), put(at, (29, 5)))])
        lab.run(*[put(add(at, (1, 0, 0)), b) for b, at in part], settle=1)
        begin, zero = len(lab.bot.events), lab.bot.now
        lab.run(*[put(add(at, (-1, 0, 0)), POWER) for _, at in part], settle=8)
        for b, at in part:
            out[f"{b[0]}:{b[1]}"] = {"out": [lab.bot.block(*add(at, (i, 0, 0))) for i in range(3)]}
        lab.run(*[put(add(at, (-1, 0, 0)), AIR) for _, at in part], settle=8)
        for b, at in part:
            out[f"{b[0]}:{b[1]}"]["back"] = [lab.bot.block(*add(at, (i, 0, 0))) for i in range(3)]
            out[f"{b[0]}:{b[1]}"]["items"] = []
        where = {}
        for e in lab.bot.events[begin:]:
            if e[1] == "spawn" and e[3] == 2:
                where[e[2]] = min(part, key=lambda p: sum((a - b) ** 2 for a, b in zip(p[1], e[4])))[0]
            elif e[1] == "item" and e[2] in where:
                b = where[e[2]]
                out[f"{b[0]}:{b[1]}"]["items"].append([e[0] - zero, e[3]])
    lab.write("pushes.json", out)


# ------------------------------------------------------------------ saved ticks

FAR = 2000


def far_build():
    stone = (1, 0)
    floor = [((x, 3, z), stone) for x in range(0, 30) for z in range(0, 3)]
    del floor
    ring = [((0, 4, 0), (93, 1 | 12)), ((1, 4, 0), (55, 0)), ((2, 4, 0), (93, 1 | 12)), ((3, 4, 0), (55, 0)),
            ((3, 4, 1), (55, 0)), ((3, 4, 2), (55, 0)), ((2, 4, 2), (93, 3 | 12)), ((1, 4, 2), (55, 0)),
            ((0, 4, 2), (93, 3 | 12)), ((-1, 4, 2), (55, 0)), ((-1, 4, 1), (55, 0)), ((-1, 4, 0), (55, 0))]
    weak = [((8, 4, 0), (152, 0)), ((9, 4, 0), (149, 1 | 4)), ((10, 4, 0), (55, 0)), ((11, 4, 0), (55, 0)),
            ((9, 4, 1), (55, 0)), ((9, 4, 2), (55, 0)), ((9, 4, 3), (55, 0)), ((9, 4, 4), (55, 0)), ((9, 4, 5), (152, 0))]
    still = [((16, 4, 0), stone), ((16, 5, 0), stone), ((24, 4, 0), (87, 0)), ((24, 5, 0), (51, 0)), ((26, 4, 0), (124, 0))]
    return ring, weak, still


def near(at):
    return [at[0] + FAR, at[1], at[2] + FAR]


def waiting(lab):
    """The waiting ticks and comparators of the saved chunks around the far build."""
    ticks, tiles = [], []
    for cx, cz, nbt in lab.chunks():
        level = nbt.get("Level", {})
        if abs(cx - (FAR >> 4)) <= 4 and abs(cz - (FAR >> 4)) <= 4:
            for t in level.get("TileTicks", []):
                ticks.append({**t, "x": t["x"] - FAR, "z": t["z"] - FAR, "LastUpdate": level["LastUpdate"]})
            for t in level.get("TileEntities", []):
                tiles.append({k: v for k, v in t.items() if k in ("id", "x", "y", "z", "OutputSignal")})
    return {"ticks": ticks, "tiles": tiles}


def far_events(lab, begin, zero):
    out = []
    for e in lab.since(begin, "block", "unload", "effect"):
        if e[1] == "block":
            x, y, z = e[2]
            if abs(x - FAR) < 64 and abs(z - FAR) < 64:
                out.append([e[0] - zero, [x - FAR, y, z - FAR], *e[3:]])
    return out


def saved(lab):
    out = {}
    lab.run("gamerule randomTickSpeed 0", "gamerule doDaylightCycle false", "gamerule doMobSpawning false", "time set 6000", "weather clear 999999")
    lab.go(FAR + 0.5, 20, FAR + 0.5)
    ring, weak, still = far_build()
    lab.run(*[put(near(at), b) for at, b in ring + weak + still], settle=10)
    # One pulse into the ring: it runs round for ever.
    lab.run(put(near((-1, 4, -1)), (152, 0)), settle=4)
    lab.run(put(near((-1, 4, -1)), (0, 0)), settle=40)

    def press():
        """Starts everything that waits: a wooden button, a lamp going out, lava and water that flow, sand."""
        at = near((16, 4, 1))
        lab.run(
            put(at, (143, 3)), put(near((20, 4, 10)), (10, 0)), put(near((20, 4, -20)), (8, 0)),
            put(near((26, 4, 1)), (152, 0)), put(near((30, 4, 0)), (12, 0)), settle=1)
        lab.run(f"tp probe {FAR + 16.5} 4 {FAR + 3.5}", settle=6)
        lab.bot.use(at, 3, None)
        lab.wait(3)
        lab.run(put(near((26, 4, 1)), (0, 0)), settle=0)

    def part(name, leave, back):
        press()
        zero = lab.bot.now
        start = leave()
        out[name + " left"] = {"at": start - zero, "events": far_events(lab, 0, zero)}
        first = back()
        lab.wait(160)
        loaded = lab.bot.now if first is None else first
        out[name + " back"] = {"events": [e for e in far_events(lab, 0, loaded) if e[0] >= 0], "zero": loaded}

    def walk_off():
        t = lab.bot.now
        lab.run(f"tp probe {FAR + 1500.5} 20 {FAR + 0.5}", settle=0)
        lab.wait(300)
        lab.save()
        out["walk saved"] = waiting(lab)
        lab.wait(300)
        out["walk saved later"] = waiting(lab)
        return t

    def walk_back():
        print("chunks around the player", len(lab.bot.columns), lab.bot.at, flush=True)
        t = lab.bot.now
        lab.go(FAR + 0.5, 20, FAR + 0.5)
        return t

    part("walk", walk_off, walk_back)
    out["walk snapshot"] = far_view(lab)

    def quit_():
        t = lab.bot.now
        lab.stop()
        out["restart saved"] = waiting(lab)
        return t

    def again():
        lab.start()
        end = lab.bot.now
        import time as clock
        clock.sleep(2)
        lab.ticking = lab.bot.now > end
        out["clock runs on after the restart"] = lab.ticking
        if not lab.ticking:
            lab.clock()
        ticks = [e[0] for e in lab.bot.events if e[1] == "tick"]
        return ticks[0] if ticks else None

    lab.run(*[put(near(at), (0, 0)) for at in ((16, 4, 1), (20, 4, 10), (20, 4, -20), (30, 4, 0))], settle=200)
    part("restart", quit_, again)
    out["restart snapshot"] = far_view(lab)
    lab.write("saved.json", out)


def far_view(lab):
    return {f"{x} {z}": lab.bot.block(FAR + x, 4, FAR + z) for x in range(-2, 12) for z in range(0, 3)}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--only", nargs="+", default=["supports", "saved", "circuits"])
    args = ap.parse_args()
    for part in args.only:
        lab = Lab(args.work, os.path.abspath(args.out), world=part)
        try:
            lab.clock()
            globals()[part](lab)
        finally:
            lab.stop()


if __name__ == "__main__":
    main()
