#!/usr/bin/env python3
"""Asks the real 1.21.11 server about Nether portals, as a black box (no game code is read).

    python3 -I tools/server-probe/nether.py --work DIR --out DIR [--parts frames break travel search create player]

Starts the dedicated server with a data pack that makes the Overworld, the Nether and the End empty, builds small
scenes in it, and writes what came out as JSON:

  frames   which obsidian frames a fire turns into a portal (FRAMES, and random ones from a fixed seed)
  break    which portal blocks stay when a block beside them changes
  travel   which entities travel, when, where they come out, and how long until they can go back
  search   which of several portals on the other side is taken
  create   where a portal is built when there is none, and what of the ground is changed
  player   the same for a player in every game mode, with every packet the client gets

Every scene is made by this script; nothing of the game's own data is written. The server and its jars come from
Mojang's version manifest (tools/worldgen-oracle/oracle.py), the packet numbers from crates/mako-protocol.
"""

import argparse
import importlib.util
import itertools
import json
import os
import random
import shutil
import socket
import struct
import subprocess
import sys
import threading
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))


def load(name, *path):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, "..", *path))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = load("oracle", "worldgen-oracle", "oracle.py")
guests = load("lan_guest", "lan-guest.py")

OVER, NETHER, END = "minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"
FOLDERS = {OVER: "region", NETHER: "DIM-1/region", END: "DIM1/region"}
O, AIR, FIRE = "obsidian", "air", "fire"
PX, PZ = "nether_portal[axis=x]", "nether_portal[axis=z]"
PORT, RCON = 25599, 25598
GROUP = 4000


class Rcon:
    """https://minecraft.wiki/w/RCON"""

    def __init__(self, port, password):
        self.port, self.password = port, password
        self.connect()

    def connect(self):
        self.sock = socket.create_connection(("127.0.0.1", self.port), timeout=600)
        self.number = 0
        self.packet(3, self.password)

    def packet(self, kind, text):
        self.number += 1
        body = struct.pack("<ii", self.number, kind) + text.encode() + b"\0\0"
        self.sock.sendall(struct.pack("<i", len(body)) + body)
        return self.answer()

    def exactly(self, size):
        out = b""
        while len(out) < size:
            part = self.sock.recv(size - len(out))
            if not part:
                raise SystemExit("rcon closed")
            out += part
        return out

    def answer(self):
        size = struct.unpack("<i", self.exactly(4))[0]
        return self.exactly(size)[8:-2].decode("utf-8", "replace")

    def __call__(self, command):
        return self.packet(2, command)

    def again(self, command):
        """For commands that may run twice: the server sometimes closes the connection after thousands of them."""
        for _ in range(3):
            try:
                return self(command)
            except (SystemExit, OSError) as error:
                print(f"rcon: {error}, connecting again", flush=True)
                self.connect()
        raise SystemExit("rcon is gone")


class Server(oracle.Server):
    """The same with more memory: every chunk that is kept loaded brings a wide ring of half-made ones."""

    def __init__(self, jar, root):
        popen = subprocess.Popen
        try:
            subprocess.Popen = lambda args, **more: popen([a.replace("-Xmx3G", "-Xmx12G") for a in args], **more)
            super().__init__(jar, root)
        finally:
            subprocess.Popen = popen


class Probe:
    def __init__(self, work, out):
        self.work, self.out = work, out
        self.root = os.path.join(work, "server")
        self.world = os.path.join(self.root, "world")
        self.functions = {}
        self.jars = oracle.fetch_jars("1.21.11", work)

    # ------------------------------------------------------------ server

    def function(self, name, lines):
        self.functions[name] = lines
        return name

    def start(self):
        if os.path.exists(self.root):
            shutil.rmtree(self.root)
        pack = os.path.join(self.world, "datapacks", "probe")
        with zipfile.ZipFile(self.jars[1]) as jar:
            version = json.loads(jar.read("version.json"))["pack_version"]
            preset = json.loads(jar.read("data/minecraft/worldgen/world_preset/normal.json"))
        for dimension, biome in ((OVER, "the_void"), (NETHER, "nether_wastes"), (END, "the_end")):
            preset["dimensions"][dimension]["generator"] = {
                "type": "minecraft:flat",
                "settings": {
                    "biome": f"minecraft:{biome}", "features": False, "lakes": False,
                    "layers": [{"block": "minecraft:air", "height": 1}], "structure_overrides": [],
                },
            }
        number = [version["data_major"], version.get("data_minor", 0)]
        files = {
            "pack.mcmeta": json.dumps({"pack": {"description": "probe", "min_format": number, "max_format": number}}),
            "data/minecraft/worldgen/world_preset/normal.json": json.dumps(preset),
            "data/minecraft/tags/function/tick.json": json.dumps({"values": ["p:tick"]}),
        }
        for name, lines in self.functions.items():
            files[f"data/p/function/{name}.mcfunction"] = "\n".join(lines) + "\n"
        for name, text in files.items():
            path = os.path.join(pack, name)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as f:
                f.write(text)
        with open(os.path.join(self.root, "eula.txt"), "w") as f:
            f.write("eula=true\n")
        properties = {
            "level-seed": "0", "level-name": "world", "level-type": "minecraft:normal", "generate-structures": "false",
            "online-mode": "false", "spawn-protection": "0", "view-distance": "4", "simulation-distance": "4",
            "server-port": str(PORT), "enable-rcon": "true", "rcon.port": str(RCON), "rcon.password": "probe",
            "broadcast-rcon-to-ops": "false", "function-permission-level": "4", "max-tick-time": "-1",
            "network-compression-threshold": "-1", "allow-flight": "true", "gamemode": "survival",
            "spawn-monsters": "true", "difficulty": "normal", "sync-chunk-writes": "false",
        }
        with open(os.path.join(self.root, "server.properties"), "w") as f:
            f.writelines(f"{k}={v}\n" for k, v in properties.items())
        self.server = Server(os.path.abspath(self.jars[0]), self.root)
        self.server.wait_for("Done (", 600)
        for _ in range(60):
            try:
                self.run = Rcon(RCON, "probe")
                break
            except OSError:
                time.sleep(1)
        for rule in ("spawn_mobs", "random_tick_speed"):
            print(rule, self.run(f"gamerule minecraft:{rule} {'0' if 'speed' in rule else 'false'}"), flush=True)
        self.run("scoreboard objectives add n dummy")
        self.run("scoreboard players set #t n 0")
        self.run("worldborder set 59999968")

    def stop(self):
        self.server.stop()
        shutil.copy(os.path.join(self.root, "server.log"), os.path.join(self.out, "server.log"))

    def call(self, name):
        answer = self.run(f"function p:{name}")
        if "Executed" not in answer and "unning" not in answer:
            print(f"function {name}: {answer}", flush=True)

    def groups(self, name, lines):
        """Splits many commands over several functions; `call_groups` runs them."""
        parts = [lines[i : i + GROUP] for i in range(0, len(lines), GROUP)] or [[]]
        return [self.function(f"{name}{i}", part) for i, part in enumerate(parts)]

    def loader(self, name, wanted):
        """Loads chunks ({dimension: {(cx, cz)}}) for as long as `unload` is not called."""
        wanted = {dimension: sorted(set(chunks)) for dimension, chunks in wanted.items()}
        add = self.groups(f"{name}_load", [
            f"execute in {dimension} run forceload add {cx * 16} {cz * 16}"
            for dimension, chunks in wanted.items() for cx, cz in chunks
        ])
        look = self.groups(f"{name}_wait", [
            f"execute in {dimension} unless loaded {cx * 16} 0 {cz * 16} run scoreboard players add #miss n 1"
            for dimension, chunks in wanted.items() for cx, cz in chunks
        ])

        def load():
            for function in add:
                self.call(function)
            for _ in range(600):
                self.run("scoreboard players set #miss n 0")
                for function in look:
                    self.call(function)
                missing = self.score("#miss")
                if not missing:
                    return
                time.sleep(1)
            raise SystemExit(f"{missing} chunks do not load")

        return load

    def unload(self, dimension):
        self.run(f"execute in {dimension} run forceload remove all")

    def ticks(self, count):
        """Lets `count` ticks go by as fast as the server can."""
        end = self.now() + count
        self.run(f"tick sprint {count}")
        while self.now() < end:
            time.sleep(0.1)

    def now(self):
        return self.score("#t")

    def score(self, name):
        return int(self.run.again(f"scoreboard players get {name} n").split(" has ")[1].split()[0])

    def blocks(self, dimension, chunks):
        """{(cx, cz): {section y: (indices, palette)}} of the saved world, without empty sections."""
        self.run("save-all flush")
        wanted = set(chunks)
        out = {}
        # Only the region files that hold them: there are hundreds after a while.
        few = os.path.join(self.work, "regions")
        shutil.rmtree(few, ignore_errors=True)
        os.makedirs(few)
        for name in {f"r.{cx >> 5}.{cz >> 5}.mca" for cx, cz in wanted}:
            path = os.path.join(self.world, FOLDERS[dimension], name)
            if os.path.exists(path):
                os.symlink(os.path.abspath(path), os.path.join(few, name))
        for cx, cz, nbt in oracle.region_chunks(few):
            if (cx, cz) not in wanted:
                continue
            sections = {}
            for section in nbt.get("sections", []):
                indices, palette = oracle.section_indices(section)
                if palette != ["minecraft:air"]:
                    sections[section["Y"]] = (indices, [p.removeprefix("minecraft:") for p in palette])
            out[(cx, cz)] = sections
        if len(out) != len(wanted):
            print(f"{len(wanted) - len(out)} chunks of {dimension} are not in the files", flush=True)
        return out

    def storage(self, name):
        import gzip

        self.run("save-all flush")
        folder = os.path.join(self.world, "data")
        path = os.path.join(folder, "command_storage_p.dat")
        if not os.path.exists(path):
            print("no storage file, but:", [os.path.join(d, f) for d, _, files in os.walk(folder) for f in files], flush=True)
            return {}
        with gzip.open(path) as f:
            return oracle.read_nbt(f.read())["data"]["contents"].get(name, {})

    def write(self, name, value):
        with open(os.path.join(self.out, name + ".json"), "w") as f:
            json.dump(value, f, separators=(",", ":"))
        print(f"{name}: {len(value)}", flush=True)


def non_air(found, low, high):
    """Every block in the box that is not air, as {(x, y, z): state}."""
    out = {}
    for cx in range(low[0] >> 4, (high[0] >> 4) + 1):
        for cz in range(low[2] >> 4, (high[2] >> 4) + 1):
            for sy, (indices, palette) in found.get((cx, cz), {}).items():
                for i, index in enumerate(indices):
                    state = palette[index]
                    if state == "air":
                        continue
                    at = (cx * 16 + (i & 15), sy * 16 + (i >> 8), cz * 16 + (i >> 4 & 15))
                    if all(a <= v <= b for a, v, b in zip(low, at, high)):
                        out[at] = state
    return out


# ------------------------------------------------------------------ scenes of blocks: frames and breaking


def frame(w, h, axis="x", corners=False, inside=None):
    """An obsidian frame around an opening of w x h whose lowest corner is at 1 1 0 (0 1 1 for axis z)."""
    cells = {}
    for a in range(w + 2):
        for y in range(h + 2):
            edge = (a in (0, w + 1)) + (y in (0, h + 1))
            if edge == 1 or (edge == 2 and corners):
                cells[(a, y)] = O
            elif edge == 0 and inside:
                cells[(a, y)] = inside
    return {at(axis, a, y): state for (a, y), state in cells.items()}


def at(axis, a, y, front=0):
    return (a, y, front) if axis == "x" else (front, y, a)


def scene(name, blocks, act, dimension=OVER, **more):
    return {"name": name, "dimension": dimension, "blocks": blocks, "act": act, **more}


def frame_scenes():
    out = []
    sizes = (1, 2, 3, 4, 20, 21, 22)
    for axis in "xz":
        for w, h in itertools.product(sizes, sizes):
            out.append(scene(f"size {w}x{h} {axis}", frame(w, h, axis), [(at(axis, 1, 1), FIRE)], axis=axis))
    for axis, w, h in (("x", 4, 5), ("z", 3, 4)):
        for a, y in itertools.product(range(1, w + 1), range(1, h + 1)):
            out.append(scene(f"fire at {a} {y} {axis}", frame(w, h, axis), [(at(axis, a, y), FIRE)], axis=axis))
    for h, y in ((21, 21), (21, 11), (22, 22), (22, 11)):
        out.append(scene(f"fire at 2 {y} of 2x{h}", frame(2, h), [(at("x", 2, y), FIRE)], axis="x"))
    for a in (1, 11, 21, 22):
        for w in (21, 22):
            if a <= w:
                out.append(scene(f"fire at {a} 1 of {w}x3", frame(w, 3), [(at("x", a, 1), FIRE)], axis="x"))
    for corners in (False, True):
        out.append(scene(f"corners {corners}", frame(2, 3, corners=corners), [((1, 1, 0), FIRE)], axis="x"))
    for hole in sorted(frame(2, 3, corners=True)):
        for state in (AIR, "crying_obsidian", "stone"):
            cells = frame(2, 3, corners=True)
            cells[hole] = state
            out.append(scene(f"frame {hole} {state}", cells, [((1, 1, 0), FIRE)], axis="x"))
    contents = (
        "cave_air", "void_air", FIRE, "soul_fire", "water[level=0]", "water[level=8]", "lava[level=0]", "torch",
        "redstone_torch", "short_grass", "tall_grass[half=lower]", "snow[layers=1]", "vine[north=true]", PX, PZ,
        "stone", "glass", "light[level=15]", "light[level=15,waterlogged=true]", "structure_void", "tripwire",
        "cobweb", "powder_snow", "bubble_column", "stone_button[face=wall,facing=south]", "ladder", "barrier",
        "redstone_wire", "rail", "white_carpet", "dead_bush", "crimson_roots", "seagrass", "kelp",
        "sculk_vein[down=true]", "glow_lichen[down=true]", "pink_petals", "end_portal", "end_gateway",
        "moving_piston", "scaffolding", "azalea", "nether_sprouts", "small_dripleaf", "hanging_roots", "cobblestone_wall",
    )
    for state in contents:
        for cell in ((2, 1, 0), (1, 3, 0), (2, 2, 0)):
            cells = {**frame(2, 3), cell: state}
            out.append(scene(f"inside {cell} {state}", cells, [((1, 1, 0), FIRE)], axis="x"))
    for state in ("soul_fire", "lava[level=0]", "campfire", PX, PZ, "torch"):
        out.append(scene(f"act {state}", frame(2, 3), [((1, 1, 0), state)], axis="x"))
    for spot in ((1, 1, 1), (1, 1, -1), (1, 5, 0), (0, 5, 0), (1, 0, 0), (3, 1, 0)):
        out.append(scene(f"fire outside {spot}", frame(2, 3), [(spot, FIRE)], axis="x"))
    # Two frames around the same fire, with both, one or the other complete.
    for hole in (None, "x", "z"):
        for wx, wz, ax, az in ((2, 2, 1, 1), (2, 3, 1, 2), (4, 2, 3, 2), (21, 2, 7, 1)):
            cells = {}
            for axis, w, a in (("x", wx, ax), ("z", wz, az)):
                for (x, y, z), state in frame(w, 3, axis).items():
                    spot = (x - a, y, z) if axis == "x" else (x, y, z - a)
                    if not (axis == hole and y == 2 and spot[0 if axis == "x" else 2] < 0):
                        cells[spot] = state
            # The side of one frame must not stand in the opening of the other.
            out.append(scene(f"cross {wx} {wz} {ax} {az} without {hole}", cells, [((0, 1, 0), FIRE)], low=(-22, 0, -22)))
    for dimension in (NETHER, END):
        for axis in "xz":
            out.append(scene(f"{dimension} {axis}", frame(2, 3, axis), [(at(axis, 1, 1), FIRE)], dimension, axis=axis))
    for axis in "xz":
        # A dispenser lights it from the front, with the two things a player uses too.
        for item in ("flint_and_steel", "fire_charge"):
            facing = "north" if axis == "x" else "west"
            cells = {**frame(2, 3, axis), at(axis, 1, 1, 1): f'dispenser[facing={facing}]{{Items:[{{Slot:0b,id:"{item}",count:1}}]}}'}
            out.append(scene(f"dispenser {item} {axis}", cells, [(at(axis, 1, 1, 2), "redstone_block")], axis=axis))
    dice = random.Random(1211)
    mix = (AIR, AIR, O, O, "stone", FIRE, PX, PZ, "crying_obsidian", "soul_fire")
    for number in range(700):
        axis, w, h = dice.choice("xz"), dice.randint(1, 5), dice.randint(2, 6)
        cells = {(a, y): s for a in range(w + 2) for y in range(h + 2) for s in [O if a in (0, w + 1) or y in (0, h + 1) else AIR]}
        for _ in range(dice.choice((0, 1, 1, 2, 2, 3, 5, 8))):
            cells[(dice.randrange(w + 2), dice.randrange(h + 2))] = dice.choice(mix)
        fire = (dice.randint(1, w), dice.choice((1, 1, 1, dice.randint(1, h))))
        cells[fire] = AIR
        blocks = {at(axis, a, y): s for (a, y), s in cells.items() if s != AIR}
        out.append(scene(f"random {number}", blocks, [(at(axis, *fire), FIRE)], axis=axis))
    return out


def break_scenes():
    out = []
    steps = ((1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1))
    for axis, portal in (("x", PX), ("z", PZ)):
        lit = frame(2, 3, axis, corners=True, inside=portal)
        for cell in sorted(lit):
            for state in (AIR, "stone", "crying_obsidian", "water[level=0]", O):
                if lit[cell] != state:
                    out.append(scene(f"{axis} {cell} {state}", lit, [(cell, state)], axis=axis))
        for cell in sorted(lit):
            for front in (1, -1):
                spot = tuple(c + d * front for c, d in zip(cell, (0, 0, 1) if axis == "x" else (1, 0, 0)))
                out.append(scene(f"{axis} beside {cell} {front}", lit, [(spot, "stone")], axis=axis))
        for step in steps:
            for state in ("stone", O, portal, "torch", "glass"):
                out.append(scene(f"{axis} alone {step} {state}", {(3, 3, 3): portal}, [(tuple(3 + d for d in step), state)], axis=axis))
        other = PZ if axis == "x" else PX
        for cell in ((1, 1), (2, 2), (1, 3)):
            out.append(scene(f"{axis} turned {cell}", lit, [(at(axis, *cell), other)], axis=axis))
        big = frame(4, 5, axis, inside=portal)
        for cell in ((1, 1), (2, 3), (4, 5), (0, 3), (3, 0)):
            out.append(scene(f"{axis} big {cell}", big, [(at(axis, *cell), AIR)], axis=axis))
        for w, h in ((1, 3), (2, 2), (21, 3), (22, 3), (2, 21), (2, 22), (1, 1)):
            cells = frame(w, h, axis, inside=portal)
            out.append(scene(f"{axis} size {w}x{h} top", cells, [(at(axis, 1, h + 1), "stone"), (at(axis, 1, h + 1), O)], axis=axis))
            out.append(scene(f"{axis} size {w}x{h} side", cells, [(at(axis, 1, 1, 1), "stone")], axis=axis))
            out.append(scene(f"{axis} size {w}x{h} same", cells, [(at(axis, 0, 1), "crying_obsidian")], axis=axis))
    dice = random.Random(2112)
    for number in range(700):
        axis = dice.choice("xz")
        portal, other = (PX, PZ) if axis == "x" else (PZ, PX)
        w, h = dice.randint(1, 4), dice.randint(2, 5)
        cells = {(a, y): O if a in (0, w + 1) or y in (0, h + 1) else portal for a in range(w + 2) for y in range(h + 2)}
        for _ in range(dice.choice((0, 1, 1, 2, 3, 5))):
            cells[(dice.randrange(w + 2), dice.randrange(h + 2))] = dice.choice((AIR, O, portal, "stone", other, FIRE))
        spot = (dice.randrange(w + 2), dice.randrange(h + 2))
        now = cells.get(spot, AIR)
        state = dice.choice([s for s in (AIR, "stone", O, portal) if s != now])
        blocks = {at(axis, a, y): s for (a, y), s in cells.items() if s != AIR}
        out.append(scene(f"random {number}", blocks, [(at(axis, *spot), state)], axis=axis))
    return out


def block_scenes(probe, name, scenes, height):
    """Builds all scenes without block updates, freezes the world, does what each says, and looks twice."""
    per_row = 32
    for i, one in enumerate(scenes):
        low = one.get("low", (-2, 0, -2))
        one["at"] = ((i % per_row) * 48 + 16 - low[0], height, (i // per_row) * 48 + 16 - low[2])
    build, act = [], []
    for one in scenes:
        x0, y0, z0 = one["at"]
        into = f"execute in {one['dimension']} run setblock"
        for (x, y, z), state in one["blocks"].items():
            if state != AIR:
                build.append(f"{into} {x0 + x} {y0 + y} {z0 + z} minecraft:{state} strict")
        for (x, y, z), state in one["act"]:
            act.append(f"{into} {x0 + x} {y0 + y} {z0 + z} minecraft:{state}")
    build, act = probe.groups(f"{name}_build", build), probe.groups(f"{name}_act", act)

    def box(one):
        low = one.get("low", (-2, 0, -2))
        x0, y0, z0 = one["at"]
        return (x0 + low[0], y0 - 1, z0 + low[2]), (x0 + 25, y0 + 25, z0 + 25)

    def chunks(dimension):
        out = set()
        for one in scenes:
            if one["dimension"] == dimension:
                low, high = box(one)
                out |= set(itertools.product(range(low[0] >> 4, (high[0] >> 4) + 1), range(low[2] >> 4, (high[2] >> 4) + 1)))
        return out

    load = probe.loader(name, {dimension: chunks(dimension) for dimension in (OVER, NETHER, END)})

    def look(key):
        for dimension in (OVER, NETHER, END):
            found = probe.blocks(dimension, chunks(dimension))
            for one in scenes:
                if one["dimension"] == dimension:
                    x0, y0, z0 = one["at"]
                    one[key] = {f"{x - x0} {y - y0} {z - z0}": s for (x, y, z), s in non_air(found, *box(one)).items()}

    def measure():
        load()
        probe.run("tick freeze")
        for function in build:
            probe.call(function)
        look("before")
        for function in act:
            probe.call(function)
        look("after")
        probe.run("tick unfreeze")
        probe.ticks(30)
        look("later")
        for one in scenes:
            one["blocks"] = {" ".join(map(str, k)): v for k, v in one["blocks"].items() if v != AIR}
            one["act"] = [[" ".join(map(str, k)), v] for k, v in one["act"]]
            one.pop("low", None)
            one.pop("at", None)
            if one["later"] == one["after"]:
                del one["later"]
            if one["before"] == one["blocks"]:
                del one["before"]
        probe.write(name, scenes)
        for dimension in (OVER, NETHER, END):
            probe.unload(dimension)

    return measure


# ------------------------------------------------------------------ travel

TICK = [
    "scoreboard players add #t n 1",
    "execute as @e[tag=w,tag=!in_n] at @s if dimension minecraft:the_nether run function p:arrived_n",
    "execute as @e[tag=w,tag=!in_o] at @s if dimension minecraft:overworld run function p:arrived_o",
    "execute as @e[tag=w,tag=!in_e] at @s if dimension minecraft:the_end run function p:arrived_e",
    "execute as @e[tag=every] at @s run function p:note",
    "execute as @a at @s run function p:note",
]
NOTE = [
    "data modify storage p:log l append value {}",
    "execute store result storage p:log l[-1].t int 1 run scoreboard players get #t n",
    "data modify storage p:log l[-1].p set from entity @s Pos",
    "data modify storage p:log l[-1].r set from entity @s Rotation",
    "data modify storage p:log l[-1].m set from entity @s Motion",
    "data modify storage p:log l[-1].c set from entity @s PortalCooldown",
    "data modify storage p:log l[-1].g set from entity @s Tags",
    "execute if dimension minecraft:overworld run data modify storage p:log l[-1].d set value \"o\"",
    "execute if dimension minecraft:the_nether run data modify storage p:log l[-1].d set value \"n\"",
    "execute if dimension minecraft:the_end run data modify storage p:log l[-1].d set value \"e\"",
]


def arrived(letter):
    others = [f"tag @s remove in_{other}" for other in "noe" if other != letter]
    return [f"tag @s add in_{letter}", *others, "function p:note"]


def log_of(probe, cases):
    """What was noted since the last time, by the number in the tag c<number>."""
    out = {}
    for entry in probe.storage("log").get("l", []):
        number = next((int(tag[1:]) for tag in entry.pop("g", []) if tag[0] == "c" and tag[1:].isdigit()), None)
        for key in ("p", "r", "m"):
            entry[key] = [round(float(v), 6) for v in entry.get(key, [])]
        out.setdefault(number, []).append(entry)
    probe.run("data remove storage p:log l")
    for number, notes in out.items():
        if number is not None and number < len(cases):
            # A tick between reading and removing leaves a few for the next time.
            cases[number].setdefault("notes", []).extend(notes)
    return out


def in_batches(probe, name, cases, ticks, look=None, size=80):
    """Each case has `build` and `go` (commands) and `near` (chunks by dimension). Only some are loaded at a time."""
    steps = []
    for start in range(0, len(cases), size):
        batch = cases[start : start + size]
        near = {OVER: set(), NETHER: set()}
        for case in batch:
            for dimension, chunks in case.pop("near").items():
                near[dimension] |= chunks
        lines = [line for case in batch for line in case.pop("build")]
        steps.append((
            batch, near,
            probe.loader(f"{name}{start}", near),
            probe.groups(f"{name}{start}_build", lines),
            probe.groups(f"{name}{start}_go", [case.pop("go") for case in batch]),
        ))

    def measure():
        rest = {}
        for batch, near, load, build, go in steps:
            load()
            for function in build:
                probe.call(function)
            probe.ticks(5)
            if look:
                look(batch, near, "before")
            for function in go:
                probe.call(function)
            probe.ticks(ticks)
            if look:
                look(batch, near, "after")
            for number, notes in log_of(probe, cases).items():
                if number is None or number >= len(cases):
                    rest[number] = notes
            probe.run("kill @e[tag=w]")
            for dimension in (OVER, NETHER):
                probe.unload(dimension)
            probe.ticks(40)
            # What is there so far, should the time run out.
            probe.write(name, [case for case in cases if "build" not in case and ("notes" in case or "changed" in case)])
            print(f"{name}: {len(batch)} done, {sum('notes' in case for case in batch)} with notes", flush=True)
        return rest

    return measure


def portal_commands(dimension, x, y, z, axis="x", w=2, h=3):
    """A lit portal whose lowest portal block is at x y z."""
    a = w if axis == "x" else 0
    b = w if axis == "z" else 0
    one = "fill {} {} {} {} {} {} minecraft:{} strict"
    dx, dz = (1, 0) if axis == "x" else (0, 1)
    return [
        f"execute in {dimension} run " + one.format(x - dx, y - 1, z - dz, x + a, y + h, z + b, O),
        f"execute in {dimension} run "
        + one.format(x, y, z, x + max(a - 1, 0), y + h - 1, z + max(b - 1, 0), f"nether_portal[axis={axis}]"),
    ]


def chunk_of(x, z):
    return (x >> 4, z >> 4)


def around(x, z, reach=4):
    return set(itertools.product(range((x - reach) >> 4, ((x + reach) >> 4) + 1), range((z - reach) >> 4, ((z + reach) >> 4) + 1)))


def travellers():
    """What is put into a portal. Everything stands still unless the scene says otherwise."""
    still = "NoGravity:1b,NoAI:1b,PersistenceRequired:1b"
    living = (
        "pig", "zombie", "villager", "chicken", "creeper", "zombified_piglin", "piglin", "hoglin", "iron_golem",
        "enderman", "slime", "bat", "allay", "warden", "wither", "ender_dragon", "elder_guardian", "shulker", "ghast",
        "strider", "armor_stand", "fox", "wolf", "horse", "happy_ghast", "blaze", "wither_skeleton", "ravager",
    )
    for kind in living:
        yield kind, kind, still
    item = 'Item:{id:"minecraft:stone",count:3}'
    yield "item", "item", f"{item},NoGravity:1b"
    yield "item with cooldown", "item", f"{item},NoGravity:1b,PortalCooldown:50"
    for kind, data in (
        ("oak_boat", ""), ("minecart", ""), ("chest_minecart", ""), ("tnt", "fuse:600"), ("experience_orb", "Value:5"),
        ("arrow", ""), ("trident", ""), ("snowball", ""), ("egg", ""), ("ender_pearl", ""), ("end_crystal", ""),
        ("area_effect_cloud", "Duration:2000,Radius:1f"), ("firework_rocket", "LifeTime:2000"), ("eye_of_ender", ""),
        ("falling_block", 'BlockState:{Name:"minecraft:sand"},Time:1'), ("wind_charge", ""), ("fireball", ""),
        ("small_fireball", ""), ("wither_skull", ""), ("dragon_fireball", ""), ("splash_potion", ""),
        ("experience_bottle", ""), ("shulker_bullet", ""), ("llama_spit", ""), ("evoker_fangs", ""),
        ("item_display", ""), ("marker", ""), ("interaction", ""), ("item_frame", "Facing:1b"), ("painting", ""),
        ("leash_knot", ""), ("command_block_minecart", ""), ("tnt_minecart", ""),
    ):
        yield kind, kind, ",".join(part for part in (data, "NoGravity:1b") if part)
    yield "boat with pig", "oak_boat", "NoGravity:1b,Passengers:[{id:\"minecraft:pig\",NoAI:1b,Tags:[\"w\",\"in_o\",\"c901\"]}]"
    yield "minecart with item", "minecart", f"NoGravity:1b,Passengers:[{{id:\"minecraft:item\",{item},Tags:[\"w\",\"in_o\",\"c902\"]}}]"
    yield "horse with zombie", "horse", f"{still},Passengers:[{{id:\"minecraft:zombie\",Tags:[\"w\",\"in_o\",\"c903\"]}}]"
    yield "baby pig", "pig", f"{still},Age:-24000"


def summon(dimension, x, y, z, kind, number, data="", letter="o", tags=()):
    names = ",".join(f'"{tag}"' for tag in ("w", f"in_{letter}", f"c{number}", *tags))
    more = f",{data}" if data else ""
    return f"execute in {dimension} run summon minecraft:{kind} {x} {y} {z} {{Tags:[{names}]{more}}}"


def travel(probe, more=False):
    """Source portals in the Overworld every 1024 blocks, one on the other side for each."""
    cases = []
    gap = 128

    def add(name, kind, data="", offset=(1.0, 0.0, 0.5), here=("x", 2, 3), there=("x", 2, 3), every=False, back=False):
        number = len(cases)
        nx, nz = (number % 24) * gap, (number // 24) * gap + 1024
        source, target = ((nx, 64, nz), (nx * 8, 70, nz * 8)) if back else ((nx * 8, 70, nz * 8), (nx, 64, nz))
        one, two = (NETHER, OVER) if back else (OVER, NETHER)
        place = [round(a + b, 4) for a, b in zip(source, offset)]
        cases.append({
            "build": portal_commands(one, *source, *here) + portal_commands(two, *target, *there),
            "near": {one: around(source[0], source[2]), two: around(target[0], target[2])},
            "go": summon(one, *place, kind, number, data, "n" if back else "o", ("every",) if every else ()),
            "name": name, "kind": kind, "data": data, "from": one, "source": source, "source_portal": here,
            "target": target, "target_portal": there, "placed": place,
        })

    stone = 'Item:{id:"minecraft:stone",count:1},NoGravity:1b'
    if more:
        still = "NoGravity:1b,NoAI:1b"
        # Who keeps how far before or behind the middle it was, by size and kind.
        for kind, data in (
            ("item", stone), ("silverfish", still), ("endermite", still), ("allay", still), ("chicken", still),
            ("bat", still), ("slime", still + ",Size:0"), ("rabbit", still), ("pig", still), ("iron_golem", still),
            ("arrow", "NoGravity:1b"), ("snowball", "NoGravity:1b"), ("ender_pearl", "NoGravity:1b"),
            ("experience_orb", "NoGravity:1b,Value:5"), ("tnt", "NoGravity:1b,fuse:900"), ("minecart", "NoGravity:1b"),
            ("oak_boat", "NoGravity:1b"), ("end_crystal", ""), ("falling_block", 'NoGravity:1b,BlockState:{Name:"minecraft:sand"},Time:1'),
            ("fireball", "NoGravity:1b"), ("baby pig", still + ",Age:-24000"), ("villager", still),
        ):
            for b in (0.2, 0.35, 0.8):
                add(f"front {kind}", kind.removeprefix("baby "), data, (1.0, 0.4, b))
        for here, there in itertools.product(("x", "z"), ("x", "z")):
            for kind, data in (("item", stone), ("arrow", "NoGravity:1b"), ("oak_boat", "NoGravity:1b")):
                add(f"motion {here}{there} {kind}", kind, f"{data},Motion:[0.01,0.002,0.004]",
                    (1.0, 0.0, 0.5) if here == "x" else (0.5, 0.0, 1.0), here=(here, 2, 3), there=(there, 2, 3), every=True)
        # The pause outside of a portal, and inside of one.
        add("pause outside", "pig", f"{still},PortalCooldown:50", (1.0, 0.0, 3.5), every=True)
        add("pause inside", "pig", f"{still},PortalCooldown:50", every=True)
        add("pause outside item", "item", f"{stone},PortalCooldown:50", (1.0, 0.0, 3.5), every=True)
    else:
        for name, kind, data in travellers():
            add(name, kind, data)
        for kind, data in (("item", stone), ("pig", "NoGravity:1b,NoAI:1b"), ("oak_boat", "NoGravity:1b"), ("minecart", "NoGravity:1b"), ("arrow", "NoGravity:1b"), ("snowball", "NoGravity:1b")):
            add(f"every tick {kind}", kind, data, every=True)
            add(f"every tick back {kind}", kind, data, every=True, back=True)
        # Where in the portal it comes out, by where it went in.
        shapes = (("x", 2, 3), ("z", 2, 3), ("x", 4, 5), ("z", 3, 4))
        for here, there in itertools.product(shapes, shapes):
            for a, y, b in ((0.3, 0.0, 0.5), (0.5, 0.5, 0.3), (1.0, 1.2, 0.7), (1.7, 2.6, 0.45), (1.9, 0.1, 0.5)):
                offset = (a, y, b) if here[0] == "x" else (b, y, a)
                for kind, data in (("item", stone), ("pig", "NoGravity:1b,NoAI:1b")):
                    add(f"offset {kind}", kind, data, offset, here, there)
        for kind, data in (("item", stone), ("pig", "NoGravity:1b,NoAI:1b"), ("ghast", "NoGravity:1b,NoAI:1b")):
            for a, y, b in ((-0.1, 0.0, 0.5), (2.1, 0.0, 0.5), (1.0, 0.0, 0.0), (1.0, 0.0, 1.0), (1.0, 2.9, 0.5), (1.0, -0.1, 0.5)):
                add(f"edge {kind}", kind, data, (a, y, b))
        for yaw in (0, 90, 135, -60):
            for there in (("x", 2, 3), ("z", 2, 3)):
                add(f"turned {yaw}", "pig", f"NoGravity:1b,NoAI:1b,Rotation:[{yaw}f,20f]", there=there)
                add(f"moving {yaw}", "item", f"{stone},Motion:[0.01,0.002,0.004],Rotation:[{yaw}f,20f]", there=there, every=True)
    name = "travel_more" if more else "travel"
    run = in_batches(probe, name, cases, 200 if more else 1000)

    def measure():
        rest = run()
        for number in () if more else (901, 902, 903):
            cases.append({"name": f"passenger {number}", "notes": rest.get(number, [])})
        probe.write(name, cases)

    return measure


# ------------------------------------------------------------------ search


def search_cases():
    """(direction, source offset and y, [(dx, y, dz, axis, kind)]); offsets from where the scale of 8 points to."""
    out = []
    for letter, reach in (("n", 16), ("o", 128)):
        y = 64
        for d in range(-2, 4):
            for sx, sz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                out.append((letter, y, [(sx * (reach + d), y, sz * (reach + d), "x", "lit")]))
        for d in range(0, 3):
            for sx, sz in ((1, 1), (-1, -1), (1, -1)):
                out.append((letter, y, [(sx * (reach - 1 + d), y, sz * (reach - 1 + d), "z", "lit")]))
        for dy in (20, 60, 100):
            out.append((letter, y, [(3, y + dy - (40 if letter == "n" and dy == 100 else 0), 0, "x", "lit")]))
            out.append((letter, 110, [(3, 110 - dy, 0, "x", "lit")]))
        for axis in "xz":
            for kind in ("one block", "two by one", "broken frame"):
                out.append((letter, y, [(4, y, 2, axis, kind)]))
    dice = random.Random(128)
    for letter, reach, count in (("n", 16, 260), ("o", 128, 120)):
        for number in range(count):
            # Half of them at nearly the same distance, where the rule shows.
            candidates, used = [], []
            close = number % 2 == 0
            r = dice.randint(5, 12)
            for _ in range(dice.randint(2, 4)):
                for _ in range(200):
                    if close:
                        dx, dz, dy = (dice.choice((-r, r, 0, r // 2, -r // 2)) for _ in range(3))
                    else:
                        dx, dz = dice.randint(-reach - 2, reach + 2), dice.randint(-reach - 2, reach + 2)
                        dy = dice.randint(-40, 40)
                    if all(abs(dx - a) > 5 or abs(dz - b) > 5 or abs(dy - c) > 6 for a, b, c in used):
                        break
                else:
                    continue
                used.append((dx, dz, dy))
                candidates.append((dx, 64 + dy, dz, dice.choice("xz"), "lit"))
            out.append((letter, 64, candidates))
    return out


def same_distance(dice, reach, flat):
    """Places that are equally far from the middle, in random order and far enough from each other."""
    while True:
        a, b, c = dice.randint(0, reach), dice.randint(0, reach), dice.randint(0, 6)
        spots = set()
        for dx, dz, dy in itertools.permutations((a, b, c)) if not flat else ((a, b, c), (b, a, c)):
            for sx, sz, sy in itertools.product((1, -1), repeat=3):
                spots.add((dx * sx, c if flat else dy * sy, dz * sz))
        spots = sorted(spots)
        dice.shuffle(spots)
        out = []
        for spot in spots:
            if all(max(abs(p - q) for p, q in zip(spot, other)) > 8 for other in out):
                out.append(spot)
        if len(out) > 1:
            return out[: dice.randint(2, 4)]


def tie_cases():
    dice = random.Random(77)
    out = []
    for number in range(260):
        letter = "n" if number % 3 else "o"
        spots = same_distance(dice, 12 if letter == "n" or number % 2 else 60, number % 4 != 0)
        out.append((letter, 64, [(x, 64 + y, z, dice.choice("xz"), "one block") for x, y, z in spots], dice.randrange(16), dice.randrange(16)))
    return out


def search(probe, more=False):
    cases = []
    stone = 'Item:{id:"minecraft:stone",count:1},NoGravity:1b'
    counts = {"n": 0, "o": 0}
    for letter, y, candidates, *shift in tie_cases() if more else search_cases():
        number = len(cases)
        near = {OVER: set(), NETHER: set()}
        i = counts[letter]
        counts[letter] += 1
        gap = 96 if letter == "n" else 56
        nx, nz = (i % 20 - 10) * gap + (0 if letter == "n" else 20000), (i // 20 - 5) * gap
        one, two = (OVER, NETHER) if letter == "n" else (NETHER, OVER)
        if more:
            # The middle is where the scale points to, anywhere in a chunk.
            nx, nz = nx + shift[0], nz + shift[1]
        source = (nx * 8 + i % 8, y, nz * 8 + i // 8 % 8) if letter == "n" else (nx, y, nz)
        target = (nx, y, nz) if letter == "n" else (nx * 8 + 4 * more, y, nz * 8 + 4 * more)
        build = portal_commands(one, *source)
        near[one] |= around(source[0], source[2])
        for dx, cy, dz, axis, kind in candidates:
            x, z = target[0] + dx, target[2] + dz
            near[two] |= around(x, z)
            into = f"execute in {two} run"
            if kind == "lit":
                build += portal_commands(two, x, cy, z, axis)
            elif kind == "broken frame":
                build += portal_commands(two, x, cy, z, axis) + [f"{into} setblock {x} {cy - 1} {z} minecraft:stone strict"]
            else:
                build.append(f"{into} setblock {x} {cy} {z} minecraft:nether_portal[axis={axis}] strict")
                if kind == "two by one":
                    x, z = (x + 1, z) if axis == "x" else (x, z + 1)
                    build.append(f"{into} setblock {x} {cy} {z} minecraft:nether_portal[axis={axis}] strict")
        place = (source[0] + 0.5, source[1], source[2] + 0.5)
        cases.append({
            "to": two, "source": source, "placed": place, "target": target, "candidates": candidates,
            "build": build, "near": near, "go": summon(one, *place, "item", number, stone, "o" if letter == "n" else "n"),
        })
    name = "search_more" if more else "search"
    run = in_batches(probe, name, cases, 100)

    def measure():
        run()
        probe.write(name, cases)

    return measure


# ------------------------------------------------------------------ creation


def create_cases():
    """(direction, source x and z on top of the grid, source y, axis, boxes of blocks around the target)"""
    out = []
    for letter, heights in (("n", (-60, 0, 40, 69, 70, 71, 100, 117, 118, 119, 127, 200, 310)), ("o", (4, 64, 70, 100, 120))):
        for y in heights:
            for axis in "xz":
                out.append((letter, (0, 0), y, axis, [], "void"))
        for dx, dz in ((1, 2), (4, 5), (7, 7), (-1, -3), (-7, -8)):
            out.append((letter, (dx, dz), 64, "x", [], "void"))
        for axis in "xz":
            floors = [[(-24, 50, -24, 24, 50, 24, "netherrack")], [(-24, 50, -24, 24, 50, 24, "netherrack"), (-24, 90, -24, 24, 90, 24, "netherrack")]]
            for boxes in floors:
                for y in (40, 64, 71, 100):
                    out.append((letter, (0, 0), y, axis, boxes, "floor"))
            # One island of each size at the same place.
            for w, d in itertools.product((1, 2, 3, 4, 5), (1, 2, 3, 4, 5)):
                out.append((letter, (0, 0), 64, axis, [(5, 60, 5, 4 + w, 60, 4 + d, "stone")], "island"))
            for high in (3, 4, 5, 6):
                out.append((letter, (0, 0), 64, axis, [(-24, 59, -24, 24, 60, 24, "stone"), (-24, 60 + high, -24, 24, 61 + high, 24, "stone")], "low roof"))
            for state in ("water", "lava", "snow[layers=1]", "short_grass", "torch", "fire", "cobweb", "glass", "oak_leaves", "cave_air", "white_carpet", "stone_slab"):
                out.append((letter, (0, 0), 64, axis, [(-20, 60, -20, 20, 60, 20, "stone"), (-20, 61, -20, 20, 61, 20, state)], "cover"))
            for state in ("water", "lava", "oak_leaves", "glass", "stone_slab", "soul_sand", "magma_block", "bedrock", "ice", "dirt_path", "slime_block", "cactus"):
                out.append((letter, (0, 0), 64, axis, [(-20, 60, -20, 20, 60, 20, state)], "ground"))
    for y in (100, 118, 120, 121, 122, 123, 124, 125, 126, 127, 128, 140):
        out.append(("n", (0, 0), 64, "x", [(-4, y, -4, 4, y, 4, "netherrack")], "under the top"))
    for y in (0, 1, 2, 3):
        out.append(("n", (0, 0), 64, "x", [(-4, y, -4, 4, y, 4, "netherrack")], "over the bottom"))
    for reach in (14, 15, 16, 17, 18, 19):
        for sx, sz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            x, z = sx * reach, sz * reach
            out.append(("n", (0, 0), 64, "x", [(min(x, x + sx * 7) - (sz != 0) * 4, 64, min(z, z + sz * 7) - (sx != 0) * 4, max(x, x + sx * 7) + (sz != 0) * 4, 64, max(z, z + sz * 7) + (sx != 0) * 4, "stone")], "edge"))
    dice = random.Random(8)
    for number in range(420):
        boxes = []
        letter = "n" if number % 4 else "o"
        for _ in range(dice.randint(1, 9)):
            x, z, y = dice.randint(-19, 16), dice.randint(-19, 16), dice.randint(40, 90)
            w, d, h = dice.randint(0, 9), dice.randint(0, 9), dice.choice((0, 0, 0, 1, 4))
            boxes.append((x, y, z, x + w, y + h, z + d, dice.choice(("stone", "stone", "stone", "netherrack", "glass", "lava"))))
        for _ in range(dice.choice((0, 0, 10, 30))):
            if boxes:
                x0, _, z0, x1, y1, z1, _ = dice.choice(boxes)
                x, z, y = dice.randint(x0, x1), dice.randint(z0, z1), y1 + dice.randint(1, 4)
                boxes.append((x, y, z, x, y, z, "stone"))
        out.append((letter, (dice.randint(-4, 4), dice.randint(-4, 4)), dice.randint(45, 85), dice.choice("xz"), boxes, "random"))
    return out


def more_create_cases(probe):
    out = []
    for letter in "no":
        for axis in "xz":
            for state in ("stone", "lava", "bedrock"):
                for y in (64, 90):
                    out.append((letter, (0, 0), y, axis, [(-20, low, -20, 20, low + 14, 20, state) for low in range(40, 115, 15)], "solid"))
    for y in (250, 311, 312, 313, 314, 315, 316, 317, 318, 319, -64, -63):
        out.append(("o", (0, 0), 64, "x", [(0, y, 0, 8, y, 8, "stone")], "height"))
    dice = random.Random(99)
    for number in range(200):
        letter, axis = "n" if number % 4 else "o", dice.choice("xz")
        middle = 0 if letter == "n" else 4
        boxes = []
        for dx, dy, dz in same_distance(dice, 12, number % 4 != 1):
            x, y, z = middle + dx, 64 + dy, middle + dz
            a, b = (2, 1) if axis == "x" else (1, 2)
            boxes.append((x - 1, y - 1, z - 1, x + a, y - 1, z + b, "stone"))
        out.append((letter, (0, 0), 64, axis, boxes, "tie"))
    # On what it can stand, and what it takes for air: every block in its first state.
    with zipfile.ZipFile(probe.jars[1]) as jar:
        folder = "assets/minecraft/blockstates/"
        names = sorted(name[len(folder) : -5] for name in jar.namelist() if name.startswith(folder) and name.endswith(".json"))
        # Two that are no blocks: a function that names one is not loaded at all.
        names = [name for name in names if not name.endswith("item_frame")]
        tagged = json.loads(jar.read("data/minecraft/tags/block/replaceable.json"))["values"]
    for name in names:
        out.append(("n", (0, 0), 64, "x", [(-1, 60, -1, 2, 60, 1, name)], "ground " + name))
    for name in names:
        if "minecraft:" + name in tagged or any(part in name for part in ("air", "torch", "sapling", "carpet", "web", "button", "rail", "fungus", "roots", "void", "light", "portal")):
            out.append(("n", (0, 0), 64, "x", [(-1, 60, -1, 2, 60, 1, "stone"), (-1, 61, -1, 2, 61, 1, name)], "cover " + name))
    return out


def rest_create_cases(probe):
    """What the first run of `create_more` left open: solid ground, and the blocks of a batch that did nothing."""
    return [
        case for case in more_create_cases(probe)
        if case[5] == "solid" or "flowering_azalea" <= case[5].partition(" ")[2] <= "jungle_fence" and " " in case[5]
    ]


def create(probe, more=None):
    cases = []
    stone = 'Item:{id:"minecraft:stone",count:1},NoGravity:1b'
    counts = {"n": 0, "o": 0}
    for letter, (dx, dz), y, axis, boxes, name in (more(probe) if more else create_cases()):
        number = len(cases)
        i = counts[letter]
        counts[letter] += 1
        gap = 64 if more else 80
        nx, nz = (i % 24 - 12) * gap + (-20000 if letter == "n" else 40000), (i // 24 - 8) * gap
        one, two = (OVER, NETHER) if letter == "n" else (NETHER, OVER)
        if letter == "n":
            source, target = (nx * 8 + dx, y, nz * 8 + dz), (nx, y, nz)
        else:
            source, target = (nx + dx, y, nz + dz), ((nx + dx) * 8, y, (nz + dz) * 8)
        build = portal_commands(one, *source, axis)
        # Fluids have to stay where they are put.
        for x0, y0, z0, x1, y1, z1, state in boxes:
            build.append(
                f"execute in {two} run fill {target[0] + x0} {y0} {target[2] + z0} {target[0] + x1} {y1} {target[2] + z1}"
                f" minecraft:{state} strict"
            )
        place = (source[0] + 0.5, source[1], source[2] + 0.5)
        cases.append({
            "name": name, "to": two, "source": source, "axis": axis, "placed": place, "target": target, "boxes": boxes,
            "build": build, "near": {one: around(source[0], source[2]), two: around(target[0], target[2], 32)},
            "go": summon(one, *place, "item", number, stone, "o" if letter == "n" else "n"),
        })

    def look(batch, near, key):
        found = {dimension: probe.blocks(dimension, near[dimension]) for dimension in (OVER, NETHER)}
        for case in batch:
            x, _, z = case["target"]
            low, high = (x - 32, -64, z - 32), (x + 32, 319, z + 32)
            case[key] = {(a - x, b, c - z): s for (a, b, c), s in non_air(found[case["to"]], low, high).items()}
            if key == "after":
                before, after = case.pop("before"), case.pop("after")
                case["changed"] = {
                    " ".join(map(str, at)): after.get(at, AIR)
                    for at in sorted(before.keys() | after.keys())
                    if before.get(at, AIR) != after.get(at, AIR)
                }

    name = {None: "create", more_create_cases: "create_more", rest_create_cases: "create_rest"}[more]
    run = in_batches(probe, name, cases, 30, look)

    def measure():
        run()
        probe.write(name, cases)

    return measure


# ------------------------------------------------------------------ players


class Bot:
    """A player without a game: answers what has to be answered, says every tick where it is, keeps every packet."""

    def __init__(self, name, log, whole=()):
        self.name, self.log = name, log
        # The packets that are kept to the last byte.
        self.whole = whole
        self.place, self.ground, self.told = None, False, None
        self.load_at, self.alive = None, True
        self.guest = guests.Guest(("127.0.0.1", PORT), {"events": []})
        threading.Thread(target=self.play, daemon=True).start()

    def note(self, packet_id, body):
        long = packet_id in (0x2C, 0x07, 0x0D)
        self.log.append({"ms": int(time.monotonic() * 1000), "to": self.name, "id": packet_id, "size": len(body), "body": body[: None if packet_id in self.whole else 8 if long else 400].hex()})

    def play(self):
        guest = self.guest
        try:
            guest.send(0x00, guests.varint(774) + guests.string("127.0.0.1") + struct.pack(">H", PORT) + guests.varint(2))
            guest.send(0x00, guests.string(self.name) + bytes(16))
            beat = None
            while True:
                found = guest.read(0.01)
                if found:
                    self.packet(*found)
                if guest.state == "play" and self.place:
                    now = time.monotonic()
                    beat = beat or now
                    if now >= beat:
                        beat += 0.05
                        self.tick()
        except guests.Closed:
            self.alive = False

    def packet(self, packet_id, body):
        guest = self.guest
        if guest.state == "login":
            if packet_id == 0x02:
                guest.send(0x03)
                guest.state = "configuration"
                guest.send(0x00, guests.string("en_us") + bytes([4, 0, 1, 0x7F, 1, 0, 1, 0]))
            return
        if guest.state == "configuration":
            if packet_id == 0x0E:
                # The server sends its own data when the client knows no pack.
                guest.send(0x07, guests.varint(0))
            else:
                guests.in_configuration(guest, packet_id, body)
            return
        self.note(packet_id, body)
        if packet_id == 0x46:
            number, i = guests.read_varint(body, 0)
            values = struct.unpack(">6d2fi", body[i : i + 60])
            old = self.place or [0.0] * 5
            new = [values[0], values[1], values[2], values[6], values[7]]
            self.place = [a + b if values[8] >> bit & 1 else b for bit, (a, b) in enumerate(zip(old, new))]
            guest.send(0x00, guests.varint(number))
            guest.send(0x1E, struct.pack(">3d2fB", *self.place, 0))
            self.told = list(self.place)
        elif packet_id == 0x50:
            self.load_at = time.monotonic() + 1.0
        elif packet_id == 0x30:
            self.load_at = time.monotonic() + 1.0
        else:
            guests.in_play(guest, packet_id, body)

    def tick(self):
        guest = self.guest
        if self.load_at and time.monotonic() >= self.load_at:
            self.load_at = None
            guest.send(0x2B)
        if self.place[:3] != self.told[:3]:
            guest.send(0x1D, struct.pack(">3dB", *self.place[:3], 1))
            self.told = list(self.place)
        guest.send(0x0C)


def player(probe):
    """Journeys of a player. Portals 2048 blocks apart, their other sides are there."""
    journeys = []
    build = []
    spots = [(i * 2048, 70, 4096) for i in range(24)]
    for i, (x, y, z) in enumerate(spots):
        there = ("x", 2, 3) if i % 2 == 0 else ("z", 3, 4)
        for dimension, px, pz, shape in ((OVER, x, z, ("x", 2, 3)), (NETHER, x // 8, z // 8, there)):
            build.append(f"execute in {dimension} run fill {px - 6} 68 {pz - 6} {px + 6} 69 {pz + 6} minecraft:stone")
            build += portal_commands(dimension, px, y, pz, *shape)
    build = probe.groups("player_build", build)
    near = {OVER: set(), NETHER: set()}
    for x, _, z in spots:
        near[OVER] |= around(x, z, 8)
        near[NETHER] |= around(x // 8, z // 8, 8)
    load = probe.loader("player", near)

    def measure():
        log = []
        load()
        for function in build:
            probe.call(function)
        probe.run("setworldspawn 0 70 4091")
        bots = {}

        def join(name):
            bots[name] = Bot(name, log)
            for _ in range(200):
                if bots[name].place:
                    break
                time.sleep(0.1)
            time.sleep(3)

        def act(text):
            answer = probe.run(text)
            log.append({"ms": int(time.monotonic() * 1000), "command": text, "answer": answer})

        def into(name, i, offset=(1.0, 0.0, 0.5), yaw=0, pitch=0, dimension=OVER, wait=2):
            x, y, z = spots[i]
            if dimension == NETHER:
                x, z = x // 8, z // 8
            if name == "Anna" and wait:
                # The pause after a journey has to be over.
                act(f"execute in {dimension} run tp {name} {x + 1.0} {y + 0.0} {z - 3.0} {yaw} {pitch}")
                time.sleep(wait)
            act(f"execute in {dimension} run tp {name} {x + offset[0]} {y + offset[1]} {z + offset[2]} {yaw} {pitch}")

        def mark(text):
            log.append({"ms": int(time.monotonic() * 1000), "mark": text, "t": probe.now()})
            print(text, flush=True)

        join("Anna")
        join("Ben")
        probe.run("gamerule minecraft:immediate_respawn false")
        probe.run("tag Anna add c1000")
        probe.run("tag Ben add c1001")
        act("gamemode spectator Ben")
        mark("survival, Ben watches the way in")
        into("Ben", 0, (4, 2, 3))
        into("Anna", 0, (1.0, 0.0, -3.0), wait=0)
        time.sleep(3)
        into("Anna", 0, yaw=30, pitch=10)
        time.sleep(8)
        mark("she stays in it")
        time.sleep(18)
        mark("she steps out and in again")
        bots["Anna"].place[2] += 2.0
        time.sleep(1.5)
        bots["Anna"].place[2] -= 2.0
        time.sleep(8)
        mark("Ben watches the way out")
        into("Ben", 1, (4, 2, 3), dimension=NETHER)
        into("Anna", 1, (1.3, 0.0, 0.4), yaw=100, pitch=-20)
        time.sleep(22)
        mark("creative")
        act("gamemode creative Anna")
        into("Anna", 2)
        time.sleep(6)
        mark("adventure")
        act("gamemode adventure Anna")
        into("Anna", 3)
        time.sleep(8)
        mark("spectator")
        act("gamemode spectator Anna")
        into("Anna", 4)
        time.sleep(8)
        act("gamemode survival Anna")
        mark("the delay of survival is 20")
        act("gamerule minecraft:players_nether_portal_default_delay 20")
        into("Anna", 5)
        time.sleep(4)
        mark("the delay of survival is 0")
        act("gamerule minecraft:players_nether_portal_default_delay 0")
        into("Anna", 6)
        time.sleep(4)
        act("gamerule minecraft:players_nether_portal_default_delay 80")
        mark("the delay of creative is 30")
        act("gamemode creative Anna")
        act("gamerule minecraft:players_nether_portal_creative_delay 30")
        into("Anna", 7)
        time.sleep(4)
        act("gamerule minecraft:players_nether_portal_creative_delay 0")
        act("gamemode survival Anna")
        mark("nobody may enter the Nether")
        act("gamerule minecraft:allow_entering_nether_using_portals false")
        into("Anna", 8)
        time.sleep(7)
        mark("but leave it")
        into("Anna", 9, dimension=NETHER)
        time.sleep(7)
        act("gamerule minecraft:allow_entering_nether_using_portals true")
        mark("half the time, out, in again")
        into("Anna", 10)
        time.sleep(2)
        bots["Anna"].place[2] += 2.0
        time.sleep(0.5)
        bots["Anna"].place[2] -= 2.0
        time.sleep(7)
        mark("from one portal to the next while it waits")
        into("Anna", 11)
        time.sleep(2)
        into("Anna", 12, wait=0)
        time.sleep(7)
        mark("with effects, experience, a horse")
        act("effect give Anna minecraft:speed 600 1")
        act("xp add Anna 30")
        act("give Anna minecraft:stone 5")
        act("weather rain 6000")
        into("Anna", 13)
        time.sleep(7)
        act("weather clear")
        x, y, z = spots[14]
        act(f'execute in {OVER} run summon minecraft:horse {x + 1} {y} {z - 2.5} {{Tame:1b,NoAI:1b,Tags:["w","in_o","c0","every"]}}')
        into("Anna", 14, (1.0, 0.0, -2.0), wait=0)
        time.sleep(1)
        act("ride Anna mount @e[type=minecraft:horse,limit=1]")
        time.sleep(1)
        act(f"execute in {OVER} run tp @e[type=minecraft:horse] {x + 1.0} {y} {z + 0.5}")
        time.sleep(10)
        act("ride Anna dismount")
        act("kill @e[type=minecraft:horse]")
        mark("death in the Nether")
        act(f"execute in {NETHER} run tp Anna {spots[15][0] // 8 + 4} 70 {spots[15][2] // 8 + 4}")
        time.sleep(3)
        act("kill Anna")
        time.sleep(3)
        bots["Anna"].guest.send(0x0B, guests.varint(0))
        time.sleep(4)
        mark("leaves the game in the Nether and comes back")
        act(f"execute in {NETHER} run tp Anna {spots[16][0] // 8 + 4} 70 {spots[16][2] // 8 + 4}")
        time.sleep(3)
        bots["Anna"].guest.sock.close()
        time.sleep(3)
        join("Anna")
        mark("a command takes her over, and to the End and back")
        act(f"execute in {OVER} run tp Anna {spots[17][0] + 4} 70 {spots[17][2] + 4}")
        time.sleep(3)
        act(f"execute in {END} run fill -3 69 -3 3 69 3 minecraft:stone")
        act(f"execute in {END} run tp Anna 0 70 0")
        time.sleep(3)
        act(f"execute in {OVER} run tp Anna {spots[17][0] + 4} 70 {spots[17][2] + 4}")
        time.sleep(3)
        mark("out of it for a moment")
        # 2 s in the portal, out for some ticks, in again until she travels; then back to the Overworld.
        for i, out in ((18, 0.06), (19, 0.16), (20, 0.26), (21, 0.41), (22, 0.66), (23, 1.0)):
            into("Anna", i)
            time.sleep(2)
            x, y, z = spots[i]
            act(f"execute in {OVER} run tp Anna {x + 1.0} {y} {z - 3.0}")
            time.sleep(out)
            act(f"execute in {OVER} run tp Anna {x + 1.0} {y} {z + 0.5}")
            time.sleep(5)
        mark("end")
        notes = probe.storage("log").get("l", [])
        for entry in notes:
            for key in ("p", "r", "m"):
                entry[key] = [round(float(v), 6) for v in entry.get(key, [])]
        probe.write("player", {"spots": spots, "packets": log, "notes": notes})
        probe.run("data remove storage p:log l")
        for dimension in (OVER, NETHER):
            probe.unload(dimension)

    return measure


def light(probe):
    """Whole chunk packets of each dimension: a floor with a block of glowstone on it, and what placing one more sends."""
    build = probe.groups("light_build", [
        line for dimension in (OVER, NETHER, END) for line in (
            f"execute in {dimension} run fill 0 70 0 15 70 15 minecraft:stone",
            f"execute in {dimension} run setblock 4 71 4 minecraft:glowstone",
            f"execute in {dimension} run fill 8 75 8 14 75 14 minecraft:stone",
        )
    ])
    load = probe.loader("light", {dimension: around(8, 8, 24) for dimension in (OVER, NETHER, END)})

    def measure():
        load()
        for function in build:
            probe.call(function)
        probe.ticks(20)
        probe.run("setworldspawn 8 71 8")
        log = []
        bot = Bot("Anna", log, whole=(0x2C, 0x2F))
        time.sleep(8)
        for dimension in (OVER, NETHER, END):
            probe.run(f"execute in {dimension} run tp Anna 2.5 71 2.5")
            time.sleep(5)
            log.append({"mark": dimension})
            probe.run(f"execute in {dimension} run setblock 11 71 11 minecraft:glowstone")
            time.sleep(2)
        kept = [e for e in log if "mark" in e or e["id"] in (0x2F, 0x50) or e["id"] == 0x2C and e["body"][:16] == "0" * 16]
        probe.write("light", kept)
        bot.guest.sock.close()

    return measure


PARTS = {
    "frames": lambda probe: block_scenes(probe, "frames", frame_scenes(), 100),
    "break": lambda probe: block_scenes(probe, "break", break_scenes(), 50),
    "travel": travel,
    "travel_more": lambda probe: travel(probe, True),
    "search": search,
    "create": create,
    "player": player,
    "light": light,
    "search_more": lambda probe: search(probe, True),
    "create_more": lambda probe: create(probe, more_create_cases),
    "create_rest": lambda probe: create(probe, rest_create_cases),
}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--parts", nargs="+", default=list(PARTS), choices=list(PARTS))
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    probe = Probe(args.work, args.out)
    probe.function("tick", TICK)
    probe.function("note", NOTE)
    for letter in "noe":
        probe.function(f"arrived_{letter}", arrived(letter))
    steps = [(part, PARTS[part](probe)) for part in args.parts]
    probe.start()
    try:
        for part, step in steps:
            began = time.monotonic()
            print(f"== {part}", flush=True)
            step()
            print(f"{part} took {time.monotonic() - began:.0f} s", flush=True)
    finally:
        probe.stop()


if __name__ == "__main__":
    sys.exit(main())
