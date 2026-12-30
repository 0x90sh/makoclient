#!/usr/bin/env python3
"""Prints a packet recording of the client (docs/packet-recorder.md) as a list, one line per packet.

  python3 tools/recording-log.py <file>.makorec [--play N] [--names <reports/packets.json>]

A run of the same packet is one line with a count. --play is how many lines of the play state are shown
(default 200, 0 for all). The names of play packets come from the report that the server jar's data
generator writes (`java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports`).
"""
import argparse
import json
import struct
import zlib

STATES = ("play", "configuration", "login", "handshake")
# Protocol wiki, 1.21.11: server to client, then client to server, by id.
NAMES = {
    ("handshake", 1): ["intention"],
    ("login", 0): ["disconnect", "encryption request", "success", "set compression", "plugin request", "cookie request"],
    ("login", 1): ["start", "encryption response", "plugin response", "acknowledged", "cookie response"],
    ("configuration", 0): [
        "cookie request", "plugin message", "disconnect", "finish", "keep alive", "ping", "reset chat", "registry data",
        "remove resource pack", "add resource pack", "store cookie", "transfer", "feature flags", "update tags",
        "known packs", "report details", "server links", "clear dialog", "show dialog", "code of conduct",
    ],
    ("configuration", 1): [
        "client information", "cookie response", "plugin message", "finish acknowledged", "keep alive", "pong",
        "resource pack response", "known packs", "custom click", "code of conduct accepted",
    ],
}
MAX_PACKET = 8 << 20


def records(path):
    """(time, direction, state, content, payload) of each record; a cut file ends at the cut."""
    raw = open(path, "rb").read()
    version = {b"MAKOREC1": 1, b"MAKOREC2": 2, b"MAKOREC3": 3}.get(raw[:8])
    if version is None:
        raise SystemExit(f"{path} is not a Mako packet recording")
    data = zlib.decompressobj().decompress(raw[8:])
    protocol = struct.unpack_from("<i", data)[0]
    yield protocol
    at = 4
    while at + 9 <= len(data):
        if version == 1:
            time, length = struct.unpack_from("<II", data, at)
            kind = 0
            at += 8
        else:
            time, kind, length = struct.unpack_from("<IBI", data, at)
            at += 9
        if not 0 < length <= MAX_PACKET or at + length > len(data):
            return
        yield time, kind & 1, STATES[kind >> 1 & 3], kind >> 3, data[at : at + length]
        at += length


def var_int(data):
    value = shift = 0
    for i, byte in enumerate(data[:5]):
        value |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            return value, i + 1
    return -1, 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("file")
    parser.add_argument("--play", type=int, default=200)
    parser.add_argument("--names")
    args = parser.parse_args()
    names = dict(NAMES)
    if args.names:
        play = json.load(open(args.names))["play"]
        for direction, side in enumerate(("clientbound", "serverbound")):
            entries = sorted((entry["protocol_id"], name) for name, entry in play[side].items())
            names["play", direction] = [name.removeprefix("minecraft:") for _, name in entries]
    found = records(args.file)
    print(f"protocol {next(found)}")
    last, count, shown = None, 0, 0
    for time, direction, state, content, payload in found:
        if content == 2:
            what, text = None, f"-- {payload.decode('utf-8', 'replace')}"
        else:
            packet, start = var_int(payload)
            known = names.get((state, direction), [])
            name = known[packet] if 0 <= packet < len(known) else ""
            size = "content left out" if content == 1 else f"{len(payload) - start} bytes"
            what = (state, direction, packet)
            text = f"{'->' if direction else '<-'} {packet:#04x} {name} ({size})"
            if content == 0 and 0 < len(payload) - start <= 32:
                text += f" {payload[start:].hex()}"
        if what is not None and what == last:
            count += 1
            continue
        if count:
            print(f"{'':>10} ... {count} more")
        last, count = what, 0
        shown += state == "play"
        if args.play and shown > args.play:
            print("the rest of the play state is not shown (--play 0)")
            return
        print(f"{time:>7} ms {state[:13]:13} {text}")
    if count:
        print(f"{'':>10} ... {count} more")


if __name__ == "__main__":
    main()
