#!/usr/bin/env bash
# The same fights at a wall on a Grim server, first against our client, then against the real one.
# usage: run.sh OUT CLIENT_BINARY SEED PLAYS
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"; out="$1"; bin="$2"; seed="$3"; plays="$4"
log="$root/.local/grim-server/logs/latest.log"
export MAKO_CLIENT_BIN="$bin" MAKO_BOT_TICKS=1 MAKO_TICK_TRACE=1
bash "$root/tools/anticheat-test.sh" --mc-version 1.21.11 --scenarios idle --keep-running > "$out/server-start.log" 2>&1
export MAKO_MINECRAFT_DIR="$root/.local/grim-server/minecraft"
connect=(--connect localhost:25571 --game-version 1.21.11 --headless)
printf '1\n9000 aim=player forward\n' > "$root/hold.route"
joined() { for _ in $(seq 1 "$2"); do grep -q "$1 joined the game" "$log" && return 0; sleep 1; done; echo "$1 never came"; return 1; }
fights() { # label, player, seed
  python3 -I "$root/tools/wall-grim/route.py" "$2" "$3" "$plays" > "$out/$1.route"
  echo "== $1 from server line $(wc -l < "$log")" | tee -a "$out/marks.txt"
  "$bin" "${connect[@]}" --name Bot --bot-route "$out/$1.route" > "$out/$1.bot.log" 2>&1
  echo "== $1 to server line $(wc -l < "$log")" | tee -a "$out/marks.txt"
}
ours() { # label, seed
  "$bin" "${connect[@]}" --name Target --bot-route "$root/hold.route" --seconds 520 > "$out/$1.player.log" 2>&1 &
  local pid=$!
  sleep 6
  fights "$1" Target "$2"
  kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
  sleep 3
}
ours ours "$seed"
mkdir -p "$root/tools/oracle-1211/run"
printf 'renderDistance:4\nsimulationDistance:5\nenableVsync:false\nmaxFps:60\nautoJump:false\nguiScale:2\nparticles:2\n' > "$root/tools/oracle-1211/run/options.txt"
cd "$root/tools/oracle-1211"
xvfb-run -a -s "-screen 0 1280x1024x24" timeout 1500 ./gradlew --no-daemon runClient \
  -PoracleScenarios="$root/crates/mako-difftest/scenarios/1.21.11-packserver" -PoracleOut="$out" \
  -PoraclePackServer=127.0.0.1:25571 -PoraclePackScenarios="$root/tools/wall-grim/real.json" -PoracleShots=true > "$out/oracle.log" 2>&1 &
game=$!
cd "$root"
if joined MakoOracle 600; then sleep 8; fights real MakoOracle "$seed"; fi
for _ in $(seq 1 60); do kill -0 "$game" 2>/dev/null || break; sleep 1; done
kill "$game" 2>/dev/null
cp "$log" "$out/server.log"
bash tools/grim-server.sh --stop
grep -c "Target failed" "$out/server.log"; grep -c "MakoOracle failed" "$out/server.log"
exit 0
