#!/usr/bin/env python3
"""Tiny DNS server for the SRV scenarios of tools/net-fixture-server.py: srv.mako.test has an SRV record to
host.mako.test:25599, both names are 127.0.0.1, every other question goes to the resolver given.

    sudo python3 -I tools/fixture-dns.py 127.0.0.53
"""
import socket
import struct
import sys

SERVICE = "_minecraft._tcp.srv.mako.test"
HOSTS = {"srv.mako.test", "host.mako.test"}


def name_bytes(name):
    return b"".join(bytes([len(part)]) + part.encode() for part in name.split(".")) + b"\x00"


def question(query):
    i = 12
    parts = []
    while query[i]:
        parts.append(query[i + 1 : i + 1 + query[i]].decode("ascii", "replace"))
        i += 1 + query[i]
    kind = struct.unpack(">H", query[i + 1 : i + 3])[0]
    return ".".join(parts).lower(), kind, query[12 : i + 5]


def main():
    upstream = sys.argv[1]
    server = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    server.bind(("127.0.0.1", 53))
    while True:
        query, client = server.recvfrom(4096)
        name, kind, asked = question(query)
        print(name, kind, flush=True)
        if name == SERVICE or name in HOSTS or name.endswith("mako.test"):
            data = None
            if name == SERVICE and kind == 33:
                data = struct.pack(">HHH", 0, 5, 25599) + name_bytes("host.mako.test")
            elif name in HOSTS and kind == 1:
                data = bytes([127, 0, 0, 1])
            known = name == SERVICE or name in HOSTS
            head = query[:2] + struct.pack(">HHHHH", 0x8580 | (0 if known else 3), 1, 1 if data else 0, 0, 0)
            answer = b"\xc0\x0c" + struct.pack(">HHIH", kind, 1, 1, len(data)) + data if data else b""
            server.sendto(head + asked + answer, client)
            continue
        forward = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        forward.settimeout(3)
        try:
            forward.sendto(query, (upstream, 53))
            server.sendto(forward.recv(4096), client)
        except OSError:
            pass
        finally:
            forward.close()


if __name__ == "__main__":
    main()
