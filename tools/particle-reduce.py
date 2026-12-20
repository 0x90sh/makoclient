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
    # the second pass (grids 10 and 18)
    "glow", "wax_on", "wax_off", "scrape", "electric_spark", "snowflake", "firework", "spit",
    "squid_ink", "glow_squid_ink", "ash", "white_ash", "portal", "reverse_portal", "enchant",
    "nautilus", "lava", "campfire_cosy_smoke", "campfire_signal_smoke", "composter", "mycelium",
    "bubble_pop", "item_slime", "item_snowball", "dragon_breath", "white_smoke", "sneeze",
    "copper_fire_flame",
}
NEW = {
    "infested", "raid_omen", "trial_omen", "entity_effect", "sculk_soul", "sculk_charge",
    "sculk_charge_pop", "gust", "small_gust", "trial_spawner_detection",
    "trial_spawner_detection_ominous", "underwater", "crimson_spore", "warped_spore",
    "spore_blossom_air", "falling_spore_blossom", "dolphin", "mycelium", "egg_crack",
    "current_down", "bubble_column_up", "fishing", "rain", "dust_plume", "firefly",
    "cherry_leaves", "pale_oak_leaves", "tinted_leaves", "dripping_water", "falling_water",
    "dripping_lava", "falling_lava", "landing_lava", "dripping_honey", "falling_honey",
    "landing_honey", "falling_nectar", "dripping_obsidian_tear", "falling_obsidian_tear",
    "landing_obsidian_tear", "dripping_dripstone_water", "falling_dripstone_water",
    "dripping_dripstone_lava", "falling_dripstone_lava", "ominous_spawning", "shriek",
    "sonic_boom", "flash", "block_marker", "dust_pillar", "falling_dust", "item_cobweb",
    "campfire_cosy_smoke",
}
KEEP |= NEW
TRACKS = 5
# The types of the fourth pass keep fewer tracks and ticks (the fixture would grow by megabytes).
# More tracks for the ones fitted in the sixth pass.
LATE = set(NEW) - {"cherry_leaves", "pale_oak_leaves", "tinted_leaves", "dust_plume", "firefly", "falling_water"}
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
        "quad": r(p.get("quadSize", 0.0)),
        "pos": [r(p["x"]), r(p["y"]), r(p["z"])],
        "v": [r(p.get("xd", 0.0), 8), r(p["yd"], 8), r(p["zd"], 8)],
        "rgb": [r(p.get("rCol", 1.0), 5), r(p.get("gCol", 1.0), 5), r(p.get("bCol", 1.0), 5)],
        "alpha": r(p.get("alpha", 1.0), 5),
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
        want = 1 if command.split(" ")[-2] == "0" else 100
        # The command's own particles are the class with about as many as the command asked for.
        close = [(abs(n - want), -n, c) for c, n in classes.items()]
        main = sorted(close)[0][2]
        mine = [e for e in entries if e["full"]["class"].split(".")[-1] == main][:100]
        name, shape = label_of(command)
        if KEEP is not None and name.split("{")[0].replace("minecraft:", "") not in KEEP:
            continue
        small = name.split("{")[0].replace("minecraft:", "") in LATE
        label = f"{scenario['name']}|{name}|{shape}"
        tracks = []
        for e in mine[: 3 if small else TRACKS]:
            rows = []
            for tick, p in e["track"][: 32 if small else TRACK_TICKS]:
                rows.append(
                    [
                        p["age"],
                        r(p["x"], 6), r(p["y"], 6), r(p["z"], 6),
                        r(p["xd"], 7), r(p["yd"], 7), r(p["zd"], 7),
                        p.get("sprite", "").replace("minecraft:", ""),
                        r(p.get("rCol", 1.0), 4), r(p.get("gCol", 1.0), 4), r(p.get("bCol", 1.0), 4), r(p.get("alpha", 1.0), 4),
                    ]
                )
            tracks.append({"born": born(e["full"]), "ticks": rows})
        out[label] = {
            "command": command,
            "class": main,
            "count": len(mine),
            # The other classes the command's particles gave birth to (lava leaves smoke).
            "children": {c: n for c, n in classes.items() if c != main and n >= 20},
            # The born state of those children, with the tick they appeared in and where.
            "child_born": {
                c: [
                    born(e["full"]) | {"first": e["first"] - t0, "pos": [r(e["full"]["x"], 5), r(e["full"]["y"], 5), r(e["full"]["z"], 5)]}
                    for e in entries if e["full"]["class"].split(".")[-1] == c
                ][:100]
                for c, n in classes.items() if c != main and n >= 20
            },
            "born": [born(e["full"]) for e in mine],
            # The tick (counted from the recording's first) each of them first showed.
            "first": [e["first"] - t0 for e in mine],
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


def births(trace):
    """First-seen particles of a recording: (tick offset, particle)."""
    ticks = load(trace)
    t0 = ticks[0]["tick"]
    seen = OrderedDict()
    for t in ticks:
        for p in t.get("particles", []):
            if p["uid"] not in seen:
                seen[p["uid"]] = (t["tick"] - t0, p)
    return len(ticks), seen


def lava_smoke(path):
    """Smoke particles born exactly at a lava spark's place in the same tick."""
    ticks = load(path)
    lava = set()
    for t in ticks:
        for p in t.get("particles", []):
            if p["class"].endswith("LavaParticle"):
                lava.add((t["tick"], r(p["x"], 5), r(p["y"], 5), r(p["z"], 5)))
    seen = set()
    count = 0
    for t in ticks:
        for p in t.get("particles", []):
            if p["class"].endswith("SmokeParticle") and p["uid"] not in seen:
                seen.add(p["uid"])
                if (t["tick"], r(p["x"], 5), r(p["y"], 5), r(p["z"], 5)) in lava:
                    count += 1
    return {"smoke_born": count, "ticks": len(ticks)}


def reduce_events(src, out):
    """The totem burst, the effect swirl on a player and the splash potion burst."""
    if (src / "packet_more_c.json").exists():
        out["lava_smoke"] = lava_smoke(src / "packet_more_c.json")
    if (src / "totem_use.json").exists():
        n, seen = births(src / "totem_use.json")
        mine = [(t, p) for t, p in seen.values() if p["class"].endswith("TotemParticle")]
        out["totem"] = {
            "births_per_tick": [[t, c] for t, c in sorted(Counter(t for t, _ in mine).items())],
            "born": [born(p) for _, p in mine[:100]],
        }
    if (src / "effect_long.json").exists():
        n, seen = births(src / "effect_long.json")
        mine = [(t, p) for t, p in seen.values() if p["class"].endswith("SpellParticle")]
        mine = [(t, p) for t, p in mine if t > 1]
        out["effect_swirl"] = {
            "ticks": n - 2,
            "births": [t for t, _ in mine],
            "born": [born(p) | {"pos_in_box": [r(p["x"]), r(p["y"]), r(p["z"])]} for _, p in mine],
        }
    if (src / "splash_potion.json").exists():
        n, seen = births(src / "splash_potion.json")
        spells = [p for _, p in seen.values() if p["class"].endswith("SpellParticle")]
        pieces = [p for _, p in seen.values() if p["class"].endswith("BreakingItemParticle")]
        groups = {}
        for p in spells:
            groups.setdefault((round(p["xo"] / 2), round(p["zo"] / 2)), []).append(p)
        out["splash_potion"] = {
            "spells": [
                [born(p), r(p["xo"] - sum(q["xo"] for q in g) / len(g), 5),
                 r(p["zo"] - sum(q["zo"] for q in g) / len(g), 5), r(p["yo"], 5)]
                for g in groups.values() for p in g
            ],
            "pieces": [born(p) for p in pieces],
        }


def reduce_world(path, out, name):
    """Particles a world event gave birth to (bubble columns, a landing in water, a fishing bobber):
    for every class its births per tick, the born state of up to 100 and a few tracks."""
    ticks = load(path)
    t0 = ticks[0]["tick"]
    uids = OrderedDict()
    for t in ticks:
        for p in t.get("particles", []):
            u = p["uid"]
            if u not in uids:
                uids[u] = {"first": t["tick"] - t0, "full": p, "track": []}
            uids[u]["track"].append(p)
    classes = OrderedDict()
    for e in uids.values():
        if e["first"] < 2:
            continue
        classes.setdefault(e["full"]["class"].split(".")[-1], []).append(e)
    res = OrderedDict()
    for cls, es in classes.items():
        res[cls] = {
            "count": len(es),
            "births": [e["first"] for e in es][:400],
            "born": [born(e["full"]) | {"pos": [r(e["full"]["x"], 5), r(e["full"]["y"], 5), r(e["full"]["z"], 5)]} for e in es[:100]],
            "tracks": [
                {
                    "born": born(e["full"]),
                    "ticks": [
                        [p["age"], r(p["x"], 6), r(p["y"], 6), r(p["z"], 6), r(p["xd"], 7), r(p["yd"], 7), r(p["zd"], 7),
                         p.get("sprite", "").replace("minecraft:", ""), r(p.get("rCol", 1.0), 4), r(p.get("gCol", 1.0), 4),
                         r(p.get("bCol", 1.0), 4), r(p.get("alpha", 1.0), 4)]
                        for p in e["track"][:40]
                    ],
                }
                for e in es[:4]
            ],
        }
    out[name] = res


def main():
    src = Path(sys.argv[1])
    dst = Path(sys.argv[2])
    out = OrderedDict()
    for number, trace in [
        ("01_packet_types.json", "packet_types.json"),
        ("09_packet_more_a.json", "packet_more_a.json"),
        ("10_packet_more_b.json", "packet_more_b.json"),
        ("11_packet_shapes.json", "packet_shapes.json"),
        ("18_packet_more_c.json", "packet_more_c.json"),
        ("19_packet_more_d.json", "packet_more_d.json"),
        ("20_packet_more_e.json", "packet_more_e.json"),
        ("21_packet_more_f.json", "packet_more_f.json"),
        ("23_water_grid.json", "packet_water.json"),
    ]:
        scenario = json.load(open(SCEN / number))
        if (src / trace).exists():
            reduce_grid(src / trace, scenario, out)
    walks = OrderedDict()
    for trace, name in [("sprint_walk.json", "sprint_walk")]:
        if (src / trace).exists():
            reduce_walk(src / trace, walks, name)
    events = OrderedDict()
    reduce_events(src, events)
    worlds = OrderedDict()
    for trace in ("bubble_blocks", "water_land", "fishing_cast", "ambient_blocks"):
        if (src / f"{trace}.json").exists():
            reduce_world(src / f"{trace}.json", worlds, trace)
    dst.parent.mkdir(parents=True, exist_ok=True)
    json.dump({"types": out, "walks": walks, "events": events, "worlds": worlds}, open(dst, "w"), separators=(",", ":"))
    print(len(out), "labels,", dst.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
