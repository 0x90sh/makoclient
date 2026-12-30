#!/usr/bin/env python3
"""Structure starts from the real 1.21.11 server, used as a black box (no game code is read).

For each seed the vanilla server runs with its own data and this script
  1. asks `locate structure` from a grid of origins,
  2. force-loads squares of chunks and reads every `structures.starts` entry of them,
  3. force-loads the chunks around located template structures and reads their start pieces and
     the blocks inside the piece boxes.

Output: OUT/<seed>.structures.json.gz (CI only, never committed).

Usage: structures.py --work DIR --out DIR [--seeds 0 mako] [--reports DIR]
"""

import argparse
import gzip
import json
import os
import re
import shutil
import sys
import time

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
AREAS = [((0, 0), 20), ((200, -150), 20)]
SAMPLES = {"igloo": 8, "shipwreck": 30, "shipwreck_beached": 15}
EXTRA_ORIGINS = [(x, z) for x in range(-12000, 12001, 6000) for z in range(-9000, 9001, 6000)]
REPLY = re.compile(r"is at \[(-?\d+), [^,]+, (-?\d+)\]|Could not|no structure")


def start_server(server_jar, seed, root):
    if os.path.exists(root):
        shutil.rmtree(root)
    os.makedirs(os.path.join(root, "world"))
    with open(os.path.join(root, "eula.txt"), "w") as f:
        f.write("eula=true\n")
    props = {
        "level-seed": seed,
        "level-name": "world",
        "level-type": "minecraft:normal",
        "generate-structures": "true",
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


def load(server, world, chunks):
    want = set(chunks)
    xs = [c[0] for c in want]
    zs = [c[1] for c in want]
    for bx in range(min(xs), max(xs) + 1, 16):
        for bz in range(min(zs), max(zs) + 1, 16):
            x1, z1 = min(bx + 15, max(xs)), min(bz + 15, max(zs))
            server.send(f"forceload add {bx * 16} {bz * 16} {x1 * 16 + 15} {z1 * 16 + 15}")
    end = time.time() + 1800
    while True:
        time.sleep(5)
        server.send("save-all flush")
        server.wait_for("Saved the game", 600)
        region = os.path.join(world, "region")
        if len(oracle.full_chunks(region, want)) == len(want):
            break
        if time.time() > end:
            raise SystemExit("chunks never reached full status")
    server.send("forceload remove all")
    return {(cx, cz): nbt for cx, cz, nbt in oracle.region_chunks(region) if (cx, cz) in want}


def plain(value):
    if isinstance(value, dict):
        return {k: plain(v) for k, v in value.items()}
    if isinstance(value, list):
        return [plain(v) for v in value]
    if isinstance(value, bytes):
        return list(value)
    return value


def starts_of(chunks):
    out = []
    for (cx, cz), nbt in sorted(chunks.items()):
        starts = (nbt.get("structures") or {}).get("starts") or {}
        for name, start in starts.items():
            if start.get("id") == "INVALID":
                continue
            out.append({"id": name, "cx": cx, "cz": cz, "children": plain(start.get("Children", []))})
    return out


def blocks_in(chunks, box):
    x0, y0, z0, x1, y1, z1 = box
    out = []
    cache = {}
    for y in range(y0, y1 + 1):
        for z in range(z0, z1 + 1):
            for x in range(x0, x1 + 1):
                key = (x >> 4, z >> 4, y >> 4)
                if key not in cache:
                    nbt = chunks.get(key[:2])
                    section = None
                    if nbt:
                        section = next((s for s in nbt.get("sections", []) if s["Y"] == key[2]), None)
                    cache[key] = oracle.section_indices(section) if section else None
                if cache[key] is None:
                    continue
                indices, palette = cache[key]
                out.append([x, y, z, palette[indices[((y & 15) * 16 + (z & 15)) * 16 + (x & 15)]]])
    return out


def run_seed(server_jar, seed, work):
    root = os.path.join(work, f"structures-{seed}")
    world = os.path.join(root, "world")
    server = start_server(server_jar, seed, root)
    try:
        result = {"version": "1.21.11", "seed": seed, "locate": [], "areas": [], "samples": []}
        queries = [(s, o) for s in LOCATE for o in ORIGINS]
        queries += [("stronghold", o) for o in [(0, 0)] + RING_POINTS]
        for structure, (x, z) in queries:
            started = time.time()
            found = locate(server, structure, x, z)
            result["locate"].append({"structure": structure, "x": x, "z": z, "found": found})
            print(f"  {seed} locate {structure} from {x} {z}: {found} ({time.time() - started:.1f} s)", flush=True)
        for center, radius in AREAS:
            chunks = load(server, world, oracle.area(center, radius))
            starts = starts_of(chunks)
            result["areas"].append({"center": list(center), "radius": radius, "starts": starts})
            print(f"  {seed} area {center}: {[(s['id'], s['cx'], s['cz']) for s in starts]}", flush=True)
        for structure, wanted in SAMPLES.items():
            found = {tuple(q["found"]) for q in result["locate"] if q["structure"] == structure and q["found"]}
            for x, z in EXTRA_ORIGINS:
                if len(found) >= wanted:
                    break
                at = locate(server, structure, x, z)
                result["locate"].append({"structure": structure, "x": x, "z": z, "found": at})
                if at:
                    found.add(tuple(at))
            for x, z in sorted(found)[:wanted]:
                cx, cz = x >> 4, z >> 4
                chunks = load(server, world, oracle.area((cx, cz), 2 if structure == "igloo" else 1))
                for start in starts_of(chunks):
                    if start["id"] != f"minecraft:{structure}" or (start["cx"], start["cz"]) != (cx, cz):
                        continue
                    boxes = [c["BB"] for c in start["children"]]
                    box = [min(b[i] for b in boxes) for i in range(3)] + [max(b[i] for b in boxes) for i in range(3, 6)]
                    start["blocks"] = blocks_in(chunks, box) if structure == "igloo" else []
                    result["samples"].append(start)
                    print(f"  {seed} sample {structure} {cx} {cz}: {json.dumps(start['children'])}", flush=True)
    finally:
        server.stop()
    return result, root


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--version", default="1.21.11")
    ap.add_argument("--seeds", nargs="+", default=["0", "mako"])
    ap.add_argument("--reports", help="run the data generator and write its reports here")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    server_jar, _ = oracle.fetch_jars(args.version, args.work)
    if args.reports:
        oracle.run_reports(server_jar, args.reports)
    for seed in args.seeds:
        result, root = run_seed(server_jar, seed, args.work)
        with gzip.open(os.path.join(args.out, f"{seed}.structures.json.gz"), "wt") as f:
            json.dump(result, f)
        shutil.copy(os.path.join(root, "server.log"), os.path.join(args.out, f"{seed}.structures.log"))
        shutil.rmtree(root)


if __name__ == "__main__":
    sys.exit(main())
