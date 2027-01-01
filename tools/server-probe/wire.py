"""Reads the 1.21.11 packets that windows are made of into plain JSON.

Ids and layouts follow the public protocol documentation (minecraft-data `pc/1.21.11`, the Minecraft
Wiki's protocol pages), the same source as crates/mako-protocol/src/v774.
"""
import json
import os
import struct

HERE = os.path.dirname(os.path.abspath(__file__))
TRACES = os.path.join(HERE, "..", "..", "crates", "mako-difftest", "traces")


def names(path):
    with open(os.path.join(TRACES, path), encoding="utf-8") as file:
        return [e["name"] if isinstance(e, dict) else e for e in json.load(file)]


ITEMS = [name.removeprefix("minecraft:") for name in names("1.21.11-crafting/items.json")]
ENCHANTMENTS = [name.removeprefix("minecraft:") for name in names("1.21.11-crafting/enchantments.json")]


class Unknown(Exception):
    """A component this reader has no layout for."""


class Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, count):
        part = self.data[self.at : self.at + count]
        if len(part) < count:
            raise Unknown("packet ends early")
        self.at += count
        return part

    def number(self, form):
        return struct.unpack(">" + form, self.take(struct.calcsize(">" + form)))[0]

    def var(self):
        value = 0
        for shift in range(0, 35, 7):
            byte = self.take(1)[0]
            value |= (byte & 0x7F) << shift
            if not byte & 0x80:
                break
        value &= 0xFFFFFFFF
        return value - (1 << 32) if value >> 31 else value

    def text(self):
        return self.take(self.var()).decode("utf-8", "replace")

    def position(self):
        value = self.number("Q")
        x, z, y = value >> 38, (value >> 12) & 0x3FFFFFF, value & 0xFFF
        return [x - (1 << 26) if x >> 25 else x, y - (1 << 12) if y >> 11 else y, z - (1 << 26) if z >> 25 else z]

    def rest(self):
        return self.data[self.at :].hex()

    def nbt(self):
        kind = self.take(1)[0]
        return self.tag(kind) if kind else None

    def tag(self, kind):
        if kind in (1, 2, 3, 4, 5, 6):
            return self.number("bhiqfd"[kind - 1])
        if kind == 8:
            return self.take(self.number("H")).decode("utf-8", "replace")
        if kind == 9:
            inner, count = self.take(1)[0], self.number("i")
            return [self.tag(inner) for _ in range(count)]
        if kind in (7, 11, 12):
            form = {7: "b", 11: "i", 12: "q"}[kind]
            return [self.number(form) for _ in range(self.number("i"))]
        if kind != 10:
            raise Unknown(f"tag {kind}")
        out = {}
        while True:
            inner = self.take(1)[0]
            if not inner:
                return out
            name = self.take(self.number("H")).decode("utf-8", "replace")
            out[name] = self.tag(inner)

    def holder(self):
        number = self.var()
        if number == 0:
            raise Unknown("a holder with its own data")
        return number - 1

    def effect(self):
        out = {"effect": self.var(), "amplifier": self.var(), "duration": self.var(), "flags": list(self.take(3))}
        if self.take(1)[0]:
            raise Unknown("hidden effect")
        return out

    def component(self, kind):
        if kind in (1, 2, 3, 12, 19, 31, 44, 46, 61, 71):
            return self.var()
        if kind in (4, 20, 34):
            return True
        if kind in (0, 6, 9):
            return self.nbt()
        if kind == 11:
            return [self.nbt() for _ in range(self.var())]
        if kind in (13, 41):
            return {ENCHANTMENTS[self.var()]: self.var() for _ in range(self.var())}
        if kind == 21:
            return bool(self.take(1)[0])
        if kind in (42, 43):
            return self.number("i")
        if kind == 45:
            return self.nbt()
        if kind == 49:
            potion = self.var() if self.take(1)[0] else None
            colour = self.number("i") if self.take(1)[0] else None
            effects = [self.effect() for _ in range(self.var())]
            name = self.text() if self.take(1)[0] else None
            return {"potion": potion, "colour": colour, "effects": effects, "name": name}
        if kind == 54:
            return {"material": self.holder(), "pattern": self.holder()}
        if kind == 70:
            return [[self.holder(), self.var()] for _ in range(self.var())]
        raise Unknown(f"component {kind}")

    def slot(self):
        count = self.var()
        if count <= 0:
            return None
        item = self.var()
        added, removed = self.var(), self.var()
        out = {"item": ITEMS[item] if item < len(ITEMS) else item, "count": count}
        if added:
            out["with"] = {}
            for _ in range(added):
                kind = self.var()
                out["with"][str(kind)] = self.component(kind)
        if removed:
            out["without"] = [self.var() for _ in range(removed)]
        return out


    def display(self):
        """A `SlotDisplay`: what a recipe shows."""
        kind = self.var()
        if kind < 2:
            return ["empty", "any fuel"][kind]
        if kind == 2:
            return {"item": ITEMS[self.var()]}
        if kind == 3:
            return self.slot()
        if kind == 4:
            return "#" + self.text()
        if kind == 5:
            return {"base": self.display(), "material": self.display(), "pattern": self.holder()}
        if kind == 6:
            return {"input": self.display(), "leaves": self.display()}
        if kind == 7:
            return [self.display() for _ in range(self.var())]
        raise Unknown(f"display {kind}")

    def displays(self):
        return [self.display() for _ in range(self.var())]

    def recipe(self):
        kind = self.var()
        if kind == 0:
            return {"shapeless": self.displays(), "result": self.display(), "at": self.display()}
        if kind == 1:
            size = [self.var(), self.var()]
            return {"shaped": size, "of": self.displays(), "result": self.display(), "at": self.display()}
        if kind == 2:
            out = {"cooked": self.display(), "fuel": self.display(), "result": self.display(), "at": self.display()}
            return {**out, "ticks": self.var(), "experience": self.number("f")}
        if kind == 3:
            return {"cut": self.display(), "result": self.display(), "at": self.display()}
        if kind == 4:
            names = ("template", "base", "addition", "result", "at")
            return {name: self.display() for name in names}
        raise Unknown(f"recipe {kind}")

    def holders(self):
        count = self.var()
        return "#" + self.text() if count == 0 else [ITEMS[self.var()] for _ in range(count - 1)]


def sparse(slots):
    return {str(index): slot for index, slot in enumerate(slots) if slot}


def content(r):
    out = {"window": r.var(), "state": r.var()}
    slots = [r.slot() for _ in range(r.var())]
    return {**out, "size": len(slots), "slots": sparse(slots), "cursor": r.slot()}


def sound(r):
    number = r.var()
    if number == 0:
        name = r.text()
        if r.take(1)[0]:
            r.number("f")
    else:
        name = number - 1
    out = {"sound": name, "category": r.var()}
    out["at"] = [r.number("i") / 8 for _ in range(3)]
    return {**out, "volume": round(r.number("f"), 4), "pitch": round(r.number("f"), 4)}


def add_entity(r):
    out = {"entity": r.var()}
    r.take(16)
    out["type"] = r.var()
    out["at"] = [round(r.number("d"), 4) for _ in range(3)]
    out["rest"] = r.rest()
    return out


def entity_data(r):
    """Only the stack of a dropped item (entry 8 of type 7) and the value of an orb are of use here."""
    out = {"entity": r.var(), "raw": r.rest()[:80]}
    at = r.at
    try:
        if r.take(2) == b"\x08\x07":
            out["stack"] = r.slot()
            del out["raw"]
    except Unknown:
        r.at = at
    return out


def map_data(r):
    return {"map": r.var(), "scale": r.take(1)[0], "locked": r.take(1)[0], "more": len(r.data) - r.at}


def click(r):
    out = {"window": r.var(), "state": r.var(), "slot": r.number("h"), "button": r.number("b"), "mode": r.var()}
    return {**out, "says": r.rest()}


def set_data(r):
    return {"window": r.var(), "property": r.number("h"), "value": r.number("h")}


def level_event(r):
    return {"event": r.number("i"), "at": r.position(), "data": r.number("i"), "global": r.take(1)[0]}


def book_add(r):
    """The first recipe only."""
    return {"count": r.var(), "id": r.var(), "first": r.recipe()}


def recipes(r):
    sets = {r.text(): [ITEMS[r.var()] for _ in range(r.var())] for _ in range(r.var())}
    return {"sets": sets, "stonecutter": [[r.holders(), r.display()] for _ in range(r.var())]}


CLIENTBOUND = {
    0x01: ("add_entity", add_entity),
    0x04: ("ack", lambda r: {"sequence": r.var()}),
    0x07: ("block_event", lambda r: {"at": r.position(), "action": r.take(1)[0], "value": r.take(1)[0], "block": r.var()}),
    0x08: ("block_update", lambda r: {"at": r.position(), "state": r.var()}),
    0x11: ("container_close", lambda r: {"window": r.var()}),
    0x12: ("container_set_content", content),
    0x13: ("container_set_data", set_data),
    0x14: ("container_set_slot", lambda r: {"window": r.var(), "state": r.var(), "slot": r.number("h"), "item": r.slot()}),
    0x2D: ("level_event", level_event),
    0x31: ("map_item_data", map_data),
    0x39: ("open_screen", lambda r: {"window": r.var(), "kind": r.var(), "title": r.nbt()}),
    0x48: ("recipe_book_add", book_add),
    0x5E: ("set_cursor_item", lambda r: {"item": r.slot()}),
    0x61: ("set_entity_data", entity_data),
    0x65: ("set_experience", lambda r: {"bar": round(r.number("f"), 4), "level": r.var(), "total": r.var()}),
    0x66: ("set_health", lambda r: {"health": r.number("f"), "food": r.var()}),
    0x6A: ("set_player_inventory", lambda r: {"slot": r.var(), "item": r.slot()}),
    0x73: ("sound", sound),
    0x83: ("recipes", recipes),
}
SERVERBOUND = {
    "click_window": click,
    "container_button": lambda r: {"window": r.var(), "button": r.var()},
    "close_window": lambda r: {"window": r.var()},
}
BY_NAME = {"recv_" + name: read for name, read in CLIENTBOUND.values()}


def decode(read, data):
    try:
        return read(Reader(data))
    except (Unknown, IndexError, struct.error) as error:
        return {"raw": data.hex()[:400], "unread": str(error)}


def list_trace(path, only=None):
    """The window packets of a recording of tools/oracle-1211, one line each."""
    with open(path, encoding="utf-8") as file:
        ticks = json.load(file)["ticks"]
    for tick in ticks:
        for packet in tick.get("packets", []):
            read = BY_NAME.get(packet["type"]) or SERVERBOUND.get(packet["type"])
            if not read or "wire" not in packet or (only and packet["type"] not in only):
                continue
            print(tick["tick"], packet["type"], json.dumps(decode(read, bytes.fromhex(packet["wire"]))))


if __name__ == "__main__":
    import sys

    list_trace(sys.argv[1], sys.argv[2:])
