#!/usr/bin/env python3
"""Compare our 1.21.11 biome frames with the real client's, as mean colour per region.

The real frames come from the "Oracle traces" workflow (oracle=oracle-1211,
scenarios=crates/mako-difftest/scenarios/1.21.11-biomes, screenshots=true). Ours come from
`mako-client --game-version 1.21.11 --host` with MAKO_SHOT_SCENARIO (see v774_shots.rs). Both
folders hold frames named <scenario>-view.png at 854x480; the real ones contain Mojang
textures, so keep them in the gitignored oracle-compare/ folder.

    python3 -I tools/oracle-biome-compare.py [--real oracle-compare/real] [--ours oracle-compare/ours]

Per frame and region it prints the mean RGB of the real frame, of ours and the largest channel
difference (0 to 255). Regions are boxes (x, y, width, height) around one kind of block, so the
mean is the block tint times the texture and the light: the same on both sides when the tint
matches. Flat-lit regions (sky, water far from the pool edge) compare the colour itself.
"""
import argparse
import json
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SIZE = (854, 480)

# Looking up (u_* frames): the sky with scattered clouds in it, so the 20th percentile colour is compared.
UP_REGION = ("sky up", (250, 80, 350, 200))

REGIONS = {
    "grass": (250, 330, 250, 70),
    "oak": (350, 170, 140, 60),
    "birch": (200, 170, 90, 60),
    "spruce": (95, 170, 70, 60),
    "water": (700, 252, 130, 28),
    "sky high": (0, 90, 854, 30),
    "sky low": (530, 150, 324, 30),
}


def mean(image, box):
    x, y, w, h = box
    pixels = list(image.crop((x, y, x + w, y + h)).getdata())
    return [sum(p[c] for p in pixels) / len(pixels) for c in range(3)]


def median(image, box):
    """The 20th percentile per channel: clouds only lighten the sky, so the clear sky is at the low end."""
    x, y, w, h = box
    pixels = list(image.crop((x, y, x + w, y + h)).getdata())
    return [sorted(p[c] for p in pixels)[len(pixels) // 5] for c in range(3)]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--real", default=str(ROOT / "oracle-compare/real"))
    parser.add_argument("--ours", default=str(ROOT / "oracle-compare/ours"))
    parser.add_argument("--json", help="also write the numbers here")
    args = parser.parse_args()

    rows = []
    for real_path in sorted(Path(args.real).glob("[bu]_*-view.png")):
        ours_path = Path(args.ours) / real_path.name
        if not ours_path.exists():
            print(f"{real_path.name}: we rendered no frame", file=sys.stderr)
            continue
        real = Image.open(real_path).convert("RGB")
        ours = Image.open(ours_path).convert("RGB")
        if real.size != SIZE or ours.size != SIZE:
            print(f"{real_path.name}: sizes {real.size} and {ours.size}, expected {SIZE}", file=sys.stderr)
            continue
        up = real_path.name.startswith("u_")
        regions = {UP_REGION[0]: UP_REGION[1]} if up else REGIONS
        for name, box in regions.items():
            measure = median if up else mean
            a, b = measure(real, box), measure(ours, box)
            rows.append({
                "frame": real_path.stem.removesuffix("-view").removeprefix("b_").removeprefix("u_"),
                "region": name,
                "real": [round(v, 1) for v in a],
                "ours": [round(v, 1) for v in b],
                "max_channel_diff": round(max(abs(x - y) for x, y in zip(a, b)), 1),
            })
    if not rows:
        sys.exit("nothing to compare")
    print(f"{'biome':16} {'region':9} {'real RGB':>20} {'ours RGB':>20} {'max diff':>8}")
    for r in rows:
        real = " ".join(f"{v:5.1f}" for v in r["real"])
        ours = " ".join(f"{v:5.1f}" for v in r["ours"])
        print(f"{r['frame']:16} {r['region']:9} {real:>20} {ours:>20} {r['max_channel_diff']:8.1f}")
    for region in [*REGIONS, UP_REGION[0]]:
        diffs = [r["max_channel_diff"] for r in rows if r["region"] == region]
        if not diffs:
            continue
        print(f"{region:9}: mean of max channel diffs {sum(diffs) / len(diffs):.1f}, worst {max(diffs):.1f}")
    if args.json:
        Path(args.json).write_text(json.dumps(rows, indent=1))


if __name__ == "__main__":
    main()
