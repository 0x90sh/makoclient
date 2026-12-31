#!/usr/bin/env python3
"""Reduces oracle traces to how many particles of each class appeared, per scenario and tick.

usage: particle-counts-reduce.py TRACE_DIR -o fixture.json

Reads `added_particles` (oracle-189, `count_particles`) and `particles` (oracle-1211,
`record_particles`); a particle of the latter counts once, in the tick it was first seen in.
"""
import collections
import json
import os
import sys


def counts(trace):
    seen = set()
    out = collections.defaultdict(collections.Counter)
    for state in trace["ticks"]:
        born = list(state.get("added_particles") or [])
        for particle in state.get("particles") or []:
            if particle["uid"] not in seen:
                seen.add(particle["uid"])
                born.append(particle["class"].rsplit(".", 1)[-1])
        for name in born:
            out[str(state["tick"])][name] += 1
    return out


def main(args):
    traces, out_path = args[0], args[args.index("-o") + 1]
    fixture = {}
    for file in sorted(f for f in os.listdir(traces) if f.endswith(".json")):
        with open(os.path.join(traces, file), encoding="utf-8") as handle:
            trace = json.load(handle)
        if isinstance(trace, dict) and "ticks" in trace:
            fixture[file.removesuffix(".json")] = counts(trace)
    with open(out_path, "w", encoding="utf-8", newline="\n") as handle:
        json.dump(fixture, handle, indent=1, sort_keys=True)
        handle.write("\n")


if __name__ == "__main__":
    main(sys.argv[1:])
