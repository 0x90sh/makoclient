#!/usr/bin/env python3
"""What the real 1.21.11 server does with experience: which blocks give how much, how an amount becomes orbs, how orbs
join, fly, are picked up and grow old, what furnaces and dead players leave, and what of an orb is saved.

The server is a black box. A player without a picture (the guest of tools/lan-guest.py) joins it, digs and clicks; the
commands of the server place the blocks and read the orbs. Blocks are broken while the world stands still
(`/tick freeze`), so an orb is still where it came into the world. In the other parts the world runs, and a function of
the data pack writes down all orbs in every tick.

Usage: orexp.py <work folder> <out folder> [part ...]     (Java 21; the parts are the names in PARTS)
"""
import collections
import glob
import gzip
import importlib.util
import json
import os
import random
import shutil
import struct
import sys
import threading
import time
import traceback

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "worldgen-oracle"))
import oracle  # noqa: E402

SPEC = importlib.util.spec_from_file_location("lan_guest", os.path.join(HERE, "..", "lan-guest.py"))
lan = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(lan)

PORT = 25598
HOME = "0.5 100 0.5"
FLOOR = "0.5 200 0.5"
# Where blocks are broken: in reach of a player whose reach is 64, and too far for an orb to fly to them.
POINTS = [(s * x, y, z) for s in (1, -1) for x in range(12, 49, 5) for y in range(80, 121, 5) for z in range(-25, 26, 5)]
INDEX = {point: n for n, point in enumerate(POINTS)}
# Far enough from each other for a blast.
SPARSE = [p for p in POINTS if abs(p[0]) % 10 == 2 and p[1] % 10 == 0 and p[2] % 10 == 5]
GROUP = 6
GROUPS = [POINTS[i : i + GROUP] for i in range(0, len(POINTS) - GROUP + 1, GROUP)]
PICKAXE = "netherite_pickaxe[unbreakable={}]"
SILK = "netherite_pickaxe[unbreakable={},enchantments={silk_touch:1}]"
RECIPES = {"one": (1.0, "bedrock"), "third": (0.35, "barrier"), "tenth": (0.1, "light"), "other": (0.35, "jigsaw")}
KEPT = ("Pos", "Motion", "Value", "Count", "Age", "Health", "UUID", "OnGround")


def at(point):
    return " ".join(map(str, point))


def pack(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | y & 0xFFF)


def lp_vec3(data, i):
    first = data[i]
    if not first:
        return [0.0, 0.0, 0.0], i + 1
    packed = first | data[i + 1] << 8 | struct.unpack(">I", data[i + 2 : i + 6])[0] << 16
    scale, i = first & 3, i + 6
    if first & 4:
        more, i = lan.read_varint(data, i)
        scale |= more << 2
    return [((min(packed >> s & 0x7FFF, 32766) * 2.0) / 32766.0 - 1.0) * scale for s in (3, 18, 33)], i


class Bot:
    def __init__(self, name="Bot"):
        self.guest = lan.Guest(("127.0.0.1", PORT), {"events": []})
        self.lock = threading.Lock()
        self.sequence = self.acknowledged = 0
        self.window = None
        self.joined = threading.Event()
        self.log, self.logging, self.orbs, self.alive = [], False, set(), True
        self.send(0x00, lan.varint(lan.PROTOCOL) + lan.string("127.0.0.1") + struct.pack(">H", PORT) + lan.varint(2))
        self.send(0x00, lan.string(name) + bytes(15) + b"\x01")
        threading.Thread(target=self.run, daemon=True).start()
        if not self.joined.wait(60):
            raise SystemExit(f"the player never joined: {self.guest.log['events'][-5:]}")

    def send(self, packet_id, body=b""):
        with self.lock:
            self.guest.send(packet_id, body)

    def run(self):
        try:
            while self.alive:
                found = self.guest.read(0.5)
                if found:
                    self.heard(*found)
        except lan.Closed:
            self.alive = False
        except Exception:
            traceback.print_exc()
            self.alive = False

    def heard(self, packet_id, body):
        with self.lock:
            if self.guest.state == "login":
                return lan.in_login(self.guest, {}, None, None, packet_id, body)
            if self.guest.state == "configuration":
                return lan.in_configuration(self.guest, packet_id, body)
            if packet_id != 0x44:
                lan.in_play(self.guest, packet_id, body)
        if packet_id == 0x30:
            self.send(0x2B)
            self.joined.set()
        elif packet_id == 0x04:
            self.acknowledged = lan.read_varint(body, 0)[0]
        elif packet_id == 0x39:
            self.window = lan.read_varint(body, 0)[0]
        elif packet_id == 0x20:
            print("the player was sent away:", body[:200], flush=True)
        if self.logging:
            self.note(packet_id, body)

    def note(self, packet_id, body):
        number, i = lan.read_varint(body, 0) if packet_id in (0x01, 0x33, 0x23, 0x61, 0x63, 0x7B) else (0, 0)
        if packet_id == 0x55:
            self.log.append(["tick", lan.nbt(body, 1, body[0])[0]])
        elif packet_id == 0x01:
            uuid = body[i : i + 16].hex()
            kind, i = lan.read_varint(body, i + 16)
            place = struct.unpack(">3d", body[i : i + 24])
            motion, i = lp_vec3(body, i + 24)
            self.orbs.add(number)
            self.log.append(["spawn", number, uuid, kind, place, motion])
        elif packet_id == 0x65:
            level, i = lan.read_varint(body, 4)
            self.log.append(["experience", struct.unpack(">f", body[:4])[0], level, lan.read_varint(body, i)[0]])
        elif packet_id == 0x7A:
            thing, i = lan.read_varint(body, 0)
            who, i = lan.read_varint(body, i)
            self.log.append(["take", thing, who, lan.read_varint(body, i)[0]])
        elif packet_id == 0x4B:
            count, i = lan.read_varint(body, 0)
            gone = []
            for _ in range(count):
                one, i = lan.read_varint(body, i)
                gone.append(one)
            self.log.append(["remove", gone])
        elif packet_id == 0x73:
            self.log.append(["sound", body.hex()])
        elif number not in self.orbs:
            return
        elif packet_id == 0x33:
            self.log.append(["move", number, struct.unpack(">3h", body[i : i + 6]), body[i + 6]])
        elif packet_id == 0x63:
            self.log.append(["motion", number, lp_vec3(body, i)[0]])
        elif packet_id in (0x23, 0x7B):
            self.log.append(["place", packet_id, number, struct.unpack(">6d", body[i : i + 48]), body[-1]])
        elif packet_id == 0x61:
            self.log.append(["data", number, body[i:].hex()])

    def dig(self, points):
        for point in points:
            self.sequence += 1
            self.send(0x28, lan.varint(0) + pack(*point) + b"\x01" + lan.varint(self.sequence))
        self.settle()

    def use(self, point):
        self.window = None
        self.sequence += 1
        where = lan.varint(1) + struct.pack(">3f", 0.5, 1.0, 0.5) + b"\x00\x00"
        self.send(0x3F, lan.varint(0) + pack(*point) + where + lan.varint(self.sequence))
        self.settle()

    def settle(self):
        end = time.time() + 20
        while self.acknowledged < self.sequence:
            if time.time() > end or not self.alive:
                raise RuntimeError(f"no answer to {self.sequence}, only to {self.acknowledged}")
            time.sleep(0.01)

    def click(self, slot, button, mode):
        where = lan.varint(self.window) + lan.varint(0) + struct.pack(">hb", slot, button)
        self.send(0x11, where + lan.varint(mode) + lan.varint(0) + b"\x00")

    def close(self):
        if self.window is not None:
            self.send(0x12, lan.varint(self.window))

    def respawn(self):
        self.send(0x0B, lan.varint(0))
        time.sleep(1)
        self.send(0x2B)
        time.sleep(4)


FUNCTIONS = {
    "tick": ["execute if data storage mako:now {on:1b} run function mako:record"],
    "record": [
        "execute store result score t mako run time query gametime",
        "data modify storage mako:rec ticks append value {orbs:[]}",
        "execute store result storage mako:rec ticks[-1].t int 1 run scoreboard players get t mako",
        "execute as @a run data modify storage mako:rec ticks[-1].xp set from entity @s XpTotal",
        "execute as @e[type=experience_orb] run data modify storage mako:rec ticks[-1].orbs append from entity @s",
        'title @a actionbar {"score":{"name":"t","objective":"mako"}}',
    ],
    "clear": ["kill @e[type=!player]"] + [f"setblock {at(p)} air strict" for p in POINTS],
    "place": [f"$setblock {at(p)} $(block) strict" for p in POINTS],
    "sparse": [f"$setblock {at(p)} $(block) strict" for p in SPARSE],
    "left": [
        f"execute unless block {at(p)} air run data modify storage mako:bulk rounds[-1].left append value {n}"
        for n, p in enumerate(POINTS)
    ],
    "collect": [
        "data modify storage mako:bulk rounds append value {orbs:[],left:[]}",
        "execute as @e[type=experience_orb] run function mako:collect_one",
        "function mako:left",
    ],
    "collect_one": ["data modify storage mako:now one set value {}"]
    + [f"data modify storage mako:now one.{k} set from entity @s {k}" for k in ("Pos", "Motion", "Value", "Count")]
    + ["data modify storage mako:bulk rounds[-1].orbs append from storage mako:now one"],
    "collect_all": [
        "data modify storage mako:bulk rounds append value {orbs:[]}",
        "execute as @e[type=experience_orb] run data modify storage mako:bulk rounds[-1].orbs append from entity @s",
    ],
    **{f"place{n}": [f"$setblock {at(p)} $(block) strict" for p in group] for n, group in enumerate(GROUPS)},
}


class World:
    def __init__(self, work, out):
        self.out = out
        self.jar, _ = oracle.fetch_jars("1.21.11", work)
        self.reports = os.path.join(work, "generated")
        oracle.run_reports(self.jar, self.reports)
        self.root = os.path.join(work, "world-orexp")
        shutil.rmtree(self.root, ignore_errors=True)
        self.world = os.path.join(self.root, "world")
        self.write_pack()
        with open(os.path.join(self.root, "eula.txt"), "w") as f:
            f.write("eula=true\n")
        settings = json.dumps({"layers": [], "biome": "minecraft:the_void"}).replace(":", "\\:")
        props = {
            "level-name": "world",
            "level-seed": "1",
            "level-type": "minecraft\\:flat",
            "generator-settings": settings,
            "generate-structures": "false",
            "online-mode": "false",
            "max-tick-time": "-1",
            "spawn-protection": "0",
            "pause-when-empty-seconds": "-1",
            "server-port": str(PORT),
            "view-distance": "10",
            "simulation-distance": "5",
            "allow-flight": "true",
            "gamemode": "survival",
            "difficulty": "easy",
        }
        with open(os.path.join(self.root, "server.properties"), "w") as f:
            f.writelines(f"{k}={v}\n" for k, v in props.items())
        self.marks = 0
        self.start()

    def start(self):
        self.server = oracle.Server(self.jar, self.root)
        self.server.wait_for("Done (", 600)

    def write_pack(self):
        pack_dir = os.path.join(self.world, "datapacks", "mako")
        functions = os.path.join(pack_dir, "data", "mako", "function")
        recipes = os.path.join(pack_dir, "data", "mako", "recipe")
        tags = os.path.join(pack_dir, "data", "minecraft", "tags", "function")
        for path in (functions, recipes, tags):
            os.makedirs(path)
        with open(os.path.join(pack_dir, "pack.mcmeta"), "w") as f:
            json.dump({"pack": {"description": "mako", "min_format": [94, 1], "max_format": [94, 1]}}, f)
        for name, (experience, ingredient) in RECIPES.items():
            recipe = {
                "type": "minecraft:smelting",
                "ingredient": f"minecraft:{ingredient}",
                "cookingtime": 20,
                "experience": experience,
                "result": {"id": "minecraft:diamond"},
            }
            with open(os.path.join(recipes, name + ".json"), "w") as f:
                json.dump(recipe, f)
        with open(os.path.join(tags, "tick.json"), "w") as f:
            json.dump({"values": ["mako:tick"]}, f)
        for name, lines in FUNCTIONS.items():
            with open(os.path.join(functions, name + ".mcfunction"), "w") as f:
                f.write("\n".join(lines) + "\n")

    def ask(self, *commands):
        """Runs console commands, waits until the server is past them, and returns what it said."""
        self.marks += 1
        for command in commands:
            self.server.send(command)
        self.server.send(f"say mark {self.marks}")
        said, end = [], time.time() + 600
        while time.time() < end:
            try:
                line = self.server.lines.get(timeout=1).rstrip()
            except oracle.queue.Empty:
                if self.server.proc.poll() is not None:
                    raise SystemExit("the server is gone")
                continue
            if f"mark {self.marks}" in line:
                return said
            said.append(line.split("]: ", 1)[-1])
        raise SystemExit("the server does not answer")

    def now(self):
        for line in self.ask("time query gametime"):
            words = line.split()
            if words and words[-1].isdigit():
                return int(words[-1])
        raise RuntimeError("no time")

    def wait(self, ticks):
        """Lets the running world go on for at least `ticks`."""
        until = self.now() + ticks
        while self.now() < until:
            time.sleep(0.05)

    def storage(self):
        self.ask("save-all flush")
        found = glob.glob(os.path.join(self.world, "**", "command_storage_mako.dat"), recursive=True)
        found += glob.glob(os.path.join(self.world, "**", "mako", "command_storage.dat"), recursive=True)
        with gzip.open(found[0]) as f:
            return oracle.read_nbt(f.read())["data"]["contents"]

    def bulk(self):
        rounds = self.storage().get("bulk", {}).get("rounds", [])
        self.ask("data remove storage mako:bulk rounds")
        return rounds

    def outfit(self):
        self.ask(
            "gamemode survival Bot",
            "attribute Bot block_interaction_range base set 64",
            "attribute Bot block_break_speed base set 1024",
        )

    def join(self):
        self.bot = Bot()
        self.outfit()
        self.ask(f"tp Bot {HOME} 0 0")
        time.sleep(4)

    def prepare(self):
        said = self.ask(
            "gamerule max_command_sequence_length 20000000",
            "gamerule spawn_mobs false",
            "gamerule random_tick_speed 0",
            "gamerule immediate_respawn false",
            "gamerule command_block_output false",
            "scoreboard objectives add mako dummy",
            "forceload add -64 -40 63 40",
            "setblock 0 99 0 stone",
            "fill -24 199 -24 24 199 24 stone",
        )
        print("\n".join(said), flush=True)

    def hold(self, item):
        self.ask(f"item replace entity Bot weapon.mainhand with {item}")

    def put(self, place):
        self.ask("kill @e[type=!player]", f"tp Bot {place}", "experience set Bot 0 points", "experience set Bot 0 levels")

    def save(self, name, value):
        with open(os.path.join(self.out, name + ".json"), "w") as f:
            json.dump(value, f, separators=(",", ":"))


def clean(value):
    if isinstance(value, dict):
        return {k: clean(v) for k, v in value.items()}
    if isinstance(value, list):
        return [clean(v) for v in value]
    return value.hex() if isinstance(value, bytes) else value


def by_block(found):
    """The orbs of a round, by the number of the block they came from."""
    cells = collections.defaultdict(list)
    for orb in found["orbs"]:
        x, y, z = (int(c // 1) for c in orb["Pos"])
        sign = 1 if x >= 0 else -1
        point = (sign * (round((abs(x) - 12) / 5) * 5 + 12), round(y / 5) * 5, round(z / 5) * 5)
        cells[INDEX.get(point, -1)].append(orb)
    return cells


def split_text(orbs):
    return "+".join(str(v) for v in sorted((o["Value"] for o in orbs for _ in range(o["Count"])), reverse=True))


def block_text(name, props):
    return name + (f"[{','.join(f'{k}={v}' for k, v in sorted(props.items()))}]" if props else "")


def scan(world):
    """Every block that exists, each of its properties at each value."""
    with open(os.path.join(world.reports, "reports", "blocks.json")) as f:
        report = json.load(f)
    plain, all_of_them = [], []
    for full, info in sorted(report.items()):
        default = next(s for s in info["states"] if s.get("default")).get("properties", {})
        plain.append(block_text(full, default))
        all_of_them.append(block_text(full, default))
        for key, values in info.get("properties", {}).items():
            all_of_them += [block_text(full, {**default, key: value}) for value in values if value != default[key]]
    found = {"blocks": len(plain), "samples of each": GROUP}
    for tool, held, asked in (("pickaxe", PICKAXE, all_of_them), ("hand", "air", plain)):
        world.hold(held)
        starts = range(0, len(asked), len(GROUPS))
        for start in starts:
            part = asked[start : start + len(GROUPS)]
            placed = [f'function mako:place{n} {{block:"{block}"}}' for n, block in enumerate(part)]
            world.ask("function mako:clear", *placed)
            world.bot.dig([p for group in GROUPS[: len(part)] for p in group])
            world.ask("function mako:collect")
        gives, left = {}, []
        for start, found_round in zip(starts, world.bulk()):
            part = asked[start : start + len(GROUPS)]
            for cell, orbs in by_block(found_round).items():
                known = 0 <= cell // GROUP < len(part)
                gives.setdefault(part[cell // GROUP] if known else "?", []).append(split_text(orbs))
            counts = collections.Counter(cell // GROUP for cell in found_round["left"])
            left += [part[n].split("[")[0] for n, count in counts.items() if n < len(part) and count == GROUP]
        found[tool] = {"asked": len(asked), "gives": gives, "not broken": sorted(set(left))}
        print(tool, {k: len(v) for k, v in gives.items()}, flush=True)
    return found


GIVING = [
    "coal_ore",
    "deepslate_coal_ore",
    "diamond_ore",
    "deepslate_diamond_ore",
    "emerald_ore",
    "deepslate_emerald_ore",
    "lapis_ore",
    "deepslate_lapis_ore",
    "redstone_ore",
    "deepslate_redstone_ore",
    "nether_quartz_ore",
    "nether_gold_ore",
    "spawner",
    "trial_spawner",
    "sculk",
    "sculk_sensor",
    "calibrated_sculk_sensor",
    "sculk_catalyst",
    "sculk_shrieker",
    "creaking_heart[natural=true]",
    "creaking_heart[natural=false]",
]


def blast(world, points):
    world.ask(
        *(f"execute positioned {at(p)} run summon tnt ~1.5 ~ ~ {{fuse:0s,NoGravity:1b}}" for p in points), "tick step 2"
    )
    time.sleep(3)


def amounts(world):
    """How much each block gives, with many samples and with other tools."""
    wooden, stone = "wooden_pickaxe[unbreakable={}]", "stone_pickaxe[unbreakable={}]"
    fortune, hoe = "netherite_pickaxe[unbreakable={},enchantments={fortune:3}]", "netherite_hoe[unbreakable={}]"
    cases = [(block, PICKAXE, 2) for block in GIVING + ["iron_ore", "gold_ore", "copper_ore", "infested_stone"]]
    for block in GIVING:
        cases += [(block, "air", 1), (block, SILK, 1), (block, wooden, 1)]
    cases += [(block, fortune, 2) for block in ("coal_ore", "diamond_ore", "redstone_ore", "sculk")]
    cases += [(block, hoe, 1) for block in ("coal_ore", "sculk", "sculk_sensor", "spawner", GIVING[-2])]
    cases += [(block, stone, 1) for block in ("diamond_ore", "redstone_ore", "lapis_ore")]
    result = []

    def run(block, tool, rounds=1, how="player", act=None, points=POINTS):
        world.hold(tool)
        for _ in range(rounds):
            place = "place" if points is POINTS else "sparse"
            world.ask("function mako:clear", f'function mako:{place} {{block:"{block}"}}')
            act() if act else world.bot.dig(points)
            world.ask("function mako:collect")
        sums, splits, left, places = collections.Counter(), collections.Counter(), 0, []
        for found in world.bulk():
            cells = by_block(found)
            left += len(found["left"])
            for cell in (INDEX[p] for p in points):
                orbs = cells.get(cell, [])
                sums[sum(o["Value"] * o["Count"] for o in orbs)] += 1
                splits[split_text(orbs)] += 1
                for o in orbs[: 400 - len(places)]:
                    off = [o["Pos"][i] - POINTS[cell][i] for i in range(3)]
                    places.append(off + o["Motion"] + [o["Value"], o["Count"]])
        row = {
            "block": block,
            "tool": tool,
            "how": how,
            "samples": rounds * len(points),
            "left": left,
            "sums": dict(sorted(sums.items())),
            "splits": dict(splits),
            "orbs": places,
        }
        result.append(row)
        print(block, tool, how, row["sums"], "left", left, flush=True)

    for block, tool, rounds in cases:
        run(block, tool, rounds)
    for block in ("coal_ore", "diamond_ore", "redstone_ore", "spawner", "sculk"):
        run(block, PICKAXE, 1, "setblock destroy", lambda: world.ask(*(f"setblock {at(p)} air destroy" for p in POINTS)))
        run(block, PICKAXE, 2, "tnt beside it", lambda: blast(world, SPARSE), SPARSE)
    world.ask("gamerule block_drops false")
    for block in ("diamond_ore", "sculk"):
        run(block, PICKAXE, 1, "gamerule block_drops false")
    world.ask("gamerule block_drops true", "gamemode creative Bot")
    for block in ("diamond_ore", "sculk"):
        run(block, PICKAXE, 1, "creative")
    world.ask("gamemode survival Bot")
    return result


def furnace(recipes, block="furnace", count=0):
    used = ",".join(f'"mako:{name}":{times}' for name, times in recipes.items())
    items = f'Items:[{{Slot:2b,id:"minecraft:diamond",count:{count}}}],' if count else ""
    return f"{block}{{{items}RecipesUsed:{{{used}}}}}"


def splits(world):
    """Furnaces that hold an exact amount: what orbs it becomes."""
    world.hold(PICKAXE)
    rng = random.Random(7)
    most = len(POINTS) - 300
    asked = list(range(1, most + 1)) + [rng.randrange(most, 40000) for _ in range(300)]
    for _ in range(2):
        world.ask("function mako:clear", *(f"setblock {at(p)} {furnace({'one': n})} strict" for p, n in zip(POINTS, asked)))
        world.bot.dig(POINTS)
        world.ask("function mako:collect")
    exact, places = [], []
    for found in world.bulk():
        cells = by_block(found)
        exact.append([[n, split_text(cells.get(i, []))] for i, n in enumerate(asked)])
        for cell, orbs in cells.items():
            for o in orbs[: max(0, 1000 - len(places))]:
                places.append([o["Pos"][i] - POINTS[cell][i] for i in range(3)] + o["Motion"] + [o["Value"], o["Count"]])
    return {"exact": exact, "orbs": places}


def parts(world):
    """What a furnace leaves when each of its recipes is worth a part of a point."""
    world.hold(PICKAXE)
    cases = {
        "third 1": {"third": 1},
        "third 10": {"third": 10},
        "tenth 1": {"tenth": 1},
        "tenth 33": {"tenth": 33},
        "third 1 other 1": {"third": 1, "other": 1},
        "one 3 third 1": {"one": 3, "third": 1},
    }
    result = {}
    for name, recipes in cases.items():
        for _ in range(2):
            world.ask("function mako:clear", *(f"setblock {at(p)} {furnace(recipes)} strict" for p in POINTS))
            world.bot.dig(POINTS)
            world.ask("function mako:collect")
        count = collections.Counter()
        for found in world.bulk():
            cells = by_block(found)
            count.update(split_text(cells.get(cell, [])) for cell in range(len(POINTS)))
        result[name] = dict(count)
        print(name, result[name], flush=True)
    return result


def breaking(world):
    """All the ways a furnace with 10 points can go, and many furnaces at one place."""
    result = {}
    some = SPARSE[:60]
    for way in ("pickaxe", "hand", "silk", "smoker", "blast_furnace", "creative", "setblock destroy", "setblock", "no drops", "tnt"):
        block = way if way in ("smoker", "blast_furnace") else "furnace"
        world.hold({"hand": "air", "silk": SILK}.get(way, PICKAXE))
        world.ask("function mako:clear", *(f"setblock {at(p)} {furnace({'one': 10}, block)} strict" for p in some))
        if way == "creative":
            world.ask("gamemode creative Bot")
        if way == "no drops":
            world.ask("gamerule block_drops false")
        if way == "tnt":
            blast(world, some)
        elif way.startswith("setblock"):
            world.ask(*(f"setblock {at(p)} air {way[9:]}" for p in some))
        else:
            world.bot.dig(some)
        world.ask("gamemode survival Bot", "gamerule block_drops true", "function mako:collect")
        found = world.bulk()[-1]
        cells = by_block(found)
        result[way] = {
            "orbs": dict(collections.Counter(split_text(cells.get(INDEX[p], [])) for p in some)),
            "left": len({INDEX[p] for p in some} & set(found["left"])),
        }
        print(way, result[way], flush=True)
    # Nothing moves here: do new orbs join the ones that are there already?
    world.hold(PICKAXE)
    for name, points in (("120 times 10 points at one place", 10), ("120 times 3 points at one place", 3)):
        world.ask("function mako:clear")
        for _ in range(120):
            world.ask(f"setblock {at(POINTS[0])} {furnace({'one': points})} strict")
            world.bot.dig(POINTS[:1])
        world.ask("function mako:collect_all")
        result[name] = [{k: clean(o[k]) for k in KEPT if k in o} for o in world.bulk()[-1]["orbs"]]
    return result


def windows(world):
    """Taking the output of a furnace in every way a window has."""
    spot = "4 200 4"
    world.put(FLOOR)
    time.sleep(1)
    result = {}
    ways = {
        "all": (2, 0, 0),
        "half": (2, 1, 0),
        "shift": (2, 0, 1),
        "key 1": (2, 0, 2),
        "drop one": (2, 0, 4),
        "drop all": (2, 1, 4),
        "shift with room for four": (2, 0, 1),
        "close without taking": None,
    }
    for name, click in ways.items():
        world.put(FLOOR)
        world.ask("clear Bot", f"setblock {spot} air strict", f"setblock {spot} {furnace({'one': 10}, count=10)} strict")
        if "room" in name:
            slots = [f"hotbar.{i}" for i in range(9)] + [f"inventory.{i}" for i in range(27)]
            world.ask(*(f"item replace entity Bot {slot} with dirt 64" for slot in slots))
            world.ask("item replace entity Bot inventory.5 with diamond 60")
        steps = []
        for _ in range(2):
            world.bot.use((4, 200, 4))
            time.sleep(0.5)
            opened = world.bot.window
            if click and opened is not None:
                world.bot.click(*click)
                time.sleep(0.5)
            world.ask("function mako:collect_all")
            said = world.ask(f"data get block {spot}", "data get entity Bot XpTotal", "data get entity Bot Pos")
            world.bot.close()
            time.sleep(0.2)
            steps.append({"window": opened, "said": said})
        result[name] = {"steps": steps, "orbs": clean([found["orbs"] for found in world.bulk()])}
        print(name, json.dumps(result[name])[:700], flush=True)
    world.ask("kill @e[type=!player]", "clear Bot", f"setblock {spot} air strict")
    return result


def smelting(world):
    """What a furnace keeps while it works and when a hopper empties it."""
    full = '{Items:[{Slot:0b,id:"minecraft:barrier",count:5},{Slot:1b,id:"minecraft:coal",count:2}],cooking_total_time:20s}'
    world.put(HOME)
    world.ask("setblock 4 200 4 hopper", f"setblock 4 201 4 furnace{full}", f"setblock 8 200 4 furnace{full}")
    world.wait(140)
    said = world.ask("data get block 4 201 4", "data get block 8 200 4", "data get block 4 200 4 Items")
    world.ask("setblock 4 201 4 air strict", "setblock 4 200 4 air strict", "setblock 8 200 4 air strict")
    return said


def paying(world):
    """The output of a furnace is taken while the world runs: where the orbs come from and when they are taken."""
    world.put(FLOOR)
    world.ask("clear Bot", f"setblock 4 200 4 {furnace({'one': 300}, count=10)} strict", "tick unfreeze")
    world.ask("data remove storage mako:rec ticks", "data modify storage mako:now on set value 1b")
    world.bot.log, world.bot.logging = [], True
    world.bot.use((4, 200, 4))
    time.sleep(0.5)
    world.bot.click(2, 0, 0)
    world.wait(60)
    world.ask("data modify storage mako:now on set value 0b", "setblock 4 200 4 air strict", "clear Bot")
    world.bot.logging = False
    ticks = world.storage()["rec"]["ticks"]
    for tick in ticks:
        tick["orbs"] = [{k: o[k] for k in KEPT if k in o} for o in tick["orbs"]]
    return {"ticks": clean(ticks), "packets": world.bot.log}


def hard(world):
    """Blocks that even this player does not break at once."""
    world.ask("effect give Bot haste infinite 255 true")
    time.sleep(1)
    result = {}
    for block in ("trial_spawner", "vault", "ancient_debris", "obsidian", "ender_chest"):
        for tool in (PICKAXE, "air"):
            world.hold(tool)
            world.ask("function mako:clear", f'function mako:place {{block:"{block}"}}')
            world.bot.dig(POINTS)
            world.ask("function mako:collect")
            found = world.bulk()[-1]
            result[f"{block} {tool}"] = {"orbs": len(found["orbs"]), "left": len(found["left"]), "asked": len(POINTS)}
    world.ask("effect clear Bot")
    print(result, flush=True)
    return result


def deaths(world):
    """What a dead player leaves, and where."""
    result = []
    cases = ((0, 5), (1, 0), (1, 8), (2, 0), (5, 3), (7, 0), (14, 0), (15, 0), (30, 20), (100, 0))
    world.ask("tick freeze")
    time.sleep(4)
    for levels, points in cases:
        world.put(FLOOR)
        world.ask(f"experience set Bot {levels} levels", f"experience set Bot {points} points")
        before = world.ask("data get entity Bot XpTotal")
        world.ask("kill Bot", "function mako:collect")
        found = world.bulk()[-1]["orbs"]
        world.bot.respawn()
        after = world.ask("data get entity Bot XpTotal")
        result.append({"levels": levels, "points": points, "before": before, "after": after, "orbs": clean(found)})
        print(levels, points, split_text(found), before, after, flush=True)
    world.outfit()
    return result


def record(world, name, setup, ticks, then=()):
    """Runs the world on and writes down all orbs in each tick, and what the player hears about them."""
    world.ask("data remove storage mako:rec ticks")
    world.bot.log, world.bot.logging = [], True
    world.ask("tick freeze", "data modify storage mako:now on set value 1b", *setup, "tick unfreeze")
    for pause, commands in then:
        world.ask(*commands)
        world.wait(pause)
    world.wait(ticks)
    world.ask("data modify storage mako:now on set value 0b")
    world.bot.logging = False
    found = world.storage().get("rec", {}).get("ticks", [])
    world.ask("data remove storage mako:rec ticks")
    for tick in found:
        tick["orbs"] = [{k: o[k] for k in KEPT if k in o} for o in tick["orbs"]]
    print(name, len(found), "ticks,", len(world.bot.log), "packets", flush=True)
    return {"name": name, "ticks": clean(found), "packets": world.bot.log}


def orb(x, y, z, value=3, motion=(0, 0, 0), more=""):
    speed = ",".join(f"{v}d" for v in motion)
    return f"summon experience_orb {x} {y} {z} {{Value:{value}s,Motion:[{speed}]{more}}}"


def joining(world):
    """Orbs that lie together, far from the player."""
    result = []
    world.put(HOME)
    setup = [orb(4.5, 200, 4.5, 3, more=f",Age:{i * 7}s") for i in range(200)]
    result.append(record(world, "200 of value 3 at one place, each 7 ticks older", setup, 130))
    world.put(HOME)
    setup = [orb(4.5, 200, 4.5, v) for _ in range(60) for v in (1, 3, 7)]
    result.append(record(world, "60 each of values 1, 3 and 7 at one place", setup, 130))
    for away in (3.0, 2.2):
        world.put(HOME)
        setup = [orb(4.5, 204, 4.5, more=",NoGravity:1b,Age:500s") for _ in range(40)]
        setup += [orb(4.5 - away, 204, 4.5, 3, (0.1, 0, 0), f",NoGravity:1b,Age:{i * 3}s") for i in range(40)]
        result.append(record(world, f"40 that lie there for 500 ticks, and 40 younger ones that come from {away}", setup, 80))
    return result


GAPS = (0.2, 0.3, 0.4, 0.45, 0.5, 0.55, 0.6, 0.7, 0.75, 0.8, 0.9, 0.95, 1.0, 1.05, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5)


def gaps(world):
    """From how far away two orbs join. Orbs only join when their ids are the same modulo 40, so 40 and 40 are needed."""
    result = []
    bases = [(-20.0 + 8 * (n % 6), 204.0, -18.0 + 10 * (n // 6)) for n in range(len(GAPS))]
    for axis in (0, 1, 2):
        world.put(HOME)
        setup = []
        for base, gap in zip(bases, GAPS):
            other = list(base)
            other[axis] += gap
            setup += [orb(*base, more=",NoGravity:1b")] * 40 + [orb(*other, more=",NoGravity:1b")] * 40
        world.ask("tick freeze", *setup, "tick unfreeze")
        world.wait(50)
        world.ask("function mako:collect_all")
        orbs = world.bulk()[-1]["orbs"]
        for base, gap in zip(bases, GAPS):
            mine = [o for o in orbs if abs(o["Pos"][0] - base[0]) < 3.5 and abs(o["Pos"][2] - base[2]) < 4.5]
            first = sum(abs(o["Pos"][axis] - base[axis]) < 0.01 for o in mine)
            result.append({"axis": axis, "gap": gap, "first place": first, "second place": len(mine) - first})
            print(result[-1], flush=True)
    return result


def adding(world):
    """A new amount where orbs lie already, in a world that stands still: when does it join one of them?"""
    world.hold(PICKAXE)
    world.ask("function mako:clear")
    world.bot.log, world.bot.logging = [], True
    for _ in range(250):
        world.ask(f"setblock {at(POINTS[0])} {furnace({'one': 3})} strict")
        world.bot.dig(POINTS[:1])
        world.ask("function mako:collect_all")
    world.bot.logging = False
    ids = {entry[2]: entry[1] for entry in world.bot.log if entry[0] == "spawn"}
    steps = []
    for found in world.bulk():
        uuids = ["".join(f"{part & 0xFFFFFFFF:08x}" for part in o["UUID"]) for o in found["orbs"]]
        steps.append({ids.get(uuid, uuid): o["Count"] for uuid, o in zip(uuids, found["orbs"])})
    distances = []
    asked = [(axis, sign * gap) for axis in (0, 1, 2) for sign in (1, -1) for gap in GAPS]
    for turn in range(2):
        spots = SPARSE[turn * len(asked) :][: len(asked)]
        world.ask("function mako:clear")
        lines = []
        for (axis, gap), point in zip(asked, spots):
            place = [c + 0.5 for c in point]
            place[axis] += gap
            lines += [orb(*place)] * 40 + [f"setblock {at(point)} {furnace({'one': 3})} strict"]
        world.ask(*lines)
        world.bot.dig(spots)
        world.ask("function mako:collect_all")
        orbs = world.bulk()[-1]["orbs"]
        for (axis, gap), point in zip(asked, spots):
            mine = [o for o in orbs if all(abs(o["Pos"][i] - point[i] - 0.5) < 3.5 for i in range(3))]
            distances.append({"axis": axis, "gap": gap, "joined": max(o["Count"] for o in mine) == 2, "orbs": len(mine)})
    print([(d["axis"], d["gap"]) for d in distances if d["joined"]], flush=True)
    return {"one place": steps, "distances": distances}


def flying(world):
    """Orbs that fly, roll, swim and go to a player, tick by tick. All values differ, so none join."""
    rng = random.Random(3)
    some = lambda low, high: round(rng.uniform(low, high), 3)  # noqa: E731
    result = []
    world.put(HOME)
    setup = [
        orb(some(-15, 15), some(200, 205), some(-15, 15), 100 + i, [some(-0.3, 0.3) for _ in range(3)]) for i in range(20)
    ]
    result.append(record(world, "free", setup, 120))
    world.put(FLOOR)
    setup = [orb(0.5 + d, 200, 0.5, 100 + i) for i, d in enumerate((3, 5, 7, 7.5, 7.9, 8.1, 9))]
    setup += [orb(0.5, 200 + d, -1.5, 200 + i) for i, d in enumerate((3, 6, 7.5))]
    setup += [orb(-3.5, 200.5, 4.5, 300, (0.2, 0.3, 0.1)), orb(0.5, 200.5, 6.5, 301, (0.0, 0.2, 0.4))]
    result.append(record(world, "towards a player", setup, 120))
    world.put(FLOOR)
    world.ask("gamemode spectator Bot")
    result.append(record(world, "a spectator", [orb(3.5, 200, 0.5, 100)], 30))
    world.ask("gamemode survival Bot")
    world.put(HOME)
    world.ask("fill -7 198 -7 7 198 7 stone", "fill -6 199 -6 6 199 6 water")
    result.append(record(world, "water", [orb(-2.5 + i, 200.5, 1.5, 100 + i, (0.05, 0, 0)) for i in range(5)], 80))
    world.ask("fill -6 199 -6 6 199 6 stone")
    return result


def taking(world):
    """When and from where a player takes an orb."""
    result = []
    world.put(FLOOR)
    setup = [orb(0.5, 200, 0.5, 100 + i) for i in range(16)]
    result.append(record(world, "16 different ones at the feet", setup, 80))
    world.put(FLOOR)
    result.append(record(world, "one with a count of 6", [orb(0.5, 200, 0.5, 11, more=",Count:6")], 50))
    world.put(FLOOR)
    result.append(record(world, "one alone", [orb(0.5, 200, 0.5, 11)], 20))
    rng = random.Random(11)
    some = lambda low, high: round(rng.uniform(low, high), 3)  # noqa: E731
    world.put(FLOOR)
    then = [
        (7, [orb(some(-2, 3), some(200, 203), some(-2, 3), 1000 + i, [some(-0.3, 0.3) for _ in range(3)])])
        for i in range(150)
    ]
    result.append(record(world, "one after the other from all sides", [], 40, then))
    world.put(FLOOR)
    world.ask("gamemode creative Bot")
    result.append(record(world, "a player in Creative", [orb(3.5, 200, 0.5, 100)], 40))
    world.ask("gamemode survival Bot")
    second = Bot("Second")
    world.ask(f"tp Second {FLOOR}")
    time.sleep(4)
    world.put(FLOOR)
    setup = [orb(0.5, 200, 0.5, 100 + i) for i in range(16)]
    result.append(record(world, "16 different ones at the feet of two players", setup, 50))
    second.alive = False
    second.guest.sock.close()
    return result


def ages(world):
    """How long an orb lives, where nobody is, and what hurts it."""
    result = []
    world.put(HOME)
    setup = [
        orb(2.5 + i, 200, 3.5, 100 + i, more=f",Age:{age}s") for i, age in enumerate((5900, 5950, 5980, 5999, 6000, 32000))
    ]
    result.append(record(world, "old ones: 5900, 5950, 5980, 5999, 6000, 32000", setup, 120))
    world.put(HOME)
    world.ask(
        "setblock 4 200 4 lava",
        "setblock 8 200 4 fire",
        "setblock 12 200 4 cactus",
        "setblock 16 200 4 campfire",
        "setblock -4 199 4 magma_block",
    )
    spots = ((4.5, 200.3), (8.5, 200.1), (12.5, 201.2), (16.5, 200.6), (-3.5, 200.1))
    setup = [orb(x, y, 4.5, 100 + i) for i, (x, y) in enumerate(spots)]
    result.append(record(world, "lava 100, fire 101, cactus 102, campfire 103, magma 104", setup, 120))
    world.ask("fill -4 200 0 20 200 10 air", "fill -24 199 -24 24 199 24 stone")
    world.put(HOME)
    still = ",NoGravity:1b,Age:5s"
    world.ask(orb(-118.5, 200, 0.5, 200, more=still), orb(-40.5, 200, 60.5, 201, more=still))
    world.wait(100)
    world.ask("function mako:collect_all")
    name = "after 100 ticks, 119 blocks (200) and 72 blocks (201) from the player; simulation distance 5"
    result.append({"name": name, "orbs": clean(world.bulk()[-1]["orbs"])})
    world.put(HOME)
    setup = [orb(2.5 + 2 * i, 200, 3.5, 100 + i) for i in range(6)] + ["summon tnt 2.5 200 2.5 {fuse:10s}"]
    result.append(record(world, "tnt", setup, 30))
    world.ask("fill -24 199 -24 24 199 24 stone")
    return result


def mobs(world):
    """What killed mobs leave: when, where and as which orbs."""
    world.put(HOME)
    setup = [
        f"summon zombie {-20 + 6 * i} 200 {-15 + 10 * j} {{NoAI:1b,IsBaby:0b,Silent:1b,Tags:[z]}}"
        for i in range(7)
        for j in range(3)
    ]
    kill = ["execute as @e[tag=z] run damage @s 1000 minecraft:player_attack by Bot"]
    return [record(world, "21 zombies", setup, 40, [(5, []), (0, kill)])]


def saving(world):
    """What the file of a chunk has of an orb, and what comes back."""
    world.put(HOME)
    world.hold(PICKAXE)
    world.ask(
        "tick freeze",
        orb(3.5, 200, 3.5, 7, (0.1, 0.2, -0.05), ",Age:321s,Count:4,Health:3s"),
        orb(5.5, 210.25, 5.5, 2477, more=",Age:5999s,Fire:40s"),
        f"setblock 12 100 0 {furnace({'one': 321})} strict",
    )
    world.bot.dig([(12, 100, 0)])
    world.ask("function mako:collect_all")
    before = clean(world.bulk()[-1]["orbs"])
    world.bot.alive = False
    world.bot.guest.sock.close()
    time.sleep(2)
    world.server.stop()
    files = {}
    for cx, cz, chunk in oracle.region_chunks(os.path.join(world.world, "entities")):
        for entity in chunk.get("Entities", []):
            if entity["id"].endswith("experience_orb"):
                files.setdefault(f"{cx} {cz}", []).append(clean(entity))
    world.start()
    world.ask("tick freeze", "function mako:collect_all")
    after = clean(world.bulk()[-1]["orbs"])
    world.ask("tick unfreeze")
    world.wait(20)
    world.ask("function mako:collect_all")
    return {"before": before, "file": files, "after": after, "after 20 ticks": clean(world.bulk()[-1]["orbs"])}


FROZEN = (scan, amounts, splits, parts, breaking, adding, hard, windows)
PARTS = (*FROZEN, smelting, paying, deaths, joining, gaps, flying, taking, ages, mobs, saving)


def main():
    work, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    os.makedirs(work, exist_ok=True)
    os.makedirs(out, exist_ok=True)
    wanted = sys.argv[3:] or [part.__name__ for part in PARTS]
    world = World(work, out)
    failed = []
    try:
        world.prepare()
        world.join()
        for part in PARTS:
            if part.__name__ not in wanted:
                continue
            print(f"== {part.__name__}", flush=True)
            began = time.time()
            try:
                world.ask(f"tick {'freeze' if part in FROZEN else 'unfreeze'}", "gamemode survival Bot", f"tp Bot {HOME}")
                world.save(part.__name__, part(world))
            except Exception:
                traceback.print_exc()
                failed.append(part.__name__)
            print(f"== {part.__name__}: {time.time() - began:.0f} s", flush=True)
    finally:
        world.server.stop()
        shutil.copy(os.path.join(world.root, "server.log"), os.path.join(out, "server.log"))
    sys.exit(f"failed: {failed}" if failed else 0)


if __name__ == "__main__":
    main()
