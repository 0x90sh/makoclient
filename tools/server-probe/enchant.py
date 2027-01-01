#!/usr/bin/env python3
"""What the enchanting table and the anvil of the real 1.21.11 server do, asked by a player who clicks (player.py).

Usage: enchant.py --work DIR --out DIR [--parts NAME ...] [--samples N]      (needs Java 21)

Each part writes OUT/<part>.json; `offers` and `anvil` also write their samples as lines of JSON, gzipped.
"""
import argparse
import gzip
import itertools
import json
import os
import random
import time
import traceback
import zipfile

from player import World, offline, read_slot, read_varint  # noqa: F401

Y = -60
# The places a shelf can count from, by the Wiki, in the order the sites get them.
RING = [(x, y, z) for y in (0, 1) for x in range(-2, 3) for z in range(-2, 3) if max(abs(x), abs(z)) == 2]
ITEMS = [
    "diamond_sword", "golden_sword", "diamond_pickaxe", "stone_axe", "iron_shovel", "golden_helmet", "leather_chestplate",
    "diamond_leggings", "iron_boots", "netherite_boots", "bow", "crossbow", "trident", "mace", "fishing_rod", "book",
    "golden_hoe", "iron_spear", "turtle_helmet", "copper_chestplate",
]
TABLE = (11, 10)
FORGE = (3, 1)


def site(shelves):
    """Where the table with that many shelves stands."""
    return 20 + 8 * shelves, Y, 20


def build(bot, shelves):
    x, y, z = site(shelves)
    bot.run(f"fill {x - 3} {y} {z - 3} {x + 3} {y + 3} {z + 3} air", f"setblock {x} {y} {z} enchanting_table",
            *(f"setblock {x + dx} {y + dy} {z + dz} bookshelf" for dx, dy, dz in RING[:shelves]))


def sit(bot, x, y, z, open_it=True):
    bot.run(f"tp @s {x}.5 {y} {z + 1}.5 180 0")
    if open_it:
        bot.open(x, y, z)


def offers(world, samples, out):
    """Creative: an item goes in, one of the three offers is taken, thousands of times. A line: shelves, item,
    row, the seed before, the ten numbers before, the item after, the seed after, the ten numbers after."""
    bot = world.join()
    bot.run("gamemode creative", "clear @s", "forceload add 0 0 200 48", "xp set @s 1000 levels")
    for shelves in range(16):
        build(bot, shelves)
    chance = random.Random(1)
    file = gzip.open(os.path.join(out, "offers.jsonl.gz"), "wt")
    done, began = 0, time.time()
    per = {shelves: samples if shelves < 15 else samples * 4 for shelves in range(16)}
    for shelves in range(16):
        sit(bot, *site(shelves))
        bot.command("item replace entity @s hotbar.1 with lapis_lazuli 64")
        bot.click(1, 1, 2)
        bot.settle(2, 10)
        left = per[shelves]
        while left > 0:
            asked = []
            for _ in range(min(50, left)):
                item, row = chance.choice(ITEMS), chance.randrange(3)
                asked.append((item, row))
                bot.command(f"item replace entity @s hotbar.0 with {item}")
                bot.click(0, 0, 2)
                bot.ask()
                bot.command("data get entity @s XpSeed")
                bot.button(row)
                bot.ask()
                bot.command("data get entity @s XpSeed")
            left -= len(asked)
            found = bot.answers(2 * len(asked), 2, 10)
            seeds = []
            while len(seeds) < 2 * len(asked):
                line = bot.told()[0]
                if "commands.data.entity.query" in line:
                    seeds.append(int(line[-1]))
            for at, (item, row) in enumerate(asked):
                before, after = found[2 * at], found[2 * at + 1]
                file.write(json.dumps([shelves, item, row, seeds[2 * at], before["data"], after["slots"][0],
                                       seeds[2 * at + 1], after["data"], before["slots"][1], after["slots"][1]]) + "\n")
                done += 1
        bot.close()
        print(f"offers: {shelves} shelves, {done} samples, {time.time() - began:.0f} s", flush=True)
    file.close()
    bot.leave()
    return {"samples": done, "seconds": time.time() - began, "ring": RING}


def sound(bot):
    """The window with a fresh item in it: take the item out and put it in again."""
    bot.click(0, 0, 2)
    bot.click(0, 0, 2)
    bot.ask()


def shelf_rules(world, samples, out):
    """Which places count, what may lie between, and how many shelves count."""
    registries, blocks, _ = world.reports()
    bot = world.join()
    result = {}
    bot.run("gamemode creative", "clear @s", "forceload add 0 0 200 48")
    x, y, z = 100, Y, 24
    at = lambda place: f"{x + place[0]} {y + place[1]} {z + place[2]}"
    clear = f"fill {x - 5} {y} {z - 5} {x + 5} {y + 5} {z + 5} air"
    table = f"setblock {x} {y} {z} enchanting_table"
    bot.run(clear, table)
    sit(bot, x, y, z)
    bot.command("item replace entity @s hotbar.0 with book")
    bot.click(0, 0, 2)
    bot.settle(1, 10)
    # The offers of the same seed with 0 to 20 shelves. A seed where each number of shelves looks different.
    for attempt in range(200):
        for place in RING[:20]:
            sound(bot)
            bot.command(f"setblock {at(place)} bookshelf")
        sound(bot)
        looks = [tuple(a["data"]) for a in bot.answers(21, 1, 10)]
        bot.run(*(f"setblock {at(place)} air" for place in RING[:20]))
        if len(set(looks[:16])) == 16:
            break
        bot.command("item replace entity @s hotbar.1 with lapis_lazuli 64")
        bot.click(1, 1, 2)
        bot.button(0)
        bot.command("item replace entity @s hotbar.0 with book")
        bot.click(0, 0, 2)
        bot.settle(1, 10)
    result["looks"] = looks
    result["attempts"] = attempt + 1
    count = lambda found: looks.index(tuple(found["data"])) if tuple(found["data"]) in looks else tuple(found["data"])
    # One shelf alone, at every place around. The player stands inside some of them; that does not matter.
    places = [p for p in itertools.product(range(-4, 5), range(0, 4), range(-4, 5)) if p != (0, 0, 0)]
    places += [(dx, -1, dz) for dx in range(-4, 5) for dz in range(-4, 5)]
    for place in places:
        before = "grass_block" if place[1] < 0 else "air"
        bot.command(f"setblock {at(place)} bookshelf")
        sound(bot)
        bot.command(f"setblock {at(place)} {before}")
    counts = {place: count(found) for place, found in zip(places, bot.answers(len(places), 1, 10))}
    result["alone"] = [[*place, n] for place, n in counts.items() if n != 0]
    good = [place for place, n in counts.items() if n == 1]
    bot.sync()
    # One shelf and one stone.
    pairs = [(p, q) for p in good for q in itertools.product(range(-2, 3), range(0, 3), range(-2, 3)) if q not in (p, (0, 0, 0))]
    blocked = []
    for p, q in pairs:
        bot.command(f"setblock {at(p)} bookshelf")
        bot.command(f"setblock {at(q)} stone")
        sound(bot)
        bot.command(f"setblock {at(q)} air")
        bot.command(f"setblock {at(p)} air")
    for (p, q), found in zip(pairs, bot.answers(len(pairs), 1, 10)):
        if count(found) != 1:
            blocked.append([p, q, count(found)])
    result["stones_tried"], result["blocked"] = len(pairs), blocked
    bot.sync()
    # Every block between the table and a shelf, and every block in the place of the shelf.
    names = sorted(name.split(":")[1] for name in blocks)
    for name in names:
        bot.command(f"setblock {at((2, 0, 0))} bookshelf")
        bot.command(f"setblock {at((1, 0, 0))} {name}")
        bot.command(f"execute if block {at((1, 0, 0))} {name}")
        sound(bot)
        bot.command(f"setblock {at((1, 0, 0))} air")
        bot.command(f"setblock {at((2, 0, 0))} {name}")
        sound(bot)
        bot.command(f"setblock {at((2, 0, 0))} air")
    found = bot.answers(2 * len(names), 1, 10)
    result["lets_through"] = [n for n, a in zip(names, found[::2]) if count(a) == 1]
    result["lets_through_other"] = [[n, count(a)] for n, a in zip(names, found[::2]) if count(a) not in (0, 1)]
    result["counts_as_shelf"] = [[n, count(a)] for n, a in zip(names, found[1::2]) if count(a) != 0]
    bot.sync()
    bot.run(clear, table)
    # When the offers change: a shelf placed while the item lies there, then the lapis, then the item moved.
    steps = []
    bot.ask()
    bot.command(f"setblock {at((2, 0, 0))} bookshelf")
    bot.ask()
    steps.append(["nothing, then shelf placed", bot.answers(2, 1, 10)])
    time.sleep(1)
    bot.ask()
    steps.append(["a second later", bot.answers(1, 1, 10)])
    bot.command("item replace entity @s hotbar.1 with lapis_lazuli 5")
    bot.click(1, 1, 2)
    bot.ask()
    steps.append(["lapis put in", bot.answers(1, 2, 10)])
    sound(bot)
    steps.append(["item moved", bot.answers(1, 1, 10)])
    result["when"] = steps
    # The same seed: other tables, heights, items.
    same = []
    for item in ITEMS:
        bot.command(f"item replace entity @s hotbar.0 with {item}")
        bot.click(0, 0, 2)
        bot.ask()
    same = [[i, a["data"]] for i, a in zip(ITEMS, bot.answers(len(ITEMS), 1, 10))]
    result["same_seed"] = same
    result["seed"] = bot.get("XpSeed")
    bot.close()
    bot.run(f"setblock {x + 20} {y + 3} {z} enchanting_table", f"setblock {x + 22} {y + 3} {z} bookshelf",
            f"setblock {x + 20} {y + 2} {z + 1} stone")
    bot.run(f"tp @s {x + 20}.5 {y + 3} {z + 1}.5 180 0")
    bot.open(x + 20, y + 3, z)
    bot.command("item replace entity @s hotbar.0 with book")
    bot.click(0, 0, 2)
    result["another_table"] = bot.settle(1, 10)["data"]
    bot.leave()
    return result


def every_item(world, samples, out):
    """What each item gets offered with 15 shelves, and stacks with something on them."""
    registries, _, _ = world.reports()
    items = sorted(registries["minecraft:item"]["entries"], key=lambda n: registries["minecraft:item"]["entries"][n]["protocol_id"])
    bot = world.join("Items")
    bot.run("gamemode creative", "clear @s", "forceload add 0 0 200 48")
    build(bot, 15)
    sit(bot, *site(15))
    cases = [name.split(":")[1] for name in items] + [
        "book 16", "diamond_sword[enchantments={sharpness:1}]", "diamond_sword[enchantments={}]", "diamond_sword[!enchantments]",
        "diamond_sword[!enchantable]", "stick[enchantable={value:10}]", "stick[enchantable={value:10}] 5",
        "diamond_sword[damage=100]", "diamond_sword[repair_cost=7,custom_name='Mine']", "diamond_sword[unbreakable={}]",
        "book[custom_name='Mine',repair_cost=3]", "book[enchantments={mending:1}]", "book[stored_enchantments={mending:1}]",
        "written_book", "enchanted_book", "enchanted_book[stored_enchantments={mending:1}]", "book[enchantable={value:30}]",
        "golden_sword[enchantable={value:1}]", "diamond_sword[max_stack_size=16,!max_damage] 4",
    ]
    rows = []
    for start in range(0, len(cases), 40):
        part = cases[start:start + 40]
        for case in part:
            bot.command(f"item replace entity @s hotbar.0 with {case}")
            bot.click(0, 0, 2)
            bot.ask()
            bot.command("item replace entity @s hotbar.0 with air")
            bot.click(0, 0, 2)
            bot.command("clear @s")
        for case, found in zip(part, bot.answers(len(part), 1, 10)):
            rows.append([case, found["data"], found["slots"][0]])
    bot.sync()
    # And what comes out of some of them.
    results = []
    for case in cases[len(items):]:
        for row in range(3):
            bot.command("item replace entity @s hotbar.1 with lapis_lazuli 64")
            bot.click(1, 1, 2)
            bot.command(f"item replace entity @s hotbar.0 with {case}")
            bot.click(0, 0, 2)
            bot.ask()
            bot.button(row)
            bot.ask()
            before, after = bot.answers(2, 2, 10)
            results.append([case, row, before, after])
            bot.command("item replace entity @s hotbar.0 with air")
            bot.click(0, 0, 2)
            bot.command("clear @s")
    bot.leave()
    return {"offers": rows, "results": results}


def level(bot):
    return [bot.get(path) for path in ("XpLevel", "XpP", "XpTotal", "XpSeed", "Score")]


def survival(world, samples, out):
    """What an enchantment costs, what is refused, what else the player and the world hear of it."""
    bot = world.join("Cost")
    result, x, y, z = {}, *site(15)
    bot.run("gamemode survival", "clear @s", "forceload add 0 0 200 48", "scoreboard objectives add n minecraft.custom:minecraft.enchant_item")
    build(bot, 15)
    sit(bot, x, y, z)
    result["opened"] = [e for e in bot.events if e[0] in ("open", "slot")]
    result["empty_window"] = bot.settle(2, 10)
    result["fresh_player"] = level(bot)
    tries = []

    def attempt(name, mode, item, lapis, levels, points, row):
        bot.run(f"gamemode {mode}", f"xp set @s {levels} levels", f"xp set @s {points} points")
        if lapis:
            bot.command(f"item replace entity @s hotbar.1 with lapis_lazuli {lapis}")
            bot.click(1, 1, 2)
        bot.command(f"item replace entity @s hotbar.0 with {item}")
        bot.click(0, 0, 2)
        before, had = bot.settle(2, 10), level(bot)
        del bot.events[:]
        if callable(levels):
            pass
        bot.button(row)
        after = bot.settle(2, 10)
        time.sleep(0.2)
        bot.sync()
        tries.append({"case": name, "mode": mode, "row": row, "before": before, "levels_before": had, "after": after,
                      "levels_after": level(bot), "events": [e for e in bot.events if e[0] != "slot"]})
        bot.command("item replace entity @s hotbar.0 with air")
        bot.click(0, 0, 2)
        bot.command("item replace entity @s hotbar.1 with air")
        bot.click(1, 1, 2)
        bot.run("clear @s")
        return before

    for row in range(3):
        attempt("rich", "survival", "diamond_sword", 10, 60, 50, row)
        attempt("just enough lapis", "survival", "diamond_sword", row + 1, 60, 50, row)
        attempt("one lapis too few", "survival", "diamond_sword", row, 60, 50, row)
        # The offers stay the same while nothing is enchanted, so the price is known.
        price = tries[-1]["before"]["data"][row]
        attempt("one level too few", "survival", "diamond_sword", 10, price - 1, 3, row)
        attempt("just enough levels", "survival", "diamond_sword", 10, price, 3, row)
        attempt("creative, no lapis", "creative", "diamond_sword", 0, 0, 0, row)
        attempt("creative, lapis", "creative", "diamond_sword", 10, 60, 50, row)
        attempt("creative, lapis, no levels", "creative", "diamond_sword", 10, 0, 0, row)
        attempt("already enchanted", "survival", "diamond_sword[enchantments={mending:1}]", 10, 60, 50, row)
        attempt("book", "survival", "book", 10, 60, 50, row)
    for number in (3, 4, -1, 100):
        attempt(f"button {number}", "survival", "diamond_sword", 10, 60, 50, number)
    result["tries"] = tries
    bot.command("scoreboard players get @s n")
    result["statistic"] = bot.told()[0]
    bot.command("advancement grant @s only minecraft:nothing")
    # Closing with something in it, with room and with a full inventory.
    bot.command("item replace entity @s hotbar.0 with diamond_sword")
    bot.click(0, 0, 2)
    bot.command("item replace entity @s hotbar.1 with lapis_lazuli 5")
    bot.click(1, 1, 2)
    bot.sync()
    bot.close()
    result["closed"] = bot.get("Inventory")
    # The sound of the table, many times.
    bot.run("gamemode creative", "clear @s")
    bot.open(x, y, z)
    bot.command("item replace entity @s hotbar.1 with lapis_lazuli 64")
    bot.click(1, 1, 2)
    bot.sync()
    del bot.events[:]
    for _ in range(300):
        bot.command("item replace entity @s hotbar.0 with book")
        bot.click(0, 0, 2)
        bot.button(0)
    bot.sync()
    time.sleep(0.5)
    result["sounds"] = [e for e in bot.events if e[0] == "sound"]
    # A table with a name.
    bot.close()
    bot.run(f"setblock {x} {y} {z} air", f"setblock {x} {y} {z} enchanting_table{{CustomName:'Mine'}}")
    del bot.events[:]
    bot.open(x, y, z)
    result["named"] = [e for e in bot.events if e[0] == "open"]
    bot.leave()
    return result


def write_seed(path, seed):
    """Puts a seed into a saved player. The name and the tag type stand before the four bytes."""
    data = bytearray(gzip.open(path).read())
    at = data.find(b"\x03\x00\x06XpSeed")
    if at < 0:
        return None
    old = int.from_bytes(data[at + 9:at + 13], "big", signed=True)
    data[at + 9:at + 13] = (seed & 0xFFFFFFFF).to_bytes(4, "big")
    with gzip.open(path, "wb") as file:
        file.write(data)
    return old


def seeds(world, samples, out):
    """What a seed decides, and when it changes."""
    result = {"fresh": []}
    for name in ("One", "Two", "Three"):
        bot = world.join(name)
        result["fresh"].append([name, bot.get("XpSeed")])
        bot.leave()
    bot = world.join("Seed")
    bot.run("gamemode creative", "clear @s", "forceload add 0 0 200 48", "gamerule immediate_respawn true", "gamerule doImmediateRespawn true")
    for shelves in range(16):
        build(bot, shelves)

    def look(bot, shelves):
        sit(bot, *site(shelves))
        for item in ("book", "diamond_sword", "golden_helmet"):
            bot.command(f"item replace entity @s hotbar.0 with {item}")
            bot.click(0, 0, 2)
            bot.ask()
        return [a["data"] for a in bot.answers(3, 1, 10)]

    life = [["first", bot.get("XpSeed"), look(bot, 15)], ["looked again", bot.get("XpSeed"), look(bot, 15)]]
    bot.close()
    bot.run("kill @s")
    time.sleep(1)
    bot.send(0x0B, bytes([0]))
    time.sleep(1)
    life.append(["died", bot.get("XpSeed")])
    bot.leave()
    time.sleep(1)
    bot = world.join("Seed")
    life.append(["joined again", bot.get("XpSeed"), look(bot, 15)])
    bot.leave()
    result["life"] = life
    path = world.player_file("Seed")
    given = []
    # Each seed: offers for 0 to 15 shelves, then the first enchantment of each row from the same seed.
    chance = random.Random(2)
    chosen = [0, 1, 2, 15, 16, 17, 65536, -1, 2147483647, -2147483648, 123456789] + [chance.randrange(-2**31, 2**31) for _ in range(9)]
    for seed in chosen:
        for again in range(2 if seed in (0, 1) else 1):
            write_seed(path, seed)
            bot = world.join("Seed")
            entry = {"seed": seed, "is": bot.get("XpSeed"), "offers": [[n, look(bot, n)] for n in range(0, 16, 1 if seed in (1, 123456789) else 5)]}
            bot.leave()
            given.append(entry)
    for seed in chosen[1:12]:
        for row in range(3):
            for item in ("book", "diamond_sword"):
                write_seed(path, seed)
                bot = world.join("Seed")
                sit(bot, *site(15))
                bot.command("item replace entity @s hotbar.1 with lapis_lazuli 64")
                bot.click(1, 1, 2)
                bot.command(f"item replace entity @s hotbar.0 with {item}")
                bot.click(0, 0, 2)
                before = bot.settle(1, 10)
                bot.button(row)
                after = bot.settle(1, 10)
                given.append({"seed": seed, "row": row, "item": item, "before": before, "after": after, "then": bot.get("XpSeed")})
                bot.leave()
    result["given"] = given
    return result


PARTS = {"survival": survival, "shelves": shelf_rules, "items": every_item, "offers": offers, "seeds": seeds}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--parts", nargs="*", default=list(PARTS))
    parser.add_argument("--samples", type=int, default=3000)
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    os.makedirs(args.work, exist_ok=True)
    failed = []
    for part in args.parts:
        world = World(os.path.abspath(args.work))
        began = time.time()
        try:
            result = PARTS[part](world, args.samples, args.out)
            with open(os.path.join(args.out, part + ".json"), "w") as file:
                json.dump(result, file, separators=(",", ":"))
            print(f"{part}: done in {time.time() - began:.0f} s", flush=True)
        except (Exception, SystemExit):
            failed.append(part)
            traceback.print_exc()
        finally:
            world.server.stop()
            os.replace(os.path.join(world.root, "server.log"), os.path.join(args.out, part + ".server.log"))
    if failed:
        raise SystemExit(f"failed: {failed}")


if __name__ == "__main__":
    main()
