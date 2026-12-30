#!/usr/bin/env python3
"""Offline 1.8.9 server that builds a screenshot scenario's world, for our side of the comparison.

It reads a scenario from `crates/mako-difftest/scenarios/1.8.9-shots` (blocks, start pose, time,
weather, hotbar and armour items without enchantments or names, heads, and the players, mobs, dropped
items and item frames of "entities"), sends the chunks (sky light 15 and block light 0, except the cells of "light_probe"), the time of day, the weather
and the start position, and then only keeps the connection open.

    python3 tools/scene-fixture-server.py PORT scenario.json
    mako-client --connect 127.0.0.1:PORT --capture out.png --capture-after 120
"""
import importlib.util
import json
import os
import socket
import struct
import sys
import threading
import time

here = os.path.dirname(os.path.abspath(__file__))
port = int(sys.argv[1])
scenario = json.load(open(sys.argv[2]))
sys.argv = [sys.argv[0], str(port)]
spec = importlib.util.spec_from_file_location("fixture", os.path.join(here, "ui-fixture-server.py"))
fx = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fx)
frame, varint = fx.frame, fx.varint
RADIUS = 5


def world_blocks():
    blocks = {}
    # Signs are placed after the boxes, as the real client's oracle does.
    for sign in scenario.get("signs", []):
        blocks[(sign["x"], sign["y"], sign["z"])] = (sign["id"] << 4) | sign["meta"]
    for skull in scenario.get("skulls", []):
        blocks[(skull["x"], skull["y"], skull["z"])] = (144 << 4) | skull.get("meta", 1)
    for box in scenario["blocks"]:
        (x0, y0, z0), (x1, y1, z1) = box["from"], box["to"]
        for x in range(min(x0, x1), max(x0, x1) + 1):
            for y in range(min(y0, y1), max(y0, y1) + 1):
                for z in range(min(z0, z1), max(z0, z1) + 1):
                    blocks[(x, y, z)] = (box["id"] << 4) | box["meta"]
    return blocks


# Biome of every column: the SCENE_BIOME environment variable, plains (1) when absent.
BIOME = int(os.environ.get("SCENE_BIOME", "1"))


def probed_light():
    """Sky and block light the real client held in the scenario's "light_probe" cells."""
    path = os.environ.get("SCENE_STATE", "")
    if not path or "light_probe" not in scenario:
        return {}
    with open(path) as trace:
        light = [tick["light"] for tick in json.load(trace)["ticks"] if "light" in tick][-1]
    return {tuple(at): pair for at, pair in zip(scenario["light_probe"], light)}


LIGHT = probed_light()


def light_nibbles(cx, sy, cz, kind, default):
    out = bytearray([default * 0x11]) * 2048
    for (x, y, z), pair in LIGHT.items():
        if (x >> 4, y >> 4, z >> 4) == (cx, sy, cz):
            index = ((y & 15) * 16 + (z & 15)) * 16 + (x & 15)
            shift = (index & 1) * 4
            out[index >> 1] = (out[index >> 1] & ~(15 << shift) & 255) | (pair[kind] << shift)
    return bytes(out)


def chunk(cx, cz, blocks):
    sections = {}
    for (x, y, z), state in blocks.items():
        if x >> 4 == cx and z >> 4 == cz:
            sections.setdefault(y >> 4, bytearray(8192))
            index = (((y & 15) * 16 + (z & 15)) * 16 + (x & 15)) * 2
            struct.pack_into("<H", sections[y >> 4], index, state)
    mask = 0
    data = b""
    for sy in sorted(sections):
        mask |= 1 << sy
        data += bytes(sections[sy])
    data += b"".join(light_nibbles(cx, sy, cz, 1, 0) for sy in sorted(sections))
    data += b"".join(light_nibbles(cx, sy, cz, 0, 15) for sy in sorted(sections))
    data += bytes([BIOME]) * 256
    return frame(0x21, struct.pack(">ii?H", cx, cz, True, mask) + varint(len(data)) + data)


def slot(stack):
    if not stack:
        return struct.pack(">h", -1)
    return struct.pack(">hbhb", stack["item"], stack.get("count", 1), stack.get("damage", 0), 0)


def fixed(entity):
    return struct.pack(">iii", *(int(entity[axis] * 32) for axis in "xyz"))


def hover(entity_id):
    return ((entity_id * 2_654_435_761) & 0xFFFFFFFF) >> 8


# Ids whose dropped item hovers and turns by almost nothing in our client, as the real client's is pinned.
STILL = iter(sorted(range(1000, 200000), key=hover)[:16])


def block_position(place):
    x, y, z = (place[axis] for axis in "xyz")
    return struct.pack(">Q", ((x & 0x3FFFFFF) << 38) | ((y & 0xFFF) << 26) | (z & 0x3FFFFFF))


def skull_data(skull):
    """The block entity packet of a head: its kind and its sixteenths of a turn."""
    data = b"\x0a\x00\x00"
    for name, value in (("SkullType", skull.get("kind", 0)), ("Rot", skull.get("rot", 0))):
        data += b"\x01" + struct.pack(">H", len(name)) + name.encode() + struct.pack(">b", value)
    return frame(0x35, block_position(skull) + b"\x04" + data + b"\x00")


def spawn_object(entity_id, kind, entity, data, index):
    body = varint(entity_id) + struct.pack(">b", kind) + fixed(entity) + struct.pack(">bbihhh", 0, 0, data, 0, 0, 0)
    if data == 0:
        body = body[:-6]
    metadata = varint(entity_id) + bytes([5 << 5 | index]) + slot(entity["stack"])
    if "rotation" in entity:
        metadata += bytes([9, entity["rotation"]])
    metadata += b"\x7f"
    return frame(0x0E, body) + frame(0x1C, metadata)


def send_gear(sock, entity_id, entity):
    for place, key in ((0, "held"), (4, "helmet")):
        if key in entity:
            sock.sendall(frame(0x04, varint(entity_id) + struct.pack(">h", place) + slot(entity[key])))


def spawn_entities(sock):
    """Sends the players and item frames once and returns the packets that keep dropped items new."""
    dropped = b""
    for number, entity in enumerate(scenario.get("entities", [])):
        if entity.get("name") == "Item":
            dropped += spawn_object(next(STILL), 2, entity, 1, 10)
        elif entity.get("name") == "ItemFrame":
            # Direction ids 2 to 5 (north, south, west, east) as the frame's horizontal index.
            facing = {2: 2, 3: 0, 4: 1, 5: 3}[entity["facing"]]
            sock.sendall(spawn_object(100 + number, 71, entity, facing, 8))
        elif entity.get("type") == "mob":
            entity_id = 100 + number
            yaw = int(entity.get("yaw", 0) * 256 / 360) & 255
            baby = b"\x0c\x01" if entity.get("baby") else b""
            sock.sendall(
                frame(
                    0x0F,
                    varint(entity_id) + bytes([entity["id"]]) + fixed(entity)
                    + struct.pack(">BBBhhh", yaw, 0, yaw, 0, 0, 0) + b"\x00\x00" + baby + b"\x7f",
                )
            )
            send_gear(sock, entity_id, entity)
        else:
            entity_id = 100 + number
            uuid = struct.pack(">QQ", 0, number + 1)
            name = fx.string(f"target{number}")
            sock.sendall(frame(0x38, varint(0) + varint(1) + uuid + name + varint(0) + varint(0) + varint(0) + b"\x00"))
            yaw = int(entity.get("yaw", 0) * 256 / 360) & 255
            sock.sendall(
                frame(0x0C, varint(entity_id) + uuid + fixed(entity) + struct.pack(">BBh", yaw, 0, 0) + b"\x00\x00\x7f")
            )
            sock.sendall(frame(0x19, varint(entity_id) + bytes([yaw])))
            send_gear(sock, entity_id, entity)
    return dropped


def serve(sock):
    handshake = fx.read_frame(sock)
    if handshake[-1] != 2:
        return
    fx.read_frame(sock)
    sock.sendall(frame(0x02, fx.string("00000000-0000-3000-8000-000000000001") + fx.string("MakoDev")))
    sock.sendall(fx.join_game())
    time_of_day = scenario.get("time", 6000)
    sock.sendall(frame(0x03, struct.pack(">qq", 0, -time_of_day)))
    sock.sendall(frame(0x05, struct.pack(">q", 0)))
    start = scenario["start"]
    sock.sendall(fx.position_look(start["x"], start["y"], start["z"], start["yaw"], start["pitch"]))
    for stack in scenario.get("hotbar", []):
        item = struct.pack(">hbhb", stack["item"], stack.get("count", 1), stack.get("damage", 0), 0)
        sock.sendall(frame(0x2F, struct.pack(">bh", 0, 36 + stack["slot"]) + item))
    for stack in scenario.get("armor", []):
        sock.sendall(frame(0x2F, struct.pack(">bh", 0, 8 - stack["slot"]) + slot(stack)))
    blocks = world_blocks()
    for cx in range(-RADIUS, RADIUS + 1):
        for cz in range(-RADIUS, RADIUS + 1):
            sock.sendall(chunk(cx, cz, blocks))
    for sign in scenario.get("signs", []):
        body = block_position(sign) + b"".join(
            fx.string(json.dumps({"text": line}, ensure_ascii=False)) for line in sign["lines"]
        )
        sock.sendall(frame(0x33, body))
    for skull in scenario.get("skulls", []):
        sock.sendall(skull_data(skull))
    weather = scenario.get("weather", "clear")
    if weather != "clear":
        sock.sendall(frame(0x2B, struct.pack(">Bf", 2, 0.0)))
        sock.sendall(frame(0x2B, struct.pack(">Bf", 7, 1.0)))
        if weather == "thunder":
            sock.sendall(frame(0x2B, struct.pack(">Bf", 8, 1.0)))
    stop = threading.Event()

    def drain():
        try:
            while not stop.is_set():
                fx.read_frame(sock)
        except (ConnectionError, OSError):
            stop.set()

    threading.Thread(target=drain, daemon=True).start()
    dropped = spawn_entities(sock)
    while not stop.is_set():
        if dropped:
            sock.sendall(dropped)
        time.sleep(0.05 if dropped else 0.5)


def main():
    listener = socket.socket()
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", port))
    listener.listen(1)
    conn, _ = listener.accept()
    try:
        serve(conn)
    except (ConnectionError, OSError) as error:
        print(f"connection ended: {error}", flush=True)
    finally:
        conn.close()


if __name__ == "__main__":
    main()
