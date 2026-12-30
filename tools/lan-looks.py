#!/usr/bin/env python3
"""Moves about in a 1.21.11 world that is open to the network, and writes down what the others see of it: one guest
puts on armour, swings, sneaks, sprints, swims, sleeps, gets hurt and so on, another one watches.

The host is the real client (tools/oracle-1211 with the scene in scenarios/1.21.11-lan-guests-looks) or ours. The host
says "watch me" before it moves itself, and "your turn" when the guests begin. The account services are
tools/account-fixture.py, inside this program: nobody signs in anywhere, and the guests exist only here.

    python3 tools/lan-looks.py --port 25571 --accounts 25590 --out looks.json

Written from the Minecraft Wiki ("Java Edition protocol/Packets", "Java Edition protocol/Entity metadata").
"""
import argparse
import base64
import importlib.util
import json
import os
import struct
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("lan_chat", os.path.join(HERE, "lan-chat.py"))
chat = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(chat)
lan = chat.lan

# Packets that begin with the number of the entity they are about.
ABOUT = {
    0x01: "spawn", 0x02: "animate", 0x19: "damage", 0x23: "sync_position", 0x29: "hurt", 0x33: "move",
    0x34: "move_look", 0x36: "look", 0x4C: "remove_effect", 0x51: "head", 0x61: "data", 0x63: "motion",
    0x64: "equipment", 0x69: "passengers", 0x7A: "take", 0x7B: "teleport", 0x81: "attributes", 0x82: "effect",
}
# Of these everything is kept.
OTHERS = {
    0x14: "slot", 0x20: "disconnect", 0x22: "event", 0x26: "game_event", 0x43: "info_remove", 0x44: "info", 0x4B: "remove",
    0x50: "respawn", 0x6A: "own_slot", 0x72: "entity_sound", 0x73: "sound",
}
# Numbers of the 1.21.11 items report.
ITEMS = {
    "helmet": 970, "chestplate": 971, "leggings": 972, "boots": 973, "sword": 931, "shield": 1295, "apple": 986,
    "bow": 894, "arrow": 895, "elytra": 862, "stone": 1, "pumpkin": 357, "torch": 322,
}
# Slots of the player's own window.
HEAD, CHEST, LEGS, FEET, HOTBAR, OFF_HAND = 5, 6, 7, 8, 36, 45
SNEAK, SPRINT_KEY, FORWARD = 0x20, 0x40, 0x01
LEAVE_BED, START_SPRINTING, STOP_SPRINTING, START_GLIDING = 0, 1, 2, 6
RELEASE, SWAP_HANDS, DROP = 5, 6, 4


class Player(chat.Talker):
    """A guest who writes down everything about the players it knows of. `slow`: seconds until it answers Keep Alive."""

    def __init__(self, room, name, slow=0, **how):
        self.slow, self.players, self.place, self.sequence = slow, set(), [0.0, 0.0, 0.0], 0
        super().__init__(room, name, has_account=True, **how)

    def packet(self, guest, packet_id, body):
        if guest.state == "play":
            number = lan.read_varint(body, 0)[0] if body else None
            if packet_id == 0x30:
                self.players.add(struct.unpack(">i", body[:4])[0])
                self.log["entity"] = struct.unpack(">i", body[:4])[0]
            elif packet_id == 0x01 and lan.read_varint(body, lan.read_varint(body, 0)[1] + 16)[0] == self.room.kind:
                self.players.add(number)
            elif packet_id == 0x46:
                at = lan.read_varint(body, 0)[1]
                self.place = list(struct.unpack(">ddd", body[at : at + 24]))
                self.write("put", place=self.place)
            elif packet_id == 0x0B:
                # Without it the host sends no more chunks, and nobody who stands in them.
                self.send(0x0A, struct.pack(">f", 25.0))
            elif packet_id == 0x2B:
                self.write("keep_alive")
                if self.slow:
                    threading.Timer(self.slow, self.send, (0x1B, body)).start()
                    return
            if (packet_id in ABOUT and number in self.players) or packet_id in OTHERS:
                self.write({**ABOUT, **OTHERS}[packet_id], id=packet_id, body=body.hex())
        super().packet(guest, packet_id, body)

    def act(self, name, *packets, wait=0.6):
        """Sends `packets` in one go and gives the others time to hear of it."""
        self.write("act", name=name, packets=[[number, body.hex()] for number, body in packets])
        for number, body in packets:
            self.send(number, body)
        time.sleep(wait)

    def run(self, command, wait=0.6):
        self.write("act", name="/" + command, packets=[[0x06, lan.string(command).hex()]])
        self.send(0x06, lan.string(command))
        time.sleep(wait)

    def next(self):
        self.sequence += 1
        return lan.varint(self.sequence)

    def order(self, action):
        return 0x29, lan.varint(self.log["entity"]) + lan.varint(action) + lan.varint(0)

    def use(self, hand=0):
        return 0x40, lan.varint(hand) + self.next() + struct.pack(">ff", 0.0, 0.0)

    def dig(self, action):
        return 0x28, lan.varint(action) + bytes(8) + b"\x00" + self.next()

    def move(self, dx=0.0, dy=0.0, dz=0.0, yaw=None, pitch=0.0, ground=True):
        self.place = [self.place[0] + dx, self.place[1] + dy, self.place[2] + dz]
        at = struct.pack(">ddd", *self.place)
        if yaw is None:
            return 0x1D, at + bytes([ground])
        return 0x1E, at + struct.pack(">ff", yaw, pitch) + bytes([ground])


def look(yaw, pitch, ground=True):
    return 0x1F, struct.pack(">ff", yaw, pitch) + bytes([ground])


def keys(bits):
    return 0x2A, bytes([bits])


def swing(hand):
    return 0x3C, lan.varint(hand)


def held(slot):
    return 0x34, struct.pack(">h", slot)


def put(slot, item=None, count=1):
    """Set Creative Mode Slot."""
    stack = lan.varint(count) + lan.varint(ITEMS[item]) + b"\x00\x00" if item else b"\x00"
    return 0x37, struct.pack(">h", slot) + stack


def settings(parts=0x7F, right=True):
    return 0x0D, lan.string("en_us") + bytes([12, 0, 1, parts, 1 if right else 0, 0, 1, 0])


TICK_END = (0x0C, b"")


def dress(alice):
    alice.run("gamemode creative")
    for slot, item in ((HEAD, "helmet"), (CHEST, "chestplate"), (LEGS, "leggings"), (FEET, "boots")):
        alice.act(f"wear {item}", put(slot, item))
    alice.act("hold a sword", put(HOTBAR, "sword"))
    alice.act("hold a shield in the other hand", put(OFF_HAND, "shield"))
    alice.act("stone in the second place", put(HOTBAR + 1, "stone", 5))
    alice.act("choose the stone", held(1))
    alice.act("choose nothing", held(2))
    alice.act("choose the sword", held(0))
    alice.act("sword, stone and sword at once", held(1), held(0))
    alice.act("one stone less, not in hand", put(HOTBAR + 1, "stone", 4))
    alice.act("choose the stone again", held(1))
    alice.act("one stone less in hand", put(HOTBAR + 1, "stone", 3))
    alice.act("change hands", alice.dig(SWAP_HANDS))
    alice.act("change hands back", alice.dig(SWAP_HANDS))
    alice.act("everything off at once", *(put(slot) for slot in (HEAD, CHEST, LEGS, FEET)))
    alice.act("everything on at once", put(HEAD, "helmet"), put(CHEST, "chestplate"), put(LEGS, "leggings"), put(FEET, "boots"))
    alice.act("drop one stone", alice.dig(DROP))


def gestures(alice):
    alice.act("swing", swing(0))
    alice.act("swing the other hand", swing(1))
    alice.act("swing twice at once", swing(0), swing(0))
    for number in range(6):
        alice.act(f"swing again {number}", swing(0), wait=0.1)
    time.sleep(0.6)
    for ticks in (1, 3, 4):
        for number in range(8):
            alice.act(f"swing every {ticks} ticks, {number}", swing(0), wait=ticks * 0.05)
        time.sleep(0.6)
    alice.act("swing five times at once", *(swing(0) for _ in range(5)))
    alice.act("sneak", keys(SNEAK))
    alice.act("stand up", keys(0))
    alice.act("sneak and stand up at once", keys(SNEAK), keys(0))
    alice.act("sprint", alice.order(START_SPRINTING))
    alice.act("sprint and sneak", keys(SNEAK))
    alice.act("stand up while sprinting", keys(0))
    alice.act("stop sprinting", alice.order(STOP_SPRINTING))
    alice.act("only the sprint key", keys(FORWARD | SPRINT_KEY))
    alice.act("no key", keys(0))
    alice.act("left handed", settings(right=False))
    alice.act("right handed", settings())
    alice.act("no hat", settings(parts=0x3F))
    alice.act("no hat and no cape, left handed", settings(parts=0x3E, right=False))
    alice.act("everything shown", settings())
    alice.act("the same again", settings())


def places(alice):
    alice.run("tp Alice 13.5 1.1 0.5", wait=1)
    alice.act("sprint under water", alice.order(START_SPRINTING), wait=1)
    alice.act("sneak while swimming", keys(SNEAK))
    alice.act("do not sneak while swimming", keys(0))
    alice.act("stop swimming", alice.order(STOP_SPRINTING), wait=1)
    alice.act("sneak under water", keys(SNEAK))
    alice.act("do not sneak under water", keys(0))
    alice.act("swim again", alice.order(START_SPRINTING), wait=1)
    alice.run("tp Alice -5.5 4 0.5", wait=1)
    alice.act("sneak in a low place", keys(SNEAK))
    alice.act("do not sneak in a low place", keys(0))
    alice.act("no more sprinting", alice.order(STOP_SPRINTING))
    alice.run("tp Alice -2.5 4 0.5", wait=1)
    alice.act("sneak below a slab", keys(SNEAK))
    alice.act("do not sneak below a slab", keys(0))
    alice.run("tp Alice 0.5 4 0.5", wait=1)
    alice.act("wear elytra", put(CHEST, "elytra"))
    alice.run("tp Alice 0.5 20 0.5", wait=0.3)
    alice.act("in the air", alice.move(dy=-0.1, ground=False), wait=0.2)
    alice.act("glide", alice.order(START_GLIDING))
    alice.act("glide on", alice.move(dy=-0.1, ground=False))
    alice.act("land", alice.move(dy=-0.1, ground=True))
    alice.run("tp Alice 0.5 4 0.5", wait=1)
    alice.act("wear the chestplate again", put(CHEST, "chestplate"))


def harm(alice):
    alice.run("gamemode survival")
    alice.run("time set midnight", wait=0.3)
    alice.run("tp Alice 3.5 4 3.5")
    bed = struct.pack(">q", (3 & 0x3FFFFFF) << 38 | (4 & 0x3FFFFFF) << 12 | 4)
    alice.act("go to bed", (0x3F, lan.varint(0) + bed + lan.varint(1) + struct.pack(">fff", 0.5, 0.5, 0.5) + b"\x00\x00" + alice.next()), wait=1.5)
    alice.act("get up", alice.order(LEAVE_BED), wait=1)
    alice.run("time set noon", wait=0.3)
    alice.run("tp Alice 6.5 4 -5.5", wait=1.2)
    alice.run("tp Alice 0.5 4 0.5", wait=2)
    alice.run("effect give Alice minecraft:instant_health 1 10", wait=0.5)
    alice.run("damage Alice 3 minecraft:generic", wait=1)
    alice.run("damage Alice 3 minecraft:player_attack by Bob", wait=1)
    alice.run("effect give Alice minecraft:invisibility 2", wait=3)
    alice.run("effect give Alice minecraft:glowing 2", wait=3)
    alice.run("effect give Alice minecraft:speed 3 1", wait=4)
    alice.run("gamemode creative Alice")
    alice.act("an apple", put(HOTBAR + 3, "apple", 2), held(3))
    alice.run("gamemode survival Alice")
    alice.act("eat", alice.use(), wait=0.5)
    alice.act("stop eating", alice.dig(RELEASE))
    alice.act("eat to the end", alice.use(), wait=2.4)
    alice.act("hold up the shield", alice.use(1), wait=0.8)
    alice.act("take down the shield", alice.dig(RELEASE))
    alice.run("gamemode adventure Alice")
    alice.run("gamemode spectator Alice", wait=1)
    alice.run("gamemode survival Alice", wait=1)
    alice.run("kill Alice", wait=2)
    alice.act("come back", (0x0B, lan.varint(0)), wait=1.5)
    alice.run("tp Alice 0.5 4 0.5", wait=1)


def walk(alice):
    """One packet a tick, as a client does it."""

    def go(name, count, step):
        for number in range(count):
            alice.act(f"{name} {number}", *step(number), TICK_END, wait=0.05)
        time.sleep(0.6)

    go("walk", 20, lambda n: [alice.move(dz=0.2, yaw=0.0)])
    go("walk back", 20, lambda n: [alice.move(dz=-0.2)])
    go("turn", 20, lambda n: [look(n * 9.0, n * 2.0)])
    go("turn a little", 20, lambda n: [look(180.0 + n * 0.3, 40.0)])
    go("jump", 6, lambda n: [alice.move(dy=(0.4, 0.3, 0.2, -0.2, -0.3, -0.4)[n], ground=n == 5)])
    alice.act("ground", (0x20, b"\x00"))
    alice.act("ground again", (0x20, b"\x01"))


def distance(alice):
    for far in (40, 100, 200, 600, 200, 100, 40, 0):
        alice.run(f"tp Alice {far}.5 4 0.5", wait=1.5)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=25571)
    parser.add_argument("--accounts", type=int, default=25590)
    parser.add_argument("--out", required=True)
    parser.add_argument("--wait", type=int, default=1500, help="how long to wait for the host, in seconds")
    parser.add_argument("--kind", type=int, default=155, help="the entity type of a player")
    args = parser.parse_args()
    room = chat.Room(args.port, args.accounts)
    room.kind = args.kind
    # The host asks for its own profile when the game starts.
    skin = base64.b64encode(json.dumps({"textures": {}}).encode()).decode()
    signature = base64.b64encode(room.service.key.sign("sha1", skin.encode())).decode()
    skins = [{"name": "textures", "value": skin, "signature": signature}]
    profile = {"id": lan.HOST[2], "name": lan.HOST[1], "properties": skins, "profileActions": []}
    room.service.refuse[f"/session/minecraft/profile/{lan.HOST[2]}"] = [200, profile]
    room.result["skin_of_the_host"] = skins
    print("lan looks: waiting for the host", flush=True)
    if not lan.wait_for_host(args.port, args.wait):
        sys.exit("lan looks: no host")
    time.sleep(1)
    room.began = time.monotonic()

    def write():
        room.result["requests"] = room.service.requests
        with open(args.out, "w") as out:
            json.dump(room.result, out, indent=1)

    bob = Player(room, "Bob")
    alice = Player(room, "Alice")
    slow = Player(room, "Slow", slow=0.4)
    print(f"lan looks: three guests are in after {room.now()} ms", flush=True)
    if room.wait_for(bob, "your turn", 200):
        for part in (dress, gestures, places, harm, walk, distance):
            print(f"lan looks: {part.__name__} after {room.now()} ms", flush=True)
            try:
                part(alice)
            except Exception as error:
                alice.write("part_failed", error=repr(error))
            write()
        # Somebody who comes late sees her as she is.
        alice.run("gamemode creative Alice")
        alice.act("dressed for the late guest", put(HEAD, "pumpkin"), put(CHEST, "chestplate"), put(HOTBAR, "sword"), held(0))
        alice.act("sneaking for the late guest", keys(SNEAK), alice.order(START_SPRINTING))
        late = Player(room, "Late")
        time.sleep(3)
        alice.act("nothing on", put(HEAD), put(CHEST), put(HOTBAR), keys(0), alice.order(STOP_SPRINTING))
        late.leave()
        time.sleep(0.5)
    print(f"lan looks: the guests are done after {room.now()} ms", flush=True)
    room.wait_for(bob, "goodbye", 400)
    for guest in (slow, alice, bob):
        guest.leave()
    write()
    print(f"lan looks: done after {room.now()} ms", flush=True)


if __name__ == "__main__":
    main()
