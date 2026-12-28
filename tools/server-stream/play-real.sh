#!/usr/bin/env bash
# Plays the recorded streams to the real client and takes its pictures; records them first when RECORD names a
# client of ours for the other players. Usage: play-real.sh OUT SET...   Needs a DISPLAY and a built recorder.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"
out="$(realpath -m "$1")"; shift
mkdir -p "$out" "$root/tools/oracle-1211/run"

# Words of our own in place of the end poem and the credits: own_words GAME_FOLDER OPTIONS SET
own_words() {
  python3 "$here/text_pack.py" "$1/resourcepacks/words.zip" "$3"
  echo 'resourcePacks:["vanilla","file/words.zip"]' >> "$2"
}

# Without CI in its environment Loom takes our screen instead of one of its own.
real() {
  cp "$here/options.txt" "$root/tools/oracle-1211/run/options.txt"
  case "$1" in end_words*) sed -i "s/guiScale:2/guiScale:1/" "$root/tools/oracle-1211/run/options.txt" ;; esac
  case "$1" in end*) own_words "$root/tools/oracle-1211/run" "$root/tools/oracle-1211/run/options.txt" "${1%-*}" ;; esac
  printf '[{"name":"stream","stage":"play","end_ticks":12000}]' > "$out/scene.json"
  (cd "$root/tools/oracle-1211" && env -u CI timeout 900 ./gradlew --no-daemon runClient \
    -PoracleScenarios="$root/crates/mako-difftest/scenarios/1.21.11-packserver" -PoracleOut="$out" \
    -PoraclePackServer=127.0.0.1:25599 -PoraclePackScenarios="$out/scene.json" -PoracleShots=true > "$out/$1.log" 2>&1) || true
}

if [ -n "${RECORD:-}" ]; then
  meta="$(curl -fsSL https://piston-meta.mojang.com/mc/game/version_manifest_v2.json | jq -r '.versions[] | select(.id == "1.21.11") | .url')"
  read -r url sha < <(curl -fsSL "$meta" | jq -r '.downloads.server | "\(.url) \(.sha1)"')
  jar="$(mktemp -d)/server.jar"
  curl -fsSL "$url" -o "$jar" && echo "$sha  $jar" | sha1sum -c - || exit 1
fi
failed=0
for set in "$@"; do
  stream="$out/$set.json.gz"
  if [ -n "${RECORD:-}" ]; then
    server="$(mktemp -d)"
    bash "$here/start-server.sh" "$jar" "$server" || { cp "$server/server.log" "$out/$set-server.log"; exit 1; }
    python3 "$here/server-stream.py" record --set "$set" --bots "$RECORD" --stream "$stream" --shots "$out/live-$set" \
      --password stream > "$out/$set-record.txt" 2>&1 &
    recorder=$!
    for _ in $(seq 1 400); do grep -q "waiting for the client" "$out/$set-record.txt" && break; sleep 1; done
    real "$set-live"
    wait "$recorder"
    cat "$out/$set-record.txt"
    cp "$server/server.log" "$out/$set-server.log"
    pkill -f "$jar"; sleep 5
  else
    cp "$here/$set.json.gz" "$stream"
  fi
  [ -f "$stream" ] || { echo "no stream $set"; tail -n 40 "$out/$set-live.log"; failed=1; continue; }
  python3 "$here/server-stream.py" replay --stream "$stream" --shots "$out/real" > "$out/$set-replay.txt" 2>&1 &
  replay=$!
  sleep 1
  real "$set-real"
  wait "$replay" || failed=1
  cat "$out/$set-replay.txt"
done
ls "$out/real" | grep -c png
exit "$failed"
