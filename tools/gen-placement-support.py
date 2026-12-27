#!/usr/bin/env python3
"""Writes the support scenarios for the 1.21.11 oracle (crates/mako-difftest/scenarios/1.21.11-placement-support).

Each scenario stands the player between a ring of blocks and clicks every one of them once with a
block that may or may not stay there. The rules come from the block place probe
(`1.21.11-block-place-probe`); these real clicks show the packets, the swing and what the client
puts into its world.

    python3 -I tools/gen-placement-support.py [outdir]
"""
import json
import math
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EYE = (0.5, 4.0 + 1.62, 0.5)
REACH = 4.95
RING = [(0, 3), (3, 3), (-3, 3), (3, 0), (-3, 0), (0, -3), (3, -3), (-3, -3), (-1, -1), (1, -1), (-1, 1), (1, 1)]
SIDES = {"north": (0, 0, -1), "south": (0, 0, 1), "west": (-1, 0, 0), "east": (1, 0, 0)}


def shapes():
    boxes, blocks = [], {}
    for line in (ROOT / "crates/mako-physics-v774/data/outlines.txt").read_text().splitlines():
        if line.startswith("="):
            boxes.append([tuple(map(float, b.split(","))) for b in line[1:].split(";") if b])
        else:
            name, props, values = line.split("|")
            props = [(p.split(":")[0], p.split(":")[1].split(",")) for p in props.split(";") if p]
            blocks[name] = (props, [int(v) for v in values.split(" ")])
    return boxes, blocks


BOXES, BLOCKS = shapes()
DEFAULTS = {"type": "bottom", "half": "bottom", "waterlogged": "false", "open": "false", "powered": "false",
            "facing": "north", "axis": "y", "shape": "straight", "hanging": "false", "layers": "1", "face": "wall"}


def outline(state):
    name, _, rest = state.partition("[")
    given = dict(p.split("=") for p in rest.rstrip("]").split(",") if p)
    props, values = BLOCKS[name]
    index = 0
    for key, options in props:
        value = given.get(key, DEFAULTS.get(key))
        index = index * len(options) + (options.index(value) if value in options else 0)
    return BOXES[values[index]] or [(0, 0, 0, 1, 1, 1)]


def aim(point, sneak=False):
    eye = (EYE[0], 4.0 + 1.27, EYE[2]) if sneak else EYE
    d = [point[i] - eye[i] for i in range(3)]
    n = math.sqrt(sum(v * v for v in d))
    if n > REACH:
        raise SystemExit(f"{point} is {n:.2f} away")
    return round(math.degrees(math.atan2(-d[0], d[2])), 4), round(-math.degrees(math.asin(d[1] / n)), 4)


def middle(state, face):
    """The middle of the box that reaches farthest towards the face."""
    axis = {"up": 1, "down": 1, "north": 2, "south": 2, "west": 0, "east": 0}[face]
    high = face in ("up", "south", "east")
    box = max(outline(state), key=lambda b: b[axis + 3] if high else -b[axis])
    point = [(box[i] + box[i + 3]) / 2 for i in range(3)]
    point[axis] = box[axis + 3] if high else box[axis]
    return point


def full(state):
    return state if state.startswith("minecraft:") else "minecraft:" + state


def scene(name, where, clicks, commands=(), blocks=(), sneak=False):
    """A placed sign opens its screen, so it comes last. `clicks`: (item, support state, {offset from the target: state}, where) for each place of the
    ring; the last two may be left out. "sunk" has the target in the floor, "raised" one block
    above it (for supports lower than a full block), "behind" clicks the wall behind a block that is
    already in the target. A "height" moves the point on the clicked side."""
    items = []
    placed, probe, steps = [], [], [{"ticks": 30, "keys": "N" if sneak else ""}]
    keys = "N" if sneak else ""
    if len(clicks) > len(RING):
        raise SystemExit(f"{name}: too many clicks")
    for (item, support, *rest), (x, z) in zip(clicks, RING):
        around = dict(rest[0]) if rest else {}
        height = around.pop("height", None)
        kind = rest[1] if len(rest) > 1 else where
        if item not in items:
            items.append(item)
        if kind == "floor":
            at, face, target = (x, 3, z), "up", (x, 4, z)
        elif kind == "raised":
            at, face, target = (x, 4, z), "up", (x, 5, z)
        elif kind == "sunk":
            if (abs(x), abs(z)) != (1, 1):
                raise SystemExit(f"{name}: a sunk place is next to the player")
            at, face, target = (x, 2, z), "up", (x, 3, z)
        elif kind == "ceiling":
            at, face, target = (x, 8, z), "down", (x, 7, z)
        else:
            if (abs(x), abs(z)) == (1, 1):
                raise SystemExit(f"{name}: the wall ring has eight places")
            at = (x, 5, z)
            face = "north" if z == 3 else "south" if z == -3 else "west" if x == 3 else "east"
            target = tuple(a + b for a, b in zip(at, SIDES[face]))
        placed.append((at, full(support)))
        for offset, state in around.items():
            placed.append((tuple(a + b for a, b in zip(target, offset)), full(state)))
        hit = around.get((0, 0, 0), "water")
        if hit != "water" and kind != "behind":
            at, support = target, hit
        point = [a + b for a, b in zip(at, middle(support.split(":")[-1], face))]
        if height is not None:
            point[1] = at[1] + height
        yaw, pitch = aim(point, sneak)
        slot = items.index(item)
        steps += [
            {"ticks": 2, "keys": keys, "yaw": yaw, "pitch": pitch, "slot": slot},
            {"ticks": 1, "keys": keys + "V", "yaw": yaw, "pitch": pitch},
            {"ticks": 5, "keys": keys, "yaw": yaw, "pitch": pitch},
        ]
        # Frosted ice melts by itself.
        watched = target if support.startswith("frosted_ice") else at
        probe += [list(target), [target[0], target[1] + 1, target[2]], list(watched)]
        if name.startswith("join_"):
            probe += [[a + b for a, b in zip(target, offset)] for offset in around]
    if len(items) > 9:
        raise SystemExit(f"{name}: too many items")
    base = [{"from": [-7, 2, -7], "to": [7, 3, 7], "state": "minecraft:stone"}, *blocks]
    base += [{"from": list(at), "to": list(at), "state": state} for at, state in placed]
    out = {
        "name": name,
        "creative": True,
        "wire": True,
        "held_state": True,
        "predict": True,
        "loose": True,
        "sequence_from_trace": True,
        "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0},
        "settle": 20,
        "blocks": base,
        "hotbar": [{"slot": i, "item": full(item), "count": 64} for i, item in enumerate(items)],
        "probe": probe,
        "steps": steps,
    }
    if commands:
        out["events"] = [{"tick": 1, "commands": list(commands)}]
        out["cleanup"] = ["time set noon"]
    return out


N, S, W, E, UP = (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0), (0, 1, 0)
WATER = {(0, 0, 0): "water"}
ROOM = [
    {"from": [-7, 4, -7], "to": [7, 9, 7], "state": "minecraft:stone"},
    {"from": [-5, 4, -5], "to": [5, 8, 5], "state": "minecraft:air"},
]


def on(state):
    """The block already standing in the target cell, which is clicked instead of its ground."""
    return {(0, 0, 0): state}


def lit(item, support, level):
    """The cell above the target shines, so the target has one level less."""
    return item, support, {UP: f"light[level={level}]"} if level else {}


LEAVES = "oak_leaves[persistent=true]"
FARMLAND = "farmland[moisture=7]"
# These need their own ground two below the target.
AZALEA = {(0, -2, 0): "dirt"}
CACTUS = {(0, -2, 0): "sand"}

SCENES = [
    scene("support_soil_a", "floor", [
        ("oak_sapling", "grass_block"), ("oak_sapling", "stone"), ("poppy", FARMLAND), ("short_grass", "sand"),
        ("azalea", "clay"), ("azalea", "stone"), ("dead_bush", "terracotta"), ("dead_bush", "clay"),
        ("wither_rose", "netherrack"), ("crimson_fungus", "crimson_nylium"), ("sweet_berries", "stone"),
        ("sweet_berries", "grass_block")]),
    scene("support_soil_b", "floor", [
        ("mangrove_propagule", "clay"), ("sunflower", "grass_block"), ("sunflower", "grass_block", {UP: "glass"}),
        ("tall_grass", "sand"), ("large_fern", "podzol"), ("pink_petals", "moss_block"), ("pink_petals", "stone"),
        ("warped_roots", "soul_soil"), ("nether_sprouts", "netherrack"), ("tall_dry_grass", "red_sand"),
        ("tall_dry_grass", "stone"), ("mangrove_propagule", "sand")]),
    scene("support_crops", "floor", [
        ("melon_seeds", FARMLAND), ("melon_seeds", "dirt"), ("carrot", FARMLAND), ("carrot", "dirt"),
        ("pitcher_pod", FARMLAND), ("nether_wart", "soul_sand"), ("nether_wart", "soul_soil"), ("bamboo", "gravel"),
        ("bamboo", "stone"), ("big_dripleaf", "clay"), ("big_dripleaf", "sand"), ("torchflower_seeds", FARMLAND)]),
    scene("support_water", "floor", [
        ("sugar_cane", "sand", {(0, -1, 1): "water"}), ("sugar_cane", "sand"), ("cactus", "sand"),
        ("cactus", "sand", {S: "stone"}), ("cactus", "stone"), ("small_dripleaf", "clay"), ("small_dripleaf", "dirt"),
        ("sugar_cane", "grass_block", {(0, -1, -1): "water"}), ("kelp", "dirt", WATER, "sunk"),
        ("seagrass", "dirt", WATER, "sunk"), ("small_dripleaf", "dirt", WATER, "sunk"),
        ("seagrass", "magma_block", WATER, "sunk")]),
    scene("support_water_b", "floor", [
        ("sea_pickle", "stone"), ("sea_pickle", "oak_fence"), ("sea_pickle", "end_rod[facing=up]", {}, "raised"), ("dead_tube_coral", "stone"),
        ("tube_coral", LEAVES), ("cactus_flower", "cactus", CACTUS, "raised"), ("cactus_flower", LEAVES),
        ("cactus_flower", "oak_fence"), ("sea_pickle", "stone", WATER, "sunk"), ("tube_coral", "stone", WATER, "sunk"),
        ("kelp", "magma_block", WATER, "sunk"), ("kelp", "stone")]),
    scene("support_full", "floor", [
        ("leaf_litter", "glass"), ("leaf_litter", LEAVES), ("oak_door", "stone"),
        ("oak_door", "oak_slab", {}, "raised"), ("oak_door", "stone", {UP: "glass"}), ("lever", "stone"),
        ("lever", "oak_fence"), ("stone_button", LEAVES), ("stone_button", "stone"), ("small_amethyst_bud", "stone"),
        ("small_amethyst_bud", LEAVES), ("bell", LEAVES)]),
    scene("support_solid", "floor", [
        ("oak_sign", "azalea", AZALEA), ("white_banner", "oak_slab", {}, "raised"),
        ("white_banner", "end_rod[facing=up]", {}, "raised"), ("cake", LEAVES), ("cake", "azalea", AZALEA),
        ("candle", "oak_fence"), ("candle", LEAVES), ("white_carpet", "azalea", AZALEA),
        ("oak_pressure_plate", "oak_slab", {}, "raised"), ("oak_pressure_plate", "oak_fence"),
        ("oak_pressure_plate", LEAVES), ("oak_sign", LEAVES)]),
    scene("support_more", "floor", [
        ("twisting_vines", "stone"), ("twisting_vines", "oak_slab", {}, "raised"), ("scaffolding", "glass"),
        ("scaffolding", "oak_slab", {}, "raised"), ("redstone", LEAVES), ("redstone", "glass"), ("rail", LEAVES),
        ("rail", "oak_slab", {}, "raised"), ("chorus_flower", "end_stone"), ("chorus_flower", "stone"),
        ("pointed_dripstone", "stone"), ("pointed_dripstone", LEAVES)]),
    scene("support_containers_sneak", "floor", [
        ("redstone", "hopper"), ("rail", "hopper"), ("oak_pressure_plate", "hopper"), ("stone_button", "hopper"),
        ("lever", "chest"), ("candle", "chest"), ("torch", "hopper"), ("rail", "chest"),
        ("redstone", "crafting_table"), ("snow", "hopper"), ("snow", "crafting_table")], sneak=True),
    scene("support_beds", "floor", [
        ("red_bed", "stone", {S: "glass"}), ("red_bed", "stone"), ("red_bed", "stone", {(-1, 0, 0): "glass"}),
        ("red_bed", "oak_fence"), ("red_bed", "stone", {(1, 0, 0): "poppy"}), ("red_bed", "oak_slab", {}, "raised"),
        ("snow", LEAVES), ("snow", "oak_slab", {}, "raised"), ("snow", "soul_sand"), ("snow", "ice"), ("snow", "packed_ice"),
        ("snow", "honey_block")]),
    scene("support_wall_a", "wall", [
        ("lever", "stone"), ("lever", LEAVES), ("ladder", "glass"), ("tripwire_hook", LEAVES),
        ("tripwire_hook", "stone"), ("vine", LEAVES), ("vine", "oak_fence"), ("stone_button", LEAVES)]),
    scene("support_wall_b", "wall", [
        ("oak_sign", "end_rod[facing=up]"), ("oak_hanging_sign", LEAVES), ("white_banner", "oak_fence"),
        ("tube_coral_fan", "stone"), ("tube_coral_fan", LEAVES), ("small_amethyst_bud", LEAVES),
        ("white_banner", "end_rod[facing=up]"), ("oak_hanging_sign", "stone")]),
    scene("support_wall_c", "wall", [
        ("cocoa_beans", "jungle_log"), ("cocoa_beans", "oak_log"), ("bell", "stone"), ("bell", LEAVES),
        ("glow_lichen", LEAVES), ("glow_lichen", "oak_fence"), ("small_amethyst_bud", "stone"),
        ("oak_door", "stone")]),
    scene("support_wall_d", "wall", [
        ("chorus_plant", "stone"), ("lantern", "stone"), ("candle", "stone"), ("white_carpet", "stone"),
        ("torch", LEAVES), ("poppy", "stone", {(0, -1, 0): "grass_block"}), ("torch", "glass"),
        ("oak_sign", "oak_fence")]),
    scene("support_ceiling_a", "ceiling", [
        ("vine", "stone"), ("vine", "oak_stairs"), ("spore_blossom", "oak_fence"), ("spore_blossom", LEAVES),
        ("weeping_vines", "glass"), ("weeping_vines", LEAVES), ("hanging_roots", LEAVES),
        ("hanging_roots", "stone"), ("pale_hanging_moss", LEAVES), ("pale_hanging_moss", "oak_fence"),
        ("glow_berries", "stone"), ("glow_berries", LEAVES)]),
    scene("support_ceiling_b", "ceiling", [
        ("stone_button", "oak_slab[type=top]"),
        ("lantern", "oak_fence"), ("lantern", LEAVES), ("oak_hanging_sign", LEAVES), ("bell", "oak_fence"), ("bell", LEAVES), ("lever", "stone"),
        ("lever", LEAVES), ("pointed_dripstone", "stone"),
        ("torch", "stone"), ("small_amethyst_bud", "stone"), ("oak_hanging_sign", "oak_fence")]),
    scene("support_light_mushroom", "floor", [
        lit("brown_mushroom", "stone", 15), lit("brown_mushroom", "stone", 14), lit("brown_mushroom", "stone", 13),
        lit("red_mushroom", "stone", 14), lit("red_mushroom", "stone", 13), lit("red_mushroom", "podzol", 15),
        lit("red_mushroom", "glass", 13), lit("brown_mushroom", LEAVES, 13), lit("brown_mushroom", "oak_fence", 13)],
        blocks=ROOM),
    scene("support_light_crops", "floor", [
        lit("wheat_seeds", FARMLAND, 8), lit("wheat_seeds", FARMLAND, 9), lit("wheat_seeds", FARMLAND, 10),
        lit("carrot", FARMLAND, 8), lit("carrot", FARMLAND, 9), lit("potato", FARMLAND, 8),
        lit("potato", FARMLAND, 9), lit("beetroot_seeds", FARMLAND, 8), lit("beetroot_seeds", FARMLAND, 9)],
        blocks=ROOM),
    scene("support_light_dark", "floor", [
        lit("pitcher_pod", FARMLAND, 0), lit("torchflower_seeds", FARMLAND, 0), lit("melon_seeds", FARMLAND, 0),
        lit("pumpkin_seeds", FARMLAND, 0), lit("oak_sapling", "grass_block", 0), lit("poppy", "grass_block", 0),
        lit("sweet_berries", "grass_block", 0), lit("nether_wart", "soul_sand", 0),
        lit("brown_mushroom", "stone", 0)], blocks=ROOM),
    scene("support_light_edge", "floor", [
        lit("pitcher_pod", FARMLAND, 8), lit("pitcher_pod", FARMLAND, 9), lit("torchflower_seeds", FARMLAND, 8),
        lit("torchflower_seeds", FARMLAND, 9), lit("sugar_cane", "sand", 0), lit("bamboo", "sand", 0),
        lit("cactus", "sand", 0), lit("big_dripleaf", "clay", 0)], blocks=ROOM),
    scene("support_light_night", "floor", [
        ("brown_mushroom", "stone"), ("wheat_seeds", FARMLAND), ("carrot", FARMLAND),
        ("red_mushroom", "podzol"), ("pitcher_pod", FARMLAND), ("torchflower_seeds", FARMLAND)],
        commands=["time set midnight"]),
    scene("support_lily", "floor", [
        ("lily_pad", "stone"), ("frogspawn", "stone"), ("lily_pad", "ice"), ("lily_pad", "packed_ice"),
        ("powder_snow_bucket", "stone"), ("lily_pad", "frosted_ice"), ("frogspawn", "ice"),
        ("structure_void", "stone"), ("lily_pad", "stone", WATER, "sunk"), ("frogspawn", "stone", WATER, "sunk"),
        ("lily_pad", "stone", {(0, 0, 0): "water", UP: "short_grass"}, "sunk"),
        ("frogspawn", "stone", {(0, 0, 0): "water", UP: "short_grass"}, "sunk")]),
    scene("support_lily_water", "floor", [
        ("lily_pad", "blue_ice"), ("frogspawn", "frosted_ice"), ("lily_pad", "dirt"), ("lily_pad", "glass"),
        ("lily_pad", "honey_block"), ("lily_pad", "slime_block"), ("lily_pad", "packed_ice"), ("lily_pad", "mud"),
        ("lily_pad", "dirt", on("seagrass"), "sunk"), ("lily_pad", "stone", on("oak_slab[waterlogged=true]"), "sunk"),
        ("frogspawn", "stone", on("oak_slab[type=top,waterlogged=true]"), "sunk"),
        ("lily_pad", "magma_block", WATER, "sunk")]),
    scene("support_lily_side", "wall", [
        ("lily_pad", "ice"), ("frogspawn", "ice"), ("lily_pad", "stone"),
        ("lily_pad", "ice", {(0, 1, -1): "stone"})]),
    scene("support_stack", "floor", [
        ("candle", "stone", on("candle")), ("candle", "stone", on("candle[candles=4]")),
        ("sea_pickle", "stone", on("sea_pickle")), ("turtle_egg", "sand", on("turtle_egg[eggs=3]")),
        ("turtle_egg", "sand", on("turtle_egg[eggs=4]")), ("leaf_litter", "stone", on("leaf_litter")),
        ("pink_petals", "grass_block", on("pink_petals")), ("candle", "stone", on("red_candle")),
        ("short_grass", "grass_block", on("short_grass"))]),
    scene("support_stack_behind", "behind", [
        (item, "stone", {(0, -1, 0): "stone", (0, 0, 0): state}) for item, state in [
            ("candle", "candle"), ("sea_pickle", "sea_pickle"), ("turtle_egg", "turtle_egg"),
            ("leaf_litter", "leaf_litter"), ("candle", "candle[candles=4]"), ("candle", "red_candle"),
            ("torch", "candle")]]),
    scene("support_stack_sneak", "floor", [
        ("candle", "stone", on("candle")), ("sea_pickle", "stone", on("sea_pickle")),
        ("turtle_egg", "sand", on("turtle_egg")), ("leaf_litter", "stone", on("leaf_litter")),
        ("pink_petals", "grass_block", on("pink_petals"))], sneak=True),
]


JOIN_SCENES = [
    scene("join_fences", "floor", [
        ("oak_fence", "stone", {W: "stone", E: "oak_fence"}), ("oak_fence", "stone", {E: "crimson_fence"}),
        ("oak_fence", "stone", {W: "nether_brick_fence"}), ("nether_brick_fence", "stone", {S: "nether_brick_fence"}),
        ("oak_fence", "stone", {S: "oak_fence_gate[facing=east]"}), ("oak_fence", "stone", {N: LEAVES}),
        ("oak_fence", "stone", {E: "oak_fence_gate[facing=east]"}), ("oak_fence", "stone", {W: "glass_pane"})]),
    scene("join_panes", "floor", [
        ("glass_pane", "stone", {W: "glass", E: "iron_bars"}), ("glass_pane", "stone", {E: "oak_fence"}),
        ("iron_bars", "stone", {W: "glass_pane"}), ("iron_bars", "stone", {S: "pumpkin"}),
        ("glass_pane", "stone", {S: LEAVES}), ("glass_pane", "stone", {N: "oak_slab"}),
        ("iron_bars", "stone", {E: "cobblestone_wall"}), ("glass_pane", "stone", {W: "shulker_box"})]),
    scene("join_to_blocks", "floor", [
        ("stone", "stone", {W: "oak_fence", E: "glass_pane"}), ("glass", "stone", {E: "oak_fence"}),
        ("pumpkin", "stone", {W: "oak_fence"}), ("oak_slab", "stone", {S: "iron_bars"}),
        ("furnace", "stone", {S: "nether_brick_fence"}), ("oak_stairs", "stone", {N: "oak_fence"}),
        ("oak_fence_gate", "stone", {E: "oak_fence"}), ("piston", "stone", {W: "glass_pane"})]),
]


# A server may change the tags: `datapack/tags` puts other blocks into the ones the rules use.
TAGS = {
    "dirt": "stone", "sand": "glass", "nylium": "oak_planks", "mushroom_grow_block": "bricks",
    "bamboo_plantable_on": "gold_block", "big_dripleaf_placeable": "iron_block",
    "small_dripleaf_placeable": "diamond_block", "dry_vegetation_may_place_on": "emerald_block",
    "snow_layer_can_survive_on": "oak_fence", "snow_layer_cannot_survive_on": "lapis_block",
    "jungle_logs": "coal_block", "leaves": "glass_pane",
}
TAG_SCENES = [
    scene("support_tags_a", "floor", [
        ("oak_sapling", "stone"), ("sunflower", "stone"), ("sugar_cane", "stone", {(0, -1, 1): "water"}),
        ("sugar_cane", "glass", {(0, -1, 0): "glass", (0, -1, -1): "water"}), ("cactus", "glass"),
        ("crimson_fungus", "oak_planks"), ("brown_mushroom", "bricks"), ("big_dripleaf", "iron_block"),
        ("small_dripleaf", "diamond_block"), ("crimson_fungus", "stone"), ("azalea", "stone"),
        ("cactus", "sand")]),
    scene("support_tags_b", "floor", [
        ("bamboo", "gold_block"), ("bamboo", "stone"), ("dead_bush", "emerald_block"), ("dead_bush", "stone"),
        ("snow", "oak_fence"), ("snow", "lapis_block"), ("snow", "glass_pane"), ("bamboo", "gravel"),
        ("sweet_berries", "stone"), ("snow", "ice"), ("wither_rose", "stone"), ("big_dripleaf", "stone")]),
    scene("support_tags_c", "wall", [
        ("cocoa_beans", "coal_block"), ("cocoa_beans", "jungle_log"), ("vine", "glass_pane"),
        ("glow_lichen", "glass_pane"), ("vine", LEAVES), ("vine", "oak_fence")]),
]


def behind(item, state, below="stone", height=0.5, also=None):
    return item, "stone", {(0, -1, 0): below, (0, 0, 0): state, "height": height, **(also or {})}


STATE_SCENES = [
    scene("state_faces", "behind", [
        behind("glow_lichen", "glow_lichen[down=true]"), behind("vine", "vine[up=true]", "air", also={UP: "stone"}),
        behind("glow_lichen", "glow_lichen[north=true]", "air", also={N: "stone"}), behind("vine", "glow_lichen[down=true]"),
        behind("sculk_vein", "sculk_vein[down=true]"), behind("resin_clump", "glow_lichen[down=true]"),
        behind("glow_lichen", "glow_lichen[down=true]", LEAVES), behind("glow_lichen", "air")]),
    scene("state_slabs", "behind", [
        behind("stone_slab", "stone_slab", height=0.75), behind("stone_slab", "stone_slab[type=top]", "air", 0.25),
        behind("stone_slab", "oak_slab", height=0.75), behind("stone_slab", "stone_slab", height=0.6),
        behind("oak_slab", "oak_slab", height=0.9), behind("stone_slab", "stone_slab[type=top]", "air", 0.4),
        behind("stone_slab", "air", "air", 0.75), behind("stone_slab", "air", "air", 0.25)]),
    scene("state_slabs_covered", "floor", [
        ("stone_slab", "stone", {(0, 0, 0): "stone_slab", (0, 1, 0): "torch"}, "floor"),
        ("stone_slab", "stone", {(0, 0, 0): "stone_slab", (0, 1, -1): "stone"}, "floor"),
        ("oak_slab", "stone", on("stone_slab")), ("stone_slab", "stone", on("stone_slab"))]),
    scene("state_scaffolding", "floor", [
        ("scaffolding", "stone", on("scaffolding[distance=0]")),
        ("scaffolding", "stone", {(0, 0, 0): "scaffolding[distance=0]", S: "stone"}),
        ("scaffolding", "stone", {(0, 0, 0): "scaffolding[distance=0]", (0, 0, 1): "scaffolding[distance=1,bottom=true]"}),
        ("scaffolding", "stone"), ("stone", "stone", on("scaffolding[distance=0]"))]),
    scene("state_scaffolding_side", "wall", [
        ("scaffolding", "scaffolding[distance=0]", {(0, -1, 1): "stone"}),
        ("scaffolding", "scaffolding[distance=0]", {(0, -1, 1): "scaffolding[distance=0]"}),
        ("scaffolding", "scaffolding[distance=0]", {(0, -1, 1): "stone", (0, 1, 1): "stone"})]),
    scene("state_scaffolding_sneak", "floor", [
        ("scaffolding", "stone", on("scaffolding[distance=0]"))], sneak=True),
    scene("state_corner", "floor", [
        ("torch", "stone", {W: "stone", E: "stone"}), ("torch", "stone", {S: "stone"}), ("torch", "stone", {S: "stone"}),
        ("lever", "stone", {N: "stone", S: "stone"}), ("skeleton_skull", "stone", {E: "stone"}),
        ("glow_lichen", "stone", {N: "stone", S: "stone"}), ("lantern", "stone", {UP: "stone"}),
        ("pointed_dripstone", "stone", {UP: "stone"}), ("white_banner", "stone", {W: "stone"})]),
    scene("state_turned_a", "floor", [
        ("furnace", "stone"), ("observer", "stone"), ("piston", "stone"), ("hopper", "stone"), ("anvil", "stone"),
        ("shulker_box", "stone"), ("oak_fence_gate", "stone"), ("crafter", "stone"), ("carved_pumpkin", "stone")]),
    scene("state_turned_b", "wall", [
        ("furnace", "stone"), ("observer", "stone"), ("piston", "stone"), ("hopper", "stone"), ("anvil", "stone"),
        ("oak_log", "stone"), ("end_rod", "stone"), ("skeleton_skull", "stone")]),
    scene("state_turned_c", "ceiling", [
        ("barrel", "stone"), ("observer", "stone"), ("piston", "stone"), ("hopper", "stone"), ("shulker_box", "stone"),
        ("grindstone", "stone"), ("chest", "stone"), ("oak_leaves", "stone"), ("campfire", "stone")]),
    scene("state_soil", "floor", [
        ("farmland", "stone", {UP: "stone"}), ("farmland", "stone"), ("dirt_path", "stone", {UP: "oak_fence_gate"}),
        ("big_dripleaf", "clay", on("big_dripleaf[facing=east]")), ("bamboo", "sand", on("bamboo")),
        ("mangrove_propagule", "grass_block"), ("bamboo", "sand", on("bamboo_sapling"))]),
]


def write(out, scenes):
    out.mkdir(parents=True, exist_ok=True)
    for index, one in enumerate(scenes, start=1):
        (out / f"{index:02}_{one['name']}.json").write_text(json.dumps(one, indent=1) + "\n", newline="\n")
        print(one["name"], len(one["probe"]) // 3, "clicks")


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "crates/mako-difftest/scenarios/1.21.11-placement-support")
    write(out, SCENES)
    write(out.with_name("1.21.11-placement-states"), STATE_SCENES)
    write(out.with_name("1.21.11-placement-joins"), JOIN_SCENES)
    tags = out.with_name(out.name + "-tags")
    write(tags, TAG_SCENES)
    pack = tags / "datapack/tags"
    folder = pack / "data/minecraft/tags/block"
    folder.mkdir(parents=True, exist_ok=True)
    (pack / "pack.mcmeta").write_text(json.dumps(
        {"pack": {"description": "Other blocks in the tags placing asks", "min_format": 94, "max_format": 94}},
        indent=1) + "\n", newline="\n")
    for tag, block in TAGS.items():
        (folder / f"{tag}.json").write_text(
            json.dumps({"values": [f"minecraft:{block}"]}, indent=1) + "\n", newline="\n")


if __name__ == "__main__":
    main()
