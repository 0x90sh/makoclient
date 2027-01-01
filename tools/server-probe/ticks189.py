#!/usr/bin/env python3
"""What blocks of Minecraft 1.8.9 do by themselves, asked from a real server (see server189.py).

  supports   which neighbour every attached block needs, which blocks hold it, when it breaks and what it drops
  saved      which waiting block ticks are in a saved chunk and how they go on after a restart or an unload

Usage: ticks189.py --work DIR --out DIR [--only supports saved]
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
        93, 94, 149, 150, 78, 63, 176, 132, 64, 26, 51, 111)],
    ((31, 1), (0, -1, 0), (2, 0)), ((31, 0), (0, -1, 0), (2, 0)), ((175, 0), (0, -1, 0), (2, 0)),
    ((50, 5), (0, -1, 0), (1, 0)), ((76, 5), (0, -1, 0), (1, 0)), ((50, 4), (0, 0, 1), (1, 0)), ((50, 1), (-1, 0, 0), (1, 0)),
    ((69, 5), (0, -1, 0), (1, 0)), ((69, 4), (0, 0, 1), (1, 0)), ((69, 0), (0, 1, 0), (1, 0)),
    ((77, 5), (0, -1, 0), (1, 0)), ((77, 4), (0, 0, 1), (1, 0)), ((77, 0), (0, 1, 0), (1, 0)),
    ((143, 4), (0, 0, 1), (1, 0)),
    ((65, 2), (0, 0, 1), (1, 0)), ((68, 2), (0, 0, 1), (1, 0)), ((177, 2), (0, 0, 1), (1, 0)), ((96, 0), (0, 0, 1), (1, 0)),
    ((131, 2), (0, 0, 1), (1, 0)), ((127, 0), (0, 0, 1), (17, 3)), ((106, 1), (0, 0, 1), (1, 0)),
]


def what_holds(lab):
    """Every kind of attached block, and what holds it turned into every other block."""
    with_shape = [(i, m) for i in range(1, 198) if i not in NO_SUPPORT for m in SHAPES.get(i, [0])]
    tests = [(held, other) for held in HELD for other in with_shape]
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
            row = out.setdefault(f"{block[0]}:{block[1]}", {"offset": offset, "good": good, "held": [], "broke": [], "odd": []})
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
        Scene("water meets what it washes away", [[((x, -1, 0), stone) for x in range(-1, 8)], [((1, 0, 0), (50, 5)), ((2, 0, 0), (37, 0)), ((3, 0, 0), (55, 0)), ((4, 0, 0), (66, 0)), ((5, 0, 0), (171, 3)), ((6, 0, 0), (78, 2))]], [[((0, 0, 0), (9, 0))]], 60),
        Scene("lava meets what it burns away", [[((x, -1, 0), stone) for x in range(-1, 5)], [((1, 0, 0), (50, 5)), ((2, 0, 0), (55, 0))]], [[((0, 0, 0), (11, 0))]], 90),
        Scene("cocoa loses the log", [[((0, 0, 1), (17, 3))], [((0, 0, 0), (127, 8))]], [[((0, 0, 1), (17, 0))]]),
        Scene("farmland gets covered", [[((0, -1, 0), (60, 7)), ((2, -1, 0), (60, 7)), ((4, -1, 0), (60, 7)), ((6, -1, 0), (60, 7))], [((0, 0, 0), (59, 4))]], [[((0, 0, 0), stone), ((2, 0, 0), (20, 0)), ((4, 0, 0), (44, 0)), ((6, 0, 0), (86, 0))]]),
    ]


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
            lab.run(put(at, (0, 0)))
    return out


def supports(lab):
    lab.run("gamerule randomTickSpeed 0", "gamerule doDaylightCycle false", "gamerule doMobSpawning false", "time set 6000", "weather clear 999999", "tp probe 0.5 40 0.5")
    lab.wait(60)
    lab.write("supports-scenes.json", play(lab, support_scenes()))
    lab.write("supports-side.json", which_side(lab))
    lab.write("supports-drops.json", drops(lab))
    lab.write("supports-holders.json", what_holds(lab))
    lab.write("supports-buckets.json", buckets(lab))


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
    lab.run("gamerule randomTickSpeed 0", "gamerule doDaylightCycle false", "gamerule doMobSpawning false", "time set 6000", "weather clear 999999", f"tp probe {FAR + 0.5} 20 {FAR + 0.5}")
    lab.wait(100)
    ring, weak, still = far_build()
    lab.run(*[put(near(at), b) for at, b in ring + weak + still], settle=10)
    # One pulse into the ring: it runs round for ever.
    lab.run(put(near((-1, 4, -1)), (152, 0)), settle=4)
    lab.run(put(near((-1, 4, -1)), (0, 0)), settle=40)

    def press():
        """Starts everything that waits: a wooden button, a lamp going out, lava and water that flow, sand."""
        at = near((16, 4, 1))
        lab.run(
            put(at, (143, 3)), put(near((20, 4, 10)), (11, 0)), put(near((20, 4, -20)), (9, 0)),
            put(near((26, 4, 1)), (152, 0)), put(near((30, 4, 0)), (12, 0)), settle=1)
        lab.run(f"tp probe {FAR + 16.5} 4 {FAR + 3.5}", settle=6)
        lab.bot.use(at, 3, None)
        lab.wait(3)
        lab.run(put(near((26, 4, 1)), (0, 0)), settle=0)

    def part(name, leave, back):
        press()
        begin, zero = len(lab.bot.events), lab.bot.now
        start = leave()
        out[name + " left"] = {"at": start - zero, "events": far_events(lab, 0, zero)}
        first = back()
        lab.wait(160)
        loaded = lab.bot.now if first is None else first
        events = lab.bot.events
        out[name + " back"] = {"events": far_events(lab, 0 if name == "restart" else begin, loaded), "zero": loaded}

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
        lab.bot.events.clear()
        t = lab.bot.now
        lab.run(f"tp probe {FAR + 0.5} 20 {FAR + 0.5}", settle=0)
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
    ap.add_argument("--only", nargs="+", default=["supports", "saved"])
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
