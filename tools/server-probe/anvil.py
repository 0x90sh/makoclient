#!/usr/bin/env python3
"""What the anvil of the real 1.21.11 server does, asked by a player who clicks (player.py).

Usage: anvil.py --work DIR --out DIR [--parts NAME ...] [--samples N]      (needs Java 21)

`cases` puts random pairs of stacks with random names into it and writes what it offers, and for some what is left
after taking it, as lines of JSON, gzipped. `wear` takes thousands of results and counts how the anvil suffers.
"""
import gzip
import json
import os
import random
import time

import enchant
from enchant import level, sit
from player import Y

AT = (30, Y, 20)
MATERIAL = {
    "diamond": "diamond", "iron": "iron_ingot", "golden": "gold_ingot", "netherite": "netherite_ingot", "copper": "copper_ingot",
    "stone": "cobblestone", "wooden": "birch_planks", "leather": "leather", "chainmail": "iron_ingot",
}
WEARS = [
    "diamond_sword", "golden_sword", "iron_sword", "wooden_sword", "stone_sword", "netherite_axe", "diamond_pickaxe", "iron_shovel",
    "stone_hoe", "copper_pickaxe", "golden_helmet", "leather_chestplate", "chainmail_leggings", "diamond_boots", "copper_boots",
    "netherite_helmet", "iron_spear", "bow", "crossbow", "trident", "mace", "fishing_rod", "shears", "elytra", "shield",
    "turtle_helmet", "flint_and_steel", "brush", "carrot_on_a_stick", "wolf_armor",
]
OTHERS = {"elytra": "phantom_membrane", "shield": "oak_planks", "turtle_helmet": "turtle_scute", "mace": "breeze_rod", "wolf_armor": "armadillo_scute"}
PLAIN = ["stick", "dirt", "book", "compass", "player_head", "carved_pumpkin", "name_tag", "apple", "filled_map", "shulker_box"]
NAMES = ["Mine", "a", " ", "  two words ", "\u00e9\u4e2d", "x" * 50, "<b>&lt;", "\u00a7cred", "Iron Sword", "Diamond Sword", "Stick"]


def material(item):
    return OTHERS.get(item) or MATERIAL.get(item.split("_")[0]) or "string"


class Maker:
    def __init__(self, world, seed):
        registries, _, folder = world.reports()
        self.chance = random.Random(seed)
        import zipfile

        self.rules = {}
        with zipfile.ZipFile(world.client) as jar:
            for name in jar.namelist():
                if name.startswith("data/minecraft/enchantment/"):
                    self.rules[name.split("/")[-1][:-5]] = json.loads(jar.read(name))
            self.tags = {name[len("data/minecraft/tags/item/"):-5]: json.loads(jar.read(name))["values"]
                         for name in jar.namelist() if name.startswith("data/minecraft/tags/item/")}
        self.items = {name.split(":")[1]: entry["protocol_id"] for name, entry in registries["minecraft:item"]["entries"].items()}

    def members(self, name):
        if isinstance(name, list):
            return {part for one in name for part in self.members(one)}
        if not name.startswith("#"):
            return {name.split(":")[1]}
        return {part for one in self.tags[name.split(":")[1]] for part in self.members(one if isinstance(one, str) else one["id"])}

    def enchantments(self, item, book):
        pick = self.chance
        names = list(self.rules)
        fitting = [n for n in names if item in self.members(self.rules[n]["supported_items"])]
        out = {}
        for _ in range(pick.choice([0, 1, 1, 2, 2, 3, 5])):
            name = pick.choice(fitting if fitting and pick.random() < (0.5 if book else 0.85) else names)
            out[name] = pick.choice([self.rules[name]["max_level"], pick.randint(1, self.rules[name]["max_level"]), pick.randint(1, self.rules[name]["max_level"]),
                                     self.rules[name]["max_level"] + pick.choice([0, 0, 1, 3])])
        return out

    def stack(self, item, target, second):
        pick, parts, count = self.chance, [], 1
        wears = item in WEARS
        if pick.random() < 0.6 or item == "enchanted_book":
            found = self.enchantments(target, item == "enchanted_book")
            if found:
                kind = "stored_enchantments" if item == "enchanted_book" else "enchantments"
                parts.append(f"{kind}={{{','.join(f'{n}:{l}' for n, l in found.items())}}}")
        if wears and pick.random() < 0.7:
            most = pick.choice([5, 20, 60, 150, 400, 2000])
            parts.append(f"damage={pick.randint(0, most)}")
        if wears and pick.random() < 0.04:
            parts.append("unbreakable={}")
        if pick.random() < 0.5:
            parts.append(f"repair_cost={pick.choice([0, 1, 1, 3, 3, 7, 7, 15, 31, 2, 5, 12, 38, 39, 40, 63])}")
        if pick.random() < 0.2:
            parts.append(f"custom_name='{pick.choice(['Mine', 'Old', 'Iron Sword'])}'")
        if item in PLAIN or (second and not wears):
            count = pick.choice([1, 1, 2, 3, 4, 5, 16])
            if item in ("enchanted_book", "filled_map", "shulker_box"):
                parts.append("max_stack_size=16")
        return item + (f"[{','.join(parts)}]" if parts else "") + (f" {count}" if count > 1 else "")

    def pair(self):
        pick = self.chance
        first = pick.choice(WEARS) if pick.random() < 0.75 else pick.choice(["enchanted_book", *PLAIN])
        roll = pick.random()
        if roll < 0.42:
            other = first
        elif roll < 0.72:
            other = "enchanted_book"
        elif roll < 0.88:
            other = material(first)
        elif roll < 0.94:
            other = None
        else:
            other = pick.choice(WEARS + PLAIN)
        name = None
        if pick.random() < 0.35 or other is None:
            name = pick.choice(NAMES + ["", ""])
        return self.stack(first, first, False), (self.stack(other, first, True) if other else "air"), name


def cases(world, samples, out):
    """A line: first, second, name (null: none sent), creative, the two slots as sent, the result, the cost, and after
    the click on the result: the three slots, the cost, the cursor is not read, the levels paid."""
    maker = Maker(world, 3)
    bot = world.join("Smith")
    bot.run("clear @s", "forceload add 0 0 200 48")
    file = gzip.open(os.path.join(out, "anvil.jsonl.gz"), "wt")
    done = 0
    for creative in (False, True):
        bot.run(f"gamemode {'creative' if creative else 'survival'}", "xp set @s 100000 levels", f"setblock {AT[0]} {AT[1]} {AT[2]} air",
                f"setblock {AT[0]} {AT[1]} {AT[2]} anvil")
        sit(bot, *AT)
        for start in range(0, samples, 40):
            asked = [maker.pair() for _ in range(40)]
            for first, second, name in asked:
                bot.command(f"setblock {AT[0]} {AT[1]} {AT[2]} anvil")
                bot.command(f"item replace entity @s hotbar.0 with {first}")
                bot.command(f"item replace entity @s hotbar.1 with {second}")
                bot.click(0, 0, 2)
                bot.click(1, 1, 2)
                if name is not None:
                    bot.rename(name)
                bot.ask()
                bot.command("xp set @s 100000 levels")
                bot.click(2, 2, 2)
                bot.ask()
                bot.command("xp query @s levels")
                bot.command("item replace entity @s hotbar.0 with air")
                bot.command("item replace entity @s hotbar.1 with air")
                bot.command("item replace entity @s hotbar.2 with air")
                bot.click(0, 0, 2)
                bot.click(1, 1, 2)
            found = bot.answers(2 * len(asked), 3, 1)
            paid = []
            while len(paid) < len(asked):
                line = bot.told()[0]
                if "commands.experience.query.levels" in line:
                    paid.append(100000 - int(line[-1]))
            for at, (first, second, name) in enumerate(asked):
                before, after = found[2 * at], found[2 * at + 1]
                file.write(json.dumps([first, second, name, creative, before["slots"], before["data"][0], after["slots"], after["data"][0], paid[at]],
                                      ensure_ascii=False) + "\n")
                done += 1
        bot.close()
    file.close()
    bot.leave()
    return {"samples": done, "items": {name: maker.items[name] for name in {*WEARS, *PLAIN, "enchanted_book", *map(material, WEARS)}}}


def wear(world, samples, out):
    """How often each kind of work damages the anvil, and what becomes of it."""
    bot = world.join("Wear")
    bot.run("clear @s", "forceload add 0 0 200 48", "xp set @s 1000000 levels")
    x, y, z = AT
    place = f"setblock {x} {y} {z} "
    result = {}
    kinds = {
        "rename": ("stick", "air", True), "repair with material": ("iron_sword[damage=200]", "iron_ingot 4", False),
        "combine": ("iron_sword[damage=200]", "iron_sword[damage=100]", False), "book": ("iron_sword", "enchanted_book[stored_enchantments={sharpness:5}]", False),
    }
    for mode, kind, block in [("survival", k, "anvil") for k in kinds] + [("creative", "rename", "anvil"), ("survival", "rename", "chipped_anvil"),
                                                                          ("survival", "rename", "damaged_anvil")]:
        first, second, name = kinds[kind]
        bot.run(f"gamemode {mode}", place + "air", place + f"{block}[facing=east]")
        sit(bot, *AT)
        hit, gone, taken = 0, 0, 0
        after = {"anvil": "chipped_anvil", "chipped_anvil": "damaged_anvil", "damaged_anvil": "air"}[block]
        # The last stage takes the window with it, so that one goes one by one.
        count = 1 if block == "damaged_anvil" else 50
        for start in range(0, samples if count > 1 else samples // 2, count):
            for at in range(count):
                bot.command(f"item replace entity @s hotbar.0 with {first}")
                bot.command(f"item replace entity @s hotbar.1 with {second}")
                bot.click(0, 0, 2)
                bot.click(1, 1, 2)
                if name:
                    bot.rename(f"n{at}")
                bot.click(2, 2, 2)
                bot.command("clear @s")
                bot.command(f"execute if block {x} {y} {z} {block}[facing=east]")
                bot.command(f"execute if block {x} {y} {z} {after}{'' if after == 'air' else '[facing=east]'}")
                bot.command(place + f"{block}[facing=east]")
            answers = []
            while len(answers) < 2 * count:
                line = bot.told()[0]
                if any(word.startswith("commands.execute.conditional") for word in line):
                    answers.append("commands.execute.conditional.pass" in line)
            taken += count
            hit += answers[::2].count(False)
            gone += answers[1::2].count(True)
            if count == 1 and not answers[0]:
                bot.sync()
                bot.open(x, y, z)
        result[f"{mode}, {kind}, {block}"] = {"taken": taken, "changed": hit, "to the next stage, same facing": gone}
        print("wear:", mode, kind, block, result[f"{mode}, {kind}, {block}"], flush=True)
        if bot.window:
            bot.close()
    # One anvil until it is gone, with everything the player hears.
    bot.run("gamemode survival", place + "air", place + "anvil[facing=east]")
    sit(bot, *AT)
    del bot.events[:]
    uses = []
    for at in range(400):
        bot.command("item replace entity @s hotbar.0 with stick")
        bot.click(0, 0, 2)
        bot.rename(f"n{at}")
        bot.sync()
        before = len(bot.events)
        bot.click(2, 2, 2)
        bot.sync()
        time.sleep(0.12)
        bot.sync()
        uses.append([e for e in bot.events[before:] if e[0] in ("block", "level_event", "sound", "close")])
        bot.run("clear @s")
        if any(e[0] == "close" for e in uses[-1]):
            break
    result["one anvil"] = [u for u in uses if len(u) != 1] + uses[:2]
    result["uses"] = len(uses)
    result["block after"] = [e for u in uses for e in u if e[0] == "block"]
    bot.leave()
    return result


def rules(world, samples, out):
    """Single questions: levels that do not suffice, names, ways to take the result, the window."""
    bot = world.join("Rules")
    result, tries = {}, []
    x, y, z = AT
    bot.run("gamemode survival", "clear @s", "forceload add 0 0 200 48", f"setblock {x} {y} {z} anvil")
    sit(bot, *AT)
    result["opened"] = [e for e in bot.events if e[0] == "open"]
    result["empty"] = bot.settle(3, 1)

    def attempt(what, first, second="air", names=(), levels=30, points=5, mode="survival", take=(2, 2, 2), late=()):
        bot.run(f"setblock {x} {y} {z} anvil", f"gamemode {mode}", f"xp set @s {levels} levels", f"xp set @s {points} points")
        bot.command(f"item replace entity @s hotbar.0 with {first}")
        bot.command(f"item replace entity @s hotbar.1 with {second}")
        bot.click(0, 0, 2)
        bot.click(1, 1, 2)
        for name in names:
            bot.rename(name)
        before = bot.settle(3, 1)
        seen = []
        for name in late:
            if name.startswith("swap "):
                bot.command(f"item replace entity @s hotbar.0 with {name[5:]}")
                bot.click(0, 0, 2)
            elif name.startswith("second "):
                bot.command(f"item replace entity @s hotbar.1 with {name[7:]}")
                bot.click(1, 1, 2)
            seen.append([name, bot.settle(3, 1)])
        had = level(bot)
        if take:
            bot.click(*take)
        after = bot.settle(3, 1)
        tries.append({"case": what, "first": first, "second": second, "names": names, "mode": mode, "before": before, "late": seen,
                      "levels_before": had, "after": after, "levels_after": level(bot), "inventory": bot.get("Inventory")})
        bot.run("item replace entity @s hotbar.0 with air", "item replace entity @s hotbar.1 with air", "item replace entity @s player.cursor with air")
        bot.click(0, 0, 2)
        bot.click(1, 1, 2)
        bot.run("clear @s")

    sword, book = "iron_sword[damage=200]", "enchanted_book[stored_enchantments={sharpness:5}]"
    for levels in (4, 5, 6):
        attempt(f"costs 5, has {levels}", "iron_sword", book, levels=levels)
    attempt("creative without levels", "iron_sword", book, levels=0, mode="creative")
    attempt("creative with levels", "iron_sword", book, levels=30, mode="creative")
    for count in (1, 2, 3, 4, 5, 64):
        attempt(f"{count} ingots", "iron_sword[damage=249]", f"iron_ingot {count}")
    attempt("two swords of a stack of two", sword, "iron_sword[max_stack_size=4,!max_damage,!damage] 2")
    attempt("a stack of books", "iron_sword", "enchanted_book[max_stack_size=16,stored_enchantments={sharpness:2}] 3")
    attempt("a stack gets a name", "stick 64", names=["Mine"])
    attempt("a stack gets an enchantment", "stick 2", "enchanted_book[stored_enchantments={sharpness:2}]", mode="creative")
    attempt("a stack gets an enchantment, survival", "player_head 2", "enchanted_book[stored_enchantments={vanishing_curse:1}]", levels=100)
    attempt("one gets an enchantment", "player_head", "enchanted_book[stored_enchantments={vanishing_curse:1}]", levels=100)
    for cost in (37, 38, 39, 40, 100):
        for mode in ("survival", "creative"):
            attempt(f"repair cost {cost}, name", f"iron_sword[repair_cost={cost}]", names=["Mine"], levels=200, mode=mode)
            attempt(f"repair cost {cost}, one ingot", f"iron_sword[repair_cost={cost},damage=10]", "iron_ingot", levels=200, mode=mode)
            attempt(f"repair cost {cost}, one ingot and name", f"iron_sword[repair_cost={cost},damage=10]", "iron_ingot", names=["Mine"], levels=200, mode=mode)
    attempt("repair cost 2147483647", "iron_sword[repair_cost=2147483647,damage=10]", "iron_ingot", levels=200, mode="creative")
    for length in (49, 50, 51, 60, 300):
        attempt(f"{length} letters", "stick", names=["x" * length])
    for name in ("", " ", "   ", "\u00a0", "\t", "Stick", "stick", " Mine ", "\u00a7cMine", "a\nb", "a\u007fb", "\u0000", "\U0001f600" * 25, "\U0001f600" * 26):
        attempt(f"name {name!r}", "stick", names=[name])
        attempt(f"name {name!r} on a named one", "stick[custom_name='Old']", names=[name])
    attempt("the name it has", "stick[custom_name='Old']", names=["Old"])
    attempt("two names", "stick", names=["One", "Two"])
    attempt("a name and back", "stick", names=["One", "Stick"])
    attempt("coloured name", "stick[custom_name={text:'Old',color:'red'}]", names=["New"])
    attempt("coloured name, same letters", "stick[custom_name={text:'Old',color:'red'}]", names=["Old"])
    attempt("item_name", "stick[item_name='Rod']", names=["Rod"])
    attempt("name first, other item after", "stick", names=["One"], late=["swap apple"])
    attempt("name first, second item after", "iron_sword[damage=200]", names=["One"], late=["second iron_ingot 4"])
    attempt("name first, other item and its name after", "stick", names=["One"], late=["swap apple[custom_name='Old']"])
    for take in ((2, 0, 0), (2, 1, 0), (2, 0, 1), (2, 0, 4), (2, 1, 4), (2, 2, 3)):
        attempt(f"taken with {take}", sword, "iron_ingot 8", take=take)
    attempt("no result", "iron_sword", "dirt")
    attempt("only the second", "air", "iron_ingot")
    attempt("same item, both whole", "iron_sword", "iron_sword")
    attempt("same item, both whole, name", "iron_sword", "iron_sword", names=["Mine"])
    attempt("whole with a better one", "iron_sword", "iron_sword[enchantments={sharpness:1}]")
    result["tries"] = tries
    bot.leave()
    return result


enchant.PARTS.clear()
enchant.PARTS.update({"rules": rules, "wear": wear, "cases": cases})
if __name__ == "__main__":
    enchant.main()
