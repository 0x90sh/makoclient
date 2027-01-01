#!/usr/bin/env python3
"""Asks the real 1.21.11 server what a right click does to a block.

It starts the server (as tools/worldgen-oracle does, no game code is read), joins as two players and clicks with
one of them: Use Item On or Use Item with a given stack on a given block. What everybody is sent until the server
has answered, and a few ticks longer, is written down: changed blocks, sounds, events, things thrown out, the
stacks left in the inventory. The other player shows what bystanders get.

    python3 tools/server-probe/hands.py --work DIR --out FILE --part tools --shard 0/4

`--part` names a function below. One line of JSON per click that did something; the last line counts the others.
Cells are counted from the clicked block. Packets: Minecraft Wiki, "Java Edition protocol/Packets".
"""
import argparse
import importlib.util
import json
import os
import random
import re
import shutil
import struct
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, "..", path))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


lan = load("lan_guest", "lan-guest.py")
oracle = load("oracle", "worldgen-oracle/oracle.py")

PORT = 25599
X, Y, Z = 0, 100, 2
DOWN, UP, NORTH, SOUTH, WEST, EAST = range(6)
# Where a face is hit when nothing else is said.
CURSOR = {DOWN: (0.5, 0, 0.5), UP: (0.5, 1, 0.5), NORTH: (0.5, 0.75, 0), SOUTH: (0.5, 0.75, 1), WEST: (0, 0.75, 0.5), EAST: (1, 0.75, 0.5)}
# From three blocks away and 1.62 above the floor this looks at the middle of the floor below the clicked block.
PITCH = 28.37
# The same from the lower eyes of a player who sneaks.
SNEAK_PITCH = 22.95
QUIET = {
    0x2B, 0x6F, 0x2F, 0x2C, 0x25, 0x0B, 0x0C, 0x0D, 0x44, 0x43, 0x33, 0x34, 0x35, 0x36, 0x23, 0x51, 0x5C, 0x66, 0x65, 0x81,
    0x82, 0x4C, 0x7D, 0x7E, 0x48, 0x49, 0x4A, 0x80, 0x00, 0x21,
}


def signed(value, bits):
    value &= (1 << bits) - 1
    return value - (1 << bits) if value >> (bits - 1) else value


def unpack_place(value):
    return [signed(value >> 38, 26) - X, signed(value, 12) - Y, signed(value >> 12, 26) - Z]


def pack_place(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | y & 0xFFF)


def small_vector(data, i):
    """The velocity of Spawn Entity (the same form as LpVec3 of mako-protocol)."""
    if data[i] == 0:
        return [0.0, 0.0, 0.0], i + 1
    packed = data[i] | data[i + 1] << 8 | struct.unpack(">I", data[i + 2 : i + 6])[0] << 16
    scale, end = data[i] & 3, i + 6
    if data[i] & 4:
        more, end = lan.read_varint(data, end)
        scale |= more << 2
    return [round((min(packed >> shift & 0x7FFF, 32766) * 2 / 32766 - 1) * scale, 5) for shift in (3, 18, 33)], end


class Names:
    def __init__(self, reports):
        with open(os.path.join(reports, "blocks.json")) as f:
            self.blocks = json.load(f)
        with open(os.path.join(reports, "registries.json")) as f:
            registries = json.load(f)
        self.states = {}
        for name, block in self.blocks.items():
            for state in block["states"]:
                given = state.get("properties", {})
                inner = ",".join(f"{key}={given[key]}" for key in sorted(given))
                self.states[state["id"]] = name[10:] + (f"[{inner}]" if inner else "")
                if state.get("default"):
                    block["default"] = self.states[state["id"]]
        self.of = {
            kind: {entry["protocol_id"]: name[10:] for name, entry in registries[f"minecraft:{kind}"]["entries"].items()}
            for kind in ("sound_event", "entity_type", "menu", "block", "particle_type", "item")
        }

    def sound(self, body, i):
        number, i = lan.read_varint(body, i)
        if number:
            return self.of["sound_event"].get(number - 1, str(number)), i
        name, i = lan.read_string(body, i)
        return name, i + (5 if body[i] else 1)

    def read(self, number, body):
        """A packet as a short list, or None for those that say nothing about a click."""
        if number in QUIET:
            return None
        if number == 0x08:
            state, _ = lan.read_varint(body, 8)
            return ["block", unpack_place(struct.unpack(">Q", body[:8])[0]), self.states[state]]
        if number == 0x52:
            place = struct.unpack(">Q", body[:8])[0]
            cx, cz, cy = signed(place >> 42, 22), signed(place >> 20, 22), signed(place, 20)
            count, i = lan.read_varint(body, 8)
            cells = []
            for _ in range(count):
                value = shift = 0
                while True:
                    byte = body[i]
                    i += 1
                    value |= (byte & 0x7F) << shift
                    shift += 7
                    if not byte & 0x80:
                        break
                at = [cx * 16 + (value >> 8 & 15) - X, cy * 16 + (value & 15) - Y, cz * 16 + (value >> 4 & 15) - Z]
                cells.append([at, self.states[value >> 12]])
            return ["blocks", cells]
        if number == 0x06:
            return ["data", unpack_place(struct.unpack(">Q", body[:8])[0]), nbt_of(body, lan.read_varint(body, 8)[1])]
        if number == 0x07:
            return ["block_event", unpack_place(struct.unpack(">Q", body[:8])[0]), body[8], body[9], self.of["block"][lan.read_varint(body, 10)[0]]]
        if number == 0x2D:
            event, place, data, everywhere = struct.unpack(">iQi?", body)
            return ["event", event, unpack_place(place), data]
        if number == 0x73:
            name, i = self.sound(body, 0)
            source, i = lan.read_varint(body, i)
            x, y, z, volume, pitch = struct.unpack(">iiiff", body[i : i + 20])
            return ["sound", name, source, [x / 8 - X, y / 8 - Y, z / 8 - Z], round(volume, 5), round(pitch, 5)]
        if number == 0x72:
            name, i = self.sound(body, 0)
            source, i = lan.read_varint(body, i)
            entity, i = lan.read_varint(body, i)
            return ["entity_sound", name, source, *(round(v, 5) for v in struct.unpack(">ff", body[i : i + 8]))]
        if number == 0x01:
            i = lan.read_varint(body, 0)[1] + 16
            kind, i = lan.read_varint(body, i)
            x, y, z = struct.unpack(">ddd", body[i : i + 24])
            speed, _ = small_vector(body, i + 24)
            return ["spawn", self.of["entity_type"][kind], [round(x - X, 4), round(y - Y, 4), round(z - Z, 4)], speed]
        if number == 0x2E:
            x, y, z, dx, dy, dz, speed, count = struct.unpack(">dddffffi", body[2:46])
            kind = self.of["particle_type"].get(lan.read_varint(body, 46)[0])
            return ["particles", kind, [round(x - X, 4), round(y - Y, 4), round(z - Z, 4)], [round(v, 4) for v in (dx, dy, dz)], round(speed, 4), count]
        if number == 0x24:
            x, y, z, radius, count = struct.unpack(">dddfi", body[:32])
            return ["explosion", [x - X, y - Y, z - Z], radius, count]
        if number == 0x39:
            window, i = lan.read_varint(body, 0)
            return ["window", self.of["menu"][lan.read_varint(body, i)[0]], window]
        if number == 0x77:
            return ["text", nbt_of(body, 0), body[-1]]
        if number == 0x04:
            return ["ack", lan.read_varint(body, 0)[0]]
        if number == 0x14:
            window, i = lan.read_varint(body, 0)
            _, i = lan.read_varint(body, i)
            return ["slot", window, struct.unpack(">h", body[i : i + 2])[0], self.stack(body, i + 2)]
        if number == 0x6A:
            slot, i = lan.read_varint(body, 0)
            return ["own_slot", slot, self.stack(body, i)]
        if number == 0x12:
            return ["all_slots"]
        if number == 0x02:
            return ["swing", body[-1]]
        known = {0x64: "equipment", 0x61: "entity_data", 0x63: "motion", 0x4B: "remove", 0x3A: "sign", 0x38: "book", 0x26: "game_event", 0x16: "cooldown", 0x7B: "teleport", 0x69: "passengers", 0x19: "damage", 0x46: "position", 0x3E: "abilities", 0x5E: "cursor", 0x22: "entity_event", 0x67: "held"}
        if number in (0x3A, 0x26):
            return [known[number], body.hex()]
        return [known.get(number, hex(number))]

    def stack(self, body, i):
        count, i = lan.read_varint(body, i)
        return [count, self.of["item"].get(lan.read_varint(body, i)[0])] if count else [0]


def nbt_of(body, i):
    return lan.nbt(body, i + 1, body[i])[0] if body[i] else None


class Player:
    def __init__(self, name, number):
        self.guest = lan.Guest(("127.0.0.1", PORT), {"events": []})
        self.packets, self.heard = [], threading.Condition()
        self.sequence, self.gone = 0, None
        self.guest.send(0x00, lan.varint(lan.PROTOCOL) + lan.string("127.0.0.1") + struct.pack(">H", PORT) + lan.varint(2))
        self.guest.send(0x00, lan.string(name) + bytes.fromhex(f"0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c{number:02x}"))
        threading.Thread(target=self.listen, daemon=True).start()
        end = time.monotonic() + 60
        while self.guest.state != "play" and time.monotonic() < end:
            time.sleep(0.05)
        time.sleep(1)
        self.guest.send(0x2B)

    def listen(self):
        guest = self.guest
        try:
            while True:
                found = guest.read(1)
                if not found:
                    continue
                number, body = found
                if guest.state == "login":
                    lan.in_login(guest, {}, None, None, number, body)
                elif guest.state == "configuration":
                    lan.in_configuration(guest, number, body)
                else:
                    if number == 0x39:
                        guest.send(0x12, lan.varint(lan.read_varint(body, 0)[0]))
                    if number == 0x20:
                        self.gone = body.hex()
                    lan.in_play(guest, number, body)
                    with self.heard:
                        self.packets.append((number, body))
                        self.heard.notify_all()
        except lan.Closed:
            self.gone = self.gone or "closed"
            with self.heard:
                self.heard.notify_all()

    def wait(self, start, test, seconds=10):
        """The place in the list after the first packet since `start` that `test` takes."""
        end = time.monotonic() + seconds
        i = start
        with self.heard:
            while True:
                while i < len(self.packets):
                    i += 1
                    if test(*self.packets[i - 1]):
                        return i
                if self.gone:
                    raise SystemExit(f"a player is gone: {self.gone}")
                left = end - time.monotonic()
                if left <= 0:
                    return None
                self.heard.wait(left)

    def next(self):
        self.sequence += 1
        return lan.varint(self.sequence)

    def use_on(self, hand, place, face, cursor, inside):
        self.guest.send(0x3F, lan.varint(hand) + pack_place(*place) + lan.varint(face) + struct.pack(">fff", *cursor) + bytes([inside, 0]) + self.next())

    def use(self, hand, yaw, pitch):
        self.guest.send(0x40, lan.varint(hand) + self.next() + struct.pack(">ff", yaw, pitch))

    def use_entity(self, hand, entity):
        self.guest.send(0x19, lan.varint(entity) + lan.varint(0) + lan.varint(hand) + b"\x00")

    def hit(self, place, face):
        self.guest.send(0x28, lan.varint(0) + pack_place(*place) + bytes([face]) + self.next())


class Probe:
    def __init__(self, server, names, out, shard):
        self.server, self.names, self.out = server, names, out
        self.marks = self.asked = self.clicks = self.silent = 0
        self.shard, self.turn, self.world = shard, 0, None
        self.a, self.b = Player("Alice", 1), Player("Bob", 2)

    def console(self, *commands):
        if commands:
            self.server.proc.stdin.write("\n".join(commands) + "\n")
            self.server.proc.stdin.flush()

    def drain(self):
        while not self.server.lines.empty():
            self.server.lines.get()

    def ask(self, *commands):
        """What the console prints for these commands."""
        self.drain()
        self.asked += 1
        end = f"end-{self.asked}-"
        self.console(*commands, f"say {end}")
        lines, stop = [], time.time() + 20
        while time.time() < stop:
            try:
                line = self.server.lines.get(timeout=1)
            except Exception:
                continue
            if end in line:
                return lines
            lines.append(line.split("]: ", 1)[-1].strip())
        return lines + ["no end"]

    def settle(self, a, b):
        """Lets the server run until everything sent before has reached both players."""
        self.marks += 1
        mark = f"mark-{self.marks}-".encode()
        self.console(f'tellraw @a "mark-{self.marks}-"')
        test = lambda number, body: number == 0x77 and mark in body
        ends = self.a.wait(a, test), self.b.wait(b, test)
        if None in ends:
            raise SystemExit("the server does not answer")
        return ends

    def read(self, player, start, end):
        found = [self.names.read(number, body) for number, body in player.packets[start:end]]
        return [packet for packet in found if packet and not (packet[0] == "text" and "mark-" in str(packet[1]))]

    def within(self, command):
        return f"execute in {self.world} run {command}" if self.world else command

    def newest(self):
        """The entity that appeared last."""
        found = [body for number, body in self.a.packets if number == 0x01]
        return lan.read_varint(found[-1], 0)[0] if found else 0

    def move(self, *commands):
        """Lets both players arrive where the commands put them."""
        self.console(*commands)
        for _ in range(20):
            self.settle(0, 0)
        time.sleep(1)

    def click(self, case):
        """`case`: `blocks` by cell, `at` (the clicked cell), `item`, `off`, `hand`, `face`, `cursor`, `how` (on, item, both, hit, entity), `mode`, `yaw`,
        `pitch`, `sneak`, `before` and `after` (commands), `ticks` to wait, `ask` (commands whose answers are kept)."""
        self.turn += 1
        if self.turn % self.shard[1] != self.shard[0]:
            return None
        self.clicks += 1
        a, b = self.a, self.b
        with a.heard:
            a.packets.clear()
        with b.heard:
            b.packets.clear()
        mode = case.get("mode", "survival")
        setup = [
            "kill @e[type=!player]", self.within("fill -9 100 -8 9 104 11 air strict"),
            self.within(f"fill -1 {Y - 1} {Z - 1} 1 {Y - 1} {Z + 1} bedrock strict"), "clear Alice",
        ]
        if mode != getattr(self, "mode", None):
            setup.insert(0, f"gamemode {mode} Alice")
            self.mode = mode
        for cell, state in {"0 -1 0": "grass_block", **case.get("blocks", {})}.items():
            dx, dy, dz = map(int, cell.split())
            setup.append(self.within(f"setblock {X + dx} {Y + dy} {Z + dz} {state} strict"))
        if case.get("item"):
            setup.append(f"item replace entity Alice weapon.mainhand with {case['item']}")
        if case.get("off"):
            setup.append(f"item replace entity Alice weapon.offhand with {case['off']}")
        self.console(*setup, *case.get("before", []))
        if case.get("sneak"):
            a.guest.send(0x2A, bytes([0x20]))
        at_a, at_b = self.settle(*self.settle(0, 0))
        place = tuple(map(sum, zip((X, Y, Z), case.get("at", (0, 0, 0)))))
        hand, how, face = case.get("hand", 0), case.get("how", "on"), case.get("face", UP)
        for _ in range(case.get("times", 1)):
            if how in ("on", "both"):
                a.use_on(hand, place, face, case.get("cursor", CURSOR[face]), case.get("inside", False))
            if how in ("item", "both"):
                a.use(hand, case.get("yaw", 0.0), case.get("pitch", SNEAK_PITCH if case.get("sneak") else PITCH))
            if how == "hit":
                a.hit(place, face)
            if how == "entity":
                a.use_entity(hand, self.newest())
        last = a.sequence
        answered = at_a if how == "entity" else a.wait(at_a, lambda number, body: number == 0x04 and lan.read_varint(body, 0)[0] >= last, 5)
        end_a, end_b = self.settle(answered or at_a, at_b)
        now_a, now_b = self.read(a, at_a, end_a), self.read(b, at_b, end_b)
        entry = {"case": {key: value for key, value in case.items() if key not in ("before", "after")}}
        if not answered:
            entry["no_answer"] = True
        for name, packets in (("own", now_a), ("others", now_b)):
            if packets:
                entry[name] = packets
        kinds = {packet[0] for packet in now_a + now_b}
        if kinds & {"slot", "own_slot", "all_slots"} or case.get("items"):
            entry["items"] = self.ask("data get entity Alice Inventory", "data get entity Alice equipment")
        if "spawn" in kinds:
            entry["entities"] = self.ask("execute as @e[type=!player] run data get entity @s")
        later = case.get("ticks", 0)
        if later:
            entry["later"] = []
            for tick in range(later):
                next_a, next_b = self.settle(end_a, end_b)
                found = self.read(b, end_b, next_b)
                own = [packet for packet in self.read(a, end_a, next_a) if packet not in found]
                if found or own:
                    entry["later"].append([tick + 1, found, own])
                end_a, end_b = next_a, next_b
        if case.get("ask"):
            entry["answers"] = self.ask(*case["ask"])
        if case.get("after"):
            self.console(*case["after"])
        if case.get("sneak"):
            a.guest.send(0x2A, bytes([0]))
        quiet = all(packet[0] in ("ack", "block", "swing") for packet in now_a) and not [p for p in now_b if p[0] not in ("swing", "equipment")]
        # The server sends the clicked cell and the one beside it again, whatever happens.
        asked = {cell: state for cell, state in case.get("blocks", {}).items()}
        for packet in now_a:
            if packet[0] == "block":
                before = asked.get(" ".join(map(str, packet[1])), None)
                here = packet[2] if packet[2] not in ("air", "bedrock") else None
                if (before or "").split("[")[0].replace("minecraft:", "") != (here or "").split("[")[0]:
                    quiet = False
        if quiet and not case.get("keep") and not entry.get("later") and answered:
            self.silent += 1
        else:
            self.out.write(json.dumps(entry, separators=(",", ":")) + "\n")
            self.out.flush()
        return entry


# ---------------------------------------------------------------- what is asked

PARTS = {}
AXE, HOE, SHOVEL, SHEARS, FLINT = "iron_axe", "iron_hoe", "iron_shovel", "shears", "flint_and_steel"
TOOLS = [AXE, HOE, SHOVEL, SHEARS, FLINT, "fire_charge 3", "honeycomb 3"]
HELD = [
    None, "stone 3", "stick 3", "glass_bottle 3", "bucket 3", "water_bucket", "lava_bucket", "powder_snow_bucket",
    'potion[potion_contents={potion:"minecraft:water"}]', "lily_pad 3", "cod_bucket", "candle 3", "glowstone 3", "poppy 3", "bread 3",
    "music_disc_cat", "writable_book", "ender_eye 3", "ink_sac 3", "redstone 3", "compass",
]
FLUIDS = ["bucket 3", "water_bucket", "lava_bucket", "glass_bottle 3", "powder_snow_bucket"]


def all_blocks(probe):
    return [name[10:] for name in probe.names.blocks]


def part(function):
    PARTS[function.__name__] = function
    return function


def states(probe, name):
    return [probe.names.states[state["id"]] for state in probe.names.blocks[f"minecraft:{name}"]["states"]]


@part
def tools(probe):
    probe.ask("tick freeze")
    for item in TOOLS:
        for block in all_blocks(probe):
            probe.click({"blocks": {"0 0 0": block}, "item": item})


@part
def held(probe):
    for item in HELD:
        for block in all_blocks(probe):
            probe.click({"blocks": {"0 0 0": block}, "item": item})


@part
def fluids(probe):
    probe.ask("tick freeze")
    for item in FLUIDS:
        for block in all_blocks(probe):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item"})


@part
def each_state(probe):
    """Every state of the blocks a tool changes."""
    probe.ask("tick freeze")
    asked = [
        (r"_log$|_wood$|_stem$|_hyphae$|bamboo_block$", [AXE]), ("copper|lightning_rod", [AXE, "honeycomb 3"]),
        ("campfire$", [SHOVEL, FLINT, "fire_charge 3"]), ("candle$|candle_cake$", [None, FLINT, "fire_charge 3"]),
        ("^(kelp|cave_vines|weeping_vines|twisting_vines)$", [SHEARS]), ("^(beehive|bee_nest)$", [SHEARS, "glass_bottle 3"]),
        ("^(grass_block|podzol|mycelium|farmland)$", [HOE, SHOVEL]),
    ]
    for pattern, items in asked:
        for name in all_blocks(probe):
            if not re.search(pattern, name) or name.startswith("stripped_") or name.endswith("_ore"):
                continue
            for item in items:
                for state in states(probe, name):
                    probe.click({"blocks": {"0 0 0": state}, "item": item})


@part
def answers(probe):
    """Blocks that answer a click by themselves: every state (at most 64) with an empty hand and a stone."""
    names = [
        "repeater", "comparator", "note_block", "daylight_detector", "redstone_wire", "jukebox", "lectern", "dragon_egg", "sweet_berry_bush",
        "composter", "cake", "respawn_anchor", "lever", "stone_button", "oak_button", "oak_door", "oak_trapdoor",
        "oak_fence_gate", "copper_door", "copper_trapdoor", "decorated_pot", "copper_golem_statue", "end_portal_frame", "tnt", "glow_lichen",
    ]
    choose = random.Random(774)
    for name in names:
        chosen = states(probe, name)
        if len(chosen) > 64:
            chosen = choose.sample(chosen, 64)
        for state in chosen:
            for item in (None, "stone 3"):
                probe.click({"blocks": {"0 0 0": state}, "item": item, "keep": True, "ticks": 2})
    for name in ("cave_vines", "cave_vines_plant"):
        for state in states(probe, name):
            for item in (None, "stone 3"):
                probe.click({"blocks": {"0 0 0": state, "0 1 0": "stone"}, "item": item, "face": NORTH, "keep": True, "ticks": 2})
    for state in states(probe, "bell"):
        for face in range(6):
            for height in (0.3, 0.8, 0.81, 0.8124, 0.8125, 0.82, 0.9):
                cursor = list(CURSOR[face])
                cursor[1] = cursor[1] if face < 2 else height
                probe.click({"blocks": {"0 0 0": state}, "item": "stone 3", "face": face, "cursor": cursor, "ticks": 2, "keep": True})
    for name in ("oak_shelf", "chiseled_bookshelf"):
        for face in range(6):
            for item in (None, "stone 3", "book 3"):
                probe.click({"blocks": {"0 0 0": name}, "item": item, "face": face, "keep": True})
    for above in ("air", "stone", "glass", "torch", "oak_slab[type=top]", "white_wool", "skeleton_skull", "creeper_head", "player_head", "water", "short_grass"):
        probe.click({"blocks": {"0 0 0": "note_block", "0 1 0": above}, "item": None, "ticks": 2, "keep": True})
        probe.click({"blocks": {"0 0 0": "note_block[note=5]", "0 1 0": above}, "item": None, "how": "hit", "ticks": 2, "keep": True})
    for head in ("skeleton_skull 3", "creeper_head 3", "player_head 3", "stone 3"):
        for face in (UP, NORTH):
            probe.click({"blocks": {"0 0 0": "note_block"}, "item": head, "face": face, "ticks": 2, "keep": True})
    for instrument in ("harp", "basedrum", "snare", "hat", "bass", "flute", "bell", "guitar", "chime", "xylophone", "iron_xylophone", "cow_bell", "didgeridoo", "bit", "banjo", "pling", "zombie", "skeleton", "creeper", "dragon", "wither_skeleton", "piglin", "custom_head"):
        for note in (0, 12):
            probe.click({"blocks": {"0 0 0": f"note_block[instrument={instrument},note={note}]"}, "item": None, "ticks": 2, "keep": True})


@part
def sneaking(probe):
    """The same clicks with the sneak key, in the other game modes and with the other hand."""
    pairs = [
        (AXE, "oak_log"), (HOE, "grass_block"), (SHOVEL, "grass_block"), (SHOVEL, "campfire"), (SHEARS, "pumpkin"), (SHEARS, "beehive[honey_level=5]"),
        ("honeycomb 3", "copper_block"), (AXE, "waxed_copper_block"), (AXE, "exposed_copper"), (FLINT, "stone"), ("fire_charge 3", "stone"),
        (FLINT, "campfire[lit=false]"), (FLINT, "candle"), (FLINT, "tnt"), ("glass_bottle 3", "beehive[honey_level=5]"), ("water_bucket", "stone"),
        ("powder_snow_bucket", "stone"), ("bucket", "water"), ("bucket 3", "lava"), ("bucket 3", "powder_snow"), ("lava_bucket", "stone"),
        ("glass_bottle 3", "water"), ("cod_bucket", "stone"), ("lily_pad 3", "water"), ("glass_bottle", "water"), ("glass_bottle", "beehive[honey_level=5]"),
        *((item, block) for block in (
            "note_block", "repeater", "comparator", "daylight_detector", "redstone_wire", "lectern", "jukebox", "sweet_berry_bush[age=3]",
            "cave_vines[berries=true]", "oak_door", "anvil", "loom", "enchanting_table", "dispenser", "ender_chest", "beacon", "flower_pot",
            "candle[lit=true]", "potted_poppy", "oak_trapdoor", "barrel", "bell",
        ) for item in (None, "stone 3")),
    ]
    for item, block in pairs:
        how = "both" if item and re.search("bucket|bottle|lily", item) and "beehive" not in block else "on"
        case = {"blocks": {"0 0 0": block}, "item": item, "how": how, "keep": True, "ticks": 1}
        for more in ({}, {"sneak": True}, {"mode": "creative"}, {"mode": "adventure"}, {"mode": "spectator"}, {"mode": "creative", "sneak": True}):
            probe.click({**case, **more})
        if item:
            probe.click({**case, "item": None, "off": item, "hand": 1})
            probe.click({**case, "item": "stick", "off": item, "hand": 1})
            probe.click({**case, "item": None, "off": item, "hand": 1, "sneak": True})
    for off in ("shield", "stone", "totem_of_undying"):
        for item, block in ((AXE, "oak_log"), (AXE, "oxidized_copper"), (HOE, "dirt"), (SHOVEL, "dirt"), (SHEARS, "pumpkin")):
            for sneak in (False, True):
                probe.click({"blocks": {"0 0 0": block}, "item": item, "off": off, "sneak": sneak, "keep": True})
    for name, most in (("iron_axe", 250), ("iron_hoe", 250), ("iron_shovel", 250), ("shears", 238), ("flint_and_steel", 64)):
        block = {"iron_axe": "oak_log", "shears": "pumpkin", "flint_and_steel": "stone"}.get(name, "grass_block")
        for damage in (most - 2, most - 1):
            probe.click({"blocks": {"0 0 0": block}, "item": f"{name}[damage={damage}]", "keep": True})


@part
def places(probe):
    """Which face is clicked, what is above the block, and where fire can stand."""
    for item in (HOE, SHOVEL):
        for block in ("grass_block", "dirt", "dirt_path", "coarse_dirt", "rooted_dirt", "podzol", "mycelium", "farmland", "mud", "campfire"):
            for face in range(6):
                probe.click({"blocks": {"0 0 0": block}, "item": item, "face": face, "keep": True})
            for above in ("stone", "short_grass", "snow", "water", "torch", "oak_slab[type=top]", "glass", "cave_air", "light", "moss_carpet", "chest", "oak_leaves", "fire", "structure_void"):
                probe.click({"blocks": {"0 0 0": block, "0 1 0": above}, "item": item, "keep": True})
    for name in ("wooden", "stone", "golden", "copper", "diamond", "netherite"):
        for tool, block in (("axe", "oak_log"), ("hoe", "dirt"), ("shovel", "dirt")):
            probe.click({"blocks": {"0 0 0": block}, "item": f"{name}_{tool}", "keep": True})
    for block, item in (("pumpkin", SHEARS), ("rooted_dirt", HOE)):
        for face in range(6):
            for yaw in (0, 50, 90, 180, 270):
                probe.console(f"tp Alice 0.5 100 -0.5 {yaw} 30")
                probe.settle(0, 0)
                probe.click({"blocks": {"0 0 0": block}, "item": item, "face": face, "yaw": yaw, "keep": True})
    probe.move("tp Alice 0.5 100 -0.5 0 0")
    for item in (FLINT, "fire_charge 3"):
        for block in ("stone", "oak_planks", "soul_sand", "soul_soil", "netherrack", "glass", "oak_slab", "oak_slab[type=top]", "oak_leaves", "white_wool", "ice", "sand", "magma_block", "bedrock", "oak_fence", "chest", "oak_log", "farmland", "dirt_path", "cactus", "hay_block"):
            for face in range(6):
                probe.click({"blocks": {"0 0 0": block}, "item": item, "face": face, "keep": True, "ticks": 3})
                if face != UP:
                    probe.click({"blocks": {"0 1 0": block, "0 0 0": "air"}, "item": item, "face": face, "at": [0, 1, 0], "keep": True, "ticks": 3})
        for beside in ("water", "water[level=3]", "lava", "short_grass", "snow", "torch", "fire", "cave_air", "oak_slab", "light", "vine[south=true]", "powder_snow", "structure_void", "seagrass"):
            probe.click({"blocks": {"0 0 0": "stone", "0 1 0": beside}, "item": item, "keep": True})
        for block in ("short_grass", "fern", "dead_bush", "snow", "snow[layers=3]", "vine[north=true]", "fire", "soul_fire", "torch", "water", "glow_lichen[down=true]", "crimson_roots"):
            for face in (UP, NORTH):
                probe.click({"blocks": {"0 0 0": block}, "item": item, "face": face, "keep": True})
        for around in ({"1 1 0": "oak_planks"}, {"-1 1 0": "oak_planks"}, {"0 1 1": "oak_planks"}, {"0 1 -1": "oak_planks"}, {"0 2 0": "oak_planks"}, {"1 1 0": "oak_planks", "0 2 0": "oak_planks"}):
            for base in ("stone", "glass", "oak_planks", "oak_slab", "soul_sand"):
                probe.click({"blocks": {"0 0 0": base, **around}, "item": item, "keep": True})
    for pair in (("waxed_copper_chest[facing=north,type=left]", "waxed_copper_chest[facing=north,type=right]"), ("copper_chest[facing=north,type=left]", "copper_chest[facing=north,type=right]"), ("exposed_copper_chest[facing=north,type=left]", "exposed_copper_chest[facing=north,type=right]")):
        for item in (AXE, "honeycomb 3"):
            for sneak in (False, True):
                probe.click({"blocks": {"0 0 0": pair[0], "1 0 0": pair[1]}, "item": item, "sneak": sneak, "keep": True})
                probe.click({"blocks": {"0 0 0": pair[0], "-1 0 0": pair[1]}, "item": item, "sneak": sneak, "keep": True})
    for kind in ("waxed_copper_door", "copper_door", "exposed_copper_door"):
        for item in (AXE, "honeycomb 3"):
            probe.click({"blocks": {"0 0 0": f"{kind}[half=lower]", "0 1 0": f"{kind}[half=upper]"}, "item": item, "keep": True, "sneak": True})
            probe.click({"blocks": {"0 -1 0": f"{kind}[half=lower]", "0 0 0": f"{kind}[half=upper]"}, "item": item, "keep": True, "sneak": True})


@part
def samples(probe):
    """What is left to chance: where things fly, how many there are and how high a sound is."""
    probe.ask("tick freeze")
    often = [
        ("pumpkin", SHEARS, NORTH, 120), ("pumpkin", SHEARS, EAST, 60), ("pumpkin", SHEARS, UP, 120), ("sweet_berry_bush[age=2]", None, UP, 200), ("sweet_berry_bush[age=3]", None, UP, 300),
        ("cave_vines[berries=true]", None, UP, 200), ("cave_vines_plant[berries=true]", None, UP, 60), ("beehive[honey_level=5]", SHEARS, NORTH, 120), ("rooted_dirt", HOE, UP, 120),
        ("rooted_dirt", HOE, NORTH, 60), ("stone", FLINT, UP, 200), ("stone", "fire_charge 3", UP, 200), ("campfire[lit=false]", FLINT, UP, 100), ("campfire[lit=false]", "fire_charge 3", UP, 100),
        ("candle", FLINT, UP, 60), ("oak_log", AXE, UP, 20), ("repeater", None, UP, 20), ("comparator", None, UP, 20), ("daylight_detector", None, UP, 20), ("flower_pot", "poppy 3", UP, 20),
        ("beehive[honey_level=5]", "glass_bottle 3", NORTH, 20), ("campfire", SHOVEL, UP, 20), ("dragon_egg", None, UP, 400), ('jukebox[has_record=true]{RecordItem:{id:"minecraft:music_disc_cat",count:1}}', None, UP, 200),
        ("redstone_wire", None, UP, 5), ("honey_block", None, UP, 2),
    ]
    for block, item, face, count in often:
        for _ in range(count):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "face": face, "keep": True})
    for block, item in (("water", "bucket"), ("lava", "bucket"), ("powder_snow", "bucket"), ("stone", "water_bucket"), ("stone", "lava_bucket"), ("water", "glass_bottle")):
        for _ in range(20):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "keep": True})


FISH = ["cod_bucket", "salmon_bucket", "pufferfish_bucket", "tropical_fish_bucket", "axolotl_bucket", "tadpole_bucket"]


def pouring(probe):
    """Buckets and bottles by the look of the player: which cell is filled or emptied."""
    for item in ("water_bucket", "lava_bucket", *FISH):
        for block in ("stone", "oak_slab", "oak_slab[type=top]", "oak_fence", "short_grass", "torch", "oak_sapling", "snow", "water[level=3]", "lava[level=3]", "air", "chest[facing=north]", "kelp", "oak_leaves", "sugar_cane", "redstone_wire", "rail", "light"):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "keep": True, "ask": ["execute as @e[type=!player] run data get entity @s"]})
        probe.click({"blocks": {"0 0 0": "stone"}, "item": item, "keep": True})


@part
def pour(probe):
    look = ["execute as @e[type=!player] run data get entity @s"]
    probe.ask("tick freeze")
    pouring(probe)
    for item in ("water_bucket", "cod_bucket"):
        for sneak in (False, True):
            for block in ("oak_slab", "oak_fence", "chest[facing=north]", "cauldron", "stone", "barrier"):
                probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "sneak": sneak, "keep": True})
    for wide in (0.0, 90.0, 180.0, -90.0):
        for pitch in (0.0, 20.0, 89.0, -89.0):
            box = {f"{x} {y} {z}": "stone" for x in (-2, 0, 2) for y in (0, 1, 2) for z in (-5, -3, -1) if (x, z) != (0, -3)}
            box["0 3 -3"] = "stone"
            probe.click({"blocks": box, "item": "water_bucket", "how": "item", "yaw": wide, "pitch": pitch, "keep": True})
    for named in ('cod_bucket[bucket_entity_data={Health:2.0f,NoAI:1b},custom_name="Fred"]', 'tropical_fish_bucket[tropical_fish/pattern="clayfish",tropical_fish/base_color="red",tropical_fish/pattern_color="blue"]', 'salmon_bucket[salmon/size="large"]', 'axolotl_bucket[axolotl/variant="blue",bucket_entity_data={Age:-500,HuntingCooldown:20L}]', "pufferfish_bucket[bucket_entity_data={PuffState:2}]", "tadpole_bucket[bucket_entity_data={Age:70}]"):
        probe.click({"blocks": {"0 0 0": "stone"}, "item": named, "how": "item", "keep": True, "ask": look})
    for _ in range(60):
        probe.click({"blocks": {"0 0 0": "stone"}, "item": "tropical_fish_bucket", "how": "item", "keep": True, "ask": look})
        probe.click({"blocks": {"0 0 0": "stone"}, "item": "salmon_bucket", "how": "item", "keep": True, "ask": look})
    for kind in ("cod", "salmon", "pufferfish", "tropical_fish", "axolotl", "tadpole"):
        for item in ("water_bucket", "bucket", "lava_bucket", "cod_bucket"):
            probe.click({"blocks": {"0 0 0": "water"}, "item": item, "how": "entity", "before": [f"summon {kind} 0.5 100 1.5"], "keep": True})
        probe.click({"blocks": {"0 0 0": "water"}, "item": "water_bucket", "how": "entity", "before": [f'summon {kind} 0.5 100 1.5 {{CustomName:"Fred",Health:1.0f,NoGravity:1b}}'], "keep": True})
        probe.click({"blocks": {"0 0 0": "water"}, "item": "water_bucket", "how": "entity", "mode": "creative", "before": [f"summon {kind} 0.5 100 1.5"], "keep": True})
    full = [f"item replace entity Alice container.{slot} with dirt 64" for slot in range(1, 36)]
    for mode in ("survival", "creative"):
        for item, block in (("bucket 3", "water"), ("bucket", "water"), ("glass_bottle 3", "water"), ("bucket 3", "powder_snow"), ("bucket 3", "lava"), ("water_bucket", "stone")):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "mode": mode, "before": full, "keep": True})
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "mode": mode, "before": ["item replace entity Alice container.5 with water_bucket", 'item replace entity Alice container.6 with potion[potion_contents={potion:"minecraft:water"}]'], "keep": True})
    for how_far in range(0, 24):
        place = 2 - 4.5 + (how_far - 12) * 0.01
        probe.console(f"tp Alice 0.5 99.88 {place} 0 0")
        probe.settle(0, 0)
        for mode in ("survival", "creative"):
            shift = 0 if mode == "survival" else -0.5
            probe.console(f"tp Alice 0.5 99.88 {place + shift} 0 0")
            probe.click({"blocks": {"0 1 0": "stone"}, "item": "water_bucket", "how": "item", "pitch": 0.0, "mode": mode, "keep": True, "z": place + shift})
    # Killed fish stay where they are while nothing ticks, and a lily pad does not go where somebody is.
    probe.ask("tick unfreeze")
    probe.move("tp Alice 0.5 100 -0.5 0 0")
    for item in ("lily_pad 3", "frogspawn 3"):
        for block in ("water", "water[level=3]", "ice", "frosted_ice", "oak_slab[type=top,waterlogged=true]", "oak_slab[waterlogged=true]", "lava", "stone", "seagrass", "kelp", "bubble_column", "packed_ice"):
            for above in ("air", "short_grass", "stone", "snow", "lily_pad"):
                for how in ("item", "on"):
                    probe.click({"blocks": {"0 0 0": block, "0 1 0": above}, "item": item, "how": how, "keep": True})
    for item in ("water_bucket", "lava_bucket"):
        for block in ("stone", "oak_slab", "air"):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "keep": True, "ticks": 40})


@part
def rest(probe):
    """What needs more than one click: a hungry player, a full chest, another time of the day."""
    hunger = ["effect give Alice hunger 2 255 true", "tick sprint 60"]
    for item in (*FISH, "cod", "bread"):
        for pitch in (-80.0, PITCH):
            probe.click({"blocks": {"0 0 0": "stone"}, "item": item, "how": "item", "pitch": pitch, "before": hunger, "ticks": 60, "keep": True, "items": True, "ask": ["data get entity Alice foodLevel", "data get entity Alice SelectedItem"]})
    full = '{Items:[{Slot:3b,id:"minecraft:dirt",count:5}]}'
    for block, item in (("copper_chest", "honeycomb 3"), ("waxed_copper_chest", AXE), ("exposed_copper_chest", AXE)):
        probe.click({"blocks": {"0 0 0": block + full}, "item": item, "sneak": True, "keep": True, "ask": [f"data get block {X} {Y} {Z}"]})
    for time_of_day in range(0, 24000, 1000):
        for inverted in ("false", "true"):
            probe.click({"blocks": {"0 0 0": f"daylight_detector[inverted={inverted}]"}, "item": None, "before": [f"time set {time_of_day}"], "keep": True, "time": time_of_day})
    probe.console("time set noon")
    for note in range(25):
        probe.click({"blocks": {"0 0 0": f"note_block[note={note}]"}, "item": None, "keep": True})
    for count in (1, 2, 3):
        for block, item in (("beehive[honey_level=5]", "glass_bottle"), ("water", "glass_bottle"), ("water", "bucket")):
            for first in ("glass_bottle 5", "honey_bottle 3", "water_bucket", "stone 64"):
                probe.click({"blocks": {"0 0 0": block}, "item": f"{item} {count}", "how": "on" if block != "water" else "item", "before": [f"item replace entity Alice container.9 with {first}", "item replace entity Alice container.1 with stone 1"], "keep": True})


@part
def open_questions(probe):
    """What was left open when the clicks were built: double slabs, burning candles, bells in Adventure Mode, low blocks a liquid comes onto."""
    for item in ("water_bucket", "lava_bucket"):
        for sneak in (False, True):
            for block in ("oak_slab[type=double]", "stone_slab[type=double]", "candle[lit=true]", "candle[candles=4,lit=true]", "candle_cake[lit=true]", "campfire", "sea_pickle", "sea_pickle[waterlogged=false]"):
                probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "sneak": sneak, "keep": True})
        # The look passes over these and hits the stone behind them.
        for block in ("white_carpet", "moss_carpet", "snow", "snow[layers=2]", "rail", "redstone_wire", "stone_pressure_plate", "repeater", "comparator", "leaf_litter", "pink_petals", "resin_clump[down=true]", "glow_lichen[down=true]", "sculk_vein[down=true]", "daylight_detector", "oak_trapdoor", "lily_pad"):
            probe.click({"blocks": {"0 0 -1": block, "0 0 0": "stone"}, "item": item, "how": "item", "keep": True, "items": True})
    for block in ("oak_slab[type=double,waterlogged=true]", "oak_slab[waterlogged=true]"):
        probe.click({"blocks": {"0 0 0": block}, "item": "bucket", "how": "item", "keep": True})
    for mode in ("survival", "adventure"):
        for item in (None, "stone 3"):
            for face in (NORTH, EAST, UP):
                probe.click({"blocks": {"0 0 0": "bell"}, "item": item, "mode": mode, "face": face, "cursor": [0.5, 1, 0.5] if face == UP else [0.5, 0.5, 0] if face == NORTH else [1, 0.5, 0.5], "keep": True})
    for sneak in (False, True):
        probe.click({"blocks": {"0 0 0": "copper_block"}, "item": "honeycomb 3", "off": "shield", "sneak": sneak, "keep": True})
        probe.click({"blocks": {"0 0 0": "cave_vines[berries=true]"}, "item": SHEARS, "sneak": sneak, "keep": True})


@part
def nether(probe):
    """Water in the Nether."""
    probe.world = "minecraft:the_nether"
    probe.move(
        "execute in minecraft:the_nether run forceload add -16 -16 15 15", "execute in minecraft:the_nether run fill -12 97 -12 12 99 14 bedrock",
        "execute in minecraft:the_nether run fill -12 100 -12 12 112 14 air", "execute in minecraft:the_nether run tp Alice 0.5 100 -0.5 0 0",
        "execute in minecraft:the_nether run tp Bob 0.5 100 -5.5 0 0",
    )
    probe.ask("tick freeze")
    pouring(probe)
    for _ in range(40):
        probe.click({"blocks": {"0 0 0": "stone"}, "item": "water_bucket", "how": "item", "keep": True})
    for block in ("water", "lava", "oak_slab[waterlogged=true]"):
        for item in ("bucket 3", "glass_bottle 3"):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "keep": True})
    probe.click({"blocks": {"0 0 0": "stone"}, "item": "powder_snow_bucket", "keep": True})
    for mode in ("survival", "creative"):
        probe.click({"blocks": {"0 0 0": "stone"}, "item": "water_bucket", "how": "item", "mode": mode, "keep": True})
    for block in ("stone", "soul_sand", "netherrack", "oak_planks"):
        probe.click({"blocks": {"0 0 0": block}, "item": FLINT, "keep": True})


def start(args):
    server_jar, _ = oracle.fetch_jars("1.21.11", args.work)
    generated = os.path.join(args.work, "generated")
    if not os.path.exists(os.path.join(generated, "reports", "registries.json")):
        os.makedirs(generated, exist_ok=True)
        try:
            oracle.run_reports(server_jar, generated)
        except SystemExit:
            pass
    names = Names(os.path.join(generated, "reports"))
    root = os.path.join(args.work, "server")
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    with open(os.path.join(root, "eula.txt"), "w") as f:
        f.write("eula=true\n")
    flat = {"layers": [{"block": "minecraft:bedrock", "height": 1}], "biome": "minecraft:plains"}
    given = {
        "level-type": "minecraft\\:flat", "generator-settings": json.dumps(flat), "generate-structures": "false", "online-mode": "false",
        "spawn-protection": "0", "view-distance": "3", "simulation-distance": "3", "server-port": PORT, "allow-flight": "true",
        "difficulty": "easy", "gamemode": "survival", "network-compression-threshold": "-1", "max-tick-time": "-1",
    }
    with open(os.path.join(root, "server.properties"), "w") as f:
        f.writelines(f"{key}={value}\n" for key, value in given.items())
    server = oracle.Server(server_jar, root)
    server.wait_for("Done (", 600)
    return server, names, root


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--part", required=True, help="one or more of " + ", ".join(sorted(PARTS)) + ", joined by +")
    parser.add_argument("--shard", default="0/1")
    args = parser.parse_args()
    shard = tuple(map(int, args.shard.split("/")))
    server, names, root = start(args)
    try:
        with open(args.out, "w") as out:
            probe = Probe(server, names, out, shard)
            rules = ["random_tick_speed 0", "advance_time false", "advance_weather false", "spawn_mobs false", "fire_spread_radius_around_player 0", "show_advancement_messages false"]
            first = probe.ask(
                *(f"gamerule {rule}" for rule in rules), "time set noon", "fill -12 99 -12 12 99 14 bedrock", "forceload add -16 -16 15 15",
                "tp Alice 0.5 100 -0.5 0 0", "tp Bob 0.5 100 -5.5 0 0", "effect give @a resistance infinite 255 true",
                "effect give @a fire_resistance infinite 0 true", "tick rate 300",
            )
            print("\n".join(first), flush=True)
            for name in args.part.split("+"):
                began, probe.clicks, probe.silent = time.time(), 0, 0
                probe.ask("tick unfreeze")
                out.write(json.dumps({"part": name}) + "\n")
                PARTS[name](probe)
                out.write(json.dumps({"clicks": probe.clicks, "silent": probe.silent}) + "\n")
                print(f"{name}: {probe.clicks} clicks, {probe.silent} without an effect, {time.time() - began:.0f} s", flush=True)
    finally:
        server.stop()
        shutil.copy(os.path.join(root, "server.log"), args.out + ".log")


if __name__ == "__main__":
    sys.exit(main())
