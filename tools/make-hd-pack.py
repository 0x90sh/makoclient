#!/usr/bin/env python3
"""Writes the resource pack of the HD held item scenarios: pictures drawn here, none of the game's."""

import pathlib
import struct
import zipfile
import zlib

OUT = pathlib.Path(__file__).resolve().parent.parent / "crates/mako-difftest/fixtures/mako-hd-pack.zip"


def png(side, pixel):
    rows = b"".join(
        b"\0" + b"".join(bytes(pixel(x, y)) for x in range(side)) for y in range(side)
    )

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", side, side, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


def blade(side, colour):
    """A diagonal blade with an outline one texel wide and stripes two texels wide."""

    def pixel(x, y):
        across = abs(x + y - (side - 1))
        half = max(side // 8, 2)
        if across > half:
            return (0, 0, 0, 0)
        if across >= half - 1:
            return (20, 20, 20, 255)
        if across == 0:
            return (255, 255, 255, 255)
        shade = 255 if (x - y) // 2 % 2 == 0 else 150
        return (*(c * shade // 255 for c in colour), 255)

    return png(side, pixel)


def ball(side, colour):
    """A disc with a checker of single texels."""

    def pixel(x, y):
        dx, dy = 2 * x + 1 - side, 2 * y + 1 - side
        if dx * dx + dy * dy > (side * 3 // 4) ** 2:
            return (0, 0, 0, 0)
        shade = 255 if (x + y) % 2 == 0 else 160
        return (*(c * shade // 255 for c in colour), 255)

    return png(side, pixel)


FILES = {
    "pack.mcmeta": b'{"pack":{"min_format":75,"max_format":75,"description":"Mako HD test pack"}}',
    "assets/minecraft/textures/item/diamond_sword.png": blade(32, (60, 220, 210)),
    "assets/minecraft/textures/item/netherite_sword.png": blade(64, (150, 90, 160)),
    "assets/minecraft/textures/item/golden_apple.png": ball(32, (250, 200, 40)),
}

with zipfile.ZipFile(OUT, "w") as pack:
    for name, data in FILES.items():
        info = zipfile.ZipInfo(name, (2027, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        pack.writestr(info, data)
