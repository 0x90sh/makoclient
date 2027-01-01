"""What the real 1.21.11 server does with its game rules: names, types, defaults and limits, every answer, what a
change sends to each client, how the rules are saved, and what each rule switches off.

A dedicated server runs beside this script. Commands go in through its console; "players" are plain connections that
answer what a client has to answer, stand where they are put and write down every packet they get. Packet numbers and
fields are those of crates/mako-protocol/src/v774 (from the Minecraft Wiki's protocol pages).

Usage: rules.py <work folder> <result.json> [part ...]      (needs Java 21 and the folder of oracle.py beside it)"""
import gzip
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
import uuid
import zipfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "worldgen-oracle"))
import oracle

work, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
only = sys.argv[3:]
server_jar, client_jar = oracle.fetch_jars("1.21.11", work)
PORT = 25599
result = {}

# Sent all the time whatever happens: keep alive, chunks, light, movement of entities and their heads, attributes.
NOISE = {0x2B, 0x0B, 0x0C, 0x2C, 0x25, 0x2F, 0x5C, 0x23, 0x33, 0x34, 0x36, 0x51, 0x63, 0x6F}


def varint(value):
    value &= 0xFFFFFFFF
    done = b""
    while value > 0x7F:
        done += bytes([value & 0x7F | 0x80])
        value >>= 7
    return done + bytes([value])


def read_varint(data, i):
    value = 0
    for shift in range(0, 35, 7):
        byte = data[i]
        i += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            break
    return value, i


def string(text):
    data = text.encode()
    return varint(len(data)) + data


def nbt(data, i, kind):
    """The value of a tag of `kind` at `i`, and where it ends. Numbers keep their type as [letter, value]."""
    plain = {1: (">b", "b"), 2: (">h", "s"), 3: (">i", "i"), 4: (">q", "l"), 5: (">f", "f"), 6: (">d", "d")}
    if kind in plain:
        form, letter = plain[kind]
        size = struct.calcsize(form)
        return [letter, struct.unpack(form, data[i : i + size])[0]], i + size
    if kind == 8:
        size = struct.unpack(">H", data[i : i + 2])[0]
        return data[i + 2 : i + 2 + size].decode("utf-8", "replace"), i + 2 + size
    if kind == 9:
        inner, count, i, found = data[i], struct.unpack(">i", data[i + 1 : i + 5])[0], i + 5, []
        for _ in range(count):
            value, i = nbt(data, i, inner)
            found.append(value)
        return found, i
    if kind in (7, 11, 12):
        count, size = struct.unpack(">i", data[i : i + 4])[0], {7: 1, 11: 4, 12: 8}[kind]
        return "bytes " + data[i + 4 : i + 4 + count * size].hex(), i + 4 + count * size
    found = {}
    while data[i]:
        inner = data[i]
        name, i = nbt(data, i + 1, 8)
        found[name], i = nbt(data, i, inner)
    return found, i + 1


def block_at(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | y & 0xFFF)


class Console:
    """A running server. `ask` gives the lines a command makes."""

    def __init__(self, name, **more):
        self.root = os.path.join(work, name)
        self.count = 0
        if more.pop("fresh", True):
            shutil.rmtree(self.root, ignore_errors=True)
            os.makedirs(self.root)
            with open(os.path.join(self.root, "eula.txt"), "w") as f:
                f.write("eula=true\n")
            props = {
                "level-name": "world", "online-mode": "false", "view-distance": "4", "simulation-distance": "4",
                "server-port": PORT, "level-seed": "mako", "level-type": "minecraft:flat", "allow-flight": "true",
                "spawn-protection": "0", "network-compression-threshold": "-1", "generate-structures": "false",
                "enforce-secure-profile": "false", "difficulty": "normal", **more,
            }
            with open(os.path.join(self.root, "server.properties"), "w") as f:
                f.write("".join(f"{key}={value}\n" for key, value in props.items()))
        self.server = oracle.Server(server_jar, self.root)
        self.read("Done (", 300)

    def read(self, until, limit):
        end, found = time.time() + limit, []
        while time.time() < end:
            try:
                line = self.server.lines.get(timeout=0.5).rstrip()
            except oracle.queue.Empty:
                if self.server.proc.poll() is not None:
                    raise RuntimeError("the server is gone")
                continue
            said = line.split("]: ", 1)[-1]
            if until in line:
                return found
            found.append(said)
        raise RuntimeError(f"waited for {until!r}: {found[-5:]}")

    def ask(self, command, limit=20):
        self.count += 1
        mark = f"mark {self.count} end"
        self.server.send(command)
        self.server.send(f"say {mark}")
        return self.read(mark, limit)

    def run(self, *commands):
        for command in commands:
            self.ask(command)

    def value(self, command):
        """What a `data get` says after "data: "."""
        said = self.ask(command)
        found = [line.split("data: ", 1)[1] for line in said if "data: " in line]
        return found[0] if found else said

    def count_of(self, selector):
        for line in self.ask(f"execute if entity {selector}"):
            found = re.search(r"count: (\d+)", line, re.IGNORECASE)
            if found or "passed" in line:
                return int(found.group(1)) if found else 1
        return 0

    def is_block(self, place, block):
        return any("passed" in line for line in self.ask(f"execute if block {place} {block}"))

    def sprint(self, ticks):
        self.server.send(f"tick sprint {ticks}")
        self.read("Sprint completed", 300)

    def clean(self):
        self.ask("kill @e[type=!player]")
        time.sleep(1.2)
        self.ask("kill @e[type=!player]")

    def level(self):
        self.ask("save-all flush", 60)
        with open(os.path.join(self.root, "world", "level.dat"), "rb") as f:
            data = gzip.decompress(f.read())
        size = struct.unpack(">H", data[1:3])[0]
        return nbt(data, 3 + size, 10)[0]["Data"]

    def stop(self):
        self.server.stop()


class Player:
    def __init__(self, name):
        self.name = name
        self.sock = socket.create_connection(("127.0.0.1", PORT), timeout=10)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.lock = threading.Lock()
        self.buffer = b""
        self.state = "login"
        self.got = []
        self.place = None
        self.entity = None
        self.health = None
        self.sequence = 0
        self.ground = True
        self.still = False
        self.gone = None
        self.send(0x00, varint(774) + string("127.0.0.1") + struct.pack(">H", PORT) + varint(2))
        self.send(0x00, string(name) + uuid.uuid3(uuid.NAMESPACE_DNS, name).bytes)
        threading.Thread(target=self.listen, daemon=True).start()
        threading.Thread(target=self.stand, daemon=True).start()
        end = time.time() + 30
        while self.place is None:
            if time.time() > end or self.gone:
                raise RuntimeError(f"{name} did not get in: {self.gone}")
            time.sleep(0.05)
        self.send(0x2B)
        time.sleep(1)

    def send(self, packet, body=b""):
        data = varint(packet) + body
        try:
            with self.lock:
                self.sock.sendall(varint(len(data)) + data)
        except OSError as error:
            self.gone = repr(error)

    def listen(self):
        try:
            while True:
                data = self.sock.recv(65536)
                if not data:
                    raise OSError("closed")
                self.buffer += data
                while True:
                    try:
                        size, i = read_varint(self.buffer, 0)
                    except IndexError:
                        break
                    if len(self.buffer) < i + size:
                        break
                    body, self.buffer = self.buffer[i : i + size], self.buffer[i + size :]
                    packet, i = read_varint(body, 0)
                    self.take(packet, body[i:])
        except Exception as error:
            self.gone = self.gone or repr(error)

    def take(self, packet, body):
        if self.state == "login":
            if packet == 0x02:
                self.send(0x03)
                self.state = "configuration"
                self.send(0x00, string("en_us") + bytes([4, 0, 1, 0x7F, 1, 0, 1, 0]))
            elif packet == 0x00:
                self.gone = body.decode("utf-8", "replace")
            return
        if self.state == "configuration":
            if packet == 0x03:
                self.send(0x03)
                self.state = "play"
            elif packet in (0x04, 0x05):
                self.send(packet, body)
            elif packet == 0x0E:
                self.send(0x07, varint(0))
            return
        self.got.append((time.time(), packet, body))
        if packet == 0x2B:
            self.send(0x1B, body)
        elif packet == 0x3B:
            self.send(0x2C, body)
        elif packet == 0x0B:
            self.send(0x0A, struct.pack(">f", 20.0))
        elif packet == 0x30:
            self.entity = struct.unpack(">i", body[:4])[0]
        elif packet == 0x66:
            self.health = struct.unpack(">f", body[:4])[0]
        elif packet == 0x20:
            self.gone = body.hex()
        elif packet == 0x46:
            number, i = read_varint(body, 0)
            x, y, z = struct.unpack(">3d", body[i : i + 24])
            flags = struct.unpack(">i", body[i + 56 : i + 60])[0]
            old = self.place or (0, 0, 0)
            self.place = tuple(new + (was if flags >> bit & 1 else 0) for bit, (new, was) in enumerate(zip((x, y, z), old)))
            self.send(0x00, varint(number))

    def stand(self):
        """A client's packets of a tick in which nobody presses a key."""
        while not self.gone:
            if self.state == "play" and self.place and not self.still:
                self.move()
                self.send(0x0C)
            time.sleep(0.05)

    def move(self):
        x, y, z = self.place
        self.send(0x1E, struct.pack(">3dffB", x, y, z, 0.0, 0.0, 1 if self.ground else 0))

    def fall(self, height):
        """Falls that far, one block a tick, and lands."""
        self.still = True
        time.sleep(0.1)
        x, y, z = self.place
        self.ground = False
        for step in range(1, height + 1):
            self.place = (x, y - step, z)
            self.ground = step == height
            self.move()
            self.send(0x0C)
            time.sleep(0.05)
        self.still = False

    def command(self, typed):
        self.send(0x06, string(typed))

    def dig(self, status, place, face=1):
        self.sequence += 1
        self.send(0x28, varint(status) + block_at(*place) + bytes([face]) + varint(self.sequence))

    def use_on(self, place, face=1):
        self.sequence += 1
        self.send(0x3F, varint(0) + block_at(*place) + varint(face) + struct.pack(">3f", 0.5, 0.5, 0.5) + b"\x00\x00" + varint(self.sequence))

    def attack(self, entity):
        self.send(0x19, varint(entity) + varint(1) + b"\x00")
        self.send(0x3C, varint(0))

    def respawn(self):
        self.place = None
        self.send(0x0B, varint(0))
        end = time.time() + 10
        while self.place is None and time.time() < end:
            time.sleep(0.02)
        self.send(0x2B)
        time.sleep(0.3)
        return self.place

    def since(self, mark, keep=None, noise=NOISE):
        """The packets since `mark` (a length of `got`): number, bytes."""
        found = []
        for _, packet, body in self.got[mark:]:
            if packet in noise if keep is None else packet not in keep:
                continue
            entry = {"id": f"{packet:#04x}", "body": body[:900].hex()}
            if packet == 0x77:
                entry["chat"] = nbt(body, 1, body[0])[0]
                entry["bar"] = bool(body[-1])
            found.append(entry)
        return found

    def leave(self):
        self.gone = self.gone or "left"
        self.sock.close()


def part(function):
    PARTS.append(function)
    return function


PARTS = []


# ---------------------------------------------------------------- the command


def tree():
    dest = os.path.join(work, "reports")
    oracle.run_reports(server_jar, dest)
    with open(os.path.join(dest, "reports", "commands.json")) as f:
        return json.load(f)["children"]["gamerule"]


def other(rule):
    return {"true": "false", "false": "true"}.get(rule["default"]) or str(int(rule["default"]) + 1)


@part
def names(s):
    """Every rule of the command report, in the order of the report, with what a query says in a new world."""
    node = tree()
    result["tree"] = {"required": {k: v for k, v in node.items() if k != "children"}, "example": None}
    rules = {}
    for name, entry in node["children"].items():
        rules[name] = {"entry": entry, "query": s.ask(f"gamerule {name}")}
        found = re.search(r"to: (\S+)$|is currently set to: (\S+)$", rules[name]["query"][0])
        rules[name]["default"] = found and (found.group(1) or found.group(2))
    result["rules"] = rules
    result["level_new"] = {k: v for k, v in s.level().items() if "rule" in k.lower()}


@part
def limits(s):
    found = {}
    for name, rule in result["rules"].items():
        if name.startswith("minecraft:") or rule["default"] is None:
            continue
        if rule["default"] in ("true", "false"):
            continue
        tried = {}
        for value in ("-2147483649", "-2147483648", "-2", "-1", "0", "1", "2", "7", "8", "9", "31", "32", "33", "100", "101",
                      "999", "1000", "1001", "32768", "65536", "100000", "2147483647", "2147483648", "1.5", "x"):
            tried[value] = s.ask(f"gamerule {name} {value}")
        found[name] = tried
        s.ask(f"gamerule {name} {rule['default']}")
    result["limits"] = found
    result["console_errors"] = {
        command: s.ask(command)
        for command in ("gamerule", "minecraft:gamerule keep_inventory", "gamerule nothing", "gamerule minecraft:nothing",
                        "gamerule other:keep_inventory", "gamerule keepInventory", "gamerule KEEP_INVENTORY",
                        "gamerule keep_inventory TRUE", "gamerule keep_inventory 1", "gamerule keep_inventory yes",
                        "gamerule keep_inventory \"true\"", "gamerule keep_inventory true extra", "gamerule keep_inventory ",
                        "gamerule random_tick_speed ", "gamerule doDaylightCycle true")
    }


@part
def wire(s):
    """Who gets what when somebody changes a rule: the one who typed, another operator, a guest without rights."""
    typer, operator, guest = Player("Typer"), Player("Operator"), Player("Guest")
    s.run("op Typer", "op Operator", "gamerule spawn_mobs false", "time set 6000", "kill @e[type=!player]")
    time.sleep(1)
    found = {}
    everyone = {"typer": typer, "operator": operator, "guest": guest}

    def typed(command, wait=0.2):
        marks = {who: len(player.got) for who, player in everyone.items()}
        typer.command(command)
        time.sleep(wait)
        return {who: player.since(marks[who], noise=NOISE - ({0x6F} if "time" in command else set())) for who, player in everyone.items()}

    for name, rule in result["rules"].items():
        if name.startswith("minecraft:") or rule["default"] is None:
            continue
        new = other(rule)
        if int(new if new.lstrip("-").isdigit() else 0) > int(rule["entry"].get("children", {}).get("value", {}).get("properties", {}).get("max", 2**31 - 1)):
            new = str(int(rule["default"]) - 1)
        found[name] = {
            "query": typed(f"gamerule {name}"),
            "set " + new: typed(f"gamerule {name} {new}"),
            "again " + new: typed(f"gamerule {name} {new}"),
            "query new": typed(f"gamerule minecraft:{name}"),
            "back": typed(f"gamerule minecraft:{name} {rule['default']}"),
        }
    s.run("gamerule send_command_feedback true", "gamerule log_admin_commands true", "gamerule spawn_mobs false")
    result["wire"] = found
    result["wire_errors"] = {
        command: typed(command)["typer"]
        for command in ("gamerule", "gamerule nothing", "gamerule minecraft:nothing", "gamerule keep_inventory TRUE", "gamerule keep_inventory 1",
                        "gamerule keep_inventory yes", "gamerule keep_inventory true extra", "gamerule random_tick_speed -1",
                        "gamerule random_tick_speed 1.5", "gamerule random_tick_speed 2147483648", "gamerule players_sleeping_percentage -1",
                        "gamerule max_snow_accumulation_height 9", "gamerule max_snow_accumulation_height -1", "gamerule keep_inventory ")
    }
    marks = len(guest.got)
    guest.command("gamerule keep_inventory")
    time.sleep(0.3)
    result["wire_guest"] = guest.since(marks)
    asked = {}
    for number, line in enumerate(("/gamerule ", "/gamerule k", "/gamerule minecraft:", "/gamerule inventory", "/gamerule keep_inventory ",
                                   "/gamerule keep_inventory t", "/gamerule random_tick_speed ")):
        mark = len(typer.got)
        typer.send(0x0E, varint(number + 5) + string(line))
        time.sleep(0.2)
        asked[line] = typer.since(mark, keep={0x0F})
    result["suggestions"] = asked
    feedback = {}
    for rule in ("send_command_feedback", "log_admin_commands"):
        typed(f"gamerule {rule} false")
        feedback[rule + " false"] = {command: typed(command) for command in ("time query gametime", "gamerule keep_inventory", "weather clear", "gamerule nothing")}
        typed(f"gamerule {rule} true")
    result["feedback"] = feedback
    for player in everyone.values():
        player.leave()
    time.sleep(1)


@part
def telling(s):
    """Which commands the other operators hear of."""
    typer, operator = Player("Typer"), Player("Operator")
    s.run("op Typer", "op Operator", "gamerule spawn_mobs false", "gamerule send_command_feedback true", "gamerule log_admin_commands true")
    x = spot(s)
    s.run(f"tp Typer {x}.5 -60 0.5", "difficulty normal")
    found = {}
    for command in (
        "give @s stone", "clear @s stone", "gamemode creative", "gamemode survival", "gamemode survival Operator", "gamemode creative Operator",
        "defaultgamemode survival", "difficulty", "difficulty easy", "difficulty easy", "time set 1000", "time add 5", "time query day", "weather rain",
        "xp add @s 5", "xp set @s 1 levels", "xp query @s levels", "tp @s ~ ~ ~", "tp Operator Typer", "summon pig", "kill @e[type=pig]",
        f"setblock {x + 2} -60 2 stone", f"setblock {x + 2} -60 2 stone", f"fill {x + 2} -60 2 {x + 3} -60 2 dirt", "seed", "list", "say hello",
        "gamerule pvp", "gamerule pvp true",
    ):
        marks = len(typer.got), len(operator.got)
        typer.command(command)
        time.sleep(0.25)
        found[f"{len(found)} {command}"] = {
            "typer": [e["chat"] for e in typer.since(marks[0], keep={0x77})], "operator": [e["chat"] for e in operator.since(marks[1], keep={0x77})]}
    # Alone in the world: what stands above the hotbar when somebody goes to bed.
    operator.leave()
    time.sleep(1)
    s.run("difficulty peaceful", "gamemode survival Typer", f"setblock {x} -60 1 white_bed[part=head,facing=south]",
          f"setblock {x} -60 0 white_bed[part=foot,facing=south]", "time set 14000", f"tp Typer {x}.5 -60 -1.5")
    time.sleep(0.6)
    mark = len(typer.got)
    typer.use_on((x, -60, 0))
    time.sleep(7)
    found["alone in bed"] = [[e["chat"], e["bar"]] for e in typer.since(mark, keep={0x77})]
    s.run("difficulty normal", "weather clear")
    result["telling"] = found
    typer.leave()
    time.sleep(0.5)


@part
def joining(s):
    found = {}
    for name, commands in {
        "default": [],
        "reduced_debug_info": ["gamerule reduced_debug_info true"],
        "immediate_respawn": ["gamerule immediate_respawn true"],
        "limited_crafting": ["gamerule limited_crafting true"],
        "advance_time": ["gamerule advance_time false"],
        "advance_weather": ["gamerule advance_weather false"],
        "locator_bar": ["gamerule locator_bar false"],
    }.items():
        s.run(*commands)
        player = Player("Joiner")
        found[name] = player.since(0, keep={0x30, 0x22, 0x26, 0x6F, 0x88})
        player.leave()
        time.sleep(0.5)
        for command in commands:
            s.ask(f"gamerule {command.split()[1]} {result['rules'][command.split()[1]]['default']}")
    result["joining"] = found


@part
def saving(s):
    changed = {"keep_inventory": "true", "advance_time": "false", "random_tick_speed": "7", "respawn_radius": "0"}
    for name, value in changed.items():
        s.ask(f"gamerule {name} {value}")
    result["level_changed"] = {k: v for k, v in s.level().items() if "rule" in k.lower()}


# ---------------------------------------------------------------- what the rules do

X = [1000]


def spot(s):
    """A fresh place with ground, away from the others."""
    X[0] += 64
    x = X[0]
    s.run("forceload remove all", f"forceload add {x - 16} -16 {x + 16} 16")
    time.sleep(0.5)
    s.ask(f"fill {x - 8} -60 -8 {x + 8} -50 8 air")
    return x


def reset(s, player):
    s.run(f"gamemode survival {player.name}", f"effect clear {player.name}", f"clear {player.name}", f"experience set {player.name} 0 levels",
          f"experience set {player.name} 0 points", f"effect give {player.name} instant_health 1 5", f"effect give {player.name} saturation 1 20")
    time.sleep(0.3)
    s.ask(f"effect clear {player.name}")


@part
def dying(s):
    player = Player("Dora")
    watcher = Player("Watcher")
    s.run("gamerule spawn_mobs false", "gamerule keep_inventory false", "op Watcher", "difficulty normal", "time set 6000")
    found = {}
    for name, commands in {
        "default": [],
        "keep_inventory": ["keep_inventory true"],
        "show_death_messages": ["show_death_messages false"],
        "immediate_respawn": ["immediate_respawn true"],
        "mob_drops": ["mob_drops false"],
        "entity_drops": ["entity_drops false"],
    }.items():
        x = spot(s)
        s.clean()
        reset(s, player)
        s.run(f"tp Dora {x}.5 -60 0.5", "give Dora stone 64", "give Dora diamond 3",
              "item replace entity Dora armor.head with iron_helmet",
              "item replace entity Dora weapon.offhand with shield", "experience set Dora 12 levels", "experience set Dora 5 points")
        s.run(*(f"gamerule {command}" for command in commands))
        time.sleep(0.5)
        marks = len(player.got), len(watcher.got)
        s.ask("kill Dora")
        time.sleep(0.3)
        entry = {
            "items": s.count_of("@e[type=item]"),
            "orbs": s.ask("execute as @e[type=experience_orb] run data get entity @s Value"),
            "dead_inventory": s.value("data get entity Dora Inventory"),
            "packets": [p for p in player.since(marks[0]) if p["id"] not in ("0x81",)],
            "watcher": watcher.since(marks[1], keep={0x77}),
        }
        mark = len(player.got)
        player.respawn()
        time.sleep(0.5)
        entry["after"] = {what: s.value(f"data get entity Dora {what}") for what in ("Inventory", "equipment", "XpLevel", "XpP", "XpTotal", "foodLevel", "Health")}
        entry["respawn_packets"] = player.since(mark, keep={0x50, 0x65, 0x66, 0x12, 0x67, 0x26})
        found[name] = entry
        for command in commands:
            rule = command.split()[0]
            s.ask(f"gamerule {rule} {result['rules'][rule]['default']}")
    result["dying"] = found
    player.leave()
    watcher.leave()
    time.sleep(1)


@part
def clock(s):
    player = Player("Clara")
    found = {}
    s.run("gamerule spawn_mobs false", "time set 1000")
    for value in ("true", "false", "true"):
        mark = len(player.got)
        s.ask(f"gamerule advance_time {value}")
        before = s.ask("time query daytime") + s.ask("time query gametime")
        time.sleep(3)
        after = s.ask("time query daytime") + s.ask("time query gametime")
        found.setdefault("time", []).append({"rule": value, "before": before, "after": after, "packets": player.since(mark, keep={0x6F})})
    s.ask("gamerule advance_time false")
    mark = len(player.got)
    s.ask("time add 500")
    time.sleep(0.3)
    found["time add while it stands"] = {"query": s.ask("time query daytime"), "packets": player.since(mark, keep={0x6F})}
    s.ask("gamerule advance_time true")
    for value in ("true", "false"):
        s.run("weather clear", f"gamerule advance_weather {value}")
        s.sprint(200)
        mark = len(player.got)
        s.ask("weather rain 2s")
        time.sleep(1)
        levels = [s.level()]
        s.sprint(300)
        levels.append(s.level())
        found["weather " + value] = {
            "events": [p["body"] for p in player.since(mark, keep={0x26})][:3] + ["..."] + [p["body"] for p in player.since(mark, keep={0x26})][-3:],
            "saved": [{k: v for k, v in level.items() if "rain" in k.lower() or "thunder" in k.lower() or "clearW" in k} for level in levels],
        }
    s.run("gamerule advance_weather true", "weather clear")
    result["clock"] = found
    player.leave()
    time.sleep(0.5)


with zipfile.ZipFile(client_jar) as jar:
    DAMAGE = sorted(re.findall(r"data/minecraft/damage_type/(\w+)\.json", "\n".join(jar.namelist())))


@part
def hurting(s):
    player = Player("Hugo")
    s.run("gamerule spawn_mobs false", "gamerule natural_health_regeneration false", "time set 6000")
    x = spot(s)
    reset(s, player)
    s.run(f"tp Hugo {x}.5 -60 0.5", "attribute Hugo max_health base set 1000", "effect give Hugo instant_health 1 20")
    time.sleep(1)
    found = {}
    for rule in (None, "fall_damage", "fire_damage", "freeze_damage", "drowning_damage"):
        if rule:
            s.ask(f"gamerule {rule} false")
        s.ask(f"summon pig {x + 3}.5 -60 0.5 {{Tags:[\"pig\"],NoAI:1b,Health:1000f,attributes:[{{id:\"max_health\",base:1000}}]}}")
        entry = {"player_unhurt": [], "pig_unhurt": [], "other": {}}
        for kind in DAMAGE:
            for who, name in (("Hugo", "player_unhurt"), ("@e[tag=pig,limit=1]", "pig_unhurt")):
                time.sleep(0.02)
                s.sprint(12)
                said = s.ask(f"damage {who} 1 minecraft:{kind}")
                if not any("Applied" in line for line in said):
                    entry[name].append(kind)
                    entry["other"][f"{kind} {name}"] = said
        found[str(rule)] = entry
        s.ask("kill @e[tag=pig]")
        if rule:
            s.ask(f"gamerule {rule} true")
    result["damage_types"] = found
    s.ask("attribute Hugo max_health base set 20")
    reset(s, player)

    def suffer(rule, value, put, seconds, act=None):
        x = spot(s)
        reset(s, player)
        s.ask(f"gamerule {rule} {value}")
        s.run(*(line.format(x=x) for line in put))
        s.ask(f"tp Hugo {x}.5 -60 0.5")
        time.sleep(0.2)
        mark = len(player.got)
        if act:
            act()
        steps = []
        for _ in range(seconds * 2):
            time.sleep(0.5)
            steps.append([s.value("data get entity Hugo Health"), s.value("data get entity Hugo Fire"), s.value("data get entity Hugo Air"),
                          s.value("data get entity Hugo TicksFrozen")])
        packets = [p["id"] for p in player.since(mark)]
        if player.health is not None and player.health <= 0:
            player.respawn()
        s.ask(f"gamerule {rule} true")
        return {"health, fire, air, frozen": steps, "packets": {p: packets.count(p) for p in sorted(set(packets))}}

    felt = {}
    for value in ("true", "false"):
        felt["fire " + value] = suffer("fire_damage", value, ["setblock {x} -61 0 netherrack", "setblock {x} -60 0 fire"], 4)
        felt["lava " + value] = suffer("fire_damage", value, ["fill {x} -61 0 {x} -60 0 lava"], 2)
        felt["magma " + value] = suffer("fire_damage", value, ["setblock {x} -61 0 magma_block"], 3)
        felt["snow " + value] = suffer("freeze_damage", value, ["fill {x} -60 0 {x} -58 0 powder_snow"], 12)
        felt["water " + value] = suffer("drowning_damage", value, ["fill {x} -60 0 {x} -57 0 water", "attribute Hugo oxygen_bonus base set 0",
                                                                    "data get entity Hugo Air"], 20)
        x = spot(s)
        reset(s, player)
        s.run(f"gamerule fall_damage {value}", f"tp Hugo {x}.5 -50 0.5")
        player.ground = False
        time.sleep(0.3)
        mark = len(player.got)
        player.fall(10)
        time.sleep(0.5)
        felt["fall " + value] = {"health": s.value("data get entity Hugo Health"), "packets": [p["id"] for p in player.since(mark)]}
        s.ask("gamerule fall_damage true")
    result["hurting"] = felt

    healed = {}
    for difficulty in ("normal", "peaceful"):
        for value in ("true", "false"):
            x = spot(s)
            s.run(f"difficulty {difficulty}", f"gamerule natural_health_regeneration {value}", f"tp Hugo {x}.5 -60 0.5")
            reset(s, player)
            s.ask("damage Hugo 10 minecraft:generic")
            steps = []
            for _ in range(8):
                time.sleep(1)
                steps.append([s.value(f"data get entity Hugo {what}") for what in ("Health", "foodLevel", "foodSaturationLevel", "foodExhaustionLevel")])
            healed[f"{difficulty} {value}"] = steps
    for value in ("true", "false"):
        s.run("difficulty normal", f"gamerule natural_health_regeneration {value}", "effect give Hugo hunger 5 200")
        time.sleep(6)
        s.ask("difficulty peaceful")
        steps = []
        for _ in range(4):
            steps.append([s.value(f"data get entity Hugo {what}") for what in ("foodLevel", "foodSaturationLevel")])
            time.sleep(1)
        healed[f"hungry, then peaceful {value}"] = steps
    s.run("difficulty normal", "gamerule natural_health_regeneration true")
    result["healing"] = healed
    player.leave()
    time.sleep(0.5)


def lying(s):
    """What lies around, with counts."""
    found = {}
    for line in s.ask("execute as @e[type=item] run data get entity @s Item"):
        kind, count = re.search(r'id: "([^"]+)"', line), re.search(r"count: (\d+)", line)
        if kind:
            found[kind.group(1)] = found.get(kind.group(1), 0) + int(count.group(1) if count else 1)
    orbs = s.count_of("@e[type=experience_orb]")
    return {**found, **({"orbs": orbs} if orbs else {})}


@part
def dropping(s):
    player = Player("Digger")
    s.run("gamerule spawn_mobs false", "difficulty normal", "time set 6000")
    found = {}

    def case(name, rules, steps, wait=0.5, act=None):
        for rule, values in rules.items():
            for value in values:
                x = spot(s)
                s.clean()
                reset(s, player)
                s.ask(f"gamerule {rule} {value}")
                s.ask(f"tp Digger {x + 20}.5 -60 20.5")
                for line in steps:
                    s.ask(line.format(x=x, y=x + 1))
                    time.sleep(0.15)
                if act:
                    act(x)
                time.sleep(wait)
                found[f"{name}, {rule} {value}"] = lying(s)
                s.ask(f"gamerule {rule} {result['rules'][rule]['default']}")

    both = ("true", "false")
    every = {"block_drops": both, "entity_drops": both, "mob_drops": both, "mob_griefing": both}
    case("setblock destroy stone", every, ["setblock {x} -60 0 stone", "setblock {x} -60 0 air destroy"])
    case("fill destroy", {"block_drops": both}, ["fill {x} -60 0 {y} -60 0 stone", "fill {x} -60 0 {y} -60 0 air destroy"])
    case("setblock destroy chest", every, ["setblock {x} -60 0 chest{{Items:[{{Slot:0b,id:\"diamond\",count:5}}]}}", "setblock {x} -60 0 air destroy"])
    case("setblock replace chest", every, ["setblock {x} -60 0 chest{{Items:[{{Slot:0b,id:\"diamond\",count:5}}]}}", "setblock {x} -60 0 air"])
    case("torch without its wall", every, ["setblock {x} -60 0 stone", "setblock {y} -60 0 wall_torch[facing=east]", "setblock {x} -60 0 air"])
    case("sand falls on a torch", every, ["setblock {x} -60 0 torch", "summon falling_block {x}.5 -56 0.5 {{BlockState:{{Name:\"sand\"}},Time:1}}"], 1.5)
    case("cow by kill", every, ["summon cow {x}.5 -60 0.5", "kill @e[type=cow]"])
    case("cow by a player", every, ["summon cow {x}.5 -60 0.5", "damage @e[type=cow,limit=1] 100 player_attack by Digger"], 2)
    for block, rule in (("coal_ore", "block_drops"), ("spawner", "block_drops")):
        case(f"{block} broken by a command", {rule: both}, [f"setblock {{x}} -60 0 {block}", "setblock {x} -60 0 air destroy"])
    case("zombie with a helmet", every, ["summon zombie {x}.5 -60 0.5 {{NoAI:1b,equipment:{{head:{{id:\"diamond_helmet\"}}}},drop_chances:{{head:2.0f}}}}",
                                         "damage @e[type=zombie,limit=1] 100 player_attack by Digger"], 2)
    for thing in ("oak_boat", "minecart", "chest_minecart", "armor_stand", "item_frame", "painting", "oak_chest_boat"):
        extra = ",Items:[{{Slot:0b,id:\"diamond\",count:5}}]" if "chest" in thing else ""
        facing = ",Facing:1b,Item:{{id:\"diamond\"}}" if thing == "item_frame" else ""
        case(thing, {"block_drops": ("false",), "entity_drops": both, "mob_drops": ("false",)},
             ["setblock {x} -60 0 stone", f"summon {thing} {{x}}.5 -59 0.5 {{{{Tags:[\"t\"]{extra}{facing}}}}}",
              "damage @e[tag=t,limit=1] 100 player_attack by Digger", "damage @e[tag=t,limit=1] 100 player_attack by Digger"])

    def digs(block, tool):
        def act(x):
            s.run(f"item replace entity Digger weapon.mainhand with {tool}", f"setblock {x} -60 0 {block}", f"tp Digger {x}.5 -60 2.5")
            time.sleep(0.3)
            player.dig(0, (x, -60, 0))
            time.sleep(4)
            player.dig(2, (x, -60, 0))
            time.sleep(0.3)
            s.ask(f"tp Digger {x + 6}.5 -60 6.5")
        return act

    case("digs coal ore", {"block_drops": both, "entity_drops": ("false",)}, [], 0.3, digs("coal_ore", "iron_pickaxe"))
    case("digs a full chest", {"block_drops": both}, [], 0.3, digs("chest{Items:[{Slot:0b,id:\"diamond\",count:5}]}", "iron_axe"))

    for value in both:
        x = spot(s)
        s.clean()
        s.run(f"gamerule block_drops {value}", f"tp Digger {x + 30}.5 -60 30.5", f"setblock {x + 1} -59 0 chest{{Items:[{{Slot:0b,id:\"diamond\",count:5}}]}}",
              f"summon creeper {x}.5 -59 0.5 {{ignited:1b,Fuse:1s,NoGravity:1b}}")
        time.sleep(1)
        found[f"creeper beside a full chest, block_drops {value}"] = lying(s)
        s.ask("gamerule block_drops true")

    # Blasts: 4 x 4 x 2 blocks of dirt round the middle, and whether they are still there.
    def blast(name, rules, summon, rounds=12):
        for rule, value in rules:
            stands, dropped, orbs = 0, 0, 0
            s.ask(f"gamerule {rule} {value}")
            for _ in range(rounds):
                x = spot(s)
                s.clean()
                s.ask(f"tp Digger {x + 30}.5 -60 30.5")
                s.ask(f"fill {x - 2} -60 -2 {x + 2} -58 2 dirt")
                s.ask(f"setblock {x} -59 0 air")
                s.ask(summon.format(x=x))
                time.sleep(1)
                lie = lying(s)
                dropped += lie.get("minecraft:dirt", 0)
                left = s.ask(f"fill {x - 2} -60 -2 {x + 2} -58 2 gold_block replace dirt")
                number = re.search(r"filled (\d+)", " ".join(left))
                stands += int(number.group(1)) if number else 0
            found[f"{name}, {rule} {value}"] = {"rounds": rounds, "dirt before": rounds * 74, "dirt after": stands, "dropped": dropped}
            s.ask(f"gamerule {rule} {result['rules'][rule]['default']}")

    creeper = "summon creeper {x}.5 -59 0.5 {{ignited:1b,Fuse:1s,NoGravity:1b}}"
    tnt = "summon tnt {x}.5 -59 0.5 {{fuse:1,NoGravity:1b}}"
    blast("creeper", [("mob_griefing", "true"), ("mob_griefing", "false"), ("mob_explosion_drop_decay", "true"), ("mob_explosion_drop_decay", "false"),
                      ("block_drops", "false"), ("tnt_explodes", "false")], creeper)
    blast("tnt", [("tnt_explosion_drop_decay", "false"), ("tnt_explosion_drop_decay", "true"), ("mob_griefing", "false"), ("block_drops", "false"),
                  ("tnt_explodes", "false")], tnt)
    result["dropping"] = found
    player.leave()
    time.sleep(0.5)


@part
def griefing(s):
    """What else mobs do to the world, with the rule on and off."""
    player = Player("Shepherd")
    s.run("gamerule spawn_mobs false", "time set 6000", "difficulty hard")
    found = {}
    for value in ("true", "false"):
        s.ask(f"gamerule mob_griefing {value}")
        x = spot(s)
        s.clean()
        s.ask(f"tp Shepherd {x + 7}.5 -60 7.5")
        # Sheep without wool on grass.
        for n in range(12):
            s.ask(f"summon sheep {x - 5 + n % 4 * 3}.5 -60 {n // 4 * 3 - 4}.5 {{Sheared:1b}}")
        s.sprint(6000)
        eaten = re.search(r"filled (\d+)", " ".join(s.ask(f"fill {x - 16} -61 -16 {x + 16} -61 16 gold_block replace dirt")))
        found[f"sheep, {value}"] = {"dirt": eaten and int(eaten.group(1)), "with wool": s.count_of("@e[type=sheep,nbt={Sheared:0b}]")}
        s.clean()
        x = spot(s)
        s.ask(f"tp Shepherd {x + 7}.5 -60 7.5")
        s.run("gamemode creative Shepherd", f"summon zombie {x}.5 -60 0.5 {{CanPickUpLoot:1b,PersistenceRequired:1b,equipment:{{head:{{id:\"stone_button\"}}}}}}",
              f"summon item {x}.5 -60 0.5 {{Item:{{id:\"iron_sword\",count:1}}}}", f"summon item {x}.5 -60 0.5 {{Item:{{id:\"iron_chestplate\",count:1}}}}")
        time.sleep(4)
        found[f"zombie picks up, {value}"] = s.value("data get entity @e[type=zombie,limit=1] equipment")
        s.clean()
        x = spot(s)
        s.run(f"fill {x - 2} -61 -2 {x + 2} -61 2 farmland[moisture=7]", f"summon cow {x}.5 -56 0.5 {{NoAI:0b}}")
        time.sleep(2.5)
        found[f"cow on farmland, {value}"] = s.count_of("@e[type=cow]"), s.ask(f"fill {x - 2} -61 -2 {x + 2} -61 2 gold_block replace dirt")
        s.clean()
        s.ask("gamemode survival Shepherd")
    s.run("gamerule mob_griefing true", "difficulty normal")
    result["griefing"] = found
    player.leave()
    time.sleep(0.5)


@part
def sleeping(s):
    players = [Player(name) for name in ("Anna", "Ben", "Cleo")]
    s.run("gamerule spawn_mobs false", "gamerule advance_weather true", "difficulty peaceful")
    x = spot(s)
    beds = []
    for n in range(3):
        s.run(f"setblock {x + n * 2} -60 1 white_bed[part=head,facing=south]", f"setblock {x + n * 2} -60 0 white_bed[part=foot,facing=south]")
        beds.append((x + n * 2, -60, 0))
    found = []
    for share, sleepers, rules in [
        (100, 3, {}), (100, 2, {}), (67, 2, {}), (66, 2, {}), (66, 1, {}), (50, 1, {}), (34, 1, {}), (33, 1, {}), (1, 1, {}), (0, 1, {}), (0, 0, {}),
        (101, 3, {}), (100, 3, {"advance_time": "false"}), (100, 3, {"advance_weather": "false"}), (100, 3, {"advance_time": "false", "advance_weather": "false"}),
    ]:
        s.run("time set 14000", "weather thunder 10000s", f"gamerule players_sleeping_percentage {share}", *(f"gamerule {k} {v}" for k, v in rules.items()))
        for n, player in enumerate(players):
            s.ask(f"tp {player.name} {x + n * 2}.5 -60 -1.5")
            s.ask(f"gamemode survival {player.name}")
        time.sleep(0.6)
        marks = [len(player.got) for player in players]
        for n in range(sleepers):
            players[n].use_on(beds[n])
            time.sleep(0.4)
        time.sleep(7)
        level = s.level()
        found.append({
            "share": share, "sleepers": sleepers, "rules": rules, "time": s.ask("time query daytime"), "rain": level.get("raining"), "thunder": level.get("thundering"),
            "rainTime": level.get("rainTime"), "asleep after": [s.value(f"data get entity {p.name} SleepTimer") for p in players],
            "bars": [[e.get("chat") for e in p.since(marks[n], keep={0x77})] for n, p in enumerate(players)],
            "times": [e["body"] for e in players[2].since(marks[2], keep={0x6F})][-4:],
        })
        for n in range(3):
            players[n].send(0x29, varint(players[n].entity) + varint(0) + varint(0))
        time.sleep(0.5)
        for rule in rules:
            s.ask(f"gamerule {rule} true")
    # Who counts: a spectator does not have to sleep?
    s.run("gamerule players_sleeping_percentage 100", "time set 14000", "gamemode spectator Cleo")
    for n in range(2):
        s.ask(f"tp {players[n].name} {x + n * 2}.5 -60 -1.5")
    time.sleep(0.5)
    mark = len(players[0].got)
    for n in range(2):
        players[n].use_on(beds[n])
        time.sleep(0.4)
    time.sleep(7)
    found.append({"share": 100, "sleepers": 2, "a spectator beside": True, "time": s.ask("time query daytime"),
                  "bars": [e.get("chat") for e in players[0].since(mark, keep={0x77})]})
    s.run("weather clear", "difficulty normal", "gamerule players_sleeping_percentage 100", "gamemode survival Cleo")
    result["sleeping"] = found
    for player in players:
        player.leave()
    time.sleep(0.5)


@part
def spawning(s):
    player = Player("Night")
    found = {}
    s.run("gamerule spawn_mobs true", "gamerule spawn_monsters true", "difficulty normal")
    for name, rules in {"all": {}, "no mobs": {"spawn_mobs": "false"}, "no monsters": {"spawn_monsters": "false"}}.items():
        for rule, value in rules.items():
            s.ask(f"gamerule {rule} {value}")
        x = spot(s)
        s.run("gamemode creative Night", f"tp Night {x}.5 -60 0.5", f"summon zombie {x + 5}.5 -60 0.5 {{Tags:[\"own\"],PersistenceRequired:1b}}", "time set 14000")
        time.sleep(2)
        s.ask("kill @e[type=!player,tag=!own]")
        s.ask("gamerule advance_time false")
        s.sprint(6000)
        kinds = {}
        for line in s.ask("execute as @e[type=!player,type=!item,type=!experience_orb] run data get entity @s Health"):
            who = line.split(" has the following")[0]
            kinds[who] = kinds.get(who, 0) + 1
        found[name] = {"after 6000 ticks of night": kinds, "the summoned zombie": s.count_of("@e[tag=own]")}
        s.ask("gamerule advance_time true")
        for rule in rules:
            s.ask(f"gamerule {rule} true")
        s.clean()
    s.ask("gamerule spawn_mobs false")
    result["spawning"] = found
    player.leave()
    time.sleep(0.5)


@part
def others(s):
    a, b = Player("Anton"), Player("Berta")
    s.run("gamerule spawn_mobs false", "difficulty normal", "time set 6000", "op Anton")
    found = {}
    for value in ("true", "false"):
        x = spot(s)
        reset(s, a)
        reset(s, b)
        s.run(f"gamerule pvp {value}", f"tp Anton {x}.5 -60 0.5", f"tp Berta {x}.5 -60 2.5")
        time.sleep(1)
        mark = len(b.got), len(a.got)
        a.attack(b.entity)
        time.sleep(0.5)
        found[f"pvp {value}"] = {"health": s.value("data get entity Berta Health"), "her packets": [p["id"] for p in b.since(mark[0])],
                                 "his packets": [p["id"] for p in a.since(mark[1])], "by command": s.ask("damage Berta 2 player_attack by Anton")}
        time.sleep(1)
    s.ask("gamerule pvp true")
    x = spot(s)
    limit = {}
    for value in ("0", "1", "8", "9", "32768"):
        said = s.ask(f"gamerule max_block_modifications {value}")
        limit[value] = said + s.ask(f"fill {x} -58 0 {x + 2} -58 2 stone") + s.ask(f"fill {x} -58 0 {x + 2} -58 2 air") + s.ask(
            f"clone {x} -61 0 {x + 2} -61 2 {x} -55 0") + s.ask(f"fill {x} -55 0 {x + 2} -55 2 air") + s.ask(f"setblock {x} -56 0 stone")
    s.ask(f"gamerule max_block_modifications {result['rules']['max_block_modifications']['default']}")
    found["max_block_modifications"] = limit
    places = {}
    for radius in ("0", "1", "3", "10"):
        s.run(f"gamerule respawn_radius {radius}", "setworldspawn 400 -60 400")
        places[radius] = []
        for _ in range(40):
            s.ask("kill Berta")
            time.sleep(0.15)
            places[radius].append(b.respawn())
    s.ask("gamerule respawn_radius 10")
    found["respawn_radius"] = places
    x = spot(s)
    fluids = {}
    for kind in ("water", "lava"):
        for value in ("true", "false"):
            x = spot(s)
            s.ask(f"gamerule {kind}_source_conversion {value}")
            s.run(f"fill {x - 1} -61 -1 {x + 3} -61 1 stone", f"fill {x - 1} -60 -1 {x + 3} -60 1 stone", f"fill {x} -60 0 {x + 2} -60 0 air",
                  f"setblock {x} -60 0 {kind}", f"setblock {x + 2} -60 0 {kind}")
            time.sleep(5)
            fluids[f"{kind} {value}"] = s.is_block(f"{x + 1} -60 0", f"{kind}[level=0]")
            s.ask(f"gamerule {kind}_source_conversion {result['rules'][kind + '_source_conversion']['default']}")
    found["fluids"] = fluids
    for value in ("true", "false"):
        x = spot(s)
        s.run(f"gamerule tnt_explodes {value}", f"setblock {x} -60 0 tnt", f"setblock {x + 1} -60 0 redstone_block")
        time.sleep(0.5)
        found[f"tnt beside a redstone block, {value}"] = {"block stays": s.is_block(f"{x} -60 0", "tnt"), "lit": s.count_of("@e[type=tnt]")}
        time.sleep(4)
    s.ask("gamerule tnt_explodes true")
    x = spot(s)
    marks = len(a.got)
    s.run("gamemode survival Anton", f"tp Anton {x}.5 -60 0.5", f"tp Berta {x + 20}.5 -60 0.5")
    time.sleep(1)
    waypoints = {"near": a.since(marks, keep={0x88})}
    for value in ("false", "true"):
        marks = len(a.got)
        s.ask(f"gamerule locator_bar {value}")
        time.sleep(0.5)
        waypoints[value] = a.since(marks, keep={0x88})
    found["locator_bar"] = waypoints
    result["others"] = found
    a.leave()
    b.leave()
    time.sleep(0.5)


@part
def again(s):
    """The rules of `saving` after the server was closed and opened."""
    return "restart"


def main():
    s = Console("rules")
    try:
        for function in PARTS:
            name = function.__name__
            if only and name not in only and name != "names":
                continue
            began = time.time()
            try:
                if name == "again":
                    for rule, value in {"keep_inventory": "true", "respawn_radius": "3", "advance_time": "false"}.items():
                        s.ask(f"gamerule {rule} {value}")
                    s.stop()
                    s = Console("rules", fresh=False)
                    result["again"] = [s.ask(f"gamerule {rule}") for rule in ("keep_inventory", "respawn_radius", "advance_time", "spawn_mobs")]
                else:
                    function(s)
            except Exception:
                result.setdefault("failed", {})[name] = traceback.format_exc()
                print(f"{name} failed\n{result['failed'][name]}", flush=True)
            if name == "saving":
                for rule in ("keep_inventory", "advance_time", "random_tick_speed", "respawn_radius"):
                    s.ask(f"gamerule {rule} {result['rules'][rule]['default']}")
            print(f"{name}: {time.time() - began:.0f} s", flush=True)
            with open(out, "w") as f:
                json.dump(result, f, indent=1)
    finally:
        s.stop()


main()
