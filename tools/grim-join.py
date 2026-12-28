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
import re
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
# Routes of our bot played by every client (--fights); the opponents are always our bot, as in tools/anticheat-test.sh.
ROUTES = "tools/anticheat-1211"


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


def route(name):
    with open(f"{ROUTES}/scenarios/{name}.route") as file:
        return file.read().splitlines()


def ticks(lines):
    """How long a route is: a chat line takes one tick, blocks between repeat and end count as often as they run."""
    blocks = [[1, 0]]
    for line in lines:
        words = line.split("#")[0].split()
        if not words:
            continue
        if words[0] == "repeat":
            blocks.append([int(words[1]), 0])
        elif words[0] == "end":
            times, length = blocks.pop()
            blocks[-1][1] += times * length
        else:
            blocks[-1][1] += 1 if words[0] == "chat" else int(words[0])
    return blocks[0][1]


def opponents(name):
    """Starts the players the route names in its comments, six seconds apart."""
    started = []
    for line in route(name):
        words = line.split()
        if len(words) == 3 and words[0] == "#" and words[1] in ("target:", "target2:"):
            player = "Target" if words[1] == "target:" else "Target2"
            started.append(subprocess.Popen(
                [args.opponent, "--connect", f"localhost:{args.server}", "--game-version", "1.21.11", "--name", player,
                 "--headless", "--bot-route", f"{ROUTES}/targets/{words[2]}.route", "--seconds", "120"],
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
            time.sleep(6)
    return started


def fight(join, name):
    """Lets the client play the whole route; the flags of all players until it is over."""
    before, _ = flags(0)
    first = len(join.events)
    join.moved.wait(60)
    rcon(args.rcon, args.password, [f"op {join.name}"])
    join.over.wait(ticks(route(name)) / 20 + 4)
    after, _ = flags(0)
    said = after[len(before):]
    print(args.client, name, [line.split("Grim")[-1] for line in said], flush=True)
    return {"route": name, "first": first, "last": len(join.events), "flags": said}


parser = argparse.ArgumentParser()
for name in ("--listen", "--server", "--rcon"):
    parser.add_argument(name, type=int, required=True)
for name in ("--out", "--password", "--log", "--client"):
    parser.add_argument(name, required=True)
parser.add_argument("--command")
parser.add_argument("--hops", type=int, default=0, help="join this often and teleport between HOPS instead")
parser.add_argument("--blasts", type=int, default=0, help="this many rounds of blasts in each of the --hops joins")
parser.add_argument("--falls", type=int, default=0, help="this many rounds of far falls in each of the --hops joins")
parser.add_argument("--fights", default="", help="routes to play, one join each, with {route} for its file in --command")
parser.add_argument("--rounds", type=int, default=1, help="how often to play all of them")
parser.add_argument("--opponent", help="our client, for the players a route names as its targets")
parser.add_argument("--write-scenarios", help="only write the routes as scenes for the recorder, for this player name")
args = parser.parse_args()
fights = args.fights.split() * args.rounds
if args.write_scenarios:
    with open(args.out, "w") as out:
        json.dump([{"name": f"{name}_{number}", "stage": "play", "track": True, "end_ticks": ticks(route(name)) + 1200,
                    "route": [re.sub(r"\bBot\b", args.write_scenarios, line) for line in route(name)]}
                   for number, name in enumerate(fights)], out)
    raise SystemExit

listener = socket.create_server(("127.0.0.1", args.listen))
listener.settimeout(900)
joins, seen = [], flags(0)[1]
for number, place in enumerate(fights or [None] * args.hops or [None, *PLACES]):
    process = subprocess.Popen(shlex.split(args.command.replace(
        "{route}", f"{ROUTES}/scenarios/{place}.route"))) if args.command else None
    try:
        client, _ = listener.accept()
    except TimeoutError:
        print("nobody came")
        break
    listener.settimeout(240)
    others = opponents(place) if fights else []
    join = Join(client)
    join.run()
    if fights:
        while join.name is None and not join.over.wait(0.01):
            pass
        rcon(args.rcon, args.password, [f"op {join.name}"])
        answers = fight(join, place)
        rcon(args.rcon, args.password, [f"kick {join.name} done"])
        for other in others:
            other.kill()
            other.wait()
    else:
        join.moved.wait(60)
        join.over.wait(STAY)
    if fights:
        pass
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
