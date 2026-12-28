#!/usr/bin/env python3
"""Build the release client for speed: optional PGO (cargo-pgo) and an extra x86-64-v3 (AVX2) binary.

Writes OUT/mako-client[.exe] (baseline CPU) and, with --v3, OUT/mako-client-v3[.exe]. The launcher starts the
v3 file when the CPU supports it. With --pgo it builds an instrumented client, trains it with the benchmark mode
(needs the Minecraft 1.8.9 files, see MAKO_MINECRAFT_DIR, and a working graphics driver or software Vulkan) and
builds both files from the merged profile.
Needs for --pgo: cargo install cargo-pgo, rustup component add llvm-tools-preview.
Environment: MAKO_PGO_BACKEND (dx12, vulkan, gl) picks the graphics API of the training run.
"""
import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = '.exe' if os.name == 'nt' else ''
V3_FLAGS = '-C target-cpu=x86-64-v3'
# With a profile, LLVM builds code that never ran in training for small size instead of speed (PGSO). Training only
# plays 1.8.9 offline, so that would cover the whole 1.21.11 game and multiplayer.
PGO_FLAGS = '-C llvm-args=-pgso=false'
TRAINING_RUNS = [
    ['--render-distance', '8', '--graphics', 'fast', '--smooth-lighting', 'off'],
    ['--render-distance', '16', '--graphics', 'fancy', '--smooth-lighting', 'max'],
]


def run(command, env=None, timeout=None):
    print('+', ' '.join(str(part) for part in command), flush=True)
    return subprocess.run(command, cwd=ROOT, env=env, check=True, timeout=timeout)


def capture(command):
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout


def host_triple():
    for line in capture(['rustc', '-vV']).splitlines():
        if line.startswith('host: '):
            return line[len('host: '):]
    raise SystemExit('rustc -vV printed no host line.')


def target_directory():
    return Path(json.loads(capture(['cargo', 'metadata', '--no-deps', '--format-version', '1']))['target_directory'])


def environment(extra_flags=''):
    env = os.environ.copy()
    if extra_flags:
        env['RUSTFLAGS'] = f"{env.get('RUSTFLAGS', '')} {extra_flags}".strip()
    return env


def feature_args(features):
    return ['--features', features] if features else []


def build_plain(features, extra_flags):
    run(['cargo', 'build', '--release', '-p', 'mako-client', *feature_args(features)], environment(extra_flags))
    return target_directory() / 'release' / f'mako-client{EXE}'


def build_instrumented(features):
    profiles = target_directory() / 'pgo-profiles'
    if profiles.exists():
        shutil.rmtree(profiles)
    run(['cargo', 'pgo', 'build', '--', '-p', 'mako-client', *feature_args(features)], environment())
    return target_directory() / host_triple() / 'release' / f'mako-client{EXE}', profiles


def build_optimized(features, extra_flags):
    flags = f'{PGO_FLAGS} {extra_flags}'.strip()
    run(['cargo', 'pgo', 'optimize', 'build', '--', '-p', 'mako-client', *feature_args(features)], environment(flags))
    return target_directory() / host_triple() / 'release' / f'mako-client{EXE}'


def train(client, profiles, seconds, warmup):
    backend = os.environ.get('MAKO_PGO_BACKEND')
    with tempfile.TemporaryDirectory(prefix='mako-pgo-') as scratch:
        scratch = Path(scratch)
        env = os.environ.copy()
        for name in ('XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME'):
            env[name] = str(scratch / name)
        if os.name == 'nt':
            env['APPDATA'] = str(scratch / 'AppData')
            env['LOCALAPPDATA'] = str(scratch / 'LocalAppData')
        for index, extra in enumerate(TRAINING_RUNS):
            result = scratch / f'result-{index}.json'
            command = [str(client), '--benchmark', '--seconds', str(seconds), '--warmup', str(warmup),
                       '--size', '1280x720', '--result', str(result), *extra]
            if backend:
                command += ['--backend', backend]
            run(command, env, timeout=300)
            report = json.loads(result.read_text(encoding='utf-8')) if result.is_file() else {'error': 'no result file'}
            if 'error' in report:
                raise SystemExit(f"Training run {index + 1} failed: {report['error']}")
    if not any(profiles.glob('*.profraw')):
        raise SystemExit(f'The training runs wrote no profile data to {profiles}.')


def install(source, destination):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    destination.chmod(0o755)
    print(f'{destination} ({destination.stat().st_size} bytes)', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--pgo', action='store_true')
    parser.add_argument('--v3', action='store_true')
    parser.add_argument('--features', default='', help='for example mako-client/dev')
    parser.add_argument('--train-seconds', type=int, default=20)
    parser.add_argument('--train-warmup', type=int, default=5)
    args = parser.parse_args()
    if args.v3 and platform.machine().lower() not in ('x86_64', 'amd64'):
        parser.error('--v3 only works on x86-64 hosts.')
    if args.pgo and not shutil.which('cargo-pgo'):
        parser.error('cargo-pgo is missing: cargo install cargo-pgo, and rustup component add llvm-tools-preview.')
    if args.pgo and args.train_seconds + args.train_warmup > 30:
        parser.error('A release build without a sign-in stops a benchmark after 30 seconds; keep warm-up plus seconds at 30 or less.')

    if args.pgo:
        instrumented, profiles = build_instrumented(args.features)
        train(instrumented, profiles, args.train_seconds, args.train_warmup)
        build = build_optimized
    else:
        build = build_plain
    install(build(args.features, ''), args.out / f'mako-client{EXE}')
    if args.v3:
        install(build(args.features, V3_FLAGS), args.out / f'mako-client-v3{EXE}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
