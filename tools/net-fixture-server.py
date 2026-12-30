#!/usr/bin/env python3
"""Offline-mode 1.21.11 (protocol 774) server for unusual but legal connections: transfers, cookies, codes of
conduct, dialogs in configuration, limbo servers, reconfiguration, odd status answers. The real client
(oracle-1211 in pack-server mode, PackSession and NetSession) or our client connects; every packet in both
directions is logged in order ("frames" are the bytes sent, "hex" the body of a packet received).

    python3 tools/net-fixture-server.py --scenarios S.json --out OUT.json [--port 25599]

It takes the arguments of tools/pack-fixture-server.py, whose packets it builds on. A scenario is one connection
and, in "then", the ones that follow it (after a transfer). Keys of a connection:

"login": events before Login Success. "config": events after the registries. "script": play events with "at"
(milliseconds after the join). "end": how long play runs. "known_packs": the list to offer as [namespace, id,
version], or null to send none. "registries", "tags", "features": false leaves them out. "registries": "own"
sends some with their data, some empty and no others, like a limbo server. "no_position",
"no_wait_event", "no_chunk", "chunks", "floor", "y", "game_mode": the join, as in the pack server; "enforce":
false says that secure chat is not enforced; "join_after": seconds between the configuration and the join.
"refuse": {"/path": [status, body]} is what the account services answer instead (with --accounts, see
tools/account-fixture.py); their requests are logged with "dir": "account". The login event "encrypt" asks for
encryption, "authenticate": false without a session (the event takes no "at" and no "quiet"). "set_compression"
packs what follows from "threshold" bytes on; an event with "packing": "always" or "never" breaks that rule. The log
has the packets unpacked, and "packed" the bytes of what the client packed.
"then": the next connections. "stage": "list" answers server list pings instead: "status" is the JSON to send
(text, or null to close at once), "pong": "ok"|"wrong"|"none", "silent": true to take the question and never answer, "legacy": the text to answer a 0xFE ping with.

"reconfigure" in a script leaves play for a new configuration, with the keys of a connection; "rejoin" sends the
join once more. Any other event is one of the pack server's kinds or one of the kinds in `event_bytes`; "quiet" is how long (seconds) the
server listens after a login or configuration event before the next one.
"""
import argparse
import glob
import hashlib
import importlib.util
import json
import os
import socket
import struct
import subprocess
import sys
import tempfile
import time
import zipfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("pack_fixture", os.path.join(HERE, "pack-fixture-server.py"))
base = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(base)
SPEC = importlib.util.spec_from_file_location("account_fixture", os.path.join(HERE, "account-fixture.py"))
accounts = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(accounts)
frame, varint, string = base.frame, base.varint, base.string

# Access token, name and id of the player that tools/oracle-1211/build.gradle starts the game with. No such account.
PLAYER = ("fixture-token", "MakoOracle", "0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c37")
LONGEST_LOGGED = 600
# A chat session with its key and certificate has 834 bytes.
LONGEST_HEARD = 1200
# Logged whatever their length: the signatures are made while the server runs.
CHAT_KINDS = ("player_chat", "player_info", "delete_chat")
# The chat signatures of this connection by their number in the scenario, and the sessions of the senders.
SIGNATURES = {}
SESSIONS = {}
KEYS = {}
# A limbo server's own registries: these with data, these without entries, the rest left out.
OWN_DATA = (
    "cat_variant", "chat_type", "chicken_variant", "cow_variant", "damage_type", "dimension_type",
    "frog_variant", "painting_variant", "pig_variant", "wolf_sound_variant", "wolf_variant",
    "worldgen/biome", "zombie_nautilus_variant",
)
OWN_EMPTY = ("banner_pattern", "enchantment", "instrument", "jukebox_song", "trim_material", "trim_pattern")


class Closed(Exception):
    pass


def varint_at(data, at):
    """(value, end) of the VarInt at `at`; IndexError when the bytes end before it does."""
    value = shift = 0
    while True:
        byte = data[at]
        at += 1
        value |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            return value, at


def nbt_value(value):
    """(type, payload) of a JSON value: objects, lists, strings, ints, floats and booleans."""
    if isinstance(value, bool):
        return 1, bytes([value])
    if isinstance(value, int):
        return 3, struct.pack(">i", value)
    if isinstance(value, float):
        return 6, struct.pack(">d", value)
    if isinstance(value, str):
        data = value.encode()
        return 8, struct.pack(">H", len(data)) + data
    if isinstance(value, list):
        items = [nbt_value(item) for item in value]
        if len({kind for kind, _ in items}) > 1:
            if all(isinstance(item, (int, float)) for item in value):
                items = [nbt_value(float(item)) for item in value]
            else:
                items = [nbt_value(item if isinstance(item, dict) else {"": item}) for item in value]
        kind = items[0][0] if items else 0
        return 9, bytes([kind]) + struct.pack(">i", len(items)) + b"".join(body for _, body in items)
    out = b""
    for key, item in value.items():
        kind, body = nbt_value(item)
        name = key.encode()
        out += bytes([kind]) + struct.pack(">H", len(name)) + name + body
    return 10, out + b"\x00"


def network_nbt(value):
    kind, body = nbt_value(value)
    return bytes([kind]) + body


class Connection:
    def __init__(self, sock, log):
        self.sock = sock
        self.buffer = b""
        self.log = log
        self.state = "login"
        self.started = time.monotonic()
        self.secret = self.reading = self.writing = None
        self.threshold = None

    def ms(self):
        return int((time.monotonic() - self.started) * 1000)

    def send(self, data, note):
        entry = {"ms": self.ms(), "state": self.state, "dir": "out", **note}
        # The game's own data never goes into a log.
        if not note.get("own_data") and (
            len(data) <= LONGEST_LOGGED
            or note.get("kind") in CHAT_KINDS
            or any(inner["kind"] in CHAT_KINDS for inner in note.get("events", []))
        ):
            entry["frames"] = data.hex()
        self.log["events"].append(entry)
        if self.threshold is not None:
            data = self.packed(data, note.get("packing"))
        if self.writing:
            data = self.writing.update(data)
        try:
            self.sock.sendall(data)
        except OSError as error:
            raise Closed() from error

    def packed(self, frames, how):
        out = b""
        while frames:
            length, start = varint_at(frames, 0)
            payload, frames = frames[start : start + length], frames[start + length :]
            pack = how == "always" or how != "never" and length >= self.threshold
            body = varint(length) + zlib.compress(payload) if pack else b"\x00" + payload
            out += varint(len(body)) + body
        return out

    def fill(self, seconds):
        self.sock.settimeout(max(seconds, 0.001))
        try:
            data = self.sock.recv(65536)
        except socket.timeout:
            return False
        except OSError as error:
            raise Closed() from error
        if not data:
            raise Closed()
        self.buffer += self.reading.update(data) if self.reading else data
        return True

    def encrypt(self, secret):
        """Both directions are encrypted from here on, also what has come already."""
        from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

        cipher = Cipher(algorithms.AES(secret), modes.CFB8(secret))
        self.secret, self.reading, self.writing = secret, cipher.decryptor(), cipher.encryptor()
        self.buffer = self.reading.update(self.buffer)

    def account_request(self, request):
        self.log["events"].append({"ms": self.ms(), "state": self.state, "dir": "account", **request})

    def take(self):
        """The next whole frame in the buffer, or None."""
        try:
            length, start = varint_at(self.buffer, 0)
        except IndexError:
            return None
        if len(self.buffer) < start + length:
            return None
        data = self.buffer[start : start + length]
        self.buffer = self.buffer[start + length :]
        packed = None
        if self.threshold is not None:
            size, start = varint_at(data, 0)
            data = data[start:]
            if size:
                packed = data
                data = zlib.decompress(packed)
                assert len(data) == size, "the size the client gives is the size it is"
        packet_id, i = varint_at(data, 0)
        body = data[i:]
        entry = {"ms": self.ms(), "state": self.state, "dir": "in", "id": packet_id}
        entry["hex" if len(body) <= LONGEST_HEARD else "length"] = body.hex() if len(body) <= LONGEST_HEARD else len(body)
        if packed is not None:
            entry["packed"] = packed.hex()
        self.log["events"].append(entry)
        return packet_id, body

    def read(self, seconds):
        """One frame, or None after `seconds`."""
        deadline = time.monotonic() + seconds
        while True:
            found = self.take()
            if found:
                return found
            left = deadline - time.monotonic()
            if left <= 0:
                return None
            self.fill(left)

    def wait_for(self, packet_id, seconds=60):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            found = self.read(deadline - time.monotonic())
            if found and found[0] == packet_id:
                return found[1]
        raise Closed()

    def listen(self, seconds):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.read(deadline - time.monotonic())


def known_packs(packs):
    return varint(len(packs)) + b"".join(string(part) for pack in packs for part in pack)


def teleport(event):
    pos = event.get("pos", [0.5, 4.0, 0.5])
    motion = event.get("motion", [0, 0, 0])
    yaw, pitch = event.get("look", [0, 0])
    body = varint(event.get("id", 1)) + struct.pack(">6d", *pos, *motion) + struct.pack(">ff", yaw, pitch)
    return body + struct.pack(">I", event.get("relative", 0))


def sender_id(event):
    return bytes([event.get("sender", 0)]) + bytes(range(1, 16))


def signature(number):
    return SIGNATURES.get(number, bytes([number % 256]) * 256)


def packed_signature(which):
    """A signature by its number, or {"id": n} for a place in the client's cache."""
    return varint(which["id"] + 1) if isinstance(which, dict) else b"\x00" + signature(which)


def private_key(which):
    if which not in KEYS:
        path = os.path.join(tempfile.mkdtemp(), "key.pem")
        subprocess.run(["openssl", "genrsa", "-out", path, "2048"], check=True, capture_output=True)
        KEYS[which] = path
    return KEYS[which]


def chat_key(player):
    """A chat session: a new key each time the server runs, with a certificate nobody signed (the recorder
    takes it, see ProfilePublicKeyMixin)."""
    der = ["openssl", "rsa", "-in", private_key(player.get("which", 0)), "-pubout", "-outform", "DER"]
    key = subprocess.run(der, check=True, capture_output=True).stdout
    expires = struct.pack(">q", int(time.time() * 1000) + player.get("expires", 3_600_000))
    return expires + varint(len(key)) + key + varint(512) + bytes(512)


def sign(event, sent):
    """Signs a message as the protocol wiki describes (Signed Chat)."""
    session, which = SESSIONS[event.get("sender", 0)]
    text = event["text"].encode()
    seen = [signature(number) for number in event.get("seen", [])]
    body = struct.pack(">i", 1) + sender_id(event) + bytes([session]) * 16
    body += struct.pack(">iqq", event.get("link", event["index"]), 0, sent // 1000)
    body += struct.pack(">i", len(text)) + text + struct.pack(">i", len(seen)) + b"".join(seen)
    command = ["openssl", "dgst", "-sha256", "-sign", private_key(which)]
    SIGNATURES[event["signature"]] = subprocess.run(command, input=body, check=True, capture_output=True).stdout


def command_tree():
    """/say2 <text>, /tell2 <who> <message> and /do2 <message>: only the last argument of two of them is signed."""
    word, greedy, message = varint(5) + varint(0), varint(5) + varint(2), varint(20)
    nodes = [
        b"\x00" + varint(3) + varint(1) + varint(3) + varint(6),
        b"\x01" + varint(1) + varint(2) + string("say2"),
        b"\x06" + varint(0) + string("text") + greedy,
        b"\x01" + varint(1) + varint(4) + string("tell2"),
        b"\x02" + varint(1) + varint(5) + string("who") + word,
        b"\x06" + varint(0) + string("message") + message,
        b"\x01" + varint(1) + varint(7) + string("do2"),
        b"\x06" + varint(0) + string("action") + message,
    ]
    return frame(0x10, varint(len(nodes)) + b"".join(nodes) + varint(0))


def event_bytes(event, state, extra):
    """The bytes of an event; the ids are those of its state (login, config or play)."""
    kind = event["kind"]
    play = state == "play"
    if kind == "many":
        return b"".join(event_bytes(inner, state, extra) for inner in event["events"])
    if kind == "query":
        return frame(0x04, varint(event["id"]) + string(event["channel"]) + bytes.fromhex(event.get("data", "")))
    if kind == "set_compression":
        return frame(0x03, varint(event["threshold"] & 0xFFFFFFFF))
    if kind == "cookie_request":
        return frame({"login": 0x05, "config": 0x00, "play": 0x15}[state], string(event["key"]))
    if kind == "store_cookie":
        data = bytes.fromhex(event["data"])
        return frame(0x76 if play else 0x0A, string(event["key"]) + varint(len(data)) + data)
    if kind == "transfer":
        return frame(0x7F if play else 0x0B, string(event["host"]) + varint(event["port"]))
    if kind == "keep_alive":
        return frame(0x2B if play else 0x04, struct.pack(">q", event["id"]))
    if kind == "ping":
        return frame(0x3B if play else 0x05, struct.pack(">i", event["id"]))
    if kind == "reset_chat":
        return frame(0x06)
    if kind == "report_details":
        return frame(0x86 if play else 0x0F, varint(1) + string("Fixture") + string("details"))
    if kind == "conduct":
        return frame(0x13, string(event["text"]))
    if kind == "dialog":
        body = network_nbt(event["dialog"])
        return frame(0x8A, b"\x00" + body) if play else frame(0x12, body)
    if kind == "clear_dialog":
        return frame(0x89 if play else 0x11)
    if kind == "known_packs":
        return frame(0x0E, known_packs(event["packs"]))
    if kind == "registry":
        body = string(event["id"]) + varint(len(event["entries"]))
        for name, data in event["entries"]:
            body += string(name) + (b"\x00" if data is None else b"\x01" + network_nbt(data))
        return frame(0x07, body)
    if kind == "teleport":
        return frame(0x46, teleport(event))
    if kind == "player_chat":
        sent = int(time.time() * 1000) if event.get("time") == "now" else 1700000000000
        sent += event.get("later", 0)
        if event.get("signed"):
            sign(event, sent)
        body = varint(event["global"]) + sender_id(event) + varint(event["index"])
        body += b"\x01" + signature(event["signature"]) if "signature" in event else b"\x00"
        body += string(event["text"]) + struct.pack(">qq", sent, 0)
        previous = event.get("previous", [])
        body += varint(len(previous)) + b"".join(map(packed_signature, previous))
        body += b"\x00" + varint(event.get("filter", 0))
        return frame(0x3F, body + varint(1) + base.nbt_text(event.get("name", "Someone")) + b"\x00")
    if kind == "delete_chat":
        return frame(0x1F, packed_signature(event["signature"]))
    if kind == "player_info":
        body = b"\x0b" + varint(len(event["players"]))
        for player in event["players"]:
            body += sender_id(player) + string(player["name"]) + varint(0)
            session = player.get("session")
            SESSIONS[player.get("sender", 0)] = (session, player.get("which", 0))
            body += b"\x00" if session is None else b"\x01" + bytes([session]) * 16 + chat_key(player)
            body += b"\x01"
        return frame(0x44, body)
    if kind == "commands":
        return command_tree()
    if kind == "wait_event":
        return frame(0x26, bytes([13]) + struct.pack(">f", 0.0))
    if kind == "abilities":
        return frame(0x3E, struct.pack(">bff", event["flags"], event["fly"], event["walk"]))
    if kind == "bundle":
        return frame(0x00)
    if kind == "chunk":
        return base.chunk_batch(event)
    if kind == "chunk_batch_end":
        return frame(0x0B, varint(event["size"]))
    if kind == "chunk_batch_start":
        return frame(0x0C)
    if kind == "one_chunk":
        return base.empty_chunk(event["x"], event["z"], event.get("floor", False))
    if kind == "respawn":
        frames = base.respawn_frames({**event, "no_wait_event": True}, extra["dimensions"])
        if event.get("no_position"):
            frames = frames[: -len(base.position_frame(4.0))]
        return frames if event.get("no_wait_event") else frames + event_bytes({"kind": "wait_event"}, state, extra)
    if kind == "spawn":
        body = varint(event["id"]) + struct.pack(">QQ", 7, event["id"]) + varint(event["type"])
        return frame(0x01, body + struct.pack(">3d", *event["pos"]) + b"\x00" + bytes(3) + varint(0))
    if kind == "passengers":
        return frame(0x69, varint(event["vehicle"]) + varint(len(event["riders"])) + b"".join(map(varint, event["riders"])))
    if kind == "remove":
        return frame(0x4B, varint(len(event["ids"])) + b"".join(map(varint, event["ids"])))
    if kind == "sync_entity":
        body = varint(event["id"]) + struct.pack(">6d", *event["pos"], *event.get("motion", [0, 0, 0]))
        return frame(0x23, body + struct.pack(">ff", *event.get("look", [0, 0])) + bytes([event.get("ground", False)]))
    if kind == "teleport_entity":
        return frame(0x7B, teleport(event) + bytes([event.get("ground", False)]))
    if kind == "move_entity":
        body = varint(event["id"]) + struct.pack(">hhh", *event["by"])
        if "look" in event:
            return frame(0x34, body + struct.pack(">bb", *event["look"]) + bytes([event.get("ground", False)]))
        return frame(0x33, body + bytes([event.get("ground", False)]))
    if kind == "rotate_entity":
        return frame(0x36, varint(event["id"]) + struct.pack(">bb", *event["look"]) + bytes([event.get("ground", False)]))
    if kind == "map":
        colours = bytes((x // 8 + y // 8) % 2 * 30 + 4 for y in range(128) for x in range(128))
        return frame(0x31, varint(event["id"]) + bytes([0, 0, 0, 128, 128, 0, 0]) + varint(len(colours)) + colours)
    if kind == "camera":
        return frame(0x5B, varint(event["id"]))
    if kind == "start_configuration":
        return frame(0x74)
    return base.event_frame(event, play, extra.get("url", "http://127.0.0.1:9/pack.zip"), extra.get("sha1", "0" * 40))


def scripted(conn, event, extra):
    note = {key: value for key, value in event.items() if key not in ("at", "quiet")}
    conn.send(event_bytes(event, conn.state, extra), note)


def encrypt(conn, event, extra):
    """Encryption Request and its answer. What the session service heard has to fit the server's own hash."""
    key, token, server_id = extra["key"], os.urandom(4), event.get("server_id", "")
    body = string(server_id) + varint(len(key.public)) + key.public + varint(4) + token
    conn.send(frame(0x01, body + bytes([event.get("authenticate", True)])), event)
    answer = conn.wait_for(0x01)
    parts = []
    while answer:
        length, i = answer[0] & 0x7F, 1
        if answer[0] & 0x80:
            length, i = length | answer[1] << 7, 2
        parts.append(accounts.openssl("pkeyutl", "-decrypt", "-inkey", key.path, data=answer[i : i + length]))
        answer = answer[i + length :]
    secret, returned = parts
    conn.encrypt(secret)
    server_hash = accounts.server_hash(server_id, secret, key.public)
    heard = [e["body"].get("serverId") for e in conn.log["events"] if e.get("path") == "/session/minecraft/join"]
    entry = {"kind": "encryption", "secret": len(secret), "token": returned == token, "heard": heard == [server_hash]}
    conn.log["events"].append({"ms": conn.ms(), "state": conn.state, "dir": "note", **entry})


def login(conn, spec, extra):
    """From Login Start to Login Acknowledged."""
    body = conn.wait_for(0x00)
    name, i = base.read_string(body, 0)
    uuid = body[i : i + 16]
    for event in spec.get("login", []):
        if event["kind"] == "encrypt":
            encrypt(conn, event, extra)
            continue
        scripted(conn, event, {})
        if event["kind"] == "set_compression":
            conn.threshold = event["threshold"] if event["threshold"] >= 0 else None
        conn.listen(event.get("quiet", 0.2))
    conn.send(frame(0x02, uuid + string(name) + varint(0)), {"kind": "login_success"})
    conn.wait_for(0x03)
    conn.state = "config"


def game_data():
    """The 1.21.11 jar the recorder's build downloaded, or that of our client's own install."""
    roots = [os.path.expanduser("~/.gradle/caches/fabric-loom"), os.path.join(HERE, "oracle-1211", ".gradle")]
    roots += [os.environ[key] for key in ("MAKO_MINECRAFT_DIR",) if key in os.environ]
    for root in roots:
        for path in sorted(glob.glob(os.path.join(root, "**", "*.jar"), recursive=True)):
            if "1.21.11" in path:
                jar = zipfile.ZipFile(path)
                if "data/minecraft/damage_type/arrow.json" in jar.namelist():
                    return jar
    raise SystemExit("no 1.21.11 jar with the game's data")


def own_registries(conn, recorded):
    """The registries of a server with its own data, under the entry names of the recorded ones."""
    jar = game_data()
    for wire in recorded["minecraft:registry_data"]:
        registry, i = base.read_string(wire, 0)
        path = registry.removeprefix("minecraft:")
        if path in OWN_EMPTY:
            conn.send(frame(0x07, string(registry) + varint(0)), {"kind": "registry", "id": registry})
        if path not in OWN_DATA:
            continue
        count = shift = 0
        while True:
            byte = wire[i]
            i += 1
            count |= (byte & 0x7F) << shift
            shift += 7
            if not byte & 0x80:
                break
        body = string(registry) + varint(count)
        for _ in range(count):
            name, i = base.read_string(wire, i)
            i += 1
            data = json.loads(jar.read(f"data/minecraft/{path}/{name.removeprefix('minecraft:')}.json"))
            # Timelines are named by tags, which this server does not send.
            data.pop("timelines", None)
            body += string(name) + b"\x01" + network_nbt(data)
        conn.send(frame(0x07, body), {"kind": "registry", "id": registry, "own_data": True})


def configure(conn, spec, recorded, extra):
    if spec.get("features", True):
        conn.send(frame(0x0C, recorded["minecraft:update_enabled_features"][0]), {"kind": "features"})
    packs = spec.get("known_packs", [["minecraft", "core", "1.21.11"]])
    if packs is not None:
        conn.send(frame(0x0E, known_packs(packs)), {"kind": "known_packs", "packs": packs})
        conn.wait_for(0x07)
    if spec.get("registries", True) == "own":
        own_registries(conn, recorded)
    elif spec.get("registries", True):
        for wire in recorded["minecraft:registry_data"]:
            conn.send(frame(0x07, wire), {"kind": "registry", "id": base.read_string(wire, 0)[0]})
    if spec.get("tags", True):
        conn.send(frame(0x0D, extra["tags"]), {"kind": "tags"})
    for event in spec.get("config", []):
        scripted(conn, event, extra)
        conn.listen(event.get("quiet", 0.3))
    conn.send(frame(0x03), {"kind": "finish_configuration"})
    conn.wait_for(0x03)
    conn.state = "play"


def join(conn, spec, extra):
    # The real client drops out when chunks come before it has switched its own side to play.
    time.sleep(0.1)
    conn.listen(spec.get("join_after", 0))
    conn.started = time.monotonic()
    body = struct.pack(">i", 1) + b"\x00" + varint(1) + string("minecraft:overworld")
    body += varint(1) + varint(8) + varint(8) + b"\x00\x01\x00"
    body += varint(extra["dimensions"]["minecraft:overworld"]) + string("minecraft:overworld") + struct.pack(">q", 0)
    body += struct.pack(">bBBB", spec.get("game_mode", 0), 255, 0, 0) + b"\x00" + varint(0) + varint(63)
    body += bytes([spec.get("enforce", True)])
    conn.send(frame(0x30, body), {"kind": "join"})
    if not spec.get("no_wait_event"):
        scripted(conn, {"kind": "wait_event"}, extra)
    conn.send(frame(0x5C, varint(0) + varint(0)), {"kind": "chunk_centre"})
    if not spec.get("no_chunk"):
        scripted(conn, {"kind": "chunk", "chunks": spec.get("chunks", [[0, 0]]), "floor": spec.get("floor", False)}, extra)
    if not spec.get("no_position"):
        scripted(conn, {"kind": "teleport", "id": 1, "pos": [0.5, spec.get("y", 4.0), 0.5]}, extra)


def play(conn, spec, recorded, extra):
    join(conn, spec, extra)
    script = sorted(spec.get("script", []), key=lambda event: event["at"])
    started = time.monotonic()
    beat = started
    every = spec.get("keep_alive_every", 5)
    while True:
        now = time.monotonic()
        ms = int((now - started) * 1000)
        if ms >= spec.get("end", 5000):
            break
        while script and script[0]["at"] <= ms:
            event = script.pop(0)
            if event["kind"] == "reconfigure":
                scripted(conn, {"kind": "start_configuration"}, extra)
                conn.wait_for(0x0F)
                conn.state = "config"
                conn.listen(event.get("quiet", 0.3))
                configure(conn, event, recorded, extra)
                join(conn, event, extra)
            elif event["kind"] == "rejoin":
                join(conn, event, extra)
            else:
                scripted(conn, event, extra)
        if now - beat >= every:
            beat = now
            scripted(conn, {"kind": "keep_alive", "id": ms}, extra)
        due = script[0]["at"] / 1000 if script else spec.get("end", 5000) / 1000
        conn.read(min(max(due - (time.monotonic() - started), 0.001), 0.25))
    conn.send(base.frame(0x20, base.text_nbt("net fixture done")), {"kind": "disconnect"})
    conn.listen(1.0)


def handshake(conn):
    body = conn.wait_for(0x00, 20)
    protocol = shift = i = 0
    while True:
        byte = body[i]
        i += 1
        protocol |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            break
    host, i = base.read_string(body, i)
    port = struct.unpack(">H", body[i : i + 2])[0]
    return {"protocol": protocol, "host": host, "port": port, "intent": body[i + 2]}


def accept(listeners, seconds):
    """The next connection on any of the ports."""
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        for listener in listeners:
            listener.settimeout(0.05)
            try:
                return listener.accept()[0], listener.getsockname()[1]
            except socket.timeout:
                continue
    return None


def connection(sock, port, spec, recorded, extra):
    log = {"port": port, "events": []}
    conn = Connection(sock, log)
    SIGNATURES.clear()
    SESSIONS.clear()
    service = extra.get("accounts")
    if service:
        service.refuse = spec.get("refuse", {})
        service.heard = conn.account_request
    try:
        log["handshake"] = handshake(conn)
        login(conn, spec, extra)
        configure(conn, spec, recorded, extra)
        play(conn, spec, recorded, extra)
        log["final"] = True
    except (Closed, struct.error, IndexError):
        log["closed_by_client"] = True
        log["closed_ms"] = conn.ms()
    finally:
        sock.close()
    return log


def status(sock, port, spec):
    log = {"port": port, "events": []}
    conn = Connection(sock, log)
    try:
        conn.fill(5)
        if conn.buffer[:1] == b"\xfe":
            deadline = time.monotonic() + 0.5
            while time.monotonic() < deadline:
                conn.fill(0.1)
            log["legacy"] = conn.buffer.hex()
            return log
        log["handshake"] = handshake(conn)
        conn.wait_for(0x00, 5)
        if spec.get("silent"):
            conn.listen(60)
        if spec.get("status") is None:
            log["closed_by_server"] = True
            return log
        conn.send(frame(0x00, string(spec["status"])), {"kind": "status"})
        body = conn.wait_for(0x01, 5)
        if spec.get("pong", "ok") == "none":
            conn.listen(20)
        else:
            answer = body if spec.get("pong", "ok") == "ok" else bytes(8)
            conn.send(frame(0x01, answer), {"kind": "pong"})
            conn.listen(2)
    except (Closed, IndexError):
        log["closed_by_client"] = True
        if conn.buffer:
            log["left"] = conn.buffer.hex()
    finally:
        if "legacy" in log and spec.get("legacy"):
            text = spec["legacy"].encode("utf-16-be")
            sock.sendall(b"\xff" + struct.pack(">H", len(text) // 2) + text)
        sock.close()
    return log


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--scenarios", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--port", type=int, default=25599)
    parser.add_argument("--also", type=int, action="append", default=[], help="listen on this port too")
    parser.add_argument("--also-host", action="append", default=[], help="listen on this address too")
    parser.add_argument("--join", default="crates/mako-difftest/traces/1.21.11-sound/join.json")
    parser.add_argument("--zip", help="the pack that 'pack' events offer")
    parser.add_argument("--accounts", type=int, help="answer as Mojang's account services on this port")
    args = parser.parse_args()
    scenarios = json.load(open(args.scenarios))
    recorded = {}
    for entry in json.load(open(args.join))["traffic"][:40]:
        if entry["dir"] == "clientbound" and "wire" in entry:
            recorded.setdefault(entry["name"], []).append(bytes.fromhex(entry["wire"]))
    dimension_types = next(
        wire for wire in recorded["minecraft:registry_data"] if base.read_string(wire, 0)[0] == "minecraft:dimension_type"
    )
    names = ("minecraft:overworld", "minecraft:the_nether", "minecraft:the_end")
    tags = os.path.join(os.path.dirname(args.join), "..", "..", "fixtures", "update-tags-1211.hex")
    extra = {
        "dimensions": {name: base.registry_index(dimension_types, name) for name in names},
        "tags": bytes.fromhex(open(tags).read().strip()),
        "key": accounts.Key(),
    }
    service = None
    if args.accounts:
        # The game asks for its chat key as soon as it starts, so the first scene decides what it gets.
        service = extra["accounts"] = accounts.Accounts(args.accounts, {PLAYER[0]: PLAYER[1:]})
        service.refuse = scenarios[0].get("refuse", {})
    if args.zip:
        with open(args.zip, "rb") as pack:
            zip_bytes = pack.read()
        extra["url"] = f"http://127.0.0.1:{base.serve_http(zip_bytes, 0)}/pack.zip"
        extra["sha1"] = hashlib.sha1(zip_bytes).hexdigest()
    listeners = []
    addresses = [("127.0.0.1", port) for port in [args.port, *args.also]]
    for address in addresses + [(host, args.port) for host in args.also_host]:
        listener = socket.socket()
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(address)
        listener.listen(8)
        listeners.append(listener)
    print(f"net fixture: listening on {[args.port, *args.also]}", flush=True)
    results = []
    for scenario in scenarios:
        log = {"name": scenario["name"], "connections": []}
        first = accept(listeners, 900)
        if first is None:
            break
        if scenario.get("stage") == "list":
            while first:
                log["connections"].append(status(*first, scenario))
                first = accept(listeners, scenario.get("listen", 3))
        else:
            for spec in [scenario, *scenario.get("then", [])]:
                if first is None:
                    log["connections"].append({"missing": True})
                    break
                log["connections"].append(connection(*first, spec, recorded, extra))
                more = len(log["connections"]) <= len(scenario.get("then", []))
                first = accept(listeners, 15) if more else None
        results.append(log)
        ends = [c.get("final", c.get("closed_ms", "?")) for c in log["connections"]]
        print(f"scenario {scenario['name']}: {ends}", flush=True)
        written = {"version": "1.21.11", "scenarios": results}
        if service:
            # A key of this run only, so that a test can sign the same text again.
            keys = service.keys.get(PLAYER[0])
            written["accounts"] = {"first": service.requests, "uuid": PLAYER[2]}
            if keys:
                written["accounts"]["key"] = {"private": keys.private.hex(), "public": keys.public.hex()}
        json.dump(written, open(args.out, "w"), indent=1)


if __name__ == "__main__":
    sys.exit(main())
