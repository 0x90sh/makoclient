#!/usr/bin/env python3
"""Plays the "answers" of a net-fixture file with our client: one start per connection, GUI scale 2."""
import json, os, subprocess, sys, time

client, scenes, out = sys.argv[1:4]


def xdo(*args):
    subprocess.run(["xdotool", *map(str, args)], timeout=30)


def shot(name, size):
    subprocess.run(["import", "-window", "root", "-crop", f"{size[0]}x{size[1]}+0+0", "+repage", f"{out}/{name}.png"], timeout=60)


def move(x, y):
    xdo("mousemove", round(x * 2), round(y * 2))
    time.sleep(0.12)


KEYS = {258: "Tab", 257: "Return", 32: "space", 256: "Escape", 264: "Down", 265: "Up", 263: "Left", 262: "Right",
        266: "Prior", 267: "Next", 268: "Home", 269: "End"}


DOWN = {}
# Where the buttons of `config_late` are.
NAMED = {"Acknowledge": (134, 164), "Disconnect": (291, 164), "Go on": (213, 217)}


def act(answer, size):
    if "key" in answer:
        shift = "shift+" if answer.get("modifiers") == 1 else ""
        xdo("key", "--delay", 80, shift + KEYS[answer["key"]])
    elif "scroll" in answer:
        move(213, 120)
        n = answer["scroll"]
        # winit takes the press and the release of an artificial wheel button for one notch each.
        button = 5 if n > 0 else 4
        for _ in range(abs(n)):
            xdo("mouseup" if DOWN.get(button) else "mousedown", button)
            DOWN[button] = not DOWN.get(button)
            time.sleep(0.03)
    elif "drag" in answer:
        points = answer["drag"]
        move(*points[0])
        xdo("mousedown", 1)
        time.sleep(0.12)
        for point in points[1:]:
            move(*point)
        xdo("mouseup", 1)
    elif "press" in answer:
        if answer["press"] in NAMED:
            move(*NAMED[answer["press"]])
        else:
            y = 157 if answer["screen"] == "Confirm" else size[1] / 2 - 13
            move([134, 290][answer["press"]], y)
        xdo("click", 1)
    time.sleep(0.1)
    move(420, 5)


for n, scene in enumerate(json.load(open(scenes))):
    name = scene["name"]
    size = scene.get("window", [854, 480])
    log = open(f"{out}/{name}.log", "w")
    config = f"{os.environ['RUNNER_TEMP']}/config-{os.path.basename(out)}-{n}"
    os.makedirs(config)
    env = dict(os.environ, RUST_LOG="info", MAKO_CONFIG_DIR=config)
    p = subprocess.Popen([client, "--game-version", "1.21.11", "--connect", "127.0.0.1:25599", "--name", "MakoOracle"], stdout=log, stderr=log, env=env)
    window = ""
    started = time.time()
    while not window and p.poll() is None and time.time() - started < 60:
        window = subprocess.run(["xdotool", "search", "--name", "Mako Client"], capture_output=True, text=True).stdout.split("\n")[0].strip()
        time.sleep(0.1)
    if window:
        xdo("windowmove", window, 0, 0)
        xdo("windowsize", window, *size)
        xdo("windowfocus", window)
        move(420, 5)
        time.sleep(1.5)
        events = None
        if name == "conduct_keys":
            events = subprocess.Popen(["xinput", "test-xi2", "--root"], stdout=open(f"{out}/{name}.events", "w"))
        answers = scene.get("answers", [])
        if name.startswith("gap_"):
            for i in range(24):
                shot(f"{name}-{i:02}", size)
                time.sleep(0.25)
            answers = []
        if answers and answers[0]["screen"] == "Reconfig":
            for i in range(16):
                shot(f"{name}-{i:02}", size)
                if i == 9:
                    xdo("key", "--delay", 80, "Escape")
                time.sleep(0.4)
            answers = []
        for answer in answers:
            time.sleep(max(answer.get("after", 30) * 0.05 - 0.5, 0.1))
            if "shot" in answer:
                shot(answer["shot"], size)
            time.sleep(0.2)
            act(answer, size)
        time.sleep(1.0)
        shot(f"{name}-end", size)
        if events:
            events.kill()
    while p.poll() is None and time.time() - started < scene.get("end", 5000) / 1000 + 60:
        time.sleep(0.2)
    if p.poll() is None:
        p.kill()
        print(name, "KILLED")
    print(name, p.returncode, flush=True)
