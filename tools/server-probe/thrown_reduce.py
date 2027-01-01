#!/usr/bin/env python3
"""Reduces the answers that thrown.py got from the real server to the small files that
crates/mako-integrated-server/tests/v774_thrown reads.

    python3 tools/server-probe/thrown_reduce.py OUT RUN=DIR...

DIR has the JSON files of one run anywhere below it; a later one wins. OUT is
crates/mako-difftest/traces/1.21.11-thrown.
"""
import json
import math
import os
import struct
import sys

GROUND = -60
# They fly like a snowball and an arrow in every scene, so one scene of each is enough.
# Scaffolding fell down and a cactus was gone when the things came; lava stood on the scaffolding.
SAME = ("egg", "ender_pearl", "spectral_arrow")
LEFT_OUT = ("scaffolding", "cactus", "lava")


def bits(values):
    return [struct.pack(">d", value).hex() for value in values]


def length(v):
    return math.sqrt(sum(x * x for x in v))


def read(folders):
    found = {}
    for run, folder in folders:
        for root, _, names in os.walk(folder):
            for name in names:
                if name.endswith(".json"):
                    with open(os.path.join(root, name), encoding="utf8") as file:
                        content = json.load(file)["found"]
                    if "failed" not in content:
                        found[name[:-5]] = (run, content)
    return found


class Blocks:
    """A blocks report with only the states the flights meet."""

    def __init__(self):
        self.report, self.known = {}, {}
        self.state("air", {})

    def state(self, name, properties):
        key = (name, tuple(sorted(properties.items())))
        if key not in self.known:
            self.known[key] = len(self.known)
            entry = {"id": self.known[key]}
            block = self.report.setdefault(f"minecraft:{name}", {"states": []})
            if not block["states"]:
                entry["default"] = True
            if properties:
                entry["properties"] = properties
            block["states"].append(entry)
        return self.known[key]


SIDES = {side: "false" for side in ("east", "north", "south", "waterlogged", "west")}
# What the states of the blocks are that `setblock` was not told; from the blocks report.
DEFAULTS = {
    "stone_slab": {"type": "bottom", "waterlogged": "false"}, "oak_fence": SIDES, "iron_bars": SIDES,
    "stone_stairs": {"facing": "north", "half": "bottom", "shape": "straight", "waterlogged": "false"},
    "snow": {"layers": "1"}, "hopper": {"enabled": "true", "facing": "down"},
    "oak_door": {"facing": "north", "half": "lower", "hinge": "left", "open": "false", "powered": "false"},
    "oak_leaves": {"distance": "7", "persistent": "false", "waterlogged": "false"},
}


def surroundings(blocks, flight):
    """The blocks around a flight as boxes [x, y, z, x, y, z, state]."""
    floor = [-40, GROUND - 1, -40, 200, GROUND - 1, 140, blocks.state("stone", {})]
    if "block" in flight:
        name, _, rest = flight["block"].partition("[")
        given = dict(part.split("=") for part in rest.rstrip("]").split(",")) if rest else {}
        state = blocks.state(name, {**DEFAULTS.get(name, {}), **given})
        return [floor, [0, GROUND + 2, 60, 0, GROUND + 2, 60, state]]
    if flight["name"] in ("water_in", "water_up"):
        return [floor, [91, GROUND, 91, 109, GROUND + 9, 129, blocks.state("water", {"level": "0"})]]
    if flight["name"] == "flow":
        out = [floor, [140, GROUND, 90, 150, GROUND, 130, blocks.state("stone", {})]]
        for x in range(141, 150):
            for z in range(91, 130):
                level = abs(x - 145) + abs(z - 95)
                if level < 8:
                    out.append([x, GROUND + 1, z, x, GROUND + 1, z, blocks.state("water", {"level": str(level)})])
        return out
    return [floor]


def flights(run, found):
    blocks, out = Blocks(), []
    blocks.state("stone", {})
    for flight in found["flights"]:
        if flight.get("block", "") in LEFT_OUT or flight["kind"] in SAME and flight["name"] != "air":
            continue
        ticks, last = [], None
        for tick in flight["ticks"]:
            # Where no player is near, everything stands still.
            if last == (tick["Pos"], tick["Motion"]):
                break
            last = (tick["Pos"], tick["Motion"])
            stuck = bool(tick.get("inGround"))
            ticks.append({"at": bits(tick["Pos"]), "motion": bits(tick["Motion"])} | ({"stuck": True} if stuck else {}))
            if stuck:
                break
        name = flight["name"] + (f" into {flight['block']}" if "block" in flight else "")
        asked = 12 if "block" in flight else 50 if name in ("water_in", "water_up", "flow") else 70
        out.append({
            "kind": flight["kind"], "name": name, "world": surroundings(blocks, flight), "ticks": ticks,
            "breaks": len(flight["ticks"]) < asked and "stuck" not in ticks[-1],
        })
    return {"run": run, "blocks": blocks.report, "flights": out}


def spread(motions):
    """Least and greatest length."""
    lengths = [length(motion) for motion in motions]
    return [round(min(lengths), 5), round(max(lengths), 5)]


def start(run, found):
    below = found["looks"][0]["found"][0][0][1]
    return {
        "run": run, "below_the_eyes": GROUND + struct.unpack("f", struct.pack("f", 1.62))[0] - below,
        "samples": {kind: len(motions) for kind, motions in found["spread"].items()},
        "speed": {kind: spread(motions) for kind, motions in found["spread"].items()},
    }


def bow(run, draws, crossbows):
    by_ticks = {}
    for draw in draws["draws"]:
        by_ticks.setdefault(draw["used"], []).extend(length(arrow["Motion"]) for arrow in draw["arrows"])
    full = [motion for turn in draws["full"] for _, motion in turn["found"]]
    bolts = [shot[0][1] for name in ("plain", "turned") for shot in crossbows["shots"][name] if isinstance(shot, list)]
    return {
        "run": run, "speed_by_ticks": [
            round(sum(by_ticks[k]) / len(by_ticks[k]), 4) if by_ticks.get(k) else 0.0 for k in range(21)
        ],
        "full": spread(full), "full_samples": len(full), "crossbow": spread(bolts), "crossbow_samples": len(bolts),
    }


def chances(run, found):
    eggs = [sum(counts[k] for _, counts in found["eggs"]) for k in range(6)]
    totals = {}
    for bottles in found["bottles"]:
        for orb in bottles:
            key = (id(bottles), round((orb["Pos"][0] - 0.5) / 20), round((orb["Pos"][2] - 0.5) / 20))
            totals[key] = totals.get(key, 0) + orb["Value"] * orb["Count"]
    counts = {}
    for total in totals.values():
        counts[total] = counts.get(total, 0) + 1
    return {
        "run": run, "eggs": {"eggs": sum(eggs), "one_chick": eggs[1], "four_chicks": eggs[4]},
        "bottles": {str(total): counts[total] for total in sorted(counts)},
    }


def main():
    out = sys.argv[1]
    found = read([part.split("=", 1) for part in sys.argv[2:]])
    os.makedirs(out, exist_ok=True)
    made = {
        "flights": flights(*found["flight"]), "start": start(*found["start"]),
        "bow": bow(found["draw"][0], found["draw"][1], found["crossbow"][1]), "chances": chances(*found["bursts"]),
    }
    for name, content in made.items():
        with open(os.path.join(out, f"{name}.json"), "w", newline="\n") as file:
            json.dump(content, file, separators=(",", ":"))
            file.write("\n")


if __name__ == "__main__":
    main()
