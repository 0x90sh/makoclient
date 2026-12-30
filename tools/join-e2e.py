#!/usr/bin/env python3
"""Direct joins (--connect) from start to end on a virtual screen, against tools/net-fixture-server.py.

    join-e2e.py <out folder> <dev client> [<release client>]

Every scene starts the client, takes pictures of the screen, presses what a player would press and notes how the
process ended. Runs inside Xvfb at 1280x720 with a 3x interface."""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time

OUT, DEV = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
RELEASE = os.path.abspath(sys.argv[3]) if len(sys.argv) > 3 else None
GAME = os.path.expanduser("~/.minecraft")
MODERN = ["--game-version", "1.21.11"]
GL = ["--prefer-backend", "gl"]
RESULTS = []
PORT = [25600]
# Interface pixels of a 1280x720 window at scale 3.
QUIT_GAME = (213, 174)
BACK = (213, 160)
RECONNECT = (213, 136)


def windows():
    return subprocess.run(["xdotool", "search", "--name", "Mako"], capture_output=True, text=True).stdout.split()


def ask_to_close(window):
    """What the cross of a window sends. There is no window manager here to do it."""
    from Xlib import X, display, protocol

    screen = display.Display()
    target = screen.create_resource_object("window", int(window))
    data = (32, [screen.intern_atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0])
    target.send_event(protocol.event.ClientMessage(window=target, client_type=screen.intern_atom("WM_PROTOCOLS"), data=data))
    screen.sync()
    screen.close()


def string(text):
    data = text.encode()
    return bytes([len(data)]) + data


class Scene:
    def __init__(self, name, options="guiScale:3\nfov:70\nmaxFps:60\nrenderDistance:4\npauseOnLostFocus:false\n"
                 "makoModernGuiScale:3\nmakoModernRenderDistance:4\n", mods=None):
        self.name = name
        self.dir = os.path.join(OUT, name)
        self.config = os.path.join(self.dir, "config")
        os.makedirs(os.path.join(self.config, "mods"))
        self.options = os.path.join(self.config, "options.txt")
        with open(self.options, "w") as file:
            file.write(options)
        if mods:
            with open(os.path.join(self.config, "mods", "offline-Steve.json"), "w") as file:
                json.dump(mods, file)
        self.result = {"scene": name}
        self.server = None
        self.shots = 0

    def serve(self, spec):
        PORT[0] += 1
        path = os.path.join(self.dir, "server-scene.json")
        with open(path, "w") as file:
            json.dump(spec if isinstance(spec, list) else [{"name": self.name, **spec}], file)
        log = open(os.path.join(self.dir, "server.log"), "w")
        self.server = subprocess.Popen(
            [sys.executable, "tools/net-fixture-server.py", "--scenarios", path, "--out",
             os.path.join(self.dir, "server.json"), "--port", str(PORT[0])], stdout=log, stderr=log)
        time.sleep(2)
        return f"127.0.0.1:{PORT[0]}"

    def start(self, *args, client=DEV, game=GAME, stdin=None):
        self.log = open(os.path.join(self.dir, "client.log"), "w")
        env = {**os.environ, "MAKO_CONFIG_DIR": self.config, "MAKO_MINECRAFT_DIR": game,
               "MAKO_WINDOW_SIZE": "1280x720", "MAKO_HW_DEFAULTS": "0"}
        self.began = time.monotonic()
        self.process = subprocess.Popen([client, "--name", "Steve", *args], env=env, stdout=self.log, stderr=self.log,
                                        stdin=subprocess.PIPE)
        if stdin:
            self.process.stdin.write(stdin.encode())
            self.process.stdin.flush()

    def text(self):
        with open(os.path.join(self.dir, "client.log"), errors="replace") as file:
            return file.read()

    def wait_for(self, *texts, seconds=90):
        """Waits for one of the texts in the client's log, or for its end."""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if any(text in self.text() for text in texts):
                return True
            if self.process.poll() is not None:
                return False
            time.sleep(0.2)
        return False

    def runs(self):
        return self.process.poll() is None

    def shot(self, label):
        if not self.runs():
            return
        self.shots += 1
        subprocess.run(["import", "-window", "root", os.path.join(self.dir, f"{self.shots}-{label}.png")], check=False)

    def focus(self):
        for window in windows():
            subprocess.run(["xdotool", "windowfocus", "--sync", window], check=False)
        time.sleep(0.5)

    def click(self, place):
        self.focus()
        x, y = (round(value * 3) for value in place)
        subprocess.run(["xdotool", "mousemove", str(x), str(y)], check=False)
        time.sleep(0.4)
        subprocess.run(["xdotool", "click", "1"], check=False)
        time.sleep(1.5)

    def key(self, name):
        self.focus()
        subprocess.run(["xdotool", "key", name], check=False)
        time.sleep(1.5)

    def close(self):
        """Closes the window as its cross does, and waits for the client to end by itself."""
        if self.runs():
            self.result["alive_before_close"] = True
            for window in windows():
                try:
                    ask_to_close(window)
                except Exception as error:
                    self.result["close_error"] = repr(error)
        else:
            self.result["alive_before_close"] = False
        self.end()

    def end(self, seconds=30):
        try:
            self.result["exit"] = self.process.wait(seconds)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.result["exit"] = "killed"
        self.result["seconds"] = round(time.monotonic() - self.began, 1)
        if self.server:
            self.server.terminate()
        lines = [line for line in self.text().splitlines()
                 if "disconnected:" in line or "start failed" in line or "Error" in line or "connection failed" in line]
        self.result["said"] = lines[-3:]
        RESULTS.append(self.result)
        print(json.dumps(self.result), flush=True)

    def digest(self):
        with open(self.options, "rb") as file:
            return hashlib.sha1(file.read()).hexdigest()


def settle(scene, label, seconds=4):
    time.sleep(seconds)
    scene.shot(label)


LONG = ("You are banned from this server!\n\nReason: Unfair Advantage, and a text that is a good deal longer than "
        "one line of the screen, as the big servers write them.\nExpires in: 29d 23h 59m\nBan ID: #A1B2C3")
JOIN = {"floor": True, "chunks": [[x, z] for x in range(-1, 2) for z in range(-1, 2)], "end": 90000}


def unreachable(name, version, game=GAME):
    scene = Scene(name)
    scene.start(*version, "--connect", "127.0.0.1:1", game=game)
    scene.wait_for("start failed", "the join failed", "connection failed", seconds=60)
    settle(scene, "reason")
    if game == GAME:
        scene.click(BACK)
        scene.shot("after-back")
    scene.close()


def kick(name, game=GAME, text="You are banned from this server. Reason: a test of the direct join", args=()):
    scene = Scene(name)
    address = scene.serve({**JOIN, "script": [{"at": 9000, "kind": "disconnect", "text": text}], "end": 9100})
    scene.start(*MODERN, "--connect", address, *args, game=game)
    scene.wait_for("disconnected:")
    settle(scene, "reason")
    if game == GAME:
        scene.click(BACK)
        scene.shot("after-back")
    scene.close()


def refused(name):
    scene = Scene(name)
    reason = json.dumps({"text": "You are not white-listed on this server!"})
    address = scene.serve({"login": [{"kind": "raw", "id": 0, "hex": string(reason).hex(), "quiet": 1}]})
    scene.start(*MODERN, "--connect", address)
    scene.wait_for("start failed", seconds=60)
    settle(scene, "reason")
    scene.close()


def in_game(scene, *args, **how):
    address = scene.serve(JOIN)
    scene.start(*MODERN, "--connect", address, *args, **how)
    # The world is in once the server has the position packet; the picture shows it.
    time.sleep(35)


def by_choice(run):
    """Without WGPU_BACKEND, so that only the launcher's flags decide."""
    def scene(name):
        asked = os.environ.pop("WGPU_BACKEND", None)
        try:
            run(name)
        finally:
            if asked:
                os.environ["WGPU_BACKEND"] = asked
    return scene


def disconnect(name, game=GAME, args=()):
    scene = Scene(name)
    in_game(scene, *args, game=game)
    scene.shot("in-game")
    scene.key("Escape")
    scene.shot("pause")
    scene.click(QUIT_GAME)
    settle(scene, "after-disconnect", 6)
    scene.close()


def again(name):
    """Kicked, Reconnect, Disconnect: the second join is one from the title screen."""
    scene = Scene(name)
    first = {"name": "first", **JOIN, "script": [{"at": 6000, "kind": "disconnect", "text": "Restarting"}], "end": 6100}
    address = scene.serve([first, {"name": "second", **JOIN}])
    scene.start(*MODERN, "--connect", address)
    scene.wait_for("disconnected:")
    settle(scene, "kicked")
    scene.click(RECONNECT)
    settle(scene, "joined-again", 20)
    scene.key("Escape")
    scene.click(QUIT_GAME)
    settle(scene, "after-disconnect", 6)
    scene.close()


def vsync_off(name):
    """VSync off from the launcher, also after the options were applied again."""
    scene = Scene(name)
    in_game(scene, "--no-vsync")
    scene.key("F11")
    scene.key("F11")
    scene.shot("in-game")
    scene.close()
    note_graphics(scene)


def opengl(name, *args):
    """The graphics API from the launcher. Without a server the client stays on its first screen."""
    scene = Scene(name)
    asked = os.environ.pop("WGPU_BACKEND", None)
    scene.start(*args, "--prefer-backend", "gl")
    settle(scene, "started", 8)
    scene.close()
    if asked:
        os.environ["WGPU_BACKEND"] = asked
    note_graphics(scene)


def note_graphics(scene):
    words = ("present mode", "graphics adapter", "OpenGL cannot", "libEGL", "panicked", "label =", "error in Shader")
    lines = [line.split("] ", 1)[-1] for line in scene.text().splitlines() if any(word in line for word in words)]
    scene.result["graphics"] = lines
    print(json.dumps(scene.result), flush=True)


def safe_mode(name, *args):
    shown = ("fps", "keystrokes", "coordinates")
    mods = {"version": 1, "mods": {mod: {"enabled": True} for mod in shown}}
    options = ("guiScale:3\nfov:70\nmaxFps:40\nrenderDistance:3\npauseOnLostFocus:false\nmakoModernGuiScale:3\n"
               "makoModernRenderDistance:3\nimprovedTransparency:true\n")
    scene = Scene(name, options, mods)
    before = scene.digest()
    in_game(scene, *args)
    scene.shot("in-game")
    # F11 changes the options, so the game writes them.
    scene.key("F11")
    scene.key("F11")
    scene.key("Escape")
    scene.click(QUIT_GAME)
    settle(scene, "after-disconnect", 6)
    scene.close()
    scene.result["options_unchanged"] = scene.digest() == before
    scene.result["files"] = sorted(os.listdir(scene.config))
    print(json.dumps(scene.result), flush=True)


def title_options(name, *args):
    """A direct join, back to the title screen, its options, then a join by address: the change made in the options
    counts there, and in safe mode the player's own file and mods stay out of it."""
    mods = {"version": 1, "mods": {mod: {"enabled": True} for mod in ("fps", "keystrokes", "coordinates")}}
    options = ("guiScale:3\nfov:70\nmaxFps:40\nrenderDistance:3\npauseOnLostFocus:false\nmakoModernGuiScale:3\n"
               "makoModernRenderDistance:3\nimprovedTransparency:true\n")
    scene = Scene(name, options, mods)
    before = scene.digest()
    address = scene.serve([{"name": "first", **JOIN}, {"name": "second", **JOIN}])
    scene.start(*MODERN, "--connect", address, *args)
    time.sleep(35)
    scene.key("Escape")
    scene.click(QUIT_GAME)
    settle(scene, "title", 6)
    scene.click((213, 158))
    scene.click((213, 158))
    scene.shot("title-clear")
    scene.click((224, 217))
    settle(scene, "title-options", 6)
    scene.click((200, 39))
    scene.shot("fov-changed")
    scene.key("Escape")
    settle(scene, "title-again", 6)
    scene.click((213, 139))
    scene.shot("server-list")
    scene.click((213, 198))
    subprocess.run(["xdotool", "type", address], check=False)
    time.sleep(1)
    scene.shot("address")
    scene.key("Return")
    settle(scene, "second-game", 20)
    scene.key("Escape")
    scene.click(QUIT_GAME)
    settle(scene, "after-disconnect", 6)
    scene.close()
    scene.result["options_unchanged"] = scene.digest() == before
    for file in ("options.txt", "options-safe-mode.txt"):
        path = os.path.join(scene.config, file)
        if os.path.exists(path):
            keys = ("fov:", "maxFps:", "renderDistance:", "makoModernRenderDistance:", "improvedTransparency:")
            scene.result[file] = [line for line in open(path).read().splitlines() if line.startswith(keys)]
    print(json.dumps(scene.result), flush=True)


def telemetry(name, game=GAME):
    """The release client writes its running marker and the time played. This runs in a network of its own
    without a way out (see the workflow), so nothing leaves the computer."""
    scene = Scene(name)
    session = json.dumps({"name": "Steve", "uuid": "0f1c5e0a4b7d4c0e8a3a5d2f6b9e1c37", "access_token": "fixture-token"})
    in_game(scene, "--session-from-stdin", "--daily-count", client=RELEASE, stdin=session + "\n", game=game)
    folder = os.path.join(scene.config, "telemetry")
    scene.result["marker_while_playing"] = os.path.exists(os.path.join(folder, "running"))
    scene.shot("in-game")
    scene.key("Escape")
    scene.click(QUIT_GAME)
    settle(scene, "after-disconnect", 6)
    scene.close()
    scene.result["marker_after"] = os.path.exists(os.path.join(folder, "running"))
    daily = os.path.join(folder, "daily")
    scene.result["daily"] = open(daily).read().split() if os.path.exists(daily) else None
    outbox = os.path.join(folder, "outbox")
    scene.result["outbox"] = [json.load(open(os.path.join(outbox, file))) for file in sorted(os.listdir(outbox))] if os.path.isdir(outbox) else []
    print(json.dumps(scene.result), flush=True)


def main():
    os.makedirs(OUT, exist_ok=True)
    without = os.path.expanduser("~/without-189")
    if not os.path.exists(without):
        shutil.copytree(GAME, without)
        shutil.rmtree(os.path.join(without, "versions", "1.8.9"))
    only = os.environ.get("SCENES", "").split()
    scenes = {
        "unreachable": lambda name: unreachable(name, MODERN),
        "kick": kick,
        "refused": refused,
        "disconnect": disconnect,
        "again": again,
        "safe-mode": lambda name: safe_mode(name, "--safe-mode"),
        "normal-mode": safe_mode,
        "safe-mode-title-options": lambda name: title_options(name, "--safe-mode"),
        "title-options": title_options,
        "no189-unreachable": lambda name: unreachable(name, MODERN, without),
        "no189-kick": lambda name: kick(name, without),
        "no189-kick-long": lambda name: kick(name, without, LONG),
        "kick-long": lambda name: kick(name, text=LONG),
        "vsync-off": vsync_off,
        "opengl-disconnect": by_choice(lambda name: disconnect(name, args=GL)),
        "opengl-kick": by_choice(lambda name: kick(name, args=GL)),
        # What the launcher passes on Linux after safe mode crashed on Vulkan.
        "opengl-rescue": by_choice(lambda name: safe_mode(name, "--safe-mode", *GL)),
        "opengl-rescue-title": lambda name: opengl(name, *MODERN, "--safe-mode"),
        "opengl-rescue-189": lambda name: opengl(name, "--safe-mode"),
        "opengl-join": lambda name: opengl(name, *MODERN, "--connect", "127.0.0.1:1"),
        "opengl-title": lambda name: opengl(name, *MODERN),
        "opengl-189": opengl,
        "opengl-189-join": lambda name: opengl(name, "--connect", "127.0.0.1:1"),
        "no189-disconnect": lambda name: disconnect(name, without),
        "189-unreachable": lambda name: unreachable(name, []),
    }
    if RELEASE:
        scenes["telemetry"] = telemetry
        scenes["no189-telemetry"] = lambda name: telemetry(name, without)
    for name, run in scenes.items():
        if only and name not in only:
            continue
        try:
            run(name)
        except Exception as error:
            print(f"{name}: {error!r}", flush=True)
            RESULTS.append({"scene": name, "error": repr(error)})
    with open(os.path.join(OUT, "results.json"), "w") as file:
        json.dump(RESULTS, file, indent=1)


main()
