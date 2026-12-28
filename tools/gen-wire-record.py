#!/usr/bin/env python3
"""Turns the `wire` and `chorus` answers of `block-place-probe.json` (the 1.21.11 oracle, scenario
`1.21.11-placement-wire`) into the record `placement_wire_1211.rs` checks.

    python3 -I tools/gen-wire-record.py <block-place-probe.json>
"""
import itertools
import json
import sys
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "crates/mako-difftest/traces/1.21.11-placement-wire"
ACROSS = {"north": ("east", "west"), "south": ("east", "west"), "east": ("north", "south"), "west": ("north", "south")}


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
    out = []
    for _, run in itertools.groupby(enumerate(ids), lambda pair: pair[1] - pair[0]):
        run = [value for _, value in run]
        out.append(str(run[0]) if len(run) == 1 else f"{run[0]}-{run[-1]}")
    return ",".join(out)


def reaches(answer, side):
    wire = next(part for part in answer.split(" ") if part.startswith("t:"))
    sides = dict(pair.split("=") for pair in wire.split("[")[1].rstrip("]").split(","))
    return all(sides[other] == "none" for other in ACROSS[side])


def main():
    probe = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    codes, count = probe["codes"], len(probe["states"])
    OUT.mkdir(parents=True, exist_ok=True)
    wire = [
        f"{side} {ranges([i for i, code in enumerate(answers(line, count)) if reaches(codes[code], side)])}"
        for side, line in probe["wire"].items()
    ]
    chorus = []
    for line in probe["chorus"]:
        around, answer = line.split("|", 1)
        chorus.append(f"{around} {int(' t:' in answer)}")
    for name, lines in (("wire.txt", wire), ("chorus.txt", chorus)):
        (OUT / name).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


main()
