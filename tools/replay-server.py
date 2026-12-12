#!/usr/bin/env python3
"""Offline 1.8.9 server that replays a packet recording (.makorec) made by Mako Client.

It binds 127.0.0.1 only, accepts one client at a time, answers the offline login
and then sends the recorded Play packets with their original timing.

    python3 tools/replay-server.py FILE [--port 25599] [--fast]

--fast sends every packet at once, without the original waits.
Then run: cargo run -p mako-client -- --connect 127.0.0.1:<port>

Not replayed: Keep Alive, Set Compression, Resource Pack Send and Disconnect.
Packets the client sent (MAKOREC2 records with direction 1) are read and skipped.
Both MAKOREC1 and MAKOREC2 files are read.
The server sends its own Keep Alive every 5 seconds after the recording ends.
"""
import hashlib
import json
import socket
import struct
import sys
import threading
import time
import uuid
import zlib

HOST = "127.0.0.1"
MAGIC_V1 = b"MAKOREC1"
MAGIC_V2 = b"MAKOREC2"
SERVER = 0
CLIENT = 1
PROTOCOL = 47
MAX_PACKET = 8 * 1024 * 1024
MAX_TOTAL = 1 << 30
SKIPPED = {0x00, 0x40, 0x46, 0x48}
JOIN_GAME = 0x01


def varint(value):
    value &= 0xFFFFFFFF
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def frame(packet_id, body=b""):
    inner = varint(packet_id) + body
    return varint(len(inner)) + inner


def string(text):
    raw = text.encode("utf-8")
    return varint(len(raw)) + raw


def parse_varint(data, pos):
    value = shift = 0
    while True:
        if pos >= len(data) or shift > 35:
            raise ValueError("bad varint")
        byte = data[pos]
        pos += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value, pos
        shift += 7


def recv_exact(sock, count):
    data = bytearray()
    while len(data) < count:
        chunk = sock.recv(count - len(data))
        if not chunk:
            raise ConnectionError("closed")
        data += chunk
    return bytes(data)


def read_frame(sock):
    value = shift = 0
    while True:
        byte = recv_exact(sock, 1)[0]
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            break
        shift += 7
        if shift > 28:
            raise ValueError("bad frame length")
    if value > 65536:
        raise ValueError("login frame too large")
    return recv_exact(sock, value)


def load_recording(path):
    with open(path, "rb") as handle:
        raw = handle.read()
    if raw[:8] == MAGIC_V1:
        header = 8
    elif raw[:8] == MAGIC_V2:
        header = 9
    else:
        raise SystemExit(f"{path} is not a Mako packet recording")
    inflater = zlib.decompressobj()
    data = bytearray()
    pending = raw[8:]
    try:
        while len(data) <= MAX_TOTAL and not inflater.eof:
            chunk = inflater.decompress(pending, 1 << 20)
            pending = inflater.unconsumed_tail
            data += chunk
            if not chunk and not pending:
                break
    except zlib.error:
        pass
    if len(data) < 4:
        raise SystemExit("recording has no header")
    protocol = struct.unpack_from("<i", data, 0)[0]
    if protocol != PROTOCOL:
        raise SystemExit(f"recording is for protocol {protocol}, this tool replays {PROTOCOL}")
    records = []
    pos = 4
    while pos + header <= len(data):
        if header == 9:
            time_ms, direction, length = struct.unpack_from("<IBI", data, pos)
        else:
            time_ms, length = struct.unpack_from("<II", data, pos)
            direction = SERVER
        pos += header
        if direction not in (SERVER, CLIENT):
            raise SystemExit(f"recording has an unknown direction {direction} at offset {pos}")
        if length == 0 or length > MAX_PACKET:
            raise SystemExit(f"recording has a packet of {length} bytes at offset {pos}")
        if pos + length > len(data):
            break
        records.append((time_ms, direction, bytes(data[pos : pos + length])))
        pos += length
    return records


def own_entity_id(records):
    for _, _, payload in records:
        packet_id, pos = parse_varint(payload, 0)
        if packet_id == JOIN_GAME and len(payload) >= pos + 4:
            return struct.unpack_from(">i", payload, pos)[0]
    return None


def offline_uuid(name):
    digest = bytearray(hashlib.md5(("OfflinePlayer:" + name).encode("utf-8")).digest())
    digest[6] = (digest[6] & 0x0F) | 0x30
    digest[8] = (digest[8] & 0x3F) | 0x80
    return str(uuid.UUID(bytes=bytes(digest)))


def drain(sock):
    try:
        while sock.recv(4096):
            pass
    except OSError:
        pass


def status(sock):
    reply = {
        "version": {"name": "1.8.9", "protocol": PROTOCOL},
        "players": {"max": 20, "online": 0},
        "description": {"text": "Mako packet replay"},
    }
    while True:
        packet = read_frame(sock)
        packet_id, pos = parse_varint(packet, 0)
        if packet_id == 0:
            sock.sendall(frame(0, string(json.dumps(reply))))
        elif packet_id == 1:
            sock.sendall(frame(1, packet[pos : pos + 8]))
            return


def play(sock, records, fast):
    threading.Thread(target=drain, args=(sock,), daemon=True).start()
    start = time.monotonic()
    sent = 0
    for time_ms, _, payload in records:
        packet_id, _ = parse_varint(payload, 0)
        if packet_id in SKIPPED:
            continue
        if not fast:
            wait = start + time_ms / 1000.0 - time.monotonic()
            if wait > 0:
                time.sleep(wait)
        sock.sendall(varint(len(payload)) + payload)
        sent += 1
    print(f"replay finished, {sent} packets sent", flush=True)
    tick = 0
    while True:
        sock.sendall(frame(0x00, varint(tick)))
        tick += 1
        time.sleep(5.0)


def serve(sock, records, fast):
    handshake = read_frame(sock)
    _, pos = parse_varint(handshake, 0)
    _, pos = parse_varint(handshake, pos)
    length, pos = parse_varint(handshake, pos)
    pos += length + 2
    state, _ = parse_varint(handshake, pos)
    if state == 1:
        status(sock)
        return
    if state != 2:
        return
    login = read_frame(sock)
    _, pos = parse_varint(login, 0)
    length, pos = parse_varint(login, pos)
    name = login[pos : pos + length].decode("utf-8", "replace")[:16]
    sock.sendall(frame(0x02, string(offline_uuid(name)) + string(name)))
    print(f"{name} joined, replaying", flush=True)
    play(sock, records, fast)


def main():
    args = sys.argv[1:]
    fast = "--fast" in args
    port = 25599
    if "--port" in args:
        port = int(args[args.index("--port") + 1])
    files = [a for i, a in enumerate(args) if not a.startswith("--") and (i == 0 or args[i - 1] != "--port")]
    if len(files) != 1:
        raise SystemExit(__doc__)
    records = [record for record in load_recording(files[0]) if record[1] == SERVER]
    if not records:
        raise SystemExit("recording has no packets")
    entity = own_entity_id(records)
    seconds = records[-1][0] / 1000.0
    print(f"{len(records)} packets, {seconds:.1f} s, own entity id {entity}", flush=True)
    listener = socket.socket()
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind((HOST, port))
    listener.listen(1)
    print(f"listening on {HOST}:{port}", flush=True)
    while True:
        conn, _ = listener.accept()
        conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        try:
            serve(conn, records, fast)
        except (ConnectionError, OSError, ValueError) as error:
            print(f"connection ended: {error}", flush=True)
        finally:
            conn.close()


if __name__ == "__main__":
    main()
