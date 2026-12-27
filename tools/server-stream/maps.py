"""Writes six maps with a picture of ours into a world: maps.py WORLD (format: Minecraft Wiki, Map item format)."""

import gzip
import os
import struct
import sys

SIDE = 128
DATA_VERSION = 4671


def name(text):
    return struct.pack(">H", len(text)) + text.encode()


def picture(number):
    """A part of one large picture, 3 maps wide and 2 high: rings and stripes in 40 colours and their 4 shades."""
    out = bytearray()
    for y in range(SIDE):
        for x in range(SIDE):
            px, py = number % 3 * SIDE + x - 192, number // 3 * SIDE + y - 128
            ring = int((px * px + py * py) ** 0.5) // 8
            colour = 0 if ring > 22 and (px + py) // 16 % 5 == 0 else (ring + (px > py)) % 40 + 1
            out.append(colour * 4 + (px // 8 + py // 8) % 4)
    return bytes(out)


def write(world, number):
    byte = lambda key, value: b"\x01" + name(key) + bytes([value])
    whole = lambda key, value: b"\x03" + name(key) + struct.pack(">i", value)
    empty = lambda key: b"\x09" + name(key) + b"\x0a" + struct.pack(">i", 0)
    data = byte("scale", 0) + b"\x08" + name("dimension") + name("minecraft:overworld")
    data += byte("trackingPosition", 0) + byte("unlimitedTracking", 0) + byte("locked", 1)
    data += whole("xCenter", 100000) + whole("zCenter", 100000) + empty("banners") + empty("frames")
    data += b"\x07" + name("colors") + struct.pack(">i", SIDE * SIDE) + picture(number)
    root = b"\x0a" + name("") + b"\x0a" + name("data") + data + b"\x00" + whole("DataVersion", DATA_VERSION) + b"\x00"
    os.makedirs(os.path.join(world, "data"), exist_ok=True)
    with gzip.open(os.path.join(world, "data", f"map_{number}.dat"), "wb") as out:
        out.write(root)


for map_number in range(6):
    write(sys.argv[1], map_number)
