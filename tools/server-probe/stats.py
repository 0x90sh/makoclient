#!/usr/bin/env python3
"""Asks the real 1.21.11 server what it counts in its statistics, used as a black box (no game code is read).

Starts the server (jar from Mojang's version manifest, as tools/worldgen-oracle does it) on a flat world and joins it
with one guest that says what a client would say: it moves, digs, clicks, crafts. After each part of a scene the guest
asks for the statistics (Client Command 1) and the answer is written down by name, as the difference to the one before.

    python3 -I tools/server-probe/stats.py --work DIR --out statistics.json [--only jump mined]

The steps of a scene are lists; the word comes first (`Player.step` says what each does). "stats" becomes
["stats", {...}] in the output: what has changed since the last time. The times that run with the clock are in a third
field with the age of the world, as they depend on how long the scene took.

Packets are written from the Minecraft Wiki ("Java Edition protocol/Packets").
"""
import argparse
import importlib.util
import json
import os
import shutil
import struct
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, "..", path))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


guests = load("lan_guest", "lan-guest.py")
oracle = load("oracle", os.path.join("worldgen-oracle", "oracle.py"))
varint, read_varint, string = guests.varint, guests.read_varint, guests.string

PORT = 25598
NAME = "Counter"
CLOCKS = ["play_time", "total_world_time", "time_since_death", "time_since_rest", "sneak_time"]
CLOCKS = ["minecraft:custom:minecraft:" + name for name in CLOCKS]


def block(pos):
    x, y, z = pos
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | y & 0xFFF)


class Player:
    def __init__(self, server, names, name=NAME):
        self.name = name
        self.rival = None
        self.server = server
        self.names = names
        self.counted = {}
        self.sequence = 0
        self.join()

    def join(self):
        self.log = {"events": []}
        self.guest = guests.Guest(("127.0.0.1", PORT), self.log)
        self.position = None
        self.window = self.state_id = 0
        self.entities = {}
        self.answer = None
        self.answers = []
        self.asking = False
        self.unasked = 0
        self.chat = []
        self.entity = None
        self.alive = True
        self.guest.send(0x00, varint(guests.PROTOCOL) + string("localhost") + struct.pack(">H", PORT) + varint(2))
        self.guest.send(0x00, string(self.name) + bytes(16))
        end = time.monotonic() + 60
        while self.position is None:
            if time.monotonic() > end:
                raise SystemExit(f"the guest did not get in: {self.log['events']}")
            self.pump(0.05)
        self.guest.send(0x2B)
        self.next = time.monotonic()
        self.tick(20)

    def leave(self):
        self.guest.sock.close()
        time.sleep(2)

    def pump(self, seconds):
        end = time.monotonic() + seconds
        while True:
            found = self.guest.read(max(0.0, end - time.monotonic()))
            if found is None:
                return
            packet_id, body = found
            if self.guest.state == "login":
                guests.in_login(self.guest, {}, None, None, packet_id, body)
            elif self.guest.state == "configuration":
                guests.in_configuration(self.guest, packet_id, body)
            else:
                self.heard(packet_id, body)

    def heard(self, packet_id, body):
        guests.in_play(self.guest, packet_id, body)
        if packet_id == 0x30:
            self.entity = struct.unpack(">i", body[:4])[0]
        elif packet_id == 0x46:
            _, i = read_varint(body, 0)
            values = struct.unpack(">6d2fi", body[i : i + 60])
            old = self.position or [0.0, 0.0, 0.0]
            flags = values[8]
            self.position = [values[n] + (old[n] if flags & 1 << n else 0.0) for n in range(3)]
            # The real client answers with where it now is.
            self.guest.send(0x1E, struct.pack(">3d2fb", *self.position, values[6], values[7], 0))
        elif packet_id == 0x01:
            entity, i = read_varint(body, 0)
            kind, i = read_varint(body, i + 16)
            self.entities[entity] = self.names["minecraft:entity_type"][kind]
        elif packet_id == 0x39:
            self.window, _ = read_varint(body, 0)
        elif packet_id in (0x12, 0x14):
            window, i = read_varint(body, 0)
            if window == self.window:
                self.state_id, _ = read_varint(body, i)
        elif packet_id == 0x11:
            self.window = 0
        elif packet_id == 0x03:
            self.unasked += not self.asking
            self.answer = self.read_stats(body)
            self.answers.append(len(self.answer))
        elif packet_id == 0x77:
            self.chat.append(guests.nbt(body, 1, body[0])[0])
        elif packet_id == 0x66:
            self.alive = struct.unpack(">f", body[:4])[0] > 0

    def read_stats(self, body):
        names = self.names
        count, i = read_varint(body, 0)
        out = {}
        for _ in range(count):
            kind, i = read_varint(body, i)
            what, i = read_varint(body, i)
            value, i = read_varint(body, i)
            kind = names["minecraft:stat_type"][kind]
            registry = {
                "minecraft:custom": "minecraft:custom_stat",
                "minecraft:mined": "minecraft:block",
                "minecraft:killed": "minecraft:entity_type",
                "minecraft:killed_by": "minecraft:entity_type",
            }.get(kind, "minecraft:item")
            out[f"{kind}:{names[registry][what]}"] = value
        return out

    def tick(self, count=1):
        for _ in range(count):
            if self.rival:
                self.rival.guest.send(0x0C)
                self.rival.pump(0)
            self.guest.send(0x0C)
            self.next = max(self.next + 0.05, time.monotonic())
            self.pump(self.next - time.monotonic())

    def ask(self):
        self.pump(0)
        self.answer, self.asking = None, True
        self.chat.clear()
        self.guest.send(0x06, string("time query gametime"))
        self.guest.send(0x0B, varint(1))
        end = time.monotonic() + 10
        while self.answer is None and time.monotonic() < end:
            self.pump(0.02)
        self.pump(0.1)
        self.asking = False
        if self.answer is None:
            return None, None
        age = [part for line in self.chat if isinstance(line, dict) for part in line.get("with", [])]
        return self.answer, age[0] if age else None

    def said(self, key):
        for line in self.chat:
            if isinstance(line, dict) and line.get("translate") == key:
                return line.get("with", [])
        return None

    def step(self, word, *rest):
        """Does one step and hands back what belongs into the recording."""
        send, guest = self.guest.send, self.guest
        if word == "cmd":  # a command of the player
            send(0x06, string(rest[0]))
            self.tick(2)
        elif word == "console":  # what only the real server can do
            self.server.send(rest[0])
            time.sleep(0.15)
            self.tick(2)
        elif word == "tick":
            self.tick(rest[0])
        elif word == "move":  # [x, y, z], on the ground
            self.position = list(rest[0])
            send(0x1D, struct.pack(">3db", *rest[0], int(rest[1])))
            self.tick()
        elif word == "turn":  # [x, y, z], yaw, on the ground: Move Player Position and Rotation
            self.position = list(rest[0])
            send(0x1E, struct.pack(">3d2fb", *rest[0], rest[1], 0.0, int(rest[2])))
            self.tick()
        elif word == "look":  # yaw, pitch
            send(0x1F, struct.pack(">2fb", rest[0], rest[1], 1))
            self.tick()
        elif word == "ground":  # only whether the player stands
            send(0x20, struct.pack(">b", int(rest[0])))
            self.tick()
        elif word == "input":  # the keys: 0x10 jump, 0x20 sneak, 0x40 sprint
            send(0x2A, bytes([rest[0]]))
            self.tick()
        elif word == "command":  # Player Command: 1 and 2 begin and end a sprint, 6 glides
            send(0x29, varint(self.entity) + varint(rest[0]) + varint(0))
            self.tick()
        elif word == "fly":
            send(0x27, bytes([2 if rest[0] else 0]))
            self.tick()
        elif word == "action":  # Player Action: status, [x, y, z]
            self.sequence += 1
            send(0x28, varint(rest[0]) + block(rest[1]) + b"\x01" + varint(self.sequence))
            self.tick()
        elif word == "use_on":  # [x, y, z], face
            self.sequence += 1
            face = rest[1]
            cursor = [[0.5, 0, 0.5], [0.5, 1, 0.5], [0.5, 0.5, 0], [0.5, 0.5, 1], [0, 0.5, 0.5], [1, 0.5, 0.5]][face]
            body = varint(0) + block(rest[0]) + varint(face) + struct.pack(">3f", *cursor)
            send(0x3F, body + b"\x00\x00" + varint(self.sequence))
            self.tick(2)
        elif word == "use":  # the item in the main hand, yaw, pitch
            self.sequence += 1
            send(0x40, varint(0) + varint(self.sequence) + struct.pack(">2f", *rest[:2]))
            self.tick()
        elif word == "hold":
            send(0x34, struct.pack(">h", rest[0]))
            self.tick()
        elif word == "click":  # slot, button, mode of the open window
            body = varint(self.window) + varint(self.state_id) + struct.pack(">hb", rest[0], rest[1])
            send(0x11, body + varint(rest[2]) + varint(0) + b"\x00")
            self.tick(2)
        elif word == "button":
            send(0x10, varint(self.window) + varint(rest[0]))
            self.tick(2)
        elif word == "close":
            send(0x12, varint(self.window))
            self.window = 0
            self.tick(2)
        elif word == "creative":  # slot, item, count
            item = self.names["minecraft:item"].index(rest[1])
            stack = varint(rest[2]) + varint(item) + varint(0) + varint(0)
            send(0x37, struct.pack(">h", rest[0]) + stack)
            self.tick()
        elif word in ("attack", "interact"):  # the last one of this kind
            found = [entity for entity, kind in self.entities.items() if kind == rest[0]]
            if not found:
                return [word, *rest, "nobody there"]
            how = varint(1) if word == "attack" else varint(0) + varint(0)
            send(0x19, varint(found[-1]) + how + b"\x00")
            self.tick()
        elif word == "rival":  # another player comes, or goes
            if rest[0]:
                self.rival = Player(self.server, self.names, "Rival")
            else:
                self.rival.leave()
                self.rival = None
            self.tick(5)
        elif word == "respawn":
            send(0x0B, varint(0))
            self.tick(10)
            send(0x2B)
            self.tick(5)
        elif word == "rejoin":
            self.leave()
            self.join()
        elif word == "stats":
            self.tick(rest[0] if rest else 3)
            answer, age = self.ask()
            if answer is None:
                return ["stats", None, {}]
            changed = {k: v - self.counted.get(k, 0) for k, v in answer.items() if v != self.counted.get(k, 0)}
            clocks = {k.rsplit(":", 1)[1]: changed.pop(k) for k in CLOCKS if k in changed}
            clocks["now"] = {k.rsplit(":", 1)[1]: answer[k] for k in CLOCKS if k in answer}
            clocks.update(age=age, told=len(answer), unasked=self.unasked)
            self.unasked = 0
            self.counted.update(answer)
            return ["stats", dict(sorted(changed.items())), clocks]
        elif word == "ask_at_once":  # how many statistics each answer has to requests that come together
            self.tick(3)
            self.answers.clear()
            self.asking = True
            guest.sock.sendall(b"\x03\x00\x0b\x01" * rest[0])
            self.pump(1)
            self.asking = False
            return [word, rest[0], list(self.answers)]
        elif word == "is":  # [x, y, z], block: whether it is there
            self.chat.clear()
            send(0x06, string("execute if block {} {} {} minecraft:{}".format(*rest[0], rest[1])))
            self.tick(4)
            return [word, *rest[:2], self.said("commands.execute.conditional.pass") is not None]
        elif word == "have":  # how many of an item the player has
            self.chat.clear()
            send(0x06, string(f"clear @s minecraft:{rest[0]} 0"))
            self.tick(4)
            for key in ("commands.clear.test.single", "commands.clear.test.multiple"):
                if said := self.said(key):
                    return [word, rest[0], said[0][""] if isinstance(said[0], dict) else said[0]]
            return [word, rest[0], 0]
        elif word == "vehicle":  # [x, y, z]
            send(0x21, struct.pack(">3d2fb", *rest[0], 0.0, 0.0, 1))
            self.tick()
        elif word == "recipe":  # Place Recipe of the book: number, all
            send(0x26, varint(self.window) + varint(rest[0]) + bytes([int(rest[1])]))
            self.tick(3)
        else:
            raise SystemExit(f"unknown step {word}")
        return [word, *rest]


HERE_X, FLOOR, HERE_Z = 0.5, -60.0, 0.5
GRASS = -61


def walk(count, dx, dy=0.0, dz=0.0, ground=True, start=(HERE_X, FLOOR, HERE_Z)):
    return [
        ["move", [start[0] + dx * n, start[1] + dy * n, start[2] + dz * n], ground] for n in range(1, count + 1)
    ]


def leap(heights, start=(HERE_X, FLOOR, HERE_Z), dx=0.0, ground=False):
    """Up and down through `heights` above the floor; the last one on the ground."""
    steps = [["move", [start[0] + dx * (n + 1), start[1] + h, start[2]], ground] for n, h in enumerate(heights)]
    steps[-1][2] = True
    return steps


def dig(pos, ticks):
    return [["action", 0, pos], ["tick", ticks], ["action", 2, pos]]


def give(item, count=1):
    return [["cmd", f"give @s minecraft:{item} {count}"]]


def put(pos, state):
    return [["cmd", "setblock {} {} {} minecraft:{}".format(*pos, state)], ["tick", 2]]


S = [["stats"]]
# A jump of the real client in `traces/1.21.11` comes to these heights within a centimetre.
JUMP = [0.42, 0.7532, 1.0013, 1.1661, 1.2492, 1.1871, 1.0249, 0.7675, 0.4119, 0.0]
AHEAD, FAR = [1, -60, 0], [3, -60, 0]
MENU_TABLE = [["use_on", AHEAD, 4]]


def window(state):
    return put(AHEAD, state) + S + [["use_on", AHEAD, 4]] + S + [["close"]] + S


def air(start=(HERE_X, -50.0, HERE_Z)):
    return [["cmd", "tp @s {} {} {}".format(*start)], ["tick", 3]]


def fall(height, before=()):
    steps, y = list(before) + [["cmd", f"tp @s 0.5 {FLOOR + height} 0.5"], ["tick", 2]] + S, FLOOR + height
    while y - 0.45 > FLOOR:
        y -= 0.45
        steps.append(["move", [0.5, round(y, 4), 0.5], False])
    return steps + [["move", [0.5, FLOOR, 0.5], True], ["tick", 2]] + S


def used_up(item):
    """An item used on the grass, then into the sky."""
    return [["cmd", "clear @s"], ["cmd", f"give @s minecraft:{item} 3"]] + S + [["use_on", [2, GRASS, 0], 1]] + S + [
        ["have", item], ["use", 0.0, -60.0], ["tick", 3]] + S + [
        ["action", 5, [0, 0, 0]], ["have", item], ["console", "kill @e[type=!minecraft:player]"],
        ["cmd", "fill 1 -60 -1 3 -58 1 minecraft:air"], ["cmd", "setblock 2 -61 0 minecraft:grass_block"]]


def broken(state):
    return [["cmd", "setblock 3 -60 0 minecraft:" + state], ["tick", 1]] + S + [["action", 0, FAR]] + S + [["is", FAR, "air"]]


def mined_with(item):
    return [["cmd", "clear @s"], ["cmd", f"give @s minecraft:{item} 1"]] + broken("dandelion") + broken("dirt")


SCENES = {
    # What the answer is.
    "request": S + S + [["tick", 1]] + S + leap(JUMP) + S + S + [["ask_at_once", 6]] + S,
    # Which clocks run, and how fast.
    "clocks": S + [["tick", 200]] + S + [["input", 0x20], ["tick", 100], ["input", 0]] + S
    + [["cmd", "gamemode creative @s"]] + S + [["input", 0x20], ["tick", 60], ["input", 0]] + S
    + [["cmd", "gamemode spectator @s"]] + S + [["input", 0x20], ["tick", 60], ["input", 0]] + S
    + [["cmd", "gamemode survival @s"]] + S,
    "time_command": S + [["cmd", "time add 5000"]] + S,
    "jump": S + leap(JUMP) + S + leap(JUMP) + leap(JUMP) + S,
    "jump_low": S + leap([0.1, 0.0]) + S + leap([0.001, 0.0]) + S + leap([0.42, 0.0]) + S,
    "jump_on_ground": S + leap([0.42, 0.7532, 0.0], ground=True) + S,
    "jump_still": S + [["ground", 0], ["tick", 2], ["ground", 1]] + S,
    "jump_key": S + [["input", 0x10], ["tick", 5], ["input", 0]] + S,
    "jump_air": S + leap([0.42, 0.7532, 1.0, 1.3, 1.0, 0.5, 0.0]) + S,
    "jump_sprint": S + [["command", 1]] + leap(JUMP, dx=0.28) + S + [["command", 2]],
    "jump_fall_first": S + [["cmd", "tp @s 0.5 -57 0.5"], ["tick", 2]]
    + walk(3, 0, -0.5, ground=False, start=(0.5, -57.0, 0.5)) + walk(1, 0, 0.4, ground=False, start=(0.5, -58.5, 0.5))
    + walk(4, 0, -0.475, ground=False, start=(0.5, -58.1, 0.5)) + [["move", [0.5, -60.0, 0.5], True]] + S,
    "jump_creative": [["cmd", "gamemode creative @s"]] + S + leap(JUMP) + S + [["fly", 1]] + leap(JUMP) + S
    + [["fly", 0]],
    "jump_spectator": [["cmd", "gamemode spectator @s"]] + S + leap(JUMP) + S,
    "walk": S + walk(20, 0.2) + S,
    "walk_back": S + walk(10, 0.215) + S + walk(10, -0.215, start=(2.65, FLOOR, 0.5)) + S,
    "walk_small": S + walk(20, 0.004) + S + walk(20, 0.006) + S + walk(20, 0.005) + S,
    "walk_round": S + walk(10, 0.214) + S + walk(10, 0.216) + S + walk(10, 0.2249) + S + walk(10, 0.2251) + S,
    "walk_across": S + walk(10, 0.12, 0, 0.16) + S,
    "walk_up": put([1, -60, 0], "stone_slab") + S
    + [["move", [0.69, FLOOR, 0.5], True], ["move", [0.89, FLOOR + 0.5, 0.5], True]] + S,
    "sprint": S + [["command", 1]] + walk(10, 0.28) + S + [["command", 2]],
    "sneak": S + [["input", 0x20], ["tick", 2]] + walk(10, 0.06) + S + [["input", 0]],
    "sneak_sprint": S + [["command", 1], ["input", 0x20], ["tick", 2]] + walk(10, 0.06) + S
    + [["input", 0], ["command", 2]],
    "in_the_air": S + leap(JUMP, dx=0.2) + S,
    "air_far": S + leap(JUMP, dx=0.28) + S,
    "fall_short": [["cmd", "tp @s 0.5 -58 0.5"], ["tick", 2]] + S + walk(4, 0, -0.4, ground=False, start=(0.5, -58.0, 0.5))
    + [["move", [0.5, -60.0, 0.5], True]] + S,
    "fall_long": [["cmd", "tp @s 0.5 -50 0.5"], ["tick", 2]] + S
    + walk(20, 0, -0.475, ground=False, start=(0.5, -50.0, 0.5)) + [["move", [0.5, -60.0, 0.5], True]] + S,
    "fall_ten": [["cmd", "tp @s 0.5 -57.9 0.5"], ["tick", 2]] + S
    + walk(4, 0, -0.5, ground=False, start=(0.5, -57.9, 0.5)) + [["move", [0.5, -60.0, 0.5], True]] + S,
    "creative_walk": [["cmd", "gamemode creative @s"]] + S + walk(10, 0.215) + S + [["fly", 1]]
    + walk(10, 0.2, 0.1, ground=False) + S + [["fly", 0]],
    "spectator_fly": [["cmd", "gamemode spectator @s"]] + S + walk(10, 0.2, 0.1, ground=False) + S,
    "ladder": [["cmd", "setblock 0 -60 0 minecraft:ladder[facing=west]"], ["cmd", "fill 1 -60 0 1 -56 0 minecraft:stone"],
               ["cmd", "fill 0 -60 0 0 -56 0 minecraft:ladder[facing=west]"]] + S
    + walk(10, 0, 0.1176, ground=False) + S + walk(10, 0, -0.1, ground=False, start=(0.5, -58.824, 0.5)) + S,
    "water": [["cmd", "fill -2 -61 -2 8 -60 2 minecraft:water"], ["tick", 3]] + S
    + walk(10, 0.1, ground=False, start=(0.5, -60.3, 0.5)) + S + walk(10, 0.1, 0.01, start=(1.5, -60.3, 0.5), ground=False) + S,
    "water_deep": [["cmd", "fill -2 -61 -2 8 -57 2 minecraft:water"], ["tick", 3]] + S
    + walk(10, 0.1, ground=False, start=(0.5, -60.0, 0.5)) + S + [["command", 1], ["tick", 3]]
    + walk(10, 0.1, 0.02, ground=False, start=(1.5, -60.0, 0.5)) + S + [["command", 2]],
    "teleport": S + [["cmd", "tp @s 5.5 -60 0.5"], ["tick", 3]] + S,
    "too_far": S + [["move", [30.5, -60.0, 0.5], True], ["tick", 3]] + S,
    # Blocks that go.
    "mined": put(FAR, "dirt") + S + dig(FAR, 16) + S + put(FAR, "stone") + S + dig(FAR, 155) + S + [["is", FAR, "air"]],
    "mined_plant": put(FAR, "dandelion") + S + [["action", 0, FAR]] + S,
    "mined_early": put(FAR, "stone") + S + [["action", 0, FAR], ["tick", 5], ["action", 1, FAR]] + S
    + [["action", 0, FAR], ["tick", 5], ["action", 2, FAR], ["tick", 3]] + S + [["action", 1, FAR]],
    "mined_tool": give("diamond_pickaxe") + put(FAR, "stone") + S + dig(FAR, 7) + S + put(FAR, "dandelion") + S
    + [["action", 0, FAR]] + S + put(FAR, "dirt") + S + dig(FAR, 16) + S,
    "mined_wrong_tool": give("wooden_sword") + put(FAR, "dirt") + S + dig(FAR, 16) + S,
    "mined_for_nothing": give("wooden_sword") + put(FAR, "stone") + S + dig(FAR, 155) + S + [["is", FAR, "air"]],
    "mined_with_block": give("stone", 3) + put(FAR, "dirt") + S + dig(FAR, 16) + S,
    "mined_creative": [["cmd", "gamemode creative @s"]] + put(FAR, "dirt") + S + [["action", 0, FAR]] + S
    + give("diamond_pickaxe") + put(FAR, "stone") + S + [["action", 0, FAR]] + S,
    "mined_adventure": [["cmd", "gamemode adventure @s"]] + put(FAR, "dirt") + S + dig(FAR, 16) + S,
    "mined_door": [["cmd", "setblock 3 -60 0 minecraft:oak_door[half=lower]"],
                   ["cmd", "setblock 3 -59 0 minecraft:oak_door[half=upper]"]] + S + dig(FAR, 92) + S,
    "mined_under": [["cmd", "setblock 3 -60 0 minecraft:dirt"], ["cmd", "setblock 3 -59 0 minecraft:dandelion"]] + S
    + dig(FAR, 16) + S,
    "mined_snow": [["cmd", "setblock 3 -60 0 minecraft:wheat[age=7]"]] + S + [["action", 0, FAR]] + S,
    "tool_breaks": [["console", "give Counter minecraft:wooden_pickaxe[damage=58]"]] + put(FAR, "stone") + S
    + dig(FAR, 25) + S,
    # Items in the hand.
    "used_block": give("stone", 5) + S + [["use_on", [2, GRASS, 0], 1]] + S + [["use_on", [2, -60, 0], 1]] + S,
    "used_block_in_the_way": give("stone", 5) + S + [["use_on", [0, GRASS, 0], 1]] + S,
    "used_block_creative": [["cmd", "gamemode creative @s"]] + give("stone", 5) + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_block_adventure": [["cmd", "gamemode adventure @s"]] + give("stone", 5) + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_torch": give("torch", 5) + put(AHEAD, "stone") + S + [["use_on", AHEAD, 4]] + S,
    "used_door": give("oak_door", 5) + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_sign": give("oak_sign", 5) + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_bed": give("red_bed", 1) + S + [["look", -90.0, 0.0], ["use_on", [2, GRASS, 0], 1]] + S,
    "used_seeds": give("wheat_seeds", 5) + put([2, GRASS, 0], "farmland") + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_on_nothing": give("stick", 5) + S + [["use_on", [2, GRASS, 0], 1], ["use", 0.0, 0.0]] + S,
    "used_hoe": give("iron_hoe") + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_shovel": give("iron_shovel") + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_axe": give("iron_axe") + put(AHEAD, "oak_log") + S + [["use_on", AHEAD, 4]] + S,
    "used_bone_meal": give("bone_meal", 5) + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_flint": give("flint_and_steel") + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_bucket": give("water_bucket") + S + [["look", -90.0, 45.0], ["use", -90.0, 45.0]] + S
    + [["use", -90.0, 45.0]] + S,
    "used_food": [["console", "effect give Counter minecraft:hunger 10 255 true"], ["tick", 60]] + give("apple", 3) + S
    + [["use", 0.0, 0.0], ["tick", 40]] + S + [["use", 0.0, 0.0], ["tick", 10], ["action", 5, [0, 0, 0]]] + S
    + [["console", "effect clear Counter"]],
    "used_potion": [["cmd", "give @s minecraft:potion"]] + S + [["use", 0.0, 0.0], ["tick", 40]] + S,
    "used_snowball": give("snowball", 5) + S + [["use", 0.0, -60.0]] + S,
    "used_pearl": give("ender_pearl", 5) + S + [["look", 0.0, -90.0], ["use", 0.0, -90.0], ["tick", 60]] + S,
    "used_bow": give("bow") + give("arrow", 5) + S + [["use", 0.0, -60.0], ["tick", 25], ["action", 5, [0, 0, 0]]] + S
    + [["use", 0.0, -60.0], ["action", 5, [0, 0, 0]]] + S,
    "used_armour": give("iron_helmet") + S + [["use", 0.0, 0.0]] + S,
    "used_map": give("map") + S + [["use", 0.0, 0.0]] + S,
    "used_egg": give("pig_spawn_egg", 2) + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_rocket": give("firework_rocket", 2) + S + [["use_on", [2, GRASS, 0], 1]] + S,
    "used_boat": give("oak_boat", 1) + S + [["look", -90.0, 45.0], ["use", -90.0, 45.0]] + S,
    "used_rod": give("fishing_rod", 1) + S + [["use", 0.0, 0.0], ["tick", 10]] + S + [["use", 0.0, 0.0]] + S,
    "used_shears": give("shears", 1) + put(AHEAD, "pumpkin") + S + [["use_on", AHEAD, 4]] + S,
    "used_shield": [["console", "item replace entity Counter weapon.mainhand with minecraft:shield"]] + S
    + [["use", 0.0, 0.0], ["tick", 20], ["action", 5, [0, 0, 0]]] + S,
    "used_book": give("writable_book", 1) + S + [["use", 0.0, 0.0]] + S,
    "used_last_one": give("stone", 1) + S + [["use_on", [2, GRASS, 0], 1]] + S,
    # Items that are made.
    "crafted": give("oak_log", 8) + S + [["click", 36, 0, 0], ["click", 1, 1, 0], ["click", 36, 0, 0]] + S
    + [["click", 0, 0, 0]] + S + [["click", 9, 0, 0]] + S,
    "crafted_all": give("oak_log", 8) + S + [["click", 36, 0, 0], ["click", 1, 0, 0], ["click", 0, 0, 1]] + S,
    "crafted_key": give("oak_log", 8) + S + [["click", 36, 0, 0], ["click", 1, 0, 0], ["click", 0, 5, 2]] + S
    + [["click", 0, 5, 2]] + S + [["have", "oak_planks"]],
    "crafted_throw": give("oak_log", 8) + S + [["click", 36, 0, 0], ["click", 1, 0, 0], ["click", 0, 0, 4]] + S
    + [["click", 0, 0, 4]] + S + [["click", 0, 1, 4]] + S,
    "crafted_twice": give("oak_log", 8) + S + [["click", 36, 0, 0], ["click", 1, 0, 0], ["click", 0, 0, 0], ["click", 0, 0, 0]]
    + S + [["click", 0, 1, 0]] + S,
    "crafted_table": give("oak_planks", 8) + put(AHEAD, "crafting_table") + S + MENU_TABLE + S
    + [["click", 37, 0, 0], ["click", 1, 1, 0], ["click", 4, 1, 0], ["click", 37, 0, 0]] + S + [["click", 0, 0, 1]] + S
    + [["close"]] + S,
    "crafted_creative": [["cmd", "gamemode creative @s"]] + give("oak_log", 8) + S
    + [["click", 36, 0, 0], ["click", 1, 1, 0], ["click", 36, 0, 0], ["click", 0, 0, 0]] + S
    + [["creative", 40, "minecraft:stone", 5]] + S,
    "crafted_full": [["cmd", f"give @s minecraft:stone {64 * 35}"]] + give("oak_log", 3) + S
    + [["click", 35, 0, 0], ["click", 1, 0, 0], ["click", 0, 0, 1]] + S + [["have", "oak_planks"]],
    "crafted_little_room": [["cmd", f"give @s minecraft:stone {64 * 34}"]] + give("oak_planks", 62) + give("oak_log", 3) + S
    + [["click", 35, 0, 0], ["click", 1, 0, 0], ["cmd", "give @s minecraft:dirt 64"], ["click", 0, 0, 1]] + S
    + [["have", "oak_planks"], ["have", "oak_log"]],
    "smelted": [["console", "setblock 1 -60 0 minecraft:furnace{Items:[{Slot:2b,id:\"minecraft:iron_ingot\",count:3}]}"]] + S
    + [["use_on", AHEAD, 4]] + S + [["click", 2, 1, 0]] + S + [["click", 2, 0, 1]] + S,
    "stonecutter": give("stone", 4) + put(AHEAD, "stonecutter") + S + [["use_on", AHEAD, 4]] + S
    + [["click", 29, 0, 0], ["click", 0, 0, 0], ["button", 0]] + S + [["click", 1, 0, 0]] + S,
    # Items that come and go.
    "dropped_key": give("stone", 8) + S + [["look", 0.0, 90.0], ["action", 4, [0, 0, 0]]] + S
    + [["action", 3, [0, 0, 0]]] + S + [["tick", 50]] + S,
    "dropped_empty": S + [["action", 4, [0, 0, 0]], ["action", 3, [0, 0, 0]]] + S,
    "dropped_window": give("stone", 8) + S + [["click", 36, 0, 0], ["click", -999, 1, 0]] + S + [["click", -999, 0, 0]] + S,
    "dropped_slot": give("stone", 8) + S + [["click", 36, 0, 4]] + S + [["click", 36, 1, 4]] + S,
    "dropped_close": give("stone", 8) + S + [["click", 36, 0, 0], ["close"]] + S
    + [["click", 36, 0, 0], ["click", 1, 1, 0], ["close"]] + S,
    "dropped_close_full": give("dirt", 8) + [["click", 36, 0, 0], ["cmd", f"give @s minecraft:stone {64 * 36}"]] + S
    + [["close"]] + S + [["have", "dirt"]],
    "dropped_creative": [["cmd", "gamemode creative @s"]] + give("stone", 8) + S + [["action", 4, [0, 0, 0]]] + S
    + [["creative", -1, "minecraft:dirt", 5]] + S,
    "dropped_different": [["cmd", "give @s minecraft:stone 1"], ["cmd", "give @s minecraft:stone 1"]] + S
    + [["action", 4, [0, 0, 0]], ["hold", 1], ["action", 4, [0, 0, 0]], ["hold", 0]] + S,
    "picked_up": put(AHEAD, "dirt") + S + dig(AHEAD, 16) + [["tick", 30]] + S,
    "picked_up_many": S + [["console", "summon minecraft:item 0.5 -60 0.5 {Item:{id:\"minecraft:stone\",count:7}}"], ["tick", 30]] + S,
    "picked_up_some": [["cmd", f"give @s minecraft:stone {64 * 35 + 61}"], ["have", "stone"]] + S
    + [["console", "summon minecraft:item 0.5 -60 0.5 {Item:{id:\"minecraft:stone\",count:7}}"], ["tick", 30]] + S
    + [["have", "stone"], ["cmd", "clear @s minecraft:stone 64"], ["tick", 5]] + S + [["have", "stone"]],
    "picked_up_creative": [["cmd", "gamemode creative @s"]] + S
    + [["console", "summon minecraft:item 0.5 -60 0.5 {Item:{id:\"minecraft:stone\",count:7}}"], ["tick", 30]] + S,
    "picked_up_arrow": S + [["console", "summon minecraft:arrow 0.5 -59.9 0.5 {pickup:1b}"], ["tick", 40]] + S + [["have", "arrow"]],
    "given": S + give("stone", 7) + S,
    # The end.
    "death_kill": give("stone", 7) + S + [["cmd", "kill @s"], ["tick", 5]] + S + [["tick", 40]] + S + [["respawn"]] + S
    + [["tick", 20]] + S,
    "death_fall": [["cmd", "tp @s 0.5 -30 0.5"], ["tick", 5]] + S
    + walk(60, 0, -0.49, ground=False, start=(0.5, -30.0, 0.5)) + [["move", [0.5, -60.0, 0.5], True], ["tick", 3]] + S
    + [["respawn"]] + S,
    "death_mob": [["console", "summon minecraft:zombie 3.5 -60 0.5 {NoAI:1b,Silent:1b}"],
                  ["console", "damage Counter 5.5 minecraft:mob_attack by @e[type=minecraft:zombie,limit=1]"]] + S
    + [["tick", 20], ["console", "damage Counter 30 minecraft:mob_attack by @e[type=minecraft:zombie,limit=1]"]] + S
    + [["respawn"]] + S,
    "death_creative": [["cmd", "gamemode creative @s"]] + S + [["cmd", "kill @s"], ["tick", 5]] + S + [["respawn"]] + S,
    "hurt": S + [["console", "damage Counter 2.35 minecraft:generic"]] + S
    + [["tick", 20], ["console", "effect give Counter minecraft:absorption 10 0 true"], ["console", "damage Counter 3 minecraft:generic"]] + S
    + [["console", "effect clear Counter"], ["tick", 20], ["console", "effect give Counter minecraft:resistance 10 1 true"],
       ["console", "damage Counter 5 minecraft:generic"]] + S + [["console", "effect clear Counter"]],
    "fight": [["console", "summon minecraft:zombie 2.5 -60 0.5 {NoAI:1b,Silent:1b,Health:20f}"], ["tick", 30]] + S
    + [["attack", "minecraft:zombie"], ["tick", 30]] + S
    + [["console", "data merge entity @e[type=minecraft:zombie,limit=1] {Health:1f}"], ["attack", "minecraft:zombie"], ["tick", 5]] + S,
    "fight_sword": give("iron_sword") + [["console", "summon minecraft:cow 2.5 -60 0.5 {NoAI:1b,Silent:1b}"], ["tick", 30]] + S
    + [["attack", "minecraft:cow"], ["tick", 30]] + S + [["attack", "minecraft:cow"], ["tick", 30]] + S,
    "fight_creative": [["cmd", "gamemode creative @s"]] + give("iron_sword")
    + [["console", "summon minecraft:cow 2.5 -60 0.5 {NoAI:1b,Silent:1b}"], ["tick", 30]] + S
    + [["attack", "minecraft:cow"], ["tick", 30], ["attack", "minecraft:cow"], ["tick", 30]] + S,
    # Blocks that are opened or used.
    **{
        "opens_" + state.split("[")[0]: window(state)
        for state in (
            "chest", "trapped_chest", "ender_chest", "barrel", "shulker_box", "furnace", "blast_furnace", "smoker",
            "crafting_table", "stonecutter", "loom", "cartography_table", "smithing_table", "grindstone", "anvil",
            "brewing_stand", "beacon", "dropper", "dispenser", "hopper", "enchanting_table", "note_block",
            "bell[attachment=floor]", "lever[face=floor]", "flower_pot", "campfire", "lectern", "cake", "jukebox",
        )
    },
    "opens_covered_chest": [["cmd", "setblock 1 -59 0 minecraft:stone"]] + window("chest"),
    "opens_spectator": [["cmd", "gamemode spectator @s"]] + window("chest"),
    "opens_creative": [["cmd", "gamemode creative @s"]] + window("chest") + window("crafting_table"),
    "note_hit": put(AHEAD, "note_block") + S + [["action", 0, AHEAD], ["action", 1, AHEAD]] + S,
    "pot": give("dandelion", 2) + put(AHEAD, "flower_pot") + S + [["use_on", AHEAD, 4]] + S + [["hold", 5], ["use_on", AHEAD, 4]] + S
    + [["hold", 0]],
    "cake": [["console", "effect give Counter minecraft:hunger 10 255 true"], ["tick", 60]] + window("cake")
    + [["console", "effect clear Counter"]],
    "campfire": give("beef", 2) + put(AHEAD, "campfire") + S + [["use_on", AHEAD, 4]] + S,
    "jukebox": give("music_disc_13", 1) + put(AHEAD, "jukebox") + S + [["use_on", AHEAD, 4]] + S + [["use_on", AHEAD, 4]] + S,
    "cauldron": give("water_bucket", 1) + put(AHEAD, "cauldron") + S + [["use_on", AHEAD, 4]] + S + [["use_on", AHEAD, 4]] + S,
    "bed": put([2, -60, 0], "red_bed[facing=east,part=foot]") + put([3, -60, 0], "red_bed[facing=east,part=head]")
    + [["cmd", "time set night"]] + S + [["use_on", [2, -60, 0], 1], ["tick", 20]] + S + [["tick", 110]] + S
    + [["cmd", "time set day"], ["tick", 5]] + S,
    "enchant": give("iron_sword", 1) + give("lapis_lazuli", 9) + [["cmd", "xp add @s 30 levels"]] + put(AHEAD, "enchanting_table")
    + S + [["use_on", AHEAD, 4], ["click", 29, 0, 0], ["click", 0, 0, 0], ["click", 30, 0, 0], ["click", 1, 0, 0], ["button", 0]] + S
    + [["close"]] + S,
    "breed": give("wheat", 4) + S + [["console", "summon minecraft:cow 2.5 -60 0.5"], ["interact", "minecraft:cow"]] + S
    + [["console", "summon minecraft:cow 2.5 -60 1.5"], ["interact", "minecraft:cow"], ["tick", 120]] + S,
    "saddle": [["console", "summon minecraft:pig 2.5 -60 0.5 {NoAI:1b,equipment:{saddle:{id:\"minecraft:saddle\"}}}"]] + S
    + [["interact", "minecraft:pig"], ["tick", 5]] + S + [["console", "ride Counter dismount"]],
    "fight_player": [["rival", True], ["cmd", "tp Rival 2.5 -60 0.5"], ["console", "gamemode survival Rival"],
                     ["console", "damage Rival 18.5 minecraft:generic"], ["tick", 30]] + S + [["attack", "minecraft:player"], ["tick", 5]] + S
    + [["console", "damage Counter 30 minecraft:player_attack by Rival"], ["tick", 5]] + S + [["respawn"], ["rival", False]],
    "fight_shield": [["console", "item replace entity Counter weapon.mainhand with minecraft:shield"],
                     ["console", "summon minecraft:zombie 0.5 -60 3.5 {NoAI:1b,Silent:1b}"], ["look", 0.0, 0.0]] + S
    + [["use", 0.0, 0.0], ["tick", 20], ["console", "damage Counter 5 minecraft:mob_attack by @e[type=minecraft:zombie,limit=1]"]] + S
    + [["action", 5, [0, 0, 0]]],
    "fight_resisted": [["console", "summon minecraft:cow 2.5 -60 0.5 {NoAI:1b,Silent:1b}"],
                       ["console", "effect give @e[type=minecraft:cow] minecraft:resistance 20 1 true"], ["tick", 30]] + give("iron_sword") + [["tick", 20]] + S
    + [["attack", "minecraft:cow"], ["tick", 30]] + S + [["console", "effect clear @e[type=minecraft:cow]"],
       ["console", "effect give @e[type=minecraft:cow] minecraft:absorption 20 0 true"], ["attack", "minecraft:cow"]] + S,
    "used_crossbow": give("crossbow") + give("arrow", 5) + S + [["use", 0.0, -60.0], ["tick", 30], ["action", 5, [0, 0, 0]]] + S
    + [["use", 0.0, -60.0]] + S,
    "used_food_creative": [["cmd", "gamemode creative @s"]] + give("apple", 3) + S + [["use", 0.0, 0.0], ["tick", 40]] + S,
    "clean_banner": [["cmd", "setblock 1 -60 0 minecraft:water_cauldron[level=3]"],
                     ["console", "give Counter minecraft:white_banner[banner_patterns=[{pattern:\"minecraft:cross\",color:\"red\"}]]"]] + S
    + [["use_on", AHEAD, 4]] + S,
    "jump_after_tp": S + [["cmd", "tp @s 0.5 -60 0.5"], ["tick", 3]] + leap(JUMP) + S,
    "jump_with_look": S + [["turn", [0.5, -59.58, 0.5], 10.0, False], ["turn", [0.5, -60.0, 0.5], 20.0, True]] + S,
    "fly_on_ground": [["cmd", "gamemode creative @s"], ["ground", 1]] + S + [["fly", 1]] + walk(5, 0.3) + S
    + walk(5, 0.2, start=(2.0, FLOOR, 0.5)) + S + [["fly", 0]] + S,
    "water_slope": [["cmd", "fill -2 -61 -2 8 -60 2 minecraft:water"], ["tick", 3]] + S
    + walk(6, 0.3, 0.1, ground=False, start=(0.5, -60.7, 0.5)) + S + [["command", 1], ["tick", 3]]
    + walk(6, 0.3, 0.1, ground=False, start=(2.3, -60.7, 0.5)) + S + [["command", 2]],
    "water_sneak": [["cmd", "fill -2 -61 -2 8 -57 2 minecraft:water"], ["tick", 3], ["input", 0x20]] + S + walk(6, 0.1) + S + [["input", 0]],
    "ladder_in_water": [["cmd", "fill 1 -60 0 1 -56 0 minecraft:stone"],
                        ["cmd", "fill 0 -60 0 0 -56 0 minecraft:ladder[facing=west,waterlogged=true]"], ["tick", 3]] + S
    + walk(6, 0, 0.1, ground=False) + S,
    "ladder_side": [["cmd", "fill 1 -60 0 1 -56 0 minecraft:stone"], ["cmd", "fill 0 -60 0 0 -56 0 minecraft:ladder[facing=west]"]] + S
    + walk(4, -0.05, 0.1, ground=False) + S,
    "fight_hand": [["console", "summon minecraft:cow 2.5 -60 0.5 {NoAI:1b,Silent:1b}"], ["tick", 30]] + S
    + [["attack", "minecraft:cow"]] + S + [["tick", 20], ["attack", "minecraft:cow"]] + S,
    "hurt_little": S + [["console", "damage Counter 0.04 minecraft:generic"]] + S + [["tick", 20],
    ["console", "damage Counter 0.05 minecraft:generic"]] + S + [["tick", 20], ["console", "damage Counter 0.25 minecraft:generic"]] + S,
    "hurt_creative": [["cmd", "gamemode creative @s"]] + S + [["console", "damage Counter 3 minecraft:generic"]] + S,
    # Where the limits of the ways are.
    "air_limit": air() + S + walk(10, 0.24, ground=False, start=(0.5, -50.0, 0.5)) + S
    + walk(10, 0.25, ground=False, start=(2.9, -50.0, 0.5)) + S + air() + walk(10, 0.254, ground=False, start=(0.5, -50.0, 0.5)) + S
    + air() + walk(10, 0.256, ground=False, start=(0.5, -50.0, 0.5)) + S + air()
    + walk(10, 0.264, ground=False, start=(0.5, -50.0, 0.5)) + S + air()
    + walk(10, 0.18, 0, 0.18, ground=False, start=(0.5, -50.0, 0.5)) + S,
    "air_up": air() + S + walk(10, 0.3, 0.4, ground=False, start=(0.5, -50.0, 0.5)) + S
    + walk(10, 0.0, 0.4, ground=False, start=(3.5, -46.0, 0.5)) + S,
    "fly_from_ground": [["cmd", "gamemode creative @s"], ["ground", 1]] + S + [["fly", 1]] + S + walk(1, 0.3, ground=False) + S
    + walk(5, 0.3, ground=False, start=(0.8, FLOOR, 0.5)) + S + [["fly", 0]],
    "walk_slope": S + walk(10, 0.1, 0.05, ground=True) + S,
    "swim_slope": [["cmd", "fill -2 -61 -2 8 -50 2 minecraft:water"], ["tick", 3]] + S
    + walk(10, 0.3, 0.4, ground=False) + S + [["command", 1], ["tick", 3]]
    + walk(10, 0.3, 0.2, ground=False, start=(3.5, -56.0, 0.5)) + S + [["command", 2]],
    "swim_floor": [["cmd", "fill -2 -61 -2 8 -57 2 minecraft:water"], ["tick", 3]] + S + walk(10, 0.1) + S,
    "glide": [["console", "item replace entity Counter armor.chest with minecraft:elytra"]] + air((0.5, -20.0, 0.5))
    + [["move", [0.5, -20.3, 0.5], False], ["command", 6]] + S + walk(20, 0.3, -0.4, ground=False, start=(0.5, -20.3, 0.5)) + S,
    "fall_1": fall(1.0), "fall_1_5": fall(1.5), "fall_1_9": fall(1.9), "fall_1_99": fall(1.99), "fall_2_01": fall(2.01),
    "fall_2_5": fall(2.504), "fall_creative": fall(5.0, [["cmd", "gamemode creative @s"]]),
    "fall_water": fall(5.0, [["cmd", "fill -2 -61 -2 2 -59 2 minecraft:water"]]),
    "fall_hay": fall(5.0, put([0, GRASS, 0], "hay_block")),
    "boat": [["console", "summon minecraft:oak_boat 0.5 -60 1.5"], ["tick", 3]] + S + [["interact", "minecraft:oak_boat"], ["tick", 5]] + S
    + [["vehicle", [0.5 + 0.2 * n, -60.0, 1.5]] for n in range(1, 11)] + S + [["console", "ride Counter dismount"], ["tick", 3]] + S,
    "horse": [["console", "summon minecraft:horse 0.5 -60 2.0 {Tame:1b,NoAI:0b,equipment:{saddle:{id:\"minecraft:saddle\",count:1}}}"], ["tick", 3]]
    + S + [["interact", "minecraft:horse"], ["tick", 5]] + S
    + [["vehicle", [0.5 + 0.2 * n, -60.0, 2.0]] for n in range(1, 11)] + S + [["console", "ride Counter dismount"], ["tick", 3]] + S,
    "minecart": [["cmd", "fill 0 -61 2 12 -61 2 minecraft:redstone_block"], ["cmd", "fill 0 -60 2 12 -60 2 minecraft:powered_rail[shape=east_west,powered=true]"],
                 ["console", "summon minecraft:minecart 0.5 -60 2.5"], ["tick", 3]] + S + [["interact", "minecraft:minecart"],
                 ["console", "data merge entity @e[type=minecraft:minecart,limit=1] {Motion:[0.3d,0d,0d]}"], ["tick", 15]] + S
    + [["console", "ride Counter dismount"], ["tick", 3]] + S,
    # Which items count as used when they break a block, and which blocks count as mined. Every block breaks at once.
    "mined_with": [["console", "attribute Counter minecraft:block_break_speed base set 1024"]] + [
        step for item in ("stick", "stone", "shears", "bow", "flint_and_steel", "trident", "fishing_rod", "brush", "mace", "iron_axe",
                          "iron_hoe", "iron_sword", "iron_spear", "shield", "apple") for step in mined_with(item)],
    "mined_blocks": [step for state in ("stone", "coal_ore", "obsidian", "glass", "oak_leaves", "ice", "snow", "short_grass",
                     "tall_grass[half=lower]", "cobweb", "fire", "tnt", "chest", "ender_chest", "spawner", "water", "bedrock",
                     "oak_sapling", "red_bed[part=foot,facing=east]", "cake", "infested_stone", "redstone_wire", "budding_amethyst")
                     for step in broken(state)] + [["console", "attribute Counter minecraft:block_break_speed base set 1"]],
    # Items on the grass and in the air.
    "used_table": [step for item in (
        "stone", "oak_slab", "lily_pad", "oak_sapling", "painting", "item_frame", "armor_stand", "lead", "name_tag", "saddle",
        "minecart", "end_crystal", "ender_eye", "experience_bottle", "wind_charge", "egg", "splash_potion", "trident", "crossbow",
        "goat_horn", "spyglass", "bundle", "brush", "milk_bucket", "mushroom_stew", "golden_apple", "bread", "glass_bottle",
        "firework_rocket", "fire_charge", "honeycomb", "glow_ink_sac", "red_dye", "compass", "written_book", "book", "knowledge_book",
        "music_disc_13", "candle", "string", "redstone", "carrot", "cocoa_beans", "chest", "oak_boat", "elytra", "shield",
        "leather_boots", "white_wool", "debug_stick", "lava_bucket", "powder_snow_bucket", "cod_bucket", "red_bundle",
    ) for step in used_up(item)],
    "used_at_window": give("stone", 3) + put(AHEAD, "chest") + S + [["use_on", AHEAD, 4]] + S + [["close"], ["input", 0x20],
    ["use_on", AHEAD, 4], ["input", 0]] + S,
    "used_sneaking": give("stone", 3) + put([2, -60, 0], "chest") + [["input", 0x20]] + S + [["use_on", [2, -60, 0], 1]] + S
    + [["input", 0], ["is", [2, -59, 0], "stone"], ["have", "stone"]],
    "used_lever": give("stone", 3) + put(AHEAD, "lever[face=floor]") + S + [["use_on", AHEAD, 4]] + S,
    "used_over_grass": give("stone", 3) + put([2, -60, 0], "short_grass") + S + [["use_on", [2, -60, 0], 1]] + S,
    "used_slab_twice": give("oak_slab", 3) + S + [["use_on", [2, GRASS, 0], 1], ["use_on", [2, -60, 0], 1]] + S,
    "used_lectern": give("written_book", 1) + put(AHEAD, "lectern") + S + [["use_on", AHEAD, 4]] + S + [["use_on", AHEAD, 4]] + S
    + [["close"]] + S,
    "used_bell": put(AHEAD, "bell[attachment=floor,facing=west]") + S + [["use_on", AHEAD, 4]] + S,
    "cleaned": [["cmd", "setblock 1 -60 0 minecraft:water_cauldron[level=3]"],
                ["console", "give Counter minecraft:leather_boots[dyed_color=255]"]] + S + [["use_on", AHEAD, 4]] + S
    + [["cmd", "clear @s"]] + give("red_shulker_box") + [["use_on", AHEAD, 4]] + S,
    "target": give("bow") + give("arrow", 5) + put([1, -59, 0], "target") + S
    + [["look", -90.0, 0.0], ["use", -90.0, 0.0], ["tick", 25], ["action", 5, [0, 0, 0]], ["tick", 10]] + S,
    "villager": [["console", "summon minecraft:villager 2.5 -60 0.5 {NoAI:1b,VillagerData:{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"},Offers:{Recipes:[{buy:{id:\"minecraft:wheat\",count:1},sell:{id:\"minecraft:emerald\",count:1},maxUses:9}]}}"]]
    + give("wheat", 5) + S + [["interact", "minecraft:villager"]] + S + [["click", 30, 0, 0], ["click", 0, 0, 0], ["click", 2, 0, 0]] + S
    + [["close"]] + S,
    "sleep_not": put([2, -60, 0], "red_bed[facing=east,part=foot]") + put([3, -60, 0], "red_bed[facing=east,part=head]")
    + [["cmd", "time set day"]] + S + [["use_on", [2, -60, 0], 1], ["tick", 5]] + S,
    "command_says": S + [["cmd", "time query gametime"]] + S,
    "leave": S + [["rejoin"]] + S + [["rejoin"]] + S,
}

# What the player then has shows that the scene went as it should.
for scene, items in {
    "used_block": ["stone"],
    "used_block_in_the_way": ["stone"],
    "used_block_creative": ["stone"],
    "used_block_adventure": ["stone"],
    "used_torch": ["torch"],
    "used_door": ["oak_door"],
    "used_sign": ["oak_sign"],
    "used_bed": ["red_bed"],
    "used_seeds": ["wheat_seeds"],
    "used_on_nothing": ["stick"],
    "used_last_one": ["stone"],
    "used_at_window": ["stone"],
    "used_lever": ["stone"],
    "used_over_grass": ["stone"],
    "used_slab_twice": ["oak_slab"],
    "used_food_creative": ["apple"],
    "crafted": ["oak_planks", "oak_log"],
    "crafted_all": ["oak_planks"],
    "crafted_throw": ["oak_planks", "oak_log"],
    "crafted_twice": ["oak_planks"],
    "crafted_table": ["stick", "oak_planks"],
    "crafted_creative": ["oak_planks"],
    "dropped_key": ["stone"],
    "dropped_window": ["stone"],
    "dropped_slot": ["stone"],
    "dropped_close": ["stone"],
    "dropped_creative": ["stone"],
    "dropped_different": ["stone"],
    "given": ["stone"],
}.items():
    SCENES[scene] += [["have", item] for item in items]
for scene in ("mined_plant", "mined_tool", "mined_wrong_tool", "mined_with_block", "mined_creative", "mined_door", "mined_under",
              "mined_early", "mined_adventure"):
    SCENES[scene] += [["is", FAR, "air"]]


CLEAN = [
    ["close"],
    ["cmd", "gamemode survival @s"],
    ["console", "effect clear Counter"],
    ["console", "kill @e[type=!minecraft:player]"],
    ["cmd", "clear @s"],
    ["cmd", "fill -4 -60 -4 12 -48 4 minecraft:air"],
    ["cmd", "fill -4 -61 -4 12 -61 4 minecraft:grass_block"],
    ["cmd", "time set 1000"],
    ["cmd", "tp @s 0.5 -60 0.5"],
    ["console", "effect give Counter minecraft:instant_health 1 5 true"],
    ["console", "effect give Counter minecraft:saturation 1 20 true"],
    ["console", "kill @e[type=minecraft:item]"],
    ["ground", 1],
    ["tick", 5],
]


def props(root):
    values = {
        "level-name": "world",
        "level-seed": "1",
        "level-type": "minecraft:flat",
        "generate-structures": "false",
        "online-mode": "false",
        "spawn-protection": "0",
        "view-distance": "4",
        "simulation-distance": "4",
        "server-port": str(PORT),
        "difficulty": "normal",
        "allow-flight": "true",
    }
    with open(os.path.join(root, "server.properties"), "w") as out:
        out.writelines(f"{key}={value}\n" for key, value in values.items())
    with open(os.path.join(root, "eula.txt"), "w") as out:
        out.write("eula=true\n")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--only", nargs="*", default=[])
    args = parser.parse_args()
    server_jar, _ = oracle.fetch_jars("1.21.11", args.work)
    server_jar = os.path.abspath(server_jar)
    generated = os.path.join(args.work, "generated")
    oracle.run_reports(server_jar, generated)
    with open(os.path.join(generated, "reports", "registries.json")) as report:
        report = json.load(report)
    names = {}
    for registry in ("stat_type", "custom_stat", "block", "item", "entity_type"):
        entries = report[f"minecraft:{registry}"]["entries"]
        names[f"minecraft:{registry}"] = sorted(entries, key=lambda name: entries[name]["protocol_id"])
    root = os.path.join(args.work, "server")
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    props(root)
    server = oracle.Server(server_jar, root)
    result = {"version": "1.21.11", "scenes": []}
    try:
        server.wait_for("Done (", 600)
        for rule in ("doMobSpawning false", "spawn_mobs false", "doImmediateRespawn false", "naturalRegeneration false",
                     "natural_health_regeneration false", "keepInventory false", "doDaylightCycle false", "advance_time false"):
            server.send("gamerule " + rule)
        player = Player(server, names)
        server.send(f"op {NAME}")
        player.tick(5)
        for name, steps in SCENES.items():
            if args.only and name not in args.only:
                continue
            if not player.alive:
                player.step("respawn")
            done = []
            try:
                for step in CLEAN:
                    player.step(*step)
                player.sequence = 0
                for step in steps:
                    done.append(player.step(*step))
            except guests.Closed:
                done.append(["thrown out", player.log["events"][-1]])
                player.leave()
                player.join()
            result["scenes"].append({"name": name, "steps": done})
            print(name, flush=True)
            for step in done:
                if step[0] in ("stats", "thrown out") or step[-1] == "nobody there":
                    print("   ", json.dumps(step), flush=True)
            with open(args.out, "w") as out:
                json.dump(result, out)
        # What the file says, while the player is there and after they have left.
        answer, _ = player.ask()
        result["last"] = answer
        server.send("save-all flush")
        server.wait_for("Saved the game", 60)
        folder = os.path.join(root, "world", "stats")
        result["files"] = {}
        for when in ("saved", "left", "stopped"):
            for entry in sorted(os.listdir(folder)):
                with open(os.path.join(folder, entry)) as file:
                    result["files"][f"{when} {entry}"] = file.read()
            if when == "saved":
                player.leave()
                time.sleep(2)
            elif when == "left":
                player.join()
                server.stop()
    finally:
        server.stop()
        with open(args.out, "w") as out:
            json.dump(result, out)
    shutil.copy(os.path.join(root, "server.log"), args.out + ".server.log")


if __name__ == "__main__":
    main()
