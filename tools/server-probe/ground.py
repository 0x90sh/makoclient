#!/usr/bin/env python3
"""Asks the real 1.21.11 server, as a black box, how dropped items behave.

It starts the server from Mojang's public manifest (the download code of tools/worldgen-oracle), joins
it with a bare client that only writes down packets, builds small scenes in a flat world and summons
items into them. A data pack of ours copies the data of every item into a storage once a tick and
sends the number of the tick as an action bar text, so every packet can be put between two ticks.

Written to OUT, per phase:
  <phase>.items.json.gz    [tick, [item data, ...]] as /data get shows it, all numbers complete
  <phase>.blocks.json.gz   the blocks that are not those of the empty flat world, [x, y, z, state]
  <phase>.packets.json.gz  [tick, packet id, body in hex] of the packets about entities and sounds
  <phase>.scene.json       what was summoned when

Usage: ground.py --work DIR --out DIR [--phases move buried ...]
The packet numbers come from crates/mako-protocol (Minecraft Wiki, Java Edition protocol).
"""

import argparse
import gzip
import json
import os
import random
import re
import shutil
import socket
import struct
import sys
import threading
import time
import zipfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "worldgen-oracle"))
import oracle  # noqa: E402

PORT = 25599
GROUND = -60
# Entity packets, sounds, explosions, particles.
KEPT = {0x00, 0x01, 0x22, 0x23, 0x24, 0x2D, 0x2E, 0x33, 0x34, 0x36, 0x4B, 0x61, 0x63, 0x72, 0x73, 0x7A, 0x7B}


# ---------------------------------------------------------------- the client


def varint(value):
    value &= 0xFFFFFFFF
    out = bytearray()
    while True:
        if value < 0x80:
            out.append(value)
            return bytes(out)
        out.append(value & 0x7F | 0x80)
        value >>= 7


def text(value):
    raw = value.encode()
    return varint(len(raw)) + raw


class Listener:
    """Joins as a player and keeps what the server sends."""

    def __init__(self):
        self.socket = socket.create_connection(("127.0.0.1", PORT))
        self.stream = self.socket.makefile("rb")
        self.tick = -1
        self.packets = []
        self.keep = False
        self.lock = threading.Lock()
        self.joined = threading.Event()
        self.send(0x00, varint(774) + text("localhost") + struct.pack(">H", PORT) + varint(2))
        self.send(0x00, text("Listener") + bytes(range(16)))
        threading.Thread(target=self.run, daemon=True).start()

    def send(self, packet, body=b""):
        body = varint(packet) + body
        self.socket.sendall(varint(len(body)) + body)

    def read_varint(self):
        value = shift = 0
        while True:
            byte = self.stream.read(1)
            if not byte:
                raise EOFError
            value |= (byte[0] & 0x7F) << shift
            if byte[0] < 0x80:
                return value
            shift += 7

    def run(self):
        phase = "login"
        try:
            while True:
                body = self.stream.read(self.read_varint())
                packet, at = body[0], 1
                if packet >= 0x80:
                    packet, at = packet & 0x7F | body[1] << 7, 2
                body = body[at:]
                if phase == "login":
                    if packet == 0x02:
                        self.send(0x03)
                        phase = "configuration"
                        self.send(0x00, text("en_us") + bytes([12, 0, 1, 127, 1, 0, 1, 0]))
                elif phase == "configuration":
                    if packet == 0x0E:
                        self.send(0x07, varint(0))
                    elif packet == 0x04:
                        self.send(0x04, body)
                    elif packet == 0x03:
                        self.send(0x03)
                        phase = "play"
                    elif packet == 0x02:
                        print("thrown out while joining", body, flush=True)
                else:
                    self.play(packet, body)
        except (EOFError, OSError):
            pass

    def play(self, packet, body):
        if packet == 0x2B:
            self.send(0x1B, body)
        elif packet == 0x3B:
            self.send(0x2C, body)
        elif packet == 0x0B:
            self.send(0x0A, struct.pack(">f", 64.0))
        elif packet == 0x46:
            end = next(n for n, byte in enumerate(body) if byte < 0x80) + 1
            self.send(0x00, body[:end])
            self.send(0x2B)
            self.joined.set()
        elif packet == 0x55:
            number = re.findall(rb"\d+", body)
            if number:
                self.tick = int(number[-1])
        elif packet == 0x20:
            print("thrown out", body, flush=True)
        if self.keep and packet in KEPT:
            with self.lock:
                self.packets.append([self.tick, packet, body.hex()])

    def take(self):
        with self.lock:
            packets, self.packets = self.packets, []
        return packets


# ---------------------------------------------------------------- the scenes


class Phase:
    """Blocks that are there from the start and commands that come at a tick."""

    def __init__(self, name, ticks, settle=400):
        self.name, self.ticks, self.settle = name, ticks, settle
        self.blocks, self.at, self.notes = [], {}, []
        self.count = 0
        self.listener = (0.5, -30.0, 0.5)

    def fill(self, a, b, state):
        self.blocks.append("fill %d %d %d %d %d %d %s" % (*a, *b, state))

    def block(self, x, y, z, state):
        self.fill((x, y, z), (x, y, z), state)

    def run(self, command, tick=0):
        self.at.setdefault(tick, []).append(command)

    def item(self, label, place, motion=(0, 0, 0), item="cobblestone", count=1, tick=0, extra="", components=""):
        tag = f"i{self.count}"
        self.count += 1
        place = [float(v) for v in place]
        motion = [float(v) for v in motion]
        delay = "" if "PickupDelay" in extra else ",PickupDelay:30000s"
        data = (
            f'Tags:["{tag}"],Item:{{id:"minecraft:{item}",count:{count}{components}}},'
            f"Motion:[{motion[0]!r}d,{motion[1]!r}d,{motion[2]!r}d]{delay}{extra}"
        )
        self.run(f"summon minecraft:item {place[0]!r} {place[1]!r} {place[2]!r} {{{data}}}", tick)
        self.notes.append({"tag": tag, "label": label, "tick": tick, "place": place, "motion": motion,
                           "item": item, "count": count, "extra": extra + components})


def numbered(n):
    """Makes items of one kind different, so that they don't merge."""
    return f",components:{{custom_data:{{n:{n}}}}}"


TOPS = """stone glass oak_leaves[persistent=true] oak_slab[type=bottom] oak_slab[type=top] oak_slab[type=double]
oak_stairs[facing=east] oak_stairs[facing=north,half=top] farmland dirt_path white_carpet moss_carpet
oak_trapdoor[half=bottom] oak_trapdoor[half=top] oak_trapdoor[open=true,facing=west] chest ender_chest snow[layers=1]
snow[layers=2] snow[layers=5] snow[layers=8] soul_sand mud honey_block slime_block ice blue_ice
oak_fence[east=true] oak_fence_gate cobblestone_wall glass_pane[east=true] iron_bars enchanting_table cauldron
composter lectern scaffolding[distance=0] cobweb powder_snow sweet_berry_bush[age=3] short_grass torch rail end_rod
iron_chain lantern flower_pot bell daylight_detector stone_pressure_plate oak_sign azalea big_dripleaf
pointed_dripstone brewing_stand anvil dragon_egg conduit[waterlogged=false] sea_pickle[waterlogged=false] turtle_egg
cake end_portal_frame sculk_sensor stonecutter grindstone[face=floor] repeater redstone_wire oak_door[half=lower]
ladder[facing=north] bamboo cocoa[age=2] candle[candles=4] decorated_pot piston[extended=true,facing=up]
sniffer_egg amethyst_cluster creaking_heart heavy_core light_gray_bed[part=foot]""".split()


def move():
    p = Phase("move", 160)
    for n, state in enumerate(TOPS):
        x, z = -40 + 3 * (n % 14), -40 + 3 * (n // 14)
        p.block(x, GROUND, z, state)
        p.item(f"top {state}", (x + 0.45, GROUND + 2.5, z + 0.55))
    lanes = "stone ice packed_ice blue_ice slime_block honey_block soul_sand mud soul_soil".split()
    for n, state in enumerate(lanes):
        x = -40 + 4 * n
        p.fill((x, GROUND - 1, -18), (x, GROUND - 1, -4), state)
        p.item(f"slide {state}", (x + 0.5, GROUND + 0.5, -17.5), (0.01, 0.0, 0.3))
        p.item(f"slow slide {state}", (x + 0.5, GROUND, -8.5), (0.0, 0.0, 0.05), item="dirt")
    # Into walls, a corner, a ceiling, very fast.
    p.fill((4, GROUND, -40), (4, GROUND + 3, -34), "stone")
    p.fill((-2, GROUND, -34), (4, GROUND + 3, -34), "stone")
    p.fill((-2, GROUND + 3, -40), (4, GROUND + 3, -34), "glass")
    for n, motion in enumerate([(0.3, 0.2, 0.0), (0.0, 0.2, 0.3), (0.3, 0.2, 0.25), (0.1, 0.8, 0.05),
                                (3.0, 0.0, 0.0), (2.5, 3.0, 2.0), (0.25, 0.1, 0.3)]):
        p.item(f"wall {n}", (1.5, GROUND + 1, -37.5), motion, components=numbered(n))
    # Still water, four deep.
    p.fill((10, GROUND, -40), (16, GROUND + 4, -34), "glass")
    p.fill((11, GROUND, -39), (15, GROUND + 3, -35), "water")
    p.fill((11, GROUND + 4, -39), (15, GROUND + 4, -35), "air")
    p.item("pool deep", (13.5, GROUND + 6, -36.5))
    p.item("pool side", (12.0, GROUND + 5, -38.2), (0.1, 0.0, 0.05), item="dirt")
    p.item("pool floor", (14.5, GROUND, -35.5), item="stone")
    # A stream on the floor and a fall into a channel.
    p.fill((20, GROUND, -40), (22, GROUND, -28), "glass")
    p.fill((21, GROUND, -39), (21, GROUND, -29), "air")
    p.block(21, GROUND, -39, "water")
    p.item("stream", (21.5, GROUND + 2, -38.5))
    p.item("stream across", (21.4, GROUND + 1, -35.5), (0.05, 0, -0.1), item="dirt")
    p.fill((26, GROUND, -40), (28, GROUND + 4, -28), "glass")
    p.fill((27, GROUND, -39), (27, GROUND + 4, -29), "air")
    p.fill((27, GROUND, -39), (27, GROUND + 3, -38), "glass")
    p.block(27, GROUND + 4, -39, "water")
    p.item("fall", (27.5, GROUND + 6, -36.5))
    p.item("fall late", (27.5, GROUND + 5, -38.5), item="dirt", tick=5)
    # A wide puddle: the flow turns corners.
    p.fill((32, GROUND, -40), (42, GROUND, -30), "glass")
    p.fill((33, GROUND, -39), (41, GROUND, -31), "air")
    p.block(35, GROUND, -36, "water")
    p.item("puddle", (35.7, GROUND + 1, -35.4))
    p.item("puddle 2", (34.6, GROUND + 1, -36.8), (-0.05, 0, -0.03), item="dirt")
    for x, floor in ((10, "soul_sand"), (17, "magma_block")):
        p.fill((x, GROUND, -26), (x + 4, GROUND + 5, -22), "glass")
        p.fill((x + 1, GROUND, -25), (x + 3, GROUND + 5, -23), "water")
        p.block(x + 2, GROUND - 1, -24, floor)
        p.item(f"column {floor}", (x + 2.5, GROUND + 3, -23.5))
        p.item(f"beside column {floor}", (x + 1.5, GROUND + 4, -24.5), item="dirt")
    p.block(50, GROUND, -40, "oak_slab[type=bottom,waterlogged=true]")
    p.item("wet slab", (50.5, GROUND + 2, -39.5))
    p.block(56, GROUND, -40, "oak_stairs[waterlogged=true]")
    p.item("wet stairs", (56.5, GROUND + 2, -39.5), item="dirt")
    p.fill((62, GROUND, -40), (64, GROUND, -38), "glass")
    p.block(63, GROUND, -39, "water")
    p.block(63, GROUND + 1, -39, "lily_pad")
    p.item("lily pad", (63.5, GROUND + 3, -38.5))
    # Lava, for what does not burn and for what has the health to swim in it.
    p.fill((48, GROUND - 1, -27), (56, GROUND + 3, -19), "obsidian")
    p.fill((49, GROUND, -26), (55, GROUND + 2, -20), "lava")
    p.fill((49, GROUND + 3, -26), (55, GROUND + 3, -20), "air")
    p.item("lava netherite", (52.5, GROUND + 5, -23.5), item="netherite_ingot")
    p.item("lava netherite side", (50.5, GROUND + 4, -24.5), (0.1, 0, 0.1), item="netherite_sword")
    p.item("lava healthy", (54.0, GROUND + 5, -21.5), extra=",Health:30000s")
    p.item("lava netherite floor", (53.5, GROUND, -21.5), item="ancient_debris")
    # A floor that goes away, and blocks that come.
    p.block(-30, GROUND + 1, 4, "stone")
    p.item("floor gone", (-29.5, GROUND + 2, 4.5))
    p.run(f"setblock -30 {GROUND + 1} 4 air", 40)
    for n, state in enumerate(["stone", "oak_slab[type=bottom]", "glass", "water", "sand", "chest"]):
        p.item(f"covered by {state}", (-24.5 + 8 * n, GROUND, 4.3))
        p.run(f"setblock {-25 + 8 * n} {GROUND} 4 {state}", 41)
    # Resting items with ids next to each other, and a push by hand.
    for n in range(6):
        p.item(f"rest {n}", (-29.5 + 3 * n, GROUND, 14.5))
    p.run(f"data modify entity @e[type=item,tag=i{p.count - 1},limit=1] Motion set value [0.1d,0.2d,0.0d]", 50)
    p.item("no gravity", (0.5, GROUND + 4, 14.5), (0.05, 0.02, 0.0), extra=",NoGravity:1b")
    return p


def buried():
    p = Phase("buried", 60, settle=20)
    rng = random.Random(7)
    # A block with air on all sides.
    for n in range(140):
        x, y, z = -40 + 4 * (n % 20), GROUND + 3, -40 + 4 * (n // 20)
        p.block(x, y, z, "stone")
        spot = [round(rng.uniform(0.02, 0.98), 3) for _ in range(3)]
        p.item(f"cube {spot}", (x + spot[0], y + spot[1], z + spot[2]))
    # Only some sides open.
    for n in range(36):
        x, y, z = -40 + 5 * (n % 16), GROUND + 2, 5 * (n // 16)
        p.fill((x - 1, y - 1, z - 1), (x + 1, y + 1, z + 1), "stone")
        sides = [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0), (0, -1, 0)]
        rng.shuffle(sides)
        sides = sides[: n % 4]
        for dx, dy, dz in sides:
            p.block(x + dx, y + dy, z + dz, "air")
        spot = [round(rng.uniform(0.02, 0.98), 3) for _ in range(3)]
        p.item(f"sides {sides} {spot}", (x + spot[0], y + spot[1], z + spot[2]))
    # In other blocks.
    states = """glass oak_leaves[persistent=true] oak_slab[type=bottom] oak_slab[type=top] oak_stairs chest farmland
    soul_sand ice slime_block honey_block oak_fence cobblestone_wall snow[layers=5] snow[layers=8] cauldron composter
    piston tinted_glass barrier mud""".split()
    for n, state in enumerate(states):
        x, y, z = -40 + 4 * (n % 20), GROUND + 3, 20 + 4 * (n // 20)
        p.block(x, y, z, state)
        p.item(f"in {state}", (x + 0.3, y + 0.25, z + 0.4))
    # One side closed by something else than stone: which neighbour counts as open?
    states = "glass oak_slab[type=bottom] oak_leaves[persistent=true] chest soul_sand farmland water dirt_path".split()
    for n, state in enumerate(states):
        x, y, z = -40 + 5 * n, GROUND + 2, 32
        p.fill((x - 1, y - 1, z - 1), (x + 1, y + 1, z + 1), "stone")
        p.block(x + 1, y, z, state)
        p.item(f"open to {state}", (x + 0.8, y + 0.4, z + 0.5))
    return p


def merge():
    p = Phase("merge", 220, settle=20)
    spots = iter((-60 + 5 * (n % 24), -60 + 5 * (n // 24)) for n in range(24 * 24))

    def pair(label, d, a=None, b=None, later=0, y=0.0):
        x, z = next(spots)
        a, b = a or {}, b or {}
        p.item(label + " a", (x + 0.5, GROUND + y, z + 0.5), **a)
        p.item(label + " b", (x + 0.5 + d[0], GROUND + y + d[1], z + 0.5 + d[2]), tick=later, **b)

    for n in range(2, 31):
        pair("x", (n * 0.05, 0, 0))
    for n in (9, 10, 11, 13, 14, 15, 16, 17, 20):
        pair("z", (0, 0, n * 0.05))
        pair("xz", (n * 0.05, 0, n * 0.05))
    for d in (0.7, 0.72, 0.74, 0.745, 0.7499, 0.75, 0.7501, 0.755):
        pair("edge", (d, 0, 0))
    floats = {"extra": ",NoGravity:1b"}
    for n in range(0, 16):
        pair("y", (0.3, n * 0.05, 0), floats, floats, y=3)
    for d in (0.24, 0.2499, 0.25, 0.2501, 0.26):
        pair("y edge", (0.0, d, 0), floats, floats, y=3)
    for later in range(1, 89, 2):
        pair("later", (0.3, 0, 0), later=later)
    for later in range(1, 9):
        pair("later float", (0.3, 0.1, 0), floats, floats, later=later, y=3)
    for a, b in ((1, 64), (1, 63), (63, 1), (40, 40), (32, 32), (33, 32), (10, 20), (20, 10), (64, 64), (5, 5)):
        pair("count", (0.3, 0, 0), {"count": a}, {"count": b})
        pair("count later", (0.3, 0, 0), {"count": a}, {"count": b}, later=7)
    for item, a, b in (("ender_pearl", 10, 10), ("ender_pearl", 8, 8), ("iron_sword", 1, 1)):
        pair(item, (0.3, 0, 0), {"item": item, "count": a}, {"item": item, "count": b})
    sides = {
        "age": (",Age:100s", ",Age:3000s"),
        "age infinite": (",Age:-32768s", ""),
        "age both infinite": (",Age:-32768s", ",Age:-32768s"),
        "delay": (",PickupDelay:5s", ",PickupDelay:200s"),
        "delay 0": (",PickupDelay:0s", ",PickupDelay:3s"),
        "delay never": (",PickupDelay:32767s", ",PickupDelay:10s"),
        "delay both never": (",PickupDelay:32767s", ",PickupDelay:32767s"),
        "owner": (",Owner:[I;1,2,3,4]", ",Owner:[I;5,6,7,8]"),
        "owner one": (",Owner:[I;1,2,3,4]", ""),
        "thrower": (",Thrower:[I;1,2,3,4]", ",Thrower:[I;5,6,7,8]"),
        "health": (",Health:5s", ",Health:2s"),
        "near the end": (",Age:5960s", ",Age:10s"),
    }
    for label, (a, b) in sides.items():
        for counts in ((1, 1), (2, 5), (5, 2)):
            first, second = {"extra": a, "count": counts[0]}, {"extra": b, "count": counts[1]}
            pair(f"{label} {counts}", (0.3, 0, 0), first, second)
            first, second = {"extra": b, "count": counts[0]}, {"extra": a, "count": counts[1]}
            pair(f"{label} swapped {counts}", (0.3, 0, 0), first, second)
    named = {"components": ',components:{custom_name:"x"}'}
    pair("one named", (0.3, 0, 0), named)
    pair("both named", (0.3, 0, 0), named, named)
    pair("other item", (0.3, 0, 0), {"item": "dirt"})
    for n in range(5):
        x, z = next(spots)
        for k in range(5):
            p.item(f"row {n}", (x + 0.5 + 0.4 * k, GROUND, z + 0.5), count=1 + (k * (n + 1)) % 5)
    for speed in (0.05, 0.1, 0.2, 0.3, 0.5):
        pair(f"slides {speed}", (-1.6, 0, 0.1), {}, {"motion": (speed, 0, 0)}, later=20)
        pair(f"falls by {speed}", (0.2, 2.0, 0.0), {}, {"motion": (speed / 10, 0, 0)}, later=20)
    return p


def harm():
    p = Phase("harm", 420, settle=60)
    spots = iter((-60 + 8 * (n % 15), -60 + 8 * (n // 15)) for n in range(15 * 15))

    for state, below in (("fire", "netherrack"), ("soul_fire", "soul_soil"), ("lava", "stone"), ("campfire", "stone"),
                         ("soul_campfire", "stone"), ("air", "magma_block"), ("cactus", "sand"),
                         ("lava_cauldron", "stone"), ("sweet_berry_bush[age=3]", "dirt"),
                         ("wither_rose", "netherrack"), ("powder_snow", "stone")):
        for item in ("cobblestone", "netherite_ingot", "nether_star"):
            for extra in ("", ",Health:30000s"):
                x, z = next(spots)
                p.fill((x - 1, GROUND, z - 1), (x + 1, GROUND + 1, z + 1), "obsidian")
                p.fill((x, GROUND, z), (x, GROUND + 1, z), "air")
                if state == "cactus":
                    p.fill((x - 1, GROUND, z - 1), (x + 1, GROUND + 1, z + 1), "air")
                p.block(x, GROUND - 1, z, below)
                p.block(x, GROUND, z, state)
                drop = 1.9 if state == "cactus" else 1.3
                p.item(f"{state} {item} {extra}", (x + 0.5, GROUND + drop, z + 0.5), item=item, extra=extra)
    # Falls beside a cactus, rests at one, flies into one.
    for d in (0.0, 0.05, 0.1, 0.5):
        cases = (("falls", (1 - 0.0625 + 0.125 + d, 2.5, 0.5), (0, 0, 0)),
                 ("rests", (0.0625 - 0.125 - d, 0, 0.5), (0, 0, 0)),
                 ("thrown", (-2.5, 1, 0.5), (0.2 + d, 0.1, 0)))
        for label, at, motion in cases:
            x, z = next(spots)
            p.block(x, GROUND - 1, z, "sand")
            p.fill((x, GROUND, z), (x, GROUND + 2, z), "cactus")
            p.item(f"cactus {label} {d}", (x + at[0], GROUND + at[1], z + at[2]), motion, extra=",Health:30000s")
    # Flies through fire, burns on, and falls into water.
    for wet in (False, True):
        for health in (5, 30000):
            x, z = next(spots)
            p.block(x, GROUND - 1, z, "netherrack")
            p.block(x, GROUND, z, "fire")
            if wet:
                p.fill((x + 1, GROUND, z - 1), (x + 3, GROUND, z + 1), "glass")
                p.block(x + 2, GROUND, z, "water")
            p.item(f"through fire wet={wet} {health}", (x - 0.8, GROUND + 0.9, z + 0.5), (0.25, 0.12, 0),
                   extra=f",Health:{health}s")
    for burning in (1, 19, 20, 21, 40, 200):
        for item in ("cobblestone", "netherite_ingot"):
            x, z = next(spots)
            p.item(f"burning {burning} {item}", (x + 0.5, GROUND, z + 0.5), item=item,
                   extra=f",Fire:{burning}s,Health:30000s")
    for health in (5, 30000):
        for item in ("cobblestone", "netherite_ingot"):
            x, z = next(spots)
            p.item(f"lightning {item} {health}", (x + 0.5, GROUND, z + 0.5), item=item, extra=f",Health:{health}s")
            p.run(f"summon lightning_bolt {x + 0.5} {GROUND} {z + 0.5}", 30)
        x, z = next(spots)
        p.item(f"anvil {health}", (x + 0.5, GROUND, z + 0.5), extra=f",Health:{health}s")
        p.run(f"summon falling_block {x + 0.5} {GROUND + 8} {z + 0.5} "
              '{BlockState:{Name:"minecraft:anvil"},HurtEntities:1b,FallHurtAmount:2f,FallHurtMax:40,Time:1}', 30)
    for amount in (0.5, 1, 2.5, 4, 4.9, 5):
        x, z = next(spots)
        p.item(f"damage {amount}", (x + 0.5, GROUND, z + 0.5))
        for tick in (40, 42):
            p.run(f"damage @e[type=item,tag=i{p.count - 1},limit=1] {amount} minecraft:generic", tick)
    return p


def blast():
    p = Phase("blast", 60, settle=20)
    for x in (-70, 0):
        for z in (-70, 0):
            p.fill((x, GROUND - 1, z), (x + 70, GROUND - 1, z + 70), "obsidian")
    sources = [
        ("tnt", "summon tnt {x} {y} {z} {{fuse:10}}"),
        ("tnt 1", "summon tnt {x} {y} {z} {{fuse:10,explosion_power:1.0f}}"),
        ("tnt 2", "summon tnt {x} {y} {z} {{fuse:10,explosion_power:2.0f}}"),
        ("tnt 6", "summon tnt {x} {y} {z} {{fuse:10,explosion_power:6.0f}}"),
        ("creeper", "summon creeper {x} {y} {z} {{Fuse:10s,ignited:1b}}"),
        ("charged creeper", "summon creeper {x} {y} {z} {{Fuse:10s,ignited:1b,powered:1b}}"),
    ]
    plots = [(-54, -54), (-18, -54), (18, -54), (54, -54), (-54, -18), (-18, -18), (18, -18)]
    healthy = ",Health:30000s"
    for (label, source), (x, z) in zip(sources, plots):
        # Healthy ones in one direction, ordinary ones in the other, high ones in a third.
        for n in range(1, 15):
            p.item(f"{label} far {n}", (x + 0.5 + n, GROUND, z + 0.5), extra=healthy, components=numbered(n))
            p.item(f"{label} near {n}", (x + 0.5 - n * 0.9, GROUND, z + 0.5), item="dirt", components=numbered(n))
            p.item(f"{label} high {n}", (x + 0.5, GROUND + 0.37 * n, z + 0.5 + 0.8 * n), item="stone",
                   extra=healthy + ",NoGravity:1b", components=numbered(n))
        for k, item in enumerate(("nether_star", "netherite_ingot", "diamond")):
            p.item(f"{label} {item}", (x + 0.5 - 0.5 * k, GROUND, z - 1.5), item=item)
            p.item(f"{label} healthy {item}", (x + 1 + 0.5 * k, GROUND, z - 2.5), item=item, extra=healthy)
        p.run(source.format(x=x + 0.5, y=GROUND, z=z + 0.5), 20)
    # Behind a wall, a slab, glass.
    x, z = plots[6]
    walls = ((1, 0, 2, "obsidian"), (-1, 0, 0, "oak_slab[type=bottom]"), (0, 1, 0, "glass"), (0, -1, 0, "obsidian"))
    for n, (dx, dz, high, state) in enumerate(walls):
        ox, oz = x + 3 * dx, z + 3 * dz
        p.fill((ox - abs(dz), GROUND, oz - abs(dx)), (ox + abs(dz), GROUND + high, oz + abs(dx)), state)
        for k in range(3):
            place = (x + 0.5 + dx * (4.2 + k), GROUND, z + 0.5 + dz * (4.2 + k))
            p.item(f"behind {state} {k}", place, extra=healthy, components=numbered(10 * n + k))
    p.run(f"summon tnt {x + 0.5} {GROUND} {z + 0.5} {{fuse:10}}", 20)
    return p


def life():
    p = Phase("life", 260, settle=20)
    for n, age in enumerate((5900, 5990, 5998, 5999, 6000, 6001, 32766, 32767, -32768, -32767, -10, -1)):
        p.item(f"age {age}", (-40.5 + 3 * n, GROUND, -40.5), extra=f",Age:{age}s")
    for n, delay in enumerate((0, 1, 10, 40, 32766, 32767, -1, -5)):
        p.item(f"delay {delay}", (-40.5 + 3 * n, GROUND, -36.5), extra=f",PickupDelay:{delay}s")
    for n, y in enumerate((-126, -127.5, -127.99, -128, -128.01, -129)):
        p.item(f"void {y}", (-40.5 + 3 * n, y, -30.5), extra=",NoGravity:1b")
    p.item("void falls", (-10.5, -110, -30.5))
    # How far from the player things still move: simulation distance 5, view distance 10.
    for n in range(0, 11):
        p.item(f"chunks {n}", (16 * n + 8.5, GROUND + 6, 8.5))
        p.item(f"chunks back {n}", (-16 * n + 8.5, GROUND + 6, 4.5))
    p.item("leaves", (16 * 5 + 14.5, GROUND + 1, 12.5), (0.6, 0.3, 0))
    p.item("leaves 2", (16 * 6 + 14.5, GROUND + 1, 12.5), (0.6, 0.3, 0))
    return p


def passing():
    """When an item on the move looks for others, and what one search takes."""
    p = Phase("passing", 80, settle=20)
    spots = iter((-60 + 10 * (n % 12), -60 + 4 * (n // 12)) for n in range(12 * 30))
    floats = ",NoGravity:1b"
    for speed in (0.07, 0.15, 0.2, 0.3, 0.45):
        for start in (0.05, 0.25, 0.45, 0.65, 0.85):
            for way in (1, -1):
                x, z = next(spots)
                p.item(f"flies {speed} {start} {way}", (x + start, GROUND + 3, z + 0.5), (way * speed, 0, 0), extra=floats)
                p.item("waits", (x + start + way * 12 * speed, GROUND + 3, z + 0.5), extra=floats, count=2)
    for height in (1, 2, 3, 4.5, 6):
        for d in (0.1, 0.6):
            x, z = next(spots)
            p.item(f"fall together {height}", (x + 0.2, GROUND + height, z + 0.5))
            p.item("b", (x + 0.2 + d, GROUND + height, z + 0.5))
    for speed in (0.1, 0.2, 0.3, 0.4):
        x, z = next(spots)
        p.item(f"thrown together {speed}", (x + 0.5, GROUND + 1.3, z + 0.5), (speed, 0.1, 0))
        p.item("b", (x + 0.3, GROUND + 1.3, z + 0.5), (speed, 0.1, 0))
    for big in (0, 1, 2):
        for count in (1, 3):
            x, z = next(spots)
            for k in range(3):
                place = (x + 0.5 + 0.7 * [0, -1, 1][k], GROUND, z + 0.5)
                p.item(f"both sides {big} {count}", place, count=10 if k == big else count)
    return p


def burning():
    """Sounds, smoke and water: near enough to the listener to hear."""
    p = Phase("burning", 200, settle=60)
    p.listener = (0.5, GROUND + 3.0, 0.5)
    spots = iter((-12 + 4 * (n % 7), -12 + 4 * (n // 7)) for n in range(49) if n != 24)
    for state, below in (("fire", "netherrack"), ("lava", "stone"), ("cactus", "sand"), ("soul_fire", "soul_soil")):
        for health in (5, 30000):
            x, z = next(spots)
            if state != "cactus":
                p.fill((x - 1, GROUND, z - 1), (x + 1, GROUND + 1, z + 1), "glass")
                p.fill((x, GROUND, z), (x, GROUND + 1, z), "air")
            p.block(x, GROUND - 1, z, below)
            p.block(x, GROUND, z, state)
            p.item(f"{state} {health}", (x + 0.5, GROUND + 1.3, z + 0.5), extra=f",Health:{health}s", tick=5)
    # More than one burning block at once.
    for state, below in (("fire", "netherrack"), ("lava", "stone"), ("soul_fire", "soul_soil"), ("cactus", "sand")):
        x, z = next(spots)
        p.fill((x - 1, GROUND - 1, z), (x, GROUND - 1, z), below)
        p.fill((x - 2, GROUND, z - 1), (x + 1, GROUND + 1, z + 1), "glass")
        p.fill((x - 1, GROUND, z), (x, GROUND + 1, z), "air")
        if state == "cactus":
            p.fill((x - 2, GROUND, z - 1), (x + 1, GROUND + 1, z + 1), "air")
            p.item("two cactus", (x + 0.5, GROUND, z + 0.5), extra=",Health:30000s")
            p.block(x, GROUND - 1, z, "stone")
            p.block(x - 1, GROUND, z, state)
            p.block(x + 1, GROUND - 1, z, below)
            p.block(x + 1, GROUND, z, state)
        else:
            p.fill((x - 1, GROUND, z), (x, GROUND, z), state)
            p.item(f"two {state}", (x + 0.02, GROUND + 0.6, z + 0.5), extra=",Health:30000s")
    # Burning things and water, in different ways; the lower half of each pair is dry.
    wet = ("water", "oak_slab[type=bottom,waterlogged=true]", "water_cauldron[level=3]", "powder_snow", "air")
    for state in wet:
        x, z = next(spots)
        p.fill((x - 1, GROUND, z - 1), (x + 1, GROUND, z + 1), "glass")
        p.block(x, GROUND, z, state)
        p.item(f"put out by {state}", (x + 0.5, GROUND + 1.5, z + 0.5), extra=",Fire:100s,Health:30000s")
    for roof in (False, True):
        x, z = next(spots)
        if roof:
            p.block(x, GROUND + 3, z, "stone")
        p.item(f"rain, roof {roof}", (x + 0.5, GROUND, z + 0.5), extra=",Fire:300s,Health:30000s")
    p.run("weather rain 1000", 60)
    for item in ("cobblestone", "nether_star", "netherite_ingot"):
        x, z = next(spots)
        p.item(f"blast {item}", (x + 0.5, GROUND, z + 0.5), item=item)
        p.run(f"summon tnt {x + 2.0} {GROUND} {z + 0.5} {{fuse:2,explosion_power:1.0f}}", 150)
    for age in (5950,):
        x, z = next(spots)
        p.item(f"age {age}", (x + 0.5, GROUND, z + 0.5), extra=f",Age:{age}s")
    return p


def far():
    """Where things live around a player, and what is said in a long time."""
    p = Phase("far", 1300, settle=20)
    for cx in range(0, 8):
        for cz in range(0, 8):
            p.item(f"chunk {cx} {cz}", (16 * cx + 8.5, GROUND + 6, 16 * cz + 8.5))
    for n in range(4):
        p.item(f"chunk {-4 - n}", (-16 * (4 + n) + 8.5, GROUND + 6, 8.5))
    p.fill((-20, GROUND, -20), (-16, GROUND + 3, -16), "glass")
    p.fill((-19, GROUND, -19), (-17, GROUND + 2, -17), "water")
    p.item("long swim", (-17.5, GROUND + 3, -17.5))
    p.fill((-30, GROUND, -20), (-26, GROUND, -16), "glass")
    p.fill((-29, GROUND, -19), (-27, GROUND, -17), "air")
    p.block(-29, GROUND, -19, "water")
    p.item("long stream", (-28.5, GROUND + 1, -18.5))
    p.item("long drift", (-40.5, GROUND + 20, -18.5), (0.01, 0, 0.0), extra=",NoGravity:1b")
    return p


PHASES = {"move": move, "buried": buried, "merge": merge, "harm": harm, "blast": blast, "life": life,
          "passing": passing, "burning": burning, "far": far}


# ---------------------------------------------------------------- the server


def write_pack(client_jar, world, phase):
    with zipfile.ZipFile(client_jar) as jar:
        version = json.loads(jar.read("version.json"))["pack_version"]
    major, minor = version["data_major"], version.get("data_minor", 0)
    pack = os.path.join(world, "datapacks", "probe")
    functions = {
        "tick": [
            "execute unless data storage probe:log {on:1b} run return 0",
            "scoreboard players add n probe 1",
            "execute store result storage probe:log n int 1 run scoreboard players get n probe",
            'title @a actionbar {"storage":"probe:log","nbt":"n"}',
            "data modify storage probe:log ticks append value {items:[]}",
            "data modify storage probe:log ticks[-1].n set from storage probe:log n",
            "execute as @e[type=item] run data modify storage probe:log ticks[-1].items append from entity @s",
            "function probe:now with storage probe:log",
        ],
        "now": ["$function probe:$(phase)_$(n)"],
        phase.name + "_build": phase.blocks or ["say no blocks"],
    }
    for tick in range(phase.ticks + 1):
        functions[f"{phase.name}_{tick}"] = phase.at.get(tick, ["scoreboard players get n probe"])
    folder = os.path.join(pack, "data", "probe", "function")
    os.makedirs(folder)
    for name, lines in functions.items():
        with open(os.path.join(folder, name + ".mcfunction"), "w") as f:
            f.write("\n".join(lines) + "\n")
    tags = os.path.join(pack, "data", "minecraft", "tags", "function")
    os.makedirs(tags)
    with open(os.path.join(tags, "tick.json"), "w") as f:
        json.dump({"values": ["probe:tick"]}, f)
    with open(os.path.join(pack, "pack.mcmeta"), "w") as f:
        json.dump({"pack": {"description": "probe", "pack_format": major, "min_format": [major, minor],
                            "max_format": [major, minor]}}, f)


def write_out(path, value):
    with gzip.open(path, "wt") as f:
        json.dump(value, f, separators=(",", ":"))


def changed_blocks(world):
    usual = {-64: "minecraft:bedrock", -63: "minecraft:dirt", -62: "minecraft:dirt",
             -61: "minecraft:grass_block[snowy=false]"}
    out = []
    for cx, cz, chunk in oracle.region_chunks(os.path.join(world, "region")):
        if max(abs(cx), abs(cz)) > 6:
            continue
        for section in chunk.get("sections", []):
            if not -4 <= section["Y"] <= 0:
                continue
            cells, palette = oracle.section_indices(section)
            for i, cell in enumerate(cells):
                y = section["Y"] * 16 + (i >> 8)
                if palette[cell] != usual.get(y, "minecraft:air"):
                    out.append([cx * 16 + (i & 15), y, cz * 16 + (i >> 4 & 15), palette[cell]])
    return out


def run(phase, args, server_jar, client_jar):
    root = os.path.join(args.work, "server-" + phase.name)
    shutil.rmtree(root, ignore_errors=True)
    world = os.path.join(root, "world")
    os.makedirs(world)
    write_pack(client_jar, world, phase)
    with open(os.path.join(root, "eula.txt"), "w") as f:
        f.write("eula=true\n")
    props = {
        "level-name": "world", "level-type": "minecraft\\:flat", "generate-structures": "false",
        "online-mode": "false", "spawn-protection": "0", "view-distance": "10", "simulation-distance": "5",
        "server-port": str(PORT), "gamemode": "spectator", "force-gamemode": "true",
        "network-compression-threshold": "-1", "difficulty": "easy", "max-tick-time": "-1",
        "entity-broadcast-range-percentage": "500", "pause-when-empty-seconds": "-1",
    }
    with open(os.path.join(root, "server.properties"), "w") as f:
        f.writelines(f"{k}={v}\n" for k, v in props.items())
    server = oracle.Server(os.path.abspath(server_jar), root)

    def out(ending):
        return os.path.join(args.out, phase.name + ending)

    try:
        server.wait_for("Done (", 600)
        # The names of 1.21.11 and the older ones: the server refuses what it does not know.
        for rule in ("spawn_mobs", "advance_time", "advance_weather", "fire_spread_radius_around_player",
                     "doMobSpawning", "doDaylightCycle", "doWeatherCycle", "doFireTick"):
            server.send(f"gamerule {rule} {0 if 'radius' in rule else 'false'}")
        server.send("gamerule max_command_sequence_length 1000000")
        server.send("scoreboard objectives add probe dummy")
        server.send("scoreboard players set n probe -1")
        listener = Listener()
        if not listener.joined.wait(60):
            raise SystemExit("the listener could not join")
        server.send("tp @a %s %s %s" % phase.listener)
        time.sleep(8)
        server.send(f"function probe:{phase.name}_build")
        time.sleep(1)
        server.send("kill @e[type=!player]")
        server.send(f"tick sprint {phase.settle}")
        time.sleep(4 + phase.settle / 50)
        server.send("save-all flush")
        server.wait_for("Saved the game", 300)
        write_out(out(".blocks.json.gz"), changed_blocks(world))
        listener.keep = True
        server.send(f'data merge storage probe:log {{on:1b,phase:"{phase.name}",ticks:[]}}')
        end = time.time() + 60 + phase.ticks / 2
        while listener.tick < phase.ticks and time.time() < end:
            time.sleep(0.02)
        server.send("data merge storage probe:log {on:0b}")
        time.sleep(1)
        print(f"{phase.name}: tick {listener.tick} of {phase.ticks}, {phase.count} items", flush=True)
        write_out(out(".packets.json.gz"), listener.take())
        server.send("save-all flush")
        server.wait_for("Saved the game", 300)
        stored = [os.path.join(at, name) for at, _, names in os.walk(world) for name in names
                  if "command_storage" in name]
        print(stored, flush=True)
        with gzip.open(next(path for path in stored if "probe" in path)) as f:
            log = oracle.read_nbt(f.read())["data"]["contents"]["log"]
        write_out(out(".items.json.gz"), [[t["n"], t["items"]] for t in log["ticks"]])
        with open(out(".scene.json"), "w") as f:
            commands = {t: [c for c in lines if not c.startswith("summon minecraft:item")]
                        for t, lines in phase.at.items()}
            json.dump({"items": phase.notes, "blocks": phase.blocks, "commands": commands}, f, indent=1)
    finally:
        server.stop()
        shutil.copy(os.path.join(root, "server.log"), out(".server.log"))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--phases", nargs="*", default=list(PHASES))
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    server_jar, client_jar = oracle.fetch_jars("1.21.11", args.work)
    for name in args.phases:
        run(PHASES[name](), args, server_jar, client_jar)


if __name__ == "__main__":
    main()
