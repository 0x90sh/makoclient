#!/usr/bin/env python3
"""Measuring worlds for the aquifers of 1.21.11: many dimensions in one run of the real server.

Usage: probe.py --work DIR --out DIR --job NAME

`probes.py` says which worlds a job has. A world is a seed, whether ticks are frozen, and a list of
dimensions; each dimension is the jar's own overworld noise settings with some entries replaced by
constants or simple noises of ours. For each dimension the blocks of every saved chunk that has its
noise are written to OUT/<world>/<dimension>.npz: `chunks` (x, z, 1 if full), `palette`, `min_y`,
`blocks` (chunk, y, z, x). Nothing from the jar is written.
"""

import argparse
import json
import os
import shutil
import struct
import sys
import time
import zipfile
import zlib
from concurrent.futures import ProcessPoolExecutor

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.dirname(HERE)]
import oracle  # noqa: E402
import probes  # noqa: E402

NS = "mako"
EARLY = {"minecraft:empty", "minecraft:structure_starts", "minecraft:structure_references", "minecraft:biomes"}


def entry(router, word):
    """The router key that holds `word`; the names are read from the jar's file."""
    if word in router:
        return word
    keys = [k for k in router if word in k]
    if len(keys) != 1:
        raise SystemExit(f"router entry {word!r}: {keys} of {sorted(router)}")
    return keys[0]


def write_json(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        json.dump(value, f)


def build_pack(client_jar, world_dir, world):
    pack = os.path.join(world_dir, "datapacks", "probe")
    data = os.path.join(pack, "data", NS)
    with zipfile.ZipFile(client_jar) as jar:
        version = json.loads(jar.read("version.json"))["pack_version"]
        base = json.loads(jar.read("data/minecraft/worldgen/noise_settings/overworld.json"))
        kind = json.loads(jar.read("data/minecraft/dimension_type/overworld.json"))
        biome = json.loads(jar.read("data/minecraft/worldgen/biome/plains.json"))
    biome["carvers"], biome["features"] = [], []
    write_json(os.path.join(data, "worldgen/biome/bare.json"), biome)
    print("settings keys", sorted(base), "router keys", sorted(base["noise_router"]), flush=True)
    print("sea level", base["sea_level"], "noise", base["noise"], "fluid", base["default_fluid"], flush=True)
    noises = {}
    for name, dim in world["dims"].items():
        settings = json.loads(json.dumps(base))
        settings["ore_veins_enabled"] = False
        settings["surface_rule"] = {"type": "minecraft:block", "result_state": settings["default_block"]}
        for k, v in dim.get("settings", {}).items():
            if k not in settings:
                raise SystemExit(f"no settings key {k}")
            settings[k] = v
        low, height = dim.get("y", (-64, 384))
        settings["noise"]["min_y"], settings["noise"]["height"] = low, height
        router = settings["noise_router"]
        if dim.get("zero", True):
            for k in router:
                router[k] = 0.0
        for k, v in dim.get("router", {}).items():
            router[entry(router, k)] = v
        noises.update(dim.get("noises", {}))
        write_json(os.path.join(data, f"worldgen/noise_settings/{name}.json"), settings)
        type_name = f"h{low + 4096}_{height}"
        write_json(
            os.path.join(data, f"dimension_type/{type_name}.json"),
            dict(kind, min_y=low, height=height, logical_height=height),
        )
        write_json(
            os.path.join(data, f"dimension/{name}.json"),
            {
                "type": f"{NS}:{type_name}",
                "generator": {
                    "type": "minecraft:noise",
                    "settings": f"{NS}:{name}",
                    "biome_source": {"type": "minecraft:fixed", "biome": f"{NS}:bare"},
                },
            },
        )
    for name, params in noises.items():
        write_json(os.path.join(data, f"worldgen/noise/{name}.json"), params)
    major, minor = version["data_major"], version.get("data_minor", 0)
    write_json(
        os.path.join(pack, "pack.mcmeta"),
        {"pack": {"description": "probe", "pack_format": major, "min_format": [major, minor], "max_format": [major, minor]}},
    )


def region_dir(world_dir, dim):
    return os.path.join(world_dir, "dimensions", NS, dim, "region")


def fast_indices(section):
    states = section.get("block_states") or {}
    palette = [oracle.state_string(e) for e in states.get("palette", [{"Name": "minecraft:air"}])]
    data = states.get("data")
    if not data or len(palette) == 1:
        return None, palette
    bits = max(4, (len(palette) - 1).bit_length())
    per = 64 // bits
    words = np.array(data, dtype=np.uint64)
    shifts = (np.arange(per, dtype=np.uint64) * np.uint64(bits))[None, :]
    out = (words[:, None] >> shifts) & np.uint64((1 << bits) - 1)
    return out.reshape(-1)[:4096].astype(np.uint16), palette


def dump(job):
    source, low, height, out = job
    chunks, palette, body, index = [], [], [], {}
    for cx, cz, nbt in oracle.region_chunks(source):
        status = nbt.get("Status")
        if status in EARLY:
            continue
        blocks = np.zeros((height, 16, 16), dtype=np.uint16)
        sections = {s["Y"]: s for s in nbt.get("sections", [])}
        for i in range(height // 16):
            section = sections.get(low // 16 + i, {})
            cells, local = fast_indices(section)
            ids = []
            for s in local:
                if s not in index:
                    index[s] = len(palette)
                    palette.append(s)
                ids.append(index[s])
            ids = np.array(ids, dtype=np.uint16)
            part = np.full(4096, ids[0]) if cells is None else ids[cells]
            blocks[i * 16 : i * 16 + 16] = part.reshape(16, 16, 16)
        chunks.append((cx, cz, int(status == "minecraft:full")))
        body.append(blocks)
    order = sorted(range(len(chunks)), key=lambda i: chunks[i])
    body = np.stack([body[i] for i in order])
    if len(palette) < 256:
        body = body.astype(np.uint8)
    np.savez_compressed(out, chunks=np.array([chunks[i] for i in order]), palette=np.array(palette), min_y=low, blocks=body)
    counts = np.bincount(body.reshape(-1), minlength=len(palette))
    top = sorted(zip(counts.tolist(), palette), reverse=True)[:6]
    return f"{os.path.basename(out)}: {len(chunks)} chunks, {sum(c[2] for c in chunks)} full, {len(palette)} states, {top}"


def quick_full(source, want):
    done = set()
    by_region = {}
    for cx, cz in want:
        by_region.setdefault((cx >> 5, cz >> 5), []).append((cx, cz))
    for (rx, rz), members in by_region.items():
        try:
            with open(os.path.join(source, f"r.{rx}.{rz}.mca"), "rb") as f:
                head = f.read(4096)
                for cx, cz in members:
                    i = (cx & 31) + (cz & 31) * 32
                    loc = struct.unpack(">I", head[i * 4 : i * 4 + 4])[0]
                    if not loc:
                        continue
                    f.seek((loc >> 8) * 4096)
                    length, _ = struct.unpack(">IB", f.read(5))
                    if b"\x08\x00\x06Status\x00\x0eminecraft:full" in zlib.decompress(f.read(length - 1)):
                        done.add((cx, cz))
        except (OSError, struct.error, zlib.error):
            pass
    return done


def run_world(jars, work, out, name, world):
    server_jar, client_jar = jars
    root = os.path.join(work, f"run-{name}")
    shutil.rmtree(root, ignore_errors=True)
    world_dir = os.path.join(root, "world")
    os.makedirs(world_dir)
    build_pack(client_jar, world_dir, world)
    with open(os.path.join(root, "eula.txt"), "w") as f:
        f.write("eula=true\n")
    props = {
        "level-seed": str(world["seed"]),
        "level-name": "world",
        "level-type": "minecraft:flat",
        "generate-structures": "false",
        "online-mode": "false",
        "spawn-protection": "0",
        "view-distance": "2",
        "simulation-distance": "2",
        "server-port": "25599",
        "enable-rcon": "false",
        "max-tick-time": "-1",
        "pause-when-empty-seconds": "-1",
    }
    with open(os.path.join(root, "server.properties"), "w") as f:
        f.writelines(f"{k}={v}\n" for k, v in props.items())
    dest = os.path.join(out, name)
    os.makedirs(dest, exist_ok=True)
    server = oracle.Server(server_jar, root, "10G")
    t0 = time.time()
    try:
        server.wait_for("Done (", 900)
        print(f"{name}: started after {time.time() - t0:.0f} s", flush=True)
        if world.get("freeze", True):
            server.send("tick freeze")
        dims = list(world["dims"].items())
        size = world.get("batch", 8)
        with ProcessPoolExecutor(4) as pool:
            for start in range(0, len(dims), size):
                batch = dims[start : start + size]
                open_dims = {}
                for dim, spec in batch:
                    want = set(map(tuple, spec["chunks"]))
                    open_dims[dim] = want
                    rows = {}
                    for cx, cz in want:
                        rows.setdefault(cz, set()).add(cx)
                    for cz, xs in sorted(rows.items()):
                        xs = sorted(xs)
                        while xs:
                            n = 1
                            while n < len(xs) and xs[n] == xs[0] + n:
                                n += 1
                            server.send(
                                f"execute in {NS}:{dim} run forceload add {xs[0] * 16} {cz * 16} {xs[n - 1] * 16 + 15} {cz * 16 + 15}"
                            )
                            xs = xs[n:]
                end = time.time() + 5400
                while open_dims:
                    time.sleep(3)
                    server.send("save-all flush")
                    server.wait_for("Saved the game", 5400)
                    for dim in list(open_dims):
                        if quick_full(region_dir(world_dir, dim), open_dims[dim]) == open_dims[dim]:
                            del open_dims[dim]
                    if time.time() > end:
                        raise SystemExit(f"never full: {sorted(open_dims)}")
                time.sleep(world.get("linger", 0))
                if world.get("linger"):
                    server.send("save-all flush")
                    server.wait_for("Saved the game", 5400)
                jobs = []
                for dim, spec in batch:
                    low, height = spec.get("y", (-64, 384))
                    jobs.append((region_dir(world_dir, dim), low, height, os.path.join(dest, dim + ".npz")))
                for line in pool.map(dump, jobs):
                    print(f"  {name} {time.time() - t0:.0f} s {line}", flush=True)
                for dim, _ in batch:
                    server.send(f"execute in {NS}:{dim} run forceload remove all")
    finally:
        server.stop()
        shutil.copy(os.path.join(root, "server.log"), os.path.join(out, f"{name}-{next(iter(world['dims']))}.server.log"))
    shutil.rmtree(root, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--job", required=True)
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    jars = oracle.fetch_jars("1.21.11", args.work)
    for name, world in probes.JOBS[args.job]().items():
        # A fresh server for each group of dimensions: one server never gives all memory back.
        dims, size = list(world["dims"].items()), world.get("batch", 8)
        for i in range(0, len(dims), size):
            run_world(jars, args.work, args.out, name, dict(world, dims=dict(dims[i : i + size])))


if __name__ == "__main__":
    main()
