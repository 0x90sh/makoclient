#!/usr/bin/env python3
"""Recording only: a second guest without an account, who shows itself in every way to the first one."""
import importlib.util
import json
import pathlib
import struct
import sys
import time

here = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("lan_looks", here / "lan-looks.py")
looks = importlib.util.module_from_spec(spec)
spec.loader.exec_module(looks)
chat, lan = looks.chat, looks.lan
looks.ITEMS["bed"] = 1100


class Carol(looks.Player):
    def __init__(self, room):
        self.slow, self.players, self.place, self.sequence = 2, set(), [0.0, 0.0, 0.0], 0
        chat.Talker.__init__(self, room, "Carol")


if not lan.wait_for_host(25599, 1500):
    sys.exit("no host")
room = chat.Room(25599, 25591)
room.kind = 155
room.began = time.monotonic()
carol = Carol(room)


def on_block(x, y, z):
    at = struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | (y & 0xFFF))
    return 0x3F, lan.varint(0) + at + lan.varint(1) + struct.pack(">fff", 0.5, 1.0, 0.5) + b"\x00\x00" + carol.next()


def dressed():
    put, slot = looks.put, looks
    carol.act("dress", put(slot.HEAD, "helmet"), put(slot.CHEST, "chestplate"), put(slot.LEGS, "leggings"),
              put(slot.FEET, "boots"), put(slot.HOTBAR, "sword"), put(slot.OFF_HAND, "shield"), looks.held(0))


def turned():
    carol.act("sneak", looks.look(0.0, 0.0), looks.keys(looks.SNEAK))


def swinging():
    carol.act("stand", looks.look(180.0, 0.0), looks.keys(0), wait=0.1)
    for _ in range(12):
        carol.act("swing", looks.swing(0), wait=0.2)


def crawling():
    carol.act("a block above", wait=0.1)


def gliding():
    carol.act("wear elytra", looks.put(looks.CHEST, "elytra"))
    carol.act("in the air", carol.move(dy=-0.05, ground=False), wait=0.1)
    carol.act("glide", carol.order(looks.START_GLIDING), wait=0.1)
    for _ in range(40):
        carol.act("glide on", carol.move(dy=-0.02, ground=False), wait=0.05)


def asleep():
    carol.act("a bed", looks.put(looks.HOTBAR + 1, "bed"), looks.held(1), looks.look(180.0, 60.0), wait=0.3)
    carol.act("place it", on_block(-2, -61, 4), wait=0.3)
    carol.act("lie down", on_block(-2, -60, 4))


def burning():
    carol.act("get up", carol.order(looks.LEAVE_BED), looks.held(0))


def dying():
    pass


def back():
    carol.act("come back", (0x0B, lan.varint(0)))


if room.wait_for(carol, "your turn", 1500):
    for act in (dressed, turned, swinging, crawling, gliding, asleep, burning, dying, back):
        if not room.wait_for(carol, act.__name__, 120):
            break
        time.sleep(0.3)
        act()
    room.wait_for(carol, "goodbye", 120)
carol.leave()
with open(sys.argv[1], "w") as out:
    json.dump(room.result, out, indent=1)
