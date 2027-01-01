#!/usr/bin/env python3
"""Asks the real 1.21.11 server, as a black box, about everything that is shot or thrown.

It starts the server of Mojang's public version manifest, talks to it through RCON and joins it with a player of its
own (no client, no account: the server runs offline on this machine). The world stands still (`/tick freeze`) while
things are thrown, so `/data get` shows where a thing starts before it has moved, and `/tick step 1` shows each tick
of its flight with every digit.

    python3 tools/server-probe/thrown.py --work DIR --out DIR --sections start flight hits ...

One JSON file per section in OUT. Written from the Minecraft Wiki ("RCON", "Java Edition protocol/Packets", "Commands").
"""
import argparse
import importlib.util
import json
import math
import os
import random
import re
import shutil
import socket
import struct
import threading
import time
import traceback
import zipfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("oracle", os.path.join(HERE, "..", "worldgen-oracle", "oracle.py"))
oracle = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(oracle)

VERSION, PROTOCOL = "1.21.11", 774
PORT, RCON_PORT = 25601, 25602
GROUND = -60
KINDS = ["snowball", "egg", "ender_pearl", "experience_bottle"]


def varint(value):
    out = b""
    value &= 0xFFFFFFFF
    while value > 0x7F:
        out += bytes([value & 0x7F | 0x80])
        value >>= 7
    return out + bytes([value])


def read_varint(data, i):
    value = 0
    for shift in range(0, 35, 7):
        byte = data[i]
        i += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            break
    return value - (1 << 32) if value >> 31 else value, i


def string(text):
    data = text.encode()
    return varint(len(data)) + data


class Rcon:
    def __init__(self):
        self.sock = socket.create_connection(("127.0.0.1", RCON_PORT), timeout=120)
        self.number = 0
        self.packet(3, "probe")
        self.read()

    def packet(self, kind, body):
        self.number += 1
        data = struct.pack("<ii", self.number, kind) + body.encode() + b"\0\0"
        self.sock.sendall(struct.pack("<i", len(data)) + data)
        return self.number

    def exactly(self, count):
        data = b""
        while len(data) < count:
            part = self.sock.recv(count - len(data))
            if not part:
                raise SystemExit("rcon closed")
            data += part
        return data

    def read(self):
        size = struct.unpack("<i", self.exactly(4))[0]
        data = self.exactly(size)
        return struct.unpack("<ii", data[:8])[0], data[8:-2]

    def __call__(self, command):
        """The answer to `command`. A long one comes in pieces of 4096 bytes."""
        self.packet(2, command)
        out = b""
        while True:
            _, part = self.read()
            out += part
            if len(part) < 4096:
                return out.decode("utf-8", "replace")


class Bot:
    """A player of our own. It stands where the server puts it and answers what has to be answered."""

    def __init__(self, name="Bot"):
        self.name = name
        self.sock = socket.create_connection(("127.0.0.1", PORT), timeout=30)
        self.sock.settimeout(None)
        self.lock = threading.Lock()
        self.log, self.keep = [], False
        self.state, self.threshold, self.sequence = "login", None, 0
        self.place, self.turn, self.id = [0.0, 0.0, 0.0], [0.0, 0.0], None
        self.teleports, self.alive, self.ready = 0, True, threading.Event()
        self.send(0x00, varint(PROTOCOL) + string("127.0.0.1") + struct.pack(">H", PORT) + varint(2))
        self.send(0x00, string(name) + bytes(16))
        threading.Thread(target=self.listen, daemon=True).start()
        if not self.ready.wait(60):
            raise SystemExit(f"{name} did not get into the world")

    def send(self, number, body=b""):
        data = varint(number) + body
        if self.threshold is not None:
            data = varint(len(data)) + zlib.compress(data) if len(data) >= self.threshold else b"\0" + data
        with self.lock:
            self.sock.sendall(varint(len(data)) + data)

    def listen(self):
        stream = self.sock.makefile("rb", 1 << 20)
        try:
            while True:
                size = shift = 0
                while True:
                    byte = stream.read(1)[0]
                    size |= (byte & 0x7F) << shift
                    shift += 7
                    if not byte & 0x80:
                        break
                data = stream.read(size)
                if self.threshold is not None:
                    full, i = read_varint(data, 0)
                    data = zlib.decompress(data[i:]) if full else data[i:]
                number, i = read_varint(data, 0)
                getattr(self, self.state)(number, data[i:])
        except (OSError, IndexError, ValueError):
            self.alive = False

    def login(self, number, body):
        if number == 0x02:
            self.send(0x03)
            self.state = "configuration"
            self.send(0x00, string("en_us") + bytes([6, 0, 1, 0x7F, 1, 0, 1, 0]))
        elif number == 0x03:
            self.threshold = read_varint(body, 0)[0]

    def configuration(self, number, body):
        if number == 0x03:
            self.send(0x03)
            self.state = "play"
        elif number in (0x04, 0x05):
            self.send(number, body)
        elif number == 0x0E:
            self.send(0x07, body)

    def play(self, number, body):
        if self.keep:
            self.log.append((time.monotonic(), number, body))
        if number == 0x2B:
            self.send(0x1B, body)
        elif number == 0x3B:
            self.send(0x2C, body)
        elif number == 0x0B:
            self.send(0x0A, struct.pack(">f", 20.0))
        elif number == 0x30:
            self.id = struct.unpack(">i", body[:4])[0]
        elif number == 0x46:
            self.moved(body)

    def moved(self, body):
        number, i = read_varint(body, 0)
        values = struct.unpack(">6d2fi", body[i : i + 60])
        flags = values[8]
        for axis in range(3):
            self.place[axis] = values[axis] + (self.place[axis] if flags >> axis & 1 else 0.0)
        for axis in range(2):
            self.turn[axis] = values[6 + axis] + (self.turn[axis] if flags >> (3 + axis) & 1 else 0.0)
        self.send(0x00, varint(number))
        self.send(0x1E, struct.pack(">3d2fB", *self.place, *self.turn, 0))
        self.teleports += 1
        if not self.ready.is_set():
            self.send(0x2B)
            self.ready.set()

    def move(self, place, grounded=True):
        self.place = list(place)
        self.send(0x1E, struct.pack(">3d2fB", *self.place, *self.turn, 1 if grounded else 0))

    def end_tick(self):
        self.send(0x0C)

    def use(self, yaw=None, pitch=None, hand=0):
        self.sequence += 1
        yaw = self.turn[0] if yaw is None else yaw
        pitch = self.turn[1] if pitch is None else pitch
        self.send(0x40, varint(hand) + varint(self.sequence) + struct.pack(">ff", yaw, pitch))

    def release(self):
        self.send(0x28, varint(5) + bytes(8) + b"\0" + varint(0))

    def slot(self, index):
        self.send(0x34, struct.pack(">h", index))

    def sneak(self, on):
        self.send(0x2A, bytes([0x20 if on else 0]))

    def close(self):
        self.alive = False
        self.sock.close()


TOKEN = re.compile(r'\s*("(?:[^"\\]|\\.)*"|\'(?:[^\'\\]|\\.)*\'|[\[\]{}:,;]|[^\s\[\]{}:,;]+)')
NUMBER = re.compile(r"^[-+]?(\d+\.?\d*([eE][-+]?\d+)?|\.\d+)[bslfdBSLFD]?$")


def snbt(text):
    """The value of a tag as `/data get` prints it."""
    tokens = TOKEN.findall(text)
    at = 0

    def value():
        nonlocal at
        token = tokens[at]
        at += 1
        if token == "{":
            out = {}
            while tokens[at] != "}":
                key = tokens[at].strip("\"'")
                at += 2
                out[key] = value()
                if tokens[at] == ",":
                    at += 1
            at += 1
            return out
        if token == "[":
            if tokens[at + 1 : at + 2] == [";"]:
                at += 2
            out = []
            while tokens[at] != "]":
                out.append(value())
                if tokens[at] == ",":
                    at += 1
            at += 1
            return out
        if token[0] in "\"'":
            return token[1:-1]
        if NUMBER.match(token):
            bare = token.rstrip("bslfdBSLFD")
            return float(bare) if set(bare) & set(".eE") or token[-1] in "fdFD" else int(bare)
        return token

    return value()


SCALARS = ("Health", "life", "Fire", "pickup")


class World:
    def __init__(self, rcon):
        self.rcon = rcon
        self.said = []

    def __call__(self, command):
        answer = self.rcon(command)
        if re.search(r"Unknown|Incorrect|Invalid|Expected|Can't|Could not|Unable", answer):
            self.said.append([command[:200], answer[:300]])
        return answer

    def data(self, who, path=""):
        """One value per entity that `who` names."""
        answer = self.rcon(f"execute as {who} run data get entity @s {path}".rstrip())
        if path in SCALARS:
            # The answers stand one behind the other without anything between them.
            return [float(number) for number in re.findall(r"entity data: (-?[0-9.]+(?:E-?[0-9]+)?)", answer)]
        parts = re.split(r"[^\s\"{}\[\]]+(?: [^\s\"{}\[\]]+)* has the following entity data: ", answer)
        return [snbt(part) for part in parts[1:]]

    def time(self):
        return int(re.search(r"(\d+)\s*$", self.rcon("time query gametime")).group(1))

    def step(self, ticks=1):
        """Lets the world go on for `ticks` ticks and waits for the last one."""
        want = self.time() + ticks
        self.rcon(f"tick step {ticks}")
        end = time.monotonic() + 60
        while self.time() < want:
            if time.monotonic() > end:
                raise RuntimeError("the world does not go on")
        # The step is over only with the next tick.
        self.rcon("tick query")

    def count(self, who):
        answer = self.rcon(f"execute if entity {who}")
        found = re.search(r"Count: (\d+)", answer)
        return int(found.group(1)) if found else 0

    def clear(self):
        self.rcon("kill @e[type=!player]")
        time.sleep(0.02)
        self.rcon("kill @e[type=item]")

    def fill(self, a, b, block):
        return self("fill {} {} {} {} {} {} {}".format(*a, *b, block))


def hold(world, item, count=1, slot="weapon.mainhand", who="Bot"):
    world(f"item replace entity {who} {slot} with {item} {count}")


def settle(world, bot, place=(0.5, GROUND, 0.5), turn=(0.0, 0.0)):
    before = bot.teleports
    world("tp {} {} {} {} {} {}".format(bot.name, *place, *turn))
    end = time.monotonic() + 5
    while bot.teleports == before and time.monotonic() < end:
        time.sleep(0.005)
    time.sleep(0.06)


def wait(check, seconds=3.0):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if check():
            return True
        time.sleep(0.005)
    return False


def thrown(world, bot, entity, throw, count=1):
    """Position and motion of what `throw` puts into the standing world."""
    throw()
    wait(lambda: world.count(f"@e[type={entity}]") >= count, 2.0)
    who = f"@e[type={entity}]"
    return [[p, m] for p, m in zip(world.data(who, "Pos"), world.data(who, "Motion"))]


# ------------------------------------------------------------------ sections


def start(world, bot):
    """Where a thing starts and how fast: looking all ways, sneaking, moving, and its spread."""
    out = {"looks": [], "spread": {}, "moving": []}
    world("gamemode creative Bot")
    bare = {"ender_pearl": "ender_pearl[!use_cooldown]"}
    for kind in KINDS:
        hold(world, bare.get(kind, kind), 16)
        for yaw, pitch in [(0, 0), (90, 0), (-45, 30), (37.5, -60), (180, 89), (12.25, -89)]:
            settle(world, bot, turn=(yaw, pitch))
            found = thrown(world, bot, kind, bot.use)
            out["looks"].append({"kind": kind, "yaw": yaw, "pitch": pitch, "found": found})
            world.clear()
        settle(world, bot)
        bot.sneak(True)
        time.sleep(0.15)
        found = thrown(world, bot, kind, bot.use)
        pose = world.data("Bot", "Pos") + [world.rcon("data get entity Bot Pose")]
        bot.sneak(False)
        out["looks"].append({"kind": kind, "sneaks": True, "found": found, "player": pose})
        world.clear()
    for kind in KINDS:
        hold(world, bare.get(kind, kind), 16)
        settle(world, bot, turn=(0, 0))
        got = []
        while len(got) < 3000:

            def many():
                for _ in range(100):
                    bot.use()

            got += [m for _, m in thrown(world, bot, kind, many, 100)]
            world.clear()
        out["spread"][kind] = got
    hold(world, "snowball", 16)
    for step, grounded in [
        ((0.2, 0, 0), True), ((0, 0, 0.28), True), ((0, 0, -0.15), True), ((0.1, 0.3, 0.1), False),
        ((0.1, -0.3, 0.1), False), ((0.1, 0.3, 0.1), True), ((0, 0, 0), False),
    ]:
        for last in (True, False):
            settle(world, bot, (0.5, GROUND + 10, 0.5))
            place = list(bot.place)
            for _ in range(8):
                place = [p + s for p, s in zip(place, step)]
                bot.move(place, grounded)
                bot.end_tick()
                time.sleep(0.05)
            if not last:
                for _ in range(3):
                    bot.end_tick()
                    time.sleep(0.05)

            def many():
                for _ in range(200):
                    bot.use()

            found = thrown(world, bot, "snowball", many, 200)
            out["moving"].append({
                "step": step, "grounded": grounded, "throws_while_moving": last, "start": found[0][0] if found else None,
                "player": world.data("Bot", "Pos"), "motions": [m for _, m in found],
            })
            world.clear()
    world("gamemode survival Bot")
    return out


def draw(world, bot):
    """The bow: speed, critical flag and wear by the ticks it was drawn; spread of a full draw."""
    out = {"draws": [], "full": [], "after": []}
    hold(world, "bow")
    settle(world, bot)
    for pause in [k * 0.05 / 4 for k in range(0, 104)] + [1.5, 2.0, 3.0]:
        world("item replace entity Bot container.9 with arrow 1")
        world("scoreboard players set Bot use 0")
        bot.use()
        time.sleep(pause)
        bot.release()
        time.sleep(0.12)
        found = world.data("@e[type=arrow]")
        used = re.search(r"has (-?\d+)", world.rcon("scoreboard players get Bot use"))
        left = world.data("Bot", "Inventory")
        out["draws"].append({
            "seconds": pause, "used": int(used.group(1)) if used else None, "arrows": found,
            "inventory": left[0] if left else None,
        })
        world.clear()
    bow = world.data("Bot", "SelectedItem")
    out["after"] = bow
    world("tick rate 100")
    for turn in [(0, 0), (63, -35)]:
        settle(world, bot, turn=turn)
        world("item replace entity Bot container.9 with arrow 64")
        got = []
        for _ in range(400):
            if _ % 50 == 0:
                hold(world, "bow")
                world("item replace entity Bot container.9 with arrow 64")
            bot.use()
            time.sleep(0.26)
            bot.release()
            wait(lambda: world.count("@e[type=arrow]") > 0, 0.3)
            got += [[p, m] for p, m in zip(world.data("@e[type=arrow]", "Pos"), world.data("@e[type=arrow]", "Motion"))]
            world.clear()
        out["full"].append({"turn": turn, "found": got})
    world("tick rate 20")
    return out


def crossbow(world, bot):
    """Loading, what a loaded one holds, and what comes out."""
    out = {"load": [], "shots": {}}
    settle(world, bot)
    for level in range(0, 4):
        for pause in [k * 0.05 / 2 for k in range(int((25 - 5 * level) * 2 - 8), int((25 - 5 * level) * 2 + 8))]:
            hold(world, f"crossbow[enchantments={{quick_charge:{level}}}]" if level else "crossbow")
            world("item replace entity Bot container.9 with arrow 1")
            world("scoreboard players set Bot use 0")
            bot.use()
            time.sleep(max(pause, 0))
            bot.release()
            time.sleep(0.12)
            used = re.search(r"has (-?\d+)", world.rcon("scoreboard players get Bot use"))
            out["load"].append({
                "level": level, "seconds": pause, "used": int(used.group(1)) if used else None,
                "held": world.data("Bot", "SelectedItem"), "inventory": world.data("Bot", "Inventory"),
            })
    cases = {
        "plain": ("crossbow[charged_projectiles=[{id:arrow}]]", 400, 1),
        "turned": ("crossbow[charged_projectiles=[{id:arrow}]]", 100, 1),
        "multishot": (
            "crossbow[enchantments={multishot:1},charged_projectiles=[{id:arrow},{id:arrow},{id:arrow}]]", 200, 3,
        ),
        "multishot_turned": (
            "crossbow[enchantments={multishot:1},charged_projectiles=[{id:arrow},{id:arrow},{id:arrow}]]", 100, 3,
        ),
        "piercing": ("crossbow[enchantments={piercing:4},charged_projectiles=[{id:arrow}]]", 3, 1),
    }
    for name, (item, rounds, arrows) in cases.items():
        settle(world, bot, turn=(40, -50) if "turned" in name else (0, 0))
        got = []
        for number in range(rounds):
            hold(world, item)
            bot.use()
            wait(lambda: world.count("@e[type=arrow]") >= arrows, 1.0)
            if number < 2:
                got.append({"full": world.data("@e[type=arrow]"), "held": world.data("Bot", "SelectedItem")})
            else:
                got.append([
                    [p, m] for p, m in zip(world.data("@e[type=arrow]", "Pos"), world.data("@e[type=arrow]", "Motion"))
                ])
            bot.release()
            world.clear()
        out["shots"][name] = got
    return out


def ammunition(world, bot):
    """Which arrow is taken, and what stays, in each mode and with each enchantment."""
    out = []
    bows = {
        "plain": "bow", "infinity": "bow[enchantments={infinity:1}]", "power": "bow[enchantments={power:5}]",
        "punch": "bow[enchantments={punch:2}]", "flame": "bow[enchantments={flame:1}]",
        "last": "bow[damage=383]", "unbreaking": "bow[enchantments={unbreaking:3}]",
    }
    layouts = {
        "inventory": {"container.20": "arrow", "container.9": "spectral_arrow"},
        "hotbar": {"container.20": "arrow", "container.5": 'tipped_arrow[potion_contents="poison"]'},
        "offhand": {"weapon.offhand": "spectral_arrow", "container.1": "arrow"},
        "tipped": {"container.1": 'tipped_arrow[potion_contents="poison"]'},
        "none": {},
    }
    settle(world, bot)
    for mode in ("survival", "creative"):
        world(f"gamemode {mode} Bot")
        for bow, item in bows.items():
            for layout, slots in layouts.items():
                if bow not in ("plain", "infinity") and layout != "inventory":
                    continue
                world("clear Bot")
                hold(world, item)
                for slot, arrow in slots.items():
                    world(f"item replace entity Bot {slot} with {arrow} 5")
                bot.use()
                time.sleep(1.2)
                bot.release()
                time.sleep(0.12)
                out.append({
                    "mode": mode, "bow": bow, "layout": layout,
                    "arrows": world.data("@e[type=arrow]") + world.data("@e[type=spectral_arrow]"),
                    "inventory": world.data("Bot", "Inventory"), "equipment": world.data("Bot", "equipment"),
                })
                world.clear()
    world("gamemode survival Bot")
    for mode in ("survival", "creative"):
        world(f"gamemode {mode} Bot")
        world("clear Bot")
        hold(world, "snowball", 5)
        bot.use()
        time.sleep(0.15)
        out.append({
            "mode": mode, "throw": "snowball", "inventory": world.data("Bot", "Inventory"),
            "thing": world.data("@e[type=snowball]"),
        })
        world.clear()
    world("gamemode survival Bot")
    for kind in KINDS:
        world("clear Bot")
        hold(world, kind, 5)
        bot.use()
        time.sleep(0.15)
        out.append({"throw": kind, "thing": world.data(f"@e[type={kind}]")})
        world.clear()
    return out


FLIGHTS = {
    "air": [(0.0, 20.0, 0.0), (0.31830988618, 0.91, 1.1234567891)],
    "air_back": [(0.0, 20.0, 0.0), (-0.77, -0.123456789, -1.31)],
    "flat": [(0.0, 1.2, 0.0), (0.05, 0.0, 1.5)],
    "fast": [(0.0, 30.0, 0.0), (0.011, 0.4, 2.98)],
}


def follow(world, who, ticks):
    """Position, motion and the rest, tick by tick, until it is gone."""
    out = []
    for _ in range(ticks):
        found = world.data(who)
        if not found:
            break
        entity = found[0]
        out.append({key: entity[key] for key in ("Pos", "Motion", "Rotation", "inGround", "shake", "life") if key in entity})
        world.step()
    return out


def flight(world, bot):
    """Every digit of a flight: through air, still and flowing water, and into blocks of all shapes."""
    out = {"flights": []}
    settle(world, bot, (0.5, GROUND, -60.5))
    things = KINDS + ["arrow", "spectral_arrow", "splash_potion", "trident"]
    world.fill((90, GROUND, 90), (110, GROUND + 9, 130), "glass")
    world.fill((91, GROUND, 91), (109, GROUND + 9, 129), "water")
    world.fill((140, GROUND, 90), (150, GROUND, 130), "stone")
    world.fill((140, GROUND + 1, 90), (150, GROUND + 1, 130), "glass")
    world.fill((141, GROUND + 1, 91), (149, GROUND + 1, 129), "air")
    world.fill((145, GROUND + 1, 95), (145, GROUND + 1, 95), "water")
    world.step(200)
    for kind in things:
        for name, (offset, motion) in FLIGHTS.items():
            at = [0.5 + offset[0], GROUND + offset[1], 20.5 + offset[2]]
            world("summon {} {} {} {} {{Tags:[\"a\"],Motion:[{}d,{}d,{}d]}}".format(kind, *at, *motion))
            out["flights"].append({"kind": kind, "name": name, "ticks": follow(world, "@e[tag=a]", 70)})
            world.clear()
        for name, at, motion in [
            ("water_in", (100.5, GROUND + 14.0, 100.5), (0.1, -0.2, 0.6)),
            ("water_up", (100.5, GROUND + 4.0, 100.5), (0.1, 0.9, 0.3)),
            ("flow", (145.3, GROUND + 3.0, 92.2), (0.01, 0.0, 0.5)),
        ]:
            world("summon {} {} {} {} {{Tags:[\"a\"],Motion:[{}d,{}d,{}d]}}".format(kind, *at, *motion))
            out["flights"].append({"kind": kind, "name": name, "ticks": follow(world, "@e[tag=a]", 50)})
            world.clear()
    blocks = [
        "stone", "stone_slab", "stone_slab[type=top]", "oak_fence", "stone_stairs[facing=south]", "cobweb", "oak_leaves",
        "short_grass", "carpet", "snow[layers=5]", "cactus", "honey_block", "powder_snow", "iron_bars", "oak_door",
        "slime_block", "scaffolding", "lava", "hopper",
    ]
    for block in blocks:
        name = "white_carpet" if block == "carpet" else block
        for kind in ("arrow", "snowball"):
            for way, at, motion in [
                ("south", (0.43, 2.31, -3.7), (0.01, 0.1, 1.37)),
                ("down", (0.41, 5.2, 0.37), (0.02, -0.9, 0.013)),
                ("west", (4.2, 2.72, 0.61), (-1.9, 0.05, -0.02)),
            ]:
                world("setblock 0 {} 60 {}".format(GROUND + 2, name))
                world("summon {} {} {} {} {{Tags:[\"a\"],Motion:[{}d,{}d,{}d]}}".format(
                    kind, at[0], GROUND + at[1], 60 + at[2], *motion
                ))
                out["flights"].append({
                    "kind": kind, "name": way, "block": name, "ticks": follow(world, "@e[tag=a]", 12),
                })
                world.clear()
    world("setblock 0 {} 60 air".format(GROUND + 2))
    return out


def targets(world, kind, where, more=""):
    """Something alive that stands still and can take a lot."""
    world(
        "summon {} {} {} {} {{NoAI:1b,Silent:1b,Tags:[\"t\"],Health:1000f,attributes:[{{id:max_health,base:1000d}}]{}}}"
        .format(kind, *where, more)
    )


def hits(world, bot):
    """How near is a hit, and what a hit does by speed, damage value, critical flag and enchantment."""
    out = {"near": [], "damage": [], "critical": [], "twice": [], "pierce": [], "others": []}
    settle(world, bot, (0.5, GROUND, -60.5))
    y = GROUND + 20

    def near(kind, target, axis, offsets, distance, speed, age):
        """Things fly past `target` (without gravity) at each of the offsets from its middle or feet."""
        world.clear()
        for number, offset in enumerate(offsets):
            x, z = (number % 20) * 8 + 0.5, (number // 20) * 16 + 20.5
            targets(world, target, (x, y, z), f",CustomName:\"{number}\"")
            side, up = (offset, 0.5) if axis == "side" else (0.0, offset)
            tag = f"n{number}"
            world(
                "summon {} {} {} {} {{NoGravity:1b,Tags:[\"p\",\"{}\"],Motion:[0d,0d,{}d]}}"
                .format(kind, x + side, y + up, z - distance, tag, speed)
            )
        world.step(age)
        alive = {tag for tags in world.data("@e[tag=p]", "Tags") for tag in tags}
        out["near"].append({
            "kind": kind, "target": target, "axis": axis, "distance": distance, "speed": speed, "ticks": age,
            "missed": [o for n, o in enumerate(offsets) if f"n{n}" in alive],
            "hit": [o for n, o in enumerate(offsets) if f"n{n}" not in alive],
        })
        world.clear()

    sides = [round(0.40 + 0.01 * k, 3) for k in range(60)]
    ups = [round(-0.80 + 0.02 * k, 3) for k in range(40)] + [round(1.30 + 0.01 * k, 3) for k in range(60)]
    for kind in ("arrow", "snowball"):
        for distance, speed, age in [(1.5, 2.0, 2), (1.5, 0.5, 9), (5.5, 2.0, 5), (5.5, 1.0, 10), (5.5, 0.5, 22), (12.0, 2.0, 8)]:
            near(kind, "cow", "side", sides, distance, speed, age)
            near(kind, "cow", "up", ups, distance, speed, age)

    def strike(more, target="cow", target_more="", kind="arrow", speed=1.0, motion=None):
        world.clear()
        targets(world, target, (0.5, y, 20.5), target_more)
        before = world.data("@e[tag=t]")
        motion = motion or (0, 0, speed)
        world(
            "summon {} 0.5 {} {} {{NoGravity:1b,Tags:[\"p\"],Motion:[{}d,{}d,{}d]{}}}"
            .format(kind, y + 0.5, 20.5 - 0.5 - 0.4 * speed - 0.3, *motion, more)
        )
        world.step(2)
        after, left = world.data("@e[tag=t]"), world.data("@e[tag=p]")
        if not before or not after:
            return None
        keys = ("Health", "Motion", "HurtTime", "Fire", "fall_distance", "OnGround")
        return {"health": before[0]["Health"] - after[0]["Health"], "after": {k: after[0].get(k) for k in keys}, "left": left}

    for speed in [0.1, 0.25, 0.3, 0.5, 0.75, 0.99, 1.0, 1.01, 1.3, 1.5, 1.6, 1.9, 2.0, 2.25, 2.5, 2.9, 3.0, 3.01, 3.15, 4.0, 5.0]:
        for damage in (None, 2.0, 2.3, 6.0):
            more = "" if damage is None else f",damage:{damage}d"
            out["damage"].append({"speed": speed, "value": damage, "got": strike(more, speed=speed)})
    for name, more, target_more in [
        ("power1", 'weapon:{id:"bow",count:1,components:{enchantments:{power:1}}}', ""),
        ("power2", 'weapon:{id:"bow",count:1,components:{enchantments:{power:2}}}', ""),
        ("power3", 'weapon:{id:"bow",count:1,components:{enchantments:{power:3}}}', ""),
        ("power4", 'weapon:{id:"bow",count:1,components:{enchantments:{power:4}}}', ""),
        ("power5", 'weapon:{id:"bow",count:1,components:{enchantments:{power:5}}}', ""),
        ("punch1", 'weapon:{id:"bow",count:1,components:{enchantments:{punch:1}}}', ""),
        ("punch2", 'weapon:{id:"bow",count:1,components:{enchantments:{punch:2}}}', ""),
        ("punch2_ground", 'weapon:{id:"bow",count:1,components:{enchantments:{punch:2}}}', ",OnGround:1b"),
        ("flame", 'weapon:{id:"bow",count:1,components:{enchantments:{flame:1}}}', ""),
        ("burning", "Fire:100s", ""),
        ("plain_ground", "pickup:1b", ",OnGround:1b"),
        ("plain_moving", "pickup:1b", ",Motion:[0.2d,0.1d,-0.3d]"),
        ("plain_moving_ground", "pickup:1b", ",Motion:[0.2d,0.1d,-0.3d],OnGround:1b"),
        ("invulnerable", "pickup:1b", ",Invulnerable:1b"),
    ]:
        for speed in (1.0, 3.0):
            out["others"].append({"case": name, "speed": speed, "got": strike("," + more, target_more=target_more, speed=speed)})
    out["others"].append({"case": "slanted", "got": strike("", motion=(0.6, -0.3, 1.2), speed=1.0)})
    for kind in KINDS:
        for target in ("cow", "blaze", "enderman"):
            out["others"].append({"case": f"{kind} on {target}", "got": strike("", target=target, kind=kind, speed=1.5)})
    for speed, damage in ((3.0, 2.0), (1.5, 2.0), (3.15, 2.0)):
        got = []
        for _ in range(20):
            world.clear()
            for number in range(25):
                targets(world, "cow", (number * 6 + 0.5, y, 20.5))
                world(
                    "summon arrow {} {} {} {{NoGravity:1b,crit:1b,damage:{}d,Tags:[\"p\"],Motion:[0d,0d,{}d]}}"
                    .format(number * 6 + 0.5, y + 0.5, 20.5 - 1.5, damage, speed)
                )
            world.step(2)
            got += [1000 - h for h in world.data("@e[tag=t]", "Health")]
        out["critical"].append({"speed": speed, "value": damage, "lost": got})
    for gap in (1, 3, 5, 8, 9, 10, 11, 12, 15):
        for first, second in ((2.0, 2.0), (2.0, 4.0)):
            world.clear()
            targets(world, "cow", (0.5, y, 20.5))
            for number, value in enumerate((first, second)):
                world(
                    "summon arrow 0.5 {} {} {{NoGravity:1b,damage:{}d,Tags:[\"p{}\"],Motion:[0d,0d,1d]}}"
                    .format(y + 0.5, 20.5 - 1.3 - number * gap, value, number)
                )
            seen = []
            for _ in range(gap + 6):
                world.step()
                seen.append([world.data("@e[tag=t]", "Health"), world.data("@e[tag=p1]", "Pos"), world.data("@e[tag=p1]", "Motion")])
            out["twice"].append({"gap": gap, "values": [first, second], "ticks": seen})
    for level in (0, 1, 2, 4):
        world.clear()
        for number in range(7):
            targets(world, "cow", (0.5, y, 20.5 + 2 * number))
        world(
            "summon arrow 0.5 {} 18.5 {{NoGravity:1b,PierceLevel:{}b,Tags:[\"p\"],Motion:[0d,0d,3d]}}".format(y + 0.5, level)
        )
        seen = []
        for _ in range(8):
            world.step()
            seen.append([world.data("@e[tag=t]", "Health"), world.data("@e[tag=p]", "Pos"), world.data("@e[tag=p]", "Motion")])
        out["pierce"].append({"level": level, "ticks": seen})
    world.clear()
    return out


def stuck(world, bot):
    """Arrows in blocks: what they remember, how long they stay, who may take them, and when the block goes."""
    out = {"life": [], "loose": [], "crowd": None}
    settle(world, bot, (0.5, GROUND, -60.5))
    world.fill((-20, GROUND, 40), (60, GROUND + 12, 40), "stone")
    for number, more in enumerate(["pickup:0b", "pickup:1b", "pickup:2b"]):
        world("summon arrow {} {} 38.0 {{Tags:[\"l{}\"],Motion:[0d,0d,1.5d],{}}}".format(number * 3 + 0.5, GROUND + 5.3, number, more))
    world("summon arrow 20.5 {} 38.0 {{Tags:[\"l3\"],NoGravity:1b,Motion:[0d,0d,0d],pickup:1b}}".format(GROUND + 5.3))
    world.step(10)
    out["saved"] = [world.data(f"@e[tag=l{n}]") for n in range(4)]
    world("tick rate 1000")
    done = 10
    world.step(1180)
    done += 1180
    for _ in range(30):
        out["life"].append([done, [world.data(f"@e[tag=l{n}]", "life") for n in range(4)]])
        world.step()
        done += 1
    world("tick rate 20")
    world.clear()
    for _ in range(4):
        for number in range(60):
            world("summon arrow {} {} 38.0 {{Tags:[\"b\"],Motion:[0d,0d,1.5d]}}".format(number - 15.5, GROUND + 5.3))
        world.step(12)
        before = world.data("@e[tag=b]")
        world.fill((-20, GROUND, 40), (60, GROUND + 12, 40), "air")
        world.step()
        after = world.data("@e[tag=b]")
        out["loose"].append([
            [{k: e.get(k) for k in ("Pos", "Motion", "life", "inGround", "shake")} for e in some] for some in (before, after)
        ])
        world.clear()
        world.fill((-20, GROUND, 40), (60, GROUND + 12, 40), "stone")

    world("gamemode survival Bot")
    world.clear()
    for number in range(3000):
        world("summon arrow {} {} {} {{pickup:1b}}".format(number % 50 * 0.9 - 10, GROUND + 3, 60 + number // 50 * 0.9))
    world.step(40)
    out["crowd"] = world.count("@e[type=arrow]")
    world.clear()
    return out


def take(world, bot):
    """Who may take an arrow that lies there, and from how far."""
    out = {"reach": [], "rules": [], "places": []}
    lying = "NoGravity:1b,inGround:1b,pickup:1b,shake:0b"

    def taken(at, more):
        world.clear()
        world("clear Bot arrow")
        world("summon arrow {} {} {} {{Tags:[\"k\"],{}}}".format(*at, more))
        wait(lambda: world.count("@e[tag=k]") == 0, 0.25)
        return world.count("@e[tag=k]") == 0

    def reaches(axis, offset):
        at = [0.5, GROUND + 0.5, 0.5]
        at[axis] = (GROUND if axis == 1 else 0.5) + offset
        return taken(at, lying)

    settle(world, bot)
    for axis in range(3):
        for sign in (-1, 1):
            near = 0.0
            for number in range(0, 31):
                if reaches(axis, sign * number / 10):
                    near = number / 10
            out["places"].append(world.data("Bot", "Pos"))
            fine = [near + k / 100 for k in range(0, 11)]
            out["reach"].append({"axis": axis, "sign": sign, "taken": [o for o in fine if reaches(axis, sign * o)]})
    near = (0.5, GROUND + 0.2, 0.5)
    for mode in ("survival", "creative"):
        world(f"gamemode {mode} Bot")
        for name, more in {
            "lies": lying, "shakes": lying.replace("shake:0b", "shake:7b"), "flies": "NoGravity:1b,pickup:1b",
            "pickup_0": lying.replace("pickup:1b", "pickup:0b"), "pickup_2": lying.replace("pickup:1b", "pickup:2b"),
            "spectral": lying + ',item:{id:"spectral_arrow",count:1}',
            "tipped": lying + ',item:{id:"tipped_arrow",count:1,components:{potion_contents:{potion:"poison"}}}',
            "intangible": lying + ',item:{id:"arrow",count:1,components:{intangible_projectile:{}}}',
        }.items():
            world("clear Bot")
            gone = taken(near, more)
            out["rules"].append({"mode": mode, "case": name, "gone": gone, "inventory": world.data("Bot", "Inventory")})
        world("clear Bot")
        for slot in range(36):
            world(f"item replace entity Bot container.{slot} with stone 64")
        world("item replace entity Bot weapon.offhand with stone 64")
        out["rules"].append({"mode": mode, "case": "full", "gone": taken(near, lying)})
        world("clear Bot")
    world("gamemode survival Bot")
    world.clear()
    world.fill((-10, GROUND, 8), (10, GROUND + 5, 8), "stone")
    bot.log, bot.keep = [], True
    for _ in range(5):
        for number in range(40):
            world("summon arrow {} {} 6.5 {{Motion:[0d,0d,1.5d]}}".format(number % 20 - 9.5, GROUND + 1 + number // 20))
        world.step(4)
        world.clear()
    time.sleep(0.2)
    bot.keep = False
    out["hit_sounds"] = [b[:40].hex() for _, n, b in bot.log if n == 0x73]
    world("gamemode survival Bot")
    world.clear()
    return out


def bursts(world, bot):
    """Chances: chicks out of eggs, points out of bottles, endermites out of pearls."""
    out = {"eggs": [], "bottles": [], "pearls": {}, "variants": {}}
    settle(world, bot, (0.5, GROUND, -60.5))
    for _ in range(50):
        for number in range(400):
            world("summon egg {} {} {} {{Motion:[0d,-0.5d,0d]}}".format(number % 20 * 3 + 0.5, GROUND + 1, number // 20 * 3 + 0.5))
        world.step(4)
        places = {}
        for x, _y, z in world.data("@e[type=chicken]", "Pos"):
            key = (round(x), round(z))
            places[key] = places.get(key, 0) + 1
        counts = [0] * 6
        for n in places.values():
            counts[min(n, 5)] += 1
        counts[0] = 400 - sum(counts[1:])
        out["eggs"].append([world.count("@e[type=egg]"), counts])
        if _ == 0:
            out["chick"] = world.data("@e[type=chicken,limit=2]")
        world.clear()
    for item in ("egg", "blue_egg", "brown_egg"):
        for number in range(200):
            world("summon egg {} {} 0.5 {{Item:{{id:\"{}\",count:1}},Motion:[0d,-0.5d,0d]}}".format(number % 40 + 0.5, GROUND + 1, item))
        world.step(4)
        out["variants"][item] = world.data("@e[type=chicken]", "variant")
        world.clear()
    for _ in range(40):
        for number in range(25):
            world("summon experience_bottle {} {} {} {{Motion:[0d,-0.5d,0d]}}".format(number % 5 * 20 + 0.5, GROUND + 1, number // 5 * 20 + 0.5))
        world.step(2)
        out["bottles"].append([
            {k: e.get(k) for k in ("Pos", "Motion", "Value", "Count", "Age")} for e in world.data("@e[type=experience_orb]")
        ])
        world.clear()
    uuid = world.data("Bot", "UUID")[0]
    world("effect give Bot resistance infinite 5 true")
    world("difficulty normal")
    mites = thrown_count = 0
    for _ in range(150):
        settle(world, bot, (0.5, GROUND, 0.5))
        for number in range(40):
            world("summon ender_pearl {} {} 20.5 {{Owner:[I;{},{},{},{}],Motion:[0d,-0.5d,0d]}}".format(number * 0.6 + 0.5, GROUND + 1, *uuid))
        world.step(4)
        thrown_count += 40 - world.count("@e[type=ender_pearl]")
        mites += world.count("@e[type=endermite]")
        world.clear()
    out["pearls"] = {"pearls": thrown_count, "endermites": mites}
    world("effect clear Bot")
    return out


def pearl(world, bot):
    """Where a pearl puts its thrower, what it costs, and what becomes of it when the thrower leaves."""
    out = {"lands": [], "keeps": {}}
    world.fill((-5, GROUND, 30), (5, GROUND + 8, 30), "stone")
    world.fill((-5, GROUND + 8, 20), (5, GROUND + 8, 29), "stone")
    uuid = world.data("Bot", "UUID")[0]
    for name, at, motion, more in [
        ("ground", (0.5, 3.0, 10.3), (0.1, -0.2, 0.3), ""), ("wall", (0.5, 3.0, 27.0), (0.05, 0.1, 1.2), ""),
        ("ceiling", (0.5, 6.0, 25.3), (0.02, 1.2, 0.05), ""), ("cow", (0.5, 0.8, 10.3), (0.0, 0.0, 0.8), "cow"),
        ("sneaks", (0.5, 3.0, 10.3), (0.1, -0.2, 0.3), "sneak"), ("creative", (0.5, 3.0, 10.3), (0.1, -0.2, 0.3), "creative"),
        ("falls", (0.5, 3.0, 10.3), (0.1, -0.2, 0.3), "falls"), ("slab", (0.5, 3.0, 14.3), (0.0, -0.2, 0.1), "slab"),
        ("rides", (0.5, 3.0, 10.3), (0.1, -0.2, 0.3), "rides"), ("dead", (0.5, 20.0, 10.3), (0.1, 0.2, 0.3), "dead"),
        ("feather", (0.5, 3.0, 10.3), (0.1, -0.2, 0.3), "feather"),
    ]:
        world.clear()
        world("effect give Bot instant_health 1 10 true")
        settle(world, bot, (0.5, GROUND + (12 if more == "falls" else 0), 0.5), (35.0, 12.0))
        if more == "cow":
            targets(world, "cow", (0.5, GROUND, 13.5))
        if more == "slab":
            world.fill((-3, GROUND, 12), (3, GROUND, 18), "stone_slab")
        if more == "creative":
            world("gamemode creative Bot")
        if more == "feather":
            world("item replace entity Bot armor.feet with diamond_boots[enchantments={feather_falling:4}]")
        if more == "rides":
            world("summon pig 0.5 {} 0.5 {{NoAI:1b,Tags:[\"r\"]}}".format(GROUND))
            world("ride Bot mount @e[tag=r,limit=1]")
        bot.sneak(more == "sneak")
        time.sleep(0.2)
        before = world.data("Bot")
        world("summon ender_pearl {} {} {} {{Tags:[\"p\"],Owner:[I;{},{},{},{}],Motion:[{}d,{}d,{}d]}}".format(
            at[0], GROUND + at[1], at[2], *uuid, *motion
        ))
        bot.log, bot.keep = [], True
        ticks = []
        for tick in range(30):
            if more == "dead" and tick == 2:
                world("kill Bot")
            found = world.data("@e[tag=p]")
            if not found:
                break
            ticks.append([found[0]["Pos"], found[0]["Motion"]])
            world.step()
        time.sleep(0.2)
        bot.keep = False
        after = world.data("Bot")
        keys = ("Pos", "Motion", "Rotation", "Health", "fall_distance", "OnGround", "foodLevel", "HurtTime")
        out["lands"].append({
            "case": name, "pearl": ticks, "cow": world.data("@e[type=cow]", "Health"),
            "before": {k: before[0].get(k) for k in keys} if before else None,
            "after": {k: after[0].get(k) for k in keys} if after else None,
            "packets": [[round(t - bot.log[0][0], 4), n, b[:120].hex()] for t, n, b in bot.log if n not in (0x2C, 0x71)],
        })
        bot.sneak(False)
        if more == "dead":
            bot.send(0x0B, varint(0))
            time.sleep(0.5)
        world("ride Bot dismount")
        world("gamemode survival Bot")
        world("clear Bot")
    world.clear()
    settle(world, bot)
    for number in range(2):
        world("summon ender_pearl 0.5 {} 10.5 {{Tags:[\"p\"],Owner:[I;{},{},{},{}],NoGravity:1b,Motion:[0d,0.01d,0d]}}".format(
            GROUND + 40 + number, *uuid
        ))
    world.step(3)
    out["keeps"]["before"] = world.data("@e[tag=p]")
    bot.close()
    time.sleep(1.0)
    out["keeps"]["away"] = world.count("@e[tag=p]")
    world("save-all flush")
    time.sleep(1.0)
    folder = os.path.join(world.root, "world", "playerdata")
    for name in os.listdir(folder) if os.path.isdir(folder) else []:
        if name.endswith(".dat"):
            import gzip

            with gzip.open(os.path.join(folder, name)) as file:
                saved = oracle.read_nbt(file.read())
            out["keeps"]["saved"] = json.loads(json.dumps(saved.get("ender_pearls"), default=str))
    again = Bot()
    time.sleep(1.0)
    world.step(2)
    out["keeps"]["again"] = world.data("@e[type=ender_pearl]")
    return out, again


def chorus(world, bot):
    """Where a chorus fruit takes its eater."""
    out = {"flat": [], "pillars": [], "packets": None}
    world("tick rate 200")
    hold(world, 'chorus_fruit[!use_cooldown,consumable={consume_seconds:0.05,on_consume_effects:[{type:"teleport_randomly"}]}]', 64)
    for terrain, place in (("flat", (300.5, GROUND, 300.5)), ("pillars", (400.5, GROUND, 400.5))):
        if terrain == "pillars":
            for x in range(385, 417, 2):
                world.fill((x, GROUND, 384), (x, GROUND + (x - 385) // 2, 416), "stone")
        for _ in range(900):
            if _ % 40 == 0:
                hold(world, 'chorus_fruit[!use_cooldown,consumable={consume_seconds:0.05,on_consume_effects:[{type:"teleport_randomly"}]}]', 64)
            settle(world, bot, place)
            before = bot.teleports
            bot.use()
            moved = wait(lambda: bot.teleports > before, 0.25)
            out[terrain].append(list(bot.place) if moved else None)
    world("tick rate 20")
    return out


def packets(world, bot):
    """What the thrower and someone beside them get, in order. Two ticks a second, so that each tick stands alone."""
    other = Bot("Other")
    world("gamemode survival Other")
    settle(world, other, (3.5, GROUND, 0.5))
    world.fill((-3, GROUND, 9), (3, GROUND + 4, 9), "stone")
    out = {"ids": {"Bot": bot.id, "Other": other.id}, "scenes": {}}
    world("tick unfreeze")
    world("tick rate 4")
    scenes = {
        "snowball_wall": ("snowball", 5, (0, 0), 0, 16), "egg_ground": ("egg", 5, (0, 40), 0, 16),
        "pearl_ground": ("ender_pearl", 5, (0, 20), 0, 24), "bottle_ground": ("experience_bottle", 5, (0, 20), 0, 24),
        "snowball_far": ("snowball", 5, (180, -45), 0, 60), "bow_wall": ("bow", 1, (0, 0), 24, 20),
        "bow_weak": ("bow", 1, (180, -20), 8, 60), "bow_up": ("bow", 1, (180, -60), 24, 90),
        "crossbow": ("crossbow", 1, (0, 0), 28, 6),
        "multishot": ("crossbow[enchantments={multishot:1}]", 1, (0, 0), 28, 6),
        "snowball_other": ("snowball", 5, (-90, 0), 0, 8), "bow_other": ("bow", 1, (-90, 0), 24, 10),
    }
    for name, (item, count, turn, ticks, after) in scenes.items():
        world("clear Bot")
        world("kill @e[type=!player]")
        settle(world, bot, turn=turn)
        hold(world, item, count)
        world("item replace entity Bot container.9 with arrow 10")
        time.sleep(0.6)
        for one in (bot, other):
            one.log, one.keep = [], True
        begin = time.monotonic()
        marks = [["use", 0.0]]
        bot.use()
        if ticks:
            time.sleep(ticks * 0.25)
            marks.append(["release", time.monotonic() - begin])
            bot.release()
        if "crossbow" in item:
            time.sleep(0.8)
            marks.append(["use", time.monotonic() - begin])
            bot.use()
        if name == "bow_wall":
            time.sleep(4.0)
            marks.append(["walk", time.monotonic() - begin])
            for k in range(1, 9):
                bot.move((0.5, GROUND, 0.5 + k))
                bot.end_tick()
                time.sleep(0.25)
        time.sleep(after * 0.25)
        for one in (bot, other):
            one.keep = False
        out["scenes"][name] = {"marks": marks} | {
            one.name: [[round(t - begin, 4), n, b[:400].hex()] for t, n, b in one.log if n not in (0x2C, 0x71, 0x2B)]
            for one in (bot, other)
        }
    world("tick rate 20")
    world("tick freeze")
    other.close()
    world.clear()
    return out


def more(world, bot):
    """What the first questions left open."""
    out = {"ages": [], "critical": []}
    settle(world, bot, (0.5, GROUND, -20.5))
    y = GROUND + 20
    for kind in ("arrow", "snowball"):
        for age in range(1, 13):
            world.clear()
            steps = sum(0.99**k for k in range(age)) * 0.5
            offsets = [round(0.005 + 0.01 * k, 3) for k in range(36)]
            for number, offset in enumerate(offsets):
                x, z = (number % 6) * 8 - 20.5, (number // 6) * 12 + 20.5
                targets(world, "cow", (x, y, z))
                # Its way ends 0.05 behind the face of the cow in tick `age`, and 0.44 before it in the one before.
                world(
                    "summon {} {} {} {} {{NoGravity:1b,Tags:[\"p\",\"n{}\"],Motion:[0d,0d,0.5d]}}"
                    .format(kind, x + 0.45 + offset, y + 0.5, z - 0.45 + 0.05 - steps, number)
                )
            world.step(age)
            left = {tag for tags in world.data("@e[tag=p]", "Tags") for tag in tags}
            out["ages"].append({
                "kind": kind, "tick": age, "hit": [o for n, o in enumerate(offsets) if f"n{n}" not in left],
            })
    for speed, damage in ((3.0, 2.0), (1.5, 2.0), (3.15, 2.0), (3.0, 4.0)):
        got = []
        for _ in range(20):
            world.clear()
            for number in range(25):
                x, z = (number % 5) * 8 - 20.5, (number // 5) * 12 + 20.5
                targets(world, "cow", (x, y, z))
                world(
                    "summon arrow {} {} {} {{NoGravity:1b,crit:1b,damage:{}d,Motion:[0d,0d,{}d]}}"
                    .format(x, y + 0.5, z - 1.5, damage, speed)
                )
            world.step(2)
            got += [1000 - h for h in world.data("@e[tag=t]", "Health")]
        out["critical"].append({"speed": speed, "value": damage, "lost": got})
    world.clear()
    return out


def rest(world, bot):
    """When a thing may hit its thrower, endermites, sounds, Infinity, Multishot, chorus fruit and skeletons."""
    out = {"own": [], "infinity": [], "sounds": {}, "skeleton": []}
    uuid = world.data("Bot", "UUID")[0]
    world("attribute Bot max_health base set 1000")
    world("effect give Bot instant_health 1 10 true")
    for kind in ("arrow", "snowball"):
        for speed in (0.5, 1.0):
            for number in range(0, 60):
                away = 0.2 + 0.05 * number
                settle(world, bot, (0.5, GROUND + 30, 0.5))
                world("summon {} 0.5 {} {} {{NoGravity:1b,Tags:[\"p\"],Motion:[0d,0d,{}d],Owner:[I;{},{},{},{}]}}".format(
                    kind, GROUND + 31, 0.5 - 0.3 - away, speed, *uuid
                ))
                world.step(int((away + 1.5) / speed) + 2)
                out["own"].append([kind, speed, round(away, 3), world.count("@e[tag=p]") == 0])
                world.clear()
    world("attribute Bot max_health base set 20")
    world("gamemode survival Bot")
    time.sleep(1.5)
    settle(world, bot)
    for item, slots in (
        ("bow[enchantments={infinity:1}]", {"container.9": "arrow"}),
        ("crossbow[enchantments={multishot:1}]", {"container.9": "arrow"}),
        ("crossbow", {"container.9": "spectral_arrow"}),
    ):
        world("clear Bot")
        world("effect give Bot instant_health 1 10 true")
        hold(world, item)
        for slot, arrow in slots.items():
            world(f"item replace entity Bot {slot} with {arrow} 5")
        bot.use()
        time.sleep(1.7)
        bot.release()
        time.sleep(0.1)
        held = world.data("Bot", "SelectedItem")
        if "crossbow" in item:
            bot.use()
            time.sleep(0.15)
        out["infinity"].append({
            "item": item, "loaded": held, "inventory": world.data("Bot", "Inventory"),
            "arrows": world.data("@e[type=arrow]") + world.data("@e[type=spectral_arrow]"),
        })
        world.clear()
    world("gamemode creative Bot")
    bare = {"ender_pearl": "ender_pearl[!use_cooldown]"}
    for kind in KINDS:
        hold(world, bare.get(kind, kind), 16)
        bot.log, bot.keep = [], True
        for _ in range(3):
            for _ in range(100):
                bot.use()
            time.sleep(0.5)
            world.clear()
        bot.keep = False
        out["sounds"][kind] = [b[:40].hex() for _, n, b in bot.log if n == 0x73]
    world("tick rate 100")
    for name, pause in (("bow", 0.26), ("bow_weak", 0.1)):
        hold(world, "bow")
        bot.log, bot.keep = [], True
        found = []
        for _ in range(120):
            bot.use()
            time.sleep(pause)
            bot.release()
            wait(lambda: world.count("@e[type=arrow]") > 0, 0.3)
            found += world.data("@e[type=arrow]", "Motion")
            world.clear()
        bot.keep = False
        out["sounds"][name] = [[b[:40].hex() for _, n, b in bot.log if n == 0x73], found]
    world("tick rate 20")
    world("gamemode survival Bot")
    world("clear Bot")
    settle(world, bot)
    world("gamemode survival Bot")
    for boots in ("", "[enchantments={feather_falling:4}]"):
        time.sleep(3.5)
        world("effect give Bot instant_health 1 10 true")
        world(f"item replace entity Bot armor.feet with diamond_boots{boots}")
        settle(world, bot)
        world("summon ender_pearl 0.5 {} 10.5 {{Owner:[I;{},{},{},{}],Motion:[0d,-0.5d,0d]}}".format(GROUND + 1, *uuid))
        world.step(4)
        out.setdefault("boots", []).append([boots, world.data("Bot", "Health"), world.data("Bot", "equipment")])
    world("clear Bot")
    world("effect give Bot instant_health 1 10 true")
    settle(world, bot, (0.5, GROUND, 0.5))
    hold(world, "chorus_fruit", 5)
    other = Bot("Other")
    settle(world, other, (3.5, GROUND, 3.5))
    for one in (bot, other):
        one.log, one.keep = [], True
    bot.use()
    time.sleep(2.0)
    bot.use()
    time.sleep(0.6)
    for one in (bot, other):
        one.keep = False
        out["chorus_" + one.name] = [[round(t - one.log[0][0], 3), n, b[:150].hex()] for t, n, b in one.log if n not in (0x25, 0x2C)]
    other.close()
    world("effect clear Bot")
    world("effect give Bot instant_health 1 10 true")
    world("time set midnight")
    world("tick unfreeze")
    world("summon skeleton 0.5 {} 10.5 {{PersistenceRequired:1b,equipment:{{mainhand:{{id:\"bow\",count:1}}}}}}".format(GROUND))
    settle(world, bot, (0.5, GROUND, 0.5))
    for _ in range(600):
        found = world.data("@e[type=arrow]")
        if found:
            out["skeleton"].append(found[0])
            world("kill @e[type=arrow]")
        time.sleep(0.05)
        if len(out["skeleton"]) >= 12:
            break
    world("tick freeze")
    world.clear()
    world("gamerule spawn_mobs true")
    world("gamemode creative Bot")
    world("difficulty normal")
    mites = count = 0
    for _ in range(100):
        settle(world, bot, (0.5, GROUND, 0.5))
        for number in range(40):
            world("summon ender_pearl {} {} 12.5 {{Owner:[I;{},{},{},{}],Motion:[0d,-0.5d,0d]}}".format(number * 0.4 - 8, GROUND + 1, *uuid))
        world.step(4)
        count += 40 - world.count("@e[type=ender_pearl]")
        mites += world.count("@e[type=endermite]")
        if mites and "mite" not in out:
            out["mite"] = world.data("@e[type=endermite,limit=1]")
        world.clear()
    out["mites"] = {"pearls": count, "endermites": mites}
    world("gamerule spawn_mobs false")
    world("gamemode survival Bot")
    return out


def places(world, bot):
    """Where chicks and orbs appear, and who is hit in which mode and difficulty."""
    out = {"bursts": [], "players": []}
    settle(world, bot, (0.5, GROUND, -20.5))
    world.fill((-30, GROUND, 40), (30, GROUND + 8, 40), "stone")
    world.fill((-30, GROUND + 8, 20), (30, GROUND + 8, 39), "stone")
    for kind, child, count in (("egg", "chicken", 120), ("experience_bottle", "experience_orb", 3)):
        for name, at, motion in (
            ("ground", (3.3, 30.5), (0.05, -0.4, 0.2)), ("wall", (3.3, 37.2), (0.1, 0.1, 1.1)), ("ceiling", (5.1, 30.5), (0.1, 0.9, 0.05)),
            ("west", (3.3, 30.5), (-1.3, 0.1, 0.02)),
        ):
            world.clear()
            if name == "west":
                world.fill((-1, GROUND, 25), (-1, GROUND + 6, 35), "stone")
            for number in range(count):
                x = 0.5 if kind == "egg" else number * 18 - 17.5
                world("summon {} {} {} {} {{Tags:[\"p\"],Motion:[{}d,{}d,{}d]}}".format(kind, x + 2, GROUND + at[0], at[1], *motion))
            seen = []
            for _ in range(20):
                world.step()
                things, children = world.data("@e[tag=p,limit=1]", "Pos"), world.data(f"@e[type={child}]")
                if children:
                    seen.append([{k: e.get(k) for k in ("Pos", "Motion", "Rotation", "Value", "Age")} for e in children])
                    break
                seen.append(things)
            out["bursts"].append({"kind": kind, "case": name, "ticks": seen})
            world.fill((-1, GROUND, 25), (-1, GROUND + 6, 35), "air")
    world.clear()
    world("attribute Bot max_health base set 1000")
    world("summon zombie 20.5 {} 30.5 {{NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:[\"z\"],equipment:{{head:{{id:\"stone\",count:1}}}}}}".format(GROUND))
    owners = {"nobody": None, "zombie": world.data("@e[tag=z]", "UUID")[0]}
    for mode in ("survival", "creative", "spectator", "adventure"):
        for difficulty in ("easy", "normal", "hard", "peaceful"):
            for who, uuid in list(owners.items()):
                if mode != "survival" and (difficulty != "normal" or who == "zombie"):
                    continue
                if difficulty == "peaceful" and who == "zombie":
                    continue
                world(f"difficulty {difficulty}")
                world("gamemode survival Bot")
                world("effect give Bot instant_health 1 10 true")
                time.sleep(1.2)
                settle(world, bot, (0.5, GROUND + 30, 0.5))
                world(f"gamemode {mode} Bot")
                more = ",Owner:[I;{},{},{},{}]".format(*uuid) if uuid else ""
                before = world.data("Bot", "Health")
                world("summon arrow 0.5 {} -2.25 {{NoGravity:1b,Tags:[\"p\"],Motion:[0d,0d,2d]{}}}".format(GROUND + 31, more))
                world.step(4)
                time.sleep(0.1)
                out["players"].append({
                    "mode": mode, "difficulty": difficulty, "owner": who, "before": before, "after": world.data("Bot", "Health"),
                    "left": world.data("@e[tag=p]", "Pos") + world.data("@e[tag=p]", "Motion"),
                })
                world("kill @e[tag=p]")
                if difficulty == "peaceful":
                    world("difficulty normal")
                    world("summon zombie 20.5 {} 30.5 {{NoAI:1b,Silent:1b,PersistenceRequired:1b,Tags:[\"z\"],equipment:{{head:{{id:\"stone\",count:1}}}}}}".format(GROUND))
                    owners["zombie"] = world.data("@e[tag=z]", "UUID")[0]
    world("gamemode survival Bot")
    world("difficulty normal")
    world("attribute Bot max_health base set 20")
    world.clear()
    return out


def shooter(world, bot):
    """A player who is hit: by their own things, by others, and how often."""
    out = {"own": [], "struck": [], "skeleton": []}
    world("attribute Bot max_health base set 1000")
    uuid = world.data("Bot", "UUID")[0]
    for kind in ("arrow", "snowball", "egg", "ender_pearl"):
        for owner in (False, True):
            for speed in (0.5, 1.5, 3.0):
                world("effect give Bot instant_health 1 10 true")
                world("tick step 20")
                time.sleep(1.2)
                settle(world, bot, (0.5, GROUND + 30, 0.5))
                more = ",Owner:[I;{},{},{},{}]".format(*uuid) if owner else ""
                before = world.data("Bot", "Health")
                world("summon {} 0.5 {} {} {{NoGravity:1b,Tags:[\"p\"],Motion:[0d,0d,{}d]{}}}".format(
                    kind, GROUND + 31, 0.5 - 2.5 * speed - 0.5, speed, more
                ))
                bot.log, bot.keep = [], True
                world.step(4)
                time.sleep(0.15)
                bot.keep = False
                out["struck"].append({
                    "kind": kind, "own": owner, "speed": speed, "before": before, "after": world.data("Bot", "Health"),
                    "left": world.data("@e[tag=p]", "Pos"),
                    "packets": [[n, b[:80].hex()] for _, n, b in bot.log if n in (0x63, 0x19, 0x22, 0x24, 0x66, 0x73, 0x02, 0x4B)],
                })
                world.clear()
    for kind, item in (("snowball", "snowball"), ("arrow", "bow")):
        world("effect give Bot instant_health 1 10 true")
        settle(world, bot, (0.5, GROUND, 0.5), (0, -90))
        hold(world, item)
        world("item replace entity Bot container.9 with arrow 1")
        before = world.data("Bot", "Health")
        bot.use()
        if item == "bow":
            time.sleep(1.3)
            bot.release()
        time.sleep(0.2)
        ticks = follow(world, f"@e[type={kind}]", 160)
        out["own"].append({
            "kind": kind, "ticks": [[t["Pos"], t["Motion"]] for t in ticks], "before": before,
            "after": world.data("Bot", "Health"),
        })
        world.clear()
    settle(world, bot, (0.5, GROUND, 0.5))
    world("summon skeleton 0.5 {} 10.5 {{PersistenceRequired:1b,equipment:{{mainhand:{{id:\"bow\",count:1}}}}}}".format(GROUND))
    world("time set midnight")
    for _ in range(40):
        world.step(10)
        found = world.data("@e[type=arrow]")
        if found:
            out["skeleton"].append(found[0])
            world("kill @e[type=arrow]")
    world.clear()
    world("attribute Bot max_health base set 20")
    return out


SECTIONS = {
    "start": start, "draw": draw, "crossbow": crossbow, "ammunition": ammunition, "flight": flight, "hits": hits,
    "stuck": stuck, "bursts": bursts, "pearl": pearl, "chorus": chorus, "packets": packets, "shooter": shooter,
    "more": more, "places": places, "rest": rest, "take": take,
}


def write_pack(client_jar, root):
    """`use` counts the ticks the player has been using an item."""
    with zipfile.ZipFile(client_jar) as jar:
        pack = json.loads(jar.read("version.json"))["pack_version"]
    version = [pack["data_major"], pack.get("data_minor", 0)]
    folder = os.path.join(root, "world", "datapacks", "probe")
    files = {
        "pack.mcmeta": json.dumps({"pack": {
            "description": "probe", "pack_format": version[0], "min_format": version, "max_format": version,
        }}),
        "data/probe/advancement/using.json": json.dumps({
            "criteria": {"using": {"trigger": "minecraft:using_item"}}, "rewards": {"function": "probe:using"},
        }),
        "data/probe/function/using.mcfunction": "scoreboard players add @s use 1\nadvancement revoke @s only probe:using\n",
    }
    for name, text in files.items():
        path = os.path.join(folder, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as file:
            file.write(text)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--sections", nargs="+", default=list(SECTIONS), choices=list(SECTIONS))
    args = parser.parse_args()
    random.seed(1)
    os.makedirs(args.out, exist_ok=True)
    server_jar, client_jar = oracle.fetch_jars(VERSION, args.work)
    root = os.path.join(os.path.abspath(args.work), "server")
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    write_pack(client_jar, root)
    with open(os.path.join(root, "eula.txt"), "w") as file:
        file.write("eula=true\n")
    with open(os.path.join(root, "server.properties"), "w") as file:
        for key, value in {
            "level-type": "minecraft:flat", "generate-structures": "false", "online-mode": "false", "server-port": PORT,
            "server-ip": "127.0.0.1", "enable-rcon": "true", "rcon.port": RCON_PORT, "rcon.password": "probe",
            "broadcast-rcon-to-ops": "false", "view-distance": 6, "simulation-distance": 6, "spawn-protection": 0,
            "max-tick-time": -1, "difficulty": "normal", "allow-flight": "true", "enforce-secure-profile": "false",
            "pause-when-empty-seconds": -1, "gamemode": "survival",
        }.items():
            file.write(f"{key}={value}\n")
    server = oracle.Server(os.path.abspath(server_jar), root)
    failed = []
    try:
        server.wait_for("RCON running", 300)
        world = World(Rcon())
        world.root = root
        for rule in ("spawn_mobs", "advance_time", "advance_weather", "log_admin_commands", "spawn_phantoms"):
            world(f"gamerule {rule} false")
        world("gamerule random_tick_speed 0")
        world("gamerule immediate_respawn true")
        world("gamerule respawn_radius 0")
        world("gamerule max_block_modifications 1000000")
        world("scoreboard objectives add use dummy")
        world("setworldspawn 0 {} 0".format(GROUND))
        for x, z in ((-32, -32), (80, 80), (-32, 200), (280, 280), (380, 380)):
            world("forceload add {} {} {} {}".format(x, z, x + 100, z + 130))
        world("tick freeze")
        bot = Bot()
        time.sleep(4.0)
        for name in args.sections:
            began = time.monotonic()
            world.said = []
            try:
                world.clear()
                world("clear Bot")
                world("gamemode survival Bot")
                world("effect give Bot instant_health 1 10 true")
                found = SECTIONS[name](world, bot)
                if name == "pearl":
                    found, bot = found
            except Exception:
                found = {"failed": traceback.format_exc()}
                failed.append(name)
            with open(os.path.join(args.out, f"{name}.json"), "w") as file:
                json.dump({"seconds": time.monotonic() - began, "refused": world.said, "found": found}, file)
            print(f"{name}: {time.monotonic() - began:.0f} s, {len(world.said)} refused, failed: {name in failed}", flush=True)
            if world.said:
                print(json.dumps(world.said[:4], indent=1), flush=True)
            if name in failed:
                print(found["failed"], flush=True)
    finally:
        server.stop()
        shutil.copy(os.path.join(root, "server.log"), os.path.join(args.out, f"server-{args.sections[0]}.log"))
    if failed:
        raise SystemExit(f"failed: {failed}")


if __name__ == "__main__":
    main()
