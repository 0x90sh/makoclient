#!/usr/bin/env python3
"""Turns what the real client answered for every placed block (`block-place-probe.json`, written by the
1.21.11 oracle for the `1.21.11-block-place-probe` scenario) into the record
`placement_support_1211.rs` checks the client's rules against, and the client's table of the block
states that count as solid (a sign stands on them, 1) and that have a top at all (a sea pickle
stands on them, 2).

    python3 -I tools/gen-support-table.py <block-place-probe.json>
"""
import itertools
import json
import sys
from pathlib import Path

sys.path.append(str(Path(__file__).resolve().parent))
from gen_table_common import by_property  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
GROUND = ROOT / "crates/mako-physics-v774/data/ground.txt"
OUT = ROOT / "crates/mako-difftest/traces/1.21.11-block-place-probe"


def answers(line, count):
    common, rest = line.split("|", 1)
    out = [int(common)] * count
    for part in rest.split(";"):
        if part:
            code, ranges = part.split(" ")
            for one in ranges.split(","):
                first, _, last = one.partition("-")
                for index in range(int(first), int(last or first) + 1):
                    out[index] = int(code)
    return out


def ranges(ids):
    out, ids = [], list(ids)
    for _, run in itertools.groupby(enumerate(ids), lambda pair: pair[1] - pair[0]):
        run = [value for _, value in run]
        out.append(str(run[0]) if len(run) == 1 else f"{run[0]}-{run[-1]}")
    return ",".join(out)


def blocks(probe):
    """`name|property:values;...|first state id|default state id`; ids count up with the last property fastest."""
    lines, states = [], probe["states"]
    defaults = iter(probe["defaults"])
    at = 0
    while at < len(states):
        name = states[at].split("[")[0]
        end = at
        while end < len(states) and states[end].split("[")[0] == name:
            end += 1
        found = [[p.split("=") for p in s.split("[")[1][:-1].split(",")] if "[" in s else [] for s in states[at:end]]
        keys = [key for key, _ in found[0]]
        values = [list(dict.fromkeys(dict(map(tuple, s))[key] for s in found)) for key in keys]
        order = sorted(range(len(keys)), key=lambda k: next(
            (i for i, s in enumerate(found) if s[k][1] != found[0][k][1]), 0), reverse=True)
        combos = itertools.product(*[values[k] for k in order])
        for state, combo in zip(found, combos, strict=True):
            if [state[k][1] for k in order] != list(combo):
                raise SystemExit(f"{name}: states are not in product order")
        described = ";".join(f"{keys[k]}:{','.join(values[k])}" for k in order)
        lines.append(f"{name}|{described}|{at}|{next(defaults)}")
        at = end
    return lines


def main():
    probe = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    count = len(probe["states"])
    accepted = [code.split(" ")[0] == "S" for code in probe["codes"]]
    sets = {}
    for item, setups in probe["all_states"].items():
        for setup, line in setups.items():
            if setup.startswith("inside"):
                continue
            ids = [i for i, code in enumerate(answers(line, count)) if accepted[code]]
            if ids and len(ids) < count:
                sets.setdefault(ranges(ids), []).append(f"{setup}:{item}")
    lines = [f"{' '.join(where)}|{ids}" for ids, where in sets.items()]
    # Every item next to every block's default state. Items that answer alike share a number.
    rows = {}
    for group in probe["blocks"]:
        row = []
        for line in group["lines"]:
            setup, _, rest = line.partition("|")
            if not setup.startswith("inside"):
                codes = answers(rest, len(probe["defaults"]))
                ids = [i for i, code in enumerate(codes) if accepted[code]]
                row.append((setup, "*" if len(ids) == len(codes) else ranges(ids) or "-"))
        rows.setdefault(tuple(row), []).extend(group["items"].split())
    alike = {item: number for number, names in enumerate(rows.values()) for item in names}
    found = {}
    for number, row in enumerate(rows):
        for setup, ids in row:
            found.setdefault(ids, []).append(f"{setup}:{number}")
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "blocks.txt").write_text("\n".join(blocks(probe)) + "\n", newline="\n")
    (OUT / "states.txt").write_text("\n".join(lines) + "\n", newline="\n")
    (OUT / "items.txt").write_text(
        "\n".join(f"{item}|{block}|{alike[item]}" for item, block in probe["items"].items()) + "\n", newline="\n")
    (OUT / "defaults.txt").write_text(
        "\n".join(f"{' '.join(where)}|{ids}" for ids, where in found.items()) + "\n", newline="\n")
    ground = [0] * count
    for bit, item in ((1, "oak_sign"), (2, "sea_pickle")):
        for i, code in enumerate(answers(probe["all_states"][item]["below"], count)):
            ground[i] |= bit * accepted[code]
    per_block = {}
    for i, state in enumerate(probe["states"]):
        name, _, props = state.partition("[")
        per_block.setdefault(name, []).append((dict(p.split("=") for p in props.rstrip("]").split(",") if p), ground[i]))
    table = []
    for name, found_states in sorted(per_block.items()):
        described, picked = by_property(found_states)
        table.append(f"{name}|{described}|{' '.join(map(str, picked))}")
    GROUND.write_text("\n".join(table) + "\n", newline="\n")
    print(len(lines), "sets of states,", len(found), "sets of blocks,", len(rows), "kinds of items")


if __name__ == "__main__":
    main()
