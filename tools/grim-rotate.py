"""Joins a running Grim server, turns the player there with /rotate and logs both directions of the wire.

A proxy in front of the server (compression off, offline mode) stamps every packet. The server's console (RCON) follows
one timeline for every client; the clients press the same keys at the same ticks (the recorder's scenario, the bot's
route), so whatever Grim says can be compared.

    grim-rotate.py --out joins.json --listen 25599 --server 25571 --rcon 25575 --password x \\
        --log latest.log --client NAME [--command "mako-client ..."]
Without --command it waits for a client that connects by itself (the recorder).
"""

import argparse
import json
import shlex
import socket
import struct
import subprocess
import threading
import time

START = "tp {name} -100.5 67.0 -100.5 90 0"
# When, by what the client itself sends: seconds after its first move, or after it pressed or released the key forward
# for the nth time (walking, sprinting, sprinting and jumping, and walking without any turn as a control).
TIMELINE = [
    ("move", 0, 1.0, "start", START),
    ("move", 0, 3.0, "stand", "rotate {name} 90 -20"),
    ("move", 0, 3.7, "stand", "rotate {name} ~30 ~10"),
    ("move", 0, 4.4, "stand", "rotate {name} -30 10"),
    ("move", 0, 5.1, "start", START),
    ("press", 1, 1.0, "walk", "rotate {name} 0 15"),
    ("press", 1, 1.5, "walk", "rotate {name} ~-45 ~5"),
    ("press", 1, 2.0, "walk", "rotate {name} 100 -5"),
    ("release", 1, 0.7, "start", START),
    ("press", 2, 1.0, "sprint", "rotate {name} 45 10"),
    ("press", 2, 1.5, "sprint", "rotate {name} ~20 ~-15"),
    ("press", 2, 2.0, "sprint", "rotate {name} 135 5"),
    ("release", 2, 0.7, "start", START),
    ("press", 3, 1.0, "jump", "rotate {name} 30 0"),
    ("press", 3, 1.45, "jump", "rotate {name} ~60 ~25"),
    ("press", 3, 1.9, "jump", "rotate {name} -90 -30"),
    ("press", 3, 2.35, "jump", "rotate {name} 0 0"),
    ("press", 3, 2.8, "jump", "rotate {name} ~90 ~10"),
    ("press", 3, 3.25, "jump", "rotate {name} 180 0"),
    ("press", 3, 3.7, "jump", "rotate {name} ~-45 ~0"),
    ("press", 3, 4.15, "jump", "rotate {name} 90 0"),
    ("release", 3, 0.7, "start", START),
    ("press", 4, 3.0, "control", "time query daytime"),
]
FORWARD = 0x01
LOOK, INPUT, TICK_END = 0x1F, 0x2A, 0x0C
# As far apart as our client's two looks of one tick were in the first comparison.
APART = 0.035
LONGEST = 80


def varint_at(data, at):
    value = shift = 0
    while at < len(data):
        byte = data[at]
        value |= (byte & 0x7F) << shift
        at += 1
        shift += 7
        if not byte & 0x80:
            return value, at
    return None, at


def rcon(port, password, commands):
    with socket.create_connection(("127.0.0.1", port), 10) as sock:
        def ask(kind, text):
            body = struct.pack("<ii", 1, kind) + text.encode() + b"\0\0"
            sock.sendall(struct.pack("<i", len(body)) + body)
            size = struct.unpack("<i", sock.recv(4, socket.MSG_WAITALL))[0]
            return sock.recv(size, socket.MSG_WAITALL)[8:-2].decode(errors="replace")
        ask(3, password)
        return [ask(2, command) for command in commands]


class Join:
    def __init__(self, client, mode):
        self.client = client
        self.mode = mode
        self.held = b""
        self.edges = {"press": [], "release": []}
        self.forward = False
        self.server = socket.create_connection(("127.0.0.1", args.server))
        self.start = time.monotonic()
        self.events = []
        self.state = {"in": "handshake", "out": "handshake"}
        self.moved = threading.Event()
        self.over = threading.Event()
        self.name = None

    def run(self):
        for source, target, way in ((self.client, self.server, "out"), (self.server, self.client, "in")):
            source.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            threading.Thread(target=self.pump, args=(source, target, way), daemon=True).start()

    def pump(self, source, target, way):
        buffer = b""
        while True:
            try:
                data = source.recv(65536)
                if data and (way == "in" or self.mode == "plain"):
                    target.sendall(data)
            except OSError:
                data = b""
            if not data:
                break
            at = round((time.monotonic() - self.start) * 1000, 1)
            buffer += data
            while True:
                size, body = varint_at(buffer, 0)
                if size is None or len(buffer) < body + size:
                    break
                packet = buffer[body:body + size]
                if way == "out" and self.mode != "plain":
                    self.shape(target, buffer[:body + size], packet)
                    at = round((time.monotonic() - self.start) * 1000, 1)
                self.note(at, way, packet)
                buffer = buffer[body + size:]
        self.over.set()
        for sock in (source, target):
            try:
                sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def shape(self, target, whole, packet):
        """`burst` sends everything of a tick at once, `spread` waits after a look that is off the ground."""
        playing = self.state["out"] == "play"
        self.held += whole
        if self.mode == "burst" and playing and packet[0] != TICK_END:
            return
        try:
            target.sendall(self.held)
        except OSError:
            pass
        self.held = b""
        if self.mode == "spread" and playing and packet[0] == LOOK and not packet[-1] & 1:
            time.sleep(APART)

    def after(self, event, count):
        """The time of the event; None when the client is gone first."""
        while event != "move" and len(self.edges[event]) < count:
            if self.over.wait(0.005):
                return None
        return self.begin if event == "move" else self.edges[event][count - 1]

    def note(self, at, way, packet):
        kind, body = varint_at(packet, 0)
        data = packet[body:]
        state = self.state[way]
        if way == "out" and state == "handshake":
            self.state = {"in": "login", "out": "login"}
        elif way == "out" and state == "login" and kind == 0:
            size, start = varint_at(data, 0)
            self.name = data[start:start + size].decode()
        elif way == "out" and state == "login" and kind == 3:
            self.state = {"in": "config", "out": "config"}
        elif way == "in" and state == "config" and kind == 3:
            self.state["in"] = "play"
        elif way == "out" and state == "config" and kind == 3:
            self.state["out"] = "play"
        if state != "play":
            return
        self.events.append([at, way, kind, len(data), data[:LONGEST].hex()])
        if way == "out" and kind == INPUT and bool(data[0] & FORWARD) != self.forward:
            self.forward = not self.forward
            self.edges["press" if self.forward else "release"].append(time.monotonic())
        if way == "out" and kind in (0x1D, 0x1E, 0x1F, 0x20):
            self.moved.set()


def flags(since):
    with open(args.log, errors="replace") as log:
        lines = log.read().splitlines()
    return [line for line in lines[since:] if "Grim" in line or "failed" in line], len(lines)


parser = argparse.ArgumentParser()
for name in ("--listen", "--server", "--rcon"):
    parser.add_argument(name, type=int, required=True)
for name in ("--out", "--password", "--log", "--client"):
    parser.add_argument(name, required=True)
parser.add_argument("--command")
parser.add_argument("--modes", default="plain,plain")
args = parser.parse_args()

listener = socket.create_server(("127.0.0.1", args.listen))
listener.settimeout(900)
joins, seen = [], flags(0)[1]
for number, mode in enumerate(args.modes.split(",")):
    process = subprocess.Popen(shlex.split(args.command)) if args.command else None
    try:
        client, _ = listener.accept()
    except TimeoutError:
        print("nobody came")
        break
    listener.settimeout(240)
    join = Join(client, mode)
    join.run()
    join.moved.wait(60)
    join.begin = time.monotonic()
    answers = []
    before = 0
    for event, count, at, phase, command in TIMELINE:
        begin = join.after(event, count)
        if begin is None or join.over.wait(max(0.0, begin + at - time.monotonic())):
            break
        lines, _ = flags(seen)
        if answers:
            answers[-1]["flags"] = lines[before:]
        before = len(lines)
        text = command.format(name=join.name)
        join.events.append([round((time.monotonic() - join.start) * 1000, 1), "command", 0, 0, text])
        answers.append({"phase": phase, "command": text, "answer": rcon(args.rcon, args.password, [text])[0], "flags": []})
    rcon(args.rcon, args.password, [f"kick {join.name} done"])
    join.over.wait(10)
    if process:
        try:
            process.wait(15)
        except subprocess.TimeoutExpired:
            process.kill()
    time.sleep(1)
    lines, seen = flags(seen)
    if answers:
        answers[-1]["flags"] = lines[before:]
    joins.append({"client": args.client, "mode": mode, "name": join.name, "answers": answers, "flags": lines, "events": join.events})
    print("==", args.client, mode, "round", number, "flags", len(lines), flush=True)
    for answer in answers:
        print("  ", answer["phase"], "|", answer["command"], "|", answer["answer"], "|", len(answer["flags"]), flush=True)
        for line in answer["flags"]:
            print("       ", line, flush=True)
    with open(args.out, "w") as out:
        json.dump(joins, out)
