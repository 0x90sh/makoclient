#!/usr/bin/env python3
"""Writes short one-tick-apart frame series of animated passive mobs (scenarios/1.21.11-shots-series).

Used to fit the phase of bat wings and fish tails against the real client: side view, 16 shots 1 tick apart."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/mako-difftest/scenarios/1.21.11-shots-series"
MOBS = {
    "bat_fly": ("bat", "BatFlags:0b", 3.0, 4.0, False),
    "cod": ("cod", "", 2.5, 5.0, True),
    "salmon": ("salmon", "", 2.5, 5.0, True),
    "tropical": ("tropical_fish", "Variant:65536", 2.5, 5.0, True),
}


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for key, (typ, nbt, z, y, water) in MOBS.items():
        nbt_all = "NoAI:1b,Silent:1b,Invulnerable:1b,Rotation:[90f,0f]" + ("," + nbt if nbt else "") + (",NoGravity:1b" if water else "")
        sc = {
            "name": f"series_{key}",
            "harness_tick_clock": True,
            "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0 if water else 10.0},
            "blocks": [{"from": [-16, 3, -6], "to": [16, 3, 30], "state": "minecraft:stone"},
                       {"from": [-16, 4, -1], "to": [16, 12, 30], "state": "minecraft:water" if water else "minecraft:air"}],
            "events": [{"tick": 5, "commands": ["tp @e[type=!minecraft:player] 0 -60 0",
                                                 f"summon minecraft:{typ} 0.5 {y} {z} {{{nbt_all}}}"]}],
            "cleanup": ["tp @e[type=!minecraft:player] 0 -60 0"],
            "steps": [{"ticks": 30, "keys": ""}] + [{"ticks": 1, "keys": "", "screenshot": f"t{i:02d}"} for i in range(16)],
        }
        (OUT / f"series_{key}.json").write_text(json.dumps(sc, indent=1))


if __name__ == "__main__":
    main()
