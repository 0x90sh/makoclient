#!/usr/bin/env python3
"""Makes the small recordings of the tests (crates/mako-difftest/traces/1.21.11-ground) out of what
ground.py wrote.

Usage: ground_pack.py OUT_OF_GROUND RUN_NUMBER DEST [--phases move merge ...] [--ticks 60] [--quiet]

Numbers are raw f64 bits in hex. A `path` names the tick and the place wherever the item was not where
it had been the tick before; tick 1 is after the item's first tick. `said` are the packets about it:
the ticks it had lived, the packet and its body without the entity id.
"""

import argparse
import gzip
import json
import os
import struct

KINDS = {0x23: "sync", 0x33: "move", 0x63: "motion", 0x61: "data", 0x4B: "gone"}


def bits(value):
    return struct.pack(">d", value).hex().lstrip("0") or "0"


def varint(body, at=0):
    value = shift = 0
    while True:
        byte = body[at]
        value |= (byte & 0x7F) << shift
        at, shift = at + 1, shift + 7
        if byte < 0x80:
            return value, at


def boxes(blocks):
    """Rows along x, so that a pool is not a thousand entries."""
    rows = {}
    for x, y, z, state in sorted(blocks, key=lambda b: (b[3], b[1], b[2], b[0])):
        known = rows.setdefault(state, [])
        if known and known[-1][1:3] == [y, z] and known[-1][3] == x - 1:
            known[-1][3] = x
        else:
            known.append([x, y, z, x])
    return rows


def pack(folder, name, run, until, quiet):
    def read(ending):
        with gzip.open(os.path.join(folder, f"{name}.{ending}.json.gz"), "rt") as f:
            return json.load(f)

    with open(os.path.join(folder, f"{name}.scene.json")) as f:
        scene = json.load(f)
    seen, numbers = {}, {}
    for tick, items in read("items"):
        for item in items:
            if "Tags" not in item:
                continue
            tag = item["Tags"][0]
            seen.setdefault(tag, {})[tick] = item
            numbers[struct.pack(">4i", *item["UUID"])] = tag
    ids, said, born = {}, {}, {}
    for tick, packet, body in read("packets"):
        body = bytes.fromhex(body)
        if packet == 0x01:
            number, at = varint(body)
            tag = numbers.get(body[at:at + 16])
            if tag:
                ids[number], born[tag] = tag, tick
        elif packet == 0x4B:
            count, at = varint(body)
            for _ in range(count):
                number, at = varint(body, at)
                if number in ids:
                    said.setdefault(ids[number], []).append([tick, "gone", ""])
        elif packet in KINDS:
            number, at = varint(body)
            if number in ids:
                said.setdefault(ids[number], []).append([tick, KINDS[packet], body[at:].hex()])
    back = {tag: number for number, tag in ids.items()}
    out = []
    for note in scene["items"]:
        tag = note["tag"]
        if tag not in back:
            continue
        ticks = seen[tag]
        start = born[tag]
        item = {"label": note["label"], "id": back[tag], "born": start, "item": note["item"], "count": note["count"],
                "place": [bits(v) for v in note["place"]], "motion": [bits(v) for v in note["motion"]],
                "extra": note["extra"], "last": max(ticks) - start, "path": [], "counts": [], "health": []}
        before = note["place"]
        count, health = note["count"], None
        for tick in sorted(ticks):
            now = ticks[tick]
            if now["Pos"] != before:
                item["path"].append([tick - start, *map(bits, now["Pos"])])
                before = now["Pos"]
            if now["Item"]["count"] != count:
                count = now["Item"]["count"]
                item["counts"].append([tick - start, count, now["Age"], now["PickupDelay"]])
            if (now["Health"], now["Fire"] > 0) != health:
                health = (now["Health"], now["Fire"] > 0)
                item["health"].append([tick - start, now["Health"], now["Fire"]])
        item["said"] = [[tick - start, kind, body] for tick, kind, body in said.get(tag, [])]
        out.append(item)
    ticks = max(max(t) for t in seen.values())
    for item in out:
        for key in ("path", "counts", "health", "said"):
            item[key] = [entry for entry in item[key] if entry[0] <= until]
        if quiet:
            del item["said"]
    return {"run": run, "ticks": min(ticks, until), "blocks": boxes(read("blocks")), "items": out}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("folder")
    parser.add_argument("run", type=int)
    parser.add_argument("dest")
    parser.add_argument("--phases", nargs="*", default=["move"])
    parser.add_argument("--ticks", type=int, default=100000, help="leave out what comes later")
    parser.add_argument("--quiet", action="store_true", help="leave out the packets")
    args = parser.parse_args()
    os.makedirs(args.dest, exist_ok=True)
    for name in args.phases:
        recording = pack(args.folder, name, args.run, args.ticks, args.quiet)
        # One item a line: a change of the scene shows which one it was.
        lines = ",\n".join(json.dumps(item, separators=(",", ":")) for item in recording.pop("items"))
        head = json.dumps(recording, separators=(",", ":"))[:-1]
        with open(os.path.join(args.dest, name + ".json"), "w", newline="\n") as f:
            f.write(f'{head},"items":[\n{lines}\n]}}\n')


if __name__ == "__main__":
    main()
