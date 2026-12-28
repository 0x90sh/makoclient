#!/usr/bin/env python3
"""Compare two Mako binaries on fixed scenes with interleaved runs.

    tools/perf-compare.py OLD/mako-client NEW/mako-client
    tools/perf-compare.py OLD/mako-client NEW/mako-client --scene gpu,cpu,weak
    tools/perf-compare.py old/mako-bench new/mako-bench --scene mesh
    tools/perf-compare.py mako-client mako-client --env-b MAKO_GPU_CULL=0

One scene with the default three pairs takes about a minute. Only the flags and result fields of commit 313a53925 are
needed; CPU time and memory are read from outside the process, so both sides are measured the same way. Runs are not
compared when they did not draw the same scene (quad counts and screenshot). Do not touch the mouse or keyboard while
it runs.
"""

import argparse
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import zlib

# x,z,yaw,pitch,lift: a fixed camera, so every run looks at the same blocks.
VIEW = "8.5,8.5,0,12,0"
MAX_RUN_SECONDS = 30  # a release build without a sign-in caps warm-up plus measurement here
SAMPLE_EVERY = 0.1
PIXEL_STEP = 3
PIXEL_TOLERANCE = 24
QUAD_TOLERANCE = 0.005


def client_scene(help_text, warmup, seconds, size, distance, extra=(), cpus=None, mobs=False,
                 graphics="fancy", smooth="max", far=0, prime=False, load_only=False):
    args = ["--size", size, "--render-distance", str(distance), "--far", str(far), "--graphics", graphics,
            "--smooth-lighting", smooth, "--view", VIEW, *extra]
    if not mobs:
        args.append("--no-mobs")
    return {"help": help_text, "warmup": warmup, "seconds": seconds, "args": args, "cpus": cpus, "mobs": mobs,
            "prime": prime, "load_only": load_only}


CLIENT_SCENES = {
    "gpu": client_scene("1920x1080, 16 chunks: fill and vertex cost", 4, 5, "1920x1080", 16),
    "still": {**client_scene("1920x1080, 16 chunks, standing still: the finished terrain is kept", 4, 5, "1920x1080", 16),
              "keep_terrain": True},
    "cpu": client_scene("640x360, 24 chunks: CPU per frame", 6, 5, "640x360", 24),
    "entities": client_scene("1280x720, 8 chunks with mobs: entity cost", 4, 6, "1280x720", 8, mobs=True),
    "weak": client_scene("two cores, 640x360, 8 chunks, fast graphics", 6, 5, "640x360", 8, cpus=2,
                         graphics="fast", smooth="off"),
    "far": client_scene("1280x720, 8 exact chunks and 128 of far terrain", 6, 5, "1280x720", 8,
                        extra=("--exact", "8"), far=128),
    "memory": client_scene("32 chunks: memory held once loaded", 14, 4, "1280x720", 32),
    "load": client_scene("16 chunks: time to first frame and to a loaded view", 6, 1, "1280x720", 16,
                         prime=True, load_only=True),
    # 1.21.11 has no benchmark mode of its own: a flat world hosted in the client, measured by the frame stats.
    "1211": {"help": "1.21.11, a hosted flat world over TCP, 1280x720", "warmup": 8, "seconds": 6,
             "size": "1280x720", "cpus": None, "mobs": False, "prime": False, "load_only": False, "modern": True},
}


def bench_scene(help_text, args, cpus=None):
    return {"help": help_text, "args": args, "cpus": cpus}


BENCH_SCENES = {
    "mesh": bench_scene("meshing, decode, physics (no window)", ["--cpu-only", "--radius", "12"]),
    "caves": bench_scene("the same on the cave world", ["--cpu-only", "--radius", "12", "--scene", "caves"]),
    "draw": bench_scene("flight over the hills", ["--radius", "12", "--frames", "2000"]),
    "stream": bench_scene("flight with chunk bursts", ["--radius", "12", "--frames", "1200", "--stream", "queued"]),
    "lod": bench_scene("flight with far terrain", ["--radius", "12", "--frames", "1200", "--far", "256"]),
    "weak": bench_scene("two cores, 640x360", ["--radius", "8", "--frames", "1000", "--size", "640x360"], cpus=2),
}

# key, label, higher is better, smallest change that counts (percent), smallest change that counts (absolute)
METRICS = [
    ("fps", "average FPS", True, 3.0, 0.0),
    ("low1", "1 % low FPS", True, 6.0, 0.0),
    ("low01", "0.1 % low FPS", True, 12.0, 0.0),
    ("p99_ms", "p99 frame ms", False, 6.0, 0.05),
    ("cpu_ms", "CPU ms per frame", False, 3.0, 0.01),
    ("gpu_ms", "GPU ms per frame", False, 3.0, 0.01),
    ("rss_mb", "memory MB", False, 2.0, 3.0),
    ("peak_rss_mb", "peak memory MB", False, 3.0, 5.0),
    ("gpu_mem_mb", "GPU memory MB", False, 2.0, 3.0),
    ("first_frame_ms", "first frame ms", False, 5.0, 20.0),
    ("radius_8_ms", "8 chunks ready ms", False, 5.0, 20.0),
    ("front_ms", "front view ready ms", False, 5.0, 30.0),
    ("terrain_ms", "full view ready ms", False, 5.0, 30.0),
    ("load_p99_ms", "load p99 frame ms", False, 15.0, 1.0),
    ("load_worst_ms", "load worst frame ms", False, 25.0, 5.0),
    ("worldgen_ms", "world build ms", False, 5.0, 10.0),
    ("mesh1_ms", "meshing 1 thread ms", False, 3.0, 0.5),
    ("meshn_ms", "meshing all threads ms", False, 6.0, 0.5),
    ("decode_ms", "chunk decode ms", False, 4.0, 0.1),
    ("tick_us", "physics us per tick", False, 4.0, 0.02),
    ("pick_us", "pick us per call", False, 4.0, 0.05),
    ("prepare_us", "world prepare us", False, 6.0, 3.0),
    ("upload_ms", "initial upload ms", False, 8.0, 1.0),
]
LOAD_KEYS = {"first_frame_ms", "radius_8_ms", "front_ms", "terrain_ms", "load_p99_ms", "load_worst_ms", "rss_mb",
             "peak_rss_mb"}


class Sampler:
    """CPU seconds, resident memory and GPU memory of a child process."""

    def __init__(self, process):
        self.process = process
        self.rows = []
        self.gpu_at = 0.0
        self.gpu_mb = None

    def sample(self):
        now = time.monotonic()
        try:
            if sys.platform.startswith("linux"):
                row = self.linux(now)
            elif os.name == "nt":
                row = self.windows()
            else:
                row = self.ps()
        except (OSError, ValueError, IndexError, subprocess.SubprocessError):
            return
        if row:
            self.rows.append((now, *row))

    def linux(self, now):
        pid = self.process.pid
        with open(f"/proc/{pid}/stat", encoding="ascii", errors="replace") as handle:
            fields = handle.read().rsplit(")", 1)[1].split()
        cpu = (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
        memory = {}
        with open(f"/proc/{pid}/status", encoding="ascii", errors="replace") as handle:
            for line in handle:
                name, _, rest = line.partition(":")
                if name in ("VmRSS", "VmHWM"):
                    memory[name] = int(rest.split()[0]) / 1024
        if "VmRSS" not in memory:
            return None
        if now - self.gpu_at >= 0.5:
            self.gpu_at = now
            self.gpu_mb = drm_memory_mb(pid)
        return cpu, memory["VmRSS"], memory.get("VmHWM", memory["VmRSS"]), self.gpu_mb

    def ps(self):
        out = subprocess.run(["ps", "-o", "rss=,time=", "-p", str(self.process.pid)], capture_output=True,
                             text=True, timeout=2).stdout.split()
        rss = int(out[0]) / 1024
        cpu = 0.0
        for part in out[1].replace("-", ":").split(":"):
            cpu = cpu * 60 + float(part)
        return cpu, rss, rss, None

    def windows(self):
        import ctypes
        from ctypes import wintypes

        class Counters(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
                (name, ctypes.c_size_t) for name in (
                    "peak_working_set", "working_set", "peak_paged", "paged", "peak_nonpaged", "nonpaged",
                    "pagefile", "peak_pagefile")]

        handle = wintypes.HANDLE(int(self.process._handle))
        counters = Counters()
        counters.cb = ctypes.sizeof(counters)
        times = [wintypes.FILETIME() for _ in range(4)]
        kernel = ctypes.windll.kernel32
        if not kernel.K32GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
            return None
        if not kernel.GetProcessTimes(handle, *[ctypes.byref(t) for t in times]):
            return None
        cpu = sum((t.dwHighDateTime << 32 | t.dwLowDateTime) for t in times[2:]) / 1e7
        return cpu, counters.working_set / 1048576, counters.peak_working_set / 1048576, None

    def cpu_at(self, moment):
        before = None
        for row in self.rows:
            if row[0] >= moment:
                if before is None:
                    return row[1]
                share = (moment - before[0]) / max(row[0] - before[0], 1e-9)
                return before[1] + (row[1] - before[1]) * share
            before = row
        return before[1] if before else None


def drm_memory_mb(pid):
    """Memory the GPU driver counts for the process (Linux drivers that fill fdinfo), else None."""
    clients = {}
    folder = f"/proc/{pid}/fdinfo"
    try:
        names = os.listdir(folder)
    except OSError:
        return None
    for name in names:
        try:
            with open(os.path.join(folder, name), encoding="ascii", errors="replace") as handle:
                text = handle.read()
        except OSError:
            continue
        if "drm-client-id" not in text:
            continue
        client, resident, legacy = None, {}, {}
        for line in text.splitlines():
            key, _, rest = line.partition(":")
            parts = rest.split()
            if key == "drm-client-id" and parts:
                client = parts[0]
            elif parts and key.startswith(("drm-resident-", "drm-memory-")):
                scale = {"KiB": 1 / 1024, "MiB": 1.0, "GiB": 1024.0}.get(parts[1] if len(parts) > 1 else "",
                                                                        1 / 1048576)
                target = resident if key.startswith("drm-resident-") else legacy
                target[key.split("-", 2)[2]] = int(parts[0]) * scale
        if client is not None:
            clients[client] = sum((resident or legacy).values())
    return sum(clients.values()) if clients else None


def weak_cpus(count):
    """The first logical CPU of `count` different cores (Linux), else the first `count` CPUs."""
    if not hasattr(os, "sched_getaffinity"):
        return list(range(count))
    chosen, cores = [], set()
    allowed = sorted(os.sched_getaffinity(0))
    for cpu in allowed:
        base = f"/sys/devices/system/cpu/cpu{cpu}/topology"
        try:
            with open(f"{base}/core_id", encoding="ascii") as core, \
                    open(f"{base}/physical_package_id", encoding="ascii") as package:
                key = (package.read().strip(), core.read().strip())
        except OSError:
            key = cpu
        if key not in cores:
            cores.add(key)
            chosen.append(cpu)
    return (chosen if len(chosen) >= count else allowed)[:count]


def run_process(command, env, cpus, timeout, log_path):
    """Runs one binary and returns (stdout lines, stderr lines, sampler); lines carry their arrival time."""
    pin = None
    if cpus and hasattr(os, "sched_setaffinity"):
        def pin():
            os.sched_setaffinity(0, cpus)
    process = subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               stdin=subprocess.DEVNULL, preexec_fn=pin, cwd=os.path.dirname(log_path))
    if cpus and os.name == "nt":
        import ctypes
        mask = sum(1 << cpu for cpu in cpus)
        ctypes.windll.kernel32.SetProcessAffinityMask(ctypes.c_void_p(int(process._handle)), ctypes.c_size_t(mask))
    streams = ([], [])

    def read(pipe, lines):
        for raw in iter(pipe.readline, b""):
            lines.append((time.monotonic(), raw.decode("utf-8", "replace").rstrip("\r\n")))
        pipe.close()

    readers = [threading.Thread(target=read, args=(pipe, lines), daemon=True)
               for pipe, lines in zip((process.stdout, process.stderr), streams)]
    for reader in readers:
        reader.start()
    sampler = Sampler(process)
    deadline = time.monotonic() + timeout
    timed_out = False
    try:
        while process.poll() is None:
            if time.monotonic() > deadline:
                timed_out = True
                break
            sampler.sample()
            time.sleep(SAMPLE_EVERY)
    finally:
        if process.poll() is None:
            process.kill()
        process.wait()
    for reader in readers:
        reader.join(timeout=5)
    with open(log_path, "w", encoding="utf-8") as handle:
        for _, line in sorted(streams[0] + streams[1]):
            handle.write(line + "\n")
    if timed_out:
        raise RuntimeError(f"no result after {timeout:.0f} s, see {log_path}")
    if process.returncode != 0:
        raise RuntimeError(f"exit code {process.returncode}, see {log_path}")
    return streams[0], streams[1], sampler


def clean_env(extra):
    env = {key: value for key, value in os.environ.items()
           if not key.startswith("MAKO_") or key in ("MAKO_MINECRAFT_DIR", "MAKO_CACHE_DIR")}
    env.update(extra)
    return env


def client_run(side, scene, out, tag, options):
    config = os.path.join(out, f"config-{side['name']}")
    os.makedirs(config, exist_ok=True)
    with open(os.path.join(config, "options.txt"), "w", encoding="utf-8") as handle:
        handle.write("renderDistance:12\nmaxFps:260\nenableVsync:false\nfancyGraphics:true\nao:2\n"
                     "pauseOnLostFocus:false\n")
    warmup = options.warmup if options.warmup is not None else scene["warmup"]
    seconds = options.seconds if options.seconds is not None else scene["seconds"]
    if scene.get("modern"):
        return modern_run(side, scene, out, tag, config, warmup, seconds)
    result = os.path.join(out, f"{tag}.json")
    command = [side["binary"], "--benchmark", "--no-crash-reports", "--warmup", str(warmup), "--seconds",
               str(seconds), "--result", result, *scene["args"], *side["args"]]
    env = {"MAKO_CONFIG_DIR": config, "RUST_LOG": "info,wgpu_hal=off,wgpu_core=warn"}
    # The camera of the scenes stands still. Kept terrain would hide what drawing it costs.
    if not scene.get("keep_terrain"):
        env["MAKO_STILL_TERRAIN"] = "0"
    cpus = weak_cpus(scene["cpus"]) if scene["cpus"] else None
    if cpus:
        env["RAYON_NUM_THREADS"] = str(len(cpus))
    env.update(side["env"])
    _, stderr, sampler = run_process(command, clean_env(env), cpus, warmup + seconds + 90,
                                     os.path.join(out, f"{tag}.log"))
    try:
        with open(result, encoding="utf-8") as handle:
            report = json.load(handle)
    except (OSError, ValueError) as error:
        raise RuntimeError(f"no readable result ({error}), see {tag}.log") from error
    if "error" in report:
        raise RuntimeError(f"the client reported: {report['error']}")
    return client_values(report, stderr, sampler, warmup, out, tag)


def client_values(report, stderr, sampler, warmup, out, tag):
    summary = report.get("result") or {}
    start = report.get("world_start") or {}
    load = start.get("load_frames") or {}
    values = {
        "fps": summary.get("fps"),
        "low1": summary.get("low_1_percent_fps"),
        "low01": summary.get("low_01_percent_fps"),
        "p99_ms": summary.get("p99_ms"),
        "gpu_ms": (summary.get("gpu") or {}).get("avg_frame_ms") or None,
        "radius_8_ms": start.get("radius_8_ms"),
        "front_ms": start.get("front_ms"),
        "terrain_ms": start.get("terrain_ms"),
        "load_p99_ms": load.get("p99_ms"),
        "load_worst_ms": load.get("worst_ms"),
    }
    for _, line in stderr:
        if line.endswith("first frame drawn") and "startup " in line:
            try:
                values["first_frame_ms"] = float(line.split("startup ", 1)[1].split(" ms", 1)[0])
            except ValueError:
                pass
            break
    ended = next((at for at, line in stderr if line.startswith("frame stats (")), None)
    values.update(outside_values(sampler, ended, summary.get("seconds"), summary.get("frames")))
    world = report.get("world") or {}
    gpu_info = report.get("gpu") or {}
    scene = report.get("scene") or {}
    same = {
        "resolution": report.get("resolution"),
        "present mode": report.get("present_mode"),
        "adapter": gpu_info.get("name"),
        "backend": gpu_info.get("backend"),
    }
    for key in ("render_distance", "far_distance", "graphics", "smooth_lighting"):
        same[key.replace("_", " ")] = scene.get(key)
    drawn = {"quads": world.get("drawn_quads"), "sections": world.get("sections"),
             "far triangles": (report.get("far_terrain") or {}).get("drawn_triangles")}
    shot = os.path.join(out, f"{tag}.png")
    loaded = start.get("terrain_ms")
    return {
        "values": values,
        "same": same,
        "drawn": drawn,
        "shot": shot if os.path.isfile(shot) else None,
        "late": loaded is None or loaded > warmup * 1000,
    }


def modern_run(side, scene, out, tag, config, warmup, seconds):
    command = [side["binary"], "--benchmark", "--game-version", "1.21.11", "--host", "--host-port", "0",
               "--no-crash-reports", "--warmup", str(warmup), "--seconds", str(seconds), "--size", scene["size"],
               *side["args"]]
    env = {"MAKO_CONFIG_DIR": config, "RUST_LOG": "info,wgpu_hal=off,wgpu_core=warn", "MAKO_FRAME_STATS": "1",
           "MAKO_FRAME_STATS_SCENE": "still", "MAKO_FRAME_STATS_WARMUP": str(warmup),
           "MAKO_FRAME_STATS_SECONDS": str(seconds), "MAKO_FRAME_STATS_WINDOW": scene["size"], "MAKO_STILL_TERRAIN": "0"}
    env.update(side["env"])
    # The warm-up starts once the world is in, so allow for a slow start on top.
    _, stderr, sampler = run_process(command, clean_env(env), None, warmup + seconds + 150,
                                     os.path.join(out, f"{tag}.log"))
    ended, frames, measured, values = None, None, None, {}
    drawn = {}
    for at, line in stderr:
        found = re.match(r"frame stats \(.*?\): (\d+) frames in ([\d.]+) s, (\d+) fps", line)
        if found:
            ended, frames, measured = at, int(found[1]), float(found[2])
            values["fps"] = frames / measured if measured else float(found[3])
        found = re.match(r"frame time: avg [\d.]+ ms, 1% low (\d+) fps, 0\.1% low (\d+) fps", line)
        if found:
            values["low1"], values["low01"] = float(found[1]), float(found[2])
        found = re.match(r"gpu timing \(.*?\): \d+ frames, avg ([\d.]+) ms", line)
        if found:
            values["gpu_ms"] = float(found[1])
        found = re.match(r"frame stats terrain: sections=(\d+) quads=(\d+)", line)
        if found:
            drawn = {"sections": int(found[1]), "quads": int(found[2])}
    if not frames:
        raise RuntimeError(f"no frame stats in the output, see {tag}.log")
    values.update(outside_values(sampler, ended, measured, frames))
    return {"values": values, "same": {}, "drawn": drawn, "shot": None, "late": False}


def outside_values(sampler, ended, measured, frames):
    """CPU per frame and memory over the measured window, as seen from outside the process."""
    values = {}
    if ended and frames and measured:
        begun = ended - measured
        first, last = sampler.cpu_at(begun), sampler.cpu_at(ended)
        if first is not None and last is not None:
            values["cpu_ms"] = (last - first) * 1000 / frames
        window = [row for row in sampler.rows if begun <= row[0] <= ended]
        if window:
            values["rss_mb"] = statistics.median(row[2] for row in window)
            gpu = [row[4] for row in window if row[4] is not None]
            if gpu:
                values["gpu_mem_mb"] = max(gpu)
    if sampler.rows:
        values["peak_rss_mb"] = max(row[3] for row in sampler.rows)
    return values


def bench_run(side, scene, out, tag, _options):
    command = [side["binary"], *scene["args"], *side["args"]]
    cpus = weak_cpus(scene["cpus"]) if scene["cpus"] else None
    env = {"RAYON_NUM_THREADS": str(len(cpus))} if cpus else {}
    env.update(side["env"])
    stdout, _, _ = run_process(command, clean_env(env), cpus, 600, os.path.join(out, f"{tag}.log"))
    try:
        report = json.loads(next(line for _, line in reversed(stdout) if line.startswith("{")))
    except (StopIteration, ValueError) as error:
        raise RuntimeError(f"no JSON line, see {tag}.log") from error
    with open(os.path.join(out, f"{tag}.json"), "w", encoding="utf-8") as handle:
        json.dump(report, handle, indent=2)
    cpu = report.get("cpu_part") or {}
    sim = report.get("sim_part") or {}
    gpu = report.get("gpu_part") or {}
    if "error" in gpu:
        raise RuntimeError(f"the GPU part failed: {gpu['error']}")
    values = {
        "worldgen_ms": (report.get("world") or {}).get("worldgen_ms"),
        "peak_rss_mb": report.get("peak_rss_mb_whole_process"),
        "tick_us": sim.get("walk_us_per_tick"),
        "pick_us": sim.get("pick_us_per_call"),
    }
    if gpu:
        # The CPU part of a window run is timed right after the flight, on a hot machine: leave it to the CPU scenes.
        values.update({
            "fps": gpu.get("avg_fps"),
            "low1": gpu.get("low_1pct_fps"),
            "low01": gpu.get("low_0_1pct_fps"),
            "p99_ms": gpu.get("frame_ms_p99"),
            "gpu_ms": (gpu.get("gpu") or {}).get("avg_frame_ms"),
            "first_frame_ms": gpu.get("startup_to_first_frame_ms"),
            "prepare_us": (gpu.get("avg_step_us") or {}).get("prepare"),
            "upload_ms": (gpu.get("setup") or {}).get("upload_ms"),
        })
    else:
        values.update({
            "mesh1_ms": cpu.get("mesh_single_thread_ms"),
            "meshn_ms": cpu.get("mesh_parallel_ms"),
            "decode_ms": cpu.get("decode_ms"),
        })
    setup = gpu.get("setup") or {}
    return {
        "values": values,
        "same": {"resolution": str(gpu.get("resolution_end")), "present mode": setup.get("present_mode"),
                 "adapter": setup.get("adapter"), "backend": setup.get("backend"),
                 "sections": cpu.get("sections")},
        "drawn": {"quads": gpu.get("avg_drawn_quads") if gpu else cpu.get("quads")},
        "shot": None,
        "late": False,
    }


def read_png(path):
    """Width, height, bytes per pixel and the raw rows of an 8 bit RGB or RGBA PNG."""
    with open(path, "rb") as handle:
        data = handle.read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    at, packed, header = 8, [], None
    while at + 8 <= len(data):
        length = int.from_bytes(data[at:at + 4], "big")
        kind, body = data[at + 4:at + 8], data[at + 8:at + 8 + length]
        if kind == b"IHDR":
            header = body
        elif kind == b"IDAT":
            packed.append(body)
        at += 12 + length
    if header is None or header[8] != 8 or header[9] not in (2, 6) or header[12] != 0:
        raise ValueError("unsupported PNG format")
    width, height = int.from_bytes(header[0:4], "big"), int.from_bytes(header[4:8], "big")
    bpp = 3 if header[9] == 2 else 4
    raw = zlib.decompress(b"".join(packed))
    stride = width * bpp
    rows, previous = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        mode, row = raw[start], bytearray(raw[start + 1:start + 1 + stride])
        if mode == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 255
        elif mode == 2:
            row = bytearray((a + b) & 255 for a, b in zip(row, previous))
        elif mode == 3:
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + previous[i]) >> 1)) & 255
        elif mode == 4:
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                corner = previous[i - bpp] if i >= bpp else 0
                up = previous[i]
                pa, pb = abs(up - corner), abs(left - corner)
                pc = abs(left + up - 2 * corner)
                guess = left if pa <= pb and pa <= pc else up if pb <= pc else corner
                row[i] = (row[i] + guess) & 255
        rows.append(row)
        previous = row
    return width, height, bpp, rows


def picture_difference(a, b):
    """Share of sampled pixels, in percent, that differ clearly between two decoded pictures."""
    if a[:2] != b[:2]:
        return 100.0
    width, height = a[0], a[1]
    differing = sampled = 0
    for y in range(0, height, PIXEL_STEP):
        row_a, row_b = a[3][y], b[3][y]
        for x in range(0, width, PIXEL_STEP):
            i, j = x * a[2], x * b[2]
            sampled += 1
            if (abs(row_a[i] - row_b[j]) > PIXEL_TOLERANCE or abs(row_a[i + 1] - row_b[j + 1]) > PIXEL_TOLERANCE
                    or abs(row_a[i + 2] - row_b[j + 2]) > PIXEL_TOLERANCE):
                differing += 1
    return differing * 100.0 / max(sampled, 1)


def differs(a, b):
    if a is None or b is None:
        return a != b
    return abs(a - b) > QUAD_TOLERANCE * max(abs(a), abs(b))


def check_scene(runs, scene, quads_may_differ):
    """Problems that make A and B not comparable, and notes that do not."""
    problems, notes = [], []
    a, b = runs["A"], runs["B"]
    for key in a[0]["same"]:
        seen = {str(run["same"].get(key)) for run in a + b}
        if len(seen) > 1:
            problems.append(f"{key} differs between runs: {', '.join(sorted(seen))}")
    # Only what every run reports: the old binary may print less than the new one.
    for key in [key for key in a[0]["drawn"] if all(key in run["drawn"] for run in a + b)]:
        for side, series in runs.items():
            counts = [run["drawn"].get(key) for run in series]
            if any(differs(counts[0], count) for count in counts[1:]):
                problems.append(f"{side} did not draw the same {key} every run: {counts} (input during a run?)")
        first_a, first_b = a[0]["drawn"].get(key), b[0]["drawn"].get(key)
        if differs(first_a, first_b):
            text = f"drawn {key} differ: A {first_a}, B {first_b}"
            if quads_may_differ:
                notes.append(text + " (allowed, the pictures decide)")
            else:
                problems.append(text + "; if B merges or culls on purpose, rerun with --quads-may-differ")
    if any(run["late"] for run in a + b):
        notes.append("the view was still loading when measuring began in some runs: raise --warmup")
    if a[0]["shot"] is None and b[0]["shot"] is None:
        if scene.get("modern"):
            notes.append("1.21.11 gives no screenshot" + ("" if a[0]["drawn"] else " or quad count")
                         + ": what was drawn is not fully checked")
        elif scene["kind"] == "client":
            problems.append("no screenshots, so what was drawn cannot be checked")
        return problems, notes
    try:
        pictures = {side: [read_png(run["shot"]) for run in series] for side, series in runs.items()}
    except (OSError, ValueError, zlib.error, TypeError) as error:
        problems.append(f"cannot compare screenshots: {error}")
        return problems, notes
    noise = max((picture_difference(pictures["A"][0], other) for other in pictures["A"][1:]), default=0.0)
    changed = statistics.median(picture_difference(x, y) for x, y in zip(pictures["A"], pictures["B"]))
    allowed = max(8.0 if scene["mobs"] else 1.0, 2 * noise)
    notes.append(f"pictures: {changed:.2f} % of pixels differ between A and B ({noise:.2f} % between A runs)")
    if changed > allowed:
        problems.append(f"A and B do not show the same picture ({changed:.1f} % > {allowed:.1f} %): "
                        "look at the .png files")
    return problems, notes


def spread(values):
    middle = statistics.median(values)
    return (max(values) - min(values)) * 100 / abs(middle) if middle else 0.0


def judge(pairs, higher_is_better, percent_floor, absolute_floor):
    """pairs: (a, b) measured back to back. Returns (median A, median B, change %, spread %, verdict)."""
    a = [x for x, _ in pairs]
    b = [y for _, y in pairs]
    median_a, median_b = statistics.median(a), statistics.median(b)
    changes = [(y - x) * 100 / abs(x) for x, y in pairs if x]
    if not changes:
        return median_a, median_b, 0.0, 0.0, "no difference" if median_a == median_b else "cannot say"
    change = statistics.median(changes)
    wide = max(spread(a), spread(b))
    if len(pairs) < 3:
        return median_a, median_b, change, wide, "too few runs"
    needed = max(percent_floor, (spread(a) + spread(b)) / 4)
    agree = sum(1 for c in changes if c * change > 0)
    allowed_odd = len(changes) // 6  # none up to five pairs, one from six on
    if (abs(change) <= needed or abs(median_b - median_a) <= absolute_floor
            or len(changes) - agree > allowed_odd):
        return median_a, median_b, change, wide, "no difference"
    return median_a, median_b, change, wide, "B better" if (change > 0) == higher_is_better else "B worse"


def number(value):
    if abs(value) >= 100:
        return f"{value:.0f}"
    return f"{value:.2f}" if abs(value) >= 1 else f"{value:.4f}"


def report_scene(name, scene, runs, options):
    problems, notes = check_scene(runs, scene, options.quads_may_differ)
    rows, better, worse = [], [], []
    print(f"\n== {name}: {scene['help']} ({len(runs['A'])} pairs)")
    for note in notes:
        print(f"   {note}")
    print(f"   {'metric':<24}{'A median':>11}{'B median':>11}{'B vs A':>9}{'spread':>8}  verdict")
    for key, label, higher, percent_floor, absolute_floor in METRICS:
        if scene.get("load_only") and key not in LOAD_KEYS:
            continue
        pairs = [(a["values"].get(key), b["values"].get(key)) for a, b in zip(runs["A"], runs["B"])]
        pairs = [(x, y) for x, y in pairs if x is not None and y is not None]
        if not pairs:
            continue
        median_a, median_b, change, wide, verdict = judge(pairs, higher, percent_floor, absolute_floor)
        print(f"   {label:<24}{number(median_a):>11}{number(median_b):>11}{change:>+8.1f}%{wide:>7.1f}%  {verdict}")
        rows.append({"metric": key, "a": [x for x, _ in pairs], "b": [y for _, y in pairs], "median_a": median_a,
                     "median_b": median_b, "change_percent": change, "spread_percent": wide, "verdict": verdict})
        if verdict == "B better":
            better.append(f"{label} {change:+.1f} %")
        elif verdict == "B worse":
            worse.append(f"{label} {change:+.1f} %")
    if problems:
        verdict = "NOT COMPARABLE: " + "; ".join(problems)
    elif better or worse:
        verdict = " | ".join(text for text in (
            "B better: " + ", ".join(better) if better else "",
            "B worse: " + ", ".join(worse) if worse else "") if text)
    else:
        verdict = "no difference"
    print(f"   VERDICT {name}: {verdict}")
    return {"scene": name, "comparable": not problems, "problems": problems, "notes": notes, "metrics": rows,
            "verdict": verdict}


def machine_warnings():
    warnings = []
    if hasattr(os, "getloadavg") and os.getloadavg()[0] > 1.5:
        warnings.append(f"load average {os.getloadavg()[0]:.1f}: other work is running, expect noise")
    base = "/sys/devices/system/cpu/cpu0/cpufreq"
    try:
        with open(f"{base}/scaling_max_freq", encoding="ascii") as now, \
                open(f"{base}/cpuinfo_max_freq", encoding="ascii") as full:
            limit, most = int(now.read()), int(full.read())
        if limit < most * 0.9:
            warnings.append(f"the CPU is capped at {limit / 1e6:.1f} of {most / 1e6:.1f} GHz (battery profile?)")
    except (OSError, ValueError):
        pass
    return warnings


def key_values(pairs):
    out = {}
    for pair in pairs:
        key, sep, value = pair.partition("=")
        if not sep:
            sys.exit(f"expected NAME=VALUE, got {pair}")
        out[key] = value
    return out


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("a", nargs="?", help="the old binary (mako-client or mako-bench)")
    parser.add_argument("b", nargs="?", help="the new binary of the same kind")
    parser.add_argument("--kind", choices=("client", "bench"), help="default: by the file name")
    parser.add_argument("--scene", help="comma separated names or 'all' (default: gpu, or mesh for mako-bench)")
    parser.add_argument("--list-scenes", action="store_true")
    parser.add_argument("--pairs", type=int, default=3, help="interleaved runs of each side (default 3)")
    parser.add_argument("--warmup", type=int, help="client scenes: seconds before measuring")
    parser.add_argument("--seconds", type=int, help="client scenes: seconds measured")
    for side in "ab":
        parser.add_argument(f"--env-{side}", action="append", default=[], metavar="NAME=VALUE")
        parser.add_argument(f"--arg-{side}", action="append", default=[], help="extra argument, as --arg-a=--x")
    parser.add_argument("--arg", action="append", default=[], help="extra argument for both, as --arg=--backend")
    parser.add_argument("--quads-may-differ", action="store_true",
                        help="B draws other quads on purpose; the screenshots must still match")
    parser.add_argument("--out", help="folder for results, logs and screenshots (default: a new temporary one)")
    return parser.parse_args()


def main():
    options = parse_args()
    if options.list_scenes:
        for kind, scenes in (("client", CLIENT_SCENES), ("bench", BENCH_SCENES)):
            for name, scene in scenes.items():
                print(f"{kind:<7}{name:<10}{scene['help']}")
        return 0
    if not options.a or not options.b:
        sys.exit("two binaries are needed (the same one twice checks the noise)")
    binaries = [os.path.abspath(options.a), os.path.abspath(options.b)]
    for binary in binaries:
        if not os.path.isfile(binary):
            sys.exit(f"no such binary: {binary}")
    kind = options.kind or ("bench" if os.path.basename(binaries[0]).startswith("mako-bench") else "client")
    scenes = CLIENT_SCENES if kind == "client" else BENCH_SCENES
    wanted = options.scene or ("gpu" if kind == "client" else "mesh")
    names = list(scenes) if wanted == "all" else wanted.split(",")
    unknown = [name for name in names if name not in scenes]
    if unknown:
        sys.exit(f"unknown scene {', '.join(unknown)}; {kind} scenes: {', '.join(scenes)}")
    if options.pairs < 1:
        sys.exit("--pairs must be at least 1")
    for name in names:
        if kind == "client":
            warmup = options.warmup if options.warmup is not None else scenes[name]["warmup"]
            seconds = options.seconds if options.seconds is not None else scenes[name]["seconds"]
            if seconds < 1 or warmup < 0 or warmup + seconds > MAX_RUN_SECONDS:
                sys.exit(f"{name}: warm-up plus seconds must be 1 to {MAX_RUN_SECONDS}")
    sides = [
        {"name": "A", "binary": binaries[0], "env": key_values(options.env_a), "args": options.arg + options.arg_a},
        {"name": "B", "binary": binaries[1], "env": key_values(options.env_b), "args": options.arg + options.arg_b},
    ]
    if options.out:
        out = os.path.abspath(options.out)
        os.makedirs(out, exist_ok=True)
    else:
        out = tempfile.mkdtemp(prefix="mako-compare-")
    print(f"A = {binaries[0]} {sides[0]['env'] or ''}\nB = {binaries[1]} {sides[1]['env'] or ''}\nfiles in {out}")
    for warning in machine_warnings():
        print(f"warning: {warning}")
    run = client_run if kind == "client" else bench_run
    reports, failed = [], False
    started = time.monotonic()
    for name in names:
        scene = dict(scenes[name], kind=kind)
        if scene.get("cpus") and not hasattr(os, "sched_setaffinity"):
            print(f"warning: {name}: this system cannot hide cores from a program; pools may stay full size")
        runs = {"A": [], "B": []}
        try:
            if scene.get("prime"):
                for side in sides:
                    run(side, scene, out, f"{name}-{side['name']}-prime", options)
            for pair in range(options.pairs):
                # A B, B A, A B ...: a machine that slowly gets hotter hurts both sides alike.
                for side in sides if pair % 2 == 0 else sides[::-1]:
                    tag = f"{name}-{side['name']}-{pair + 1}"
                    stale = [os.path.join(out, tag + ext) for ext in (".json", ".png")]
                    for path in stale:
                        if os.path.exists(path):
                            os.remove(path)
                    print(f"  running {tag} ...", flush=True)
                    runs[side["name"]].append(run(side, scene, out, tag, options))
        except (RuntimeError, OSError) as error:
            print(f"   VERDICT {name}: FAILED: {error}")
            reports.append({"scene": name, "comparable": False, "verdict": f"FAILED: {error}"})
            failed = True
            continue
        reports.append(report_scene(name, scene, runs, options))
        failed = failed or not reports[-1]["comparable"]
    with open(os.path.join(out, "summary.json"), "w", encoding="utf-8") as handle:
        json.dump({"a": sides[0], "b": sides[1], "kind": kind, "scenes": reports}, handle, indent=2)
    for side in sides:
        shutil.rmtree(os.path.join(out, f"config-{side['name']}"), ignore_errors=True)
    print(f"\ndone in {time.monotonic() - started:.0f} s")
    for report in reports:
        print(f"  {report['scene']:<10}{report['verdict']}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
