#!/usr/bin/env python3
"""Two guests at one box, asked from the real 1.21.11 server as a black box (no game code is read).

Starts the server in a flat world, joins it as two players (`tools/lan-guest.py`) and writes down what each of
them is told while they open, fill, leave and break shulker boxes, ender chests, chests and barrels, and how many
stacks of the creative inventory the server lets a player throw at once.

Usage: box-viewers.py --work DIR --out FILE
"""
import argparse
import importlib.util
import json
import os
import re
import struct
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "worldgen-oracle"))
from oracle import Server, fetch_jars  # noqa: E402

SPEC = importlib.util.spec_from_file_location("lan_guest", os.path.join(HERE, "..", "lan-guest.py"))
lan = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(lan)

ITEMS = os.path.join(HERE, "..", "..", "crates/mako-difftest/traces/1.21.11-creative-clicks/items.json")
PORT = 25581
AT = (0, -60, 2)
OPEN, CONTENT, SLOT, CLOSED = 0x39, 0x12, 0x14, 0x11
WANTED = {0x07: "block_event", 0x08: "block_update", 0x73: "sound", OPEN: "open_screen", CONTENT: "content", SLOT: "slot",
          0x5E: "cursor", CLOSED: "closed", 0x06: "block_entity_data"}


def position(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | y & 0xFFF)


class Player:
    def __init__(self, name, began):
        self.name, self.began, self.events = name, began, []
        self.window = self.state = self.sequence = 0
        self.lock, self.ready, self.stop = threading.Lock(), threading.Event(), False
        self.gone = threading.Event()
        threading.Thread(target=self.live, daemon=True).start()
        if not self.ready.wait(60):
            raise SystemExit(f"{name} did not get in")

    def live(self):
        guest = self.guest = lan.Guest(("127.0.0.1", PORT), {"events": []})
        plain = guest.send

        def send(*args):
            with self.lock:
                plain(*args)

        guest.send = send
        guest.send(0x00, lan.varint(lan.PROTOCOL) + lan.string("127.0.0.1") + struct.pack(">H", PORT) + lan.varint(2))
        guest.send(0x00, lan.string(self.name) + bytes(16))
        try:
            while not self.stop:
                found = guest.read(0.05)
                if found:
                    self.packet(guest, *found)
        except lan.Closed:
            pass
        finally:
            guest.sock.close()
            self.gone.set()

    def packet(self, guest, packet_id, body):
        if guest.state == "login":
            return lan.in_login(guest, {}, None, None, packet_id, body)
        if guest.state == "configuration":
            return lan.in_configuration(guest, packet_id, body)
        lan.in_play(guest, packet_id, body)
        if packet_id == 0x30:
            self.ready.set()
        if packet_id == OPEN:
            self.window = lan.read_varint(body, 0)[0]
        if packet_id in (CONTENT, SLOT):
            window, i = lan.read_varint(body, 0)
            if window == self.window:
                self.state = lan.read_varint(body, i)[0]
        if packet_id in WANTED:
            self.events.append({"ms": int((time.monotonic() - self.began) * 1000), "kind": WANTED[packet_id], "body": body.hex()})

    def use(self):
        self.sequence += 1
        self.guest.send(0x3F, lan.varint(0) + position(*AT) + lan.varint(2) + struct.pack(">fff", 0.5, 0.5, 0.0)
                        + b"\0\0" + lan.varint(self.sequence))

    def close(self):
        self.guest.send(0x12, lan.varint(self.window))

    def shift(self, slot):
        self.guest.send(0x11, lan.varint(self.window) + lan.varint(self.state) + struct.pack(">hb", slot, 0)
                        + lan.varint(1) + lan.varint(0) + b"\0")

    def dig(self):
        self.sequence += 1
        self.guest.send(0x28, lan.varint(0) + position(*AT) + b"\x02" + lan.varint(self.sequence))

    def creative(self, slot, item, count):
        self.guest.send(0x37, struct.pack(">h", slot) + lan.varint(count) + lan.varint(item) + b"\0\0")

    def leave(self):
        self.stop = True
        self.gone.wait(5)


class Probe:
    def __init__(self, server):
        self.server, self.began, self.scenes = server, time.monotonic(), []
        self.one, self.two = Player("One", self.began), Player("Two", self.began)
        for command in ("gamerule send_command_feedback true", "gamerule spawn_mobs false", "difficulty peaceful"):
            server.send(command)
        time.sleep(2)

    def say(self, *commands):
        for command in commands:
            self.server.send(command)

    def ask(self, command, pattern, timeout=20):
        self.server.send(command)
        return self.server.wait_for(pattern, timeout).strip()

    def scene(self, name, block, *steps, mode="creative"):
        x, y, z = AT
        self.say(f"gamemode {mode} @a", "clear @a", "kill @e[type=item]", "tp One 0.5 -60 0.5 0 20", "tp Two 1.5 -60 0.5 20 20",
                 f"setblock {x} {y} {z} air", f"setblock {x} {y} {z} {block}")
        time.sleep(1)
        for player in (self.one, self.two):
            player.events.clear()
        done = []
        for step in steps:
            name_of_step, act = step
            done.append({"ms": int((time.monotonic() - self.began) * 1000), "does": name_of_step})
            act()
            time.sleep(1)
        entry = {"scene": name, "block": block, "steps": done, "one": list(self.one.events), "two": list(self.two.events)}
        self.server.send("say items")
        self.server.wait_for("[Server] items", 20)
        self.server.send("execute as @e[type=item] run data get entity @s Item")
        self.server.send("say done")
        entry["items"] = []
        while True:
            line = self.server.wait_for("", 20).strip()
            if "[Server] done" in line:
                break
            if "entity data" in line:
                entry["items"].append(line.split("entity data: ", 1)[-1])
        self.scenes.append(entry)

    def viewers(self):
        one, two = self.one, self.two
        for block in ("red_shulker_box", "ender_chest[facing=north]", "chest[facing=north]", "barrel[facing=up]"):
            self.scene(f"two_at_{block.split('[')[0]}", block, ("one opens", one.use), ("two opens", two.use),
                       ("one closes", one.close), ("two closes", two.close))
        give = lambda: self.say("item replace entity One hotbar.0 with minecraft:apple 5")
        for block in ("red_shulker_box", "ender_chest[facing=north]", "chest[facing=north]"):
            self.scene(f"fill_{block.split('[')[0]}", block, ("one gets apples", give), ("one opens", one.use),
                       ("two opens", two.use), ("one puts them in", lambda: one.shift(54)), ("one closes", one.close),
                       ("two closes", two.close), mode="survival")
        box = 'red_shulker_box{Items:[{Slot:0b,id:"minecraft:apple",count:5}]}'
        for mode in ("creative", "survival"):
            self.say("attribute Two minecraft:block_break_speed base set 1000")
            self.scene(f"broken_while_open_{mode}", box, ("one opens", one.use), ("two breaks it", two.dig), mode=mode)
        self.scene("walks_away", "red_shulker_box", ("one opens", one.use), ("one is far", lambda: self.say("tp One 0.5 -60 -9.5")))
        self.scene("spectator", box, ("one looks on", lambda: self.say("gamemode spectator One")), ("one opens", one.use), ("one closes", one.close))

    def flood(self, only_fresh):
        listing = {entry["name"]: entry["id"] for entry in json.load(open(ITEMS, encoding="utf-8"))}
        sword = listing["minecraft:diamond_sword"]

        def count():
            line = self.ask("execute if entity @e[type=item]", "Test ")
            found = re.search(r"[Cc]ount: (\d+)", line)
            return int(found.group(1)) if found else 0

        def throw(many, pause=0, item=sword, size=1, who=self.one):
            """How many of them lie there a second later. They fly away from the player, who would take them."""
            self.say(f"tp {who.name} 0.5 -60 0.5 180 -30", "kill @e[type=item]")
            time.sleep(0.3)
            began, landed = time.monotonic(), 0
            for _ in range(many):
                who.creative(-1, item, size)
                time.sleep(pause)
            took = time.monotonic() - began
            time.sleep(0.5)
            landed += count()
            return {"sent": many, "pause": pause, "seconds": round(took, 2), "size": size, "landed": landed}

        self.floods = []
        # Players who have thrown nothing yet.
        self.say("gamemode creative One", "gamemode creative Two")
        time.sleep(1)
        for who in (self.one, self.two):
            self.floods.append({"fresh": who.name, **throw(2000, who=who)})
        if only_fresh:
            return
        self.say("gamemode spectator Two")
        for many, pause in ((1, 0), (50, 0), (2000, 0), (2000, 0), (600, 0.05), (150, 0.2), (40, 1.0)):
            time.sleep(40)
            self.floods.append(throw(many, pause))
        # How fast room comes back after a flood.
        for wait in (1, 2, 5, 10, 20):
            time.sleep(40)
            throw(2000)
            time.sleep(wait)
            self.floods.append({"after": wait, **throw(2000)})
        time.sleep(40)
        for item, size in ((sword, 1), (sword, 2), (listing["minecraft:stone"], 64), (listing["minecraft:stone"], 65),
                           (listing["minecraft:stone"], 99), (listing["minecraft:ender_pearl"], 17)):
            self.floods.append({"item": item, **throw(1, 0, item, size)})
        self.say("gamemode survival One")
        time.sleep(1)
        self.floods.append({"mode": "survival", **throw(1)})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--fresh", action="store_true", help="only how many a player may throw who has thrown nothing yet")
    args = parser.parse_args()
    jar, _ = fetch_jars("1.21.11", args.work)
    root = os.path.join(args.work, "viewers")
    os.makedirs(root, exist_ok=True)
    with open(os.path.join(root, "eula.txt"), "w") as file:
        file.write("eula=true\n")
    with open(os.path.join(root, "server.properties"), "w") as file:
        for key, value in {"level-type": "minecraft\\:flat", "online-mode": "false", "server-port": PORT, "spawn-protection": 0,
                           "view-distance": 4, "simulation-distance": 4, "pause-when-empty-seconds": 0,
                           "allow-flight": "true"}.items():
            file.write(f"{key}={value}\n")
    server = Server(os.path.abspath(jar), root)
    try:
        server.wait_for("Done (", 300)
        probe = Probe(server)
        try:
            if not args.fresh:
                probe.viewers()
            probe.flood(args.fresh)
        finally:
            with open(args.out, "w") as file:
                json.dump({"scenes": probe.scenes, "floods": getattr(probe, "floods", [])}, file, indent=1)
    finally:
        server.stop()


if __name__ == "__main__":
    main()
