#!/usr/bin/env python3
"""Reduces the oracle's 1.21.11 particle recordings (scenarios/1.21.11-particles, run with
`record_particles`) to the small fixture crates/mako-difftest/traces/1.21.11-particles/particles.json
that the difftest `particles_1211` reads.

    tools/particle-reduce.py <oracle-traces dir> <out.json>

Every grid scenario (09, 10, 11, 01) puts one particle command in a cell of a grid, so a label is
the command's type and shape. For each label the fixture keeps, for the particles of the label's main
class born by that command: the born state of up to 100 particles (life, drawn half size, start
velocity, colour) and the tick-by-tick track of a few (position, velocity, sprite, colour, alpha).
"""
import json
import math
import sys
from collections import Counter, OrderedDict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCEN = ROOT / "crates/mako-difftest/scenarios/1.21.11-particles"
KEEP = {
    "crit", "enchanted_hit", "damage_indicator", "smoke", "large_smoke", "poof", "cloud", "flame",
    "heart", "bubble", "block", "block_crumble", "item", "dust", "dust_color_transition", "note",
    "happy_villager", "angry_villager", "splash", "end_rod", "totem_of_undying", "effect",
    "instant_effect", "witch", "soul", "soul_fire_flame", "small_flame",
}
TRACKS = 5
TRACK_TICKS = 40


def r(x, n=7):
    return round(float(x), n)


def load(path):
    return json.load(open(path))["ticks"]


def label_of(command):
    parts = command.split(" ")
    name = parts[1]
    shape = " ".join(parts[5:])
    return name, shape


def cells(scenario):
    """Label for every grid cell: x = -4.5 + 2 * column, z = 2 + 3 * row."""
    out = {}
    for command in scenario["events"][0]["commands"]:
        parts = command.split(" ")
        x, z = float(parts[2]), float(parts[4])
        col = round((x + 4.5) / 2)
        row = round((z - 2.0) / 3)
        out[(col, row)] = command
    return out


def born(p):
    return {
        "life": p["lifetime"],
        "quad": r(p["quadSize"]),
        "pos": [r(p["x"]), r(p["y"]), r(p["z"])],
        "v": [r(p["xd"], 8), r(p["yd"], 8), r(p["zd"], 8)],
        "rgb": [r(p["rCol"], 5), r(p["gCol"], 5), r(p["bCol"], 5)],
        "alpha": r(p["alpha"], 5),
        "sprite": p.get("sprite", "").replace("minecraft:", ""),
        "gravity": r(p.get("gravity", 0.0), 5),
        "friction": r(p.get("friction", 0.0), 5),
        "physics": bool(p.get("hasPhysics", True)),
    }


def reduce_grid(trace, scenario, out):
    ticks = load(trace)
    t0 = ticks[0]["tick"]
    uids = OrderedDict()
    for t in ticks:
        for p in t.get("particles", []):
            u = p["uid"]
            if u not in uids:
                uids[u] = {"first": t["tick"], "full": p, "track": []}
            uids[u]["track"].append((t["tick"], p))
    by_cell = {}
    for u, e in uids.items():
        if e["first"] <= t0 + 1:
            continue
        p = e["full"]
        col = round((p["xo"] + 4.5) / 2)
        row = round((p["zo"] - 2.0) / 3)
        by_cell.setdefault((col, row), []).append(e)
    for key, command in cells(scenario).items():
        entries = by_cell.get(key, [])
        if not entries:
            continue
        classes = Counter(e["full"]["class"].split(".")[-1] for e in entries)
        want = 1 if command.split(" ")[-3] == "0" and " 0 force" not in command else 100
        # The command's own particles are the class with about as many as the command asked for.
        close = [(abs(n - want), -n, c) for c, n in classes.items()]
        main = sorted(close)[0][2]
        mine = [e for e in entries if e["full"]["class"].split(".")[-1] == main][:100]
        name, shape = label_of(command)
        if name.split("{")[0].replace("minecraft:", "") not in KEEP:
            continue
        label = f"{scenario['name']}|{name}|{shape}"
        tracks = []
        for e in mine[:TRACKS]:
            rows = []
            for tick, p in e["track"][:TRACK_TICKS]:
                rows.append(
                    [
                        p["age"],
                        r(p["x"], 6), r(p["y"], 6), r(p["z"], 6),
                        r(p["xd"], 7), r(p["yd"], 7), r(p["zd"], 7),
                        p.get("sprite", "").replace("minecraft:", ""),
                        r(p["rCol"], 4), r(p["gCol"], 4), r(p["bCol"], 4), r(p["alpha"], 4),
                    ]
                )
            tracks.append({"born": born(e["full"]), "ticks": rows})
        out[label] = {
            "command": command,
            "class": main,
            "count": len(mine),
            "born": [born(e["full"]) for e in mine],
            "tracks": tracks,
        }


def reduce_walk(trace, out, name):
    """Sprint particles: one block particle per tick under the feet."""
    ticks = load(trace)
    first = {}
    for t in ticks:
        for p in t.get("particles", []):
            if "Terrain" in p["class"] and p["uid"] not in first:
                first[p["uid"]] = (t, p)

    def hexd(s):
        import struct
        return 0.0 if s == "0" else struct.unpack(">d", bytes.fromhex(s.zfill(16)))[0]

    rows = []
    for u, (t, p) in first.items():
        rows.append(
            {
                "tick": t["tick"],
                "rel": [r(p["x"] - hexd(t["x"])), r(p["y"] - hexd(t["y"])), r(p["z"] - hexd(t["z"]))],
                "player_motion": [r(hexd(t["motion_x"])), r(hexd(t["motion_y"])), r(hexd(t["motion_z"]))],
                "sprinting": t["sprinting"],
                "born": born(p),
            }
        )
    out[name] = rows


def main():
    src = Path(sys.argv[1])
    dst = Path(sys.argv[2])
    out = OrderedDict()
    for number, trace in [
        ("01_packet_types.json", "packet_types.json"),
        ("09_packet_more_a.json", "packet_more_a.json"),
        ("10_packet_more_b.json", "packet_more_b.json"),
        ("11_packet_shapes.json", "packet_shapes.json"),
    ]:
        scenario = json.load(open(SCEN / number))
        if (src / trace).exists():
            reduce_grid(src / trace, scenario, out)
    walks = OrderedDict()
    for trace, name in [("sprint_walk.json", "sprint_walk")]:
        if (src / trace).exists():
            reduce_walk(src / trace, walks, name)
    dst.parent.mkdir(parents=True, exist_ok=True)
    json.dump({"types": out, "walks": walks}, open(dst, "w"), separators=(",", ":"))
    print(len(out), "labels,", dst.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
