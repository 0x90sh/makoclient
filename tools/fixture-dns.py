#!/usr/bin/env python3
"""Tiny DNS server for the SRV scenarios of tools/net-fixture-server.py: srv.mako.test has an SRV record to
host.mako.test:25599, two.mako.test and owt.mako.test have two records in opposite orders, all names are
127.0.0.1 but ptr.mako.test (127.0.0.2), the reverse names of 127.0.0.2 and 127.0.0.3 are ptr.mako.test and
lies.mako.test, every other question goes to the resolver given.

    sudo python3 -I tools/fixture-dns.py NAME_SERVER   (not one that asks this one)
"""
import socket
import struct
import sys
import threading

# (priority, port) of each SRV record, in the order of the answer.
SERVICES = {
    "_minecraft._tcp.srv.mako.test": [(0, 25599)],
    "_minecraft._tcp.two.mako.test": [(10, 25565), (0, 25599)],
    "_minecraft._tcp.owt.mako.test": [(0, 25599), (10, 25565)],
}
HOSTS = {name: "127.0.0.1" for name in ("srv", "two", "owt", "host", "lies")}
HOSTS = {f"{name}.mako.test": address for name, address in HOSTS.items()} | {"ptr.mako.test": "127.0.0.2"}
POINTERS = {"2.0.0.127.in-addr.arpa": "ptr.mako.test", "3.0.0.127.in-addr.arpa": "lies.mako.test"}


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


def forward(server, upstream, query, client):
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as other:
        other.settimeout(3)
        try:
            other.sendto(query, (upstream, 53))
            server.sendto(other.recv(4096), client)
        except OSError:
            pass


def main():
    upstream = sys.argv[1]
    server = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    server.bind(("127.0.0.1", 53))
    while True:
        query, client = server.recvfrom(4096)
        name, kind, asked = question(query)
        print(name, kind, flush=True)
        if name in SERVICES or name in POINTERS or name.endswith("mako.test"):
            data = []
            if kind == 33:
                data = [
                    struct.pack(">HHH", priority, 5, port) + name_bytes("host.mako.test")
                    for priority, port in SERVICES.get(name, [])
                ]
            elif kind == 1 and name in HOSTS:
                data = [socket.inet_aton(HOSTS[name])]
            elif kind == 12 and name in POINTERS:
                data = [name_bytes(POINTERS[name])]
            known = name in SERVICES or name in HOSTS or name in POINTERS
            head = query[:2] + struct.pack(">HHHHH", 0x8580 | (0 if known else 3), 1, len(data), 0, 0)
            answers = b"".join(b"\xc0\x0c" + struct.pack(">HHIH", kind, 1, 1, len(one)) + one for one in data)
            server.sendto(head + asked + answers, client)
            continue
        # On a thread, so that a slow answer does not hold up the names above.
        threading.Thread(target=forward, args=(server, upstream, query, client), daemon=True).start()


if __name__ == "__main__":
    main()
