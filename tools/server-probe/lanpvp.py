#!/usr/bin/env python3
"""Asks the real 1.21.11 server, as a black box, what several players do to each other and hear of each other: blows,
waypoints of the locator bar, steps, placed blocks, cracks, one chest for two, and who sleeps.

The server runs without accounts on this computer, the players are bots that exist only here. A data pack of two lines
sends everybody the number of each tick, so that every packet is written down with its tick, and the bots act once a
tick as a client does.

    python3 tools/server-probe/lanpvp.py --work DIR --out DIR --parts blows reach

Each part writes OUT/<part>.json: `players` (name, entity number, id), `acts` ([tick, who, name, packets]), and `heard`
by name ([tick, packet id, body in hex]). What a bot sends in tick N reaches the server before its tick N + 1, and a
Client Tick End goes before it. Written from the Minecraft Wiki ("Java Edition protocol/Packets").
"""
import argparse
import importlib.util
import json
import math
import os
import shutil
import struct
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def module(name, *path):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, "..", *path))
    found = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(found)
    return found


oracle = module("oracle", "worldgen-oracle", "oracle.py")
lan = module("lan_guest", "lan-guest.py")

PORT = 25599
VERSION = "1.21.11"
TICK_TEXT, LOGIN, TELEPORT = 0x55, 0x30, 0x46
# Chunks, light, time, tags and the like: nothing about other players.
DULL = {0x0B, 0x0C, 0x0D, 0x10, 0x25, 0x2B, 0x2C, 0x2F, 0x48, 0x54, 0x5C, 0x6F, 0x80, 0x83, 0x84}
SNEAK, JUMP = 0x20, 0x10
ATTACK, USE = 1, 0
LEAVE_BED, START_SPRINTING, STOP_SPRINTING = 0, 1, 2
START_DIG, ABORT_DIG, STOP_DIG, RELEASE = 0, 1, 2, 5
FLOOR = -60


def position(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | (y & 0xFFF))


class Bot:
    def __init__(self, room, name, loaded=True):
        self.room, self.name, self.loaded = room, name, loaded
        self.id, self.entity, self.place, self.look = None, None, [0.0, 0.0, 0.0], (0.0, 0.0)
        self.tick, self.sequence, self.window, self.state = 0, 0, 0, 0
        self.heard = room.heard.setdefault(name, [])
        self.quiet = False
        self.lock, self.stop, self.gone = threading.Lock(), False, threading.Event()
        threading.Thread(target=self.live, daemon=True).start()
        room.until(lambda: self.entity is not None and self.tick, 60)
        room.acts.append([room.tick, name, "joined", [self.entity, self.id]])

    def live(self):
        try:
            guest = self.guest = lan.Guest(("127.0.0.1", PORT), {"events": []})
            send = guest.send

            def locked(*args):
                with self.lock:
                    send(*args)

            guest.send = locked
            head = lan.varint(lan.PROTOCOL) + lan.string("127.0.0.1") + struct.pack(">H", PORT) + lan.varint(2)
            guest.send(0x00, head)
            guest.send(0x00, lan.string(self.name) + bytes(16))
            while not self.stop:
                found = guest.read(0.1)
                if found:
                    self.packet(guest, *found)
        except lan.Closed:
            self.heard.append([self.tick, -1, ""])
        except Exception as error:
            self.heard.append([self.tick, -2, repr(error)])
        finally:
            self.gone.set()
            self.guest.sock.close()

    def packet(self, guest, packet_id, body):
        if guest.state == "login":
            if packet_id == 0x02:
                self.id = body[:16].hex()
            return lan.in_login(guest, {}, None, None, packet_id, body)
        if guest.state == "configuration":
            return lan.in_configuration(guest, packet_id, body)
        if packet_id == TICK_TEXT:
            text = lan.nbt(body, 1, body[0])[0]
            text = text.get("text", "") if isinstance(text, dict) else text
            if text.isdigit():
                self.tick = int(text)
                if not self.quiet:
                    guest.send(0x0C)
                return self.room.ticked(self.tick)
        if packet_id == TELEPORT:
            teleport, i = lan.read_varint(body, 0)
            values = struct.unpack(">dddddd", body[i : i + 48])
            self.place = list(values[:3])
            guest.send(0x00, lan.varint(teleport))
            guest.send(0x1E, struct.pack(">ddd", *self.place) + struct.pack(">ff", *self.look) + b"\x01")
        elif packet_id == 0x0B:
            guest.send(0x0A, struct.pack(">f", 20.0))
        elif packet_id == 0x2B:
            guest.send(0x1B, body)
        elif packet_id == 0x3B:
            guest.send(0x2C, body)
        elif packet_id == LOGIN:
            self.entity = struct.unpack(">i", body[:4])[0]
            guest.send(0x0D, lan.string("en_us") + bytes([self.room.view, 0, 1, 0x7F, 1, 0, 1, 0]))
            if self.loaded:
                guest.send(0x2B)
        elif packet_id == 0x39:
            self.window = lan.read_varint(body, 0)[0]
        elif packet_id in (0x12, 0x14):
            window, i = lan.read_varint(body, 0)
            if window == self.window:
                self.state = lan.read_varint(body, i)[0]
        if packet_id not in DULL:
            self.heard.append([self.tick, packet_id, body.hex()])

    def act(self, name, *packets):
        self.room.acts.append([self.room.tick, self.name, name, [[number, body.hex()] for number, body in packets]])
        for number, body in packets:
            self.guest.send(number, body)

    def next(self):
        self.sequence += 1
        return lan.varint(self.sequence)

    def hit(self, other, sneaking=False, name="hit"):
        target = other if isinstance(other, int) else other.entity
        attack = lan.varint(target) + lan.varint(ATTACK) + bytes([sneaking])
        self.act(name, (0x19, attack), (0x3C, lan.varint(0)))

    def swing(self):
        self.act("swing", (0x3C, lan.varint(0)))

    def held(self, slot):
        self.act("held", (0x34, struct.pack(">h", slot)))

    def keys(self, bits):
        self.act("keys", (0x2A, bytes([bits])))

    def order(self, action):
        self.act("order", (0x29, lan.varint(self.entity) + lan.varint(action) + lan.varint(0)))

    def go(self, dx=0.0, dy=0.0, dz=0.0, ground=True, look=None):
        self.place = [self.place[0] + dx, self.place[1] + dy, self.place[2] + dz]
        at = struct.pack(">ddd", *self.place)
        if look is None:
            return self.act("move", (0x1D, at + bytes([ground])))
        self.look = look
        self.act("move", (0x1E, at + struct.pack(">ff", *look) + bytes([ground])))

    def turn(self, yaw, pitch=0.0):
        self.look = (yaw, pitch)
        self.act("turn", (0x1F, struct.pack(">ff", yaw, pitch) + b"\x01"))

    def dig(self, action, at=(0, 0, 0), face=1):
        self.act("dig", (0x28, lan.varint(action) + position(*at) + bytes([face]) + self.next()))

    def use_on(self, at, face=1, point=(0.5, 1.0, 0.5), hand=0):
        point = struct.pack(">fff", *point) + b"\x00\x00"
        body = lan.varint(hand) + position(*at) + lan.varint(face) + point + self.next()
        self.act("use on", (0x3F, body), (0x3C, lan.varint(hand)))

    def use(self, hand=0):
        self.act("use", (0x40, lan.varint(hand) + self.next() + struct.pack(">ff", *self.look)))

    def click(self, slot, button=0, mode=0, state=None):
        head = lan.varint(self.window) + lan.varint(self.state if state is None else state)
        self.act("click", (0x11, head + struct.pack(">hb", slot, button) + lan.varint(mode) + b"\x00\x00"))

    def close(self):
        self.act("close", (0x12, lan.varint(self.window)))

    def respawn(self):
        self.act("respawn", (0x0B, lan.varint(0)))
        self.act("loaded", (0x2B, b""))

    def leave(self):
        self.stop = True
        self.gone.wait(5)


class Room:
    def __init__(self, server):
        self.server, self.tick, self.heard, self.acts, self.bots = server, 0, {}, [], {}
        self.news, self.view = threading.Condition(), 8

    def ticked(self, tick):
        with self.news:
            self.tick = max(self.tick, tick)
            self.news.notify_all()

    def until(self, done, seconds):
        end = time.monotonic() + seconds
        with self.news:
            while not done():
                if time.monotonic() > end:
                    raise SystemExit("the server stands still")
                self.news.wait(0.5)

    def wait(self, ticks=1):
        goal = self.tick + ticks
        self.until(lambda: self.tick >= goal, 30 + ticks)

    def run(self, *commands, wait=2):
        for command in commands:
            self.acts.append([self.tick, "", "/" + command, []])
            self.server.send(command)
        self.wait(wait)

    def note(self, **what):
        self.acts.append([self.tick, "", "note", what])

    def join(self, *names, **how):
        for name in names:
            self.bots[name] = Bot(self, name, **how)
        return [self.bots[name] for name in names]

    def put(self, bot, x, y, z, yaw=0.0, pitch=0.0):
        bot.look = (yaw, pitch)
        self.acts.append([self.tick, "", "put", [bot.name, x, y, z, yaw, pitch]])
        self.server.send(f"tp {bot.name} {x:.6f} {y:.6f} {z:.6f} {yaw} {pitch}")


def heal(room, *bots):
    for bot in bots:
        room.server.send(f"effect give {bot.name} minecraft:instant_health 1 7 true")


def arm(room, bot, item):
    what = f"with {item}" if item else "with air"
    room.server.send(f"item replace entity {bot.name} weapon.mainhand {what}")


def four(room, life=200):
    """Alice hits Bob; Dan is beside her to take the blows that only use up her charge; Carol looks on."""
    alice, bob, carol, dan = room.join("Alice", "Bob", "Carol", "Dan")
    for bot in (bob, dan):
        room.server.send(f"attribute {bot.name} minecraft:max_health base set {life}")
    room.put(alice, 0.5, FLOOR, 0.5)
    room.put(bob, 0.5, FLOOR, 2.5, 180)
    room.put(carol, 0.5, FLOOR, 12.5, 180)
    room.put(dan, 3.3, FLOOR, 0.5, 90)
    room.wait(5)
    heal(room, bob, dan)
    room.wait(30)
    return alice, bob, carol, dan


WEAPONS = (
    "", "wooden_sword", "golden_sword", "stone_sword", "copper_sword", "iron_sword", "diamond_sword", "netherite_sword",
    "wooden_axe", "golden_axe", "stone_axe", "copper_axe", "iron_axe", "diamond_axe", "netherite_axe",
    "iron_pickaxe", "iron_shovel", "wooden_hoe", "iron_hoe", "trident", "mace", "iron_spear", "stick",
)


def charge(room, full=("", "diamond_sword", "diamond_axe", "wooden_axe")):
    """The damage of a blow `after` ticks after the last one, for every weapon."""
    alice, bob, carol, dan = four(room)
    for item in WEAPONS:
        arm(room, alice, item)
        room.wait(40)
        for after in range(1, 28) if item in full else (1, 4, 8, 12, 16, 22, 30):
            heal(room, bob, dan)
            room.wait(24)
            room.note(part="charge", item=item, after=after)
            alice.hit(dan, name="spend")
            room.wait(after)
            alice.hit(bob)
            room.wait(4)
    arm(room, alice, "diamond_sword")
    # What else makes the charge begin again.
    for name in ("nothing", "swing", "slot", "slot and back", "same item", "other item", "miss a stranger", "another kind",
                 "another kind by command", "empty before", "dig", "use"):
        for after in (2, 6):
            heal(room, bob, dan)
            room.run("item replace entity Alice hotbar.1 with diamond_sword", "item replace entity Alice hotbar.2 with stick")
            room.wait(40)
            room.note(part="again", how=name, after=after)
            if name == "swing":
                alice.swing()
            elif name == "slot":
                alice.held(1)
            elif name == "slot and back":
                alice.held(2)
                alice.held(0)
            elif name == "same item":
                room.server.send("item replace entity Alice weapon.mainhand with diamond_sword")
            elif name == "other item":
                room.server.send("item replace entity Alice weapon.mainhand with diamond_sword[damage=5]")
            elif name == "miss a stranger":
                alice.act("stranger", (0x19, lan.varint(99999) + lan.varint(ATTACK) + bytes(1)))
            elif name in ("another kind", "empty before"):
                alice.held(2 if name == "another kind" else 5)
                room.wait(30)
                alice.held(0)
            elif name == "another kind by command":
                room.run("item replace entity Alice weapon.mainhand with stick", wait=30)
                room.server.send("item replace entity Alice weapon.mainhand with diamond_sword")
            elif name == "dig":
                alice.dig(START_DIG, (0, -61, 1))
                alice.dig(ABORT_DIG, (0, -61, 1))
            elif name == "use":
                alice.use()
            room.wait(after)
            alice.hit(bob)
            room.wait(6)
            if name == "slot":
                alice.held(0)
    return room


def blows(room):
    """What everybody hears of a blow, a critical one, one from a sprint and a sweep; knockback; the quiet time."""
    alice, bob, carol, dan = four(room)
    room.run("gamemode survival @a")

    def case(name, before=None, then=None, rest=45, **more):
        heal(room, bob, dan, carol)
        room.wait(rest)
        room.note(part="blow", name=name, **more)
        if before:
            before()
        alice.hit(bob)
        if then:
            then()
        room.wait(14)

    def jump(low=3):
        """Up and down as a client jumps, until `low` ticks after the top."""
        for dy in (0.42, 0.33, 0.25, 0.16, 0.08, 0.0, -0.08, -0.15, -0.23, -0.3)[: 6 + low]:
            alice.go(dy=dy, ground=False)
            room.wait()

    def land():
        alice.go(dy=FLOOR - alice.place[1], ground=True)

    def sprinting():
        alice.order(START_SPRINTING)
        room.wait()

    def stop():
        room.wait()
        alice.order(STOP_SPRINTING)

    for item in ("", "iron_sword", "iron_axe", "stick"):
        arm(room, alice, item)
        case("plain", item=item)
        case("falling", jump, land, item=item)
        case("rising", lambda: jump(-3), land, item=item)
        case("first tick down", lambda: jump(1), land, item=item)
        case("sprinting", sprinting, stop, item=item)
        case("falling and sprinting", lambda: (sprinting(), jump()), lambda: (land(), stop()), item=item)
        case("sneaking", lambda: (alice.keys(SNEAK), room.wait()), lambda: alice.keys(0), item=item)
        for after in range(1, 14) if item == "iron_sword" else (2, 6):
            case("falling again", lambda: (alice.hit(dan, name="spend"), room.wait(after - 4 if after > 4 else 0), jump()), land, item=item, after=after)
    arm(room, alice, "iron_sword")
    # Where the push goes: by the places or by the look.
    for x, z, yaw in ((0.5, 0.5, 0), (-1.5, 2.5, -90), (0.5, 4.5, 180), (-0.9, 1.1, -45), (0.5, 0.5, 30), (0.5, 2.5, 0), (0.5, 0.5, 90)):
        for fast in (False, True):
            room.put(alice, x, FLOOR, z, yaw)
            case("push", sprinting if fast else None, stop if fast else None, x=x, z=z, yaw=yaw, sprint=fast)
    room.put(alice, 0.5, FLOOR, 0.5)
    for after in (1, 3, 5, 8, 10, 11, 12, 13):
        case("weak sprint", lambda: (alice.hit(dan, name="spend"), sprinting(), room.wait(after - 1)), stop, after=after)
    # Whoever is hit in the air, moving, or again while still pushed.
    case("target in the air", lambda: (bob.go(dy=0.5, ground=False), room.wait()), lambda: bob.go(dy=-0.5))
    case("target walks", lambda: [(bob.go(dz=0.2), room.wait()) for _ in range(4)], lambda: bob.go(dz=-0.8))
    for after in range(0, 13):
        def leap():
            speed = 0.42
            for _ in range(after):
                bob.go(dy=max(speed, FLOOR - bob.place[1]), ground=bob.place[1] + speed <= FLOOR)
                speed = (speed - 0.08) * 0.98
                room.wait()
        case("target jumps", leap, lambda: (room.wait(), room.put(bob, 0.5, FLOOR, 2.5, 180)), after=after)
    for step in (0.1, 0.2158, 0.2806):
        for way in ("dx", "dz"):
            case("target goes on", lambda: [(bob.go(**{way: step}), room.wait()) for _ in range(5)], lambda: (room.wait(), room.put(bob, 0.5, FLOOR, 2.5, 180)), step=step, way=way)
    case("target sneaks", lambda: (bob.keys(SNEAK), room.wait()), lambda: bob.keys(0))
    for item in ("netherite_chestplate", "iron_chestplate"):
        room.run(f"item replace entity Bob armor.chest with {item}")
        case("armour", worn=item)
    for tier in ("leather", "iron", "diamond", "netherite"):
        for slot, piece in (("head", "helmet"), ("chest", "chestplate"), ("legs", "leggings"), ("feet", "boots")):
            room.server.send(f"item replace entity Bob armor.{slot} with {tier}_{piece}")
        room.wait(3)
        for item in ("iron_sword", "diamond_axe"):
            arm(room, alice, item)
            case("armour", worn=tier, item=item)
    for slot in ("head", "chest", "legs", "feet"):
        room.server.send(f"item replace entity Bob armor.{slot} with air")
    arm(room, alice, "diamond_sword")
    for level in (1, 2):
        room.run(f"item replace entity Alice weapon.mainhand with diamond_sword[enchantments={{knockback:{level}}}]")
        case("knockback", level=level)
        case("knockback and sprint", sprinting, stop, level=level)
    arm(room, alice, "diamond_sword")
    room.run("effect give Alice minecraft:strength infinite 0 true")
    case("strength")
    case("strength falling", jump, land)
    room.run("effect clear Alice")
    # The quiet time after a blow: Dan and Alice hit Bob in turn.
    room.put(dan, 1.5, FLOOR, 1.0, 20)
    for first, second in (("iron_sword", "iron_sword"), ("iron_sword", "netherite_axe"), ("netherite_axe", "iron_sword")):
        arm(room, dan, first)
        arm(room, alice, second)
        for after in range(1, 23):
            heal(room, bob)
            room.wait(45)
            room.note(part="again", first=first, second=second, after=after)
            dan.hit(bob)
            room.wait(after)
            alice.hit(bob)
            room.wait(4)
    # Three in one quiet time.
    for name in ("Carol",):
        room.put(carol, -0.5, FLOOR, 1.0, -20)
        arm(room, carol, "diamond_sword")
        arm(room, dan, "wooden_sword")
        arm(room, alice, "iron_sword")
        heal(room, bob)
        room.wait(45)
        room.note(part="three")
        dan.hit(bob)
        room.wait(2)
        alice.hit(bob)
        room.wait(2)
        carol.hit(bob)
        room.wait(8)
        dan.hit(bob)
        room.wait(10)


def sweep(room):
    """Who beside the target a sweep takes, and when there is one."""
    alice, bob, carol, dan = four(room)
    room.server.send("attribute Carol minecraft:max_health base set 200")
    eve, = room.join("Eve")
    room.put(eve, 0.5, FLOOR, 14.5, 180)
    arm(room, alice, "diamond_sword")

    def case(name, x, z, before=None, dy=0.0, at=(0.5, 2.5), **more):
        room.put(bob, at[0], FLOOR, at[1], 180)
        room.put(dan, x, FLOOR + dy, z, 180)
        heal(room, bob, dan, carol)
        room.wait(45)
        room.note(part="sweep", name=name, x=x, z=z, dy=dy, bob=at, **more)
        if before:
            before()
        alice.hit(bob)
        room.wait(14)

    for x in (1.2, 1.9, 2.05, 2.09, 2.11, 2.2, 2.5):
        case("aside", x, 2.5)
    for z in (2.6, 3.0, 3.3, 3.4, 3.5, 3.55, 3.7, 4.0, 4.2):
        case("behind", 0.5, z)
    for z in (3.2, 3.4, 3.48, 3.52, 3.6, 3.8, 4.0):
        case("far", 0.5, z, at=(0.5, 3.0))
    for dy in (0.3, 1.0, 1.9, 2.0, 2.04, 2.06, 2.2):
        case("above", 1.2, 2.5, dy=dy)
    walk = lambda step: lambda: [(alice.go(dx=step if n % 2 else -step), room.wait()) for n in range(4)]
    for step in (0.05, 0.1, 0.2, 0.24, 0.25, 0.26, 0.3, 0.4):
        case("walking", 1.2, 2.5, walk(step))
    for step in (0.0647, 0.2, 0.2158, 0.24, 0.245, 0.25, 0.255, 0.26, 0.28, 0.3, 0.34, 0.36):
        room.put(alice, 0.5 - 6 * step, FLOOR, 0.5)
        case("walking on", 1.2, 2.5, lambda: [(alice.go(dx=step), room.wait()) for _ in range(6)], step=step)
        room.put(alice, 0.5, FLOOR, 0.5)
        case("and stopped", 1.2, 2.5, lambda: ([(alice.go(dx=step / 6), room.wait()) for _ in range(6)], room.wait(2)), step=step)
        room.put(alice, 0.5, FLOOR, 0.5)
    case("in the air", 1.2, 2.5, lambda: (alice.go(dy=0.3, ground=False), room.wait()))
    alice.go(dy=-0.3)
    case("sprinting", 1.2, 2.5, lambda: (alice.order(START_SPRINTING), room.wait()))
    alice.order(STOP_SPRINTING)
    for after in (8, 10, 11, 12, 13):
        case("weak", 1.2, 2.5, lambda: (alice.hit(eve.entity, name="far"), alice.hit(bob, name="spend"), room.wait(after)))
    for item in ("iron_axe", "stick", "", "trident", "iron_spear", "mace", "wooden_sword"):
        arm(room, alice, item)
        case("item " + item, 1.2, 2.5)
    arm(room, alice, "diamond_sword")
    room.run("scoreboard players set x t 0", "team add red", "team join red Alice", "team join red Dan")
    case("same team", 1.2, 2.5)
    room.run("team modify red friendlyFire false")
    case("same team, no friendly fire", 1.2, 2.5)
    room.note(part="sweep", name="friend")
    alice.hit(dan)
    room.wait(20)
    room.run("team remove red")
    room.run("gamemode creative Dan")
    case("creative beside", 1.2, 2.5)
    room.run("gamemode survival Dan")


def reach(room):
    """What the server lets nobody do: blows from too far, through walls, too many, by and against whoever must not."""
    alice, bob, carol, dan = four(room)
    arm(room, alice, "diamond_sword")

    def lands(name, before=None, target=bob, rest=25, hits=1, **more):
        heal(room, bob, dan)
        room.wait(rest)
        room.note(part="reach", name=name, **more)
        if before:
            before()
        for _ in range(hits):
            alice.hit(target)
        since = room.tick
        room.wait(4)
        hurt = any(tick >= since and number == 0x19 for tick, number, _ in bob.heard[-60:])
        room.note(part="answer", hurt=hurt)
        return hurt

    def edge(name, low, high, place, steps=9, **more):
        """Halves the way between a place that is near enough and one that is too far."""
        for _ in range(steps):
            middle = (low + high) / 2
            place(middle)
            room.wait(4)
            if lands(name, at=middle, **more):
                low = middle
            else:
                high = middle
        room.note(part="edge", name=name, low=low, high=high, **more)
        print(f"lanpvp: {name} ends between {low} and {high}", flush=True)

    edge("straight", 3.0, 9.0, lambda far: room.put(alice, 0.5, FLOOR, 2.5 - far))
    room.run("gamemode creative Alice")
    edge("creative", 3.0, 12.0, lambda far: room.put(alice, 0.5, FLOOR, 2.5 - far))
    room.run("gamemode survival Alice")
    edge("corner", 2.0, 8.0, lambda far: room.put(alice, 0.5 - far, FLOOR, 2.5 - far, -45))
    edge("above", 3.0, 12.0, lambda far: room.put(alice, 0.5, FLOOR + far, 2.5))
    for item in ("iron_spear", "trident"):
        arm(room, alice, item)
        room.wait(5)
        edge("straight " + item, 3.0, 12.0, lambda far: room.put(alice, 0.5, FLOOR, 2.5 - far))
    arm(room, alice, "diamond_sword")
    room.put(alice, 0.5, FLOOR, 0.5)
    room.run("fill -3 -60 1 3 -57 1 stone")
    lands("through a wall")
    room.run("fill -3 -60 1 3 -57 1 air")
    room.put(alice, 0.5, FLOOR, 0.5, 180)
    lands("looking away")
    room.put(alice, 0.5, FLOOR, 0.5)
    lands("three at once", hits=3)
    for spacing in (1, 2, 5, 10):
        heal(room, bob)
        room.wait(25)
        room.note(part="rate", spacing=spacing)
        for _ in range(8):
            alice.hit(bob)
            room.wait(spacing)
        room.wait(20)
    lands("two targets at once", lambda: alice.hit(dan))
    # Who may hit, and who can be hit.
    for mode in ("creative", "adventure", "spectator"):
        room.run(f"gamemode {mode} Alice")
        lands(f"{mode} hits")
        room.run("gamemode survival Alice")
        room.put(alice, 0.5, FLOOR, 0.5)
        room.run(f"gamemode {mode} Bob")
        lands(f"{mode} is hit")
        room.run("gamemode survival Bob")
    for difficulty in ("peaceful", "easy", "hard", "normal"):
        room.run(f"difficulty {difficulty}")
        lands(f"difficulty {difficulty}")
    room.run("gamerule pvp false")
    lands("rule pvp off")
    room.run("gamerule pvp true")
    lands("a mob is not there", target=99999)
    lands("sneaking flag in the packet")
    # Shield.
    room.run("item replace entity Bob weapon.offhand with shield")
    for ticks in (1, 3, 4, 5, 6, 10):
        lands("shield", lambda: (bob.use(1), room.wait(ticks)), ticks=ticks)
        bob.dig(RELEASE)
    for yaw in (180, 225, 260, 269, 271, 280, 0):
        room.put(bob, 0.5, FLOOR, 2.5, yaw)
        lands("shield yaw", lambda: (bob.use(1), room.wait(10)), yaw=yaw)
        bob.dig(RELEASE)
    room.put(bob, 0.5, FLOOR, 2.5, 180)
    for weapon in ("wooden_sword", "netherite_axe"):
        arm(room, alice, weapon)
        lands("shield against", lambda: (bob.use(1), room.wait(10)), weapon=weapon)
        bob.dig(RELEASE)
        room.wait(110)
    arm(room, alice, "iron_axe")
    lands("axe on shield", lambda: (bob.use(1), room.wait(10)))
    room.wait(10)
    lands("axe on shield again", lambda: (bob.use(1), room.wait(10)))
    bob.dig(RELEASE)
    arm(room, alice, "diamond_sword")
    room.run("item replace entity Bob weapon.offhand with air")
    # New in the world and back from death: how long nothing hurts.
    for told in (True, False):
        for life in ("join", "respawn"):
            bob.loaded = told
            if life == "join":
                bob.leave()
                room.wait(10)
                bob, = room.join("Bob", loaded=told)
            else:
                room.run("kill Bob", wait=30)
                room.note(part="life", how="respawn", told=told)
                bob.act("respawn", (0x0B, lan.varint(0)))
                if told:
                    bob.act("loaded", (0x2B, b""))
            room.note(part="life", how=life, told=told)
            room.put(bob, 0.5, FLOOR, 2.5, 180)
            for _ in range(90):
                room.wait()
                alice.hit(bob)
            room.wait(20)
    # Blows from and against the dead.
    room.run("kill Alice", wait=5)
    lands("the dead hit")
    alice.respawn()
    room.wait(10)
    room.put(alice, 0.5, FLOOR, 0.5)
    arm(room, alice, "diamond_sword")
    room.run("kill Bob", wait=3)
    lands("the dead are hit")
    bob.respawn()
    room.wait(20)
    # Oneself, last: it may end the connection.
    lands("oneself", target=alice)
    room.wait(20)


def death(room):
    """Who is named when somebody dies, who hears it, and what the killer gets."""
    alice, bob, carol, dan = four(room, life=20)
    for item, name in (("", "plain"), ("iron_sword", "sword"), ('iron_sword[custom_name="Sting"]', "named sword")):
        arm(room, alice, item)
        room.put(bob, 0.5, FLOOR, 2.5, 180)
        room.run("xp set Bob 5 levels", "item replace entity Bob hotbar.0 with stone 3", "attribute Bob minecraft:max_health base set 1")
        room.wait(30)
        room.note(part="death", name=name)
        alice.hit(bob)
        room.wait(30)
        room.run("attribute Bob minecraft:max_health base set 20")
        bob.respawn()
        room.wait(5)
    # Another end after a blow.
    for wait in (5, 90, 99, 101, 110, 290, 310):
        room.run("clear Bob")
        room.put(bob, 0.5, FLOOR, 2.5, 180)
        heal(room, bob)
        room.wait(70)
        room.note(part="after a blow", wait=wait)
        alice.hit(bob)
        room.wait(wait)
        room.run("damage Bob 100 minecraft:fall", wait=10)
        bob.respawn()
        room.wait(5)
    for how in ("damage Bob 100 minecraft:drown", "damage Bob 100 minecraft:lava", "damage Bob 100 minecraft:out_of_world", "kill Bob"):
        room.put(bob, 0.5, FLOOR, 2.5, 180)
        room.wait(70)
        room.note(part="after a blow", how=how)
        alice.hit(bob)
        room.wait(20)
        room.run(how, wait=10)
        bob.respawn()
        room.wait(5)
    room.put(bob, 0.5, FLOOR, 2.5, 180)
    room.wait(70)
    room.note(part="the killer has left")
    dan.leave()
    room.wait(5)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--parts", nargs="+", required=True)
    parser.add_argument("--rate", type=int, default=40, help="ticks a second")
    args = parser.parse_args()
    parts = {"charge": charge, "blows": blows, "sweep": sweep, "reach": reach, "death": death}
    parts.update(module("lanpvp_others", "server-probe", "lanpvp_others.py").parts(sys.modules[__name__]))
    os.makedirs(args.out, exist_ok=True)
    server_jar, _ = oracle.fetch_jars(VERSION, args.work)
    failed = []
    for name in args.parts:
        if not play(name, parts[name], server_jar, args):
            failed.append(name)
    return f"failed: {failed}" if failed else 0


def start(root, server_jar, **settings):
    shutil.rmtree(root, ignore_errors=True)
    pack = os.path.join(root, "world", "datapacks", "ticks")
    os.makedirs(os.path.join(pack, "data", "minecraft", "tags", "function"))
    os.makedirs(os.path.join(pack, "data", "probe", "function"))
    files = {
        ("eula.txt",): "eula=true\n",
        ("world", "datapacks", "ticks", "data", "minecraft", "tags", "function", "tick.json"): '{"values": ["probe:tick"]}',
        ("world", "datapacks", "ticks", "data", "probe", "function", "tick.mcfunction"): "scoreboard players add #t t 1\n"
        'title @a actionbar {"score":{"name":"#t","objective":"t"}}\n',
    }
    with oracle.zipfile.ZipFile(server_jar) as jar:
        version = json.loads(jar.read("version.json"))["pack_version"]
    formats = [version["data_major"], version.get("data_minor", 0)]
    meta = {"pack": {"description": "ticks", "pack_format": formats[0], "min_format": formats, "max_format": formats}}
    files[("world", "datapacks", "ticks", "pack.mcmeta")] = json.dumps(meta)
    props = {
        "level-type": "minecraft:flat", "generate-structures": "false", "online-mode": "false", "spawn-protection": "0",
        "view-distance": "8", "simulation-distance": "8", "server-port": str(PORT), "difficulty": "normal",
        "gamemode": "survival", "enable-rcon": "false", "max-players": "20", "allow-flight": "true", "spawn-monsters": "false", **settings,
    }
    files[("server.properties",)] = "".join(f"{key}={value}\n" for key, value in props.items())
    for path, text in files.items():
        with open(os.path.join(root, *path), "w") as file:
            file.write(text)
    return oracle.Server(server_jar, root)


def play(name, part, server_jar, args):
    root = os.path.join(os.path.abspath(args.work), "run-" + name)
    server = start(root, os.path.abspath(server_jar), **getattr(part, "settings", {}))
    room = Room(server)
    good = True
    try:
        server.wait_for("Done (", 300)
        for command in (
            "scoreboard objectives add t dummy", f"tick rate {args.rate}", "time set noon", "gamerule advance_time false",
            "gamerule advance_weather false", "gamerule spawn_mobs false", "gamerule natural_health_regeneration false",
            "gamerule send_command_feedback false", "gamerule keep_inventory false", "setworldspawn 0 -60 0",
        ):
            server.send(command)
        part(room)
    except (Exception, SystemExit) as error:
        good = False
        room.acts.append([room.tick, "", "failed", repr(error)])
        print(f"lanpvp: {name} failed: {error!r}", flush=True)
    finally:
        for bot in room.bots.values():
            bot.stop = True
        server.stop()
    players = {bot.name: [bot.entity, bot.id] for bot in room.bots.values()}
    with open(os.path.join(args.out, name + ".json"), "w") as out:
        json.dump({"version": VERSION, "players": players, "acts": room.acts, "heard": room.heard}, out)
    shutil.copy(os.path.join(root, "server.log"), os.path.join(args.out, name + ".log"))
    print(f"lanpvp: {name} took {room.tick} ticks", flush=True)
    return good


if __name__ == "__main__":
    sys.exit(main())
