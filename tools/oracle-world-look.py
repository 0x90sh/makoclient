#!/usr/bin/env python3
"""Compare our 1.21.11 world look with the real client's: light, weather and animated textures.

The real frames come from the "Oracle traces" workflow (oracle=oracle-1211,
scenarios=crates/mako-difftest/scenarios/1.21.11-world-look, screenshots=true); ours from the
lavapipe shot harness (`mako-client --game-version 1.21.11 --host` with MAKO_SHOT_SCENARIO, see
v774_shots.rs). Both folders hold <scenario>-<shot>.png at 854x480 and the real one the
<scenario>-<shot>.state.json with the rain and thunder levels. The real frames contain Mojang
textures: keep them in the gitignored oracle-compare/ folder.

    python3 -I tools/oracle-world-look.py light   [--real oracle-compare/real] [--ours oracle-compare/ours]
    python3 -I tools/oracle-world-look.py weather
    python3 -I tools/oracle-world-look.py anim

Every number is the mean of a box in both frames. `ratio` is ours divided by real (1.00 is equal);
`baseline` boxes are in the same frame and show what a part that should match gives.
"""
import argparse
import json
import math
import sys
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SIZE = (854, 480)


def load(folder, name):
    path = Path(folder) / f"{name}.png"
    if not path.exists():
        return None
    image = Image.open(path).convert("RGB")
    if image.size != SIZE:
        sys.exit(f"{path}: size {image.size}, expected {SIZE}")
    return np.asarray(image, dtype=float)


def box_mean(frame, box):
    x, y, w, h = box
    return frame[y:y + h, x:x + w].reshape(-1, 3).mean(axis=0)


def fmt(rgb):
    return "%3.0f,%3.0f,%3.0f" % tuple(rgb)


def mad(a, b, box):
    """Mean absolute difference of the box in percent of 255."""
    x, y, w, h = box
    return float(np.abs(a[y:y + h, x:x + w] - b[y:y + h, x:x + w]).mean() / 255 * 100)


# ---------------------------------------------------------------------------------------------
# Light: boxes (x, y, w, h) of 854x480 frames, by frame.
# ---------------------------------------------------------------------------------------------
LIGHT_BOXES = {
    "view": {
        "grass near": (330, 300, 230, 70),
        "grass far": (560, 215, 160, 25),
        "stone wall lit": (20, 40, 160, 110),
        "stone wall side": (200, 40, 100, 120),
        "cave mouth shade": (140, 170, 70, 60),
        "roof underside": (600, 60, 120, 30),
        "log": (830, 100, 20, 120),
        "sky (baseline)": (400, 20, 120, 80),
    },
}


def run_light(real, ours, out):
    names = sorted({p.name[:-4] for p in Path(real).glob("l_*.png")})
    print(f"{'frame':22} {'region':18} {'real rgb':>12} {'ours rgb':>12} {'ratio':>6} {'diff %':>6}")
    rows = []
    for name in names:
        a, b = load(real, name), load(ours, name)
        if a is None or b is None:
            continue
        shot = name.split("-", 1)[1]
        boxes = LIGHT_BOXES.get(shot) or {"world (top 0-400)": (0, 0, 854, 400)}
        # also an 8x4 grid of the world area: the ratio of every cell
        for region, box in boxes.items():
            ra, rb = box_mean(a, box), box_mean(b, box)
            ratio = float(rb.mean() / max(ra.mean(), 1e-6))
            print(f"{name:22} {region:18} {fmt(ra):>12} {fmt(rb):>12} {ratio:6.3f} {mad(a, b, box):6.2f}")
            rows.append({"frame": name, "region": region, "real": ra.tolist(), "ours": rb.tolist(), "ratio": ratio,
                         "mad": mad(a, b, box)})
        grid(a, b, name)
    (out / "light.json").write_text(json.dumps(rows, indent=1))


def grid(a, b, name, cols=8, rows=4, height=400):
    """Ratio ours/real per cell of the world area, to find where a frame goes wrong."""
    lines = []
    for r in range(rows):
        cells = []
        for c in range(cols):
            box = (c * 854 // cols, r * height // rows, 854 // cols, height // rows)
            ra, rb = box_mean(a, box).mean(), box_mean(b, box).mean()
            cells.append(f"{rb / max(ra, 1e-6):4.2f}")
        lines.append(" ".join(cells))
    print(f"  {name} ratio grid (ours/real, {cols}x{rows}):  " + "  |  ".join(lines))


# ---------------------------------------------------------------------------------------------
# Weather: the sky, the far ground (fog), the near ground and the water, by frame.
# ---------------------------------------------------------------------------------------------
WEATHER_BOXES = {
    "sky": (330, 0, 520, 140),
    "far ground (fog)": (330, 205, 520, 25),
    "near ground": (270, 300, 330, 100),
    "water": (500, 238, 160, 18),
    "tree trunk": (60, 120, 100, 150),
}


def state_of(real, name):
    path = Path(real) / f"{name}.state.json"
    if path.exists():
        return json.loads(path.read_text())
    return {}


def run_weather(real, ours, out):
    names = sorted(p.name[:-4] for p in Path(real).glob("w_*.png"))
    rows = []
    print(f"{'frame':16} {'rain':>5} {'thun':>5} {'region':17} {'real rgb':>12} {'ours rgb':>12} {'ratio':>6} {'diff %':>6}")
    for name in names:
        a, b = load(real, name), load(ours, name)
        if a is None or b is None:
            continue
        st = state_of(real, name)
        for region, box in WEATHER_BOXES.items():
            ra, rb = box_mean(a, box), box_mean(b, box)
            ratio = float(rb.mean() / max(ra.mean(), 1e-6))
            print(f"{name:16} {st.get('rain_level', float('nan')):5.2f} {st.get('thunder_level', float('nan')):5.2f} "
                  f"{region:17} {fmt(ra):>12} {fmt(rb):>12} {ratio:6.3f} {mad(a, b, box):6.2f}")
            rows.append({"frame": name, "rain": st.get("rain_level"), "thunder": st.get("thunder_level"),
                         "region": region, "real": ra.tolist(), "ours": rb.tolist(), "ratio": ratio})
    (out / "weather.json").write_text(json.dumps(rows, indent=1))


# ---------------------------------------------------------------------------------------------
# Animated textures: one box per block of the scene, projected with the scene's camera.
# ---------------------------------------------------------------------------------------------
def project(point, eye, yaw, pitch, vfov=70.0):
    y, p = math.radians(yaw), math.radians(pitch)
    forward = np.array([-math.sin(y) * math.cos(p), -math.sin(p), math.cos(y) * math.cos(p)])
    right = np.array([-math.cos(y), 0.0, -math.sin(y)])
    up = np.cross(forward, right)
    if up[1] < 0:
        up = -up
    v = np.array(point, dtype=float) - eye
    z = v @ forward
    if z <= 0.05:
        return None
    f = (SIZE[1] / 2) / math.tan(math.radians(vfov / 2))
    return SIZE[0] / 2 + f * (v @ right) / z, SIZE[1] / 2 - f * (v @ up) / z


def block_box(x, y, z, eye, yaw, pitch, shrink=0.2):
    pts = [project((x + dx, y + dy, z + dz), eye, yaw, pitch) for dx in (0, 1) for dy in (0, 1) for dz in (0, 1)]
    if any(p is None for p in pts):
        return None
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    w, h = x1 - x0, y1 - y0
    x0, x1, y0, y1 = x0 + w * shrink, x1 - w * shrink, y0 + h * shrink, y1 - h * shrink
    x0, y0 = max(0, int(x0)), max(0, int(y0))
    x1, y1 = min(SIZE[0], int(x1)), min(SIZE[1], int(y1))
    return (x0, y0, max(1, x1 - x0), max(1, y1 - y0)) if x1 > x0 and y1 > y0 else None


def scene_blocks(scenario_dir, scene):
    path = next(Path(scenario_dir).glob(f"*_{scene}.json"))
    data = json.loads(path.read_text())
    out = []
    for b in data["blocks"]:
        if b["from"] == b["to"] and b["state"] != "minecraft:stone" and b["from"][1] >= 4:
            out.append((tuple(b["from"]), b["state"].split(":", 1)[1]))
    return data["start"], out


def run_anim(real, ours, out, scenario_dir):
    rows = []
    print(f"{'scene':10} {'block':52} {'real mean':>12} {'ours mean':>12} {'ratio':>6} {'real step':>9} {'ours step':>9} {'best shift':>10} {'diff@0':>7} {'diff@best':>9}")
    for scene in ("a_one", "a_two", "a_three", "a_fluids"):
        start, blocks = scene_blocks(scenario_dir, scene)
        eye = np.array([start["x"], start["y"] + 1.62, start["z"]])
        frames = []
        for i in range(48):
            a, b = load(real, f"{scene}-f{i:02d}"), load(ours, f"{scene}-f{i:02d}")
            if a is None or b is None:
                break
            frames.append((a, b))
        if len(frames) < 8:
            continue
        for (x, y, z), state in blocks:
            if scene == "a_fluids" and "water[level=" not in state and "lava[level=" not in state and "seagrass" not in state and "kelp" not in state:
                continue
            box = block_box(x, y, z, eye, start["yaw"], start["pitch"])
            if box is None or box[2] < 4 or box[3] < 4:
                continue
            ra = np.array([box_mean(f[0], box) for f in frames])
            rb = np.array([box_mean(f[1], box) for f in frames])
            step_a = float(np.abs(np.diff(ra, axis=0)).max()) if len(ra) > 1 else 0.0
            step_b = float(np.abs(np.diff(rb, axis=0)).max()) if len(rb) > 1 else 0.0
            # The real client counts texture ticks from its own start: find the shift (in frames of 5
            # ticks) of our series that fits best.
            best, best_d = 0, 1e9
            n = len(ra)
            for s in range(-6, 7):
                lo, hi = max(0, -s), min(n, n - s)
                if hi - lo < 8:
                    continue
                d = float(np.abs(ra[lo:hi] - rb[lo + s:hi + s]).mean())
                if d < best_d:
                    best, best_d = s, d
            d0 = float(np.abs(ra - rb).mean())
            ma, mb = ra.mean(axis=0), rb.mean(axis=0)
            ratio = float(mb.mean() / max(ma.mean(), 1e-6))
            print(f"{scene:10} {state[:52]:52} {fmt(ma):>12} {fmt(mb):>12} {ratio:6.3f} {step_a:9.1f} {step_b:9.1f} {best:10d} {d0:7.2f} {best_d:9.2f}")
            rows.append({"scene": scene, "block": state, "box": box, "real_mean": ma.tolist(), "ours_mean": mb.tolist(),
                         "ratio": ratio, "real_step": step_a, "ours_step": step_b, "best_shift_frames": best,
                         "diff_at_0": d0, "diff_at_best": best_d})
    (out / "anim.json").write_text(json.dumps(rows, indent=1))


def top_box(x, y, z, eye, yaw, pitch, shrink=0.3):
    """The screen box of the top face of the block at (x, y, z), shrunk towards its middle."""
    pts = [project((x + dx, y + 1, z + dz), eye, yaw, pitch) for dx in (0, 1) for dz in (0, 1)]
    if any(p is None for p in pts):
        return None
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
    w, h = x1 - x0, y1 - y0
    x0, x1, y0, y1 = x0 + w * shrink, x1 - w * shrink, y0 + h * shrink, y1 - h * shrink
    if x0 < 0 or y0 < 0 or x1 > SIZE[0] or y1 > 400 or y1 - y0 < 2 or x1 - x0 < 2:
        return None
    return int(x0), int(y0), int(x1 - x0), int(y1 - y0)


def run_ramp(real, ours, out):
    """The white concrete floor of a corridor lit by one light block or by the open far end: one cell
    per light level, so the real client's brightness for every level can be read off and compared."""
    rows = []
    print(f"{'scene':18} {'view':5} {'cell z':>6} {'level':>5} {'real':>6} {'ours':>6} {'ratio':>6}")
    for scene, level_of in (("l_ramp_block", lambda z: z - 2), ("l_ramp_sky", lambda z: z - 5),
                            ("l_ramp_sky_night", lambda z: z - 5)):
        for view, pitch in (("near", 38.0), ("far", 16.0)):
            a, b = load(real, f"{scene}-{view}"), load(ours, f"{scene}-{view}")
            if a is None or b is None:
                continue
            eye = np.array([0.5, 5.62, 0.5])
            for z in range(1, 20):
                box = top_box(0, 3, z, eye, 0.0, pitch)
                level = level_of(z)
                if box is None or level < 0 or level > 15:
                    continue
                ra, rb = float(box_mean(a, box).mean()), float(box_mean(b, box).mean())
                print(f"{scene:18} {view:5} {z:6d} {level:5d} {ra:6.1f} {rb:6.1f} {rb / max(ra, 1e-6):6.3f}")
                rows.append({"scene": scene, "view": view, "z": z, "level": level, "real": ra, "ours": rb})
    (out / "ramp.json").write_text(json.dumps(rows, indent=1))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("mode", choices=["light", "weather", "anim", "ramp"])
    parser.add_argument("--real", default=str(ROOT / "oracle-compare/real"))
    parser.add_argument("--ours", default=str(ROOT / "oracle-compare/ours"))
    parser.add_argument("--out", default=str(ROOT / "oracle-compare"))
    parser.add_argument("--scenarios", default=str(ROOT / "crates/mako-difftest/scenarios/1.21.11-world-look"))
    args = parser.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    if args.mode == "light":
        run_light(args.real, args.ours, out)
    elif args.mode == "ramp":
        run_ramp(args.real, args.ours, out)
    elif args.mode == "weather":
        run_weather(args.real, args.ours, out)
    else:
        run_anim(args.real, args.ours, out, args.scenarios)


if __name__ == "__main__":
    main()
