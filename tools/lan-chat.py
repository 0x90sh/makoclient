#!/usr/bin/env python3
"""Talks in a 1.21.11 world that is open to the network: several guests, with chat keys and without, say every kind of
line, and everybody writes down what they get.

The host is the real client (tools/oracle-1211 with the scene in scenarios/1.21.11-lan-guests-chat) or ours. The host
says "your turn" and "edges" when the guests begin with a part. The account services are tools/account-fixture.py,
inside this program: nobody signs in anywhere, and the guests exist only here.

    python3 tools/lan-chat.py --port 25571 --accounts 25590 --out chat.json

Written from the Minecraft Wiki ("Java Edition protocol/Packets", "Java Edition protocol/Chat").
"""
import argparse
import hashlib
import importlib.util
import json
import os
import struct
import sys
import threading
import time
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("lan_guest", os.path.join(HERE, "lan-guest.py"))
lan = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(lan)

SEEN = 20
# What is written down: Player Chat, Disguised Chat, System Chat, Delete Chat, Player Info, Disconnect, Server Data.
WANTED = {0x3F: "player_chat", 0x21: "disguised_chat", 0x77: "system_chat", 0x1F: "delete_chat", 0x44: "player_info",
          0x20: "disconnect", 0x54: "server_data"}


def account(name):
    return {"name": name, "id": hashlib.md5(name.encode()).hexdigest()}


def without(name):
    return {"name": name, "id": lan.NOWHERE}


def checksum(signatures):
    """As the client's own (`compute_last_seen_checksum` in mako-protocol): 0 stands for "not checked"."""
    total = 1
    for signature in signatures:
        one = 1
        for byte in signature:
            one = (31 * one + (byte - 256 if byte > 127 else byte)) & 0xFFFFFFFF
        total = (31 * total + one) & 0xFFFFFFFF
    return total & 0xFF or 1


class Talker:
    def __init__(self, room, name, has_account=False, keys=False, mode=0, key=None, listen=True):
        self.room, self.name, self.keys, self.mode, self.key = room, name, keys, mode, key or {}
        self.account = account(name) if has_account else None
        self.sent = self.account or without(name)
        self.log = {"name": name, "account": has_account, "keys": keys, "chat_mode": mode, "events": []}
        if listen:
            room.result["guests"].append(self.log)
        self.lock = threading.Lock()
        self.heard = []
        self.tracked, self.offset, self.index = [None] * SEEN, 0, 0
        self.session = self.token = None
        self.ready, self.gone = threading.Event(), threading.Event()
        self.stop = False
        threading.Thread(target=self.live, daemon=True).start()
        self.ready.wait(20)
        time.sleep(0.4)

    def write(self, kind, **more):
        self.log["events"].append({"ms": self.room.now(), "kind": kind, **more})

    def live(self):
        guest = None
        try:
            guest = self.guest = lan.Guest(self.room.address, {"events": []})
            send, lock = guest.send, self.lock

            def locked(*args):
                with lock:
                    send(*args)

            guest.send = locked
            port = self.room.address[1]
            guest.send(0x00, lan.varint(lan.PROTOCOL) + lan.string("127.0.0.1") + struct.pack(">H", port) + lan.varint(2))
            guest.send(0x00, lan.string(self.sent["name"]) + bytes.fromhex(self.sent["id"]))
            while not self.stop:
                found = guest.read(0.1)
                if found:
                    self.packet(guest, *found)
        except lan.Closed:
            self.write("closed")
        except Exception as error:
            self.write("guest_failed", error=repr(error))
        finally:
            self.gone.set()
            self.ready.set()
            if guest:
                guest.sock.close()

    def packet(self, guest, packet_id, body):
        if guest.state == "login":
            lan.in_login(guest, {}, self.account, self.room.service, packet_id, body)
        elif guest.state == "configuration":
            lan.in_configuration(guest, packet_id, body)
            if packet_id == 0x02:
                self.write("disconnect", body=body.hex())
        else:
            lan.in_play(guest, packet_id, body)
            if packet_id == 0x30:
                self.write("joined")
                if self.mode:
                    guest.send(0x0D, self.information())
                if self.keys:
                    self.start_session(**self.key)
                self.ready.set()
            if packet_id in WANTED:
                self.write(WANTED[packet_id], body=body.hex())
                self.heard.append(body)
            if packet_id == 0x3F:
                self.see(body)

    def information(self):
        return lan.string("en_us") + bytes([12, self.mode, 1, 0x7F, 1, 0, 1, 0])

    def see(self, body):
        """Keeps the signature of a signed line, for the next line of its own."""
        _, i = lan.read_varint(body, 0)
        _, i = lan.read_varint(body, i + 16)
        if not body[i]:
            return
        # A whisper to oneself comes twice and counts once.
        if body[i + 1 : i + 257] != self.tracked[-1]:
            self.tracked = self.tracked[1:] + [body[i + 1 : i + 257]]
            self.offset += 1

    def start_session(self, expires=48 * 3600, forged=False, own=True):
        """Player Session: the key pair for this player's lines, signed by the fixture's own service."""
        accounts = lan.accounts
        self.token = accounts.Key()
        self.session = uuid.uuid4()
        until = (int(time.time()) + expires) * 1000
        who = self.sent["id"] if own else lan.BOB["id"]
        proof = uuid.UUID(who).bytes + struct.pack(">q", until) + self.token.public
        signed = (accounts.Key() if forged else self.room.service.key).sign("sha1", proof)
        self.index = 0
        body = self.session.bytes + struct.pack(">q", until)
        body += lan.varint(len(self.token.public)) + self.token.public + lan.varint(len(signed)) + signed
        self.guest.send(0x09, body)
        self.write("sent_session", expires=expires, forged=forged, own=own)

    def sign(self, text, stamp, salt, seen):
        who = self.guest_id()
        data = struct.pack(">i", 1) + who + self.session.bytes + struct.pack(">iqq", self.index, salt, stamp // 1000)
        raw = text.encode()
        data += struct.pack(">i", len(raw)) + raw + struct.pack(">i", len(seen)) + b"".join(seen)
        self.index += 1
        return self.token.sign("sha256", data)

    def guest_id(self):
        return bytes.fromhex(self.sent["id"])

    def update(self, offset=None, acknowledged=None, check=None):
        seen = [one for one in self.tracked if one]
        bits = sum(1 << i for i, one in enumerate(self.tracked) if one) if acknowledged is None else acknowledged
        body = lan.varint(self.offset if offset is None else offset) + bits.to_bytes(3, "little")
        body += bytes([checksum(seen) if check is None else check])
        self.offset = 0
        return body, seen

    def say(self, text, signed=None, later=0, seen=None, spoil=False, raw=None):
        """Chat Message. `later` moves its time by milliseconds."""
        stamp, salt = int(time.time() * 1000) + later, 0
        signed = self.keys if signed is None else signed
        update, known = self.update(**(seen or {}))
        signature = b"\x00"
        if signed:
            salt = int.from_bytes(os.urandom(8), "big", signed=True)
            made = self.sign(text, stamp, salt, known) if self.session else os.urandom(256)
            signature = b"\x01" + (bytes([made[0] ^ 1]) + made[1:] if spoil else made)
        body = (raw or lan.string(text)) + struct.pack(">qq", stamp, salt) + signature + update
        self.write("say", text=text[:40], length=len(text), signed=bool(signed), later=later)
        self.send(0x08, body)

    def command(self, text, signed=()):
        """Chat Command, or Signed Chat Command when `signed` names an argument."""
        self.write("command", text=text[:60], length=len(text), signed=[name for name, _ in signed])
        if not signed:
            return self.send(0x06, lan.string(text))
        stamp, salt = int(time.time() * 1000), 0
        update, known = self.update()
        parts = b""
        count = 0
        if self.session:
            salt = int.from_bytes(os.urandom(8), "big", signed=True)
            for name, value in signed:
                parts += lan.string(name) + self.sign(value, stamp, salt, known)
                count += 1
        self.send(0x07, lan.string(text) + struct.pack(">qq", stamp, salt) + lan.varint(count) + parts + update)

    def send(self, packet_id, body):
        try:
            self.guest.send(packet_id, body)
        except lan.Closed:
            self.write("could_not_send")

    def leave(self):
        self.stop = True
        self.gone.wait(5)
        self.write("left")


class Room:
    def __init__(self, port, accounts_port):
        self.address = ("127.0.0.1", port)
        self.service = lan.Service(accounts_port, {lan.HOST[0]: lan.HOST[1:]})
        self.result = {"version": "1.21.11", "guests": []}
        self.began = time.monotonic()

    def now(self):
        return int((time.monotonic() - self.began) * 1000)

    def wait_for(self, guest, words, seconds):
        """Until `guest` read these words from anybody."""
        end = time.monotonic() + seconds
        while time.monotonic() < end and not guest.gone.is_set():
            if any(words.encode() in body for body in guest.heard):
                return True
            time.sleep(0.05)
        print(f"lan chat: nobody said {words!r}", flush=True)
        return False


def talk(room, everybody):
    """Every guest says the same things, one after the other."""
    for guest in everybody:
        guest.say(f"hello from {guest.name}")
        time.sleep(0.4)
    for guest in everybody:
        for plain in ("me waves", "say plain", "msg MakoOracle plain"):
            guest.command(plain)
            time.sleep(0.3)
        guest.command("me waves signed", [("action", "waves signed")])
        time.sleep(0.3)
        guest.command("say to all", [("message", "to all")])
        time.sleep(0.3)
        guest.command("msg Alice psst Alice", [("message", "psst Alice")])
        time.sleep(0.3)
        guest.command("tell MakoOracle psst host", [("message", "psst host")])
        time.sleep(0.3)
        guest.command("w Nobody psst", [("message", "psst")])
        time.sleep(0.3)
        guest.command("teammsg psst team", [("message", "psst team")])
        time.sleep(0.3)
        guest.command("msg @a psst all", [("message", "psst all")])
        time.sleep(0.3)
        guest.command("list")
        time.sleep(0.3)
    alice, bob = everybody[0], everybody[1]
    alice.say("a second line of Alice")
    time.sleep(0.3)
    bob.say("a second line of Bob")
    time.sleep(0.3)
    alice.say("a third line of Alice")
    time.sleep(0.5)


EMOJI = "\U0001F600"
# One new guest for each: what it does, then it says "still here".
EDGES = [
    ("section_sign", {}, lambda g: g.say("\u00a7cred")),
    ("newline", {}, lambda g: g.say("a\nb")),
    ("delete", {}, lambda g: g.say("a\x7fb")),
    ("nul", {}, lambda g: g.say("a\x00b")),
    ("tab", {}, lambda g: g.say("a\tb")),
    ("umlaut", {}, lambda g: g.say("\u00e4\u00df \u4f60\u597d \u202eabc \u200b")),
    ("signs_256", {}, lambda g: g.say("a" * 256)),
    ("signs_257", {}, lambda g: g.say("a" * 257)),
    ("emoji_128", {}, lambda g: g.say(EMOJI * 128)),
    ("emoji_129", {}, lambda g: g.say(EMOJI * 129)),
    ("empty", {}, lambda g: g.say("")),
    ("only_spaces", {}, lambda g: g.say("   ")),
    ("spaces", {}, lambda g: g.say("  a  b  ")),
    ("slash", {}, lambda g: g.say("/list")),
    ("not_utf8", {}, lambda g: g.say("?", raw=lan.varint(3) + b"a\xff\xfe")),
    ("ten_minutes_old", {}, lambda g: g.say("old", later=-600_000)),
    ("ten_minutes_early", {}, lambda g: g.say("early", later=600_000)),
    ("back_in_time", {}, lambda g: (g.say("one"), time.sleep(0.2), g.say("two", later=-5000))),
    ("seen_too_many", {}, lambda g: g.say("one", seen={"offset": 1})),
    ("seen_negative", {}, lambda g: g.say("one", seen={"offset": -1})),
    ("seen_unknown", {}, lambda g: g.say("one", seen={"acknowledged": 1 << 19})),
    ("wrong_checksum", {}, lambda g: g.say("one", seen={"check": 77})),
    ("no_checksum", {}, lambda g: g.say("one", seen={"check": 0})),
    ("signed_without_session", {}, lambda g: g.say("one", signed=True)),
    ("commands_only", {"mode": 1}, lambda g: (g.say("one"), g.command("me tries"))),
    ("chat_hidden", {"mode": 2}, lambda g: (g.say("one"), g.command("me tries"))),
    ("long_command", {}, lambda g: g.command("me " + "a" * 253)),
    ("longer_command", {}, lambda g: g.command("me " + "a" * 254)),
    ("section_sign_command", {}, lambda g: g.command("me \u00a7cred")),
    ("signed", {"keys": True}, lambda g: (g.say("one"), time.sleep(0.2), g.say("two"))),
    ("wrong_signature", {"keys": True}, lambda g: g.say("one", spoil=True)),
    ("wrong_index", {"keys": True}, lambda g: (setattr(g, "index", 3), g.say("one"))),
    ("signed_back_in_time", {"keys": True}, lambda g: (g.say("one"), time.sleep(0.2), g.say("two", later=-5000))),
    ("signed_old", {"keys": True}, lambda g: g.say("one", later=-600_000)),
    ("unsigned_with_session", {"keys": True}, lambda g: g.say("one", signed=False)),
    ("command_without_signature", {"keys": True}, lambda g: g.command("msg Bob one")),
    ("signed_section_sign", {"keys": True}, lambda g: g.say("\u00a7cred")),
    ("signed_spaces", {"keys": True}, lambda g: g.say("  a  b  ")),
    ("expired_key", {"keys": True, "key": {"expires": -60}}, lambda g: g.say("one")),
    ("forged_key", {"keys": True, "key": {"forged": True}}, lambda g: g.say("one")),
    ("key_of_another", {"keys": True, "key": {"own": False}}, lambda g: g.say("one")),
    ("new_session", {"keys": True}, lambda g: (g.say("one"), time.sleep(0.2), g.start_session(), g.say("two"))),
    ("key_that_ends", {"keys": True, "key": {"expires": 3}}, lambda g: (g.say("one"), time.sleep(4), g.say("two"))),
]


def many(guest, count, pause, act):
    for number in range(count):
        if guest.gone.is_set():
            break
        act(guest, number)
        time.sleep(pause)


HASTE = [
    ("lines_at_once", {}, 30, 0.0, lambda g, n: g.say(f"line {n}")),
    ("lines_ten_a_second", {}, 40, 0.1, lambda g, n: g.say(f"line {n}")),
    ("lines_two_a_second", {}, 40, 0.5, lambda g, n: g.say(f"line {n}")),
    ("lines_one_a_second", {}, 25, 1.05, lambda g, n: g.say(f"line {n}")),
    ("commands_at_once", {}, 30, 0.0, lambda g, n: g.command(f"me does {n}")),
    ("lists_at_once", {}, 30, 0.0, lambda g, n: g.command("list")),
    ("lines_and_commands", {}, 30, 0.0, lambda g, n: g.command(f"me {n}") if n % 2 else g.say(f"line {n}")),
]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=25571)
    parser.add_argument("--accounts", type=int, default=25590)
    parser.add_argument("--out", required=True)
    parser.add_argument("--wait", type=int, default=1500, help="how long to wait for the host, in seconds")
    args = parser.parse_args()
    room = Room(args.port, args.accounts)
    print("lan chat: waiting for the host", flush=True)
    if not lan.wait_for_host(args.port, args.wait):
        sys.exit("lan chat: no host")
    time.sleep(1)
    room.began = time.monotonic()

    def write():
        with open(args.out, "w") as out:
            json.dump(room.result, out, indent=1)

    alice = Talker(room, "Alice", has_account=True, keys=True)
    bob = Talker(room, "Bob", has_account=True)
    carol = Talker(room, "Carol")
    print(f"lan chat: three guests are in after {room.now()} ms", flush=True)
    if room.wait_for(alice, "your turn", 120):
        talk(room, [alice, bob, carol])
    write()
    carol.say("a line before the end")
    # The host kills Carol and makes Bob a spectator.
    if room.wait_for(alice, "edges", 120):
        carol.say("a line of the dead")
        bob.say("a line of who looks on")
        time.sleep(0.5)
        carol.leave()
        for number, (name, how, act) in enumerate(EDGES):
            guest = Talker(room, f"Edge{number:02}", has_account=how.get("keys", False), **how)
            guest.log["probe"] = name
            try:
                act(guest)
            except Exception as error:
                guest.write("probe_failed", error=repr(error))
            time.sleep(0.5)
            if not guest.gone.is_set():
                guest.say("still here")
                time.sleep(0.4)
            guest.leave()
            write()
        for number, (name, how, count, pause, act) in enumerate(HASTE):
            guest = Talker(room, f"Haste{number:02}", **how)
            guest.log["probe"] = name
            many(guest, count, pause, act)
            time.sleep(1)
            guest.leave()
            write()
    dora = Talker(room, "Dora", has_account=True, keys=True)
    dora.say("I came late")
    print(f"lan chat: the guests are done after {room.now()} ms", flush=True)
    room.wait_for(alice, "goodbye", 200)
    for guest in (dora, bob, alice):
        guest.leave()
    write()
    print(f"lan chat: done after {room.now()} ms", flush=True)


if __name__ == "__main__":
    main()
