#!/usr/bin/env python3
"""Turns what the real client answered for every placed block (`block-place-probe.json`, written by the
1.21.11 oracle for the `1.21.11-block-place-probe` scenario) into the record
`placement_support_1211.rs` checks the client's rules against, and the client's table of the block
states that count as solid (a sign stands on them, 1), that have a top at all (a sea pickle stands
on them, 2) and that are opaque cubes (a mushroom stands on them in the dark, 4). The second file is
the record of `1.21.11-block-place-probe-dark`.

    python3 -I tools/gen-support-table.py <block-place-probe.json> <dark block-place-probe.json>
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


def placed(probe, item, setup):
    """The states next to which the item is placed."""
    line = probe["all_states"][item][setup]
    codes = probe["codes"]
    return [i for i, code in enumerate(answers(line, len(probe["states"]))) if codes[code].split(" ")[0] == "S"]


def write_looks(probe):
    """What each kind of block turns into for many view angles: the answers, numbered, then for each
    kind its items and one line per scene and clicked face."""
    looks = probe["looks"]
    numbers, lines = {}, []

    def renumbered(line):
        common, rest = line.split("|", 1)
        parts = [part.split(" ") for part in rest.split(";") if part]
        number = [numbers.setdefault(int(code), len(numbers)) for code in (common, *(code for code, _ in parts))]
        return f"{number[0]}|" + ";".join(f"{n} {where}" for n, (_, where) in zip(number[1:], parts))

    for group in looks["groups"]:
        lines.append("@" + group["items"])
        lines += [f"{scene}|{renumbered(row)}" for scene, _, row in (line.partition("|") for line in group["lines"])]
        fine = looks["fine"][group["items"].split()[0]]
        lines += [f"{scene}|{renumbered(row)}" for scene, row in fine.items()]
    answers_text = [f"={probe['codes'][code]}" for code in numbers]
    (OUT / "looks.txt").write_text("\n".join(answers_text + lines) + "\n", newline="\n")


JOINING = ("oak_fence", "nether_brick_fence", "iron_bars")


def write_joins(probe):
    """For a fence of either kind and for bars: the states north of them they reach to, and the items
    that make them reach south when placed there."""
    codes, count = probe["codes"], len(probe["states"])
    names = [state.split("[")[0] for state in probe["states"]]
    lines = []
    for kind in JOINING:
        row = answers(probe["all_states"][kind]["north"], count)
        reached = [i for i, code in enumerate(row) if " t:*[east=false,north=true" in codes[code]]
        place = [names[default] for default in probe["defaults"]].index(kind)
        items = []
        for group in probe["blocks"]:
            line = next(line for line in group["lines"] if line.startswith("north|"))
            answer = codes[answers(line.partition("|")[2], len(probe["defaults"]))[place]]
            if " n:[" in answer and "south=true" in answer.split(" n:[")[1]:
                items += group["items"].split()
        lines += [f"{kind}|reaches|{ranges(reached)}", f"{kind}|reached by|{' '.join(items)}"]
    (OUT / "joins.txt").write_text("\n".join(lines) + "\n", newline="\n")


def main():
    probe, dark = (json.loads(Path(path).read_text(encoding="utf-8")) for path in sys.argv[1:3])
    count = len(probe["states"])
    if dark["states"] != probe["states"]:
        raise SystemExit("the two records are not of the same game")
    accepted = [code.split(" ")[0] == "S" for code in probe["codes"]]
    sets = {}
    for record, suffix in ((probe, ""), (dark, "_dark")):
        for item, setups in record["all_states"].items():
            for setup in setups:
                if setup.startswith("inside"):
                    continue
                ids = placed(record, item, setup)
                if ids and len(ids) < count:
                    sets.setdefault(ranges(ids), []).append(f"{setup}{suffix}:{item}")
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
    write_looks(probe)
    write_joins(probe)
    ground = [0] * count
    for bit, record, item in ((1, probe, "oak_sign"), (2, probe, "sea_pickle"), (4, dark, "brown_mushroom")):
        for i in placed(record, item, "below"):
            ground[i] |= bit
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
