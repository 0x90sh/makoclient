#!/usr/bin/env python3
"""Offline 1.8.9 server that bursts firework rockets, for the probes of tools/oracle-189.

It joins one client to a flat world and then, every 5 s, spawns a rocket 8 blocks in
front of the player, gives it an item with the explosion under test, and sends
Entity Status 17. Before each burst it sends a Time Update whose world age is the burst
number, so the particle probe log (mako.particles.out) can be matched to the list this
script prints.

    python3 tools/firework-fixture-server.py PORT [FIRST_BURST] [GAP_SECONDS]
"""
import importlib.util
import os
import socket
import struct
import sys
import threading
import time

here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("fixture", os.path.join(here, "ui-fixture-server.py"))
fx = importlib.util.module_from_spec(spec)
ARGS = list(sys.argv)
sys.argv = [sys.argv[0]] + sys.argv[1:2]
spec.loader.exec_module(fx)

frame, varint = fx.frame, fx.varint

ROCKET_ITEM = 401
BURST_AT = (0.5, 12.0, 8.5)
EYE = (0.5, 4.0, 0.5)
LOOK = (0.0, -26.0)


def name(text):
    raw = text.encode()
    return struct.pack(">H", len(raw)) + raw


def tag_byte(key, value):
    return b"\x01" + name(key) + struct.pack(">b", value)


def tag_ints(key, values):
    return b"\x0b" + name(key) + struct.pack(">i", len(values)) + b"".join(struct.pack(">i", v) for v in values)


def explosion(kind, colours, fades=(), flicker=0, trail=0):
    body = tag_byte("Type", kind) + tag_byte("Flicker", flicker) + tag_byte("Trail", trail)
    body += tag_ints("Colors", colours)
    if fades:
        body += tag_ints("FadeColors", fades)
    return body + b"\x00"


def rocket_nbt(explosions):
    fireworks = tag_byte("Flight", 1)
    if explosions:
        fireworks += b"\x09" + name("Explosions") + b"\x0a" + struct.pack(">i", len(explosions)) + b"".join(explosions)
    fireworks += b"\x00"
    return b"\x0a" + name("") + b"\x0a" + name("Fireworks") + fireworks + b"\x00"


def spawn_rocket(eid, at):
    body = varint(eid) + bytes([76]) + b"".join(struct.pack(">i", int(v * 32)) for v in at)
    body += struct.pack(">bbi", 0, 0, 0)
    return frame(0x0E, body)


def rocket_meta(eid, explosions):
    stack = struct.pack(">hbh", ROCKET_ITEM, 1, 0) + rocket_nbt(explosions)
    return frame(0x1C, varint(eid) + bytes([(5 << 5) | 8]) + stack + b"\x7f")


def velocity(eid, v):
    return frame(0x12, varint(eid) + b"".join(struct.pack(">h", int(c * 8000)) for c in v))


RED, GREEN, BLUE, WHITE = 0xB3312C, 0x3B511A, 0x253192, 0xF0F0F0
ORANGE, YELLOW = 0xEB8844, 0xDECF2A

BURSTS = [
    ("small ball red", [explosion(0, [RED])], None),
    ("large ball red", [explosion(1, [RED])], None),
    ("star red", [explosion(2, [RED])], None),
    ("creeper red", [explosion(3, [RED])], None),
    ("burst red", [explosion(4, [RED])], None),
    ("small ball red fade blue", [explosion(0, [RED], [BLUE])], None),
    ("small ball red trail", [explosion(0, [RED], trail=1)], None),
    ("small ball red flicker", [explosion(0, [RED], flicker=1)], None),
    ("large ball red green blue", [explosion(1, [RED, GREEN, BLUE])], None),
    ("large ball red fade blue trail flicker", [explosion(1, [RED], [BLUE], 1, 1)], None),
    ("no explosions", [], None),
    ("small ball red, rocket moving up 0.4", [explosion(0, [RED])], (0.0, 0.4, 0.0)),
    ("small ball red, rocket moving sideways 0.4", [explosion(0, [RED])], (0.4, 0.0, 0.0)),
    ("two explosions: star orange + small ball white", [explosion(2, [ORANGE]), explosion(0, [WHITE])], None),
    ("star red fade blue trail", [explosion(2, [RED], [BLUE], 0, 1)], None),
    ("burst red 2", [explosion(4, [RED])], None),
    ("burst red 3", [explosion(4, [RED])], None),
    ("star red 2", [explosion(2, [RED])], None),
    ("creeper red 2", [explosion(3, [RED])], None),
    ("large ball trail only", [explosion(1, [RED], trail=1)], None),
    ("creeper red fade blue flicker", [explosion(3, [RED], [BLUE], 1, 0)], None),
]


def serve(sock, first, gap, only):
    handshake = fx.read_frame(sock)
    if handshake[-1] != 2:
        return
    fx.read_frame(sock)
    sock.sendall(frame(0x02, fx.string("00000000-0000-3000-8000-000000000001") + fx.string("MakoDev")))
    sock.sendall(fx.join_game())
    sock.sendall(frame(0x05, struct.pack(">q", 0)))
    sock.sendall(fx.position_look(*EYE, *LOOK))
    for cx in range(-2, 3):
        for cz in range(-2, 3):
            sock.sendall(fx.chunk(cx, cz))
    stop = threading.Event()

    def drain():
        try:
            while not stop.is_set():
                fx.read_frame(sock)
        except (ConnectionError, OSError):
            stop.set()

    threading.Thread(target=drain, daemon=True).start()
    time.sleep(first)
    for index in only or range(len(BURSTS)):
        label, explosions, motion = BURSTS[index]
        if stop.is_set():
            return
        eid = 100 + index
        sock.sendall(frame(0x03, struct.pack(">qq", index, 0)))
        print(f"{index}\t{label}", flush=True)
        sock.sendall(spawn_rocket(eid, BURST_AT))
        sock.sendall(rocket_meta(eid, explosions))
        if motion:
            sock.sendall(velocity(eid, motion))
        time.sleep(0.05)
        sock.sendall(frame(0x1A, struct.pack(">ib", eid, 17)))
        sock.sendall(frame(0x13, varint(1) + varint(eid)))
        time.sleep(gap)
    while not stop.is_set():
        time.sleep(0.5)


def main():
    port = int(ARGS[1])
    first = float(ARGS[2]) if len(ARGS) > 2 else 8.0
    gap = float(ARGS[3]) if len(ARGS) > 3 else 5.0
    only = [int(i) for i in ARGS[4].split(',')] if len(ARGS) > 4 else []
    listener = socket.socket()
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", port))
    listener.listen(1)
    conn, _ = listener.accept()
    try:
        serve(conn, first, gap, only)
    except (ConnectionError, OSError) as error:
        print(f"connection ended: {error}", flush=True)
    finally:
        conn.close()


if __name__ == "__main__":
    main()
