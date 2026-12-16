#!/bin/bash
# Fails if a screenshot of the real Minecraft client (the oracle's frames) is tracked or about to be
# committed. They contain Mojang textures and must only live in the "Oracle traces" workflow artifact
# and in the gitignored local folders (oracle-shots/, oracle-compare/).
set -u
cd "$(git rev-parse --show-toplevel)"
bad=$( { git ls-files; git ls-files --others --exclude-standard; } | sort -u |
  grep -Ei '(^|/)oracle-(traces|shots|compare)/.*\.png$|(^|/)mako-difftest/(shots|screenshots)/.*\.png$|\.oracle\.png$' || true)
if [ -n "$bad" ]; then
  echo "Oracle screenshots must never be committed (Mojang textures). Remove these files:"
  echo "$bad"
  exit 1
fi
echo "no oracle screenshots in the tree"
