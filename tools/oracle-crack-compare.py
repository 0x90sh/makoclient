#!/usr/bin/env python3
"""Compare our dig crack overlay with the real 1.21.11 client's, frame by frame.

Real frames: "Oracle traces" workflow, oracle=oracle-1211, screenshots=true,
scenarios=crates/mako-difftest/scenarios/1.21.11-shots-crack (they hold Mojang textures: keep them
in the gitignored oracle-compare/real/). Our frames: `tools/oracle-compare.py`-style render with
MAKO_SHOT_SCENARIO (dev build; the harness holds the attack key for steps whose keys have an L).

    python3 -I tools/oracle-crack-compare.py oracle-compare/real oracle-compare/ours

Prints the mean colour difference and the share of pixels off by more than 24 of 255 for the block
under the crosshair (the corner where the swinging hand can sit is left out).
"""
import sys

import numpy as np
from PIL import Image, ImageChops

FRAMES = [
    ("crack-stage1", "north face, stage 1", (358, 187, 497, 326)),
    ("crack-stage3", "north face, stage 3", (358, 187, 497, 326)),
    ("crack-stage5", "north face, stage 5", (358, 187, 497, 326)),
    ("crack-stage7", "north face, stage 7", (358, 187, 497, 326)),
    ("crack-stage9", "north face, stage 9", (358, 187, 497, 326)),
    ("29_crack_west_face-s3", "west face, stage 3", (358, 170, 498, 310)),
    ("30_crack_east_face-s3", "east face, stage 3", (358, 170, 498, 310)),
    ("31_crack_south_face-s3", "south face, stage 3", (358, 170, 498, 310)),
    ("32_crack_top_face-s3", "top face, stage 3", (358, 170, 498, 310)),
    ("33_crack_bottom_face-s3", "bottom face, stage 3", (358, 170, 498, 310)),
]


def main() -> None:
    real, ours = sys.argv[1], sys.argv[2]
    for name, label, box in FRAMES:
        a = Image.open(f"{real}/{name}.png").convert("RGB").crop(box)
        b = Image.open(f"{ours}/{name}.png").convert("RGB").crop(box)
        diff = np.asarray(ImageChops.difference(a, b)).astype(float)
        keep = np.ones(diff.shape[:2], bool)
        keep[80:, 80:] = False
        mean = diff[keep].mean() / 255 * 100
        off = (diff.max(axis=2)[keep] > 24).mean() * 100
        print(f"{label:24} mean {mean:5.2f} %  pixels off {off:5.2f} %")


if __name__ == "__main__":
    main()
