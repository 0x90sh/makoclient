#!/usr/bin/env python3
"""What the real 1.21.11 server sends and saves for advancements, seen by a player that is only a connection.

Plays with a real server as a black box: commands on its console, packets of one or two players, the files it
saves. A data pack of our own adds random trees (which are shown, where each one sits) and advancements that
say in the chat in which tick a trigger fired.

Usage: advance.py <work folder> <result folder> [base|trees|triggers ...]      (needs Java 21)

Every player writes one line per packet: {"ms", "id", "len", "body"}; `body` (hex) only for the packets in KEEP.
"mark" lines say what was done. Packet layouts: Minecraft Wiki, "Java Edition protocol/Packets"."""
import importlib.util
import json
import os
import random
import shutil
import struct
import sys
import threading
import time
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))


def load(name, *path):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, "..", *path))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = load("oracle", "worldgen-oracle", "oracle.py")
guest = load("lan_guest", "lan-guest.py")
VERSION, PORT = "1.21.11", 25599
# container content and slot, take item, experience, sounds, health, cursor, inventory slot, tab, chat, recipes,
# entity event, respawn, advancements
KEEP = {0x12, 0x14, 0x22, 0x48, 0x50, 0x53, 0x5E, 0x65, 0x66, 0x6A, 0x72, 0x73, 0x77, 0x7A, 0x80}
SKIP = {0x2C, 0x2F, 0x25, 0x0B, 0x0C, 0x2B, 0x33, 0x34, 0x36, 0x51, 0x23, 0x63}


class Player:
    def __init__(self, name, out):
        self.name, self.log, self.lock = name, open(os.path.join(out, f"{name}.jsonl"), "a"), threading.Lock()
        self.entities, self.pos, self.sequence, self.open, self.view = {}, None, 0, True, (0.0, 0.0)
        self.conn = guest.Guest(("127.0.0.1", PORT), {"events": []})
        self.conn.send(0x00, guest.varint(guest.PROTOCOL) + guest.string("localhost") + struct.pack(">H", PORT) + guest.varint(2))
        self.conn.send(0x00, guest.string(name) + bytes(16))
        self.playing = threading.Event()
        threading.Thread(target=self.run, daemon=True).start()
        if not self.playing.wait(60):
            raise SystemExit(f"{name} did not get into the world")

    def write(self, entry):
        with self.lock:
            self.log.write(json.dumps({"ms": int(time.monotonic() * 1000), **entry}) + "\n")
            self.log.flush()

    def mark(self, text):
        self.write({"mark": text})

    def run(self):
        try:
            while self.open:
                found = self.conn.read(1)
                if found:
                    self.take(*found)
        except guest.Closed:
            self.write({"mark": "closed"})
        except Exception as error:
            self.write({"mark": f"failed: {error!r}"})
            raise

    def take(self, kind, body):
        state = self.conn.state
        if state == "login":
            guest.in_login(self.conn, {}, None, None, kind, body)
            return
        if state == "configuration":
            guest.in_configuration(self.conn, kind, body)
            return
        if kind not in SKIP:
            entry = {"id": kind, "len": len(body)}
            if kind in KEEP:
                entry["body"] = body.hex()
            self.write(entry)
        guest.in_play(self.conn, kind, body)
        if kind == 0x01:
            number, i = guest.read_varint(body, 0)
            self.entities[guest.read_varint(body, i + 16)[0]] = number
        elif kind == 0x46:
            _, i = guest.read_varint(body, 0)
            self.pos = struct.unpack(">ddd", body[i : i + 24])
            self.move(*self.pos)
            if not self.playing.is_set():
                self.conn.send(0x2B)
                self.playing.set()

    def next(self):
        self.sequence += 1
        return guest.varint(self.sequence)

    def move(self, x, y, z, ground=True):
        self.conn.send(0x1D, struct.pack(">dddB", x, y, z, 1 if ground else 0))

    def hold(self, slot):
        self.conn.send(0x34, struct.pack(">h", slot))

    def use(self):
        self.conn.send(0x40, guest.varint(0) + self.next() + struct.pack(">ff", *self.view))

    def look(self, yaw, pitch):
        self.view = (yaw, pitch)
        self.conn.send(0x1F, struct.pack(">ffB", yaw, pitch, 1))

    def use_on(self, x, y, z, face=1):
        place = (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | y & 0xFFF
        self.conn.send(0x3F, guest.varint(0) + struct.pack(">Q", place) + guest.varint(face) + struct.pack(">fffBB", 0.5, 1.0 if face == 1 else 0.5, 0.5, 0, 0) + self.next())

    def interact(self, entity):
        self.conn.send(0x19, guest.varint(entity) + guest.varint(0) + guest.varint(0) + b"\0")

    def attack(self, entity):
        self.conn.send(0x19, guest.varint(entity) + guest.varint(1) + b"\0")

    def release(self):
        self.conn.send(0x28, guest.varint(5) + struct.pack(">QB", 0, 0) + guest.varint(0))

    def click(self, slot, button=0, mode=0, window=0):
        self.conn.send(0x11, guest.varint(window) + guest.varint(0) + struct.pack(">hb", slot, button) + guest.varint(mode) + guest.varint(0) + b"\0")

    def close_window(self, window=0):
        self.conn.send(0x12, guest.varint(window))

    def seen(self, tab):
        self.conn.send(0x31, guest.varint(1) if tab is None else guest.varint(0) + guest.string(tab))

    def leave(self):
        self.mark("leaves")
        self.open = False
        self.conn.sock.close()
        time.sleep(1.5)
        self.log.close()


class World:
    def __init__(self, jars, work, out, name, pack):
        self.root = os.path.join(work, name)
        shutil.rmtree(self.root, ignore_errors=True)
        self.world = os.path.join(self.root, "world")
        self.out = os.path.join(out, name)
        os.makedirs(self.world)
        os.makedirs(self.out, exist_ok=True)
        with zipfile.ZipFile(jars[1]) as jar:
            version = json.loads(jar.read("version.json"))["pack_version"]
        number = [version["data_major"], version.get("data_minor", 0)]
        pack = {"pack.mcmeta": {"pack": {"description": "probe", "pack_format": number[0], "min_format": number, "max_format": number}}, **pack}
        for file, value in pack.items():
            path = os.path.join(self.world, "datapacks", "probe", file)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as f:
                f.write(value if isinstance(value, str) else json.dumps(value))
        with open(os.path.join(self.root, "eula.txt"), "w") as f:
            f.write("eula=true\n")
        props = {"level-name": "world", "level-type": "minecraft:flat", "online-mode": "false", "view-distance": "3", "simulation-distance": "3", "server-port": PORT, "allow-flight": "true", "spawn-protection": "0", "difficulty": "easy", "generate-structures": "false"}
        with open(os.path.join(self.root, "server.properties"), "w") as f:
            f.write("".join(f"{k}={v}\n" for k, v in props.items()))
        self.jar = jars[0]
        self.start()
        for command in ("gamerule spawn_mobs false", "gamerule respawn_radius 0", "gamerule advance_time false", "gamerule advance_weather false", "scoreboard objectives add mako dummy", "setworldspawn 0 -60 0", "time set noon"):
            self.do(command)

    def start(self):
        self.server = oracle.Server(self.jar, self.root)
        self.server.wait_for("Done (", 600)

    def do(self, command, wait=0.1):
        self.server.send(command)
        time.sleep(wait)

    def saved(self, label):
        self.do("save-all flush", 2)
        self.copy(label)

    def copy(self, label):
        for folder in ("advancements", "stats"):
            path = os.path.join(self.world, folder)
            if os.path.isdir(path):
                shutil.copytree(path, os.path.join(self.out, label, folder), dirs_exist_ok=True)

    def stop(self):
        self.server.stop()
        shutil.copy(os.path.join(self.root, "server.log"), os.path.join(self.out, "server.log"))


def display(title, **more):
    return {"icon": {"id": "minecraft:stone"}, "title": title, "description": "d " + title, **more}


NEVER = {"criteria": {"c": {"trigger": "minecraft:impossible"}}}


# ---------------------------------------------------------------- the real files


def names_of(jar):
    start = "data/minecraft/advancement/"
    with zipfile.ZipFile(jar) as files:
        names = [n[len(start) : -5] for n in files.namelist() if n.startswith(start) and n.endswith(".json")]
    return sorted(n for n in names if not n.startswith("recipes/"))


def inventory_pack():
    def has(*items, **more):
        return {"criteria": {"c": {"trigger": "minecraft:inventory_changed", "conditions": {"items": list(items), **more}}}, "display": display("inv")}

    stone, dirt = {"items": "minecraft:stone"}, {"items": "minecraft:dirt"}
    files = {
        "one": has(stone), "two_same": has(stone, stone), "two": has(stone, dirt), "none": has(),
        "five": has({**stone, "count": {"min": 5}}), "two_five": has({**stone, "count": {"min": 5}}, dirt),
        "occupied2": has(slots={"occupied": {"min": 2}}), "occupied10": has(slots={"occupied": {"min": 10}}),
        "full1": has(slots={"full": {"min": 1}}), "empty35": has(slots={"empty": {"max": 35}}),
        "empty34": has(slots={"empty": {"max": 34}}),
    }
    files = {f"data/mako/advancement/inv/{k}.json": v for k, v in files.items()}
    files["data/mako/advancement/inv/root.json"] = {**NEVER, "display": display("inv", background="minecraft:gui/advancements/backgrounds/stone")}
    for name in files:
        if not name.endswith("root.json"):
            files[name]["parent"] = "mako:inv/root"
    files["data/mako/function/both.mcfunction"] = "advancement grant @a[tag=both] only story/root\nadvancement grant @a[tag=both] only story/mine_stone\nadvancement grant @a[tag=both] only nether/all_effects\nadvancement grant @a[tag=both] only story/iron_tools\n"
    return files


def base(jars, work, out):
    world = World(jars, work, out, "base", inventory_pack())
    try:
        watch = Player("Watch", world.out)
        time.sleep(2)
        first = Player("First", world.out)
        time.sleep(3)

        def step(player, mark, *commands, wait=0.6):
            player.mark(mark)
            for command in commands:
                world.do(command, 0)
            time.sleep(wait)

        for item in ("oak_log", "crafting_table", "cobblestone", "iron_ingot", "iron_helmet", "iron_boots", "netherite_helmet", "netherite_chestplate", "netherite_leggings", "netherite_boots", "ochre_froglight", "pearlescent_froglight", "verdant_froglight", "diamond", "wither_skeleton_skull", "elytra"):
            step(first, f"give {item}", f"give First {item}")
        step(first, "give diamond again", "give First diamond")
        step(first, "one criterion of many", "advancement grant First only adventure/adventuring_time minecraft:plains")
        step(first, "and a second", "advancement grant First only adventure/adventuring_time minecraft:desert")
        step(first, "one criterion, hidden", "advancement grant First only nether/all_effects")
        step(first, "revoke criterion", "advancement revoke First only adventure/adventuring_time minecraft:plains")
        step(first, "a challenge with experience", "advancement grant First only adventure/sniper_duel")
        for tab in ("minecraft:story/root", "minecraft:nether/root", "minecraft:story/mine_stone", "minecraft:husbandry/root", "minecraft:no/such", None, "minecraft:adventure/root"):
            first.mark(f"seen {tab}")
            first.seen(tab)
            time.sleep(0.5)
        world.saved("with-first")
        first.leave()
        world.copy("first-left")
        time.sleep(1)
        first = Player("First", world.out)
        first.mark("is back")
        time.sleep(3)
        step(first, "dies", "kill First", wait=1)
        first.conn.send(0x0B, guest.varint(0))
        time.sleep(2)
        step(first, "to the nether", "execute in minecraft:the_nether run tp First 0 100 0", wait=2)
        step(first, "back", "execute in minecraft:overworld run tp First 0 -60 0", wait=2)
        step(first, "reload", "reload", wait=6)
        first.leave()

        for order in range(2):
            both = Player(f"Both{order}", world.out)
            time.sleep(2)
            step(both, "several in one tick", f"tag Both{order} add both", "function mako:both", wait=1.5)
            both.leave()
        quiet = Player("Quiet", world.out)
        time.sleep(2)
        step(quiet, "no messages", "gamerule show_advancement_messages false", wait=1)
        step(quiet, "grant", "advancement grant Quiet only story/mine_stone", wait=1)
        step(quiet, "messages", "gamerule show_advancement_messages true", wait=1)
        for mode in ("creative", "adventure", "spectator"):
            step(quiet, f"mode {mode}", f"gamemode {mode} Quiet", "advancement revoke Quiet everything", "clear Quiet")
            step(quiet, "give crafting_table", "give Quiet crafting_table", wait=1)
        quiet.leave()

        # When does having an item count?
        inv = Player("Inv", world.out)
        time.sleep(2)
        for items in (("stone 1",), ("dirt 1",), ("stone 3",), ("stone 1",), ("stone 59",), ("cobblestone 1",)):
            step(inv, f"give {items}", *(f"give Inv {item}" for item in items))
        step(inv, "clear", "clear Inv", "advancement revoke Inv everything")
        step(inv, "crafting table in armour slot", "item replace entity Inv armor.head with crafting_table")
        step(inv, "clear", "clear Inv", "advancement revoke Inv everything")
        step(inv, "crafting table in off hand", "item replace entity Inv weapon.offhand with crafting_table")
        step(inv, "clear", "clear Inv", "advancement revoke Inv everything")
        step(inv, "stone and dirt", "give Inv stone 5", "give Inv dirt 5")
        step(inv, "revoke while it is there", "advancement revoke Inv everything", wait=2)
        step(inv, "give something else", "give Inv feather")
        step(inv, "give one dirt more", "give Inv dirt")
        step(inv, "revoke", "advancement revoke Inv everything")
        step(inv, "take dirt away", "clear Inv dirt 1")
        step(inv, "take one stone away", "clear Inv stone 1")
        step(inv, "revoke", "advancement revoke Inv everything")
        inv.leave()
        inv = Player("Inv", world.out)
        inv.mark("is back with items nobody counted")
        time.sleep(3)
        step(inv, "clear", "clear Inv", "advancement revoke Inv everything")
        step(inv, "stone in the first slot", "item replace entity Inv hotbar.0 with stone 7")
        step(inv, "revoke", "advancement revoke Inv everything")
        for mark, click in (("takes it up", (36,)), ("puts it into the grid", (1,)), ("takes it up again", (1,)), ("into another slot", (37,)), ("half of it", (37, 1)), ("half into a slot", (38,))):
            inv.mark(mark)
            inv.click(*click)
            time.sleep(0.6)
            step(inv, "revoke", "advancement revoke Inv everything")
        step(inv, "clear", "clear Inv", "advancement revoke Inv everything")
        for count in range(1, 12):
            step(inv, f"slot {count}", f"item replace entity Inv container.{count} with feather[custom_data={{n:{count}}}]", wait=0.3)
        step(inv, "clear", "clear Inv", "advancement revoke Inv everything")
        for count in range(0, 6):
            step(inv, f"slot {count}", f"item replace entity Inv container.{count} with feather[custom_data={{n:{count}}}]", wait=0.3)
        for slot in ("armor.head", "armor.chest", "armor.legs", "armor.feet", "weapon.offhand"):
            step(inv, slot, f"item replace entity Inv {slot} with feather[custom_data={{n:9}}]", wait=0.3)
        inv.leave()

        # Every advancement alone, as a new player has it.
        solo = Player("Solo", world.out)
        time.sleep(2)
        for name in names_of(jars[1]):
            step(solo, f"only {name}", f"advancement grant Solo only {name}", wait=0.25)
            step(solo, "revoke", "advancement revoke Solo everything", wait=0.25)
        step(solo, "everything", "advancement grant Solo everything", wait=4)
        solo.leave()
        solo = Player("Solo", world.out)
        solo.mark("is back with everything")
        time.sleep(3)
        solo.leave()
        watch.leave()
    finally:
        world.stop()
    world.copy("stopped")
    world.start()
    try:
        again = Player("Solo", world.out)
        again.mark("after another start of the server")
        time.sleep(3)
        again.leave()
    finally:
        world.stop()


# ---------------------------------------------------------------- random trees


def trees(jars, work, out):
    dice = random.Random(774)
    plan, files = [], {}
    for number in range(12):
        size = [3, 5, 8, 12, 16, 20, 25, 30, 30, 30, 40, 40][number]
        nodes = []
        for at in range(size):
            name = "root" if at == 0 else "%04x" % dice.randrange(1 << 16)
            parent = None if at == 0 else dice.choice(nodes[-6:] if number % 2 else nodes)["name"]
            bare = at > 0 and number >= 6 and dice.random() < 0.15
            hidden = at > 0 and dice.random() < (0.35 if number >= 4 else 0.0)
            nodes.append({"name": name, "parent": parent, "bare": bare, "hidden": hidden})
        plan.append(nodes)
        for node in nodes:
            value = dict(NEVER)
            if node["parent"]:
                value["parent"] = f"mako:t{number}/{node['parent']}"
            if not node["bare"]:
                value["display"] = display(node["name"], hidden=node["hidden"])
            files[f"data/mako/advancement/t{number}/{node['name']}.json"] = value
    world = World(jars, work, out, "trees", files)
    with open(os.path.join(world.out, "plan.json"), "w") as f:
        json.dump(plan, f)
    try:
        player = Player("Tree", world.out)
        time.sleep(2)
        for number, nodes in enumerate(plan):
            done = set()
            for turn in range(14):
                node = dice.choice(nodes)["name"]
                verb = "revoke" if node in done else "grant"
                done ^= {node}
                player.mark(json.dumps({"tree": number, "done": sorted(done)}))
                world.do(f"advancement {verb} Tree only mako:t{number}/{node}", 0.25)
            player.mark(json.dumps({"tree": number, "done": "all"}))
            world.do(f"advancement grant Tree from mako:t{number}/root", 0.5)
            player.mark("revoke")
            world.do("advancement revoke Tree everything", 0.5)
        player.leave()
    finally:
        world.stop()


# ---------------------------------------------------------------- triggers


def triggers(jars, work, out):
    kinds = ("tick location slept_in_bed placed_block consume_item item_used_on_block filled_bucket player_killed_entity entity_killed_player player_hurt_entity entity_hurt_player killed_by_arrow bred_animals tame_animal player_interacted_with_entity changed_dimension effects_changed started_riding using_item recipe_crafted recipe_unlocked enter_block item_durability_changed used_totem summoned_entity fall_from_height levitation target_hit nether_travel shot_crossbow any_block_use default_block_use inventory_changed").split()
    needs = {"recipe_crafted": {"recipe_id": "minecraft:oak_planks"}, "recipe_unlocked": {"recipe": "minecraft:piston"}}
    files, fast = {}, {"tick", "location", "enter_block", "using_item", "levitation"}
    for kind in kinds:
        files[f"data/mako/advancement/on/{kind}.json"] = {"criteria": {"c": {"trigger": "minecraft:" + kind, "conditions": needs.get(kind, {})}}, "rewards": {"function": f"mako:on/{kind}"}}
        say = f'execute store result score #t mako run time query gametime\ntellraw @s ["MK {kind} ",{{"score":{{"name":"#t","objective":"mako"}}}}]\n'
        files[f"data/mako/function/on/{kind}.mcfunction"] = say + (f"execute if score #{kind} mako matches 1 run " if kind in fast else "") + f"advancement revoke @s only mako:on/{kind}\n"
    world = World(jars, work, out, "triggers", files)
    try:
        bot = Player("Bot", world.out)
        time.sleep(2)

        def step(mark, *commands, wait=0.8):
            bot.mark(mark)
            for command in commands:
                world.do(command, 0)
            time.sleep(wait)

        def act(mark, action, wait=0.8):
            bot.mark(mark)
            action()
            time.sleep(wait)

        for kind in ("tick", "location"):
            step(f"{kind} on", f"scoreboard players set #{kind} mako 1", f"advancement revoke Bot only mako:on/{kind}", wait=6 if kind == "location" else 0.5)
            step(f"{kind} off", f"scoreboard players set #{kind} mako 0")
        step("effect", "effect give Bot speed 1 0", wait=2.5)
        step("two effects", "effect give Bot speed 20 0", "effect give Bot haste 20 0")
        step("effect clear", "effect clear Bot")
        step("damage from nobody", "damage Bot 1")
        step("zombie", "summon zombie 2 -60 2 {NoAI:1b,Silent:1b,Health:20f,Tags:[z]}")
        zombie = lambda: bot.entities[max(bot.entities, key=lambda k: bot.entities[k])]
        step("damage from zombie", "damage Bot 1 mob_attack by @e[tag=z,limit=1]")
        act("attack", lambda: bot.attack(zombie()))
        step("sharp sword", "item replace entity Bot hotbar.0 with netherite_sword[enchantments={sharpness:200}]", wait=1.5)
        act("kill", lambda: bot.attack(zombie()), wait=1.5)
        step("zombie", "summon zombie 2 -60 2 {NoAI:1b,Silent:1b,Tags:[z]}")
        step("kill command", "kill @e[tag=z]", wait=1.5)
        step("zombie", "summon zombie 2 -60 2 {NoAI:1b,Silent:1b,Tags:[z]}")
        step("killed in the player's name", "damage @e[tag=z,limit=1] 100 player_attack by Bot", wait=1.5)
        step("zombie", "summon zombie 2 -60 2 {NoAI:1b,Silent:1b,Tags:[z]}")
        step("hit first, then killed by nobody", "damage @e[tag=z,limit=1] 2 player_attack by Bot", "damage @e[tag=z,limit=1] 1")
        step("killed by nobody", "damage @e[tag=z,limit=1] 100", wait=1.5)
        step("heal", "effect give Bot instant_health 1 5", "item replace entity Bot hotbar.0 with apple 3", "effect give Bot hunger 3 120", wait=3.5)
        act("eat", bot.use, wait=2.5)
        step("golden apple", "item replace entity Bot hotbar.0 with golden_apple")
        act("eat", bot.use, wait=2.5)
        step("milk", "item replace entity Bot hotbar.0 with milk_bucket")
        act("drink", bot.use, wait=2.5)
        step("stone", "item replace entity Bot hotbar.0 with stone 5")
        act("place", lambda: bot.use_on(3, -61, 0))
        step("seeds", "setblock 3 -61 2 farmland[moisture=7]", "item replace entity Bot hotbar.0 with wheat_seeds 5")
        act("plant", lambda: bot.use_on(3, -61, 2))
        step("hoe", "item replace entity Bot hotbar.0 with iron_hoe")
        act("till", lambda: bot.use_on(3, -61, 1))
        step("axe", "setblock 3 -60 3 waxed_copper_block", "item replace entity Bot hotbar.0 with iron_axe")
        act("wax off", lambda: bot.use_on(3, -60, 3))
        step("comb", "item replace entity Bot hotbar.0 with honeycomb 3")
        act("wax on", lambda: bot.use_on(3, -60, 3))
        step("glow ink", "setblock 2 -60 3 oak_sign", "item replace entity Bot hotbar.0 with glow_ink_sac")
        act("on an empty sign", lambda: bot.use_on(2, -60, 3))
        step("text", 'data merge block 2 -60 3 {front_text:{messages:["a","","",""]},back_text:{messages:["a","","",""]}}')
        act("on a sign with text", lambda: bot.use_on(2, -60, 3))
        step("chest", "setblock 1 -60 3 chest", "item replace entity Bot hotbar.0 with air")
        act("open chest", lambda: bot.use_on(1, -60, 3))
        bot.close_window(1)
        step("a table in the chest", "item replace block 1 -60 3 container.0 with crafting_table")
        act("open chest", lambda: bot.use_on(1, -60, 3))
        act("take it by shift", lambda: bot.click(0, 0, 1, 2))
        bot.close_window(2)
        step("chest with a loot table", "setblock 1 -60 3 air", 'setblock 1 -60 3 chest{LootTable:"minecraft:chests/simple_dungeon"}')
        act("open chest", lambda: bot.use_on(1, -60, 3))
        bot.close_window(3)
        step("empty bucket", "setblock 0 -61 1 water", "item replace entity Bot hotbar.0 with bucket")
        bot.look(0.0, 60.0)
        act("fill", bot.use)
        bot.look(0.0, 0.0)
        step("cows", "summon cow 2 -60 -2 {NoAI:1b,Tags:[a]}", "item replace entity Bot hotbar.0 with wheat 10")
        first = bot.entities and max(bot.entities.values())
        step("cow two", "summon cow 2 -60 -2.5 {Tags:[a]}")
        second = max(bot.entities.values())
        act("feed", lambda: bot.interact(first))
        act("feed the other", lambda: bot.interact(second), wait=0.3)
        step("let them", "data merge entity @e[tag=a,limit=1,sort=nearest,nbt={NoAI:1b}] {NoAI:0b}", wait=6)
        step("wolf", "kill @e[type=cow]", "summon wolf 2 -60 0 {NoAI:1b}", "item replace entity Bot hotbar.0 with bone 64")
        wolf = max(bot.entities.values())
        for _ in range(25):
            act("bone", lambda: bot.interact(wolf), wait=0.15)
        step("wolf gone", "kill @e[type=wolf]", "summon oak_boat 2 -60 0", "item replace entity Bot hotbar.0 with air")
        act("into the boat", lambda: bot.interact(max(bot.entities.values())), wait=1.5)
        step("out of it", "ride Bot dismount", "kill @e[type=oak_boat]")
        step("ride command", "summon pig 2 -60 0 {Tags:[p]}", "ride Bot mount @e[tag=p,limit=1]", wait=1.5)
        step("off", "ride Bot dismount", "kill @e[tag=p]")
        step("spyglass", "item replace entity Bot hotbar.0 with spyglass", "scoreboard players set #using_item mako 1", "advancement revoke Bot only mako:on/using_item")
        act("look through", bot.use, wait=0.6)
        act("stop", bot.release)
        step("off", "scoreboard players set #using_item mako 0")
        step("bed", "time set midnight", "setblock -1 -60 1 red_bed[part=foot,facing=south]", "setblock -1 -60 2 red_bed[part=head,facing=south]", "item replace entity Bot hotbar.0 with air")
        act("sleep", lambda: bot.use_on(-1, -60, 1), wait=7)
        bot.conn.send(0x29, guest.varint(0) + guest.varint(0) + guest.varint(0))
        step("awake", "time set noon", "tp Bot 0.5 -60 0.5", wait=1.5)
        step("water on", "scoreboard players set #enter_block mako 1", "advancement revoke Bot only mako:on/enter_block", "setblock 0 -60 0 water", wait=1)
        step("water off", "scoreboard players set #enter_block mako 0", "setblock 0 -60 0 air")
        step("logs", "item replace entity Bot hotbar.0 with oak_log 2")
        act("takes them", lambda: bot.click(36))
        act("into the grid", lambda: bot.click(1))
        act("planks", lambda: bot.click(0))
        act("put down", lambda: bot.click(37))
        act("all by shift", lambda: bot.click(0, 0, 1))
        step("recipe command", "recipe give Bot piston")
        step("totem", "item replace entity Bot weapon.offhand with totem_of_undying")
        step("deadly", "damage Bot 1000", wait=1.5)
        step("snow golem", "clear Bot", "effect clear Bot", "setblock 3 -60 -3 snow_block", "setblock 3 -59 -3 snow_block", "item replace entity Bot hotbar.0 with carved_pumpkin")
        act("pumpkin", lambda: bot.use_on(3, -59, -3))
        step("summoned by command", "summon iron_golem 5 -60 5")
        step("bow", "kill @e[type=!player]", "fill 0 -60 4 0 -57 4 target", "item replace entity Bot hotbar.0 with bow", "item replace entity Bot hotbar.1 with arrow 5", "tp Bot 0.5 -60 0.5 0 0")
        act("draw", bot.use, wait=1.3)
        act("shoot", bot.release, wait=2)
        step("zombie for the bow", "setblock 0 -60 4 air", "fill 0 -60 4 0 -57 4 air", "summon pig 0.5 -59 4.5 {NoAI:1b,Silent:1b,Health:1f}")
        act("draw", bot.use, wait=1.3)
        act("shoot", bot.release, wait=2)
        step("crossbow", "summon pig 0.5 -59 4.5 {NoAI:1b,Silent:1b,Health:1f}", 'item replace entity Bot hotbar.0 with crossbow[charged_projectiles=[{id:"minecraft:arrow"}]]')
        act("shoot", bot.use, wait=2)
        step("levitation", "scoreboard players set #levitation mako 1", "advancement revoke Bot only mako:on/levitation", "effect give Bot levitation 1", wait=1.5)
        step("off", "scoreboard players set #levitation mako 0")
        for tab in ("story/root", "story/root", "adventure/root"):
            act(f"seen {tab}", lambda: bot.seen("minecraft:" + tab), wait=0.3)
        step("height", "kill @e[type=!player]", "gamerule fall_damage false", "tp Bot 20.5 20 0.5", wait=1)
        x, y, z = bot.pos
        bot.mark("falls")
        speed = 0.0
        while y > -60:
            speed = min(speed + 0.5, 3.0)
            y = max(y - speed, -60.0)
            bot.move(x, y, z, y == -60.0)
            time.sleep(0.05)
        time.sleep(1)
        step("nether floor", "effect clear Bot", "execute in minecraft:the_nether run forceload add 0 0", wait=5)
        step("air", "execute in minecraft:the_nether run fill -2 99 -2 2 103 2 air", "execute in minecraft:the_nether run fill -2 99 -2 2 99 2 stone")
        step("nether", "execute in minecraft:the_nether run tp Bot 0.5 100 0.5", wait=3)
        step("back", "execute in minecraft:overworld run tp Bot 80.5 -60 0.5", wait=2)
        step("killer", "summon zombie 82 -60 2 {NoAI:1b,Silent:1b,Tags:[k]}")
        step("killed by a zombie", "damage Bot 1000 mob_attack by @e[tag=k,limit=1]", wait=1.5)
        bot.conn.send(0x0B, guest.varint(0))
        time.sleep(2)
        bot.leave()
        world.copy("stopped")
    finally:
        world.stop()


def main():
    work, out, parts = sys.argv[1], sys.argv[2], sys.argv[3:] or ["base", "trees", "triggers"]
    os.makedirs(out, exist_ok=True)
    jars = oracle.fetch_jars(VERSION, work)
    failed = []
    for part in parts:
        try:
            {"base": base, "trees": trees, "triggers": triggers}[part](jars, os.path.abspath(work), out)
        except (Exception, SystemExit) as error:
            import traceback

            traceback.print_exc()
            failed.append(f"{part}: {error!r}")
    if failed:
        raise SystemExit("\n".join(failed))


if __name__ == "__main__":
    main()
