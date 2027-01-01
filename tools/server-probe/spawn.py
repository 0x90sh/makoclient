#!/usr/bin/env python3
"""Where, when and how mobs appear and leave on the real 1.21.11 server, asked as a black box (no game code is read).

Downloads the server and client jars from Mojang's public version manifest (never committed), writes a data pack with
flat dimensions made for one question each, lets one or two players that never move (tools/lan-guest.py) stand in
them, and runs thousands of ticks with /tick sprint. A function of the pack writes down every mob on the tick it
appears, and takes it away again where the limit on the number of mobs would be in the way.

    python3 tools/server-probe/spawn.py --work DIR --out DIR --plan packs [--sim 10] [--view 10]

Plans: packs, light, sky, blocks, leave, others, night, caps (the numbers of mobs for one view and simulation
distance), pairs (two players).
Each phase gives OUT/<plan>-<view>-<sim>-<phase>.json.gz: "spawns" as [tick, kind, x, y, z] and what the phase adds.

Formats are from the Minecraft Wiki pages "NBT format", "Data pack", "Superflat" and "Java Edition protocol/Packets".
"""
import argparse
import glob
import gzip
import importlib.util
import json
import os
import random
import re
import struct
import subprocess
import sys
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, "..", path))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = load("worldgen_oracle", "worldgen-oracle/oracle.py")
PORT = 25598
KINDS = [
    "zombie", "skeleton", "creeper", "spider", "enderman", "witch", "cow", "pig", "sheep", "chicken", "bat", "squid",
    "glow_squid", "cod", "axolotl", "zombie_villager", "husk", "slime", "tropical_fish", "dolphin",
]
FLOOR, FEET = -61, -60  # of the low dimensions
SKY_DEPTHS = range(16)


def one(kind, weight=1, low=4, high=4):
    return {"type": f"minecraft:{kind}", "weight": weight, "minCount": low, "maxCount": high}


BIOMES = {
    "zombies": {"monster": [one("zombie")]},
    "ones": {"monster": [one("zombie", low=1, high=1)]},
    "eights": {"monster": [one("zombie", low=8, high=8)]},
    "range": {"monster": [one("zombie", low=2, high=6)]},
    "mix": {"monster": [one(k) for k in ("zombie", "skeleton", "creeper", "spider", "enderman", "witch")]},
    "weights": {"monster": [one("zombie", 1), one("skeleton", 3), one("creeper", 6)]},
    "cows": {"creature": [one("cow")]},
    "bats": {"ambient": [one("bat", low=8, high=8)]},
    "sea": {
        "water_creature": [one("squid", low=1, high=4)],
        "water_ambient": [one("cod", low=3, high=6)],
        "underground_water_creature": [one("glow_squid", low=4, high=6)],
        "axolotls": [one("axolotl", low=4, high=6)],
    },
}


def layers(*pairs):
    return [{"block": f"minecraft:{block}", "height": height} for block, height in pairs]


LOW = layers(("bedrock", 1), ("stone", 3), ("air", 3), ("stone", 1))
TALL = layers(("bedrock", 1), ("stone", 3), ("air", 3), ("stone", 1), ("air", 375), ("stone", 1))
GRASS = layers(("bedrock", 1), ("dirt", 2), ("grass_block", 1))
DIMENSIONS = {
    "low": (LOW, "zombies"),
    "mixed": (LOW, "mix"),
    "floors": (layers(*[("stone", 1), ("air", 3)] * 65, ("stone", 1)), "zombies"),
    "tall": (TALL, "zombies"),
    "tall_ones": (TALL, "ones"),
    "tall_eights": (TALL, "eights"),
    "tall_range": (TALL, "range"),
    "tall_mix": (TALL, "mix"),
    "tall_weights": (TALL, "weights"),
    "heights": (layers(("bedrock", 1), ("stone", 3), ("air", 3), ("stone", 1), ("air", 117), ("stone", 1)), "zombies"),
    "below": (LOW, "zombies"),
    "feet": (LOW, "zombies"),
    "head": (LOW, "zombies"),
    "space": (LOW, "mix"),
    "glow": (LOW, "zombies"),
    "torches": (LOW, "zombies"),
    "meadow": (GRASS, "cows"),
    "bats": (LOW, "bats"),
    "sea": (layers(("bedrock", 1), ("stone", 83), ("clay", 1), ("water", 42)), "sea"),
    "shallow": (layers(("water", 5)), "sea"),
    "cows": (layers(("bedrock", 1), ("dirt", 2), ("grass_block", 1), ("air", 3), ("stone", 1)), "cows"),
    "plain": (GRASS, "minecraft:plains"),
}
for depth in SKY_DEPTHS:
    above = [("glass", 1)] + ([("water", depth)] if depth else []) + ([("air", 15 - depth)] if depth < 15 else [])
    under = layers(("bedrock", 1), ("stone", 3), ("air", 3), *above, ("glass", 1))
    DIMENSIONS[f"sky{depth}"], DIMENSIONS[f"lone{depth}"] = (under, "zombies"), (under, "ones")

CENSUS = """\
execute store result score #t mako run time query gametime
execute as @e[type=!player,tag=!seen] run function mako:one
scoreboard players operation #m mako = #t mako
scoreboard players operation #m mako %= #every mako
execute if score #m mako matches 0 run function mako:count
"""
ONE = """\
tag @s add seen
data modify storage mako:log cur set value {k:-1}
data modify storage mako:log cur.p set from entity @s Pos
execute store result storage mako:log cur.t int 1 run scoreboard players get #t mako
%s
data modify storage mako:log all append from storage mako:log cur
execute if score #mode mako matches 1 run function mako:away
execute if score #mode mako matches 2 run data merge entity @s {NoAI:1b}
"""
AWAY = "data merge entity @s {PersistenceRequired:1b,NoAI:1b,Health:0.0f,DeathTime:19s}\n"
COUNT = """\
data modify storage mako:log cur set value {}
execute store result storage mako:log cur.t int 1 run scoreboard players get #t mako
execute store result storage mako:log cur.n int 1 if entity @e[type=!player]
execute if score #groups mako matches 1 run function mako:groups
data modify storage mako:log counts append from storage mako:log cur
execute if score #snap mako matches 1 as @e[type=!player] run function mako:snap
"""
SNAP = """\
data modify storage mako:log cur set value {k:-1}
data modify storage mako:log cur.p set from entity @s Pos
execute store result storage mako:log cur.t int 1 run scoreboard players get #t mako
%s
data modify storage mako:log snaps append from storage mako:log cur
"""
GROUPS = 40


def patches():
    """Small rooms of 4 x 4 blocks with a wall of one block between them, nine in a chunk."""
    for cx in range(-8, 8):
        for cz in range(-8, 8):
            for i in range(9):
                yield cx * 16 + 1 + i % 3 * 5, cz * 16 + 1 + i // 3 * 5


def walls():
    for cx in range(-8, 8):
        for cz in range(-8, 8):
            x, z = cx * 16, cz * 16
            for k in (0, 5, 10, 15):
                yield f"fill {x + k} -60 {z} {x + k} -58 {z + 15} stone strict"
                yield f"fill {x} -60 {z + k} {x + 15} -58 {z + k} stone strict"


TOLD = {
    "type": ("top", "double"), "half": ("top", "upper"), "open": ("true",), "layers": tuple("2345678"),
    "face": ("floor", "ceiling"), "extended": ("true",), "powered": ("true",), "lit": ("true", "false"),
    "waterlogged": ("true",), "up": ("true", "false"), "level": ("1", "3", "8"), "axis": ("x",), "eye": ("true",),
}
NOT_PLACED = {"air", "cave_air", "void_air", "end_portal", "end_gateway", "nether_portal", "moving_piston"}


def every_state(reports):
    """The default state of every block, and the states that differ in one property that can matter."""
    with open(os.path.join(reports, "reports", "blocks.json")) as file:
        blocks = json.load(file)
    out = []
    for name, block in sorted(blocks.items()):
        name = name.removeprefix("minecraft:")
        if name in NOT_PLACED:
            continue
        usual = next(s for s in block["states"] if s.get("default")).get("properties", {})
        # Leaves far from a log would go.
        if "persistent" in usual:
            usual["persistent"] = "true"
        sets = [usual]
        for key, values in TOLD.items():
            known = block.get("properties", {}).get(key, [])
            sets += [{**usual, key: v} for v in values if v in known and usual[key] != v]
        for properties in sets:
            text = ",".join(f"{k}={v}" for k, v in sorted(properties.items()))
            out.append(name + (f"[{text}]" if text else ""))
    return out


class World:
    """A running server with the pack, and its players."""

    def __init__(self, work, out, plan, view, sim):
        self.out, self.plan, self.view, self.sim = out, plan, view, sim
        self.meta = {}
        self.bots = []
        os.makedirs(out, exist_ok=True)
        server, client = oracle.fetch_jars("1.21.11", work)
        reports = os.path.join(work, "generated")
        if not os.path.exists(reports):
            oracle.run_reports(server, reports)
        self.root = os.path.join(work, f"{plan}-{view}-{sim}")
        self.world = os.path.join(self.root, "world")
        os.makedirs(self.world)
        self.pack(client, reports)
        void = {"layers": layers(("barrier", 1)), "biome": "minecraft:the_void"}
        properties = {
            "level-type": "minecraft\\:flat", "generator-settings": json.dumps(void), "online-mode": "false",
            "spawn-protection": 0, "view-distance": view, "simulation-distance": sim, "server-port": PORT,
            "network-compression-threshold": -1, "allow-flight": "true", "gamemode": "creative", "difficulty": "normal",
            "max-tick-time": -1, "pause-when-empty-seconds": 0, "generate-structures": "false", "level-seed": 1,
        }
        with open(os.path.join(self.root, "eula.txt"), "w") as file:
            file.write("eula=true\n")
        with open(os.path.join(self.root, "server.properties"), "w") as file:
            file.writelines(f"{k}={v}\n" for k, v in properties.items())
        self.server = oracle.Server(server, self.root)
        self.server.wait_for("Done (", 600)
        for rule, value in {
            "advance_time": "false", "advance_weather": "false", "random_tick_speed": 0, "spawn_patrols": "false",
            "spawn_wandering_traders": "false", "spawn_phantoms": "false", "max_entity_cramming": 0,
            "mob_drops": "false", "max_command_sequence_length": 1000000,
        }.items():
            self.ask(f"gamerule {rule} {value}")
        for command in (
            "scoreboard objectives add mako dummy", "scoreboard players set #every mako 20", "time set 18000",
            "team add still", "team modify still collisionRule never",
        ):
            self.ask(command)
        self.join("Bot")

    def pack(self, client, reports):
        root = os.path.join(self.world, "datapacks", "mako")
        files = {}
        with zipfile.ZipFile(client) as jar:
            version = json.loads(jar.read("version.json"))["pack_version"]
            plains = json.loads(jar.read("data/minecraft/worldgen/biome/plains.json"))
        for name, lists in BIOMES.items():
            spawners = {key: lists.get(key, []) for key in plains["spawners"]}
            files[f"worldgen/biome/{name}.json"] = {
                **plains, "spawners": spawners, "creature_spawn_probability": 0.0, "features": [], "carvers": [],
            }
        for name, (made_of, biome) in DIMENSIONS.items():
            settings = {
                "layers": made_of, "biome": biome if ":" in biome else f"mako:{biome}", "features": False,
                "lakes": False, "structure_overrides": [],
            }
            files[f"dimension/{name}.json"] = {
                "type": "minecraft:overworld", "generator": {"type": "minecraft:flat", "settings": settings},
            }
        kinds = "\n".join(
            f"execute if entity @s[type={kind}] run data modify storage mako:log cur.k set value {i}"
            for i, kind in enumerate(KINDS)
        )
        groups = "\n".join(
            f"execute store result storage mako:log cur.g{i} int 1 if entity @e[tag=g{i}]" for i in range(GROUPS)
        )
        functions = {
            "tick": "execute if score #on mako matches 1 run function mako:census", "census": CENSUS, "one": ONE % kinds,
            "away": AWAY, "count": COUNT, "snap": SNAP % kinds, "groups": groups, **self.builders(reports),
        }
        for name, text in functions.items():
            files[f"function/{name}.mcfunction"] = text
        for name, value in files.items():
            path = os.path.join(root, "data", "mako", name)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as file:
                file.write(value if isinstance(value, str) else json.dumps(value))
        path = os.path.join(root, "data", "minecraft", "tags", "function")
        os.makedirs(path)
        with open(os.path.join(path, "tick.json"), "w") as file:
            json.dump({"values": ["mako:tick"]}, file)
        form = [version["data_major"], version.get("data_minor", 0)]
        with open(os.path.join(root, "pack.mcmeta"), "w") as file:
            json.dump({"pack": {"description": "", "pack_format": form[0], "min_format": form, "max_format": form}}, file)

    def builders(self, reports):
        """Functions that build what the layers cannot; what stands where goes into `meta`."""
        out, dice = {}, random.Random(5)
        rooms = list(patches())
        states = every_state(reports)
        far = [
            (x, z) for x, z in rooms
            if (x - 6.5) ** 2 + (z - 6.5) ** 2 > 32**2 and (x - 6.5) ** 2 + (z - 6.5) ** 2 < 118**2
        ]
        for name, y in (("below", FLOOR), ("feet", FEET), ("head", FEET + 1)):
            chosen = states[:]
            dice.shuffle(chosen)
            # What finds no room is built in a second round.
            rounds = [chosen[i : i + len(far)] for i in range(0, len(chosen), len(far))]
            rounds[-1] += [dice.choice(states) for _ in range(len(far) - len(rounds[-1]))]
            for n, part in enumerate(rounds):
                lines = list(walls())
                for (x, z), state in zip(far, part):
                    lines.append(f"fill {x} -60 {z} {x + 3} -58 {z + 3} air strict")
                    lines.append(f"fill {x} -61 {z} {x + 3} -61 {z + 3} stone strict")
                    lines.append(f"fill {x} {y} {z} {x + 3} {y} {z + 3} {state} strict")
                out[f"{name}{n}"] = "\n".join(lines)
                self.meta[f"{name}{n}"] = [[x, z, state] for (x, z), state in zip(far, part)]
            self.meta[name] = len(rounds)
        variants = [
            ("none", []), ("stone", ["stone"]), ("half", ["stone"]), ("one", ["stone"]),
            *[(b, [b]) for b in (
                "glass", "barrier", "oak_leaves[persistent=true]", "water", "lava", "white_carpet", "torch", "light",
                "structure_void", "cobweb", "iron_bars", "short_grass", "rail", "stone_slab",
            )],
        ]
        lines, rows = [], []
        for cx in range(-8, 9):
            for cz in range(-8, 9):
                x, z = cx * 16, cz * 16
                for a, b, c, d in ((0, 0, 15, 2), (0, 13, 15, 15), (0, 0, 2, 15), (13, 0, 15, 15)):
                    lines.append(f"fill {x + a} -60 {z + b} {x + c} -58 {z + d} stone strict")
                name, block = variants[dice.randrange(len(variants))]
                rows.append([cx, cz, name])
                if name == "one":
                    lines.append(f"setblock {x + 8} 122 {z + 8} stone strict")
                elif block:
                    lines.append(f"fill {x} 122 {z} {x + (7 if name == 'half' else 15)} 122 {z + 15} {block[0]} strict")
        out["heights"], self.meta["heights"] = "\n".join(lines), rows
        # Rooms of one shape each: how low and how narrow.
        shapes = {
            "open": [], "high1": ["fill 0 1 0 3 1 3 stone"], "high1.5": ["fill 0 1 0 3 1 3 stone_slab[type=top]"],
            "high2": ["fill 0 2 0 3 2 3 stone"], "high2.5": ["fill 0 2 0 3 2 3 stone_slab[type=top]"],
            "wide1": ["fill 0 0 0 0 2 3 stone", "fill 2 0 0 3 2 3 stone"],
            "wide2": ["fill 0 0 0 0 2 3 stone", "fill 3 0 0 3 2 3 stone"],
            "wide3": ["fill 0 0 0 0 2 3 stone"],
            "fence1": ["fill 0 0 0 0 2 3 oak_fence", "fill 2 0 0 2 2 3 oak_fence", "fill 3 0 0 3 2 3 stone"],
        }
        lines, rows = list(walls()), []
        for x, z in rooms:
            name = dice.choice(list(shapes))
            rows.append([x, z, name])
            for text in shapes[name]:
                _, a, b, c, d, e, f, block = text.split()
                a, b, c, d, e, f = (int(v) for v in (a, b, c, d, e, f))
                lines.append(f"fill {x + a} {b - 60} {z + c} {x + d} {e - 60} {z + f} {block} strict")
        out["space"], self.meta["space"] = "\n".join(lines), rows
        chunks = [(cx * 16, cz * 16) for cx in range(-9, 10) for cz in range(-9, 10)]
        for level in range(16):
            out[f"glow{level}"] = "\n".join(
                f"fill {x} -58 {z} {x + 15} -58 {z + 15} light[level={level}]" for x, z in chunks
            )
        out["torches"] = "\n".join(
            f"setblock {x} -60 {z} torch" for x in range(-120, 130, 30) for z in range(-120, 130, 30)
        )
        return out

    def ask(self, command, wait=0.0):
        """Sends a command; with `wait`, gives the lines the server writes until a marker comes back."""
        if command:
            self.server.send(command)
        if not wait:
            return []
        marker = f"mark{time.monotonic_ns()}"
        self.server.send(f"say {marker}")
        lines, end = [], time.time() + wait
        while time.time() < end:
            try:
                line = self.server.lines.get(timeout=1)
            except oracle.queue.Empty:
                if self.server.proc.poll() is not None:
                    raise SystemExit("the server ended, see server.log")
                continue
            if marker in line:
                return lines
            lines.append(line)
        raise SystemExit(f"no answer to {command!r}")

    def build(self, dimension, name):
        self.ask(f"execute in mako:{dimension} run function mako:{name}", 300)
        # The light follows a little later.
        time.sleep(4)

    def join(self, name):
        self.bots.append(subprocess.Popen([sys.executable, os.path.abspath(__file__), "--bot", name]))
        self.server.wait_for(f"{name} joined the game", 60)

    def sprint(self, ticks):
        self.ask("", 60)
        self.server.send(f"tick sprint {ticks}")
        end = time.time() + 2400
        while time.time() < end:
            line = self.server.wait_for("", 600)
            if "print completed" in line:
                return float((re.search(r"([\d.]+) ticks per second", line) or [0, 0])[1])
        raise SystemExit("the sprint never ended")

    def go(self, dimension, at=(8.5, FEET, 8.5), who="Bot"):
        """Takes a player there and waits for the chunks around."""
        x, y, z = at
        self.ask(f"execute in mako:{dimension} run tp {who} {x} {y} {z}")
        reach = self.view * 16 - 16
        for _ in range(180):
            passed = 0
            for dx, dz in ((reach, reach), (-reach, reach), (reach, -reach), (-reach, -reach), (0, 0)):
                lines = self.ask(
                    f"execute in mako:{dimension} if loaded {int(x + dx)} 0 {int(z + dz)} run say is here", 60)
                passed += any("is here" in line for line in lines)
            if passed == 5:
                time.sleep(2)
                return
            time.sleep(1)
        raise SystemExit(f"the chunks of {dimension} never came")

    def light(self, dimension, at):
        """The light at a place, as the game's own predicate sees it."""
        x, y, z = at
        for level in range(16):
            asked = {"condition": "location_check", "predicate": {"light": {"light": {"min": level, "max": level}}}}
            lines = self.ask(
                f"execute in mako:{dimension} positioned {x} {y} {z} if predicate {json.dumps(asked)} run say is so", 60)
            if any("is so" in line for line in lines):
                return level
        return None

    def begin(self, mode, every=20, groups=0, snap=0):
        for command in (
            "gamerule spawn_mobs false", "scoreboard players set #on mako 0",
            "execute as @e[type=!player] run function mako:away",
            *(f"data modify storage mako:log {k} set value []" for k in ("all", "counts", "snaps")),
            f"scoreboard players set #mode mako {mode}", f"scoreboard players set #every mako {every}",
            f"scoreboard players set #groups mako {groups}", f"scoreboard players set #snap mako {snap}",
        ):
            self.ask(command)
        self.ask("", 60)
        time.sleep(0.5)

    def write(self, phase, **more):
        self.ask("scoreboard players set #on mako 0")
        self.server.send("save-all flush")
        self.server.wait_for("Saved the game", 600)
        found = [
            path for path in glob.glob(os.path.join(self.world, "**", "*.dat"), recursive=True)
            if "command_storage" in path and "mako" in path[len(self.world):]
        ]
        with gzip.open(found[0]) as file:
            data = oracle.read_nbt(file.read())["data"]
        log = (data["contents"] if "contents" in data else data)["log"]

        def row(e):
            return [e["t"], e["k"], *(round(v, 3) for v in e["p"])]

        result = {
            "kinds": KINDS, "view": self.view, "sim": self.sim, "spawns": [row(e) for e in log["all"]], "counts": log["counts"],
            "snaps": [row(e) for e in log["snaps"]], **more,
        }
        with gzip.open(os.path.join(self.out, f"{self.plan}-{self.view}-{self.sim}-{phase}.json.gz"), "wt") as file:
            json.dump(result, file)
        last = log["counts"][-1]["n"] if log["counts"] else None
        print(f"{phase}: {len(log['all'])} appeared, {last} at the end, {more.get('speed')} ticks/s", flush=True)
        return result

    def phase(self, name, ticks, mode=1, **more):
        """Counts from an empty world for so many ticks."""
        begin = {k: more.pop(k) for k in ("every", "groups", "snap") if k in more}
        self.begin(mode, **begin)
        self.ask("scoreboard players set #on mako 1")
        self.ask("gamerule spawn_mobs true")
        speed = self.sprint(ticks)
        return self.write(name, ticks=ticks, speed=speed, **more)

    def stop(self):
        for bot in self.bots:
            bot.kill()
        self.server.stop()


def packs(w):
    w.go("tall")
    w.phase("tall", 12000)
    for name in ("ones", "eights", "range", "mix", "weights"):
        w.go(f"tall_{name}")
        w.phase(f"tall_{name}", 8000)
    w.go("low")
    w.phase("low", 300)
    w.phase("low_full", 3000, mode=2)
    w.ask("gamemode survival Bot")
    w.ask("effect give Bot resistance infinite 10")
    w.phase("low_survival", 100)
    w.ask("gamemode spectator Bot")
    w.phase("low_spectator", 100)
    w.ask("gamemode creative Bot")
    for difficulty in ("easy", "hard", "peaceful"):
        w.ask(f"difficulty {difficulty}")
        w.phase(f"low_{difficulty}", 100)
    w.ask("difficulty normal")
    w.go("mixed")
    w.phase("mixed_full", 3000, mode=2)
    w.go("floors", (8.5, 65, 8.5))
    w.ask("execute in mako:floors run setworldspawn 8 65 -52")
    w.phase("floors", 400)
    w.phase("floors_full", 2000, mode=2)
    w.ask("execute in minecraft:overworld run setworldspawn 0 -60 0")
    w.go("heights")
    w.build("heights", "heights")
    w.phase("heights", 30000, rows=w.meta["heights"])


def light(w):
    for depth in SKY_DEPTHS:
        w.go(f"sky{depth}")
        w.ask("time set 6000")
        w.ask("", 10)
        time.sleep(1)
        level = w.light(f"sky{depth}", (40, FEET, 40))
        for hour in (18000, 6000) if depth % 5 == 0 else (18000,):
            w.ask(f"time set {hour}")
            w.phase(f"sky{depth}_{hour}", 400, level=level)
        w.ask("time set 6000")
        w.ask("weather thunder 1000000")
        w.sprint(300)
        w.phase(f"sky{depth}_thunder", 400, level=level)
        w.ask("weather clear 1000000")
        w.sprint(300)
    w.go("sky0")
    for hour in (12500, 12900, 13100, 13200, 13350, 13500, 13650, 13700, 22300, 22500, 22700, 22850):
        w.ask(f"time set {hour}")
        w.phase(f"hour{hour}", 300)
    w.ask("time set 18000")
    w.go("glow")
    for level in (0, 1, 2, 3, 4, 5, 9, 15):
        w.build("glow", f"glow{level}")
        w.phase(f"glow{level}", 200, level=w.light("glow", (40, FEET, 40)))
    w.go("torches")
    w.build("torches", "torches")
    w.phase("torches", 600)


def sky(w):
    """The chance of one place: here every mob comes alone, so a start has three tries."""
    for depth in SKY_DEPTHS:
        w.go(f"lone{depth}")
        w.ask("time set 6000")
        w.ask("", 10)
        time.sleep(1)
        level = w.light(f"lone{depth}", (40, FEET, 40))
        for hour in (18000, 13350, 6000):
            w.ask(f"time set {hour}")
            w.phase(f"lone{depth}_{hour}", 800, level=level)


def blocks(w):
    for name in ("below", "feet", "head"):
        w.go(name)
        for n in range(w.meta[name]):
            w.build(name, f"{name}{n}")
            w.phase(f"{name}{n}", 1500, rows=w.meta[f"{name}{n}"])
    w.go("space")
    w.build("space", "space")
    w.phase("space", 1500, rows=w.meta["space"])


def leave(w):
    """Groups of mobs that stand still (kind, blocks east, blocks up, more data), and how many are left."""
    w.go("floors", (8.5, 65, 8.5))
    groups = [
        ("zombie", 20, 0, ""), ("zombie", 31, 0, ""), ("zombie", 33, 0, ""), ("zombie", 60, 0, ""),
        ("zombie", 127, 0, ""), ("zombie", 129, 0, ""), ("zombie", 5, 28, ""), ("zombie", 5, 36, ""),
        ("zombie", -5, -60, ""), ("zombie", -5, 124, ""), ("zombie", -5, 132, ""), ("zombie", 100, 84, ""),
        ("zombie", 90, 84, ""), ("zombie", -60, 0, 'CustomName:"a"'), ("zombie", -60, 4, "PersistenceRequired:1b"),
        ("creeper", -60, 8, ""), ("skeleton", -60, 12, ""), ("spider", -60, 16, ""), ("witch", -60, 20, ""),
        ("enderman", -60, 24, ""), ("cow", -60, 28, ""), ("cow", -100, 84, ""), ("bat", -60, -4, ""),
        ("zombie", 60, -12, ""), ("zombie", 60, -20, ""), ("zombie", 60, -28, ""), ("zombie", 60, -36, ""),
        ("creeper", 60, -44, ""), ("squid", 70, 0, ""), ("squid", 129, 4, ""), ("cod", 63, 4, ""), ("cod", 66, 4, ""),
        ("zombie", 0, 60, 'equipment:{mainhand:{id:"stone",count:1}}'),
    ]
    lit = {23: 15, 24: 13, 25: 12, 26: 11, 27: 15}

    def summon():
        for i, (kind, dx, dy, more) in enumerate(groups):
            x, y, z = 8.5 + dx, 65 + dy, 8.5
            if i in lit:
                w.ask(f"execute in mako:floors run fill {int(x) - 1} {y} 7 {int(x) + 1} {y} 9 light[level={lit[i]}]")
            data = [f'Tags:["g{i}","seen"]', 'attributes:[{id:"movement_speed",base:0.0},{id:"gravity",base:0.0}]']
            for _ in range(150):
                w.ask(f"execute in mako:floors run summon {kind} {x} {y} {z} {{{','.join(data + [more] * bool(more))}}}")
            w.ask("", 60)

    for name in ("leave", "leave_near"):
        w.begin(3, every=10, groups=1)
        w.ask("tick freeze", 60)
        summon()
        w.ask("team join still @e[type=!player]")
        w.ask("scoreboard players set #on mako 1")
        w.ask("tick unfreeze")
        if name == "leave":
            speed = w.sprint(6000)
        else:
            # The player comes near for a moment.
            w.sprint(500)
            w.ask("execute in mako:floors run tp Bot 58.5 65 8.5")
            w.sprint(5)
            w.ask("execute in mako:floors run tp Bot 8.5 65 8.5")
            speed = w.sprint(2000)
        w.write(name, groups=groups, lit=lit, speed=speed)
    w.go("low")
    w.begin(2, every=1)
    w.ask("scoreboard players set #on mako 1")
    w.ask("gamerule spawn_mobs true")
    w.sprint(300)
    w.ask("difficulty peaceful")
    w.sprint(20)
    w.write("to_peaceful")
    w.ask("difficulty normal")


def others(w):
    w.ask("time set 6000")
    w.go("meadow")
    w.phase("meadow", 60000)
    w.phase("meadow_full", 40000, mode=2)
    w.go("cows")
    for level in (9, 10, 11, 12):
        w.build("cows", f"glow{level}")
        w.phase(f"cows{level}", 20000, level=w.light("cows", (40, FEET, 40)))
    w.go("bats")
    w.phase("bats", 400)
    w.phase("bats_full", 3000, mode=2)
    w.go("sea", (8.5, 64, 8.5))
    w.phase("sea", 2000)
    w.phase("sea_full", 5000, mode=2)
    # Squid and fish look at the sea level, which is the bottom of a flat world.
    w.go("shallow", (8.5, -59, 8.5))
    w.phase("shallow", 1000)
    w.phase("shallow_full", 5000, mode=2)


def night(w):
    """An open plain with the game's own list of mobs, left alone: what a player meets."""
    w.go("plain")
    for n in range(12):
        w.phase(f"night{n}", 2000, mode=3, every=50, snap=1)
    for difficulty in ("easy", "hard"):
        w.ask(f"difficulty {difficulty}")
        for n in range(4):
            w.phase(f"{difficulty}{n}", 1000, mode=3, every=50, snap=1)


def caps(w):
    w.go("low")
    w.phase("full", 1000, mode=2)
    w.go("tall")
    w.phase("tall", 6000)


def pairs(w):
    w.join("Two")
    for away in (0, 40, 120, 200, 272, 400):
        w.go("low")
        w.go("low", (8.5 + away, FEET, 8.5), "Two")
        w.phase(f"two{away}", 1500, mode=2, away=away)


PLANS = {plan.__name__: plan for plan in (packs, light, sky, blocks, leave, others, night, caps, pairs)}


def bot(name):
    guests = load("lan_guest", "lan-guest.py")
    sent = {"name": name, "id": "0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c%02x" % (sum(name.encode()) & 0xFF)}
    log = {"events": []}
    answer = guests.in_play

    def in_play(guest, packet_id, body):
        answer(guest, packet_id, body)
        if packet_id == 0x46:
            # A real client says where it is now, and the server loads the chunks there.
            at = guests.read_varint(body, 0)[1]
            guest.send(0x1D, struct.pack(">3dB", *struct.unpack(">3d", body[at : at + 24]), 1))

    guests.in_play = in_play
    guest = guests.Guest(("127.0.0.1", PORT), log)
    try:
        guests.play(guest, {"stay": True}, None, sent, None, ("127.0.0.1", PORT), lambda: float("inf"))
    except guests.Closed:
        print(f"{name} left: {log['events'][-3:]}", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bot")
    parser.add_argument("--work")
    parser.add_argument("--out")
    parser.add_argument("--plan", choices=PLANS)
    parser.add_argument("--sim", type=int, default=10)
    parser.add_argument("--view", type=int, default=10)
    args = parser.parse_args()
    if args.bot:
        return bot(args.bot)
    world = World(os.path.abspath(args.work), os.path.abspath(args.out), args.plan, args.view, args.sim)
    try:
        PLANS[args.plan](world)
    finally:
        world.stop()


if __name__ == "__main__":
    main()
