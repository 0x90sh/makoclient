#!/usr/bin/env bash
# Recording only: our own client plays what the real one does in 1.21.11-lan-real-guest.
# Usage: lan-own-guest.sh <client> <out>
set -u
mkdir -p "$2"
client="$(realpath "$1")"; out="$(realpath "$2")"
export DISPLAY=:77 MAKO_CONFIG_DIR="$RUNNER_TEMP/config" WGPU_BACKEND=vulkan
icd="$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -n 1)"
export VK_ICD_FILENAMES="$icd" VK_DRIVER_FILES="$icd" MAKO_MINECRAFT_DIR="$HOME/.minecraft"
mkdir -p "$MAKO_CONFIG_DIR"
printf 'guiScale:2\nrenderDistance:8\npauseOnLostFocus:false\ntutorialStep:none\n' > "$MAKO_CONFIG_DIR/options.txt"
Xvfb :77 -screen 0 854x480x24 > /dev/null 2>&1 & screen=$!
RUST_LOG=warn MAKO_GUEST_PORT=25598 MAKO_GUEST_WIRE="$out/wire.txt" MAKO_GUEST_LOG="$out/host.txt" \
  cargo test -p mako-client-v774 --test real_guest -- --ignored --nocapture > "$out/server.log" 2>&1 & host=$!
trap 'kill $host $screen 2>/dev/null' EXIT
python3 -I tools/lan-second-guest.py "$out/carol.json" > "$out/carol.log" 2>&1 &
for _ in $(seq 60); do grep -q ": open" "$out/host.txt" 2>/dev/null && break; sleep 1; done

join() {
  RUST_LOG=warn "$client" --game-version 1.21.11 --connect 127.0.0.1:25598 --name MakoOracle >> "$out/client.log" 2>&1 & game=$!
  sleep 30
  window="$(xdotool search --onlyvisible --name . | tail -n 1)"
  xdotool getwindowgeometry "$window"
  xdotool windowmove "$window" 0 0 windowsize "$window" 854 480 windowfocus "$window"
  sleep 1
}
shot() { import -window root "$out/$1.png"; echo "$(date +%T) $1"; }
say() { xdotool key t; sleep 0.6; xdotool type --delay 30 -- "$1"; sleep 0.3; xdotool key Return; }
hold() { xdotool keydown "$1"; sleep "$2"; xdotool keyup "$1"; }

join
shot in
say "/me ready"; sleep 2.5
for act in dressed turned swinging crawling gliding asleep burning; do
  say "/me $act"; sleep 1.6; shot $act; sleep 1
done
say "/me dying"; sleep 0.6; shot dying; sleep 1.4; shot gone
say "/me back"; sleep 1.6; shot back
hold shift 0.5; sleep 0.3
xdotool click 1; sleep 0.3; xdotool click 1; sleep 0.3
xdotool key f; sleep 0.5; xdotool key f; sleep 0.5; xdotool key 2; sleep 0.5; xdotool key 1; sleep 0.5
xdotool keydown Control_L; hold w 0.5; xdotool keyup Control_L; hold s 0.5
sleep 6
xdotool keydown Tab; sleep 1; shot tab; xdotool keyup Tab
say "/me goodbye"; sleep 1.5
shot end
kill $game; wait $game 2>/dev/null
[ "$(stat -c %s "$out/end.png")" -gt 5000 ]
