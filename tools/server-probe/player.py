#!/usr/bin/env python3
"""A player without a picture for the real 1.21.11 server, and the server to go with it, for probes that need
somebody who opens windows and clicks. No game code is read: packets are those of the Minecraft Wiki ("Java
Edition protocol/Packets") as `mako-protocol` writes them.

Every click here carries an outdated state number. The server answers such a click at once with the whole window, so
thousands of questions fit into one tick and the answers keep their order. `ask()` is a click beside the window, whose
answer is kept; the answers to the other clicks are dropped. Commands and clicks that are under way together can
overtake each other, so `sync()` waits for all clicks first and then for all commands.
"""
import collections
import json
import os
import shutil
import socket
import struct
import sys
import threading
import time
import uuid
import zipfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "worldgen-oracle"))
import oracle  # noqa: E402

PORT = 25599
PROTOCOL = 774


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


def read_position(data, i):
    value = struct.unpack(">q", data[i:i + 8])[0]
    x, z, y = value >> 38, value << 26, value << 52
    signed = lambda v: ((v + (1 << 63)) % (1 << 64)) - (1 << 63)
    return [x, signed(y) >> 52, signed(z) >> 38]


def nbt(data, i, kind):
    sizes = {1: ">b", 2: ">h", 3: ">i", 4: ">q", 5: ">f", 6: ">d"}
    if kind in sizes:
        size = struct.calcsize(sizes[kind])
        return struct.unpack(sizes[kind], data[i:i + size])[0], i + size
    if kind == 8:
        length = struct.unpack(">H", data[i:i + 2])[0]
        return data[i + 2:i + 2 + length].decode("utf-8", "replace"), i + 2 + length
    if kind == 9:
        inner, count = data[i], struct.unpack(">i", data[i + 1:i + 5])[0]
        i, out = i + 5, []
        for _ in range(count):
            value, i = nbt(data, i, inner)
            out.append(value)
        return out, i
    if kind in (7, 11, 12):
        count, size = struct.unpack(">i", data[i:i + 4])[0], {7: 1, 11: 4, 12: 8}[kind]
        return data[i + 4:i + 4 + count * size].hex(), i + 4 + count * size
    out = {}
    while data[i]:
        inner = data[i]
        name, i = nbt(data, i + 1, 8)
        out[name], i = nbt(data, i, inner)
    return out, i + 1


def words(text):
    """All strings in a text component, in order."""
    if isinstance(text, str):
        return [text]
    if isinstance(text, list):
        return [word for part in text for word in words(part)]
    if isinstance(text, dict):
        return [w for key in ("translate", "text", "", "with", "extra") if key in text for w in words(text[key])]
    return [str(text)]


class Unknown(Exception):
    """A component this file cannot read."""


NUMBERS = {1: "max_stack_size", 2: "max_damage", 3: "damage", 19: "repair_cost", 31: "enchantable"}


def read_slot(data, i):
    """A stack as {"id", "n", and its components}, or None, and where it ends."""
    count, i = read_varint(data, i)
    if count <= 0:
        return None, i
    item, i = read_varint(data, i)
    added, i = read_varint(data, i)
    removed, i = read_varint(data, i)
    out = {"id": item, "n": count}
    for _ in range(added):
        kind, i = read_varint(data, i)
        if kind in NUMBERS:
            out[NUMBERS[kind]], i = read_varint(data, i)
        elif kind == 4:
            out["unbreakable"] = True
        elif kind == 6:
            out["name"], i = nbt(data, i + 1, data[i])
        elif kind in (13, 41):
            size, i = read_varint(data, i)
            found = []
            for _ in range(size):
                which, i = read_varint(data, i)
                level, i = read_varint(data, i)
                found.append([which, level])
            out["ench" if kind == 13 else "stored"] = sorted(found)
        else:
            raise Unknown(kind)
    if removed:
        out["removed"] = []
        for _ in range(removed):
            kind, i = read_varint(data, i)
            out["removed"].append(kind)
    return out, i


class Player:
    def __init__(self, name="Bot", port=PORT):
        self.name = name
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=30)
        self.sock.settimeout(None)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.threshold, self.state = None, "login"
        self.window, self.kind, self.sequence = 0, None, 0
        self.lock, self.wire = threading.Condition(), threading.Lock()
        self.contents, self.chats, self.wanted = collections.deque(), collections.deque(), collections.deque()
        self.last, self.events, self.data, self.xp, self.gone = "", [], {}, None, None
        self.in_play = threading.Event()
        self.send(0x00, varint(PROTOCOL) + string("127.0.0.1") + struct.pack(">H", port) + varint(2))
        self.send(0x00, string(name) + uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes)
        threading.Thread(target=self._read, daemon=True).start()
        if not self.in_play.wait(60):
            raise SystemExit(f"{name} did not get into the world: {self.gone}")

    # ------------------------------------------------------------ the wire

    def send(self, packet, body=b""):
        data = varint(packet) + body
        if self.threshold is not None:
            data = varint(len(data)) + zlib.compress(data) if len(data) >= self.threshold else b"\0" + data
        data = varint(len(data)) + data
        with self.wire:
            self.sock.sendall(data)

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
                if self.threshold is not None:
                    size, i = read_varint(data, 0)
                    data = zlib.decompress(data[i:]) if size else data[i:]
                packet, i = read_varint(data, 0)
                getattr(self, "_" + self.state)(packet, data[i:])
        except Exception as error:
            with self.lock:
                self.gone = self.gone or repr(error)
                self.lock.notify_all()

    def _login(self, packet, body):
        if packet == 0x03:
            self.threshold = read_varint(body, 0)[0]
        elif packet == 0x02:
            self.send(0x03)
            self.state = "configuration"
            self.send(0x00, string("en_us") + bytes([2, 0, 1, 0x7F, 1, 0, 1, 0]))
        elif packet == 0x00:
            self.gone = body.decode("utf-8", "replace")

    def _configuration(self, packet, body):
        if packet == 0x03:
            self.send(0x03)
            self.state = "play"
        elif packet == 0x04:
            self.send(0x04, body)
        elif packet == 0x05:
            self.send(0x05, body)
        elif packet == 0x0E:
            self.send(0x07, body)
        elif packet == 0x02:
            self.gone = words(nbt(body, 1, body[0])[0])

    def _play(self, packet, body):
        with self.lock:
            if packet == 0x12:
                window, i = read_varint(body, 0)
                state, i = read_varint(body, i)
                if window and window == self.window:
                    self.contents.append({"window": window, "raw": body, "at": i, "data": {}})
            elif packet == 0x13:
                window, i = read_varint(body, 0)
                key, value = struct.unpack(">hh", body[i:i + 4])
                self.data[key] = value
                if window == self.window and self.contents:
                    # Later ones are changes that came by themselves.
                    self.contents[-1]["data"].setdefault(key, value)
            elif packet == 0x77:
                self.chats.append(nbt(body, 1, body[0])[0])
            elif packet == 0x2B:
                self.send(0x1B, body)
            elif packet == 0x3B:
                self.send(0x2C, body)
            elif packet == 0x46:
                self.send(0x00, varint(read_varint(body, 0)[0]))
                if not self.in_play.is_set():
                    self.send(0x2B)
                    self.in_play.set()
            elif packet == 0x0B:
                self.send(0x0A, struct.pack(">f", 20.0))
            elif packet == 0x39:
                self.window, i = read_varint(body, 0)
                self.kind, i = read_varint(body, i)
                # The window's first content comes without a click.
                self.contents.clear()
                self.wanted = collections.deque([False])
                self.events.append(["open", self.kind, nbt(body, i + 1, body[i])[0]])
            elif packet == 0x11:
                self.window = 0
                self.contents.clear()
                self.wanted.clear()
                self.events.append(["close"])
            elif packet == 0x65:
                level, i = read_varint(body, 4)
                self.xp = [round(struct.unpack(">f", body[:4])[0], 6), level, read_varint(body, i)[0]]
                self.events.append(["xp", *self.xp])
            elif packet == 0x08:
                self.events.append(["block", read_position(body, 0), read_varint(body, 8)[0]])
            elif packet == 0x2D:
                event = struct.unpack(">i", body[:4])[0]
                self.events.append(["level_event", event, read_position(body, 4), body[12:].hex()])
            elif packet == 0x73:
                sound, i = read_varint(body, 0)
                name = sound - 1
                if sound == 0:
                    length, i = read_varint(body, i)
                    name, i = body[i:i + length].decode(), i + length
                    i += 5 if body[i] else 1
                source, i = read_varint(body, i)
                x, y, z, volume, pitch = struct.unpack(">iiiff", body[i:i + 20])
                self.events.append(["sound", name, source, x / 8, y / 8, z / 8, volume, pitch])
            elif packet == 0x14:
                self.events.append(["slot", body.hex()])
            elif packet == 0x20:
                self.gone = words(nbt(body, 1, body[0])[0])
            self.lock.notify_all()

    def _wait(self, ready, seconds=150):
        with self.lock:
            if not self.lock.wait_for(lambda: self.gone or ready(), seconds):
                raise TimeoutError(f"{self.name}: nothing came, last events {self.events[-5:]}")
            if self.gone:
                raise ConnectionError(f"{self.name}: {self.gone}")

    # ------------------------------------------------------------ what it does

    def command(self, text):
        """Its answer comes as a chat line."""
        self.send(0x06, string(text))

    def told(self, count=1, seconds=150):
        """The next `count` chat lines, each as the list of its strings."""
        self._wait(lambda: len(self.chats) >= count, seconds)
        with self.lock:
            return [words(self.chats.popleft()) for _ in range(count)]

    def drain(self):
        """Waits until all clicks are answered."""
        self._wait(lambda: len(self.contents) >= len(self.wanted))

    def sync(self):
        """Waits until the server did everything sent before, and forgets the chat."""
        self.drain()
        mark = uuid.uuid4().hex
        self.command(f"data get storage mako:{mark}")
        while True:
            line = self.told()[0]
            if any(mark in word for word in line):
                return

    def run(self, *commands):
        self.drain()
        for text in commands:
            self.command(text)
        self.sync()

    def value(self, start="commands.data.entity.query"):
        """The last word of the next chat line of this kind."""
        while True:
            line = self.told()[0]
            for word in line:
                if word.startswith(start):
                    self.last = word
                    return line[-1]

    def get(self, path):
        """A value of the player's own data as text."""
        self.sync()
        self.command(f"data get entity @s {path}")
        return self.value()

    def creative(self, slot, item, count=1):
        """Puts a plain stack into a slot of the own inventory, as the Creative Mode screen does."""
        self.send(0x37, struct.pack(">h", slot) + varint(count) + varint(item) + b"\0\0")

    def use(self, x, y, z):
        """A right click on the top of a block."""
        self.sequence += 1
        self.send(0x3F, varint(0) + position(x, y, z) + varint(1) + struct.pack(">fff", 0.5, 1.0, 0.5) + b"\0\0" + varint(self.sequence))

    def open(self, x, y, z, seconds=10):
        self.sync()
        with self.lock:
            self.window = 0
        self.use(x, y, z)
        self._wait(lambda: self.window and self.contents, seconds)

    def close(self):
        self.sync()
        self.send(0x12, varint(self.window))
        self.window = 0

    def click(self, slot, button=0, mode=0, wanted=False):
        with self.lock:
            if not self.window:
                return
            self.wanted.append(wanted)
        self.send(0x11, varint(self.window) + varint(-1) + struct.pack(">hb", slot, button) + varint(mode) + b"\0\0")

    def button(self, number):
        self.send(0x10, varint(self.window) + varint(number))

    def rename(self, text):
        self.send(0x2F, string(text))

    def ask(self):
        self.click(-999, wanted=True)

    def answers(self, count, slots, properties):
        """What the last `count` calls of ask() gave: the first `slots` slots and the window's numbers."""
        out = []
        while len(out) < count:
            self._wait(lambda: self.contents and (len(self.contents) > 1 or len(self.contents[0]["data"]) >= properties))
            with self.lock:
                found, wanted = self.contents.popleft(), self.wanted.popleft()
            if not wanted:
                continue
            raw, i = found["raw"], found["at"]
            total, i = read_varint(raw, i)
            stacks = []
            try:
                for _ in range(min(slots, total)):
                    stack, i = read_slot(raw, i)
                    stacks.append(stack)
            except Unknown as error:
                stacks.append(f"component {error}")
            out.append({"slots": stacks, "data": [found["data"].get(key) for key in range(properties)]})
        return out

    def settle(self, slots, properties):
        """Throws away what came unasked, and gives the window as it is now."""
        self.sync()
        self.ask()
        return self.answers(sum(self.wanted), slots, properties)[-1]

    def leave(self):
        self.sock.shutdown(socket.SHUT_RDWR)
        self.sock.close()
        time.sleep(1)


class World:
    """A flat world of the real server."""

    def __init__(self, work, pack=None, **more):
        """`pack` is a data pack of ours: the contents by file name."""
        self.root = os.path.join(work, "server")
        shutil.rmtree(self.root, ignore_errors=True)
        os.makedirs(self.root)
        self.jar, self.client = oracle.fetch_jars("1.21.11", work)
        self.work = work
        props = {
            "level-name": "world", "level-type": "minecraft:flat", "level-seed": "mako", "online-mode": "false",
            "generate-structures": "false", "spawn-protection": "0", "view-distance": "3", "simulation-distance": "3",
            "difficulty": "peaceful", "server-port": str(PORT), "enforce-secure-profile": "false", **more,
        }
        with open(os.path.join(self.root, "eula.txt"), "w") as file:
            file.write("eula=true\n")
        with open(os.path.join(self.root, "server.properties"), "w") as file:
            file.writelines(f"{key}={value}\n" for key, value in props.items())
        if pack:
            self.add(pack)
        self.start()

    def add(self, pack):
        with zipfile.ZipFile(self.client) as jar:
            version = json.loads(jar.read("version.json"))["pack_version"]
        number = [version["data_major"], version.get("data_minor", 0)]
        meta = {"pack": {"description": "mako", "pack_format": number[0], "min_format": number, "max_format": number}}
        for name, value in {"pack.mcmeta": meta, **pack}.items():
            path = os.path.join(self.root, "world", "datapacks", "mako", name)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as file:
                json.dump(value, file)

    def start(self):
        self.server = oracle.Server(self.jar, self.root)
        self.server.wait_for("Done (", 600)
        for rule in ("log_admin_commands", "advance_time", "block_drops", "show_advancement_messages"):
            self.server.send(f"gamerule {rule} false")
        # Commands and clicks are answered once a tick at the latest, so short ticks mean short waits.
        self.server.send("tick rate 400")

    def join(self, name="Bot"):
        try:
            player = Player(name)
        except SystemExit:
            # The first seconds of a world are slow.
            time.sleep(20)
            player = Player(name)
        self.server.send(f"op {name}")
        self.server.wait_for(name, 30)
        time.sleep(1)
        return player

    def player_file(self, name="Bot"):
        folder = os.path.join(self.root, "world", "playerdata")
        files = [os.path.join(folder, f) for f in os.listdir(folder) if f.endswith(".dat")]
        return files[0] if len(files) == 1 else [f for f in files if str(offline(name)) in f][0]

    def reports(self):
        folder = os.path.join(self.work, "generated")
        oracle.run_reports(self.jar, folder)
        read = lambda name: json.load(open(os.path.join(folder, "reports", name)))
        return read("registries.json"), read("blocks.json"), folder


def offline(name):
    """The id the server gives a player without an account: a version 3 UUID of "OfflinePlayer:<name>"."""
    import hashlib

    digest = bytearray(hashlib.md5(f"OfflinePlayer:{name}".encode()).digest())
    digest[6] = digest[6] & 0x0F | 0x30
    digest[8] = digest[8] & 0x3F | 0x80
    return uuid.UUID(bytes=bytes(digest))
