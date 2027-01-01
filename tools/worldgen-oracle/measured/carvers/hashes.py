#!/usr/bin/env python3
"""Writes hashes.txt: the SHA-256 of every table of the real server's output, of the log and of the spec.

The files themselves stay outside the repository (NOTES). A table without an entry in RUNS is an error."""
import glob, hashlib, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
NOTES = "E:/mako/notes/wave1"
TABLES = NOTES + "/sources-carvers/tables"
FIRST, SECOND, THIRD, FOURTH, FIFTH, SIXTH, SEVENTH, EIGHTH = 53181959028, 53188119580, 53188528289, 53195086421, 53197106028, 53205849163, 53209419131, 53212690013
# Beginning of the name -> run, jobs.
RUNS = {
    "c2-places": (SECOND, "places"),
    "c3-heights": (FIRST, "heights"),
    "c3-states-seed-1": (SECOND, "states-b"),
    "c3-states-seed0": (SECOND, "states-a"),
    "c3-states-seed1.": (SECOND, "states-a"),
    "c3-states-seed12345678901234567": (SECOND, "states-c"),
    "c3-states-seed2": (SECOND, "states-b"),
    "c3-states_far": (SECOND, "states_far"),
    "c4-providers": (SECOND, "providers"),
    "c5-first-marks": (FIRST, "first-1"),
    "c5-first-seen": (THIRD, "growth-s0 growth-s1"),
    "c5-growth": (THIRD, "growth-s0 growth-s1"),
    "c5-lone-sections": (FOURTH, "sections-s0"),
    "c5-reach": (FOURTH, "reach"),
    "c5-second-sections": (THIRD, "discs-s0 discs-s1"),
    "c5-turn": (FOURTH, "sections-s0 sections-s1"),
    "c6-discs.": (THIRD, "discs-s1"),
    "c6-discs-counts": (THIRD, "discs-s0 discs-s1"),
    "c6-radii": (THIRD, "discs-s0 discs-s1"),
    "c6-size-along": (FOURTH, "sections-s0 sections-s1"),
    "c7-bands": (FIFTH, "contents"),
    "c7-skin.": (SIXTH, "skin edges"),
    "c7-skin2": (SEVENTH, "skin2"),
    "k1-heights": (EIGHTH, "cave_states-s0 cave_states-s1"),
    "k2-draws": (EIGHTH, "cave_states-s0 cave_states-s1"),
    "k3-starts": (EIGHTH, "cave_states-s0 cave_states-s1"),
    "k4-first-part": (EIGHTH, "cave_states-s0 cave_states-s1"),
}


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


lines = ["# sha256  file  run of 0x90sh/makoclient  jobs"]
for path in sorted(glob.glob(TABLES + "/*")):
    name = os.path.basename(path)
    hit = [v for k, v in RUNS.items() if name.startswith(k)]
    if len(hit) != 1:
        sys.exit(f"{name}: {len(hit)} runs")
    lines.append(f"{sha(path)}  {name}  {hit[0][0]}  {hit[0][1]}")
for path in (NOTES + "/sources-carvers.md", NOTES + "/sources-carvers/spec-canyon.md"):
    lines.append(f"{sha(path)}  {os.path.basename(path)}")
with open(os.path.join(HERE, "hashes.txt"), "w", newline="\n") as f:
    f.write("\n".join(lines) + "\n")
