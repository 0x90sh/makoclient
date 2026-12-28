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
# A blast beside and above a player who stands on one weak block (--blasts): "hole" has solid blocks around that
# block, "open" has nothing around it, "stays" has a floor that no blast breaks. Each with the wire as it is, and
# with everything after the Explode packet held back for a moment, so that it reaches the client in one tick.
KINDS = ("hole", "open", "stays")
HOLDS = (0, 0.07)
EXPLODE = 0x24
FEET = (-100.5, 100, -100.5)
# The first teleport of the route "fall-damage", again and again (--falls): after a moment back at the start, after
# so long that the server has unloaded the far chunks too, and to a place where nobody has been on this server.
FALL_FROM = (288.6850330622161, 67.0, -90.5, -90, 19.95)
FALL_TO = (200.5, 79.0, 185.5, -90, 0)
FALLS = (("again", 3), ("unloaded", 14), ("new", 3))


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
        self.hold = 0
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
                if data and way == "out":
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
                if way == "in":
                    if self.state["in"] == "play" and buffer[body] == EXPLODE and self.hold:
                        time.sleep(self.hold)
                    try:
                        target.sendall(buffer[:body + size])
                    except OSError:
                        break
                    at = round((time.monotonic() - self.start) * 1000, 1)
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


def blasts(join, rounds):
    """What Grim says to each blast, and where in the events it is."""
    def ask(*commands):
        return rcon(args.rcon, args.password, commands)
    x, y, z = FEET
    print(ask("forceload add -112 -112 -90 -90", f"effect give {join.name} minecraft:resistance 1000 4",
              f"tp {join.name} {x} {y + 20} {z} 0 0"))
    if join.over.wait(2):
        return []
    answers = []
    for number in range(rounds):
        for kind in KINDS:
            for hold in HOLDS:
                floor = {"open": "air"}.get(kind, "obsidian")
                block = {"stays": "obsidian"}.get(kind, "glass")
                made = ask("fill -108 94 -108 -94 118 -94 air", "fill -108 93 -108 -94 93 -94 obsidian",
                           f"fill -108 99 -108 -94 99 -94 {floor}", f"setblock -101 99 -101 {block}",
                           f"tp {join.name} {x} {y} {z} 0 0")
                if join.over.wait(1.3):
                    return answers
                before, _ = flags(0)
                join.hold = hold
                first = len(join.events)
                made += ask(f"summon minecraft:tnt {x} {y + 3} {z + 2} {{fuse:1}}")
                if join.over.wait(1.5):
                    return answers
                after, _ = flags(0)
                answers.append({"kind": kind, "hold": hold, "first": first, "last": len(join.events),
                                "said": made, "flags": after[len(before):]})
                print(args.client, number, kind, hold, after[len(before):], flush=True)
    return answers


def new_place():
    """A place 12 blocks above ground that no client of this server has been to."""
    try:
        with open("places-used") as used:
            number = int(used.read())
    except FileNotFoundError:
        number = 0
    with open("places-used", "w") as used:
        used.write(str(number + 1))
    return (3000.5 + 320 * number, 79.0, 185.5, -90, 0)


def falls(join, rounds):
    """What Grim says to each far teleport into the air, and where in the events it is."""
    answers = []
    for number in range(rounds):
        for kind, wait in FALLS:
            target = new_place() if kind == "new" else FALL_TO
            for place, stay in ((FALL_FROM, wait), (target, 3)):
                before, _ = flags(0)
                first = len(join.events)
                rcon(args.rcon, args.password, [f"effect give {join.name} minecraft:instant_health 1 5",
                                                f"tp {join.name} " + " ".join(map(str, place))])
                if join.over.wait(stay):
                    return answers
                after, _ = flags(0)
                answers.append({"to": place[:3], "kind": kind if place is target else "back", "first": first,
                                "last": len(join.events), "flags": after[len(before):]})
                if place is target:
                    print(args.client, number, kind, after[len(before):], flush=True)
    return answers


# What the player sits on and how the ride ends (--mounts): the mount dies under the player, or the server takes
# the player off. A pig follows only a player who holds the carrot.
RIDES = (("pig", None, "kill"), ("pig", "carrot_on_a_stick", "kill"), ("pig", None, "off"), ("horse", None, "kill"))


def mounts(join, rounds):
    """What Grim says when a ride ends, and where in the events that is."""
    x, y, z = -100.5, 67, -100.5
    mount = "@e[tag=ridden,limit=1]"
    answers = []
    for number in range(rounds):
        for kind, held, end in RIDES:
            hand = f"item replace entity {join.name} weapon.mainhand with minecraft:{held}" if held else "list"
            made = rcon(args.rcon, args.password, [
                "kill @e[tag=ridden]", "kill @e[type=minecraft:item]", f"clear {join.name}", hand,
                f"tp {join.name} {x} {y} {z} -90 45",
                f'summon minecraft:{kind} {x + 2} {y} {z} {{Tags:["ridden"],Tame:1b,Rotation:[90f,0f],attributes:'
                '[{id:"minecraft:movement_speed",base:0.0d}],equipment:{saddle:{id:"minecraft:saddle",count:1}}}'])
            if join.over.wait(1):
                return answers
            sat, _ = flags(0)
            made += rcon(args.rcon, args.password, [f"ride {join.name} mount {mount}"])
            if join.over.wait(1.5):
                return answers
            before, _ = flags(0)
            first = len(join.events)
            made += rcon(args.rcon, args.password,
                         [f"kill {mount}" if end == "kill" else f"ride {join.name} dismount"])
            if join.over.wait(2.5):
                return answers
            after, _ = flags(0)
            answers.append({"kind": kind, "held": held, "end": end, "first": first, "last": len(join.events),
                            "said": made, "sitting": before[len(sat):], "flags": after[len(before):]})
            print(args.client, number, kind, held, end, before[len(sat):], after[len(before):], flush=True)
    return answers


parser = argparse.ArgumentParser()
for name in ("--listen", "--server", "--rcon"):
    parser.add_argument(name, type=int, required=True)
for name in ("--out", "--password", "--log", "--client"):
    parser.add_argument(name, required=True)
parser.add_argument("--command")
parser.add_argument("--hops", type=int, default=0, help="join this often and teleport between HOPS instead")
parser.add_argument("--blasts", type=int, default=0, help="this many rounds of blasts in each of the --hops joins")
parser.add_argument("--falls", type=int, default=0, help="this many rounds of far falls in each of the --hops joins")
parser.add_argument("--mounts", type=int, default=0, help="this many rounds of rides in each of the --hops joins")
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
    if args.mounts:
        answers = mounts(join, args.mounts)
        rcon(args.rcon, args.password, [f"kick {join.name} done"])
    elif args.falls:
        answers = falls(join, args.falls)
        rcon(args.rcon, args.password, [f"kick {join.name} done"])
    elif args.blasts:
        answers = blasts(join, args.blasts)
        rcon(args.rcon, args.password, [f"kick {join.name} done"])
    elif args.hops:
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
