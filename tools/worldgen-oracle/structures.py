#!/usr/bin/env python3
"""Structure starts from the real 1.21.11 server, used as a black box (no game code is read).

For each seed the vanilla server runs three times:
  1. with its own data: answers to `locate structure` from a grid of origins, and every
     `structures.starts` entry of a wide square. One force-loaded chunk makes the game save the
     starts of all chunks up to 12 away (measured, run 53168761060), so a point every 25 chunks
     covers the square;
  2. with a data pack that removes the features of all biomes and every structure we don't sample,
     and with time frozen: the blocks in and around sampled template structures, without ores,
     trees, other buildings and flowing water;
  3. as 2 but with structures off: the same blocks as they were before the structure.

Output: OUT/<seed>.structures.json.gz (CI only, never committed).

Usage: structures.py --work DIR --out DIR [--seeds 0 mako] [--side 16] [--center CX CZ] [--reports DIR]
"""

import argparse
import base64
import gzip
import json
import os
import re
import shutil
import struct
import sys
import time
import zipfile
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import oracle  # noqa: E402

LOCATE = [
    "ancient_city",
    "buried_treasure",
    "desert_pyramid",
    "igloo",
    "jungle_pyramid",
    "mansion",
    "mineshaft",
    "mineshaft_mesa",
    "monument",
    "ocean_ruin_cold",
    "ocean_ruin_warm",
    "pillager_outpost",
    "ruined_portal",
    "ruined_portal_desert",
    "ruined_portal_jungle",
    "ruined_portal_mountain",
    "ruined_portal_ocean",
    "ruined_portal_swamp",
    "shipwreck",
    "shipwreck_beached",
    "swamp_hut",
    "trail_ruins",
    "trial_chambers",
    "village_desert",
    "village_plains",
    "village_savanna",
    "village_snowy",
    "village_taiga",
]
ORIGINS = [(x, z) for x in (-6000, 0, 6000) for z in (-6000, 0, 6000)]
RING_POINTS = [
    (round(r * c), round(r * s))
    for r in (2048, 5000)
    for c, s in (
        (1, 0),
        (0.866, 0.5),
        (0.5, 0.866),
        (0, 1),
        (-0.5, 0.866),
        (-0.866, 0.5),
        (-1, 0),
        (-0.866, -0.5),
        (-0.5, -0.866),
        (0, -1),
        (0.5, -0.866),
        (0.866, -0.5),
    )
]
STEP = 25
# Structure: how many to sample, and the blocks beside and above the piece boxes to keep.
SAMPLES = {
    "igloo": (8, 2, 2),
    "shipwreck": (20, 20, 32),
    "shipwreck_beached": (12, 20, 32),
    "ruined_portal": (8, 16, 16),
    "ruined_portal_desert": (5, 16, 16),
    "ruined_portal_jungle": (5, 16, 16),
    "ruined_portal_mountain": (8, 16, 16),
    "ruined_portal_ocean": (5, 16, 16),
    "ruined_portal_swamp": (5, 16, 16),
}
SAMPLED_SETS = ("igloos.json", "ruined_portals.json", "shipwrecks.json")
LOCATED = ("igloo", "shipwreck", "shipwreck_beached")
MAX_PIECES = 24
EXTRA_ORIGINS = [(x, z) for x in range(-12000, 12001, 6000) for z in range(-9000, 9001, 6000)]
REPLY = re.compile(r"is at \[(-?\d+), [^,]+, (-?\d+)\]|Could not|no structure")


def write_plain_pack(client_jar, world):
    """The jar's biomes without features, and its structure sets that we don't sample turned off.
    The structures themselves stay: their place in the list is part of the random seed."""
    pack = os.path.join(world, "datapacks", "plain")
    with zipfile.ZipFile(client_jar) as jar:
        version = json.loads(jar.read("version.json"))["pack_version"]
        for name in jar.namelist():
            if not name.startswith("data/minecraft/worldgen/") or not name.endswith(".json"):
                continue
            kind, _, rest = name.removeprefix("data/minecraft/worldgen/").partition("/")
            if kind == "biome":
                value = json.loads(jar.read(name))
                value["features"] = []
            elif kind == "structure_set" and rest not in SAMPLED_SETS:
                value = json.loads(jar.read(name))
                value["placement"]["frequency"] = 0.0
            else:
                continue
            path = os.path.join(pack, name)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as f:
                json.dump(value, f)
    major, minor = version["data_major"], version.get("data_minor", 0)
    meta = {
        "description": "mako structure oracle",
        "pack_format": major,
        "min_format": [major, minor],
        "max_format": [major, minor],
    }
    with open(os.path.join(pack, "pack.mcmeta"), "w") as f:
        json.dump({"pack": meta}, f)


def start_server(server_jar, seed, root, structures=True, plain_from=None):
    if os.path.exists(root):
        shutil.rmtree(root)
    world = os.path.join(root, "world")
    os.makedirs(world)
    if plain_from:
        write_plain_pack(plain_from, world)
    with open(os.path.join(root, "eula.txt"), "w") as f:
        f.write("eula=true\n")
    props = {
        "level-seed": seed,
        "level-name": "world",
        "level-type": "minecraft:normal",
        "generate-structures": "true" if structures else "false",
        "online-mode": "false",
        "spawn-protection": "0",
        "view-distance": "2",
        "simulation-distance": "2",
        "server-port": "25599",
        "enable-rcon": "false",
        "sync-chunk-writes": "true",
        "max-tick-time": "-1",
    }
    with open(os.path.join(root, "server.properties"), "w") as f:
        for k, v in props.items():
            f.write(f"{k}={v}\n")
    server = oracle.Server(server_jar, root)
    server.wait_for("Done (", 900)
    if plain_from:
        server.send("tick freeze")
    return server


def locate(server, structure, x, z):
    server.send(f"execute positioned {x} 64 {z} run locate structure minecraft:{structure}")
    end = time.time() + 900
    while time.time() < end:
        line = server.wait_for("", max(1, end - time.time()))
        match = REPLY.search(line)
        if match:
            return None if match.group(1) is None else [int(match.group(1)), int(match.group(2))]
    raise SystemExit(f"no reply to locate {structure}")


def saved_chunk(region, cx, cz):
    """One chunk of the region folder, or None while it is missing or being written."""
    path = os.path.join(region, f"r.{cx >> 5}.{cz >> 5}.mca")
    try:
        with open(path, "rb") as f:
            f.seek(((cz & 31) * 32 + (cx & 31)) * 4)
            where = struct.unpack(">I", f.read(4))[0]
            if where & 0xFF == 0:
                return None
            f.seek((where >> 8) * 4096)
            length, kind = struct.unpack(">IB", f.read(5))
            if kind != 2:
                return None
            return oracle.read_nbt(zlib.decompress(f.read(length - 1)))
    except (OSError, struct.error, zlib.error, ValueError):
        return None


def load(server, world, chunks):
    region = os.path.join(world, "region")
    left = sorted(set(chunks))
    for cx, cz in left:
        server.send(f"forceload add {cx * 16} {cz * 16}")
    out = {}
    end = time.time() + 1800
    while left:
        time.sleep(3)
        server.send("save-all flush")
        server.wait_for("Saved the game", 600)
        for at in list(left):
            nbt = saved_chunk(region, *at)
            if nbt and nbt.get("Status") == "minecraft:full":
                out[at] = nbt
                left.remove(at)
        if left and time.time() > end:
            raise SystemExit("chunks never reached full status")
    server.send("forceload remove all")
    return out


def plain(value):
    if isinstance(value, dict):
        return {k: plain(v) for k, v in value.items()}
    if isinstance(value, list):
        return [plain(v) for v in value]
    if isinstance(value, bytes):
        return list(value)
    return value


def start_of(name, cx, cz, start):
    children = plain(start.get("Children", []))
    return {
        "id": name,
        "cx": cx,
        "cz": cz,
        "pieces": len(children),
        "children": children if len(children) <= MAX_PIECES else children[:1],
    }


def starts_of(chunks):
    out = []
    for (cx, cz), nbt in sorted(chunks.items()):
        starts = (nbt.get("structures") or {}).get("starts") or {}
        out += [start_of(n, cx, cz, s) for n, s in starts.items() if s.get("id") != "INVALID"]
    return out


def grid(server, world, center, side):
    """Loads side x side points and returns what the game saved about starts around them."""
    points = [
        (center[0] + (i - side // 2) * STEP, center[1] + (j - side // 2) * STEP)
        for i in range(side)
        for j in range(side)
    ]
    for i in range(0, len(points), 32):
        load(server, world, points[i : i + 32])
    time.sleep(5)
    server.send("save-all flush")
    server.wait_for("Saved the game", 600)
    low = [min(p[k] for p in points) - STEP // 2 for k in (0, 1)]
    high = [max(p[k] for p in points) + STEP // 2 for k in (0, 1)]
    covered = set()
    starts = []
    for cx, cz, nbt in oracle.region_chunks(os.path.join(world, "region")):
        inside = low[0] <= cx <= high[0] and low[1] <= cz <= high[1]
        if not inside or nbt.get("Status") == "minecraft:empty":
            continue
        covered.add((cx, cz))
        starts += starts_of({(cx, cz): nbt})
    want = (high[0] - low[0] + 1) * (high[1] - low[1] + 1)
    if len(covered) != want:
        raise SystemExit(f"starts of {len(covered)} chunks, expected {want}")
    return {"low": low, "high": high, "starts": starts}


def blocks_in(chunks, box):
    """Palette and base64 of little-endian u16 indices, y then z then x, of every block in the box."""
    x0, y0, z0, x1, y1, z1 = box
    names = {}
    cells = []
    cache = {}
    for y in range(y0, y1 + 1):
        for z in range(z0, z1 + 1):
            for x in range(x0, x1 + 1):
                key = (x >> 4, z >> 4, y >> 4)
                if key not in cache:
                    found = next((s for s in chunks[key[:2]].get("sections", []) if s["Y"] == key[2]), None)
                    cache[key] = oracle.section_indices(found) if found else ([0] * 4096, ["minecraft:air"])
                indices, palette = cache[key]
                state = palette[indices[((y & 15) * 16 + (z & 15)) * 16 + (x & 15)]]
                cells.append(names.setdefault(state, len(names)))
    packed = struct.pack(f"<{len(cells)}H", *cells)
    return {"palette": list(names), "cells": base64.b64encode(packed).decode()}


def block_entities_in(chunks, box):
    out = []
    for nbt in chunks.values():
        for entity in nbt.get("block_entities", []):
            at = (entity["x"], entity["y"], entity["z"])
            if all(box[i] <= at[i] <= box[i + 3] for i in range(3)):
                out.append(plain(entity))
    return sorted(out, key=lambda e: (e["y"], e["z"], e["x"]))


def box_chunks(box):
    return [
        (cx, cz)
        for cx in range(box[0] >> 4, (box[3] >> 4) + 1)
        for cz in range(box[2] >> 4, (box[5] >> 4) + 1)
    ]


def sample_places(result, starts):
    places = {}
    for structure, (wanted, *_) in SAMPLES.items():
        found = {(s["cx"], s["cz"]) for s in starts if s["id"] == f"minecraft:{structure}"}
        found |= {
            (q["found"][0] >> 4, q["found"][1] >> 4)
            for q in result["locate"]
            if q["structure"] == structure and q["found"]
        }
        ordered = sorted(found)
        spread = ordered[:: max(1, len(ordered) // wanted)][:wanted]
        places[structure] = spread + [at for at in ordered if at not in spread]
    return places


def alone(chunks):
    """Whether only one structure reaches into these chunks."""
    seen = set()
    for nbt in chunks.values():
        for name, starts in ((nbt.get("structures") or {}).get("References") or {}).items():
            seen |= {(name, start) for start in starts}
    if not seen:
        raise SystemExit("a structure's own chunks don't refer to it")
    return len(seen) == 1


def take_samples(server_jar, client_jar, seed, work, places):
    """The blocks of each place with the structure and without it."""
    samples = []
    boxes = []
    root = os.path.join(work, f"plain-{seed}")
    server = start_server(server_jar, seed, root, plain_from=client_jar)
    world = os.path.join(root, "world")
    try:
        for structure, chunks in places.items():
            left, side, height = SAMPLES[structure]
            margin = (side, height, side)
            for at in chunks:
                if left == 0:
                    break
                load(server, world, [at])
                start = next(
                    (s for s in starts_of({at: saved_chunk(os.path.join(world, "region"), *at)}) if s["id"] == f"minecraft:{structure}"),
                    None,
                )
                if start is None:
                    raise SystemExit(f"{structure} {at} is missing in the plain world")
                pieces = [c["BB"] for c in start["children"]]
                box = [min(b[i] for b in pieces) - margin[i] for i in range(3)]
                box += [max(b[i] for b in pieces) + margin[i - 3] for i in range(3, 6)]
                around = load(server, world, box_chunks(box))
                if not alone(around):
                    continue
                left -= 1
                # The pieces are saved again once the structure stands; only then its height is final.
                start = next(
                    s for s in starts_of({at: saved_chunk(os.path.join(world, "region"), *at)}) if s["id"] == f"minecraft:{structure}"
                )
                start["box"] = box
                start["after"] = blocks_in(around, box)
                start["block_entities"] = block_entities_in(around, box)
                samples.append(start)
                boxes.append(box)
                print(f"  {seed} sample {structure} {at}: {json.dumps(start['children'])[:600]}", flush=True)
    finally:
        server.stop()
    shutil.rmtree(root)
    root = os.path.join(work, f"bare-{seed}")
    server = start_server(server_jar, seed, root, structures=False, plain_from=client_jar)
    try:
        for start, box in zip(samples, boxes):
            start["before"] = blocks_in(load(server, os.path.join(root, "world"), box_chunks(box)), box)
    finally:
        server.stop()
    shutil.rmtree(root)
    return samples


def run_seed(server_jar, client_jar, seed, work, center, side):
    root = os.path.join(work, f"structures-{seed}")
    world = os.path.join(root, "world")
    server = start_server(server_jar, seed, root)
    try:
        result = {"version": "1.21.11", "seed": seed, "locate": []}
        queries = [(s, o) for s in LOCATE for o in ORIGINS]
        queries += [("stronghold", o) for o in [(0, 0)] + RING_POINTS]
        queries += [(s, o) for s in LOCATED for o in EXTRA_ORIGINS]
        for structure, (x, z) in queries:
            started = time.time()
            found = locate(server, structure, x, z)
            result["locate"].append({"structure": structure, "x": x, "z": z, "found": found})
            print(f"  {seed} locate {structure} from {x} {z}: {found} ({time.time() - started:.1f} s)", flush=True)
        result["grid"] = grid(server, world, center, side)
        print(f"  {seed} grid: {len(result['grid']['starts'])} starts", flush=True)
    finally:
        server.stop()
    log = os.path.join(root, "server.log")
    places = sample_places(result, result["grid"]["starts"])
    result["samples"] = take_samples(server_jar, client_jar, seed, work, places)
    return result, log, root


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--version", default="1.21.11")
    ap.add_argument("--seeds", nargs="*", default=["0", "mako"], help="none: only the jars and reports")
    ap.add_argument("--side", type=int, default=16, help="points per side of the square")
    ap.add_argument("--center", type=int, nargs=2, default=[0, 0], metavar=("CX", "CZ"))
    ap.add_argument("--reports", help="run the data generator and write its reports here")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    server_jar, client_jar = oracle.fetch_jars(args.version, args.work)
    if args.reports:
        oracle.run_reports(server_jar, args.reports)
    for seed in args.seeds:
        result, log, root = run_seed(server_jar, client_jar, seed, args.work, args.center, args.side)
        with gzip.open(os.path.join(args.out, f"{seed}.structures.json.gz"), "wt") as f:
            json.dump(result, f)
        shutil.copy(log, os.path.join(args.out, f"{seed}.structures.log"))
        shutil.rmtree(root)


if __name__ == "__main__":
    sys.exit(main())
