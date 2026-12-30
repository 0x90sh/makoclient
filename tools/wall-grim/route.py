"""Writes the attacker's route: a walled pit in which the Bot hits one player again and again against one wall.

    route.py NAME SEED PLAYS > fights.route
The player holds the forward key the whole time and looks away from the wall (/tp sets the view).
"""
import random
import sys

name, seed, plays = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
rng = random.Random(seed)
# wall: the Bot's place, the player's place, the player's yaw. The Bot looks the other way.
WALLS = {
    "east": ((210.6, -40.5), (212.5, -40.5), 90),
    "west": ((213.4, -40.5), (211.5, -40.5), -90),
    "south": ((212.5, -41.4), (212.5, -39.5), 180),
    "north": ((212.5, -38.6), (212.5, -40.5), 0),
}
out = []


def chat(text, wait=3):
    out.extend([f"chat {text}", str(wait)])


chat("/effect clear Bot")
chat("/clear Bot")
chat(f"/effect give {name} minecraft:resistance 100000 4 true")
chat(f"/clear {name}")
chat("/tp Bot 205.5 67 -40.5 -90 0", 5)
chat(f"/tp {name} 207.5 67 -30.5 90 0", 5)
chat("/fill 209 67 -43 214 69 -38 stone", 5)
chat("/fill 210 67 -42 213 69 -39 air", 5)
chat(f"/grim debug {name}")
order = (["east", "west", "east", "south", "east", "north"] * plays)[:plays]
for number, wall in enumerate(order):
    (bx, bz), (px, pz), yaw = WALLS[wall]
    away = rng.uniform(-0.4, 0.4)
    px, pz = (px + away, pz) if wall in ("east", "west") else (px, pz + away)
    chat(f'/tellraw @a "play {number} {wall}"', 1)
    chat(f"/tp {name} {px:.3f} 67 {pz:.3f} {yaw} 0", 2)
    chat(f"/tp Bot {bx} 67 {bz} {(yaw + 180 + 180) % 360 - 180} 0", rng.randint(6, 14))
    out.append("6 aim=player")
    out.append("repeat 38")
    out.extend(["1 aim=player late lclick", "1 turn=14 late lclick", "1 turn=-3 late", "1 turn=-11 late lclick", "1 late",
                "1 aim=player late", "end"])
chat('/tellraw @a "plays over"', 5)
chat(f"/grim debug {name}")
chat("/tp Bot 205.5 67 -40.5 -90 0", 5)
chat(f"/kick {name} over", 10)
print("\n".join(out))
