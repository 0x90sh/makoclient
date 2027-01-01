#!/usr/bin/env python3
"""Asks the real 1.21.11 server what each block state is for world generation.

Every state of the data generator's blocks.json stands alone in a column of an empty flat world.
The saved heightmaps of the chunk tell which of them it counts for (Minecraft Wiki, "Chunk
format"). Then `/place feature` runs a feature at the same place that puts a marker there only if a
block predicate holds: `solid`, or `matching_fluids` for each fluid. Ticks are frozen and blocks are
placed with `strict`, so nothing falls, flows or breaks.

Writes OUT/block_kinds.json: state -> text with one letter for each yes:
  s WORLD_SURFACE, o OCEAN_FLOOR, m MOTION_BLOCKING, n MOTION_BLOCKING_NO_LEAVES, p solid,
  w water, W flowing water, l lava, L flowing lava
The file comes from the game and is not committed.

Usage: block_kinds.py --work DIR --out DIR
"""

import argparse
import json
import os
import shutil
import sys
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import oracle  # noqa: E402

VERSION = "1.21.11"
SIDE = 256  # columns of one layer of states, 16 chunks
MAPS = {"s": "WORLD_SURFACE", "o": "OCEAN_FLOOR", "m": "MOTION_BLOCKING", "n": "MOTION_BLOCKING_NO_LEAVES"}
FLUIDS = {"w": "water", "W": "flowing_water", "l": "lava", "L": "flowing_lava"}
# Two markers: a state cannot be told from a marker of its own kind.
MARKERS = ("minecraft:white_wool", "minecraft:black_wool")
PART = 20_000


def all_states(report):
    out = []
    for name, block in report.items():
        for state in block["states"]:
            props = state.get("properties") or {}
            out.append(oracle.state_string({"Name": name, "Properties": props}))
    return out


def places(count, first):
    """Columns for `count` states, in rows of SIDE, from row `first` on."""
    return ((i % SIDE, first + i // SIDE) for i in range(count))


def feature(marker, predicate):
    block = {"type": "minecraft:simple_state_provider", "state": {"Name": marker}}
    placed = {
        "feature": {"type": "minecraft:simple_block", "config": {"to_place": block}},
        "placement": [{"type": "minecraft:block_predicate_filter", "predicate": predicate}],
    }
    return {"type": "minecraft:simple_random_selector", "config": {"features": [placed]}}


def write_pack(world, client_jar, states, rows):
    with zipfile.ZipFile(client_jar) as jar:
        version = json.loads(jar.read("version.json"))["pack_version"]
    low = [version["data_major"], version.get("data_minor", 0)]
    files = {"pack.mcmeta": {"pack": {"description": "block kinds", "pack_format": low[0], "min_format": low, "max_format": low}}}
    questions = {"p": {"type": "minecraft:solid"}}
    questions |= {k: {"type": "minecraft:matching_fluids", "fluids": f"minecraft:{f}"} for k, f in FLUIDS.items()}
    lines = {"ask": []}
    for number, (key, predicate) in enumerate(questions.items()):
        low_key = f"q{number}"
        for m, marker in enumerate(MARKERS):
            files[f"data/mako/worldgen/configured_feature/{low_key}_{m}.json"] = feature(marker, predicate)
        for state, (x, z) in zip(states, places(len(states), rows * number)):
            lines["ask"].append(f"place feature mako:{low_key}_{int(state == MARKERS[0])} {x} 100 {z}")
    lines["put"] = [
        f"setblock {x} 100 {z} {state} strict"
        for number in range(len(questions))
        for state, (x, z) in zip(states, places(len(states), rows * number))
    ]
    pack = os.path.join(world, "datapacks", "kinds")
    parts = []
    for name in ("put", "ask"):
        for i in range(0, len(lines[name]), PART):
            parts.append((name, f"{name}{i // PART}"))
            files[f"data/mako/function/{name}{i // PART}.mcfunction"] = lines[name][i : i + PART]
    for name, value in files.items():
        path = os.path.join(pack, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write("\n".join(value) + "\n" if isinstance(value, list) else json.dumps(value))
    return parts


def read_world(world):
    chunks = {(cx, cz): nbt for cx, cz, nbt in oracle.region_chunks(os.path.join(world, "region"))}
    layers = {}

    def state(x, z):
        key = (x >> 4, z >> 4)
        if key not in layers:
            section = next(s for s in chunks[key]["sections"] if s["Y"] == 100 >> 4)
            layers[key] = oracle.section_indices(section)
        indices, palette = layers[key]
        return palette[indices[(100 & 15) * 256 + (z & 15) * 16 + (x & 15)]]

    def height(kind, x, z):
        words = chunks[(x >> 4, z >> 4)]["Heightmaps"][kind]
        cell = (z & 15) * 16 + (x & 15)
        return words[cell // 7] >> (cell % 7 * 9) & 511  # 384 heights need 9 bits, 7 in a long

    return state, height


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    server_jar, client_jar = oracle.fetch_jars(VERSION, args.work)
    reports = os.path.join(args.work, "reports")
    oracle.run_reports(server_jar, reports)
    with open(os.path.join(reports, "reports", "blocks.json")) as f:
        states = all_states(json.load(f))
    rows = (len(states) + SIDE - 1) // SIDE
    questions = 1 + len(FLUIDS)
    root = os.path.join(args.work, "kinds")
    shutil.rmtree(root, ignore_errors=True)
    world = os.path.join(root, "world")
    os.makedirs(world)
    parts = write_pack(world, client_jar, states, rows)
    flat = {"layers": [{"block": "minecraft:bedrock", "height": 1}], "biome": "minecraft:plains", "features": False}
    with open(os.path.join(root, "eula.txt"), "w") as f:
        f.write("eula=true\n")
    with open(os.path.join(root, "server.properties"), "w") as f:
        f.write(f"level-type=minecraft\\:flat\ngenerator-settings={json.dumps(flat)}\n")
        f.write("generate-structures=false\nonline-mode=false\nview-distance=2\nserver-port=25597\nmax-tick-time=-1\n")
    server = oracle.Server(server_jar, root)

    def save():
        server.send("save-all flush")
        server.wait_for("Saved the game", 600)

    try:
        server.wait_for("Done (", 900)
        server.send("tick freeze")
        for z in range(0, rows * questions, 256):
            server.send(f"forceload add 0 {z} {SIDE - 1} {min(z + 255, rows * questions - 1)}")
        for kind in ("put", "ask"):
            for name in [function for k, function in parts if k == kind]:
                server.send(f"function mako:{name}")
            save()
            shutil.copytree(os.path.join(world, "region"), os.path.join(root, kind, "region"))
    finally:
        server.stop()
        shutil.copy(os.path.join(root, "server.log"), os.path.join(args.out, "block_kinds.server.log"))
    state, height = read_world(os.path.join(root, "put"))
    after, _ = read_world(os.path.join(root, "ask"))
    air = states.index("minecraft:air")
    empty = height("WORLD_SURFACE", air % SIDE, air // SIDE)
    kinds = {}
    for text, (x, z) in zip(states, places(len(states), 0)):
        if state(x, z) != text:
            raise SystemExit(f"{text} became {state(x, z)}")
        letters = "".join(k for k, kind in MAPS.items() if height(kind, x, z) != empty)
        for number, key in enumerate(["p", *FLUIDS]):
            if after(x, z + rows * number) == MARKERS[int(text == MARKERS[0])]:
                letters += key
        kinds[text] = letters
    with open(os.path.join(args.out, "block_kinds.json"), "w") as f:
        json.dump(kinds, f)
    groups = {}
    for text, letters in kinds.items():
        groups.setdefault(letters, []).append(text)
    for letters, members in sorted(groups.items(), key=lambda g: -len(g[1])):
        print(f"{letters or '-'}: {len(members)} states of {len({m.split('[')[0] for m in members})} blocks")


if __name__ == "__main__":
    main()
