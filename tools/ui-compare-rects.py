#!/usr/bin/env python3
"""Count the pixels that differ between two screenshots, inside named rectangles.

The real client's frame (from tools/oracle-ui-shots.sh) and ours (`mako-client --screenshot x.png
--scene NAME`) are both 1280x720 at GUI scale 3. The world behind a screen differs, so only the
widget rectangles are compared. Mojang textures are in the real frame: keep it out of the repo
(tools/check-no-oracle-shots.sh) and publish only the printed numbers.

    python3 -I tools/ui-compare-rects.py real.png ours.png 'title:400,40,880,100:text' \
        'cape:182,126,616,174' 'jacket:662,126,1096,174'

A rectangle is `name:x0,y0,x1,y1` (x1, y1 excluded). With `:text` only pure white pixels count, which
is the text on a screen whose backdrop differs. A channel difference of more than 24 counts as
different. Exit code 1 when any rectangle differs.
"""
import sys

from PIL import Image


def main(argv):
    if len(argv) < 4:
        print(__doc__)
        return 2
    real = Image.open(argv[1]).convert("RGB")
    ours = Image.open(argv[2]).convert("RGB")
    if real.size != ours.size:
        print(f"size differs: {real.size} against {ours.size}")
        return 2
    bad = 0
    for spec in argv[3:]:
        parts = spec.split(":")
        name, box = parts[0], tuple(int(v) for v in parts[1].split(","))
        text = len(parts) > 2 and parts[2] == "text"
        a, b = real.crop(box), ours.crop(box)
        differ = 0
        pa, pb = a.tobytes(), b.tobytes()
        for i in range(0, len(pa), 3):
            p, q = pa[i : i + 3], pb[i : i + 3]
            if text:
                differ += (min(p) >= 250) != (min(q) >= 250)
            else:
                differ += max(abs(p[c] - q[c]) for c in range(3)) > 24
        area = (box[2] - box[0]) * (box[3] - box[1])
        print(f"{name:14} {box[2] - box[0]}x{box[3] - box[1]} {differ} of {area} differ")
        bad += differ
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
