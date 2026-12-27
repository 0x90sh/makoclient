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
        value = given.get(key, DEFAULTS.get(key, options[0]))
        index = index * len(options) + options.index(value)
    return BOXES[values[index]] or [(0, 0, 0, 1, 1, 1)]


def aim(point):
    d = [point[i] - EYE[i] for i in range(3)]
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
    ring; the last two may be left out. "sunk" has the target in the floor, "behind" clicks the wall
    behind a block that is already in the target."""
    items = []
    placed, probe, steps = [], [], [{"ticks": 30, "keys": "N" if sneak else ""}]
    keys = "N" if sneak else ""
    if len(clicks) > len(RING):
        raise SystemExit(f"{name}: too many clicks")
    for (item, support, *rest), (x, z) in zip(clicks, RING):
        around = rest[0] if rest else {}
        kind = rest[1] if len(rest) > 1 else where
        if item not in items:
            items.append(item)
        if kind == "floor":
            at, face, target = (x, 3, z), "up", (x, 4, z)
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
        yaw, pitch = aim(point)
        slot = items.index(item)
        steps += [
            {"ticks": 2, "keys": keys, "yaw": yaw, "pitch": pitch, "slot": slot},
            {"ticks": 1, "keys": keys + "V", "yaw": yaw, "pitch": pitch},
            {"ticks": 5, "keys": keys, "yaw": yaw, "pitch": pitch},
        ]
        probe += [list(target), [target[0], target[1] + 1, target[2]], list(at)]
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


N, S, UP = (0, 0, -1), (0, 0, 1), (0, 1, 0)
WATER = {(0, 0, 0): "water"}
ROOM = [
    {"from": [-7, 4, -7], "to": [7, 9, 7], "state": "minecraft:stone"},
    {"from": [-5, 4, -5], "to": [5, 8, 5], "state": "minecraft:air"},
]


def on(state):
    """The block already standing in the target cell, which is clicked instead of its ground."""
    return {(0, 0, 0): state}


def dark(level):
    return [*ROOM, {"from": [0, 8, 0], "to": [0, 8, 0], "state": f"minecraft:light[level={level}]"}]


LIGHT_PLANTS = [
    ("brown_mushroom", "stone"), ("wheat_seeds", "farmland"), ("oak_sapling", "grass_block"),
    ("brown_mushroom", "oak_slab"), ("red_mushroom", "podzol"), ("sweet_berries", "grass_block"),
    ("carrot", "farmland"), ("melon_seeds", "farmland"), ("red_mushroom", "glass"),
]

SCENES = [
    scene("support_soil_a", "floor", [
        ("oak_sapling", "grass_block"), ("oak_sapling", "stone"), ("poppy", "farmland"), ("short_grass", "sand"),
        ("azalea", "clay"), ("azalea", "stone"), ("dead_bush", "terracotta"), ("dead_bush", "gravel"),
        ("wither_rose", "netherrack"), ("crimson_fungus", "crimson_nylium"), ("sweet_berries", "stone"),
        ("sweet_berries", "grass_block")]),
    scene("support_soil_b", "floor", [
        ("mangrove_propagule", "clay"), ("sunflower", "grass_block"), ("sunflower", "grass_block", {UP: "glass"}),
        ("tall_grass", "sand"), ("large_fern", "podzol"), ("pink_petals", "moss_block"), ("pink_petals", "stone"),
        ("warped_roots", "soul_soil"), ("nether_sprouts", "netherrack"), ("tall_dry_grass", "red_sand"),
        ("tall_dry_grass", "stone"), ("mangrove_propagule", "sand")]),
    scene("support_crops", "floor", [
        ("melon_seeds", "farmland"), ("melon_seeds", "dirt"), ("carrot", "farmland"), ("carrot", "dirt"),
        ("pitcher_pod", "farmland"), ("nether_wart", "soul_sand"), ("nether_wart", "soul_soil"), ("bamboo", "gravel"),
        ("bamboo", "stone"), ("big_dripleaf", "clay"), ("big_dripleaf", "sand"), ("torchflower_seeds", "farmland")]),
    scene("support_water", "floor", [
        ("sugar_cane", "sand", {(0, -1, 1): "water"}), ("sugar_cane", "sand"), ("cactus", "sand"),
        ("cactus", "sand", {S: "stone"}), ("cactus", "stone"), ("small_dripleaf", "clay"), ("small_dripleaf", "dirt"),
        ("sugar_cane", "grass_block", {(0, -1, -1): "water"}), ("kelp", "gravel", WATER, "sunk"),
        ("seagrass", "dirt", WATER, "sunk"), ("small_dripleaf", "dirt", WATER, "sunk"),
        ("seagrass", "magma_block", WATER, "sunk")]),
    scene("support_water_b", "floor", [
        ("sea_pickle", "stone"), ("sea_pickle", "oak_fence"), ("sea_pickle", "end_rod"), ("tube_coral", "stone"),
        ("tube_coral", "oak_leaves"), ("cactus_flower", "cactus"), ("cactus_flower", "oak_leaves"),
        ("cactus_flower", "oak_fence"), ("sea_pickle", "stone", WATER, "sunk"), ("tube_coral", "stone", WATER, "sunk"),
        ("kelp", "magma_block", WATER, "sunk"), ("kelp", "stone")]),
    scene("support_full", "floor", [
        ("leaf_litter", "glass"), ("leaf_litter", "oak_leaves"), ("oak_door", "stone"), ("oak_door", "oak_slab"),
        ("oak_door", "stone", {UP: "glass"}), ("lever", "stone"), ("lever", "oak_fence"), ("stone_button", "hopper"),
        ("stone_button", "stone"), ("small_amethyst_bud", "stone"), ("small_amethyst_bud", "oak_leaves"),
        ("bell", "oak_leaves")]),
    scene("support_solid", "floor", [
        ("oak_sign", "azalea"), ("white_banner", "oak_slab"), ("white_banner", "end_rod"),
        ("cake", "oak_leaves"), ("cake", "azalea"), ("candle", "oak_fence"), ("candle", "oak_leaves"),
        ("white_carpet", "azalea"), ("oak_pressure_plate", "hopper"), ("oak_pressure_plate", "oak_slab"),
        ("oak_pressure_plate", "oak_fence"), ("oak_sign", "oak_leaves")]),
    scene("support_more", "floor", [
        ("twisting_vines", "stone"), ("twisting_vines", "oak_slab"), ("scaffolding", "glass"),
        ("scaffolding", "oak_slab"), ("redstone", "hopper"), ("redstone", "oak_leaves"), ("rail", "hopper"),
        ("rail", "oak_leaves"), ("chorus_flower", "end_stone"), ("chorus_flower", "stone"),
        ("pointed_dripstone", "stone"), ("pointed_dripstone", "oak_leaves")]),
    scene("support_beds", "floor", [
        ("red_bed", "stone", {S: "glass"}), ("red_bed", "stone"), ("red_bed", "stone", {(-1, 0, 0): "glass"}),
        ("red_bed", "oak_fence"), ("red_bed", "stone", {(1, 0, 0): "poppy"}), ("red_bed", "oak_slab"),
        ("snow", "oak_leaves"), ("snow", "oak_slab"), ("snow", "soul_sand"), ("snow", "ice"), ("snow", "packed_ice"),
        ("snow", "honey_block")]),
    scene("support_wall_a", "wall", [
        ("lever", "stone"), ("lever", "oak_leaves"), ("ladder", "glass"), ("tripwire_hook", "oak_leaves"),
        ("tripwire_hook", "stone"), ("vine", "oak_leaves"), ("vine", "oak_fence"), ("stone_button", "oak_leaves")]),
    scene("support_wall_b", "wall", [
        ("oak_sign", "azalea"), ("oak_hanging_sign", "oak_leaves"), ("white_banner", "oak_fence"),
        ("tube_coral_fan", "stone"), ("tube_coral_fan", "oak_leaves"), ("small_amethyst_bud", "oak_leaves"),
        ("white_banner", "azalea"), ("oak_hanging_sign", "stone")]),
    scene("support_wall_c", "wall", [
        ("cocoa_beans", "jungle_log"), ("cocoa_beans", "oak_log"), ("bell", "stone"), ("bell", "oak_leaves"),
        ("glow_lichen", "oak_leaves"), ("glow_lichen", "oak_fence"), ("small_amethyst_bud", "stone"),
        ("oak_door", "stone")]),
    scene("support_wall_d", "wall", [
        ("chorus_plant", "stone"), ("lantern", "stone"), ("candle", "stone"), ("white_carpet", "stone"),
        ("torch", "oak_leaves"), ("poppy", "stone", {(0, -1, 0): "grass_block"}), ("torch", "glass"),
        ("oak_sign", "oak_fence")]),
    scene("support_ceiling_a", "ceiling", [
        ("vine", "stone"), ("vine", "oak_stairs"), ("spore_blossom", "oak_fence"), ("spore_blossom", "oak_leaves"),
        ("weeping_vines", "glass"), ("weeping_vines", "oak_leaves"), ("hanging_roots", "oak_leaves"),
        ("hanging_roots", "stone"), ("pale_hanging_moss", "oak_leaves"), ("pale_hanging_moss", "oak_fence"),
        ("glow_berries", "stone"), ("glow_berries", "oak_leaves")]),
    scene("support_ceiling_b", "ceiling", [
        ("stone_button", "oak_slab[type=top]"),
        ("lantern", "oak_fence"), ("lantern", "oak_leaves"), ("oak_hanging_sign", "oak_leaves"), ("bell", "oak_fence"), ("bell", "oak_leaves"), ("lever", "stone"),
        ("lever", "oak_leaves"), ("pointed_dripstone", "stone"),
        ("torch", "stone"), ("small_amethyst_bud", "stone"), ("oak_hanging_sign", "oak_fence")]),
    scene("support_light_12", "floor", LIGHT_PLANTS, blocks=dark(15)),
    scene("support_light_mid", "floor", LIGHT_PLANTS, blocks=dark(12)),
    scene("support_light_low", "floor", LIGHT_PLANTS, blocks=dark(10)),
    scene("support_light_none", "floor", LIGHT_PLANTS, blocks=ROOM),
    scene("support_light_night", "floor", LIGHT_PLANTS, commands=["time set midnight"]),
    scene("support_lily", "floor", [
        ("lily_pad", "stone"), ("frogspawn", "stone"), ("lily_pad", "ice"), ("lily_pad", "dirt"),
        ("powder_snow_bucket", "stone"), ("powder_snow_bucket", "oak_slab"), ("frogspawn", "ice"),
        ("structure_void", "stone"), ("lily_pad", "stone", WATER, "sunk"), ("frogspawn", "stone", WATER, "sunk"),
        ("lily_pad", "stone", {(0, 0, 0): "water", UP: "short_grass"}, "sunk"),
        ("frogspawn", "stone", {(0, 0, 0): "water", UP: "short_grass"}, "sunk")]),
    scene("support_stack", "floor", [
        ("candle", "stone", on("candle")), ("candle", "stone", on("candle[candles=4]")),
        ("sea_pickle", "stone", on("sea_pickle")), ("turtle_egg", "sand", on("turtle_egg[eggs=3]")),
        ("turtle_egg", "sand", on("turtle_egg[eggs=4]")), ("leaf_litter", "stone", on("leaf_litter")),
        ("pink_petals", "grass_block", on("pink_petals")), ("candle", "stone", on("red_candle")),
        ("short_grass", "grass_block", on("short_grass")), ("vine", "stone", on("vine[south=true]")),
        ("glow_lichen", "stone", on("glow_lichen[down=true]")), ("big_dripleaf", "clay", on("big_dripleaf"))]),
    scene("support_stack_behind", "behind", [
        (item, "stone", {(0, -1, 0): "stone", (0, 0, 0): state}) for item, state in [
            ("candle", "candle"), ("sea_pickle", "sea_pickle"), ("turtle_egg", "turtle_egg"),
            ("leaf_litter", "leaf_litter"), ("candle", "candle[candles=4]"), ("candle", "red_candle"),
            ("glow_lichen", "glow_lichen[down=true]"), ("torch", "candle")]]),
    scene("support_stack_sneak", "floor", [
        ("candle", "stone", on("candle")), ("sea_pickle", "stone", on("sea_pickle")),
        ("turtle_egg", "sand", on("turtle_egg")), ("leaf_litter", "stone", on("leaf_litter")),
        ("pink_petals", "grass_block", on("pink_petals"))], sneak=True),
]


# A server may change the tags: `datapack/tags` puts other blocks into the ones the rules use.
TAGS = {
    "dirt": "stone", "sand": "glass", "nylium": "oak_planks", "mushroom_grow_block": "bricks",
    "bamboo_plantable_on": "gold_block", "big_dripleaf_placeable": "iron_block",
    "small_dripleaf_placeable": "diamond_block", "dry_vegetation_may_place_on": "emerald_block",
    "snow_layer_can_survive_on": "oak_fence", "snow_layer_cannot_survive_on": "lapis_block",
    "jungle_logs": "coal_block", "leaves": "oak_fence_gate",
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
        ("snow", "oak_fence"), ("snow", "lapis_block"), ("snow", "oak_fence_gate"), ("bamboo", "gravel"),
        ("sweet_berries", "stone"), ("snow", "ice"), ("wither_rose", "stone"), ("big_dripleaf", "stone")]),
    scene("support_tags_c", "wall", [
        ("cocoa_beans", "coal_block"), ("cocoa_beans", "jungle_log"), ("vine", "oak_fence_gate"),
        ("glow_lichen", "oak_fence_gate"), ("vine", "oak_leaves"), ("vine", "oak_fence")]),
]


def write(out, scenes):
    out.mkdir(parents=True, exist_ok=True)
    for index, one in enumerate(scenes, start=1):
        (out / f"{index:02}_{one['name']}.json").write_text(json.dumps(one, indent=1) + "\n", newline="\n")
        print(one["name"], len(one["probe"]) // 3, "clicks")


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "crates/mako-difftest/scenarios/1.21.11-placement-support")
    write(out, SCENES)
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
