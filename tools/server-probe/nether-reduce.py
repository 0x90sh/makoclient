#!/usr/bin/env python3
"""Turns what tools/server-probe/nether.py wrote into the small records the tests read.

    python3 -I tools/server-probe/nether-reduce.py OUT [OUT ...] --to crates/mako-difftest/traces/1.21.11-nether-portals

Frames are drawn as rows from top to bottom, seen along the portal: `O` obsidian, `.` air of any kind, `f` fire or
soul fire, `P` a portal block that lies in the frame, `Q` one that is turned, `#` anything else. `low` is where the
first sign of the last row is (along the frame, height).
"""

import argparse
import json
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
    for name, reduce in (("frames", frames), ("break", breaking)):
        if name not in found:
            continue
        small = reduce(found[name])
        lines = json.dumps(small, separators=(",", ":")).replace('{"axis"', '\n{"axis"').replace('{"name"', '\n{"name"')
        with open(os.path.join(args.to, name + ".json"), "w", newline="\n") as file:
            file.write(lines + "\n")
        print(name, len(small["scenes"]) if name == "frames" else len(small))


if __name__ == "__main__":
    main()
