#!/usr/bin/env python3
"""Writes the resource pack for the font frames of the real 1.21.11 client: coloured pictures in
`minecraft:default` and a font of its own, `mako:hud`.

Everything in it is drawn here from simple colours (no Mojang art). Output:
crates/mako-difftest/fixtures/mako-font-pack.zip (fixed timestamps, so the SHA-1 never changes).

    python3 -I tools/make-font-pack.py
"""
import json
import struct
import zlib
import zipfile
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "crates/mako-difftest/fixtures/mako-font-pack.zip"

RED, GREEN, BLUE, WHITE = (255, 0, 0, 255), (0, 200, 0, 255), (0, 0, 255, 255), (255, 255, 255, 255)
CLEAR = (0, 0, 0, 0)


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


def icons(x, y):
    """Red with a white middle, green beside blue, half clear orange, grey steps."""
    cell, x = x // 8, x % 8
    if cell == 0:
        return WHITE if 2 <= x < 6 and 2 <= y < 6 else RED
    if cell == 1:
        return GREEN if x < 4 else BLUE
    if cell == 2:
        return (255, 128, 0, 128) if y < 4 else (255, 128, 0, 20)
    return (x * 32, x * 32, x * 32, 255)


def panel(x, y):
    if x in (0, 63) or y in (0, 31):
        return WHITE
    return (x * 4, y * 8, 160, 255)


def fine(x, y):
    """Four texels a pixel: rings of red and yellow."""
    ring = min(x, y, 31 - x, 31 - y) // 4
    return RED if ring % 2 == 0 else (255, 255, 0, 255)


def wide(x, y):
    """Wider than the 256 pixels a letter may have."""
    return GREEN if x < 260 else RED


def whole(x, y):
    """As large as a letter may be: a frame around four colours."""
    if min(x, y, 255 - x, 255 - y) < 16:
        return WHITE
    return (RED, GREEN, BLUE, CLEAR)[x // 128 + y // 128 * 2]


def letters(x, y):
    """`A` a red arrow, `B` a blue block with a hole."""
    cell, x = x // 8, x % 8
    if cell == 0:
        return RED if abs(x - 3) <= y // 2 and x < 7 else CLEAR
    return CLEAR if 3 <= x < 5 and 3 <= y < 5 else BLUE


def bitmap(file, height, ascent, chars):
    return {"type": "bitmap", "file": file, "height": height, "ascent": ascent, "chars": chars}


FILES = {
    "pack.mcmeta": {"pack": {"min_format": 75, "max_format": 75, "description": "Mako font pack"}},
    "assets/minecraft/font/default.json": {
        "providers": [
            bitmap("mako:font/icons.png", 8, 7, ["\ue001\ue002\ue003\ue004"]),
            bitmap("mako:font/panel.png", 32, 14, ["\ue005"]),
            bitmap("mako:font/fine.png", 8, 7, ["\ue006"]),
            bitmap("mako:font/wide.png", 10, 8, ["\ue007"]),
            bitmap("mako:font/whole.png", 16, 11, ["\ue008"]),
        ]
    },
    "assets/mako/font/hud.json": {
        "providers": [
            {"type": "space", "advances": {"-": -4, "+": 12}},
            bitmap("mako:font/letters.png", 8, 7, ["AB"]),
        ]
    },
    "assets/mako/textures/font/icons.png": png(32, 8, icons),
    "assets/mako/textures/font/panel.png": png(64, 32, panel),
    "assets/mako/textures/font/fine.png": png(32, 32, fine),
    "assets/mako/textures/font/wide.png": png(300, 10, wide),
    "assets/mako/textures/font/whole.png": png(256, 256, whole),
    "assets/mako/textures/font/letters.png": png(16, 8, letters),
}


def main():
    with zipfile.ZipFile(OUT, "w", zipfile.ZIP_DEFLATED) as zf:
        for name, data in sorted(FILES.items()):
            info = zipfile.ZipInfo(name, (2026, 12, 31, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            zf.writestr(info, data if isinstance(data, bytes) else json.dumps(data) + "\n")


if __name__ == "__main__":
    main()
