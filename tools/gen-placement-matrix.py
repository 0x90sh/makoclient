#!/usr/bin/env python3
"""Writes the placement matrix scenarios for the 1.21.11 oracle (crates/mako-difftest/scenarios/1.21.11-placement-matrix).

Each scenario puts one block family (stairs, slabs, trapdoors, logs, buttons, doors) against
stone cubes spread around the player and clicks one chosen point of one chosen face of every
cube (seeded random faces and points, never within 0.02 of a half-block tie). The record gives
what the real client shows of each placement and what the real server sets, at many facings,
halves and hit positions.

    python3 -I tools/gen-placement-matrix.py [outdir]
"""
import json
import math
import random
import sys
from pathlib import Path

EYE = (0.5, 4.0 + 1.62, 0.5)
REACH = 4.5
FACES = {  # name: (normal, axis index of the normal)
    "down": (0, -1, 0),
    "up": (0, 1, 0),
    "north": (0, 0, -1),
    "south": (0, 0, 1),
    "west": (-1, 0, 0),
    "east": (1, 0, 0),
}


def ray_box(origin, d, lo, hi):
    """First entry of the ray into the box: (t, face normal) or None."""
    tmin, tmax, face = -1e9, 1e9, None
    for a in range(3):
        if abs(d[a]) < 1e-12:
            if origin[a] < lo[a] or origin[a] > hi[a]:
                return None
            continue
        t1, t2 = (lo[a] - origin[a]) / d[a], (hi[a] - origin[a]) / d[a]
        n = [0, 0, 0]
        n[a] = -1 if d[a] > 0 else 1
        if t1 > t2:
            t1, t2 = t2, t1
        if t1 > tmin:
            tmin, face = t1, tuple(n)
        tmax = min(tmax, t2)
    if tmin > tmax or tmax < 0 or face is None:
        return None
    return tmin, face


def aim(point):
    d = [point[i] - EYE[i] for i in range(3)]
    n = math.sqrt(sum(v * v for v in d))
    yaw = math.degrees(math.atan2(-d[0], d[2]))
    pitch = -math.degrees(math.asin(d[1] / n))
    return round(yaw, 4), round(pitch, 4)


def look(yaw, pitch):
    y, p = math.radians(yaw), math.radians(pitch)
    return (-math.sin(y) * math.cos(p), -math.sin(p), math.cos(y) * math.cos(p))


def slots(heights):
    out = []
    for y in heights:
        for x in (-3, 0, 3):
            for z in (-3, 0, 3):
                if (x, z) != (0, 0):
                    out.append((x, y, z))
    return out


def build(name, item, seed, heights, face_names, door=False):
    rng = random.Random(seed)
    cubes = slots(heights)
    rng.shuffle(cubes)
    placed = []
    for cube in cubes:
        for _ in range(200):
            face = rng.choice(face_names)
            normal = FACES[face]
            u, v = (rng.uniform(0.1, 0.9) for _ in range(2))
            if abs(u - 0.5) < 0.02 or abs(v - 0.5) < 0.02:
                continue
            point = [cube[i] + (0.5 + 0.5 * normal[i] if normal[i] else (u, v)[[a for a in range(3) if not normal[a]].index(i)]) for i in range(3)]
            yaw, pitch = aim(point)
            d = look(yaw, pitch)
            hits = []
            for other in cubes:
                hit = ray_box(EYE, d, other, [other[i] + 1 for i in range(3)])
                if hit:
                    hits.append((hit[0], other, hit[1]))
            if not hits:
                continue
            t, first, got = min(hits)
            if first != cube or got != tuple(normal) or t > REACH:
                continue
            cell = tuple(cube[i] + normal[i] for i in range(3))
            # the cell must be air, away from the player's column and not a cube
            if cell in cubes or cell[1] <= 3 or (abs(cell[0] - 0.5) < 1.0 and abs(cell[2] - 0.5) < 1.0 and cell[1] in (4, 5)):
                continue
            placed.append((cube, face, yaw, pitch, cell))
            break
    steps = [{"ticks": 30, "keys": ""}]
    probe = []
    for cube, face, yaw, pitch, cell in placed:
        steps += [
            {"ticks": 1, "keys": "", "yaw": yaw, "pitch": pitch},
            {"ticks": 1, "keys": "V", "yaw": yaw, "pitch": pitch},
            {"ticks": 5, "keys": "", "yaw": yaw, "pitch": pitch},
        ]
        probe.append(list(cell))
        if door:
            probe.append([cell[0], cell[1] + 1, cell[2]])
    blocks = [{"from": [-8, 3, -8], "to": [8, 3, 8], "state": "minecraft:stone"}]
    blocks += [{"from": list(c), "to": list(c), "state": "minecraft:stone"} for c in cubes]
    return {
        "name": name,
        "creative": True,
        "wire": True,
        "held_state": True,
        "predict": True,
        "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0},
        "settle": 20,
        "blocks": blocks,
        "hotbar": [{"slot": 0, "item": item, "count": 64}],
        "probe": probe,
        "steps": steps,
    }, len(placed)


ALL = list(FACES)
SIDES_UP = ["up", "north", "south", "west", "east"]
FAMILIES = [
    ("matrix_stairs_a", "minecraft:oak_stairs", 11, (4, 7), ALL, False),
    ("matrix_stairs_b", "minecraft:oak_stairs", 12, (4, 7), ALL, False),
    ("matrix_slabs_a", "minecraft:stone_slab", 21, (4, 7), ALL, False),
    ("matrix_slabs_b", "minecraft:stone_slab", 22, (4, 7), ALL, False),
    ("matrix_trapdoors_a", "minecraft:oak_trapdoor", 31, (4, 7), ALL, False),
    ("matrix_trapdoors_b", "minecraft:oak_trapdoor", 32, (4, 7), ALL, False),
    ("matrix_logs", "minecraft:oak_log", 41, (4, 7), ALL, False),
    ("matrix_buttons", "minecraft:stone_button", 51, (4, 7), ALL, False),
    ("matrix_doors_a", "minecraft:oak_door", 61, (4,), SIDES_UP, True),
    ("matrix_doors_b", "minecraft:oak_door", 62, (4,), SIDES_UP, True),
]


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else "crates/mako-difftest/scenarios/1.21.11-placement-matrix")
    out.mkdir(parents=True, exist_ok=True)
    for index, (name, item, seed, heights, faces, door) in enumerate(FAMILIES, start=70):
        scenario, count = build(name, item, seed, heights, faces, door)
        (out / f"{index}_{name}.json").write_text(json.dumps(scenario, indent=1) + "\n")
        print(name, count, "placements")


if __name__ == "__main__":
    main()
