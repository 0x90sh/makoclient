#!/usr/bin/env python3
"""Offline-mode 1.21.11 (protocol 774) server that only does login and configuration and pushes
a server resource pack that it serves itself. The real client (oracle-1211 in pack-server mode)
or our client connects once per scenario; the server logs every packet the client sends.

    python3 tools/pack-fixture-server.py --scenarios S.json --zip PACK.zip --out OUT.json \
        [--port 25599] [--http-port 0] [--connections N]

A scenario is {"name", "url": "pack"|"bad", "hash": "good"|"bad"|"none", "forced", "prompt",
"pop": null|"one"|"all", "timeout": seconds}. The nth connection runs the nth scenario. After the
push the server reads until the client has sent a final status (loaded, declined, failed
download, invalid URL, failed reload, discarded), optionally pops the pack, reads a little more,
and ends the connection with a disconnect. OUT.json holds, per scenario, every client packet
(milliseconds since the push, packet id, hex body) and the Resource Pack Response statuses.
"""
import argparse
import hashlib
import http.server
import json
import socket
import struct
import sys
import threading
import time

PROTOCOL = 774
FINAL = {0, 1, 2, 5, 6, 7}
PACK_ID = 0x6D616B6F5061636B  # "makoPack"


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


def frame(packet_id, body=b""):
    payload = varint(packet_id) + body
    return varint(len(payload)) + payload


def text_nbt(text):
    data = text.encode()
    return b"\x08" + struct.pack(">H", len(data)) + data


class Closed(Exception):
    pass


def read_exact(sock, count):
    buf = b""
    while len(buf) < count:
        chunk = sock.recv(count - len(buf))
        if not chunk:
            raise Closed()
        buf += chunk
    return buf


def read_varint(sock):
    value = 0
    for shift in range(0, 35, 7):
        byte = read_exact(sock, 1)[0]
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return value
    raise Closed()


def read_frame(sock):
    length = read_varint(sock)
    data = read_exact(sock, length)
    # packet id, body
    i = 0
    value = 0
    for shift in range(0, 35, 7):
        byte = data[i]
        i += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            break
    return value, data[i:]


def read_string(body, i):
    length = 0
    for shift in range(0, 35, 7):
        byte = body[i]
        i += 1
        length |= (byte & 0x7F) << shift
        if not byte & 0x80:
            break
    return body[i : i + length].decode(), i + length


def serve_http(zip_bytes, port):
    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path != "/pack.zip":
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", "application/zip")
            self.send_header("Content-Length", str(len(zip_bytes)))
            self.end_headers()
            self.wfile.write(zip_bytes)

        def log_message(self, *args):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_address[1]


def login(sock):
    """Handshake and login; returns when the client acknowledged the login (configuration)."""
    packet_id, body = read_frame(sock)
    if packet_id != 0:
        raise Closed()
    # protocol, host, port, intent
    value = 0
    i = 0
    for shift in range(0, 35, 7):
        byte = body[i]
        i += 1
        value |= (byte & 0x7F) << shift
        if not byte & 0x80:
            break
    _, i = read_string(body, i)
    i += 2
    intent = body[i]
    if intent == 1:
        read_frame(sock)  # status request
        status = json.dumps(
            {"version": {"name": "1.21.11", "protocol": PROTOCOL}, "players": {"max": 1, "online": 0},
             "description": "pack fixture"}
        )
        sock.sendall(frame(0, string(status)))
        packet_id, body = read_frame(sock)  # ping
        sock.sendall(frame(1, body))
        raise Closed()
    if value != PROTOCOL:
        raise Closed()
    packet_id, body = read_frame(sock)  # login start
    name, i = read_string(body, 0)
    uuid = body[i : i + 16]
    sock.sendall(frame(0x02, uuid + string(name) + varint(0)))
    while True:
        packet_id, _ = read_frame(sock)
        if packet_id == 0x03:  # login acknowledged
            return name


def run_scenario(sock, scenario, url, sha1, started):
    log = {"name": scenario["name"], "frames": [], "statuses": []}
    pack_url = url if scenario.get("url", "pack") == "pack" else "not a url"
    pack_hash = {"good": sha1, "bad": "0123456789abcdef0123456789abcdef01234567", "none": ""}[
        scenario.get("hash", "good")
    ]
    uuid = struct.pack(">QQ", PACK_ID, 1)
    body = uuid + string(pack_url) + string(pack_hash) + bytes([1 if scenario.get("forced") else 0])
    prompt = scenario.get("prompt")
    body += bytes([1]) + text_nbt(prompt) if prompt else bytes([0])
    t0 = time.monotonic()
    log["push"] = body.hex()
    sock.sendall(frame(0x09, body))

    def ms():
        return int((time.monotonic() - t0) * 1000)

    def read_until(deadline, stop_on_final):
        sock.settimeout(0.25)
        while time.monotonic() < deadline:
            try:
                packet_id, data = read_frame(sock)
            except socket.timeout:
                continue
            log["frames"].append({"ms": ms(), "id": packet_id, "hex": data.hex()})
            if packet_id == 0x06 and len(data) >= 17:
                status = data[16]
                log["statuses"].append({"ms": ms(), "uuid": data[:16].hex(), "status": status})
                if stop_on_final and status in FINAL:
                    return True
            elif packet_id == 0x04:  # keep alive from the client side is never sent; ignore
                pass
        return False

    try:
        final = read_until(t0 + scenario.get("timeout", 40), True)
        log["final"] = final
        if scenario.get("pop") and final:
            pop = bytes([1]) + uuid if scenario["pop"] == "one" else bytes([0])
            sock.sendall(frame(0x08, pop))
            read_until(time.monotonic() + scenario.get("settle", 3), False)
        sock.settimeout(5)
        sock.sendall(frame(0x02, text_nbt("pack fixture done")))
        read_until(time.monotonic() + 1.0, False)
    except (Closed, OSError, ConnectionError):
        log["closed_by_client"] = True
        log["final"] = log.get("final", False)
    return log


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--scenarios", required=True)
    parser.add_argument("--zip", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--port", type=int, default=25599)
    parser.add_argument("--http-port", type=int, default=0)
    args = parser.parse_args()
    scenarios = json.load(open(args.scenarios))
    zip_bytes = open(args.zip, "rb").read()
    sha1 = hashlib.sha1(zip_bytes).hexdigest()
    http_port = serve_http(zip_bytes, args.http_port)
    url = f"http://127.0.0.1:{http_port}/pack.zip"
    listener = socket.socket()
    listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    listener.bind(("127.0.0.1", args.port))
    listener.listen(4)
    print(f"pack fixture: listening on {args.port}, pack at {url} sha1 {sha1}", flush=True)
    results = []
    index = 0
    while index < len(scenarios):
        conn, _ = listener.accept()
        try:
            conn.settimeout(10)
            try:
                login(conn)
            except (Closed, OSError, IndexError):
                conn.close()
                continue
            log = run_scenario(conn, scenarios[index], url, sha1, time.monotonic())
            results.append(log)
            print(f"scenario {scenarios[index]['name']}: {[s['status'] for s in log['statuses']]}", flush=True)
            index += 1
            json.dump({"version": "1.21.11", "sha1": sha1, "scenarios": results}, open(args.out, "w"), indent=1)
        finally:
            conn.close()


if __name__ == "__main__":
    sys.exit(main())
