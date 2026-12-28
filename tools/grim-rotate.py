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
# Seconds after the first move of the client. The keys: standing to 6 s, walking 6 to 8.5, sprinting 10 to 12.5,
# sprinting and jumping 14 to 16.5, and walking without any turn from 18 to 20 as a control.
TIMELINE = [
    (1.0, "start", START),
    (3.0, "stand", "rotate {name} 90 -20"),
    (3.7, "stand", "rotate {name} ~30 ~10"),
    (4.4, "stand", "rotate {name} -30 10"),
    (5.2, "start", START),
    (7.0, "walk", "rotate {name} 0 15"),
    (7.5, "walk", "rotate {name} ~-45 ~5"),
    (8.0, "walk", "rotate {name} 100 -5"),
    (9.2, "start", START),
    (11.0, "sprint", "rotate {name} 45 10"),
    (11.5, "sprint", "rotate {name} ~20 ~-15"),
    (12.0, "sprint", "rotate {name} 135 5"),
    (13.2, "start", START),
    (15.0, "jump", "rotate {name} 30 0"),
    (15.5, "jump", "rotate {name} ~60 ~25"),
    (16.0, "jump", "rotate {name} -90 -30"),
    (17.2, "start", START),
    (21.0, "control", "time query daytime"),
]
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
parser.add_argument("--rounds", type=int, default=2)
args = parser.parse_args()

listener = socket.create_server(("127.0.0.1", args.listen))
listener.settimeout(900)
joins, seen = [], flags(0)[1]
for number in range(args.rounds):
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
    begin = time.monotonic()
    answers = []
    before = 0
    for at, phase, command in TIMELINE:
        if join.over.wait(max(0.0, begin + at - time.monotonic())):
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
    joins.append({"client": args.client, "name": join.name, "answers": answers, "flags": lines, "events": join.events})
    print("==", args.client, "round", number, "flags", len(lines), flush=True)
    for answer in answers:
        print("  ", answer["phase"], "|", answer["command"], "|", answer["answer"], "|", len(answer["flags"]), flush=True)
        for line in answer["flags"]:
            print("       ", line, flush=True)
    with open(args.out, "w") as out:
        json.dump(joins, out)
