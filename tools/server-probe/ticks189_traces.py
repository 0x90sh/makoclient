#!/usr/bin/env python3
"""Reduces the answers of ticks189.py to the records the tests replay.

Usage: ticks189_traces.py supports|circuits|containers|growth DIR   (DIR holds the JSON files of one run; more folders add their drops)
"""

import json
import math
import os
import sys

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../crates/mako-difftest/traces/1.8.9-block-ticks")


def load(folder, name):
    with open(os.path.join(folder, name + ".json"), encoding="utf-8") as f:
        return json.load(f)


def write(name, rows):
    os.makedirs(OUT, exist_ok=True)
    with open(os.path.join(OUT, name + ".json"), "w", encoding="utf-8", newline="\n") as f:
        f.write("{\n" + ",\n".join(f"{json.dumps(k)}:{json.dumps(v, separators=(',', ':'))}" for k, v in rows.items()) + "\n}\n")


def scenes(folder, name, builds):
    """Each build with its steps, and every change as [tick, step, [x, y, z], id, meta] after it."""
    builds, answers, out = load(folder, builds), load(folder, name), {}
    for key, build in builds.items():
        events = answers[key]
        ends = [e[0] for e in events if e[1] == "step ends"][: len(build["steps"])]
        changes = [[e[0], next((i for i, end in enumerate(ends) if e[0] <= end), len(ends)), e[2], e[5], e[6]] for e in events if e[1] == "block"]
        out[key] = {"build": build["build"], "steps": build["steps"], "stands": next((e[2] for e in events if e[1] == "stands"), []), "ends": ends, "changes": [c for c in changes if c[1] < len(ends)]}
    return out


def supports(folder, *older):
    holders, out = load(folder, "supports-holders"), {}
    tried = sorted({tuple(b) for row in holders.values() for part in ("held", "broke") for b in row[part]})
    out["tried"] = [f"{i}:{m}" for i, m in tried]
    for key, row in holders.items():
        held, broke = {tuple(b) for b in row["held"]}, {tuple(b) for b in row["broke"]}
        marks = "".join("1" if b in held else "0" if b in broke else "-" for b in tried)
        out[key] = {"offset": row["offset"], "held": marks}
    write("holders", out)
    write("support-scenes", scenes(folder, "supports-scenes", "supports-builds"))
    found = {}
    for row in [row for one in (folder, *older) for row in load(one, "supports-drops")]:
        key = f"{row['block'][0]}:{row['block'][1]}"
        counts = {}
        once = {tuple(at): item for _, item, at, _ in reversed(row["items"])}
        for item in once.values():
            name = f"{item[0]}:{item[2]}"
            counts[name] = counts.get(name, 0) + item[1]
        found.setdefault(key, []).append(counts)
    write("support-drops", found)
    # One sign per cell, the light falls from 14 to 0.
    light = load(folder, "supports-light")
    write("support-light", {k: "".join("1" if b[0] == int(k.split()[-1]) else "0" for b in row) for k, row in light.items()})


def circuits(folder):
    for name in ("circuits", "random", "devices"):
        write(name, scenes(folder, name, name + "-builds"))


def containers(folder):
    """What the dust behind a comparator says about each block, after the first step has woken the comparator."""
    builds, rows = load(folder, "containers-builds"), {}
    for name, events in load(folder, "containers").items():
        end = next(e[0] for e in events if e[1] == "step ends")
        dust = [e[6] for e in events if e[1] == "block" and e[5] == 55 and e[0] <= end]
        if "item frame" not in name and "watches" not in name and "is filled" not in name:
            rows[name] = {"block": builds[name]["build"][1][0][1:], "power": dust[-1] if dust else 0}
    write("containers", rows)


def chance(run, hit, plots=None):
    """Chance per random tick that `hit` happens in a plot, from the plots where it did at least once. A block
    gets speed / 4096 random ticks per tick on average, so the number of them in a plot is a Poisson number."""
    seen = {(c[0], c[1]) for c in run["changes"] if hit(c) and (plots is None or plots(c[1]))}
    count = sum(1 for n in range(run["plots"]) if plots is None or plots(n)) * run["rounds"]
    share, each = len(seen) / count, run["ticks"] * run["speed"] / 4096 / run["rounds"]
    if share == 1:
        raise SystemExit("every plot was hit, the run was too long")
    return {"chance": round(-math.log(1 - share) / each, 5), "error": round(math.sqrt(share * (1 - share) / count) / (1 - share) / each, 5), "plots": count, "hit": len(seen)}


def growth(folder, more_folder):
    run, more = load(folder, "growth"), load(more_folder, "more")
    step = lambda block: lambda c: c[4] == block
    grown = lambda *blocks: lambda c: c[6] in blocks
    rows = {}
    for name, stem, fruit in (("pumpkin", 104, 86), ("melon", 105, 103)):
        rows[f"{name} stem alone"] = chance(run[f"{name} stem alone"], step(stem))
        rows[f"{name} stem in a wet field"] = chance(run[f"{name} stem in a wet field"], step(stem))
        for around in ("four dirt", "one dirt", "one dirt, wet field"):
            rows[f"{name} ripe, {around}"] = chance(run[f"{name} ripe, {around}"], grown(fruit))
    rows["nether wart"] = chance(run["wart by day"], step(115))
    rows["nether wart at night"] = chance(run["wart at night"], step(115))
    rows["cocoa"] = chance(run["cocoa"], step(127))
    rows["lit redstone ore"] = chance(run["lit ore"], step(74))
    for block, name in ((110, "mycelium"), (2, "grass")):
        rows[f"{name} spreads to dirt beside, one of three"] = {
            side: chance(run[f"{name} spreads"], lambda c, side=side: c[6] == block and c[3][0] == at[side][0] and c[3][1] == at[side][1])
            for at in [{"level": (-1, 0), "two lower": (1, -2)}] for side in at}
    rows["vine on a wall gets another"] = chance(more["vine on a wall"], grown(106))
    spread = more["mushroom spreads"]
    tries = len(spread["seeds"]) * spread["ticks"] * spread["speed"] / 4096
    rows["mushroom"] = {"chance": round(len(spread["changes"]) / tries, 5), "error": round(math.sqrt(len(spread["changes"])) / tries, 5)}
    lava, seen, each = more["one plank near lava"], {}, 0
    each = lava["ticks"] * lava["speed"] / 4096 / lava["rounds"]
    for n, place in enumerate(lava["places"]):
        mine = lambda plot, n=n: plot % len(lava["places"]) == n
        rate = chance(lava, lambda c: True, mine)
        seen[",".join(map(str, place))] = {"chance": rate["chance"], "error": max(rate["error"], round(1 / rate["plots"] / each, 5))}
    write("lava-fires", seen)
    other = run["pumpkin on other grounds"]
    rows["fruit lies on"] = sorted({tuple(other["grounds"][c[1] % len(other["grounds"])]) for c in other["changes"]})
    rows["fruit does not lie on"] = sorted({tuple(g) for g in other["grounds"]} - set(rows["fruit lies on"]))
    write("growth", rows)


if __name__ == "__main__":
    globals()[sys.argv[1]](*sys.argv[2:])
