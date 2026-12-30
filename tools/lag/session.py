#!/usr/bin/env python3
"""Turns bot routes into the join list of the real client's recorder.

  session.py ROUTES_DIR ADDRESS OUT.json name name ...

One join per route, the same keys tick by tick. The bot waits 60 ticks before its route, the real client OFFSET ticks.
"""
import json
import pathlib
import sys

OFFSET = 100
NAME = 'MakoOracle'
KEYS = {'forward': 'W', 'back': 'S', 'left': 'A', 'right': 'D', 'jump': 'J', 'sneak': 'N', 'sprint': 'R', 'lhold': 'L', 'rhold': 'U'}


def frames(text):
    stack = [(1, [])]
    for raw in text.splitlines():
        line = raw.split('#')[0].strip()
        if not line:
            continue
        head, _, rest = line.partition(' ')
        if head == 'chat':
            stack[-1][1].append({'chat': rest})
        elif head == 'repeat':
            stack.append((int(rest), []))
        elif head == 'end':
            count, inner = stack.pop()
            stack[-1][1].extend(inner * count)
        else:
            tokens = rest.split()
            for tick in range(int(head)):
                frame = {'keys': ''}
                for token in tokens:
                    key, _, value = token.partition('=')
                    if key in KEYS:
                        frame['keys'] += KEYS[key]
                    elif key in ('lclick', 'rclick'):
                        if tick % int(value or 10 ** 6) == 0:
                            frame['keys'] += 'C' if key == 'lclick' else 'V'
                    elif key in ('yaw', 'pitch') and tick == 0:
                        frame[key] = float(value)
                    elif key == 'turn':
                        frame['turn'] = [float(value), 0.0]
                    elif key == 'slot' and tick == 0:
                        frame['slot'] = int(value) + 1
                    elif key == 'aim':
                        frame['aim'] = True
                stack[-1][1].append(frame)
    return stack[0][1]


def scenario(name, text, address):
    steps, entries, held = [], [], None
    for at, frame in enumerate(frames(text)):
        tick = OFFSET + at
        if 'chat' in frame:
            steps.append({'tick': tick, 'do': 'say', 'text': frame['chat']})
            frame = {'keys': ''}
        # A hold presses the key by itself: a click on top of it would be a second press.
        keys = frame['keys']
        if 'U' in keys:
            keys = keys.replace('V', '' if held and 'U' in held else 'V')
        if 'L' in keys:
            keys = keys.replace('C', '' if held and 'L' in held else 'C')
        new_hold = ''.join(k for k in keys if k not in 'CV')
        pressed = ''
        for hold, click in (('U', 'V'), ('L', 'C')):
            if hold in new_hold and not (held and hold in held) and click not in keys:
                pressed += click
        entry = {k: v for k, v in frame.items() if k != 'keys'}
        if entry or held != new_hold or 'C' in keys or 'V' in keys:
            entry.update(tick=tick, keys=keys + pressed)
            entries.append(entry)
        held = new_hold
        last = tick
    return {'name': name, 'stage': 'play', 'track': True, 'address': address, 'steps': steps, 'input': entries, 'end_ticks': last + 10}


def main():
    folder, address, out, *names = sys.argv[1:]
    sessions = []
    for name in names:
        text = (pathlib.Path(folder) / f'{name}.route').read_text(encoding='utf-8')
        sessions.append(scenario(name, text.replace(' Bot', f' {NAME}'), address))
    pathlib.Path(out).write_text(json.dumps(sessions), encoding='utf-8')
    print(f'{len(sessions)} joins, {sum(s["end_ticks"] for s in sessions) / 20:.0f} s of play')


if __name__ == '__main__':
    main()
