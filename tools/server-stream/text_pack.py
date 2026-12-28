"""Writes a resource pack whose end poem and credits are words of our own: text_pack.py FILE.zip [SET]

The pictures of the end of the game show these instead of the game's texts. The form is the same: colour codes, the
place for the player's name, scrambled words, blank lines, lines that have to be wrapped.
"""

import json
import os
import sys
import zipfile

SCRAMBLED = "§f§k§a§b§3"
POEM = [
    "§3First voice, line one.", "",
    "§2PLAYERNAME?", "",
    "§3Second line of the first voice. It is long enough that no window can hold it in a single row, so the client has to break it somewhere, and we want to know where that is.", "",
    "§2A word that nobody can read: " + SCRAMBLED + " and then the line goes on.", "",
    *[line for i in range(1, 9) for line in (f"{'§3' if i % 2 else '§2'}Numbered line {i}.", "")],
    "§3The last line of the poem.",
]
CREDITS = [
    {"section": f"Section {s}", "disciplines": [
        {"discipline": "" if d == 0 else f"Discipline {s}.{d}", "titles": [
            {"title": f"Title {s}.{d}.{t}", "names": [f"Name {s}.{d}.{t}.{n}" for n in range(1, 4)]} for t in (1, 2)]}
        for d in (0, 1)]}
    for s in (1, 2, 3)
]
AFTER = ["", "", "§fA sentence after everything, long enough to be broken into two or three rows in every window that we use for this. §7- Nobody", ""]

if sys.argv[2:] == ["end_hand"]:
    # A short roll, for the length of the whole.
    POEM = ["§3One line.", "", "§2PLAYERNAME", "§7PLAYERNAME and PLAYERNAME"]
    CREDITS = [{"section": "Only section", "disciplines": [{"discipline": "", "titles": [{"title": "Title", "names": ["Name 1", "Name 2"]}, {"title": "", "names": ["Name 3"]}]}]}]
    AFTER = ["§fA sentence after everything, long enough to be broken into two or three rows in every window that we use for this. §7- Nobody", "", "The very last line."]

if sys.argv[2:] == ["end_words"]:
    # How long the scrambled words are, one after the other.
    POEM = [f"§2{n:02} {SCRAMBLED}|" for n in range(1, 13)]
    CREDITS, AFTER = [], ["§2 00 " + SCRAMBLED + "|", "§2 00 " + SCRAMBLED + "|"]

# How wide a row of the demo window is: a word longer than a row breaks between its letters. An i is 2 wide, an l 3.
LANG = {"demo.help.fullWrapped": "i" * 150 + " " + "l" * 100} if sys.argv[2:] == ["demo_width"] else {}

META = {"pack": {"description": "Our own words", "min_format": 1, "max_format": 999, "pack_format": 75, "supported_formats": [1, 999]}}
os.makedirs(os.path.dirname(os.path.abspath(sys.argv[1])), exist_ok=True)
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as pack:
    pack.writestr("pack.mcmeta", json.dumps(META))
    if LANG:
        pack.writestr("assets/minecraft/lang/en_us.json", json.dumps(LANG))
    pack.writestr("assets/minecraft/texts/end.txt", "\n".join(POEM))
    pack.writestr("assets/minecraft/texts/credits.json", json.dumps(CREDITS))
    pack.writestr("assets/minecraft/texts/postcredits.txt", "\n".join(AFTER))
