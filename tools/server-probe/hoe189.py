#!/usr/bin/env python3
"""Asks the real 1.8.9 server what happens when a player uses things by hand, wears armour and digs with enchanted tools.

Parts: blocks (hoes, doors, skulls, banners, pots, cauldrons, cake, books), maps, armour, weapons, looting, drops, fortune.

Usage: hoe189.py --work DIR --out DIR --parts blocks maps ...
"""
import argparse
import glob
import gzip
import os
import random
import shutil
import struct
import sys
import threading
import time
from collections import Counter

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bot_189 as lib  # noqa: E402

T = [10, 4, 8]
EMPTY = (0, 0)


def short(events, *kinds):
    """The events of these kinds without their times."""
    return [{k: v for k, v in e.items() if k != "at"} for e in events if e["kind"] in kinds]


SEEN = ("sound", "effect", "block", "slot", "tile", "health", "status", "window", "sign_editor")


class Yard:
    """One player who acts, and one who stands beside and listens."""

    def __init__(self, server):
        self.server = server
        self.bot = server.join("Probe")
        self.other = server.join("Watch")
        server.send("tp Watch 8.5 4 4.5 0 0")
        server.send("tp Probe 8.5 4 8.5 -90 30")
        self.bot.fence()
        self.rows = []
        self.clear()

    def clear(self):
        s = self.server
        s.send("fill 2 4 2 15 12 15 air")
        s.send("fill 2 3 2 15 3 15 grass")
        s.send("fill 2 1 2 15 2 15 dirt")
        s.send("kill @e[type=Item]")

    def set(self, pos, block, meta=0, tag=""):
        x, y, z = pos
        self.server.send(f"setblock {x} {y} {z} {block} {meta} replace {tag}".rstrip())

    def hand(self, item=None, count=1, damage=0, tag=""):
        if item is None:
            self.server.send("clear Probe")
        else:
            self.server.give("Probe", "slot.hotbar.0", item, count, damage, tag)
        self.bot.hold(0)

    def mode(self, number):
        self.server.send(f"gamemode {number} Probe")

    def act(self, label, *calls, wait=0.0, **more):
        both = self.bot.act(*calls, fences=3, others=(self.other,))
        row = {"label": label, **more, "player": short(both[0], *SEEN), "other": short(both[1], *SEEN)}
        if wait:
            time.sleep(wait)
            self.bot.fence()
            self.other.fence()
            row["later"] = {"player": short(self.bot.take(), *SEEN), "other": short(self.other.take(), *SEEN)}
        self.rows.append(row)
        return row

    def drops(self, *calls):
        self.server.send("kill @e[type=Item]")
        events = self.bot.act(*calls, fences=4)
        objects = {e["id"] for e in events if e["kind"] == "object" and e["object"] == 2}
        return [e["data"][10] for e in events if e["kind"] == "metadata" and e["id"] in objects and 10 in e["data"]]

    def tile(self, pos):
        x, y, z = pos
        return self.server.ask(f"blockdata {x} {y} {z} {{}}")

    def take_rows(self):
        out, self.rows = self.rows, []
        return out


def hoes(y):
    out = {}
    wood, diamond = 290, 293
    for hoe in (290, 291, 292, 293, 294):
        y.clear()
        y.set(T, "grass")
        y.hand(hoe)
        y.act(f"hoe {hoe} on grass", lambda: y.bot.use_on(T))
    for name, meta in (("grass", 0), ("dirt", 0), ("dirt", 1), ("dirt", 2), ("mycelium", 0), ("farmland", 0), ("farmland", 7), ("sand", 0), ("clay", 0), ("grass_path", 0)):
        y.clear()
        y.set(T, name, meta)
        y.hand(diamond)
        y.act(f"diamond hoe on {name}:{meta}", lambda: y.bot.use_on(T))
    for name, meta in (("grass", 0), ("dirt", 1)):
        for face in range(6):
            y.clear()
            y.set(T, name, meta)
            y.hand(diamond)
            y.act(f"diamond hoe on {name}:{meta} face {face}", lambda: y.bot.use_on(T, face))
    above = (("tallgrass", 1), ("snow_layer", 0), ("torch", 5), ("water", 0), ("glass", 0), ("stone", 0), ("wooden_pressure_plate", 0), ("fire", 0))
    for name, meta in above:
        y.clear()
        y.set(T, "grass")
        y.set([T[0], T[1] + 1, T[2]], name, meta)
        y.hand(diamond)
        y.act(f"diamond hoe under {name}", lambda: y.bot.use_on(T))
    y.clear()
    y.set(T, "grass")
    y.hand(diamond)
    y.bot.action(0)
    y.act("sneaking", lambda: y.bot.use_on(T))
    y.bot.action(1)
    for mode in (1, 2):
        y.clear()
        y.set(T, "grass")
        y.mode(mode)
        y.hand(diamond)
        y.act(f"mode {mode}", lambda: y.bot.use_on(T))
        y.mode(0)
    for damage in (58, 59):
        y.clear()
        y.set(T, "grass")
        y.hand(wood, damage=damage)
        y.act(f"wooden hoe with damage {damage}", lambda: y.bot.use_on(T))
    y.set(T, "stone")
    y.hand(diamond)
    y.act("diamond hoe on stone", lambda: y.bot.use_on(T))
    out["cases"] = y.take_rows()

    worn = {}
    cells = [[8 + dx, 3, 8 + dz] for dx in range(-3, 4) for dz in range(-3, 4)]
    for level in (0, 1, 2, 3):
        total = [0, 0]
        for _ in range(14):
            y.clear()
            y.hand(diamond, tag=f"{{ench:[{{id:34s,lvl:{level}s}}]}}" if level else "")
            events = y.bot.act(*[lambda c=c: y.bot.use_on(c) for c in cells])
            tilled = sum(e["kind"] == "block" and e["id"] == 60 for e in events)
            stacks = [e["stack"] for e in events if e["kind"] == "slot" and e["stack"] and e["stack"]["item"] == diamond]
            total[0] += tilled
            total[1] += stacks[-1]["damage"] if stacks else 0
        worn[level] = {"tilled": total[0], "damage": total[1]}
    out["unbreaking"] = worn
    return out


def farmland(y):
    """What a fall and a block above do to farmland, and how far water reaches."""
    out = {"fall": {}, "cover": [], "water": []}
    s, bot = y.server, y.bot
    cells = [(6 + i % 6, 5 + i // 6) for i in range(36)]
    for height in (0.3, 0.5, 0.6, 0.75, 1.0, 1.25, 1.5, 2.0):
        trampled = tries = 0
        for _ in range(12):
            s.send("fill 4 3 4 12 3 12 farmland 7")
            bot.fence()
            bot.take()
            here = None
            for x, z in cells:
                here = here or (x, z)
                top = 4 - 0.0625 + height
                bot.move(here[0] + 0.5, top, here[1] + 0.5, False)
                bot.move(x + 0.5, top, z + 0.5, False)
                bot.move(x + 0.5, 4 - 0.0625, z + 0.5, False)
                bot.move(x + 0.5, 4 - 0.0625, z + 0.5, True)
                here = (x, z)
            bot.fence(3)
            gone = {tuple(e["pos"]) for e in bot.take() if e["kind"] == "block" and e["id"] == 3}
            trampled += len(gone)
            tries += len(cells)
        out["fall"][str(height)] = [trampled, tries]
        s.send("effect Probe instant_health 1 5")
    y.clear()
    for plant, meta in (("wheat", 7), ("carrots", 3)):
        s.send("fill 4 3 4 12 3 12 farmland 7")
        s.send(f"fill 4 4 4 12 4 12 {plant} {meta}")
        bot.fence()
        bot.take()
        bot.move(8.5, 7.9, 8.5, False)
        row = y.act(f"a fall of 4 blocks onto {plant}", lambda: bot.move(8.5, 3.9375, 8.5, False), lambda: bot.move(8.5, 3.9375, 8.5, True))
        out["cover"].append(row)
    y.clear()
    s.send("effect Probe instant_health 1 5")
    s.send("tp Probe 8.5 4 8.5 -90 30")
    for block, meta in (("stone", 0), ("glass", 0), ("stone_slab", 0), ("torch", 5), ("tallgrass", 1), ("fence", 0), ("pumpkin_stem", 0), ("wooden_door", 0), ("farmland", 0), ("snow_layer", 0), ("carpet", 0), ("fence_gate", 0)):
        y.clear()
        y.set(T, "farmland", 7)
        y.bot.fence()
        out["cover"].append(y.act(f"{block} put on farmland", lambda: y.set([T[0], T[1] + 1, T[2]], block, meta)))
    y.clear()
    s.send("gamerule randomTickSpeed 300")
    # A line of farmland away from one water block, at three heights.
    for dy in (-1, 0, 1):
        y.clear()
        s.send("fill 2 4 2 15 5 15 air")
        s.send("fill 3 4 3 14 4 14 stone")
        s.send("fill 4 4 4 13 4 13 farmland 0")
        x, z = 4, 4
        s.send(f"setblock {x} {4 + dy} {z} {'water' if dy < 1 else 'water'}")
        if dy == 1:
            s.send(f"fill {x} 5 {z} {x} 5 {z} water")
            for dx, dz in ((1, 0), (0, 1), (-1, 0), (0, -1)):
                s.send(f"setblock {x + dx} 5 {z + dz} glass")
        y.bot.act(fences=3)
        time.sleep(4)
        wet = []
        for px in range(4, 14):
            for pz in range(4, 14):
                if (px, pz) != (x, z):
                    wet.append((px, pz))
        lines = s.ask(*[f"testforblock {px} 4 {pz} farmland 7" for px, pz in wet])
        out["water"].append({"dy": dy, "wet": [list(c) for c, line in zip(wet, lines) if "uccess" in line], "first": lines[:3]})
    s.send("gamerule randomTickSpeed 3")
    y.clear()
    return out


DOORS = ("wooden_door", "spruce_door", "birch_door", "jungle_door", "acacia_door", "dark_oak_door")
GATES = ("fence_gate", "spruce_fence_gate", "birch_fence_gate", "jungle_fence_gate", "dark_oak_fence_gate", "acacia_fence_gate")


def doors(y):
    y.hand()
    x, h, z = T
    for name in DOORS + ("iron_door",):
        for hinge in (8, 9):
            y.clear()
            y.set(T, name, 0)
            y.set([x, h + 1, z], name, hinge)
            for label, pos in (("lower", T), ("lower", T), ("upper", [x, h + 1, z]), ("upper", [x, h + 1, z])):
                y.act(f"{name} hinge {hinge} {label}", lambda: y.bot.use_on(pos, 4))
    for name in ("trapdoor", "iron_trapdoor"):
        for meta in (0, 8):
            y.clear()
            y.set([x + 1, h, z], "stone")
            y.set(T, name, meta + 2)
            for _ in range(2):
                y.act(f"{name}:{meta + 2}", lambda: y.bot.use_on(T, 4))
    for name in GATES:
        y.clear()
        y.set(T, name, 1)
        for _ in range(2):
            y.act(name, lambda: y.bot.use_on(T, 4))
    for name in ("stone_button", "wooden_button"):
        for meta in (2, 5, 0):
            y.clear()
            support = {2: [x + 1, h, z], 5: [x, h - 1, z], 0: [x, h + 1, z]}[meta]
            y.set(support, "stone")
            y.set(T, name, meta)
            y.bot.fence()
            y.act(f"{name}:{meta}", lambda: y.bot.use_on(T, 4), wait=2.2)
        y.set(T, name, meta)
        y.bot.fence()
        y.bot.use_on(T, 4)
        y.act(f"{name}:{meta} while pressed", lambda: y.bot.use_on(T, 4), wait=2.2)
    y.clear()
    y.set(T, "lever", 5)
    for _ in range(2):
        y.act("lever", lambda: y.bot.use_on(T, 4))
    for name, meta in (("unpowered_repeater", 0), ("unpowered_comparator", 0), ("noteblock", 0), ("daylight_detector", 0)):
        y.clear()
        y.set(T, name, meta)
        for _ in range(2):
            y.act(name, lambda: y.bot.use_on(T, 1))
    # By redstone, to compare.
    for name in ("wooden_door", "iron_door", "trapdoor", "iron_trapdoor", "fence_gate"):
        y.clear()
        y.set(T, name, 0 if "door" != name[-4:] or "trap" in name else 0)
        if name.endswith("_door"):
            y.set([x, h + 1, z], name, 8)
        y.act(f"{name} powered", lambda: y.set([x + 1, h, z], "redstone_block"))
        y.act(f"{name} unpowered", lambda: y.set([x + 1, h, z], "air"))
    # Fire, water and lava.
    for item in (259, 385):
        y.clear()
        y.set(T, "stone")
        y.hand(item)
        y.act(f"{lib.ITEMS[item]} on stone", lambda: y.bot.use_on(T))
        y.clear()
        y.set(T, "tnt")
        y.hand(item)
        y.act(f"{lib.ITEMS[item]} on tnt", lambda: y.bot.use_on(T), wait=0.5)
        y.server.send("kill @e[type=PrimedTnt]")
    pitches = {259: [], 385: []}
    for item in pitches:
        for _ in range(40):
            y.clear()
            y.set(T, "stone")
            y.hand(item)
            pitches[item] += [round(e["pitch"] * 63) for e in y.bot.act(lambda: y.bot.use_on(T)) if e["kind"] == "sound"]
    y.hand()
    y.clear()
    y.set(T, "netherrack")
    y.set([x, h + 1, z], "fire")
    y.act("a punch puts out fire", lambda: y.bot.dig(0, T, 1))
    for name, first, second in (("source", "lava", "water"), ("flow", "flowing_lava", "water")):
        y.clear()
        y.server.send(f"fill {x - 1} {h} {z - 1} {x + 1} {h} {z + 1} stone")
        y.set(T, first, 0 if name == "source" else 2)
        y.act(f"water beside {name} lava", lambda: y.set([x + 1, h, z], second), wait=1.0)
    y.clear()
    y.server.send(f"fill {x - 1} {h} {z - 1} {x + 1} {h} {z + 1} stone")
    y.set(T, "water")
    y.act("lava falls on water", lambda: y.set([x, h + 1, z], "lava"), wait=3.0)
    for item, block in ((326, "air"), (327, "air"), (325, "water"), (325, "lava")):
        y.clear()
        y.set(T, "stone")
        if block != "air":
            y.server.send(f"fill {x - 1} {h} {z - 1} {x + 1} {h} {z + 1} stone")
            y.set(T, block)
        y.hand(item)
        y.bot.look(-90.0, 60.0)
        y.bot.fence()
        y.act(f"{lib.ITEMS[item]} {block}", lambda: y.bot.use_on(T), lambda: y.bot.use())
    y.clear()
    y.set(T, "jukebox")
    y.hand(2256)
    y.act("record in", lambda: y.bot.use_on(T))
    y.hand()
    y.act("record out", lambda: y.bot.use_on(T))
    for name in ("chest", "trapped_chest", "ender_chest", "crafting_table", "anvil"):
        y.clear()
        y.set(T, name, 2)
        y.act(name, lambda: y.bot.use_on(T, 4), wait=0.4)
        y.bot.send(0x0D, b"\1")
        y.bot.send(0x0D, b"\2")
        y.act(name + " closed", lambda: y.bot.send(0x0D, b"\3"), wait=0.8)
    return {"cases": y.take_rows(), "pitches of fire in 63rds": {lib.ITEMS[k]: sorted(v) for k, v in pitches.items()}}


def heads(y):
    """Skulls and banners on the floor and on walls, and what they drop."""
    out = []
    x, h, z = T
    y.server.send("effect Probe haste 1000000 127 true")
    owner = '{SkullOwner:"Probe"}'
    pattern = '{BlockEntityTag:{Patterns:[{Pattern:"cre",Color:1},{Pattern:"bo",Color:14}]}}'

    def put(label, item, damage, tag, face, yaw, block="stone", mode=0):
        y.clear()
        y.set(T, block)
        y.mode(mode)
        y.hand(item, 3, damage, tag)
        y.bot.look(yaw, 30.0)
        y.bot.fence()
        row = y.act(label, lambda: y.bot.use_on(T, face), item=item, damage=damage, face=face, yaw=yaw, block=block)
        placed = [e for e in row["player"] if e["kind"] == "block" and e["id"] in (144, 176, 177)]
        row["held"] = [e["stack"] for e in row["player"] if e["kind"] == "slot"][-1:]
        y.mode(0)
        if placed:
            at = placed[-1]["pos"]
            row["data"] = y.tile(at)
            row["drops"] = y.drops(lambda: y.server.send("clear Probe"), lambda: y.bot.dig(0, at, 1), lambda: y.bot.fence(3), lambda: y.bot.dig(2, at, 1))
        out.append(row)

    for item in (397, 425):
        for step in range(33):
            yaw = -180 + step * 11.25
            put("turn", item, 0, "", 1, yaw)
        for yaw in (5.62, 5.63, 16.87, 16.88, 361.0, 725.0, -365.0):
            put("turn", item, 0, "", 1, yaw)
        for face in range(6):
            for yaw in (0.0, 90.0):
                put("face", item, 0, "", face, yaw)
        for block in ("tallgrass", "snow_layer", "glass", "torch", "stone_slab", "leaves", "chest", "ladder", "fence", "waterlily", "water", "wooden_pressure_plate", "web", "cactus", "ice"):
            put("on block", item, 0, "", 1, 0.0, block)
            put("at block", item, 0, "", 4, 0.0, block)
        put("creative", item, 0, "", 1, 0.0, mode=1)
        put("adventure", item, 0, "", 1, 0.0, mode=2)
    for damage in range(5):
        put("kind", 397, damage, "", 1, 0.0)
        put("kind on a wall", 397, damage, "", 4, 0.0)
    put("owner", 397, 3, owner, 1, 0.0)
    for damage in range(16):
        put("colour", 425, damage, "", 1, 0.0)
        put("colour on a wall", 425, damage, "", 4, 0.0)
    put("pattern", 425, 4, pattern, 1, 0.0)
    put("pattern on a wall", 425, 4, pattern, 5, 0.0)
    # Does it stay when its support goes?
    supports = []
    for item in (397, 425):
        for face, gone in ((1, T), (4, T)):
            y.clear()
            y.set(T, "stone")
            y.hand(item)
            y.bot.look(0.0, 30.0)
            y.bot.fence()
            y.act("put", lambda: y.bot.use_on(T, face))
            supports.append({"item": item, "face": face, "drops": y.drops(lambda: y.set(gone, "air")), **y.act("support gone")})
    y.take_rows()
    return {"cases": out, "supports": supports}


POTTED = [(6, d) for d in range(6)] + [(31, d) for d in range(3)] + [(32, 0), (37, 0)] + [(38, d) for d in range(9)] + [(39, 0), (40, 0), (81, 0), (338, 0), (295, 0), (111, 0), (106, 0), (175, 0), (175, 3), (18, 0), (391, 0), (372, 0), (1, 0)]


def pots(y):
    out = []
    for item, damage in POTTED:
        y.clear()
        y.set(T, "flower_pot")
        y.hand(item, 5, damage)
        row = y.act("pot", lambda: y.bot.use_on(T), item=item, damage=damage)
        row["data"] = y.tile(T)
        row["again"] = short(y.bot.act(lambda: y.bot.use_on(T)), "slot", "tile", "block")
        row["drops"] = y.drops(lambda: y.bot.dig(0, T, 1))
        out.append(row)
    y.mode(1)
    y.clear()
    y.set(T, "flower_pot")
    y.hand(38, 5, 0)
    out.append({**y.act("pot creative", lambda: y.bot.use_on(T)), "data": y.tile(T)})
    y.mode(0)
    y.clear()
    y.set(T, "flower_pot")
    y.hand()
    out.append(y.act("pot with an empty hand", lambda: y.bot.use_on(T)))
    cauldron = []
    for level in range(4):
        for item, damage, tag in ((326, 0, ""), (325, 0, ""), (374, 0, ""), (373, 0, ""), (299, 0, "{display:{color:255}}"), (299, 0, ""), (425, 3, '{BlockEntityTag:{Patterns:[{Pattern:"cre",Color:1},{Pattern:"bo",Color:14}]}}'), (425, 3, ""), (327, 0, "")):
            for mode in (0, 1):
                y.clear()
                y.set(T, "cauldron", level)
                y.mode(mode)
                y.hand(item, 2 if item in (374, 425) else 1, damage, tag)
                cauldron.append(y.act("cauldron", lambda: y.bot.use_on(T), level=level, item=item, damage=damage, tag=tag, mode=mode))
    y.mode(0)
    y.take_rows()
    return {"pots": out, "cauldrons": cauldron}


def cake(y):
    out = []
    s, bot = y.server, y.bot

    def hunger(below):
        while True:
            values = [e for e in bot.take() if e["kind"] == "health"]
            if values:
                hunger.food = values[-1]["food"]
            if hunger.food <= below:
                break
            s.send("effect Probe hunger 1 200")
            time.sleep(0.3)
        s.send("effect Probe clear")
        bot.fence(4)

    for target in (4, 12, 17, 19):
        y.clear()
        y.hand()
        s.send("effect Probe saturation 1 20")
        bot.fence(3)
        hunger.food = 20
        bot.take()
        hunger(target)
        y.set(T, "cake")
        y.set([T[0], T[1], T[2] + 1], "cake")
        bot.fence()
        bot.take()
        for bite in range(9):
            at = T if bite < 7 else [T[0], T[1], T[2] + 1]
            out.append(y.act(f"target {target} bite {bite}", lambda: bot.use_on(at)))
    s.send("effect Probe saturation 1 20")
    y.clear()
    y.set(T, "cake")
    y.mode(1)
    y.act("creative", lambda: bot.use_on(T))
    y.mode(0)
    out += y.take_rows()[-1:]
    # To know the saturation exactly after a bite: food and saturation are in the health packet.
    return {"cases": out}


def playerdata(server, name):
    server.send("save-all")
    time.sleep(1.5)
    for path in glob.glob(os.path.join(server.folder, "world", "playerdata", "*.dat")):
        with open(path, "rb") as f:
            data = lib.oracle.read_nbt(gzip.decompress(f.read()))
        yield os.path.basename(path), data


def books(y):
    out = []
    s, bot = y.server, y.bot

    def send(label, channel, item, tag, held=386, count=1, before=""):
        y.hand()
        y.hand(held, count, 0, before)
        bot.fence()
        row = y.act(label, lambda: bot.plugin(channel, lib.slot_bytes(item, count, 0, tag)))
        bot.fence(3)
        row["slot"] = bot.slots.get(36)
        # A click on nothing with an unknown item makes the server send the held slot again.
        again = bot.act(lambda: bot.use_on([8, 3, 8], 1))
        row["resent"] = [e["stack"] for e in again if e["kind"] == "slot" and e["slot"] == 36][-1:]
        row["alive"] = bot.alive
        row["why"] = bot.why
        for field in ("sent_pages",):
            row[field] = [len(p) for p in tag.get("pages", [])] if isinstance(tag, dict) else None
        out.append(row)
        if not bot.alive:
            y.bot = server_again(y)
            return y.bot
        return bot

    def server_again(yard):
        yard.server.send("kick Probe")
        time.sleep(1)
        new = yard.server.join("Probe")
        yard.server.send("tp Probe 8.5 4 8.5 -90 30")
        new.fence()
        return new

    pages = ["Hello", "two\nlines", ""]
    cases = [
        ("three pages", "MC|BEdit", 386, {"pages": pages}, {}),
        ("other tags are sent too", "MC|BEdit", 386, {"pages": ["x"], "display": {"Name": "Mine"}, "ench": [{"id": lib.Num(2, 16), "lvl": lib.Num(2, 5)}]}, {}),
        ("the book had a name", "MC|BEdit", 386, {"pages": ["x"]}, {"before": '{display:{Name:"Diary"}}'}),
        ("50 pages", "MC|BEdit", 386, {"pages": ["p"] * 50}, {}),
        ("51 pages", "MC|BEdit", 386, {"pages": ["p"] * 51}, {}),
        ("a page of 256", "MC|BEdit", 386, {"pages": ["a" * 256]}, {}),
        ("a page of 300", "MC|BEdit", 386, {"pages": ["a" * 300]}, {}),
        ("nothing held", "MC|BEdit", 386, {"pages": ["x"]}, {"held": 1}),
        ("sent as a written book", "MC|BEdit", 387, {"pages": ["x"]}, {}),
        ("no pages", "MC|BEdit", 386, {"pages": []}, {}),
        ("signed", "MC|BSign", 387, {"pages": ['"Hello"', '"two\\nlines"'], "title": "My book", "author": "Probe"}, {}),
        ("signed with a named book", "MC|BSign", 387, {"pages": ['"x"'], "title": "T", "author": "Probe"}, {"before": '{display:{Name:"Diary"}}'}),
        ("signed by somebody else", "MC|BSign", 387, {"pages": ['"x"'], "title": "T", "author": "Notch"}, {}),
        ("title of 16", "MC|BSign", 387, {"pages": ['"x"'], "title": "t" * 16, "author": "Probe"}, {}),
        ("title of 17", "MC|BSign", 387, {"pages": ['"x"'], "title": "t" * 17, "author": "Probe"}, {}),
        ("title of 33", "MC|BSign", 387, {"pages": ['"x"'], "title": "t" * 33, "author": "Probe"}, {}),
        ("signed page not JSON", "MC|BSign", 387, {"pages": ["plain text"], "title": "T", "author": "Probe"}, {}),
        ("signed over old pages", "MC|BSign", 387, {"pages": ['"new"'], "title": "T", "author": "Probe"}, {"before": '{pages:["old"]}'}),
    ]
    for label, channel, item, tag, more in cases:
        bot = send(label, channel, item, tag, **more)
    y.take_rows()
    y.hand(387, 1, 0, '{pages:["{\\"text\\":\\"a\\"}"],title:"T",author:"Probe"}')
    y.act("a written book is used", lambda: bot.use())
    y.hand(386, 1, 0, '{pages:["a"]}')
    y.act("a book and quill is used", lambda: bot.use())
    return {"cases": out, "used": y.take_rows()}


def part_blocks(server, out):
    y = Yard(server)
    for name, run in (("hoes", hoes), ("doors", doors), ("farmland", farmland), ("heads", heads), ("pots", pots), ("cake", cake), ("books", books)):
        began = time.time()
        y.clear()
        y.take_rows()
        y.hand()
        try:
            lib.write(os.path.join(out, name + ".json"), run(y))
        except Exception as error:  # the other parts are still worth having
            print(name, "FAILED", repr(error), flush=True)
            import traceback

            traceback.print_exc()
            lib.write(os.path.join(out, name + ".json"), {"failed": repr(error), "rows": y.take_rows()})
        print(name, round(time.time() - began), "s", flush=True)


# ---------------------------------------------------------------- armour

ARMOUR = {
    "none": (),
    "leather": (298, 299, 300, 301),
    "chain": (302, 303, 304, 305),
    "iron": (306, 307, 308, 309),
    "diamond": (310, 311, 312, 313),
    "gold": (314, 315, 316, 317),
}
PLACES = ("slot.armor.head", "slot.armor.chest", "slot.armor.legs", "slot.armor.feet")


class Pair:
    """A player who is hit and one who hits."""

    def __init__(self, server, number):
        self.server, self.number = server, number
        self.x, self.z = 8.5 + 32 * (number % 4), 8.5 + 32 * (number // 4)
        self.victim = server.join(f"V{number}")
        self.hitter = server.join(f"H{number}")
        x, z = int(self.x), int(self.z)
        server.send(f"fill {x - 6} 3 {z - 6} {x + 6} 3 {z + 6} obsidian")
        server.send(f"fill {x - 6} 4 {z - 6} {x + 6} 9 {z + 6} air")
        self.home()
        self.victim.fence()
        self.hitter.fence()

    def home(self):
        self.server.send(f"tp V{self.number} {self.x} 4 {self.z} 0 0")
        self.server.send(f"tp H{self.number} {self.x} 4 {self.z - 2} 0 0")

    def dress(self, pieces, damage=None):
        """pieces: four entries of (item, tag) or None, from head to feet."""
        self.server.send(f"clear V{self.number}")
        for place, piece in zip(PLACES, pieces):
            if piece:
                self.server.give(f"V{self.number}", place, piece[0], 1, damage or 0, piece[1])

    def arm(self, amount, item=280, tag=""):
        """A stick that hits for 1 + amount."""
        self.server.send(f"clear H{self.number}")
        modifier = '{AttributeModifiers:[{AttributeName:"generic.attackDamage",Name:"a",Amount:%sd,Operation:0,UUIDMost:5L,UUIDLeast:7L}]%s}' % (amount, tag)
        self.server.give(f"H{self.number}", "slot.hotbar.0", item, 1, 0, modifier)
        self.hitter.hold(0)


def enchant(*pairs):
    return "{ench:[" + ",".join(f"{{id:{i}s,lvl:{l}s}}" for i, l in pairs) + "]}" if pairs else ""


def lasting(tag):
    """The tag of a tool that never breaks: a diamond tool is gone after 1,562 uses, and the rest would be done by hand."""
    return tag.replace("{", "{Unbreakable:1,", 1) if tag else "{Unbreakable:1}"


def suit(material, *enchants):
    """A whole suit; enchants: a dict from place (0 head to 3 feet) to enchantments, or one list for all."""
    items = ARMOUR[material]
    if not items:
        return [None] * 4
    rows = enchants[0] if enchants else {}
    if isinstance(rows, (list, tuple)):
        rows = {i: rows for i in range(4)}
    return [(item, enchant(*rows.get(i, ()))) for i, item in enumerate(items)]


def worn(bot):
    return [bot.slots.get(5 + i) and bot.slots[5 + i]["damage"] for i in range(4)]


def losses(events):
    return [e["health"] for e in events if e["kind"] == "health"]


class Arena:
    def __init__(self, server, pairs):
        self.server = server
        self.pairs = [Pair(server, i) for i in range(pairs)]
        server.send("effect @a instant_health 1 5")
        server.send("effect @a saturation 1 10")

    def ready(self, times=2):
        """All fences at once: one after the other they would take seconds."""
        bots = [b for p in self.pairs for b in (p.victim, p.hitter)]
        for b in bots:
            if b.health <= 0:
                b.respawn()
                b.fence(1)
                [p for p in self.pairs if b in (p.victim, p.hitter)][0].home()
        for _ in range(times):
            for b in bots:
                with b.news:
                    b.marks += 1
            self.server.send("\n".join(f'tellraw {b.name} {{"text":"#{b.marks}#"}}' for b in bots))
            end = time.time() + 60
            for b in bots:
                with b.news:
                    while b.mark < b.marks:
                        if not b.alive or time.time() > end:
                            raise SystemExit(f"{b.name} waits in vain: {b.why}")
                        b.news.wait(1)

    def round(self, strike, wait=0.62):
        """Everybody is healed, every pair strikes once; what each victim lost and how its armour wore."""
        self.server.send("effect @a instant_health 1 5")
        self.server.send("effect @a saturation 1 1")
        self.ready()
        before = []
        for p in self.pairs:
            p.victim.take()
            p.hitter.take()
            before.append((p.victim.health, worn(p.victim), p.hitter.health))
        began = time.time()
        threads = [threading.Thread(target=strike, args=(i, p)) for i, p in enumerate(self.pairs)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        self.ready()
        time.sleep(max(0, wait - (time.time() - began)))
        self.ready()
        rows = []
        for p, (health, old, other) in zip(self.pairs, before):
            seen, back = p.victim.take(), p.hitter.take()
            low = min(losses(seen), default=health)
            hit = min(losses(back), default=other)
            new = worn(p.victim)
            rows.append({
                "lost": round(health - low, 4),
                "wear": [None if a is None or b is None else b - a for a, b in zip(old, new)],
                "hitter_lost": round(other - hit, 4),
                "victim": seen,
                "hitter": back,
            })
        return rows


def tally(rows):
    return sorted(([*k, n] for k, n in Counter((r["lost"], str(r["wear"]), r["hitter_lost"]) for r in rows).items()), key=str)


def part_armour(server, out, pairs=10):
    a = Arena(server, pairs)
    server.send("gamerule doMobLoot false")
    result = {}

    def melee(i, p):
        p.hitter.attack(p.victim.own)

    def whole(clothes):
        """The same armour, unbreakable, so that it is the same after hundreds of blows."""
        return [
            piece and (piece[0], piece[1].replace("{", "{Unbreakable:1,", 1) if piece[1] else "{Unbreakable:1}")
            for piece in clothes
        ]

    def spread(configs, rounds, strike=melee, wait=0.62, arm=None):
        """configs: list of (label, suit, damage); shared out over the pairs, `rounds` samples each."""
        configs = list(configs)
        found = {}
        for at in range(0, len(configs), len(a.pairs)):
            chosen = configs[at : at + len(a.pairs)]
            sharing = [chosen[i % len(chosen)] for i in range(len(a.pairs))]
            for p, (label, clothes, damage) in zip(a.pairs, sharing):
                p.dress(clothes)
                (arm or (lambda p, d: p.arm(d - 1)))(p, damage)
            a.ready()
            each = len(a.pairs) // len(chosen)
            for _ in range(-(-rounds // each)):
                for (label, clothes, damage), row in zip(sharing, a.round(strike, wait)):
                    found.setdefault(label, []).append(row)
        return {label: tally(rows) for label, rows in found.items()}

    def save(name, value):
        result[name] = value
        lib.write(os.path.join(out, "armour.json"), result)
        print("armour", name, flush=True)

    damages = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 15, 16, 19)
    save("points", spread([(f"{m} {d}", suit(m), d) for m in ARMOUR for d in damages], 2))
    single = []
    for m in ("leather", "chain", "iron", "diamond", "gold"):
        for i in range(4):
            clothes = [None] * 4
            clothes[i] = (ARMOUR[m][i], "")
            single.append((f"{m} piece {i} 10", clothes, 10))
    save("pieces", spread(single, 2))
    save("fractions", spread([(f"iron {d}", suit("iron"), d) for d in (0.5, 1.5, 3.9, 4.5, 7.99, 8.01, 11.5)], 2))

    prot = []
    for level in (1, 2, 3, 4):
        prot.append((f"chest Protection {level}", suit("iron", {1: [(0, level)]}), 10))
    prot.append(("2 x Protection 4", suit("iron", {1: [(0, 4)], 2: [(0, 4)]}), 10))
    prot.append(("3 x Protection 4", suit("iron", {0: [(0, 4)], 1: [(0, 4)], 2: [(0, 4)]}), 10))
    prot.append(("4 x Protection 4", suit("iron", [(0, 4)]), 10))
    prot.append(("4 x Protection 3", suit("iron", [(0, 3)]), 10))
    prot.append(("4 x Protection 1", suit("iron", [(0, 1)]), 10))
    prot.append(("4 x Fire Protection 4, a blow", suit("iron", [(1, 4)]), 10))
    prot.append(("4 x Blast Protection 4, a blow", suit("iron", [(3, 4)]), 10))
    prot.append(("4 x Projectile Protection 4, a blow", suit("iron", [(4, 4)]), 10))
    save("protection", spread([(a, whole(b), c) for a, b, c in prot], 240))

    def fall(height):
        def strike(i, p):
            x, z = p.x, p.z
            top = 4 + height
            y = 4
            while y < top:
                y = min(top, y + 6)
                p.victim.move(x, y, z, False)
            while y > 4:
                y = max(4, y - 6)
                p.victim.move(x, y, z, False)
            p.victim.move(x, 4, z, True)
        return strike

    clothes = [
        ("bare", suit("none"), 1),
        ("iron", suit("iron"), 1),
        ("Feather Falling 1", suit("iron", {3: [(2, 1)]}), 1),
        ("Feather Falling 2", suit("iron", {3: [(2, 2)]}), 1),
        ("Feather Falling 3", suit("iron", {3: [(2, 3)]}), 1),
        ("Feather Falling 4", suit("iron", {3: [(2, 4)]}), 1),
        ("4 x Protection 4", suit("iron", [(0, 4)]), 1),
        ("4 x Protection 4 and Feather Falling 4", suit("iron", {0: [(0, 4)], 1: [(0, 4)], 2: [(0, 4)], 3: [(0, 4), (2, 4)]}), 1),
        ("Protection 4 on the chest", suit("iron", {1: [(0, 4)]}), 1),
        ("Fire Protection 4", suit("iron", [(1, 4)]), 1),
        ("Blast Protection 4", suit("iron", [(3, 4)]), 1),
        ("Projectile Protection 4", suit("iron", [(4, 4)]), 1),
    ]
    save("fall 13", spread([(a, whole(b), c) for a, b, c in clothes], 60, fall(13)))
    save("fall 3.5, 5, 8", {str(h): spread(clothes[:2], 1, fall(h)) for h in (3.0, 3.5, 4.0, 5.0, 8.0)})
    a.server.send("effect @a instant_health 1 5")
    for p in a.pairs:
        p.home()
    a.ready()

    def arrow(i, p):
        server.send(f"summon Arrow {p.x} 7.5 {p.z} {{Motion:[0.0d,-2.0d,0.0d],damage:5.0d,pickup:0b}}")

    def blast(i, p):
        server.send(f"summon PrimedTnt {p.x + 6} 4 {p.z} {{Fuse:0b}}")

    def magic(i, p):
        server.send(f"effect V{p.number} instant_damage 1 1")

    def cactus(i, p):
        x, z = int(p.x), int(p.z)
        server.send(f"setblock {x + 1} 3 {z} sand")
        server.send(f"setblock {x + 1} 4 {z} cactus")
        p.victim.fence()
        p.victim.move(p.x + 0.35, 4, p.z, True)
        p.victim.fence(4)
        p.victim.move(p.x, 4, p.z, True)
        server.send(f"setblock {x + 1} 4 {z} air")
        server.send(f"setblock {x + 1} 3 {z} obsidian")

    def block_at_feet(name):
        def strike(i, p):
            x, z = int(p.x), int(p.z)
            server.send(f"setblock {x} 4 {z} {name}")
            p.victim.fence(4)
            server.send(f"setblock {x} 4 {z} air")
            server.send(f"setblock {x} 4 {z} water")
            p.victim.fence(4)
            server.send(f"setblock {x} 4 {z} air")
            server.send(f"fill {x - 6} 4 {z - 6} {x + 6} 9 {z + 6} air")
        return strike

    def sand(i, p):
        x, z = int(p.x), int(p.z)
        server.send(f"fill {x} 5 {z} {x} 5 {z} stone")
        p.victim.fence(4)
        server.send(f"setblock {x} 5 {z} air")

    def void(i, p):
        server.send(f"tp V{p.number} {p.x} -65 {p.z}")
        p.victim.fence(4)
        server.send(f"tp V{p.number} {p.x} 4 {p.z}")

    def wither(i, p):
        server.send(f"effect V{p.number} wither 2 1")

    def poison(i, p):
        server.send(f"effect V{p.number} poison 2 1")

    def anvil(i, p):
        server.send(f"summon FallingSand {p.x} 9 {p.z} {{TileID:145,Block:\"minecraft:anvil\",Time:1,HurtEntities:1b,FallHurtMax:40,FallHurtAmount:2.0f,DropItem:0b}}")

    def lightning(i, p):
        server.send(f"summon LightningBolt {p.x} 4 {p.z}")

    def zombie(i, p):
        server.send(f"summon Zombie {p.x} 4 {p.z + 1.2} {{Silent:1b,Attributes:[{{Name:generic.followRange,Base:3}}]}}")

    def singles(number):
        return [("iron", whole(suit("iron")), 1)] + [(f"level {level} on the chest", whole(suit("iron", {1: [(number, level)]})), 1) for level in (1, 2, 3, 4)]

    server.send("time set 18000")
    save("Projectile Protection against an arrow", spread(singles(4), 60, arrow, 0.7))
    save("Blast Protection against a blast", spread(singles(3), 60, blast, 0.8))
    save("Fire Protection against lava", spread(singles(1), 60, block_at_feet("lava"), 1.2))
    save("Feather Falling", spread(singles(2), 60, fall(13)))
    save("Protection against a blow", spread(singles(0), 60))
    for p in a.pairs:
        p.home()
    a.ready()
    wide = clothes[:2] + clothes[6:7] + clothes[9:12] + [("iron again", suit("iron"), 1), ("bare again", suit("none"), 1)]
    server.send("time set 18000")
    for name, strike, wait, samples in (
        ("arrow", arrow, 0.7, 6),
        ("blast", blast, 0.8, 6),
        ("magic", magic, 0.62, 30),
        ("cactus", cactus, 0.9, 6),
        ("fire block", block_at_feet("fire"), 1.2, 6),
        ("lava", block_at_feet("lava"), 1.2, 6),
        ("in a wall", sand, 0.9, 6),
        ("void", void, 0.9, 6),
        ("wither", wither, 2.4, 6),
        ("poison", poison, 2.4, 6),
        ("anvil", anvil, 1.6, 6),
        ("lightning", lightning, 1.0, 6),
        ("zombie", zombie, 2.0, 12),
    ):
        try:
            save("source " + name, spread(wide, samples, strike, wait))
        except SystemExit:
            raise
        except Exception as error:
            save("source " + name, repr(error))
        server.send("kill @e[type=!Player]")
        server.send("effect @a clear")
        server.send("effect @a instant_health 1 5")
        for p in a.pairs:
            p.home()
            x, z = int(p.x), int(p.z)
            server.send(f"fill {x - 6} 4 {z - 6} {x + 6} 9 {z + 6} air")
            server.send(f"fill {x - 6} 3 {z - 6} {x + 6} 3 {z + 6} obsidian")
        a.ready()
        time.sleep(0.6)
    server.send("time set 6000")

    # A blocking sword.
    def blocking(strike, sword=276):
        def run(i, p):
            if i % 2:
                server.give(f"V{p.number}", "slot.hotbar.0", sword)
                p.victim.hold(0)
                p.victim.fence(1)
                p.victim.use()
                p.victim.fence(1)
            else:
                p.victim.release()
                p.victim.fence(1)
            strike(i, p)
        return run

    results = {}
    for name, strike, wait in (("blow", melee, 0.62), ("arrow", arrow, 0.7), ("blast", blast, 0.7), ("fall 13", fall(13), 0.62), ("magic", magic, 0.62), ("fire block", block_at_feet("fire"), 1.2), ("cactus", cactus, 0.9), ("lightning", lightning, 1.0)):
        for material in ("none", "iron"):
            for damage in ((1, 2, 5, 10, 15) if name == "blow" else (1,)):
                for p in a.pairs:
                    p.dress(suit(material))
                    p.arm(damage - 1)
                a.ready()
                rows = [a.round(blocking(strike), wait) for _ in range(2)]
                results[f"{name} {material} {damage}"] = {
                    "open": tally([r for round_ in rows for r in round_[0::2]]),
                    "blocking": tally([r for round_ in rows for r in round_[1::2]]),
                    "velocity": [
                        [e["velocity"] for e in r["victim"] if e["kind"] == "velocity"] for r in rows[0][:4]
                    ] if name in ("blow", "blast") else None,
                }
        for p in a.pairs:
            p.home()
            x, z = int(p.x), int(p.z)
            server.send(f"fill {x - 6} 4 {z - 6} {x + 6} 9 {z + 6} air")
            server.send(f"fill {x - 6} 3 {z - 6} {x + 6} 3 {z + 6} obsidian")
        a.ready()
    save("blocking", results)
    for p in a.pairs:
        p.victim.release()

    thorns = []
    for level in (1, 2, 3):
        thorns.append((f"chest Thorns {level}", suit("iron", {1: [(7, level)]}), 4))
        thorns.append((f"4 x Thorns {level}", suit("iron", [(7, level)]), 4))
    save("thorns", spread([(a, whole(b), c) for a, b, c in thorns], 300))
    save("thorns wear", spread(thorns, 60))
    save("thorns against an arrow", spread(thorns[-1:], 24, arrow, 0.7))
    save("unbreaking", spread([(f"Unbreaking {level}", suit("iron", [(34, level)]), 4) for level in (0, 1, 2, 3)], 240))

    # The last point of a piece.
    breaks = {}
    for left in (1, 2):
        for p in a.pairs[:4]:
            p.dress([(306, ""), (307, ""), (308, ""), (309, "")], 0)
            for i, (item, most) in enumerate(((306, 165), (307, 240), (308, 225), (309, 195))):
                server.give(f"V{p.number}", PLACES[i], item, 1, most - left + 1)
            p.arm(3)
        a.ready()
        rows = a.round(melee)[:4]
        breaks[left] = [{"lost": r["lost"], "events": short(r["victim"], "slot", "status", "sound", "effect"), "other": short(r["hitter"], "status", "sound", "effect")} for r in rows[:2]]
    save("breaking", breaks)

    # How long a player burns after a blow with Fire Aspect.
    burning = {}
    for label, clothes in (("bare", suit("none")), ("iron", suit("iron")), ("Fire Protection 1 on the chest", suit("iron", {1: [(1, 1)]})), ("Fire Protection 4 on the chest", suit("iron", {1: [(1, 4)]})), ("4 x Fire Protection 4", suit("iron", [(1, 4)])), ("4 x Protection 4", suit("iron", [(0, 4)]))):
        for level in (1, 2):
            for p in a.pairs:
                p.dress(clothes)
                p.arm(0, 276, ",ench:[{id:20s,lvl:%ds}]" % level)
            a.ready()
            rows = a.round(melee, 9.5)
            found = []
            for r in rows[:6]:
                flags = [(e["at"], e["data"][0] & 1) for e in r["victim"] + r["hitter"] if e["kind"] == "metadata" and 0 in e["data"]]
                start = min((t for t, on in flags if on), default=None)
                end = max((t for t, on in flags if not on), default=None)
                healths = [e for e in r["victim"] if e["kind"] == "health"]
                found.append({"wear": r["wear"], "seconds": end - start if start and end else None, "health": [[round(e["at"] - healths[0]["at"], 2), round(e["health"], 3)] for e in healths]})
            burning[f"{label}, Fire Aspect {level}"] = found
    save("burning", burning)

    # Blast Protection against the push.
    pushes = {}
    for label, clothes in (("iron", suit("iron")), ("Blast Protection 1 on the chest", suit("iron", {1: [(3, 1)]})), ("Blast Protection 4 on the chest", suit("iron", {1: [(3, 4)]})), ("2 x Blast Protection 4", suit("iron", {1: [(3, 4)], 2: [(3, 4)]})), ("4 x Blast Protection 4", suit("iron", [(3, 4)])), ("4 x Protection 4", suit("iron", [(0, 4)]))):
        for p in a.pairs:
            p.dress(clothes)
        rows = a.round(blast, 0.7)
        pushes[label] = [e["motion"] for r in rows[:4] for e in r["victim"] if e["kind"] == "explosion"]
    save("blast push", pushes)

    # Knockback between players, standing still.
    knocks = {}
    for level in (0, 1, 2):
        for sprint in (False, True):
            for p in a.pairs:
                p.home()
                p.dress(suit("none"))
                p.arm(0, 276, ",ench:[{id:19s,lvl:%ds}]" % level if level else "")
                p.hitter.action(3 if sprint else 4)
            a.ready()
            rows = a.round(melee)
            knocks[f"Knockback {level}{', sprinting' if sprint else ''}"] = [[e["velocity"] for e in r["victim"] if e["kind"] == "velocity"] for r in rows[:4]]
    save("knockback", knocks)

    # Air under water.
    air = {}
    for level in (0, 1, 2, 3):
        for p in a.pairs:
            p.dress(suit("iron", {0: [(5, level)]} if level else {}))
            x, z = int(p.x), int(p.z)
            server.send(f"fill {x - 1} 4 {z - 1} {x + 1} 7 {z + 1} glass")
            server.send(f"fill {x} 4 {z} {x} 7 {z} air")
            server.send(f"tp V{p.number} {p.x} 4 {p.z}")
        a.ready()
        server.send("effect @a instant_health 1 5")
        a.ready()
        for p in a.pairs:
            p.victim.take()
            x, z = int(p.x), int(p.z)
            server.send(f"fill {x} 4 {z} {x} 6 {z} water")
        time.sleep(20 + 4 * level)
        rows = []
        for p in a.pairs:
            seen = p.victim.take()
            began = next((e["at"] for e in seen if e["kind"] == "metadata" and 1 in e["data"]), None)
            rows.append({
                "air": [[round(e["at"] - began, 2), e["data"][1]] for e in seen if e["kind"] == "metadata" and e["own"] and 1 in e["data"]],
                "health": [[round(e["at"] - began, 2), e["health"]] for e in seen if e["kind"] == "health"] if began else None,
            })
            x, z = int(p.x), int(p.z)
            server.send(f"fill {x - 1} 4 {z - 1} {x + 1} 7 {z + 1} air")
        a.ready()
        air[level] = rows
    save("air", air)


# ---------------------------------------------------------------- weapons

MOBS = {
    "Pig": 90, "Cow": 92, "Sheep": 91, "Chicken": 93, "Squid": 94, "Wolf": 95, "MushroomCow": 96, "Ozelot": 98,
    "EntityHorse": 100, "Rabbit": 101, "Zombie": 54, "Skeleton": 51, "Creeper": 50, "Spider": 52,
}


def value(line, key):
    import re

    m = re.search(key + r":(-?[0-9.]+(?:E-?\d+)?)", line)
    return float(m.group(1)) if m else None


def part_weapons(server, out):
    server.send("time set 18000")
    y = Yard(server)
    server.send("tp Watch 8.5 4 60.5")
    server.send("fill -2 3 -2 20 3 20 stone")
    bot = y.bot
    result = {}

    def targets(mob, n, more="", health=500):
        server.send("kill @e[type=!Player]")
        bot.fence()
        bot.living.clear()
        for i in range(n):
            x, z = 6.5 + i % 5, 6.5 + i // 5
            if (x, z) == (8.5, 8.5):
                z = 11.5
            server.send(f"summon {mob} {x} 4 {z} {{NoAI:1b,Silent:1b,PersistenceRequired:1b,HealF:{health}f,Attributes:[{{Name:generic.maxHealth,Base:{health}}}]{more}}}")
        bot.fence(3)
        return [i for i, (kind, _) in bot.living.items() if kind == MOBS[mob]]

    def blow(mob, item, tag, n=20):
        y.hand(item, 1, 0, tag)
        ids = targets(mob, n)
        bot.act(*[lambda i=i: bot.attack(i) for i in ids], fences=1)
        lines = [line for line in server.ask(f"entitydata @e[type={mob}] {{}}") if "HealF" in line]
        return lines

    damage = {}
    for mob in MOBS:
        for name, item, tag in [("fist", 280, ""), ("diamond sword", 276, "")] + [
            (f"diamond sword {word} {level}", 276, enchant((number, level)))
            for word, number in (("Sharpness", 16), ("Smite", 17), ("Bane", 18))
            for level in range(1, 6)
        ]:
            lines = blow(mob, item, tag, 4)
            damage[f"{mob}, {name}"] = sorted(Counter(round(500 - value(line, "HealF"), 4) for line in lines).items())
        result["damage"] = damage
        lib.write(os.path.join(out, "weapons.json"), result)
        print("weapons", mob, flush=True)
    for item in (267, 268, 272, 276, 283, 258, 271, 275, 279, 286, 257, 270, 274, 278, 285, 256, 269, 273, 277, 284, 290, 291, 292, 293, 294, 359, 346, 261, 4):
        damage[f"Skeleton, {lib.ITEMS[item]}"] = sorted(Counter(round(500 - value(line, "HealF"), 4) for line in blow("Skeleton", item, "", 2)).items())
    for item in (279, 278, 277, 293, 261, 403):
        damage[f"Zombie, {lib.ITEMS[item]} Sharpness 5"] = sorted(Counter(round(500 - value(line, "HealF"), 4) for line in blow("Zombie", item, enchant((16, 5)), 4)).items())
        damage[f"Zombie, {lib.ITEMS[item]} Smite 5"] = sorted(Counter(round(500 - value(line, "HealF"), 4) for line in blow("Zombie", item, enchant((17, 5)), 4)).items())
    slow = {}
    for level in range(1, 6):
        found = Counter()
        for _ in range(12):
            for line in blow("Spider", 276, enchant((18, level)), 20):
                found[line[line.index("ActiveEffects") :][:120] if "ActiveEffects" in line else "none"] += 1
        slow[level] = sorted(found.items())
    result["bane slows"] = slow
    lib.write(os.path.join(out, "weapons.json"), result)
    fire = {}
    for level in (0, 1, 2):
        lines = blow("Cow", 276, enchant((20, level)) if level else "", 20)
        fire[level] = sorted(Counter(value(line, "Fire") for line in lines).items())
    result["fire"] = fire
    knock = {}
    for level in (0, 1, 2):
        for sprint in (False, True):
            y.hand(276, 1, 0, enchant((19, level)) if level else "")
            bot.action(3 if sprint else 4)
            ids = targets("Cow", 1)
            events = bot.act(lambda: bot.attack(ids[0]), fences=3)
            knock[f"{level} {sprint}"] = {"packets": [e["velocity"] for e in events if e["kind"] == "velocity"], "pos": bot.living.get(ids[0]), "player": bot.place}
    result["knockback"] = knock
    bot.action(4)
    wear = {}
    for item in (276, 279, 278, 277, 293, 359, 261, 346, 259):
        y.hand(item)
        ids = targets("Cow", 10)
        bot.act(*[lambda i=i: bot.attack(i) for i in ids])
        wear[lib.ITEMS[item]] = bot.slots.get(36)
    result["wear of ten blows"] = wear
    cooked = {}
    for mob in ("Cow", "Pig", "Chicken", "Rabbit", "Sheep"):
        y.hand(276, 1, 0, enchant((20, 1)))
        found = Counter()
        for _ in range(5):
            ids = targets(mob, 20, health=1)
            events = bot.act(*[lambda i=i: bot.attack(i) for i in ids], fences=4)
            for e in events:
                if e["kind"] == "metadata" and e["data"].get(10) and isinstance(e["data"][10], dict):
                    found[e["data"][10]["item"]] += e["data"][10]["count"]
        cooked[mob] = dict(found)
    result["killed with Fire Aspect"] = cooked
    lib.write(os.path.join(out, "weapons.json"), result)


def part_looting(server, out, samples=2000, animals=("Pig", "Cow", "Sheep", "Chicken", "Squid", "MushroomCow", "EntityHorse", "Rabbit")):
    """What a kill leaves, for each level of Looting."""
    server.send("time set 18000")
    server.send("fill 0 3 0 90 3 90 stone")
    mobs = [m for m in MOBS if m in animals] if animals else list(MOBS)
    result = {}
    lock = threading.Lock()
    jobs = [(mob, level) for level in range(4) for mob in mobs] + [(mob, 0) for mob in ("Zombie", "Skeleton", "Creeper", "Spider")]

    def work(number):
        bot = server.join(f"K{number}")
        cx, cz = 8.5 + 24 * (number % 3), 8.5 + 24 * (number // 3)
        server.send(f"tp {bot.name} {cx} 4 {cz}")
        bot.fence()
        spots = [(cx + dx, cz + dz) for dx in range(-2, 3) for dz in range(-2, 3) if (dx, dz) != (0, 0)]
        here = f"x={int(cx)},y=4,z={int(cz)},r=10"
        while True:
            with lock:
                if not jobs:
                    return
                mob, level = jobs.pop()
            bot.fence()
            server.send(f"clear {bot.name}")
            server.give(bot.name, "slot.hotbar.0", 276, 1, 0, lasting(enchant((21, level), (16, 100)) if level else enchant((16, 100))))
            bot.hold(0)
            extra = ',Color:0b' if mob == "Sheep" else ',Type:0' if mob == "EntityHorse" else ''
            kills = Counter()
            total = idle = 0
            while total < samples:
                bot.fence()
                bot.take()
                bot.living.clear()
                for x, z in spots:
                    server.send(f"summon {mob} {x} 4 {z} {{NoAI:1b,Silent:1b{extra}}}")
                bot.fence(2)
                ids = {i: p for i, (kind, p) in list(bot.living.items()) if kind == MOBS[mob] and abs(p[0] - cx) < 5 and abs(p[2] - cz) < 5}
                bot.take()
                for i in ids:
                    bot.attack(i)
                bot.fence(2)
                events = bot.take()
                dead = {e["id"] for e in events if e["kind"] == "status" and e["status"] == 3}
                left = {i: [] for i in ids if i in dead}
                if not left:
                    idle += 1
                    if idle > 20:
                        raise SystemExit(f"{mob} {level}: nothing dies")
                    continue
                where = {e["id"]: e["pos"] for e in events if e["kind"] == "object" and e["object"] == 2}
                for e in events:
                    stack = e["data"].get(10) if e["kind"] == "metadata" else None
                    if isinstance(stack, dict) and e["id"] in where:
                        p = where.pop(e["id"])
                        near = min(left, key=lambda i: abs(ids[i][0] - p[0]) + abs(ids[i][2] - p[2]))
                        left[near].append((stack["item"], stack["damage"] if stack["item"] < 256 or stack["item"] == 351 else 0, stack["count"]))
                for stacks in left.values():
                    sums = Counter()
                    for item, damage, count in stacks:
                        sums[f"{item}:{damage}"] += count
                    kills[" ".join(f"{k}x{v}" for k, v in sorted(sums.items())) or "nothing"] += 1
                total += len(left)
                server.send(f"kill @e[type=Item,{here}]")
                server.send(f"kill @e[type=XPOrb,{here}]")
                time.sleep(0.9 if total % 400 < 48 else 0.05)
            with lock:
                result[f"{mob} {level}"] = dict(kills.most_common())
                lib.write(os.path.join(out, "looting.json"), result)
                print("looting", mob, level, total, flush=True)

    threads = [threading.Thread(target=work, args=(i,)) for i in range(4)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()


# ---------------------------------------------------------------- drops

TOOLS = {"hand": 0, "pickaxe": 278, "shovel": 277, "axe": 279, "shears": 359, "sword": 276, "wooden pickaxe": 270}


class Digger:
    def __init__(self, server, number):
        self.server = server
        self.bot = server.join(f"D{number}")
        self.cx, self.cz = 8 + 32 * (number % 4), 8 + 32 * (number // 4)
        server.send(f"fill {self.cx - 7} 3 {self.cz - 7} {self.cx + 7} 3 {self.cz + 7} stone")
        server.send(f"tp D{number} {self.cx + 0.5} 5 {self.cz + 0.5}")
        server.send(f"effect D{number} haste 1000000 127 true")
        self.bot.fence()

    def tool(self, item, *enchants):
        self.server.send(f"clear {self.bot.name}")
        if item:
            self.server.give(self.bot.name, "slot.hotbar.0", item, 1, 0, lasting(enchant(*enchants)))
        self.bot.hold(0)

    def dig(self, cells, slow=False):
        """Digs the cells at once; what each one left."""
        bot = self.bot
        bot.fence(1)
        bot.take()
        for c in cells:
            bot.dig(0, c)
        bot.fence(1)
        if slow:
            for c in cells:
                bot.dig(2, c)
        bot.fence(2)
        events = bot.take()
        gone = {tuple(e["pos"]) for e in events if e["kind"] == "block" and e["id"] == 0}
        left = {tuple(c): [] for c in cells if tuple(c) in gone}
        where = {e["id"]: e["pos"] for e in events if e["kind"] == "object" and e["object"] == 2}
        for e in events:
            stack = e["data"].get(10) if e["kind"] == "metadata" else None
            if isinstance(stack, dict) and e["id"] in where:
                p = where.pop(e["id"])
                cell = (int(p[0] // 1), int(p[1] // 1), int(p[2] // 1))
                if cell in left:
                    left[cell].append((stack["item"], stack["damage"], stack["count"]))
        self.server.send(f"kill @e[type=Item,x={self.cx},y=4,z={self.cz},r=12]")
        return left


def label(stacks):
    sums = Counter()
    for item, damage, count in stacks:
        sums[f"{item}:{damage}"] += count
    return " ".join(f"{k}x{v}" for k, v in sorted(sums.items())) or "nothing"


def part_drops(server, out):
    """Every block state with every tool, with and without Silk Touch, one sample each."""
    numbers = [n for n in range(1, 198) if n not in (7, 8, 9, 10, 11, 34, 36, 51, 90, 119)]
    states = [(n, m) for n in numbers for m in range(16)]
    result = {}
    lock = threading.Lock()
    batches = [states[i : i + 21] for i in range(0, len(states), 21)]
    ways = [(name, item, silk) for name, item in TOOLS.items() for silk in (False, True) if item or not silk]

    def work(number):
        d = Digger(server, number)
        spots = [(d.cx + dx, 4, d.cz + dz) for dx in range(-4, 5, 2) for dz in range(-4, 5, 2) if abs(dx) + abs(dz) < 8]
        while True:
            with lock:
                if not batches:
                    return
                batch = batches.pop()
            for name, item, silk in ways:
                d.server.send(f"fill {d.cx - 6} 4 {d.cz - 6} {d.cx + 6} 7 {d.cz + 6} air")
                d.server.send(f"kill @e[type=Item,x={d.cx},y=4,z={d.cz},r=12]")
                d.tool(item, *([(33, 1), (32, 30)] if silk else [(32, 30)] if item else []))
                d.bot.fence(2)
                d.bot.take()
                for spot, (n, m) in zip(spots, batch):
                    d.server.send(f"setblock {spot[0]} {spot[1]} {spot[2]} {lib.BLOCKS[n]} {m}")
                d.bot.fence(2)
                there = {}
                for e in d.bot.take():
                    if e["kind"] == "block":
                        there[tuple(e["pos"])] = (e["id"], e["meta"])
                cells = [(spot, state) for spot, state in zip(spots, batch) if there.get(spot) == state]
                left = d.dig([spot for spot, _ in cells], True)
                missing = [spot for spot, _ in cells if spot not in left]
                if missing:
                    left.update(d.dig(missing, True))
                with lock:
                    for spot, (n, m) in cells:
                        key = f"{n}:{m}"
                        result.setdefault(key, {})[name + (" silk" if silk else "")] = label(left[spot]) if spot in left else "not dug"
            with lock:
                lib.write(os.path.join(out, "drops.json"), result)
                print("drops left", len(batches), flush=True)

    run_all(work, 4)


def run_all(work, n):
    threads = [threading.Thread(target=work, args=(i,)) for i in range(n)]
    for t in threads:
        t.start()
        time.sleep(1)
    for t in threads:
        t.join()


FORTUNE = [
    (1, 0, 278), (13, 0, 277), (16, 0, 278), (18, 0, 279), (18, 1, 279), (18, 3, 279), (161, 0, 279), (161, 1, 279), (21, 0, 278), (30, 0, 276), (31, 1, 279), (31, 2, 279),
    (47, 0, 279), (56, 0, 278), (73, 0, 278), (74, 0, 278), (78, 2, 277), (80, 0, 277), (82, 0, 277), (89, 0, 278), (99, 0, 279), (100, 0, 279), (103, 0, 279),
    (129, 0, 278), (153, 0, 278), (169, 0, 278), (175, 2, 279), (106, 1, 279), (12, 0, 277),
]
CROPS = [(59, 0), (59, 7), (141, 0), (141, 7), (142, 0), (142, 7), (104, 0), (104, 7), (105, 7), (115, 0), (115, 2), (115, 3)]


# Blocks that leave many single items: dig few at once, or the items slow the server down.
MANY = (21, 73, 74, 78, 80, 82, 89, 99, 100, 103, 47, 169, 115)


def part_fortune(server, out, samples=2000):
    result = {}
    lock = threading.Lock()
    jobs = [(n, m, tool, level) for n, m, tool in FORTUNE + [(n, m, 279) for n, m in CROPS] for level in range(4)]
    jobs += [(127, m, 279, level) for m in (0, 8) for level in range(4)]
    jobs.reverse()

    def work(number):
        d = Digger(server, number)
        cells = [(d.cx + dx, 4, d.cz + dz) for dx in range(-3, 4) for dz in range(-3, 4)]
        c = d.cx, d.cz
        box = f"{c[0] - 3} 4 {c[1] - 3} {c[0] + 3} 4 {c[1] + 3}"
        floor = f"{c[0] - 3} 3 {c[1] - 3} {c[0] + 3} 3 {c[1] + 3}"
        server.send(f"fill {c[0] - 4} 2 {c[1] - 4} {c[0] + 4} 2 {c[1] + 4} stone")
        while True:
            with lock:
                if not jobs:
                    return
                n, m, tool, level = jobs.pop()
            d.tool(tool, *([(32, 30)] + ([(35, level)] if level else [])) if tool else [])
            base = "farmland 7" if n in (59, 141, 142, 104, 105) else "soul_sand" if n == 115 else "grass" if n in (31, 175, 83, 6) else "stone"
            seen = Counter()
            total = idle = 0
            began = time.time()
            while total < samples and idle < 5 and time.time() - began < 240:
                server.send(f"fill {box} air")
                server.send(f"fill {floor} {base}")
                if n == 83:
                    server.send(f"fill {c[0] - 3} 3 {c[1] - 3} {c[0] + 3} 3 {c[1] + 3} water 0 replace nothing")
                if n == 127:
                    # Cocoa hangs on jungle wood: rows of wood with pods to the south of them.
                    pods = [(x, y, z) for x, y, z in cells if (z - d.cz) % 2 == 0]
                    for z in {p[2] for p in pods}:
                        server.send(f"fill {c[0] - 3} 4 {z + 1} {c[0] + 3} 4 {z + 1} log 3")
                        server.send(f"fill {c[0] - 3} 4 {z} {c[0] + 3} 4 {z} cocoa {m}")
                    left = d.dig(pods)
                elif n == 175:
                    some = [x for x in cells if (x[0] + x[2]) % 2 == 0]
                    for x, y, z in some:
                        server.send(f"setblock {x} 4 {z} double_plant {m}")
                        server.send(f"setblock {x} 5 {z} double_plant 8")
                    left = d.dig(some)
                else:
                    server.send(f"fill {box} {lib.BLOCKS[n]} {m}")
                    left = d.dig(cells[::4] if n in MANY else cells)
                idle = 0 if left else idle + 1
                total += len(left)
                for stacks in left.values():
                    seen[label(stacks)] += 1
            with lock:
                result[f"{n}:{m} tool {tool} Fortune {level}"] = dict(seen.most_common())
                lib.write(os.path.join(out, "fortune.json"), result)
                print("fortune", n, m, tool, level, total, len(jobs), flush=True)

    run_all(work, 4)


# ---------------------------------------------------------------- maps

def ground(n):
    """What a block needs below it."""
    if n in (6, 31, 37, 38, 39, 40, 175):
        return "grass"
    if n in (59, 104, 105, 141, 142):
        return "farmland 7"
    return {115: "soul_sand", 81: "sand", 32: "sand", 111: "water"}.get(n, "stone")


def part_maps(server, out):
    """Which colour every block has on a map, how heights and depths shade it, and how fast it fills."""
    y = Yard(server)
    s, bot = server, y.bot
    result = {}
    s.send("gamerule randomTickSpeed 0")
    y.mode(1)
    s.send("tp Probe 0.5 60 0.5")
    bot.fence(4)
    time.sleep(5)
    y.hand(395, 3)
    first = bot.act(lambda: bot.use(), fences=3)
    result["made"] = [short(first, "slot", "sound", "map"), bot.slots.get(36), bot.slots]
    bot.fence(20)
    s.send("clear Probe")

    def read(number):
        s.send("save-all")
        time.sleep(2)
        path = os.path.join(s.folder, "world", "data", f"map_{number}.dat")
        with open(path, "rb") as f:
            data = lib.oracle.read_nbt(gzip.decompress(f.read()))["data"]
        data["colors"] = list(data["colors"])
        return data

    result["first"] = {k: v for k, v in read(0).items() if k != "colors"}
    lib.write(os.path.join(out, "maps.json"), result)

    # Patches of 4 x 4 of every block, on stone, in the area of map 0 (centre from the first file).
    cx, cz = result["first"]["xCenter"], result["first"]["zCenter"]
    x0, z0 = cx - 64, cz - 64
    s.send(f"tp Probe {cx} 60 {cz}")
    time.sleep(6)
    for x in range(x0, x0 + 128, 32):
        s.send(f"fill {x} 3 {z0} {x + 31} 3 {z0 + 127} stone")
    patches = {}
    states = [(n, m) for n in range(1, 198) for m in range(16) if n not in (8, 9, 10, 11, 34, 36, 90, 119)]
    bot.fence(4)
    bot.take()
    # Which states exist: the block packet gives back what was really put.
    exists = []
    for at in range(0, len(states), 40):
        part = states[at : at + 40]
        s.send(f"fill {cx - 20} 69 {cz - 10} {cx + 20} 71 {cz + 10} air")
        bot.fence()
        bot.take()
        for i, (n, m) in enumerate(part):
            # Two apart: cactus and water do not stand beside others.
            s.send(f"setblock {cx - 20 + 2 * (i % 20)} 69 {cz - 10 + 2 * (i // 20)} {ground(n)}")
            s.send(f"setblock {cx - 20 + 2 * (i % 20)} 70 {cz - 10 + 2 * (i // 20)} {lib.BLOCKS[n]} {m}")
        bot.fence(3)
        seen = {}
        for e in bot.take():
            if e["kind"] == "block":
                seen.setdefault(tuple(e["pos"]), []).append((e["id"], e["meta"]))
        for i, state in enumerate(part):
            if state in seen.get((cx - 20 + 2 * (i % 20), 70, cz - 10 + 2 * (i // 20)), [])[-1:]:
                exists.append(state)
    s.send(f"fill {cx - 20} 69 {cz - 10} {cx + 20} 71 {cz + 10} air")
    s.send("kill @e[type=!Player]")
    result["states"] = len(exists)
    print("maps states", len(exists), flush=True)

    def fill_map(number, seconds):
        s.send("clear Probe")
        bot.fence()
        bot.take()
        s.give("Probe", "slot.hotbar.0", 358, 1, number)
        bot.hold(0)
        time.sleep(seconds)
        return bot.take()

    result["colours"] = {}
    for at in range(0, len(exists), 32 * 31):
        part = exists[at : at + 32 * 31]
        for x in range(x0, x0 + 128, 32):
            s.send(f"fill {x} 4 {z0} {x + 31} 7 {z0 + 127} air")
        for i, (n, m) in enumerate(part):
            x, z = x0 + 4 * (i % 32), z0 + 4 * (i // 32)
            s.send(f"fill {x} 3 {z} {x + 3} 3 {z + 3} {ground(n)}")
            if n == 81:
                s.send(f"setblock {x + 1} 4 {z + 1} cactus {m}")
                s.send(f"setblock {x + 1} 4 {z + 3} cactus {m}")
            else:
                s.send(f"fill {x} 4 {z} {x + 3} 4 {z + 3} {lib.BLOCKS[n]} {m}")
        bot.fence(4)
        # The server walks over the columns of a map; give it time for all of them, twice.
        fill_map(0, 30)
        data = read(0)
        for i, (n, m) in enumerate(part):
            px, pz = 4 * (i % 32), 4 * (i // 32)
            result["colours"][f"{n}:{m}"] = [data["colors"][(pz + dz) * 128 + px + 1] for dz in range(4)]
        lib.write(os.path.join(out, "maps.json"), result)
    for x in range(x0, x0 + 128, 32):
        s.send(f"fill {x} 4 {z0} {x + 31} 7 {z0 + 127} air")

    # Steps: 16 columns with a step of h between two rows, water of depth d, and glass or plants over stone.
    lanes = []
    for h in range(0, 13):
        x = x0 + 4 * len(lanes)
        for row in range(0, 100, 20):
            if h:
                s.send(f"fill {x} 4 {z0 + row + 10} {x + 3} {3 + h} {z0 + row + 19} stone")
        lanes.append(["up and down", h])
    for d in range(1, 16):
        x = x0 + 4 * len(lanes)
        # Two blocks of water between walls, all with the surface at 18.
        s.send(f"fill {x} 3 {z0} {x + 3} 18 {z0 + 100} stone")
        s.send(f"fill {x + 1} {19 - d} {z0 + 2} {x + 2} 18 {z0 + 98} water")
        lanes.append(["water", d])
    x = x0 + 4 * len(lanes)
    s.send(f"fill {x} 3 {z0} {x + 3} 18 {z0 + 100} stone")
    s.send(f"fill {x + 1} 18 {z0 + 2} {x + 2} 18 {z0 + 98} lava")
    lanes.append(["lava", 1])
    bot.fence(4)
    fill_map(0, 30)
    data = read(0)
    result["lanes"] = [{"lane": lane, "columns": [[data["colors"][z * 128 + 4 * i + dx] for z in range(104)] for dx in range(4)]} for i, lane in enumerate(lanes)]
    lib.write(os.path.join(out, "maps.json"), result)
    print("maps lanes", flush=True)

    # How it fills: a new map, held still, then while walking, then not held.
    y.hand(395, 1)
    bot.fence()
    bot.take()
    began = time.monotonic()
    bot.use()
    time.sleep(14)
    events = bot.take()
    made = bot.slots.get(36)
    result["filling"] = {
        "map": made,
        "packets": [
            {"at": round(e["at"] - began, 3), "icons": e["icons"], "patch": e["patch"] and {**{k: v for k, v in e["patch"].items() if k != "data"}, "filled": sum(v > 3 for v in e["patch"]["data"])}}
            for e in events if e["kind"] == "map"
        ],
    }
    number = made["damage"]
    data = read(number)
    result["reach"] = {"center": [data["xCenter"], data["zCenter"]], "player": bot.place, "rows": ["".join("#" if v > 3 else "." for v in data["colors"][z * 128 : z * 128 + 128]) for z in range(128)]}
    lib.write(os.path.join(out, "maps.json"), result)
    # How soon a change of the land shows: the packets after a wide floor of gold, then of iron while the map is put away.
    for held, floor in ((True, "gold_block"), (False, "iron_block")):
        if not held:
            bot.hold(5)
            bot.fence()
        bot.take()
        changed = time.monotonic()
        for x in range(x0, x0 + 128, 32):
            s.send(f"fill {x} 3 {z0} {x + 31} 3 {z0 + 127} {floor}")
        time.sleep(4)
        quiet = [e for e in bot.take() if e["kind"] == "map"]
        if not held:
            bot.hold(0)
            changed = time.monotonic()
            time.sleep(4)
            quiet = quiet + [{"at": changed, "icons": "held again", "patch": None}] + [e for e in bot.take() if e["kind"] == "map"]
        wanted = 30 if held else 6
        result.setdefault("changes", []).append([
            [round(e["at"] - changed, 3), e["icons"], e["patch"] and [e["patch"]["x"], e["patch"]["columns"], e["patch"]["z"], e["patch"]["rows"]],
             e["patch"] and [e["patch"]["x"] + c for c in range(e["patch"]["columns"]) if e["patch"]["data"][c] >> 2 == wanted]]
            for e in quiet
        ])
        lib.write(os.path.join(out, "maps.json"), result)
    # The arrow: where the player stands and looks.
    arrows = []
    for px, pz, yaw in [(0.5, 0.5, 11.25 * i - 180) for i in range(33)] + [(v, -v, 0) for v in (0, 0.2, 0.3, 1, 10.1, 10.3, 30.6, 62.9, 63, 63.5, 64, 64.5, 70, 127, 128, 200, 319, 320, 321, 400)] + [(-v, v, 0) for v in (0.2, 0.3, 10.1, 10.3, 63, 63.5, 64, 64.5, 65, 200, 320, 321)]:
        s.send(f"tp Probe {cx + px} 60 {cz + pz} {yaw} 0")
        bot.fence(3)
        bot.take()
        time.sleep(0.6)
        seen = [e["icons"] for e in bot.take() if e["kind"] == "map"]
        arrows.append([px, pz, yaw, seen[-1] if seen else None])
    result["arrows"] = arrows
    lib.write(os.path.join(out, "maps.json"), result)
    s.send(f"tp Probe {cx + 0.5} 60 {cz + 0.5}")
    bot.fence(4)
    for spot in ((cx + 40.5, cz + 0.5), (cx + 300.5, cz + 0.5), (cx - 63.5, cz - 63.5)):
        y.hand(395, 1)
        s.send(f"tp Probe {spot[0]} 60 {spot[1]}")
        bot.fence(4)
        time.sleep(4)
        bot.use()
        time.sleep(10)
        made = bot.slots.get(36)
        data = read(made["damage"])
        result.setdefault("others", []).append({"spot": spot, "map": made, **{k: v for k, v in data.items() if k != "colors"}, "rows": ["".join("#" if v > 3 else "." for v in data["colors"][z * 128 : z * 128 + 128]) for z in range(128)]})
        lib.write(os.path.join(out, "maps.json"), result)
    y.mode(0)


def part_rest(server, out):
    """Colours of blocks that need a neighbour or a second half, each alone on grass."""
    y = Yard(server)
    s, bot = server, y.bot
    s.send("gamerule randomTickSpeed 0")
    y.mode(1)
    s.send("tp Probe 0.5 60 0.5")
    bot.fence(4)
    time.sleep(5)
    things = {
        "70:0": [(0, 4, 0, "stone_pressure_plate 0")], "72:0": [(0, 4, 0, "wooden_pressure_plate 0")],
        "39:0": [(0, 3, 0, "mycelium"), (0, 4, 0, "brown_mushroom")], "40:0": [(0, 3, 0, "mycelium"), (0, 4, 0, "red_mushroom")],
        "83:0": [(0, 3, 1, "water"), (0, 4, 0, "reeds")], "127:0": [(0, 4, 1, "log 3"), (0, 4, 0, "cocoa 0")],
        "106:1": [(0, 4, 1, "stone"), (0, 4, 0, "vine 1")], "65:2": [(0, 4, 1, "stone"), (0, 4, 0, "ladder 2")],
        "26:0": [(0, 4, 0, "bed 0"), (0, 4, 1, "bed 8")], "92:0": [(0, 4, 0, "cake")], "140:0": [(0, 4, 0, "flower_pot")],
        "144:1": [(0, 4, 0, "skull 1")], "55:0": [(0, 4, 0, "redstone_wire")], "78:0": [(0, 4, 0, "snow_layer")],
        "63:0": [(0, 4, 0, "standing_sign")], "119:0": [(0, 4, 0, "end_portal")], "90:1": [(0, 4, 0, "portal 1")], "34:1": [(0, 4, 0, "piston_head 1")],
    }
    for number, name in ((64, "wooden_door"), (71, "iron_door"), (193, "spruce_door"), (194, "birch_door"), (195, "jungle_door"), (196, "acacia_door"), (197, "dark_oak_door")):
        things[f"{number}:8"] = [(0, 4, 0, f"{name} 0"), (0, 5, 0, f"{name} 8")]
    for meta in range(6):
        things[f"175:8 on {meta}"] = [(0, 4, 0, f"double_plant {meta}"), (0, 5, 0, "double_plant 8")]
    for i, blocks in enumerate(things.values()):
        x, z = -40 + 4 * (i % 20), -40 + 6 * (i // 20)
        for dx, yy, dz, block in blocks:
            s.send(f"setblock {x + dx} {yy} {z + dz} {block}")
    bot.fence(3)
    y.hand(395, 1)
    bot.fence()
    bot.use()
    time.sleep(5)
    s.send("save-all")
    time.sleep(2)
    with open(os.path.join(s.folder, "world", "data", "map_0.dat"), "rb") as f:
        colours = lib.oracle.read_nbt(gzip.decompress(f.read()))["data"]["colors"]
    found = {}
    for i, name in enumerate(things):
        x, z = -40 + 4 * (i % 20), -40 + 6 * (i // 20)
        at = (z + 64) * 128 + x + 64
        found[name] = {"colour": colours[at] >> 2, "shade": colours[at] & 3, "stands": s.ask(f"blockdata {x} {things[name][-1][1]} {z} {{}}", f"testforblock {x} {max(b[1] for b in things[name])} {z} air")}
    lib.write(os.path.join(out, "rest.json"), found)
    print(found, flush=True)


PARTS = {
    "rest": part_rest,
    "blocks": part_blocks, "maps": part_maps, "armour": part_armour, "weapons": part_weapons,
    "looting": part_looting, "drops": part_drops, "fortune": part_fortune,
}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--parts", nargs="+", choices=list(PARTS), default=list(PARTS))
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    random.seed(1)
    failed = []
    for i, part in enumerate(args.parts):
        began = time.time()
        server = lib.start(args.work, part, 25600 + list(PARTS).index(part), difficulty=0 if part in ("drops", "fortune") else 2)
        try:
            PARTS[part](server, args.out)
        except (Exception, SystemExit) as error:
            import traceback

            traceback.print_exc()
            failed.append(f"{part}: {error!r}")
        finally:
            server.stop()
            shutil.copy(os.path.join(server.folder, "server.log"), os.path.join(args.out, part + "-server.log"))
        print(part, "took", round(time.time() - began), "s", flush=True)
    if failed:
        raise SystemExit("\n".join(failed))


if __name__ == "__main__":
    main()
