#!/usr/bin/env python3
"""Reduces the oracle's recordings of what shot objects leave behind (scenarios
`1.21.11-shots-thrown-trails` and `1.21.11-shots-thrown/fangs`, run with `record_particles`) to the
fixture crates/mako-difftest/traces/1.21.11-shots-thrown/trails.json that `shot_trails_1211` reads.

    tools/shot-trails-reduce.py <out.json> <oracle-traces dir>...

For every object it keeps where each tick moved it and, per class of particle it leaves, how many were
born in each tick and how many of those were still there in each tick after, for as long as the
recording runs. Particles of other things (dripping blocks, specks in water) are left out.
"""
import json
import struct
import sys
from pathlib import Path

LEAVES = {
    "small_fireball": ["SmokeParticle", "BubbleParticle"],
    "fireball": ["SmokeParticle", "BubbleParticle"],
    "wither_skull": ["SmokeParticle", "BubbleParticle"],
    "dragon_fireball": ["DragonBreathParticle", "BubbleParticle"],
    "wind_charge": ["BubbleParticle"],
    "breeze_wind_charge": ["BubbleParticle"],
    "shulker_bullet": ["EndRodParticle"],
    "llama_spit": ["SpitParticle"],
    "eye_of_ender": ["PortalParticle", "BubbleParticle"],
    "firework_rocket": ["FireworkParticles$SparkParticle"],
    "ominous_item_spawner": ["FlyStraightTowardsParticle"],
    "evoker_fangs": ["CritParticle"],
}
SCENES = ["b_trails", "c_wet_trails", "d_boost_trail", "fangs"]


def double(bits):
    return struct.unpack(">d", bytes.fromhex(bits.zfill(16)))[0]


def name_of(particle):
    return particle["class"].rsplit(".", 1)[-1]


def trim(counts):
    """Keeps one zero after the last particle has gone."""
    while len(counts) > 1 and counts[-1] == counts[-2] == 0:
        counts.pop()
    return counts


def reduce(path):
    ticks = json.load(open(path))["ticks"]
    alive = [{p["uid"]: p for p in t.get("particles") or []} for t in ticks]
    first = {}
    for i, here in enumerate(alive):
        for uid in here:
            first.setdefault(uid, i)
    flights = {}
    for i, tick in enumerate(ticks):
        for e in (tick.get("remote") or []) + [
            dict(e, still=True) for e in tick.get("draws") or [] if e["type"].endswith("evoker_fangs")
        ]:
            kind = e["type"].split(":")[1]
            if kind in LEAVES:
                flights.setdefault((e["id"], kind), []).append((i, e))
    out = []
    for (_, kind), seen in flights.items():
        begin = seen[0][0]
        end = seen[-1][0]
        born = {
            c: [u for u, at in first.items() if begin <= at <= end and at > 0 and name_of(alive[at][u]) == c]
            for c in LEAVES[kind]
        }
        if "still" in seen[0][1]:
            # The three fangs of the scene bite at once, a block and a half apart.
            x = seen[0][1]["position"][0]
            born = {c: [u for u in uids if abs(alive[first[u]][u]["x"] - x) < 0.75] for c, uids in born.items()}
        born = {c: uids for c, uids in born.items() if uids}
        flight = {"kind": kind, "scene": path.stem, "ticks": end - begin + 1}
        if "still" not in seen[0][1]:
            flight["path"] = [
                [[double(e[k]) for k in ("xo", "yo", "zo")], [double(e[k]) for k in ("x", "y", "z")]]
                for _, e in seen
            ]
        flight["leaves"] = {
            c: {
                "born": [sum(first[u] == i for u in uids) for i in range(begin, end + 1)],
                "alive": trim([sum(u in alive[i] for u in uids) for i in range(begin, len(ticks))]),
                "size": sorted(round(alive[first[u]][u]["quadSize"], 4) for u in uids),
            }
            for c, uids in born.items()
        }
        out.append(flight)
    return out


def main():
    out = []
    for folder in sys.argv[2:]:
        for scene in SCENES:
            for path in sorted(Path(folder).rglob(f"{scene}.json")):
                out += reduce(path)
    Path(sys.argv[1]).write_text(json.dumps({"flights": out}, separators=(",", ":")) + "\n", newline="\n")
    print(len(out), "flights")


main()
