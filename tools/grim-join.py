"""Joins a running Grim server again and again at chosen places and logs both directions of the wire.

A proxy in front of the server (compression off, offline mode) stamps every packet. When a client has been in
the world for a while, the server's console (RCON) puts it at the next place and kicks it there, so that its next
join starts there, in the air or on the ground.

    grim-join.py --out joins.json --listen 25599 --server 25571 --rcon 25575 --password x \\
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

PLACES = [(-100.5, 67.0, -100.5), (-100.5, 68.25, -100.5), (-104.5, 67.8, -100.5), (-100.5, 72.0, -96.5),
          (-140.5, 68.25, -140.5), (-100.5, 67.0, -100.5), (-100.5, 80.5, -100.5)]
STAY = 5.0
# Teleports within one stay: far away for the first time, back, in the air, near, and far once more.
HOPS = [(400.5, 67.0, 400.5), (-100.5, 67.0, -100.5), (400.5, 67.0, 400.5), (-600.5, 70.0, 300.5),
        (-100.5, 75.0, -100.5), (-96.5, 67.0, -100.5), (900.5, 67.0, -700.5), (900.5, 67.0, -540.5),
        (900.5, 67.0, -700.5), (-900.5, 130.0, -900.5), (-100.5, 67.0, -100.5)]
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
    def __init__(self, client):
        self.client = client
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
                if data:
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
                self.note(at, way, buffer[body:body + size])
                buffer = buffer[body + size:]
        self.over.set()
        for sock in (source, target):
            try:
                sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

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
parser.add_argument("--hops", type=int, default=0, help="join this often and teleport between HOPS instead")
args = parser.parse_args()

listener = socket.create_server(("127.0.0.1", args.listen))
listener.settimeout(900)
joins, seen = [], flags(0)[1]
for number, place in enumerate([None] * args.hops or [None, *PLACES]):
    process = subprocess.Popen(shlex.split(args.command)) if args.command else None
    try:
        client, _ = listener.accept()
    except TimeoutError:
        print("nobody came")
        break
    listener.settimeout(240)
    join = Join(client)
    join.run()
    join.moved.wait(60)
    join.over.wait(STAY)
    if args.hops:
        answers = []
        for hop in HOPS:
            join.events.append([round((time.monotonic() - join.start) * 1000, 1), "hop", 0, 0, str(hop)])
            before, _ = flags(seen)
            effects = [f"effect give {join.name} minecraft:resistance 10 4", f"effect give {join.name} minecraft:instant_health"]
            rcon(args.rcon, args.password, [*effects, f"tp {join.name} {hop[0]} {hop[1]} {hop[2]} 0 0"])
            if join.over.wait(4):
                break
            after, _ = flags(seen)
            answers.append([hop, after[len(before):]])
        rcon(args.rcon, args.password, [f"kick {join.name} done"])
    elif number < len(PLACES):
        x, y, z = PLACES[number]
        answers = rcon(args.rcon, args.password, [f"effect give {join.name} minecraft:instant_health",
                                                  f"tp {join.name} {x} {y} {z} 0 0", f"kick {join.name} next"])
    else:
        answers = rcon(args.rcon, args.password, [f"kick {join.name} done"])
    join.over.wait(10)
    if process:
        try:
            process.wait(15)
        except subprocess.TimeoutExpired:
            process.kill()
    time.sleep(1)
    lines, seen = flags(seen)
    joins.append({"client": args.client, "name": join.name, "place": place, "answers": answers, "flags": lines,
                  "events": join.events})
    moves = [event for event in join.events if event[1] == "out" and event[2] in (0x1D, 0x1E, 0x1F, 0x20)]
    sets = [event for event in join.events if event[1] == "in" and event[2] == 0x46]
    print(args.client, place, "moves", len(moves), "positions", len(sets), "flags", len(lines), answers, flush=True)
    with open(args.out, "w") as out:
        json.dump(joins, out)
