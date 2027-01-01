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
# The eyes are 1.62 above the feet: 39 degrees down meets the floor where the clicked block stands.
PITCH = 39.0
QUIET = {
    0x2B, 0x6F, 0x2F, 0x2C, 0x25, 0x0B, 0x0C, 0x0D, 0x44, 0x43, 0x33, 0x34, 0x35, 0x36, 0x23, 0x51, 0x5C, 0x66, 0x65, 0x81,
    0x82, 0x4C, 0x7D, 0x7E, 0x48, 0x49, 0x4A, 0x80, 0x00,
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

    def hit(self, place, face):
        self.guest.send(0x28, lan.varint(0) + pack_place(*place) + bytes([face]) + self.next())


class Probe:
    def __init__(self, server, names, out, shard):
        self.server, self.names, self.out = server, names, out
        self.marks = self.asked = self.clicks = self.silent = 0
        self.shard, self.turn = shard, 0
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

    def click(self, case):
        """`case`: `blocks` by cell, `item`, `off`, `hand`, `face`, `cursor`, `how` (on, item, both, hit), `mode`, `yaw`,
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
        setup = ["kill @e[type=!player]", "fill -2 100 -1 3 105 6 air strict", "clear Alice"]
        if mode != getattr(self, "mode", None):
            setup.insert(0, f"gamemode {mode} Alice")
            self.mode = mode
        for cell, state in case.get("blocks", {}).items():
            dx, dy, dz = map(int, cell.split())
            setup.append(f"setblock {X + dx} {Y + dy} {Z + dz} {state} strict")
        if case.get("item"):
            setup.append(f"item replace entity Alice weapon.mainhand with {case['item']}")
        if case.get("off"):
            setup.append(f"item replace entity Alice weapon.offhand with {case['off']}")
        self.console(*setup, *case.get("before", []))
        if case.get("sneak"):
            a.guest.send(0x2A, bytes([0x20]))
        at_a, at_b = self.settle(0, 0)
        hand, how, face = case.get("hand", 0), case.get("how", "on"), case.get("face", UP)
        for _ in range(case.get("times", 1)):
            if how in ("on", "both"):
                a.use_on(hand, (X, Y, Z), face, case.get("cursor", CURSOR[face]), case.get("inside", False))
            if how in ("item", "both"):
                a.use(hand, case.get("yaw", 0.0), case.get("pitch", PITCH))
            if how == "hit":
                a.hit((X, Y, Z), face)
        last = a.sequence
        answered = a.wait(at_a, lambda number, body: number == 0x04 and lan.read_varint(body, 0)[0] >= last, 5)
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
        quiet = all(packet[0] in ("ack", "block", "swing") for packet in now_a) and not [p for p in now_b if p[0] != "swing"]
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


def smoke(probe):
    for item, block in [(AXE, "oak_log[axis=x]"), (HOE, "grass_block"), (SHOVEL, "grass_block"), (SHEARS, "pumpkin"), ("honeycomb 3", "copper_block"), (FLINT, "stone"), (None, "stone"), (None, "note_block"), (None, "sweet_berry_bush[age=3]")]:
        probe.click({"blocks": {"0 0 0": block}, "item": item, "ticks": 2, "keep": True})
    for item in ("bucket 3", "water_bucket", "glass_bottle 3"):
        for block in ("water", "oak_slab[waterlogged=true]", "oak_slab", "air"):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item", "ticks": 2, "keep": True})


def tools(probe):
    for item in TOOLS:
        for block in all_blocks(probe):
            probe.click({"blocks": {"0 0 0": block}, "item": item})


def held(probe):
    for item in HELD:
        for block in all_blocks(probe):
            probe.click({"blocks": {"0 0 0": block}, "item": item})


def fluids(probe):
    for item in FLUIDS:
        for block in all_blocks(probe):
            probe.click({"blocks": {"0 0 0": block}, "item": item, "how": "item"})


PARTS = {name: value for name, value in list(globals().items()) if name in ("smoke", "tools", "held", "fluids")}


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
    parser.add_argument("--part", required=True, choices=sorted(PARTS))
    parser.add_argument("--shard", default="0/1")
    args = parser.parse_args()
    shard = tuple(map(int, args.shard.split("/")))
    server, names, root = start(args)
    try:
        with open(args.out, "w") as out:
            probe = Probe(server, names, out, shard)
            rules = ["random_tick_speed 0", "advance_time false", "advance_weather false", "spawn_mobs false", "fire_spread_radius_around_player 0"]
            first = probe.ask(
                *(f"gamerule {rule}" for rule in rules), "time set noon", "fill -6 99 -6 6 99 8 bedrock", "forceload add -16 -16 15 15",
                "tp Alice 0.5 100 0.5 0 0", "tp Bob 0.5 100 -3.5 0 0", "effect give @a resistance infinite 255 true",
                "effect give @a fire_resistance infinite 0 true", "tick rate 400",
            )
            print("\n".join(first), flush=True)
            began = time.time()
            PARTS[args.part](probe)
            out.write(json.dumps({"clicks": probe.clicks, "silent": probe.silent}) + "\n")
            print(f"{args.part}: {probe.clicks} clicks, {probe.silent} without an effect, {time.time() - began:.0f} s", flush=True)
    finally:
        server.stop()
        shutil.copy(os.path.join(root, "server.log"), args.out + ".log")


if __name__ == "__main__":
    sys.exit(main())
