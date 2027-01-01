"""A real Minecraft 1.8.9 server as a black box, with a small protocol 47 player that writes down what it is sent.

`Lab` downloads the server from Mojang's public version manifest (never committed), starts it on a flat world,
types commands on its console and keeps every block change, sound, effect and spawned item with the game time of
the tick it was sent in. The time comes from a command block clock that says it once per tick.

Packet and file formats: Minecraft Wiki, "Java Edition protocol" (version 47), "Chunk format", "Region file format".
"""

import json
import os
import queue
import shutil
import socket
import struct
import subprocess
import sys
import threading
import time
import urllib.request
import zlib

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "worldgen-oracle"))
from oracle import MANIFEST, fetch, region_chunks  # noqa: E402

PORT = 25589
CLOCK = (-80, 4, -80)


def server_jar(work, version="1.8.9"):
    os.makedirs(work, exist_ok=True)
    with urllib.request.urlopen(MANIFEST) as r:
        url = next(v["url"] for v in json.load(r)["versions"] if v["id"] == version)
    with urllib.request.urlopen(url) as r:
        d = json.load(r)["downloads"]["server"]
    return fetch(d["url"], os.path.join(work, f"server-{version}.jar"), d["sha1"])


class Reader:
    def __init__(self, data):
        self.b, self.i = data, 0

    def take(self, n):
        out = self.b[self.i : self.i + n]
        self.i += n
        return out

    def f(self, fmt):
        return struct.unpack(">" + fmt, self.take(struct.calcsize(">" + fmt)))

    def one(self, fmt):
        return self.f(fmt)[0]

    def varint(self):
        out = shift = 0
        while True:
            b = self.b[self.i]
            self.i += 1
            out |= (b & 127) << shift
            shift += 7
            if b < 128:
                return out - (1 << 32) if out >= 1 << 31 else out

    def text(self):
        return self.take(self.varint()).decode("utf-8", "replace")

    def position(self):
        v = self.one("q")
        x, y, z = v >> 38, (v >> 26) & 0xFFF, v & 0x3FFFFFF
        return x, y, z - (1 << 26) if z >= 1 << 25 else z

    def slot(self):
        item = self.one("h")
        if item == -1:
            return None
        count, damage = self.f("bh")
        if self.one("b"):
            self.i -= 1
            self.skip_tag()
        return [item, count, damage]

    def skip_tag(self, kind=None):
        """Passes over one NBT tag with its name, or over the content of a tag of this kind."""
        if kind is None:
            kind = self.one("b")
            if kind == 0:
                return False
            self.take(self.one("H"))
        if kind == 7:
            self.take(self.one("i"))
        elif kind == 8:
            self.take(self.one("H"))
        elif kind == 9:
            inner = self.one("b")
            for _ in range(self.one("i")):
                self.skip_tag(inner)
        elif kind == 10:
            while self.skip_tag():
                pass
        elif kind == 11:
            self.take(4 * self.one("i"))
        else:
            self.take({1: 1, 2: 2, 3: 4, 4: 8, 5: 4, 6: 8}[kind])
        return True

    def metadata(self):
        out = {}
        while (head := self.one("B")) != 127:
            kind, index = head >> 5, head & 31
            if kind == 4:
                out[index] = self.text()
            elif kind == 5:
                out[index] = self.slot()
            else:
                out[index] = self.f({0: "b", 1: "h", 2: "i", 3: "f", 6: "iii", 7: "fff"}[kind])
        return out


def varint(v):
    v &= 0xFFFFFFFF
    out = b""
    while v > 127:
        out += bytes([v & 127 | 128])
        v >>= 7
    return out + bytes([v])


def text(s):
    raw = s.encode()
    return varint(len(raw)) + raw


def position(at):
    x, y, z = at
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (y & 0xFFF) << 26 | z & 0x3FFFFFF)


def slot(item, count=1, damage=0):
    return struct.pack(">hbhb", item, count, damage, 0)


class Bot:
    """A player that stands still unless told otherwise. `events` holds [time, kind, ...] in the order of arrival."""

    def __init__(self, name="probe", port=PORT):
        self.events, self.columns, self.at = [], {}, [0.0, 0.0, 0.0, 0.0, 0.0]
        self.now, self.chats, self.alive, self.health, self.window = 0, queue.Queue(), True, None, None
        self.ground = True
        self.ready, self.lock, self.slots = threading.Event(), threading.Lock(), {}
        self.s = socket.create_connection(("127.0.0.1", port))
        self.raw = self.s.makefile("rb")
        self.send(0, varint(47) + text("localhost") + struct.pack(">H", port) + varint(2))
        self.send(0, text(name))
        while True:
            kind, r = self.packet()
            if kind == 2:
                break
            if kind == 0:
                raise SystemExit("refused: " + r.text())
        threading.Thread(target=self.read, daemon=True).start()
        threading.Thread(target=self.beat, daemon=True).start()
        if not self.ready.wait(60):
            raise SystemExit("the player never got a position")

    def send(self, kind, body=b""):
        data = varint(kind) + body
        with self.lock:
            self.s.sendall(varint(len(data)) + data)

    def packet(self):
        size = shift = 0
        while True:
            b = self.raw.read(1)
            if not b:
                raise EOFError
            size |= (b[0] & 127) << shift
            shift += 7
            if b[0] < 128:
                break
        r = Reader(self.raw.read(size))
        return r.varint(), r

    def beat(self):
        n = 0
        while self.alive:
            time.sleep(0.05)
            n += 1
            try:
                if n % 20:
                    self.send(3, b"\x01" if self.ground else b"\0")
                else:
                    self.send(6, struct.pack(">dddff?", *self.at, self.ground))
            except OSError:
                return

    def read(self):
        try:
            while True:
                kind, r = self.packet()
                self.handle(kind, r)
        except (EOFError, OSError, ValueError):
            self.alive = False

    def note(self, *event):
        self.events.append([self.now, *event])

    def set(self, at, state):
        column = self.columns.get((at[0] >> 4, at[2] >> 4))
        if column is None:
            return
        i = at[1] << 8 | (at[2] & 15) << 4 | at[0] & 15
        if column[i] != state:
            self.note("block", list(at), column[i] >> 4, column[i] & 15, state >> 4, state & 15)
            column[i] = state

    def column(self, cx, cz, full, mask, data):
        old = self.columns.get((cx, cz))
        new = [0] * 65536 if full or old is None else list(old)
        i = 0
        for sy in range(16):
            if mask >> sy & 1:
                new[sy << 12 : (sy + 1) << 12] = struct.unpack("<4096H", data[i : i + 8192])
                i += 8192
        if old is not None:
            for i, (a, b) in enumerate(zip(old, new)):
                if a != b:
                    at = [cx * 16 + (i & 15), i >> 8, cz * 16 + (i >> 4 & 15)]
                    self.note("block", at, a >> 4, a & 15, b >> 4, b & 15)
        self.columns[(cx, cz)] = new

    def block(self, x, y, z):
        column = self.columns.get((x >> 4, z >> 4))
        if column is None:
            return None
        v = column[y << 8 | (z & 15) << 4 | x & 15]
        return v >> 4, v & 15

    def handle(self, kind, r):
        if kind == 0x00:
            self.send(0, varint(r.varint()))
        elif kind == 0x02:
            line = json.loads(r.text())
            words = json.dumps(line)
            if "commands.time.query" in words:
                number = find_number(line)
                if number is not None:
                    self.now = number
                    self.note("tick")
                    return
            self.chats.put(words)
        elif kind == 0x06:
            self.health = r.one("f")
            if self.health <= 0:
                self.send(0x16, varint(0))
        elif kind == 0x08:
            x, y, z, yaw, pitch, flags = r.f("dddffb")
            here = [x, y, z, yaw, pitch]
            self.at = [v + (o if flags >> i & 1 else 0) for i, (v, o) in enumerate(zip(here, self.at))]
            self.send(6, struct.pack(">dddffb", *self.at, 0))
            self.ready.set()
        elif kind == 0x0E:
            eid = r.varint()
            what = r.one("b")
            x, y, z = r.f("iii")
            r.f("bb")
            data = r.one("i")
            v = r.f("hhh") if data else (0, 0, 0)
            self.note("spawn", eid, what, [x / 32, y / 32, z / 32], data, [c / 8000 for c in v])
        elif kind == 0x0F:
            eid, what = r.varint(), r.one("B")
            x, y, z = r.f("iii")
            r.f("bbb")
            self.note("spawn", eid, 1000 + what, [x / 32, y / 32, z / 32], 0, [c / 8000 for c in r.f("hhh")])
        elif kind == 0x13:
            self.note("gone", [r.varint() for _ in range(r.varint())])
        elif kind == 0x12:
            eid = r.varint()
            self.note("velocity", eid, [c / 8000 for c in r.f("hhh")])
        elif kind in (0x15, 0x17):
            self.note("moved", r.varint(), [c / 32 for c in r.f("bbb")])
        elif kind == 0x18:
            self.note("teleported", r.varint(), [c / 32 for c in r.f("iii")])
        elif kind == 0x1C:
            eid = r.varint()
            data = r.metadata()
            if isinstance(data.get(10), list):
                self.note("item", eid, data[10])
        elif kind == 0x21:
            cx, cz, full, mask = r.f("ii?H")
            data = r.take(r.varint())
            if full and mask == 0:
                self.columns.pop((cx, cz), None)
                self.note("unload", cx, cz)
            else:
                self.column(cx, cz, full, mask, data)
        elif kind == 0x26:
            sky = r.one("?")
            heads = [r.f("iiH") for _ in range(r.varint())]
            for cx, cz, mask in heads:
                n = bin(mask).count("1")
                self.column(cx, cz, True, mask, r.take(n * (8192 + 2048 + (2048 if sky else 0)) + 256))
        elif kind == 0x22:
            cx, cz = r.f("ii")
            for _ in range(r.varint()):
                xz, y = r.f("BB")
                self.set((cx * 16 + (xz >> 4), y, cz * 16 + (xz & 15)), r.varint())
        elif kind == 0x23:
            at = r.position()
            self.set(at, r.varint())
        elif kind == 0x24:
            at = r.position()
            self.note("action", list(at), *r.f("BB"), r.varint())
        elif kind == 0x28:
            what = r.one("i")
            at = r.position()
            self.note("effect", what, list(at), r.one("i"))
        elif kind == 0x29:
            name = r.text()
            x, y, z, volume, pitch = r.f("iiifB")
            self.note("sound", name, [x / 8, y / 8, z / 8], round(volume, 4), pitch)
        elif kind == 0x2A:
            self.note("particle", r.one("i"))
        elif kind == 0x2D:
            self.window = (r.one("B"), r.text())
        elif kind == 0x2F:
            window, index = r.f("bh")
            self.slots[(window, index)] = r.slot()
        elif kind == 0x40:
            print("kicked:", r.text(), flush=True)
            self.alive = False

    # what the player can do

    def look(self, yaw, pitch):
        self.at[3:] = [yaw, pitch]
        self.send(6, struct.pack(">dddffb", *self.at, 1))

    def move(self, x, y, z, ground=True):
        self.at[:3], self.ground = [x, y, z], ground
        self.send(4, struct.pack(">ddd?", x, y, z, ground))

    def hold(self, item, count=1, damage=0, tag_slot=36):
        """Puts an item into the first hotbar slot. Needs creative mode."""
        self.send(0x10, struct.pack(">h", tag_slot) + (slot(item, count, damage) if item else struct.pack(">h", -1)))
        self.send(9, struct.pack(">h", tag_slot - 36))

    def use(self, at, face, held=None, cursor=(8, 8, 8)):
        body = position(at) + struct.pack(">b", face) + (slot(*held) if held else struct.pack(">h", -1))
        self.send(8, body + bytes(cursor))
        self.send(0x0A)

    def use_air(self, held):
        self.send(8, position((-1, -1, -1)) + b"\xff" + slot(*held) + b"\0\0\0")

    def hit(self, at, face=1):
        self.send(7, b"\0" + position(at) + struct.pack(">b", face))
        self.send(0x0A)

    def close(self):
        self.alive = False
        self.s.shutdown(socket.SHUT_RDWR)
        self.s.close()


def find_number(node):
    if isinstance(node, dict):
        if node.get("translate") == "commands.time.query":
            value = node["with"][0]
            return int(value["text"] if isinstance(value, dict) else value)
        node = list(node.values())
    if isinstance(node, list):
        for child in node:
            found = find_number(child)
            if found is not None:
                return found
    return None


class Lab:
    def __init__(self, work, out, preset="3;7,2*1,1;1;", world="world", keep=False, view=10):
        self.root, self.out, self.world = os.path.join(work, "server"), out, world
        self.view = view
        os.makedirs(self.root, exist_ok=True)
        os.makedirs(out, exist_ok=True)
        if not keep:
            shutil.rmtree(os.path.join(self.root, world), ignore_errors=True)
        self.jar = server_jar(work)
        self.preset, self.bot, self.marks = preset, None, 0
        for name in ("banned-players", "banned-ips", "ops", "whitelist", "usercache"):
            with open(os.path.join(self.root, name + ".json"), "w") as f:
                f.write("[]")
        self.start()
        self.go(0.5, 40, 0.5)
        self.run("setworldspawn 0 4 0")

    def start(self):
        with open(os.path.join(self.root, "eula.txt"), "w") as f:
            f.write("eula=true\n")
        props = {
            "server-port": PORT, "online-mode": "false", "level-type": "FLAT", "generator-settings": self.preset,
            "generate-structures": "false", "spawn-protection": "0", "allow-flight": "true", "gamemode": "1",
            "view-distance": self.view, "spawn-monsters": "true", "spawn-animals": "true", "spawn-npcs": "true",
            "difficulty": "2", "network-compression-threshold": "-1", "enable-command-block": "true",
            "level-name": self.world, "max-tick-time": "-1", "use-native-transport": "false", "level-seed": "1",
        }
        with open(os.path.join(self.root, "server.properties"), "w") as f:
            f.writelines(f"{k}={v}\n" for k, v in props.items())
        self.log = open(os.path.join(self.out, "server.log"), "a")
        self.lines = queue.Queue()
        self.proc = subprocess.Popen(
            ["java", "-Xmx3G", "-jar", os.path.abspath(self.jar), "nogui"], cwd=self.root, text=True, bufsize=1,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        )
        threading.Thread(target=self._read, args=(self.proc, self.lines), daemon=True).start()
        self.wait_line("Done (", 300)
        self.join()

    def _read(self, proc, lines):
        for line in proc.stdout:
            if "The time is" not in line and "\tat " not in line:
                self.log.write(line)
            lines.put(line)

    def wait_line(self, what, timeout=60):
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.lines.get(timeout=1)
            except queue.Empty:
                if self.proc.poll() is not None:
                    raise SystemExit("the server stopped, see server.log")
                continue
            if what in line:
                return line
        raise SystemExit(f"timed out waiting for {what!r}")

    def type(self, *commands):
        self.proc.stdin.write("".join(c + "\n" for c in commands))
        self.proc.stdin.flush()

    def join(self):
        self.bot = Bot()
        self.type("op probe", "gamemode 1 probe")

    def go(self, x, y, z):
        """Takes the player there and waits for the chunks around."""
        self.type(f"tp probe {x} {y} {z}")
        here, end = (int(x // 16), int(z // 16)), time.time() + 60
        near = [(here[0] + dx, here[1] + dz) for dx in range(-7, 8) for dz in range(-7, 8)]
        begin = time.time()
        while not all(c in self.bot.columns for c in near):
            time.sleep(0.05)
            if time.time() > begin + 3 and int((time.time() - begin) * 20) % 20 == 0:
                self.bot.move(x + 0.3, y, z)
            if time.time() > end:
                raise SystemExit(f"the chunks never came: {sum(c in self.bot.columns for c in near)} of {len(near)}, player at {self.bot.at}")
        if time.time() > begin + 3:
            print(f"chunks took {time.time() - begin:.1f} s", flush=True)

    def run(self, *commands, settle=2, timeout=300):
        """Types the commands and returns when they ran and `settle` more ticks passed."""
        self.marks += 1
        mark = f"mark-{self.marks}-"
        self.type(*commands, "say " + mark)
        end = time.time() + timeout
        while True:
            try:
                if mark in self.bot.chats.get(timeout=1):
                    break
            except queue.Empty:
                if time.time() > end or not self.bot.alive:
                    raise SystemExit("the server does not answer")
        self.wait(settle)

    def wait(self, ticks, timeout=600):
        """Waits for so many ticks of the clock (or so many 1/20 seconds while no clock runs)."""
        if not getattr(self, "ticking", False):
            time.sleep(ticks / 20 + 0.1)
            return
        want, end = self.bot.now + ticks, time.time() + timeout
        while self.bot.now < want:
            time.sleep(0.01)
            if time.time() > end or not self.bot.alive:
                raise SystemExit("the clock stopped")

    def clock(self):
        """Two command blocks that take a redstone block away and put it back in the same tick, and one that says
        the time. Which of the two runs first is not known, so both orders are tried."""
        x, y, z = CLOCK
        fill = f"fill {x} {y + 1} {z} {x} {y + 2} {z}"
        for order in ((f"{fill} stone", f"{fill} redstone_block"), (f"{fill} redstone_block", f"{fill} stone")):
            self.run(
                f"fill {x - 2} {y} {z - 2} {x + 2} {y + 4} {z + 2} air", "gamerule logAdminCommands false",
                "gamerule sendCommandFeedback true",
                "gamerule commandBlockOutput true",
                f'setblock {x} {y} {z} command_block 0 replace {{Command:"{order[0]}",TrackOutput:0b}}',
                f'setblock {x} {y + 3} {z} command_block 0 replace {{Command:"{order[1]}",TrackOutput:0b}}',
                f'setblock {x + 1} {y + 1} {z} command_block 0 replace {{Command:"time query gametime"}}',
                "gamerule logAdminCommands true",
                f"{fill} redstone_block",
            )
            before = self.bot.now
            time.sleep(1.5)
            first = self.bot.now
            time.sleep(1)
            if first != before and self.bot.now > first + 5:
                times = [e[0] for e in self.bot.events if e[1] == "tick"][-10:]
                print("clock runs, last times", times, flush=True)
                self.ticking = True
                return
        raise SystemExit("no clock")

    def rest(self):
        self.run("kill @e[type=!Player]", settle=2)
        self.bot.events.clear()

    def since(self, index, *kinds):
        return [e for e in self.bot.events[index:] if e[1] in kinds]

    def save(self):
        self.type("save-all")
        self.wait_line("Saved the world", 120)
        time.sleep(1)

    def chunks(self):
        return region_chunks(os.path.join(self.root, self.world, "region"))

    def stop(self):
        if self.bot:
            self.bot.close()
        self.ticking = False
        self.type("stop")
        try:
            self.proc.wait(timeout=120)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        self.log.flush()

    def write(self, name, value):
        with open(os.path.join(self.out, name), "w") as f:
            json.dump(value, f, separators=(",", ":"))
        print("wrote", name, flush=True)
