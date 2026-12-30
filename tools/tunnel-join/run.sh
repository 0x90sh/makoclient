#!/usr/bin/env bash
# The same joins inside a tunnel one block high on a Grim server: our bot, our bot waiting for the chunks around,
# our windowed client and the real client. usage: run.sh OUT CLIENT_BINARY
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"; out="$1"; bin="$2"; here="$root/tools/tunnel-join"
log="$root/.local/grim-server/logs/latest.log"
export MAKO_CLIENT_BIN="$bin" MAKO_BOT_TICKS=1 MAKO_TICK_TRACE=1 MAKO_JOIN_TRACE=1
bash "$root/tools/anticheat-test.sh" --mc-version 1.21.11 --scenarios idle --keep-running > "$out/server-start.log" 2>&1
reports="$root/.local/grim-server/minecraft"
mark() { echo "== $1 server line $(wc -l < "$log")" | tee -a "$out/marks.txt"; }
bot() { # label, spot: joins where it was left, then goes back to the spot
  mark "$1"
  MAKO_MINECRAFT_DIR="$reports" timeout 60 "$bin" --connect localhost:25571 --game-version 1.21.11 --headless --name Target \
    --bot-route "$here/$2.route" > "$out/$1.log" 2>&1
  sleep 3
}
find "$reports" -name '*.json' | head -5
have="$HOME/.minecraft/versions/1.21.11/reports"; mkdir -p "$have"
for name in blocks items registries; do cp "$(find "$reports" -name "$name.json" | head -n 1)" "$have/"; done
icd="$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -n 1)"
for spot in a b; do
  for i in 1 2 3 4 5 6; do
    bot "set_$spot$i" "$spot"
    mark "window_$spot$i"
    MAKO_JOIN_TRACE=1 VK_ICD_FILENAMES="$icd" VK_DRIVER_FILES="$icd" MAKO_MINECRAFT_DIR="$HOME/.minecraft" MAKO_CONFIG_DIR="$out/config" \
      timeout 45 xvfb-run -a -s "-screen 0 1280x720x24" "$bin" --connect localhost:25571 --game-version 1.21.11 --name Target \
      > "$out/window_$spot$i.log" 2>&1
    sleep 4
  done
done
mark end
cd "$root"
cp "$log" "$out/server.log"
bash tools/grim-server.sh --stop
rm -rf "$out/config"
grep "failed" "$out/server.log" | grep -c "Target failed"; grep -c "MakoOracle failed" "$out/server.log"
exit 0
