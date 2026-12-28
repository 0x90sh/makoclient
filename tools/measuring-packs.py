#!/usr/bin/env python3
"""Writes the resource packs the light, fog and weather measuring scenes are recorded with.

    python3 -I tools/measuring-packs.py crates/mako-difftest/fixtures

mako-light-pack.zip: white and black concrete in one flat colour, tinted glass that cannot be seen.
mako-weather-pack.zip: the same concrete, and rain and snow whose red and green say where in the
texture a pixel comes from. Commit the pack on the branch of the recording and pass its path as
`packs` to the "Oracle traces" and "Shot scenarios" workflows; keep it out of pull requests.
"""

import struct
import sys
import zipfile
import zlib
from pathlib import Path

WHITE, BLACK, CLEAR = (255, 255, 255, 255), (0, 0, 0, 255), (0, 0, 0, 0)
META = '{"pack":{"min_format":75,"max_format":75,"description":"Mako measuring pack"}}'


def png(width, height, pixel):
    rows = b"".join(
        b"\0" + b"".join(bytes(pixel(x, y)) for x in range(width)) for y in range(height)
    )

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(rows, 9))
        + chunk(b"IEND", b"")
    )


def flat(colour):
    return png(16, 16, lambda x, y: colour)


def write(path, textures):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as pack:
        pack.writestr("pack.mcmeta", META)
        for name, data in textures.items():
            pack.writestr(f"assets/minecraft/textures/{name}.png", data)


def main():
    out = Path(sys.argv[1])
    concrete = {"block/white_concrete": flat(WHITE), "block/black_concrete": flat(BLACK)}
    streaks = png(64, 256, lambda x, y: (x * 4 + 2, y, 255, 255))
    write(out / "mako-light-pack.zip", {**concrete, "block/tinted_glass": flat(CLEAR)})
    write(
        out / "mako-weather-pack.zip",
        {**concrete, "environment/rain": streaks, "environment/snow": streaks},
    )


if __name__ == "__main__":
    main()
