#!/usr/bin/env python3
"""Turns the real client's outline shape of every block state (`block-probe.json`, written by the
1.21.11 oracle for the `1.21.11-entity-use-probe` scenario) into the client's table and a sample
record for `outlines_1211.rs`.

    python3 -I tools/gen-outline-table.py <block-probe.json>
"""
import itertools
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "crates/mako-physics-v774/data/outlines.txt"
SAMPLE = ROOT / "crates/mako-difftest/traces/1.21.11-block-probe/outlines.txt"
SAMPLE_EVERY = 17


def boxes(shape, offsets_blocks):
    parsed = [[float(v) for v in box.split(",")] for box in shape.split(";")[:-1]]
    back = [0.0, 0.0, 0.0]
    if offsets_blocks and parsed:
        # The probe took the block's offset off the shape. A shape that is now off centre by a
        # quarter never had it: grasses, roots and tall plants keep their outline still.
        centre = (min(b[0] for b in parsed) + max(b[3] for b in parsed)) / 2
        if abs(centre - 0.75) < 1e-6:
            down = min(b[1] for b in parsed) if min(b[1] for b in parsed) <= 0.2 + 1e-6 else 0.0
            if offsets_blocks == "hanging_roots":
                down = 0.0
            back = [0.25, down, 0.25]
    return ";".join(
        ",".join(f"{round(v - back[i % 3], 9):g}" for i, v in enumerate(box)) for box in parsed
    )


def main():
    probe = json.loads(Path(sys.argv[1]).read_text())
    offsets = {name.removeprefix("minecraft:") for name in probe["offsets"]}
    shapes, seen_shapes = [], {}
    blocks, ids = {}, {}
    for line in probe["states"]:
        state, shape, _, _, _, text = line.split(" ", 5)
        name, props = re.match(r"Block\{minecraft:([a-z0-9_]+)\}(?:\[(.*)\])?$", text).groups()
        props = dict(p.split("=") for p in props.split(",")) if props else {}
        fixed = boxes(probe["shapes"][int(shape)], name if name in offsets else None)
        shape = seen_shapes.setdefault(fixed, len(seen_shapes))
        if shape == len(shapes):
            shapes.append(fixed)
        blocks.setdefault(name, []).append((props, shape))
        ids[int(state)] = (name, props, int(shape))

    used, lines = {}, []
    for name, states in sorted(blocks.items()):
        keys = sorted(states[0][0])
        for key in list(keys):
            rest = [k for k in keys if k != key]
            seen = {}
            if all(seen.setdefault(tuple(p[k] for k in rest), s) == s for p, s in states):
                keys = rest
        values = [sorted({p[k] for p, _ in states}) for k in keys]
        lookup = {tuple(p[k] for k in keys): s for p, s in states}
        picked = [used.setdefault(shapes[lookup[combo]], len(used)) for combo in itertools.product(*values)]
        described = ";".join(f"{k}:{','.join(v)}" for k, v in zip(keys, values))
        lines.append(f"{name}|{described}|{' '.join(map(str, picked))}")

    header = [f"={shape}" for shape in used]
    TABLE.parent.mkdir(parents=True, exist_ok=True)
    TABLE.write_text("\n".join(header + lines) + "\n")

    sample = []
    for state in sorted(ids)[::SAMPLE_EVERY]:
        name, props, shape = ids[state]
        described = ",".join(f"{k}={v}" for k, v in sorted(props.items()))
        sample.append(f"{name}|{described}|{shapes[shape]}")
    SAMPLE.parent.mkdir(parents=True, exist_ok=True)
    SAMPLE.write_text("\n".join(sample) + "\n")
    print(len(lines), "blocks,", len(used), "shapes,", len(sample), "sampled states")


if __name__ == "__main__":
    main()
