#!/usr/bin/env python3
"""Compare how bright our pigs are with the real client's, level by level.

The scenarios in crates/mako-difftest/scenarios/1.21.11-shots-light put sixteen pigs in a row,
one per light level, under a stone roof (all with harness_gamma 0.5, the real client's default
brightness): `light_sky_*` (sky light 15 down to 0, by day and by night), `light_block_*` (block
light 0 to 15 from `light` blocks) and `light_open_day` (all 15, the screen-position reference).
Run the "Oracle traces" workflow for the folder with screenshots=true, render ours with
`mako-client --game-version 1.21.11 --host` and the MAKO_SHOT_* variables (see oracle-compare.py),
then:

    python3 -I tools/oracle-light-curve.py --real oracle-compare/real --ours oracle-compare/ours

Prints, per pig, the mean colour of a 14 x 20 pixel patch of its body in both frames and the
ratio real / ours. Pigs at the two edges of the frame read 10 to 20 % low in both the real and
our frames of `light_open_day` (all 15), so compare a level against that frame's ratio at the
same place, not against 1.0.
"""
import argparse
import math
from pathlib import Path

import numpy as np
from PIL import Image

# The camera of the scenarios: 854x480, vertical field of view 70 degrees, looking along -x at the
# row of pigs 8 blocks away; the pigs stand at 1 block spacing in z.
FOCAL = 427 / (math.tan(math.radians(35)) * 854 / 480)
CAMERA_Z = {"sky": 9.0, "open": 9.0, "block": 24.0}
FIRST_PIG_Z = {"sky": 1.5, "open": 1.5, "block": 16.5}


def centres(kind):
    return [427 + (CAMERA_Z[kind] - (FIRST_PIG_Z[kind] + k)) * FOCAL / 8 for k in range(16)]


def patch(image, cx):
    return image[232:252, int(cx - 7):int(cx + 7)].reshape(-1, 3).mean(0)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--real", required=True)
    parser.add_argument("--ours", required=True)
    parser.add_argument("names", nargs="*", default=[
        "light_sky_day", "light_sky_night", "light_block_day", "light_block_night", "light_open_day"])
    args = parser.parse_args()
    for name in args.names:
        kind = name.split("_")[1]
        real = np.asarray(Image.open(Path(args.real) / f"{name}-pigs.png").convert("RGB")).astype(float)
        ours = np.asarray(Image.open(Path(args.ours) / f"{name}-pigs.png").convert("RGB")).astype(float)
        print(name)
        for k, cx in enumerate(centres(kind)):
            level = 15 - k if kind == "sky" else (15 if kind == "open" else k)
            r, o = patch(real, cx), patch(ours, cx)
            print(f"  level {level:2d} real {r.round(0).astype(int)} ours {o.round(0).astype(int)} "
                  f"ratio {(r / np.maximum(o, 1)).round(2)}")


if __name__ == "__main__":
    main()
