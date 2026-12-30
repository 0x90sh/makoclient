#!/usr/bin/env python3
"""Joins a 1.21.11 world that is open to the network as many different guests, and writes down what each one gets:
with the right account, with none, under a name that is not theirs, twice, with a wrong answer to the Encryption
Request, while the session service refuses, talks nonsense or does not answer.

The host is the real client (tools/oracle-1211 with a scene of scenarios/1.21.11-lan-guests) or ours. It asks
tools/account-fixture.py, which runs inside this program, in place of Mojang's services: nobody signs in anywhere.

    python3 tools/lan-guest.py --port 25571 --accounts 25590 --out guests.json

Written from the Minecraft Wiki ("Java Edition protocol/Packets", "Java Edition protocol/Encryption", "Mojang API").
"""
import argparse
import hashlib
import importlib.util
import json
import os
import socket
import struct
import sys
import threading
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("account_fixture", os.path.join(HERE, "account-fixture.py"))
accounts = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(accounts)

PROTOCOL = 774
JOIN, ASK = "/session/minecraft/join", "/session/minecraft/hasJoined"
# The player tools/oracle-1211/build.gradle starts the game with. No such account.
HOST = ("fixture-token", "MakoOracle", "0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c37")
ALICE = {"name": "Alice", "id": "0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c01"}
BOB = {"name": "Bob", "id": "0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c02"}
CAROL = {"name": "Carol", "id": "0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c03"}
SELF = {"name": HOST[1], "id": HOST[2]}
TEXTURES = [{"name": "textures", "value": "eyJ0ZXh0dXJlcyI6e319", "signature": "c2lnbmF0dXJl"}]
NOWHERE = "0f1c5e0a4b7d4c0e8a3a5d2f6b9effff"

# "account": who the session service knows the guest as (null: nobody told it). "sent": another name or id in Login
# Start. "answer": what the service gives the host instead, as [status, body]; "hang": how many seconds it takes.
# "do": what the guest does with the Encryption Request. "stay": the guest is still there for the next probes.
PROBES = [
    {"probe": "right", "account": ALICE},
    {"probe": "right_network", "account": ALICE, "network": True},
    {"probe": "right_skin", "account": ALICE, "properties": TEXTURES},
    {"probe": "other_id_sent", "account": ALICE, "sent": {"id": NOWHERE}},
    {"probe": "no_account", "sent": BOB},
    {"probe": "no_account_network", "sent": BOB, "network": True},
    {"probe": "name_of_somebody_else", "account": ALICE, "sent": {"name": "Bob"}, "answer": [204, None]},
    {"probe": "service_names_another", "account": ALICE, "sent": {"name": "Bob"}, "answer": [200, ALICE]},
    {"probe": "other_case", "account": ALICE, "sent": {"name": "aLiCe"}, "answer": [200, ALICE]},
    {"probe": "service_down", "account": ALICE, "answer": [503, {"error": "ServiceUnavailable"}]},
    {"probe": "service_forbids", "account": ALICE, "answer": [403, {"error": "ForbiddenOperationException"}]},
    {"probe": "service_busy", "account": ALICE, "answer": [429, {"error": "TooManyRequestsException"}]},
    {"probe": "service_nonsense", "account": ALICE, "answer": [200, "not a player"]},
    {"probe": "service_empty", "account": ALICE, "answer": [200, {}]},
    {"probe": "service_no_id", "account": ALICE, "answer": [200, {"name": "Alice"}]},
    {"probe": "service_slow", "account": ALICE, "hang": 8},
    {"probe": "wrong_token", "account": ALICE, "do": "wrong_token"},
    {"probe": "garbage", "account": ALICE, "do": "garbage"},
    {"probe": "short_secret", "account": ALICE, "do": "short_secret"},
    {"probe": "no_encryption", "account": ALICE, "do": "acknowledge"},
    {"probe": "start_again", "account": ALICE, "do": "start_again"},
    {"probe": "name_empty", "sent": {"name": "", "id": NOWHERE}},
    {"probe": "name_with_space", "sent": {"name": "Bob B", "id": NOWHERE}},
    {"probe": "name_with_umlaut", "sent": {"name": "B\u00f6b", "id": NOWHERE}},
    {"probe": "name_with_dash", "account": {"name": "Bob-B", "id": BOB["id"]}},
    {"probe": "name_with_first_signs", "sent": {"name": "!\"#$%&'()*+,-./", "id": NOWHERE}},
    {"probe": "name_with_other_signs", "sent": {"name": ":;<=>?@[\\]^`{|}~", "id": NOWHERE}},
    {"probe": "name_with_delete", "sent": {"name": "Bob\x7f", "id": NOWHERE}},
    {"probe": "name_with_tab", "sent": {"name": "Bob\tB", "id": NOWHERE}},
    {"probe": "name_with_section_sign", "sent": {"name": "\u00a7aBob", "id": NOWHERE}},
    {"probe": "name_too_long", "sent": {"name": "Bob_with_17_chars", "id": NOWHERE}},
    {"probe": "host_account", "account": SELF},
    {"probe": "host_name", "sent": SELF},
    {"probe": "host_name_case", "sent": {"name": "makooracle", "id": HOST[2]}},
    {"probe": "stays", "account": ALICE, "stay": True},
    {"probe": "same_account_again", "account": ALICE, "stay": True},
    {"probe": "same_name_no_account", "sent": ALICE},
    {"probe": "another", "account": CAROL},
    {"probe": "stays_no_account", "sent": BOB, "stay": True},
    {"probe": "same_name_with_account", "account": BOB},
    {"probe": "no_account_again", "sent": BOB, "stay": True},
    {"probe": "fourth", "sent": {"name": "Guest_4", "id": NOWHERE}, "stay": True},
    {"probe": "fifth", "sent": {"name": "Guest_5", "id": NOWHERE}, "stay": True},
    {"probe": "sixth", "sent": {"name": "Guest_6", "id": NOWHERE}, "stay": True},
    {"probe": "seventh", "sent": {"name": "Guest_7", "id": NOWHERE}, "stay": True},
    {"probe": "eighth", "sent": {"name": "Guest_8", "id": NOWHERE}, "stay": True},
    {"probe": "world_is_full", "sent": {"name": "Guest_9", "id": NOWHERE}},
    {"probe": "world_is_full_account", "account": CAROL},
]
# These take long and need nobody else, so they run side by side.
SLOW = [
    {"probe": "service_hangs", "account": BOB, "hang": 90, "wait": 90},
    {"probe": "silent", "do": "nothing", "sent": BOB, "wait": 60},
    {"probe": "silent_before_name", "do": "handshake", "wait": 60},
    {"probe": "silent_after_success", "account": CAROL, "do": "no_acknowledge", "wait": 60},
]
# The last ones: nothing listens at the address of the services any more.
GONE = [
    {"probe": "service_gone", "account": ALICE},
    {"probe": "service_gone_network", "account": ALICE, "network": True},
    {"probe": "service_gone_no_account", "sent": BOB},
]
# The service is back, and says that the guest is the host. The real host is thrown out by this and its world ends,
# so a recording with it is red (run 52754128808): only with --end-the-world.
LAST = [{"probe": "host_account_other_name", "account": {"name": "Renamed", "id": HOST[2]}}]


class Closed(Exception):
    pass


def varint(value):
    out = b""
    value &= 0xFFFFFFFF
    while value > 0x7F:
        out += bytes([value & 0x7F | 0x80])
        value >>= 7
    return out + bytes([value])


def read_varint(data, i):
    value = 0
    for shift in range(0, 35, 7):
        byte = data[i]
        i += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            break
    return value, i


def string(text):
    data = text.encode()
    return varint(len(data)) + data


def read_string(data, i):
    length, i = read_varint(data, i)
    return data[i : i + length].decode("utf-8", "replace"), i + length


def read_bytes(data, i):
    length, i = read_varint(data, i)
    return data[i : i + length], i + length


def nbt(data, i, kind):
    """The value of a tag of `kind` at `i`, and where it ends."""
    sizes = {1: ">b", 2: ">h", 3: ">i", 4: ">q", 5: ">f", 6: ">d"}
    if kind in sizes:
        size = struct.calcsize(sizes[kind])
        return struct.unpack(sizes[kind], data[i : i + size])[0], i + size
    if kind == 8:
        length = struct.unpack(">H", data[i : i + 2])[0]
        return data[i + 2 : i + 2 + length].decode("utf-8", "replace"), i + 2 + length
    if kind == 9:
        inner, count = data[i], struct.unpack(">i", data[i + 1 : i + 5])[0]
        i, out = i + 5, []
        for _ in range(count):
            value, i = nbt(data, i, inner)
            out.append(value)
        return out, i
    if kind in (7, 11, 12):
        count, size = struct.unpack(">i", data[i : i + 4])[0], {7: 1, 11: 4, 12: 8}[kind]
        return data[i + 4 : i + 4 + count * size].hex(), i + 4 + count * size
    out = {}
    while data[i]:
        inner = data[i]
        name, i = nbt(data, i + 1, 8)
        out[name], i = nbt(data, i, inner)
    return out, i + 1


def properties(data, i):
    count, i = read_varint(data, i)
    out = []
    for _ in range(count):
        name, i = read_string(data, i)
        value, i = read_string(data, i)
        entry = {"name": name, "value": value}
        signed, i = data[i], i + 1
        if signed:
            entry["signature"], i = read_string(data, i)
        out.append(entry)
    return out, i


class Guest:
    def __init__(self, address, log):
        self.log = log
        self.started = time.monotonic()
        self.sock = socket.create_connection(address, timeout=5)
        self.buffer = b""
        self.reading = self.writing = None
        self.threshold = None
        self.state = "login"
        self.chunks = None

    def note(self, kind, **more):
        entry = {"ms": int((time.monotonic() - self.started) * 1000), "state": self.state, "kind": kind, **more}
        self.log["events"].append(entry)

    def send(self, packet_id, body=b""):
        data = varint(packet_id) + body
        if self.threshold is not None:
            data = varint(len(data)) + zlib.compress(data) if len(data) >= self.threshold else b"\x00" + data
        data = varint(len(data)) + data
        try:
            self.sock.sendall(self.writing.update(data) if self.writing else data)
        except OSError as error:
            raise Closed() from error

    def encrypt(self, secret):
        from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

        cipher = Cipher(algorithms.AES(secret), modes.CFB8(secret))
        self.reading, self.writing = cipher.decryptor(), cipher.encryptor()

    def take(self):
        """The next whole packet in the buffer, or None."""
        length = shift = i = 0
        while True:
            if i >= len(self.buffer):
                return None
            byte = self.buffer[i]
            i += 1
            length |= (byte & 0x7F) << shift
            shift += 7
            if not byte & 0x80:
                break
        if len(self.buffer) < i + length:
            return None
        data, self.buffer = self.buffer[i : i + length], self.buffer[i + length :]
        if self.threshold is not None:
            size, i = read_varint(data, 0)
            data = zlib.decompress(data[i:]) if size else data[i:]
        packet_id, i = read_varint(data, 0)
        return packet_id, data[i:]

    def read(self, seconds):
        """One packet, or None after `seconds`."""
        deadline = time.monotonic() + seconds
        while True:
            found = self.take()
            if found:
                return found
            left = deadline - time.monotonic()
            if left <= 0:
                return None
            self.sock.settimeout(left)
            try:
                data = self.sock.recv(65536)
            except socket.timeout:
                return None
            except OSError as error:
                raise Closed() from error
            if not data:
                raise Closed()
            self.buffer += self.reading.update(data) if self.reading else data


def answer_request(guest, probe, account, service, body):
    """What the guest does with the Encryption Request. True: it goes on."""
    from cryptography.hazmat.primitives.asymmetric import padding
    from cryptography.hazmat.primitives.serialization import load_der_public_key

    server_id, i = read_string(body, 0)
    der, i = read_bytes(body, i)
    token, i = read_bytes(body, i)
    key = load_der_public_key(der)
    guest.note(
        "encryption_request", server_id=server_id, key_bits=key.key_size, key=hashlib.sha1(der).hexdigest(),
        exponent=key.public_numbers().e, token=len(token), token_value=token.hex(), rest=body[i:].hex(),
    )
    do = probe.get("do")
    if do == "nothing":
        return False
    secret = os.urandom(8 if do == "short_secret" else 16)
    server_hash = accounts.server_hash(server_id, secret, der)
    guest.log["hash"] = server_hash
    if account:
        with service.lock:
            service.joined[server_hash] = account["id"]
            service.profiles[server_hash] = {**account, "properties": probe.get("properties", [])}
    if do == "acknowledge":
        guest.send(0x03)
        return False
    if do == "start_again":
        guest.send(0x00, string(account["name"]) + bytes.fromhex(account["id"]))
        return False
    if do == "wrong_token":
        token = bytes([token[0] ^ 1]) + token[1:]
    parts = [key.encrypt(part, padding.PKCS1v15()) for part in (secret, token)]
    if do == "garbage":
        parts[0] = os.urandom(len(parts[0]))
    guest.send(0x01, b"".join(varint(len(part)) + part for part in parts))
    if do and do != "no_acknowledge":
        # The host cannot know the secret, so what it still says is not encrypted.
        return False
    guest.encrypt(secret)
    return True


def in_login(guest, probe, account, service, packet_id, body):
    if packet_id == 0x00:
        guest.note("disconnect", reason=json.loads(read_string(body, 0)[0]))
    elif packet_id == 0x01:
        answer_request(guest, probe, account, service, body)
    elif packet_id == 0x02:
        name, i = read_string(body, 16)
        found, i = properties(body, i)
        guest.note("success", id=body[:16].hex(), name=name, properties=found, rest=body[i:].hex())
        if probe.get("do") != "no_acknowledge":
            guest.send(0x03)
            guest.state = "configuration"
            guest.send(0x02, string("minecraft:brand") + string("vanilla"))
            guest.send(0x00, string("en_us") + bytes([2, 0, 1, 0x7F, 1, 0, 1, 0]))
    elif packet_id == 0x03:
        guest.threshold = read_varint(body, 0)[0]
        guest.note("compression", threshold=guest.threshold)
    else:
        guest.note("packet", id=packet_id, body=body[:200].hex())


def in_configuration(guest, packet_id, body):
    if packet_id == 0x02:
        guest.note("disconnect", reason=nbt(body, 1, body[0])[0])
    elif packet_id == 0x03:
        guest.send(0x03)
        guest.state = "play"
    elif packet_id == 0x04:
        guest.send(0x04, body)
    elif packet_id == 0x05:
        guest.send(0x05, body)
    elif packet_id == 0x0E:
        # English, 12 chunks, chat on, colours, the whole skin, right hand, no filter, listed, all particles.
        guest.send(0x00, string("en_us") + bytes([12, 0, 1, 0x7F, 1, 0, 1, 0]))
        guest.send(0x07, body)


def player_info(guest, body):
    """Player Info Update, as far as its first entry has a name (the entries after it are not read)."""
    actions, (count, i) = body[0], read_varint(body, 1)
    if not actions & 1 or not count:
        return
    name, end = read_string(body, i + 16)
    found, end = properties(body, end)
    guest.note("player_info", actions=actions, count=count, id=body[i : i + 16].hex(), name=name, properties=found)


def in_play(guest, packet_id, body):
    if packet_id == 0x2C and guest.chunks:
        guest.chunks.write(body.hex() + "\n")
        guest.chunks.flush()
    if packet_id == 0x20:
        guest.note("disconnect", reason=nbt(body, 1, body[0])[0])
    elif packet_id == 0x2B:
        guest.send(0x1B, body)
    elif packet_id == 0x3B:
        guest.send(0x2C, body)
    elif packet_id == 0x46:
        guest.send(0x00, varint(read_varint(body, 0)[0]))
    elif packet_id == 0x0B:
        guest.send(0x0A, struct.pack(">f", 20.0))
    elif packet_id == 0x30:
        guest.note("joined", enforces_secure_chat=body[-1])
    elif packet_id == 0x44:
        player_info(guest, body)
    elif packet_id == 0x77:
        guest.note("system_chat", text=nbt(body, 1, body[0])[0])


def play(guest, probe, account, sent, service, address, until):
    """Everything from the handshake to the end of the time, or of the connection."""
    guest.send(0x00, varint(PROTOCOL) + string(address[0]) + struct.pack(">H", address[1]) + varint(2))
    if probe.get("do") != "handshake":
        guest.send(0x00, string(sent["name"]) + bytes.fromhex(sent["id"]))
    in_world = None
    while time.monotonic() < until():
        found = guest.read(0.25)
        if in_world and time.monotonic() - in_world > 2.5 and not probe.get("stay"):
            return
        if not found:
            continue
        packet_id, body = found
        if guest.state == "login":
            in_login(guest, probe, account, service, packet_id, body)
        elif guest.state == "configuration":
            in_configuration(guest, packet_id, body)
        else:
            in_world = in_world or time.monotonic()
            in_play(guest, packet_id, body)


def run(probe, address, service, log, until):
    account = probe.get("account")
    sent = {**(account or {}), **probe.get("sent", {})}
    guest = None
    try:
        guest = Guest(address, log)
        guest.chunks = probe.get("chunks")
        play(guest, probe, account, sent, service, address, until)
        guest.note("left")
    except Closed:
        guest.note("closed")
    except OSError as error:
        log["events"].append({"kind": "no_connection", "error": type(error).__name__})
    except Exception as error:
        log["events"].append({"kind": "guest_failed", "error": repr(error)})
    finally:
        if guest:
            guest.sock.close()


class Service(accounts.Accounts):
    """The account services, with an answer to "has this player joined" that the running probe chooses."""

    def __init__(self, port, players):
        self.lock = threading.Lock()
        self.profiles = {}
        self.next = {}
        self.by_name = {}
        super().__init__(port, players)

    def answer(self, method, path, query, token, body):
        if path != ASK:
            return super().answer(method, path, query, token, body)
        probe = self.by_name.get(query.get("username", [""])[0], self.next)
        time.sleep(probe.get("hang", 0))
        if "answer" in probe:
            return probe["answer"]
        with self.lock:
            known = self.profiles.get(query.get("serverId", [""])[0])
        if known is None:
            return 204, None
        return 200, {"id": known["id"], "name": known["name"], "properties": known["properties"]}


def status(address):
    guest = Guest(address, {"events": []})
    guest.send(0x00, varint(PROTOCOL) + string(address[0]) + struct.pack(">H", address[1]) + varint(1))
    guest.send(0x00)
    found = guest.read(5)
    guest.sock.close()
    answer = json.loads(read_string(found[1], 0)[0]) if found else {}
    if "favicon" in answer:
        answer["favicon"] = len(answer["favicon"])
    return answer


def network_address():
    """This machine's address in its network. Nothing is sent."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
        probe.connect(("192.0.2.1", 9))
        return probe.getsockname()[0]


def wait_for_host(port, seconds):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            socket.create_connection(("127.0.0.1", port), timeout=1).close()
            return True
        except OSError:
            time.sleep(0.5)
    return False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=25571)
    parser.add_argument("--accounts", type=int, default=25590)
    parser.add_argument("--out", required=True)
    parser.add_argument("--wait", type=int, default=1500, help="how long to wait for the host, in seconds")
    parser.add_argument("--end-the-world", action="store_true", help="in the end, join with the account of the host")
    parser.add_argument("--chunks", help="only one guest, that writes the chunks it gets into this file")
    args = parser.parse_args()
    heard = []
    service = Service(args.accounts, {HOST[0]: HOST[1:]})
    service.heard = lambda request: heard.append({**request, "at": time.monotonic()})
    print(f"lan guests: services on {service.port}, waiting for the host", flush=True)
    if not wait_for_host(args.port, args.wait):
        sys.exit("lan guests: no host")
    time.sleep(2)
    addresses = {False: ("127.0.0.1", args.port), True: (network_address(), args.port)}
    result = {"version": "1.21.11", "host": {"name": HOST[1], "id": HOST[2]}, "probes": []}
    began = time.monotonic()

    def write():
        first = [{k: v for k, v in request.items() if k != "at"} for request in heard if request["path"] != ASK]
        for log in result["probes"]:
            log["asked"] = [
                {"query": request["query"], "status": request["status"], "ms": int((request["at"] - log["began"]) * 1000)}
                for request in heard
                if request["path"] == ASK and f"serverId={log.get('hash')}" in request["query"].split("&")
            ]
            log["address"] = "network" if log["probe"].get("network") else "loopback"
        others = [r["query"] for r in heard if r["path"] == ASK]
        text = json.dumps({**result, "requests": first, "all_asked": others}, indent=1)
        with open(args.out, "w") as out:
            out.write(text.replace(addresses[True][0], "NETWORK"))

    def start(probe, until):
        log = {"probe": probe, "began": time.monotonic(), "events": []}
        result["probes"].append(log)
        address = addresses[bool(probe.get("network"))]
        thread = threading.Thread(target=run, args=(probe, address, service, log, until), daemon=True)
        thread.start()
        return thread, log

    result["status"] = status(addresses[False])
    # The id of a host without an account is made from its name.
    host_id = result["status"]["players"]["sample"][0]["id"].replace("-", "")
    result["host"]["id"] = SELF["id"] = LAST[0]["account"]["id"] = host_id
    if args.chunks:
        with open(args.chunks, "w") as chunks:
            probe = {"probe": "chunks", "account": ALICE, "stay": True, "chunks": chunks}
            service.next = {}
            end = time.monotonic() + 25
            thread, log = start(probe, lambda: end)
            thread.join()
        del probe["chunks"]
        write()
        return
    slow = []
    for probe in SLOW:
        name = probe.get("account", {}).get("name")
        if "hang" in probe:
            service.by_name[name] = probe
        end = time.monotonic() + probe["wait"]
        slow.append(start(probe, lambda end=end: end))
        time.sleep(1)
    slow[0][0].join()
    service.by_name.clear()
    for thread, _ in slow:
        thread.join()
    leave, staying = [0.0], []
    for probe in PROBES:
        service.next = probe
        if probe.get("stay"):
            thread, log = start(probe, lambda: leave[0] or float("inf"))
            staying.append(thread)
            time.sleep(3)
        else:
            end = time.monotonic() + 25
            thread, log = start(probe, lambda end=end: end)
            thread.join()
        time.sleep(0.5)
        print(f"{probe['probe']}: {[event['kind'] for event in log['events']]}", flush=True)
        write()
    leave[0] = 1.0
    for thread in staying:
        thread.join()
    service.next = {}
    service.server.shutdown()
    service.server.server_close()
    for probe in GONE + (LAST if args.end_the_world else []):
        if probe in LAST:
            players, heard_by = service.players, service.heard
            service = Service(args.accounts, players)
            service.heard = heard_by
        end = time.monotonic() + 60
        thread, log = start(probe, lambda end=end: end)
        thread.join()
        print(f"{probe['probe']}: {[event['kind'] for event in log['events']]}", flush=True)
    write()
    result["seconds"] = int(time.monotonic() - began)
    write()
    print(f"lan guests: done after {result['seconds']} s", flush=True)


if __name__ == "__main__":
    main()
