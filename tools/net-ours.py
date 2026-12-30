#!/usr/bin/env python3
"""Runs our client once per scene of a net-fixture file under the display given."""
import json, os, subprocess, sys, time

client, scenes, out = sys.argv[1:4]


def xdo(*args):
    return subprocess.run(["xdotool", *args], capture_output=True, text=True).stdout.split()


for scene in json.load(open(scenes)):
    name = scene["name"]
    path = f"{out}/{name}.log"
    log = open(path, "w")
    env = dict(os.environ, RUST_LOG="info", MAKO_HW_DEFAULTS="0")
    address = scene.get("address", "localhost:25599")
    p = subprocess.Popen(
        [client, "--game-version", "1.21.11", "--connect", address, "--name", "MakoOracle", "--record-packets"],
        stdout=log, stderr=log, env=env,
    )
    started = time.time()
    built = window = None
    said = [step for step in scene.get("steps", []) if step.get("do") == "say"]
    presses = len(scene.get("presses", []))
    held, keys = set(), list(scene.get("input", []))
    pictures = 0
    limit = scene.get("end", 5000) / 1000 + 90
    while p.poll() is None and time.time() - started < limit:
        time.sleep(0.05)
        if window is None:
            found = xdo("search", "--name", "Mako Client")
            if found:
                window, seen = found[-1], time.time()
                xdo("windowfocus", window)
            continue
        if built is None and "game built in" in open(path, errors="replace").read():
            built = time.time()
            xdo("windowfocus", window)
        if presses and time.time() - seen > 4 + 2 * pictures and pictures < 4:
            subprocess.run(["import", "-window", "root", f"{out}/{name}-{pictures}.png"])
            pictures += 1
            xdo("mousemove", str(136 * 3), str(156 * 3))
            time.sleep(0.2)
            xdo("click", "1")
        while built and keys and time.time() - built > keys[0]["tick"] / 20:
            names = {"W": "w", "A": "a", "S": "s", "D": "d", "J": "space", "N": "shift"}
            now = {names[k] for k in keys.pop(0)["keys"]}
            for key in held - now:
                xdo("keyup", key)
            for key in now - held:
                xdo("keydown", key)
            held = now
        if built and said and time.time() - built > said[0]["tick"] / 20:
            text = said.pop(0)["text"]
            xdo("key", "t")
            time.sleep(0.3)
            xdo("type", "--delay", "4", text)
            time.sleep(0.2)
            xdo("key", "Return")
    if p.poll() is None:
        p.kill()
        print(name, "KILLED")
    print(name, p.returncode, flush=True)
