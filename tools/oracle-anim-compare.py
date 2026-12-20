#!/usr/bin/env python3
"""Compare animated block textures: our frames with the real client's, over time.

The scene (crates/mako-difftest/scenarios/1.21.11-animated) has lava, water, magma, a sea
lantern, prismarine, two stems and both fires, and takes eight frames 9 ticks apart. A real
client counts texture ticks from its own start, so the phase of the animations differs from
ours; what has to match is each region's average colour over the eight frames and how far it
moves between frames (the animation is playing). Frames are named anim-a.png .. anim-h.png.

    python3 -I tools/oracle-anim-compare.py [--real oracle-compare/real-anim] [--ours oracle-compare/ours-anim]
"""
import argparse
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SIZE = (854, 480)
FRAMES = "abcdefgh"

REGIONS = {
    "lava": (40, 230, 180, 60),
    "water": (580, 240, 200, 50),
    "magma": (172, 132, 66, 46),
    "sea lantern": (266, 133, 54, 42),
    "prismarine": (359, 133, 44, 42),
    "warped stem": (450, 133, 44, 42),
    "crimson stem": (532, 133, 44, 42),
    "soul fire": (35, 125, 80, 55),
    "fire": (735, 115, 85, 70),
}


def mean(image, box):
    x, y, w, h = box
    pixels = list(image.crop((x, y, x + w, y + h)).get_flattened_data())
    return [sum(p[c] for p in pixels) / len(pixels) for c in range(3)]


def series(folder):
    out = {}
    for letter in FRAMES:
        path = Path(folder) / f"anim-{letter}.png"
        if not path.exists():
            return None
        image = Image.open(path).convert("RGB")
        if image.size != SIZE:
            sys.exit(f"{path}: size {image.size}, expected {SIZE}")
        for name, box in REGIONS.items():
            out.setdefault(name, []).append(mean(image, box))
    return out


def summary(values):
    avg = [sum(v[c] for v in values) / len(values) for c in range(3)]
    spread = max(max(v[c] for v in values) - min(v[c] for v in values) for c in range(3))
    # Frame to frame: the largest channel step between two frames in a row.
    step = max(max(abs(a[c] - b[c]) for c in range(3)) for a, b in zip(values, values[1:]))
    return avg, spread, step


def aligned(real_dir, fine_dir):
    """Slides our frames (3 ticks apart) against the real ones (9 ticks apart) to find the phase."""
    real = series(real_dir)
    fine = {}
    index = 0
    while (Path(fine_dir) / f"animfine-t{index:02d}.png").exists():
        image = Image.open(Path(fine_dir) / f"animfine-t{index:02d}.png").convert("RGB")
        for name, box in REGIONS.items():
            fine.setdefault(name, []).append(mean(image, box))
        index += 1
    if not real or index < 30:
        sys.exit("need the real frames and our animfine-tNN.png frames")
    offsets = range(index - 3 * 7)
    steadier = [n for n in REGIONS if n not in ("fire", "soul fire")]

    def error(name, offset):
        sums = [
            sum((a - b) ** 2 for a, b in zip(real[name][k], fine[name][offset + 3 * k])) / 3
            for k in range(8)
        ]
        return (sum(sums) / 8) ** 0.5

    best = min(offsets, key=lambda o: sum(error(n, o) for n in steadier))
    average = {n: sum(error(n, o) for o in offsets) / len(offsets) for n in REGIONS}
    print(f"best phase: our frames start {best * 3} ticks after the first one (of {len(offsets)} tried)")
    print(f"{'region':13} {'rms at best phase':>18} {'rms averaged over phases':>25}")
    for name in REGIONS:
        print(f"{name:13} {error(name, best):18.1f} {average[name]:25.1f}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--real", default=str(ROOT / "oracle-compare/real-anim"))
    parser.add_argument("--ours", default=str(ROOT / "oracle-compare/ours-anim"))
    parser.add_argument("--fine", help="folder with our frames animfine-t00.png.. (every 3 ticks) to line the phase up")
    args = parser.parse_args()
    if args.fine:
        return aligned(args.real, args.fine)
    real, ours = series(args.real), series(args.ours)
    if not real or not ours:
        sys.exit("need frames anim-a.png .. anim-h.png in both folders")
    print(f"{'region':13} {'real mean RGB':>20} {'ours mean RGB':>20} {'mean diff':>9}  {'real move':>9} {'ours move':>9}")
    for name in REGIONS:
        (ra, rs, _), (oa, os_, _) = summary(real[name]), summary(ours[name])
        diff = max(abs(a - b) for a, b in zip(ra, oa))
        r = " ".join(f"{v:5.1f}" for v in ra)
        o = " ".join(f"{v:5.1f}" for v in oa)
        print(f"{name:13} {r:>20} {o:>20} {diff:9.1f}  {rs:9.1f} {os_:9.1f}")


if __name__ == "__main__":
    main()
