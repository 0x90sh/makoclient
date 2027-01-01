#!/usr/bin/env python3
"""Plays with others in a 1.21.11 world that is open to the network until its owner leaves it: two guests hit each
other, go to bed one after the other, and write down what they get when the world closes.

The host is the real client (tools/oracle-1211 with the scene in scenarios/1.21.11-lan-guests-ends), which leaves with
the button of the game menu. The account services are tools/account-fixture.py, inside this program: nobody signs in
anywhere, and the guests exist only here.

    python3 tools/lan-ends.py --port 25571 --accounts 25590 --out ends.json

Written from the Minecraft Wiki ("Java Edition protocol/Packets").
"""
import argparse
import importlib.util
import json
import os
import struct
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SPEC = importlib.util.spec_from_file_location("lan_looks", os.path.join(HERE, "lan-looks.py"))
looks = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(looks)
chat, lan = looks.chat, looks.lan
# Health, combat, particles, action bar, waypoints: what the other recordings of guests leave out.
MORE = {0x2E: "particles", 0x42: "combat_kill", 0x55: "action_bar", 0x66: "health", 0x88: "waypoint", 0x05: "cracks"}


class Player(looks.Player):
    def packet(self, guest, packet_id, body):
        if guest.state == "play" and packet_id in MORE:
            self.write(MORE[packet_id], id=packet_id, body=body.hex())
        super().packet(guest, packet_id, body)
        if guest.state == "play" and packet_id == 0x30:
            self.send(0x2B, b"")


def bed(x, y, z):
    return struct.pack(">Q", (x & 0x3FFFFFF) << 38 | (z & 0x3FFFFFF) << 12 | (y & 0xFFF))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=25571)
    parser.add_argument("--accounts", type=int, default=25590)
    parser.add_argument("--out", required=True)
    parser.add_argument("--wait", type=int, default=1500, help="how long to wait for the host, in seconds")
    args = parser.parse_args()
    room = chat.Room(args.port, args.accounts)
    room.kind = 155
    print("lan ends: waiting for the host", flush=True)
    if not lan.wait_for_host(args.port, args.wait):
        sys.exit("lan ends: no host")
    time.sleep(1)
    room.began = time.monotonic()
    alice, bob = Player(room, "Alice"), Player(room, "Bob")
    try:
        for name, place in (("Alice", "0.5 4 4.5 0 0"), ("Bob", "0.5 4 6.5 180 0")):
            alice.run(f"gamemode survival {name}", wait=0.1)
            alice.run(f"tp {name} {place}", wait=0.3)
        time.sleep(1)
        attack = lan.varint(bob.log["entity"]) + b"\x01\x00"
        for number in range(3):
            alice.act(f"hit {number}", (0x19, attack), looks.swing(0), wait=1.2)
        alice.run("time set midnight", wait=0.3)
        for bot, x in ((alice, 3), (bob, 5)):
            alice.run(f"tp {bot.name} {x}.5 4 2.5", wait=0.5)
            use = lan.varint(0) + bed(x, 4, 4) + lan.varint(1) + struct.pack(">fff", 0.5, 0.5, 0.5) + b"\x00\x00"
            bot.act("go to bed", (0x3F, use + bot.next()), wait=1.5)
        for bot in (alice, bob):
            bot.act("get up", bot.order(looks.LEAVE_BED), wait=1)
        alice.run("time set noon", wait=0.3)
        alice.write("act", name="waits for the end", packets=[])
    except Exception as error:
        alice.write("part_failed", error=repr(error))

    def write():
        room.result["requests"] = []
        with open(args.out, "w") as out:
            json.dump(room.result, out, indent=1)

    # The game may end before the connections do.
    while not (alice.gone.is_set() and bob.gone.is_set()):
        write()
        time.sleep(0.5)
    write()
    print(f"lan ends: the last guest is out after {room.now()} ms", flush=True)


if __name__ == "__main__":
    main()
