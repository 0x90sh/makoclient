#!/usr/bin/env python3
"""Turns what the real client did on a right click on every block (`block-use-probe.json`, written
by the 1.21.11 oracle for the `1.21.11-block-use-probe` scenario) into the client's table of the
clicks the block or the held item takes, so nothing is placed, and into the test's record of what
such a click changes on the client at once. `block-probe.json` names the states.

    python3 -I tools/gen-click-table.py <block-use-probe.json> <block-probe.json>
"""
import json
import re
import sys
from pathlib import Path

sys.path.append(str(Path(__file__).resolve().parent))
from gen_table_common import by_property  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "crates/mako-physics-v774/data/clicks.txt"
CHANGES = ROOT / "crates/mako-difftest/traces/1.21.11-block-probe/changes.txt"
SAMPLE = ROOT / "crates/mako-difftest/traces/1.21.11-block-probe/clicks.txt"
SAMPLE_EVERY = 997
# S: the client swings. C: consumed. V: the server swings.
TAKEN = {"S": "S", "C": "C", "SS": "V"}


def codes(line, count):
    state, face, common, rest = line.split("|", 3)
    out = [common] * count
    for part in rest.split(";"):
        if part:
            code, indices = part.split(" ")
            for index in indices.split(","):
                out[int(index)] = code
    return int(state), face, out


def changes(names, props, replaceable, items, few, defaults, by_state):
    """What a click turns a block into: "items|change|blocks" lines for `clicks_1211`. `*` is any
    item. A change is `>name` for another block or `property:from>to`, where `*` is any value."""
    axes = [item for item in items if item.endswith("_axe")]
    found = {}

    def add(state, item, code):
        match = re.match(r"(?:SS|S|C)t(\d+)$", code)
        # One more of the same block is a placement. Gates turn by the player's look and cakes are
        # eaten by hunger (`click_changes.rs`), wire goes by what is around it, and a sculk vein is
        # replaced.
        name = names[state]
        if not match or name in ("cake", "redstone_wire", "sculk_vein", item):
            return
        new = int(match.group(1))
        if replaceable[state] and names[new] != name:
            return
        old, now = props[state], props[new]
        if names[new] != name:
            if any(now.get(key, value) != value for key, value in old.items()):
                raise SystemExit(f"{name} loses {old} for {now}")
            change = f">{names[new]}"
        else:
            turned = [
                (key, old[key], now[key])
                for key in sorted(old)
                if old[key] != now[key] and not (key == "facing" and name.endswith("_gate"))
            ]
            change = tuple(turned)
        found.setdefault((name, item), set()).add(change)

    for state, row in by_state.items():
        for item, code in zip(few, row):
            add(state, item, code)
    for name, (state, row) in defaults.items():
        for item, code in zip(items, row):
            # What acts like the stick is in the states above.
            if item not in few and item not in axes and code != row[items.index("stick")]:
                add(state, item, code)

    by_item = {}
    for (name, item), all_of in found.items():
        described = set()
        for change in all_of:
            if isinstance(change, str):
                described.add(change)
                continue
            # The probe's comparator had no signal, so its output went out as well.
            change = tuple(c for c in change if not (name == "comparator" and c[0] == "powered"))
            for key, _, to in change:
                froms = {k[1] for c in all_of if not isinstance(c, str) for k in c if k[0] == key and k[2] == to}
                if len(froms) > 4:
                    change = tuple((k, "*" if k == key else f, t) for k, f, t in change)
            described.add(",".join(f"{k}:{f}>{t}" for k, f, t in change))
        # The change with the most conditions comes first.
        for change in sorted(described, key=lambda c: (-c.count(","), c)):
            by_item.setdefault((name, change), []).append("*_axe" if item == "iron_axe" else item)

    grouped = {}
    for (name, change), taken in by_item.items():
        # A click with a stick stands for every item that does nothing of its own.
        taken = [i for i in taken if i in ("", "stick")] if "stick" in taken else taken
        described = "*" if "stick" in taken else " ".join(i or "-" for i in taken)
        grouped.setdefault((described, change), []).append(name)
    return [
        f"{taken}|{change}|{' '.join(sorted(blocks))}"
        for (taken, change), blocks in sorted(
            grouped.items(), key=lambda g: (g[0][0] == "*", -g[0][1].count(","), g[0])
        )
    ]


def ranges(indices):
    out, start = [], None
    for at, index in enumerate(indices):
        start = index if start is None else start
        if at + 1 == len(indices) or indices[at + 1] != index + 1:
            out.append(str(start) if start == index else f"{start}-{index}")
            start = None
    return ",".join(out)


def main():
    use = json.loads(Path(sys.argv[1]).read_text())
    probe = json.loads(Path(sys.argv[2]).read_text())
    items, few = use["items"], use["few"]
    names, props, replaceable = {}, {}, {}
    for line in probe["states"]:
        state, _, _, _, replace, text = line.split(" ", 5)
        name, text = re.match(r"Block\{minecraft:([a-z0-9_]+)\}(?:\[(.*)\])?$", text).groups()
        names[int(state)] = name
        props[int(state)] = dict(p.split("=") for p in text.split(",")) if text else {}
        replaceable[int(state)] = replace == "1"

    def taken(state, item, code):
        match = re.match(r"(SS|S|C)(?:t(\d+))?$", code)
        if not match:
            return ""
        kind, after = match.groups()
        if after is not None:
            name, new = names[state], names[int(after)]
            placed = replaceable[state] and new != name
            merged = item == name and new == name and (name == "snow" or name.endswith("_slab"))
            if placed or merged:
                return ""
        return TAKEN[kind]

    defaults, default_codes = {}, {}
    for line in use["blocks"]:
        state, face, row = codes(line, len(items))
        if face == "north":
            defaults[names[state]] = (state, [taken(state, items[i], c) for i, c in enumerate(row)])
            default_codes[names[state]] = (state, row)

    few_index = [items.index(name) if name else 0 for name in few]
    stick = few.index("stick")
    by_state, state_codes = {}, {}
    for line in use["states"]:
        state, _, row = codes(line, len(few))
        state_codes[state] = row
        by_state[state] = [taken(state, few[i], c) for i, c in enumerate(row)]

    maps, per_block = {}, {}
    for state, row in sorted(by_state.items()):
        name = names[state]
        base_state, base = defaults[name]
        first = by_state[base_state]
        full = list(base)
        # An item outside the few follows the stick where the stick's answer changed.
        if row[stick] != first[stick]:
            full = [row[stick] if kind == first[stick] else kind for kind in full]
        for at, index in enumerate(few_index):
            if row[at] != first[at]:
                full[index] = row[at]
        # The eye is none of the few. A frame that has one takes no second
        # (`1.21.11-use-map-eye/e08_frame`).
        if name == "end_portal_frame" and props[state]["eye"] == "true":
            full[items.index("ender_eye")] = ""
        described = " ".join(
            f"{kind}{ranges([i for i, k in enumerate(full) if k == kind])}"
            for kind in "SCV"
            if kind in full
        )
        number = maps.setdefault(described, len(maps))
        per_block.setdefault(name, []).append((props[state], number))

    lines = [" ".join(name or "-" for name in items)]
    lines += [f"={described}" for described in maps]
    for name, states in sorted(per_block.items()):
        described, picked = by_property(states)
        lines.append(f"{name}|{described}|{' '.join(map(str, picked))}")
    TABLE.write_text("\n".join(lines) + "\n")
    turned = changes(names, props, replaceable, items, few, default_codes, state_codes)
    CHANGES.write_text("\n".join(turned) + "\n")

    sample = []
    for state in sorted(by_state)[::SAMPLE_EVERY]:
        for at, item in enumerate(few):
            described = ",".join(f"{k}={v}" for k, v in sorted(props[state].items()))
            sample.append(f"{names[state]}|{described}|{item or '-'}|{by_state[state][at]}")
    SAMPLE.write_text("\n".join(sample) + "\n")
    print(len(per_block), "blocks,", len(maps), "maps,", len(sample), "sampled clicks")


if __name__ == "__main__":
    main()
