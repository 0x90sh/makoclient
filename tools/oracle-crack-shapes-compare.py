#!/usr/bin/env python3
"""Compare our dig crack overlay on blocks that are not full cubes with the real 1.21.11 client's.

Real frames: "Oracle traces" workflow, oracle=oracle-1211, screenshots=true,
scenarios=crates/mako-difftest/scenarios/1.21.11-shots-crack-shapes (they hold Mojang textures:
keep them in the gitignored oracle-compare/real/). Our frames: the "Shot scenarios" workflow
(scenario_dir=1.21.11-shots-crack-shapes). Every scenario shows the block with no crack (`s0`),
then after a bare-handed dig (`s5`, progress about 0.5, crack stage 5).

    python3 -I tools/oracle-crack-shapes-compare.py oracle-compare/real oracle-compare/ours

For each shape it prints the mean colour difference and the share of pixels off by more than 24 of
255 in the box around the crosshair (the corner where the swinging hand can sit is left out) for
the frame with no crack (the render baseline of the shape) and for the cracked frame, and how much
the crack changed each client's own frame, so the crack can be told from the baseline.
"""
import glob
import os
import sys

import numpy as np
from PIL import Image, ImageChops

BOX = (358, 170, 498, 310)


def load(folder: str, name: str) -> Image.Image:
    return Image.open(f"{folder}/{name}.png").convert("RGB").crop(BOX)


def diff(a: Image.Image, b: Image.Image) -> tuple[float, float]:
    d = np.asarray(ImageChops.difference(a, b)).astype(float)
    keep = np.ones(d.shape[:2], bool)
    keep[80:, 80:] = False
    return d[keep].mean() / 255 * 100, (d.max(axis=2)[keep] > 24).mean() * 100


def main() -> None:
    real, ours = sys.argv[1], sys.argv[2]
    names = sorted(
        os.path.basename(p)[: -len("-s5.png")] for p in glob.glob(f"{real}/*-s5.png")
    )
    print(f"{'shape':28} {'baseline mean/off %':>20} {'cracked mean/off %':>20} {'real crack':>12} {'our crack':>12}")
    for name in names:
        r0, r5 = load(real, f"{name}-s0"), load(real, f"{name}-s5")
        o0, o5 = load(ours, f"{name}-s0"), load(ours, f"{name}-s5")
        base = diff(r0, o0)
        cracked = diff(r5, o5)
        real_effect = diff(r0, r5)
        our_effect = diff(o0, o5)
        print(
            f"{name:28} {base[0]:8.2f} /{base[1]:6.2f} {cracked[0]:10.2f} /{cracked[1]:6.2f} "
            f"{real_effect[0]:6.2f} /{real_effect[1]:5.1f} {our_effect[0]:6.2f} /{our_effect[1]:5.1f}"
        )


if __name__ == "__main__":
    main()
