#!/usr/bin/env python3
"""Blocks that hold items or data, asked from the real 1.21.11 game.

    boxes.py                               writes the scenes of `FOLDERS` into crates/mako-difftest/scenarios
    boxes.py --trace RUN --blocks BLOCKS   makes the answers.json of each folder of `WRITERS` in traces of the
                                           recordings in the folder RUN; BLOCKS is the blocks.json report of the game

Every scene is played by the real client in its own world, without wishes of ours in between: the
clicks are clicks, the rest are commands. `data get` answers stand in the log of the run.
"""

import argparse
import glob
import json
import os
import re

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
SCENES = os.path.join(ROOT, "crates/mako-difftest/scenarios")
TRACES = os.path.join(ROOT, "crates/mako-difftest/traces")
BLOCK = "0 4 2"
EXTRA = 'custom_name="Mine",lore=["Line"],custom_data={a:1b},repair_cost=3,enchantment_glint_override=true'
ITEMS = '[{slot:0,item:{id:"minecraft:stone",count:7}},{slot:26,item:{id:"minecraft:diamond_sword",count:1,components:{"minecraft:damage":5,"minecraft:custom_name":"Blade"}}}]'


class Scene:
    """Ticks go on with `wait`, `use`, `hit`; everything else happens in the tick that comes."""

    def __init__(self, name, *commands, mode="survival", pitch=35.0):
        self.name, self.tick, self.pitch, self.yaw = name, 0, pitch, 0.0
        self.steps, self.events = [], []
        self.run(
            f"gamemode {mode} @p",
            "clear @p",
            "attribute @p minecraft:block_break_speed base set 1000",
            *commands,
        )
        self.wait(10)

    def run(self, *commands):
        if any("data get" in command for command in commands):
            commands = (f"say #{self.name} {self.tick}", *commands)
        self.events.append({"tick": self.tick, "commands": list(commands)})

    def ui(self, **action):
        self.events.append({"tick": self.tick, "ui": action})

    def step(self, ticks, keys="", **more):
        self.steps.append({"ticks": ticks, "keys": keys, "yaw": self.yaw, "pitch": self.pitch, **more})
        self.tick += ticks

    def wait(self, ticks):
        self.step(ticks)

    def use(self, wait=6):
        self.step(1, "V")
        self.wait(wait)

    def hit(self, wait=6):
        self.step(1, "C")
        self.wait(wait)

    def sneak_use(self, wait=6):
        self.step(3, "N")
        self.step(1, "NV")
        self.wait(wait)

    def slot(self, number):
        self.events.append({"tick": self.tick, "held_slot": number})
        self.wait(2)

    def close(self):
        self.ui(close="escape")
        self.wait(4)

    def click(self, slot, button=0, shift=False, wait=3):
        for mouse in ("press", "release"):
            self.ui(mouse=mouse, slot=slot, button=button, shift=shift)
            self.wait(1)
        self.wait(wait)

    def outside(self, button=0):
        for mouse in ("press", "release"):
            self.ui(mouse=mouse, x=-30, y=60, button=button)
            self.wait(1)
        self.wait(3)

    def key(self, key, hover, ctrl=False, wait=3):
        self.ui(key=key, hover=hover, ctrl=ctrl)
        self.wait(wait)

    def inventory(self, creative=False):
        self.ui(open="inventory")
        self.wait(6)
        if creative:  # the tab with the player's own slots
            for mouse in ("press", "release"):
                self.ui(mouse=mouse, x=182, y=150, button=0)
                self.wait(1)
            self.wait(3)

    def block(self, at=BLOCK):
        self.run(f"data get block {at}")
        self.wait(1)

    def dropped(self):
        self.run("execute as @e[type=item] run data get entity @s Item")
        self.wait(1)

    def pick_up(self):
        """Walks over what lies there and back."""
        self.wait(8)
        self.run("tp @p 0.5 4 2.5")
        self.wait(6)
        self.run("tp @p 0.5 4 0.5", "kill @e[type=item]")
        self.wait(4)

    def carried(self):
        self.run("data get entity @p Inventory", "data get entity @p equipment")
        self.wait(1)

    def write(self, folder):
        scene = {
            "name": self.name,
            "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": self.steps[0]["pitch"]},
            "wire": True,
            "all_packets": True,
            "play_packets": True,
            "entity_state": True,
            "settle": 20,
            "blocks": [
                {"from": [-6, 4, -6], "to": [6, 9, 8], "state": "minecraft:air"},
                {"from": [-6, 3, -6], "to": [6, 3, 8], "state": "minecraft:stone"},
            ],
            "events": self.events,
            "steps": self.steps,
            "cleanup": [
                "attribute @p minecraft:block_break_speed base reset",
                "kill @e[type=!minecraft:player]",
                "gamemode survival @p",
                "clear @p",
            ],
        }
        with open(os.path.join(folder, self.name + ".json"), "w", newline="\n") as file:
            file.write(json.dumps(scene, separators=(",", ":")) + "\n")


def hold(item, count=1, slot=0):
    return f"item replace entity @p hotbar.{slot} with {item} {count}"


PICK = hold("minecraft:netherite_pickaxe", slot=1)
SILK = hold('minecraft:netherite_pickaxe[enchantments={"minecraft:silk_touch":1}]', slot=1)


def round_trip(name, item, mode="survival", opens=False, tool=PICK, again=True, pitch=35.0, closes=False):
    """Places the block, looks into it, breaks it, picks it up, places it again."""
    scene = Scene(name, hold(item), tool, mode=mode, pitch=pitch)
    scene.use()
    if closes:
        scene.close()
    scene.block()
    scene.slot(1)
    if opens:
        scene.use()
        scene.close()
    scene.hit()
    scene.dropped()
    scene.pick_up()
    scene.carried()
    if again:
        scene.slot(0)
        scene.use()
        if closes:
            scene.close()
        scene.block()
        if opens:
            scene.slot(1)
            scene.use()
            scene.close()
    return scene


def boxes():
    red = "minecraft:red_shulker_box"
    full = f"{red}[container={ITEMS},{EXTRA}]"
    yield Scene("00_warmup")
    yield round_trip("10_box_full_survival", full, opens=True)
    yield round_trip("11_box_full_creative", full, "creative", opens=True)
    yield round_trip("12_box_empty_survival", red, opens=True)
    yield round_trip("13_box_empty_creative", red, "creative", opens=True)
    yield round_trip("14_box_named_creative", f"{red}[{EXTRA}]", "creative")
    yield round_trip("15_box_named_survival", f"{red}[{EXTRA}]")
    yield round_trip("16_box_plain_full", f"minecraft:shulker_box[container={ITEMS}]")

    # Filled by hand, broken, emptied by hand, broken again.
    for name, mode in (("17_box_by_hand", "survival"), ("18_box_by_hand_creative", "creative")):
        scene = Scene(name, hold(red), PICK, hold("minecraft:apple", 5, 2), mode=mode)
        scene.use()
        scene.slot(1)
        scene.use()
        scene.click(56, shift=True)  # the third slot of the hotbar: 27 + 27 + 2
        scene.close()
        scene.block()
        scene.hit()
        scene.dropped()
        scene.pick_up()
        scene.carried()
        scene.slot(0)
        scene.use()
        scene.slot(1)
        scene.use()
        scene.click(0, shift=True)
        scene.close()
        scene.block()
        scene.hit()
        scene.dropped()
        scene.pick_up()
        scene.carried()
        yield scene

    # A box must not go into a box, whatever the click.
    scene = Scene("19_box_in_box", hold(red, slot=2), f"setblock {BLOCK} {red}", hold(full, slot=3),
                  "item replace entity @p weapon.offhand with minecraft:white_shulker_box")
    scene.use()
    scene.click(56, shift=True)
    scene.click(56)
    scene.click(4)
    scene.click(56)
    scene.key(51, 5)  # the 3 key
    scene.key(70, 6)  # the off hand key
    scene.close()
    scene.block()
    scene.carried()
    yield scene

    # Commands and blasts.
    filled = red + '{Items:[{Slot:3b,id:"minecraft:apple",count:5}],CustomName:"Mine"}'
    scene = Scene("20_box_gone", "gamerule block_drops true")
    for how in (
        f"setblock {BLOCK} minecraft:air destroy",
        f"setblock {BLOCK} minecraft:air",
        f"setblock {BLOCK} minecraft:red_shulker_box[facing=east]",
        f"setblock {BLOCK} minecraft:blue_shulker_box",
        f"fill {BLOCK} {BLOCK} minecraft:stone destroy",
        'summon minecraft:tnt 0.5 4 3.5 {fuse:0,explosion_power:4.0f}',
        'summon minecraft:creeper 0.5 4 3.5 {Fuse:0s,ignited:1b}',
    ):
        scene.run("kill @e[type=!minecraft:player]", "fill -4 4 -4 4 8 6 minecraft:air",
                  "fill -4 3 -4 4 3 6 minecraft:stone", f"setblock {BLOCK} {filled}")
        scene.wait(3)
        scene.run("effect give @p minecraft:resistance 20 4 true", how)
        scene.wait(6)
        scene.dropped()
        scene.block()
    yield scene

    # Open while it is broken, also by command.
    scene = Scene("21_box_broken_while_open", hold("minecraft:apple", 5, 2), f"setblock {BLOCK} {filled}")
    scene.use()
    scene.click(56)
    scene.run(f"setblock {BLOCK} minecraft:air destroy")
    scene.wait(6)
    scene.dropped()
    scene.carried()
    yield scene

    lids = Scene("22_box_lid", f"setblock {BLOCK} {red}")
    lids.use(30)
    lids.close()
    lids.wait(20)
    lids.use(3)
    lids.close()
    lids.use(3)
    lids.close()
    lids.wait(20)
    yield lids

    # Adventure mode and a locked box.
    yield_lock = Scene("23_box_locked", f'setblock {BLOCK} {red}{{lock:{{items:"minecraft:stick"}}}}',
                       hold("minecraft:stick", slot=3), hold('minecraft:red_shulker_box[lock={items:"minecraft:stick"}]', slot=4), PICK)
    yield_lock.slot(1)
    yield_lock.use()
    yield_lock.slot(3)
    yield_lock.use()
    yield_lock.close()
    yield_lock.slot(1)
    yield_lock.hit()
    yield_lock.dropped()
    yield_lock.slot(4)
    yield_lock.use()
    yield_lock.block()
    yield_lock.slot(1)
    yield_lock.hit()
    yield_lock.dropped()
    yield yield_lock


ABOVE = [
    "air", "stone", "glass", "stone_slab[type=bottom]", "stone_slab[type=top]", "white_carpet", "torch", "oak_fence",
    "oak_leaves", "snow[layers=1]", "snow[layers=2]", "snow[layers=5]", "snow[layers=8]", "water", "cobweb", "chest",
    "red_shulker_box[facing=up]", "red_shulker_box[facing=down]", "oak_trapdoor[half=bottom,open=false]",
    "oak_trapdoor[half=top,open=false]", "oak_trapdoor[half=bottom,open=true]", "oak_pressure_plate", "rail",
    "ladder[facing=south]", "lantern", "farmland", "soul_sand", "iron_bars", "flower_pot", "scaffolding", "powder_snow",
    "end_rod", "stone_stairs[half=bottom,facing=north]", "stone_stairs[half=top,facing=north]", "cactus",
    "oak_sign", "hopper", "enchanting_table", "lightning_rod", "candle", "moving_piston", "barrier", "light",
]
BESIDE = ["stone", "stone_slab[type=bottom]", "stone_slab[type=top]", "white_carpet", "oak_fence", "torch",
          "oak_trapdoor[half=bottom,facing=north,open=true]", "oak_trapdoor[half=bottom,facing=south,open=true]",
          "stone_stairs[facing=south]", "stone_stairs[facing=north]", "chest"]


def covered():
    def one(scene, block, other, more=()):
        scene.run("kill @e[type=!minecraft:player]", "fill -4 4 -4 4 8 6 minecraft:air", f"setblock {BLOCK} minecraft:{block}")
        if other:
            scene.run(f"setblock {other}")
        for command in more:
            scene.run(command)
        scene.wait(4)
        scene.use(4)
        scene.close()

    half = (len(ABOVE) + 1) // 2
    for name, block in (("30_covered_box", "red_shulker_box"), ("31_covered_ender", "ender_chest[facing=north]")):
        for part, above in enumerate((ABOVE[:half], ABOVE[half:])):
            scene = Scene(f"{name}_{part + 1}", mode="creative")
            for state in above:
                one(scene, block, f"0 5 2 minecraft:{state} strict")
            yield scene
    scene = Scene("32_covered_beside", mode="creative")
    for state in BESIDE:
        one(scene, "red_shulker_box[facing=south]", f"0 4 3 minecraft:{state} strict")
    one(scene, "red_shulker_box[facing=south]", "0 5 2 minecraft:stone")
    one(scene, "red_shulker_box[facing=down]", None)
    one(scene, "red_shulker_box[facing=east]", "1 4 2 minecraft:stone")
    for block in ("red_shulker_box", "ender_chest[facing=north]", "chest[facing=north]"):
        for mob in ("pig", "cat", "armor_stand", "item_frame"):
            extra = ",Facing:1b" if mob == "item_frame" else ""
            one(scene, block, None, [f"summon minecraft:{mob} 0.5 5 2.5 {{NoAI:1b,NoGravity:1b{extra}}}"])
    yield scene
    # A covered box with a block in the hand: does the click go on to the block?
    scene = Scene("33_covered_holding", hold("minecraft:dirt", 5))
    for block, above in (("red_shulker_box", True), ("red_shulker_box", False), ("ender_chest[facing=north]", True), ("chest[facing=north]", True)):
        scene.run("fill -4 4 -4 4 8 6 minecraft:air", f"setblock {BLOCK} minecraft:{block}",
                  *(["setblock 0 5 2 minecraft:stone"] if above else []))
        scene.wait(4)
        scene.use(4)
        scene.close()
        scene.sneak_use(4)
        scene.close()
        scene.wait(4)
    scene.carried()
    yield scene


def ender():
    scene = Scene("40_ender_chest", hold(f"minecraft:ender_chest[{EXTRA}]", 2), SILK, hold("minecraft:apple", 5, 2),
                  "item replace entity @p enderchest.0 with minecraft:air", "item replace entity @p enderchest.3 with minecraft:diamond 4")
    scene.use()
    scene.block()
    scene.slot(1)
    scene.use(20)
    scene.click(56, shift=True)
    scene.click(3)
    scene.close()
    scene.wait(12)
    scene.run("data get entity @p EnderItems")
    scene.wait(1)
    scene.hit()
    scene.dropped()
    scene.pick_up()
    scene.slot(0)
    scene.use()
    scene.slot(1)
    scene.use()
    scene.close()
    scene.carried()
    yield scene
    scene = Scene("41_ender_chest_death", f"setblock {BLOCK} minecraft:ender_chest", "gamerule keep_inventory false",
                  "item replace entity @p enderchest.3 with minecraft:diamond 4")
    scene.use()
    scene.click(3)
    scene.run("data get entity @p EnderItems", "kill @p")
    scene.wait(6)
    scene.dropped()
    scene.events.append({"tick": scene.tick, "respawn": True})
    scene.wait(10)
    scene.run("data get entity @p EnderItems", "tp @p 0.5 4 0.5 0 35")
    scene.wait(6)
    scene.use()
    scene.close()
    scene.run("item replace entity @p enderchest.3 with minecraft:air")
    scene.wait(1)
    yield scene


def block_data():
    head = '{id:[I;1,2,3,4],name:"Somebody",properties:[{name:"textures",value:"e30="}]}'
    bees = '[{entity_data:{id:"minecraft:bee"},ticks_in_hive:0,min_ticks_in_hive:600}]'
    opens = ["chest", "trapped_chest", "copper_chest", "barrel", "furnace", "blast_furnace", "smoker", "hopper", "dispenser",
             "dropper", "crafter", "brewing_stand", "enchanting_table", "beacon"]
    for name in opens:
        extra = EXTRA
        if name not in ("enchanting_table", "beacon"):
            slot = {"furnace": 2, "blast_furnace": 2, "smoker": 2, "brewing_stand": 3}.get(name, 1)
            extra += f',container=[{{slot:{slot},item:{{id:"minecraft:stone",count:3}}}}],lock={{}}'
        yield round_trip(f"50_{name}", f"minecraft:{name}[{extra}]", opens=True)
    plain = {
        "ender_chest_pick": ("ender_chest", ""),
        "banner": ("white_banner", ',banner_patterns=[{pattern:"minecraft:cross",color:"blue"}],item_name="Flag",rarity="rare"'),
        "player_head": ("player_head", f',profile={head},note_block_sound="minecraft:block.bell.use"'),
        "skeleton_skull": ("skeleton_skull", ',note_block_sound="minecraft:block.bell.use"'),
        "bee_nest": ("bee_nest", f',bees={bees},block_state={{honey_level:"3"}}'),
        "beehive": ("beehive", f',bees={bees},block_state={{honey_level:"3"}}'),
        "decorated_pot": ("decorated_pot", ',pot_decorations=["minecraft:brick","minecraft:archer_pottery_sherd","minecraft:brick","minecraft:arms_up_pottery_sherd"],container=[{slot:0,item:{id:"minecraft:stone",count:3}}]'),
        "sign": ("oak_sign", ',block_entity_data={id:"minecraft:sign",front_text:{messages:["a","b","c","d"]}}'),
        "bed": ("white_bed", ""),
        "bell": ("bell", ""),
        "conduit": ("conduit", ""),
        "campfire": ("campfire", ',container=[{slot:0,item:{id:"minecraft:beef",count:1}}]'),
        "bookshelf": ("chiseled_bookshelf", ',container=[{slot:0,item:{id:"minecraft:book",count:1}}]'),
        "shelf": ("oak_shelf", ',container=[{slot:0,item:{id:"minecraft:book",count:1}}]'),
        "lectern": ("lectern", ',block_entity_data={id:"minecraft:lectern",Book:{id:"minecraft:writable_book",count:1}}'),
        "jukebox": ("jukebox", ',block_entity_data={id:"minecraft:jukebox",RecordItem:{id:"minecraft:music_disc_cat",count:1}}'),
        "golem_statue": ("copper_golem_statue", ',block_state={copper_golem_pose:"sitting"}'),
        "daylight_detector": ("daylight_detector", ""),
        "sculk_sensor": ("sculk_sensor", ""),
        "stone": ("stone", ""),
        "oak_log": ("oak_log", ',block_state={axis:"x"}'),
        "suspicious_sand": ("suspicious_sand", ',block_entity_data={id:"minecraft:brushable_block",item:{id:"minecraft:diamond",count:1}}'),
    }
    silk = {"bee_nest", "beehive", "campfire", "bookshelf", "sculk_sensor"}
    creative = {"banner", "player_head", "bee_nest", "beehive", "decorated_pot", "campfire", "bookshelf", "golem_statue", "sign"}
    for name, (block, more) in plain.items():
        item = f"minecraft:{block}[{EXTRA}{more}]"
        closes = name == "sign"
        yield round_trip(f"51_{name}", item, closes=closes)
        if name in silk:
            yield round_trip(f"52_{name}_silk", item, tool=SILK, closes=closes)
        if name in creative:
            yield round_trip(f"53_{name}_creative", item, "creative", closes=closes)
    yield round_trip("53_chest_creative", f'minecraft:chest[{EXTRA},container=[{{slot:1,item:{{id:"minecraft:stone",count:3}}}}]]', "creative")
    # Two named halves, and a named one beside one without a name.
    for name, left, right in (("54_double_both", "Left", "Right"), ("54_double_second", None, "Right"), ("54_double_first", "Left", None)):
        part = lambda type_, title: f"minecraft:chest[facing=north,type={type_}]" + (f'{{CustomName:"{title}"}}' if title else "")
        scene = Scene(name, f"setblock -1 4 2 {part('left', left)} strict", f"setblock {BLOCK} {part('right', right)} strict")
        scene.use()
        scene.close()
        yield scene
    # Furnace with work in it, named: both come back?
    scene = Scene("55_chest_locked", f'setblock {BLOCK} minecraft:chest{{lock:{{items:"minecraft:stick"}},CustomName:"Safe"}}',
                  hold("minecraft:dirt", 3), hold("minecraft:stick", slot=3))
    scene.use()
    scene.close()
    scene.slot(3)
    scene.use()
    scene.close()
    yield scene


def off_hand():
    def off(item, count=1):
        return f"item replace entity @p weapon.offhand with {item} {count}"

    cases = [
        ("pick_torch", ["minecraft:iron_pickaxe", 1], ["minecraft:torch", 2], {}),
        ("empty_stone", None, ["minecraft:stone", 2], {}),
        ("sword_last_stone", ["minecraft:iron_sword", 1], ["minecraft:stone", 1], {}),
        ("block_both", ["minecraft:dirt", 3], ["minecraft:stone", 3], {}),
        ("creative", ["minecraft:iron_pickaxe", 1], ["minecraft:torch", 1], {"mode": "creative"}),
        ("adventure", ["minecraft:iron_pickaxe", 1], ["minecraft:torch", 1], {"mode": "adventure"}),
        ("bread_full", ["minecraft:bread", 3], ["minecraft:torch", 3], {}),
        ("box", None, [f"minecraft:red_shulker_box[container={ITEMS},{EXTRA}]", 1], {}),
        ("box_creative", None, [f"minecraft:red_shulker_box[container={ITEMS},{EXTRA}]", 1], {"mode": "creative"}),
        ("sign", ["minecraft:stick", 1], ["minecraft:oak_sign", 2], {}),
    ]
    for name, main, other, more in cases:
        commands = [off(*other)] + ([hold(*main)] if main else [])
        scene = Scene(f"60_off_{name}", *commands, **more)
        for yaw in (0.0, 90.0, -90.0):
            scene.yaw = yaw
            scene.wait(3)
            scene.use()
            if name == "sign":
                scene.close()
        scene.yaw = 0.0
        scene.block()
        scene.carried()
        yield scene
    scene = Scene("61_off_at_chest", off("minecraft:torch", 3), hold("minecraft:iron_pickaxe"), f"setblock {BLOCK} minecraft:chest[facing=north]")
    scene.use()
    scene.close()
    scene.sneak_use()
    scene.carried()
    yield scene
    # A main hand block that cannot stand there: the other hand's turn?
    scene = Scene("62_off_after_refused", off("minecraft:stone", 3), hold("minecraft:wheat_seeds", 3))
    scene.use()
    scene.carried()
    yield scene


def pick_up():
    slots = [("hotbar.0", 2), ("hotbar.2", 5), ("hotbar.6", 1), ("inventory.4", 4), ("weapon.offhand", 3)]
    layout = [f"item replace entity @p {slot} with minecraft:stone {count}" for slot, count in slots]
    drop = lambda count, item="minecraft:stone": (
        "execute at @p run summon minecraft:item ~ ~ ~ "
        f'{{Item:{{id:"{item}",count:{count}}},PickupDelay:0s}}'
    )
    scene = Scene("70_pick_up", *layout)
    scene.slot(2)
    for count in (1, 40, 40, 40, 40, 40, 40, 40, 40):
        scene.run(drop(count))
        scene.wait(4)
    scene.carried()
    yield scene
    scene = Scene("71_give", *layout)
    scene.slot(2)
    for count in (1, 40, 40, 40, 40, 40, 40, 40, 40, 200):
        scene.run(f"give @p minecraft:stone {count}")
        scene.wait(4)
    scene.carried()
    yield scene
    # What lies on the cursor or in the grid when a window closes.
    def closing(name, window):
        scene = Scene(name, *layout, "item replace entity @p inventory.20 with minecraft:stone 64",
                      "item replace entity @p inventory.21 with minecraft:stone 64",
                      "item replace entity @p inventory.22 with minecraft:stone 64",
                      f"setblock {BLOCK} minecraft:{window or 'air'}")
        scene.slot(2)
        for number in (20, 21, 22):
            first = {"chest": 27, "crafting_table": 10}.get(window, 9)
            if window:
                scene.use()
            else:
                scene.inventory()
            scene.click(first + number)
            if window == "crafting_table" or name.endswith("grid"):
                scene.click(1)
            scene.close()
            scene.wait(4)
        scene.carried()
        return scene

    yield closing("72_close_chest", "chest")
    yield closing("73_close_table_grid", "crafting_table")
    yield closing("74_close_own", None)
    yield closing("75_close_own_grid", None)

    full = [f"item replace entity @p container.{slot} with minecraft:dirt 64" for slot in range(36)]
    scene = Scene("76_pick_up_full", *full)
    scene.run(drop(5))
    scene.wait(6)
    scene.dropped()
    scene.run("kill @e[type=item]", "item replace entity @p weapon.offhand with minecraft:stone 60", drop(9))
    scene.wait(6)
    scene.dropped()
    scene.run("kill @e[type=item]", "item replace entity @p weapon.offhand with minecraft:dirt 64", drop(5))
    scene.wait(6)
    scene.dropped()
    scene.carried()
    yield scene
    scene = Scene("77_pick_up_full_creative", *full, mode="creative")
    scene.run(drop(5))
    scene.wait(6)
    scene.dropped()
    scene.carried()
    yield scene
    scene = Scene("78_pick_up_sixteen", "item replace entity @p weapon.offhand with minecraft:ender_pearl 14",
                  "item replace entity @p hotbar.5 with minecraft:ender_pearl 15",
                  'item replace entity @p hotbar.7 with minecraft:ender_pearl[custom_name="Other"] 2')
    scene.slot(4)
    for _ in range(3):
        scene.run(drop(9, "minecraft:ender_pearl"))
        scene.wait(4)
    scene.carried()
    yield scene


def creative_throw():
    scene = Scene("80_creative_throw", hold("minecraft:stone", 40), hold('minecraft:iron_sword[custom_name="Mine",damage=7]', slot=1),
                  hold("minecraft:dirt", 30, 2), mode="creative", pitch=0.0)
    scene.inventory(True)
    scene.click(36)
    scene.outside()
    scene.click(37)
    scene.outside()
    scene.click(38)
    for _ in range(3):
        scene.outside(1)
    scene.outside()
    scene.close()
    scene.wait(6)
    scene.dropped()
    yield scene
    scene = Scene("81_creative_drop_key", hold("minecraft:stone", 40), hold("minecraft:dirt", 30, 2), mode="creative", pitch=0.0)
    scene.inventory(True)
    for _ in range(3):
        scene.key(81, 36)
    scene.key(81, 38, ctrl=True)
    scene.close()
    scene.wait(6)
    scene.dropped()
    yield scene
    # How many in a short time.
    scene = Scene("82_creative_many", *[hold("minecraft:stone", 64, slot) for slot in range(9)], mode="creative", pitch=-60.0)
    scene.inventory(True)
    for tick in range(60):
        for _ in range(8):
            scene.ui(key=81, hover=36 + tick // 8)
        scene.wait(1)
    scene.wait(20)
    scene.dropped()
    for _ in range(6):
        scene.wait(20)
        scene.key(81, 44)
    scene.close()
    yield scene


def bundles():
    held = '[{id:"minecraft:stone",count:3},{id:"minecraft:dirt",count:4},{id:"minecraft:apple",count:5}]'
    bundle = f"minecraft:bundle[bundle_contents={held}]"
    # The wheel chooses, the right click takes: in the own inventory and in a chest.
    for name, window in (("90_bundle_wheel_own", None), ("91_bundle_wheel_chest", "chest")):
        scene = Scene(name, f"item replace entity @p inventory.0 with {bundle}", f"setblock {BLOCK} minecraft:{window or 'air'}")
        if window:
            scene.use()
            x, y, slot = 16, 93, 27
        else:
            scene.inventory()
            x, y, slot = 16, 92, 9
        for turns in (1, 2, 0):
            scene.ui(mouse="move", x=x, y=y)
            scene.wait(2)
            for _ in range(turns):
                scene.ui(x=x, y=y, scroll=-1)
                scene.wait(3)
            scene.click(slot, button=1)
            scene.click(slot + 2 + turns)
        scene.close()
        scene.carried()
        yield scene


def more():
    yield Scene("00_warmup")
    # What lies in a box or a bundle on the ground when that is destroyed.
    red, bundle = "minecraft:red_shulker_box", "minecraft:bundle"
    held = '{id:"minecraft:apple",count:5},{id:"minecraft:stone",count:7}'
    box = f'{{id:"{red}",count:1,components:{{"minecraft:container":[{{slot:0,item:{{id:"minecraft:apple",count:5}}}},{{slot:4,item:{{id:"minecraft:stone",count:7}}}}]}}}}'
    full = f'{{id:"{bundle}",count:1,components:{{"minecraft:bundle_contents":[{held}]}}}}'
    scene = Scene("24_item_destroyed")
    for item in (box, full):
        for block, after in (("minecraft:lava", 12), ("minecraft:fire", 12), ("minecraft:cactus", 12), ("minecraft:air", 12)):
            scene.run("kill @e[type=!minecraft:player]", "fill -1 3 3 1 5 5 minecraft:stone", "fill 0 4 4 0 5 4 minecraft:air",
                      f"setblock 0 4 4 {block} strict", f"summon minecraft:item 0.5 4.5 4.5 {{Item:{item},PickupDelay:200s}}")
            if block.endswith("air"):
                scene.wait(2)
                scene.run("damage @e[type=minecraft:item,limit=1] 10 minecraft:explosion")
            scene.wait(after)
            scene.dropped()
    yield scene

    covers = ["cocoa[age=0,facing=north]", "cocoa[age=2,facing=north]", "iron_chain[axis=x]", "brewing_stand", "big_dripleaf[tilt=none]",
              "lantern[hanging=true]", "stone_button[face=wall,facing=north]", "skeleton_skull", "skeleton_wall_skull[facing=north]",
              "grindstone[face=ceiling]", "bell[attachment=ceiling]", "end_rod[facing=north]", "honey_block", "sweet_berry_bush",
              "bamboo", "amethyst_cluster[facing=up]", "oak_hanging_sign", "white_banner", "piston_head[facing=down]", "white_bed", "cake", "turtle_egg"]
    scene = Scene("34_covered_box_3", mode="creative")
    for state in covers:
        scene.run("kill @e[type=!minecraft:player]", "fill -4 4 -4 4 8 6 minecraft:air", f"setblock {BLOCK} {red}", f"setblock 0 5 2 minecraft:{state} strict")
        scene.wait(4)
        scene.use(4)
        scene.close()
    yield scene

    pot = f'minecraft:decorated_pot[{EXTRA},pot_decorations=["minecraft:brick","minecraft:archer_pottery_sherd","minecraft:brick","minecraft:arms_up_pottery_sherd"]]'
    yield round_trip("56_pot_by_hand", pot, tool=hold("minecraft:stick", slot=1))
    # On a wall: the block is another one, the item is the same.
    head = '{id:[I;1,2,3,4],name:"Somebody"}'
    for name, item in (("57_wall_banner", f'minecraft:white_banner[{EXTRA},banner_patterns=[{{pattern:"minecraft:cross",color:"blue"}}]]'),
                       ("57_wall_head", f"minecraft:player_head[{EXTRA},profile={head}]"), ("57_wall_skull", f"minecraft:zombie_head[{EXTRA}]")):
        scene = Scene(name, hold(item), "setblock 0 5 2 minecraft:stone", pitch=5.0)
        scene.use()
        scene.block("0 5 1")
        scene.pitch = 0.0
        scene.slot(1)
        scene.hit()
        scene.dropped()
        yield scene


FOLDERS = {
    "1.21.11-own-boxes": (boxes, covered),
    "1.21.11-own-ender-chests": (ender,),
    "1.21.11-own-block-items": (block_data,),
    "1.21.11-own-off-hand": (off_hand,),
    "1.21.11-own-pick-up": (pick_up,),
    "1.21.11-own-creative-throw": (creative_throw,),
    "1.21.11-own-bundles": (bundles,),
    "1.21.11-own-boxes-more": (more,),
}


def varint(data, at=0):
    value = shift = 0
    while True:
        value |= (data[at] & 127) << shift
        at, shift = at + 1, shift + 7
        if data[at - 1] < 128:
            return value, at


def item_entity(packet):
    """The entity and the stack of a Set Entity Data packet about an item on the ground."""
    if packet["type"] != "recv_set_entity_data":
        return None
    data = bytes.fromhex(packet["wire"])
    entity, at = varint(data)
    if data[at : at + 2] != bytes([8, 7]) or data[-1] != 255:
        return None
    return entity, data[at + 2 : -1].hex()


class Trace:
    def __init__(self, folder, name):
        found = glob.glob(os.path.join(folder, "**", f"{name}.json"), recursive=True)
        self.ticks = json.load(open(found[0], encoding="utf-8"))["ticks"]

    def packets(self, first=0, last=1 << 30):
        for tick in self.ticks:
            if first <= tick["tick"] < last:
                for packet in tick.get("packets", []):
                    yield tick["tick"], packet

    def given(self, slot):
        for _, packet in self.packets(0, 3):
            if packet["type"] == "recv_container_set_slot":
                data = bytes.fromhex(packet["wire"])
                _, at = varint(data)
                _, at = varint(data, at)
                if int.from_bytes(data[at : at + 2], "big") == slot and data[at + 2 :] != b"\0":
                    return data[at + 2 :].hex()
        raise SystemExit(f"nothing was put into slot {slot}")

    def broken(self):
        """What lay on the ground within four ticks of every dig, in the order it came."""
        digs = [tick for tick, packet in self.packets() if packet["type"] == "dig" and packet["action"] == "START_DESTROY_BLOCK"]
        out = []
        for dig in digs:
            stacks, places = {}, []
            for _, packet in self.packets(dig, dig + 5):
                found = item_entity(packet)
                if found:
                    stacks[found[0]] = found[1]
                elif packet["type"] == "recv_add_entity":
                    data = bytes.fromhex(packet["wire"])
                    _, at = varint(data)
                    places.append(data[at + 17 : at + 41].hex())
            out.append({"stacks": list(stacks.values()), "centred": all(p == CENTRE for p in places)})
        return out

    def titles(self):
        return [packet["wire"] for _, packet in self.packets() if packet["type"] == "recv_open_screen"]


# The middle of the block at 0 4 2, as three doubles.
CENTRE = "3fe0000000000000" + "4012000000000000" + "4004000000000000"


def full_state(blocks, text):
    """`snow[layers=2]` with all its properties, the others as they are by default."""
    name, _, given = text.partition("[")
    wanted = dict(pair.split("=") for pair in given.rstrip("]").split(",") if pair)
    default = next(state for state in blocks["minecraft:" + name]["states"] if state.get("default"))
    properties = {**default.get("properties", {}), **wanted}
    return name + ("[" + ",".join(f"{k}={v}" for k, v in sorted(properties.items())) + "]" if properties else "")


def covers(folder, blocks, scene):
    """Which block beside a box keeps it shut."""
    trace, out = Trace(folder, scene.name), []
    opened = [tick for tick, packet in trace.packets() if packet["type"] == "recv_open_screen"]
    setups = [event for event in scene.events if any(command.startswith("setblock") for command in event.get("commands", []))]
    begun = {}
    for event in setups:
        for command in event["commands"]:
            if command.startswith("setblock"):
                begun.setdefault(event["tick"], []).append(command.split(" ", 4)[1:])
    ends = list(begun)[1:] + [1 << 30]
    for (tick, placed), end in zip(begun.items(), ends):
        states = []
        for x, y, z, state in placed:
            state = state.removesuffix(" strict").removeprefix("minecraft:")
            states.append({"at": [int(x), int(y) - 4, int(z) - 2], "state": full_state(blocks, state)})
        if len(states) > 1:
            out.append({"block": states[0]["state"], "beside": states[1], "opens": any(tick < t < end for t in opened)})
    return out


def trip(folder, scene, slot=36, digs=slice(0, 2)):
    """A block that was placed, opened and broken: the item before, the title, the items after."""
    trace = Trace(folder, scene.name)
    data = [packet["wire"] for _, packet in trace.packets() if packet["type"] == "recv_block_entity_data"]
    out = {
        "mode": "creative" if "creative" in scene.name else "survival",
        "item": trace.given(slot),
        "titles": trace.titles()[:1],
        "broken": trace.broken()[digs],
    }
    return {**out, "data": data[0]} if data else out


def boxes_trace(folder, blocks):
    trips = {}
    for scene in boxes():
        if scene.name[:2] in ("10", "11", "12", "13", "14", "15", "16", "17", "18"):
            trips[scene.name[3:]] = trip(folder, scene)
        elif scene.name == "23_box_locked":
            trips["box_locked"] = {**trip(folder, scene, 40, slice(1, 2)), "titles": []}
    shut = []
    for group in (covered, more):
        for scene in group():
            if scene.name.startswith(("30_covered_box", "32_covered", "34_covered")):
                shut += [one for one in covers(folder, blocks, scene) if "shulker" in one["block"]]
    return {"broken": trips, "covered": shut}


def ender_trace(folder, blocks):
    scenes = [scene for scene in covered() if scene.name.startswith("31_")]
    return {"covered": [one for scene in scenes for one in covers(folder, blocks, scene)]}


def block_items_trace(folder, blocks):
    scenes = [scene for group in (block_data, more) for scene in group()]
    wanted = [scene for scene in scenes if scene.name[:3] in ("50_", "51_", "52_", "53_", "56_", "57_")]
    return {scene.name: trip(folder, scene, digs=slice(0, 1)) for scene in wanted}


def counts(trace, first, last):
    """The slots of the own menu that the server told between two ticks, and how many lie in each."""
    slots = {}
    for _, packet in trace.packets(first, last):
        if packet["type"] == "recv_container_set_slot":
            data = bytes.fromhex(packet["wire"])
            window, at = varint(data)
            _, at = varint(data, at)
            slot = int.from_bytes(data[at : at + 2], "big")
            if window == 0 and slot >= 9:
                slots[str(slot)] = varint(data, at + 2)[0]
    return slots


def pick_up_trace(folder, blocks):
    out = {}
    for scene in pick_up():
        if scene.name.startswith(("76_", "77_")):
            continue
        trace = Trace(folder, scene.name)
        pearl = scene.name == "78_pick_up_sixteen"
        layout = counts(trace, 0, 3)
        if pearl:
            del layout["43"]  # the ones with another name
        steps = []
        if scene.name.startswith("7") and not scene.name.startswith(("70", "71", "78")):
            closes = [tick for tick, packet in trace.packets() if packet["type"] == "close_window"]
            for number, tick in enumerate(closes):
                steps.append({"adds": 64, "slots": {str(29 + number): 0, **counts(trace, tick, tick + 3)}})
        else:
            for event in scene.events:
                for command in event.get("commands", []):
                    found = re.search(r"give @p minecraft:stone (\d+)|count:(\d+)\},PickupDelay", command)
                    if found:
                        steps.append({"adds": int(found[1] or found[2]), "slots": counts(trace, event["tick"], event["tick"] + 4)})
        out[scene.name] = {"item": "ender_pearl" if pearl else "stone", "selected": 4 if pearl else 2, "layout": layout, "steps": steps}
    return out


WRITERS = {
    "1.21.11-own-boxes": boxes_trace,
    "1.21.11-own-ender-chests": ender_trace,
    "1.21.11-own-block-items": block_items_trace,
    "1.21.11-own-pick-up": pick_up_trace,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--trace", help="folder with the recordings")
    parser.add_argument("--blocks", help="blocks.json of the game's own reports")
    args = parser.parse_args()
    if args.trace:
        blocks = json.load(open(args.blocks, encoding="utf-8"))
        for name, writer in WRITERS.items():
            os.makedirs(os.path.join(TRACES, name), exist_ok=True)
            with open(os.path.join(TRACES, name, "answers.json"), "w", newline="\n") as file:
                file.write(json.dumps(writer(args.trace, blocks), indent=1) + "\n")
        return
    for name, groups in FOLDERS.items():
        folder = os.path.join(SCENES, name)
        os.makedirs(folder, exist_ok=True)
        for old in glob.glob(os.path.join(folder, "*.json")):
            os.remove(old)
        scenes = [scene for group in groups for scene in group()]
        for scene in scenes:
            scene.write(folder)
        print(name, len(scenes), "scenes,", sum(scene.tick for scene in scenes), "ticks")


if __name__ == "__main__":
    main()
