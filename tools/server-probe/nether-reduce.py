#!/usr/bin/env python3
"""Turns what tools/server-probe/nether.py wrote into the small records the tests read.

    python3 -I tools/server-probe/nether-reduce.py OUT [OUT ...] --to crates/mako-difftest/traces/1.21.11-nether-portals

Frames are drawn as rows from top to bottom, seen along the portal: `O` obsidian, `.` air of any kind, `f` fire or
soul fire, `P` a portal block that lies in the frame, `Q` one that is turned, `#` anything else. `low` is where the
first sign of the last row is (along the frame, height).
"""

import argparse
import itertools
import json
import math
import os


def base(state):
    return state.split("[")[0]


def sign(state, axis):
    name = base(state)
    if name in ("air", "cave_air", "void_air"):
        return "."
    if name == "nether_portal":
        return "P" if f"axis={axis}" in state else "Q"
    return {"obsidian": "O", "fire": "f", "soul_fire": "f"}.get(name, "#")


def flat(place, axis):
    """(along, height, front) of a scene's place."""
    x, y, z = map(int, place.split())
    return (x, y, z) if axis == "x" else (z, y, x)


def rows(blocks, axis, low, high):
    cells = {flat(place, axis): sign(state, axis) for place, state in blocks.items()}
    return [
        "".join(cells.get((a, y, 0), ".") for a in range(low[0], high[0] + 1)) for y in range(high[1], low[1] - 1, -1)
    ]


def drawn(scene):
    """The scene as rows, or None when something stands beside the plane of the frame."""
    axis = scene["axis"]
    blocks = scene.get("before", scene["blocks"])
    places = [flat(place, axis) for place in blocks] + [flat(place, axis) for place, _ in scene["act"]]
    if {front for _, _, front in (flat(place, axis) for place in blocks)} != {0}:
        return None
    low = tuple(min(p[i] for p in places) for i in (0, 1))
    high = tuple(max(p[i] for p in places) for i in (0, 1))
    return {"axis": axis, "low": low, "rows": rows(blocks, axis, low, high)}, low, high


def frames(scenes):
    lit, inside, crossed = [], {}, []
    for scene in scenes:
        name = scene["name"]
        portals = {place: state for place, state in scene["after"].items() if base(state) == "nether_portal"}
        if name.startswith("inside"):
            place, state = name.split(") ")
            inside.setdefault(state, set()).add(len(portals) == 6)
            continue
        if name.startswith("cross"):
            axes = {"x" if "axis=x" in state else "z" for state in portals.values()}
            crossed.append({"name": name, "lit": axes.pop(), "blocks": [list(map(int, p.split())) for p in scene["blocks"]]})
            continue
        place, state = scene["act"][0]
        if "axis" not in scene or base(state) not in ("fire", "soul_fire") or scene["dimension"].endswith("the_end"):
            continue
        found = drawn(scene)
        if not found:
            continue
        one, low, high = found
        one["fire"] = flat(place, scene["axis"])
        # A frame with a portal block in it is not lit, so a block that was there belongs to no new portal.
        old = scene.get("before", scene["blocks"])
        places = [flat(p, scene["axis"]) for p in portals if base(old.get(p, "air")) != "nether_portal"]
        one["lit"] = None
        if places:
            corner = [min(p[i] for p in places) for i in (0, 1)]
            size = [max(p[i] for p in places) - corner[i] + 1 for i in (0, 1)]
            if size[0] * size[1] != len(places):
                raise SystemExit(f"{name}: not one portal")
            one["lit"] = corner + size
        lit.append(one)
    mixed = [state for state, seen in inside.items() if len(seen) > 1]
    if mixed:
        raise SystemExit(f"lit or not by place: {mixed}")
    return {
        "scenes": lit,
        "inside": {state: seen.pop() for state, seen in inside.items()},
        "crossed": crossed,
    }


def holds(scene):
    """Whether a fire in the scene lost its hold: then the fire goes out first, which is a rule of its own."""
    before = scene.get("before", scene["blocks"])
    act = {place for place, _ in scene["act"]}
    return not any(
        base(state) == "fire" and place not in act and base(scene["after"].get(place, "air")) != "fire"
        for place, state in before.items()
    )


def to_front(scene):
    """A portal block that stands alone was put at 3 3 3."""
    def moved(place):
        x, y, z = map(int, place.split())
        return f"{x} {y} {z - 3}" if scene["axis"] == "x" else f"{x - 3} {y} {z}"

    for key in ("blocks", "before", "after"):
        if key in scene:
            scene[key] = {moved(place): state for place, state in scene[key].items()}
    scene["act"] = [[moved(place), state] for place, state in scene["act"]]


def breaking(scenes):
    out = []
    for scene in scenes:
        if " alone " in scene["name"]:
            to_front(scene)
        found = drawn(scene)
        if not found or not holds(scene):
            continue
        one, low, high = found
        axis = scene["axis"]
        one["acts"] = [[*flat(place, axis), sign(state, axis)] for place, state in scene["act"]]
        one["after"] = rows(scene["after"], axis, low, high)
        # Water spreads and a torch falls off: changes of their own.
        if all(base(state) not in ("water", "torch") for _, state in scene["act"]):
            out.append(one)
    return out


def whole(place):
    return [round(v, 6) for v in place]


SIZES = {"one block": (1, 1), "two by one": (2, 1)}


def inside(place, corner, axis, size):
    """Whether an entity stands in the portal."""
    w, h = size
    high = (corner[0] + (w if axis == "x" else 1), corner[1] + h, corner[2] + (w if axis == "z" else 1))
    return all(low - 1e-6 <= v <= top + 1e-6 for low, v, top in zip(corner, place, high))


def came_out(case, to):
    notes = [note for note in case.get("notes", []) if note["d"] == to]
    return notes[0] if notes else None


def links(cases):
    """Which portal was taken. `portals`: corner, axis, width, height; `taken` counts them from 0. Two numbers where
    both are as near, as high and in the same chunk: nothing was seen that decides between them."""
    out = []
    for case in cases:
        to = "n" if case["to"].endswith("nether") else "o"
        x, y, z = case["target"]
        portals = [[x + dx, py, z + dz, axis, *SIZES.get(kind, (2, 3))] for dx, py, dz, axis, kind in case["candidates"]]
        place = came_out(case, to)["p"]
        taken = [i for i, p in enumerate(portals) if inside(place, p[:3], p[3], p[4:])]
        if len(taken) > 1:
            raise SystemExit(f"two portals at one place: {case}")
        if taken:
            scale = 1 / 8 if to == "n" else 8
            aim = [math.floor(v * s) for v, s in zip(case["placed"], (scale, 1, scale))]
            ranks = []
            for i, (px, py, pz, axis, w, h) in enumerate(portals):
                for a, up in itertools.product(range(w), range(h)):
                    at = (px + a * (axis == "x"), py + up, pz + a * (axis == "z"))
                    far = sum((p - q) ** 2 for p, q in zip(at, aim))
                    ranks.append(((far, at[1], at[2] >> 4, at[0] >> 4), i))
            own = min(rank for rank, i in ranks if i == taken[0])
            taken += sorted({i for rank, i in ranks if rank == own} - set(taken))
        out.append({"to": to, "place": whole(case["placed"]), "portals": portals, "taken": taken})
    return out


def sites(cases):
    """Where a new portal was built: `corner` is its lowest block, `forced` when it got a floor."""
    out = []
    for case in cases:
        x0, y0, z0, x1, y1, z1 = case["boxes"][0][:6] if case["boxes"] else (0,) * 6
        # The game fills at most 32,768 blocks at once, so a larger box was never there.
        if case["name"].startswith(("ground ", "cover ")) or (x1 - x0 + 1) * (y1 - y0 + 1) * (z1 - z0 + 1) > 32768:
            continue
        x, _, z = case["target"]
        changed = {tuple(map(int, at.split())): state for at, state in case["changed"].items()}
        portal = [at for at, state in changed.items() if base(state) == "nether_portal"]
        low = [min(at[i] for at in portal) for i in range(3)]
        floor = [(low[0] + a, low[1] - 1, low[2] + d) if case["axis"] == "x" else (low[0] + d, low[1] - 1, low[2] + a) for a in (0, 1) for d in (-1, 1)]
        made = {at for at, state in changed.items() if state == "obsidian"}
        out.append({
            "axis": case["axis"], "to": "n" if case["to"].endswith("nether") else "o", "place": whole(case["placed"]),
            "boxes": [[a + x, b, c + z, d + x, e, f + z, base(state)] for a, b, c, d, e, f, state in case["boxes"]],
            "corner": [low[0] + x, low[1], low[2] + z], "forced": made.issuperset(floor),
        })
    return out


def blocks(cases):
    """What each block is for the search: `firm` can carry a portal, `open` is taken for air."""
    ground, cover = {}, {}
    for case in cases:
        kind, _, name = case["name"].partition(" ")
        portal = {at: s for at, s in case["changed"].items() if base(s) == "nether_portal"}
        if kind not in ("ground", "cover") or not portal or name.endswith("item_frame"):
            continue
        # Scenes of the first run have no name of a block: it is the last box.
        name = name or base(case["boxes"][-1][6])
        on = case["boxes"][-1][1] + (kind == "ground")
        (ground if kind == "ground" else cover)[name] = min(int(at.split()[1]) for at in portal) == on
    out = {name: "open" for name, free in cover.items() if free}
    for name, carries in ground.items():
        out.setdefault(name, "firm" if carries else "other")
    return dict(sorted(out.items()))


WIDE = {"item": (0.25, 0.25), "pig": (0.9, 0.9), "ghast": (4.0, 4.0)}


def arrivals(cases):
    out = []
    for case in cases:
        if not case["name"].startswith(("offset", "edge", "turned")):
            continue
        note = came_out(case, "n")
        x, y, z = case["placed"]
        sx, sy, sz = case["source"]
        axis, w, h = case["source_portal"]
        # Items that stand in the obsidian are pushed away by it before they go.
        if not note or case["kind"] == "item" and not inside((x, y, z), case["source"], axis, (w, h)):
            continue
        a, w2, h2 = case["target_portal"]
        out.append({
            "size": WIDE[case["kind"]], "centred": case["kind"] != "item", "place": whole(case["placed"]), "from": [*case["source"], axis, w, h],
            "to": [*case["target"], a, w2, h2], "out": note["p"], "turned": axis != a,
        })
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", nargs="+")
    parser.add_argument("--to", required=True)
    args = parser.parse_args()
    os.makedirs(args.to, exist_ok=True)
    found = {}
    for folder in args.out:
        for name in os.listdir(folder):
            if name.endswith(".json"):
                with open(os.path.join(folder, name)) as file:
                    found[name[:-5]] = json.load(file)
    for name, sources, reduce in (
        ("frames", ("frames",), frames), ("break", ("break",), breaking), ("links", ("search", "search_more"), links),
        ("sites", ("create", "create_more", "create_rest"), sites), ("blocks", ("create", "create_more", "create_rest"), blocks), ("arrivals", ("travel",), arrivals),
    ):
        cases = [case for source in sources for case in found.get(source, [])]
        if not cases:
            continue
        small = reduce(cases)
        lines = json.dumps(small, separators=(",", ":")).replace('{"axis"', '\n{"axis"').replace('{"name"', '\n{"name"')
        lines = lines.replace('{"to"', '\n{"to"').replace('{"size"', '\n{"size"')
        with open(os.path.join(args.to, name + ".json"), "w", newline="\n") as file:
            file.write(lines + "\n")
        print(name, len(small["scenes"]) if name == "frames" else len(small))


if __name__ == "__main__":
    main()
