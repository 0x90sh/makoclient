"""A player of protocol 47 that writes down what the real 1.8.9 server tells it, and the server it plays on.

The server is a black box: its jar comes from Mojang's version manifest at run time and is never kept or read.
Packets as on the Minecraft Wiki ("Java Edition protocol", version 1.8) and in crates/mako-protocol.
"""
import importlib.util
import json
import os
import queue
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

ITEMS = {}
with open(os.path.join(HERE, "..", "..", "crates", "mako-client-base", "src", "item-registry-189.txt"), encoding="utf-8") as f:
    for line in f:
        if line.startswith("minecraft:"):
            name, number = line.split()
            ITEMS[int(number)] = name

# The names of the blocks in the order of their numbers, from our own table.
with open(os.path.join(HERE, "..", "..", "crates", "mako-world", "src", "blocks.rs"), encoding="utf-8") as f:
    TABLE = f.read()
TABLE = TABLE[TABLE.index("BLOCKS: ") :]
BLOCKS = re.findall(r'\b\w+\(\s*"([a-z_0-9]+)"', TABLE[: TABLE.index("\n];")])


def varint(n):
    n &= 0xFFFFFFFF
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        out.append(b | (0x80 if n else 0))
        if not n:
            return bytes(out)


def text(s):
    raw = s.encode()
    return varint(len(raw)) + raw


def block_at(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (y & 0xFFF) << 26 | (z & 0x3FFFFFF))


class Num:
    def __init__(self, tag, value):
        self.tag, self.value = tag, value


def nbt_payload(v):
    """The tag number and bytes of a Python value; numbers go in Num with their tag."""
    if isinstance(v, Num):
        return v.tag, struct.pack({1: ">b", 2: ">h", 3: ">i", 4: ">q", 5: ">f", 6: ">d"}[v.tag], v.value)
    if isinstance(v, str):
        raw = v.encode()
        return 8, struct.pack(">H", len(raw)) + raw
    if isinstance(v, list):
        parts = [nbt_payload(x) for x in v]
        return 9, struct.pack(">bi", parts[0][0] if parts else 0, len(parts)) + b"".join(p[1] for p in parts)
    out = b""
    for key, value in v.items():
        tag, body = nbt_payload(value)
        raw = key.encode()
        out += struct.pack(">bH", tag, len(raw)) + raw + body
    return 10, out + b"\0"


def slot_bytes(item=None, count=1, damage=0, tag=None):
    if item is None:
        return struct.pack(">h", -1)
    return struct.pack(">hbh", item, count, damage) + (b"\0" if tag is None else b"\x0a\0\0" + nbt_payload(tag)[1])


class Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, fmt):
        size = struct.calcsize(fmt)
        out = struct.unpack(fmt, self.data[self.at : self.at + size])
        self.at += size
        return out[0] if len(out) == 1 else out

    def bytes(self, n):
        out = self.data[self.at : self.at + n]
        self.at += n
        return out

    def varint(self):
        value = shift = 0
        while True:
            b = self.data[self.at]
            self.at += 1
            value |= (b & 0x7F) << shift
            shift += 7
            if not b & 0x80:
                return value - (1 << 32) if value >> 31 else value

    def text(self):
        return self.bytes(self.varint()).decode("utf-8", "replace")

    def position(self):
        v = self.take(">Q")
        x, y, z = v >> 38, v >> 26 & 0xFFF, v & 0x3FFFFFF
        return [x - (1 << 26) if x >> 25 else x, y, z - (1 << 26) if z >> 25 else z]

    def nbt(self):
        tag = self.take(">b")
        if tag == 0:
            return None
        self.bytes(self.take(">H"))
        return self.payload(tag)

    def payload(self, tag):
        simple = {1: ">b", 2: ">h", 3: ">i", 4: ">q", 5: ">f", 6: ">d"}
        if tag in simple:
            return self.take(simple[tag])
        if tag == 7:
            return list(self.bytes(self.take(">i")))
        if tag == 8:
            return self.bytes(self.take(">H")).decode("utf-8", "replace")
        if tag == 9:
            inner, n = self.take(">bi")
            return [self.payload(inner) for _ in range(n)]
        if tag == 10:
            out = {}
            while True:
                t = self.take(">b")
                if t == 0:
                    return out
                key = self.bytes(self.take(">H")).decode("utf-8", "replace")
                out[key] = self.payload(t)
        n = self.take(">i")
        return [self.take(">i") for _ in range(n)]

    def slot(self):
        item = self.take(">h")
        if item < 0:
            return None
        count, damage = self.take(">bh")
        out = {"item": item, "count": count, "damage": damage}
        tag = self.nbt()
        if tag is not None:
            out["tag"] = tag
        return out

    def metadata(self):
        out = {}
        while True:
            head = self.take(">B")
            if head == 127:
                return out
            kind, index = head >> 5, head & 31
            if kind == 4:
                out[index] = self.text()
            elif kind == 5:
                out[index] = self.slot()
            elif kind in (6, 7):
                out[index] = list(self.take(">iii" if kind == 6 else ">fff"))
            else:
                out[index] = self.take({0: ">b", 1: ">h", 2: ">i", 3: ">f"}[kind])


class Bot:
    def __init__(self, server, name, port):
        self.server, self.name = server, name
        self.sock = socket.create_connection(("127.0.0.1", port), 10)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.lock = threading.Lock()
        self.news = threading.Condition()
        self.limit = None
        self.play = False
        self.place = None
        self.own = None
        self.mark = 0
        self.marks = 0
        self.events = []
        self.living = {}
        self.health = 20.0
        self.slots = {}
        self.alive = True
        self.why = None
        self.send(0x00, varint(47) + text("127.0.0.1") + struct.pack(">H", port) + varint(2))
        self.send(0x00, text(name))
        threading.Thread(target=self.read, daemon=True).start()
        threading.Thread(target=self.tick, daemon=True).start()
        end = time.time() + 60
        while self.place is None:
            if time.time() > end or not self.alive:
                raise SystemExit(f"{name} did not get in: {self.why}")
            time.sleep(0.02)

    def send(self, number, body=b""):
        data = varint(number) + body
        with self.lock:
            if self.limit is not None:
                data = varint(len(data)) + zlib.compress(data) if len(data) >= self.limit else b"\0" + data
            try:
                self.sock.sendall(varint(len(data)) + data)
            except OSError:
                self.alive = False

    def read(self):
        stream = self.sock.makefile("rb", 1 << 16)
        try:
            while True:
                size = shift = 0
                while True:
                    b = stream.read(1)
                    if not b:
                        raise ConnectionError("closed")
                    size |= (b[0] & 0x7F) << shift
                    shift += 7
                    if not b[0] & 0x80:
                        break
                data = stream.read(size)
                if self.limit is not None:
                    r = Reader(data)
                    full = r.varint()
                    data = zlib.decompress(data[r.at :]) if full else data[r.at :]
                r = Reader(data)
                number = r.varint()
                with self.news:
                    self.handle(number, r)
                    self.news.notify_all()
        except (OSError, ConnectionError) as error:
            self.why = self.why or repr(error)
        self.alive = False
        with self.news:
            self.news.notify_all()

    def note(self, kind, **values):
        self.events.append({"kind": kind, "at": time.monotonic(), **values})

    def handle(self, number, r):
        if not self.play:
            if number == 0x03:
                self.limit = r.varint()
            elif number == 0x02:
                self.play = True
            elif number == 0x00:
                self.why = r.text()
            return
        if number == 0x00:
            self.send(0x00, r.data[r.at :])
        elif number == 0x01:
            self.own = r.take(">i")
        elif number == 0x02:
            line = r.text()
            m = re.search(r'"#(\d+)#"', line)
            if m:
                self.mark = int(m.group(1))
            else:
                self.note("chat", text=line)
        elif number == 0x06:
            health = r.take(">f")
            food = r.varint()
            self.health = health
            self.note("health", health=health, food=food, saturation=r.take(">f"))
        elif number == 0x08:
            x, y, z, yaw, pitch, flags = r.take(">dddffB")
            old = self.place or (0.0,) * 5
            self.place = tuple(v + o if flags >> i & 1 else v for i, (v, o) in enumerate(zip((x, y, z, yaw, pitch), old)))
            self.send(0x06, struct.pack(">dddff?", *self.place, True))
        elif number == 0x0B:
            self.note("animation", id=r.varint(), animation=r.take(">B"))
        elif number == 0x0E:
            entity = r.varint()
            kind = r.take(">b")
            pos = [v / 32 for v in r.take(">iii")]
            r.take(">bb")
            data = r.take(">i")
            self.note("object", id=entity, object=kind, pos=pos, data=data)
        elif number == 0x0F:
            entity = r.varint()
            kind = r.take(">B")
            pos = [v / 32 for v in r.take(">iii")]
            self.living[entity] = (kind, pos)
            self.note("mob", id=entity, mob=kind, pos=pos)
        elif number == 0x11:
            self.note("orb", id=r.varint(), pos=[v / 32 for v in r.take(">iii")], value=r.take(">h"))
        elif number == 0x12:
            self.note("velocity", id=r.varint(), velocity=list(r.take(">hhh")))
        elif number == 0x13:
            for _ in range(r.varint()):
                self.living.pop(r.varint(), None)
        elif number == 0x1A:
            entity, status = r.take(">ib")
            self.note("status", id=entity, status=status)
        elif number == 0x1C:
            entity = r.varint()
            self.note("metadata", id=entity, own=entity == self.own, data=r.metadata())
        elif number == 0x22:
            cx, cz = r.take(">ii")
            for _ in range(r.varint()):
                xz, y = r.take(">BB")
                state = r.varint()
                self.note("block", pos=[cx * 16 + (xz >> 4), y, cz * 16 + (xz & 15)], id=state >> 4, meta=state & 15)
        elif number == 0x23:
            pos = r.position()
            state = r.varint()
            self.note("block", pos=pos, id=state >> 4, meta=state & 15)
        elif number == 0x27:
            x, y, z, radius = r.take(">ffff")
            r.bytes(3 * r.take(">i"))
            self.note("explosion", pos=[x, y, z], radius=radius, motion=list(r.take(">fff")))
        elif number == 0x28:
            effect = r.take(">i")
            self.note("effect", effect=effect, pos=r.position(), data=r.take(">i"), everywhere=r.take(">?"))
        elif number == 0x29:
            name = r.text()
            pos = [v / 8 for v in r.take(">iii")]
            self.note("sound", name=name, pos=pos, volume=r.take(">f"), pitch=r.take(">B") / 63)
        elif number == 0x2F:
            window, slot = r.take(">bh")
            stack = r.slot()
            if window == 0:
                self.slots[slot] = stack
            self.note("slot", window=window, slot=slot, stack=stack)
        elif number == 0x30:
            window = r.take(">B")
            stacks = [r.slot() for _ in range(r.take(">h"))]
            if window == 0:
                self.slots = dict(enumerate(stacks))
        elif number == 0x34:
            map_id = r.varint()
            scale = r.take(">b")
            icons = []
            for _ in range(r.varint()):
                icons.append(list(r.take(">Bbb")))
            columns = r.take(">B")
            patch = None
            if columns:
                rows, x, z = r.take(">BBB")
                patch = {"columns": columns, "rows": rows, "x": x, "z": z, "data": list(r.bytes(r.varint()))}
            self.note("map", map=map_id, scale=scale, icons=icons, patch=patch)
        elif number == 0x35:
            pos = r.position()
            action = r.take(">B")
            self.note("tile", pos=pos, action=action, tag=r.nbt())
        elif number == 0x36:
            self.note("sign_editor", pos=r.position())
        elif number == 0x2D:
            self.note("window", id=r.take(">B"), type=r.text())
        elif number == 0x40:
            self.why = r.text()

    def tick(self):
        while self.alive:
            if self.place:
                self.send(0x03, b"\1")
            time.sleep(0.05)

    def fence(self, times=2):
        """Waits until the server has worked through everything sent before."""
        for _ in range(times):
            with self.news:
                self.marks += 1
                mark = self.marks
            self.server.send(f'tellraw {self.name} {{"text":"#{mark}#"}}')
            with self.news:
                end = time.time() + 60
                while self.mark < mark:
                    if not self.alive or time.time() > end:
                        raise SystemExit(f"{self.name} waits in vain: {self.why}")
                    self.news.wait(1)

    def take(self):
        with self.news:
            out, self.events = self.events, []
        return out

    def act(self, *calls, fences=3, others=()):
        """Runs the calls and gives back what this player, and the others, were told."""
        for bot in (self, *others):
            bot.fence(1)
            bot.take()
        for call in calls:
            call()
        for bot in (self, *others):
            bot.fence(fences)
        seen = [bot.take() for bot in (self, *others)]
        return seen if others else seen[0]

    def hold(self, slot):
        self.send(0x09, struct.pack(">h", slot))

    def look(self, yaw, pitch=0.0):
        self.send(0x05, struct.pack(">ff?", yaw, pitch, True))

    def move(self, x, y, z, ground):
        self.place = (x, y, z, *self.place[3:])
        self.send(0x04, struct.pack(">ddd?", x, y, z, ground))

    def use_on(self, pos, face=1, cursor=(8, 8, 8)):
        self.send(0x08, block_at(*pos) + struct.pack(">B", face) + slot_bytes() + bytes(cursor))

    def use(self):
        self.send(0x08, block_at(-1, -1, -1) + b"\xff" + slot_bytes() + b"\0\0\0")

    def release(self):
        self.send(0x07, b"\x05" + block_at(0, 0, 0) + b"\0")

    def dig(self, status, pos, face=1):
        self.send(0x07, struct.pack(">B", status) + block_at(*pos) + struct.pack(">B", face))

    def attack(self, entity):
        self.send(0x02, varint(entity) + varint(1))

    def interact(self, entity):
        self.send(0x02, varint(entity) + varint(0))

    def action(self, number):
        self.send(0x0B, varint(self.own) + varint(number) + varint(0))

    def plugin(self, channel, data):
        self.send(0x17, text(channel) + data)

    def respawn(self):
        self.send(0x16, varint(0))


class Server(oracle.Server):
    writing = threading.Lock()

    def send(self, command):
        with self.writing:
            super().send(command)

    def ask(self, *commands):
        """The console lines that the commands answer with."""
        while not self.lines.empty():
            self.lines.get_nowait()
        self.send("\n".join(commands) + "\ntime query gametime")
        out = []
        end = time.time() + 60
        while time.time() < end:
            try:
                line = self.lines.get(timeout=5)
            except queue.Empty:
                continue
            line = line.split("]: ", 1)[-1].rstrip("\n")
            if line.startswith("Time is "):
                return out
            out.append(line)
        raise SystemExit("no answer from the server")

    def give(self, name, slot, item, count=1, damage=0, tag=""):
        self.send(f"replaceitem entity {name} {slot} {ITEMS[item]} {count} {damage} {tag}".rstrip())

    def join(self, name):
        return Bot(self, name, self.port)


def start(work, folder, port, **more):
    jar, _ = oracle.fetch_jars("1.8.9", work)
    root = os.path.join(work, folder)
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
        "view-distance": "4",
        "server-port": str(port),
        "spawn-monsters": "false",
        "spawn-animals": "true",
        "spawn-npcs": "false",
        "allow-flight": "true",
        "spawn-protection": "0",
        "gamemode": "0",
        "difficulty": "2",
        "max-players": "60",
        "max-tick-time": "-1",
        "network-compression-threshold": "1024",
    }
    props.update({k.replace("_", "-"): str(v) for k, v in more.items()})
    with open(os.path.join(root, "server.properties"), "w") as f:
        f.writelines(f"{k}={v}\n" for k, v in props.items())
    server = Server(os.path.abspath(jar), root)
    server.port, server.folder = port, root
    server.wait_for("Done (", 300)
    for rule in ("doMobSpawning false", "doDaylightCycle false", "naturalRegeneration false", "doFireTick false", "keepInventory true"):
        server.send("gamerule " + rule)
    server.send("time set 6000")
    server.send("weather clear 1000000")
    return server


def write(path, value):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(value, f, indent=1)
