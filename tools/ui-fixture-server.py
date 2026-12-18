#!/usr/bin/env python3
"""Tiny offline-mode 1.8.9 server that sends the server UIs a client must draw.

It joins one client to a flat stone world and then sends a scoreboard sidebar,
teams, a below-name objective, a tab list with header and footer, a title, an
action bar, a wither boss bar and chat lines with click and hover events.

    python3 tools/ui-fixture-server.py [port] [--plain]

--plain only sends players, teams and the below-name objective, so name
tags and the third person view can be checked without the other overlays.

Then run: cargo run -p mako-client -- --connect 127.0.0.1:<port>
"""
import base64
import json
import socket
import struct
import sys
import threading
import time
import zlib

PROTOCOL = 47
HOST = "127.0.0.1"
PLAIN = "--plain" in sys.argv
MEASURE = "--measure" in sys.argv
STATS = "--stats" in sys.argv
# `--stats`: answer Client Status "request stats" (0x16, 1) with these statistics, for the Achievements and Statistics screens.
STATS_ENTRIES = [
    ("achievement.openInventory", 1), ("achievement.mineWood", 1), ("achievement.buildWorkBench", 1),
    ("achievement.buildPickaxe", 1), ("stat.playOneMinute", 12345), ("stat.walkOneCm", 28312),
    ("stat.sprintOneCm", 8240), ("stat.jump", 41), ("stat.mineBlock.minecraft.log", 22),
    ("stat.mineBlock.minecraft.stone", 90), ("stat.craftItem.minecraft.planks", 32),
    ("stat.useItem.minecraft.planks", 15), ("stat.craftItem.minecraft.stone_pickaxe", 3),
    ("stat.useItem.minecraft.stone_pickaxe", 129), ("stat.breakItem.minecraft.stone_pickaxe", 1),
    ("stat.killEntity.Zombie", 3), ("stat.entityKilledBy.Skeleton", 1),
]

# `--unlocked a,b,c`: the achievements (`openInventory`, `mineWood`, ...) the statistics say are unlocked instead of the four above; `none` for no achievement.
def _unlocked_option():
    for i, arg in enumerate(sys.argv):
        if arg == "--unlocked" and i + 1 < len(sys.argv):
            return [] if sys.argv[i + 1] == "none" else sys.argv[i + 1].split(",")
    return None


if _unlocked_option() is not None:
    STATS_ENTRIES = [e for e in STATS_ENTRIES if not e[0].startswith("achievement.")]
    STATS_ENTRIES = [("achievement." + name, 1) for name in _unlocked_option()] + STATS_ENTRIES

# `--stat-names FILE`: instead of the entries above, one craftItem, useItem, mineBlock and breakItem statistic of
# value 1 for every `name id` line of FILE. The real client keeps only the statistics that exist, so the cells of its
# Blocks and Items tabs show 1 where one exists and `-` where none does.
def _stat_names_option():
    for i, arg in enumerate(sys.argv):
        if arg == "--stat-names" and i + 1 < len(sys.argv):
            return [line.split()[0] for line in open(sys.argv[i + 1]) if line.strip()]
    return None


if _stat_names_option() is not None:
    STATS_ENTRIES = [
        (f"stat.{kind}.minecraft.{name}", 1)
        for name in _stat_names_option()
        for kind in ("craftItem", "useItem", "mineBlock", "breakItem")
    ]


def text_option(name, default):
    for i, arg in enumerate(sys.argv):
        if arg == name and i + 1 < len(sys.argv):
            return sys.argv[i + 1]
    return default


def option(name, default):
    for i, arg in enumerate(sys.argv):
        if arg == name and i + 1 < len(sys.argv):
            return float(sys.argv[i + 1])
    return default


LEVEL_TYPE = text_option("--level-type", "flat")
TITLE_AT = option("--title-at", 99999.0)
BAR_AT = option("--bar-at", 99999.0)
BOSS_AWAY_AT = option("--boss-away-at", 99999.0)
ARGS = [a for a in sys.argv[1:] if not a.startswith("--") and a.replace(".", "").isdigit()]
PORT = int(ARGS[0]) if ARGS else 25577


def varint(value):
    value &= 0xFFFFFFFF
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
    raw = text.encode("utf-8")
    return varint(len(raw)) + raw


def frame(packet_id, body=b""):
    inner = varint(packet_id) + body
    return varint(len(inner)) + inner


def read_varint(sock):
    value = shift = 0
    while True:
        chunk = sock.recv(1)
        if not chunk:
            raise ConnectionError("closed")
        byte = chunk[0]
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value
        shift += 7


def read_frame(sock):
    length = read_varint(sock)
    data = b""
    while len(data) < length:
        chunk = sock.recv(length - len(data))
        if not chunk:
            raise ConnectionError("closed")
        data += chunk
    return data


def uuid_bytes(n):
    return struct.pack(">QQ", 0, n)


def angle(degrees):
    return ((int(degrees * 256 / 360) + 128) % 256) - 128


def fixed(value):
    return struct.pack(">i", int(round(value * 32)))


def chat(component, position=0):
    return frame(0x02, string(json.dumps(component)) + struct.pack(">b", position))


def join_game():
    body = struct.pack(">iBbBB", 1, 0, 0, 0, 20) + string(LEVEL_TYPE) + b"\x00"
    return frame(0x01, body)


def position_look(x, y, z, yaw, pitch):
    return frame(0x08, struct.pack(">dddffb", x, y, z, yaw, pitch, 0))


def chunk(cx, cz):
    blocks = bytearray(8192)
    for y in range(0, 4):
        block = 1 if y < 3 else 2
        for z in range(16):
            for x in range(16):
                struct.pack_into("<H", blocks, ((y * 16 + z) * 16 + x) * 2, block << 4)
    data = bytes(blocks) + b"\x00" * 2048 + b"\xff" * 2048 + b"\x01" * 256
    body = struct.pack(">ii?H", cx, cz, True, 1) + varint(len(data)) + data
    return frame(0x21, body)


def player_list_add(entries):
    body = varint(0) + varint(len(entries))
    for uuid, name, gamemode, ping in entries:
        body += uuid_bytes(uuid) + string(name) + varint(0)
        body += varint(gamemode) + varint(ping) + b"\x00"
    return frame(0x38, body)


def spawn_player(entity_id, uuid, x, y, z, yaw):
    body = varint(entity_id) + uuid_bytes(uuid)
    body += fixed(x) + fixed(y) + fixed(z)
    body += struct.pack(">bbh", angle(yaw), 0, 0) + b"\x7f"
    return frame(0x0C, body)


def spawn_wither(entity_id, x, y, z, name, health):
    metadata = bytes([0x00, 0x20])
    metadata += bytes([0x66]) + struct.pack(">f", health)
    metadata += bytes([0x82]) + string(name)
    metadata += b"\x7f"
    body = varint(entity_id) + bytes([64])
    body += fixed(x) + fixed(y) + fixed(z)
    body += struct.pack(">bbbhhh", 0, 0, 0, 0, 0, 0) + metadata
    return frame(0x0F, body)


def objective(name, mode, display="", kind="integer"):
    body = string(name) + struct.pack(">b", mode)
    if mode in (0, 2):
        body += string(display) + string(kind)
    return frame(0x3B, body)


def score(owner, objective_name, value):
    return frame(0x3C, string(owner) + b"\x00" + string(objective_name) + varint(value))


def display(slot, name):
    return frame(0x3D, struct.pack(">b", slot) + string(name))


def team(name, display_name, prefix, suffix, players, color=-1, visibility="always", flags=3):
    body = string(name) + b"\x00" + string(display_name) + string(prefix) + string(suffix)
    body += struct.pack(">b", flags) + string(visibility) + struct.pack(">b", color)
    body += varint(len(players)) + b"".join(string(p) for p in players)
    return frame(0x3E, body)


def title(action, text=None, times=None):
    body = varint(action)
    if text is not None:
        body += string(json.dumps(text))
    if times is not None:
        body += struct.pack(">iii", *times)
    return frame(0x45, body)


def header_footer(header, footer):
    return frame(0x47, string(json.dumps(header)) + string(json.dumps(footer)))


def tab_players():
    pings = [12, 35, 60, 95, 140, 180, 240, 310, 420, 550, 650, 780, 920, 1100]
    entries = []
    for i in range(1, 31):
        name = f"Player{i:02d}"
        entries.append((100 + i, name, 0, pings[i % len(pings)]))
    entries.append((200, "Watcher", 3, 45))
    entries.append((201, "Alice", 0, 28))
    entries.append((202, "Bob", 0, 210))
    entries.append((203, "MakoDev", 1, 5))
    return entries


def server_icon():
    """The 64x64 favicon of the status answer: teal stripes in a light border (same as the client's `servers` scene)."""
    size = 64
    raw = b""
    for y in range(size):
        raw += b"\0"
        for x in range(size):
            if x < 2 or y < 2 or x >= size - 2 or y >= size - 2:
                raw += bytes([0xE0, 0xF7, 0xFA, 0xFF])
            elif (x + y) // 10 % 2 == 0:
                raw += bytes([0x2E, 0xC4, 0xB6, 0xFF])
            else:
                raw += bytes([0x0D, 0x1B, 0x2A, 0xFF])

    def chunk_of(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    png = b"\x89PNG\r\n\x1a\n" + chunk_of(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
    png += chunk_of(b"IDAT", zlib.compress(raw)) + chunk_of(b"IEND", b"")
    return "data:image/png;base64," + base64.b64encode(png).decode()


def serve_status(sock):
    """Server list ping: one status answer (version, players, MOTD, favicon), then echo the ping payload."""
    read_frame(sock)
    status = {
        "version": {"name": "1.8.9", "protocol": PROTOCOL},
        "players": {"max": 100, "online": 12},
        "description": {"text": "Mako practice and duels"},
        "favicon": server_icon(),
    }
    sock.sendall(frame(0x00, string(json.dumps(status))))
    sock.sendall(frame(0x01, read_frame(sock)[1:]))


def serve(sock):
    handshake = read_frame(sock)
    state = handshake[-1]
    if state == 1:
        serve_status(sock)
        return
    if state != 2:
        return
    read_frame(sock)
    sock.sendall(frame(0x02, string("00000000-0000-3000-8000-000000000001") + string("MakoDev")))
    sock.sendall(join_game())
    sock.sendall(frame(0x05, struct.pack(">q", 0)))
    sock.sendall(position_look(0.5, 4.0, 0.5, 0.0, 0.0))
    for cx in range(-4, 5):
        for cz in range(-4, 5):
            sock.sendall(chunk(cx, cz))

    stop = threading.Event()

    def drain():
        try:
            while not stop.is_set():
                packet = read_frame(sock)
                if STATS and packet[:2] == bytes([0x16, 1]):
                    body = varint(len(STATS_ENTRIES))
                    for name, value in STATS_ENTRIES:
                        body += string(name) + varint(value)
                    sock.sendall(frame(0x37, body))
        except (ConnectionError, OSError):
            stop.set()

    threading.Thread(target=drain, daemon=True).start()

    sock.sendall(player_list_add(tab_players()))
    sock.sendall(spawn_player(10, 201, 3.0, 4.0, 8.0, 200))
    sock.sendall(spawn_player(11, 202, -3.0, 4.0, 12.0, 160))
    if not PLAIN:
        sock.sendall(spawn_wither(12, 0.5, 4.0, 22.5, "§dMako Boss", 210.0))

    send_scene(sock, stop)


def send_measure(sock, stop):
    names = ["alpha", "Bravo", "charlie", "Delta", "echo", "Foxtrot", "golf", "Hotel", "india",
             "Juliet", "kilo", "Lima", "mike", "November", "oscar", "Papa", "quebec", "Romeo",
             "sierra", "Tango", "neg", "#hidden"]
    values = [5, 5, 5, 5, 3, 3, 9, 9, 1, 1, 1, 7, 7, 2, 2, 2, 8, 4, 6, 0, -5, 100]
    sock.sendall(objective("side", 0, "Measure"))
    sock.sendall(display(1, "side"))
    for owner, value in zip(names, values):
        sock.sendall(score(owner, "side", value))
    sock.sendall(objective("ping", 0, "ms"))
    sock.sendall(display(0, "ping"))
    for _, name, _, ping in tab_players():
        sock.sendall(score(name, "ping", ping))
    sock.sendall(header_footer({"text": "Header line"}, {"text": "Footer line"}))
    start = time.time()
    done = set()
    tick = 0
    while not stop.is_set():
        elapsed = time.time() - start
        if elapsed >= TITLE_AT and "title" not in done:
            done.add("title")
            sock.sendall(title(1, {"text": "Sub", "color": "red"}))
            sock.sendall(title(0, {"text": "Title", "color": "gold"}))
            print(f"title {int(time.time() * 1000)}", flush=True)
        if elapsed >= BOSS_AWAY_AT and "boss" not in done:
            done.add("boss")
            sock.sendall(frame(0x13, varint(1) + varint(12)))
            print(f"boss {int(time.time() * 1000)}", flush=True)
        if elapsed >= BAR_AT and "bar" not in done:
            done.add("bar")
            sock.sendall(chat({"text": "Action bar text"}, 2))
            print(f"bar {int(time.time() * 1000)}", flush=True)
        if elapsed >= tick + 1:
            sock.sendall(frame(0x00, varint(tick)))
            tick += 1
        time.sleep(0.02)


def send_scene(sock, stop):
    if MEASURE:
        send_teams(sock)
        send_measure(sock, stop)
        return
    if not PLAIN:
        send_overlays(sock)
    send_teams(sock)
    tick = 0
    while not stop.is_set():
        if not PLAIN:
            sock.sendall(chat({"text": "\u00a7a+25 coins \u00a77| \u00a7bMana 40/40"}, 2))
        sock.sendall(frame(0x00, varint(tick)))
        tick += 1
        time.sleep(1.0)


def send_teams(sock):
    sock.sendall(team("red", "Red", "§c[RED] ", "§r", ["Alice"], color=12))
    sock.sendall(team("blue", "Blue", "§9[BLU] ", "§r", ["Bob", "MakoDev"], color=9))
    sock.sendall(objective("hp", 0, "§c❤", "integer"))
    sock.sendall(display(2, "hp"))
    sock.sendall(score("Alice", "hp", 20))
    sock.sendall(score("Bob", "hp", 13))


def send_overlays(sock):
    sock.sendall(objective("side", 0, "§6§lMAKO NETWORK"))
    sock.sendall(display(1, "side"))
    lines = [
        ("§7play.example.net", 1),
        ("§r", 2),
        ("§aKills: §f12", 3),
        ("§cDeaths: §f4", 4),
        ("§bCoins: §f1,250", 5),
        ("§r§r", 6),
        ("§eRank: §aVIP", 7),
        ("Alice", 8),
        ("Bob", 9),
    ]
    for owner, value in lines:
        sock.sendall(score(owner, "side", value))
    sock.sendall(objective("ping", 0, "ms"))
    sock.sendall(display(0, "ping"))
    for uuid, name, _, ping in tab_players():
        sock.sendall(score(name, "ping", ping))

    sock.sendall(
        header_footer(
            {"text": "§6§lMAKO NETWORK\n§7play.example.net"},
            {"text": "§bEnjoying the server? §aVote for us!"},
        )
    )

    for i in range(30):
        sock.sendall(chat({"text": f"filler line {i}", "color": "gray"}))
    sock.sendall(chat({"translate": "chat.type.text", "with": ["Alice", "hello everyone"]}))
    sock.sendall(
        chat(
            [
                {"text": "Click to visit our website: ", "color": "yellow"},
                {
                    "text": "[website]",
                    "color": "aqua",
                    "clickEvent": {"action": "open_url", "value": "https://example.com"},
                    "hoverEvent": {
                        "action": "show_text",
                        "value": {"text": "Opens example.com\nin your browser", "color": "green"},
                    },
                },
                {"text": " or ", "color": "yellow"},
                {
                    "text": "[/spawn]",
                    "color": "gold",
                    "clickEvent": {"action": "run_command", "value": "/spawn"},
                    "hoverEvent": {"action": "show_text", "value": {"text": "Teleport to spawn"}},
                },
                {
                    "text": " [reply]",
                    "color": "green",
                    "clickEvent": {"action": "suggest_command", "value": "/msg Alice "},
                },
            ]
        )
    )
    sock.sendall(
        chat(
            {
                "text": "This is a very long server message that must wrap onto several lines "
                "of the chat window so the scrolling and wrapping can be checked by eye.",
                "color": "white",
            }
        )
    )
    time.sleep(1.0)
    sock.sendall(title(2, times=(10, 400, 20)))
    sock.sendall(title(1, {"text": "Fight for the crown", "color": "red"}))
    sock.sendall(title(0, {"text": "Round 1", "color": "gold"}))


def announce_lan():
    """`--lan [PORT]`: announce an open-to-LAN game ("My World") on the multicast group the clients listen to."""
    index = sys.argv.index("--lan")
    port = sys.argv[index + 1] if index + 1 < len(sys.argv) and sys.argv[index + 1].isdigit() else "25565"
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_UDP)
    sock.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_TTL, 1)
    sock.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_LOOP, 1)
    message = f"[MOTD]My World[/MOTD][AD]{port}[/AD]".encode()
    while True:
        sock.sendto(message, ("224.0.2.60", 4445))
        time.sleep(1.5)


def main():
    if "--lan" in sys.argv:
        threading.Thread(target=announce_lan, daemon=True).start()
    listener = socket.socket()
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind((HOST, PORT))
    listener.listen(4)
    print(f"ui fixture server on {HOST}:{PORT}", flush=True)

    def run(conn):
        try:
            serve(conn)
        except (ConnectionError, OSError) as error:
            print(f"connection ended: {error}", flush=True)
        finally:
            conn.close()

    # one thread per connection: a server list ping must be answered while a game is running
    while True:
        conn, _ = listener.accept()
        threading.Thread(target=run, args=(conn,), daemon=True).start()


if __name__ == "__main__":
    main()
