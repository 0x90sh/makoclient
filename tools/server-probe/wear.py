#!/usr/bin/env python3
"""Asks the real 1.21.11 server how things wear out and which attributes it tells a player.

Two players without a picture join a flat world: Probe digs, hits and gets hurt, Watcher stands beside it. What both
are sent is written down packet by packet with its time, next to what was done. No game code is read: the packets are
those of the Minecraft Wiki ("Java Edition protocol/Packets") as `mako-protocol` writes them.

    python3 wear.py --work DIR --out DIR --part blocks|items|hits|armour|break|scenes|attributes [--again N]

Every part writes OUT/<part>-<N>.jsonl: lines {"act"} and {"who", "id", "body"} with "ms", and lines {"found"} with a
result. The workflow that runs it is not part of the repository.
"""
import argparse
import json
import os
import re
import shutil
import socket
import struct
import sys
import threading
import time
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "worldgen-oracle"))
import oracle  # noqa: E402

PORT = 25598
PROTOCOL = 774
STATS, SPAWN, BLOCK, SECTION, SLOT = 0x03, 0x01, 0x08, 0x52, 0x14
# Chunks, light, time, chat, moves of mobs, recipes and the like say nothing about wear.
NOISE = {
    0x0B, 0x0C, 0x0D, 0x10, 0x18, 0x23, 0x25, 0x2B, 0x2C, 0x2F, 0x33, 0x34, 0x36, 0x44, 0x48, 0x4A, 0x51, 0x5C, 0x5D,
    0x5F, 0x6D, 0x6F, 0x77, 0x7D, 0x7E, 0x80, 0x83, 0x84, 0x03,
}
GROUPS = ("any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle")
PLACES = {"head": 5, "chest": 6, "legs": 7, "feet": 8}


def varint(value):
    out = b""
    value &= 0xFFFFFFFF
    while value > 0x7F:
        out += bytes([value & 0x7F | 0x80])
        value >>= 7
    return out + bytes([value])


def read_varint(data, i):
    value = shift = 0
    while True:
        byte = data[i]
        i += 1
        value |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            return (value - (1 << 32) if value >= 1 << 31 else value), i


def string(text):
    data = text.encode()
    return varint(len(data)) + data


def position(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | y & 0xFFF)


class Log:
    def __init__(self, path):
        self.file, self.lock, self.began = open(path, "w"), threading.Lock(), time.monotonic()

    def write(self, **entry):
        with self.lock:
            entry = {"ms": round((time.monotonic() - self.began) * 1000, 1), **entry}
            self.file.write(json.dumps(entry, separators=(",", ":")) + "\n")
            self.file.flush()


class Player:
    def __init__(self, name, log):
        self.name, self.log = name, log
        self.state, self.sequence, self.entity, self.gone = "login", 0, None, None
        self.lock = threading.Condition()
        self.slots, self.blocks, self.spawned, self.synced, self.slot_packets = {}, {}, [], 0, 0
        self.ready = threading.Event()
        self.sending = threading.Lock()
        self.sock = socket.create_connection(("127.0.0.1", PORT), timeout=30)
        self.sock.settimeout(None)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.send(0x00, varint(PROTOCOL) + string("127.0.0.1") + struct.pack(">H", PORT) + varint(2))
        self.send(0x00, string(name) + uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes)
        threading.Thread(target=self._read, daemon=True).start()
        if not self.ready.wait(60):
            raise SystemExit(f"{name} did not get into the world: {self.gone}")

    def send(self, packet, body=b""):
        self.send_all((packet, body))

    def send_all(self, *packets):
        out = b""
        for packet, body in packets:
            data = varint(packet) + body
            out += varint(len(data)) + data
        with self.sending:
            self.sock.sendall(out)

    def _read(self):
        file = self.sock.makefile("rb", 1 << 20)
        try:
            while True:
                length = shift = 0
                while True:
                    byte = file.read(1)
                    if not byte:
                        raise EOFError("closed")
                    length |= (byte[0] & 0x7F) << shift
                    shift += 7
                    if not byte[0] & 0x80:
                        break
                data = file.read(length)
                packet, i = read_varint(data, 0)
                getattr(self, "_" + self.state)(packet, data[i:])
        except Exception as error:
            with self.lock:
                self.gone = self.gone or repr(error)
                self.lock.notify_all()

    def _login(self, packet, body):
        if packet == 0x02:
            self.send(0x03)
            self.state = "configuration"
            self.send(0x00, string("en_us") + bytes([2, 0, 1, 0x7F, 1, 0, 1, 0]))
        elif packet == 0x00:
            self.gone = body.decode("utf-8", "replace")

    def _configuration(self, packet, body):
        answers = {0x03: 0x03, 0x04: 0x04, 0x05: 0x05, 0x0E: 0x07}
        if packet in answers:
            self.send(answers[packet], body)
        if packet == 0x03:
            self.state = "play"
        elif packet == 0x02:
            self.gone = body.hex()

    def _play(self, packet, body):
        if packet not in NOISE:
            self.log.write(who=self.name, id=packet, body=body.hex() if len(body) < 3000 else len(body))
        if packet == 0x2B:
            self.send(0x1B, body)
        elif packet == 0x3B:
            self.send(0x2C, body)
        elif packet == 0x46:
            self.send(0x00, varint(read_varint(body, 0)[0]))
            self.send(0x20, b"\x01")
        elif packet == 0x0B:
            self.send(0x0A, struct.pack(">f", 20.0))
            if not self.ready.is_set():
                self.send(0x2B)
                self.ready.set()
        with self.lock:
            if packet == 0x30:
                self.entity = struct.unpack(">i", body[:4])[0]
            elif packet == SPAWN:
                self.spawned.append(read_varint(body, 0)[0])
            elif packet == BLOCK:
                self.blocks[body[:8]] = read_varint(body, 8)[0]
            elif packet == SECTION:
                section = struct.unpack(">q", body[:8])[0]
                x, z, y = section >> 42, (section << 22) % (1 << 64), section % (1 << 20)
                z = (z - (1 << 64) if z >> 63 else z) >> 42
                y = y - (1 << 20) if y >> 19 else y
                count, i = read_varint(body, 8)
                for _ in range(count):
                    low, i = read_varint(body, i)
                    cell = low & 0xFFF
                    key = position(x * 16 + (cell >> 8), y * 16 + (cell & 15), z * 16 + (cell >> 4 & 15))
                    self.blocks[key] = (low & 0xFFFFFFFF) >> 12
            elif packet == SLOT:
                window, i = read_varint(body, 0)
                _, i = read_varint(body, i)
                if window == 0:
                    self.slots[struct.unpack(">h", body[i : i + 2])[0]] = body[i + 2 :]
                    self.slot_packets += 1
            elif packet == STATS:
                self.synced += 1
            elif packet == 0x20:
                self.gone = body.hex()
            self.lock.notify_all()

    def wait(self, ready, seconds=10):
        with self.lock:
            self.lock.wait_for(lambda: self.gone or ready(), seconds)
            if self.gone:
                raise SystemExit(f"{self.name} is gone: {self.gone}")
            return ready()

    def sync(self):
        """Until the server has done everything sent before, and has shown what came of it."""
        want = self.synced + 1
        self.send(0x0B, varint(1))
        if not self.wait(lambda: self.synced >= want):
            raise SystemExit("no answer")
        time.sleep(0.07)

    def act(self, name, *packets, wait=None):
        self.log.write(act=name, packets=[[number, body.hex()] for number, body in packets])
        self.send_all(*packets)
        self.sync()
        if wait:
            time.sleep(wait)

    def dig(self, status, at, face=1):
        self.sequence += 1
        return 0x28, varint(status) + position(*at) + bytes([face]) + varint(self.sequence)

    def order(self, action):
        return 0x29, varint(self.entity) + varint(action) + varint(0)

    def wear(self, slot):
        """The damage of the item in a slot as the last packet about it says: None for none, "gone" without an item."""
        body = self.slots.get(slot)
        if body is None:
            return "unknown"
        count, i = read_varint(body, 0)
        if count <= 0:
            return "gone"
        _, i = read_varint(body, i)
        added, i = read_varint(body, i)
        _, i = read_varint(body, i)
        if not added:
            return None
        kind, i = read_varint(body, i)
        if kind == 3:
            return read_varint(body, i)[0]
        return None if added == 1 else "other"


def attack(target):
    return 0x19, varint(target) + varint(1) + b"\0"


SWING = (0x3C, varint(0))


def held(slot):
    return 0x34, struct.pack(">h", slot)


class World:
    def __init__(self, work, log, **more):
        self.log = log
        root = os.path.join(work, "server")
        shutil.rmtree(root, ignore_errors=True)
        os.makedirs(root)
        self.jar, self.client = oracle.fetch_jars("1.21.11", work)
        self.reports = os.path.join(work, "generated")
        if not os.path.exists(self.reports):
            oracle.run_reports(self.jar, self.reports)
        self.items = self.report("items")
        props = {
            "level-name": "world", "level-type": "minecraft:flat", "level-seed": "mako", "online-mode": "false",
            "generate-structures": "false", "spawn-protection": "0", "view-distance": "3", "simulation-distance": "3",
            "difficulty": "normal", "server-port": str(PORT), "enforce-secure-profile": "false",
            "network-compression-threshold": "-1", "gamemode": "survival", "allow-flight": "true",
            "spawn-monsters": "false", **more,
        }
        with open(os.path.join(root, "eula.txt"), "w") as file:
            file.write("eula=true\n")
        with open(os.path.join(root, "server.properties"), "w") as file:
            file.writelines(f"{key}={value}\n" for key, value in props.items())
        self.server = oracle.Server(self.jar, root)
        self.server.wait_for("Done (", 600)
        self.run("gamerule advance_time false", "gamerule spawn_mobs false", "gamerule random_tick_speed 0",
                 "gamerule advance_weather false", "gamerule block_drops false", "gamerule mob_drops false")

    def report(self, name):
        with open(os.path.join(self.reports, "reports", name + ".json")) as file:
            return json.load(file)

    def run(self, *commands):
        for command in commands:
            self.server.send(command)

    def ask(self, command, text, seconds=10):
        """The line of the console with `text` in it that `command` brings."""
        time.sleep(0.06)
        while not self.server.lines.empty():
            self.server.lines.get()
        self.server.send(command)
        return self.server.wait_for(text, seconds)

    def damage(self, player, path):
        """The damage of an item as the server has it: None for none, "gone" without an item."""
        line = self.ask(f"data get entity {player.name} {path}", "")
        for _ in range(20):
            if "has the following entity data" in line or "Found no elements" in line:
                break
            line = self.server.wait_for("", 5)
        if "Found no elements" in line:
            return "gone"
        found = re.search(r'"minecraft:damage": (\d+)', line)
        return int(found[1]) if found else None

    def join(self, name, x, z):
        player = Player(name, self.log)
        player.sync()
        self.run(f"tp {name} {x} -60 {z} 0 0")
        player.sync()
        time.sleep(0.3)
        return player

    def order(self, player, *commands):
        """Commands of the console, and what came of them."""
        for command in commands:
            self.log.write(act="/" + command)
            self.run(command)
        # The console is read once a tick, before or after the players.
        time.sleep(0.06)
        player.sync()

    def stop(self):
        self.server.stop()


def damageable(items):
    return [name for name, item in items.items() if "minecraft:max_damage" in item["components"]]


def short(name):
    return name.removeprefix("minecraft:")


# ---------------------------------------------------------------- digging


def dig(world, player, state, at=(2, -60, 0)):
    """Puts a block there and digs it, as fast as a large block_break_speed lets the player. Whether it broke, whether
    at once, and how many packets about slots came."""
    world.run(f"setblock {at[0]} {at[1]} {at[2]} {state}")
    key = position(*at)
    if not player.wait(lambda: player.blocks.get(key, 0) != 0, 1.0):
        return {"placed": False}
    before = player.slot_packets
    player.act(f"start {state}", player.dig(0, at), SWING)
    at_once = player.blocks.get(key) == 0
    if not at_once:
        for _ in range(3):
            time.sleep(0.3)
            player.act(f"stop {state}", player.dig(2, at))
            if player.blocks.get(key) == 0:
                break
            player.act(f"start {state}", player.dig(0, at), SWING)
    broke = player.blocks.get(key) == 0
    if not broke:
        world.run(f"setblock {at[0]} {at[1]} {at[2]} air")
        player.wait(lambda: player.blocks.get(key, 0) == 0, 1.0)
    return {"broke": broke, "at_once": at_once, "slots": player.slot_packets - before}


def prepare(world, player):
    world.order(
        player, f"effect give {player.name} saturation infinite 0 true",
        f"attribute {player.name} block_break_speed base set 1024", f"clear {player.name}",
    )
    player.act("first slot", held(0))


def give(world, player, item, place="weapon.mainhand", slot=36):
    """`item` with its components, and what its slot says then."""
    if item == "air" and player.wear(slot) in ("gone", "unknown"):
        return
    before = player.slot_packets
    world.run(f"item replace entity {player.name} {place} with {item}")
    player.wait(lambda: player.slot_packets > before, 1.0)


def blocks(world, player, log):
    """Every block against a tool and against shears. Nothing may be left of the block before, above all no water."""
    prepare(world, player)
    at, key = (2, -60, 0), position(2, -60, 0)
    for item in ("iron_pickaxe", "shears"):
        for number, (name, states) in enumerate(world.report("blocks").items()):
            if number % 100 == 0:
                give(world, player, "air")
                give(world, player, item)
            dry = "[waterlogged=false]" if "waterlogged" in states.get("properties", {}) else ""
            world.run("fill 0 -60 -2 4 -58 2 air", "kill @e[type=item]")
            player.sync()
            player.blocks.pop(key, None)
            world.run(f"setblock 2 -60 0 {name}{dry}")
            if not player.wait(lambda: key in player.blocks, 1.0):
                log.write(found="block", item=item, block=short(name), placed=False)
                continue
            before = player.wear(36)
            player.act(f"start {name}", player.dig(0, at), SWING)
            start, left = player.wear(36), player.blocks.get(key)
            stop = start
            if start == before and left:
                time.sleep(0.4)
                player.act(f"stop {name}", player.dig(2, at))
                stop, left = player.wear(36), player.blocks.get(key)
            log.write(found="block", item=item, block=short(name), before=before, start=start, stop=stop, left=left)


DUG = ("stone", "dirt", "oak_log", "cobweb", "oak_leaves", "obsidian", "glass", "short_grass", "slime_block")


def items(world, player, log):
    """Every item that can wear out against blocks it is made for and others, and one blow on a cow."""
    names = damageable(world.items)
    log.write(found="components", items={
        short(name): {short(key): value for key, value in world.items[name]["components"].items()
                      if short(key) in ("max_damage", "damage", "tool", "weapon", "attribute_modifiers", "equippable",
                                        "break_sound", "damage_resistant", "piercing_weapon", "kinetic_weapon", "enchantable")}
        for name in world.items if set(world.items[name]["components"]) & {
            "minecraft:max_damage", "minecraft:tool", "minecraft:weapon", "minecraft:attribute_modifiers"}})
    prepare(world, player)
    cows = [summon(world, player, "cow", x, z) for x, z in ((1.5, 2), (2.5, 2), (-0.5, 2), (-1.5, 2), (0.5, 2.5), (-1.5, 1),
                                                         (-1.5, -1), (-0.5, -1.5), (0.5, -1.5), (1.5, -1.5))]
    turn = 0
    for name in names:
        give(world, player, "air")
        give(world, player, name)
        for state in DUG:
            before = player.wear(36)
            found = dig(world, player, state)
            log.write(found="dig", item=short(name), block=state, before=before, after=player.wear(36), **found)
        before = player.wear(36)
        player.act(f"hit with {name}", attack(cows[turn % len(cows)]), SWING)
        turn += 1
        log.write(found="hit", item=short(name), before=before, after=player.wear(36))
    for item in VARIANTS:
        after = []
        for what in ("stone", "short_grass", "hit"):
            give(world, player, "air")
            give(world, player, item)
            before = world.damage(player, "SelectedItem")
            if what == "hit":
                player.act(f"hit with {item}", attack(cows[turn % len(cows)]), SWING)
                turn += 1
            else:
                dig(world, player, what)
            after.append([what, before, world.damage(player, "SelectedItem")])
        log.write(found="variant", item=item, after=after)


VARIANTS = (
    "iron_pickaxe[damage=248]", "iron_pickaxe[damage=249]", "iron_sword[damage=247]", "iron_sword[damage=248]",
    "iron_sword[damage=249]", "iron_sword[damage=250]", "iron_sword[damage=400]", "iron_pickaxe[unbreakable={}]",
    "iron_sword[unbreakable={}]", "iron_pickaxe[!damage]", "iron_pickaxe[!max_damage]", "iron_pickaxe[max_damage=5]",
    "iron_pickaxe[!tool]", "iron_sword[!weapon]", "iron_sword[!tool]", "stick[max_damage=100,max_stack_size=1,damage=0]",
    "stick[max_damage=100,max_stack_size=1,damage=0,tool={rules:[]}]",
    "stick[max_damage=100,max_stack_size=1,damage=0,tool={rules:[],damage_per_block:0}]",
    "stick[max_damage=100,max_stack_size=1,damage=0,tool={rules:[],damage_per_block:7}]",
    "stick[max_damage=100,max_stack_size=1,damage=0,weapon={}]",
    "stick[max_damage=100,max_stack_size=1,damage=0,weapon={item_damage_per_attack:0}]",
    "stick[max_damage=100,max_stack_size=1,damage=0,weapon={item_damage_per_attack:7}]",
    "stick[max_damage=100,max_stack_size=1,weapon={item_damage_per_attack:7},tool={rules:[],damage_per_block:7}]",
    "shears[!tool]", "shears[tool={rules:[],damage_per_block:3}]", "shears[unbreakable={}]", "shears[weapon={item_damage_per_attack:3}]",
    "iron_pickaxe[enchantments={unbreaking:3}]", "stick", "stone 5",
)


# ---------------------------------------------------------------- hitting


def summon(world, player, kind, x, z, nbt="", y="-60"):
    count = len(player.spawned)
    world.run(f"summon {kind} {x} {y} {z} {{NoAI:1b,Silent:1b,PersistenceRequired:1b{nbt}}}")
    if not player.wait(lambda: len(player.spawned) > count, 3.0):
        return None
    return player.spawned[-1]


LIVING = ",attributes:[{id:max_health,base:1000}],Health:1000f"
TARGETS = (
    ("cow", LIVING), ("cow", ",Invulnerable:1b"), ("cow", ",Health:1f"), ("zombie", LIVING), ("blaze", LIVING),
    ("villager", LIVING), ("bat", ""), ("armor_stand", ""), ("armor_stand", ",Invulnerable:1b"), ("armor_stand", ",Marker:1b"),
    ("oak_boat", ""), ("minecart", ""), ("item_frame", ",Facing:1b"),
    ("interaction", ",response:1b,width:1f,height:1f"), ("shulker_bullet", ""), ("fireball", ""), ("falling_block", ",Time:1,NoGravity:1b"),
    ("mannequin", ""), ("ender_dragon", ""), ("wither", LIVING), ("shulker", LIVING), ("enderman", LIVING),
)


def hits(world, player, log, watcher):
    prepare(world, player)
    world.order(player, "effect give Probe resistance infinite 255 true")
    for item in ("iron_sword", "iron_axe", "mace", "iron_hoe"):
        for kind, nbt in TARGETS:
            world.run("kill @e[type=!player]")
            time.sleep(0.15)
            give(world, player, "air")
            give(world, player, item)
            target = summon(world, player, kind, 1.5, 1.5, nbt)
            if target is None:
                log.write(found="target", item=item, target=kind + nbt, error="not there")
                continue
            time.sleep(0.15)
            steps = []
            for _ in range(3):
                player.act(f"hit {kind}{nbt} with {item}", attack(target), SWING)
                steps.append(player.wear(36))
            time.sleep(0.6)
            player.act(f"hit {kind}{nbt} with {item} later", attack(target), SWING)
            log.write(found="target", item=item, target=kind + nbt, after=steps, later=player.wear(36))
    world.run("kill @e[type=!player]")
    cow = summon(world, player, "cow", 1.5, 1.5, LIVING)
    for item in ("iron_sword", "iron_axe"):
        for pause in (0.0, 0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.8, 1.2, 2.0):
            give(world, player, "air")
            give(world, player, item)
            time.sleep(2.0)
            player.act(f"first blow with {item}", attack(cow), SWING)
            first = player.wear(36)
            time.sleep(pause)
            player.act(f"second blow after {pause}", attack(cow), SWING)
            log.write(found="second blow", item=item, pause=pause, first=first, second=player.wear(36))
    for mode in ("survival", "creative", "adventure", "spectator"):
        world.order(player, f"gamemode {mode} Watcher")
        give(world, player, "air")
        give(world, player, "iron_sword")
        time.sleep(0.6)
        player.act(f"hit a player in {mode}", attack(watcher.entity), SWING)
        log.write(found="player", mode=mode, after=player.wear(36))
    world.order(player, "gamemode survival Watcher")
    for mode in ("creative", "adventure"):
        world.order(player, f"gamemode {mode} Probe")
        give(world, player, "air")
        give(world, player, "iron_sword")
        time.sleep(0.6)
        player.act(f"{mode}: hit", attack(cow), SWING)
        log.write(found="own mode", mode=mode, what="hit", after=player.wear(36))
        give(world, player, "iron_pickaxe")
        found = dig(world, player, "stone")
        log.write(found="own mode", mode=mode, what="dig", after=player.wear(36), **found)


# ---------------------------------------------------------------- armour


PIECES = ("head", "chest", "legs", "feet")
NAMES = ("helmet", "chestplate", "leggings", "boots")


def dress(world, player, material, names=NAMES, more=""):
    for place in PIECES:
        give(world, player, "air", f"armor.{place}", PLACES[place])
    for place, name in zip(PIECES, NAMES):
        if name in names:
            give(world, player, f"{material}_{name}{more}", f"armor.{place}", PLACES[place])


def worn(player):
    return [player.wear(PLACES[place]) for place in PIECES]


def hurt(world, player, amount, kind, rest="", pause=0.6):
    before = worn(player)
    world.order(player, f"damage Probe {amount} {kind}{rest}")
    after = worn(player)
    time.sleep(pause)
    world.run("effect give Probe instant_health 1 20 true")
    return before, after


def armour(world, player, log):
    world.order(player, "effect give Probe saturation infinite 0 true", "attribute Probe max_health base set 1024",
                "effect give Probe instant_health 1 20 true", "attribute Probe knockback_resistance base set 1", "clear Probe")

    def note(case, found, **more):
        log.write(found="armour", case=case, before=found[0], after=found[1], **more)

    for material, amounts in (
        ("iron", (0, 0.1, 0.5, 0.99, 1, 1.5, 2, 3, 3.9, 3.99, 4, 4.5, 5, 6, 7, 7.99, 8, 9, 10, 11.99, 12, 13, 15.99, 16, 19.99, 20,
                  23.99, 24, 27.99, 28, 30, 32, 40, 41.5, 60)),
        ("leather", (1, 7.99, 8, 12, 20)), ("diamond", (1, 7.99, 8, 12, 20, 40)), ("netherite", (1, 7.99, 8, 12, 20, 40)),
    ):
        for amount in amounts:
            dress(world, player, material)
            note("amount", hurt(world, player, amount, "mob_attack"), material=material, amount=amount)
    for kind in ("falling_anvil", "falling_block"):
        for amount in (1, 4, 5, 6, 8, 10, 11, 12, 16, 22):
            dress(world, player, "iron")
            note("falls on", hurt(world, player, amount, kind), kind=kind, amount=amount)
            dress(world, player, "iron", ("chestplate", "leggings", "boots"))
            note("falls on, no helmet", hurt(world, player, amount, kind), kind=kind, amount=amount)
    for names in (("helmet",), ("chestplate",), ("leggings",), ("boots",), ("helmet", "boots")):
        for amount in (3, 12, 20):
            dress(world, player, "iron", names)
            note("pieces", hurt(world, player, amount, "mob_attack"), pieces=names, amount=amount)
    kinds = sorted(world.damage_types)
    for material in ("iron", "netherite"):
        for kind in kinds:
            dress(world, player, material)
            note("kind", hurt(world, player, 20, kind), material=material, kind=kind)
    for first, second, gap in ((8, 20, 0.1), (20, 8, 0.1), (20, 20, 0.1), (4, 7, 0.1), (8, 20, 0.3), (8, 20, 0.45), (8, 20, 0.55)):
        dress(world, player, "iron")
        one = hurt(world, player, first, "mob_attack", pause=0)
        time.sleep(gap)
        two = hurt(world, player, second, "mob_attack")
        log.write(found="armour", case="twice", amounts=[first, second], gap=gap, after=[one[1], two[1]])
    world.run("summon zombie 3 -60 3 {NoAI:1b,Silent:1b,Tags:[\"z\"],PersistenceRequired:1b}")
    for level in ("peaceful", "easy", "normal", "hard"):
        world.order(player, f"difficulty {level}")
        if level == "easy":
            world.order(player, 'summon zombie 3 -60 3 {NoAI:1b,Silent:1b,Tags:["z"],PersistenceRequired:1b}')
        for amount in (8, 12, 16):
            dress(world, player, "iron")
            note("difficulty", hurt(world, player, amount, "mob_attack", " by @e[tag=z,limit=1]"), level=level, amount=amount)
    world.order(player, "difficulty normal")
    for effect, level in (("resistance", 1), ("resistance", 4), ("absorption", 60)):
        world.order(player, f"effect give Probe {effect} 60 {level} true")
        dress(world, player, "iron")
        note("effect", hurt(world, player, 20, "mob_attack"), effect=effect, level=level)
        world.order(player, f"effect clear Probe {effect}")
    for mode in ("creative", "adventure"):
        world.order(player, f"gamemode {mode} Probe")
        dress(world, player, "iron")
        note("mode", hurt(world, player, 20, "mob_attack"), mode=mode)
    world.order(player, "gamemode survival Probe")
    for place, item in (
        ("head", "turtle_helmet"), ("head", "carved_pumpkin"), ("chest", "elytra"), ("chest", "elytra[damage=431]"),
        ("head", "iron_pickaxe"), ("head", "stick[max_damage=100,max_stack_size=1,damage=0]"),
        ("head", "stick[max_damage=100,max_stack_size=1,damage=0,equippable={slot:head}]"),
        ("head", "stick[max_damage=100,max_stack_size=1,damage=0,equippable={slot:feet}]"),
        ("head", "stick[max_damage=100,max_stack_size=1,damage=0,equippable={slot:head,damage_on_hurt:false}]"),
        ("head", "iron_helmet[equippable={slot:head,damage_on_hurt:false}]"), ("head", "iron_helmet[!equippable]"),
        ("head", "iron_helmet[!attribute_modifiers]"), ("head", "iron_helmet[unbreakable={}]"),
        ("head", "iron_helmet[max_damage=3]"), ("head", "iron_helmet[damage=160]"), ("head", "iron_helmet[damage=159]"),
        ("head", 'iron_helmet[damage_resistant={types:"#minecraft:is_fire"}]'),
    ):
        for kind in ("mob_attack", "in_fire", "falling_anvil"):
            dress(world, player, "iron", ())
            give(world, player, item, f"armor.{place}", PLACES[place])
            before = world.damage(player, f"equipment.{place}")
            hurt(world, player, 20, kind)
            log.write(found="armour", case="item", item=item, kind=kind, before=before, after=world.damage(player, f"equipment.{place}"))
    dress(world, player, "iron", ())
    for item in ("shield", "iron_chestplate"):
        give(world, player, item, "weapon.offhand", 45)
        hurt(world, player, 20, "mob_attack")
        log.write(found="armour", case="off hand", item=item, after=world.damage(player, "equipment.offhand"))
    give(world, player, "air", "weapon.offhand", 45)


# ---------------------------------------------------------------- breaking, packet by packet


def sequences(world, player, log):
    """With the player's own speed, and everything both players are sent."""
    world.order(player, "effect give Probe saturation infinite 0 true", "clear Probe")
    at = (2, -60, 0)

    def dig_slowly(name, state, seconds, item=None):
        world.order(player, f"setblock {at[0]} {at[1]} {at[2]} {state}")
        if item:
            give(world, player, "air")
            world.order(player, f"item replace entity Probe weapon.mainhand with {item}")
        time.sleep(0.5)
        player.act(f"{name}: start", player.dig(0, at), SWING, wait=seconds)
        player.act(f"{name}: stop", player.dig(2, at), wait=0.4)

    for _ in range(2):
        dig_slowly("iron pickaxe on stone", "stone", 0.6, "iron_pickaxe")
        dig_slowly("again", "stone", 0.6)
        dig_slowly("last use", "stone", 0.6, "iron_pickaxe[damage=249]")
        dig_slowly("sword on a cobweb", "cobweb", 0.6, "iron_sword")
        dig_slowly("last use of a sword", "cobweb", 0.6, "iron_sword[damage=249]")
        dig_slowly("wrong tool", "oak_log", 3.2, "iron_pickaxe")
        dig_slowly("grass", "short_grass", 0.1, "iron_pickaxe")
        dig_slowly("too early", "stone", 0.1, "iron_pickaxe")
        dig_slowly("golden shovel on snow, at once", "snow", 0.1, "golden_shovel")
        dig_slowly("bare", "dirt", 0.9, "air")
    world.order(player, "gamerule block_drops true")
    dig_slowly("last use, with drops", "stone", 0.6, "iron_pickaxe[damage=249]")
    world.order(player, "gamerule block_drops false", "kill @e[type=item]", "clear Probe")
    world.order(player, f"setblock {at[0]} {at[1]} {at[2]} stone", "item replace entity Probe hotbar.0 with iron_pickaxe",
                "item replace entity Probe hotbar.1 with iron_pickaxe")
    player.act("change while digging: start", player.dig(0, at), SWING, wait=0.3)
    player.act("change while digging: second pickaxe", held(1), wait=0.5)
    player.act("change while digging: stop", player.dig(2, at), wait=0.4)
    player.act("first slot again", held(0), wait=0.3)
    world.order(player, "clear Probe")
    cow = summon(world, player, "cow", 1.5, 1.5, LIVING)
    for item in ("iron_sword", "iron_sword[damage=249]", "iron_axe", "iron_axe[damage=249]", "iron_pickaxe[damage=248]", "iron_hoe", "air"):
        give(world, player, "air")
        world.order(player, f"item replace entity Probe weapon.mainhand with {item}")
        time.sleep(2)
        player.act(f"hit with {item}", attack(cow), SWING, wait=0.6)
    world.order(player, "clear Probe", "attribute Probe knockback_resistance base set 1")
    for places in (("head",), ("chest",), ("legs",), ("feet",), ("head", "chest", "legs", "feet")):
        for place, name, most in zip(PIECES, NAMES, (165, 240, 225, 195)):
            if place in places:
                world.order(player, f"item replace entity Probe armor.{place} with iron_{name}[damage={most - 1}]")
        time.sleep(0.5)
        world.order(player, "damage Probe 4 mob_attack")
        time.sleep(0.8)
        world.order(player, "effect give Probe instant_health 1 5 true")
    dress(world, player, "iron")
    world.order(player, "damage Probe 4 mob_attack")
    time.sleep(0.8)
    world.order(player, "damage Probe 2 mob_attack")
    time.sleep(0.2)
    world.order(player, "damage Probe 8 mob_attack")
    time.sleep(0.8)
    world.order(player, "gamerule keep_inventory true", "damage Probe 100 mob_attack")
    time.sleep(0.5)
    player.act("come back", (0x0B, varint(0)), wait=1.0)


# ---------------------------------------------------------------- scenes that our own server can play as well


def scenes(world, player):
    """Everything here is a packet of the player, commands too, so that it can be sent to another server."""
    ids = {short(name): entry["protocol_id"] for name, entry in world.report("registries")["minecraft:item"]["entries"].items()}

    used = {}

    def put(slot, item=None, damage=None):
        stack = b"\0"
        if item:
            used[item] = ids[item]
            stack = varint(1) + varint(ids[item])
            stack += b"\0\0" if damage is None else b"\x01\0\x03" + varint(len(varint(damage))) + varint(damage)
        return 0x37, struct.pack(">h", slot) + stack

    def command(text):
        return 0x06, string(text)

    def act(name, *packets, wait=0.45):
        player.act(name, *packets, wait=wait)

    def dig(name, state, slot, seconds=0.7):
        act(f"{name}: the block", command(f"setblock 2 -60 0 {state}"), held(slot))
        act(f"{name}: start", player.dig(0, (2, -60, 0)), SWING, wait=seconds)
        act(f"{name}: stop", player.dig(2, (2, -60, 0)))

    world.run("op Probe")
    time.sleep(0.5)
    act("scene: attributes")
    act("creative", command("gamemode creative"))
    act("the hotbar", put(36, "iron_sword"), put(37, "iron_axe"), put(39, "iron_sword"), put(40, "iron_sword", 5),
        put(41, "stone"), put(42, "trident"), put(43, "netherite_hoe"))
    act("nothing in the first slot", put(36))
    act("the sword again", put(36, "iron_sword"))
    act("survival", command("gamemode survival"))
    for slot in (1, 2, 0, 3, 4, 5, 6, 7, 1):
        act(f"hold slot {slot}", held(slot))
    act("away and back at once", held(0), held(1))
    act("change hands", player.dig(6, (0, 0, 0), 0))
    act("change hands back", player.dig(6, (0, 0, 0), 0))
    act("drop the axe", player.dig(4, (0, 0, 0), 0))
    act("creative again", command("gamemode creative"))
    act("a helmet", put(5, "iron_helmet"))
    act("the rest", put(6, "diamond_chestplate"), put(7, "netherite_leggings"), put(8, "leather_boots"))
    act("a worn helmet", put(5, "iron_helmet", 7))
    act("no leggings", put(7))
    act("an elytra", put(6, "elytra"))
    act("an iron chestplate", put(6, "iron_chestplate"))
    act("leggings in the hand", put(36, "iron_leggings"), held(0))
    act("survival again", command("gamemode survival"))
    act("put the leggings on", (0x40, varint(0) + varint(900) + struct.pack(">ff", 0, 0)))
    act("sprint", player.order(1))
    act("stop sprinting", player.order(2))
    act("sprint, stop and sprint", player.order(1), player.order(2), player.order(1))
    act("hold the sword while sprinting", held(3))
    act("stop sprinting for good", player.order(2))
    act("sneak", (0x2A, b"\x20"))
    act("stand up", (0x2A, b"\x00"))
    act("die", command("kill @s"), wait=1.0)
    act("come back", (0x0B, varint(0)), wait=1.0)
    act("scene: wear")
    act("to the place", command("tp @s 0.5 -60 0.5"), wait=0.6)
    act("creative once more", command("gamemode creative"))
    act("the tools", put(36, "iron_pickaxe", 249), put(37, "iron_sword"), put(38, "iron_sword", 249), put(39, "iron_pickaxe"),
        put(40, "golden_shovel"))
    act("survival once more", command("gamemode survival"))
    dig("a pickaxe on stone", "stone", 3)
    dig("the same again", "stone", 3)
    dig("its last use", "stone", 0)
    dig("a sword on a cobweb", "cobweb", 1)
    dig("the last use of a sword", "cobweb", 2)
    dig("a pickaxe on dirt", "dirt", 3, 1.2)
    dig("a pickaxe on grass", "short_grass", 3, 0.2)
    dig("a shovel on snow, which breaks at once", "snow", 4, 0.2)
    dig("no item", "dirt", 8, 1.2)
    act("creative for the last time", command("gamemode creative"))
    dig("a pickaxe in Creative Mode", "stone", 3, 0.2)
    world.log.write(found="items", items=used)


# ---------------------------------------------------------------- attributes


def attributes(world, player, log, watcher):
    def tell(*commands, pause=0.25):
        world.order(player, *commands)
        time.sleep(pause)

    def act(name, *packets, pause=0.25):
        player.act(name, *packets, wait=pause)

    tell("clear Probe")
    act("first slot", held(0))
    for name, item in world.items.items():
        if not item["components"].get("minecraft:attribute_modifiers"):
            continue
        slots = {entry.get("slot", "any") for entry in item["components"]["minecraft:attribute_modifiers"]}
        place = "weapon.mainhand" if slots & {"mainhand", "hand", "any"} else "armor." + next(iter(slots & set(PIECES)), "body")
        if place == "armor.body":
            continue
        tell(f"item replace entity Probe {place} with {name}", pause=0.08)
        tell(f"item replace entity Probe {place} with air", pause=0.08)
    for slot, item in enumerate(("iron_sword", "iron_axe", "air", "iron_sword", "iron_sword[damage=5]", "diamond_sword", "stone")):
        tell(f"item replace entity Probe hotbar.{slot} with {item}")
    for slot in (1, 2, 1, 0, 3, 4, 5, 6, 0):
        act(f"hold slot {slot}", held(slot))
    act("hold the axe and go back at once", held(1), held(0))
    act("hold the axe, hit nothing", held(1), SWING)
    act("swap hands", player.dig(6, (0, 0, 0), 0))
    act("swap hands back", player.dig(6, (0, 0, 0), 0))
    act("drop the axe", player.dig(4, (0, 0, 0), 0))
    tell("kill @e[type=item]", "clear Probe")
    for number, (place, name) in enumerate(zip(PIECES, NAMES)):
        tell(f"item replace entity Probe hotbar.{number} with iron_{name}")
    for number in range(4):
        act(f"hold piece {number}", held(number))
        act(f"put on piece {number}", (0x40, varint(0) + varint(900 + number) + struct.pack(">ff", 0, 0)))
    act("first slot", held(0))
    act("take the helmet off with a click", (0x11, varint(0) + varint(0) + struct.pack(">hb", 5, 0) + varint(0) + b"\0\0"))
    act("put it back", (0x11, varint(0) + varint(0) + struct.pack(">hb", 5, 0) + varint(0) + b"\0\0"))
    act("shift click on the boots", (0x11, varint(0) + varint(0) + struct.pack(">hb", 8, 0) + varint(1) + b"\0\0"))
    tell("item replace entity Probe armor.feet with iron_boots", "item replace entity Probe armor.legs with iron_leggings")
    tell("item replace entity Probe armor.head with diamond_helmet", "item replace entity Probe armor.chest with netherite_chestplate")
    tell("item replace entity Probe weapon.mainhand with diamond_axe")
    tell("damage Probe 4 mob_attack", pause=0.8)
    act("sprint", player.order(1))
    act("change the axe while sprinting", held(1))
    act("back to the axe", held(0))
    act("stop sprinting and sprint at once", player.order(2), player.order(1))
    act("stop sprinting", player.order(2))
    act("sneak", (0x2A, b"\x20"))
    act("stand up", (0x2A, b"\x00"))
    for effect in ("speed", "slowness", "haste", "mining_fatigue", "strength", "weakness", "jump_boost", "luck", "unluck",
                   "health_boost", "absorption", "invisibility", "raid_omen"):
        tell(f"effect give Probe {effect} 30 1 true")
        tell(f"effect clear Probe {effect}")
    for mode in ("creative", "adventure", "spectator", "survival"):
        tell(f"gamemode {mode} Probe", pause=0.4)
    late = world.join("Late", 2.5, 2.5)
    time.sleep(0.5)
    late.sock.close()
    time.sleep(0.5)
    tell("gamerule keep_inventory true", "kill Probe", pause=0.6)
    act("come back with everything", (0x0B, varint(0)), pause=1.0)
    tell("tp Probe 0.5 -60 0.5", "execute in the_nether run tp Probe 0.5 200 0.5", pause=1.5)
    tell("execute in overworld run tp Probe 0.5 -60 0.5", pause=1.5)
    tell("effect give Probe speed infinite 0 true", "attribute Probe luck modifier add mako:lucky 3 add_value")
    tell("gamerule keep_inventory false", "kill Probe", pause=0.6)
    act("come back with nothing", (0x0B, varint(0)), pause=1.0)
    tell("tp Probe 0.5 -60 0.5", "kill @e[type=item]")
    stick = 'stick[equippable={{slot:"{on}"}},attribute_modifiers=[{{type:"{type}",id:"mako:{id}",amount:{amount},operation:"add_value",slot:"{slot}"}}]]'
    places = (("weapon.mainhand", "head"), ("weapon.offhand", "head"), *((f"armor.{place}", place) for place in PIECES))
    for group in GROUPS:
        for place, on in places:
            item = stick.format(on=on, type="luck", id=group, amount=1, slot=group)
            tell(f"item replace entity Probe {place} with {item}", pause=0.08)
            tell(f"item replace entity Probe {place} with air", pause=0.08)
    for name in sorted(world.report("registries")["minecraft:attribute"]["entries"]):
        item = stick.format(on="head", type=name, id="each", amount=0.01, slot="any")
        tell(f"item replace entity Probe weapon.mainhand with {item}", pause=0.08)
        tell("item replace entity Probe weapon.mainhand with air", pause=0.08)

    def same(amount):
        return stick.format(on="head", type="luck", id="same", amount=amount, slot="any")

    tell(f"item replace entity Probe weapon.mainhand with {same(1)}")
    tell(f"item replace entity Probe weapon.offhand with {same(2)}")
    act("same number: swap hands", player.dig(6, (0, 0, 0), 0))
    act("same number: swap hands back", player.dig(6, (0, 0, 0), 0))
    tell("item replace entity Probe weapon.offhand with air")
    tell(f"item replace entity Probe armor.head with {same(3)}")
    tell("item replace entity Probe weapon.mainhand with air")
    tell("item replace entity Probe armor.head with air")
    tell(f"item replace entity Probe weapon.offhand with {same(4)}")
    act("same number: from the off hand to the empty main hand", player.dig(6, (0, 0, 0), 0))
    act("same number: and back", player.dig(6, (0, 0, 0), 0))
    tell("item replace entity Probe weapon.offhand with air")
    tell("item replace entity Probe weapon.mainhand with iron_sword[damage=249]")
    cow = summon(world, player, "cow", 1.5, 1.5, LIVING)
    act("break the sword", attack(cow), SWING)
    for place, name in zip(PIECES, NAMES):
        tell(f"item replace entity Probe armor.{place} with iron_{name}")
    tell("item replace entity Probe weapon.mainhand with iron_sword")
    player.sock.close()
    time.sleep(1.5)
    log.write(act="joins again in iron with a sword")
    again = world.join("Probe", 0.5, 0.5)
    time.sleep(1)
    world.order(again, "attribute Probe armor get", "attribute Probe attack_speed get", "attribute Probe attack_damage get")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--part", required=True)
    parser.add_argument("--again", type=int, default=0, help="a number for the name of the file, to see what changes from run to run")
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    log = Log(os.path.join(args.out, f"{args.part}-{args.again}.jsonl"))
    world = World(args.work, log)
    try:
        import zipfile

        with zipfile.ZipFile(world.client) as jar:
            folder = "data/minecraft/damage_type/"
            world.damage_types = [re.sub(r".*/|\.json$", "", name) for name in jar.namelist() if name.startswith(folder) and name.endswith(".json")]
        watcher = world.join("Watcher", 3.5, 3.5)
        log.write(act="Probe joins")
        player = world.join("Probe", 0.5, 0.5)
        log.write(found="players", probe=player.entity, watcher=watcher.entity)
        parts = {
            "blocks": lambda: blocks(world, player, log), "items": lambda: items(world, player, log),
            "hits": lambda: hits(world, player, log, watcher), "armour": lambda: armour(world, player, log),
            "scenes": lambda: scenes(world, player), "break": lambda: sequences(world, player, log), "attributes": lambda: attributes(world, player, log, watcher),
        }
        parts[args.part]()
        log.write(found="end")
    finally:
        world.stop()
        shutil.copy(os.path.join(args.work, "server", "server.log"), os.path.join(args.out, f"{args.part}-{args.again}.server.log"))


if __name__ == "__main__":
    main()
