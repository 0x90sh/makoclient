#!/usr/bin/env python3
"""Status effects on the real 1.21.11 server, as a black box (no game code is read).

Starts the server with a small data pack of ours and lets two players without a client join. A tick function
plays one scene after the other: commands on fixed ticks, and for what only a player can do (eat, hit, fall,
respawn, leave) the first player acts when it hears of the tick. At the start of every tick the function also
says in the chat what the player's data holds, so every packet lies between the two ticks it belongs to.

OUT/scenes.jsonl has one line per scene: what was played, and `log`, a list of
  ["t", tick, health, food, saturation, exhaustion, absorption, air, fire, hurt time, fall distance, effects, mobs]
  ["p", who, packet id, body]      who: 0 the player, 1 somebody who stands beside it
OUT/files.json has the player's saved file after it left with effects.

Usage: effects.py --work DIR --out DIR [--only PREFIX ...]
       effects.py --reduce DIR --out FILE    the scenes of crates/mako-difftest/tests/effects_1211.rs, small
"""

import argparse
import glob
import gzip
import importlib.util
import json
import os
import re
import shutil
import struct
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, "..", path))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = load("oracle", "worldgen-oracle/oracle.py")
guest = load("lan_guest", "lan-guest.py")

PORT = 25597
NAMES = ("Probe", "Watcher")
RESET = -100
FIRST = -2
# Chunks, light, keep alives, the other players' list, time and the like say nothing about effects.
IGNORED = {0x0A, 0x0B, 0x0C, 0x27, 0x2B, 0x2C, 0x2F, 0x3B, 0x44, 0x5C, 0x5D, 0x5E, 0x6F, 0x80, 0x84}
FIELDS = [
    "Health", "foodLevel", "foodSaturationLevel", "foodExhaustionLevel", "AbsorptionAmount", "Air", "Fire",
    "HurtTime", "fall_distance", "active_effects",
]  # fmt: skip
ME = "@a[name=Probe,limit=1]"


def give(effect, seconds, amplifier=0, hide=False, who=ME):
    return f"effect give {who} {effect} {seconds} {amplifier}" + (" true" if hide else "")


def cloud(effects):
    """Effects with flags that /effect cannot give."""
    return (
        "execute at " + ME + " run summon area_effect_cloud ~ ~ ~ {Radius:3f,Duration:12,WaitTime:0,"
        f"potion_duration_scale:1f,potion_contents:{{custom_effects:[{effects}]}}}}"
    )


SCENES = []


def scene(name, length, commands=None, acts=None, setup=(), rate=100, mobs=False, patient=False):
    """`mobs`: say what those with the tag `probe` have. `patient`: a dead player waits for the act `respawn`."""
    SCENES.append({
        "name": name, "length": length, "setup": list(setup), "rate": rate, "mobs": mobs, "patient": patient,
        "commands": {int(k): [v] if isinstance(v, str) else list(v) for k, v in (commands or {}).items()},
        "acts": {int(k): v for k, v in (acts or {}).items()},
    })  # fmt: skip


def hurt(amount, kind="generic"):
    return f"damage {ME} {amount} {kind}"


HEAL = give("instant_health", 1, 10)


def build(effects, food, potions):
    for name in effects:
        scene(f"each_{name}", 130, {0: give(name, 3), 70: give(name, 5, 1), 90: f"effect clear {ME} {name}"})
    for name in potions:
        scene(f"contents_{name}", 20, {
            0: "execute at " + ME + " run summon area_effect_cloud ~ ~ ~ {Radius:3f,Duration:12,WaitTime:0,"
            f"potion_duration_scale:1f,potion_contents:{{potion:{name}}}}}"})  # fmt: skip
    # Stacking: speed II for 5 seconds is there, then another speed comes.
    have = give("speed", 5, 1)
    for label, new in {
        "weaker_shorter": give("speed", 3, 0), "weaker_longer": give("speed", 9, 0),
        "same_shorter": give("speed", 3, 1), "same_longer": give("speed", 9, 1),
        "stronger_shorter": give("speed", 2, 2), "stronger_longer": give("speed", 9, 2),
        "stronger_infinite": give("speed", "infinite", 2), "weaker_infinite": give("speed", "infinite", 0),
        "same_infinite": give("speed", "infinite", 1),
        "weaker_shorter_hidden": give("speed", 3, 0, True), "same_shorter_hidden": give("speed", 3, 1, True),
        "same_longer_hidden": give("speed", 9, 1, True),
    }.items():  # fmt: skip
        scene(f"stack_{label}", 200, {0: have, 10: new})
    for label, new in {
        "infinite_then_weaker": give("speed", 3, 0), "infinite_then_same": give("speed", 3, 1),
        "infinite_then_stronger": give("speed", 3, 2),
    }.items():
        scene(f"stack_{label}", 90, {0: give("speed", "infinite", 1), 10: new})
    scene("stack_same_ticks", 130, {0: [have, have], 10: have})
    scene("stack_three_up", 260, {0: give("speed", 11, 0), 5: give("speed", 7, 1), 10: give("speed", 3, 2)})
    scene("stack_three_down", 260, {0: give("speed", 3, 2), 5: give("speed", 7, 1), 10: give("speed", 11, 0)})
    scene("stack_three_mixed", 260, {0: give("speed", 3, 3), 5: give("speed", 11, 0), 10: give("speed", 7, 1)})
    scene("stack_hidden_replaced", 260, {
        0: give("speed", 9, 0), 5: give("speed", 3, 2), 10: give("speed", 11, 0), 15: give("speed", 5, 1)})  # fmt: skip
    scene("stack_cleared", 60, {0: give("speed", 9, 0), 5: give("speed", 3, 1), 20: f"effect clear {ME} speed"})
    scene("stack_haste_same_tick", 90, {0: [give("haste", 3, 0), give("haste", 2, 1)]})
    for label, pair in {
        "ambient_over_plain": ("", "ambient:1b"), "plain_over_ambient": ("ambient:1b", ""),
        "no_icon_over_plain": ("", "show_icon:0b"), "plain_over_no_icon": ("show_icon:0b", ""),
        "no_particles_over_plain": ("", "show_particles:0b"), "plain_over_no_particles": ("show_particles:0b", ""),
        "all_over_plain": ("", "ambient:1b,show_particles:0b,show_icon:0b"),
    }.items():  # fmt: skip
        first, second = ((f",{p}" if p else "") for p in pair)
        scene(f"flags_{label}", 110, {
            0: cloud("{id:speed,duration:60,amplifier:0b" + first + "}"),
            20: cloud("{id:speed,duration:20,amplifier:0b" + second + "}")})  # fmt: skip
        scene(f"flags_longer_{label}", 130, {
            0: cloud("{id:speed,duration:40,amplifier:0b" + first + "}"),
            20: cloud("{id:speed,duration:60,amplifier:0b" + second + "}")})  # fmt: skip
    scene("flags_two", 90, {0: cloud("{id:speed,duration:60,amplifier:0b,ambient:1b}"), 20: give("haste", 1)})
    # What ticks.
    low = {0: hurt(19, "generic_kill")}
    for amplifier in range(7):
        scene(f"tick_regeneration_{amplifier}", 260, {**low, 30: give("regeneration", 11, amplifier)})
        scene(f"tick_poison_{amplifier}", 260, {0: give("poison", 11, amplifier)})
        scene(f"tick_wither_{amplifier}", 260, {0: give("wither", 11, amplifier)})
    for effect in ("regeneration", "poison", "wither"):
        start = low if effect == "regeneration" else {}
        for seconds in (7, 8, "infinite"):
            scene(f"tick_{effect}_for_{seconds}", 200, {**start, 30: give(effect, seconds, 0)})
        scene(f"tick_{effect}_again", 200, {
            **start, 30: give(effect, 6, 0), 50: give(effect, 7, 0), 75: give(effect, 3, 1)})  # fmt: skip
    scene("tick_poison_low", 200, {0: hurt(17.5, "generic_kill"), 30: give("poison", 8, 1)})
    scene("tick_regeneration_poison", 200, {
        0: hurt(10, "generic_kill"), 30: [give("regeneration", 8), give("poison", 8)]})  # fmt: skip
    scene("tick_poison_wither", 200, {0: [give("poison", 8, 1), give("wither", 8, 1)]})
    scene("tick_poison_after_hit", 120, {0: give("poison", 6), 20: hurt(3), 49: hurt(0.5), 60: hurt(5)})
    scene("tick_wither_kills", 200, {0: hurt(17, "generic_kill"), 30: give("wither", 20, 1)})
    scene("tick_regeneration_natural", 200, {
        0: hurt(10, "generic_kill"), 30: give("regeneration", 8)},
        setup=["gamerule minecraft:natural_health_regeneration true"])  # fmt: skip
    for amplifier in (0, 1, 2, 4, 255):
        scene(f"tick_hunger_{amplifier}", 110, {0: give("hunger", 5, amplifier)})
    for amplifier in (0, 1, 3):
        scene(f"tick_saturation_{amplifier}", 140, {0: give("hunger", 4, 255), 90: give("saturation", 1, amplifier),
            110: give("saturation", 4, amplifier)})  # fmt: skip
    scene("tick_saturation_cloud", 140, {0: give("hunger", 4, 255), 90: cloud("{id:saturation,duration:7,amplifier:0b}")})
    for amplifier in range(5):
        scene(f"instant_health_{amplifier}", 45, {**low, 30: give("instant_health", 1, amplifier)})
        scene(f"instant_damage_{amplifier}", 45, {0: give("instant_damage", 1, amplifier)})
    scene("instant_long", 60, {**low, 30: give("instant_health", 8, 0)})
    scene("instant_damage_infinite", 60, {0: give("instant_damage", "infinite", 0)})
    scene("instant_twice", 60, {0: give("instant_damage", 1, 0), 3: give("instant_damage", 1, 0), 6: give("instant_damage", 1, 1)})
    # Hearts on top.
    for amplifier in range(4):
        scene(f"absorption_{amplifier}", 130, {
            0: give("absorption", 5, amplifier), 20: hurt(3), 40: hurt(4), 60: hurt(6)})  # fmt: skip
    scene("absorption_again", 200, {
        0: give("absorption", 5), 20: hurt(3), 40: give("absorption", 5), 60: hurt(3), 80: give("absorption", 8),
        100: hurt(1.5), 120: give("absorption", 2, 1), 130: hurt(3)})  # fmt: skip
    scene("absorption_hidden", 200, {0: give("absorption", 8), 20: give("absorption", 2, 2), 30: hurt(2)})
    scene("absorption_weaker", 100, {0: give("absorption", 4, 1), 20: hurt(6), 40: give("absorption", 3, 0)})
    scene("absorption_cleared", 60, {0: give("absorption", 5), 20: f"effect clear {ME}"})
    scene("absorption_health_regeneration", 90, {0: [give("absorption", 4), hurt(2)], 20: HEAL})
    scene("absorption_exact", 60, {0: give("absorption", 2), 20: hurt(4), 30: hurt(1)})
    for amplifier in (0, 1, 4):
        scene(f"health_boost_{amplifier}", 130, {
            0: give("health_boost", 5, amplifier), 20: HEAL, 50: hurt(3), 75: HEAL})  # fmt: skip
    scene("health_boost_kept_low", 90, {0: [hurt(5), give("health_boost", 3)], 30: HEAL, 50: hurt(6)})
    # Damage that is taken.
    kinds = [
        "generic", "mob_attack", "in_fire", "on_fire", "lava", "hot_floor", "campfire", "magic", "indirect_magic", "starve", "drown",
        "fall", "freeze", "wither", "sonic_boom", "cactus", "out_of_world", "generic_kill", "explosion", "thorns",
    ]  # fmt: skip
    for label, effect in {"none": None, "resistance_0": ("resistance", 0), "resistance_3": ("resistance", 3),
                          "resistance_4": ("resistance", 4), "resistance_9": ("resistance", 9),
                          "fire_resistance": ("fire_resistance", 0)}.items():  # fmt: skip
        commands = {0: give(effect[0], "infinite", effect[1])} if effect else {}
        for n, kind in enumerate(kinds):
            commands[10 + 25 * n] = hurt(7, kind)
            commands[30 + 25 * n] = HEAL
        scene(f"damage_{label}", 10 + 25 * len(kinds), commands)
    armour = [
        f"item replace entity {ME} armor.{slot} with diamond_{item}"
        for slot, item in (("head", "helmet"), ("chest", "chestplate"), ("legs", "leggings"), ("feet", "boots"))
    ]
    for amplifier in (0, 1, 2):
        scene(f"damage_armoured_{amplifier}", 90, {
            0: [give("resistance", "infinite", amplifier), give("absorption", "infinite")],
            20: hurt(13, "mob_attack"), 45: hurt(9, "magic")}, setup=armour)  # fmt: skip
    scene("damage_resisted_cooldown", 60, {
        0: give("resistance", "infinite", 1), 10: hurt(5), 13: hurt(4), 15: hurt(8)})  # fmt: skip
    here = "execute at " + ME + " run setblock ~ ~ ~ "
    for block in ("fire", "soul_fire", "lava", "magma_block"):
        put = here + block if block != "magma_block" else "execute at " + ME + " run setblock ~ ~-1 ~ magma_block"
        scene(f"burn_{block}_resisting", 120, {
            0: [give("fire_resistance", 3)], 5: put, 90: here + "air"})  # fmt: skip
    scene("burn_then_resist", 120, {0: here + "fire", 30: here + "air", 40: give("fire_resistance", 2)})
    # Under water.
    tank = [
        "fill 6 99 6 10 104 10 glass", "fill 7 100 7 9 103 9 water", f"tp {ME} 8.5 100 8.5",
    ]  # fmt: skip
    for label, commands, length in (
        ("none", {}, 420),
        ("water_breathing", {50: give("water_breathing", 2)}, 150),
        ("conduit_power", {50: give("conduit_power", 2)}, 150),
        ("breath_of_the_nautilus", {50: give("breath_of_the_nautilus", 2)}, 150),
        ("water_breathing_late", {350: give("water_breathing", 2)}, 420),
        ("out", {60: f"tp {ME} 0.5 100 0.5"}, 120),
    ):
        scene(f"water_{label}", length, commands, setup=tank)
    # Falls: the player moves down as a client would and lands on the ground.
    for label, effect, height in (
        ("none", None, 9), ("jump_boost_0", ("jump_boost", 0), 9), ("jump_boost_1", ("jump_boost", 1), 9),
        ("jump_boost_4", ("jump_boost", 4), 12), ("slow_falling", ("slow_falling", 0), 9),
        ("levitation", ("levitation", 0), 9), ("none_4", None, 4), ("jump_boost_0_4", ("jump_boost", 0), 4),
        ("none_half", None, 9.5), ("jump_boost_half", ("jump_boost", 0), 9.5),
    ):  # fmt: skip
        commands = {0: f"tp {ME} 0.5 {100 + height} 0.5"}
        if effect:
            commands[1] = give(effect[0], "infinite", effect[1])
        scene(f"fall_{label}", 50, commands, {5: [["fall", 100.0]]}, rate=40)
    scene("fall_slow_midway", 60, {0: f"tp {ME} 0.5 120 0.5", 18: give("slow_falling", 1)}, {5: [["fall", 100.0]]}, rate=40)
    scene("fall_levitation_midway", 60, {0: f"tp {ME} 0.5 120 0.5", 18: give("levitation", 1)}, {5: [["fall", 100.0]]}, rate=40)
    # Hits.
    zombie = ["summon zombie 0.5 100 2.2 {NoAI:1b,Silent:1b,Tags:['probe'],PersistenceRequired:1b,attributes:[{id:'minecraft:armor',base:0}]}"]
    for weapon in ("air", "iron_sword"):
        for label, effect in {"none": None, "strength_0": ("strength", 0), "strength_1": ("strength", 1),
                              "weakness_0": ("weakness", 0), "weakness_1": ("weakness", 1)}.items():  # fmt: skip
            commands = {0: f"item replace entity {ME} weapon.mainhand with {weapon}"}
            if effect:
                commands[1] = give(effect[0], "infinite", effect[1])
            scene(f"hit_{weapon}_{label}", 90, commands, {30: [["attack"]], 60: [["attack"]], 72: [["attack"]]},
                  setup=zombie, rate=40, mobs=True)  # fmt: skip
    # Eating and drinking.
    def meal(name, item, commands=None, length=70, setup=(), at=20):
        commands = dict(commands or {})
        scene(f"eat_{name}", length, commands, {at: [["use", 0]]}, rate=40,
              setup=[*setup, f"item replace entity {ME} weapon.mainhand with {item}"])  # fmt: skip

    hungry = [give("hunger", 2, 255)]
    for name in food:
        meal(name, f"{name} 2", setup=hungry)
    poisoned = {0: [give("speed", 20), give("poison", 20), give("absorption", 20), give("haste", 20)]}
    meal("honey_bottle_poisoned", "honey_bottle 2", poisoned)
    meal("milk_poisoned", "milk_bucket", poisoned)
    meal("milk_without_effects", "milk_bucket")
    for label, contents in {
        "swiftness": "potion:swiftness", "long_swiftness": "potion:long_swiftness", "healing": "potion:healing",
        "strong_harming": "potion:strong_harming", "turtle_master": "potion:turtle_master", "water": "potion:water",
        "awkward": "potion:awkward", "regeneration": "potion:regeneration", "poison": "potion:poison",
        "custom": "potion:swiftness,custom_effects:[{id:haste,duration:100,amplifier:1b},{id:speed,duration:60,amplifier:2b}]",
    }.items():  # fmt: skip
        meal(f"potion_{label}", f"potion[potion_contents={{{contents}}}]")
    meal("potion_two", "potion[potion_contents={potion:swiftness},max_stack_size=16] 2")
    meal("potion_plain", "potion")
    meal("potion_scaled", "potion[potion_contents={potion:swiftness},potion_duration_scale=0.25]")
    meal("potion_creative", "potion[potion_contents={potion:swiftness}]", {0: f"gamemode creative {ME}"})
    meal("apple_creative", "golden_apple", {0: f"gamemode creative {ME}"})
    for amplifier in (0, 4):
        meal(f"ominous_bottle_{amplifier}", f"ominous_bottle[ominous_bottle_amplifier={amplifier}]")
    meal("suspicious_stew_plain", "suspicious_stew")
    meal("suspicious_stew_blindness", "suspicious_stew[suspicious_stew_effects=[{id:blindness,duration:140}]]")
    meal("suspicious_stew_two", "suspicious_stew[suspicious_stew_effects=[{id:saturation,duration:7},{id:speed}]]", setup=hungry)
    chance = (
        "apple[food={nutrition:0,saturation:0,can_always_eat:true},consumable={consume_seconds:0.05,has_consume_particles:false,"
        "on_consume_effects:[{type:apply_effects,probability:0.3,effects:[{id:speed,duration:100},{id:haste,duration:100}]}]}] 64"
    )
    scene("chance", 1200, {**{n: f"item replace entity {ME} weapon.mainhand with {chance}" for n in range(0, 1200, 60)},
        **{n: f"effect clear {ME}" for n in range(1, 1200, 2)}},
        {n: [["use", 0]] for n in range(2, 1200, 2)}, rate=40)  # fmt: skip
    # The totem.
    hand, off = (f"item replace entity {ME} weapon.{slot} with totem_of_undying" for slot in ("mainhand", "offhand"))
    before = {0: [give("speed", 20), give("poison", 20), give("health_boost", 20), give("absorption", 20)]}
    for label, setup, kind in (
        ("main", [hand], "generic"), ("off", [off], "generic"), ("both", [hand, off], "generic"),
        ("fire", [hand], "in_fire"), ("void", [hand], "out_of_world"), ("kill", [hand], "generic_kill"),
        ("starve", [hand], "starve"), ("sonic_boom", [hand], "sonic_boom"),
    ):  # fmt: skip
        scene(f"totem_{label}", 60, {20: hurt(100, kind)}, setup=setup, rate=40)
    scene("totem_with_effects", 70, {**before, 20: hurt(100)}, setup=[hand], rate=40)
    scene("totem_killed", 40, {20: f"kill {ME}"}, setup=[hand], rate=40)
    scene("totem_again", 60, {20: hurt(100), 25: hurt(100), 29: hurt(200), 45: hurt(100)}, setup=[hand, off], rate=40)
    scene("totem_by_wither", 120, {0: [hurt(17, "generic_kill")], 30: give("wither", 9, 1)}, setup=[hand], rate=40)
    scene("totem_by_harming", 60, {20: give("instant_damage", 1, 3)}, setup=[hand], rate=40)
    scene("totem_in_pack", 40, {20: hurt(100)}, setup=[f"item replace entity {ME} hotbar.3 with totem_of_undying"], rate=40)
    scene("totem_burning", 80, {0: here + "fire", 30: hurt(100)}, setup=[hand], rate=40)
    scene("totem_other_item", 50, {20: hurt(100)}, rate=40, setup=[
        f"item replace entity {ME} weapon.mainhand with stick[death_protection={{death_effects:[{{type:apply_effects,"
        "effects:[{id:speed,duration:100}]}]}] 3"])  # fmt: skip
    # Death and the next life.
    everything = [give("speed", 60), give("absorption", 60), give("health_boost", 60), give("haste", 3, 1), give("haste", 60)]
    scene("death", 60, {0: everything, 20: hurt(100)}, rate=40)
    scene("death_killed", 60, {0: everything, 20: f"kill {ME}"}, rate=40)
    scene("expire_together", 60, {0: [give("speed", 2), give("absorption", 2), give("haste", 2), give("luck", 2), give("glowing", 2)]})
    scene("clear_all", 40, {0: everything, 20: f"effect clear {ME}"})
    scene("order_reversed", 40, {0: everything[::-1], 20: f"effect clear {ME}"})
    scene("nether", 120, {0: everything, 20: f"execute in the_nether run tp {ME} 0.5 200 0.5",
        25: "execute in the_nether run setblock 0 199 0 stone", 80: f"execute in overworld run tp {ME} 0.5 100 0.5"}, rate=40)  # fmt: skip
    scene("rejoin", 400, {0: [*everything, give("speed", 9, 2), give("glowing", "infinite"), hurt(2)]}, {40: [["leave"]]}, rate=40)
    scene("rejoin_watcher", 300, {0: everything}, {40: [["watcher leaves"]]}, rate=40)
    # Game modes.
    for mode in ("creative", "spectator", "adventure"):
        scene(f"mode_{mode}", 140, {
            0: [hurt(10, "generic_kill"), f"gamemode {mode} {ME}"],
            5: [give("poison", 3), give("hunger", 3, 4), give("absorption", 3), give("regeneration", 4, 1)],
            90: give("instant_damage", 1), 110: give("instant_health", 1)})  # fmt: skip
    scene("mode_changed", 80, {0: [give("speed", 9), give("absorption", 9)], 20: f"gamemode creative {ME}", 50: f"gamemode survival {ME}"})
    scene("peaceful", 140, {0: "difficulty peaceful", 5: [give("poison", 3), give("hunger", 3, 4)], 80: give("wither", 2, 1),
        139: "difficulty normal"})  # fmt: skip
    # Effects that do something when their bearer is hurt or dies.
    scene("hurt_infested", 1000, {0: [give("infested", "infinite"), give("resistance", "infinite", 3)],
        **{n: [hurt(1), HEAL] for n in range(10, 1000, 20)}})  # fmt: skip
    for effect in ("infested", "oozing", "weaving", "wind_charged"):
        scene(f"death_{effect}", 50, {0: give(effect, "infinite"), 20: hurt(100)}, rate=40)
    # Mobs: who takes what.
    beasts = ("zombie", "cow", "spider", "slime", "silverfish", "wither", "iron_golem", "armor_stand")
    summon = [
        f"summon {kind} {3 * n - 12}.5 100 -6.5 {{NoAI:1b,Silent:1b,Tags:['probe'],PersistenceRequired:1b}}"
        for n, kind in enumerate(beasts)
    ]
    for effect in ("instant_health", "instant_damage", "regeneration", "poison", "wither", "infested", "oozing", "weaving"):
        scene(f"mobs_{effect}", 70, {0: "damage @e[tag=probe,limit=1,type=cow] 5", 15: give(effect, 2, 0, who="@e[tag=probe]")},
              setup=summon, mobs=True)  # fmt: skip
    # What the first scenes left open.
    for name in effects:
        scene(f"modifiers_{name}", 8, {0: give(name, 20, 1), 4: f"data modify storage probe:{name} a set from entity {ME} attributes",
            5: f'tellraw @a {{"nbt":"a","storage":"probe:{name}"}}'})  # fmt: skip
    scene("dead_waits", 120, {0: [*everything, give("poison", 60)], 20: hurt(100), 40: give("luck", 30), 50: f"effect clear {ME} haste"},
          {80: [["respawn"]]}, rate=40, patient=True)  # fmt: skip
    scene("dead_leaves", 300, {0: everything, 20: hurt(100)}, {40: [["leave"]], 250: [["respawn"]]}, rate=40, patient=True)
    scene("rejoin_healthy", 300, {0: [give("health_boost", 60, 1), give("absorption", 60, 1)], 5: HEAL, 10: hurt(3)},
          {40: [["leave"]]}, rate=40)  # fmt: skip
    scene("rejoin_cloud", 300, {0: cloud("{id:speed,duration:900,amplifier:1b,ambient:1b},{id:haste,duration:900,show_icon:0b},"
          "{id:luck,duration:900,show_particles:0b}")}, {40: [["leave"]]}, rate=40)  # fmt: skip
    scene("absorption_used_up_hidden", 120, {0: give("absorption", 5), 5: give("absorption", 2, 1), 20: hurt(10), 60: hurt(1)})
    scene("absorption_then_boost", 60, {0: give("absorption", 2, 1), 10: hurt(7), 12: give("absorption", 2)})
    scene("saturation_amount", 60, {0: give("hunger", 1, 255), 30: give("saturation", 2), 40: give("saturation", 1, 1)})
    scene("infinite_later", 260, {0: hurt(19, "generic_kill"), 37: give("regeneration", "infinite")})
    scene("infinite_strong", 260, {0: give("poison", "infinite", 1)})
    scene("infinite_wither", 260, {0: give("wither", "infinite", 1)})
    natural = ["gamerule minecraft:natural_health_regeneration true"]
    scene("boost_heals_naturally", 200, {0: give("health_boost", 60)}, setup=natural)
    scene("boost_hunger_heals_naturally", 260, {0: [give("health_boost", 60), give("hunger", 1, 255)], 30: hurt(1)}, setup=natural)
    scene("partly_absorbed", 60, {0: give("absorption", 20), 10: hurt(6, "mob_attack"), 30: hurt(2, "mob_attack")})
    scene("resisted_poison", 120, {0: [give("resistance", 20, 1), give("poison", 20), give("wither", 20)]})
    scene("full_resistance_dies", 60, {0: [give("resistance", 20, 4), hurt(19, "generic_kill")], 30: hurt(50)})
    meal("potion_healing_hurt", "potion[potion_contents={potion:healing}]", {0: hurt(12, "generic_kill")})
    meal("potion_poison_healing", "potion[potion_contents={custom_effects:[{id:instant_health,amplifier:0b,duration:1},"
         "{id:saturation,duration:3},{id:instant_damage,duration:1}]}]", {0: hurt(12, "generic_kill")}, setup=hungry)  # fmt: skip
    meal("milk_hidden", "milk_bucket", {0: everything})
    meal("apple_over_stronger", "golden_apple", {0: [give("regeneration", 4, 3), give("absorption", 300, 0), hurt(3)]})
    bites = {n: [f"kill @e[type=silverfish]", hurt(1), HEAL] for n in range(10, 6000, 12)}
    scene("infested_many", 6010, {0: [give("infested", "infinite"), give("resistance", "infinite", 3)], **bites}, rate=200)
    for n in range(8):
        scene(f"oozing_many_{n}", 24, {0: give("oozing", "infinite"), 2: hurt(100)})
        scene(f"weaving_many_{n}", 24, {0: give("weaving", "infinite"), 2: hurt(100)})
    # What /effect answers.
    asked = [
        "effect", "effect give", "effect give Probe", "effect give Probe speed", "effect give Probe speed 5", "effect give Probe speed 3",
        "effect give Probe speed 0", "effect give Probe speed 1000000", "effect give Probe speed 1000001", "effect give Probe speed 5 255",
        "effect give Probe speed 5 256", "effect give Probe speed 5 -1", "effect give Probe speed infinite 0 true",
        "effect give Probe nothing", "effect give Nobody speed", "effect give @a haste 5 2", "effect give @e[type=armor_stand] haste",
        "effect give Probe instant_health 3", "effect give Probe saturation", "effect give Probe luck 5 1 maybe",
        "effect clear Probe jump_boost", "effect clear Probe speed", "effect clear @a", "effect clear", "effect clear Probe",
        "effect clear @a", "effect clear Nobody", "effect clear Probe nothing", "effect give @s speed 2", "effect clear @s",
    ]  # fmt: skip
    scene("command", 30 + 25 * len(asked), {0: "gamerule minecraft:send_command_feedback true", 29 + 25 * len(asked): "gamerule minecraft:send_command_feedback false"},
          {10 + 25 * n: [["command", c]] for n, c in enumerate(asked)})


class Player(guest.Guest):
    """A player without a client: it answers what a client has to, writes packets down and acts on ticks."""

    def __init__(self, who):
        super().__init__(("127.0.0.1", PORT), {"events": []})
        self.who = who
        self.on_tick = lambda tick: None
        self.record = lambda entry: None
        self.at = [0.0, 0.0, 0.0]
        self.falling = None
        self.mobs = {}
        self.stop = self.patient = False
        self.entity = None
        self.playing = threading.Event()
        name = NAMES[who]
        self.send(0x00, guest.varint(guest.PROTOCOL) + guest.string("localhost") + struct.pack(">H", PORT) + guest.varint(2))
        self.send(0x00, guest.string(name) + bytes(15) + bytes([who + 1]))
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.thread.start()

    def run(self):
        try:
            while not self.stop:
                found = self.read(0.5)
                if not found:
                    continue
                packet, body = found
                if self.state == "login":
                    guest.in_login(self, {}, None, None, packet, body)
                elif self.state == "configuration":
                    guest.in_configuration(self, packet, body)
                else:
                    self.play(packet, body)
        except guest.Closed:
            if not self.stop:
                print(f"{NAMES[self.who]} was thrown out: {self.log['events'][-3:]}", flush=True)
        finally:
            self.sock.close()

    def play(self, packet, body):
        if packet == 0x77:
            text = plain(guest.nbt(body, 1, body[0])[0])
            if text.startswith("T|"):
                self.on_tick(text)
                return
        elif packet == 0x46:
            number, i = guest.read_varint(body, 0)
            self.at = list(struct.unpack(">ddd", body[i : i + 24]))
            self.falling = None
            self.send(0x00, guest.varint(number))
            self.send(0x1E, struct.pack(">dddffb", *self.at, 0.0, 0.0, 1))
            self.record(["p", self.who, packet, body.hex()])
            return
        elif packet == 0x30:
            self.entity = struct.unpack(">i", body[:4])[0]
            self.send(0x2B)
            self.playing.set()
        elif packet == 0x50:
            self.send(0x2B)
        elif packet == 0x66 and struct.unpack(">f", body[:4])[0] <= 0:
            self.record(["p", self.who, packet, body.hex()])
            if not self.patient:
                self.send(0x0B, guest.varint(0))
            return
        elif packet == 0x01:
            number, i = guest.read_varint(body, 0)
            self.mobs[number] = guest.read_varint(body, i + 16)[0]
        guest.in_play(self, packet, body)
        if packet not in IGNORED:
            self.record(["p", self.who, packet, body[:700].hex()])

    def fall(self):
        if self.falling is None:
            return
        ground, speed = self.falling
        speed = (speed - 0.08) * 0.98
        self.at[1] = max(ground, self.at[1] + speed)
        landed = self.at[1] == ground
        self.falling = None if landed else (ground, speed)
        self.send(0x1D, struct.pack(">dddb", *self.at, int(landed)))


def plain(node):
    if isinstance(node, str):
        return node
    if isinstance(node, list):
        return "".join(plain(part) for part in node)
    return plain(node.get("text", node.get("", ""))) + "".join(plain(part) for part in node.get("extra", []))


def marker(mobs):
    parts = ["T|", {"score": {"name": "#t", "objective": "probe"}}]
    for field in FIELDS:
        parts += ["|", {"nbt": field, "entity": ME}]
    parts.append("|")
    if mobs:
        parts.append({"nbt": "{}", "entity": "@e[tag=probe]"})
        parts[-1] = {"nbt": "Health", "entity": "@e[tag=probe]", "separator": ";"}
        parts += ["|", {"nbt": "active_effects", "entity": "@e[tag=probe]", "separator": ";"}]
    return "tellraw @a " + json.dumps(parts)


def write_pack(pack):
    def function(name, lines):
        path = os.path.join(pack, "data", "probe", "function", f"{name}.mcfunction")
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write("\n".join(lines) + "\n")

    with_tag = os.path.join(pack, "data", "minecraft", "tags", "function")
    os.makedirs(with_tag)
    with open(os.path.join(with_tag, "tick.json"), "w") as f:
        json.dump({"values": ["probe:tick"]}, f)
    with open(os.path.join(pack, "pack.mcmeta"), "w") as f:
        json.dump({"pack": {"description": "mako", "min_format": [94, 1], "max_format": [94, 1]}}, f)
    runs = [f"execute if score #run probe matches {n} run function probe:s{n}" for n in range(len(SCENES))]
    function("tick", ["scoreboard objectives add probe dummy", *runs])
    for n, played in enumerate(SCENES):
        at = "execute if score #t probe matches {} run {}"
        lines = ["scoreboard players add #t probe 1", at.format(RESET, f"kill {ME}")]
        ready = [
            f"gamemode survival {ME}", f"clear {ME}", f"effect clear {ME}", "kill @e[type=!player]",
            "gamerule minecraft:natural_health_regeneration false",
            "fill -16 99 -16 16 99 16 smooth_stone", "fill -16 100 -16 16 108 16 air",
            f"tp {ME} 0.5 100 0.5 0 0", "tp @a[name=Watcher] 3.5 100 0.5",
        ]  # fmt: skip
        lines += [at.format(RESET + 20, command) for command in ready]
        lines.append(at.format(RESET + 22, "kill @e[type=!player]"))
        lines += [at.format(RESET + 25, command) for command in played["setup"]]
        end = played["length"]
        lines.append(f"execute if score #t probe matches {FIRST}..{end} run function probe:m{int(played['mobs'])}")
        for tick, commands in sorted(played["commands"].items()):
            lines += [at.format(tick, command) for command in commands]
        lines.append(at.format(f"{end}..", "scoreboard players set #run probe -1"))
        function(f"s{n}", lines)
    function("m0", [marker(False)])
    function("m1", [marker(True)])


class World:
    def __init__(self, server_jar, root):
        shutil.rmtree(root, ignore_errors=True)
        self.root = root
        self.world = os.path.join(root, "world")
        write_pack(os.path.join(self.world, "datapacks", "probe"))
        with open(os.path.join(root, "eula.txt"), "w") as f:
            f.write("eula=true\n")
        settings = json.dumps({"layers": [], "biome": "minecraft:the_void"}).replace(":", "\\:")
        props = {
            "level-name": "world", "level-type": "minecraft\\:flat", "generator-settings": settings, "level-seed": "1",
            "generate-structures": "false", "online-mode": "false", "max-tick-time": "-1", "difficulty": "normal",
            "pause-when-empty-seconds": "-1", "server-port": str(PORT), "view-distance": "3", "simulation-distance": "3",
            "spawn-protection": "0", "sync-chunk-writes": "false", "enforce-secure-profile": "false", "allow-flight": "true",
        }  # fmt: skip
        with open(os.path.join(root, "server.properties"), "w") as f:
            f.writelines(f"{key}={value}\n" for key, value in props.items())
        self.server = oracle.Server(server_jar, root)
        self.server.wait_for("Done (", 600)
        for line in (
            "scoreboard objectives add probe dummy", "scoreboard players set #run probe -1", "gamerule minecraft:keep_inventory true",
            "gamerule minecraft:spawn_mobs false", "gamerule minecraft:advance_time false", "gamerule minecraft:advance_weather false",
            "gamerule minecraft:send_command_feedback false", "gamerule minecraft:log_admin_commands false",
            "setworldspawn 0 100 0", "gamerule minecraft:respawn_radius 0", "forceload add -16 -16 16 16",
            "fill -16 99 -16 16 99 16 smooth_stone", "execute in the_nether run forceload add 0 0",
        ):  # fmt: skip
            self.server.send(line)
        self.players = [Player(0), Player(1)]
        for player in self.players:
            if not player.playing.wait(60):
                raise SystemExit("a player did not get in")
        self.server.send("op Probe")
        time.sleep(3)

    def act(self, act, log):
        player = self.players[0]
        kind = act[0]
        if kind == "use":
            player.send(0x40, guest.varint(act[1]) + guest.varint(1) + struct.pack(">ff", 0.0, 0.0))
        elif kind == "attack":
            zombies = sorted(player.mobs)
            player.send(0x19, guest.varint(zombies[-1]) + guest.varint(1) + b"\x00")
            player.send(0x3C, guest.varint(0))
        elif kind == "fall":
            player.falling = (act[1], 0.0)
        elif kind == "respawn":
            player.send(0x0B, guest.varint(0))
        elif kind == "command":
            player.send(0x06, guest.string(act[1]))
        elif kind in ("leave", "watcher leaves"):
            who = int(kind != "leave")
            leaver = self.players[who]
            leaver.stop = True
            leaver.sock.close()
            threading.Thread(target=self.come_back, args=(who,), daemon=True).start()

    def come_back(self, who):
        time.sleep(2)
        if who == 0:
            self.server.send("save-all flush")
            time.sleep(1)
            self.files = self.saved_files()
        old = self.players[who]
        new = Player(who)
        new.record, new.on_tick, new.patient = old.record, old.on_tick, old.patient
        self.players[who] = new

    def saved_files(self):
        out = {}
        for path in glob.glob(os.path.join(self.world, "**", "*.dat"), recursive=True):
            if "playerdata" in path or os.sep + "players" + os.sep in path:
                with gzip.open(path) as f:
                    out[os.path.relpath(path, self.world)] = oracle.read_nbt(f.read())
        return out

    def play(self, number, played):
        log, done = [], threading.Event()
        ends = [False, False]
        logs = [[], []]

        def on_tick(who):
            def heard(text):
                parts = text.split("|")
                tick = int(parts[1])
                if who == 0:
                    logs[0].append(["t", tick, *parts[2:]])
                    for act in played["acts"].get(tick, []):
                        self.act(act, log)
                    self.players[0].fall()
                else:
                    logs[1].append(["t", tick])
                if tick >= played["length"]:
                    ends[who] = True
                    if all(ends):
                        done.set()

            return heard

        for who, player in enumerate(self.players):
            player.on_tick = on_tick(who)
            player.record = logs[who].append
            player.patient = played["patient"]
        self.server.send(f"tick rate {played['rate']}")
        self.server.send(f"scoreboard players set #t probe {RESET - 1}")
        self.server.send(f"scoreboard players set #run probe {number}")
        fine = done.wait(30 + 4 * (played["length"] - RESET) / played["rate"])
        # What came before the first tick is the reset.
        for entries in logs:
            start = next((i for i, entry in enumerate(entries) if entry[0] == "t"), len(entries))
            del entries[:start]
        ids = [player.entity for player in self.players]
        return {**played, "fine": fine, "ids": ids, "log": logs[0], "seen": logs[1]}


# ---------------------------------------------------------------- the trace for our own server

KEPT = (
    "each_", "stack_", "flags_", "tick_", "absorption_", "health_boost_", "damage_", "water_", "fall_", "totem_", "clear_all",
    "eat_", "contents_", "mode_", "peaceful", "saturation_amount", "infinite_", "boost_", "partly_", "resisted_", "full_",
)  # fmt: skip
# The same again, or nothing that our test asks for.
LEFT_OUT = re.compile(
    r"tick_\w+_6|tick_hunger_[24]|tick_saturation_.*|water_(none|out|water_breathing_late)|health_boost_1|absorption_[13]|"
    r"boost_hunger.*|eat_(chicken|rotten_flesh|poisonous_potato|apple_creative|.*_plain|.*_creative|potion_(water|awkward))"
)


class Body:
    def __init__(self, text):
        self.data, self.at = bytes.fromhex(text), 0

    def varint(self):
        value, self.at = guest.read_varint(self.data, self.at)
        return value - (1 << 32) if value >= 1 << 31 else value

    def string(self):
        value, self.at = guest.read_string(self.data, self.at)
        return value

    def take(self, kind):
        size = struct.calcsize(">" + kind)
        self.at += size
        return struct.unpack(">" + kind, self.data[self.at - size : self.at])[0]


def told(packet, text, names, me):
    """What a packet says about the player and its effects, or None."""
    body = Body(text)
    effect, attribute, particle = (names[kind] for kind in ("mob_effect", "attribute", "particle_type"))
    if packet == 0x66:
        return ["health", body.take("f"), body.varint(), body.take("f")]
    if packet == 0x22:
        event = [body.take("i"), body.take("b")]
        return ["event", event[1]] if event[0] == me and event[1] in (3, 35) else None
    if packet not in (0x82, 0x4C, 0x81, 0x61, 0x19) or body.varint() != me:
        return None
    if packet == 0x82:
        return ["effect", effect[body.varint()], body.varint(), body.varint(), body.take("B")]
    if packet == 0x4C:
        return ["remove", effect[body.varint()]]
    if packet == 0x19:
        return ["damage", body.varint()]
    if packet == 0x81:
        out = []
        for _ in range(body.varint()):
            name, base = attribute[body.varint()], body.take("d")
            modifiers = [[body.string(), body.take("d"), body.take("b")] for _ in range(body.varint())]
            out.append([name, base, modifiers])
        return ["attributes", sorted(out)]
    out = {}
    while body.at < len(body.data):
        index = body.take("B")
        if index == 255:
            break
        kind = body.varint()
        if kind == 17:
            shown = []
            for _ in range(body.varint()):
                name = particle[body.varint()]
                shown.append([name, body.take("i")] if name == "entity_effect" else [name])
            out["particles"] = sorted(shown, key=str)
        elif kind in (0, 1, 3, 8):
            value = {0: lambda: body.take("b"), 1: body.varint, 3: lambda: body.take("f"), 8: lambda: bool(body.take("B"))}[kind]()
            name = {0: "flags", 11: "ambient", 17: "absorption"}.get(index)
            if name:
                out[name] = value
        else:
            break
    return ["data", out] if out else None


def step(command):
    """A command of a scene in a few words, or None when our test cannot do it."""
    found = re.fullmatch(r"effect give \S+ (\S+) (\S+) (\d+)( true)?", command)
    if found:
        name, seconds, amplifier, hidden = found.groups()
        ticks = -1 if seconds == "infinite" else int(seconds) * (1 if name in ("instant_health", "instant_damage", "saturation") else 20)
        return ["give", name, int(amplifier), ticks, 0 if hidden else 6]
    if "area_effect_cloud" in command and "custom_effects" in command:
        out = []
        for one in re.findall(r"\{(id:[^{}]*)\}", command):
            has = dict(part.split(":") for part in one.split(","))
            shown = has.get("show_particles", "1b") == "1b"
            icon = has.get("show_icon", "1b" if shown else "0b") == "1b"
            flags = (has.get("ambient") == "1b") + 2 * shown + 4 * icon
            out.append(["give", has["id"], int(has.get("amplifier", "0b")[:-1]), int(has["duration"]), flags])
        return ["cloud", out]
    found = re.fullmatch(r"damage \S+ ([\d.]+) (\w+)", command)
    if found:
        return ["hurt", float(found[1]), found[2]]
    found = re.fullmatch(r"effect clear \S+( \w+)?", command)
    if found:
        return ["clear", (found[1] or " ")[1:]]
    return ["command", command.replace(ME, "@s")]


def reduce(source, target):
    def only(name):
        return glob.glob(os.path.join(source, "**", name), recursive=True)

    with open(only("ids.json")[0]) as f:
        ids = json.load(f)
    names = {kind: {number: name for name, number in entries.items()} for kind, entries in ids.items()}
    scenes = {}
    for path in only("scenes.jsonl"):
        with open(path) as f:
            for played in map(json.loads, f):
                if not played["name"].startswith(KEPT) or LEFT_OUT.fullmatch(played["name"]) or not played["fine"]:
                    continue
                steps, clouds = [], set()
                for tick, commands in sorted(played["commands"].items(), key=lambda item: int(item[0])):
                    for command in commands:
                        done = step(command)
                        if done[0] == "cloud":
                            clouds.add(int(tick) + 4)
                            steps += [[int(tick) + 4, *one] for one in done[1]]
                        else:
                            steps.append([int(tick), *done])
                steps += [[int(tick), "act", *act] for tick, acts in played["acts"].items() for act in acts]
                me = played["ids"][0]
                heard, state, tick, last = [], [], None, None
                for entry in played["log"]:
                    if entry[0] == "t":
                        tick = entry[1]
                        now = [float(v.rstrip("sfd") or 0) for v in entry[2:8]]
                        now = [int(v) if v == int(v) else v for v in now]
                        if now != last:
                            state.append([tick, *now])
                        last = now
                        continue
                    said = told(entry[2], entry[3], names, me)
                    if said:
                        heard.append([tick, *said])
                # A cloud gives after the entities were told about, a command before: as if a command did it.
                for one in heard:
                    if one[0] - 1 in clouds and one[1] in ("data", "attributes"):
                        one[0] -= 1
                scenes[played["name"]] = {"length": played["length"], "setup": [c.replace(ME, "@s") for c in played["setup"]],
                    "steps": steps, "told": heard, "state": state}  # fmt: skip
    kept = {
        "effects": ids["mob_effect"],
        "potions": ids["potion"],
        "attributes": {k: v for k, v in ids["attribute"].items()},
        "particles": {k: ids["particle_type"][k] for k in sorted({p[0] for s in scenes.values() for one in s["told"]
            if one[1] == "data" for p in one[2].get("particles", [])})},
    }  # fmt: skip
    with open(target, "w", newline="\n") as f:
        f.write("{" + ",\n".join(f"{json.dumps(k)}:{json.dumps(v, separators=(',', ':'))}" for k, v in kept.items()))
        f.write(',\n"scenes":{\n')
        f.write(",\n".join(f"{json.dumps(k)}:{json.dumps(v, separators=(',', ':'))}" for k, v in scenes.items()) + "}}\n")
    print(f"{len(scenes)} scenes, {os.path.getsize(target)} bytes")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work")
    parser.add_argument("--reduce")
    parser.add_argument("--out", required=True)
    parser.add_argument("--only", nargs="*", default=[])
    args = parser.parse_args()
    if args.reduce:
        return reduce(args.reduce, args.out)
    os.makedirs(args.out, exist_ok=True)
    os.makedirs(args.work, exist_ok=True)
    server_jar, _ = oracle.fetch_jars("1.21.11", args.work)
    reports = os.path.join(args.work, "generated")
    oracle.run_reports(server_jar, reports)
    with open(os.path.join(reports, "reports", "registries.json")) as f:
        registries = json.load(f)
    ids = {
        name: {k.split(":")[1]: v["protocol_id"] for k, v in registries[f"minecraft:{name}"]["entries"].items()}
        for name in ("mob_effect", "attribute", "particle_type", "sound_event", "item", "potion", "entity_type")
    }
    found = glob.glob(os.path.join(reports, "**", "items.json"), recursive=True)
    with open(found[0]) as f:
        items = json.load(f)
    food = sorted(
        name.split(":")[1]
        for name, item in items.items()
        if "apply_effects" in json.dumps(item) or "remove_effects" in json.dumps(item) or "clear_all" in json.dumps(item)
    )
    food = [name for name in food if name != "totem_of_undying"]
    print("items with effects:", food, flush=True)
    build(sorted(ids["mob_effect"], key=ids["mob_effect"].get), food, sorted(ids["potion"]))
    if args.only:
        SCENES[:] = [s for s in SCENES if any(s["name"].startswith(prefix) for prefix in args.only)]
    with open(os.path.join(args.out, "ids.json"), "w") as f:
        json.dump(ids, f)
    world = World(os.path.abspath(server_jar), os.path.join(os.path.abspath(args.work), "effects-world"))
    world.files = {}
    bad = []
    try:
        with open(os.path.join(args.out, "scenes.jsonl"), "w") as out:
            for number, played in enumerate(SCENES):
                result = world.play(number, played)
                out.write(json.dumps(result, separators=(",", ":")) + "\n")
                out.flush()
                if not result["fine"]:
                    bad.append(played["name"])
                print(f"{number + 1}/{len(SCENES)} {played['name']}: {len(result['log'])}", flush=True)
                if len(bad) > 2:
                    break
        with open(os.path.join(args.out, "files.json"), "w") as f:
            json.dump(world.files, f, default=repr)
    finally:
        world.server.stop()
        shutil.copy(os.path.join(world.root, "server.log"), os.path.join(args.out, "server.log"))
    if bad:
        raise SystemExit(f"without an end: {bad}")


if __name__ == "__main__":
    sys.exit(main())
