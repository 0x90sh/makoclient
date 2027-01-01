#!/usr/bin/env python3
"""Runs the real 1.21.11 server on dimensions with one feature each and saves the blocks.

probe.py --work DIR --out DIR --seed N probes/<name>.json...

A probe file: {"dims": {name: dim}}, dim = {"height": blocks, "min_y": 0, "radius": chunks, "center": [cx, cz],
"block": default block, "density": density function (1 = solid), "sea": sea level, "fluid": default fluid, "legacy": bool,
"biome": overrides of biome fields, "steps": [[placed feature, ...], ...]}. Placed features are written inline.
Output per dimension: <probe>-<dim>-s<seed>.npz with `palette` (state strings), `blocks` (uint8, [y, z, x] over the square)
and `origin` (x, y, z of the first block). Tables never go into git.
"""
import argparse
import json
import os
import shutil
import sys
import time
import zipfile

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
import oracle  # noqa: E402


def write(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        json.dump(value, f)


def build_pack(client_jar, dims, world):
    pack = os.path.join(world, "datapacks", "probe")
    data = os.path.join(pack, "data", "probe")
    with zipfile.ZipFile(client_jar) as jar:
        version = json.loads(jar.read("version.json"))["pack_version"]
        plains = json.loads(jar.read("data/minecraft/worldgen/biome/plains.json"))
        settings = json.loads(jar.read("data/minecraft/worldgen/noise_settings/overworld.json"))
        kind = json.loads(jar.read("data/minecraft/dimension_type/overworld.json"))
    plains["carvers"] = []
    plains["spawners"] = {}
    for name, d in dims.items():
        low, high = d.get("min_y", 0), d.get("height", 128)
        steps = []
        for s, step in enumerate(d["steps"]):
            ids = []
            for i, placed in enumerate(step):
                write(f"{data}/worldgen/placed_feature/{name}/{s}_{i}.json", placed)
                ids.append(f"probe:{name}/{s}_{i}")
            steps.append(ids)
        write(f"{data}/worldgen/biome/{name}.json", {**plains, **d.get("biome", {}), "features": steps})
        block = d.get("block", {"Name": "minecraft:stone"})
        own = json.loads(json.dumps(settings))
        own.update(
            aquifers_enabled=False,
            ore_veins_enabled=False,
            legacy_random_source=d.get("legacy", False),
            default_block=block,
            default_fluid=d.get("fluid", {"Name": "minecraft:water", "Properties": {"level": "0"}}),
            sea_level=d.get("sea", low - 1),
            spawn_target=[],
            surface_rule=d.get("surface", {"type": "minecraft:block", "result_state": block}),
        )
        own["noise"] = {**own["noise"], "min_y": low, "height": high}
        own["noise_router"] = {k: 0.0 for k in own["noise_router"]}
        own["noise_router"]["final_density"] = d.get("density", 1.0)
        write(f"{data}/dimension_type/{name}.json", {**kind, "min_y": low, "height": high, "logical_height": high})
        write(
            f"{data}/dimension/{name}.json",
            {
                "type": f"probe:{name}",
                "generator": {
                    "type": "minecraft:noise",
                    "settings": own,
                    "biome_source": {"type": "minecraft:fixed", "biome": f"probe:{name}"},
                },
            },
        )
    form = [version["data_major"], version.get("data_minor", 0)]
    write(os.path.join(pack, "pack.mcmeta"), {"pack": {"description": "probe", "pack_format": form[0], "min_format": form, "max_format": form}})


def unpack(section):
    states = section.get("block_states") or {}
    palette = [oracle.state_string(e) for e in states.get("palette", [{"Name": "minecraft:air"}])]
    data = states.get("data")
    if not data or len(palette) == 1:
        return np.zeros(4096, np.int64), palette
    bits = max(4, (len(palette) - 1).bit_length())
    words = np.array(data, dtype=np.uint64)
    shifts = (np.arange(64 // bits) * bits).astype(np.uint64)
    cells = (words[:, None] >> shifts[None, :]) & np.uint64((1 << bits) - 1)
    return cells.reshape(-1)[:4096].astype(np.int64), palette


def read(region, d, want):
    low, high = d.get("min_y", 0), d.get("height", 128)
    xs, zs = [c[0] for c in want], [c[1] for c in want]
    x0, z0, nx, nz = min(xs), min(zs), max(xs) - min(xs) + 1, max(zs) - min(zs) + 1
    blocks = np.full((high, nz * 16, nx * 16), 255, np.uint8)
    names, wanted, seen = {}, set(want), set()
    for cx, cz, nbt in oracle.region_chunks(region):
        if (cx, cz) not in wanted or nbt.get("Status") != "minecraft:full":
            continue
        seen.add((cx, cz))
        for section in nbt.get("sections", []):
            y = section["Y"] * 16 - low
            if y < 0 or y >= high:
                continue
            cells, palette = unpack(section)
            ids = np.array([names.setdefault(p, len(names)) for p in palette])
            if len(names) > 254:
                raise SystemExit("too many states")
            blocks[y : y + 16, (cz - z0) * 16 : (cz - z0) * 16 + 16, (cx - x0) * 16 : (cx - x0) * 16 + 16] = ids[cells].reshape(16, 16, 16)
    if seen != wanted:
        return None
    return dict(blocks=blocks, palette=np.array(list(names)), origin=np.array([x0 * 16, low, z0 * 16]))


def load(server, world, name, d):
    want = oracle.area(tuple(d.get("center", [0, 0])), d.get("radius", 8))
    tiles = {}
    for cx, cz in want:
        tiles.setdefault((cx >> 3, cz >> 3), []).append((cx, cz))
    prefix = f"execute in probe:{name} run forceload"
    for _, t in sorted(tiles.items()):
        xs, zs = [c[0] * 16 for c in t], [c[1] * 16 for c in t]
        server.send(f"{prefix} add {min(xs)} {min(zs)} {max(xs)} {max(zs)}")
    region = os.path.join(world, "dimensions", "probe", name, "region")
    end = time.time() + 1500
    pause = 3
    while True:
        time.sleep(pause)
        server.send("save-all flush")
        server.wait_for("Saved the game", 600)
        if len(oracle.full_chunks(region, set(want))) == len(want):
            break
        if time.time() > end:
            raise SystemExit(f"{name}: chunks never reached full status")
        pause = 6
    table = read(region, d, want)
    server.send(f"{prefix} remove all")
    return table


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--seed", required=True)
    ap.add_argument("probes", nargs="+")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    server_jar, client_jar = oracle.fetch_jars("1.21.11", args.work)
    for path in args.probes:
        probe = os.path.splitext(os.path.basename(path))[0]
        with open(path) as f:
            dims = json.load(f)["dims"]
        root = os.path.join(args.work, f"run-{probe}-{args.seed}")
        shutil.rmtree(root, ignore_errors=True)
        world = os.path.join(root, "world")
        build_pack(client_jar, dims, world)
        with open(os.path.join(root, "eula.txt"), "w") as f:
            f.write("eula=true\n")
        props = {
            "level-seed": args.seed,
            "level-type": "minecraft:flat",
            "generator-settings": '{"layers":[],"biome":"minecraft:the_void"}',
            "generate-structures": "false",
            "online-mode": "false",
            "view-distance": "2",
            "simulation-distance": "2",
            "server-port": "25599",
            "spawn-protection": "0",
            "max-tick-time": "-1",
        }
        with open(os.path.join(root, "server.properties"), "w") as f:
            f.writelines(f"{k}={v}\n" for k, v in props.items())
        server = oracle.Server(server_jar, root)
        try:
            server.wait_for("Done (", 900)
            for name, d in dims.items():
                start = time.time()
                table = load(server, world, name, d)
                if table is None:
                    raise SystemExit(f"{name}: a chunk is missing")
                np.savez_compressed(os.path.join(args.out, f"{probe}-{name}-s{args.seed}.npz"), **table)
                counts = np.bincount(table["blocks"].ravel(), minlength=len(table["palette"]))
                print(probe, name, f"{time.time() - start:.0f}s", dict(zip(table["palette"].tolist(), counts.tolist())), flush=True)
        finally:
            server.stop()
            shutil.copy(os.path.join(root, "server.log"), os.path.join(args.out, f"{probe}-s{args.seed}.server.log"))
        shutil.rmtree(root)


if __name__ == "__main__":
    main()
