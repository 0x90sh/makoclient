#!/bin/sh
# Adds an entry to the log, headed with the real UTC time. Usage: stamp.sh "title" < text
# The log and the tables stay outside the repository; hashes.py writes their hashes into hashes.txt.
L=/e/mako/notes/wave1/sources-carvers.md
{ printf '\n## %s - %s\n\n' "$(date -u '+%Y-%m-%d %H:%M')" "$1"; cat; } >> "$L"
python "$(dirname "$0")/hashes.py"
