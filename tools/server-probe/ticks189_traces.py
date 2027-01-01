#!/usr/bin/env python3
"""Reduces the answers of ticks189.py to the records the tests replay.

Usage: ticks189_traces.py supports|circuits DIR   (DIR holds the JSON files of one run)
"""

import json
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


def supports(folder):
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
    for row in load(folder, "supports-drops"):
        key = f"{row['block'][0]}:{row['block'][1]}"
        counts = {}
        once = {tuple(at): item for _, item, at, _ in reversed(row["items"])}
        for item in once.values():
            name = f"{item[0]}:{item[2]}"
            counts[name] = counts.get(name, 0) + item[1]
        found.setdefault(key, []).append(counts)
    write("support-drops", found)


def circuits(folder):
    for name in ("circuits", "random", "containers", "devices"):
        write(name, scenes(folder, name, name + "-builds"))


if __name__ == "__main__":
    globals()[sys.argv[1]](sys.argv[2])
