"""Turns what the real client answered for blocks that take their state from their neighbours
(`block-place-around.json`, written by the 1.21.11 oracle for the `1.21.11-block-place-around`
scenario) into the client's table and the record of `placed_around_1211.rs`.

    python3 -I tools/gen-around-record.py <block-place-around.json>
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "crates/mako-integrated-server/src/v774/around.txt"
RECORD = ROOT / "crates/mako-difftest/traces/1.21.11-block-place-around/answers.txt"

DIRECTIONS = ("down", "up", "north", "south", "west", "east")
SIDES = ("north", "east", "south", "west")
HANDLED = re.compile(r"(_wall|^tripwire|^pale_moss_carpet|^note_block|^grass_block|^podzol|^mycelium|chest)(\[|$)")


def answers(line, count):
    common, rest = line.split("|", 1)
    out = [int(common)] * count
    for part in rest.split(";"):
        if not part:
            continue
        code, where = part.split(" ")
        for piece in where.split(","):
            first, _, last = piece.partition("-")
            for i in range(int(first), int(last or first) + 1):
                out[i] = int(code)
    return out


def ranges(ids):
    out = []
    for i in sorted(ids):
        if out and out[-1][1] == i - 1:
            out[-1][1] = i
        else:
            out.append([i, i])
    return ",".join(str(a) if a == b else f"{a}-{b}" for a, b in out)


def target(code):
    found = re.search(r" t:\*?\[([^\]]*)\]", code)
    return dict(pair.split("=") for pair in found.group(1).split(",")) if found else {}


def table(record):
    states, codes = record["states"], record["codes"]
    count = len(states)
    sweeps = {name: [codes[c] for c in answers(line, count)] for name, line in record["sweeps"].items()}
    lines = []

    walls = {}
    for i in range(count):
        line, all_four = target(sweeps["wall_under_ns"][i]), target(sweeps["wall_under_nsew"][i])
        cover = [all_four[side] == "tall" for side in SIDES]
        pair = (cover[0] and cover[2]) or (cover[1] and cover[3])
        bits = sum(1 << at for at, covered in enumerate(cover) if covered)
        bits |= (pair and all_four["up"] == "true") << 4
        bits |= (pair or line["up"] == "true") << 5
        if bits:
            walls.setdefault(bits, []).append(i)
    lines += [f"wall {bits} {ranges(ids)}" for bits, ids in sorted(walls.items())]

    notes = {}
    for i, code in enumerate(sweeps["note_block_below"]):
        instrument = target(code)["instrument"]
        if instrument != "harp":
            notes.setdefault(instrument, []).append(i)
    lines += [f"note {instrument} {ranges(ids)}" for instrument, ids in sorted(notes.items())]

    def lit(name):
        return {i for i, code in enumerate(sweeps[name]) if " t:*[lit=true]" in code}

    weak = {}
    for at, side in enumerate(DIRECTIONS):
        for i in lit(f"lamp_{side}"):
            weak[i] = weak.get(i, 0) | 1 << at
    strong = {}
    for at, beyond in enumerate(DIRECTIONS):
        for side in DIRECTIONS:
            name = f"lamp_through_{side}_{beyond}"
            if name in sweeps:
                for i in lit(name):
                    strong[i] = strong.get(i, 0) | 1 << at
    for kind, masks in (("weak", weak), ("strong", strong)):
        by_mask = {}
        for i, mask in masks.items():
            by_mask.setdefault(mask, []).append(i)
        lines += [f"{kind} {mask} {ranges(ids)}" for mask, ids in sorted(by_mask.items())]
    conductors = lit("lamp_conductor") - {i for i, mask in weak.items() if mask & 1 << DIRECTIONS.index("north")}
    lines.append(f"conductor 0 {ranges(conductors)}")
    return lines


def kept_parts(code, before):
    """The answer without the neighbours that other records cover."""
    out = []
    for at, part in enumerate(code.split(" ")):
        cell = part.partition(":")[0]
        if at == 0 or cell == "t" or HANDLED.search(before.get(cell, "")):
            out.append(part)
    return " ".join(out)


def varied(name):
    """The described cell that takes every state in a sweep, if it is one."""
    if name.startswith("wall_under_") or name.endswith("_above"):
        return "u"
    if name.endswith("_below"):
        return "d"
    if name == "lamp_conductor" or name.startswith("powered_"):
        return "n"
    sides = [part for part in name.split("_") if part in DIRECTIONS]
    return sides[0][0] if len(sides) == 1 else None


def packed(row, numbers):
    """"name|common|answer index-index,index;answer index" for a list of answers."""
    by_answer = {}
    for i, code in enumerate(row):
        by_answer.setdefault(numbers.setdefault(code, len(numbers)), []).append(i)
    common = max(by_answer, key=lambda n: len(by_answer[n]))
    rest = "".join(f"{n} {ranges(ids)};" for n, ids in by_answer.items() if n != common)
    return f"{common}|{rest}"


def record_lines(record):
    states, codes = record["states"], record["codes"]
    count = len(states)
    numbers, lines = {}, []
    for name, line in record["sweeps"].items():
        row = []
        for i, code in enumerate(answers(line, count)):
            before = {varied(name): states[i]}
            row.append(kept_parts(codes[code], before))
        lines.append(f"sweep|{name}|{packed(row, numbers)}")
    presets = {
        "wall_beside": "n", "wall_under": "d", "tripwire_beside": "n", "pale_moss_carpet_beside": "n",
        "note_block_under": "d", "grass_block_under": "d", "podzol_under": "d", "mycelium_under": "d",
    }
    items = record["items"]
    lines.append("items|" + ";".join(items))
    for name, line in record["kept"].items():
        block = name.removesuffix("_beside").removesuffix("_under")
        block = "cobblestone_wall" if block == "wall" else block
        row = [kept_parts(codes[c], {presets[name]: block}) for c in answers(line, len(items))]
        lines.append(f"kept|{name}|{packed(row, numbers)}")
    return [f"={code}" for code in numbers] + lines


def main():
    record = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    for path, lines in ((TABLE, table(record)), (RECORD, record_lines(record))):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(lines) + "\n", newline="\n")


main()
