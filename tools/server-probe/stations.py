#!/usr/bin/env python3
"""Asks the real 1.21.11 server what it does with the windows of its work stations.

The server runs as a black box (no game code is read). A player without a screen joins it, opens the
windows and clicks; every window packet is written down in order, and after each part what the server
holds, by `/data get`. The player claims nothing about its clicks (no changed slots), so the server
corrects it and the answer shows the whole outcome. What the real client is sent, which does claim, is
in the recordings 1.21.11-menu-results and 1.21.11-menu-clicks of mako-difftest.

    python3 tools/server-probe/stations.py --work DIR --out DIR [scene ...]

Written from the Minecraft Wiki ("Java Edition protocol") and minecraft-data `pc/1.21.11`.
"""
import argparse
import gzip
import importlib.util
import json
import os
import re
import shutil
import socket
import struct
import sys
import threading
import time
import traceback
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from wire import CLIENTBOUND, decode  # noqa: E402

SPEC = importlib.util.spec_from_file_location("oracle", os.path.join(HERE, "..", "worldgen-oracle", "oracle.py"))
oracle = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(oracle)

VERSION, PROTOCOL, PORT = "1.21.11", 774, 25599
GROUND = -60
AT = (0, GROUND, 2)
HOME = (0.5, GROUND, 0.5)
LEFT, RIGHT = 0, 1
PICKUP, SHIFT, SWAP, CLONE, THROW, DRAG, ALL = range(7)
STATIONS = {
    "stonecutter": ("stonecutter", 2, 1),
    "smithing_table": ("smithing_table", 4, 3),
    "grindstone": ("grindstone[face=floor,facing=north]", 3, 2),
    "loom": ("loom", 4, 3),
    "cartography_table": ("cartography_table", 3, 2),
    "crafting_table": ("crafting_table", 10, 0),
    "anvil": ("anvil", 3, 2),
    "enchanting_table": ("enchanting_table", 2, None),
    "brewing_stand": ("brewing_stand", 5, None),
    "dispenser": ("dispenser[facing=north]", 9, None),
    "dropper": ("dropper[facing=north]", 9, None),
    "crafter": ("crafter[orientation=north_up]", 9, 45),
}
# What goes into the own slots of each window.
FILLING = {
    "stonecutter": ["stone 5"],
    "smithing_table": ["netherite_upgrade_smithing_template 2", "diamond_sword", "netherite_ingot 3"],
    "grindstone": ["iron_sword[damage=40]", "iron_sword[damage=50]"],
    "loom": ["white_banner 3", "red_dye 4", "creeper_banner_pattern"],
    "cartography_table": ["filled_map[map_id=0]", "paper 5"],
    "crafting_table": [None, "oak_planks 3", "stick 2"],
    "anvil": ["iron_sword[damage=40]", "iron_ingot 3"],
    "enchanting_table": ["iron_sword", "lapis_lazuli 3"],
    "brewing_stand": ["potion[potion_contents=water]", None, None, "sugar 3", "blaze_powder 2"],
    "dispenser": ["arrow 7", "stone 3"],
    "dropper": ["arrow 7", "stone 3"],
    "crafter": ["oak_planks 7"],
}


def varint(value):
    out = b""
    value &= 0xFFFFFFFF
    while value > 0x7F:
        out += bytes([value & 0x7F | 0x80])
        value >>= 7
    return out + bytes([value])


def string(text):
    data = text.encode()
    return varint(len(data)) + data


def position(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | y & 0xFFF)


class Player:
    def __init__(self, name, out):
        self.name, self.out = name, out
        self.log = []
        self.lock = threading.Condition()
        self.sock = socket.create_connection(("127.0.0.1", PORT), timeout=60)
        self.state, self.buffer = "login", b""
        self.window = self.window_state = self.sequence = 0
        self.at, self.gone, self.joined = HOME, None, False
        self.send(0x00, varint(PROTOCOL) + string("localhost") + struct.pack(">H", PORT) + varint(2))
        self.send(0x00, string(name) + bytes(16))
        threading.Thread(target=self.read, daemon=True).start()

    def send(self, number, body=b""):
        data = varint(number) + body
        self.sock.sendall(varint(len(data)) + data)

    def read(self):
        try:
            while True:
                data = self.sock.recv(1 << 16)
                if not data:
                    raise OSError("closed")
                self.buffer += data
                self.packets()
        except (OSError, IndexError) as error:
            with self.lock:
                self.gone = repr(error)
                self.lock.notify_all()

    def packets(self):
        while True:
            length = shift = i = 0
            while True:
                if i >= len(self.buffer):
                    return
                byte = self.buffer[i]
                i += 1
                length |= (byte & 0x7F) << shift
                shift += 7
                if not byte & 0x80:
                    break
            if len(self.buffer) < i + length:
                return
            data, self.buffer = self.buffer[i : i + length], self.buffer[i + length :]
            number = i = 0
            shift = 0
            while True:
                byte = data[i]
                i += 1
                number |= (byte & 0x7F) << shift
                shift += 7
                if not byte & 0x80:
                    break
            getattr(self, self.state)(number, data[i:])

    def login(self, number, body):
        if number == 0x02:
            self.send(0x03)
            self.state = "configuration"
            self.send(0x02, string("minecraft:brand") + string("vanilla"))
            self.send(0x00, string("en_us") + bytes([6, 0, 1, 0x7F, 1, 0, 1, 0]))

    def configuration(self, number, body):
        if number == 0x03:
            self.send(0x03)
            self.state = "play"
        elif number in (0x04, 0x05):
            self.send(number, body)
        elif number == 0x0E:
            self.send(0x07, body)

    def play(self, number, body):
        if number == 0x2B:
            self.send(0x1B, body)
        elif number == 0x3B:
            self.send(0x2C, body)
        elif number == 0x0B:
            self.send(0x0A, struct.pack(">f", 20.0))
        elif number == 0x46:
            end = 1
            while body[end - 1] & 0x80:
                end += 1
            self.send(0x00, body[:end])
            self.at = struct.unpack(">3d", body[end : end + 24])
            if not self.joined:
                self.send(0x2B)
        with self.lock:
            self.joined = self.joined or number == 0x46
            if number in (0x21, 0x77, 0x3F):
                found = re.search(rb"mark-(\d+)", body)
                if found:
                    self.log.append({"mark": int(found[1])})
            elif number in CLIENTBOUND:
                name, read = CLIENTBOUND[number]
                packet = decode(read, body)
                self.log.append({name: packet})
                if name == "open_screen":
                    self.window, self.window_state = packet["window"], 0
                elif name == "container_close":
                    self.window, self.window_state = 0, 0
                elif name in ("container_set_content", "container_set_slot") and packet.get("window") == self.window:
                    self.window_state = packet["state"]
            self.lock.notify_all()

    def click(self, slot, button=LEFT, mode=PICKUP, state=None, window=None):
        state = self.window_state if state is None else state
        window = self.window if window is None else window
        body = varint(window) + varint(state) + struct.pack(">hb", slot, button) + varint(mode)
        self.send(0x11, body + varint(0) + b"\x00")

    def button(self, button):
        self.send(0x10, varint(self.window) + varint(button))

    def slot_state(self, slot, on):
        self.send(0x13, varint(slot) + varint(self.window) + bytes([on]))

    def close(self, window=None):
        self.send(0x12, varint(self.window if window is None else window))
        self.window = 0

    def use_on(self, at, hand=0, face=2):
        self.sequence += 1
        body = varint(hand) + position(*at) + varint(face) + struct.pack(">3f", 0.5, 0.5, 0.0)
        self.send(0x3F, body + b"\x00\x00" + varint(self.sequence))

    def use(self, hand=0):
        self.sequence += 1
        self.send(0x40, varint(hand) + varint(self.sequence) + struct.pack(">2f", 0.0, 0.0))

    def move(self, x, y, z):
        self.send(0x1D, struct.pack(">3d", x, y, z) + b"\x01")

    def sneak(self, on):
        self.send(0x2A, bytes([0x20 if on else 0]))

    def dig(self, at):
        self.sequence += 1
        self.send(0x28, varint(0) + position(*at) + b"\x01" + varint(self.sequence))

    def leave(self):
        self.sock.close()


class Probe:
    def __init__(self, server, out, recipes):
        self.server, self.out, self.recipes = server, out, recipes
        self.marks, self.rate = 0, 20
        self.scene = []
        self.players = {}
        self.bot = self.join("Bot")

    def join(self, name):
        player = self.players[name] = Player(name, self.out)
        with player.lock:
            player.lock.wait_for(lambda: player.joined or player.gone, 60)
        if player.gone or not player.joined:
            raise RuntimeError(f"{name} did not join: {player.gone}")
        self.ask(f"gamemode survival {name}")
        return player

    def ask(self, *commands):
        """Runs commands and returns the lines of the log up to the next mark. Everybody has every packet of
        before the mark by then."""
        self.marks += 1
        for command in commands:
            self.server.send(command)
        self.server.send(f"say mark-{self.marks}")
        lines, end = [], time.time() + 120
        while True:
            line = self.server.lines.get(timeout=max(0.1, end - time.time()))
            if re.search(rf"mark-{self.marks}\b", line):
                break
            lines.append(line.split("]: ", 1)[-1].rstrip())
        for player in self.players.values():
            with player.lock:
                there = lambda: player.gone or any(e.get("mark") == self.marks for e in player.log)
                player.lock.wait_for(there, 30)
        return lines

    def speed(self, rate):
        self.ask(f"tick rate {rate}")
        self.rate = rate

    def quiet(self, *commands):
        self.ask(*commands)
        for player in self.players.values():
            player.log.clear()

    def ticks(self, count):
        """Lets whole ticks pass (the game is frozen meanwhile)."""
        self.ask(f"tick step {count}")
        time.sleep((count + 2) / self.rate)
        self.ask()

    def then(self, what, *asks, player=None, settle=2):
        """Writes down what the server said since the last time."""
        for _ in range(settle):
            self.ask()
        entry = {"do": what}
        for name, who in self.players.items():
            with who.lock:
                said = [e for e in who.log if "mark" not in e]
                who.log.clear()
            if said:
                entry["said" if name == "Bot" else f"said_{name}"] = said
            if who.gone:
                entry["gone"] = who.gone
        if asks:
            entry["holds"] = {ask: self.ask(ask) for ask in asks}
            for who in self.players.values():
                who.log.clear()
        self.scene.append(entry)
        return entry

    def fresh(self, block=None, mode="survival"):
        bot = self.bot
        bot.sneak(False)
        bot.close()
        x, y, z = AT
        self.quiet(
            f"gamemode {mode} Bot", f"tp Bot {HOME[0]} {HOME[1]} {HOME[2]} 0 30", "clear Bot",
            f"fill -5 {GROUND} -5 5 {GROUND + 3} 9 air", "kill @e[type=!player]", "kill @e[type=!player]", "xp set Bot 0 points",
            "xp set Bot 0 levels", "effect clear Bot",
            *([f"setblock {x} {y} {z} {block}"] if block else []),
        )

    def give(self, *stacks, first="hotbar.0"):
        kind, number = first.split(".")
        for offset, stack in enumerate(stacks):
            if stack:
                self.server.send(f"item replace entity Bot {kind}.{int(number) + offset} with {stack}")
        self.ask()

    def open(self, at=AT, log="open"):
        self.bot.use_on(at)
        for _ in range(3):
            self.ask()
        if log:
            self.then(log)
        else:
            self.bot.log.clear()


INVENTORY = "data get entity Bot Inventory"
GROUND_ITEMS = "execute as @e[type=item] run data get entity @s"
ORBS = "execute as @e[type=experience_orb] run data get entity @s"
BLOCK = f"data get block {AT[0]} {AT[1]} {AT[2]}"


def fill(probe, name, cursor=True):
    """Opens a station, puts its things in and leaves a stack on the cursor."""
    block, own, _ = STATIONS[name]
    bot = probe.bot
    probe.fresh(block)
    stacks = FILLING[name]
    probe.give(*stacks, *([None] * (7 - len(stacks))), "diamond 9")
    probe.open(log=None)
    hotbar = own + 27
    for slot, stack in enumerate(stacks):
        if stack:
            bot.click(hotbar + slot)
            probe.ask()
            bot.click(slot)
            probe.ask()
            bot.click(hotbar + slot)
            probe.ask()
    if name in ("stonecutter", "loom"):
        bot.button(0)
    if cursor:
        bot.click(hotbar + 7)
    probe.then(f"{name}: filled")


def s_open(probe):
    for name, (block, own, _) in STATIONS.items():
        probe.fresh(block)
        probe.give("stone 3")
        probe.open(log=f"{name}: open")
        probe.bot.close()
        probe.then(f"{name}: close", INVENTORY)
        probe.fresh(block)
        probe.give("stone 3")
        probe.bot.sneak(True)
        probe.open(log=f"{name}: open while sneaking with a stone")
        probe.quiet("clear Bot")
        probe.open(log=f"{name}: open while sneaking with nothing")
        probe.fresh(block, "spectator")
        probe.open(log=f"{name}: open as spectator")
        probe.fresh(block, "adventure")
        probe.give("stone 3")
        probe.open(log=f"{name}: open in adventure mode")
        probe.fresh(block)
        probe.quiet(f"setblock {AT[0]} {AT[1] + 1} {AT[2]} stone")
        probe.open(log=f"{name}: open under a stone")
    probe.fresh("brewing_stand{CustomName:'Mine'}")
    probe.open(log="brewing stand with a name")
    probe.fresh("dispenser{CustomName:'Mine'}")
    probe.open(log="dispenser with a name")


def s_close(probe):
    for name, (block, own, _) in STATIONS.items():
        fill(probe, name)
        probe.bot.close()
        probe.then(f"{name}: close", INVENTORY, GROUND_ITEMS, BLOCK)
        fill(probe, name)
        # Two free slots for three stacks or more.
        probe.server.send("item replace entity Bot hotbar.7 with air")
        for slot in range(9):
            probe.server.send(f"item replace entity Bot hotbar.{slot} with dirt 64")
        for slot in range(1, 27):
            probe.server.send(f"item replace entity Bot inventory.{slot} with dirt 64")
        probe.then(f"{name}: one free slot")
        probe.bot.close()
        probe.then(f"{name}: close with one free slot", INVENTORY, GROUND_ITEMS)


def s_gone(probe):
    x, y, z = AT
    turned = {
        "stonecutter": "stonecutter[facing=south]", "grindstone": "grindstone[face=wall,facing=south]",
        "loom": "loom[facing=south]", "anvil": "chipped_anvil", "dispenser": "dispenser[facing=up]",
        "dropper": "dropper[facing=up]", "crafter": "crafter[orientation=up_north]",
        "brewing_stand": "brewing_stand[has_bottle_0=true]",
    }
    for name in STATIONS:
        for what in ("air", "stone", turned.get(name)):
            if what:
                fill(probe, name)
                probe.server.send(f"setblock {x} {y} {z} {what}")
                probe.then(f"{name}: becomes {what}", INVENTORY, GROUND_ITEMS, BLOCK, settle=4)
        fill(probe, name)
        probe.server.send(f"setblock {x} {y} {z} air destroy")
        probe.then(f"{name}: destroyed", INVENTORY, GROUND_ITEMS, settle=4)


def s_reach(probe):
    x, y, z = AT
    for name in ("stonecutter", "brewing_stand", "dispenser", "crafter"):
        for off in (8.0, 8.4, 8.45, 8.48, 8.49, 8.5, 8.51, 8.55, 8.6):
            probe.fresh(STATIONS[name][0])
            probe.open(log=None)
            # The eye is 0.62 above the block.
            probe.server.send(f"tp Bot {x}.5 {y} {z + 1 + off}")
            probe.then(f"{name}: eye {off} beside and 0.62 above the block", settle=3)
    for name in STATIONS:
        fill(probe, name)
        probe.server.send(f"tp Bot {x}.5 {y} 20")
        probe.then(f"{name}: player goes away", INVENTORY, GROUND_ITEMS, settle=3)


def s_leave(probe):
    probe.ask("forceload add 0 0")
    for name in STATIONS:
        fill(probe, name)
        probe.server.send("kill Bot")
        probe.then(f"{name}: dies", INVENTORY, GROUND_ITEMS, settle=10)
        probe.bot.send(0x0B, varint(0))
        probe.then(f"{name}: lives again", INVENTORY, GROUND_ITEMS, settle=10)
        probe.bot.send(0x2B)
        fill(probe, name)
        probe.server.send("kill Bot")
        probe.ask()
        probe.bot.close()
        probe.then(f"{name}: dies and the client closes the window", INVENTORY, GROUND_ITEMS, settle=10)
        probe.bot.send(0x0B, varint(0))
        probe.ask()
        probe.bot.send(0x2B)
        fill(probe, name)
        probe.ask()
        probe.bot.leave()
        del probe.players["Bot"]
        time.sleep(0.5)
        holds = {ask: probe.ask(ask) for ask in (GROUND_ITEMS, BLOCK)}
        probe.bot = probe.join("Bot")
        probe.scene.append({"do": f"{name}: leaves the game", "holds": holds})
        probe.then(f"{name}: is back", INVENTORY, settle=3)
        fill(probe, name)
        probe.server.send("gamemode spectator Bot")
        probe.then(f"{name}: becomes a spectator", INVENTORY, settle=3)
        probe.bot.click(STATIONS[name][1] + 29)
        probe.then(f"{name}: clicks as spectator", INVENTORY)


def s_next(probe):
    """Opens another window while one is open, and clicks that name something else."""
    for name in STATIONS:
        fill(probe, name)
        probe.quiet(f"setblock 1 {AT[1]} {AT[2]} chest[facing=north]")
        probe.bot.use_on((1, AT[1], AT[2]))
        probe.then(f"{name}: opens a chest beside it", INVENTORY, settle=3)
        fill(probe, name)
        probe.bot.use_on(AT)
        probe.then(f"{name}: opens it once more", INVENTORY, settle=3)
        fill(probe, name, cursor=False)
        bot = probe.bot
        bot.click(0, state=bot.window_state - 1)
        probe.then(f"{name}: a click with an old state")
        fill(probe, name, cursor=False)
        bot.click(0, window=bot.window + 1)
        bot.click(0, window=0)
        bot.button(99)
        probe.then(f"{name}: clicks in other windows and button 99")
        bot.close(window=bot.window + 1)
        probe.then(f"{name}: closes another window", INVENTORY)


def s_own(probe):
    """Clicks with an old state number in the player's own menu and in a chest."""
    bot = probe.bot
    for block, slot in ((None, 36), ("chest[facing=north]", 54)):
        probe.fresh(block)
        probe.give("stone 9")
        if block:
            probe.open(log=None)
        else:
            bot.window = 0
        for old in (1, 5):
            bot.click(slot, state=bot.window_state - old)
            probe.then(f"{block}: a click with the state {old} before the last", INVENTORY)


def s_two(probe):
    """Two players at one block."""
    other = probe.join("Other")
    for name in ("stonecutter", "brewing_stand", "dispenser", "crafter"):
        fill(probe, name, cursor=False)
        probe.quiet(f"tp Other 1.5 {GROUND} 0.5")
        other.use_on(AT)
        probe.then(f"{name}: a second player opens it", settle=3)
        probe.bot.click(0)
        probe.then(f"{name}: the first takes slot 0", settle=3)
        if name == "crafter":
            probe.bot.slot_state(5, False)
            probe.then(f"{name}: the first turns slot 5 off", settle=3)
        other.close()
        probe.then(f"{name}: the second closes", settle=3)
    other.leave()
    del probe.players["Other"]


def s_cutter(probe):
    fill(probe, "stonecutter", cursor=False)
    for button in (1, 1, 200, 127, 0):
        probe.bot.button(button)
        probe.then(f"stonecutter: button {button}")
    probe.quiet("recipe take Bot *")
    probe.bot.click(1)
    probe.then("stonecutter: takes the result", INVENTORY)
    probe.bot.click(1, mode=SHIFT)
    probe.then("stonecutter: shift click on the result", INVENTORY)
    # Room for one more slab, and each cut gives two.
    fill(probe, "stonecutter", cursor=False)
    probe.bot.button(1)
    for slot in range(36):
        kind, number = ("hotbar", slot) if slot < 9 else ("inventory", slot - 9)
        stack = "stone_brick_slab 63" if slot == 20 else "dirt 64"
        probe.server.send(f"item replace entity Bot {kind}.{number} with {stack}")
    probe.then("stonecutter: room for one slab")
    probe.bot.click(1, mode=SHIFT)
    probe.then("stonecutter: shift click with room for one slab", INVENTORY, GROUND_ITEMS)
    probe.fresh("stonecutter")
    probe.give("stone[custom_name='Mine'] 4", "diamond 3")
    probe.open(log=None)
    probe.bot.click(29, mode=SHIFT)
    probe.bot.button(0)
    probe.then("stonecutter: a stone with a name")
    probe.fresh("stonecutter")
    probe.give("diamond 3", "oak_log 3")
    probe.open(log=None)
    probe.bot.click(29)
    probe.ask()
    probe.bot.click(0)
    probe.ask()
    probe.bot.button(0)
    probe.then("stonecutter: a diamond in the input")


SWORD = (
    "diamond_sword[damage=100,custom_name='Mine',lore=['one'],repair_cost=7,enchantments={sharpness:3,vanishing_curse:1},"
    "custom_data={a:1},rarity=epic]"
)
SMITHING = [
    ("netherite_upgrade_smithing_template", SWORD, "netherite_ingot"),
    ("netherite_upgrade_smithing_template", "diamond_sword[unbreakable={},max_damage=77,damage=70]", "netherite_ingot"),
    ("netherite_upgrade_smithing_template", "diamond_sword[max_damage=3000,damage=2900]", "netherite_ingot"),
    ("netherite_upgrade_smithing_template", "diamond_sword[damage=1560]", "netherite_ingot"),
    ("netherite_upgrade_smithing_template", "diamond_sword[attribute_modifiers=[],item_model='stone',!weapon]", "netherite_ingot"),
    ("netherite_upgrade_smithing_template", "diamond_chestplate[trim={pattern:coast,material:gold},damage=9]", "netherite_ingot"),
    ("netherite_upgrade_smithing_template", "iron_sword", "netherite_ingot"),
    ("netherite_upgrade_smithing_template", "diamond_sword", "diamond"),
    ("coast_armor_trim_smithing_template", "iron_boots[trim={pattern:coast,material:gold}]", "gold_ingot"),
    ("coast_armor_trim_smithing_template", "iron_boots[trim={pattern:coast,material:iron}]", "gold_ingot"),
    ("coast_armor_trim_smithing_template", "iron_boots[trim={pattern:dune,material:gold}]", "gold_ingot"),
    ("coast_armor_trim_smithing_template", "iron_boots", "iron_ingot"),
    ("coast_armor_trim_smithing_template", "iron_boots[max_stack_size=16] 5", "iron_ingot"),
    ("bolt_armor_trim_smithing_template", "leather_helmet[dyed_color=255,enchantments={protection:4},damage=3]", "resin_brick"),
    ("coast_armor_trim_smithing_template", "iron_boots", "netherite_ingot"),
    ("coast_armor_trim_smithing_template", "elytra", "gold_ingot"),
    ("coast_armor_trim_smithing_template", "iron_boots", "stone[provides_trim_material=gold]"),
]


def s_smith(probe):
    bot = probe.bot
    for template, base, addition in SMITHING:
        probe.fresh("smithing_table")
        probe.give(f"{template} 2", base, f"{addition} 2")
        probe.open(log=None)
        for slot in range(3):
            bot.click(31 + slot)
            probe.ask()
            bot.click(slot)
            probe.ask()
        probe.then(f"smithing: {base} + {template} + {addition}")
        bot.click(3, mode=SHIFT)
        probe.then("smithing: shift click on the result", INVENTORY)
        bot.close()
        probe.then("smithing: close", INVENTORY)
    for mode, button in ((PICKUP, LEFT), (SWAP, 4), (THROW, 1), (CLONE, 2)):
        fill(probe, "smithing_table", cursor=False)
        probe.quiet("recipe take Bot *")
        bot.click(3, button, mode)
        probe.then(f"smithing: takes the result with mode {mode}", INVENTORY)


def s_grind(probe):
    """The experience of a grindstone. Frozen, so that no orb flies away."""
    bot, samples = probe.bot, {}
    kinds = []
    for name in ("sharpness", "protection", "efficiency", "unbreaking", "mending", "silk_touch", "fortune", "looting", "thorns",
                 "soul_speed", "swift_sneak", "wind_burst", "density", "breach", "infinity", "channeling", "respiration",
                 "vanishing_curse", "binding_curse", "feather_falling", "lunge", "depth_strider", "luck_of_the_sea"):
        for level in (1, 2, 3, 5):
            kinds.append((f"iron_sword[enchantments={{{name}:{level}}}]", None))
    kinds += [
        ("iron_sword[enchantments={sharpness:5,unbreaking:3}]", None),
        ("iron_sword[enchantments={sharpness:5,vanishing_curse:1}]", None),
        ("iron_sword[enchantments={sharpness:5}]", "iron_sword[enchantments={sharpness:5}]"),
        ("iron_sword[enchantments={sharpness:3}]", "iron_sword[enchantments={unbreaking:3,looting:2}]"),
        ("enchanted_book[stored_enchantments={sharpness:3}]", None),
        ("enchanted_book[stored_enchantments={sharpness:3,mending:1}]", None),
        ("iron_sword[damage=9]", "iron_sword[damage=9]"),
        ("iron_sword[enchantments={sharpness:10}]", None),
        ("iron_sword[enchantments={sharpness:255}]", None),
    ]
    probe.fresh("grindstone[face=floor,facing=north]")
    probe.open(log=None)
    probe.speed(200)
    probe.ask("tick freeze")
    for first, second in kinds:
        found = samples[f"{first} + {second}"] = []
        for _ in range(40):
            probe.server.send("kill @e[type=experience_orb]")
            probe.server.send("clear Bot")
            probe.server.send(f"item replace entity Bot hotbar.0 with {first}")
            if second:
                probe.server.send(f"item replace entity Bot hotbar.1 with {second}")
            probe.ask()
            bot.click(30, mode=SHIFT)
            if second:
                bot.click(31, mode=SHIFT)
            bot.click(2, mode=SHIFT)
            probe.ask()
            total = 0
            for line in probe.ask(ORBS):
                value, count = re.search(r"Value: (\d+)", line), re.search(r"Count: (\d+)", line)
                if value:
                    total += int(value[1]) * (int(count[1]) if count else 1)
            found.append(total)
    bot.log.clear()
    probe.ask("tick unfreeze")
    probe.speed(20)
    probe.scene.append({"do": "grindstone: experience", "samples": samples})
    fill(probe, "grindstone", cursor=False)
    bot.click(2)
    probe.then("grindstone: takes the result", INVENTORY, ORBS)


def s_maps(probe):
    bot = probe.bot

    def cartography(what, first, second):
        probe.fresh("cartography_table")
        probe.give(first, second)
        probe.open(log=None)
        bot.click(30, mode=SHIFT)
        probe.ask()
        bot.click(31, mode=SHIFT)
        probe.then(f"cartography: {what}")
        bot.click(2, mode=SHIFT)
        probe.then(f"cartography: {what}, taken", INVENTORY)
        found = re.search(r'"?minecraft:map_id"?: (\d+)', " ".join(probe.scene[-1]["holds"][INVENTORY]))
        return int(found[1]) if found else None

    probe.fresh()
    probe.give("map")
    bot.use()
    probe.then("a new map", INVENTORY, settle=6)
    first = int(re.search(r'map_id"?: (\d+)', " ".join(probe.scene[-1]["holds"][INVENTORY]))[1])
    number = first
    for step in range(5):
        number = cartography(f"map {number} + paper, zoom {step + 1}", f"filled_map[map_id={number}] 2", "paper 2") or number
    locked = cartography(f"map {first} + glass pane", f"filled_map[map_id={first}] 2", "glass_pane 2")
    cartography(f"locked map {locked} + glass pane", f"filled_map[map_id={locked}] 2", "glass_pane 2")
    cartography(f"locked map {locked} + paper", f"filled_map[map_id={locked}] 2", "paper 2")
    cartography(f"locked map {locked} + empty map", f"filled_map[map_id={locked}] 2", "map 2")
    cartography(f"map {first} with a name + empty map", f"filled_map[map_id={first},custom_name='Mine',map_color=255] 1", "map 1")
    cartography(f"map {first} with a name + paper", f"filled_map[map_id={first},custom_name='Mine'] 1", "paper 1")
    cartography("unknown map + paper", "filled_map[map_id=5000] 1", "paper 1")
    cartography("unknown map + empty map", "filled_map[map_id=5000] 1", "map 1")
    cartography("unknown map + glass pane", "filled_map[map_id=5000] 1", "glass_pane 1")
    probe.ask("save-all flush")
    time.sleep(3)
    folder = os.path.join(probe.server.root, "world", "data")
    files = {}
    for root, _, names in os.walk(folder):
        for name in names:
            if name.startswith(("map_", "idcounts")):
                with gzip.open(os.path.join(root, name)) as file:
                    data = oracle.read_nbt(file.read())
                colours = json.dumps(data, default=lambda b: f"{len(b)} bytes, {sum(1 for x in b if x)} set, sum {sum(b)}")
                files[os.path.relpath(os.path.join(root, name), folder)] = json.loads(colours)
    probe.scene.append({"do": "the map files", "files": files})


def s_loom(probe):
    bot = probe.bot
    fill(probe, "loom", cursor=False)
    bot.click(3)
    probe.then("loom: takes a result", INVENTORY)
    for button in (0, 50, 127):
        probe.fresh("loom")
        probe.give("white_banner 3", "red_dye 4")
        probe.open(log=None)
        bot.click(31, mode=SHIFT)
        probe.ask()
        bot.click(32, mode=SHIFT)
        probe.ask()
        bot.button(button)
        probe.then(f"loom: button {button}")
    layer = "{pattern:border,color:red}"
    for count in (5, 6):
        probe.fresh("loom")
        probe.give(f"white_banner[banner_patterns=[{','.join([layer] * count)}],custom_name='Mine'] 2", "blue_dye 4")
        probe.open(log=None)
        bot.click(31, mode=SHIFT)
        probe.ask()
        bot.click(32, mode=SHIFT)
        probe.ask()
        bot.button(3)
        probe.then(f"loom: a banner with {count} layers")
        bot.click(3, mode=SHIFT)
        probe.then("loom: shift click on the result", INVENTORY)


WATER = "potion[potion_contents=water]"


def s_brew(probe):
    """One brewing, tick by tick: the game is frozen and goes on by single ticks."""
    bot = probe.bot
    x, y, z = AT
    probe.speed(200)

    def start(*stacks):
        probe.fresh("brewing_stand")
        probe.ask("tick freeze")
        for slot, stack in enumerate(stacks):
            if stack:
                probe.server.send(f"item replace block {x} {y} {z} container.{slot} with {stack}")
        probe.open(log="brewing: open")

    start(WATER, WATER, None, "nether_wart 2", "blaze_powder 2")
    for tick in range(5):
        probe.ticks(1)
        probe.then(f"brewing: tick {tick + 1}", BLOCK, f"execute if block {x} {y} {z} brewing_stand[has_bottle_0=true]")
    for count in (100, 290, 3, 1, 1, 1, 1, 1, 3):
        probe.ticks(count)
        probe.then(f"brewing: {count} ticks more", BLOCK)
    start(None, None, None, None, "blaze_powder 3")
    probe.ticks(2)
    probe.then("brewing: only fuel", BLOCK)
    start(WATER, None, None, "nether_wart 2", None)
    probe.ticks(3)
    probe.then("brewing: no fuel", BLOCK)
    for what, command in (
        ("the only bottle goes", "container.0 with air"),
        ("a second bottle comes", f"container.1 with {WATER}"),
        ("another bottle in its place", "container.0 with potion[potion_contents=awkward]"),
        ("the ingredient goes", "container.3 with air"),
        ("another ingredient that brews", "container.3 with redstone 3"),
        ("the same ingredient, more", "container.3 with nether_wart 9"),
        ("the same ingredient with a name", "container.3 with nether_wart[custom_name='Mine'] 2"),
        ("the fuel goes", "container.4 with air"),
    ):
        start(WATER, None, None, "nether_wart 2", "blaze_powder 2")
        probe.ticks(30)
        probe.then("brewing: 30 ticks", BLOCK)
        probe.server.send(f"item replace block {x} {y} {z} {command}")
        probe.ticks(1)
        probe.then(f"brewing: {what}", BLOCK)
        probe.ticks(5)
        probe.then("brewing: 5 ticks more", BLOCK)
        probe.ticks(366)
        probe.then("brewing: 366 ticks more", BLOCK)
        probe.ticks(40)
        probe.then("brewing: 40 ticks more", BLOCK)
    # The last of twenty.
    for fuel, powder in ((1, None), (1, "blaze_powder 2"), (0, "blaze_powder 2")):
        probe.fresh(f"brewing_stand{{Fuel:{fuel}b}}")
        probe.ask("tick freeze")
        for slot, stack in ((0, WATER), (3, "nether_wart 2"), (4, powder)):
            if stack:
                probe.server.send(f"item replace block {x} {y} {z} container.{slot} with {stack}")
        probe.open(log=f"brewing: fuel {fuel}, powder {powder}")
        probe.ticks(2)
        probe.then("brewing: 2 ticks", BLOCK)
    for count in (1, 3):
        start("splash_potion[potion_contents=healing]", None, None, f"dragon_breath {count}", "blaze_powder")
        probe.ticks(402)
        probe.then(f"brewing: {count} dragon breath", BLOCK, GROUND_ITEMS)
    extra = "custom_name='Mine',lore=['one'],custom_data={a:1}"
    start(
        f"potion[potion_contents={{potion:water,custom_color:255}},{extra}]",
        "potion[potion_contents={potion:water,custom_effects:[{id:speed,duration:200}]}]",
        "potion", "nether_wart 2", "blaze_powder",
    )
    probe.ticks(402)
    probe.then("brewing: what a bottle keeps", BLOCK)
    for ingredient, bottle in (("gunpowder", "potion"), ("dragon_breath", "splash_potion")):
        start(
            f"{bottle}[potion_contents={{potion:water,custom_color:255}},{extra}]",
            f"{bottle}[potion_contents={{custom_effects:[{{id:speed,duration:200}}]}}]",
            f"{bottle}", ingredient, "blaze_powder",
        )
        probe.ticks(402)
        probe.then(f"brewing: what a bottle keeps with {ingredient}", BLOCK)
    start(WATER, None, None, "redstone", "blaze_powder")
    probe.ticks(401)
    for slot, stack in ((0, "potion[potion_contents=awkward]"), (3, "sugar 2")):
        probe.server.send(f"item replace block {x} {y} {z} container.{slot} with {stack}")
    probe.then("brewing: done, and filled again")
    probe.ticks(2)
    probe.then("brewing: the next one", BLOCK)
    start(WATER, "glass_bottle", "splash_potion[potion_contents=water]", "nether_wart 2", "blaze_powder")
    probe.ticks(402)
    probe.then("brewing: a glass bottle among them", BLOCK)
    start(WATER, None, None, "nether_wart 2", "blaze_powder")
    probe.ticks(30)
    bot.click(0)
    probe.then("brewing: the player takes the bottle", BLOCK, settle=1)
    probe.ticks(2)
    probe.then("brewing: 2 ticks later", BLOCK)
    bot.click(0)
    probe.ticks(2)
    probe.then("brewing: the bottle is back", BLOCK)
    bot.close()
    probe.ticks(50)
    probe.then("brewing: 50 ticks with the window shut", BLOCK)
    probe.ask("tick unfreeze")
    probe.speed(20)


def s_mixes(probe):
    """Every potion with every ingredient, in as many stands."""
    bot = probe.bot
    with open(os.path.join(HERE, "../../crates/mako-world-v774/data/machine_rules.json"), encoding="utf-8") as file:
        ingredients = sorted(json.load(file)["brewing"][3]["only"])
    with open(os.path.join(probe.server.root, "..", "generated", "reports", "registries.json"), encoding="utf-8") as file:
        potions = json.load(file)["minecraft:potion"]["entries"]
    potions = sorted(potions, key=lambda name: potions[name]["protocol_id"])
    probe.fresh()
    bot.close()
    probe.ask("forceload add 0 32 127 63", f"fill 0 {GROUND - 1} 32 127 {GROUND - 1} 63 stone")
    tests = [(p, i) for i in ingredients for p in potions]
    places = []
    for number, (potion, ingredient) in enumerate(tests):
        x, z = number % 128, 32 + number // 128
        places.append((x, z))
        items = [
            f'{{Slot:{slot}b,id:"minecraft:{kind}",count:1,components:{{"minecraft:potion_contents":{{potion:"{potion}"}}}}}}'
            for slot, kind in enumerate(("potion", "splash_potion", "lingering_potion"))
        ]
        items.append(f'{{Slot:3b,id:"{ingredient}",count:1}}')
        probe.server.send(f"setblock {x} {GROUND} {z} brewing_stand{{Fuel:20b,Items:[{','.join(items)}]}}")
        if number % 50 == 49:
            probe.ask()
    probe.ask()
    probe.ask("tick sprint 420")
    time.sleep(10)
    mixes, leaves = {}, {}
    for (potion, ingredient), (x, z) in zip(tests, places):
        line = " ".join(probe.ask(f"data get block {x} {GROUND} {z} Items"))
        found = {}
        for entry in re.findall(r"\{[^{}]*(?:\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\}[^{}]*)*\}", line):
            slot = re.search(r"Slot: (\d)b", entry)
            kind = re.search(r'id: "minecraft:(\w+)"', entry)
            inside = re.search(r'potion: "([\w:]+)"', entry)
            if slot and kind:
                found[int(slot[1])] = [kind[1], inside and inside[1]]
        before = {0: ["potion", potion], 1: ["splash_potion", potion], 2: ["lingering_potion", potion]}
        changed = {slot: found.get(slot) for slot in before if found.get(slot) != before[slot]}
        if changed:
            mixes.setdefault(ingredient, {})[potion] = changed
            leaves[ingredient] = found.get(3)
        elif found.get(3) != [ingredient.removeprefix("minecraft:"), None]:
            probe.scene.append({"do": f"unclear: {potion} with {ingredient}", "line": line[:400]})
    probe.ask("forceload remove all", f"fill 0 {GROUND} 32 127 {GROUND} 63 air", "kill @e[type=item]")
    probe.scene.append({"do": "brewing: every mix", "potions": potions, "ingredients": ingredients, "mixes": mixes, "leaves": leaves})


def s_crafter(probe):
    bot = probe.bot
    x, y, z = AT
    probe.fresh(STATIONS["crafter"][0])
    probe.give("oak_planks 9", "milk_bucket", "stone 3")
    probe.open(log="crafter: open")
    for slot, on in ((0, 0), (0, 0), (0, 1), (8, 0), (9, 0), (45, 0)):
        bot.slot_state(slot, on)
        probe.then(f"crafter: slot {slot} to {on}", BLOCK)
    bot.click(36, mode=SHIFT)
    probe.then("crafter: planks with a shift click", BLOCK)
    bot.slot_state(0, 0)
    probe.then("crafter: turns off a slot with planks in it", BLOCK)
    bot.click(38)
    probe.ask()
    bot.click(8)
    probe.then("crafter: a click with a stone on a slot that is off", BLOCK)
    for state in ("triggered=true", "triggered=false"):
        probe.server.send(f"setblock {x} {y} {z} crafter[orientation=north_up,{state}]")
        probe.then(f"crafter: {state}", BLOCK)
    probe.server.send(f"setblock {x + 1} {y} {z} redstone_block")
    probe.then("crafter: power beside it", BLOCK, settle=6)
    probe.server.send(f"setblock {x + 1} {y} {z} air")
    probe.then("crafter: no power", BLOCK, settle=6)
    probe.server.send(f"setblock {x} {y} {z} air destroy")
    probe.then("crafter: destroyed", GROUND_ITEMS)
    for off in ("milk_bucket", "honey_bottle"):
        probe.fresh(STATIONS["crafter"][0])
        probe.give(f"{off}", "sugar")
        probe.open(log=None)
        bot.click(36, mode=SHIFT)
        probe.then(f"crafter: {off}")
    bot.close()
    probe.then("crafter: close", INVENTORY, BLOCK)


def s_broken(probe):
    """The player breaks the block itself, and what lies in a container falls out."""
    for name in ("brewing_stand", "dispenser", "dropper", "crafter"):
        fill(probe, name, cursor=False)
        probe.bot.close()
        probe.quiet("gamemode creative Bot")
        probe.bot.dig(AT)
        probe.then(f"{name}: broken in creative", GROUND_ITEMS, settle=3)


SCENES = {name[2:]: run for name, run in globals().items() if name.startswith("s_")}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("scenes", nargs="*")
    args = parser.parse_args()
    work = os.path.abspath(args.work)
    os.makedirs(args.out, exist_ok=True)
    server_jar, client_jar = oracle.fetch_jars(VERSION, work)
    try:
        oracle.run_reports(server_jar, os.path.join(work, "generated"))
    except SystemExit as error:
        print(error)
    with zipfile.ZipFile(client_jar) as jar:
        listed = [name for name in jar.namelist() if name.startswith("data/minecraft/recipe/")]
        cuts = [os.path.basename(name)[:-5] for name in listed if b"stonecutting" in jar.read(name)]
    with open(os.path.join(args.out, "cut-names.json"), "w") as file:
        json.dump(cuts, file)
    root = os.path.join(work, "server")
    shutil.rmtree(root, ignore_errors=True)
    os.makedirs(root)
    with open(os.path.join(root, "eula.txt"), "w") as file:
        file.write("eula=true\n")
    props = {
        "level-type": "minecraft\\:flat", "generate-structures": "false", "online-mode": "false", "spawn-protection": "0",
        "view-distance": "3", "simulation-distance": "3", "server-port": PORT, "network-compression-threshold": "-1",
        "gamemode": "survival", "difficulty": "peaceful", "allow-flight": "true", "max-tick-time": "-1", "level-seed": "1",
        "enforce-secure-profile": "false", "pause-when-empty-seconds": "-1",
    }
    with open(os.path.join(root, "server.properties"), "w") as file:
        file.writelines(f"{key}={value}\n" for key, value in props.items())
    server = oracle.Server(server_jar, root)
    server.root = root
    failed = []
    try:
        server.wait_for("Done (", 600)
        for rule in ("advance_time false", "spawn_mobs false", "random_tick_speed 0", "advance_weather false"):
            server.send(f"gamerule {rule}")
        probe = Probe(server, args.out, cuts)
        joined = [e for e in probe.bot.log if "recipes" in e]
        with open(os.path.join(args.out, "recipes.json"), "w") as file:
            json.dump(joined, file)
        for name in args.scenes or SCENES:
            probe.scene, began = [], time.time()
            try:
                SCENES[name](probe)
            except Exception:
                failed.append(name)
                probe.scene.append({"failed": traceback.format_exc()})
                print(name, traceback.format_exc(), flush=True)
                probe.server.send("tick unfreeze")
                probe.speed(20)
                for player in list(probe.players.values()):
                    player.leave()
                probe.players.clear()
                time.sleep(1)
                probe.bot = probe.join("Bot")
            print(f"{name}: {len(probe.scene)} entries, {time.time() - began:.0f} s", flush=True)
            with open(os.path.join(args.out, f"{name}.jsonl"), "w") as file:
                file.writelines(json.dumps(entry) + "\n" for entry in probe.scene)
    finally:
        server.stop()
        shutil.copy(os.path.join(root, "server.log"), args.out)
    if failed:
        raise SystemExit(f"failed: {failed}")


if __name__ == "__main__":
    main()
