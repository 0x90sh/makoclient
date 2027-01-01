#!/usr/bin/env python3
"""What a player leaves behind who breaks ice, a block that holds water or a water plant on the real 1.21.11 server.

    python3 tools/server-probe/dig_water.py --work DIR --out FILE --part wet+ice      (hands.py beside it does the rest)"""
import sys
import hands
from hands import part

FAST = "attribute Alice minecraft:block_break_speed base set 1024"
SILK = 'netherite_pickaxe[enchantments={"minecraft:silk_touch":1}]'
PLANTS = ("kelp", "kelp_plant", "seagrass", "tall_seagrass", "bubble_column")


def dig(probe, blocks, **more):
    probe.click({"blocks": blocks, "how": "hit", "keep": True, "ticks": 2, "ask": [f"execute if block 0 100 2 {b}" for b in ("air", "water[level=0]")], **more})


@part
def wet(probe):
    """One state of every block that can hold water, and the plants, dug by hand."""
    probe.ask("tick freeze", FAST)
    names = [name for name in hands.all_blocks(probe) if any("waterlogged=true" in s for s in hands.states(probe, name))]
    for mode in ("survival", "creative"):
        for name in names:
            dig(probe, {"0 0 0": f"{name}[waterlogged=true]"}, mode=mode)
        for name in PLANTS:
            dig(probe, {"0 0 0": name, "1 0 0": "water"}, mode=mode)
        for half, other in (("lower", "0 1 0"), ("upper", "0 -1 0")):
            second = "upper" if half == "lower" else "lower"
            for plant in ("tall_seagrass", "small_dripleaf"):
                given = ",waterlogged=true" if plant != "tall_seagrass" else ""
                dig(probe, {"0 0 0": f"{plant}[half={half}{given}]", other: f"{plant}[half={second}{given}]"}, mode=mode)
        dig(probe, {"0 0 0": "kelp_plant", "0 1 0": "kelp", "0 2 0": "water"}, mode=mode)
        for water in ("water", "water[level=3]", "lava"):
            dig(probe, {"0 0 0": water}, mode=mode)


@part
def ice(probe):
    probe.ask("tick freeze", FAST)
    kinds = ("ice", "frosted_ice", "packed_ice", "blue_ice")
    below = ["air", "stone", "water", "water[level=3]", "lava", "glass", "oak_leaves", "oak_slab[type=bottom]", "oak_slab[type=top]", "oak_slab[type=bottom,waterlogged=true]", "oak_fence", "ice", "torch",
             "short_grass", "kelp", "farmland", "soul_sand", "scaffolding", "snow[layers=1]", "snow[layers=8]", "powder_snow", "cobweb", "chest", "oak_trapdoor[half=top]", "ladder", "barrier", "honey_block", "azalea", "bamboo", "cactus", "white_carpet", "oak_sign", "oak_pressure_plate", "oak_door", "iron_bars", "white_bed", "pointed_dripstone", "moving_piston", "end_portal", "nether_portal", "fire", "light"]
    for kind in kinds:
        for mode in ("survival", "creative"):
            for tool in (None, "netherite_pickaxe", SILK):
                for under in below if kind == "ice" and mode == "survival" and tool is None else ("stone", "air"):
                    dig(probe, {"0 -1 0": under, "0 0 0": kind}, mode=mode, item=tool)


@part
def ice_nether(probe):
    probe.world = "minecraft:the_nether"
    probe.move(
        "execute in minecraft:the_nether run forceload add -16 -16 15 15", "execute in minecraft:the_nether run fill -12 97 -12 12 99 14 bedrock",
        "execute in minecraft:the_nether run fill -12 100 -12 12 112 14 air", "execute in minecraft:the_nether run tp Alice 0.5 100 -0.5 0 0",
        "execute in minecraft:the_nether run tp Bob 0.5 100 -5.5 0 0",
    )
    probe.ask("tick freeze", FAST)
    for block in ("ice", "oak_slab[waterlogged=true]", "kelp"):
        for mode in ("survival", "creative"):
            dig(probe, {"0 0 0": block}, mode=mode)


if __name__ == "__main__":
    sys.exit(hands.main())
