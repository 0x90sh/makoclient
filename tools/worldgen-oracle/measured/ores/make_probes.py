#!/usr/bin/env python3
"""Writes the probe files. Every setting is our own, from the field names on the Minecraft Wiki."""
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
COLORS = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split()
MARK = [f"minecraft:{c}_{k}" for k in ("concrete", "wool", "terracotta") for c in COLORS]
STONE, AIR = "minecraft:stone", "minecraft:air"


def st(name):
    return {"Name": name}


def const(y):
    return {"type": "minecraft:height_range", "height": {"type": "minecraft:constant", "value": {"absolute": y}}}


def uni(a, b):
    return {"type": "minecraft:height_range", "height": {"type": "minecraft:uniform", "min_inclusive": {"absolute": a}, "max_inclusive": {"absolute": b}}}


SQUARE = {"type": "minecraft:in_square"}


def count(n):
    return {"type": "minecraft:count", "count": n}


def fixed(y, radius, step=2, at=(8, 8), center=(0, 0)):
    """One position in every `step`-th chunk of the square."""
    cs = [(x, z) for z in range(center[1] - radius, center[1] + radius) for x in range(center[0] - radius, center[0] + radius)]
    return {"type": "minecraft:fixed_placement", "positions": [[x * 16 + at[0], y, z * 16 + at[1]] for x, z in cs if x % step == 0 and z % step == 0]}


def placed(feature, *placement):
    return {"feature": feature, "placement": list(placement)}


def one(block):
    return {"type": "minecraft:simple_block", "config": {"to_place": {"type": "minecraft:simple_state_provider", "state": st(block)}}}


ALWAYS = {"predicate_type": "minecraft:always_true"}


def rand(p, block=STONE):
    return {"predicate_type": "minecraft:random_block_match", "block": block, "probability": p}


def only(block=STONE):
    return {"predicate_type": "minecraft:block_match", "block": block}


def ore(size, *targets, discard=0.0, kind="ore"):
    targets = targets or ((ALWAYS, MARK[0]),)
    return {
        "type": f"minecraft:{kind}",
        "config": {"size": size, "discard_chance_on_air_exposure": discard, "targets": [{"target": t, "state": st(b)} for t, b in targets]},
    }


def simple(block):
    return {"type": "minecraft:simple_state_provider", "state": st(block)}


def weighted(*entries):
    return {"type": "minecraft:weighted_state_provider", "entries": [{"data": st(b), "weight": w} for b, w in entries]}


def lake(fluid=None, barrier=None):
    return {"type": "minecraft:lake", "config": {"fluid": fluid or simple(MARK[0]), "barrier": barrier or simple(MARK[1])}}


def dim(*features, **more):
    return {"steps": [list(features)], **more}


HOLES = {"type": "minecraft:noise", "noise": "minecraft:surface", "xz_scale": 12.0, "y_scale": 12.0}
HOLES = {"type": "minecraft:add", "argument1": 0.25, "argument2": HOLES}
FLAT64 = {"type": "minecraft:y_clamped_gradient", "from_y": 0, "to_y": 128, "from_value": 1.0, "to_value": -1.0}


def draws():
    d = {}
    base = dim(placed(one(MARK[0]), SQUARE, uni(0, 255)), height=384)
    d["r0a"], d["r0b"], d["legacy"] = base, base, {**base, "legacy": True}
    for n in (256, 383, 379, 373, 367):
        d[f"h{n}"] = dim(placed(one(MARK[0]), uni(0, n - 1)), height=384)
    d["hsquare"] = dim(placed(one(MARK[0]), uni(0, 255), SQUARE), height=384)
    d["steps"] = {
        "height": 384,
        "steps": [[placed(one(MARK[3 * s + i]), SQUARE, uni(0, 383)) for i in range(3)] for s in range(11)],
    }
    d["count4"] = dim(placed(one(MARK[0]), count(4), SQUARE, uni(0, 1023)), height=1024)
    return d


def ores():
    d, r = {}, 10
    for size in (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 16, 17, 20, 24, 33, 40, 48, 64):
        d[f"size{size}"] = dim(placed(ore(size), fixed(64, r)), radius=r)
    d["after8"] = dim(placed(ore(8), count(2), fixed(0, r), uni(32, 991)), radius=r, height=1024)
    d["after33"] = dim(placed(ore(33), count(2), fixed(0, r), uni(32, 991)), radius=r, height=1024)
    for size in (8, 33):
        d[f"order{size}"] = dim(placed(ore(size, (rand(0.5), MARK[1]), (ALWAYS, MARK[2])), fixed(64, r)), radius=r)
    return d


def air():
    d, r = {}, 10
    d["land"] = dim(radius=r, density=HOLES)
    for i, chance in enumerate((0.0, 0.25, 0.5, 0.75, 1.0)):
        d[f"any{i}"] = dim(placed(ore(33, discard=chance), fixed(64, r)), radius=r, density=HOLES)
        d[f"stone{i}"] = dim(placed(ore(33, (only(), MARK[0]), discard=chance), fixed(64, r)), radius=r, density=HOLES)
    d["surface"] = dim(placed(ore(20), SQUARE, uni(40, 90)), radius=r, density=FLAT64)
    d["surface_fixed"] = dim(placed(ore(20), fixed(0, r), uni(56, 84)), radius=r, density=FLAT64)
    return d


def scattered():
    d, r = {}, 10
    for size in (1, 2, 3, 5, 8, 16, 33, 64):
        d[f"size{size}"] = dim(placed(ore(size, kind="scattered_ore"), fixed(64, r)), radius=r)
    for size in (5, 33):
        d[f"after{size}"] = dim(placed(ore(size, kind="scattered_ore"), count(2), fixed(0, r), uni(32, 991)), radius=r, height=1024)
        d[f"order{size}"] = dim(placed(ore(size, (rand(0.5), MARK[1]), (ALWAYS, MARK[2]), kind="scattered_ore"), fixed(64, r)), radius=r)
    return d


def lakes():
    d, r = {}, 10
    d["glass"] = dim(placed(lake(), fixed(64, r)), radius=r)
    d["nobarrier"] = dim(placed(lake(barrier=simple(AIR)), fixed(64, r)), radius=r)
    d["after"] = dim(placed(lake(), count(2), fixed(0, r), uni(32, 991)), radius=r, height=1024)
    d["states"] = dim(placed(lake(weighted((MARK[2], 1), (MARK[3], 1)), weighted((MARK[4], 1), (MARK[5], 1))), fixed(64, r)), radius=r)
    return d


if __name__ == "__main__":
    for probe in (draws, ores, air, scattered, lakes):
        path = os.path.join(HERE, "probes", f"{probe.__name__}.json")
        with open(path, "w", newline="\n") as f:
            json.dump({"dims": probe()}, f, separators=(",", ":"))
            f.write("\n")
