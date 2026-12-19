#!/usr/bin/env python3
"""Writes the close-up passive mob scenarios (scenarios/1.21.11-shots-passive3).

One mob in the middle of the frame, front / side / back. Table is also read by tools/oracle-compare.py.
Entry: key -> (summon type, nbt, distance z, wait ticks, width, height)."""
import json
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/mako-difftest/scenarios/1.21.11-shots-passive3"
SADDLE = 'equipment:{saddle:{id:"minecraft:saddle",count:1}}'
V = '{id:"minecraft:villager",NoAI:1b,Silent:1b,Invulnerable:1b}'
Z = '{id:"minecraft:zombie",NoAI:1b,Silent:1b,Invulnerable:1b}'

GROUPS = {
    "pose": {
        "wolf_sit": ("wolf", "Sitting:1b", 3.0, 30, 0.6, 0.85),
        "cat_sit": ("cat", "Sitting:1b", 3.0, 30, 0.6, 0.7),
        "fox_sit": ("fox", "Sitting:1b", 3.0, 30, 0.6, 0.7),
        "fox_sleep": ("fox", "Sleeping:1b", 3.0, 30, 0.6, 0.7),
        "parrot_sit": ("parrot", "Sitting:1b", 3.0, 30, 0.5, 0.9),
        "camel_sit": ("camel", "LastPoseTick:-1L", 6.0, 90, 1.7, 2.4),
        "bat_hang": ("bat", "BatFlags:1b", 3.0, 30, 0.5, 0.9),
        "bat_fly": ("bat", "BatFlags:0b", 3.0, 30, 0.5, 0.9),
    },
    "shape": {
        "goat": ("goat", "", 5.0, 100, 0.9, 1.3),
        "goat_no_left": ("goat", "HasLeftHorn:0b", 5.0, 100, 0.9, 1.3),
        "goat_no_right": ("goat", "HasRightHorn:0b", 5.0, 100, 0.9, 1.3),
        "goat_scream": ("goat", "IsScreamingGoat:1b", 5.0, 100, 0.9, 1.3),
        "sniffer": ("sniffer", "", 6.0, 100, 1.9, 1.75),
        "mooshroom": ("mooshroom", "", 4.0, 100, 0.9, 1.4),
        "mooshroom_brown": ("mooshroom", 'Type:"brown"', 4.0, 100, 0.9, 1.4),
        "armadillo": ("armadillo", "", 4.5, 100, 0.7, 0.65),
        "armadillo_rolled": ("armadillo", 'state:"scared"', 4.5, 100, 0.7, 0.65),
        "frog": ("frog", "", 2.5, 100, 0.5, 0.5),
        "allay": ("allay", "", 3.0, 100, 0.35, 0.6),
        "snow_golem": ("snow_golem", "", 3.5, 100, 0.7, 1.9),
        "snow_golem_bare": ("snow_golem", "Pumpkin:0b", 3.5, 100, 0.7, 1.9),
    },
    "fish": {
        "tadpole": ("tadpole", "", 2.5, 30, 0.4, 0.3),
        "cod": ("cod", "", 2.5, 30, 0.5, 0.3),
        "salmon": ("salmon", "", 2.5, 30, 0.7, 0.4),
        "pufferfish": ("pufferfish", "PuffState:2", 2.5, 30, 0.7, 0.7),
        "tropical": ("tropical_fish", "Variant:65536", 2.5, 30, 0.5, 0.4),
    },
    "riders": {
        "horse_rider": ("horse", SADDLE + ",Passengers:[" + V + "]", 6.0, 60, 1.4, 3.0),
        "pig_rider": ("pig", SADDLE + ",Passengers:[" + Z + "]", 5.0, 60, 0.9, 2.0),
        "camel_rider": ("camel", SADDLE + ",Passengers:[" + V + "]", 7.0, 60, 1.7, 3.5),
        "strider_rider": ("strider", SADDLE + ",Passengers:[" + Z + "]", 5.0, 60, 0.9, 3.0),
    },
}
WATER = {"fish"}
BRAIN = {"goat", "armadillo", "sniffer", "frog", "allay"}
VIEWS = (("front", 180), ("side", 90), ("back", 0))


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for group, mobs in GROUPS.items():
        events, steps, tick = [], [{"ticks": 40, "keys": ""}], 40
        for key, (typ, nbt, z, wait, _w, _h) in mobs.items():
            for view, rot in VIEWS:
                y = 5.0 if group in WATER else (6.0 if key.startswith("bat") else 4)
                n = f"NoAI:1b,Silent:1b,Invulnerable:1b,Rotation:[{rot}f,0f]" + ("," + nbt if nbt else "")
                events.append({"tick": tick, "commands": [
                    "tp @e[type=!minecraft:player] 0 -60 0",
                    f"summon minecraft:{typ} 0.5 {y} {z} {{{n + (',NoGravity:1b' if group in WATER or typ == 'bat' else '')}}}"]})
                if typ in BRAIN:
                    # Brain mobs ignore the Rotation tag at spawn; turn them with a teleport after it.
                    events.append({"tick": tick + 3, "commands": [
                        f"tp @e[type=minecraft:{typ},x=0.5,y={y},z={z},distance=..2] 0.5 {y} {z} {rot} 0"]})
                tick += wait
                steps.append({"ticks": wait, "keys": "", "screenshot": f"{key}_{view}"})
        sc = {"name": f"p3_{group}", "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0 if group in WATER else 10.0},
              "entity_state": True,
              "blocks": [{"from": [-16, 3, -6], "to": [16, 3, 30], "state": "minecraft:stone"}]
              # The real client keeps the blocks of earlier scenarios, so the water of the fish scene is cleared.
              + [{"from": [-16, 4, -1], "to": [16, 12, 30],
                  "state": "minecraft:water" if group in WATER else "minecraft:air"}],
              "cleanup": ["tp @e[type=!minecraft:player] 0 -60 0"], "events": events, "steps": steps}
        (OUT / f"p3_{group}.json").write_text(json.dumps(sc, indent=1))


if __name__ == "__main__":
    main()
