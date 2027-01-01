#!/usr/bin/env python3
"""Runs carver probes on the real 1.21.11 server, used as a black box (see ../../oracle.py).

One server start makes many dimensions. Each is solid stone with one biome whose list holds only the
carvers under test. Written per seed and dimension: the positions of all blocks that are not the stone
the world was filled with, OUT/<probe>/<seed>/<dimension>.npz with pos (n, 3) as x, y, z, state (n) and names.

Usage: probe.py --work DIR --out DIR --probe FILE.json --seeds 0 1 [--tag a]

Probe file: {"dims": {"<name>": {"carvers": [<configured carver>, ...], "radius": 8, "center": [0, 0],
"settings": {<noise settings overrides>}, "range": [<min y>, <height>], "density": <final density>, "fill": "minecraft:stone"}}}
or {"biomes": {"<biome>": [<configured carver>, ...]}, "source": <biome source>} in place of "carvers"."""
import argparse, json, os, shutil, sys, time, zipfile, zlib
import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
import oracle


def write(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        json.dump(value, f)


def build_pack(jar_path, world, dims):
    pack = os.path.join(world, "datapacks", "probe")
    data = os.path.join(pack, "data", "mako")
    with zipfile.ZipFile(jar_path) as jar:
        version = json.loads(jar.read("version.json"))["pack_version"]
        settings = json.loads(jar.read("data/minecraft/worldgen/noise_settings/overworld.json"))
        plains = json.loads(jar.read("data/minecraft/worldgen/biome/plains.json"))
        overworld = json.loads(jar.read("data/minecraft/dimension_type/overworld.json"))
    major, minor = version["data_major"], version.get("data_minor", 0)
    write(
        os.path.join(pack, "pack.mcmeta"),
        {"pack": {"description": "probe", "pack_format": major, "min_format": [major, minor], "max_format": [major, minor]}},
    )
    settings["aquifers_enabled"] = False
    settings["ore_veins_enabled"] = False
    settings["sea_level"] = -64
    settings["noise_router"] = {k: 0.0 for k in settings["noise_router"]}
    settings["noise_router"]["final_density"] = 1.0
    settings["spawn_target"] = []
    plains["features"] = []
    plains["spawners"] = {k: [] for k in plains.get("spawners", {})}
    for name, dim in dims.items():
        own = json.loads(json.dumps(settings))
        fill = dim.get("fill", "minecraft:stone")
        own["default_block"] = {"Name": fill} if isinstance(fill, str) else fill
        own["surface_rule"] = {"type": "minecraft:block", "result_state": dict(own["default_block"])}
        if "density" in dim:
            own["noise_router"]["final_density"] = dim["density"]
        own.update(dim.get("settings", {}))
        if "noise_router_temperature" in own:
            own["noise_router"]["temperature"] = own.pop("noise_router_temperature")
        kind = dim.get("type", "minecraft:overworld")
        if "range" in dim:
            low, size = dim["range"]
            own["noise"].update(min_y=low, height=size)
            write(os.path.join(data, "dimension_type", f"{name}.json"), dict(overworld, min_y=low, height=size, logical_height=size))
            kind = f"mako:{name}"
        write(os.path.join(data, "worldgen", "noise_settings", f"{name}.json"), own)
        biomes = dim.get("biomes") or {name: dim["carvers"]}
        for biome, carvers in biomes.items():
            ids = []
            for i, carver in enumerate(carvers):
                if isinstance(carver, dict):
                    write(os.path.join(data, "worldgen", "configured_carver", f"{biome}_{i}.json"), carver)
                    carver = f"mako:{biome}_{i}"
                ids.append(carver)
            write(os.path.join(data, "worldgen", "biome", f"{biome}.json"), dict(plains, carvers=ids))
        source = dim.get("source") or {"type": "minecraft:fixed", "biome": f"mako:{name}"}
        write(
            os.path.join(data, "dimension", f"{name}.json"),
            {
                "type": kind,
                "generator": {"type": "minecraft:noise", "settings": f"mako:{name}", "biome_source": source},
            },
        )


def chunks_of(dim):
    return oracle.area(tuple(dim.get("center", (0, 0))), dim.get("radius", 8))


def cost(dim):
    """Chunks of 384 blocks that a dimension keeps in memory."""
    return len(chunks_of(dim)) * dim.get("range", (0, 384))[1] // 384


def raw_full(region_dir, want):
    """Chunks stored with the full status, found without parsing the NBT."""
    done = set()
    if not os.path.isdir(region_dir):
        return done
    for name in os.listdir(region_dir):
        if not name.endswith(".mca"):
            continue
        _, rx, rz, _ = name.split(".")
        rx, rz = int(rx), int(rz)
        with open(os.path.join(region_dir, name), "rb") as f:
            data = f.read()
        for i in range(1024 if len(data) >= 8192 else 0):
            pos = (rx * 32 + i % 32, rz * 32 + i // 32)
            offset = int.from_bytes(data[i * 4 : i * 4 + 3], "big") * 4096
            if pos not in want or offset == 0:
                continue
            length = int.from_bytes(data[offset : offset + 4], "big")
            try:
                if b"minecraft:full" in zlib.decompress(data[offset + 5 : offset + 4 + length]):
                    done.add(pos)
            except zlib.error:
                pass
    return done


def section_array(section):
    states = section.get("block_states") or {}
    names = [oracle.state_string(e) for e in states.get("palette", [{"Name": "minecraft:air"}])]
    data = states.get("data")
    if not data or len(names) == 1:
        return np.zeros(4096, np.int64), names
    bits = max(4, (len(names) - 1).bit_length())
    words = np.array(data, np.uint64)
    shifts = np.arange(64 // bits, dtype=np.uint64) * np.uint64(bits)
    cells = (words[:, None] >> shifts) & np.uint64((1 << bits) - 1)
    return cells.reshape(-1)[:4096].astype(np.int64), names


def dump(region_dir, dim, path):
    """Blocks that are not the filling, and the biome of every 4 x 4 x 4 cell when the probe has several."""
    biomes = {}
    want = set(chunks_of(dim))
    fill = dim.get("fill", "minecraft:stone")
    keep = set(dim.get("ignore", [])) | {fill if isinstance(fill, str) else oracle.state_string(fill)}
    names, index, pos, state, seen = [], {}, [], [], 0
    for cx, cz, nbt in oracle.region_chunks(region_dir):
        if (cx, cz) not in want:
            continue
        seen += 1
        for section in nbt.get("sections", []):
            if "source" in dim and "biomes" in section:
                biomes[(cx, section["Y"], cz)] = [b.split(":")[1] for b in oracle.section_biomes(section)]
            if "block_states" not in section:
                continue
            cells, local = section_array(section)
            if all(n in keep for n in local):
                continue
            for n in local:
                if n not in index:
                    index[n] = len(names)
                    names.append(n)
            drop = np.array([n in keep for n in local])
            at = np.nonzero(~drop[cells])[0]
            pos.append(np.stack([cx * 16 + (at & 15), section["Y"] * 16 + (at >> 8), cz * 16 + ((at >> 4) & 15)], 1))
            state.append(np.array([index[n] for n in local])[cells[at]])
    if seen != len(want):
        raise SystemExit(f"{path}: {seen} of {len(want)} chunks")
    pos = np.concatenate(pos).astype(np.int32) if pos else np.zeros((0, 3), np.int32)
    state = np.concatenate(state).astype(np.uint8) if state else np.zeros(0, np.uint8)
    more = {}
    if biomes:
        known = sorted({b for cells in biomes.values() for b in cells})
        more = {
            "biome_at": np.array(list(biomes), np.int32),
            "biome": np.array([[known.index(b) for b in cells] for cells in biomes.values()], np.uint8),
            "biome_names": np.array(known, dtype=str),
        }
    order = np.lexsort((pos[:, 1], pos[:, 2], pos[:, 0]))
    np.savez_compressed(path, pos=pos[order], state=state[order], names=np.array(names, dtype=str), **more)
    return len(pos)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--probe", required=True)
    ap.add_argument("--seeds", nargs="+", required=True)
    ap.add_argument("--tag", default="")
    args = ap.parse_args()
    work = os.path.abspath(args.work)
    server_jar, client_jar = oracle.fetch_jars("1.21.11", work)
    with open(args.probe) as f:
        dims = json.load(f)["dims"]
    name = os.path.splitext(os.path.basename(args.probe))[0] + args.tag
    for seed in args.seeds:
        out = os.path.join(args.out, name, seed)
        os.makedirs(out, exist_ok=True)
        root = os.path.join(work, f"run-{name}-{seed}")
        shutil.rmtree(root, ignore_errors=True)
        world = os.path.join(root, "world")
        os.makedirs(world)
        build_pack(client_jar, world, dims)
        with open(os.path.join(root, "eula.txt"), "w") as f:
            f.write("eula=true\n")
        props = {
            "level-seed": seed, "level-name": "world", "level-type": "minecraft:flat", "generate-structures": "false",
            "online-mode": "false", "view-distance": "2", "simulation-distance": "2", "server-port": "25599",
            "enable-rcon": "false", "sync-chunk-writes": "false", "max-tick-time": "-1", "allow-nether": "false",
        }
        with open(os.path.join(root, "server.properties"), "w") as f:
            f.writelines(f"{k}={v}\n" for k, v in props.items())
        started = time.time()
        server = oracle.Server(server_jar, root, heap="10G")
        try:
            server.wait_for("Done (", 900)
            print(f"{seed}: started after {time.time() - started:.0f} s", flush=True)
            todo = list(dims)
            while todo:
                batch, room = [], 1600
                while todo and (not batch or room >= cost(dims[todo[0]])):
                    room -= cost(dims[todo[0]])
                    batch.append(todo.pop(0))
                for d in batch:
                    want = chunks_of(dims[d])
                    for tx, tz in sorted({(cx >> 4, cz >> 4) for cx, cz in want}):
                        xs = [cx for cx, cz in want if (cx >> 4, cz >> 4) == (tx, tz)]
                        zs = [cz for cx, cz in want if (cx >> 4, cz >> 4) == (tx, tz)]
                        server.send(
                            f"execute in mako:{d} run forceload add "
                            f"{min(xs) * 16} {min(zs) * 16} {max(xs) * 16 + 15} {max(zs) * 16 + 15}"
                        )
                end = time.time() + 1800
                left = list(batch)
                while left:
                    time.sleep(4)
                    server.send("save-all flush")
                    server.wait_for("Saved the game", 900)
                    for d in list(left):
                        want = set(chunks_of(dims[d]))
                        if len(raw_full(os.path.join(world, "dimensions", "mako", d, "region"), want)) == len(want):
                            left.remove(d)
                            server.send(f"execute in mako:{d} run forceload remove all")
                    if time.time() > end:
                        raise SystemExit(f"{left} never reached full status")
                print(f"{seed}: {len(todo)} dimensions left after {time.time() - started:.0f} s", flush=True)
        finally:
            server.stop()
            shutil.copy(os.path.join(root, "server.log"), os.path.join(out, "server.log"))
        for d in dims:
            n = dump(os.path.join(world, "dimensions", "mako", d, "region"), dims[d], os.path.join(out, d + ".npz"))
            print(f"{seed} {d}: {n} blocks", flush=True)
        shutil.rmtree(root)


if __name__ == "__main__":
    main()
