#!/usr/bin/env python3
"""Write a 1.8.9 servers.dat for the real client's server list screenshot (`-PshotScreen=multiplayer`).

    python3 tools/ui-servers-dat.py tools/oracle-189/run/servers.dat 25581

Two saved servers: "Local test server" is tools/ui-fixture-server.py (answers the list ping with a
favicon, MOTD and 12/100 players), "Practice" points at a port nothing listens on. Our side is
`mako-client --scene servers-compare`.
"""
import struct
import sys


def name(text):
    raw = text.encode()
    return struct.pack(">H", len(raw)) + raw


def string_tag(key, value):
    return b"\x08" + name(key) + name(value)


def main():
    out, port = sys.argv[1], int(sys.argv[2])
    servers = [("Local test server", f"127.0.0.1:{port}"), ("Practice", "127.0.0.1:25999")]
    body = b""
    for title, address in servers:
        body += string_tag("name", title) + string_tag("ip", address) + b"\x00"
    data = b"\x0a" + name("") + b"\x09" + name("servers") + b"\x0a" + struct.pack(">i", len(servers)) + body + b"\x00"
    with open(out, "wb") as f:
        f.write(data)


if __name__ == "__main__":
    main()
