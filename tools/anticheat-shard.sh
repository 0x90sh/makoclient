#!/usr/bin/env bash
# Prints the comma separated slice of a scenario list that belongs to one CI shard.
# The list is cut into contiguous blocks (order is kept) of about equal weight, where the
# weight is the measured seconds a route takes (WEIGHTS file lines: "name seconds").
# usage: anticheat-shard.sh --list a,b,c --shards N --index I(1-based) [--weights FILE]
set -euo pipefail
list=""; shards=1; index=1; weights=/dev/null
while [[ $# -gt 0 ]]; do
  case "$1" in
    --list) list="$2"; shift 2 ;;
    --shards) shards="$2"; shift 2 ;;
    --index) index="$2"; shift 2 ;;
    --weights) weights="$2"; shift 2 ;;
    *) echo "usage: anticheat-shard.sh --list a,b,c --shards N --index I [--weights FILE]" >&2; exit 2 ;;
  esac
done
printf '%s' "$list" | tr ',' '\n' | awk -v n="$shards" -v idx="$index" -v wf="$weights" '
BEGIN { while ((getline l < wf) > 0) { split(l, a, " "); if (a[1] != "") w[a[1]] = a[2] + 0 } }
NF { name[++c] = $1; wt[c] = ($1 in w) ? w[$1] : 25; total += wt[c] }
END {
  cum = 0; out = ""
  for (i = 1; i <= c; i++) {
    s = int((cum + wt[i] / 2) / (total / n)); if (s >= n) s = n - 1
    cum += wt[i]
    if (s + 1 == idx) out = out (out == "" ? "" : ",") name[i]
  }
  print out
}'
