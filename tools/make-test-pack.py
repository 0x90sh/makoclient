#!/usr/bin/env python3
"""Writes the 1.21.11 test resource pack used by the resource pack rows of docs/19.

Everything in it is drawn here from simple colours (no Mojang art). It overrides a few block
and item textures, one block model, one language string and the font's first glyph sheet is left
alone. Output: crates/mako-difftest/fixtures/mako-test-pack/ (folder pack) and
crates/mako-difftest/fixtures/mako-test-pack.zip (the same files, fixed timestamps, so the
SHA-1 never changes).

    python3 -I tools/make-test-pack.py
"""
import struct
import zlib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/mako-difftest/fixtures"
NAME = "mako-test-pack"


def png(width, height, pixel):
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        for x in range(width):
            raw.extend(pixel(x, y))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def checker(a, b, size=4):
    return lambda x, y: (a if ((x // size) + (y // size)) % 2 == 0 else b) + (255,)


def stripes(a, b):
    return lambda x, y: (a if (x + y) % 8 < 4 else b) + (255,)


def ring(inner, outer):
    def pixel(x, y):
        edge = x in (0, 15) or y in (0, 15)
        return (outer if edge else inner) + (255,)

    return pixel


def item(x, y):
    dx, dy = x - 7.5, y - 7.5
    if dx * dx + dy * dy <= 36:
        return (255, 215, 0, 255) if (x + y) % 2 == 0 else (200, 40, 40, 255)
    return (0, 0, 0, 0)


FILES = {
    "pack.mcmeta": b'{"pack":{"min_format":75,"max_format":75,"description":"Mako test pack"}}\n',
    "pack.png": png(64, 64, checker((255, 0, 255), (0, 255, 255), 8)),
    "assets/minecraft/textures/block/stone.png": png(16, 16, checker((255, 0, 255), (60, 0, 60))),
    "assets/minecraft/textures/block/dirt.png": png(16, 16, stripes((0, 200, 80), (0, 90, 40))),
    "assets/minecraft/textures/block/oak_planks.png": png(16, 16, ring((255, 140, 0), (120, 50, 0))),
    "assets/minecraft/textures/item/apple.png": png(16, 16, item),
    "assets/minecraft/models/block/oak_planks.json": (
        b'{"parent":"minecraft:block/cube_column",'
        b'"textures":{"end":"minecraft:block/stone","side":"minecraft:block/dirt"}}\n'
    ),
    "assets/minecraft/lang/en_us.json": (
        b'{"item.minecraft.apple":"Mako Test Apple","menu.singleplayer":"Mako Pack Singleplayer"}\n'
    ),
}


def main():
    folder = OUT / NAME
    for name, data in FILES.items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    with zipfile.ZipFile(OUT / f"{NAME}.zip", "w", zipfile.ZIP_DEFLATED) as zf:
        for name in sorted(FILES):
            info = zipfile.ZipInfo(name, (2026, 12, 18, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            zf.writestr(info, FILES[name])


if __name__ == "__main__":
    main()
