#!/usr/bin/env python3
"""Stands in for Mojang's account services on this machine, for tests without an account.

The real game and its server ask other hosts when they are told to, with the Java properties
`minecraft.api.env=custom`, `minecraft.api.session.host`, `minecraft.api.services.host` and so on (documented by the
makers of such services, for example https://drasl.unmojang.org). Here they ask this: nobody signs in anywhere, no
request leaves the machine, and the players exist only here. Requests and answers follow the Minecraft Wiki ("Mojang
API", "Java Edition protocol/Encryption" and "Java Edition protocol/Packets", Player Session).

    python3 tools/account-fixture.py --port 25590 --log requests.json

A player is made up on its first request: whatever access token it sends is its own. `tools/net-fixture-server.py`
runs the same service inside its own process and writes the requests into its log.
"""
import argparse
import base64
import hashlib
import json
import os
import struct
import subprocess
import tempfile
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

ON = {"enabled": True}
ATTRIBUTES = {
    "privileges": {"onlineChat": ON, "multiplayerServer": ON, "multiplayerRealms": ON, "telemetry": {"enabled": False}},
    "profanityFilterPreferences": {"profanityFilterOn": False},
}


def openssl(*args, data=None):
    return subprocess.run(["openssl", *args], input=data, check=True, capture_output=True).stdout


class Key:
    """An RSA key of 2048 bits, made for this run only."""

    def __init__(self):
        self.path = os.path.join(tempfile.mkdtemp(), "key.pem")
        openssl("genrsa", "-out", self.path, "2048")
        self.public = openssl("rsa", "-in", self.path, "-pubout", "-outform", "DER")
        self.private = openssl("pkcs8", "-topk8", "-nocrypt", "-in", self.path, "-outform", "DER")

    def sign(self, digest, data):
        return openssl("dgst", f"-{digest}", "-sign", self.path, data=data)


def pem(label, der):
    text = base64.b64encode(der).decode()
    lines = "\n".join(text[i : i + 76] for i in range(0, len(text), 76))
    return f"-----BEGIN RSA {label} KEY-----\n{lines}\n-----END RSA {label} KEY-----\n"


def moment(seconds):
    return time.strftime("%Y-%m-%dT%H:%M:%S.000000Z", time.gmtime(seconds))


class Accounts:
    """The service. `refuse` maps a path to the [status, body] it answers instead, `heard` gets every request.
    `lifetime`: after how many seconds a chat key may be renewed and when it ends; every request gets a new key then."""

    def __init__(self, port, players=()):
        self.key = Key()
        self.requests = []
        self.heard = self.requests.append
        self.refuse = {}
        self.lifetime = None
        self.joined = {}
        self.keys = {}
        # Access token -> (name, uuid without dashes), for requests that name only the token.
        self.players = dict(players)
        self.server = ThreadingHTTPServer(("127.0.0.1", port), self.handler())
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def certificates(self, token):
        """A key pair for the player's chat. Its second signature covers the player, the end and the key."""
        player = self.players.get(token)
        if player is None:
            return 401, {"path": "/player/certificates", "error": "UNAUTHORIZED"}
        renew, end = self.lifetime or (36 * 3600, 48 * 3600)
        if token not in self.keys or self.lifetime:
            self.keys[token] = Key()
        key = self.keys[token]
        now = int(time.time())
        expires = now + end
        proof = uuid.UUID(player[1]).bytes + struct.pack(">q", expires * 1000) + key.public
        first = f"{expires * 1000}{pem('PUBLIC', key.public)}".encode()
        return 200, {
            "keyPair": {"privateKey": pem("PRIVATE", key.private), "publicKey": pem("PUBLIC", key.public)},
            "publicKeySignature": base64.b64encode(self.key.sign("sha1", first)).decode(),
            "publicKeySignatureV2": base64.b64encode(self.key.sign("sha1", proof)).decode(),
            "expiresAt": moment(expires),
            "refreshedAfter": moment(now + renew),
        }

    def answer(self, method, path, query, token, body):
        if path in self.refuse:
            return self.refuse[path]
        if path == "/session/minecraft/join" and method == "POST":
            player = str(body.get("selectedProfile", "")).replace("-", "")
            self.joined[body.get("serverId")] = player
            name = self.players.get(body.get("accessToken"), ("Player",))[0]
            self.players[body.get("accessToken")] = (name, player)
            return 204, None
        if path == "/session/minecraft/hasJoined":
            player = self.joined.get(query.get("serverId", [""])[0])
            if player is None:
                return 204, None
            return 200, {"id": player, "name": query.get("username", ["Player"])[0], "properties": []}
        if path == "/player/certificates" and method == "POST":
            return self.certificates(token)
        if path == "/publickeys":
            key = {"publicKey": base64.b64encode(self.key.public).decode()}
            return 200, {"profilePropertyKeys": [key], "playerCertificateKeys": [key]}
        if path == "/player/attributes":
            return 200, ATTRIBUTES
        if path == "/privacy/blocklist":
            return 200, {"blockedProfiles": []}
        return 404, {"path": path, "error": "NOT_FOUND"}

    def handler(self):
        accounts = self

        class Handler(BaseHTTPRequestHandler):
            def handle_request(self):
                url = urlparse(self.path)
                size = int(self.headers.get("Content-Length") or 0)
                raw = self.rfile.read(size)
                try:
                    body = json.loads(raw) if raw else {}
                except ValueError:
                    body = {}
                token = (self.headers.get("Authorization") or "").removeprefix("Bearer ")
                path = "/" + url.path.strip("/")
                status, reply = accounts.answer(self.command, path, parse_qs(url.query), token, body)
                accounts.heard(
                    {"method": self.command, "path": path, "query": url.query, "body": body,
                     "type": self.headers.get("Content-Type"), "authorized": bool(token), "status": status}
                )
                data = b"" if reply is None else json.dumps(reply).encode()
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            do_GET = do_POST = do_PUT = handle_request

            def log_message(self, *args):
                pass

        return Handler


def server_hash(server_id, secret, public_key):
    """What a client tells the session service, and the server asks it for."""
    digest = hashlib.sha1(server_id.encode() + secret + public_key).digest()
    number = int.from_bytes(digest, "big", signed=True)
    return f"{number:x}"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=25590)
    parser.add_argument("--player", action="append", default=[], help="token:name:uuid of a player known from the start")
    parser.add_argument("--log", required=True)
    args = parser.parse_args()
    players = {}
    for player in args.player:
        token, name, player_id = player.split(":")
        players[token] = (name, player_id.replace("-", ""))
    accounts = Accounts(args.port, players)
    print(f"account fixture: listening on {accounts.port}", flush=True)
    written = -1
    while True:
        time.sleep(0.5)
        if len(accounts.requests) != written:
            written = len(accounts.requests)
            with open(args.log, "w") as out:
                json.dump(accounts.requests, out, indent=1)


if __name__ == "__main__":
    main()
