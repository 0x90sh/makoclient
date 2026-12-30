#!/usr/bin/env python3
"""Recording only: a second guest without an account, who answers when the host asks for it."""
import importlib.util
import json
import pathlib
import sys
import time

here = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("lan_chat", here / "lan-chat.py")
chat = importlib.util.module_from_spec(spec)
spec.loader.exec_module(chat)
if not chat.lan.wait_for_host(25599, 1500):
    sys.exit("no host")
room = chat.Room(25599, 25591)
room.began = time.monotonic()
carol = chat.Talker(room, "Carol")
if room.wait_for(carol, "your turn", 1500):
    time.sleep(0.5)
    carol.say("hello from Carol")
    time.sleep(0.3)
    carol.command("me waves")
    time.sleep(0.3)
    carol.command("msg MakoOracle psst from Carol", [("message", "psst from Carol")])
    room.wait_for(carol, "goodbye", 120)
carol.leave()
with open(sys.argv[1], "w") as out:
    json.dump(room.result, out, indent=1)
