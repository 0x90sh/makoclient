#!/usr/bin/env python3
"""Runs our client once per scene of a net-fixture file under the display given, with screenshots."""
import json, os, subprocess, sys, time
client, scenes, out = sys.argv[1:4]
os.makedirs(out, exist_ok=True)
port = "25599"
for scene in json.load(open(scenes)):
    if scene.get("stage") == "list":
        continue
    name = scene["name"]
    log = open(f"{out}/{name}.log", "w")
    env = dict(os.environ, RUST_LOG="info")
    p = subprocess.Popen([client, "--game-version", "1.21.11", "--connect", scene.get("address", f"127.0.0.1:{port}"), "--name", "MakoOracle"], stdout=log, stderr=log, env=env)
    started = time.time()
    seen = None
    n = 0
    clicked = False
    many = name.startswith("state_") or name == "transfer_waits"
    shots = scene.get("click") or "late" in scene or name in ("connect_held",) or many
    while p.poll() is None and time.time() - started < scene.get("end", 5000) / 1000 + 90:
        if not shots:
            time.sleep(0.2)
            continue
        if seen is None:
            r = subprocess.run(["xdotool", "search", "--name", "Mako Client"], capture_output=True, text=True)
            if r.stdout.strip():
                seen = time.time()
            time.sleep(0.2)
            continue
        age = time.time() - seen
        late = scene.get("late", 0)
        if age > late + 1.5 + n * 1.0 and n < (14 if many else 6):
            subprocess.run(["import", "-window", "root", f"{out}/{name}-{n}.png"])
            n += 1
            if n == 3 and scene.get("click") and scene["click"][1] is not None and not clicked:
                clicked = True
                x, y = (int(v * 3) for v in scene["click"])
                subprocess.run(["xdotool", "mousemove", str(x), str(y)])
                time.sleep(0.2)
                subprocess.run(["import", "-window", "root", f"{out}/{name}-hover.png"])
                subprocess.run(["xdotool", "click", "1"])
        time.sleep(0.1)
    if p.poll() is None:
        p.kill()
        print(name, "KILLED")
    print(name, p.returncode, flush=True)
