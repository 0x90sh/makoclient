#!/bin/bash
# usage: scene-shots-189.sh SCENARIO_DIR OUT_DIR [CLIENT_BINARY]
# Renders our side of the real-client screenshot scenarios (crates/mako-difftest/scenarios/1.8.9-shots):
# for each scenario it starts tools/scene-fixture-server.py and joins mako-client to it under Xvfb with the
# software Vulkan driver, saving OUT_DIR/<scenario>-<step>.png. Run it on the Proxmox runner container
# (LXC 110), never on the laptop. Needs MAKO_MINECRAFT_DIR with the 1.8.9 files (default ~/.minecraft).
set -u
dir=$1; out=$2
root=$(cd "$(dirname "$0")/.." && pwd)
client=${3:-$root/target/debug/mako-client}
mkdir -p "$out"
export MAKO_MINECRAFT_DIR=${MAKO_MINECRAFT_DIR:-$HOME/.minecraft}
export MAKO_WINDOW_SIZE=854x480
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
port=25590
for scenario in "$dir"/*.json; do
  name=$(basename "$scenario" .json)
  python3 "$root/tools/scene-fixture-server.py" $port "$scenario" > "$out/$name.server.log" 2>&1 &
  server=$!
  sleep 1
  xvfb-run -a -s "-screen 0 854x480x24" taskset -c 0-2 nice -n 10 timeout 180 \
    "$client" --connect 127.0.0.1:$port --capture "$out/$name-view.png" --capture-after "${FRAMES:-240}" \
    > "$out/$name.client.log" 2>&1
  kill $server 2>/dev/null
  wait $server 2>/dev/null
  echo "$name: $( [ -f "$out/$name-view.png" ] && echo saved || echo FAILED )"
done
