"""Records everything a vanilla server sends to a client, and plays it back byte by byte.

    server-stream.py record --stream stream.json.gz --shots DIR --listen 25599 --server 25565 --rcon 25575 \\
        --password x --player NAME
    server-stream.py replay --stream stream.json.gz --shots DIR --listen 25599

`record` stands between the server (offline mode, compression off) and one client. It builds the views of `scenes.py`
through the server's console, waits for the client, moves the player from view to view and notes when a picture is due.
`replay` is the server: it sends the recorded packets unchanged, in the login and configuration after the answers they
followed, in play at their recorded times.

Both take a picture of the client's window at each noted moment, when DISPLAY is set and xdotool and xwd are there.

There are two sets of views (`--set`): `world`, and `players` with other players. Those are headless clients of ours,
which `record` starts with `--bots PATH_OF_MAKO_CLIENT`; their packets reach the recorded client from the server.
"""

import argparse
import base64
import gzip
import json
import os
import re
import socket
import struct
import subprocess
import threading
import time

import scenes

SETTLE = 12.0
# How long before a picture its key goes down.
KEY_LEAD = 1.0
SERVERBOUND_MOVES = (0x1D, 0x1E, 0x1F, 0x20)
# What the server waits for before it goes on: state and packet id.
ANSWERS = {("handshake", 0), ("login", 0), ("login", 3), ("config", 3), ("config", 7)}
ERRORS = ("error", "Unknown", "Incorrect", "Expected", "Invalid", "Unable", "Can't", "Could not", "No entity", "not loaded", "<--[HERE]", "Malformed", "Failed")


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


def varint(value):
    out = bytearray()
    while value > 0x7F:
        out.append(value & 0x7F | 0x80)
        value >>= 7
    return bytes(out + bytes([value]))


class Frames:
    """Cuts what a socket gives into packets."""

    def __init__(self, sock):
        self.sock, self.buffer = sock, b""

    def read(self):
        while True:
            size, body = varint_at(self.buffer, 0)
            if size is not None and len(self.buffer) >= body + size:
                packet, self.buffer = self.buffer[body:body + size], self.buffer[body + size:]
                return packet
            try:
                data = self.sock.recv(1 << 16)
            except OSError:
                data = b""
            if not data:
                return None
            self.buffer += data


class State:
    """The protocol state of both directions."""

    def __init__(self):
        self.client = self.server = "handshake"
        self.intent = None

    def sent_by_client(self, packet):
        kind, at = varint_at(packet, 0)
        before = self.client
        if before == "handshake":
            self.intent = packet[-1]
            self.client = self.server = "status" if self.intent == 1 else "login"
        elif (before, kind) == ("login", 3):
            self.client = self.server = "config"
        elif (before, kind) == ("config", 3):
            self.client = "play"
        return before, kind

    def sent_by_server(self, packet):
        kind, _ = varint_at(packet, 0)
        before = self.server
        if (before, kind) == ("config", 3):
            self.server = "play"
        return before, kind


class Rcon:
    def __init__(self, port, password):
        self.sock = socket.create_connection(("127.0.0.1", port), 10)
        self.sock.settimeout(60)
        self.ask(password, 3)

    def ask(self, text, kind=2):
        body = struct.pack("<ii", 1, kind) + text.encode() + b"\0\0"
        self.sock.sendall(struct.pack("<i", len(body)) + body)
        size = struct.unpack("<i", self.exactly(4))[0]
        return self.exactly(size)[8:-2].decode(errors="replace")

    def exactly(self, size):
        data = b""
        while len(data) < size:
            part = self.sock.recv(size - len(data))
            if not part:
                raise OSError("the console closed")
            data += part
        return data


class Camera:
    def __init__(self, folder):
        self.folder, self.window, self.work = folder, None, []
        os.makedirs(folder, exist_ok=True)

    def find(self):
        """The largest window; there is no window manager, and the title comes late."""
        try:
            tree = subprocess.run(["xwininfo", "-root", "-tree"], capture_output=True, text=True).stdout
        except OSError:
            return None
        windows = [(int(w) * int(h), window, f"{w}x{h}") for window, w, h in re.findall(r"^\s+(0x\w+) .*?\s(\d+)x(\d+)\+", tree, re.M)]
        if not windows or max(windows)[0] < 100_000:
            print("no window")
            return None
        _, self.window, size = max(windows)
        if size != "854x480":
            subprocess.run(["xdotool", "windowsize", self.window, "854", "480"])
            print("window", self.window, "was", size)
        return self.window

    def press(self, *action):
        if self.find():
            subprocess.run(["xdotool", "windowfocus", self.window])
            subprocess.run(["xdotool", *action])

    def shoot(self, name):
        if not self.find():
            return
        path = os.path.join(self.folder, name)
        with open(path + ".xwd", "wb") as out:
            subprocess.run(["xwd", "-silent", "-id", self.window], stdout=out)
        self.work.append(path)

    def finish(self):
        for path in self.work:
            subprocess.run(["convert", f"xwd:{path}.xwd", f"{path}.png"])
            os.remove(path + ".xwd")


def accept(listener):
    """The next client that wants to play; list pings are turned away."""
    while True:
        client, _ = listener.accept()
        client.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        frames = Frames(client)
        packet = frames.read()
        state = State()
        if packet:
            state.sent_by_client(packet)
            if state.intent != 1:
                return client, frames, state, packet
        client.close()


def record(args):
    console = Rcon(args.rcon, args.password)
    problems = []

    def run(command):
        answer = console.ask(command)
        if any(word in answer for word in ERRORS):
            problems.append([command, answer])
            print("PROBLEM", command[:200], "=>", answer[:300], flush=True)

    views = scenes.SETS[args.set]
    for command in scenes.SETUP:
        run(command)
    for number, view in enumerate(views):
        commands = scenes.build(number, view)
        run(commands[0])
        time.sleep(0.5)
        for command in commands[1:]:
            run(command)
    bots = start_bots(args) if args.bots and args.set == "players" else []
    listener = socket.create_server(("127.0.0.1", args.listen))
    print("built, waiting for the client", flush=True)
    client, client_frames, state, first = accept(listener)
    server = socket.create_connection(("127.0.0.1", args.server))
    server.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    start, lock = time.monotonic(), threading.Lock()
    events, marks, moved, over = [], [], threading.Event(), threading.Event()
    now = lambda: round((time.monotonic() - start) * 1000, 2)

    def note(way, packet):
        with lock:
            before, kind = state.sent_by_client(packet) if way == "c" else state.sent_by_server(packet)
            events.append([now(), way, before, base64.b64encode(packet).decode()])
            if way == "c" and before == "play" and kind in SERVERBOUND_MOVES:
                moved.set()

    events.append([0, "c", "handshake", base64.b64encode(first).decode()])
    server.sendall(varint(len(first)) + first)

    def pump(frames, target, way):
        while (packet := frames.read()) is not None:
            note(way, packet)
            try:
                target.sendall(varint(len(packet)) + packet)
            except OSError:
                break
        over.set()

    for frames, target, way in ((client_frames, server, "c"), (Frames(server), client, "s")):
        threading.Thread(target=pump, args=(frames, target, way), daemon=True).start()
    if not moved.wait(120):
        print("the client never moved")
    camera = Camera(args.shots)
    over.wait(SETTLE)
    camera.find()
    for number, view in enumerate(views):
        if over.is_set():
            print("the client left before", view.name)
            break
        for command in scenes.before(view, args.player):
            run(command)
        began = time.monotonic()
        run(scenes.camera(number, view, args.player))
        due = [(at, "run", command) for at, command in scenes.during(number, view, args.player)]
        due += [(at, "shoot", view.name + (f"-{i}" if len(view.at) > 1 else "")) for i, at in enumerate(view.at)]
        if view.click is not None:
            due.append((view.click, "press", ("click", "3")))
        if view.keys:
            due.append((min(view.at) - KEY_LEAD, "hold", view.keys))
        due += [(at, "act", action) for at, *action in view.acts]
        for at, what, value in sorted(due, key=lambda entry: entry[0]):
            time.sleep(max(0, began + at - time.monotonic()))
            if what == "run":
                run(value)
            elif what == "press":
                camera.press(*value)
            elif what == "act":
                marks.append({"act": value, "ms": now()})
                camera.press(*value)
            elif what == "hold":
                marks.append({"hold": value, "ms": now()})
                camera.press("keydown", value)
            else:
                marks.append({"name": value, "ms": now(), "camera": scenes.camera(number, view, args.player), "release": view.keys})
                camera.shoot(value)
                if view.keys:
                    camera.press("keyup", view.keys)
        time.sleep(max(0, began + view.stay - time.monotonic()))
    end = now()
    for sock in (client, server):
        sock.close()
    for bot in bots:
        bot.kill()
    camera.finish()
    with gzip.open(args.stream, "wt") as out:
        json.dump({"version": "1.21.11", "player": args.player, "end": end, "marks": marks, "events": events}, out)
    print(len(events), "packets,", len(marks), "pictures,", len(problems), "problems,", os.path.getsize(args.stream), "bytes")


def start_bots(args):
    """Other players on the server itself, each with its route."""
    os.makedirs(args.shots, exist_ok=True)
    bots = []
    for name, route in scenes.BOTS.items():
        path = os.path.join(args.shots, name)
        with open(path + ".route", "w") as out:
            out.write(route + "\n")
        with open(path + ".log", "w") as log:
            command = [args.bots, "--connect", f"127.0.0.1:{args.server}", "--game-version", "1.21.11", "--name", name,
                       "--headless", "--bot-route", path + ".route", "--seconds", "1200"]
            bots.append(subprocess.Popen(command, stdout=log, stderr=log))
        time.sleep(1.5)
    time.sleep(8)
    return bots


def replay(args):
    with gzip.open(args.stream, "rt") as stream:
        recorded = json.load(stream)
    listener = socket.create_server(("127.0.0.1", args.listen))
    client, frames, state, _ = accept(listener)
    camera = Camera(args.shots)
    answers, got = [], threading.Condition()
    answers.append(("handshake", 0))
    log = []
    start = time.monotonic()

    def listen():
        while (packet := frames.read()) is not None:
            with got:
                before, kind = state.sent_by_client(packet)
                answers.append((before, kind))
                log.append([round((time.monotonic() - start) * 1000, 1), before, kind, packet[:80].hex()])
                got.notify_all()
        with got:
            answers.append(None)
            got.notify_all()

    threading.Thread(target=listen, daemon=True).start()

    def wait_for(answer):
        with got:
            if not got.wait_for(lambda: answer in answers or None in answers, 120) or answer not in answers:
                raise SystemExit(f"the client did not answer {answer}")
            answers.remove(answer)

    play, marks, first = None, list(recorded["marks"]), None

    def take(mark):
        time.sleep(max(0, play + (mark["ms"] - first) / 1000 - time.monotonic()))
        if "act" in mark:
            camera.press(*mark["act"])
            return
        if "hold" in mark:
            camera.press("keydown", mark["hold"])
            return
        camera.shoot(mark["name"])
        if mark.get("release"):
            camera.press("keyup", mark["release"])

    try:
        for ms, way, before, data in recorded["events"]:
            packet = base64.b64decode(data)
            if way == "c":
                answer = (before, varint_at(packet, 0)[0])
                if answer in ANSWERS:
                    wait_for(answer)
                continue
            if before == "play":
                if play is None:
                    play, first = time.monotonic(), ms
                    threading.Timer(SETTLE - 2, camera.find).start()
                while marks and marks[0]["ms"] <= ms:
                    take(marks.pop(0))
                time.sleep(max(0, play + (ms - first) / 1000 - time.monotonic()))
            client.sendall(varint(len(packet)) + packet)
        for mark in marks:
            take(mark)
        print("played to the end")
    except OSError as error:
        print("the client left:", error)
    client.close()
    camera.finish()
    with open(os.path.join(args.shots, "answers.json"), "w") as out:
        json.dump(log, out)


parser = argparse.ArgumentParser()
parser.add_argument("mode", choices=("record", "replay"))
parser.add_argument("--stream", required=True)
parser.add_argument("--set", choices=tuple(scenes.SETS), default="world")
parser.add_argument("--bots", default="")
parser.add_argument("--shots", required=True)
parser.add_argument("--listen", type=int, default=25599)
parser.add_argument("--server", type=int, default=25565)
parser.add_argument("--rcon", type=int, default=25575)
parser.add_argument("--password", default="")
parser.add_argument("--player", default="MakoOracle")
arguments = parser.parse_args()
(record if arguments.mode == "record" else replay)(arguments)
