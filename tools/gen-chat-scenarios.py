#!/usr/bin/env python3
"""Writes the chat type scenarios for the oracle (pack server mode, raw play packets) and for our
shot harness (`harness_chat_packets`, the same bytes) so both clients show the same lines.

    python3 tools/gen-chat-scenarios.py
"""
import itertools
import json
import os
import struct

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "mako-difftest", "scenarios")
SYSTEM_CHAT, PLAYER_CHAT, DISGUISED_CHAT, DELETE_CHAT = 0x77, 0x3F, 0x21, 0x1F
# Registry order of minecraft:chat_type in the real join (oracle run, join.json).
CHAT, EMOTE, MSG_IN, MSG_OUT, SAY, TEAM_IN, TEAM_OUT = range(7)


def varint(value):
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def string(text):
    data = text.encode()
    return varint(len(data)) + data


def nbt_payload(value):
    """(tag id, payload bytes) of a JSON value as NBT."""
    if isinstance(value, str):
        data = value.encode()
        return 8, struct.pack(">H", len(data)) + data
    if isinstance(value, bool):
        return 1, bytes([1 if value else 0])
    if isinstance(value, int):
        return 3, struct.pack(">i", value)
    if isinstance(value, list):
        items = [nbt_payload(v) for v in value]
        tag = items[0][0] if items else 0
        return 9, bytes([tag]) + struct.pack(">i", len(items)) + b"".join(p for _, p in items)
    out = b""
    for key, item in value.items():
        tag, payload = nbt_payload(item)
        name = key.encode()
        out += bytes([tag]) + struct.pack(">H", len(name)) + name + payload
    return 10, out + b"\x00"


def nbt(value):
    """A network NBT root (no name) for a text component."""
    tag, payload = nbt_payload(value)
    return bytes([tag]) + payload


def system(component):
    return SYSTEM_CHAT, nbt(component) + b"\x00"


def player(index, chat_type, sender, message, target=None, signature=None):
    # One sender: the real client numbers a sender's messages and refuses a gap.
    uuid = struct.pack(">QQ", 0x6D616B6F43686174, 1)
    body = varint(index) + uuid + varint(index)
    body += (b"\x01" + signature) if signature else b"\x00"
    body += string(message)
    body += struct.pack(">qq", 1_700_000_000_000 + index, 0) + varint(0) + b"\x00" + varint(0)
    body += varint(chat_type + 1) + nbt({"text": sender})
    body += b"\x01" + nbt({"text": target}) if target else b"\x00"
    return PLAYER_CHAT, body


def roster():
    """Player Info Update adding Alice (no profile key, so her chat is unsigned)."""
    uuid = struct.pack(">QQ", 0x6D616B6F43686174, 1)
    return 0x44, b"\x01" + varint(1) + uuid + string("Alice") + varint(0)


def disguised(message, chat_type, name, target=None):
    body = nbt(message) + varint(chat_type + 1) + nbt({"text": name})
    body += b"\x01" + nbt({"text": target}) if target else b"\x00"
    return DISGUISED_CHAT, body


LONG = (
    "This line is long enough that it has to wrap onto a second and a third row of the chat "
    "window so the wrapping width and the row spacing can be measured against the real client."
)
def messages(n=None):
    n = n or iter(range(100))
    return [
    system({"text": "Server message in yellow", "color": "yellow"}),
    player(next(n), CHAT, "Alice", "hello everyone"),
    player(next(n), SAY, "Alice", "attention please"),
    player(next(n), MSG_IN, "Alice", "psst, secret", "Bob"),
    player(next(n), MSG_OUT, "Alice", "psst, secret", "Bob"),
    player(next(n), EMOTE, "Alice", "waves at you"),
    player(next(n), TEAM_IN, "Alice", "team plan", "Red"),
    player(next(n), TEAM_OUT, "Alice", "team plan", "Red"),
    disguised({"text": "hi from a disguise"}, CHAT, "Steve"),
    system({"text": LONG}),
    player(next(n), CHAT, "Alice", LONG),
    ]


MESSAGES = messages()

def raw(packet):
    return packet[0], packet[1].hex()


def pack_scenario(name, messages, steps, end, end_ticks, gap=120, first=800, enforce=True):
    script = [
        {"at": first + gap * i, "kind": "raw", "id": pid, "hex": data}
        for i, (pid, data) in enumerate(map(raw, messages))
    ]
    return {"name": name, "stage": "play", "config": [], "enforce_secure_chat": enforce, "script": script, "steps": steps, "end": end, "end_ticks": end_ticks}


def warm(name):
    return {"name": name, "stage": "play", "config": [], "script": [], "steps": [], "end": 20000, "end_ticks": 170}

def with_roster(messages):
    return [roster()] + list(messages)


def enforce_off():
    """The same chat with the server saying it does not enforce secure chat."""
    sig = bytes((7 * i + 3) % 256 for i in range(256))
    out = [
        warm("warmup"),
        pack_scenario(
            "off_types",
            with_roster(MESSAGES),
            [
                {"tick": 150, "do": "shot", "name": "off_closed"},
                {"tick": 156, "do": "open", "screen": "chat"},
                {"tick": 166, "do": "shot", "name": "off_open"},
            ],
            end=12000,
            end_ticks=185,
            enforce=False,
        ),
        pack_scenario(
            "on_types",
            with_roster(MESSAGES),
            [
                {"tick": 150, "do": "shot", "name": "on_closed"},
                {"tick": 156, "do": "open", "screen": "chat"},
                {"tick": 166, "do": "shot", "name": "on_open"},
            ],
            end=12000,
            end_ticks=185,
        ),
        # The first message of a sender has index 5, not 0.
        pack_scenario(
            "off_gap",
            with_roster([player(5, CHAT, "Alice", "index five first")]),
            [{"tick": 60, "do": "shot", "name": "off_gap"}],
            end=15000,
            end_ticks=80,
            first=200,
            enforce=False,
        ),
        # A message with a (made up) signature, then Delete Chat with that signature.
        pack_scenario(
            "off_delete",
            with_roster([
                player(0, CHAT, "Alice", "keep me"),
                player(1, CHAT, "Alice", "delete me", signature=sig),
                (DELETE_CHAT, varint(0) + sig),
            ]),
            [
                {"tick": 40, "do": "shot", "name": "off_delete_before"},
                {"tick": 70, "do": "shot", "name": "off_delete_after"},
            ],
            end=15000,
            end_ticks=90,
            first=200,
            gap=1500,
            enforce=False,
        ),
        pack_scenario(
            "off_delete_unsigned",
            with_roster([
                player(0, CHAT, "Alice", "keep me"),
                (DELETE_CHAT, varint(0) + sig),
            ]),
            [{"tick": 70, "do": "shot", "name": "off_delete_unsigned"}],
            end=15000,
            end_ticks=90,
            first=200,
            gap=1500,
            enforce=False,
        ),
    ]
    os.makedirs(os.path.join(ROOT, "1.21.11-chat-enforce"), exist_ok=True)
    json.dump(out, open(os.path.join(ROOT, "1.21.11-chat-enforce", "scenarios.json"), "w"), indent=1)


def main():
    types = [
        warm("warmup"),
        pack_scenario(
            "chat_types",
            MESSAGES,
            [
                {"tick": 150, "do": "probe", "name": "chat"},
                {"tick": 152, "do": "shot", "name": "chat_closed"},
                {"tick": 156, "do": "open", "screen": "chat"},
                {"tick": 166, "do": "shot", "name": "chat_open"},
            ],
            end=12000,
            end_ticks=185,
        ),
        warm("warmup2"),
    ]
    # One line, then shots from age ~140 to past the 200 tick lifetime (message arrives about
    # tick 25 to 30 after the world appears).
    fade_ticks = [60, 170, 205, 211, 217, 223, 229, 235, 250]
    types.append(
        pack_scenario(
            "chat_fade",
            [system({"text": "Fade probe line"})],
            [{"tick": t, "do": "shot", "name": f"fade_{t}"} for t in fade_ticks],
            end=20000,
            end_ticks=fade_ticks[-1] + 20,
            first=200,
        )
    )
    # Each message alone, so a packet the real client refuses names itself.
    names = ["system", "chat", "say", "msg_in", "msg_out", "emote", "team_in", "team_out", "disguised", "long_system", "long_player"]
    for name, message in zip(names, messages(itertools.repeat(0))):
        types.append(
            pack_scenario(
                "one_" + name,
                [message],
                [{"tick": 60, "do": "shot", "name": "one_" + name}],
                end=15000,
                end_ticks=80,
                first=200,
            )
        )
    json.dump(types, open(os.path.join(ROOT, "1.21.11-chat-types", "scenarios.json"), "w"), indent=1)

    packets = [{"id": pid, "wire": data} for pid, data in map(raw, MESSAGES)]
    shot = {
        "name": "chat_types_ours",
        "start": {"x": 0.5, "y": 4.0, "z": 0.5, "yaw": 0.0, "pitch": 0.0},
        "blocks": [{"from": [-6, 3, -6], "to": [6, 3, 12], "state": "minecraft:stone"}],
        "events": [{"tick": 0, "harness_chat_packets": packets}],
        "steps": [
            {"ticks": 20, "keys": "", "screenshot": "chat_closed"},
            {"ticks": 4, "keys": "", "chat": True},
            {"ticks": 10, "keys": "", "chat": True, "screenshot": "chat_open"},
        ],
    }
    json.dump(shot, open(os.path.join(ROOT, "1.21.11-shots-chat-types", "90_chat_types.json"), "w"), indent=1)

    enforce_off()


if __name__ == "__main__":
    main()
