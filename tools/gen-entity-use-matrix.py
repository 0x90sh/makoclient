#!/usr/bin/env python3
"""Writes the entity-use matrix scenarios for the 1.21.11 oracle (crates/mako-difftest/scenarios/1.21.11-entity-use-matrix).

One right click of one held item (or an empty hand) on one adult, untamed mob that floats 1.7
blocks ahead of the player, for every mob and item pair of the lists below that the
`1.21.11-entity-use` set does not hold yet. The height of each mob is taken from the existing
scenarios (the crosshair has to cross its box).

    python3 -I tools/gen-entity-use-matrix.py [outdir [part count]]
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXISTING = ROOT / "crates/mako-difftest/scenarios/1.21.11-entity-use"
SKIP = ("boat", "raft", "minecart", "armor_stand", "item_frame")
ITEMS = [
    None, "apple", "wheat", "wheat_seeds", "carrot", "beef", "cod", "bone", "sugar", "lead",
    "name_tag", "shears", "bucket", "water_bucket", "saddle", "bowl", "flint_and_steel",
    "red_dye", "golden_apple", "honeycomb", "slime_ball", "spider_eye", "glass_bottle",
]


def known():
    heights, pairs = {}, set()
    for path in sorted(EXISTING.glob("*.json")):
        d = json.loads(path.read_text())
        entities = d.get("entities", [])
        if len(entities) != 1 or set(entities[0]) - {"type", "x", "y", "z", "name", "floating"}:
            continue
        e = entities[0]
        if e.get("type") != "mob" or e.get("name") is None:
            continue
        name = e["name"].removeprefix("minecraft:")
        if any(s in name for s in SKIP):
            continue
        heights.setdefault(name, e["y"])
        hot = d.get("hotbar", [])
        pairs.add((name, hot[0]["item"].removeprefix("minecraft:") if hot else None))
    return heights, pairs


def scenario(mob, y, item):
    out = {
        "wire": True,
        "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0},
        "settle": 20,
        "blocks": [{"from": [-6, 3, -6], "to": [6, 3, 12], "state": "minecraft:stone"}],
        "steps": [
            {"ticks": 3, "keys": ""},
            {"ticks": 1, "keys": "V"},
            {"ticks": 8, "keys": ""},
        ],
        "name": f"matrix_{mob}_{item or 'empty'}",
        "entities": [{"type": "mob", "x": 0.5, "y": y, "z": 2.2, "name": f"minecraft:{mob}", "floating": True}],
    }
    if item:
        out["hotbar"] = [{"slot": 0, "item": f"minecraft:{item}", "count": 1}]
    return out


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "crates/mako-difftest/scenarios/1.21.11-entity-use-matrix")
    heights, pairs = known()
    todo = [(m, i) for m in sorted(heights) for i in ITEMS if (m, i) not in pairs]
    parts = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    part = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    todo = todo[part::parts]
    out.mkdir(parents=True, exist_ok=True)
    for old in out.glob("*.json"):
        old.unlink()
    for n, (mob, item) in enumerate(todo, start=501 + part * 500):
        s = scenario(mob, heights[mob], item)
        (out / f"{n}_{s['name']}.json").write_text(json.dumps(s, indent=1) + "\n")
    print(len(heights), "mobs,", len(todo), "scenarios")


if __name__ == "__main__":
    main()
