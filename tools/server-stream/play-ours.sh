#!/usr/bin/env bash
# Plays the recorded streams to our client and takes its pictures.
# Usage: play-ours.sh CLIENT STREAMS OUT SET...   Needs a DISPLAY, MAKO_MINECRAFT_DIR and MAKO_CONFIG_DIR.
# With SERVER_JAR the sets are played by a server itself, and what our client answers counts.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
client="$1"; streams="$2"; out="$3"; shift 3
mkdir -p "$out" "$MAKO_CONFIG_DIR"
# The options of the scene count, not what the client would choose for a slow machine.
export MAKO_HW_DEFAULTS=0 MAKO_AUTO_QUALITY=0
failed=0
for set in "$@"; do
  cp "$here/options.txt" "$MAKO_CONFIG_DIR/options.txt"
  case "$set" in end_words*) sed -i "s/guiScale:2/guiScale:1/" "$MAKO_CONFIG_DIR/options.txt" ;; esac
  case "$set" in
    end*|demo_width*)
      python3 "$here/text_pack.py" "$MAKO_MINECRAFT_DIR/resourcepacks/words.zip" "$set"
      echo 'resourcePacks:["vanilla","file/words.zip"]' >> "$MAKO_CONFIG_DIR/options.txt" ;;
  esac
  if [ -n "${SERVER_JAR:-}" ]; then
    server="$(mktemp -d)"
    bash "$here/start-server.sh" "$SERVER_JAR" "$server" || { cp "$server/server.log" "$out/$set-server.log"; exit 1; }
    python3 "$here/server-stream.py" record --set "$set" --stream "$out/$set-live.json.gz" --shots "$out" \
      --password stream > "$out/$set-replay.txt" 2>&1 &
    replay=$!
    for _ in $(seq 1 400); do grep -q "waiting for the client" "$out/$set-replay.txt" && break; sleep 1; done
  else
    python3 "$here/server-stream.py" replay --stream "$streams/$set.json.gz" --shots "$out" > "$out/$set-replay.txt" 2>&1 &
    replay=$!
  fi
  sleep 1
  timeout 900 "$client" --connect 127.0.0.1:25599 --game-version 1.21.11 --name MakoOracle > "$out/$set-client.log" 2>&1 &
  game=$!
  wait "$replay" || failed=1
  sleep 2; kill "$game" 2>/dev/null
  [ -z "${SERVER_JAR:-}" ] || { cp "$server/server.log" "$out/$set-server.log"; pkill -f "$SERVER_JAR"; sleep 5; }
  cat "$out/$set-replay.txt"; tail -n 5 "$out/$set-client.log"
done
ls "$out" | grep -c png
exit "$failed"
