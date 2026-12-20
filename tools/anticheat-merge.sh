#!/usr/bin/env bash
# Merges the per-shard results of one Anticheat version into one summary.md and one exit code.
# Each shard directory holds: rows.txt (raw rows), anticheat.txt (full output), exit-code.
# usage: anticheat-merge.sh --title "## Grim anticheat run" --out summary.md SHARD_DIR...
# Exit code: the worst shard code (2 client error, 1 flagged), 3 when a shard left no result.
set -euo pipefail
title=""; out=summary.md; dirs=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --title) title="$2"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    *) dirs+=("$1"); shift ;;
  esac
done
code=0
rows=()
flags=""
for d in "${dirs[@]}"; do
  [[ -f "$d/exit-code" ]] || { echo "no result in $d" >&2; code=3; continue; }
  c="$(cat "$d/exit-code")"
  (( c > code )) && code="$c"
  [[ -f "$d/rows.txt" ]] && while IFS= read -r r; do [[ -n "$r" ]] && rows+=("$r"); done < "$d/rows.txt"
  [[ -f "$d/anticheat.txt" ]] && flags+="$(grep '^GRIM FLAG' "$d/anticheat.txt" || true)"$'\n'
done
{
  echo "$title"
  echo
  echo '```'
  if (( ${#rows[@]} > 0 )); then
    {
      echo "SCENARIO|STATUS|BOT_FLAGS|BOT_CHECKS|TARGET_FLAGS|TARGET_CHECKS|ACTIONS"
      printf '%s\n' "${rows[@]}"
    } | column -t -s '|'
  else
    echo "no scenario results"
  fi
  echo '```'
  if [[ -n "${flags//[$'\n']/}" ]]; then
    echo
    echo 'Flags (check, scenario, route ticks in that second):'
    echo
    echo '```'
    printf '%s' "$flags" | grep . | cut -c1-240
    echo '```'
  fi
} > "$out"
exit "$code"
