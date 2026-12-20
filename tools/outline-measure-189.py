#!/usr/bin/env python3
"""Measure the block outline in real and our 1.8.9 frames (scenarios o0*_outline_* of 1.8.9-shots).

The outline box of each block is projected into the frame with the camera of the scenario (eye
height 1.62, vertical FOV 70, 854x480). For the edges that face the camera the script sums the
absolute difference between the real and our pixels in a 5x5 window around each edge point (the
"band") and compares it with the same windows moved 9 pixels sideways (the "control": only the
texture and shading difference). Equal values mean the outline matches; a missing, offset or
differently dark outline raises the band above the control. It also prints the mean darkening of
the edge pixels (minimum luminance in the 3x3 window against the control's mean) for both frames.

    python3 -I tools/outline-measure-189.py REAL_DIR OURS_DIR
"""
import json
import math
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SCENARIOS = ROOT / "crates/mako-difftest/scenarios/1.8.9-shots"
W, H, FOV = 854, 480, 70.0
BOXES = {
    "o01_outline_stone": ((0, 0, 0), (1, 1, 1)),
    "o04_outline_slab": ((0, 0, 0), (1, 0.5, 1)),
    "o03_outline_fence": ((0.375, 0, 0.375), (0.625, 1, 0.625)),
    "o05_outline_torch": ((0.4, 0, 0.4), (0.6, 0.6, 0.6)),
    "o06_outline_chest": ((0.0625, 0, 0.0625), (0.9375, 0.875, 0.9375)),
}
GROW = 0.002


def project(point, eye, yaw, pitch):
    dx, dy, dz = (point[i] - eye[i] for i in range(3))
    yr, pr = math.radians(yaw), math.radians(pitch)
    # camera basis: forward from yaw (0 = +z) and pitch (positive looks down)
    fwd = (-math.sin(yr) * math.cos(pr), -math.sin(pr), math.cos(yr) * math.cos(pr))
    right = (-math.cos(yr), 0.0, -math.sin(yr))
    up = (fwd[1] * right[2] - fwd[2] * right[1], fwd[2] * right[0] - fwd[0] * right[2], fwd[0] * right[1] - fwd[1] * right[0])
    z = dx * fwd[0] + dy * fwd[1] + dz * fwd[2]
    if z <= 0.05:
        return None
    x = dx * right[0] + dy * right[1] + dz * right[2]
    y = dx * up[0] + dy * up[1] + dz * up[2]
    f = 1.0 / math.tan(math.radians(FOV) / 2)
    return (W / 2 + x / z * f * H / 2, H / 2 - y / z * f * H / 2 * 1.0)


def edges(lo, hi):
    corners = [(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
    out = []
    for axis in range(3):
        for a in corners:
            if a[axis] == lo[axis]:
                b = list(a)
                b[axis] = hi[axis]
                out.append((a, tuple(b), axis))
    return out


def faces_of(edge, lo, hi):
    a, _, axis = edge
    faces = []
    for other in range(3):
        if other != axis:
            side = 1 if a[other] == hi[other] else -1
            faces.append((other, side))
    return faces


def front_facing(face, lo, hi, eye):
    axis, side = face
    plane = hi[axis] if side > 0 else lo[axis]
    return (eye[axis] - plane) * side > 0


def luma(p):
    return 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]


def main():
    real_dir, ours_dir = Path(sys.argv[1]), Path(sys.argv[2])
    print(f"{'scenario':22} {'points':>6} {'band diff':>10} {'control':>9} {'real dark':>10} {'ours dark':>10}")
    for name, (lo, hi) in BOXES.items():
        scenario = json.loads((SCENARIOS / f"{name}.json").read_text())
        at = scenario["blocks"][1]["from"]
        s = scenario["start"]
        eye = (s["x"], s["y"] + 1.62, s["z"])
        lo_w = tuple(at[i] + lo[i] - GROW for i in range(3))
        hi_w = tuple(at[i] + hi[i] + GROW for i in range(3))
        real = Image.open(real_dir / f"{name}-view.png").convert("RGB")
        ours = Image.open(ours_dir / f"{name}-view.png").convert("RGB")
        rp, op = real.load(), ours.load()
        band = control = n = 0
        rdark = odark = 0.0
        for edge in edges(lo_w, hi_w):
            if not any(front_facing(f, lo_w, hi_w, eye) for f in faces_of(edge, lo_w, hi_w)):
                continue
            p0 = project(edge[0], eye, s["yaw"], s["pitch"])
            p1 = project(edge[1], eye, s["yaw"], s["pitch"])
            if p0 is None or p1 is None:
                continue
            length = int(math.hypot(p1[0] - p0[0], p1[1] - p0[1]))
            if length < 4:
                continue
            nx, ny = -(p1[1] - p0[1]) / length, (p1[0] - p0[0]) / length
            for i in range(1, length):
                t = i / length
                x = p0[0] + (p1[0] - p0[0]) * t
                y = p0[1] + (p1[1] - p0[1]) * t
                cx, cy = round(x + nx * 9), round(y + ny * 9)
                if not (3 <= x < W - 3 and 3 <= y < H - 3 and 3 <= cx < W - 3 and 3 <= cy < H - 3):
                    continue
                if abs(x - W / 2) < 8 and abs(y - H / 2) < 8:
                    continue
                n += 1
                for dy in range(-2, 3):
                    for dx in range(-2, 3):
                        a = rp[round(x) + dx, round(y) + dy]
                        b = op[round(x) + dx, round(y) + dy]
                        band += sum(abs(a[k] - b[k]) for k in range(3)) / 3
                        a = rp[cx + dx, cy + dy]
                        b = op[cx + dx, cy + dy]
                        control += sum(abs(a[k] - b[k]) for k in range(3)) / 3
                rdark += min(luma(rp[round(x) + dx, round(y) + dy]) for dx in (-1, 0, 1) for dy in (-1, 0, 1)) / max(1, luma(rp[cx, cy]))
                odark += min(luma(op[round(x) + dx, round(y) + dy]) for dx in (-1, 0, 1) for dy in (-1, 0, 1)) / max(1, luma(op[cx, cy]))
        if n:
            print(f"{name:22} {n:6d} {band / n / 25:10.2f} {control / n / 25:9.2f} {rdark / n:10.2f} {odark / n:10.2f}")


if __name__ == "__main__":
    main()
