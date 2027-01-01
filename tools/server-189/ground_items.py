#!/usr/bin/env python3
"""Asks the real 1.8.9 server, used as a black box, what happens to items and experience orbs on the ground while
their land is not loaded. A small bot is the only player; the land around it loads and unloads as it is teleported.

Usage: ground_items.py --work DIR --out DIR

Protocol 47 as in the Minecraft Wiki ("Java Edition protocol", version 1.8) and crates/mako-protocol.
"""
import argparse
import importlib.util
import json
import os
import re
import shutil
import socket
import struct
import threading
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("oracle", os.path.join(HERE, "..", "worldgen-oracle", "oracle.py"))
oracle = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(oracle)

PORT = 25599
VIEW = 6
NAME = "Probe"


def varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        out.append(b | (0x80 if n else 0))
        if not n:
            return bytes(out)


def take_varint(data, at=0):
    value = shift = 0
    while True:
        b = data[at]
        at += 1
        value |= (b & 0x7F) << shift
        shift += 7
        if not b & 0x80:
            return value, at


def text(s):
    raw = s.encode()
    return varint(len(raw)) + raw


class Bot:
    def __init__(self):
        self.sock = socket.create_connection(("127.0.0.1", PORT), 10)
        self.lock = threading.Lock()
        self.limit = None
        self.play = False
        self.place = None
        self.columns = set()
        self.spawned = []
        self.counts = {}
        self.alive = True
        self.why = None
        self.send(0x00, varint(47) + text("127.0.0.1") + struct.pack(">H", PORT) + varint(2))
        self.send(0x00, text(NAME))
        threading.Thread(target=self.read, daemon=True).start()
        threading.Thread(target=self.tick, daemon=True).start()
        end = time.time() + 30
        while self.place is None:
            if time.time() > end or not self.alive:
                raise SystemExit(f"the bot did not get in: {self.why}")
            time.sleep(0.05)

    def send(self, number, body=b""):
        data = varint(number) + body
        with self.lock:
            if self.limit is not None:
                data = varint(len(data)) + zlib.compress(data) if len(data) >= self.limit else b"\0" + data
            try:
                self.sock.sendall(varint(len(data)) + data)
            except OSError:
                self.alive = False

    def exactly(self, n):
        out = bytearray()
        while len(out) < n:
            part = self.sock.recv(n - len(out))
            if not part:
                raise ConnectionError("closed")
            out += part
        return bytes(out)

    def read(self):
        try:
            while True:
                size = shift = 0
                while True:
                    b = self.exactly(1)[0]
                    size |= (b & 0x7F) << shift
                    shift += 7
                    if not b & 0x80:
                        break
                data = self.exactly(size)
                if self.limit is not None:
                    full, at = take_varint(data)
                    data = zlib.decompress(data[at:]) if full else data[at:]
                number, at = take_varint(data)
                self.handle(number, data[at:])
        except (OSError, ConnectionError) as error:
            self.why = self.why or repr(error)
        self.alive = False

    def handle(self, number, body):
        self.counts[number] = self.counts.get(number, 0) + 1
        if not self.play:
            if number == 0x03:
                self.limit = take_varint(body)[0]
            elif number == 0x02:
                self.play = True
            elif number == 0x00:
                self.why = body.decode("utf-8", "replace")
            return
        if number == 0x00:
            self.send(0x00, body)
        elif number == 0x08:
            x, y, z, yaw, pitch, flags = struct.unpack(">dddffB", body[:33])
            old = self.place or (0.0,) * 5
            x, y, z, yaw, pitch = (v + o if flags >> i & 1 else v for i, (v, o) in enumerate(zip((x, y, z, yaw, pitch), old)))
            self.place = (x, y, z, yaw, pitch)
            self.send(0x06, struct.pack(">dddff?", x, y, z, yaw, pitch, False))
        elif number == 0x21:
            x, z, _, mask = struct.unpack(">ii?H", body[:11])
            (self.columns.add if mask else self.columns.discard)((x, z))
        elif number == 0x26:
            count, at = take_varint(body, 1)
            for i in range(count):
                x, z, _ = struct.unpack(">iiH", body[at + 10 * i : at + 10 * i + 10])
                self.columns.add((x, z))
        elif number in (0x0E, 0x0F, 0x11):
            entity_id, at = take_varint(body)
            names = {0x0E: "object", 0x0F: "mob", 0x11: "orb"}
            self.spawned.append({"packet": names[number], "id": entity_id, "kind": None if number == 0x11 else body[at]})
        elif number == 0x07:
            self.columns.clear()
        elif number == 0x40:
            self.why = body.decode("utf-8", "replace")

    def tick(self):
        while self.alive:
            if self.place:
                self.send(0x03, b"\1")
            time.sleep(0.05)

    def respawn(self):
        self.send(0x16, varint(0))

    def leave(self):
        self.sock.close()


class Server(oracle.Server):
    """Lines that are written together run in one server tick, which the two clock readings prove."""

    def batch(self, *commands):
        while not self.lines.empty():
            self.lines.get_nowait()
        self.proc.stdin.write("".join(c + "\n" for c in commands) + "time query daytime\n")
        self.proc.stdin.flush()
        out = []
        end = time.time() + 60
        while time.time() < end:
            line = self.lines.get(timeout=60)
            line = line.split("]: ", 1)[-1].rstrip("\n")
            if line.startswith("Time is ") and self.last(commands, out):
                return out
            out.append(line)
        raise SystemExit("no answer from the server")

    @staticmethod
    def last(commands, out):
        wanted = sum(c == "time query gametime" for c in commands)
        return sum(line.startswith("Time is ") for line in out) >= wanted


NUMBER = r"(-?[0-9.]+(?:E-?[0-9]+)?)"


def entity(line):
    body = line[line.index("{") :]

    def triple(key):
        m = re.search(key + r":\[0:" + NUMBER + "d,1:" + NUMBER + "d,2:" + NUMBER + r"d\]", body)
        return [float(v) for v in m.groups()] if m else None

    value = re.search(r"Value:(-?\d+)s", body)
    age = re.search(r"Age:(-?\d+)s", body)
    return {
        "kind": "orb" if value else "item",
        "value": int(value.group(1)) if value else None,
        "item": (re.search(r'id:"([^"]+)"', body) or [None, None])[1],
        "age": int(age.group(1)) if age else None,
        "pos": triple("Pos"),
        "motion": triple("Motion"),
        "on_ground": "OnGround:1b" in body,
    }


class Log:
    def __init__(self, server):
        self.server = server
        self.shots = []

    def look(self, label, *first):
        out = self.server.batch(
            *first,
            "time query gametime",
            "entitydata @e[type=Item] {}",
            "entitydata @e[type=XPOrb] {}",
            "time query gametime",
        )
        clocks = [int(line.split()[-1]) for line in out if line.startswith("Time is ")]
        found = [entity(line) for line in out if "Pos:[" in line]
        others = [line for line in out if "Pos:[" not in line and not line.startswith("Time is ")]
        shot = {"label": label, "time": clocks[0], "same_tick": clocks[0] == clocks[-1], "entities": found, "other": others}
        self.shots.append(shot)
        print(label, clocks, len(found), others[:4], flush=True)
        return shot

    def watch(self, label, seconds):
        end = time.time() + seconds
        while time.time() < end:
            self.look(label)
            time.sleep(0.1)

    def saved(self, label, world, columns):
        """What the region files hold."""
        out = []
        for cx, cz, nbt in oracle.region_chunks(os.path.join(world, "region")):
            level = nbt["Level"]
            if (cx, cz) not in columns:
                continue
            for e in level.get("Entities", []):
                if e["id"] in ("Item", "XPOrb"):
                    out.append(
                        {
                            "kind": "orb" if e["id"] == "XPOrb" else "item",
                            "value": e.get("Value"),
                            "item": e.get("Item", {}).get("id"),
                            "age": e["Age"],
                            "pos": e["Pos"],
                            "motion": e["Motion"],
                            "column": [cx, cz],
                            "last_update": level.get("LastUpdate"),
                        }
                    )
        self.shots.append({"label": label, "file": True, "entities": out})
        print(label, out, flush=True)


def item(x, y, z, name, age=0, motion=(0.0, 0.0, 0.0)):
    m = ",".join(f"{v}d" for v in motion)
    return (
        f"summon Item {x} {y} {z} {{Item:{{id:\"minecraft:{name}\",Count:1b}},Age:{age}s,PickupDelay:32767s,Motion:[{m}]}}"
    )


def orb(x, y, z, value, age=0):
    return f"summon XPOrb {x} {y} {z} {{Value:{value}s,Age:{age}s}}"


def write_properties(root, props):
    with open(os.path.join(root, "server.properties"), "w") as f:
        f.writelines(f"{k}={v}\n" for k, v in props.items())


def start(jar, root):
    server = Server(jar, root)
    server.wait_for("Done (", 300)
    for rule in ("doMobSpawning false", "doDaylightCycle false"):
        server.send("gamerule " + rule)
    return server


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    jar, _ = oracle.fetch_jars("1.8.9", args.work)
    jar = os.path.abspath(jar)
    root = os.path.join(args.work, "ground-items")
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    with open(os.path.join(root, "eula.txt"), "w") as f:
        f.write("eula=true\n")
    props = {
        "level-seed": "5",
        "level-name": "world",
        "level-type": "FLAT",
        "generate-structures": "false",
        "online-mode": "false",
        "view-distance": str(VIEW),
        "server-port": str(PORT),
        "spawn-monsters": "false",
        "spawn-animals": "false",
        "spawn-npcs": "false",
        "allow-flight": "true",
        "gamemode": "1",
        "difficulty": "0",
    }
    write_properties(root, props)
    world = os.path.join(root, "world")
    result = {"version": "1.8.9", "view_distance": VIEW, "parts": {}}
    server = start(jar, root)
    try:
        bot = Bot()
        log = Log(server)

        # A step away: the last column that moves, before and after the player goes one column away.
        server.send(f"tp {NAME} 4008.5 4 8.5")
        time.sleep(6)
        for d in (48, 64):
            server.send(item(4008.5 + d, 4, 8.5, "stone"))
            server.send(item(4008.5 - d, 4, 8.5, "dirt"))
        time.sleep(1)
        log.look("near")
        time.sleep(2)
        log.look("near later")
        log.look("step", f"tp {NAME} 3992.5 4 8.5")
        time.sleep(2)
        log.look("step soon")
        time.sleep(3)
        log.look("step later")
        result["parts"]["step"], log.shots = log.shots, []

        # Every entity has a number of its own.
        server.send(f"tp {NAME} 8008.5 4 8.5")
        time.sleep(4)
        bot.spawned.clear()
        print(bot.counts, bot.alive, bot.why, bot.place, len(bot.columns), flush=True)
        for round_ in range(3):
            server.send(f"summon Cow {8010 + round_}.5 4 20.5")
            server.send(orb(8010.5 + round_, 4, 24.5, 1))
            server.send(item(8010.5 + round_, 4, 28.5, "stone"))
            server.send(f"summon PrimedTnt {8010 + round_}.5 4 32.5 {{Fuse:80}}")
            server.send(f"summon Arrow {8010 + round_}.5 9 36.5")
        time.sleep(3)
        result["numbers"] = list(bot.spawned)
        print(result["numbers"], bot.counts, bot.alive, bot.why, flush=True)
    finally:
        server.stop()
        shutil.copy(os.path.join(root, "server.log"), os.path.join(args.out, "server.log"))
        with open(os.path.join(args.out, "ground-items.json"), "w") as f:
            json.dump(result, f)


if __name__ == "__main__":
    main()
