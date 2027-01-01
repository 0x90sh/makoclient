#!/usr/bin/env python3
"""What blocks, falls and falling things do to a player, asked from the real 1.21.11 game.

`scenes` writes short scenes for tools/oracle-1211 (one hazard each) and a data pack whose function
writes the player's health, food, fire, air, fall distance and place into the chat every server tick.
`reduce` turns recorded traces into the small file a test reads: per server tick what the player sent,
which blocks changed, what hurt and the state after it. `show` prints a trace in the same way.

    python3 tools/server-probe/hurt.py scenes crates/mako-difftest/scenarios/1.21.11-block-hazards
    gh workflow run oracle-traces.yml -f oracle=oracle-1211 -f scenarios=<that folder>
    python3 tools/server-probe/hurt.py reduce <folder with the traces> <file to write> blocks_magma blocks_bush_3 ...

The scenes are not in the repository, because this script writes them: put the folder on a branch of
your own for the recording.
"""

import json
import os
import struct
import sys

FIELDS = (
    "Health",
    "foodLevel",
    "foodSaturationLevel",
    "foodExhaustionLevel",
    "foodTickTimer",
    "Fire",
    "Air",
    "fall_distance",
    "HurtTime",
    "XpTotal",
    "TicksFrozen",
    "Pos[0]",
    "Pos[1]",
    "Pos[2]",
    "OnGround",
    'equipment.head.components."minecraft:damage"',
)
MARK = "HZ"

SCENES = {}


def box(a, b, state):
    return {"from": list(a), "to": list(b), "state": "minecraft:" + state}


def cell(x, y, z, state):
    return box((x, y, z), (x, y, z), state)


FLOOR = box((-5, 3, -5), (5, 3, 12), "stone")


def put(tick, x, y, z, state):
    return {"tick": tick, "server_block": {"pos": [x, y, z], "state": "minecraft:" + state}}


def run(tick, *commands):
    return {"tick": tick, "commands": list(commands)}


def scene(name, blocks, steps, events=(), at=(0.5, 4.0, 0.5), floor=True, resist=False, food=10, **more):
    assert name not in SCENES, name
    events = list(events)
    if not resist:
        events.insert(0, run(0, "effect clear @a minecraft:fire_resistance"))
    total = sum(s[0] for s in steps)
    gone = ["setblock {} {} {} air".format(*e["server_block"]["pos"]) for e in events if "server_block" in e]
    # Nothing of a scene may reach the next one: no fallen anvil, no spilled water, no item.
    area = ["fill -14 3 -14 14 20 14 air", "kill @e[type=!minecraft:player]"]
    more["cleanup"] = sorted(set(gone)) + area + more.get("cleanup", [])
    # A second time at the very end: a player who died after the first one could not be hurt any more.
    events += [{"tick": t, "respawn": True} for t in (total, total + 14)]
    SCENES[name] = {
        "name": name,
        "received_wire": True,
        "all_packets": True,
        "loose": True,
        "fall": True,
        "food": food,
        "start": {"x": at[0], "y": at[1], "z": at[2], "yaw": more.pop("yaw", 0.0), "pitch": more.pop("pitch", 0.0)},
        "blocks": ([FLOOR] if floor else []) + list(blocks),
        "events": events,
        "steps": [{"ticks": t, "keys": k} for t, k in steps] + [{"ticks": 20, "keys": ""}],
        **more,
    }


def hurt(amount, kind="generic", tick=1):
    return run(tick, f"damage @a[limit=1] {amount} minecraft:{kind}")


IRON = [
    {"slot": i, "item": "minecraft:iron_" + n} for i, n in enumerate(("boots", "leggings", "chestplate", "helmet"))
]
HELMET = [IRON[3]]


# Enough health to measure any hit.
HUGE = [run(1, "attribute @a[limit=1] minecraft:max_health base set 1000", "effect give @a minecraft:instant_health 1 20 true")]
SMALL = ["attribute @a[limit=1] minecraft:max_health base set 20"]


def poses():
    roof = box((-5, 5, 0), (5, 5, 12), "stone")
    low = [box((-5, 4, -5), (5, 4, 12), "stone_slab"), box((-5, 6, 2), (5, 6, 8), "stone")]
    scene("crawl", [roof], [(40, ""), (30, "N"), (30, "W")], at=(0.5, 4.0, 4.5), free_start=True)
    scene("sneak_gap", low, [(50, "WN"), (40, ""), (60, "W")], at=(0.5, 4.5, 0.5))
    tunnel = [
        box((-1, 3, -1), (1, 5, 12), "stone"),
        box((0, 4, 0), (0, 4, 11), "water"),
    ]
    scene("water_tunnel", tunnel, [(60, ""), (40, "WR"), (40, "")], at=(0.5, 4.0, 1.5), free_start=True)
    scene(
        "crawl_under_campfire",
        [],
        [(60, "")],
        [put(10, 0, 5, 0, "stone"), put(10, 1, 5, 0, "campfire")],
        at=(0.9, 4.0, 0.5),
    )
    scene(
        "stand_under_campfire",
        [cell(1, 5, 0, "campfire")],
        [(60, "")],
        at=(0.69, 4.0, 0.5),
    )
    scene("head_block", [], [(60, "")], [put(10, 0, 5, 0, "stone")])
    pit = [box((-1, 4, -1), (1, 6, 1), "stone"), box((0, 4, 0), (0, 6, 0), "air")]
    scene("buried", pit, [(60, "")], [put(10, 0, 5, 0, "stone"), put(10, 0, 4, 0, "stone")])


def blocks():
    under = lambda s, t=10: [put(t, 0, 3, 0, s)]
    scene("magma", [], [(80, "")], under("magma_block"))
    scene("magma_sneak", [], [(50, "N"), (30, "")], under("magma_block"))
    scene("magma_resist", [], [(50, "")], under("magma_block"), resist=True)
    scene("magma_armour", [], [(50, "")], under("magma_block"), armor=IRON)
    scene("magma_beside", [], [(50, "")], [put(10, 1, 3, 0, "magma_block")], at=(0.8, 4.0, 0.5))
    scene("magma_mostly", [], [(50, "")], [put(10, 1, 3, 0, "magma_block")], at=(1.2, 4.0, 0.5))
    hole = [box((1, 3, -1), (2, 3, 1), "air")]
    scene("magma_rim", hole, [(50, "")], [put(10, 0, 3, 0, "magma_block")], at=(1.2, 4.0, 0.5))
    scene("magma_carpet", [cell(0, 4, 0, "white_carpet")], [(50, "")], under("magma_block"), at=(0.5, 4.0625, 0.5))
    scene("magma_snow", [cell(0, 4, 0, "snow[layers=1]")], [(50, "")], under("magma_block"))
    for layers in (2, 3, 4, 5):
        scene(f"magma_snow_{layers}", [cell(0, 4, 0, f"snow[layers={layers}]")], [(40, "")], under("magma_block"), at=(0.5, 4 + (layers - 1) / 8, 0.5))
    # Nothing is under the middle of the player; a magma block and a stone are both under an edge.
    gap = [cell(0, 3, 1, "air"), cell(1, 3, 0, "air")]
    scene("magma_corner_near", gap, [(40, "")], under("magma_block"), at=(1.2, 4.0, 0.75))
    scene("magma_corner_far", gap, [(40, "")], under("magma_block"), at=(1.25, 4.0, 0.8))
    scene("magma_crawl", [box((-5, 5, 0), (5, 5, 12), "stone"), box((-1, 3, 3), (1, 3, 6), "magma_block")], [(50, "")], at=(0.5, 4.0, 4.5), free_start=True)
    scene("magma_wet", [box((-1, 4, -1), (1, 4, 1), "stone"), cell(0, 4, 0, "water")], [(50, "")], under("magma_block"))
    scene("magma_jump", [], [(80, "J")], under("magma_block"))
    scene("magma_walk", [box((-1, 3, 3), (1, 3, 8), "magma_block")], [(70, "W")])
    scene("magma_hard", [], [(40, "")], [run(0, "difficulty hard"), *under("magma_block")], cleanup=["difficulty normal"])
    scene("magma_peaceful", [], [(60, "")], [run(0, "difficulty peaceful"), *under("magma_block")], cleanup=["difficulty normal"])
    frost = [{"slot": 0, "item": "minecraft:iron_boots", "ench": [{"id": "minecraft:frost_walker", "level": 1}]}]
    scene("magma_frost_walker", [], [(50, "")], under("magma_block"), armor=frost)
    scene("magma_death", [], [(30, "")], [hurt(19), *under("magma_block"), run(5, "xp add @a 40 points", "give @a minecraft:stone 5")], cleanup=["xp set @a 0 points", "xp set @a 0 levels"])

    fire_pit = lambda s: [cell(0, 2, 0, "stone"), cell(0, 3, 0, s)]
    at = (0.5, 3.4375, 0.5)
    for kind, name in (("campfire", "campfire"), ("soul_campfire", "soul_campfire")):
        scene(name, fire_pit(kind), [(80, "")], at=at)
    scene("campfire_out", fire_pit("campfire[lit=false]"), [(50, "")], at=at)
    scene("campfire_sneak", fire_pit("campfire"), [(50, "N")], at=at)
    scene("campfire_resist", fire_pit("campfire"), [(50, "")], at=at, resist=True)
    scene("campfire_armour", fire_pit("campfire"), [(50, "")], at=at, armor=IRON)
    scene("campfire_jump", fire_pit("campfire"), [(80, "J")], at=at)
    scene(
        "campfire_touch",
        [box((-1, 4, -1), (0, 4, 1), "stone_slab"), cell(1, 4, 0, "campfire")],
        [(50, "")],
        at=(0.8, 4.5, 0.5),
    )
    scene("campfire_death", fire_pit("campfire"), [(30, "")], [hurt(19)], at=at)

    def bush(age):
        return [box((-1, 3, -2), (1, 3, 9), "grass_block"), box((-1, 4, 3), (1, 4, 8), f"sweet_berry_bush[age={age}]")]

    for age in range(4):
        scene(f"bush_{age}", bush(age), [(90, "W")])
    scene("bush_sneak", bush(3), [(30, "W"), (60, "WN"), (30, "")])
    grass = [box((-1, 3, -1), (1, 3, 1), "grass_block")]
    for name, keys in (("still", ""), ("jump", "J"), ("turn", "")):
        scene(f"bush_{name}", grass, [(70, keys)], [put(10, 0, 4, 0, "sweet_berry_bush[age=3]")])
    scene("bush_armour", bush(3), [(70, "W")], armor=IRON)
    # Slower and slower through a field of bushes: from which step on does it prick?
    field = [box((-1, 3, -2), (1, 3, 12), "grass_block"), box((-1, 4, 0), (1, 4, 12), "sweet_berry_bush[age=3]")]
    slow = []
    for i, share in enumerate((1.0, 0.8, 0.6, 0.5, 0.4, 0.3, 0.25, 0.2, 0.15, 0.1)):
        slow.append(run(5 + i * 24, f"attribute @a[limit=1] minecraft:movement_speed base set {0.1 * share:.4f}"))
    scene("bush_slow", field, [(245, "W")], slow, cleanup=["attribute @a[limit=1] minecraft:movement_speed base set 0.1"])
    creep = [run(5 + i * 24, f"attribute @a[limit=1] minecraft:movement_speed base set {0.1 * share:.5f}")
             for i, share in enumerate((0.1, 0.07, 0.05, 0.04, 0.03, 0.025, 0.02, 0.015, 0.01, 0.005))]
    scene("bush_creep", field, [(245, "W")], creep, cleanup=["attribute @a[limit=1] minecraft:movement_speed base set 0.1"])
    # The same in steps of half a percent: along z, along x, and askew, where a side and the whole
    # way differ. A walk settles at 0.784 blocks a tick for each point of speed.
    thicket = [box((-2, 3, -2), (9, 3, 9), "grass_block"), box((-2, 4, -2), (9, 4, 9), "sweet_berry_bush[age=3]")]
    for name, yaw, top in (("z", 0.0, 0.0032), ("x", -90.0, 0.0032), ("45", -45.0, 0.0047), ("20", -20.0, 0.0036)):
        ways = [top * 0.995**i for i in range(200) if top * 0.995**i > 0.0023]
        walk = [run(5 + i * 22, f"attribute @a[limit=1] minecraft:movement_speed base set {way / 0.784:.8f}") for i, way in enumerate(ways)]
        scene(f"bush_fine_{name}", thicket, [(20, ""), (len(ways) * 22, "W")], [*HUGE, *walk], yaw=yaw,
              cleanup=SMALL + ["attribute @a[limit=1] minecraft:movement_speed base set 0.1"])
    scene("bush_death", bush(3), [(60, "W")], [hurt(19)])

    rose = [box((-1, 3, -5), (1, 3, 9), "grass_block")]
    scene("rose", rose, [(130, "")], [put(10, 0, 4, 0, "wither_rose")])
    scene("rose_leave", rose, [(110, "")], [put(10, 0, 4, 0, "wither_rose"), put(20, 0, 4, 0, "air")])
    scene("rose_walk", rose + [cell(0, 4, 3, "wither_rose")], [(110, "W")])
    scene("rose_peaceful", rose, [(60, "")], [run(0, "difficulty peaceful"), put(10, 0, 4, 0, "wither_rose")], cleanup=["difficulty normal"])
    scene("rose_hard", rose, [(40, "")], [run(0, "difficulty hard"), put(10, 0, 4, 0, "wither_rose")], cleanup=["difficulty normal"])
    scene("rose_death", rose, [(60, "")], [hurt(19), put(10, 0, 4, 0, "wither_rose")])

    soul = [cell(0, 3, 0, "soul_soil")]
    for name, base in (("fire", []), ("soul_fire", soul)):
        scene(f"{name}_stand", base, [(150, "")], [put(10, 0, 4, 0, name), put(50, 0, 4, 0, "air")])
        scene(f"{name}_short", base, [(60, "")], [put(10, 0, 4, 0, name), put(20, 0, 4, 0, "air")])
    scene("soul_fire_armour", soul, [(50, "")], [put(10, 0, 4, 0, "soul_fire")], armor=IRON)
    scene("soul_fire_death", soul, [(40, "")], [hurt(19), put(10, 0, 4, 0, "soul_fire")])


def drop(name, height, bottom=(), middle=(), late=(), x=0.5, ticks=None, **more):
    """A fall of `height` blocks onto the floor: the block under the player goes away at tick 5."""
    top = 3 + height
    events = [put(5, int(x // 1), top, 0, "air")]
    events += [put(falling_ticks(height), *b) for b in late]
    scene(
        name,
        [*bottom, *middle, cell(int(x // 1), top, 0, "stone")],
        [(ticks or falling_ticks(height) + 30, "")],
        events + more.pop("events", []),
        at=(x, top + 1.0, 0.5),
        resist=more.pop("resist", True),
        **more,
    )


def falling_ticks(height):
    # Only when to stop and when to put late blocks; rough on purpose.
    y = v = 0.0
    ticks = 0
    while y < height:
        v = (v + 0.08) * 0.98
        y += v
        ticks += 1
    return ticks + 2


def falls():
    for h in (4, 12):
        drop(f"fall_stone_{h}", h)
    ring = [box((-1, 4, -1), (1, 8, 1), "stone"), box((0, 4, 0), (0, 8, 0), "air")]
    for name, states in {
        "water": ["water"],
        "seagrass": ["seagrass"],
        "tall_seagrass": ["tall_seagrass[half=lower]", "tall_seagrass[half=upper]"],
        "kelp": ["kelp_plant", "kelp"],
        "wet_slab": ["stone_slab[waterlogged=true]"],
        "wet_stairs": ["stone_stairs[waterlogged=true]"],
        "wet_fence": ["oak_fence[waterlogged=true]"],
        "wet_roots": ["hanging_roots[waterlogged=true]"],
        "lava_1": ["lava"],
        "lava_2": ["lava"] * 2,
        "lava_4": ["lava"] * 4,
    }.items():
        drop(f"fall_{name}", 12, ring + [cell(0, 4 + i, 0, s) for i, s in enumerate(states)], ticks=70)
    for depth in (1, 2, 4):
        drop(f"fall_hot_lava_{depth}", 12, ring + [cell(0, 4 + i, 0, "lava") for i in range(depth)], ticks=30, resist=False)
    for name, base in (("bubbles_up", "soul_sand"), ("bubbles_down", "magma_block")):
        drop(f"fall_{name}", 12, ring + [cell(0, 3, 0, base), box((0, 4, 0), (0, 6, 0), "water")], settle=60, ticks=70)
    for level in (1, 4, 7):
        drop(f"fall_water_{level}", 12, ring, late=[(0, 4, 0, f"water[level={level}]")])
    for name in ("cave_vines", "cave_vines_plant", "weeping_vines", "weeping_vines_plant", "twisting_vines",
                 "twisting_vines_plant", "scaffolding[bottom=false,distance=0]", "ladder[facing=west]", "vine[east=true]",
                 "cobweb", "powder_snow", "sweet_berry_bush[age=0]", "sweet_berry_bush[age=3]", "short_grass",
                 "glow_lichen[down=true]"):
        base = [cell(0, 3, 0, "grass_block")] if "bush" in name or "grass" in name else []
        short = name.split("[")[0] + ("_grown" if "age=3" in name else "")
        drop(f"fall_{short}", 12, base, late=[(0, 4, 0, name)])
    # Past one cell high up: does it count when the feet are in it only between two ticks?
    wall = lambda y: [cell(1, y, 0, "stone"), cell(0, y, 0, "ladder[facing=west]")]
    for y in (10, 11, 12, 13):
        drop(f"past_ladder_{y}", 22, wall(y))
    for y in (10, 11):
        drop(f"past_cobweb_{y}", 22, [cell(0, y, 0, "cobweb")], ticks=110)
    for y in (10, 11):
        drop(f"past_bush_{y}", 22, late=[], events=[put(8, 0, y, 0, "sweet_berry_bush[age=0]")], ticks=90)
    for y in (10, 11, 12):
        drop(f"past_water_{y}", 22, events=[put(5 + falling_ticks(26 - y) - 5, 0, y, 0, "water")], ticks=70)
    # Steps that jump over the whole cell: from 10.09 to 8.68 and from 7.22 to 5.70.
    for y in (9, 6):
        drop(f"over_ladder_{y}", 22, wall(y))
        drop(f"over_vine_{y}", 22, [cell(1, y, 0, "stone"), cell(0, y, 0, "vine[east=true]")])
        drop(f"over_cobweb_{y}", 22, [cell(0, y, 0, "cobweb")], ticks=110)
        drop(f"over_bush_{y}", 22, events=[put(8, 0, y, 0, "sweet_berry_bush[age=0]")], ticks=90)
        drop(f"over_water_{y}", 22, events=[put(falling_ticks(26 - y), 0, y, 0, "water")], ticks=70)
    for name in ("ladder[facing=west]", "vine[east=true]", "cobweb", "cave_vines", "sweet_berry_bush[age=0]"):
        for h in (9, 10, 11, 13, 14):
            drop(f"side_{name.split('[')[0]}_{h}", h, [cell(1, 3, 0, "grass_block")], late=[(1, 4, 0, name)], x=0.8)
    # Only the side of the body is in the cell.
    for name in ("ladder[facing=west]", "vine[east=true]", "cobweb", "powder_snow", "water", "cave_vines", "sweet_berry_bush[age=0]", "lava"):
        short = name.split("[")[0]
        drop(f"beside_{short}", 12, [cell(1, 3, 0, "grass_block")], late=[(1, 4, 0, name)], x=0.8)


def things():
    tip = "pointed_dripstone[thickness=tip,vertical_direction=up]"
    for h in (1, 2, 3, 4, 5, 6, 7, 9, 12):
        drop(f"stalagmite_{h}", h, [cell(0, 4, 0, tip)])
    drop("stalagmite_long", 6, [cell(0, 4, 0, "pointed_dripstone[thickness=frustum,vertical_direction=up]"), cell(0, 5, 0, tip)])
    drop("stalagmite_cut", 6, [cell(0, 4, 0, "pointed_dripstone[thickness=frustum,vertical_direction=up]")])
    drop("stalagmite_wet", 6, [cell(0, 4, 0, tip.replace("]", ",waterlogged=true]"))])
    drop("stalagmite_death", 14, [cell(0, 4, 0, tip)])
    drop("stalagmite_beside", 6, [cell(1, 4, 0, tip)], x=0.8)
    drop("stalagmite_armour", 6, [cell(0, 4, 0, tip)], armor=IRON)
    for name, layer in (("0.9375", "snow[layers=6]"), ("1", tip), ("1.0625", "snow[layers=7]")):
        high = {"0.9375": 5.625, "1": 5.6875, "1.0625": 5.75}[name]
        scene(f"stalagmite_from_{name.replace('.', '_')}", [cell(0, 4, 0, tip), cell(0, 5, 0, layer)], [(40, "")], [put(8, 0, 5, 0, "air")], at=(0.5, high, 0.5), resist=True)
    scene("stalagmite_jump", [cell(0, 4, 0, tip)], [(60, "J")], at=(0.5, 4.6875, 0.5))

    def crush(name, state, y, **more):
        scene(name, [], [(2 * falling_ticks(y - 5) + 30, "")], [*HUGE, put(5, 0, y, 0, state)], cleanup=SMALL + more.pop("cleanup", []), **more)

    for y in (*range(5, 27), 31, 45):
        crush(f"anvil_{y}", "anvil", y)
    crush("anvil_onto_slab", "anvil", 10, at=(0.5, 4.5, 0.5))
    SCENES["anvil_onto_slab"]["blocks"].append(cell(0, 4, 0, "stone_slab"))
    crush("anvil_at_the_edge", "anvil", 10, at=(1.25, 4.0, 0.5))
    crush("anvil_past", "anvil", 10, at=(1.32, 4.0, 0.5))
    for y in (8, 14, 18):
        for again in "ab":
            crush(f"anvil_helmet_{y}{again}", "anvil", y, armor=HELMET)
    crush("anvil_chipped", "chipped_anvil", 9)
    crush("anvil_damaged", "damaged_anvil", 9)
    crush("anvil_helmet", "anvil", 10, armor=HELMET)
    crush("anvil_iron", "anvil", 10, armor=IRON)
    crush("anvil_hard", "anvil", 9, cleanup=["difficulty normal"])
    SCENES["anvil_hard"]["events"].insert(0, run(0, "difficulty hard"))
    crush("sand_10", "sand", 10)
    crush("sand_helmet", "sand", 10, armor=HELMET)

    def spike(name, y, length=1, **more):
        parts = {1: ["tip"], 2: ["tip", "frustum"], 3: ["tip", "frustum", "base"], 5: ["tip", "frustum", "middle", "middle", "base"]}[length]
        hang = [cell(0, y + i, 0, f"pointed_dripstone[thickness={p},vertical_direction=down]") for i, p in reversed(list(enumerate(parts)))]
        scene(name, [cell(0, y + length, 0, "stone"), *hang], [(2 * falling_ticks(y - 5) + 35, "")], [*HUGE, put(5, 0, y + length, 0, "air")], cleanup=SMALL, **more)

    for y in (6, 7, 8, 9, 10, 11, 12, 14, 18, 26):
        spike(f"stalactite_{y}", y)
    for length in (2, 3, 5):
        spike(f"stalactite_7_long_{length}", 7, length)
        spike(f"stalactite_12_long_{length}", 12, length)
    spike("stalactite_helmet", 9, 2, armor=HELMET)

    light = [put(10, 0, 4, 0, "fire")]
    scene("snow_burning", [], [(110, "")], [*light, put(45, 0, 4, 0, "powder_snow")])
    scene("snow_burning_no_griefing", [], [(110, "")], [run(0, "gamerule mob_griefing false"), *light, put(45, 0, 4, 0, "powder_snow")], cleanup=["gamerule mob_griefing true"])
    scene("snow_cold", [], [(50, "")], [put(20, 0, 4, 0, "powder_snow")])
    scene("snow_burning_beside", [], [(110, "")], [*light, put(45, 0, 4, 0, "air"), put(45, 1, 4, 0, "powder_snow")], at=(0.8, 4.0, 0.5))
    scene("snow_two", [], [(110, "")], [*light, put(45, 0, 4, 0, "powder_snow"), put(45, 0, 5, 0, "powder_snow")])


def hunger():
    road = [box((-2, 3, -5), (2, 3, 60), "stone")]
    go = lambda name, blocks, steps, **m: scene(name, blocks, steps, food=20, resist=True, **m)
    go("go_walk", road, [(60, "W"), (15, "")])
    go("go_sprint", road, [(60, "WR"), (15, "")])
    go("go_sneak", road, [(60, "WN"), (15, "")])
    go("go_jump", road, [(60, "J"), (15, "")])
    go("go_walk_jump", road, [(60, "WJ"), (15, "")])
    go("go_sprint_jump", road, [(60, "WRJ"), (15, "")])
    go("go_slide", [box((-2, 3, -5), (2, 3, 60), "blue_ice")], [(50, "WR"), (40, "")])
    go("go_sprint_off", [box((-2, 3, -5), (2, 3, 60), "stone"), box((-2, 4, -5), (2, 9, 6), "stone")], [(70, "WR"), (15, "")], at=(0.5, 10.0, 0.5))
    pool = [box((-3, 3, -3), (3, 9, 50), "stone"), box((-2, 4, -2), (2, 8, 49), "water")]
    go("go_swim", pool, [(30, "W"), (80, "WR"), (15, "")], at=(0.5, 6.0, 0.5), pitch=5.0)
    go("go_swim_up", pool, [(20, "W"), (30, "WRN"), (40, "WRJ"), (15, "")], at=(0.5, 5.0, 0.5))
    go("go_float", pool, [(60, "WJ"), (30, "J"), (15, "")], at=(0.5, 8.0, 0.5))
    go("go_sink", pool, [(40, ""), (40, "W")], at=(0.5, 8.0, 0.5))
    wet = [box((-3, 3, -3), (3, 4, 30), "stone"), box((-2, 4, -2), (2, 4, 29), "water")]
    go("go_wade", wet, [(60, "W"), (40, "WR"), (15, "")], at=(0.5, 4.0, 0.5))
    wall = [box((-1, 4, 2), (1, 20, 2), "stone"), box((0, 4, 1), (0, 20, 1), "ladder[facing=north]")]
    go("go_climb", wall, [(70, "W"), (40, "N"), (40, "")])
    go("go_crawl", [box((-2, 5, 0), (2, 5, 12), "stone")], [(40, "W"), (40, "WR")], at=(0.5, 4.0, 1.5))
    go("go_pushed", road, [(60, "")], events=[run(10, "attribute @a[limit=1] minecraft:movement_speed base get"), {"tick": 10, "server_motion": [0.0, 0.0, 1.0]}])


def twice():
    def two(name, first, second, before=0, **m):
        events = [run(20, f"damage @a[limit=1] {first[1]} minecraft:{first[0]}", f"damage @a[limit=1] {second[1]} minecraft:{second[0]}")]
        if before:
            events.append(hurt(before))
        events.append(run(3, "xp add @a 40 points", "give @a minecraft:stone 5"))
        scene(name, [], [(45, "")], events, cleanup=["xp set @a 0 points", "xp set @a 0 levels"], **m)

    two("two_more", ("in_wall", 1), ("lava", 4))
    two("two_less", ("lava", 4), ("in_wall", 1))
    two("two_same", ("in_wall", 4), ("lava", 4))
    two("two_second_kills", ("in_wall", 1), ("lava", 4), before=17)
    two("two_first_kills", ("lava", 4), ("cactus", 5), before=17)
    two("two_void", ("lava", 4), ("out_of_world", 4))
    two("two_void_first", ("out_of_world", 4), ("lava", 4))
    two("two_void_twice", ("out_of_world", 4), ("out_of_world", 4))

    wall = [box((2, 4, -1), (2, 4, 1), "stone"), box((-1, 4, -1), (1, 4, -1), "stone"), box((-1, 4, 1), (1, 4, 1), "stone"), cell(-1, 4, 0, "stone")]
    both = lambda a, b, t=10: [put(t, 0, 4, 0, a), put(t, 1, 4, 0, b)]
    scene("lava_then_fire", wall, [(50, "")], both("lava", "fire"), at=(1.0, 4.0, 0.5))
    scene("fire_then_lava", wall, [(50, "")], both("fire", "lava"), at=(1.0, 4.0, 0.5))
    # The head in a stone and the feet in lava: the wall comes first and is the smaller one.
    low = [*wall, cell(0, 4, 0, "stone_slab"), cell(1, 4, 0, "stone_slab")]
    head = [*(put(10, x, y, 0, "stone") for x in (0, 1) for y in (5, 6)), put(10, 1, 4, 0, "lava")]
    scene("wall_lava", low, [(40, "")], head, at=(1.0, 4.5, 0.5))
    goods = [hurt(18), run(3, "xp add @a 40 points", "give @a minecraft:stone 5")]
    clean = ["xp set @a 0 points", "xp set @a 0 levels"]
    scene("wall_lava_kills", low, [(40, "")], [*head, *goods], at=(1.0, 4.5, 0.5), cleanup=clean)
    scene("fire_lava_kills", wall, [(40, "")], [*both("fire", "lava"), *goods], at=(1.0, 4.0, 0.5), cleanup=clean)
    scene("fire_on_magma", [cell(0, 3, 0, "magma_block")], [(60, "")], [put(10, 0, 4, 0, "fire")])
    scene("cactus_in_fire", [cell(1, 3, 0, "sand")], [(60, "")], [put(10, 1, 4, 0, "cactus"), put(10, 0, 4, 0, "fire")], at=(0.75, 4.0, 0.5), yaw=-90.0)
    scene("burning_into_void", [cell(0, 2, 0, "stone")], [(150, "")],
          [put(10, 0, 4, 0, "fire"), put(45, 0, 4, 0, "air"), hurt(12), put(46, 0, 3, 0, "air"), put(46, 0, 2, 0, "air"), run(3, "xp add @a 40 points", "give @a minecraft:stone 5")], cleanup=clean)

    # Who or what is named. High enough to die.
    high = 28
    for name, state in (("ladder", "ladder[facing=west]"), ("vines", "vine[east=true]"), ("scaffolding", "scaffolding[bottom=false,distance=0]"),
                        ("twisting", "twisting_vines_plant"), ("weeping", "weeping_vines"), ("weeping_plant", "weeping_vines_plant"), ("twisting_tip", "twisting_vines"), ("cave", "cave_vines_plant")):
        drop(f"die_off_{name}", high, [cell(1, high + 4, 0, "stone"), cell(1, high + 3, 0, "stone")], events=[put(3, 0, high + 4, 0, state)], ticks=120)
    drop("die_off_ladder_late", high, [cell(1, high + 4, 0, "stone"), cell(0, high + 4, 0, "ladder[facing=west]"), cell(1, 6, 0, "stone")], ticks=150)
    drop("die_fall", high)
    # An older wound changes the message of a fall: for how long?
    for wait in (5, 60, 62, 64, 66, 68, 70, 72, 74, 76, 90, 110, 200, 280, 320):
        top = 3 + high
        scene(f"die_hurt_then_fall_{wait}", [cell(0, top, 0, "stone")], [(wait + falling_ticks(high) + 20, "")],
              [hurt(1, tick=3), put(3 + wait, 0, top, 0, "air")], at=(0.5, top + 1.0, 0.5), resist=True)
    tower = [cell(1, high + 3, 0, "stone"), cell(1, high + 4, 0, "scaffolding[bottom=false,distance=0]")]
    drop("die_off_held_scaffolding", high, tower, events=[put(3, 0, high + 4, 0, "scaffolding[bottom=true,distance=1]")], ticks=120)
    roof = [box((-1, high + 3, -1), (1, high + 3, 4), "stone"), cell(0, high + 4, -1, "stone"), cell(0, high + 4, 0, "ladder[facing=south]")]
    scene("die_ladder_then_walk", roof, [(70, "W")], at=(0.5, high + 4.0, 0.5), resist=True)
    # Out of plants that keep their hold, without touching the ground again.
    for name, column in (("ladder", ["ladder[facing=south]"] * 3), ("twisting", ["twisting_vines_plant", "twisting_vines_plant", "twisting_vines"]),
                         ("cave", ["cave_vines", "cave_vines_plant", "cave_vines_plant"])):
        held = [cell(0, high + 3, 0, "stone"), box((0, high + 4, -1), (0, high + 7, -1), "stone"), cell(0, high + 7, 0, "stone")]
        held += [cell(0, high + 4 + i, 0, s) for i, s in reversed(list(enumerate(column)))]
        scene(f"die_out_of_{name}", held, [(8, "J"), (90, "WJ")], at=(0.5, high + 4.0, 0.5), resist=True)
    drop("die_hurt_in_the_air", high, events=[hurt(1, tick=15)])
    drop("die_fall_4", 5, events=[hurt(19)])
    drop("die_fall_6", 7, events=[hurt(19)])
    scene("die_frozen", [], [(190, "")], [hurt(19), put(3, 0, 4, 0, "powder_snow"), put(3, 0, 5, 0, "powder_snow")])
    sword = 'mainhand:{id:"minecraft:iron_sword",count:1%s}'
    named = ',components:{"minecraft:custom_name":"Biter"}'
    for name, who, hand in (("plain", "", sword % ""), ("name", 'CustomName:"Bob",', ""), ("item", "", sword % named), ("both", 'CustomName:"Bob",', sword % named)):
        scene(f"die_zombie_{name}", [], [(60, "")], [hurt(18), run(5, "time set midnight", "summon zombie 0.5 4 2.0 {%sequipment:{%s}}" % (who, hand))], cleanup=["time set noon"])
    bow = 'mainhand:{id:"minecraft:bow",count:1%s}'
    for name, hand in (("plain", bow % ""), ("item", bow % named)):
        scene(f"die_skeleton_{name}", [], [(110, "")], [hurt(19), run(5, "time set midnight", "summon skeleton 0.5 4 8.5 {equipment:{%s}}" % hand)], cleanup=["time set noon"])
    fight = run(5, "summon zombie 0.5 4 3.5 {NoAI:1b,Tags:[z]}")
    for kind in ("hot_floor", "campfire", "stalagmite", "falling_anvil", "freeze", "sweet_berry_bush", "wither", "fall"):
        scene(f"die_fighting_{kind}", [], [(45, "")], [fight, run(10, "damage @a[limit=1] 2 minecraft:mob_attack by @e[tag=z,limit=1]"), run(25, f"damage @a[limit=1] 30 minecraft:{kind}")])
    drop("die_fighting_drop", high, events=[run(3, f"summon zombie 3.5 {high+4} 0.5 {{NoAI:1b,NoGravity:1b,Tags:[z]}}", "damage @a[limit=1] 1 minecraft:mob_attack by @e[tag=z,limit=1]")])


GROUPS = {"poses": poses, "blocks": blocks, "falls": falls, "things": things, "hunger": hunger, "twice": twice}


def write_pack(folder):
    pack = os.path.join(folder, "datapack", "hurt")
    files = {
        "pack.mcmeta": json.dumps({"pack": {"description": "mako hurt probe", "min_format": 94, "max_format": 94}}),
        "data/minecraft/tags/function/tick.json": json.dumps({"values": ["hurt:tick"]}),
    }
    parts = [MARK]
    for field in ("t", *("p." + f for f in FIELDS)):
        parts += ["|", {"nbt": field, "storage": "hurt:log"}]
    files["data/hurt/function/tick.mcfunction"] = "\n".join([
        "data modify storage hurt:log p set from entity @a[limit=1]",
        "execute store result storage hurt:log t int 1 run time query gametime",
        "tellraw @a " + json.dumps(parts),
    ]) + "\n"
    for name, text in files.items():
        path = os.path.join(pack, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", newline="\n") as f:
            f.write(text)


def write_scenes(folder, groups):
    os.makedirs(folder, exist_ok=True)
    for name in os.listdir(folder):
        if name.endswith(".json"):
            os.remove(os.path.join(folder, name))
    for group in groups or GROUPS:
        before = set(SCENES)
        GROUPS[group]()
        for name in [n for n in SCENES if n not in before]:
            SCENES[name]["name"] = f"{group}_{name}"
    warm = {"name": "00_warmup", "loose": True, "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0}, "blocks": [FLOOR],
            "events": [run(0, "difficulty normal", "gamerule send_command_feedback false")], "steps": [{"ticks": 20, "keys": ""}]}
    for s in (warm, *SCENES.values()):
        with open(os.path.join(folder, s["name"] + ".json"), "w", newline="\n") as f:
            json.dump(s, f, indent=1)
            f.write("\n")
    write_pack(folder)
    print(len(SCENES), "scenes,", sum(sum(s["ticks"] for s in v["steps"]) + 20 for v in SCENES.values()) / 20, "seconds")


# ------------------------------------------------------------------ reading


class Nbt:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, fmt):
        size = struct.calcsize(fmt)
        value = struct.unpack_from(fmt, self.data, self.at)[0]
        self.at += size
        return value

    def text(self):
        n = self.take(">H")
        self.at += n
        return self.data[self.at - n : self.at].decode("utf-8", "replace")

    def value(self, tag):
        if tag in (1, 2, 3, 4, 5, 6):
            return self.take({1: ">b", 2: ">h", 3: ">i", 4: ">q", 5: ">f", 6: ">d"}[tag])
        if tag == 8:
            return self.text()
        if tag == 9:
            inner, n = self.take(">b"), self.take(">i")
            return [self.value(inner) for _ in range(n)]
        if tag == 10:
            out = {}
            while (t := self.take(">b")) != 0:
                name = self.text()
                out[name] = self.value(t)
            return out
        if tag in (7, 11, 12):
            size = {7: ">b", 11: ">i", 12: ">q"}[tag]
            return [self.take(size) for _ in range(self.take(">i"))]
        raise ValueError(tag)


def component(wire):
    nbt = Nbt(bytes.fromhex(wire))
    return nbt.value(nbt.take(">b"))


def flat(c):
    if isinstance(c, str):
        return c
    if isinstance(c, list):
        return "".join(map(flat, c))
    if isinstance(c, dict):
        return str(c.get("text", c.get("", ""))) + flat(c.get("extra", []))
    return str(c)


def number(text):
    text = text.strip()
    if not text:
        return None
    value = float(text.rstrip("sbdfL"))
    return int(value) if value == int(value) and not text.endswith(("d", "f")) else value


def message(c):
    if isinstance(c, dict) and "translate" in c:
        return [c["translate"], *(message(w) for w in c.get("with", []))]
    return flat(c)


QUIET = {"level_particles", "client_tick_end", "set_time", "keep_alive", "level_chunk_with_light", "light_update",
         "move_entity_pos", "move_entity_pos_rot", "move_entity_rot", "rotate_head", "chunk_batch_start", "chunk_batch_finished",
         "forget_level_chunk", "player_info_update", "chunk_batch_received", "update_recipes", "debug_sample"}


def reduce_trace(trace):
    """Rows of one server tick: `log` is the state at its start, `got` what the player had sent, `sent` what came out."""
    rows, sent, got = [], [], []
    for p in trace["traffic"]:
        name = p["name"].split(":")[-1]
        wire = p.get("wire", "")
        if p["dir"] == "clientbound":
            if name == "system_chat":
                said = component(wire[:-2])
                text = flat(said)
                if text.startswith(MARK + "|"):
                    if rows:
                        rows[-1]["sent"] = sent
                    values = [number(v) for v in text.split("|")[1:]]
                    rows.append({"client": p["tick"], "log": dict(zip(("t", *FIELDS), values)), "got": got})
                    sent, got = [], []
                    continue
                sent.append([name, message(said)])
            elif name == "player_combat_kill":
                sent.append([name, message(component(wire[2:]))])
            elif name not in QUIET:
                sent.append([name, wire])
        elif name not in QUIET:
            got.append([name, wire])
    return rows


def decoded(name, wire):
    raw = bytes.fromhex(wire) if isinstance(wire, str) else b""
    if name == "set_health":
        return f"health {struct.unpack('>f', raw[:4])[0]:g}"
    if name == "damage_event":
        return f"DAMAGE type {raw[1]} rest {wire[4:]}"
    return f"{name} {wire if not isinstance(wire, str) else wire[:60]}"


def show(path, full=False):
    rows = reduce_trace(json.load(open(path)))
    last = {}
    print("==", os.path.basename(path)[:-5], len(rows), "ticks")
    for r in rows:
        log = r["log"]
        changed = {k.split(".")[-1]: v for k, v in log.items() if k != "t" and last.get(k) != v}
        last = log
        sent = [decoded(*s) for s in r.get("sent", []) if full or s[0] not in ("set_entity_data", "sound", "level_event", "animate", "container_set_slot")]
        if changed or sent:
            print(r["client"], log["t"], changed, "->", "; ".join(sent))


# The properties a block has when a scene names none (they decide whether it is lit or wet).
DEFAULTS = {
    "campfire": {"lit": "true", "waterlogged": "false"},
    "soul_campfire": {"lit": "true", "waterlogged": "false"},
    "pointed_dripstone": {"waterlogged": "false"},
    "stone_slab": {"type": "bottom", "waterlogged": "false"},
    "stone_stairs": {"half": "bottom", "waterlogged": "false"},
    "oak_fence": {"waterlogged": "false"},
    "ladder": {"waterlogged": "false"},
    "scaffolding": {"waterlogged": "false"},
    "hanging_roots": {"waterlogged": "false"},
    "glow_lichen": {"waterlogged": "false"},
    "water": {"level": "0"},
    "lava": {"level": "0"},
    "anvil": {"facing": "north"},
}
MOVES = {"move_player_pos", "move_player_pos_rot", "move_player_rot", "move_player_status_only", "player_command", "player_input"}
FIRE_RESISTANCE = "0b"
GENERIC = 18


def whole(state):
    """`minecraft:name[a=b]` with the defaults filled in."""
    name, _, rest = state.partition("[")
    given = dict(pair.split("=") for pair in rest.rstrip("]").split(",") if pair)
    both = {**DEFAULTS.get(name.split(":")[1], {}), **given}
    return name + ("[" + ",".join(f"{k}={v}" for k, v in sorted(both.items())) + "]" if both else "")


def packed(x, y, z):
    return ((x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | (y & 0xFFF)).to_bytes(8, "big").hex()


def changed(packet, x, y, z):
    name, wire = packet
    if name == "block_update":
        return wire.startswith(packed(x, y, z))
    if name == "section_blocks_update":
        section = ((x >> 4) & 0x3FFFFF) << 42 | ((z >> 4) & 0x3FFFFF) << 20 | ((y >> 4) & 0xFFFFF)
        if wire[:16] != section.to_bytes(8, "big").hex():
            return False
        raw, at = bytes.fromhex(wire[16:]), 0
        entries = []
        while at < len(raw):
            value = shift = 0
            while True:
                byte = raw[at]
                at += 1
                value |= (byte & 0x7F) << shift
                shift += 7
                if not byte & 0x80:
                    break
            entries.append(value)
        return any(v & 0xFFF == (x & 15) << 8 | (z & 15) << 4 | (y & 15) for v in entries[1:])
    return False


def compact(trace, scene):
    """What a test needs of one scene, from the first tick without fire resistance on."""
    rows = reduce_trace(trace)
    first = next(i for i in range(1, len(rows)) if rows[i]["client"] < rows[i - 1]["client"])
    gone = [i for i, r in enumerate(rows) if ["remove_mob_effect", "01" + FIRE_RESISTANCE] in r.get("sent", [])]
    if any("effect clear" in c for e in scene["events"] for c in e.get("commands", [])):
        first = gone[-1] + 1
    puts = {}
    for event in scene["events"]:
        if "server_block" in event:
            x, y, z = event["server_block"]["pos"]
            near = [i for i in range(first, len(rows)) if rows[i]["client"] >= event["tick"] - 1]
            seen = [i for i in near[:12] if any(changed(s, x, y, z) for s in rows[i].get("sent", []))]
            puts.setdefault(seen[0] if seen else near[0], []).append([x, y, z, whole(event["server_block"]["state"])])
    begin = first
    if any("instant_health" in c for e in scene["events"] for c in e.get("commands", [])):
        begin = next(i for i in range(first, len(rows)) if rows[i]["log"]["Health"] > 20)
    state = lambda log: {
        "health": log["Health"], "food": log["foodLevel"], "saturation": log["foodSaturationLevel"],
        "exhaustion": log["foodExhaustionLevel"], "food_timer": log["foodTickTimer"], "fire": log["Fire"], "air": log["Air"],
        "fall": log["fall_distance"], "ground": bool(log["OnGround"]), "at": [log[f"Pos[{i}]"] for i in range(3)],
    }
    ticks = []
    for i in range(begin, len(rows) - 1):
        row, after = rows[i], rows[i + 1]["log"]
        sent = row.get("sent", [])
        if any(s[0] == "respawn" for s in sent):
            break
        tick = {}
        if i in puts:
            tick["set"] = puts[i]
        # What arrived between two rows was handled before the second one.
        moves = [f"{name}:{wire}" for name, wire in rows[i + 1]["got"] if name in MOVES]
        if moves:
            tick["got"] = moves
        hits = [int(s[1][2:4], 16) for s in sent if s[0] == "damage_event"]
        if GENERIC in hits:
            # A wound the scene gave with /damage.
            hits.remove(GENERIC)
            amount = next(c for e in scene["events"] for c in e.get("commands", []) if c.endswith("minecraft:generic")).split()[2]
            tick["wound"] = float(amount)
        if hits:
            tick["hurt"] = hits
        died = [s[1] for s in sent if s[0] == "player_combat_kill"]
        if died:
            tick["died"] = died[0]
        tick["state"] = [after["Health"], after["foodExhaustionLevel"], after["Fire"], after["Air"], after["fall_distance"]]
        ticks.append(tick)
        if died:
            break
    start = state(rows[begin]["log"])
    # Keys the player held already.
    for row in rows[: begin + 1]:
        for name, wire in row["got"]:
            if name == "player_input":
                start["sneaks"] = bool(int(wire, 16) & 0x20)
            elif name == "player_command" and wire[2:4] in ("01", "02"):
                start["sprints"] = wire[2:4] == "01"
    out = {"start": start, "blocks": [[*b["from"], *b["to"], whole(b["state"])] for b in scene["blocks"]]}
    # Blocks that were put before the first row belong to the start.
    early = [p for i, ps in sorted(puts.items()) if i < begin for p in ps]
    out["blocks"] += [[x, y, z, x, y, z, s] for x, y, z, s in early]
    if scene.get("armor"):
        out["worn"] = {str(a["slot"]): a["item"] for a in scene["armor"]}
    out["ticks"] = ticks
    return out


def write_compact(traces, out, names):
    for group in GROUPS.values():
        group()
    found = {}
    for name in names:
        # `name:40` keeps the first 40 ticks.
        name, _, most = name.partition(":")
        group, _, short = name.partition("_")
        trace = json.load(open(os.path.join(traces, name + ".json")))
        found[short] = compact(trace, SCENES[short])
        if most:
            del found[short]["ticks"][int(most) :]
    with open(out, "w", newline="\n") as f:
        f.write("{\n")
        f.write(",\n".join(f"{json.dumps(k)}: {json.dumps(v, separators=(',', ':'))}" for k, v in found.items()))
        f.write("\n}\n")
    print(out, len(found), "scenes", os.path.getsize(out), "bytes")


if __name__ == "__main__":
    what = sys.argv[1]
    if what == "scenes":
        write_scenes(sys.argv[2], sys.argv[3:])
    elif what == "show":
        for p in sys.argv[2:]:
            show(p)
    elif what == "reduce":
        write_compact(sys.argv[2], sys.argv[3], sys.argv[4:])
    else:
        raise SystemExit(__doc__)
